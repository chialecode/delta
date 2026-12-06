"""Everyday tier of the gate (the person's decision of 2026-11-14): about five minutes.

After a change inside a stage, after A's fixes, rework and in-stage additions, run this instead of
the full `verify-stage` runs; those run once, when B hands over a whole stage
(docs/dev-rules/quality-gates.md#gate-tiers). Steps, quiet and at below-normal priority (D-25):
docs check, `git diff --check`, `cargo fmt --check`, Python script unit tests when scripts/
workflow/governance files changed, clippy on the crates changed since HEAD (or `--base <ref>`,
plus workspace reverse dependents), and their tests (`--workspace` when shared files changed,
when multi-crate dev-feature unification applies, or with --all). It writes no evidence.
Standard library only. Run from the repository root:
  python scripts/quick_gate.py [--all | --base <ref>]
  python scripts/quick_gate.py --ci-scope [--base <sha>]
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import time
import tomllib
from pathlib import Path

from _quiet import git_lines, run_quiet

ROOT = Path(__file__).resolve().parents[1]
BUDGET_SECONDS = 300
STEP_TIMEOUT_SECONDS = 600
# Changes here reach every crate, so they are tested across the workspace.
SHARED = (
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "clippy.toml",
    "tests/fixtures/",
    "LICENSE",
    "THIRD-PARTY-NOTICES.txt",
)
ICON_PATHS = (
    "scripts/generate_icon.py",
    "scripts/test_generate_icon.py",
    "crates/delta-desktop/assets/icon",
)
DOCS_ONLY_EXACT: set[str] = set()
DOCS_ONLY_PREFIXES = (
    ".github/ISSUE_TEMPLATE/",
)
SCRIPTS_ONLY_EXACT = {
    ".github/PULL_REQUEST_TEMPLATE.md",
    ".github/workflows/release.yml",
    ".github/actions-policy.json",
    ".github/dependabot.yml",
    ".github/repository-settings.json",
}
SCRIPTS_ONLY_PREFIXES = (
    "scripts/",
    ".githooks/",
    ".github/rulesets/",
)
ZERO_SHA = "0" * 40
WORKSPACE_ARTIFACT_RE = re.compile(
    r"^(?P<stem>(?:lib)?delta(?:_[a-z0-9]+)?)-(?P<hash>[0-9a-f]{16})\.(?P<ext>.+)$"
)


def changed_files(root: Path = ROOT) -> list[str]:
    """Return tracked diffs (including deletions) and untracked files relative to `root`."""
    names = git_lines(root, "diff", "--name-only", "HEAD") + git_lines(
        root, "ls-files", "--others", "--exclude-standard"
    )
    return sorted({name.replace("\\", "/") for name in names if name.strip()})


def changed_files_since_base(base: str, root: Path = ROOT) -> list[str] | None:
    """Return committed diffs since `merge-base(base, HEAD)` plus working-tree changes.

    Returns `None` when `base` or its merge-base cannot be resolved so callers can fail open.
    """
    try:
        merge_base_lines = git_lines(root, "merge-base", base, "HEAD")
    except (RuntimeError, subprocess.TimeoutExpired):
        return None
    if not merge_base_lines:
        return None
    merge_base = merge_base_lines[0].strip()
    if not merge_base:
        return None
    try:
        committed = git_lines(root, "diff", "--name-only", merge_base, "HEAD")
        working = changed_files(root)
    except (RuntimeError, subprocess.TimeoutExpired):
        return None
    return sorted({name.replace("\\", "/") for name in (*committed, *working) if name.strip()})


def _dependency_names(table: dict) -> set[str]:
    names: set[str] = set()
    for section in ("dependencies", "dev-dependencies", "build-dependencies"):
        deps = table.get(section)
        if not isinstance(deps, dict):
            continue
        for alias, spec in deps.items():
            if isinstance(spec, dict) and isinstance(spec.get("package"), str):
                names.add(spec["package"])
            else:
                names.add(alias)
    return names


def _has_dev_feature_widening(table: dict) -> bool:
    """Whether a crate's `[dev-dependencies]` enables extra features that widen workspace unification."""
    deps = table.get("dev-dependencies")
    if not isinstance(deps, dict):
        return False
    for spec in deps.values():
        if isinstance(spec, dict) and spec.get("features"):
            return True
    return False


def workspace_graph(
    root: Path = ROOT,
) -> tuple[dict[str, str], dict[str, set[str]], set[str]]:
    """Return `(member_dir -> package_name, package_name -> reverse_dependents, dev_widening_pkgs)`."""
    manifest_path = root / "Cargo.toml"
    if not manifest_path.is_file():
        return {}, {}, set()
    root_manifest = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
    members = root_manifest.get("workspace", {}).get("members", [])
    dir_to_pkg: dict[str, str] = {}
    raw_deps: dict[str, set[str]] = {}
    dev_widening: set[str] = set()
    for member in members:
        member_posix = str(member).replace("\\", "/").strip("/")
        cargo_toml = root / member_posix / "Cargo.toml"
        if not cargo_toml.is_file():
            continue
        data = tomllib.loads(cargo_toml.read_text(encoding="utf-8"))
        pkg_name = data.get("package", {}).get("name")
        if not isinstance(pkg_name, str) or not pkg_name:
            continue
        dir_to_pkg[member_posix] = pkg_name
        if _has_dev_feature_widening(data):
            dev_widening.add(pkg_name)
        deps = _dependency_names(data)
        target_table = data.get("target")
        if isinstance(target_table, dict):
            for cfg_table in target_table.values():
                if isinstance(cfg_table, dict):
                    deps |= _dependency_names(cfg_table)
        raw_deps[pkg_name] = deps

    workspace_pkgs = set(dir_to_pkg.values())
    reverse_deps: dict[str, set[str]] = {pkg: set() for pkg in workspace_pkgs}
    for pkg, deps in raw_deps.items():
        for dep in deps & workspace_pkgs:
            if dep != pkg:
                reverse_deps[dep].add(pkg)
    return dir_to_pkg, reverse_deps, dev_widening


def crate_scope(files: list[str], everything: bool, root: Path = ROOT) -> list[str]:
    """Cargo arguments selecting changed crates and reverse dependents; empty if no Rust changed."""
    if everything or any(name == s or name.startswith(s) for name in files for s in SHARED):
        return ["--workspace"]

    dir_to_pkg, reverse_deps, dev_widening = workspace_graph(root)
    if not dir_to_pkg:
        return ["--workspace"] if any(name.startswith("crates/") for name in files) else []

    direct: set[str] = set()
    for name in files:
        matched = False
        for member_dir, pkg_name in dir_to_pkg.items():
            if name == member_dir or name.startswith(member_dir + "/"):
                direct.add(pkg_name)
                matched = True
                break
        if not matched and name.startswith("crates/") and name.count("/") >= 2:
            # Unknown or deleted crate layout under crates/: run full workspace to be safe.
            return ["--workspace"]

    if not direct:
        return []

    affected: set[str] = set(direct)
    queue = list(direct)
    while queue:
        current = queue.pop()
        for dependent in reverse_deps.get(current, ()):
            if dependent not in affected:
                affected.add(dependent)
                queue.append(dependent)

    # Collapse to `--workspace` when every crate is affected or when the workspace has a
    # feature-widening member (such as delta-desktop -> gpui-kit/test-support) and the selected
    # subset is not solely that single widening crate:
    # - Selecting a leaf crate without the widening crate (e.g. `-p delta-cli`) drops transitive
    #   feature unification and forces a full-workspace recompile + duplicate `target/debug/deps`.
    # - Selecting a multi-crate subset containing the widening crate risks `-p` vs `--workspace`
    #   feature-unification churn.
    # Editing only the single widening crate itself (`affected == dev_widening`) stays `-p <crate>`,
    # since it already activates the unified feature set while skipping unrelated tests.
    if affected == set(dir_to_pkg.values()) or (
        dev_widening and not (len(affected) == 1 and affected == dev_widening)
    ):
        return ["--workspace"]
    args: list[str] = []
    for crate in sorted(affected):
        args += ["-p", crate]
    return args


def scripts_changed(files: list[str], everything: bool) -> bool:
    """Whether Python script unit tests should run."""
    if everything:
        return True
    for name in files:
        if name.startswith("scripts/") and name.endswith((".py", ".json")):
            return True
        if name in {
            ".github/workflows/ci.yml",
            ".github/workflows/release.yml",
            ".github/actions-policy.json",
            ".github/PULL_REQUEST_TEMPLATE.md",
        }:
            return True
        if name in {"LICENSE", "THIRD-PARTY-NOTICES.txt"}:
            return True
        if any(name == p or name.startswith(p) for p in ICON_PATHS):
            return True
    return False


def icon_tests_needed(files: list[str], everything: bool) -> bool:
    """Whether `scripts/test_generate_icon.py` should be included in script unit tests."""
    if everything:
        return True
    return any(name == p or name.startswith(p) for name in files for p in ICON_PATHS)


def script_test_modules(files: list[str], everything: bool, root: Path = ROOT) -> list[str]:
    """Return sorted `test_*` module names under `scripts/` to execute."""
    scripts_dir = root / "scripts"
    modules = sorted(p.stem for p in scripts_dir.glob("test_*.py"))
    if not icon_tests_needed(files, everything):
        modules = [m for m in modules if m != "test_generate_icon"]
    return modules


def _is_docs_only_path(path: str) -> bool:
    if path in SCRIPTS_ONLY_EXACT or any(path.startswith(prefix) for prefix in SCRIPTS_ONLY_PREFIXES):
        return False
    if path in DOCS_ONLY_EXACT:
        return True
    if any(path.startswith(prefix) for prefix in DOCS_ONLY_PREFIXES):
        return True
    if path.endswith(".md"):
        return True
    if path == "docs/governance/document-registry.json":
        return True
    return False


def _is_scripts_only_path(path: str) -> bool:
    if path in SCRIPTS_ONLY_EXACT:
        return True
    return any(path.startswith(prefix) for prefix in SCRIPTS_ONLY_PREFIXES)


def classify_ci_scope(files: list[str] | None) -> dict[str, object]:
    """Classify changed files for in-job `ci.yml` step gating (fail-open on None or unknown files).

    Returns `{run_scripts: bool, run_rust: bool, run_icon_tests: bool, reason: str}`.
    """
    if files is None:
        return {
            "run_scripts": True,
            "run_rust": True,
            "run_icon_tests": True,
            "reason": "base diff unavailable (fail-open)",
        }
    if not files:
        return {
            "run_scripts": False,
            "run_rust": False,
            "run_icon_tests": False,
            "reason": "no changed files",
        }
    run_scripts = False
    run_rust = False
    for raw in files:
        path = raw.replace("\\", "/").strip()
        if not path:
            continue
        if _is_docs_only_path(path):
            continue
        if _is_scripts_only_path(path):
            run_scripts = True
            continue
        # Any Rust source, Cargo manifest/lock, fixture, LICENSE/THIRD-PARTY-NOTICES,
        # `.github/workflows/ci.yml`, `docs/delivery/*.json`, or unrecognized path runs full Rust+scripts.
        run_scripts = True
        run_rust = True
        break

    run_icon = run_scripts and icon_tests_needed(files, everything=False)
    if not run_scripts and not run_rust:
        reason = "docs/template-only diff"
    elif run_scripts and not run_rust:
        reason = "scripts/workflow-only diff"
    else:
        reason = "rust/shared/code diff"
    return {
        "run_scripts": run_scripts,
        "run_rust": run_rust,
        "run_icon_tests": run_icon,
        "reason": reason,
    }


def compute_ci_scope(base: str | None, head: str = "HEAD", root: Path = ROOT) -> dict[str, object]:
    """Resolve changed files between `merge-base(base, head)` and `head` and classify CI scope (fail-open)."""
    cleaned_base = (base or "").strip()
    if not cleaned_base or cleaned_base == ZERO_SHA:
        return classify_ci_scope(None)
    try:
        # Verify base commit exists locally and diff from merge-base to head.
        git_lines(root, "rev-parse", "--verify", f"{cleaned_base}^{{commit}}")
        merge_base_lines = git_lines(root, "merge-base", cleaned_base, head)
        if not merge_base_lines or not merge_base_lines[0].strip():
            return classify_ci_scope(None)
        files = git_lines(root, "diff", "--name-only", merge_base_lines[0].strip(), head)
    except (RuntimeError, subprocess.TimeoutExpired):
        return classify_ci_scope(None)
    return classify_ci_scope(files)


def prune_ci_target(target_debug_dir: Path, keep_per_group: int = 3) -> int:
    """Prune stale duplicate workspace artifacts from `target/debug/deps` before saving CI cache.

    Keeps the `keep_per_group` newest files for each `(workspace_stem, ext)` pair so active
    clippy/lib/bin/test outputs stay warm while older duplicate hashes do not bloat rolling caches.
    Returns the number of removed files/directories.
    """
    removed = 0
    inc_dir = target_debug_dir / "incremental"
    if inc_dir.is_dir():
        shutil.rmtree(inc_dir, ignore_errors=True)
        removed += 1

    deps_dir = target_debug_dir / "deps"
    if not deps_dir.is_dir():
        return removed

    groups: dict[tuple[str, str], list[tuple[float, Path]]] = {}
    for entry in deps_dir.iterdir():
        if not entry.is_file():
            continue
        match = WORKSPACE_ARTIFACT_RE.fullmatch(entry.name)
        if match is None:
            continue
        key = (match.group("stem"), match.group("ext"))
        try:
            mtime = entry.stat().st_mtime
        except OSError:
            continue
        groups.setdefault(key, []).append((mtime, entry))

    keep = max(keep_per_group, 1)
    for items in groups.values():
        if len(items) <= keep:
            continue
        items.sort(key=lambda pair: (pair[0], pair[1].name), reverse=True)
        for _, stale in items[keep:]:
            try:
                stale.unlink()
                removed += 1
            except OSError:
                pass
    return removed


def write_ci_scope_outputs(scope: dict[str, object], output_path: Path) -> None:
    lines = [
        f"run_scripts={'true' if scope['run_scripts'] else 'false'}",
        f"run_rust={'true' if scope['run_rust'] else 'false'}",
        f"run_icon_tests={'true' if scope['run_icon_tests'] else 'false'}",
        f"reason={scope['reason']}",
    ]
    with open(output_path, "a", encoding="utf-8", newline="\n") as handle:
        handle.write("\n".join(lines) + "\n")


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--all",
        action="store_true",
        help="lint and test the full workspace and all Python script unit tests",
    )
    parser.add_argument(
        "--base",
        help="git ref/SHA to diff against (uses merge-base with HEAD plus working tree; falls back to --all if unavailable)",
    )
    parser.add_argument(
        "--ci-scope",
        action="store_true",
        help="classify changed files between --base and HEAD for CI step gating and exit",
    )
    parser.add_argument(
        "--prune-ci-target",
        action="store_true",
        help="prune stale duplicate workspace artifacts from target/debug/deps before CI cache save",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    if args.ci_scope:
        ci = compute_ci_scope(args.base, root=ROOT)
        gh_out = os.environ.get("GITHUB_OUTPUT", "").strip()
        if gh_out:
            write_ci_scope_outputs(ci, Path(gh_out))
        print(json.dumps(ci))
        return 0
    if args.prune_ci_target:
        removed = prune_ci_target(ROOT / "target" / "debug")
        print(json.dumps({"pruned": removed}))
        return 0

    everything = args.all
    started = time.monotonic()
    steps: list[dict] = []

    def run(name: str, command: list[str]) -> bool:
        at = time.monotonic()
        print(f"[quick] {name} ...", flush=True)
        try:
            code = run_quiet(
                command,
                cwd=ROOT,
                timeout=STEP_TIMEOUT_SECONDS,
                capture=False,
                check=False,
            ).returncode
        except subprocess.TimeoutExpired:
            seconds = round(time.monotonic() - at)
            steps.append({"name": name, "ok": False, "seconds": seconds, "timedOut": True})
            print(f"[quick] {name}: timed out after {seconds} s", flush=True)
            return False
        seconds = round(time.monotonic() - at)
        steps.append({"name": name, "ok": code == 0, "seconds": seconds})
        print(
            f"[quick] {name}: {'passed' if code == 0 else f'failed (exit {code})'} ({seconds} s)",
            flush=True,
        )
        return code == 0

    def finish(ok: bool) -> int:
        seconds = round(time.monotonic() - started)
        print(
            json.dumps(
                {
                    "status": "passed" if ok else "failed",
                    "check": "quick-gate",
                    "seconds": seconds,
                    "budgetSeconds": BUDGET_SECONDS,
                    "overBudget": seconds > BUDGET_SECONDS,
                    "steps": steps,
                }
            )
        )
        if seconds > BUDGET_SECONDS:
            print(f"[quick] took {seconds} s, over the {BUDGET_SECONDS} s budget")
        return 0 if ok else 1

    try:
        if everything:
            files: list[str] = []
        elif args.base:
            base_files = changed_files_since_base(args.base, ROOT)
            if base_files is None:
                print(
                    f"[quick] cannot resolve merge-base with {args.base!r}; falling back to --all",
                    flush=True,
                )
                everything = True
                files = []
            else:
                files = base_files
        else:
            files = changed_files(ROOT)
    except (RuntimeError, subprocess.TimeoutExpired) as exc:
        print(f"[quick] failed to detect changed files: {exc}", file=sys.stderr)
        return finish(False)

    scope = crate_scope(files, everything, ROOT)
    run_py_tests = scripts_changed(files, everything)

    for name, command in (
        ("docs", [sys.executable, "-B", "scripts/check_docs.py"]),
        ("git diff --check", ["git", "diff", "--check", "HEAD"]),
        ("cargo fmt --check", ["cargo", "fmt", "--all", "--check"]),
    ):
        if not run(name, command):
            return finish(False)

    if run_py_tests:
        py_modules = script_test_modules(files, everything, ROOT)
        if py_modules:
            py_cmd = (
                [sys.executable, "-B", "-m", "unittest", "discover", "-s", "scripts", "-p", "test_*.py"]
                if icon_tests_needed(files, everything)
                else [
                    sys.executable,
                    "-B",
                    "-c",
                    "import sys, unittest; sys.path.insert(0, 'scripts'); "
                    "suite = unittest.defaultTestLoader.loadTestsFromNames(sys.argv[1:]); "
                    "sys.exit(0 if unittest.TextTestRunner(verbosity=1).run(suite).wasSuccessful() else 1)",
                    *py_modules,
                ]
            )
            if not run("scripts unittest", py_cmd):
                return finish(False)

    if not scope:
        base_label = f"base {args.base}" if args.base else "HEAD"
        print(f"[quick] no Rust changes since {base_label}: clippy and tests skipped", flush=True)
        return finish(True)
    shown = " ".join(scope)
    if not run(
        f"clippy {shown}",
        ["cargo", "clippy", *scope, "--all-targets", "--locked", "--", "-D", "warnings"],
    ):
        return finish(False)
    return finish(run(f"tests {shown}", ["cargo", "test", *scope, "--locked"]))


if __name__ == "__main__":
    sys.exit(main())
