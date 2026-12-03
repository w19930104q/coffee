#!/usr/bin/env python3
"""Generate deterministic pixel fixtures for the icon hot-update verification.

The generated PNGs are intentionally tiny and fully opaque. Each icon has a
distinct base color plus hard-edged markers, so a one-pixel index or
orientation mistake is visible in an exact pixel comparison.
"""

from __future__ import annotations

import struct
import zlib
from pathlib import Path


WIDTH = 16
HEIGHT = 16


def chunk(kind: bytes, data: bytes) -> bytes:
    return (
        struct.pack(">I", len(data))
        + kind
        + data
        + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)
    )


def write_png(path: Path, pixels: list[list[tuple[int, int, int, int]]]) -> None:
    raw = b"".join(b"\x00" + b"".join(bytes(pixel) for pixel in row) for row in pixels)
    header = struct.pack(">IIBBBBB", WIDTH, HEIGHT, 8, 6, 0, 0, 0)
    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(raw, level=9))
        + chunk(b"IEND", b"")
    )
    path.write_bytes(png)


def darken(color: tuple[int, int, int], factor: float) -> tuple[int, int, int]:
    return tuple(max(0, min(255, round(channel * factor))) for channel in color)  # type: ignore[return-value]


def icon_pixel(kind: str, slot: int, x: int, y: int) -> tuple[int, int, int, int]:
    palettes = {
        "a": [(214, 64, 64), (52, 157, 224), (244, 190, 54)],
        "b": [(34, 197, 139), (147, 83, 235), (236, 72, 153)],
        "c": [(242, 245, 250), (52, 157, 224), (244, 190, 54)],
    }
    marker = (255, 255, 255) if kind == "a" else (17, 24, 39)
    color = palettes[kind][slot]

    if (x + y) % 5 == 0:
        color = darken(color, 0.58)

    if x == 0 or y == 0 or x == WIDTH - 1 or y == HEIGHT - 1:
        color = darken(color, 0.34)

    # A fixed 5x5 label block with a slot-dependent internal pattern.
    if 2 <= x <= 6 and 2 <= y <= 6:
        on_border = x in (2, 6) or y in (2, 6)
        if on_border or (x + 2 * y + slot) % 3 == 0:
            return (*marker, 255)

    # A 6x6 binary code in the bottom-right corner. It makes slot order and
    # replacement generation visible without relying on text rendering.
    if 9 <= x <= 14 and 9 <= y <= 14:
        cell_x = (x - 9) // 2
        cell_y = (y - 9) // 2
        generation_bit = 0 if kind == "a" else 1
        bit = (cell_x + cell_y + slot + generation_bit) % 2
        if bit:
            return (17, 24, 39, 255)
        color = darken(color, 0.72)

    return (*color, 255)


def make_icon(kind: str, slot: int) -> list[list[tuple[int, int, int, int]]]:
    return [
        [icon_pixel(kind, slot, x, y) for x in range(WIDTH)]
        for y in range(HEIGHT)
    ]


def main() -> None:
    output_dir = Path(__file__).resolve().parents[1] / "tests" / "fixtures" / "icons"
    output_dir.mkdir(parents=True, exist_ok=True)

    for slot in range(3):
        write_png(output_dir / f"group-a-{slot}.png", make_icon("a", slot))
        write_png(output_dir / f"group-b-{slot}.png", make_icon("b", slot))

    write_png(output_dir / "single-c-0.png", make_icon("c", 0))
    (output_dir / "corrupt.png").write_bytes(b"not-a-valid-png-icon\n")

    print(f"Wrote deterministic icon fixtures to {output_dir}")


if __name__ == "__main__":
    main()
