"""Offline regressions for scripts/quick_gate.py and scripts/_quiet.py."""

from __future__ import annotations

import io
import os
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stderr
from pathlib import Path
from unittest.mock import patch

import _quiet
import quick_gate


def _git(cwd: Path, *args: str) -> str:
    env = _quiet.quiet_env(
        {
            "GIT_AUTHOR_NAME": "Test",
            "GIT_AUTHOR_EMAIL": "test@example.com",
            "GIT_COMMITTER_NAME": "Test",
            "GIT_COMMITTER_EMAIL": "test@example.com",
        }
    )
    proc = subprocess.run(
        ["git", *args],
        cwd=cwd,
        env=env,
        capture_output=True,
        text=True,
        encoding="utf-8",
        check=True,
    )
    return proc.stdout


def _write_workspace(root: Path, *, dev_widening_ui: bool = False) -> None:
    (root / "Cargo.toml").write_text(
        '[workspace]\nmembers = ["crates/core-a", "crates/app-b", "crates/ui-c", "crates/cli-d"]\n',
        encoding="utf-8",
    )
    ui_extra = (
        '\n[dev-dependencies]\nkit = { version = "0.1", features = ["test-support"] }\n'
        if dev_widening_ui
        else ""
    )
    manifests = {
        "crates/core-a": '[package]\nname = "core-a"\n',
        "crates/app-b": '[package]\nname = "app-b"\n[dependencies]\ncore-a = { path = "../core-a" }\n',
        "crates/ui-c": '[package]\nname = "ui-c"\n[dependencies]\napp-b = { path = "../app-b" }\n'
        + ui_extra,
        "crates/cli-d": (
            '[package]\nname = "cli-d"\n[dependencies]\n'
            'app-b = { path = "../app-b" }\nui-c = { path = "../ui-c" }\n'
        ),
    }
    for rel, content in manifests.items():
        crate_dir = root / rel
        crate_dir.mkdir(parents=True, exist_ok=True)
        (crate_dir / "Cargo.toml").write_text(content, encoding="utf-8")


class QuickGateTests(unittest.TestCase):
    def test_deleted_rust_file_still_kept_by_changed_files_and_scoped(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            root = Path(tmp)
            _write_workspace(root)
            # Deleted file does NOT exist on disk; changed_files must keep it.
            with patch.object(
                quick_gate,
                "git_lines",
                side_effect=[["crates/cli-d/src/deleted.rs"], []],
            ):
                files = quick_gate.changed_files(root)
            self.assertEqual(files, ["crates/cli-d/src/deleted.rs"])
            self.assertEqual(quick_gate.crate_scope(files, False, root), ["-p", "cli-d"])

    def test_reverse_dependents_and_shared_files_expand_scope(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            root = Path(tmp)
            _write_workspace(root)
            self.assertEqual(
                quick_gate.crate_scope(["crates/cli-d/src/main.rs"], False, root),
                ["-p", "cli-d"],
            )
            self.assertEqual(
                quick_gate.crate_scope(["crates/ui-c/src/lib.rs"], False, root),
                ["-p", "cli-d", "-p", "ui-c"],
            )
            self.assertEqual(
                quick_gate.crate_scope(["crates/app-b/src/lib.rs"], False, root),
                ["-p", "app-b", "-p", "cli-d", "-p", "ui-c"],
            )
            # Touching root dependency reaches every workspace crate -> collapses to --workspace.
            self.assertEqual(
                quick_gate.crate_scope(["crates/core-a/src/lib.rs"], False, root),
                ["--workspace"],
            )
            self.assertEqual(
                quick_gate.crate_scope(["tests/fixtures/sample.json"], False, root),
                ["--workspace"],
            )
            self.assertEqual(
                quick_gate.crate_scope(["docs/README.md"], False, root),
                [],
            )
            self.assertEqual(
                quick_gate.crate_scope(["docs/README.md"], True, root),
                ["--workspace"],
            )

    def test_scripts_changed_and_icon_fast_path(self):
        self.assertTrue(quick_gate.scripts_changed(["scripts/deps.py"], False))
        self.assertTrue(quick_gate.scripts_changed(["scripts/deps-exceptions.json"], False))
        self.assertTrue(quick_gate.scripts_changed([".github/workflows/ci.yml"], False))
        self.assertTrue(quick_gate.scripts_changed([".github/workflows/release.yml"], False))
        self.assertTrue(quick_gate.scripts_changed([".github/PULL_REQUEST_TEMPLATE.md"], False))
        self.assertTrue(quick_gate.scripts_changed(["LICENSE"], False))
        self.assertTrue(quick_gate.scripts_changed(["crates/delta-desktop/assets/icon.svg"], False))
        self.assertFalse(quick_gate.scripts_changed(["docs/README.md"], False))
        self.assertTrue(quick_gate.scripts_changed([], True))

        self.assertFalse(quick_gate.icon_tests_needed(["scripts/quick_gate.py"], False))
        self.assertFalse(quick_gate.icon_tests_needed([".github/workflows/release.yml"], False))
        self.assertTrue(quick_gate.icon_tests_needed(["scripts/generate_icon.py"], False))
        self.assertTrue(quick_gate.icon_tests_needed(["scripts/test_generate_icon.py"], False))
        self.assertTrue(quick_gate.icon_tests_needed(["crates/delta-desktop/assets/icon.ico"], False))
        self.assertTrue(quick_gate.icon_tests_needed([], True))

        without_icon = quick_gate.script_test_modules(["scripts/quick_gate.py"], False, quick_gate.ROOT)
        self.assertIn("test_quick_gate", without_icon)
        self.assertNotIn("test_generate_icon", without_icon)
        with_icon = quick_gate.script_test_modules(["scripts/generate_icon.py"], False, quick_gate.ROOT)
        self.assertIn("test_generate_icon", with_icon)
        all_mods = quick_gate.script_test_modules([], True, quick_gate.ROOT)
        self.assertIn("test_generate_icon", all_mods)

    def test_dev_feature_widening_collapses_non_matching_subsets_to_workspace(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            root = Path(tmp)
            _write_workspace(root, dev_widening_ui=True)
            # Leaf crate excluding dev-widening `ui-c` collapses to `--workspace` so Cargo does
            # not drop `ui-c`'s transitive features and trigger a duplicate full rebuild.
            self.assertEqual(
                quick_gate.crate_scope(["crates/cli-d/src/main.rs"], False, root),
                ["--workspace"],
            )
            # Multi-crate subset including dev-widening `ui-c` also collapses to `--workspace`.
            self.assertEqual(
                quick_gate.crate_scope(["crates/ui-c/src/lib.rs"], False, root),
                ["--workspace"],
            )
            self.assertEqual(
                quick_gate.crate_scope(["crates/app-b/src/lib.rs"], False, root),
                ["--workspace"],
            )
        # Real repository graph has no `[dev-dependencies]` feature widening under NSH:
        # editing delta-desktop or delta-cli alone stays scoped to that crate (`-p ...`).
        _, _, real_widening = quick_gate.workspace_graph(quick_gate.ROOT)
        self.assertEqual(real_widening, set())
        self.assertEqual(
            quick_gate.crate_scope(["crates/delta-desktop/src/lib.rs"], False, quick_gate.ROOT),
            ["-p", "delta-desktop"],
        )
        self.assertEqual(
            quick_gate.crate_scope(["crates/delta-cli/src/main.rs"], False, quick_gate.ROOT),
            ["-p", "delta-cli"],
        )

    def test_changed_files_since_base_includes_branch_commits_and_working_tree(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            repo = Path(tmp)
            _git(repo, "init")
            (repo / "README.md").write_text("base\n", encoding="utf-8")
            _git(repo, "add", "README.md")
            _git(repo, "commit", "-m", "chore: init")
            _git(repo, "branch", "-M", "main")
            _git(repo, "checkout", "-b", "feat/sample")
            (repo / "crates").mkdir()
            (repo / "crates" / "a.rs").write_text("fn a() {}\n", encoding="utf-8")
            _git(repo, "add", "crates/a.rs")
            _git(repo, "commit", "-m", "feat: add a")
            (repo / "README.md").write_text("base\nedit\n", encoding="utf-8")
            (repo / "untracked.md").write_text("hi\n", encoding="utf-8")

            files = quick_gate.changed_files_since_base("main", repo)
            self.assertEqual(files, ["README.md", "crates/a.rs", "untracked.md"])
            self.assertIsNone(quick_gate.changed_files_since_base("origin/does-not-exist", repo))

    def test_classify_and_compute_ci_scope(self):
        # Fail-open when diff is unavailable.
        fail_open = quick_gate.classify_ci_scope(None)
        self.assertTrue(fail_open["run_scripts"])
        self.assertTrue(fail_open["run_rust"])
        self.assertTrue(fail_open["run_icon_tests"])

        # Empty diff skips both scripts and Rust.
        empty = quick_gate.classify_ci_scope([])
        self.assertFalse(empty["run_scripts"])
        self.assertFalse(empty["run_rust"])

        # Docs-only diff skips scripts and Rust (including README.en.md and docs/assets/).
        docs = quick_gate.classify_ci_scope(
            [
                "README.en.md",
                "docs/dev-rules/quality-gates.md",
                "docs/assets/architecture-dark.svg",
                "docs/assets/shell-light.png",
                ".github/ISSUE_TEMPLATE/bug.yml",
            ]
        )
        self.assertFalse(docs["run_scripts"])
        self.assertFalse(docs["run_rust"])
        self.assertFalse(docs["run_icon_tests"])

        # Scripts / PR template / release.yml / hook diffs run scripts, skip Rust.
        for path in (
            "scripts/quick_gate.py",
            ".githooks/pre-push",
            ".github/workflows/release.yml",
            ".github/PULL_REQUEST_TEMPLATE.md",
            ".github/actions-policy.json",
            ".github/rulesets/main.json",
        ):
            with self.subTest(path=path):
                scope = quick_gate.classify_ci_scope([path])
                self.assertTrue(scope["run_scripts"])
                self.assertFalse(scope["run_rust"])
                self.assertFalse(scope["run_icon_tests"])

        # Icon generator change runs scripts including icon tests, skips Rust.
        icon_scope = quick_gate.classify_ci_scope(["scripts/generate_icon.py"])
        self.assertTrue(icon_scope["run_scripts"])
        self.assertFalse(icon_scope["run_rust"])
        self.assertTrue(icon_scope["run_icon_tests"])

        # Rust, shared manifests, ci.yml, license notices, or unrecognized files run full suite.
        for path in (
            "crates/delta-app/src/lib.rs",
            ".github/workflows/ci.yml",
            "LICENSE",
            "THIRD-PARTY-NOTICES.txt",
            "Cargo.toml",
            "docs/delivery/traceability.json",
        ):
            with self.subTest(path=path):
                scope = quick_gate.classify_ci_scope([path])
                self.assertTrue(scope["run_scripts"])
                self.assertTrue(scope["run_rust"])

        # compute_ci_scope: fail-open on missing/zero/unknown base; accurate on real git repo.
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            repo = Path(tmp)
            _git(repo, "init")
            (repo / "README.md").write_text("v1\n", encoding="utf-8")
            _git(repo, "add", "README.md")
            _git(repo, "commit", "-m", "chore: base")
            base_sha = _git(repo, "rev-parse", "HEAD").strip()

            (repo / "README.md").write_text("v2\n", encoding="utf-8")
            _git(repo, "add", "README.md")
            _git(repo, "commit", "-m", "docs: update readme")

            docs_ci = quick_gate.compute_ci_scope(base_sha, root=repo)
            self.assertFalse(docs_ci["run_scripts"])
            self.assertFalse(docs_ci["run_rust"])

            self.assertTrue(quick_gate.compute_ci_scope("", root=repo)["run_rust"])
            self.assertTrue(quick_gate.compute_ci_scope(quick_gate.ZERO_SHA, root=repo)["run_rust"])
            self.assertTrue(quick_gate.compute_ci_scope("deadbeef" * 5, root=repo)["run_rust"])

            out_file = repo / "gh_out.txt"
            quick_gate.write_ci_scope_outputs(docs_ci, out_file)
            raw = out_file.read_bytes()
            self.assertNotIn(b"\r\n", raw)
            text = raw.decode("utf-8")
            self.assertIn("run_scripts=false\n", text)
            self.assertIn("run_rust=false\n", text)

    def test_prune_ci_target_keeps_newest_workspace_artifacts_and_preserves_third_party(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            target_debug = Path(tmp) / "target" / "debug"
            deps = target_debug / "deps"
            inc = target_debug / "incremental" / "crate-1"
            deps.mkdir(parents=True)
            inc.mkdir(parents=True)
            (inc / "dep-graph.bin").write_bytes(b"inc")

            workspace_files = []
            for idx in range(5):
                f = deps / f"delta_app-{idx:016x}.exe"
                f.write_bytes(b"bin")
                ts = 1_700_000_000 + idx * 100
                os.utime(f, (ts, ts))
                workspace_files.append(f)

            third_party = []
            for idx in range(4):
                f = deps / f"serde-{idx:016x}.rlib"
                f.write_bytes(b"dep")
                ts = 1_700_000_000 + idx * 100
                os.utime(f, (ts, ts))
                third_party.append(f)

            removed = quick_gate.prune_ci_target(target_debug, keep_per_group=2)
            # 1 incremental dir + 3 oldest workspace exes removed.
            self.assertEqual(removed, 4)
            self.assertFalse((target_debug / "incremental").exists())
            remaining_ws = sorted(p.name for p in deps.glob("delta_app-*.exe"))
            self.assertEqual(
                remaining_ws,
                [workspace_files[3].name, workspace_files[4].name],
            )
            self.assertEqual(len(list(deps.glob("serde-*.rlib"))), 4)

    def test_unknown_cli_flag_rejected(self):
        err = io.StringIO()
        with redirect_stderr(err), self.assertRaises(SystemExit) as ctx:
            quick_gate.parse_args(["--all-crates"])
        self.assertNotEqual(ctx.exception.code, 0)

    def test_quiet_helper_applies_d25_defaults(self):
        captured: dict = {}

        def fake_run(cmd, **kwargs):
            captured["cmd"] = cmd
            captured["kwargs"] = kwargs
            return subprocess.CompletedProcess(cmd, 0, stdout="", stderr="")

        with (
            patch.dict(os.environ, {"GIT_DIR": "fake-hook-dir", "GIT_WORK_TREE": "fake-wt"}),
            patch.object(_quiet.subprocess, "run", side_effect=fake_run),
        ):
            _quiet.run_quiet(["git", "status"], cwd=Path("."), capture=True, timeout=15)
        kwargs = captured["kwargs"]
        self.assertIs(kwargs["stdin"], subprocess.DEVNULL)
        self.assertEqual(kwargs["timeout"], 15)
        self.assertEqual(kwargs["encoding"], "utf-8")
        self.assertEqual(kwargs["env"]["GIT_TERMINAL_PROMPT"], "0")
        self.assertEqual(kwargs["env"]["GCM_INTERACTIVE"], "never")
        self.assertNotIn("GIT_DIR", kwargs["env"])
        self.assertNotIn("GIT_WORK_TREE", kwargs["env"])
        if sys.platform == "win32":
            self.assertEqual(
                kwargs["creationflags"],
                _quiet.CREATE_NO_WINDOW | _quiet.BELOW_NORMAL_PRIORITY_CLASS,
            )
            # Interactive console with capture=False must omit CREATE_NO_WINDOW so live output shows.
            with patch.object(_quiet.sys.stdout, "isatty", return_value=True):
                self.assertEqual(
                    _quiet.quiet_creation_flags(capture=False),
                    _quiet.BELOW_NORMAL_PRIORITY_CLASS,
                )
                self.assertEqual(
                    _quiet.quiet_creation_flags(capture=True),
                    _quiet.CREATE_NO_WINDOW | _quiet.BELOW_NORMAL_PRIORITY_CLASS,
                )
            with (
                patch.object(_quiet.sys.stdout, "isatty", return_value=False),
                patch.object(_quiet.sys.stderr, "isatty", return_value=False),
            ):
                self.assertEqual(
                    _quiet.quiet_creation_flags(capture=False),
                    _quiet.CREATE_NO_WINDOW | _quiet.BELOW_NORMAL_PRIORITY_CLASS,
                )


if __name__ == "__main__":
    unittest.main()
