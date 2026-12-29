"""Dependency-free Gen-2 documentation, traceability, freshness, and hygiene gate for DELTA.

Run from any directory. --root supports isolated negative-fixture verification.
This is deliberately not a full Markdown parser or a product acceptance runner.
"""

from __future__ import annotations

import argparse
from collections import Counter
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tomllib
from urllib.parse import unquote, urlsplit


EXCLUDED = {
    ".git", ".local", ".venv", "node_modules", "target", "dist", "build",
    "vendor", "third-party", "__pycache__", ".pytest_cache", ".worktrees",
    "workers",
}
SCANNED_SUFFIXES = {".md", ".json", ".toml", ".yml", ".yaml", ".py", ".rs", ".ps1", ".sh", ".txt"}
REQ_FILE = "docs/requirements/product-requirements.md"
AC_FILE = "docs/engineering/delivery-plan.md"
RETIRED_REGISTRY_FILE = "docs/governance/document-registry.json"
REQUIRED_ROOT_FILES = (
    "README.md",
    "README.en.md",
    "CHANGELOG.md",
    "AGENTS.md",
    "CLAUDE.md",
    "CONTRIBUTING.md",
    "DESIGN.md",
    "REVIEW.md",
    "SECURITY.md",
    "LESSONS.md",
    "LICENSE",
    "THIRD-PARTY-NOTICES.txt",
)
REQUIRED_DOCS_FILES = (
    "docs/README.md",
    "docs/project-baseline.md",
    "docs/governance/documentation-policy.md",
    REQ_FILE,
    AC_FILE,
    "docs/delivery/traceability.json",
)
ALLOWED_DOCS_SUBDIRS = frozenset({
    "assets",
    "decisions",
    "delivery",
    "design",
    "design-rules",
    "dev-rules",
    "engineering",
    "evidence",
    "governance",
    "guides",
    "product-rules",
    "reference",
    "requirements",
    "templates",
})
STAGES = {"M1": 1, "M2": 2, "M3": 3, "M4": 4, "M5": 5, "M6": 6, "M7": 7}
STAGE_CASES_RE = re.compile(r"^docs/delivery/(m[1-7])-stage-cases\.json$")
RUST_VERSION_MENTION_RE = re.compile(r"(?i)\bRust(?:[- ]|\s+`)(\d+\.\d+\.\d+)")
RUST_SCHEMA_CONST_RE = re.compile(
    r"\bpub\s+const\s+([A-Z][A-Z0-9_]*SCHEMA_VERSION)\s*:\s*u\d+\s*=\s*(\d+)\s*;"
)
BACKUP_SCHEMA_PROSE_RE = re.compile(
    r"(?i)(?:backup(?:\s+manifest)?\s+schema\s+`?v|备份(?:清单)?\s*Schema\s*`?v)(\d+)"
)
GHOST_DEP_RE = re.compile(r"\b(gpui(?:-kit)?|delta-model|delta-core)\b", re.I)
NEGATION_CUE_RE = re.compile(
    r"(?:放弃|废弃|移除|剥离|不再|已退役|旧|前身|取代|替代|未引入|无\s*gpui|"
    r"\b(?:retired|dropped|replaced|removed|legacy|former|prior|abandoned|"
    r"no longer|without|not used|stripped)\b)",
    re.I,
)
ACTIVE_STACK_HEADING_RE = re.compile(
    r"(?:现行已验证核心技术栈|已实现技术栈|verified active stack|active stack)",
    re.I,
)
H2_HEADING_RE = re.compile(r"^##[ \t]+(.+?)\s*#*\s*$", re.M)
DOCS_ASSET_REF_RE = re.compile(
    r"""(?:!\[[^\]\n]*\]\(\s*<?|(?:src|srcset)\s*=\s*["'])(docs/assets/[^"'\s)>]+)""",
    re.I,
)
INLINE_LINK_RE = re.compile(r"(?<!!)\[([^\]\n]+)\]\((<[^>]+>|[^\s)]+)(?:\s+\"[^\"]*\")?\)")
CJK_CHAR_RE = re.compile(r"[\u4e00-\u9fff]")
DRIVE_PATH_RE = re.compile(r"(?<![A-Za-z0-9])[A-Za-z]:[\\/]")
FORBIDDEN_FILE_PATTERNS = (
    re.compile(r"(?:^|/)\.env(?:\.(?!example$)[^/]+)?$", re.I),
    re.compile(r"\.(?:sqlite|sqlite3|db|wal|shm|pem|key|p12|pfx)$", re.I),
    re.compile(r"(?:^|/)id_(?:rsa|ed25519|ecdsa|dsa)(?:\.pub)?$", re.I),
)
SECRET_PATTERNS = (
    ("private key block", re.compile(r"-----BEGIN (?:RSA |EC |OPENSSH |DSA )?PRIVATE KEY-----")),
    ("OpenAI-style secret key", re.compile(r"\bsk-[A-Za-z0-9]{20,}\b")),
    ("GitHub token", re.compile(r"\b(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,})\b")),
    ("AWS access key", re.compile(r"\bAKIA[0-9A-Z]{16}\b")),
    ("credential-embedded URL", re.compile(r"https?://[^/\s:@\"'`]+:[^/\s@\"'`]+@[^/\s\"'`]+")),
    ("Unix home path", re.compile(r"(?<![A-Za-z0-9._/-])/(?:Users|home)/[A-Za-z0-9._-]+/")),
)
TEXT_FILENAMES = {".editorconfig", ".gitattributes", ".gitignore", "CODEOWNERS"}
TEXT_DIRS = {".githooks"}
REF_HEADING_RE = re.compile(r"^#{2,4}[ \t]+([A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+)[ \t]*$", re.M)
EXTERNAL_URL_STRIP_RE = re.compile(
    r"https?://(?!(?:www\.)?github\.com/example-owner/)[^\s\"'<>`)]+", re.I
)
PLAIN_ALPHA_NAME_RE = re.compile(r"[A-Za-z]+")


def _build_strict_repo_pattern(cleaned: str) -> re.Pattern[str]:
    """Build exact word-boundary pattern for reference-index, reference/*, and distinctive sibling names."""
    if "/" in cleaned:
        return re.compile(
            rf"(?<![A-Za-z0-9_.-]){re.escape(cleaned)}(?![A-Za-z0-9_-]|\.[A-Za-z0-9])",
            re.I,
        )
    return re.compile(
        rf"(?<![A-Za-z0-9_.-]){re.escape(cleaned)}(?![A-Za-z0-9_(-]|\.[A-Za-z0-9])",
        re.I,
    )


def _build_sibling_context_pattern(cleaned: str) -> re.Pattern[str]:
    """Build context-aware linear-time pattern for single plain-alpha sibling repo names."""
    esc = re.escape(cleaned)
    trailing = r"(?![A-Za-z0-9_-]|\.[A-Za-z0-9])"
    open_zh = r"(?:\*\*|[《「『\"'`（(\u201c\u2018])"
    close_zh = r"(?:\*\*|[》」』\"'`）)\u201d\u2019])"
    open_en = r"(?:\*\*|[`\"'(\u201c\u2018])"
    close_en = r"(?:\*\*|[`\"'\u201d\u2019])"
    branches = (
        rf"(?<![A-Za-z0-9_.-])(?:(?:github|gitlab|gitee)\.com|bitbucket\.org|codeberg\.org)"
        rf"[/:][A-Za-z0-9_.-]+/{esc}(?:\.git)?{trailing}",
        rf"(?<![A-Za-z0-9_.-])(?:example-owner/{esc}(?:\.git)?|(?:[A-Za-z0-9_.-]+/)?{esc}\.git){trailing}",
        rf"(?<![A-Za-z0-9_.-])(?:\.\.?[\\/]|(?:projects?|repos?|workspace)[\\/]){esc}(?:\.git)?{trailing}",
        rf"(?:参考(?:项目|仓库|软件|应用|工具|实现|了)?|同级(?:项目|仓库|目录)?|本机(?:项目|仓库)?|"
        rf"隔壁(?:项目|仓库)?|借鉴了?|仿照了?|抄自|来自|类似|对标|(?:桌面|本地)应用|软件|项目|仓库)"
        rf"[ \t]*(?:[:：][ \t]*)?(?:{open_zh}[ \t]*)?{esc}{trailing}",
        rf"(?<![A-Za-z0-9_.-]){esc}(?:{close_zh})?[ \t]*(?:[（(][ \t]*)?"
        rf"(?:(?:的[ \t]*)?(?:(?:同级|参考|本机|隔壁)[ \t]*)?"
        rf"(?:项目|仓库|软件|应用(?!到|于|至|在|了)|客户端|桌面端|服务端|代码库|源码|工程)|同级|参考)",
        rf"[《「『][ \t]*{esc}[ \t]*[》」』]",
        rf"\b(?:sibling[ \t]+(?:repo(?:sitory)?|project|app|codebase)|"
        rf"reference[ \t]+(?:repo(?:sitory)?|project|app|codebase)|"
        rf"(?:repo(?:sitory)?|project|app|software|codebase)[ \t]+(?:named|called)|"
        rf"from[ \t]+(?:repo(?:sitory)?|project|app|codebase))"
        rf"(?::[ \t]*|[ \t]+)(?:{open_en})?{esc}{trailing}",
        rf"(?<![A-Za-z0-9_.-]){esc}(?:{close_en})?(?:['\u2019]s)?"
        rf"(?:[ \t]+(?:[（(][ \t]*)?|（[ \t]*)(?:(?:sibling|reference)[ \t]+)?"
        rf"(?:repo(?:sitory)?|project|codebase|app|software|client)\b",
    )
    return re.compile("|".join(branches), re.I)


def _is_sibling_reference_bucket(child: Path, sibling_dirs_lower: set[str]) -> bool:
    if (child / ".git").exists():
        return False
    if child.name.lower() in sibling_dirs_lower:
        return True
    if (child / "PROPOSALS.md").is_file():
        return True
    try:
        return next(child.iterdir(), None) is None
    except OSError:
        return False


def _clean_git_env() -> dict[str, str]:
    """Return environment without GIT_* repo-override variables injected by git hooks."""
    drop = {
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_PREFIX",
    }
    return {k: v for k, v in os.environ.items() if k not in drop}


def _resolve_git_common_repo_root(root: Path) -> Path | None:
    """Return the main repository root when ``root`` is a linked git worktree."""
    dot_git = root / ".git"
    if not dot_git.exists():
        return None
    try:
        proc = subprocess.run(
            ["git", "-C", str(root), "rev-parse", "--git-common-dir"],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            env=_clean_git_env(),
            creationflags=subprocess.CREATE_NO_WINDOW if sys.platform == "win32" else 0,
            check=False,
        )
    except OSError:
        return None
    if proc.returncode != 0:
        return None
    raw = proc.stdout.strip()
    if not raw:
        return None
    common_dir = Path(raw)
    if not common_dir.is_absolute():
        common_dir = (root / common_dir).resolve()
    else:
        common_dir = common_dir.resolve()
    if common_dir.name != ".git":
        return None
    repo_root = common_dir.parent
    if not repo_root.is_dir() or repo_root == root.resolve():
        return None
    return repo_root


def find_reference_index_file(
    root: Path,
    ref_dir_override: str | None,
    *,
    common_repo_root: Path | None = None,
) -> Path | None:
    """Locate external reference index file via --ref-dir, DELTA_REFERENCE_DIR, or ancestor scan."""
    candidates = ("README.md", "INDEX.md", "REFERENCE.md")

    def probe_dir(directory: Path) -> Path | None:
        if not directory.is_dir():
            return None
        for name in candidates:
            candidate = directory / name
            if candidate.is_file():
                return candidate
        return None

    if ref_dir_override is not None and ref_dir_override.strip():
        return probe_dir(Path(ref_dir_override.strip()))

    # Linked worktrees share the same research catalog and source snapshots.
    common = subprocess.run(
        ["git", "-C", str(root), "rev-parse", "--path-format=absolute", "--git-common-dir"],
        capture_output=True, text=True, encoding="utf-8", check=False,
    )
    if common.returncode == 0:
        local_index = probe_dir(Path(common.stdout.strip()) / "local" / "research")
        if local_index is not None:
            return local_index

    env_dir = os.environ.get("DELTA_REFERENCE_DIR", "").strip()
    if env_dir:
        return probe_dir(Path(env_dir))

    repo_names: list[str] = [root.name]
    search_parents: list[Path] = [root.parent]
    if common_repo_root is not None:
        if common_repo_root.name not in repo_names:
            repo_names.append(common_repo_root.name)
        if common_repo_root.parent not in search_parents:
            search_parents.append(common_repo_root.parent)

    for start_parent in search_parents:
        cur = start_parent
        for _ in range(6):
            for repo_name in repo_names:
                found = probe_dir(cur / "reference" / repo_name)
                if found is not None:
                    return found
            if cur.parent == cur:
                break
            cur = cur.parent
    return None


def load_forbidden_repo_terms(
    root: Path,
    ref_dir_override: str | None = None,
) -> tuple[list[tuple[str, re.Pattern[str], bool]], str]:
    """Load reference-index and sibling project names dynamically without hardcoding any names."""
    common_repo_root = _resolve_git_common_repo_root(root)
    self_names_lower: set[str] = {root.name.lower()}
    if common_repo_root is not None:
        self_names_lower.add(common_repo_root.name.lower())
    seen: set[str] = set()
    entries: list[tuple[str, re.Pattern[str], bool]] = []

    def add_term(term: str, *, strip_urls: bool, context_only: bool = False) -> None:
        cleaned = term.strip()
        key = cleaned.lower()
        if (
            not cleaned
            or key in self_names_lower
            or any(key == f"example-owner/{name}" for name in self_names_lower)
            or key in seen
        ):
            return
        seen.add(key)
        pat = _build_sibling_context_pattern(cleaned) if context_only else _build_strict_repo_pattern(cleaned)
        entries.append((cleaned, pat, strip_urls))

    explicit_ref_dir: Path | None = None
    if ref_dir_override is not None and ref_dir_override.strip():
        explicit_ref_dir = Path(ref_dir_override.strip())
    else:
        env_dir = os.environ.get("DELTA_REFERENCE_DIR", "").strip()
        if env_dir:
            explicit_ref_dir = Path(env_dir)
    explicit_override = explicit_ref_dir is not None

    ref_index = find_reference_index_file(root, ref_dir_override, common_repo_root=common_repo_root)
    ref_count = 0
    if ref_index is not None:
        try:
            raw = ref_index.read_text(encoding="utf-8-sig")
            for full in REF_HEADING_RE.findall(raw):
                before = len(entries)
                add_term(full, strip_urls=False)
                _, _, repo_part = full.partition("/")
                if len(repo_part) >= 5:
                    add_term(repo_part, strip_urls=False)
                ref_count += len(entries) - before
        except OSError:
            pass

    ref_entry_dir = (
        ref_index.parent
        if ref_index is not None
        else (explicit_ref_dir if explicit_ref_dir is not None and explicit_ref_dir.is_dir() else None)
    )
    if ref_entry_dir is not None and not (ref_entry_dir / "catalog.toml").is_file():
        try:
            for child in sorted(ref_entry_dir.iterdir()):
                if child.is_dir() and not child.name.startswith(".") and (child / ".git").exists():
                    before = len(entries)
                    add_term(child.name, strip_urls=True)
                    ref_count += len(entries) - before
        except OSError:
            pass

    sibling_count = 0
    context_sibling_count = 0
    if not explicit_override:
        search_parents: list[Path] = [root.parent]
        if common_repo_root is not None and common_repo_root.parent not in search_parents:
            search_parents.append(common_repo_root.parent)

        repo_names: list[str] = [root.name]
        if common_repo_root is not None and common_repo_root.name not in repo_names:
            repo_names.append(common_repo_root.name)

        sibling_dirs_lower: set[str] = set()
        sibling_git_children: list[Path] = []
        seen_git_children: set[Path] = set()
        for parent_dir in search_parents:
            if not parent_dir.is_dir():
                continue
            try:
                for child in sorted(parent_dir.iterdir()):
                    if child.is_dir() and not child.name.startswith("."):
                        sibling_dirs_lower.add(child.name.lower())
                        if (child / ".git").exists():
                            resolved_child = child.resolve()
                            if resolved_child not in seen_git_children:
                                seen_git_children.add(resolved_child)
                                sibling_git_children.append(child)
            except OSError:
                pass

        seen_ref_roots: set[Path] = set()
        for start_parent in search_parents:
            cur = start_parent
            for _ in range(4):
                ref_root = cur / "reference"
                if ref_root.is_dir():
                    resolved_ref_root = ref_root.resolve()
                    if resolved_ref_root in seen_ref_roots:
                        break
                    seen_ref_roots.add(resolved_ref_root)
                    repo_ref_dirs = [
                        ref_root / name for name in repo_names if (ref_root / name).is_dir()
                    ]
                    is_per_project_ref_root = bool(repo_ref_dirs)
                    for repo_ref_dir in repo_ref_dirs:
                        try:
                            for child in sorted(repo_ref_dir.iterdir()):
                                if (
                                    child.is_dir()
                                    and not child.name.startswith(".")
                                    and (child / ".git").exists()
                                ):
                                    before = len(entries)
                                    add_term(child.name, strip_urls=True)
                                    ref_count += len(entries) - before
                        except OSError:
                            pass
                    try:
                        for child in sorted(ref_root.iterdir()):
                            if not child.is_dir() or child.name.startswith("."):
                                continue
                            is_git_ref = (child / ".git").exists()
                            is_sibling_bucket = is_per_project_ref_root and _is_sibling_reference_bucket(
                                child, sibling_dirs_lower
                            )
                            if not is_git_ref and not is_sibling_bucket:
                                continue
                            before = len(entries)
                            use_context = (
                                is_sibling_bucket
                                and bool(PLAIN_ALPHA_NAME_RE.fullmatch(child.name.strip()))
                            )
                            add_term(child.name, strip_urls=True, context_only=use_context)
                            added = len(entries) - before
                            sibling_count += added
                            if use_context:
                                context_sibling_count += added
                    except OSError:
                        pass
                    break
                if cur.parent == cur:
                    break
                cur = cur.parent

        for child in sibling_git_children:
            before = len(entries)
            use_context = bool(PLAIN_ALPHA_NAME_RE.fullmatch(child.name.strip()))
            add_term(child.name, strip_urls=True, context_only=use_context)
            added = len(entries) - before
            sibling_count += added
            if use_context:
                context_sibling_count += added

    if not entries:
        return [], "check_docs: no local reference index or sibling repos found; skipping reference-name check"
    context_note = f" ({context_sibling_count} context-matched)" if context_sibling_count else ""
    return (
        entries,
        f"check_docs: loaded {ref_count} reference-index term(s) and {sibling_count} sibling-repo term(s){context_note}",
    )


def prose(text: str) -> str:
    """Remove fenced code; allow both backtick and tilde fences (CommonMark 0..3 leading spaces)."""
    out, fence = [], None
    for line in text.splitlines():
        if fence is None:
            mark = re.match(r"^ {0,3}(`{3,}|~{3,})", line)
            if mark:
                fence = mark.group(1)
                continue
            out.append(line)
            continue
        close = re.match(r"^ {0,3}(`{3,}|~{3,})\s*$", line)
        if close and close.group(1)[0] == fence[0] and len(close.group(1)) >= len(fence):
            fence = None
    return "\n".join(out)


def anchors(text: str) -> set[str]:
    content, found, counts = prose(text), set(), Counter()
    for heading in re.findall(r"^ {0,3}#{1,6}\s+(.+?)\s*#*\s*$", content, re.M):
        heading = re.sub(r"<[^>]+>", "", heading)
        heading = re.sub(r"\[([^]]+)\]\([^)]*\)", r"\1", heading).strip().lower()
        slug = "".join(c for c in heading if c.isalnum() or c in "_-" or c.isspace())
        slug = re.sub(r"\s", "-", slug)
        found.add(f"{slug}-{counts[slug]}" if counts[slug] else slug)
        counts[slug] += 1
    found.update(re.findall(r'<(?:a|h[1-6])\b[^>]*\bid=[\"\']([^\"\']+)[\"\']', content))
    return found


def _strip_code_wrapped_links(line: str) -> str:
    """Strip inline backtick spans that contain Markdown link syntax while preserving linked code labels."""
    return re.sub(r"`[^`]*\]\([^`]*`", "", line)


def _check_toolchain_parity(root: Path, documents: dict[str, str], errors: list[str]) -> None:
    """Guard 1: rust-toolchain.toml locked channel matches README.md and README.en.md."""
    toolchain_path = root / "rust-toolchain.toml"
    if not toolchain_path.is_file():
        return
    try:
        data = tomllib.loads(toolchain_path.read_text(encoding="utf-8-sig"))
    except (OSError, ValueError) as exc:
        errors.append(f"rust-toolchain.toml: invalid TOML: {exc}")
        return
    channel = str(data.get("toolchain", {}).get("channel", "")).strip()
    if not re.fullmatch(r"\d+\.\d+\.\d+", channel):
        return
    for readme in ("README.md", "README.en.md"):
        text = documents.get(readme)
        if text is None:
            continue
        versions = RUST_VERSION_MENTION_RE.findall(prose(text))
        if channel not in versions:
            errors.append(
                f"{readme}: missing locked Rust toolchain version {channel} (from rust-toolchain.toml)"
            )
        for found in sorted(set(versions)):
            if found != channel:
                errors.append(
                    f"{readme}: Rust toolchain version mismatch ({found} != {channel} in rust-toolchain.toml)"
                )


def _discover_live_schema_constants(root: Path) -> dict[str, int]:
    """Extract live `pub const *SCHEMA_VERSION: u* = N;` constants from Rust sources."""
    crates_dir = root / "crates"
    if not crates_dir.is_dir():
        return {}
    found: dict[str, int] = {}
    for directory, children, files in os.walk(crates_dir, followlinks=False):
        children[:] = [name for name in children if name not in EXCLUDED]
        for filename in sorted(files):
            if not filename.endswith(".rs"):
                continue
            path = Path(directory) / filename
            try:
                raw = path.read_text(encoding="utf-8-sig")
            except OSError:
                continue
            for const_name, num_str in RUST_SCHEMA_CONST_RE.findall(raw):
                found[const_name] = int(num_str)
    return found


def _check_schema_version_parity(root: Path, documents: dict[str, str], errors: list[str]) -> None:
    """Guard 2: Live Rust *SCHEMA_VERSION constants (including BACKUP_SCHEMA_VERSION) match active docs."""
    live_schemas = _discover_live_schema_constants(root)
    if not live_schemas:
        return
    const_patterns = {
        name: re.compile(rf"(?i)\b{re.escape(name)}`?\s*=\s*`?(\d+)")
        for name in live_schemas
    }
    backup_ver = live_schemas.get("BACKUP_SCHEMA_VERSION")

    for rel, text in sorted(documents.items()):
        if rel.startswith(("docs/evidence/", "docs/templates/", "tests/fixtures/")):
            continue
        content = prose(text)
        for const_name, expected in live_schemas.items():
            for cited in const_patterns[const_name].findall(content):
                if int(cited) != expected:
                    errors.append(
                        f"{rel}: {const_name} mismatch ({cited} != live {expected})"
                    )
        if backup_ver is not None:
            for cited in BACKUP_SCHEMA_PROSE_RE.findall(content):
                if int(cited) != backup_ver:
                    errors.append(
                        f"{rel}: backup schema version mismatch (v{cited} != live BACKUP_SCHEMA_VERSION={backup_ver})"
                    )


def _check_anti_ghost_dependencies(root: Path, documents: dict[str, str], errors: list[str]) -> None:
    """Guard 3: README.md / README.en.md active sections must not affirmatively claim retired GPUI/delta-model/delta-core."""
    cargo_toml = root / "Cargo.toml"
    active_manifest_lower = ""
    if cargo_toml.is_file():
        try:
            active_manifest_lower = cargo_toml.read_text(encoding="utf-8-sig").lower()
        except OSError:
            active_manifest_lower = ""

    for readme in ("README.md", "README.en.md"):
        text = documents.get(readme)
        if text is None:
            continue
        in_fence = False
        fence_char = ""
        fence_len = 0
        in_active_stack = False
        for lineno, line in enumerate(text.splitlines(), start=1):
            if not in_fence:
                mark = re.match(r"^ {0,3}(`{3,}|~{3,})", line)
                if mark:
                    in_fence = True
                    fence_char = mark.group(1)[0]
                    fence_len = len(mark.group(1))
                    continue
            else:
                close = re.match(r"^ {0,3}(`{3,}|~{3,})\s*$", line)
                if close and close.group(1)[0] == fence_char and len(close.group(1)) >= fence_len:
                    in_fence = False
                continue

            heading = re.match(r"^ {0,3}(#{2,3})\s+(.+?)\s*$", line)
            if heading:
                in_active_stack = bool(ACTIVE_STACK_HEADING_RE.search(heading.group(2)))
                continue

            for match in GHOST_DEP_RE.finditer(line):
                token = match.group(1)
                token_lower = token.lower()
                if token_lower in active_manifest_lower:
                    continue
                if in_active_stack or not NEGATION_CUE_RE.search(line):
                    errors.append(
                        f"{readme}:{lineno}: ghost/retired dependency '{token}' claimed in active section"
                    )


def _check_bilingual_readme_parity(root: Path, documents: dict[str, str], errors: list[str]) -> None:
    """Guard 4: README.md <-> README.en.md H2 count, mutual switcher, docs/assets/* parity, and (zh-CN) markers."""
    zh_text = documents.get("README.md")
    en_text = documents.get("README.en.md")
    if zh_text is None or en_text is None:
        return

    zh_prose = prose(zh_text)
    en_prose = prose(en_text)

    zh_h2 = H2_HEADING_RE.findall(zh_prose)
    en_h2 = H2_HEADING_RE.findall(en_prose)
    if not zh_h2 or len(zh_h2) != len(en_h2):
        errors.append(
            f"bilingual README H2 count mismatch: README.md has {len(zh_h2)}, README.en.md has {len(en_h2)}"
        )

    zh_targets = {
        urlsplit(m.group(2).strip("<>")).path.lstrip("./")
        for m in INLINE_LINK_RE.finditer(zh_prose)
    }
    en_targets = {
        urlsplit(m.group(2).strip("<>")).path.lstrip("./")
        for m in INLINE_LINK_RE.finditer(en_prose)
    }
    if "README.en.md" not in zh_targets:
        errors.append("README.md: missing language switcher link to README.en.md")
    if "README.md" not in en_targets:
        errors.append("README.en.md: missing language switcher link to README.md")

    zh_assets = set(DOCS_ASSET_REF_RE.findall(zh_prose))
    en_assets = set(DOCS_ASSET_REF_RE.findall(en_prose))
    for asset in sorted(zh_assets | en_assets):
        asset_path = (root / asset).resolve()
        if not asset_path.is_relative_to(root) or not asset_path.is_file():
            errors.append(f"README docs/assets image missing on disk: {asset}")
    if zh_assets != en_assets:
        only_zh = sorted(zh_assets - en_assets)
        only_en = sorted(en_assets - zh_assets)
        errors.append(
            f"bilingual README docs/assets image mismatch (only in README.md: {only_zh}; only in README.en.md: {only_en})"
        )

    for line in en_prose.splitlines():
        cleaned = _strip_code_wrapped_links(line)
        for match in INLINE_LINK_RE.finditer(cleaned):
            label = match.group(1)
            raw_target = match.group(2).strip("<>")
            parsed = urlsplit(raw_target)
            if parsed.scheme or parsed.netloc or not parsed.path:
                continue
            dest = (root / unquote(parsed.path)).resolve()
            if not dest.is_relative_to(root) or not dest.is_file():
                continue
            dest_rel = dest.relative_to(root).as_posix()
            if (
                not dest_rel.startswith("docs/")
                or dest_rel.startswith("docs/assets/")
                or dest_rel.endswith(".en.md")
            ):
                continue
            target_text = documents.get(dest_rel)
            if target_text is None:
                try:
                    target_text = dest.read_text(encoding="utf-8-sig")
                except (OSError, UnicodeDecodeError):
                    target_text = ""
            if CJK_CHAR_RE.search(target_text):
                trailing = cleaned[match.end() : match.end() + 16]
                if "(zh-CN)" not in label and "(zh-CN)" not in trailing:
                    errors.append(
                        f"README.en.md: link to Chinese-only doc '{dest_rel}' missing '(zh-CN)' marker"
                    )


def _is_scannable_text_rel(rel: str) -> bool:
    """Return whether a repository-relative POSIX path should be scanned as UTF-8 text."""
    parts = rel.split("/")
    if any(part in EXCLUDED for part in parts):
        return False
    filename = parts[-1]
    suffix = Path(filename).suffix.lower()
    return (
        suffix == ".md"
        or suffix in SCANNED_SUFFIXES
        or filename in TEXT_FILENAMES
        or parts[0] in TEXT_DIRS
    )


def _scan_git_index(
    root: Path,
    wt_seen_paths: set[str],
    wt_scanned_bytes: dict[str, bytes],
    scan_hygiene,
    errors: list[str],
) -> None:
    """Scan staged Git Index entries using `git ls-files --stage -z` + one `git cat-file --batch`."""
    if not (root / ".git").exists():
        return
    git_exe = shutil.which("git")
    if not git_exe:
        return

    cflags = subprocess.CREATE_NO_WINDOW if sys.platform == "win32" else 0
    git_env = _clean_git_env()
    try:
        ls_proc = subprocess.run(
            [git_exe, "-C", str(root), "ls-files", "--stage", "-z"],
            capture_output=True,
            env=git_env,
            creationflags=cflags,
            check=False,
        )
    except OSError:
        return
    if ls_proc.returncode != 0 or not ls_proc.stdout:
        return

    staged_blobs: list[tuple[str, str]] = []
    for entry in ls_proc.stdout.split(b"\x00"):
        if not entry or b"\t" not in entry:
            continue
        meta_raw, path_raw = entry.split(b"\t", 1)
        meta_parts = meta_raw.decode("ascii", errors="replace").split()
        if len(meta_parts) < 3:
            continue
        mode, oid = meta_parts[0], meta_parts[1]
        if mode == "160000":
            continue
        rel = path_raw.decode("utf-8", errors="replace")
        parts = rel.split("/")
        if any(part in EXCLUDED for part in parts):
            continue
        if rel not in wt_seen_paths:
            for pattern in FORBIDDEN_FILE_PATTERNS:
                if pattern.search(rel):
                    errors.append(
                        f"[git-index] {rel}: forbidden sensitive or database file in repository"
                    )
        if mode == "120000" or rel == "scripts/check_docs.py" or not _is_scannable_text_rel(rel):
            continue
        staged_blobs.append((oid, rel))

    if not staged_blobs:
        return

    unique_oids = list(dict.fromkeys(oid for oid, _ in staged_blobs))
    batch_input = ("\n".join(unique_oids) + "\n").encode("ascii")
    try:
        cat_proc = subprocess.run(
            [git_exe, "-C", str(root), "cat-file", "--batch"],
            input=batch_input,
            capture_output=True,
            env=git_env,
            creationflags=cflags,
            check=False,
        )
    except OSError:
        return
    if cat_proc.returncode != 0:
        return

    buf = cat_proc.stdout
    pos = 0
    blobs_by_oid: dict[str, bytes] = {}
    for _ in unique_oids:
        nl = buf.find(b"\n", pos)
        if nl == -1:
            break
        header = buf[pos:nl].decode("ascii", errors="replace").split()
        pos = nl + 1
        if len(header) >= 2 and header[1] == "missing":
            continue
        if len(header) < 3:
            break
        obj_oid, obj_type, size_str = header[0], header[1], header[2]
        try:
            size = int(size_str)
        except ValueError:
            break
        payload = buf[pos : pos + size]
        pos += size
        if pos < len(buf) and buf[pos : pos + 1] == b"\n":
            pos += 1
        if obj_type == "blob":
            blobs_by_oid[obj_oid] = payload

    for oid, rel in staged_blobs:
        staged_bytes = blobs_by_oid.get(oid)
        if staged_bytes is None:
            continue
        if wt_scanned_bytes.get(rel) == staged_bytes:
            continue
        index_label = f"[git-index] {rel}"
        try:
            raw = staged_bytes.decode("utf-8-sig")
        except UnicodeDecodeError:
            errors.append(f"{index_label}: invalid UTF-8 encoding")
            raw = staged_bytes.decode("utf-8", errors="replace")
        scan_hygiene(index_label, raw)


def check(root: Path, *, ref_dir_override: str | None = None) -> tuple[list[str], int, int]:
    root = root.resolve()
    errors: list[str] = []
    forbidden_terms, _ = load_forbidden_repo_terms(root, ref_dir_override)

    def safe_file(name: str) -> Path | None:
        if not isinstance(name, str) or not name or "\\" in name:
            errors.append(f"invalid repository path: {name!r}")
            return None
        path = (root / name).resolve()
        if not path.is_relative_to(root):
            errors.append(f"path escapes repository: {name}")
            return None
        if not path.is_file():
            errors.append(f"missing file: {name}")
            return None
        return path

    def read_json(name: str) -> dict:
        path = safe_file(name)
        if path is None:
            return {}
        try:
            value = json.loads(path.read_text(encoding="utf-8-sig"))
            if not isinstance(value, dict):
                raise ValueError("expected object")
            return value
        except (ValueError, OSError) as exc:
            errors.append(f"{name}: invalid JSON: {exc}")
            return {}

    def scan_hygiene(rel: str, raw: str) -> None:
        if rel == "scripts/check_docs.py":
            return
        if DRIVE_PATH_RE.search(raw):
            errors.append(f"{rel}: machine-specific absolute path")
        for label, pattern in SECRET_PATTERNS:
            if pattern.search(raw):
                errors.append(f"{rel}: forbidden {label}")
        if forbidden_terms:
            text_lower = raw.lower()
            stripped_urls_text: str | None = None
            stripped_urls_lower: str | None = None
            for term, term_re, strip_urls in forbidden_terms:
                term_lower = term.lower()
                is_ascii_term = term_lower.isascii()
                if strip_urls:
                    if is_ascii_term and term_lower not in text_lower:
                        continue
                    if stripped_urls_text is None:
                        stripped_urls_text = EXTERNAL_URL_STRIP_RE.sub(" ", raw)
                        stripped_urls_lower = stripped_urls_text.lower()
                    if is_ascii_term and term_lower not in stripped_urls_lower:
                        continue
                    haystack = stripped_urls_text
                else:
                    if is_ascii_term and term_lower not in text_lower:
                        continue
                    haystack = raw
                if term_re.search(haystack):
                    errors.append(
                        f"{rel}: contains forbidden reference or sibling repository name ({term})"
                    )

    # Single repository walk: collect Markdown documents and run file/secret/path hygiene once.
    documents: dict[str, str] = {}
    wt_seen_paths: set[str] = set()
    wt_scanned_bytes: dict[str, bytes] = {}
    for directory, children, files in os.walk(root, followlinks=False):
        children[:] = [name for name in children if name not in EXCLUDED]
        for filename in files:
            path = Path(directory) / filename
            rel = path.relative_to(root).as_posix()
            wt_seen_paths.add(rel)
            for pattern in FORBIDDEN_FILE_PATTERNS:
                if pattern.search(rel):
                    errors.append(f"{rel}: forbidden sensitive or database file in repository")
            suffix = path.suffix.lower()
            is_md = suffix == ".md"
            is_text = (
                is_md
                or suffix in SCANNED_SUFFIXES
                or filename in TEXT_FILENAMES
                or rel.split("/", 1)[0] in TEXT_DIRS
            )
            if not is_text:
                continue
            try:
                resolved = path.resolve()
            except OSError as exc:
                errors.append(f"{rel}: unreadable path: {exc}")
                continue
            if not resolved.is_relative_to(root):
                if is_md:
                    errors.append(f"Markdown symlink escapes repository: {rel}")
                else:
                    errors.append(f"{rel}: symlink escapes repository")
                continue
            try:
                raw_bytes = path.read_bytes()
            except OSError as exc:
                errors.append(f"{rel}: unreadable file: {exc}")
                continue
            wt_scanned_bytes[rel] = raw_bytes
            try:
                raw = raw_bytes.decode("utf-8-sig")
            except UnicodeDecodeError:
                errors.append(f"{rel}: invalid UTF-8 encoding")
                raw = raw_bytes.decode("utf-8", errors="replace")
            if is_md:
                documents[rel] = raw
            scan_hygiene(rel, raw)

    # Dual-snapshot Git Index scan: catch staged-only leaks (staged via `git add` then reverted
    # or deleted from working tree) using a single batched `git cat-file --batch` call.
    _scan_git_index(root, wt_seen_paths, wt_scanned_bytes, scan_hygiene, errors)

    # Gen-2 automated governance: enforce required root/docs files and allowed docs/ subdirs
    # instead of manual document-registry.json bookkeeping.
    for req_path in (*REQUIRED_ROOT_FILES, *REQUIRED_DOCS_FILES):
        safe_file(req_path)
    if (root / RETIRED_REGISTRY_FILE).exists():
        errors.append(
            f"{RETIRED_REGISTRY_FILE}: retired manual registry must be removed (Gen-2 automated governance)"
        )
    docs_dir = root / "docs"
    if docs_dir.is_dir():
        for child in sorted(docs_dir.iterdir()):
            if child.is_dir() and child.name not in EXCLUDED and not child.name.startswith("."):
                if child.name not in ALLOWED_DOCS_SUBDIRS:
                    errors.append(
                        f"docs/{child.name}: disallowed docs/ subdirectory "
                        f"(allowed: {', '.join(sorted(ALLOWED_DOCS_SUBDIRS))})"
                    )

    for name, text in documents.items():
        content = prose(text)
        if re.search(r"^\s*\[[^]]+\]:", content, re.M) or re.search(r"\[[^]]+\]\[[^]]*\]", content):
            errors.append(f"{name}: use inline links, reference-style links unsupported")
        for match in re.finditer(r"!?\[[^]\n]+\]\((<[^>]+>|[^\s)]+)(?:\s+\"[^\"]*\")?\)", content):
            target = match.group(1).strip("<>")
            parsed = urlsplit(target)
            if parsed.scheme or parsed.netloc:
                continue
            if "\\" in parsed.path or parsed.path.startswith("/"):
                errors.append(f"{name}: use portable relative link: {target}")
                continue
            dest = ((root / name).parent / unquote(parsed.path)).resolve() if parsed.path else root / name
            if not dest.is_relative_to(root) or not dest.is_file():
                errors.append(f"{name}: broken or escaping link: {target}")
                continue
            if parsed.fragment and dest.suffix.lower() == ".md":
                dest_text = documents.get(dest.relative_to(root).as_posix(), "")
                if unquote(parsed.fragment) not in anchors(dest_text):
                    errors.append(f"{name}: missing anchor: {target}")

    if documents.get("CLAUDE.md", "").strip() != "@AGENTS.md":
        errors.append("CLAUDE.md must only contain @AGENTS.md")

    req_text = documents.get(REQ_FILE, "")
    reqs = re.findall(r"^\|\s*((?:FR-[A-Z]+|NFR)-\d+)\s*\|", req_text, re.M)
    acs = re.findall(r"^\|\s*(AC-\d+)\s*\|", documents.get(AC_FILE, ""), re.M)
    for label, ids in (("requirement", reqs), ("acceptance", acs)):
        if not ids:
            errors.append(f"no {label} definitions")
        for key, count in Counter(ids).items():
            if count > 1:
                errors.append(f"duplicate {label}: {key}")
    priorities = dict(re.findall(r"^\|\s*(FR-[A-Z]+-\d+)\s*\|\s*(P[012])\s*\|", req_text, re.M))
    trace = read_json("docs/delivery/traceability.json")
    if trace.get("schemaVersion") != 1:
        errors.append("traceability: expected schemaVersion 1")
    tracked = Counter()
    for item in trace.get("requirements", []):
        rid = item.get("id", "")
        tracked[rid] += 1
        if rid not in reqs:
            errors.append(f"unknown traced requirement: {rid}")
        if item.get("stage") not in STAGES:
            errors.append(f"{rid}: invalid stage")
        if priorities.get(rid) == "P0" and item.get("stage") != "M2":
            errors.append(f"{rid}: P0 must remain M2")
        if item.get("status") not in {"planned", "in-progress", "implemented", "verified", "deferred"}:
            errors.append(f"{rid}: invalid implementation status")
        if not item.get("acceptance") or not item.get("design"):
            errors.append(f"{rid}: missing acceptance/design mapping")
        for aid in item.get("acceptance", []):
            if aid not in acs:
                errors.append(f"{rid}: unknown acceptance: {aid}")
        for path in item.get("design", []):
            safe_file(path)
        if item.get("status") == "verified" and not item.get("evidence"):
            errors.append(f"{rid}: verified without evidence")
        for path in item.get("evidence", []):
            safe_file(path)
    for rid in set(reqs) - tracked.keys():
        errors.append(f"untracked requirement: {rid}")
    for rid, count in tracked.items():
        if count > 1:
            errors.append(f"duplicate traced requirement: {rid}")

    # Cross-reference check across normative docs and stage hygiene (skipping templates & historical evidence).
    req_set, ac_set = set(reqs), set(acs)
    for name, text in documents.items():
        if (
            name == ".github/PULL_REQUEST_TEMPLATE.md"
            or name.startswith(("docs/templates/", "docs/evidence/", "tests/fixtures/"))
        ):
            continue
        content = prose(text)
        if name in {REQ_FILE, AC_FILE} or name.startswith(("docs/requirements/", "docs/design/", "docs/delivery/")):
            if re.search(r"\b(?:S[0-4]|R[12])\b", content):
                errors.append(f"{name}: obsolete stage label (use M1..M7)")
        for ref_id in re.findall(r"\b(?:FR-[A-Z]+-\d+|NFR-\d+)\b", content):
            if ref_id not in req_set:
                errors.append(f"{name}: unknown requirement reference: {ref_id}")
        for ac_id in re.findall(r"\bAC-\d+\b", content):
            if ac_id not in ac_set:
                errors.append(f"{name}: unknown acceptance reference: {ac_id}")

    # Validate every stage case manifest present under docs/delivery/m[1-7]-stage-cases.json.
    delivery_dir = root / "docs" / "delivery"
    if delivery_dir.is_dir():
        plan_text = documents.get("docs/delivery/stage-plan.md")
        for case_file in sorted(delivery_dir.glob("m*-stage-cases.json")):
            case_rel = case_file.relative_to(root).as_posix()
            match = STAGE_CASES_RE.fullmatch(case_rel)
            if not match:
                continue
            stage_prefix = match.group(1).upper()
            cases = read_json(case_rel)
            if cases.get("schemaVersion") != 1 or not cases.get("planVersion"):
                errors.append(f"{stage_prefix} cases: missing schema/plan version")
            if cases.get("stage") != stage_prefix:
                errors.append(f"{stage_prefix} cases: mismatched stage field")
            covered, case_ids, packages = set(), Counter(), set()
            # Since D-38 stage plans live in issues; work packages are cross-checked only while a plan file exists.
            for case in cases.get("cases", []):
                cid = case.get("id", "")
                case_ids[cid] += 1
                for key in ("precondition", "steps", "expected", "evidence"):
                    if not case.get(key):
                        errors.append(f"{cid}: missing case {key}")
                if case.get("mode") not in {"automated", "manual", "live"}:
                    errors.append(f"{cid}: invalid case mode")
                for rid in case.get("requirements", []):
                    if rid not in req_set:
                        errors.append(f"{cid}: unknown requirement: {rid}")
                    covered.add(rid)
                for aid in case.get("acceptance", []):
                    if aid not in ac_set:
                        errors.append(f"{cid}: unknown AC: {aid}")
                for package in case.get("work_packages", []):
                    packages.add(package)
                    if plan_text is not None and not re.search(rf"\b{re.escape(package)}\b", plan_text):
                        errors.append(f"{cid}: unknown work package: {package}")
            for cid, count in case_ids.items():
                if not re.fullmatch(rf"{stage_prefix}-[AML]-\d{{2}}", cid) or count != 1:
                    errors.append(f"invalid or duplicate case ID: {cid}")
            for package in set(re.findall(rf"{stage_prefix}-W\d{{2}}", plan_text or "")) - packages:
                errors.append(f"{stage_prefix} package has no case: {package}")
            if not case_ids:
                errors.append(f"{stage_prefix} has no executable case definitions")

    # Four zero-dep mechanical freshness guards.
    _check_toolchain_parity(root, documents, errors)
    _check_schema_version_parity(root, documents, errors)
    _check_anti_ghost_dependencies(root, documents, errors)
    _check_bilingual_readme_parity(root, documents, errors)

    return errors, len(documents), len(reqs)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--ref-dir", type=str, default=None)
    args = parser.parse_args()
    try:
        errors, count, req_count = check(args.root, ref_dir_override=args.ref_dir)
    except (OSError, ValueError, TypeError, AttributeError) as exc:
        print(f"FAIL: invalid documentation input: {exc}", file=sys.stderr)
        return 1
    if errors:
        print("\n".join(f"FAIL: {message}" for message in errors), file=sys.stderr)
        return 1
    print(
        f"PASS: {count} Markdown documents; {req_count} requirements; "
        "Gen-2 governance, links, traceability, and freshness guards valid."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
