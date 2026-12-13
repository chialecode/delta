"""Offline regressions for scripts/capture_docs_shots.py."""

from __future__ import annotations

import struct
import tempfile
import unittest
from pathlib import Path

import capture_docs_shots


def _fake_png(width: int, height: int, fill_byte: bytes, extra_len: int = 5000) -> bytes:
    ihdr = struct.pack(">II", width, height) + b"\x08\x06\x00\x00\x00"
    return (
        capture_docs_shots.PNG_SIGNATURE
        + struct.pack(">I", len(ihdr))
        + b"IHDR"
        + ihdr
        + (fill_byte * extra_len)
    )


class CaptureDocsShotsTests(unittest.TestCase):
    def test_verify_exported_shots_accepts_distinct_valid_pngs(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            assets = Path(tmp)
            (assets / "hero-shell-light.png").write_bytes(_fake_png(1920, 1200, b"L"))
            (assets / "hero-shell-dark.png").write_bytes(_fake_png(1920, 1200, b"D"))
            (assets / "data-workbench-light.png").write_bytes(_fake_png(1920, 1200, b"W"))
            (assets / "data-workbench-dark.png").write_bytes(_fake_png(1920, 1200, b"B"))
            self.assertEqual(capture_docs_shots.verify_exported_shots(assets), [])

    def test_verify_exported_shots_rejects_missing_wrong_size_or_identical_pngs(self):
        with tempfile.TemporaryDirectory(prefix="delta-script-test-") as tmp:
            assets = Path(tmp)
            errs = capture_docs_shots.verify_exported_shots(assets)
            self.assertEqual(len(errs), 4)

            same = _fake_png(1920, 1200, b"X")
            (assets / "hero-shell-light.png").write_bytes(same)
            (assets / "hero-shell-dark.png").write_bytes(same)
            (assets / "data-workbench-light.png").write_bytes(_fake_png(1920, 1200, b"W"))
            (assets / "data-workbench-dark.png").write_bytes(_fake_png(1920, 1200, b"B"))
            errs = capture_docs_shots.verify_exported_shots(assets)
            self.assertTrue(any("identical" in e for e in errs), errs)

            (assets / "hero-shell-dark.png").write_bytes(_fake_png(800, 600, b"Y"))
            errs = capture_docs_shots.verify_exported_shots(assets)
            self.assertTrue(any("expected 1920x1200, got 800x600" in e for e in errs), errs)


if __name__ == "__main__":
    unittest.main()
