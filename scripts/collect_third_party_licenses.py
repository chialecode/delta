"""Collect license obligations for the complete locked dependency graph.

Original notices are retained. Missing texts use a pinned SPDX text plus the
locked source archive, explicitly labelled as a fallback. Downloads are data.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import datetime as dt
import functools
import hashlib
import http.client
import json
import os
import re
import shutil
import threading
import tomllib
import urllib.error
import urllib.parse
import urllib.request
import uuid
import zipfile
from collections import Counter
from pathlib import Path, PurePosixPath

from _quiet import run_quiet

ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / ".local" / "license-cache-v2"
_CACHE_LOCK = threading.Lock()
# SPDX license-list-data v3.28.0, dereferenced annotated tag; never mutable main.
SPDX_COMMIT = "c4a7237ec8f4654e867546f9f409749300f1bf4c"
PREFERENCES = ("MIT", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "Unicode-3.0",
               "BSD-3-Clause", "ISC", "BSD-2-Clause", "MPL-2.0", "Zlib", "0BSD",
               "CC0-1.0", "NCSA", "BSL-1.0", "MIT-0", "CDLA-Permissive-2.0")


def selected_licenses(expression: str) -> tuple[str, ...]:
    """Select one offered OR branch while preserving every AND obligation."""
    normalized = expression.replace("/", " OR ")  # legacy Cargo syntax
    tokens = re.findall(r"\(|\)|[A-Za-z0-9.+-]+", normalized)
    if re.sub(r"\s+", "", normalized) != "".join(tokens):
        raise ValueError(f"invalid SPDX expression: {expression}")
    offset = 0

    def atom() -> list[tuple[str, ...]]:
        nonlocal offset
        if offset >= len(tokens):
            raise ValueError(f"incomplete SPDX expression: {expression}")
        token = tokens[offset]
        offset += 1
        if token == "(":
            branches = either()
            if offset >= len(tokens) or tokens[offset] != ")":
                raise ValueError(f"unclosed SPDX expression: {expression}")
            offset += 1
            return branches
        if token in ("AND", "OR", "WITH", ")"):
            raise ValueError(f"unexpected SPDX operator: {expression}")
        if offset < len(tokens) and tokens[offset] == "WITH":
            offset += 1
            if offset >= len(tokens) or tokens[offset] in ("AND", "OR", "WITH", "(", ")"):
                raise ValueError(f"missing SPDX exception: {expression}")
            token += " WITH " + tokens[offset]
            offset += 1
        return [(token,)]

    def both() -> list[tuple[str, ...]]:
        nonlocal offset
        branches = atom()
        while offset < len(tokens) and tokens[offset] == "AND":
            offset += 1
            right = atom()
            branches = [tuple(dict.fromkeys(a + b)) for a in branches for b in right]
            if len(branches) > 128:
                raise ValueError("SPDX expression has too many branches")
        return branches

    def either() -> list[tuple[str, ...]]:
        nonlocal offset
        branches = both()
        while offset < len(tokens) and tokens[offset] == "OR":
            offset += 1
            branches += both()
            if len(branches) > 128:
                raise ValueError("SPDX expression has too many branches")
        return branches

    branches = either()
    if offset != len(tokens):
        raise ValueError(f"unexpected SPDX token: {expression}")
    offered = [branch for branch in branches if all(item in PREFERENCES for item in branch)]
    if not offered:
        raise ValueError(f"license selection is not documented: {expression}")
    return min(offered, key=lambda branch: (sum(PREFERENCES.index(item) for item in branch), len(branch), branch))


def selected_license(expression: str) -> str:
    return " AND ".join(selected_licenses(expression))


@functools.lru_cache(maxsize=2048)
def fetch(url: str) -> bytes | None:
    request = urllib.request.Request(url, headers={"User-Agent": "delta-license-collector/2.0"})
    try:
        with urllib.request.urlopen(request, timeout=12) as response:
            content = response.read(1024 * 1024 + 1)
        if len(content) > 1024 * 1024 or b"<html" in content[:512].lower():
            return None
        return content
    except (OSError, urllib.error.URLError, http.client.HTTPException):
        return None


def local_licenses(directory: Path) -> list[Path]:
    files: list[Path] = []
    for path in directory.iterdir():
        name = path.name.lower()
        if path.is_symlink():
            continue
        if path.is_file() and name.startswith(("license", "licence", "copying", "copyright", "notice")):
            files.append(path)
        elif path.is_dir() and name in ("licenses", "licences", "license"):
            for sub_root, _, sub_files in os.walk(path, followlinks=False):
                for sub_name in sub_files:
                    candidate = Path(sub_root) / sub_name
                    if not candidate.is_symlink() and candidate.is_file():
                        files.append(candidate)
    return sorted(files)


def source_identity(package: dict, source: Path) -> dict:
    vcs = source / ".cargo_vcs_info.json"
    checksums = source / ".cargo-checksum.json"
    return {"package_id": package["id"], "source": package.get("source"),
            "manifest_sha256": hashlib.sha256((source / "Cargo.toml").read_bytes()).hexdigest(),
            "vcs": json.loads(vcs.read_text(encoding="utf-8")) if vcs.is_file() else None,
            "package_checksum": json.loads(checksums.read_text(encoding="utf-8")).get("package") if checksums.is_file() else None}


def _safe_selection_slug(selection: str) -> str:
    return re.sub(r"[^A-Za-z0-9._-]+", "-", selection).strip("-")


def _spdx_standard_urls(selection: str) -> list[str]:
    parts = [part.strip() for part in re.split(r"\s+WITH\s+", selection, maxsplit=1)]
    return [
        f"https://raw.githubusercontent.com/spdx/license-list-data/{SPDX_COMMIT}/text/"
        f"{urllib.parse.quote(part, safe='.-_')}.txt"
        for part in parts
        if part
    ]


def upstream_urls(package: dict, binding: dict, selection: str) -> list[str]:
    repository = (package.get("repository") or "").removesuffix(".git").rstrip("/")
    parsed = urllib.parse.urlparse(repository)
    vcs = binding.get("vcs") or {}
    commit = vcs.get("git", {}).get("sha1", "")
    parts = parsed.path.strip("/").split("/")
    if parsed.hostname != "github.com" or len(parts) != 2 or not re.fullmatch(r"[a-fA-F0-9]{40}", commit):
        return []
    folder = PurePosixPath(vcs.get("path_in_vcs", ""))
    if folder.is_absolute() or ".." in folder.parts:
        return []
    folders = list(dict.fromkeys([folder, *folder.parents, PurePosixPath(".")]))
    slug = _safe_selection_slug(selection)
    filenames = [f"LICENSE-{slug}", f"LICENSE-{slug}.txt", "LICENSE", "LICENSE.md",
                 "LICENSE.txt", "LICENCE", "LICENCE.md", "COPYING"]
    if selection == "Apache-2.0" or selection.startswith("Apache-2.0 "):
        filenames.insert(0, "LICENSE-APACHE")
    return [f"https://raw.githubusercontent.com/{parts[0]}/{parts[1]}/{commit}/"
            f"{str(parent / filename).removeprefix('./')}" for parent in folders for filename in filenames]


def matches(content: bytes, selection: str) -> bool:
    text = content.decode("utf-8", errors="replace").lower()
    if len(text) < 200:
        return False
    if selection == "MIT":
        return "permission is hereby granted" in text and "above copyright notice" in text and "permission notice" in text
    if selection == "MIT-0":
        return "permission is hereby granted" in text and "above copyright notice" not in text
    if selection == "Apache-2.0":
        return "apache license" in text and "version 2.0" in text and "definitions" in text
    if selection == "Apache-2.0 WITH LLVM-exception":
        return (
            "apache license" in text
            and "version 2.0" in text
            and "definitions" in text
            and "llvm exception" in text
            and "embedded into an object form" in text
        )
    if selection == "CDLA-Permissive-2.0":
        return (
            "community data license agreement" in text
            and "permissive" in text
            and "2.0" in text
            and "data recipient" in text
        )
    if selection == "MPL-2.0":
        return "mozilla public license" in text and "2.0" in text and "covered software" in text
    if selection in ("BSD-2-Clause", "BSD-3-Clause"):
        base = "redistribution and use in source and binary forms" in text and "this list of conditions" in text
        third = "neither the name" in text or "names of its contributors" in text
        return base and (third if selection == "BSD-3-Clause" else not third)
    if selection == "ISC":
        return "permission to use, copy, modify" in text and "provided that the above copyright notice" in text
    if selection == "0BSD":
        return "permission to use, copy, modify" in text and "with or without fee" in text and "provided that" not in text
    if selection == "Unicode-3.0":
        return "unicode" in text and ("license v3" in text or "license v. 3" in text) and "permission" in text
    if selection == "Zlib":
        return "origin of this software" in text and "altered source versions" in text and "must not" in text
    if selection == "CC0-1.0":
        return "creative commons" in text and "affirmer" in text and "waiver" in text
    if selection == "NCSA":
        return "ncsa" in text and "redistributions" in text and "neither" in text
    if selection == "BSL-1.0":
        return "boost software license" in text and "1.0" in text and "permission" in text
    return False


def source_archive(source: Path, package: dict, binding: dict, target: Path) -> dict:
    archive = (
        source.parents[2] / "cache" / source.parent.name / f"{package['name']}-{package['version']}.crate"
        if len(source.parents) >= 3
        else None
    )
    checksum = binding["package_checksum"]
    if checksum and archive is not None and archive.is_file() and hashlib.sha256(archive.read_bytes()).hexdigest() == checksum:
        destination = target / "original-source.crate"
        shutil.copyfile(archive, destination)
        origin = "locked-registry-archive"
    else:
        destination = target / "original-source.zip"
        with zipfile.ZipFile(destination, "w", compression=zipfile.ZIP_DEFLATED, strict_timestamps=False) as bundle:
            for path in sorted(source.rglob("*")):
                if path.is_file() and not path.is_symlink():
                    bundle.write(path, path.relative_to(source).as_posix())
        origin = "locked-source-directory"
    return {"file": destination.name, "origin_type": origin,
            "sha256": hashlib.sha256(destination.read_bytes()).hexdigest()}


def _read_cache(cache: Path, source_id: str, selection: str, key: str) -> tuple[dict, bytes] | None:
    cached = cache / "record.json"
    text_path = cache / "text.txt"
    with _CACHE_LOCK:
        if not cached.is_file():
            return None
        record = json.loads(cached.read_text(encoding="utf-8"))
        content = text_path.read_bytes()
    if (
        record["source_id"] != source_id
        or record["spdx"] != selection
        or hashlib.sha256(content).hexdigest() != record["sha256"]
    ):
        raise ValueError(f"cached license identity/hash differs: {key}")
    return record, content


def _write_cache_atomic(cache: Path, record: dict, content: bytes) -> None:
    with _CACHE_LOCK:
        cache.mkdir(parents=True, exist_ok=True)
        temp_text = cache / f"text-{uuid.uuid4()}.txt"
        temp_record = cache / f"record-{uuid.uuid4()}.json"
        try:
            temp_text.write_bytes(content)
            temp_text.replace(cache / "text.txt")
            temp_record.write_text(
                json.dumps(record, ensure_ascii=False, indent=2), encoding="utf-8"
            )
            temp_record.replace(cache / "record.json")
        finally:
            for temp_path in (temp_text, temp_record):
                if temp_path.exists():
                    try:
                        temp_path.unlink()
                    except OSError:
                        pass


def _resolve_license_file(source: Path, license_file: str, key: str) -> tuple[Path, Path]:
    rel = Path(license_file)
    if rel.is_absolute() or rel.drive or rel.root or ".." in rel.parts:
        raise ValueError(f"invalid license_file path for {key}: {license_file}")
    source_root = source.resolve()
    candidate = source / rel
    current = source
    for part in rel.parts:
        current = current / part
        if current.is_symlink() or (hasattr(current, "is_junction") and current.is_junction()):
            raise ValueError(f"license_file symlink rejected for {key}: {license_file}")
    resolved = candidate.resolve()
    if not resolved.is_relative_to(source_root) or not resolved.is_file():
        raise ValueError(f"license_file not found for {key}: {license_file}")
    return candidate, resolved.relative_to(source_root)


def collect(package: dict, output: Path) -> dict:
    expression = (package.get("license") or "").strip()
    license_file = (package.get("license_file") or "").strip()
    use_license_file = not expression and bool(license_file)
    selections: tuple[str, ...] = () if use_license_file else selected_licenses(expression)

    source = Path(package["manifest_path"]).parent
    binding = source_identity(package, source)
    source_id = hashlib.sha256(json.dumps(binding, sort_keys=True).encode()).hexdigest()
    key = f"{package['name']}-{package['version']}-{source_id[:12]}"
    target = output / key
    target.mkdir(parents=True)
    records: list[dict] = []
    copied_rel: set[str] = set()
    coverage: dict[str, list[str]] = {selection: [] for selection in selections}

    for path in local_licenses(source):
        relative = path.relative_to(source)
        rel_posix = relative.as_posix()
        destination = target / relative
        destination.parent.mkdir(parents=True, exist_ok=True)
        content = path.read_bytes()
        destination.write_bytes(content)
        copied_rel.add(rel_posix)
        records.append({"file": rel_posix, "origin_type": "locked-source-license-or-notice",
                        "sha256": hashlib.sha256(content).hexdigest()})
        for selection in selections:
            if matches(content, selection):
                coverage[selection].append(rel_posix)

    standard_fallback = False
    if use_license_file:
        lf_path, lf_rel = _resolve_license_file(source, license_file, key)
        lf_posix = lf_rel.as_posix()
        if lf_posix not in copied_rel:
            destination = target / lf_rel
            destination.parent.mkdir(parents=True, exist_ok=True)
            content = lf_path.read_bytes()
            destination.write_bytes(content)
            records.append({"file": lf_posix, "origin_type": "locked-source-license-file",
                            "sha256": hashlib.sha256(content).hexdigest()})
        label = f"LicenseRef-file:{lf_posix}"
        selections = (label,)
        coverage = {label: [lf_posix]}
    else:
        for selection in selections:
            if coverage[selection]:
                continue
            slug = _safe_selection_slug(selection)
            cache = CACHE / source_id / slug
            cached_hit = _read_cache(cache, source_id, selection, key)
            if cached_hit is not None:
                record, content = cached_hit
            else:
                content = None
                url = ""
                origin_type = "upstream-commit-license"
                for url in upstream_urls(package, binding, selection):
                    candidate = fetch(url)
                    if candidate is not None and matches(candidate, selection):
                        content = candidate
                        break
                if content is None:
                    spdx_urls = _spdx_standard_urls(selection)
                    fetched_parts = [fetch(part_url) for part_url in spdx_urls]
                    if spdx_urls and all(part is not None for part in fetched_parts):
                        content = b"\n\n".join(part for part in fetched_parts if part is not None)
                    url = " + ".join(spdx_urls)
                    origin_type = "standard-license-text"
                if content is None or not matches(content, selection):
                    raise ValueError(f"license obligation could not be collected: {key} ({selection})")
                record = {"origin_type": origin_type, "url": url, "source_id": source_id, "spdx": selection,
                          "sha256": hashlib.sha256(content).hexdigest(),
                          "retrieved_at": dt.datetime.now(dt.timezone.utc).isoformat()}
                _write_cache_atomic(cache, record, content)
            filename = f"collected-{slug}.txt"
            (target / filename).write_bytes(content)
            records.append({"file": filename, **record})
            coverage[selection].append(filename)
            standard_fallback |= record["origin_type"] == "standard-license-text"
        if standard_fallback:
            records.append(source_archive(source, package, binding, target))

    attribution = {"name": package["name"], "version": package["version"],
                   "license_expression": expression or f"license-file:{license_file}",
                   "selected_license": " AND ".join(selections),
                   "selected_obligations": list(selections), "obligation_files": coverage,
                   "authors": package.get("authors", []), "repository": package.get("repository"),
                   "source": package.get("source"), "source_binding": binding, "source_id": source_id,
                   "directory": key, "standard_text_with_source_fallback": standard_fallback,
                   "original_files": records}
    (target / "ATTRIBUTION.json").write_text(json.dumps(attribution, ensure_ascii=False, indent=2), encoding="utf-8")
    return attribution


APACHE_2_0_TEXT = """                                 Apache License
                           Version 2.0, January 2004
                        http://www.apache.org/licenses/

   TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION

   1. Definitions.

      "License" shall mean the terms and conditions for use, reproduction,
      and distribution as defined by Sections 1 through 9 of this document.

      "Licensor" shall mean the copyright owner or entity authorized by
      the copyright owner that is granting the License.

      "Legal Entity" shall mean the union of the acting entity and all
      other entities that control, are controlled by, or are under common
      control with that entity. For the purposes of this definition,
      "control" means (i) the power, direct or indirect, to cause the
      direction or management of such entity, whether by contract or
      otherwise, or (ii) ownership of fifty percent (50%) or more of the
      outstanding shares, or (iii) beneficial ownership of such entity.

      "You" (or "Your") shall mean an individual or Legal Entity
      exercising permissions granted by this License.

      "Source" form shall mean the preferred form for making modifications,
      including but not limited to software source code, documentation
      source, and configuration files.

      "Object" form shall mean any form resulting from mechanical
      transformation or translation of a Source form, including but
      not limited to compiled object code, generated documentation,
      and conversions to other media types.

      "Work" shall mean the work of authorship, whether in Source or
      Object form, made available under the License, as indicated by a
      copyright notice that is included in or attached to the work
      (an example is provided in the Appendix below).

      "Derivative Works" shall mean any work, whether in Source or Object
      form, that is based on (or derived from) the Work and for which the
      editorial revisions, annotations, elaborations, or other modifications
      represent, as a whole, an original work of authorship. For the purposes
      of this License, Derivative Works shall not include works that remain
      separable from, or merely link (or bind by name) to the interfaces of,
      the Work and Derivative Works thereof.

      "Contribution" shall mean any work of authorship, including
      the original version of the Work and any modifications or additions
      to that Work or Derivative Works thereof, that is intentionally
      submitted to Licensor for inclusion in the Work by the copyright owner
      or by an individual or Legal Entity authorized to submit on behalf of
      the copyright owner. For the purposes of this definition, "submitted"
      means any form of electronic, verbal, or written communication sent
      to the Licensor or its representatives, including but not limited to
      communication on electronic mailing lists, source code control systems,
      and issue tracking systems that are managed by, or on behalf of, the
      Licensor for the purpose of discussing and improving the Work, but
      excluding communication that is conspicuously marked or otherwise
      designated in writing by the copyright owner as "Not a Contribution."

      "Contributor" shall mean Licensor and any individual or Legal Entity
      on behalf of whom a Contribution has been received by Licensor and
      subsequently incorporated within the Work.

   2. Grant of Copyright License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      copyright license to reproduce, prepare Derivative Works of,
      publicly display, publicly perform, sublicense, and distribute the
      Work and such Derivative Works in Source or Object form.

   3. Grant of Patent License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      (except as stated in this section) patent license to make, have made,
      use, offer to sell, sell, import, and otherwise transfer the Work,
      where such license applies only to those patent claims licensable
      by such Contributor that are necessarily infringed by their
      Contribution(s) alone or by combination of their Contribution(s)
      with the Work to which such Contribution(s) was submitted. If You
      institute patent litigation against any entity (including a
      cross-claim or counterclaim in a lawsuit) alleging that the Work
      or a Contribution incorporated within the Work constitutes direct
      or contributory patent infringement, then any patent licenses
      granted to You under this License for that Work shall terminate
      as of the date such litigation is filed.

   4. Redistribution. You may reproduce and distribute copies of the
      Work or Derivative Works thereof in any medium, with or without
      modifications, and in Source or Object form, provided that You
      meet the following conditions:

      (a) You must give any other recipients of the Work or
          Derivative Works a copy of this License; and

      (b) You must cause any modified files to carry prominent notices
          stating that You changed the files; and

      (c) You must retain, in the Source form of any Derivative Works
          that You distribute, all copyright, patent, trademark, and
          attribution notices from the Source form of the Work,
          excluding those notices that do not pertain to any part of
          the Derivative Works; and

      (d) If the Work includes a "NOTICE" text file as part of its
          distribution, then any Derivative Works that You distribute must
          include a readable copy of the attribution notices contained
          within such NOTICE file, excluding those notices that do not
          pertain to any part of the Derivative Works, in at least one
          of the following places: within a NOTICE text file distributed
          as part of the Derivative Works; within the Source form or
          documentation, if provided along with the Derivative Works; or,
          within a display generated by the Derivative Works, if and
          wherever such third-party notices normally appear. The contents
          of the NOTICE file are for informational purposes only and
          do not modify the License. You may add Your own attribution
          notices within Derivative Works that You distribute, alongside
          or as an addendum to the NOTICE text from the Work, provided
          that such additional attribution notices cannot be construed
          as modifying the License.

      You may add Your own copyright statement to Your modifications and
      may provide additional or different license terms and conditions
      for use, reproduction, or distribution of Your modifications, or
      for any such Derivative Works as a whole, provided Your use,
      reproduction, and distribution of the Work otherwise complies with
      the conditions stated in this License.

   5. Submission of Contributions. Unless You explicitly state otherwise,
      any Contribution intentionally submitted for inclusion in the Work
      by You to the Licensor shall be under the terms and conditions of
      this License, without any additional terms or conditions.
      Notwithstanding the above, nothing herein shall supersede or modify
      the terms of any separate license agreement you may have executed
      with Licensor regarding such Contributions.

   6. Trademarks. This License does not grant permission to use the trade
      names, trademarks, service marks, or product names of the Licensor,
      except as required for reasonable and customary use in describing the
      origin of the Work and reproducing the content of the NOTICE file.

   7. Disclaimer of Warranty. Unless required by applicable law or
      agreed to in writing, Licensor provides the Work (and each
      Contributor provides its Contributions) on an "AS IS" BASIS,
      WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or
      implied, including, without limitation, any warranties or conditions
      of TITLE, NON-INFRINGEMENT, MERCHANTABILITY, or FITNESS FOR A
      PARTICULAR PURPOSE. You are solely responsible for determining the
      appropriateness of using or redistributing the Work and assume any
      risks associated with Your exercise of permissions under this License.

   8. Limitation of Liability. In no event and under no legal theory,
      whether in tort (including negligence), contract, or otherwise,
      unless required by applicable law (such as deliberate and grossly
      negligent acts) or agreed to in writing, shall any Contributor be
      liable to You for damages, including any direct, indirect, special,
      incidental, or consequential damages of any character arising as a
      result of this License or out of the use or inability to use the
      Work (including but not limited to damages for loss of goodwill,
      work stoppage, computer failure or malfunction, or any and all
      other commercial damages or losses), even if such Contributor
      has been advised of the possibility of such damages.

   9. Accepting Warranty or Additional Liability. While redistributing
      the Work or Derivative Works thereof, You may choose to offer,
      and charge a fee for, acceptance of support, warranty, indemnity,
      or other liability obligations and/or rights consistent with this
      License. However, in accepting such obligations, You may act only
      on Your own behalf and on Your sole responsibility, not on behalf
      of any other Contributor, and only if You agree to indemnify,
      defend, and hold each Contributor harmless for any liability
      incurred by, or claims asserted against, such Contributor by reason
      of your accepting any such warranty or additional liability.

   END OF TERMS AND CONDITIONS
"""

KEY_DEPENDENCY_ORDER = (
    "nsh-core",
    "nsh-base",
    "nsh-engine",
    "nsh-platform-windows",
    "nsh-longbridge",
    "nsh-testing",
    "ed25519-dalek",
    "reqwest",
    "tokio",
    "chrono",
    "windows-sys",
    "zip",
    "ring",
    "winx",
)


def _package_selected_branch(package: dict) -> tuple[str, tuple[str, ...]]:
    expression = (package.get("license") or "").strip()
    license_file = (package.get("license_file") or "").strip()
    if not expression and license_file:
        label = f"LicenseRef-file:{license_file}"
        return label, (label,)
    chosen = selected_licenses(expression)
    return " AND ".join(chosen), chosen


def load_locked_metadata(root: Path = ROOT) -> dict:
    proc = run_quiet(
        ["cargo", "metadata", "--locked", "--format-version", "1"],
        cwd=root,
        capture=True,
        check=True,
    )
    return json.loads(proc.stdout)


def render_third_party_notices(root: Path = ROOT, metadata: dict | None = None) -> str:
    data = metadata if metadata is not None else load_locked_metadata(root)
    workspace = set(data["workspace_members"])
    packages = [p for p in data["packages"] if p["id"] not in workspace]
    lock_bytes = (root / "Cargo.lock").read_bytes().replace(b"\r\n", b"\n")
    lock_sha256 = hashlib.sha256(lock_bytes).hexdigest()

    branch_counts: Counter[str] = Counter()
    branch_examples: dict[str, list[tuple[str, str]]] = {}
    mpl_packages: list[dict] = []
    key_packages: dict[str, list[tuple[str, str, str]]] = {}

    for pkg in sorted(packages, key=lambda p: (p["name"], p["version"])):
        selected, obligations = _package_selected_branch(pkg)
        branch_counts[selected] += 1
        branch_examples.setdefault(selected, []).append((pkg["name"], pkg["version"]))
        if "MPL-2.0" in obligations:
            mpl_packages.append(pkg)
        if pkg["name"] in KEY_DEPENDENCY_ORDER:
            expr = (pkg.get("license") or f"license-file:{pkg.get('license_file') or ''}").strip()
            key_packages.setdefault(pkg["name"], []).append((pkg["version"], expr, selected))

    lines: list[str] = [
        "DELTA - Third-Party Open Source Software Notices",
        "================================================",
        "",
        "DELTA is licensed under the MIT License (see LICENSE).",
        f"The current graph from `cargo metadata --locked --format-version 1` has {len(workspace)} workspace",
        f"packages + {len(packages)} resolved third-party dependency packages (Cargo.lock SHA-256, LF:",
        f"{lock_sha256}). Every package",
        "build regenerates and bundles the complete inventory via",
        "`scripts/collect_third_party_licenses.py`, so the `third-party-licenses/` directory",
        "of each installer/package is authoritative.",
        "",
        f"1. Summary of Selected License Branches ({len(packages)} Packages)",
        "-" * (len(f"1. Summary of Selected License Branches ({len(packages)} Packages)")),
    ]

    for label, count in sorted(branch_counts.items(), key=lambda kv: (-kv[1], kv[0])):
        noun = "package" if count == 1 else "packages"
        suffix = ""
        if label == "Apache-2.0":
            suffix = " (see Section 5 for full Apache-2.0 license text)"
        elif label == "MPL-2.0":
            suffix = " (see Section 2 below)"
        elif count <= 3:
            listed = ", ".join(f"`{name}` v{ver}" for name, ver in branch_examples[label])
            suffix = f" ({listed})"
        lines.append(f"- {label}: {count} {noun}{suffix}")

    lines.extend([
        "",
        "Each distributed package includes third-party-licenses/ with per-package",
        "ATTRIBUTION.json, all original notices found in the locked source, and texts",
        "for every selected AND obligation. OR selection does not discard AND terms.",
        "Packages without an original license file in the locked crate use a labelled",
        "fallback: pinned SPDX standard license text plus a complete locked source",
        "archive. SPDX license-list-data v3.28.0 is pinned to",
        f"{SPDX_COMMIT}; text and source SHA-256 values,",
        "upstream commit identities and fallback flags are recorded in the inventory.",
        "",
        "2. Mozilla Public License 2.0 (MPL-2.0) Source Availability Notice (`OSS-11`)",
        "-----------------------------------------------------------------------------",
    ])

    if mpl_packages:
        lines.append("The following unmodified crates in `Cargo.lock` are licensed under the Mozilla")
        lines.append("Public License, Version 2.0 (https://mozilla.org/MPL/2.0/):")
        lines.append("")
        for pkg in mpl_packages:
            repo = pkg.get("repository") or "see crates.io metadata"
            lines.append(f"- `{pkg['name']}` v{pkg['version']}")
            lines.append(f"  - Upstream Repository: {repo}")
            lines.append(
                f"  - Crates.io Source Archive: https://static.crates.io/crates/{pkg['name']}/{pkg['name']}-{pkg['version']}.crate"
            )
        lines.append("")
        lines.append("DELTA makes zero modifications to the source files of these MPL-2.0 crates.")
    else:
        lines.append("No MPL-2.0 crates are present in the current locked dependency graph.")

    lines.extend([
        "",
        "3. Key Direct & Transitive Dependencies",
        "---------------------------------------",
    ])
    for name in KEY_DEPENDENCY_ORDER:
        for version, expr, selected in key_packages.get(name, []):
            if expr == selected:
                lines.append(f"- `{name}` v{version} ({selected})")
            else:
                lines.append(f"- `{name}` v{version} ({expr}, {selected} selected)")

    lines.extend([
        "",
        "4. Installer: NSIS (Nullsoft Scriptable Install System)",
        "-------------------------------------------------------",
        "DELTA installers (`*-setup-*-x64.exe`) are built with NSIS 3.13",
        "(https://nsis.sourceforge.io/) and contain its installer stub, its System and",
        "nsExec plug-ins and its zlib compression module, Copyright (C) 1999-2026",
        "Contributors. These parts are licensed under the zlib/libpng license:",
        "",
        "  This software is provided 'as-is', without any express or implied warranty.",
        "  In no event will the authors be held liable for any damages arising from the",
        "  use of this software.",
        "",
        "  Permission is granted to anyone to use this software for any purpose,",
        "  including commercial applications, and to alter it and redistribute it",
        "  freely, subject to the following restrictions:",
        "",
        "  1. The origin of this software must not be misrepresented; you must not",
        "     claim that you wrote the original software. If you use this software in",
        "     a product, an acknowledgment in the product documentation would be",
        "     appreciated but is not required.",
        "  2. Altered source versions must be plainly marked as such, and must not be",
        "     misrepresented as being the original software.",
        "  3. This notice may not be removed or altered from any source distribution.",
        "",
        "The installers do not use NSIS's LZMA (CPL-1.0) or bzip2 compression modules.",
        "",
        "5. Full Text of the Apache License, Version 2.0 (for Third-Party Components)",
        "----------------------------------------------------------------------------",
        "Because DELTA itself is licensed under the MIT License (see LICENSE), the full",
        "text of the Apache License, Version 2.0 is reproduced verbatim below for all",
        "compiled/bundled Apache-2.0 third-party dependencies (including `nsh-*` and",
        "`nsh-longbridge`). Any original `LICENSE*` or `NOTICE*` files in locked",
        "dependencies are also automatically collected into `third-party-licenses/` by",
        "every package build.",
        "",
        APACHE_2_0_TEXT.rstrip("\n"),
    ])
    return "\n".join(lines) + "\n"


def _extract_dep_names(table: dict) -> set[str]:
    names: set[str] = set()
    if not isinstance(table, dict):
        return names
    for dep_key, spec in table.items():
        if isinstance(spec, dict) and isinstance(spec.get("package"), str) and spec["package"].strip():
            names.add(spec["package"].strip())
        else:
            names.add(str(dep_key))
    return names


def workspace_direct_dependencies(root: Path = ROOT) -> set[str]:
    """Return every third-party direct dependency declared in root and member Cargo.toml files."""
    root_manifest = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8-sig"))
    workspace = root_manifest.get("workspace", {})
    members = list(workspace.get("members", []))
    member_names: set[str] = set()
    deps: set[str] = set()

    deps.update(_extract_dep_names(workspace.get("dependencies", {})))

    for member in members:
        member_toml = root / member / "Cargo.toml"
        if not member_toml.is_file():
            continue
        pkg_data = tomllib.loads(member_toml.read_text(encoding="utf-8-sig"))
        pkg_name = pkg_data.get("package", {}).get("name")
        if isinstance(pkg_name, str) and pkg_name:
            member_names.add(pkg_name)
        for section in ("dependencies", "build-dependencies", "dev-dependencies"):
            deps.update(_extract_dep_names(pkg_data.get(section, {})))
        targets = pkg_data.get("target", {})
        if isinstance(targets, dict):
            for target_cfg in targets.values():
                if isinstance(target_cfg, dict):
                    for section in ("dependencies", "build-dependencies", "dev-dependencies"):
                        deps.update(_extract_dep_names(target_cfg.get(section, {})))

    return deps - member_names


def audit_third_party_notices(
    root: Path = ROOT,
    notices_path: Path | None = None,
    metadata: dict | None = None,
) -> list[str]:
    """Audit Cargo.toml / Cargo.lock <-> THIRD-PARTY-NOTICES.txt coverage, licenses, and byte drift."""
    errors: list[str] = []
    target_notices = notices_path if notices_path is not None else (root / "THIRD-PARTY-NOTICES.txt")
    data = metadata if metadata is not None else load_locked_metadata(root)
    workspace_ids = set(data.get("workspace_members", []))
    resolved_third_party = [p for p in data.get("packages", []) if p.get("id") not in workspace_ids]
    resolved_names = {p["name"] for p in resolved_third_party}

    # 1. Verify Cargo.toml direct dependencies are 100% covered by Cargo.lock metadata.
    if (root / "Cargo.toml").is_file():
        declared_direct = workspace_direct_dependencies(root)
        missing_from_lock = sorted(declared_direct - resolved_names)
        if missing_from_lock:
            errors.append(
                "Cargo.toml direct dependencies missing from Cargo.lock metadata: "
                + ", ".join(missing_from_lock)
            )

    # 2. Verify every locked third-party crate satisfies the permissive license allowlist.
    for pkg in sorted(resolved_third_party, key=lambda p: (p["name"], p["version"])):
        try:
            _package_selected_branch(pkg)
        except ValueError as exc:
            errors.append(f"disallowed or undocumented license for {pkg['name']} v{pkg['version']}: {exc}")

    # 3. Verify THIRD-PARTY-NOTICES.txt exists, uses LF, matches Cargo.lock digest & rendered notices.
    if not target_notices.is_file():
        errors.append(f"{target_notices.name} is missing")
        return errors

    actual_bytes = target_notices.read_bytes()
    if b"\r" in actual_bytes:
        errors.append(f"{target_notices.name} contains CRLF line endings")

    if not errors:
        rendered = render_third_party_notices(root, data)
        expected_bytes = rendered.encode("utf-8")
        lock_sha256 = hashlib.sha256(
            (root / "Cargo.lock").read_bytes().replace(b"\r\n", b"\n")
        ).hexdigest()
        actual_text = actual_bytes.decode("utf-8", errors="replace")
        if lock_sha256 not in actual_text:
            errors.append(f"{target_notices.name} Cargo.lock SHA-256 drifted from current Cargo.lock")
        if f"+ {len(resolved_third_party)} resolved third-party dependency packages" not in actual_text:
            errors.append(
                f"{target_notices.name} resolved package count drifted (expected {len(resolved_third_party)})"
            )
        if actual_bytes != expected_bytes:
            errors.append(f"{target_notices.name} is out of date; run --write")
    return errors


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--metadata", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--write", action="store_true", help="regenerate THIRD-PARTY-NOTICES.txt from Cargo.lock")
    parser.add_argument("--check", action="store_true", help="verify THIRD-PARTY-NOTICES.txt and locked licenses")
    parser.add_argument("--notices", type=Path, default=ROOT / "THIRD-PARTY-NOTICES.txt")
    args = parser.parse_args(argv)

    if args.write and args.check:
        parser.error("cannot combine --write and --check")
    if args.write:
        metadata = json.loads(args.metadata.read_bytes()) if args.metadata else None
        rendered = render_third_party_notices(ROOT, metadata)
        expected_bytes = rendered.encode("utf-8")
        args.notices.write_bytes(expected_bytes)
        print(json.dumps({"status": "written", "path": args.notices.name, "bytes": len(expected_bytes)}))
        return 0
    if args.check:
        metadata = json.loads(args.metadata.read_bytes()) if args.metadata else None
        errors = audit_third_party_notices(ROOT, args.notices, metadata)
        if errors:
            print(json.dumps({"status": "failed", "error": "; ".join(errors), "errors": errors}))
            return 1
        actual_bytes = args.notices.read_bytes()
        print(json.dumps({"status": "passed", "path": args.notices.name, "bytes": len(actual_bytes)}))
        return 0

    if not args.metadata or not args.output:
        parser.error("either --write/--check or both --metadata and --output are required")

    metadata_bytes = args.metadata.read_bytes()
    data = json.loads(metadata_bytes)
    workspace = set(data["workspace_members"])
    packages = [p for p in data["packages"] if p["id"] not in workspace]
    args.output.mkdir(parents=True, exist_ok=False)
    results, errors = [], []
    with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
        futures = {pool.submit(collect, package, args.output): package["name"] for package in packages}
        for future in concurrent.futures.as_completed(futures):
            try:
                results.append(future.result())
            except Exception as error:
                errors.append(str(error))
    manifest = {"schema_version": 2, "metadata_sha256": hashlib.sha256(metadata_bytes).hexdigest(),
                "spdx_license_list_commit": SPDX_COMMIT,
                "collected_at": dt.datetime.now(dt.timezone.utc).isoformat(),
                "packages": sorted(results, key=lambda p: (p["name"], p["version"], p["source_id"])), "errors": sorted(errors)}
    (args.output / "manifest.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps({"collected": len(results), "expected": len(packages), "errors": sorted(errors)}, ensure_ascii=False))
    return 1 if errors else 0


if __name__ == "__main__":
    raise SystemExit(main())
