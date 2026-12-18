"""Generate app icons (PNG + ICO) without third-party imaging libraries.

Usage: python scripts/gen_icons.py crates/app/icons
"""
from __future__ import annotations

import os
import struct
import sys
import zlib


def render(size: int) -> bytes:
    """Rounded-square gradient badge with three candlesticks (green / red / green)."""
    px = bytearray(size * size * 4)
    r = size * 0.22  # corner radius
    # palette: deep navy -> teal gradient, teal/mint accents
    c1 = (11, 23, 48)
    c2 = (13, 92, 99)
    candles = [
        # (center x, body top, body bottom, wick top, wick bottom, color, width)
        (0.30, 0.44, 0.72, 0.33, 0.80, (52, 211, 153), 0.085),   # green up
        (0.50, 0.36, 0.62, 0.27, 0.70, (248, 113, 113), 0.085),  # red down
        (0.70, 0.24, 0.56, 0.17, 0.66, (94, 234, 212), 0.085),   # green up (tallest)
    ]
    for y in range(size):
        for x in range(size):
            # rounded rect coverage
            dx = max(r - x, x - (size - 1 - r), 0)
            dy = max(r - y, y - (size - 1 - r), 0)
            dist = (dx * dx + dy * dy) ** 0.5
            cov = max(0.0, min(1.0, r - dist + 0.5)) if (dx > 0 or dy > 0) else 1.0
            if cov <= 0:
                continue
            t = (x + y) / (2 * (size - 1))
            bg = tuple(int(c1[i] + (c2[i] - c1[i]) * t) for i in range(3))
            # subtle diagonal sheen
            sheen = max(0.0, 1.0 - abs((x / size) - (y / size) * 0.4 - 0.15) * 3.0) * 0.08
            bg = tuple(min(255, int(bg[i] + 255 * sheen)) for i in range(3))
            col = bg + (255,)
            nx, ny = x / size, y / size
            for cx, bt, bb, wt, wb, cc, cw in candles:
                hw = cw / 2
                # wick
                if abs(nx - cx) <= cw * 0.12 and wt <= ny <= wb:
                    col = cc + (255,)
                # body
                if abs(nx - cx) <= hw and bt <= ny <= bb:
                    light = 1.0 - (ny - bt) / max(1e-6, bb - bt) * 0.18
                    col = tuple(min(255, int(v * light)) for v in cc) + (255,)
            px[(y * size + x) * 4:(y * size + x) * 4 + 4] = bytes(col)
    return bytes(px)


def png_bytes(size: int) -> bytes:
    raw = render(size)
    stride = size * 4
    rows = b"".join(b"\x00" + raw[y * stride:(y + 1) * stride] for y in range(size))

    def chunk(tag: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b"")


def write_ico(path: str, sizes=(16, 24, 32, 48, 64, 128, 256)) -> None:
    imgs = [(s, png_bytes(s)) for s in sizes]
    header = struct.pack("<HHH", 0, 1, len(imgs))
    offset = 6 + 16 * len(imgs)
    entries = b""
    body = b""
    for s, data in imgs:
        entries += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(data), offset + len(body))
        body += data
    with open(path, "wb") as fh:
        fh.write(header + entries + body)


def main() -> None:
    out = sys.argv[1] if len(sys.argv) > 1 else "crates/app/icons"
    os.makedirs(out, exist_ok=True)
    for size, name in [(32, "32x32.png"), (128, "128x128.png"), (256, "128x128@2x.png"), (512, "icon.png")]:
        with open(os.path.join(out, name), "wb") as fh:
            fh.write(png_bytes(size))
    write_ico(os.path.join(out, "icon.ico"))
    print(f"icons written to {out}")


if __name__ == "__main__":
    main()
