#!/usr/bin/env python3
"""Convert a binary PPM (P6, maxval 255) to PNG, stdlib only.

The headless capture test (capture_test.rs) writes PPM because the
fork test crate has no image encoder in scope; compare.py reads PNG.
Usage: ppm_to_png.py IN.ppm OUT.png
"""

import struct
import sys
import zlib


def chunk(tag, data):
    return (
        struct.pack(">I", len(data))
        + tag
        + data
        + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
    )


def main(argv):
    if len(argv) != 3:
        print(__doc__, file=sys.stderr)
        return 2
    raw = open(argv[1], "rb").read()
    parts = raw.split(b"\n", 3)
    if len(parts) != 4 or parts[0] != b"P6" or parts[2] != b"255":
        print(f"error: {argv[1]} is not a P6/255 PPM", file=sys.stderr)
        return 2
    width, height = (int(v) for v in parts[1].split())
    pixels = parts[3]
    if len(pixels) != width * height * 3:
        print(
            f"error: {argv[1]} has {len(pixels)} pixel bytes, "
            f"expected {width * height * 3}",
            file=sys.stderr,
        )
        return 2
    stride = width * 3
    scanlines = b"".join(
        b"\x00" + pixels[y * stride : (y + 1) * stride] for y in range(height)
    )
    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(scanlines, 6))
        + chunk(b"IEND", b"")
    )
    open(argv[2], "wb").write(png)
    print(f"{argv[2]}: {width}x{height}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
