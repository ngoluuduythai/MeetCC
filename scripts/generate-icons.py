#!/usr/bin/env python3
"""Rasterize the MeetCC caption-bubble logo into PNG and macOS icon assets."""

from __future__ import annotations

import math
import struct
import subprocess
import sys
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ASSETS = ROOT / "assets"
EXT_ICONS = ROOT / "extension" / "icons"

CANVAS = (0x10, 0x17, 0x22, 255)
ACCENT = (0x28, 0x5A, 0xCC, 255)
WHITE = (0xF4, 0xF7, 0xFB, 255)
LIVE = (0x59, 0xC7, 0x9E, 255)

MAC_ICONSET = (
    ("icon_16x16.png", 16),
    ("icon_16x16@2x.png", 32),
    ("icon_32x32.png", 32),
    ("icon_32x32@2x.png", 64),
    ("icon_128x128.png", 128),
    ("icon_128x128@2x.png", 256),
    ("icon_256x256.png", 256),
    ("icon_256x256@2x.png", 512),
    ("icon_512x512.png", 512),
    ("icon_512x512@2x.png", 1024),
)
EXT_SIZES = (16, 32, 48, 128)


def write_png(path: Path, width: int, height: int, rgba: bytes) -> None:
    def chunk(tag: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)

    raw = b"".join(b"\x00" + rgba[y * width * 4 : (y + 1) * width * 4] for y in range(height))
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    path.write_bytes(
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


def cover_round_rect(px: float, py: float, x: float, y: float, w: float, h: float, r: float) -> float:
    cx = min(max(px, x + r), x + w - r)
    cy = min(max(py, y + r), y + h - r)
    return 1.0 if math.hypot(px - cx, py - cy) <= r else 0.0


def cover_circle(px: float, py: float, cx: float, cy: float, r: float) -> float:
    return 1.0 if math.hypot(px - cx, py - cy) <= r else 0.0


def cover_triangle(px: float, py: float, a: tuple[float, float], b: tuple[float, float], c: tuple[float, float]) -> float:
    def edge(p: tuple[float, float], q: tuple[float, float], r: tuple[float, float]) -> float:
        return (r[0] - p[0]) * (q[1] - p[1]) - (r[1] - p[1]) * (q[0] - p[0])

    p = (px, py)
    w0 = edge(b, c, p)
    w1 = edge(c, a, p)
    w2 = edge(a, b, p)
    if (w0 >= 0 and w1 >= 0 and w2 >= 0) or (w0 <= 0 and w1 <= 0 and w2 <= 0):
        return 1.0
    return 0.0


def blend(dst: list[int], src: tuple[int, int, int, int], alpha: float) -> None:
    if alpha <= 0:
        return
    src_a = (src[3] / 255.0) * alpha
    dst_a = dst[3] / 255.0
    out_a = src_a + dst_a * (1.0 - src_a)
    if out_a <= 0:
        dst[:] = [0, 0, 0, 0]
        return
    for i in range(3):
        dst[i] = int(round((src[i] * src_a + dst[i] * dst_a * (1.0 - src_a)) / out_a))
    dst[3] = int(round(out_a * 255))


def render(size: int) -> bytes:
    scale = 8 if size <= 32 else 4 if size <= 128 else 2
    hi = size * scale
    pixels = [[CANVAS[0], CANVAS[1], CANVAS[2], 255] for _ in range(hi * hi)]

    def paint(coverage_fn, color: tuple[int, int, int, int]) -> None:
        for y in range(hi):
            py = (y + 0.5) / hi
            for x in range(hi):
                px = (x + 0.5) / hi
                blend(pixels[y * hi + x], color, coverage_fn(px, py))

    # Speech-bubble body, tail, caption bars, and live dot in unit coordinates.
    paint(lambda x, y: cover_round_rect(x, y, 0.16, 0.20, 0.68, 0.50, 0.10), ACCENT)
    paint(lambda x, y: cover_triangle(x, y, (0.28, 0.66), (0.28, 0.84), (0.46, 0.66)), ACCENT)
    paint(lambda x, y: cover_round_rect(x, y, 0.28, 0.36, 0.40, 0.08, 0.04), WHITE)
    paint(lambda x, y: cover_round_rect(x, y, 0.28, 0.50, 0.26, 0.08, 0.04), WHITE)
    paint(lambda x, y: cover_circle(x, y, 0.735, 0.285, 0.048), LIVE)

    out = bytearray(size * size * 4)
    for y in range(size):
        for x in range(size):
            acc = [0, 0, 0, 0]
            for oy in range(scale):
                for ox in range(scale):
                    src = pixels[(y * scale + oy) * hi + (x * scale + ox)]
                    for i in range(4):
                        acc[i] += src[i]
            count = scale * scale
            idx = (y * size + x) * 4
            for i in range(4):
                out[idx + i] = acc[i] // count
    return bytes(out)


def main() -> int:
    ASSETS.mkdir(parents=True, exist_ok=True)
    EXT_ICONS.mkdir(parents=True, exist_ok=True)

    master = ASSETS / "meetcc-logo.png"
    write_png(master, 1024, 1024, render(1024))
    write_png(ASSETS / "meetcc-logo-256.png", 256, 256, render(256))

    for size in EXT_SIZES:
        write_png(EXT_ICONS / f"icon{size}.png", size, size, render(size))

    iconset = ASSETS / "AppIcon.iconset"
    if iconset.exists():
        for child in iconset.iterdir():
            child.unlink()
    else:
        iconset.mkdir()
    for name, size in MAC_ICONSET:
        write_png(iconset / name, size, size, render(size))

    icns = ASSETS / "AppIcon.icns"
    subprocess.run(["iconutil", "-c", "icns", str(iconset), "-o", str(icns)], check=True)
    for child in iconset.iterdir():
        child.unlink()
    iconset.rmdir()

    print(f"wrote {master}")
    print(f"wrote {icns}")
    print(f"wrote extension icons in {EXT_ICONS}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
