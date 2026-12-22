#!/usr/bin/env python3
"""Convert a binary PPM (P6, maxval 255) to PNG, stdlib only.

The headless capture test (capture_test.rs) writes PPM because the
fork test crate has no image encoder in scope; compare.py reads PNG.
Usage: ppm_to_png.py IN.ppm OUT.png

Invalid input exits 2 with no output written or replaced: a
0x0 header used to convert exit 0 into a PNG compare.py then
rejects as zero-dimension (or a spliced pair of them reads as
"converted fine"), extra/signed dimension tokens and a missing
input or output directory died as tracebacks (exit 1, no clean
gate signal), and OUT aliasing IN destroyed the capture it had
just read.
"""

import os
import struct
import sys
import tempfile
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
    in_path, out_path = argv[1], argv[2]
    try:
        with open(in_path, "rb") as fh:
            raw = fh.read()
    except OSError as exc:
        print(f"error: cannot read {in_path}: {exc}", file=sys.stderr)
        return 2
    parts = raw.split(b"\n", 3)
    if len(parts) != 4 or parts[0] != b"P6" or parts[2] != b"255":
        print(f"error: {in_path} is not a P6/255 PPM", file=sys.stderr)
        return 2
    dims = parts[1].split()
    # Exactly two unsigned decimal dimensions, both positive:
    # int() alone accepted "+1"/"-1" spellings, an extra token
    # crashed the unpack, and 0x0 produced an invalid PNG at
    # exit 0. The pixel-length check below bounds the product
    # by the input file's own size.
    if len(dims) != 2 or not all(
            d.isdigit() and d.isascii() for d in dims):
        print(f"error: {in_path} has bad dimensions {parts[1]!r}",
              file=sys.stderr)
        return 2
    width, height = (int(d) for d in dims)
    if width == 0 or height == 0:
        print(f"error: {in_path} has zero dimension "
              f"{width}x{height}", file=sys.stderr)
        return 2
    pixels = parts[3]
    if len(pixels) != width * height * 3:
        print(
            f"error: {in_path} has {len(pixels)} pixel bytes, "
            f"expected {width * height * 3}",
            file=sys.stderr,
        )
        return 2
    # Output aliasing the input (same path, symlink, hardlink)
    # destroys the capture; an output directory that does not
    # exist is a caller bug, not a traceback.
    try:
        if os.path.exists(out_path) and os.path.samefile(
                in_path, out_path):
            print(f"error: output aliases input: {out_path}",
                  file=sys.stderr)
            return 2
    except OSError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    out_dir = os.path.dirname(os.path.abspath(out_path))
    if not os.path.isdir(out_dir):
        print(f"error: output directory does not exist: {out_dir}",
              file=sys.stderr)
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
    # Temp file + rename, so a failed write never leaves a
    # truncated PNG for compare.py to misjudge.
    try:
        fd, tmp_name = tempfile.mkstemp(dir=out_dir,
                                        prefix=".ppm-to-png-")
        try:
            with os.fdopen(fd, "wb") as tmp:
                tmp.write(png)
            os.replace(tmp_name, out_path)
        except BaseException:
            try:
                os.unlink(tmp_name)
            except OSError:
                pass
            raise
    except OSError as exc:
        print(f"error: cannot write {out_path}: {exc}",
              file=sys.stderr)
        return 2
    print(f"{out_path}: {width}x{height}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
