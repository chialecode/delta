"""Offline regressions for license selection, obligation coverage and cache identity."""

import concurrent.futures
import hashlib
import http.client
import json
import tempfile
import tomllib
import unittest
from pathlib import Path
from unittest.mock import patch

import collect_third_party_licenses as licenses


MIT = b"""Copyright (c) Fixture authors.
Permission is hereby granted, free of charge, to any person obtaining a copy of
this software and associated documentation files, to deal in the Software.
The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software. THE SOFTWARE IS PROVIDED AS IS.
"""
ISC = b"""Copyright (c) Fixture authors.
Permission to use, copy, modify, and/or distribute this software for any purpose
with or without fee is hereby granted, provided that the above copyright notice
and this permission notice appear in all copies. THE SOFTWARE IS PROVIDED AS IS.
"""
APACHE = b"Apache License Version 2.0. Definitions.\n" + b"Standard fixture license.\n" * 20


class LicenseAuditTests(unittest.TestCase):
    def test_exact_identifiers_and_mandatory_conjunctions(self):
        expected = {
            "CC0-1.0 OR MIT-0 OR Apache-2.0": ("Apache-2.0",),
            "(Apache-2.0 OR MIT) AND BSD-3-Clause": ("MIT", "BSD-3-Clause"),
            "(MIT OR Apache-2.0) AND NCSA": ("MIT", "NCSA"),
            "Apache-2.0 AND ISC": ("Apache-2.0", "ISC"),
            "(MIT OR Apache-2.0) AND Unicode-3.0": ("MIT", "Unicode-3.0"),
            "Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT": ("MIT",),
            "Apache-2.0 WITH LLVM-exception": ("Apache-2.0 WITH LLVM-exception",),
            "CDLA-Permissive-2.0": ("CDLA-Permissive-2.0",),
            "MIT / Apache-2.0": ("MIT",),
            "MIT-0": ("MIT-0",),
        }
        for expression, chosen in expected.items():
            with self.subTest(expression=expression):
                self.assertEqual(licenses.selected_licenses(expression), chosen)
        for expression in ("MIT AND GPL-3.0-only", "MIT AND", "(MIT OR ISC", "MIT$", "MIT OR )"):
            with self.subTest(expression=expression), self.assertRaises(ValueError):
                licenses.selected_licenses(expression)

        llvm_text = (
            b"Apache License Version 2.0. Definitions.\n"
            + b"Standard terms.\n" * 15
            + b"--- LLVM Exceptions to the Apache 2.0 License ----\n"
            + b"portions of this Software are embedded into an Object form of such source code.\n"
        )
        cdla_text = (
            b"# Community Data License Agreement - Permissive - Version 2.0\n"
            + b"A Data Recipient may use, modify, and share the Data.\n" * 6
        )
        self.assertTrue(licenses.matches(llvm_text, "Apache-2.0 WITH LLVM-exception"))
        self.assertFalse(licenses.matches(APACHE, "Apache-2.0 WITH LLVM-exception"))
        self.assertTrue(licenses.matches(cdla_text, "CDLA-Permissive-2.0"))
        self.assertFalse(licenses.matches(MIT, "CDLA-Permissive-2.0"))

    def test_notice_alone_does_not_satisfy_mandatory_license(self):
        with tempfile.TemporaryDirectory(prefix="delta-license-regression-") as directory:
            base = Path(directory)
            source = base / "source"
            source.mkdir()
            (source / "Cargo.toml").write_text("[package]\nname='fixture'\n", encoding="utf-8")
            (source / "LICENSE").write_bytes(APACHE)
            (source / "NOTICE").write_text("Copyright Fixture", encoding="utf-8")
            package = {"id": "fixture-id", "name": "fixture", "version": "1.0.0",
                       "license": "Apache-2.0 AND ISC", "manifest_path": str(source / "Cargo.toml")}
            output = base / "output"
            output.mkdir()
            with patch.object(licenses, "CACHE", base / "cache"), patch.object(licenses, "fetch", return_value=ISC):
                result = licenses.collect(package, output)
            self.assertEqual(result["selected_obligations"], ["Apache-2.0", "ISC"])
            self.assertTrue(result["obligation_files"]["ISC"])
            self.assertTrue(result["standard_text_with_source_fallback"])
            originals = result["original_files"]
            self.assertTrue(any(r["file"] == "NOTICE" for r in originals))
            self.assertTrue(any(r["file"] == "original-source.zip" for r in originals))
            self.assertTrue(any(r["origin_type"] == "standard-license-text" for r in originals))

    def test_cache_is_bound_to_source_and_rejects_tampering(self):
        with tempfile.TemporaryDirectory(prefix="delta-license-regression-") as directory:
            base = Path(directory)
            source = base / "source"
            source.mkdir()
            (source / "Cargo.toml").write_text("fixture", encoding="utf-8")
            package = {"id": "fixture-id", "name": "fixture", "version": "1.0.0",
                       "license": "MIT", "manifest_path": str(source / "Cargo.toml")}
            output = base / "one"
            output.mkdir()
            with patch.object(licenses, "CACHE", base / "cache"), patch.object(licenses, "fetch", return_value=MIT):
                first = licenses.collect(package, output)
                (source / "Cargo.toml").write_text("changed source", encoding="utf-8")
                output = base / "two"
                output.mkdir()
                second = licenses.collect(package, output)
                self.assertNotEqual(first["source_id"], second["source_id"])
                cached = base / "cache" / second["source_id"] / "MIT" / "record.json"
                record = json.loads(cached.read_text(encoding="utf-8"))
                record["sha256"] = hashlib.sha256(b"tampered").hexdigest()
                cached.write_text(json.dumps(record), encoding="utf-8")
                output = base / "three"
                output.mkdir()
                with self.assertRaisesRegex(ValueError, "identity/hash"):
                    licenses.collect(package, output)

    def test_license_file_fallback_when_license_is_null(self):
        with tempfile.TemporaryDirectory(prefix="delta-license-regression-") as directory:
            base = Path(directory)
            source = base / "source"
            source.mkdir()
            (source / "Cargo.toml").write_text("[package]\nname='custom'\n", encoding="utf-8")
            (source / "CUSTOM-TERMS.txt").write_text("Custom license terms.\n", encoding="utf-8")
            package = {
                "id": "custom-id",
                "name": "custom",
                "version": "0.1.0",
                "license": None,
                "license_file": "CUSTOM-TERMS.txt",
                "manifest_path": str(source / "Cargo.toml"),
            }
            output = base / "out"
            output.mkdir()
            result = licenses.collect(package, output)
            self.assertEqual(result["selected_obligations"], ["LicenseRef-file:CUSTOM-TERMS.txt"])
            self.assertFalse(result["standard_text_with_source_fallback"])
            self.assertTrue((output / result["directory"] / "CUSTOM-TERMS.txt").is_file())

            bad_pkg = dict(package, license_file="../escape.txt")
            bad_out = base / "out2"
            bad_out.mkdir()
            with self.assertRaises(ValueError):
                licenses.collect(bad_pkg, bad_out)

    def test_fetch_catches_http_exception_and_atomic_cache_survives_concurrency(self):
        licenses.fetch.cache_clear()
        with patch.object(
            licenses.urllib.request,
            "urlopen",
            side_effect=http.client.IncompleteRead(b"truncated"),
        ):
            self.assertIsNone(licenses.fetch("https://example.invalid/license"))

        with tempfile.TemporaryDirectory(prefix="delta-license-regression-") as directory:
            cache = Path(directory) / "cache" / "sid" / "MIT"
            record = {
                "origin_type": "standard-license-text",
                "url": "https://example.invalid",
                "source_id": "sid",
                "spdx": "MIT",
                "sha256": hashlib.sha256(MIT).hexdigest(),
            }

            def worker(_):
                licenses._write_cache_atomic(cache, record, MIT)
                hit = licenses._read_cache(cache, "sid", "MIT", "pkg")
                self.assertIsNotNone(hit)
                self.assertEqual(hit[1], MIT)

            with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
                list(pool.map(worker, range(24)))
            leftovers = [p.name for p in cache.iterdir() if p.name not in ("record.json", "text.txt")]
            self.assertEqual(leftovers, [])

    def test_repository_mit_license_and_third_party_notices_consistency(self):
        root = licenses.ROOT
        license_bytes = (root / "LICENSE").read_bytes()
        self.assertNotIn(b"\r", license_bytes)
        license_text = license_bytes.decode("utf-8")
        self.assertTrue(license_text.startswith("MIT License\n\nCopyright (c) 2026 DELTA\n"))
        self.assertEqual(len(license_text.splitlines()), 21)
        self.assertTrue(licenses.matches(license_bytes, "MIT"))

        root_manifest = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
        self.assertEqual(root_manifest["workspace"]["package"]["license"], "MIT")
        for member in root_manifest["workspace"]["members"]:
            pkg = tomllib.loads((root / member / "Cargo.toml").read_text(encoding="utf-8"))["package"]
            pkg_license = pkg.get("license")
            self.assertTrue(
                pkg_license == "MIT" or pkg_license == {"workspace": True},
                f"{member}/Cargo.toml has unexpected license metadata: {pkg_license!r}",
            )

        for rel in (
            "crates/delta-cli/build.rs",
            "crates/delta-desktop/build.rs",
            "crates/delta-cli/installer/delta.nsi",
        ):
            text = (root / rel).read_text(encoding="utf-8")
            self.assertIn("Copyright (c) 2026 DELTA. MIT.", text, rel)
            self.assertNotIn("Apache-2.0", text, rel)

        notices_bytes = (root / "THIRD-PARTY-NOTICES.txt").read_bytes()
        self.assertNotIn(b"\r", notices_bytes)
        notices_text = notices_bytes.decode("utf-8")
        self.assertIn("DELTA is licensed under the MIT License (see LICENSE).", notices_text)
        for required in (
            "nsh-core",
            "nsh-longbridge",
            "winx",
            "Apache-2.0 WITH LLVM-exception",
            "CDLA-Permissive-2.0",
            "NSIS 3.13",
            "Apache License",
            "Version 2.0, January 2004",
            "END OF TERMS AND CONDITIONS",
        ):
            self.assertIn(required, notices_text)
        self.assertEqual(licenses.main(["--check"]), 0)

    def test_with_expression_spdx_fallback_splits_urls_and_sanitizes_filename(self):
        urls = licenses._spdx_standard_urls("Apache-2.0 WITH LLVM-exception")
        self.assertEqual(len(urls), 2)
        self.assertTrue(urls[0].endswith("/text/Apache-2.0.txt"))
        self.assertTrue(urls[1].endswith("/text/LLVM-exception.txt"))
        for url in urls:
            self.assertNotIn(" ", url)
        self.assertEqual(
            licenses._safe_selection_slug("Apache-2.0 WITH LLVM-exception"),
            "Apache-2.0-WITH-LLVM-exception",
        )

        llvm_exc = (
            b"---- LLVM Exceptions to the Apache 2.0 License ----\n"
            b"As an exception, if, as a result of your compiling your source code, portions\n"
            b"of this Software are embedded into an Object form of such source code, you\n"
            b"may redistribute such embedded portions in such Object form.\n"
        )
        apache_bytes = licenses.APACHE_2_0_TEXT.encode("utf-8")
        with tempfile.TemporaryDirectory(prefix="delta-license-with-") as directory:
            root = Path(directory)
            src = root / "crate"
            src.mkdir()
            (src / "Cargo.toml").write_text('[package]\nname="x"\nversion="0.1.0"\n', encoding="utf-8")
            pkg = {
                "id": "x 0.1.0",
                "name": "x",
                "version": "0.1.0",
                "license": "Apache-2.0 WITH LLVM-exception",
                "manifest_path": str(src / "Cargo.toml"),
            }
            out = root / "out"
            out.mkdir()
            fake_cache = root / "cache"
            def fake_fetch(url: str):
                if url.endswith("/text/Apache-2.0.txt"):
                    return apache_bytes
                if url.endswith("/text/LLVM-exception.txt"):
                    return llvm_exc
                return None

            with patch.object(licenses, "CACHE", fake_cache), patch.object(
                licenses, "fetch", side_effect=fake_fetch
            ):
                attr = licenses.collect(pkg, out)
            self.assertTrue(attr["standard_text_with_source_fallback"])
            self.assertEqual(
                attr["obligation_files"]["Apache-2.0 WITH LLVM-exception"],
                ["collected-Apache-2.0-WITH-LLVM-exception.txt"],
            )
            collected = out / attr["directory"] / "collected-Apache-2.0-WITH-LLVM-exception.txt"
            self.assertTrue(collected.is_file())
            self.assertTrue(licenses.matches(collected.read_bytes(), "Apache-2.0 WITH LLVM-exception"))

    def test_cargo_manifest_lock_and_third_party_notices_coverage_and_drift_audit(self):
        with tempfile.TemporaryDirectory(prefix="delta-license-drift-") as directory:
            root = Path(directory)
            (root / "crates" / "sample-app").mkdir(parents=True)
            (root / "Cargo.toml").write_text(
                '[workspace]\nmembers = ["crates/sample-app"]\n\n'
                '[workspace.dependencies]\nserde = "1.0"\n',
                encoding="utf-8",
                newline="\n",
            )
            (root / "crates" / "sample-app" / "Cargo.toml").write_text(
                '[package]\nname = "sample-app"\nversion = "0.1.0"\n\n'
                '[dependencies]\nserde = { workspace = true }\n'
                'alias_dep = { package = "reqwest", version = "0.13" }\n',
                encoding="utf-8",
                newline="\n",
            )
            (root / "Cargo.lock").write_text("# lock v1\n", encoding="utf-8", newline="\n")

            metadata = {
                "workspace_members": ["sample-app 0.1.0"],
                "packages": [
                    {"id": "sample-app 0.1.0", "name": "sample-app", "version": "0.1.0", "license": "MIT"},
                    {"id": "serde 1.0.229", "name": "serde", "version": "1.0.229", "license": "MIT OR Apache-2.0"},
                    {"id": "reqwest 0.13.5", "name": "reqwest", "version": "0.13.5", "license": "MIT OR Apache-2.0"},
                ],
            }
            notices = root / "THIRD-PARTY-NOTICES.txt"
            rendered = licenses.render_third_party_notices(root, metadata)
            notices.write_bytes(rendered.encode("utf-8"))

            # Clean baseline passes 100%.
            self.assertEqual(licenses.workspace_direct_dependencies(root), {"serde", "reqwest"})
            self.assertEqual(licenses.audit_third_party_notices(root, notices, metadata), [])

            # 1. Removing a dependency entry from THIRD-PARTY-NOTICES.txt triggers drift failure.
            tampered = rendered.replace("- `reqwest` v0.13.5 (MIT OR Apache-2.0, MIT selected)\n", "")
            notices.write_bytes(tampered.encode("utf-8"))
            drift_errors = licenses.audit_third_party_notices(root, notices, metadata)
            self.assertTrue(any("out of date" in e for e in drift_errors), drift_errors)

            # 2. Mutating Cargo.lock without regenerating THIRD-PARTY-NOTICES.txt flags SHA-256 drift.
            notices.write_bytes(rendered.encode("utf-8"))
            (root / "Cargo.lock").write_text("# lock v2 mutated\n", encoding="utf-8", newline="\n")
            lock_errors = licenses.audit_third_party_notices(root, notices, metadata)
            self.assertTrue(any("Cargo.lock SHA-256 drifted" in e for e in lock_errors), lock_errors)

            # 3. Direct Cargo.toml dependency missing from Cargo.lock metadata fails coverage check.
            (root / "Cargo.lock").write_text("# lock v1\n", encoding="utf-8", newline="\n")
            incomplete_meta = {
                "workspace_members": ["sample-app 0.1.0"],
                "packages": [
                    {"id": "sample-app 0.1.0", "name": "sample-app", "version": "0.1.0", "license": "MIT"},
                    {"id": "serde 1.0.229", "name": "serde", "version": "1.0.229", "license": "MIT OR Apache-2.0"},
                ],
            }
            cov_errors = licenses.audit_third_party_notices(root, notices, incomplete_meta)
            self.assertTrue(any("reqwest" in e and "missing from Cargo.lock" in e for e in cov_errors), cov_errors)

            # 4. Forbidden copyleft license in locked metadata fails audit.
            gpl_meta = {
                "workspace_members": ["sample-app 0.1.0"],
                "packages": [
                    *metadata["packages"],
                    {"id": "bad 1.0.0", "name": "bad", "version": "1.0.0", "license": "GPL-3.0-only"},
                ],
            }
            lic_errors = licenses.audit_third_party_notices(root, notices, gpl_meta)
            self.assertTrue(any("disallowed or undocumented license" in e for e in lic_errors), lic_errors)


if __name__ == "__main__":
    unittest.main()
