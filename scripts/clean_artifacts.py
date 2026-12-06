"""Remove rebuildable or superseded local build artifacts, keeping only the newest.

Dry run by default; pass --apply to delete. Only the categories below are ever removed;
everything else under .local/ is listed with its size for a human decision
(docs/dev-rules/local-files-and-references.md#build-artifacts).

  1. target/**/incremental            rustc incremental cache (rebuilt on demand)
  2. target/**/deps & .fingerprint    superseded old Cargo hash artifacts in target/ and
                                      .local/target-packages/ (newest hash per crate stem is
                                      always kept; up to 3 hashes within --stale-deps-days stay)
  3. dist/                            installers: newest per identity (with .package.json)
  4. .local/reports/<stage>/logs-*    gate logs: newest per stage + any cited in tracked docs
  5. .local/reports/m2/packages       M2 portable packages: latest run + fingerprints cited
                                      in tracked docs (archived stage results)
  6. licenses-<uuid>/, stage-*/       packaging scratch directories
  7. .local/reports/m3/packages       build/makensis logs: newest per identity
  8. .local/tmp/*                     temporary files
  --cargo                             also the whole target/ and .local/target-packages/

Uses only the Python 3.12 standard library. Never touches tracked files or workers/.
"""

from __future__ import annotations

import argparse
import json
import math
import os
import re
import shutil
import sys
import zipfile
from pathlib import Path

from _quiet import git_lines

ROOT = Path(__file__).resolve().parent.parent
UUID = r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}"
IDENTITIES = ("delta-dev-test", "delta-test", "delta-dev", "delta")
SEMVER_CORE = re.compile(r"^(\d+)\.(\d+)\.(\d+)$")
CARGO_HASHED_ARTIFACT = re.compile(r"^(?P<stem>.+)-(?P<hash>[0-9a-f]{16})(?:\.(?P<ext>.+))?$")
CARGO_HASHED_DIR = re.compile(r"^(?P<stem>.+)-(?P<hash>[0-9a-f]{16})$")
DEFAULT_STALE_DEPS_DAYS = 7
DEFAULT_KEEP_DEPS_HASHES = 3
SUMMARY_REASONS = ("stale cargo deps", "stale cargo fingerprint")


def is_link_or_junction(path: Path) -> bool:
    return path.is_symlink() or (hasattr(path, "is_junction") and path.is_junction())


def is_safe_target(path: Path, root: Path = ROOT) -> bool:
    """Reject symlinks, directory junctions, ancestors that are links, or paths outside `root`."""
    resolved_root = root.resolve()
    try:
        rel = path.relative_to(root)
    except ValueError:
        try:
            rel = path.relative_to(resolved_root)
        except ValueError:
            return False
    if not rel.parts:
        return False
    current = root
    for part in rel.parts:
        current = current / part
        if is_link_or_junction(current):
            return False
    resolved = path.resolve(strict=False)
    return resolved != resolved_root and resolved.is_relative_to(resolved_root)


def size_of(path: Path) -> int:
    if is_link_or_junction(path):
        return 0
    if path.is_file():
        return path.stat().st_size
    total = 0
    for dirpath, dirnames, filenames in os.walk(path, followlinks=False):
        base = Path(dirpath)
        dirnames[:] = [d for d in dirnames if not is_link_or_junction(base / d)]
        for filename in filenames:
            item = base / filename
            try:
                if not is_link_or_junction(item):
                    total += item.stat().st_size
            except OSError:
                pass
    return total


def human(size: int) -> str:
    value = float(size)
    for unit in ("B", "KiB", "MiB", "GiB"):
        if value < 1024 or unit == "GiB":
            return f"{value:.1f} {unit}" if unit != "B" else f"{int(value)} B"
        value /= 1024
    return f"{size} B"


def tracked_text(root: Path = ROOT) -> str:
    """Tracked Markdown/JSON text, used to keep artifacts that documents still cite."""
    files = git_lines(root, "ls-files", "--", "*.md", "*.json")
    return "\n".join(
        (root / name).read_text(encoding="utf-8", errors="replace")
        for name in files
        if (root / name).is_file()
    )


def identity_of(name: str) -> str | None:
    for identity in IDENTITIES:  # longest first: delta-dev-test before delta-dev/delta
        rest = name.removeprefix(f"{identity}-setup-")
        if rest != name and rest[:1].isdigit():
            return identity
    return None


def installer_sort_key(path: Path, identity: str) -> tuple:
    """Sort key by SemVer 2.0.0 version (release > prerelease) with mtime tiebreak."""
    mtime = path.stat().st_mtime
    stem = path.name.removeprefix(f"{identity}-setup-").removesuffix("-x64.exe")
    without_build = stem.split("+", 1)[0]
    core_str, _, pre_str = without_build.partition("-")
    match = SEMVER_CORE.match(core_str)
    if not match:
        return (0, 0, 0, 0, 0, (), mtime)
    major, minor, patch = (int(part) for part in match.groups())
    if not pre_str:
        return (1, major, minor, patch, 1, (), mtime)
    pre_key = tuple(
        (0, int(seg)) if seg.isdigit() else (1, seg) for seg in pre_str.split(".")
    )
    return (1, major, minor, patch, 0, pre_key, mtime)


def newest(paths: list[Path]) -> Path | None:
    return max(paths, key=lambda p: p.stat().st_mtime, default=None)


def newest_installer(paths: list[Path], identity: str) -> Path | None:
    return max(paths, key=lambda p: installer_sort_key(p, identity), default=None)


def fingerprint_of_package(path: Path) -> str:
    try:
        if path.is_dir():
            manifest = json.loads((path / "package-manifest.json").read_text("utf-8"))
        else:
            with zipfile.ZipFile(path) as archive:
                name = next(n for n in archive.namelist() if n.endswith("package-manifest.json"))
                manifest = json.loads(archive.read(name))
        return str(manifest.get("source_fingerprint", ""))
    except (OSError, ValueError, StopIteration, KeyError, zipfile.BadZipFile):
        return ""


def prune_descendants(
    removals: list[tuple[str, Path]], root: Path = ROOT
) -> list[tuple[str, Path]]:
    """Drop duplicates, unsafe links/paths, and entries already under a scheduled parent dir."""
    safe: list[tuple[str, Path]] = []
    seen: set[Path] = set()
    for reason, path in removals:
        if not is_safe_target(path, root):
            continue
        norm = path.resolve(strict=False)
        if norm in seen:
            continue
        seen.add(norm)
        safe.append((reason, path))

    scheduled_dirs = {
        path.resolve(strict=False)
        for _, path in safe
        if path.is_dir() and not is_link_or_junction(path)
    }
    pruned: list[tuple[str, Path]] = []
    for reason, path in safe:
        norm = path.resolve(strict=False)
        if any(parent in scheduled_dirs for parent in norm.parents):
            continue
        pruned.append((reason, path))
    return pruned


def iter_cargo_profile_dirs(target_root: Path) -> list[Path]:
    """Return non-linked Cargo profile directories (`debug`/`release`) under `target_root`."""
    if not target_root.is_dir() or is_link_or_junction(target_root):
        return []
    profiles: list[Path] = []
    for child in sorted(target_root.iterdir()):
        if not child.is_dir() or is_link_or_junction(child):
            continue
        if child.name in ("debug", "release"):
            profiles.append(child)
            continue
        # Target triple layout such as `<target-root>/x86_64-pc-windows-msvc/release`.
        for sub in sorted(child.iterdir()):
            if sub.is_dir() and not is_link_or_junction(sub) and sub.name in ("debug", "release"):
                profiles.append(sub)
    return profiles


def _unit_bucket(hash_items: list[tuple[str, str, float, Path]]) -> tuple[str, str]:
    """Return `(canonical_crate, unit_kind)` for all `deps/` files sharing one 16-hex hash.

    Cargo writes `lib<crate>-<hash>.rlib`/`.rmeta` alongside `<crate>-<hash>.d` (without `lib`),
    so grouping by hash first keeps `.d` bound to its `.rlib`/`.rmeta` atomically. Deriving the
    canonical crate name by stripping one `lib` prefix from `.rlib`/`.rmeta` stems avoids
    double-stripping crates whose own name starts with `lib` (such as `libc` or `libsqlite3_sys`).
    Separating `rlib`, `rmeta` (clippy/check), `dll` (proc-macro), and `exe` (bin/test) prevents
    `clippy` metadata builds from evicting active `build`/`test` artifacts.
    """
    exts = {ext.lower() for _, ext, _, _ in hash_items if ext}
    stems = sorted({stem for stem, _, _, _ in hash_items})
    lib_stems = sorted(
        {stem for stem, ext, _, _ in hash_items if ext.lower() in {"rlib", "rmeta"}}
    )
    canonical = lib_stems[0].removeprefix("lib") if lib_stems else stems[0]
    if "exe" in exts:
        kind = "exe"
    elif "dll" in exts:
        kind = "dll"
    elif "rlib" in exts:
        kind = "rlib"
    elif "rmeta" in exts:
        kind = "rmeta"
    else:
        kind = "other"
    return canonical, kind


def _parse_non_negative_days(raw: str) -> float:
    try:
        value = float(raw)
    except ValueError as exc:
        raise argparse.ArgumentTypeError(f"invalid days value: {raw!r}") from exc
    if not math.isfinite(value) or value < 0:
        raise argparse.ArgumentTypeError(f"--stale-deps-days must be a finite number >= 0, got {raw!r}")
    return value


def collect_stale_cargo_deps(
    profile_dir: Path,
    *,
    stale_days: float = DEFAULT_STALE_DEPS_DAYS,
    keep_hashes: int = DEFAULT_KEEP_DEPS_HASHES,
) -> list[tuple[str, Path]]:
    """Collect superseded hashed artifacts in `<profile>/deps` and matching `.fingerprint` dirs.

    All files sharing a 16-hex hash (including `lib<crate>-<hash>.rlib` and `<crate>-<hash>.d`)
    are kept or removed atomically. Within each `(canonical_crate, unit_kind)` bucket, the newest
    hash is always kept regardless of age, plus up to `keep_hashes` total hashes whose mtime is
    within `stale_days` of that bucket's newest hash.
    """
    if not math.isfinite(stale_days) or stale_days < 0:
        raise ValueError(f"stale_days must be a finite number >= 0, got {stale_days!r}")

    deps_dir = profile_dir / "deps"
    if not deps_dir.is_dir() or is_link_or_junction(deps_dir):
        return []

    by_hash: dict[str, list[tuple[str, str, float, Path]]] = {}
    for entry in deps_dir.iterdir():
        if is_link_or_junction(entry) or not entry.is_file():
            continue
        match = CARGO_HASHED_ARTIFACT.fullmatch(entry.name)
        if not match:
            continue
        try:
            mtime = entry.stat().st_mtime
        except OSError:
            continue
        by_hash.setdefault(match.group("hash"), []).append(
            (match.group("stem"), match.group("ext") or "", mtime, entry)
        )

    buckets: dict[tuple[str, str], list[tuple[float, str, list[Path]]]] = {}
    for hash_id, items in by_hash.items():
        bucket = _unit_bucket(items)
        unit_mtime = max(mt for _, _, mt, _ in items)
        paths = sorted((path for _, _, _, path in items), key=lambda p: p.name)
        buckets.setdefault(bucket, []).append((unit_mtime, hash_id, paths))

    keep_cap = max(keep_hashes, 1)
    window_seconds = max(stale_days, 0.0) * 86400.0
    kept_hashes: set[str] = set()
    stale_hashes: set[str] = set()
    removals: list[tuple[str, Path]] = []

    for bucket in sorted(buckets):
        ranked = sorted(buckets[bucket], key=lambda item: (item[0], item[1]), reverse=True)
        newest_mtime = ranked[0][0]
        for idx, (unit_mtime, hash_id, paths) in enumerate(ranked):
            if idx == 0 or (idx < keep_cap and (newest_mtime - unit_mtime) <= window_seconds):
                kept_hashes.add(hash_id)
            else:
                stale_hashes.add(hash_id)
                for artifact in paths:
                    removals.append(("stale cargo deps", artifact))

    prunable_hashes = stale_hashes - kept_hashes
    fp_dir = profile_dir / ".fingerprint"
    if prunable_hashes and fp_dir.is_dir() and not is_link_or_junction(fp_dir):
        for entry in sorted(fp_dir.iterdir()):
            if is_link_or_junction(entry) or not entry.is_dir():
                continue
            match = CARGO_HASHED_DIR.fullmatch(entry.name)
            if match and match.group("hash") in prunable_hashes:
                removals.append(("stale cargo fingerprint", entry))

    return removals


def collect(
    include_cargo: bool,
    root: Path = ROOT,
    cited: str | None = None,
    stale_deps_days: float = DEFAULT_STALE_DEPS_DAYS,
    keep_deps_hashes: int = DEFAULT_KEEP_DEPS_HASHES,
) -> tuple[list[tuple[str, Path]], list[Path]]:
    removals: list[tuple[str, Path]] = []
    cited_text = tracked_text(root) if cited is None else cited
    cited_fingerprints = set(re.findall(r"\b[0-9a-f]{64}\b", cited_text))

    target = root / "target"
    target_packages = root / ".local" / "target-packages"
    if include_cargo:
        for path in (target, target_packages):
            if path.exists() and not is_link_or_junction(path):
                removals.append(("cargo build cache", path))
    else:
        for cargo_root in (target, target_packages):
            for profile_dir in iter_cargo_profile_dirs(cargo_root):
                inc_dir = profile_dir / "incremental"
                if inc_dir.is_dir() and not is_link_or_junction(inc_dir):
                    removals.append(("incremental cache", inc_dir))
                removals.extend(
                    collect_stale_cargo_deps(
                        profile_dir,
                        stale_days=stale_deps_days,
                        keep_hashes=keep_deps_hashes,
                    )
                )

    dist = root / "dist"
    if dist.is_dir() and not is_link_or_junction(dist):
        installer_groups: dict[str, list[Path]] = {}
        for path in dist.glob("*-x64.exe"):
            if is_link_or_junction(path):
                continue
            identity = identity_of(path.name)
            if identity:
                installer_groups.setdefault(identity, []).append(path)
        for identity, paths in installer_groups.items():
            keep = newest_installer(paths, identity)
            for path in paths:
                if path != keep:
                    removals.append(("older installer", path))
                    sidecar = path.with_suffix(".package.json")
                    if sidecar.exists() and not is_link_or_junction(sidecar):
                        removals.append(("older installer", sidecar))

    reports = root / ".local" / "reports"
    if reports.is_dir() and not is_link_or_junction(reports):
        for stage in sorted(p for p in reports.iterdir() if p.is_dir() and not is_link_or_junction(p)):
            logs = [p for p in stage.glob("logs-*") if p.is_dir() and not is_link_or_junction(p)]
            keep = newest(logs)
            for path in logs:
                if path != keep and path.name not in cited_text:
                    removals.append(("older gate logs", path))
        for path in sorted(reports.rglob("*")):
            if (
                path.is_dir()
                and not is_link_or_junction(path)
                and (
                    re.fullmatch(rf"licenses-{UUID}", path.name)
                    or re.fullmatch(rf"(\.staging|stage)-.+-{UUID}", path.name)
                )
            ):
                removals.append(("packaging scratch", path))

        portable = reports / "m2" / "packages"
        if portable.is_dir() and not is_link_or_junction(portable):
            latest: set[str] = set()
            index = portable / "package-artifacts.json"
            if index.is_file() and not is_link_or_junction(index):
                text = index.read_text("utf-8", errors="replace")
                latest = set(re.findall(UUID, text))
            # Gate reruns rebuild identical packages: per (product, form, cited fingerprint)
            # keep only the newest; uncited fingerprints keep nothing but the latest run.
            portable_groups: dict[tuple[str, str, str], list[Path]] = {}
            for path in sorted(portable.iterdir()):
                if is_link_or_junction(path):
                    continue
                match = re.search(UUID, path.name)
                if not match or path.name.startswith("licenses-") or match.group(0) in latest:
                    continue
                fingerprint = fingerprint_of_package(path)
                if fingerprint not in cited_fingerprints:
                    removals.append(("superseded M2 portable package", path))
                    continue
                product = "delta-dev" if path.name.startswith("delta-dev-") else "delta"
                form = "dir" if path.is_dir() else "zip"
                portable_groups.setdefault((product, form, fingerprint), []).append(path)
            for paths in portable_groups.values():
                keep = newest(paths)
                removals.extend(
                    ("duplicate M2 portable package", p) for p in paths if p != keep
                )

        m3_packages = reports / "m3" / "packages"
        if m3_packages.is_dir() and not is_link_or_junction(m3_packages):
            log_groups: dict[tuple[str, ...], list[Path]] = {}
            for path in m3_packages.glob("*-log.json"):
                if is_link_or_junction(path):
                    continue
                match = re.match(r"(build|makensis)-(delta(?:-dev)?(?:-test)?)-", path.name)
                if match:
                    log_groups.setdefault(match.groups(), []).append(path)
            for paths in log_groups.values():
                keep = newest(paths)
                removals.extend(("older build log", p) for p in paths if p != keep)

    tmp = root / ".local" / "tmp"
    if tmp.is_dir() and not is_link_or_junction(tmp):
        removals.extend(
            ("temporary", p) for p in sorted(tmp.iterdir()) if not is_link_or_junction(p)
        )

    removals = prune_descendants(removals, root)
    removed = {path.resolve(strict=False) for _, path in removals}
    review: list[Path] = []
    local = root / ".local"
    if local.is_dir() and not is_link_or_junction(local):
        for path in sorted(local.iterdir()):
            if path.resolve(strict=False) not in removed and path.name not in (
                "reports",
                "tmp",
                "target-packages",
                # The pinned NSIS build (scripts/fetch_nsis.py); package-build needs it.
                "tools",
            ):
                review.append(path)
    return removals, review


def remove_path(path: Path, root: Path = ROOT) -> None:
    if not is_safe_target(path, root):
        raise RuntimeError(f"refusing to delete unsafe or linked path: {path}")
    if path.is_dir():
        shutil.rmtree(path)
    else:
        path.unlink()


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--apply", action="store_true", help="delete (default: dry run)")
    parser.add_argument("--cargo", action="store_true", help="also remove target/ entirely")
    parser.add_argument(
        "--stale-deps-days",
        type=_parse_non_negative_days,
        default=DEFAULT_STALE_DEPS_DAYS,
        help=(
            f"keep up to {DEFAULT_KEEP_DEPS_HASHES} recent hashes per crate stem within this "
            f"many days of each stem's newest build (default: {DEFAULT_STALE_DEPS_DAYS}; "
            "newest hash is always kept)"
        ),
    )
    args = parser.parse_args(argv)

    removals, review = collect(args.cargo, stale_deps_days=args.stale_deps_days)
    total = 0
    grouped: dict[tuple[str, Path], list[tuple[Path, int]]] = {}
    action = "remove" if args.apply else "would remove"
    for reason, path in removals:
        size = size_of(path)
        total += size
        if reason in SUMMARY_REASONS:
            grouped.setdefault((reason, path.parent), []).append((path, size))
        else:
            print(f"{action}  {human(size):>10}  {reason}: {path.relative_to(ROOT).as_posix()}")
        if args.apply:
            remove_path(path, ROOT)
    for (reason, parent), entries in sorted(grouped.items(), key=lambda item: (item[0][1], item[0][0])):
        group_size = sum(size for _, size in entries)
        unit = "dirs" if reason == "stale cargo fingerprint" else "files"
        print(
            f"{action}  {human(group_size):>10}  {reason} ({len(entries)} {unit}): "
            f"{parent.relative_to(ROOT).as_posix()}"
        )
    verb = "freed" if args.apply else "would free"
    print(f"{verb} {human(total)} in {len(removals)} item(s)")
    if review:
        print("\nkept for a human decision (not build artifacts of the current stage):")
        for path in review:
            print(f"  {human(size_of(path)):>10}  {path.relative_to(ROOT).as_posix()}")
    if not args.apply and removals:
        print("\nrun with --apply to delete")
    return 0


if __name__ == "__main__":
    sys.exit(main())
