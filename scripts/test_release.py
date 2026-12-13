"""Offline unit tests for scripts/release.py and .github/workflows/release.yml contracts."""

from __future__ import annotations

import hashlib
import json
import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path

import release

REPO_ROOT = Path(__file__).resolve().parent.parent


def _git(cwd: Path, *args: str) -> str:
    env = dict(os.environ)
    for var in (
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_PREFIX",
    ):
        env.pop(var, None)
    env["GIT_TERMINAL_PROMPT"] = "0"
    env["GCM_INTERACTIVE"] = "never"
    env["GIT_AUTHOR_NAME"] = "Test"
    env["GIT_AUTHOR_EMAIL"] = "test@example.com"
    env["GIT_COMMITTER_NAME"] = "Test"
    env["GIT_COMMITTER_EMAIL"] = "test@example.com"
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


class ReleasePlannerTests(unittest.TestCase):
    def test_next_release_version_matches_rust_tag_rules(self):
        self.assertEqual(release.next_release_version([]), ("0.1.1", ""))
        self.assertEqual(release.next_release_version(["m2-merged", "v0.1.0"]), ("0.1.1", "v0.1.0"))
        self.assertEqual(
            release.next_release_version(["v0.1.1", "v0.1.9", "v0.1.10", "stage-m5"]),
            ("0.1.11", "v0.1.10"),
        )
        for bad in ("v0.1", "v1.0.0", "v0.2.0", "v0.1.2-rc.1", "v0.1.x"):
            with self.subTest(tag=bad), self.assertRaises(release.ReleaseError):
                release.next_release_version([bad])

    def test_compute_plan_detects_commits_since_last_release(self):
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            _git(repo, "init")
            (repo / "README.md").write_text("hello\n", encoding="utf-8")
            _git(repo, "add", "README.md")
            _git(repo, "commit", "-m", "feat: initial")

            initial = release.compute_plan(repo)
            self.assertTrue(initial["release"])
            self.assertEqual(initial["version"], "0.1.1")
            self.assertEqual(initial["tag"], "v0.1.1")
            self.assertEqual(initial["previous_tag"], "")
            self.assertEqual(initial["commit_count"], 1)

            _git(repo, "tag", "v0.1.1")
            no_changes = release.compute_plan(repo)
            self.assertFalse(no_changes["release"])
            self.assertEqual(no_changes["version"], "0.1.2")
            self.assertEqual(no_changes["previous_tag"], "v0.1.1")
            self.assertEqual(no_changes["commit_count"], 0)

            (repo / "README.md").write_text("hello 2\n", encoding="utf-8")
            _git(repo, "add", "README.md")
            _git(repo, "commit", "-m", "fix: second change")
            with_changes = release.compute_plan(repo)
            self.assertTrue(with_changes["release"])
            self.assertEqual(with_changes["version"], "0.1.2")
            self.assertEqual(with_changes["tag"], "v0.1.2")
            self.assertEqual(with_changes["previous_tag"], "v0.1.1")
            self.assertEqual(with_changes["commit_count"], 1)

            gh_out = repo / "github_output.txt"
            release.write_github_outputs(with_changes, gh_out)
            raw = gh_out.read_bytes()
            self.assertNotIn(b"\r\n", raw)
            text = raw.decode("utf-8")
            self.assertIn("release=true\n", text)
            self.assertIn("version=0.1.2\n", text)
            self.assertIn("previous_tag=v0.1.1\n", text)


class ReleaseBundleTests(unittest.TestCase):
    def _make_fake_release(self, root: Path, version: str, body: bytes) -> tuple[Path, str]:
        rel_dir = root / f"delta-{version}"
        rel_dir.mkdir(parents=True, exist_ok=True)
        installer_name = f"delta-setup-{version}-x64.exe"
        (rel_dir / installer_name).write_bytes(body)
        sha = hashlib.sha256(body).hexdigest()
        manifest = {
            "schema_version": 1,
            "channel": "release",
            "version": version,
            "file": installer_name,
            "size": len(body),
            "sha256": sha,
            "published_at": "2026-11-25T00:00:00Z",
        }
        (rel_dir / "latest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
        (rel_dir / f"{installer_name}.sig").write_text("a" * 128, encoding="utf-8")
        (rel_dir / "public-key.txt").write_text(
            release.embedded_public_key_hex(REPO_ROOT), encoding="utf-8"
        )
        return rel_dir, sha

    def test_bundle_validates_writes_lf_checksums_and_notes(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            fake_repo = tmp_path / "repo"
            fake_repo.mkdir()
            _git(fake_repo, "init")
            key_rel = Path("crates/delta-app/src/release-signing-key.json")
            (fake_repo / key_rel).parent.mkdir(parents=True, exist_ok=True)
            (fake_repo / key_rel).write_bytes((REPO_ROOT / key_rel).read_bytes())
            _git(fake_repo, "add", ".")
            _git(fake_repo, "commit", "-m", "feat: synthetic baseline")

            # Initial release bundle with no prior tags (current repo state after D-41).
            rel_dir_init, sha_init = self._make_fake_release(tmp_path / "init", "0.1.1", b"fake-init")
            out_init = tmp_path / "dist-init"
            init_result = release.build_bundle(
                "0.1.1",
                rel_dir_init,
                out_init,
                previous_tag="",
                root=fake_repo,
            )
            self.assertEqual(init_result["status"], "bundled")
            self.assertEqual(init_result["sha256"], sha_init)
            init_notes = (out_init / "notes.md").read_text(encoding="utf-8")
            self.assertIn("# DELTA 0.1.1", init_notes)
            self.assertIn("feat: synthetic baseline", init_notes)
            self.assertNotIn("/compare/", init_notes)

            # Subsequent synthetic tag bundle: no stale Inno Setup v0.1.1 migration note.
            _git(fake_repo, "tag", "v0.1.1")
            (fake_repo / "CHANGELOG.txt").write_text("v0.1.2 change\n", encoding="utf-8")
            _git(fake_repo, "add", "CHANGELOG.txt")
            _git(fake_repo, "commit", "-m", "feat(installer): switch to NSIS")

            rel_dir, sha = self._make_fake_release(tmp_path, "0.1.2", b"fake-nsis-installer")
            out_dir = tmp_path / "dist-release"
            result = release.build_bundle(
                "0.1.2",
                rel_dir,
                out_dir,
                previous_tag="v0.1.1",
                root=fake_repo,
            )
            self.assertEqual(result["status"], "bundled")
            self.assertEqual(result["sha256"], sha)
            for name in ("VERSION.txt", "SHA256SUMS", "notes.md", "delta-setup-0.1.2-x64.exe.sig"):
                self.assertNotIn(b"\r\n", (out_dir / name).read_bytes(), f"{name} must use LF")
            self.assertEqual(
                (out_dir / "VERSION.txt").read_text(encoding="utf-8"),
                "version=0.1.2\nchannel=release\n",
            )
            notes = (out_dir / "notes.md").read_text(encoding="utf-8")
            self.assertNotIn("从 v0.1.1 升级说明", notes)
            self.assertNotIn("Inno Setup", notes)
            self.assertIn("feat(installer): switch to NSIS", notes)
            self.assertIn("/compare/v0.1.1...v0.1.2", notes)
            self.assertIn(sha, notes)
            sums = (out_dir / "SHA256SUMS").read_text(encoding="utf-8").splitlines()
            self.assertEqual(len(sums), 3)
            for line in sums:
                expected_hash, filename = line.split("  ", 1)
                self.assertEqual(release.sha256_file(out_dir / filename), expected_hash)

    def test_bundle_rejects_tampered_hash_wrong_channel_and_bad_pubkey(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            rel_dir, _ = self._make_fake_release(tmp_path, "0.1.2", b"installer-v1")
            # Tamper installer bytes after manifest was written.
            (rel_dir / "delta-setup-0.1.2-x64.exe").write_bytes(b"installer-v2")
            with self.assertRaisesRegex(release.ReleaseError, "sha256"):
                release.build_bundle("0.1.2", rel_dir, tmp_path / "out1", root=REPO_ROOT)

            rel_dir2, _ = self._make_fake_release(tmp_path / "c2", "0.1.2", b"installer")
            manifest = json.loads((rel_dir2 / "latest.json").read_text(encoding="utf-8"))
            manifest["channel"] = "test"
            (rel_dir2 / "latest.json").write_text(json.dumps(manifest), encoding="utf-8")
            with self.assertRaisesRegex(release.ReleaseError, "channel"):
                release.build_bundle("0.1.2", rel_dir2, tmp_path / "out2", root=REPO_ROOT)

            rel_dir3, _ = self._make_fake_release(tmp_path / "c3", "0.1.2", b"installer")
            (rel_dir3 / "public-key.txt").write_text("0" * 64, encoding="utf-8")
            with self.assertRaisesRegex(release.ReleaseError, "public-key.txt"):
                release.build_bundle("0.1.2", rel_dir3, tmp_path / "out3", root=REPO_ROOT)


class ReleaseWorkflowContractTests(unittest.TestCase):
    def test_release_workflow_enforces_security_and_policy_boundaries(self):
        wf_path = REPO_ROOT / ".github/workflows/release.yml"
        self.assertTrue(wf_path.is_file(), "missing .github/workflows/release.yml")
        raw_bytes = wf_path.read_bytes()
        self.assertFalse(raw_bytes.startswith(b"\xef\xbb\xbf"), "release.yml must be UTF-8 without BOM")
        text = raw_bytes.decode("utf-8")
        self.assertNotIn("\r\n", text, "release.yml must use LF line endings")

        # Unified workflow identity and concurrency settings.
        self.assertRegex(text, r"(?m)^name:\s*Release Build Check\s*$")
        self.assertIn("\npermissions: {}\n", text)
        self.assertRegex(
            text,
            r"(?ms)^concurrency:\n  group:\s*release-build-check\n  cancel-in-progress:\s*false\s*$",
        )

        # Triggers ONLY schedule (Monday 00:00 UTC) and bare workflow_dispatch (no inputs/publish).
        on_match = re.search(r"(?ms)^on:\n(.*?)\npermissions:", text)
        self.assertIsNotNone(on_match, "missing top-level `on:` section before `permissions:`")
        on_body = on_match.group(1)
        trigger_keys = re.findall(r"(?m)^  ([a-z0-9_-]+):", on_body)
        self.assertEqual(set(trigger_keys), {"schedule", "workflow_dispatch"})
        self.assertRegex(on_body, r'(?m)^    - cron:\s*["\']0 0 \* \* 1["\']\s*$')
        self.assertRegex(on_body, r"(?m)^  workflow_dispatch:\s*$")
        self.assertNotRegex(on_body, r"(?m)^\s*(inputs|publish|push|pull_request|pull_request_target):")

        # No publish-era primitives anywhere in the workflow.
        self.assertNotIn("contents: write", text)
        self.assertNotIn("download-artifact", text)
        self.assertNotIn("gh release", text)
        self.assertNotIn("RELEASE_PUBLISH", text)
        self.assertNotIn("needs.plan.outputs.release", text)

        # Every `uses:` action must be pinned to a full 40-char SHA and listed in
        # `.github/actions-policy.json`.
        policy = json.loads((REPO_ROOT / ".github/actions-policy.json").read_text(encoding="utf-8"))
        allowed = set(policy["selectedActions"]["patterns_allowed"])
        uses = re.findall(r"uses:\s*([^\s#]+)", text)
        self.assertGreaterEqual(len(uses), 4)
        for ref in uses:
            match = re.fullmatch(r"([A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+)@([0-9a-f]{40})", ref)
            self.assertIsNotNone(match, f"action not pinned to 40-char SHA: {ref}")
            action_name = match.group(1)
            self.assertIn(
                f"{action_name}@*",
                allowed,
                f"action {action_name} is not in .github/actions-policy.json",
            )

        # Split job blocks by 2-space job headers.
        jobs_text = text.split("\njobs:\n", 1)[1]
        job_blocks: dict[str, str] = {}
        parts = re.split(r"(?m)^  ([a-z0-9_-]+):\n", jobs_text)
        for idx in range(1, len(parts), 2):
            job_blocks[parts[idx]] = parts[idx + 1]
        self.assertEqual(set(job_blocks.keys()), {"plan", "idle-audit", "check", "build"})

        # All jobs: restricted to refs/heads/main, read-only permissions (actions: read ONLY on
        # `plan`), checkout disables credential persistence.
        for job_name, block in job_blocks.items():
            with self.subTest(job=job_name):
                self.assertRegex(
                    block, r"(?m)^    if:\s*github\.ref == 'refs/heads/main'(?:\s*$| && )"
                )
                perm_match = re.search(r"(?ms)^    permissions:\n((?:      [a-z0-9_-]+:\s*\S+\n)+)", block)
                self.assertIsNotNone(perm_match, f"{job_name} missing explicit permissions block")
                perms = dict(re.findall(r"(?m)^      ([a-z0-9_-]+):\s*(\S+)\s*$", perm_match.group(1)))
                if job_name == "plan":
                    self.assertEqual(perms, {"contents": "read", "actions": "read"})
                else:
                    self.assertEqual(perms, {"contents": "read"})
                self.assertNotIn(": write", block)
                checkout_steps = [
                    step
                    for step in re.split(r"(?m)^      - ", block)[1:]
                    if "actions/checkout@" in step
                ]
                self.assertGreaterEqual(len(checkout_steps), 1)
                for step in checkout_steps:
                    self.assertIn("persist-credentials: false", step)

        # Runners, job DAG, and Option A HEAD-changed gating.
        self.assertRegex(job_blocks["plan"], r"(?m)^    runs-on:\s*ubuntu-24\.04\s*$")
        self.assertRegex(job_blocks["plan"], r"(?m)^    if:\s*github\.ref == 'refs/heads/main'\s*$")
        self.assertIn("--plan --check-head-changed", job_blocks["plan"])
        self.assertIn("run_heavy: ${{ steps.plan.outputs.run_heavy }}", job_blocks["plan"])

        self.assertRegex(job_blocks["idle-audit"], r"(?m)^    runs-on:\s*ubuntu-24\.04\s*$")
        self.assertRegex(job_blocks["idle-audit"], r"(?m)^    needs:\s*\[plan\]\s*$")
        self.assertRegex(
            job_blocks["idle-audit"],
            r"(?m)^    if:\s*github\.ref == 'refs/heads/main' && needs\.plan\.outputs\.run_heavy != 'true'\s*$",
        )
        self.assertIn("scripts/check_docs.py", job_blocks["idle-audit"])
        self.assertIn("scripts/deps.py --audit", job_blocks["idle-audit"])
        self.assertNotIn("cargo ", job_blocks["idle-audit"])

        self.assertRegex(job_blocks["check"], r"(?m)^    runs-on:\s*windows-2025\s*$")
        self.assertRegex(job_blocks["check"], r"(?m)^    needs:\s*\[plan\]\s*$")
        self.assertRegex(
            job_blocks["check"],
            r"(?m)^    if:\s*github\.ref == 'refs/heads/main' && needs\.plan\.outputs\.run_heavy == 'true'\s*$",
        )
        # Fail-fast OSV audit must run before Rust toolchain installation / clippy / tests.
        check_block = job_blocks["check"]
        self.assertLess(
            check_block.index("scripts/deps.py --audit"),
            check_block.index("rustup toolchain install"),
        )
        self.assertLess(
            check_block.index("scripts/deps.py --audit"),
            check_block.index("cargo clippy"),
        )

        self.assertRegex(job_blocks["build"], r"(?m)^    runs-on:\s*windows-2025\s*$")
        self.assertRegex(job_blocks["build"], r"(?m)^    needs:\s*\[plan,\s*check\]\s*$")
        self.assertRegex(
            job_blocks["build"],
            r"(?m)^    if:\s*github\.ref == 'refs/heads/main' && needs\.plan\.outputs\.run_heavy == 'true'\s*$",
        )

        # Secret UPDATE_SIGNING_KEY_PEM must appear ONLY inside the signing step of `build`.
        self.assertNotIn("UPDATE_SIGNING_KEY_PEM", job_blocks["plan"])
        self.assertNotIn("UPDATE_SIGNING_KEY_PEM", job_blocks["idle-audit"])
        self.assertNotIn("UPDATE_SIGNING_KEY_PEM", job_blocks["check"])
        build_block = job_blocks["build"]
        self.assertRegex(build_block, r"(?m)^    environment:\s*release\s*$")
        self.assertEqual(build_block.count("secrets.UPDATE_SIGNING_KEY_PEM"), 1)
        before_steps, steps_body = build_block.split("    steps:\n", 1)
        self.assertNotIn("UPDATE_SIGNING_KEY_PEM", before_steps)
        build_steps = re.split(r"(?m)^      - ", steps_body)[1:]
        signing_steps = [step for step in build_steps if "UPDATE_SIGNING_KEY_PEM" in step]
        self.assertEqual(len(signing_steps), 1)
        self.assertIn("finally", signing_steps[0])

        # Build retains 7-day artifact upload with strict checks.
        upload_steps = [step for step in build_steps if "actions/upload-artifact@" in step]
        self.assertEqual(len(upload_steps), 1)
        self.assertIn("retention-days: 7", upload_steps[0])
        self.assertIn("if-no-files-found: error", upload_steps[0])
        self.assertIn("overwrite: true", upload_steps[0])


class ReleaseHeavyGateTests(unittest.TestCase):
    def test_workflow_dispatch_always_runs_heavy_without_api_call(self):
        def boom(*_args):
            self.fail("workflow_dispatch must not query workflow runs API")

        run_heavy, reason = release.decide_heavy_run(
            event_name="workflow_dispatch",
            current_sha="a" * 40,
            repo="release-owner/delta",
            fetch_runs=boom,
        )
        self.assertTrue(run_heavy)
        self.assertIn("workflow_dispatch", reason)

    def test_schedule_skips_heavy_only_when_prior_successful_sha_matches(self):
        sha = "1" * 40
        older = "2" * 40

        # Same HEAD SHA -> idle week (skip heavy).
        run_heavy, reason = release.decide_heavy_run(
            event_name="schedule",
            current_sha=sha,
            repo="release-owner/delta",
            current_run_id="999",
            fetch_runs=lambda *_a: {
                "workflow_runs": [
                    {"id": 999, "head_sha": sha, "conclusion": "success"},
                    {"id": 998, "head_sha": sha, "conclusion": "success"},
                ]
            },
        )
        self.assertFalse(run_heavy)
        self.assertIn("unchanged", reason)

        # Different HEAD SHA -> active week (run heavy).
        run_heavy, reason = release.decide_heavy_run(
            event_name="schedule",
            current_sha=sha,
            repo="release-owner/delta",
            current_run_id="999",
            fetch_runs=lambda *_a: {
                "workflow_runs": [
                    {"id": 998, "head_sha": older, "conclusion": "success"},
                ]
            },
        )
        self.assertTrue(run_heavy)
        self.assertIn("changed", reason)

        # Failed run on same SHA is ignored; falls back to older successful SHA -> run heavy.
        run_heavy, _ = release.decide_heavy_run(
            event_name="schedule",
            current_sha=sha,
            repo="release-owner/delta",
            fetch_runs=lambda *_a: {
                "workflow_runs": [
                    {"id": 998, "head_sha": sha, "conclusion": "failure"},
                    {"id": 997, "head_sha": older, "conclusion": "success"},
                ]
            },
        )
        self.assertTrue(run_heavy)

    def test_schedule_fails_open_on_empty_history_api_error_or_malformed_payload(self):
        sha = "a" * 40
        cases = [
            ("empty runs", lambda *_a: {"workflow_runs": []}),
            ("missing head_sha", lambda *_a: {"workflow_runs": [{"id": 1, "conclusion": "success"}]}),
            ("malformed payload", lambda *_a: {"workflow_runs": "not-a-list"}),
            ("network error", lambda *_a: (_ for _ in ()).throw(OSError("timeout"))),
            ("bad json", lambda *_a: (_ for _ in ()).throw(ValueError("bad json"))),
        ]
        for label, fetcher in cases:
            with self.subTest(case=label):
                run_heavy, _ = release.decide_heavy_run(
                    event_name="schedule",
                    current_sha=sha,
                    repo="release-owner/delta",
                    fetch_runs=fetcher,
                )
                self.assertTrue(run_heavy)

        # Missing current_sha also fails open.
        run_heavy, _ = release.decide_heavy_run(
            event_name="schedule",
            current_sha="",
            repo="release-owner/delta",
            fetch_runs=lambda *_a: self.fail("should fail open before API call"),
        )
        self.assertTrue(run_heavy)

    def test_write_github_outputs_includes_run_heavy_fields_when_present(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "out.txt"
            release.write_github_outputs(
                {
                    "release": True,
                    "version": "0.1.2",
                    "tag": "v0.1.2",
                    "previous_tag": "v0.1.1",
                    "commit_count": 3,
                    "reason": "3 commit(s) since v0.1.1",
                    "run_heavy": False,
                    "heavy_reason": "main HEAD unchanged",
                },
                out,
            )
            raw = out.read_bytes()
            self.assertNotIn(b"\r\n", raw)
            text = raw.decode("utf-8")
            self.assertIn("run_heavy=false\n", text)
            self.assertIn("heavy_reason=main HEAD unchanged\n", text)


class CiWorkflowAndPrTemplateContractTests(unittest.TestCase):
    def test_ci_workflow_has_no_event_path_filters_and_enforces_pinning_and_scope(self):
        ci_path = REPO_ROOT / ".github/workflows/ci.yml"
        raw = ci_path.read_bytes()
        self.assertFalse(raw.startswith(b"\xef\xbb\xbf"), "ci.yml must be UTF-8 without BOM")
        text = raw.decode("utf-8")
        self.assertNotIn("\r\n", text, "ci.yml must use LF line endings")

        # Required check `repository-quality` must never be skipped by event-level path filters.
        on_match = re.search(r"(?ms)^on:\n(.*?)\npermissions:", text)
        self.assertIsNotNone(on_match, "missing top-level `on:` section before `permissions:`")
        on_body = on_match.group(1)
        self.assertNotRegex(on_body, r"(?m)^\s*paths(-ignore)?:")

        self.assertIn("repository-quality:", text)
        self.assertNotIn(": write", text)
        self.assertIn("fetch-depth: 0", text)
        self.assertIn("persist-credentials: false", text)
        self.assertIn("quick_gate.py --ci-scope", text)
        self.assertIn("quick_gate.py --prune-ci-target", text)

        policy = json.loads((REPO_ROOT / ".github/actions-policy.json").read_text(encoding="utf-8"))
        allowed = set(policy["selectedActions"]["patterns_allowed"])
        uses = re.findall(r"uses:\s*([^\s#]+)", text)
        self.assertGreaterEqual(len(uses), 2)
        for ref in uses:
            match = re.fullmatch(r"([A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+)@([0-9a-f]{40})", ref)
            self.assertIsNotNone(match, f"ci.yml action not pinned to 40-char SHA: {ref}")
            self.assertIn(f"{match.group(1)}@*", allowed)

    def test_pr_template_uses_plain_bullets_with_no_tasklist_checkboxes(self):
        tpl_path = REPO_ROOT / ".github/PULL_REQUEST_TEMPLATE.md"
        raw = tpl_path.read_bytes()
        self.assertFalse(raw.startswith(b"\xef\xbb\xbf"), "PR template must be UTF-8 without BOM")
        text = raw.decode("utf-8")
        self.assertNotIn("\r\n", text, "PR template must use LF line endings")
        self.assertNotRegex(
            text,
            r"(?m)^\s*-\s*\[[ xX]\]",
            "PR template must not contain Markdown tasklist checkboxes (`- [ ]`)",
        )
        self.assertIn("- 通过：", text)
        self.assertIn("- not-run：", text)
        self.assertIn("不要在 PR 正文里写 `- [ ]`", text)


if __name__ == "__main__":
    unittest.main()
