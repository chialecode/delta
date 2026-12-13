"""Offline regressions for scripts/check_docs.py."""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
import unittest.mock
from pathlib import Path

import check_docs


def _build_minimal_repo(
    root: Path, extra_docs: dict[str, str] | None = None, drop: tuple[str, ...] = ()
) -> None:
    docs: dict[str, str] = {
        "README.md": (
            "# DELTA\n\n"
            "[English](README.en.md) · Rust `1.100.0`\n\n"
            "![shell](docs/assets/hero.png)\n\n"
            "## 概览\n\n"
            "已放弃旧 `gpui-kit`，改用纯 Rust NSH。见 [设计](docs/design/design.md)。\n"
        ),
        "README.en.md": (
            "# DELTA\n\n"
            "[简体中文](README.md) · Rust `1.100.0`\n\n"
            "![shell](docs/assets/hero.png)\n\n"
            "## Overview\n\n"
            "Retired legacy `gpui-kit` in favor of pure-Rust NSH. See [Design (zh-CN)](docs/design/design.md).\n"
        ),
        "CHANGELOG.md": "# Changelog\n\n## Unreleased\n",
        "AGENTS.md": "# Entry\n",
        "CLAUDE.md": "@AGENTS.md\n",
        "CONTRIBUTING.md": "# Contributing\n",
        "DESIGN.md": "# Design Entry\n",
        "REVIEW.md": "# Review\n",
        "SECURITY.md": "# Security\n",
        "LESSONS.md": "# Lessons\n",
        "docs/README.md": "# Docs Index\n",
        "docs/project-baseline.md": "# Baseline\n",
        "docs/governance/documentation-policy.md": "# Policy\n",
        "docs/requirements/product-requirements.md": (
            "# Requirements\n\n| ID | Priority |\n| --- | --- |\n| FR-CORE-01 | P0 |\n"
        ),
        "docs/engineering/delivery-plan.md": (
            "# Plan\n\n| AC | Description |\n| --- | --- |\n| AC-01 | Check |\n"
        ),
        "docs/design/design.md": "# 设计\n\nRef FR-CORE-01 and AC-01. BACKUP_SCHEMA_VERSION = 1.\n",
        "docs/delivery/stage-plan.md": "# Stage Plan\n\nWork package M1-W01.\n",
    }
    if extra_docs:
        docs.update(extra_docs)
    for rel in drop:
        docs.pop(rel, None)

    for rel, content in docs.items():
        path = root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8", newline="\n")

    for raw_rel, raw_content in (
        ("LICENSE", "MIT License\n"),
        ("THIRD-PARTY-NOTICES.txt", "Notices\n"),
        ("rust-toolchain.toml", '[toolchain]\nchannel = "1.100.0"\n'),
        ("Cargo.toml", '[workspace]\nmembers = ["crates/delta-app"]\n'),
        ("crates/delta-app/src/backup.rs", "pub const BACKUP_SCHEMA_VERSION: u32 = 1;\n"),
    ):
        if raw_rel in drop:
            continue
        path = root / raw_rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(raw_content, encoding="utf-8", newline="\n")

    asset = root / "docs" / "assets" / "hero.png"
    asset.parent.mkdir(parents=True, exist_ok=True)
    asset.write_bytes(b"\x89PNG\r\n\x1a\n")

    deliv = root / "docs" / "delivery"
    deliv.mkdir(parents=True, exist_ok=True)
    (deliv / "traceability.json").write_text(
        json.dumps(
            {
                "schemaVersion": 1,
                "requirements": [
                    {
                        "id": "FR-CORE-01",
                        "stage": "M2",
                        "status": "planned",
                        "acceptance": ["AC-01"],
                        "design": ["docs/design/design.md"],
                    }
                ],
            }
        ),
        encoding="utf-8",
    )


class CheckDocsTests(unittest.TestCase):
    def test_prose_closing_fence_requires_at_most_three_leading_spaces(self):
        sample = (
            "Before\n"
            "```md\n"
            "    ```\n"
            "still inside [ref][link]\n"
            "```\n"
            "After\n"
        )
        stripped = check_docs.prose(sample)
        self.assertIn("Before", stripped)
        self.assertIn("After", stripped)
        self.assertNotIn("still inside", stripped)

    def test_md_drive_path_reported_exactly_once(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            root = Path(tmp)
            fake_drive = "C" + ":\\" + "local_dir\\doc.txt"
            _build_minimal_repo(root, {"docs/design/design.md": f"# Design\n\n{fake_drive}\n"})
            errors, _, _ = check_docs.check(root)
            hits = [e for e in errors if "machine-specific absolute path" in e]
            self.assertEqual(hits, ["docs/design/design.md: machine-specific absolute path"])

    def test_non_utf8_file_still_scanned_for_secrets(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            root = Path(tmp)
            _build_minimal_repo(root)
            synthetic_sample = "ghp" + "_" + "A" * 24
            (root / "notes.txt").write_bytes(b"\xff\xfe bad bytes " + synthetic_sample.encode("ascii"))
            errors, _, _ = check_docs.check(root)
            self.assertTrue(any("notes.txt: invalid UTF-8 encoding" in e for e in errors), errors)
            self.assertTrue(any("notes.txt: forbidden GitHub token" in e for e in errors), errors)

    def test_escaping_non_md_symlink_rejected(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            base = Path(tmp)
            root = base / "repo"
            root.mkdir()
            _build_minimal_repo(root)
            outside = base / "outside.txt"
            outside.write_text("outside", encoding="utf-8")
            link = root / "escape.txt"
            try:
                link.symlink_to(outside)
                errors, _, _ = check_docs.check(root)
            except OSError:
                # Non-elevated Windows hosts without Developer Mode cannot create symlinks:
                # simulate an escaping symlink via Path.resolve on the target file.
                link.write_text("placeholder", encoding="utf-8")
                orig_resolve = Path.resolve

                def fake_resolve(self, strict=False):
                    if self.name == "escape.txt":
                        return orig_resolve(outside, strict=strict)
                    return orig_resolve(self, strict=strict)

                with unittest.mock.patch.object(Path, "resolve", fake_resolve):
                    errors, _, _ = check_docs.check(root)
            self.assertTrue(
                any("escape.txt: symlink escapes repository" in e for e in errors), errors
            )


    def _write_cases(self, root: Path, packages: list[str]) -> None:
        cases = {
            "schemaVersion": 1,
            "planVersion": "1.0",
            "stage": "M1",
            "cases": [
                {
                    "id": "M1-A-01",
                    "precondition": "synthetic",
                    "steps": ["run"],
                    "expected": "ok",
                    "evidence": "report",
                    "mode": "automated",
                    "requirements": ["FR-CORE-01"],
                    "acceptance": ["AC-01"],
                    "work_packages": packages,
                }
            ],
        }
        (root / "docs" / "delivery" / "m1-stage-cases.json").write_text(json.dumps(cases), encoding="utf-8")

    def test_work_packages_checked_against_stage_plan_when_present(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            root = Path(tmp)
            _build_minimal_repo(root)
            self._write_cases(root, ["M1-W09"])
            errors, _, _ = check_docs.check(root)
            self.assertIn("M1-A-01: unknown work package: M1-W09", errors)
            self.assertIn("M1 package has no case: M1-W01", errors)

    def test_work_packages_skipped_without_stage_plan(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            root = Path(tmp)
            _build_minimal_repo(root, drop=("docs/delivery/stage-plan.md",))
            self._write_cases(root, ["M1-W09"])
            errors, _, _ = check_docs.check(root)
            self.assertFalse([e for e in errors if "work package" in e or "package has no case" in e], errors)
            self.assertFalse([e for e in errors if "M1-A-01" in e], errors)

    def test_dynamic_sibling_git_repo_detection_strict_and_context_aware(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            workspace = Path(tmp)
            root = workspace / "fixture-repo"
            root.mkdir()
            ((workspace / "zeta-quill") / ".git").mkdir(parents=True)
            ((workspace / "offset") / ".git").mkdir(parents=True)
            _build_minimal_repo(root)

            env = {k: v for k, v in os.environ.items() if k != "DELTA_REFERENCE_DIR"}
            with unittest.mock.patch.dict(os.environ, env, clear=True):
                # Ordinary prose and non-owner external URLs must not false-positive.
                (root / "docs" / "design" / "design.md").write_text(
                    "# Design\n\nRef FR-CORE-01 and AC-01.\n"
                    "Uses incremental offset and https://example.org/zeta-quill/docs.\n",
                    encoding="utf-8",
                )
                errors, _, _ = check_docs.check(root)
                self.assertEqual(errors, [])

                # Distinctive sibling repo name is strictly flagged.
                (root / "docs" / "design" / "design.md").write_text(
                    "# Design\n\nRef FR-CORE-01 and AC-01.\nBorrowed from zeta-quill.\n",
                    encoding="utf-8",
                )
                errors, _, _ = check_docs.check(root)
                self.assertTrue(
                    any("forbidden reference or sibling repository name (zeta-quill)" in e for e in errors),
                    errors,
                )

                # Plain-alpha sibling repo name is flagged in repo/project/path/owner contexts.
                for snippet in (
                    "See example-owner/offset for details.",
                    "See https://github.com/example-owner/offset for details.",
                    "Located at ../offset directory.",
                    "参考 offset 仓库设计。",
                    "See sibling repo offset.",
                ):
                    with self.subTest(snippet=snippet):
                        (root / "docs" / "design" / "design.md").write_text(
                            f"# Design\n\nRef FR-CORE-01 and AC-01.\n{snippet}\n",
                            encoding="utf-8",
                        )
                        errors, _, _ = check_docs.check(root)
                        self.assertTrue(
                            any("forbidden reference or sibling repository name (offset)" in e for e in errors),
                            errors,
                        )

    def test_worktree_discovers_siblings_next_to_git_common_dir_parent(self):
        git_exe = shutil.which("git")
        if not git_exe:
            self.skipTest("git executable not available")
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            workspace = Path(tmp)
            main_parent = workspace / "main-area"
            main_repo = main_parent / "alpha-main"
            main_repo.mkdir(parents=True)
            ((main_parent / "zeta-quill") / ".git").mkdir(parents=True)
            ((main_parent / "offset") / ".git").mkdir(parents=True)
            _build_minimal_repo(main_repo)

            cflags = subprocess.CREATE_NO_WINDOW if sys.platform == "win32" else 0
            git_env = check_docs._clean_git_env()
            run_git = lambda *args: subprocess.run(
                [git_exe, *args],
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                env=git_env,
                check=True,
                creationflags=cflags,
            )
            run_git("-C", str(main_repo), "init", "-b", "main")
            run_git("-C", str(main_repo), "config", "core.autocrlf", "false")
            run_git("-C", str(main_repo), "config", "user.name", "Fixture Tester")
            run_git("-C", str(main_repo), "config", "user.email", "tester@example.invalid")
            run_git("-C", str(main_repo), "add", ".")
            run_git("-C", str(main_repo), "commit", "-m", "init")

            wt_root = workspace / "isolated-wt" / "branch-copy"
            wt_root.parent.mkdir(parents=True)
            run_git("-C", str(main_repo), "worktree", "add", "-b", "wt-branch", str(wt_root))
            env = {k: v for k, v in os.environ.items() if k != "DELTA_REFERENCE_DIR"}
            try:
                with unittest.mock.patch.dict(os.environ, env, clear=True):
                    # Main repo's own name is excluded even when worktree folder name differs.
                    (wt_root / "docs" / "design" / "design.md").write_text(
                        "# Design\n\nRef FR-CORE-01 and AC-01.\nPart of alpha-main docs.\n",
                        encoding="utf-8",
                    )
                    errors, _, _ = check_docs.check(wt_root)
                    self.assertEqual(errors, [])

                    # Distinctive sibling next to main repo is flagged from inside isolated worktree.
                    (wt_root / "docs" / "design" / "design.md").write_text(
                        "# Design\n\nRef FR-CORE-01 and AC-01.\nBorrowed from zeta-quill.\n",
                        encoding="utf-8",
                    )
                    errors, _, _ = check_docs.check(wt_root)
                    self.assertTrue(
                        any("forbidden reference or sibling repository name (zeta-quill)" in e for e in errors),
                        errors,
                    )

                    # Plain-alpha sibling next to main repo is context-matched.
                    (wt_root / "docs" / "design" / "design.md").write_text(
                        "# Design\n\nRef FR-CORE-01 and AC-01.\n参考 offset 项目。\n",
                        encoding="utf-8",
                    )
                    errors, _, _ = check_docs.check(wt_root)
                    self.assertTrue(
                        any("forbidden reference or sibling repository name (offset)" in e for e in errors),
                        errors,
                    )
            finally:
                subprocess.run(
                    [git_exe, "-C", str(main_repo), "worktree", "remove", "--force", str(wt_root)],
                    capture_output=True,
                    env=git_env,
                    check=False,
                    creationflags=cflags,
                )

    def test_sibling_context_pattern_linear_time(self):
        pat = check_docs._build_sibling_context_pattern("offset")
        spaces = " " * 50_000
        t0 = time.process_time()
        for payload in (
            f"参考{spaces}nomatch",
            f"offset{spaces}nomatch",
            f"sibling repo{spaces}nomatch",
        ):
            self.assertIsNone(pat.search(payload))
        self.assertLess(time.process_time() - t0, 1.0)


    def test_gen2_allowed_docs_subdirs_and_retired_registry_guard(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            root = Path(tmp)
            _build_minimal_repo(
                root,
                extra_docs={
                    "docs/guides/quick-start.md": "# Quick Start\n\nSetup guide.\n",
                    "docs/reference/cli-and-packaging.md": "# CLI Reference\n\nCommand list.\n",
                },
            )
            errors, count, _ = check_docs.check(root)
            self.assertEqual(errors, [])
            self.assertEqual(count, 19)

            # Disallowed docs subdirectory must fail.
            bad_dir = root / "docs" / "random-dump"
            bad_dir.mkdir(parents=True)
            (bad_dir / "note.md").write_text("# Note\n", encoding="utf-8")
            errors, _, _ = check_docs.check(root)
            self.assertTrue(any("disallowed docs/ subdirectory" in e for e in errors), errors)
            shutil.rmtree(bad_dir)

            # Re-introducing retired manual document-registry.json must fail.
            reg = root / "docs" / "governance" / "document-registry.json"
            reg.write_text('{"schemaVersion": 1}\n', encoding="utf-8")
            errors, _, _ = check_docs.check(root)
            self.assertTrue(any("retired manual registry" in e for e in errors), errors)
            reg.unlink()

            # Missing required root file must fail.
            (root / "CHANGELOG.md").unlink()
            errors, _, _ = check_docs.check(root)
            self.assertTrue(any("missing file: CHANGELOG.md" in e for e in errors), errors)

    def test_freshness_guard_toolchain_lockfile_parity(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            root = Path(tmp)
            _build_minimal_repo(root)
            (root / "README.md").write_text(
                "# DELTA\n\n[English](README.en.md) · Rust `1.99.1`\n\n"
                "![shell](docs/assets/hero.png)\n\n## 概览\n\nOk.\n",
                encoding="utf-8",
            )
            errors, _, _ = check_docs.check(root)
            self.assertTrue(
                any("README.md: Rust toolchain version mismatch (1.99.1 != 1.100.0" in e for e in errors),
                errors,
            )

    def test_freshness_guard_schema_version_parity(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            root = Path(tmp)
            _build_minimal_repo(
                root,
                extra_docs={
                    "docs/design/design.md": "# 设计\n\nRef FR-CORE-01 and AC-01. BACKUP_SCHEMA_VERSION = 2.\n"
                },
            )
            errors, _, _ = check_docs.check(root)
            self.assertTrue(
                any("BACKUP_SCHEMA_VERSION mismatch (2 != live 1)" in e for e in errors),
                errors,
            )

            # Prose backup schema mismatch must also be flagged.
            (root / "docs" / "design" / "design.md").write_text(
                "# 设计\n\nRef FR-CORE-01 and AC-01. Uses backup schema v3.\n",
                encoding="utf-8",
            )
            errors, _, _ = check_docs.check(root)
            self.assertTrue(
                any("backup schema version mismatch (v3 != live BACKUP_SCHEMA_VERSION=1)" in e for e in errors),
                errors,
            )

    def test_freshness_guard_anti_ghost_dependencies(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            root = Path(tmp)
            _build_minimal_repo(root)
            # Affirmative claim of retired GPUI / delta-model / delta-core must fail.
            for ghost in ("Built with GPUI native widgets.", "Includes delta-model crate.", "Uses delta-core engine."):
                with self.subTest(ghost=ghost):
                    (root / "README.en.md").write_text(
                        "# DELTA\n\n[简体中文](README.md) · Rust `1.100.0`\n\n"
                        "![shell](docs/assets/hero.png)\n\n"
                        f"## Overview\n\n{ghost}\n",
                        encoding="utf-8",
                    )
                    errors, _, _ = check_docs.check(root)
                    self.assertTrue(
                        any("ghost/retired dependency" in e for e in errors),
                        errors,
                    )

    def test_freshness_guard_bilingual_readme_parity(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            root = Path(tmp)
            _build_minimal_repo(root)

            # 1. H2 count mismatch
            (root / "README.en.md").write_text(
                "# DELTA\n\n[简体中文](README.md) · Rust `1.100.0`\n\n"
                "![shell](docs/assets/hero.png)\n\n## One\n\n## Two\n",
                encoding="utf-8",
            )
            errors, _, _ = check_docs.check(root)
            self.assertTrue(any("bilingual README H2 count mismatch" in e for e in errors), errors)

            # 2. Missing mutual switcher link
            (root / "README.en.md").write_text(
                "# DELTA\n\nRust `1.100.0`\n\n![shell](docs/assets/hero.png)\n\n## Overview\n\nHi.\n",
                encoding="utf-8",
            )
            errors, _, _ = check_docs.check(root)
            self.assertTrue(any("missing language switcher link to README.md" in e for e in errors), errors)

            # 3. docs/assets mismatch
            (root / "docs" / "assets" / "extra.png").write_bytes(b"\x89PNG\r\n\x1a\n")
            (root / "README.en.md").write_text(
                "# DELTA\n\n[简体中文](README.md) · Rust `1.100.0`\n\n"
                "![shell](docs/assets/extra.png)\n\n## Overview\n\nHi.\n",
                encoding="utf-8",
            )
            errors, _, _ = check_docs.check(root)
            self.assertTrue(any("bilingual README docs/assets image mismatch" in e for e in errors), errors)

            # 4. Missing (zh-CN) marker on link to Chinese-only docs/ file
            (root / "README.en.md").write_text(
                "# DELTA\n\n[简体中文](README.md) · Rust `1.100.0`\n\n"
                "![shell](docs/assets/hero.png)\n\n"
                "## Overview\n\nSee [Design](docs/design/design.md).\n",
                encoding="utf-8",
            )
            errors, _, _ = check_docs.check(root)
            self.assertTrue(any("missing '(zh-CN)' marker" in e for e in errors), errors)

    def test_git_index_dual_snapshot_catches_staged_only_leaks_in_single_batch(self):
        git_exe = shutil.which("git")
        if not git_exe:
            self.skipTest("git executable not available")
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            workspace = Path(tmp)
            root = workspace / "fixture-repo"
            root.mkdir()
            ((workspace / "zeta-quill") / ".git").mkdir(parents=True)
            _build_minimal_repo(root)

            cflags = subprocess.CREATE_NO_WINDOW if sys.platform == "win32" else 0
            git_env = check_docs._clean_git_env()

            def run_git(*args: str) -> None:
                subprocess.run(
                    [git_exe, "-C", str(root), *args],
                    capture_output=True,
                    text=True,
                    encoding="utf-8",
                    errors="replace",
                    env=git_env,
                    check=True,
                    creationflags=cflags,
                )

            run_git("init", "-b", "main")
            run_git("config", "core.autocrlf", "false")
            run_git("config", "user.name", "Fixture Tester")
            run_git("config", "user.email", "tester@example.invalid")
            run_git("add", ".")
            run_git("commit", "-m", "init")

            # Stage 4 distinct leaks into the Git Index, then clean/delete them in the working tree
            # so ONLY the staged index snapshot contains the violations.
            design_path = root / "docs" / "design" / "design.md"
            original_design = design_path.read_text(encoding="utf-8")
            fake_drive = "C" + ":\\" + "local_dir\\staged_only.txt"
            design_path.write_text(
                original_design + f"\nPath: {fake_drive}\n", encoding="utf-8", newline="\n"
            )
            run_git("add", "docs/design/design.md")
            design_path.write_text(original_design, encoding="utf-8", newline="\n")

            notes_path = root / "notes.txt"
            synthetic_sample = "ghp" + "_" + "B" * 24
            notes_path.write_text(f"sample {synthetic_sample}\n", encoding="utf-8", newline="\n")
            run_git("add", "notes.txt")
            notes_path.unlink()

            sibling_path = root / "docs" / "design" / "staged_sibling.md"
            sibling_path.write_text("# Note\n\nBorrowed from zeta-quill.\n", encoding="utf-8", newline="\n")
            run_git("add", "docs/design/staged_sibling.md")
            sibling_path.write_text("# Note\n\nClean working copy.\n", encoding="utf-8", newline="\n")

            env_file = root / ".env.local"
            env_file.write_text("SAMPLE_VAR=1\n", encoding="utf-8", newline="\n")
            run_git("add", ".env.local")
            env_file.unlink()

            real_run = check_docs.subprocess.run
            git_invocations: list[list[str]] = []

            def spy_run(cmd, *args, **kwargs):
                if isinstance(cmd, (list, tuple)) and cmd and "git" in str(cmd[0]).lower():
                    git_invocations.append([str(c) for c in cmd])
                return real_run(cmd, *args, **kwargs)

            env = {k: v for k, v in os.environ.items() if k != "DELTA_REFERENCE_DIR"}
            with (
                unittest.mock.patch.dict(os.environ, env, clear=True),
                unittest.mock.patch.object(check_docs.subprocess, "run", side_effect=spy_run),
            ):
                errors, _, _ = check_docs.check(root)

            self.assertTrue(
                any("[git-index] docs/design/design.md: machine-specific absolute path" in e for e in errors),
                errors,
            )
            self.assertTrue(
                any("[git-index] notes.txt: forbidden GitHub token" in e for e in errors),
                errors,
            )
            self.assertTrue(
                any(
                    "[git-index] docs/design/staged_sibling.md: contains forbidden reference or sibling repository name (zeta-quill)"
                    in e
                    for e in errors
                ),
                errors,
            )
            self.assertTrue(
                any("[git-index] .env.local: forbidden sensitive or database file" in e for e in errors),
                errors,
            )
            cat_file_calls = [cmd for cmd in git_invocations if "cat-file" in cmd]
            show_calls = [cmd for cmd in git_invocations if "show" in cmd]
            self.assertEqual(len(cat_file_calls), 1, f"expected single batched cat-file call: {git_invocations}")
            self.assertEqual(show_calls, [], f"per-file git show is forbidden: {git_invocations}")


if __name__ == "__main__":
    unittest.main()
