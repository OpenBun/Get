#!/usr/bin/env python3
"""Draw the source icon used by `tauri icon`."""

import struct
import zlib
from pathlib import Path


def chunk(tag: bytes, data: bytes) -> bytes:
    return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)


def pixel(x: int, y: int, size: int) -> bytes:
    nx = (x + 0.5) / size
    ny = (y + 0.5) / size
    # Rounded square.
    inset = 0.08
    radius = 0.18
    left, right = inset, 1 - inset
    top, bottom = inset, 1 - inset
    cx = min(max(nx, left + radius), right - radius)
    cy = min(max(ny, top + radius), bottom - radius)
    dx = nx - cx
    dy = ny - cy
    inside = dx * dx + dy * dy <= radius * radius and left <= nx <= right and top <= ny <= bottom
    if not inside:
        return bytes((0, 0, 0, 0))
    # Downward chevron.
    mid = 0.5
    chevron = abs(nx - mid) * 0.72 + 0.36
    on_mark = abs(ny - chevron) < 0.045 and 0.28 < nx < 0.72 and 0.34 < ny < 0.68
    stem = abs(nx - mid) < 0.04 and 0.30 < ny < 0.46
    if on_mark or stem:
        return bytes((16, 18, 16, 255))
    return bytes((236, 234, 226, 255))


def write_png(path: Path, size: int) -> None:
    raw = bytearray()
    for y in range(size):
        raw.append(0)
        for x in range(size):
            raw.extend(pixel(x, y, size))
    data = b"".join(
        [
            b"\x89PNG\r\n\x1a\n",
            chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)),
            chunk(b"IDAT", zlib.compress(bytes(raw), 9)),
            chunk(b"IEND", b""),
        ]
    )
    path.write_bytes(data)


if __name__ == "__main__":
    destination = Path(__file__).resolve().parents[1] / "src-tauri" / "app-icon.png"
    destination.parent.mkdir(parents=True, exist_ok=True)
    write_png(destination, 512)
    print(destination)
