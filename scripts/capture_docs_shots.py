"""Deterministic headless NSH UI screenshot capture & verification wrapper (D-25 quiet).

Standard library only (Python 3.12+). Invokes `delta-desktop`'s `uishots` test target with
`DELTA_EXPORT_DOCS_SHOTS=1` to run all headless layout/geometry assertions and export crisp
Direct2D/DirectWrite offscreen PNGs into `docs/assets/` (3-zone K-Line Chart Pro & Dual-Pane
Data Workbench, dual Light/Dark themes).

    python -B scripts/capture_docs_shots.py
    python -B scripts/capture_docs_shots.py --check
"""

from __future__ import annotations

import argparse
import struct
import sys
from pathlib import Path

from _quiet import run_quiet

ROOT = Path(__file__).resolve().parents[1]
ASSETS_DIR = ROOT / "docs" / "assets"
EXPECTED_PAIRS = (
    ("hero-shell-light.png", "hero-shell-dark.png"),
    ("data-workbench-light.png", "data-workbench-dark.png"),
)
EXPECTED_SHOTS = tuple(name for pair in EXPECTED_PAIRS for name in pair)
PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
EXPECTED_SIZE = (1920, 1200)


def read_png_dimensions(path: Path) -> tuple[int, int]:
    """Read and validate PNG signature and IHDR width/height."""
    data = path.read_bytes()
    if len(data) < 24 or data[:8] != PNG_SIGNATURE or data[12:16] != b"IHDR":
        raise ValueError(f"{path.name}: not a valid PNG file")
    width, height = struct.unpack(">II", data[16:24])
    return width, height


def verify_exported_shots(assets_dir: Path = ASSETS_DIR) -> list[str]:
    """Validate that expected dual-theme hero & workbench shots exist, are valid PNGs, and differ."""
    errors: list[str] = []
    payloads: dict[str, bytes] = {}
    for name in EXPECTED_SHOTS:
        path = assets_dir / name
        if not path.is_file():
            errors.append(f"missing screenshot: {path.as_posix()}")
            continue
        try:
            width, height = read_png_dimensions(path)
        except (OSError, ValueError) as exc:
            errors.append(str(exc))
            continue
        if (width, height) != EXPECTED_SIZE:
            errors.append(
                f"{name}: expected {EXPECTED_SIZE[0]}x{EXPECTED_SIZE[1]}, got {width}x{height}"
            )
        raw = path.read_bytes()
        if len(raw) <= 4096:
            errors.append(f"{name}: suspiciously small PNG ({len(raw)} bytes)")
        payloads[name] = raw

    for light_name, dark_name in EXPECTED_PAIRS:
        if light_name in payloads and dark_name in payloads:
            if payloads[light_name] == payloads[dark_name]:
                errors.append(f"{light_name} and {dark_name} must not be identical")
    if (
        "hero-shell-dark.png" in payloads
        and "data-workbench-dark.png" in payloads
        and payloads["hero-shell-dark.png"] == payloads["data-workbench-dark.png"]
    ):
        errors.append("hero-shell-dark.png and data-workbench-dark.png must not be identical")
    return errors


def capture(root: Path = ROOT) -> int:
    """Run headless geometry assertions and export dual-theme PNGs via cargo test."""
    command = [
        "cargo",
        "test",
        "-p",
        "delta-desktop",
        "--test",
        "uishots",
        "--locked",
    ]
    result = run_quiet(
        command,
        cwd=root,
        timeout=600,
        capture=False,
        check=False,
        extra_env={
            "DELTA_EXPORT_DOCS_SHOTS": "1",
            "CARGO_BUILD_JOBS": "4",
            "CARGO_INCREMENTAL": "0",
        },
    )
    if result.returncode != 0:
        return result.returncode
    errors = verify_exported_shots(root / "docs" / "assets")
    if errors:
        for err in errors:
            print(f"FAIL: {err}", file=sys.stderr)
        return 1
    print(
        "PASS: exported and verified docs/assets/hero-shell-{light,dark}.png and "
        "docs/assets/data-workbench-{light,dark}.png (1920x1200)."
    )
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--check",
        action="store_true",
        help="only verify existing exported PNGs under docs/assets/ without invoking cargo",
    )
    args = parser.parse_args(argv)
    if args.check:
        errors = verify_exported_shots(ASSETS_DIR)
        if errors:
            for err in errors:
                print(f"FAIL: {err}", file=sys.stderr)
            return 1
        print(
            "PASS: docs/assets/hero-shell-{light,dark}.png and "
            "docs/assets/data-workbench-{light,dark}.png verified."
        )
        return 0
    return capture(ROOT)


if __name__ == "__main__":
    raise SystemExit(main())
