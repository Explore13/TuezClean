#!/usr/bin/env python3
"""Render TuezClean's app icon and menu bar (tray) icon as transparent PNGs.

No third-party packages: shapes are drawn with signed distance functions and
analytic anti-aliasing, then written as RGBA PNG with zlib.

Usage: python3 -I scripts/generate-icons.py <output-dir>
Outputs: app-icon.png (1024x1024), tray-icon.png (44x44, black template).
"""

import math
import struct
import sys
import zlib
from pathlib import Path

# Arc from 12 o'clock clockwise to ~8 o'clock (screen coordinates, y down).
ARC_START = -math.pi / 2
ARC_END = math.radians(155.2)


def write_png(path: Path, width: int, height: int, pixels: bytearray) -> None:
    def chunk(kind: bytes, data: bytes) -> bytes:
        return (
            struct.pack(">I", len(data))
            + kind
            + data
            + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)
        )

    stride = width * 4
    raw = b"".join(b"\x00" + bytes(pixels[y * stride : (y + 1) * stride]) for y in range(height))
    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )
    path.write_bytes(png)


def coverage(distance: float) -> float:
    """Signed distance (negative = inside) to pixel coverage 0..1."""
    return min(1.0, max(0.0, 0.5 - distance))


def sd_rounded_rect(x: float, y: float, cx: float, cy: float, half: float, radius: float) -> float:
    qx = abs(x - cx) - (half - radius)
    qy = abs(y - cy) - (half - radius)
    outside = math.hypot(max(qx, 0.0), max(qy, 0.0))
    inside = min(max(qx, qy), 0.0)
    return outside + inside - radius


def sd_ring(x: float, y: float, cx: float, cy: float, r: float, width: float) -> float:
    return abs(math.hypot(x - cx, y - cy) - r) - width / 2


def sd_arc(x: float, y: float, cx: float, cy: float, r: float, width: float) -> float:
    angle = math.atan2(y - cy, x - cx)
    if angle < ARC_START:
        angle += 2 * math.pi
    if ARC_START <= angle <= ARC_END:
        return sd_ring(x, y, cx, cy, r, width)
    ends = [(cx + r * math.cos(a), cy + r * math.sin(a)) for a in (ARC_START, ARC_END)]
    return min(math.hypot(x - ex, y - ey) for ex, ey in ends) - width / 2


def over(dst: list[float], color: tuple[float, float, float], alpha: float) -> None:
    """Composite premultiplied-free RGBA 'color' with 'alpha' over dst (r, g, b, a in 0..1)."""
    out_a = alpha + dst[3] * (1 - alpha)
    if out_a <= 0:
        return
    for i in range(3):
        dst[i] = (color[i] * alpha + dst[i] * dst[3] * (1 - alpha)) / out_a
    dst[3] = out_a


def render_app_icon(size: int) -> bytearray:
    s = size / 1024
    top, bottom = (0x2B, 0x6C, 0xB0), (0x1A, 0x36, 0x5D)
    pixels = bytearray(size * size * 4)
    for py in range(size):
        t = py / (size - 1)
        bg = tuple((top[i] + (bottom[i] - top[i]) * t) / 255 for i in range(3))
        for px in range(size):
            x, y = px + 0.5, py + 0.5
            c = [0.0, 0.0, 0.0, 0.0]
            over(c, bg, coverage(sd_rounded_rect(x, y, 512 * s, 512 * s, 412 * s, 185 * s)))
            if c[3] > 0:
                over(c, (1, 1, 1), 0.25 * coverage(sd_ring(x, y, 512 * s, 512 * s, 250 * s, 64 * s)))
                over(c, (1, 1, 1), coverage(sd_arc(x, y, 512 * s, 512 * s, 250 * s, 64 * s)))
                over(c, (1, 1, 1), coverage(math.hypot(x - 512 * s, y - 512 * s) - 56 * s))
            i = (py * size + px) * 4
            pixels[i : i + 4] = bytes(round(v * 255) for v in c)
    return pixels


def render_tray_icon(size: int) -> bytearray:
    """Black shapes on transparent background; macOS tints template images."""
    s = size / 44
    pixels = bytearray(size * size * 4)
    for py in range(size):
        for px in range(size):
            x, y = px + 0.5, py + 0.5
            a = max(
                0.35 * coverage(sd_ring(x, y, 22 * s, 22 * s, 15 * s, 4 * s)),
                coverage(sd_arc(x, y, 22 * s, 22 * s, 15 * s, 4 * s)),
                coverage(math.hypot(x - 22 * s, y - 22 * s) - 4 * s),
            )
            i = (py * size + px) * 4
            pixels[i : i + 4] = bytes((0, 0, 0, round(a * 255)))
    return pixels


def main() -> int:
    if len(sys.argv) != 2:
        print(__doc__)
        return 2
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    write_png(out / "app-icon.png", 1024, 1024, render_app_icon(1024))
    write_png(out / "tray-icon.png", 44, 44, render_tray_icon(44))
    print(f"wrote {out / 'app-icon.png'} and {out / 'tray-icon.png'}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
