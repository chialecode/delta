"""Offline regressions for scripts/clean_artifacts.py."""

from __future__ import annotations

import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import clean_artifacts


class CleanArtifactsTests(unittest.TestCase):
    def test_nested_scratch_under_old_logs_is_pruned_and_removed_cleanly(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            root = Path(tmp)
            stage = root / ".local" / "reports" / "m3"
            old_logs = stage / "logs-100-1000"
            nested_scratch = old_logs / "licenses-11111111-2222-3333-4444-555555555555"
            new_logs = stage / "logs-200-2000"
            nested_scratch.mkdir(parents=True)
            new_logs.mkdir(parents=True)
            (nested_scratch / "a.txt").write_text("scratch", encoding="utf-8")
            (new_logs / "keep.txt").write_text("keep", encoding="utf-8")
            os.utime(old_logs, (1_700_000_000, 1_700_000_000))
            os.utime(new_logs, (1_800_000_000, 1_800_000_000))

            removals, _ = clean_artifacts.collect(False, root=root, cited="")
            paths = [p for _, p in removals]
            self.assertEqual(paths, [old_logs])
            for _, p in removals:
                clean_artifacts.remove_path(p, root=root)
            self.assertFalse(old_logs.exists())
            self.assertTrue(new_logs.is_dir())

    def test_dist_pruning_keeps_highest_semver_even_if_older_version_has_newer_mtime(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            root = Path(tmp)
            dist = root / "dist"
            dist.mkdir()
            older_ver = dist / "delta-dev-setup-0.1.1-dev.20261109010101-x64.exe"
            older_sidecar = older_ver.with_suffix(".package.json")
            newer_ver = dist / "delta-dev-setup-0.1.1-dev.20261109020202-x64.exe"
            newer_sidecar = newer_ver.with_suffix(".package.json")
            for p in (older_ver, older_sidecar, newer_ver, newer_sidecar):
                p.write_bytes(b"x")
            # Touch older_ver to a newer mtime than newer_ver.
            os.utime(newer_ver, (1_700_000_000, 1_700_000_000))
            os.utime(older_ver, (1_900_000_000, 1_900_000_000))

            removals, _ = clean_artifacts.collect(False, root=root, cited="")
            removed_names = sorted(p.name for _, p in removals)
            self.assertEqual(removed_names, [older_ver.name, older_sidecar.name])

    def test_refuses_outside_root_and_links(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            base = Path(tmp)
            root = base / "repo"
            outside = base / "outside"
            root.mkdir()
            outside.mkdir()
            victim = outside / "keep.txt"
            victim.write_text("important", encoding="utf-8")

            self.assertFalse(clean_artifacts.is_safe_target(victim, root=root))
            self.assertFalse(clean_artifacts.is_safe_target(root, root=root))
            with self.assertRaises(RuntimeError):
                clean_artifacts.remove_path(victim, root=root)
            self.assertTrue(victim.is_file())

            # Fake link/junction detection must also block removal.
            local_tmp = root / ".local" / "tmp" / "linked"
            local_tmp.parent.mkdir(parents=True)
            local_tmp.mkdir()
            with patch.object(clean_artifacts, "is_link_or_junction", side_effect=lambda p: p == local_tmp):
                self.assertFalse(clean_artifacts.is_safe_target(local_tmp, root=root))
                with self.assertRaises(RuntimeError):
                    clean_artifacts.remove_path(local_tmp, root=root)

    def test_tracked_text_handles_filenames_with_spaces(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            root = Path(tmp)
            doc = root / "docs" / "my note.md"
            doc.parent.mkdir(parents=True)
            doc.write_text("cited logs-123-456", encoding="utf-8")
            with patch.object(clean_artifacts, "git_lines", return_value=["docs/my note.md"]):
                text = clean_artifacts.tracked_text(root=root)
            self.assertIn("logs-123-456", text)

    def test_stale_cargo_deps_prunes_old_hashes_atomically_and_keeps_active_cache(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            root = Path(tmp)
            for profile in (
                root / "target" / "debug",
                root / ".local" / "target-packages" / "x86_64-pc-windows-msvc" / "release",
            ):
                deps = profile / "deps"
                fp = profile / ".fingerprint"
                deps.mkdir(parents=True)
                fp.mkdir(parents=True)

                now = 1_800_000_000
                old = now - 20 * 86400
                recent = now - 2 * 86400

                # Single-variant untouched old dependency: MUST NEVER be pruned.
                solo = deps / "libgpui-0000000000000001.rlib"
                solo.write_bytes(b"solo")
                os.utime(solo, (old, old))
                solo_fp = fp / "gpui-0000000000000001"
                solo_fp.mkdir()

                # Multi-variant crate: newest + 2 recent within 7d stay; 4th recent & old drop.
                hashes = [
                    ("1111111111111111", now),
                    ("2222222222222222", recent + 100),
                    ("3333333333333333", recent),
                    ("4444444444444444", recent - 100),  # exceeds keep_hashes=3
                    ("5555555555555555", old),  # older than 7d window
                ]
                for h, ts in hashes:
                    for ext in ("rlib", "rmeta", "d"):
                        p = deps / f"libdelta_app-{h}.{ext}"
                        p.write_bytes(b"data")
                        os.utime(p, (ts, ts))
                    fp_dir = fp / f"delta_app-{h}"
                    fp_dir.mkdir()
                    (fp_dir / "invoked.timestamp").write_bytes(b"t")

                # Unhashed file in deps/ must never be touched.
                unhashed = deps / "README.txt"
                unhashed.write_text("keep", encoding="utf-8")

            removals, _ = clean_artifacts.collect(False, root=root, cited="", stale_deps_days=7)
            removed_rel = sorted(p.relative_to(root).as_posix() for _, p in removals)

            expected = sorted(
                [
                    f"{prefix}/deps/libdelta_app-{h}.{ext}"
                    for prefix in (
                        "target/debug",
                        ".local/target-packages/x86_64-pc-windows-msvc/release",
                    )
                    for h in ("4444444444444444", "5555555555555555")
                    for ext in ("d", "rlib", "rmeta")
                ]
                + [
                    f"{prefix}/.fingerprint/delta_app-{h}"
                    for prefix in (
                        "target/debug",
                        ".local/target-packages/x86_64-pc-windows-msvc/release",
                    )
                    for h in ("4444444444444444", "5555555555555555")
                ]
            )
            self.assertEqual(removed_rel, expected)

            for _, p in removals:
                clean_artifacts.remove_path(p, root=root)

            # Solo old dep, newest 3 hashes, and unhashed file remain intact.
            self.assertTrue((root / "target/debug/deps/libgpui-0000000000000001.rlib").is_file())
            self.assertTrue((root / "target/debug/.fingerprint/gpui-0000000000000001").is_dir())
            for h in ("1111111111111111", "2222222222222222", "3333333333333333"):
                self.assertTrue((root / f"target/debug/deps/libdelta_app-{h}.rlib").is_file())
                self.assertTrue((root / f"target/debug/.fingerprint/delta_app-{h}").is_dir())
            self.assertTrue((root / "target/debug/deps/README.txt").is_file())

    def test_stale_cargo_deps_keeps_d_bound_to_rlib_and_separates_clippy_rmeta(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            root = Path(tmp)
            profile = root / "target" / "debug"
            deps = profile / "deps"
            fp = profile / ".fingerprint"
            deps.mkdir(parents=True)
            fp.mkdir(parents=True)

            now = 1_800_000_000
            # Two active rlib units (e.g. build + test) whose `.d` lacks the `lib` prefix.
            for h, ts in (("1111111111111111", now - 200), ("2222222222222222", now - 100)):
                for name in (f"libgpui-{h}.rlib", f"libgpui-{h}.rmeta", f"gpui-{h}.d"):
                    p = deps / name
                    p.write_bytes(b"r")
                    os.utime(p, (ts, ts))
                (fp / f"gpui-{h}").mkdir()

            # Three newer rmeta-only clippy units must NOT evict the rlib units or their `.d`.
            for h, ts in (
                ("3333333333333333", now - 30),
                ("4444444444444444", now - 20),
                ("5555555555555555", now - 10),
            ):
                for name in (f"libgpui-{h}.rmeta", f"gpui-{h}.d"):
                    p = deps / name
                    p.write_bytes(b"c")
                    os.utime(p, (ts, ts))
                (fp / f"gpui-{h}").mkdir()

            # One old superseded rlib unit (with its unprefixed `.d`) MUST be pruned together.
            old_h = "9999999999999999"
            old_ts = now - 10 * 86400
            for name in (f"libgpui-{old_h}.rlib", f"gpui-{old_h}.d"):
                p = deps / name
                p.write_bytes(b"o")
                os.utime(p, (old_ts, old_ts))
            (fp / f"gpui-{old_h}").mkdir()

            removals, _ = clean_artifacts.collect(False, root=root, cited="", stale_deps_days=7)
            removed_names = sorted(p.name for _, p in removals)
            self.assertEqual(
                removed_names,
                sorted([f"gpui-{old_h}", f"gpui-{old_h}.d", f"libgpui-{old_h}.rlib"]),
            )

            # Linked deps directory must be skipped entirely.
            with patch.object(
                clean_artifacts, "is_link_or_junction", side_effect=lambda p: p == deps
            ):
                removals_linked, _ = clean_artifacts.collect(False, root=root, cited="")
            self.assertEqual(removals_linked, [])

    def test_stale_cargo_deps_handles_lib_prefixed_crates_without_double_stripping(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            root = Path(tmp)
            profile = root / "target" / "debug"
            deps = profile / "deps"
            fp = profile / ".fingerprint"
            deps.mkdir(parents=True)
            fp.mkdir(parents=True)

            now = 1_800_000_000
            old = now - 20 * 86400

            # Active crate `c` (`libc-<h>.rlib` + `c-<h>.d`, old but sole variant: MUST stay).
            c_h = "000000000000000c"
            for name in (f"libc-{c_h}.rlib", f"c-{c_h}.d"):
                p = deps / name
                p.write_bytes(b"c")
                os.utime(p, (old, old))
            (fp / f"c-{c_h}").mkdir()

            # Real crate `libc`: newest with `.d` + old without `.d` must land in same `('libc', 'rlib')`
            # bucket and MUST NOT collide with crate `c`.
            libc_new = "111111111111111c"
            libc_old = "222222222222222c"
            for name in (f"liblibc-{libc_new}.rlib", f"libc-{libc_new}.d"):
                p = deps / name
                p.write_bytes(b"n")
                os.utime(p, (now, now))
            (fp / f"libc-{libc_new}").mkdir()
            old_libc_rlib = deps / f"liblibc-{libc_old}.rlib"
            old_libc_rlib.write_bytes(b"o")
            os.utime(old_libc_rlib, (old, old))
            (fp / f"libc-{libc_old}").mkdir()

            # Real crate `libsqlite3_sys`: newest + old with `.d` stay atomic in `('libsqlite3_sys', 'rlib')`.
            sql_new = "3333333333333333"
            sql_old = "4444444444444444"
            for name in (f"liblibsqlite3_sys-{sql_new}.rlib", f"libsqlite3_sys-{sql_new}.d"):
                p = deps / name
                p.write_bytes(b"s")
                os.utime(p, (now, now))
            (fp / f"libsqlite3-sys-{sql_new}").mkdir()
            for name in (f"liblibsqlite3_sys-{sql_old}.rlib", f"libsqlite3_sys-{sql_old}.d"):
                p = deps / name
                p.write_bytes(b"s")
                os.utime(p, (old, old))
            (fp / f"libsqlite3-sys-{sql_old}").mkdir()

            removals, _ = clean_artifacts.collect(False, root=root, cited="", stale_deps_days=7)
            removed_names = sorted(p.name for _, p in removals)
            self.assertEqual(
                removed_names,
                sorted(
                    [
                        f"liblibc-{libc_old}.rlib",
                        f"libc-{libc_old}",
                        f"liblibsqlite3_sys-{sql_old}.rlib",
                        f"libsqlite3_sys-{sql_old}.d",
                        f"libsqlite3-sys-{sql_old}",
                    ]
                ),
            )

    def test_stale_deps_days_rejects_negative_and_non_finite_values(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            root = Path(tmp)
            profile = root / "target" / "debug"
            (profile / "deps").mkdir(parents=True)
            for bad in (-1.0, float("nan"), float("inf"), float("-inf")):
                with self.assertRaises(ValueError):
                    clean_artifacts.collect_stale_cargo_deps(profile, stale_days=bad)
            for raw in ("-5", "nan", "inf", "-inf", "abc"):
                with self.assertRaises(SystemExit):
                    clean_artifacts.main(["--stale-deps-days", raw])


if __name__ == "__main__":
    unittest.main()
