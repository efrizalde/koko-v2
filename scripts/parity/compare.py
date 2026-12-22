#!/usr/bin/env python3
"""Compare parity screenshot pairs (reference vs new app).

Stdlib only: PNGs are decoded here (zlib + struct), no PIL or
ImageMagick needed on the capture host. Supports colour types
0/2/3/4/6 at bit depths 1/2/4/8/16, interlaced or not -- anything
a normal screenshot tool or pngquant produces.

Metric: a pixel "differs" when any RGBA channel differs by more
than --tolerance (default 8/255, absorbs antialiasing noise).
Similarity is the percentage of pixels that do not differ. This is
NOT the old framework-compare percentage quoted in the M1-M4 LOGs;
do not mix the two series. Mean/max channel delta are reported
alongside so a low score can be judged (shifted layout vs palette).

Usage:
  compare.py pair REF.png NEW.png [--diff-out DIFF.png]
  compare.py tree [--root parity] [--manifest PATH]
                  [--surface NAME] [--write-diffs] [--allow-missing]

tree mode walks the manifest (scripts/parity/manifest.tsv) and
expects parity/<surface>/{reference,new}/<state>-<theme>-<size>.png
for every listed theme. Files present but not in the manifest are
reported as UNLISTED (warning only; stale shots should be deleted
or added to the manifest, they never count as coverage).

Exit codes, honest by construction:
  0  every expected pair compared and at/above --min-similarity
  1  pairs compared but some below threshold or size-mismatched
  2  missing/unreadable/unsupported input or usage error
     (a missing capture is never a pass; --allow-missing opts out
     of exit 2 for missing files only, they are still listed)
Precedence when several apply: 2 over 1 over 0.

--min-similarity defaults to 95.0 as a starting point only; it has
never been calibrated against a real recapture pair. Calibrate on
the first host run and record the chosen value in the surface LOG.
"""

import argparse
import json
import os
import struct
import sys
import zlib

PNG_SIG = b"\x89PNG\r\n\x1a\n"
CHANNELS = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}
ADAM7 = [(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4),
         (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)]


class PngError(Exception):
    pass


# --- SWAR helpers ---------------------------------------------------
# A 1280x820 pair is ~1M pixels; per-byte Python loops take seconds
# per pair and recapture is ~180 scenes. These helpers do per-byte
# arithmetic inside big ints (C speed), stdlib only. Formulas are
# brute-force verified in test_parity.py via end-to-end fixtures.

def _byte_add(a, b, n):
    """Per-byte (a + b) mod 256 for little-endian byte ints."""
    high = int.from_bytes(b"\x80" * n, "little")
    low = int.from_bytes(b"\x7f" * n, "little")
    return ((a & low) + (b & low)) ^ ((a ^ b) & high)


def _abs_diff_bytes(a, b):
    """bytes of |a[i] - b[i]| via 16-bit lanes (no cross-lane carry:
    each lane computes a + 256 - b, in 1..511, then folds)."""
    n = len(a)
    buf_a = bytearray(2 * n)
    buf_a[0::2] = a
    buf_b = bytearray(2 * n)
    buf_b[0::2] = b
    lane256 = int.from_bytes(b"\x00\x01" * n, "little")
    lane512 = int.from_bytes(b"\x00\x02" * n, "little")
    low_mask = int.from_bytes(b"\xff\x00" * n, "little")
    d = (int.from_bytes(buf_a, "little") + lane256) \
        - int.from_bytes(buf_b, "little")
    # mask lanes (0x00ff) where d >= 256, i.e. a >= b.
    mask = (((d & lane256) >> 8) & low_mask) * 255
    e = d ^ lane256        # a-b if a>=b, else a-b+512
    f = lane512 - e        # b-a if a<b, else garbage (masked out)
    lanes = (e & mask) | (f & ~mask)
    return lanes.to_bytes(2 * n, "little")[0::2]


def _unfilter(raw, stride, height, bpp):
    """Undo PNG row filters. raw includes one filter byte per row;
    stride is the packed byte width of one row."""
    out = bytearray(stride * height)
    prev = bytearray(stride)
    pos = 0
    for y in range(height):
        ftype = raw[pos]
        pos += 1
        row = bytearray(raw[pos:pos + stride])
        pos += stride
        if ftype == 0:
            pass
        elif ftype == 1:  # Sub: lane prefix sums by doubling
            x = int.from_bytes(row, "little")
            full = (1 << (8 * stride)) - 1
            shift = bpp
            while shift < stride:
                x = _byte_add(x, (x << (8 * shift)) & full, stride)
                shift *= 2
            row = bytearray(x.to_bytes(stride, "little"))
        elif ftype == 2:  # Up
            x = _byte_add(int.from_bytes(row, "little"),
                          int.from_bytes(prev, "little"), stride)
            row = bytearray(x.to_bytes(stride, "little"))
        elif ftype == 3:  # Average
            for i in range(stride):
                left = row[i - bpp] if i >= bpp else 0
                row[i] = (row[i] + ((left + prev[i]) >> 1)) & 0xFF
        elif ftype == 4:  # Paeth
            for i in range(stride):
                a = row[i - bpp] if i >= bpp else 0
                b = prev[i]
                c = prev[i - bpp] if i >= bpp else 0
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                pred = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
                row[i] = (row[i] + pred) & 0xFF
        else:
            raise PngError("unknown PNG filter type %d" % ftype)
        out[y * stride:(y + 1) * stride] = row
        prev = row
    return out


def _samples(row_bytes, count, bit_depth):
    """Expand one unfiltered row to `count` sample values (0-255)."""
    if bit_depth == 8:
        return row_bytes[:count]
    if bit_depth == 16:  # keep high byte
        return row_bytes[0:count * 2:2]
    # Sub-byte depths (grayscale/palette only): unpack, scale to 255.
    scale = 255 // ((1 << bit_depth) - 1)
    vals = bytearray(count)
    mask = (1 << bit_depth) - 1
    per_byte = 8 // bit_depth
    for i in range(count):
        byte = row_bytes[i // per_byte]
        shift = 8 - bit_depth * (i % per_byte + 1)
        vals[i] = ((byte >> shift) & mask) * scale
    return vals


# Ancillary chunks that change how the same pixels render
# (gamma, colour profile, background, aspect, significant
# bits, EXIF orientation, CICP colour space, HDR mastering /
# light-level metadata). Ignoring them compared two
# screenshots that display differently as 100% identical.
RENDER_META = {b"gAMA", b"cHRM", b"sRGB", b"iCCP", b"bKGD",
               b"pHYs", b"sBIT", b"eXIf", b"cICP", b"mDCv",
               b"cLLi", b"hIST", b"oFFs", b"sCAL", b"sTER"}
KNOWN_CRITICAL = {b"IHDR", b"PLTE", b"IDAT", b"IEND"}


def _bad_keyword(keyword):
    """tEXt keyword rules, shared by the name fields of iCCP,
    sPLT and pCAL: 1-79 printable Latin-1 bytes, no leading,
    trailing or consecutive spaces."""
    return not 1 <= len(keyword) <= 79 or any(
        not (32 <= b <= 126 or 161 <= b <= 255)
        for b in keyword) \
        or keyword[:1] == b" " or keyword[-1:] == b" " \
        or b"  " in keyword


def decode_png(path):
    """Return (width, height, rgba_bytes). Raise PngError on trouble."""
    width, height, rgba, _meta = _decode_png(path)
    return width, height, rgba


def _decode_png(path):
    """decode_png plus the rendering-metadata chunks, for the
    pair comparison that must not call different renderings
    identical."""
    try:
        with open(path, "rb") as fh:
            data = fh.read()
    except OSError as exc:
        raise PngError("%s: %s" % (path, exc.strerror or exc))
    if data[:8] != PNG_SIG:
        raise PngError("%s: not a PNG file" % path)
    pos = 8
    ihdr = None
    palette = None
    trns = None
    idat = bytearray()
    seen_iend = False
    seen_idat = False
    seen_time = False
    meta = {}
    idat_ended = False
    first_chunk = True
    while pos + 8 <= len(data):
        length, ctype = struct.unpack(">I4s", data[pos:pos + 8])
        chunk = data[pos + 8:pos + 8 + length]
        if len(chunk) < length:
            raise PngError("%s: truncated %s chunk" % (path, ctype))
        # CRC over type+data: a capture corrupted in a way that
        # still decompresses (flipped palette/geometry bytes)
        # must not compare as a clean screenshot.
        crc_stored = data[pos + 8 + length:pos + 12 + length]
        if len(crc_stored) < 4:
            raise PngError("%s: truncated %s CRC" % (path, ctype))
        if struct.unpack(">I", crc_stored)[0] != \
                zlib.crc32(ctype + chunk) & 0xFFFFFFFF:
            raise PngError("%s: bad CRC in %s chunk"
                           % (path, ctype.decode("latin-1")))
        # Chunk structure is part of the evidence: IHDR first and
        # exactly 13 bytes, one PLTE/tRNS before the (consecutive)
        # IDATs, empty IEND with nothing after it. A decoder that
        # quietly takes the last PLTE, ignores trailing garbage,
        # or accepts PLTE before IHDR compares a file no other
        # PNG reader would render the same way.
        # Chunk types are four ASCII letters with the reserved
        # bit (third letter) uppercase; anything else is not a
        # PNG chunk a reader would render, however good its CRC.
        if not all(65 <= b <= 90 or 97 <= b <= 122 for b in ctype) \
                or not 65 <= ctype[2] <= 90:
            raise PngError("%s: invalid chunk type %r"
                           % (path, ctype))
        if first_chunk and ctype != b"IHDR":
            raise PngError("%s: first chunk is %s, not IHDR"
                           % (path, ctype.decode("latin-1")))
        first_chunk = False
        if ctype == b"IHDR":
            if ihdr is not None:
                raise PngError("%s: duplicate IHDR chunk" % path)
            if len(chunk) != 13:
                raise PngError("%s: IHDR chunk is %d bytes, want 13"
                               % (path, len(chunk)))
            ihdr = struct.unpack(">IIBBBBB", chunk)
        elif ctype == b"PLTE":
            if ihdr[3] in (0, 4):
                # PLTE is forbidden for grayscale types; ignoring
                # it compared an invalid file as a clean shot.
                raise PngError("%s: PLTE with colour type %d"
                               % (path, ihdr[3]))
            if palette is not None:
                raise PngError("%s: duplicate PLTE chunk" % path)
            if seen_idat:
                raise PngError("%s: PLTE after IDAT" % path)
            if trns is not None or b"bKGD" in meta:
                # bKGD/tRNS follow PLTE when it is present;
                # the reverse order is not a file readers
                # render as written.
                raise PngError("%s: PLTE after bKGD/tRNS" % path)
            if not chunk or len(chunk) % 3 or len(chunk) > 768:
                raise PngError("%s: bad PLTE length %d"
                               % (path, len(chunk)))
            if ihdr[3] == 3 and ihdr[2] in (1, 2, 4, 8) \
                    and len(chunk) // 3 > (1 << ihdr[2]):
                # More entries than the bit depth can address:
                # identical copies compared clean in a file no
                # reader renders as written.
                raise PngError(
                    "%s: PLTE has %d entries at bit depth %d"
                    % (path, len(chunk) // 3, ihdr[2]))
            palette = chunk
            if ihdr[3] in (2, 6):
                # Suggested palette for quantizing displays:
                # same rendering role as sPLT (compared), but
                # stored only in `palette` it never reached
                # the compared metadata for RGB/RGBA.
                meta[b"PLTE"] = chunk
        elif ctype == b"tRNS":
            if trns is not None:
                raise PngError("%s: duplicate tRNS chunk" % path)
            if seen_idat:
                raise PngError("%s: tRNS after IDAT" % path)
            if ihdr[3] == 3 and palette is None:
                raise PngError("%s: tRNS before PLTE" % path)
            trns = chunk
        elif ctype == b"IDAT":
            if idat_ended:
                raise PngError("%s: non-consecutive IDAT chunks" % path)
            seen_idat = True
            idat += chunk
        elif ctype in RENDER_META:
            if ctype in meta:
                raise PngError("%s: duplicate %s chunk"
                               % (path, ctype.decode("latin-1")))
            # eXIf may legitimately follow IDAT; the colour/HDR
            # chunks must precede it. Either way the bytes are
            # compared, never ignored.
            if seen_idat and ctype != b"eXIf":
                raise PngError("%s: %s chunk after IDAT"
                               % (path, ctype.decode("latin-1")))
            if palette is not None and ctype in (
                    b"gAMA", b"cHRM", b"sRGB", b"iCCP", b"sBIT",
                    b"sTER", b"cICP", b"mDCv", b"cLLi"):
                # Colour chunks precede PLTE; after it they
                # are not the rendering the file claims. The
                # CICP/HDR chunks were missing from this list,
                # so a suggested-palette file could carry its
                # colour description after the palette.
                raise PngError("%s: %s chunk after PLTE"
                               % (path, ctype.decode("latin-1")))
            # Fixed-length rendering chunks with a wrong length
            # are malformed; two copies of the same malformed
            # gAMA compared as identical rendering metadata.
            fixed = {b"gAMA": 4, b"cHRM": 32, b"sRGB": 1,
                     b"pHYs": 9, b"cICP": 4, b"mDCv": 24,
                     b"cLLi": 8, b"oFFs": 9, b"sTER": 1}
            if ctype in fixed and length != fixed[ctype]:
                raise PngError("%s: %s chunk is %d bytes, want %d"
                               % (path, ctype.decode("latin-1"),
                                  length, fixed[ctype]))
            if ctype == b"sRGB" and chunk[0] > 3:
                raise PngError("%s: bad sRGB rendering intent %d"
                               % (path, chunk[0]))
            if ctype == b"sTER" and chunk[0] > 1:
                # Stereo mode byte: 0 cross-fuse, 1 diverging.
                # Ignoring sTER compared a stereo capture with
                # a flat one as identical pixels.
                raise PngError("%s: bad sTER mode %d"
                               % (path, chunk[0]))
            # Values, not just lengths: two copies of the same
            # malformed rendering chunk (zero gamma, a pHYs
            # unit byte no reader accepts, sBIT/bKGD shaped
            # for another colour type, an iCCP with no profile
            # name terminator) compared as identical rendering
            # metadata in a file no reader renders that way.
            bit_depth, color_type = ihdr[2], ihdr[3]
            if ctype == b"gAMA" and struct.unpack(">I", chunk)[0] == 0:
                raise PngError("%s: gAMA value is zero" % path)
            if ctype == b"cHRM":
                coords = struct.unpack(">8I", chunk)
                if any(v == 0 or v > 100000 for v in coords) \
                        or any(coords[i] + coords[i + 1] > 100000
                               for i in (0, 2, 4, 6)):
                    # Chromaticities are coordinates x100000
                    # in (0, 1] with x + y <= 1; zero/past-1
                    # primaries, or a pair summing past 1,
                    # render as nothing a reader would produce.
                    raise PngError(
                        "%s: bad cHRM chromaticity" % path)
            if ctype == b"hIST" and (
                    palette is None
                    or length != len(palette) // 3 * 2):
                raise PngError(
                    "%s: hIST does not match PLTE" % path)
            if ctype == b"oFFs" and chunk[8] > 1:
                raise PngError("%s: bad oFFs unit %d"
                               % (path, chunk[8]))
            if ctype == b"sCAL":
                # unit byte, then width NUL height as ASCII
                # positive floats.
                parts = chunk[1:].split(b"\x00")
                ok = chunk[:1] in (b"\x01", b"\x02") \
                    and len(parts) == 2
                if ok:
                    # PNG ASCII float spelling, finite and
                    # positive: float() alone accepts inf/nan
                    # spellings and underscores.
                    import re as _re
                    ok = all(
                        _re.fullmatch(
                            rb"[0-9]+(\.[0-9]*)?([eE][+-]?[0-9]+)?"
                            rb"|\.[0-9]+([eE][+-]?[0-9]+)?", x)
                        and 0 < float(x) < float("inf")
                        for x in parts)
                if not ok:
                    raise PngError("%s: malformed sCAL" % path)
            if ctype == b"pHYs" and chunk[8] > 1:
                raise PngError("%s: bad pHYs unit %d"
                               % (path, chunk[8]))
            if ctype == b"pHYs" and 0 in struct.unpack(
                    ">II", chunk[:8]):
                # Zero pixels-per-unit defines no density and
                # no aspect ratio a reader can apply; identical
                # copies compared as clean rendering metadata.
                raise PngError("%s: pHYs pixels-per-unit is zero"
                               % path)
            if ctype == b"sBIT":
                want = {0: 1, 2: 3, 3: 3, 4: 2, 6: 4}.get(color_type)
                cap = 8 if color_type == 3 else bit_depth
                if want is None or length != want or any(
                        v == 0 or v > cap for v in chunk):
                    raise PngError(
                        "%s: bad sBIT for colour type %d"
                        % (path, color_type))
            if ctype == b"bKGD":
                want = {0: 2, 2: 6, 3: 1, 4: 2, 6: 6}.get(color_type)
                if want is None or length != want:
                    raise PngError(
                        "%s: bad bKGD for colour type %d"
                        % (path, color_type))
                if color_type == 3 and (
                        palette is None
                        or chunk[0] >= len(palette) // 3):
                    raise PngError(
                        "%s: bKGD palette index out of range" % path)
                if color_type != 3 and any(
                        v > (1 << bit_depth) - 1
                        for v in struct.unpack(
                            ">%dH" % (length // 2), chunk)):
                    # Gray/RGB bKGD samples are stored in two
                    # bytes but range only to the bit depth:
                    # 0xFFFF at 8 bits is a background no reader
                    # renders, however identical both copies are.
                    raise PngError(
                        "%s: bKGD sample out of range" % path)
            if ctype == b"cICP" and (chunk[2] != 0 or chunk[3] > 1):
                raise PngError("%s: bad cICP matrix/range" % path)
            if ctype == b"cICP" and (
                    chunk[0] not in (0, 1, 4, 5, 6, 7, 8, 9, 10,
                                     11, 12, 22)
                    or chunk[1] not in (0, 1, 4, 5, 6, 7, 8, 9,
                                        10, 11, 12, 13, 14, 15,
                                        16, 17, 18)):
                # Primaries/transfer are H.273 code points, not
                # free bytes: 255/255 and the reserved 3/3 name
                # no colour space a reader can apply, however
                # identical both copies are.
                raise PngError(
                    "%s: bad cICP primaries/transfer %d/%d"
                    % (path, chunk[0], chunk[1]))
            # One colour description, not several: cICP excludes
            # iCCP/sRGB/gAMA/cHRM, iCCP excludes sRGB, and an
            # sRGB chunk beside gAMA/cHRM pins their values to
            # the sRGB ones. A file carrying two descriptions
            # renders by whichever the reader honours first;
            # identical copies compared as one rendering.
            if ctype == b"cICP" and meta.keys() & {
                    b"iCCP", b"sRGB", b"gAMA", b"cHRM"}:
                raise PngError(
                    "%s: cICP beside iCCP/sRGB/gAMA/cHRM" % path)
            if ctype in (b"iCCP", b"sRGB", b"gAMA", b"cHRM") \
                    and b"cICP" in meta:
                raise PngError(
                    "%s: %s chunk beside cICP"
                    % (path, ctype.decode("latin-1")))
            if (ctype == b"iCCP" and b"sRGB" in meta) or (
                    ctype == b"sRGB" and b"iCCP" in meta):
                raise PngError("%s: iCCP beside sRGB" % path)
            srgb_chrm = struct.pack(
                ">8I", 31270, 32900, 64000, 33000, 30000, 60000,
                15000, 6000)
            if (ctype == b"gAMA" and b"sRGB" in meta
                    and struct.unpack(">I", chunk)[0] != 45455) or (
                    ctype == b"sRGB" and b"gAMA" in meta
                    and struct.unpack(">I", meta[b"gAMA"])[0]
                    != 45455):
                raise PngError(
                    "%s: gAMA beside sRGB is not the sRGB gamma"
                    % path)
            if (ctype == b"cHRM" and b"sRGB" in meta
                    and chunk != srgb_chrm) or (
                    ctype == b"sRGB" and b"cHRM" in meta
                    and meta[b"cHRM"] != srgb_chrm):
                raise PngError(
                    "%s: cHRM beside sRGB is not sRGB primaries"
                    % path)
            if ctype == b"mDCv":
                coords = struct.unpack(">8H", chunk[:16])
                max_lum, min_lum = struct.unpack(
                    ">II", chunk[16:24])
                if any(v > 50000 for v in coords) or any(
                        coords[i] + coords[i + 1] > 50000
                        for i in (0, 2, 4, 6)) \
                        or max_lum == 0 or min_lum >= max_lum:
                    # Primaries/white are chromaticities x50000
                    # (x + y <= 1); an all-zero mDCv, a
                    # coordinate past 1.0, or a minimum
                    # luminance at/above the maximum is a
                    # mastering volume no reader can apply.
                    raise PngError(
                        "%s: bad mDCv mastering volume" % path)
            if ctype == b"cLLi":
                max_cll, max_fall = struct.unpack(">II", chunk)
                if 0 < max_cll < max_fall:
                    # Frame-average light level cannot exceed
                    # the maximum content light level (zero is
                    # the unknown value and stays allowed).
                    raise PngError(
                        "%s: cLLi frame average above content max"
                        % path)
            if ctype == b"eXIf":
                if chunk[:4] not in (b"MM\x00*", b"II*\x00"):
                    raise PngError(
                        "%s: eXIf has no TIFF header" % path)
                # The first IFD must lie inside the chunk with
                # its entry table: a header pointing nowhere
                # carries no orientation a reader can apply.
                endian = ">" if chunk[:2] == b"MM" else "<"
                if length < 8:
                    raise PngError("%s: truncated eXIf" % path)
                # Walk the IFD chain, not just its first table:
                # entries with an unknown type, a value offset
                # outside the chunk, tags out of order, an
                # orientation outside 1-8, or a next-IFD pointer
                # into nowhere (or back into itself) carry no
                # orientation a reader can apply, however
                # identical both copies are. Sub-IFDs (Exif,
                # GPS, Interoperability) are walked the same
                # way: only their target's first two bytes were
                # bounded, so a sub-IFD full of bad entries --
                # or one pointing back at its parent -- passed.
                type_sizes = {1: 1, 2: 1, 3: 2, 4: 4, 5: 8, 6: 1,
                              7: 1, 8: 2, 9: 4, 10: 8, 11: 4,
                              12: 8, 13: 4}
                first_ifd = struct.unpack(
                    endian + "I", chunk[4:8])[0]
                seen_ifds = set()
                # A value offset (or a sub/next IFD) landing
                # inside an IFD entry table reads the table
                # itself as its data: in-bounds and even, so
                # the bounds checks above passed it, but no
                # reader renders the orientation it claims.
                # IFD spans and external value ranges must not
                # overlap each other.
                ifd_spans = []
                value_spans = []
                if first_ifd == 0:
                    # A TIFF header pointing at no IFD carries
                    # no orientation at all.
                    raise PngError(
                        "%s: eXIf has no first IFD" % path)
                ifd_queue = [(first_ifd, False)]
                while ifd_queue:
                    ifd, is_sub_ifd = ifd_queue.pop(0)
                    if ifd < 8 or ifd % 2 or ifd + 2 > length \
                            or ifd in seen_ifds \
                            or len(seen_ifds) >= 16:
                        raise PngError(
                            "%s: eXIf IFD outside chunk" % path)
                    seen_ifds.add(ifd)
                    entries = struct.unpack(
                        endian + "H", chunk[ifd:ifd + 2])[0]
                    if ifd + 2 + entries * 12 + 4 > length:
                        raise PngError(
                            "%s: eXIf IFD truncated" % path)
                    span = (ifd, ifd + 2 + entries * 12 + 4)
                    if any(span[0] < b and a < span[1]
                           for a, b in ifd_spans + value_spans):
                        raise PngError(
                            "%s: eXIf IFD overlaps entry data"
                            % path)
                    ifd_spans.append(span)
                    prev_tag = -1
                    for i in range(entries):
                        at = ifd + 2 + i * 12
                        tag, typ, count = struct.unpack_from(
                            endian + "HHI", chunk, at)
                        if tag <= prev_tag \
                                or typ not in type_sizes \
                                or count == 0:
                            raise PngError(
                                "%s: bad eXIf entry" % path)
                        prev_tag = tag
                        size = count * type_sizes[typ]
                        if size > 4:
                            value_at = struct.unpack_from(
                                endian + "I", chunk, at + 8)[0]
                            if value_at < 8 or value_at % 2 \
                                    or value_at + size > length \
                                    or any(value_at < b
                                           and a < value_at + size
                                           for a, b in ifd_spans):
                                raise PngError(
                                    "%s: eXIf value outside chunk"
                                    % path)
                            if any(value_at < b
                                   and a < value_at + size
                                   and (a, b) != (value_at,
                                                  value_at + size)
                                   for a, b in value_spans):
                                # Partially overlapping values
                                # alias each other's bytes; an
                                # exact shared span is the one
                                # legitimate alias.
                                raise PngError(
                                    "%s: eXIf values overlap"
                                    % path)
                            value_spans.append(
                                (value_at, value_at + size))
                        # Value bytes, wherever they live: a
                        # rational with a zero denominator is
                        # not a resolution, and an ASCII value
                        # without its NUL terminator (or with
                        # controls inside) is not the string
                        # the entry claims.
                        if size > 4:
                            raw_value = chunk[
                                value_at:value_at + size]
                        else:
                            raw_value = chunk[at + 8:at + 8 + size]
                        if typ in (5, 10):
                            step = 8
                            denom_fmt = endian + (
                                "I" if typ == 5 else "i")
                            if any(struct.unpack_from(
                                    denom_fmt, raw_value,
                                    k * step + 4)[0] == 0
                                   for k in range(count)):
                                raise PngError(
                                    "%s: eXIf rational with zero "
                                    "denominator" % path)
                        if typ == 2 and (
                                not raw_value.endswith(b"\x00")
                                or any((c < 32 and c != 10)
                                       or c == 127
                                       for c in raw_value[:-1])):
                            raise PngError(
                                "%s: eXIf ASCII value malformed"
                                % path)
                        if tag in (0x8769, 0x8825, 0xA005):
                            # Sub-IFD pointers store their target
                            # inline, so the size check above
                            # never bounds it.
                            target = struct.unpack_from(
                                endian + "I", chunk, at + 8)[0]
                            if typ != 4 or count != 1 \
                                    or target < 8 or target % 2 \
                                    or target + 2 > length:
                                raise PngError(
                                    "%s: eXIf sub-IFD outside "
                                    "chunk" % path)
                            ifd_queue.append((target, True))
                        if tag == 0x0112 and (
                                typ != 3 or count != 1 or not 1
                                <= struct.unpack_from(
                                    endian + "H", chunk,
                                    at + 8)[0] <= 8):
                            raise PngError(
                                "%s: bad eXIf orientation" % path)
                    next_ifd = struct.unpack_from(
                        endian + "I", chunk,
                        ifd + 2 + entries * 12)[0]
                    if next_ifd and is_sub_ifd:
                        # Exif/GPS/Interoperability sub-IFDs
                        # have no next IFD; a chain from one is
                        # a second table no reader walks.
                        raise PngError(
                            "%s: eXIf sub-IFD has a next IFD"
                            % path)
                    if next_ifd:
                        ifd_queue.append((next_ifd, False))
            if ctype == b"iCCP":
                nul = chunk.find(b"\x00")
                if nul <= 0 or nul + 1 >= length \
                        or chunk[nul + 1] != 0 \
                        or _bad_keyword(chunk[:nul]):
                    # The profile name follows tEXt keyword
                    # rules; only its length was checked, so a
                    # name with control bytes or double spaces
                    # compared as clean rendering metadata.
                    raise PngError(
                        "%s: malformed iCCP profile header" % path)
                try:
                    decomp = zlib.decompressobj()
                    profile = decomp.decompress(
                        chunk[nul + 2:], 16_777_217)
                    if not decomp.eof or decomp.unused_data \
                            or decomp.unconsumed_tail:
                        raise PngError(
                            "%s: malformed iCCP profile stream"
                            % path)
                except zlib.error:
                    raise PngError(
                        "%s: malformed iCCP profile stream" % path)
                # A zlib stream of garbage is not a profile:
                # the ICC header carries its own size and the
                # 'acsp' signature at offset 36. Size+signature
                # alone counted a 128-byte header of zeros (no
                # version, class, colour space, PCS, date,
                # intent, D50 illuminant, or tag table) as the
                # colour description both copies render by; a
                # reader honouring it falls back or guesses.
                # The header fields and the tag table they
                # index must agree with the profile bytes.
                import datetime as _datetime
                date_ok = False
                if len(profile) >= 128:
                    try:
                        _datetime.datetime(*struct.unpack(
                            ">6H", profile[24:36]))
                        date_ok = True
                    except ValueError:
                        pass
                if len(profile) % 4 or len(profile) < 132 \
                        or profile[36:40] != b"acsp" \
                        or struct.unpack(">I", profile[:4])[0] \
                        != len(profile) \
                        or profile[8] not in (2, 4, 5) \
                        or profile[9] >> 4 > 9 \
                        or profile[9] & 0x0F > 9 \
                        or profile[10] or profile[11] \
                        or profile[12:16] not in (
                            b"scnr", b"mntr", b"prtr", b"link",
                            b"spac", b"abst", b"nmcl") \
                        or profile[16:20] not in (
                            b"XYZ ", b"Lab ", b"Luv ", b"YCbr",
                            b"Yxy ", b"RGB ", b"GRAY", b"HSV ",
                            b"HLS ", b"CMYK", b"CMY ") \
                        or profile[20:24] not in (b"XYZ ", b"Lab ") \
                        or not date_ok \
                        or struct.unpack(">I", profile[64:68])[0] > 3 \
                        or struct.unpack(">III", profile[68:80]) != (
                            0x0000F6D6, 0x00010000, 0x0000D32D) \
                        or any(profile[100:128]):
                    raise PngError(
                        "%s: iCCP is not an ICC profile" % path)
                tag_count = struct.unpack(
                    ">I", profile[128:132])[0]
                if tag_count == 0 \
                        or 132 + 12 * tag_count > len(profile):
                    raise PngError(
                        "%s: iCCP tag table outside profile" % path)
                # Known tag signatures have known data types:
                # a desc tag holding 'zzzz' bytes is not a
                # description, however printable both are.
                tag_types = {
                    b"desc": (b"desc", b"mluc"),
                    b"cprt": (b"text", b"desc", b"mluc"),
                    b"wtpt": (b"XYZ ",), b"bkpt": (b"XYZ ",),
                    b"rXYZ": (b"XYZ ",), b"gXYZ": (b"XYZ ",),
                    b"bXYZ": (b"XYZ ",),
                    b"rTRC": (b"curv", b"para"),
                    b"gTRC": (b"curv", b"para"),
                    b"bTRC": (b"curv", b"para"),
                    b"kTRC": (b"curv", b"para"),
                    b"chad": (b"sf32",), b"chrm": (b"chrm",),
                    b"lumi": (b"XYZ ",), b"meas": (b"meas",),
                    b"tech": (b"sig ",), b"view": (b"view",),
                    b"vued": (b"desc", b"mluc"),
                }
                seen_tags = set()
                tag_spans = []
                for t in range(tag_count):
                    sig, tag_off, tag_size = struct.unpack_from(
                        ">4sII", profile, 132 + 12 * t)
                    if sig in seen_tags \
                            or any(not 32 <= b <= 126 for b in sig) \
                            or tag_off % 4 or tag_size < 8 \
                            or tag_off < 132 + 12 * tag_count \
                            or tag_off + tag_size > len(profile) \
                            or any(profile[
                                       tag_off + 4:tag_off + 8]) \
                            or any(not 32 <= b <= 126
                                   for b in profile[
                                       tag_off:tag_off + 4]):
                        raise PngError(
                            "%s: iCCP tag outside profile" % path)
                    if sig in tag_types and profile[
                            tag_off:tag_off + 4] \
                            not in tag_types[sig]:
                        raise PngError(
                            "%s: iCCP tag type disagrees with "
                            "its signature" % path)
                    seen_tags.add(sig)
                    tag_spans.append((tag_off, tag_off + tag_size))
                # Padding between tag data (4-aligned offsets)
                # is zero; nonzero gap bytes are data no tag
                # owns inside the colour description.
                covered_end = 132 + 12 * tag_count
                for span_start, span_end in sorted(tag_spans):
                    if span_start > covered_end and any(
                            profile[covered_end:span_start]):
                        raise PngError(
                            "%s: iCCP nonzero padding between "
                            "tags" % path)
                    covered_end = max(covered_end, span_end)
                if any(profile[covered_end:]):
                    raise PngError(
                        "%s: iCCP trailing bytes past last tag"
                        % path)
            meta[ctype] = chunk
        elif ctype in (b"sPLT", b"pCAL"):
            # Suggested palette / calibration: rendering-
            # adjacent, name-keyed, and malformed copies
            # compared clean while ignored entirely.
            if seen_idat:
                raise PngError("%s: %s chunk after IDAT"
                               % (path, ctype.decode("latin-1")))
            nul = chunk.find(b"\x00")
            if nul <= 0 or _bad_keyword(chunk[:nul]):
                raise PngError("%s: malformed %s name"
                               % (path, ctype.decode("latin-1")))
            key = ctype + b":" + chunk[:nul]
            if key in meta:
                raise PngError("%s: duplicate %s chunk"
                               % (path, ctype.decode("latin-1")))
            if ctype == b"sPLT":
                rest = chunk[nul + 1:]
                if not rest or rest[0] not in (8, 16):
                    raise PngError("%s: bad sPLT depth" % path)
                entry = 6 if rest[0] == 8 else 10
                if len(rest) < 1 + entry \
                        or (len(rest) - 1) % entry:
                    raise PngError(
                        "%s: bad sPLT entry table" % path)
                # Entries are sorted by decreasing frequency:
                # a quantizer takes them in order, so an
                # ascending table is not the palette the file
                # claims, however identical both copies are.
                freqs = [
                    struct.unpack_from(
                        ">H" if entry == 6 else ">I", rest,
                        1 + entry * i + entry - (2 if entry == 6
                                                 else 4))[0]
                    for i in range((len(rest) - 1) // entry)]
                if any(a < b for a, b in zip(freqs, freqs[1:])):
                    raise PngError(
                        "%s: sPLT entries not sorted by frequency"
                        % path)
                colours = [
                    rest[1 + entry * i:
                         1 + entry * i + entry
                         - (2 if entry == 6 else 4)]
                    for i in range((len(rest) - 1) // entry)]
                if len(set(colours)) != len(colours):
                    # One colour at two frequencies is two
                    # claims about the same palette entry.
                    raise PngError(
                        "%s: sPLT duplicate colour entry" % path)
            else:
                # name, x0, x1, equation type, parameter
                # count, unit name, then NUL-separated ASCII
                # float parameters. Only the equation byte was
                # checked: x0 == x1, a parameter count that
                # disagrees with the equation type, a missing
                # unit terminator and non-float parameters all
                # compared as clean calibration metadata.
                if length < nul + 1 + 10:
                    raise PngError("%s: malformed pCAL" % path)
                x0, x1 = struct.unpack(
                    ">ii", chunk[nul + 1:nul + 9])
                equation, nparams = chunk[nul + 9], chunk[nul + 10]
                want_params = {0: 2, 1: 3, 2: 3, 3: 4}.get(equation)
                rest = chunk[nul + 11:]
                unit_end = rest.find(b"\x00")
                params = [] if unit_end < 0 else \
                    rest[unit_end + 1:].split(b"\x00")
                import re as _re
                if x0 >= x1 or want_params is None \
                        or nparams != want_params \
                        or unit_end < 0 \
                        or any(not 32 <= c <= 126
                               for c in rest[:unit_end]) \
                        or len(params) != nparams or any(
                            not _re.fullmatch(
                                rb"[+-]?([0-9]+(\.[0-9]*)?"
                                rb"|\.[0-9]+)([eE][+-]?[0-9]+)?", p)
                            or not abs(float(p)) < float("inf")
                            for p in params):
                    raise PngError("%s: malformed pCAL" % path)
            meta[key] = chunk
        elif ctype in (b"tEXt", b"zTXt", b"iTXt"):
            # Text chunks do not change rendering, so their
            # content is not compared -- but they were not
            # validated at all: a keyword with no terminator, a
            # zTXt whose payload is not zlib, or an iTXt with
            # invalid UTF-8 compared as a clean screenshot in
            # a file strict readers reject.
            nul = chunk.find(b"\x00")
            keyword = chunk[:nul] if nul >= 0 else b""
            if _bad_keyword(keyword):
                raise PngError("%s: malformed %s keyword"
                               % (path, ctype.decode("latin-1")))
            rest = chunk[nul + 1:]

            def bad_text(raw):
                # Text is printable Latin-1 / UTF-8 with LF
                # newlines: NUL and the other C0 controls (and
                # DEL) are not text a reader shows, in tEXt
                # directly or hidden inside a zTXt/iTXt stream
                # whose decompressed bytes were never looked at.
                return any((b < 32 and b != 10) or b == 127
                           for b in raw)

            if ctype == b"tEXt":
                if bad_text(rest):
                    raise PngError(
                        "%s: control byte in tEXt text" % path)
            elif ctype == b"zTXt":
                if len(rest) < 2 or rest[0] != 0:
                    raise PngError("%s: malformed zTXt header" % path)
                try:
                    decomp = zlib.decompressobj()
                    text = decomp.decompress(rest[1:], 16_777_217)
                    if not decomp.eof or decomp.unused_data \
                            or decomp.unconsumed_tail \
                            or bad_text(text):
                        raise PngError(
                            "%s: malformed zTXt stream" % path)
                except zlib.error:
                    raise PngError("%s: malformed zTXt stream" % path)
            else:
                # keyword, compression flag+method, language
                # tag, translated keyword, then UTF-8 text.
                if len(rest) < 2 or rest[0] not in (0, 1) \
                        or rest[1] != 0:
                    raise PngError("%s: malformed iTXt header" % path)
                fields = rest[2:].split(b"\x00", 2)
                # Language tag subtags are alphanumeric joined
                # by single hyphens (es-419 is a tag; -en, en-
                # and en--419 are not).
                if len(fields) != 3 or any(
                        not (65 <= b <= 90 or 97 <= b <= 122
                             or 48 <= b <= 57 or b == 45)
                        for b in fields[0]) \
                        or fields[0][:1] == b"-" \
                        or fields[0][-1:] == b"-" \
                        or b"--" in fields[0]:
                    raise PngError("%s: malformed iTXt fields" % path)
                try:
                    translated = fields[1].decode("utf-8")
                    text = fields[2]
                    if rest[0] == 1:
                        decomp = zlib.decompressobj()
                        text = decomp.decompress(text, 16_777_217)
                        if not decomp.eof or decomp.unused_data \
                                or decomp.unconsumed_tail:
                            raise PngError(
                                "%s: malformed iTXt stream" % path)
                    decoded = text.decode("utf-8")
                    if bad_text(text) or any(
                            (ord(c) < 32 and c != "\n")
                            or 127 <= ord(c) <= 159
                            for c in translated + decoded):
                        raise PngError(
                            "%s: malformed iTXt text" % path)
                except (UnicodeDecodeError, zlib.error):
                    raise PngError("%s: malformed iTXt text" % path)
        elif ctype == b"tIME":
            # A real calendar date: Feb 31 and year 0 passed
            # the field-range check and compared clean.
            import datetime as _datetime
            valid_date = False
            if length == 7:
                try:
                    _datetime.date(
                        struct.unpack(">H", chunk[:2])[0],
                        chunk[2], chunk[3])
                    valid_date = True
                except ValueError:
                    pass
            if not valid_date or not (chunk[4] <= 23
                    and chunk[5] <= 59 and chunk[6] <= 60):
                raise PngError("%s: malformed tIME" % path)
            if seen_time:
                raise PngError("%s: duplicate tIME chunk" % path)
            # Tracked for duplicate detection only; a
            # timestamp difference (or presence on one side)
            # is not a rendering diff, so it stays out of the
            # compared metadata entirely.
            seen_time = True
        elif ctype in (b"acTL", b"fcTL", b"fdAT"):
            # APNG: only the first frame would compare; an
            # animated capture is not a screenshot pair. fcTL/
            # fdAT without acTL are the same animation frames
            # wearing no header chunk; ignoring them compared
            # the static frame as the whole capture.
            raise PngError("%s: animated PNG (%s) unsupported"
                           % (path, ctype.decode("latin-1")))
        elif 65 <= ctype[0] <= 90 and ctype not in KNOWN_CRITICAL:
            # Unknown critical chunk: PNG readers must refuse
            # the image, so comparing its pixels as if the
            # chunk were absent proves nothing about rendering.
            raise PngError("%s: unknown critical chunk %s"
                           % (path, ctype.decode("latin-1")))
        elif ctype == b"IEND":
            if length != 0:
                raise PngError("%s: non-empty IEND chunk" % path)
            seen_iend = True
            if pos + 12 + length != len(data):
                raise PngError("%s: trailing data after IEND" % path)
            break
        if seen_idat and ctype != b"IDAT":
            idat_ended = True
        pos += 12 + length
    if ihdr is None:
        raise PngError("%s: missing IHDR" % path)
    if not seen_iend:
        # Pixels may be complete, but the file is truncated:
        # a capture cut short is not evidence of parity.
        raise PngError("%s: missing IEND (truncated PNG)" % path)
    width, height, bit_depth, color_type, comp, filt, interlace = ihdr
    if width == 0 or height == 0:
        # Invalid PNG; without this it decodes to zero pixels and
        # compares as a 100% pass against itself.
        raise PngError("%s: zero image dimension" % path)
    if color_type not in CHANNELS:
        raise PngError("%s: unsupported colour type %d" % (path, color_type))
    if bit_depth not in (1, 2, 4, 8, 16):
        raise PngError("%s: unsupported bit depth %d" % (path, bit_depth))
    if bit_depth < 8 and color_type not in (0, 3):
        raise PngError("%s: bit depth %d with colour type %d"
                       % (path, bit_depth, color_type))
    if color_type == 3 and bit_depth == 16:
        raise PngError("%s: palette image at bit depth 16" % path)
    if comp != 0 or filt != 0:
        raise PngError("%s: unsupported compression/filter method" % path)
    if color_type == 3 and not palette:
        raise PngError("%s: palette image without PLTE" % path)
    if trns is not None:
        # tRNS shape per colour type; values are in sample range.
        # Gray/RGB transparency is applied in _pass_rgba -- it
        # used to be ignored, so images differing only in which
        # colour is transparent compared as identical.
        max_sample = (1 << bit_depth) - 1
        if color_type == 3:
            if not trns or len(trns) > len(palette) // 3:
                raise PngError("%s: bad palette tRNS length" % path)
        elif color_type == 0:
            if len(trns) != 2 or struct.unpack(">H", trns)[0] > max_sample:
                raise PngError("%s: bad gray tRNS" % path)
        elif color_type == 2:
            if len(trns) != 6 or any(
                    v > max_sample
                    for v in struct.unpack(">HHH", trns)):
                raise PngError("%s: bad RGB tRNS" % path)
        else:
            raise PngError("%s: tRNS with alpha colour type %d"
                           % (path, color_type))
    channels = CHANNELS[color_type]
    if interlace not in (0, 1):
        raise PngError("%s: unsupported interlace %d" % (path, interlace))
    # Bound decompression by the geometry IHDR claims: a crafted
    # header (100000x100000) or a zip-bomb IDAT must fail as a
    # PngError (exit 2), not MemoryError/traceback. Screenshots
    # are far under the pixel cap; the raw cap is exact.
    if width * height > 100_000_000:
        raise PngError("%s: implausible dimensions %dx%d"
                       % (path, width, height))
    expected_raw = 0
    for x0, y0, dx, dy in (ADAM7 if interlace == 1 else [(0, 0, 1, 1)]):
        pw = max(0, (width - x0 + dx - 1) // dx)
        ph = max(0, (height - y0 + dy - 1) // dy)
        if pw and ph:
            stride = (pw * channels * bit_depth + 7) // 8
            expected_raw += ph * (1 + stride)
    try:
        decomp = zlib.decompressobj()
        raw = decomp.decompress(bytes(idat), expected_raw + 1)
        if len(raw) > expected_raw or decomp.unconsumed_tail:
            raise PngError("%s: image data larger than IHDR geometry"
                           % path)
        raw += decomp.flush()
        # A stream cut before its Adler-32 trailer still yields
        # every pixel byte; without the eof check a truncated
        # capture passes as complete. Trailing bytes after the
        # stream are likewise not a well-formed IDAT payload.
        if not decomp.eof:
            raise PngError("%s: truncated IDAT stream" % path)
        if decomp.unused_data:
            raise PngError("%s: trailing data after IDAT stream" % path)
        if len(raw) != expected_raw:
            raise PngError("%s: image data size does not match IHDR"
                           % path)
    except zlib.error as exc:
        raise PngError("%s: corrupt IDAT (%s)" % (path, exc))
    # Bytes per pixel for filtering (rounded up, per PNG spec).
    bpp = max(1, (channels * bit_depth + 7) // 8)
    rgba = bytearray(width * height * 4)

    passes = ADAM7 if interlace == 1 else [(0, 0, 1, 1)]
    offset = 0
    for x0, y0, dx, dy in passes:
        pw = max(0, (width - x0 + dx - 1) // dx)
        ph = max(0, (height - y0 + dy - 1) // dy)
        if pw == 0 or ph == 0:
            continue
        row_bits = pw * channels * bit_depth
        stride = (row_bits + 7) // 8
        need = ph * (1 + stride)
        if offset + need > len(raw):
            raise PngError("%s: truncated image data" % path)
        rows = _unfilter(raw[offset:offset + need], stride, ph, bpp)
        offset += need
        block = _pass_rgba(rows, pw, ph, color_type, bit_depth,
                           palette, trns, path)
        # Scatter the pass rectangle into the full image; slice
        # assignment with a step keeps this at C speed even for
        # interlaced passes.
        for py in range(ph):
            y = y0 + py * dy
            src = block[py * pw * 4:(py + 1) * pw * 4]
            base = y * width * 4 + x0 * 4
            for c in range(4):
                rgba[base + c:base + c + pw * dx * 4:dx * 4] = src[c::4]
    return width, height, bytes(rgba), meta


def _pass_rgba(rows, pw, ph, color_type, bit_depth, palette, trns, path):
    """Convert one unfiltered pass (packed rows) to RGBA bytes."""
    channels = CHANNELS[color_type]
    count = pw * ph
    alpha16 = None
    if bit_depth == 16:
        if trns and color_type in (0, 2):
            # tRNS compares full 16-bit samples; the high-byte
            # reduction below would call 0x1234 transparent for
            # tRNS 0x1200. Compute alpha before reducing.
            samples = struct.unpack(
                ">%dH" % (count * channels),
                bytes(rows[:count * channels * 2]))
            want = struct.unpack(">H" if color_type == 0 else ">HHH",
                                 trns)
            if color_type == 0:
                alpha16 = bytes(0 if v == want[0] else 255
                                for v in samples)
            else:
                alpha16 = bytes(
                    0 if samples[i:i + 3] == want else 255
                    for i in range(0, len(samples), 3))
        # Stride is even (channels*2 per pixel); high bytes are the
        # 8-bit image.
        rows = rows[0::2]
        bit_depth = 8
    if bit_depth == 8:
        data = bytes(rows[:count * channels])
        out = bytearray(count * 4)
        if color_type == 6:
            return data
        if color_type == 2:
            out[0::4] = data[0::3]
            out[1::4] = data[1::3]
            out[2::4] = data[2::3]
            if alpha16 is not None:
                out[3::4] = alpha16
            elif trns:
                # 0xFF where a channel equals its tRNS value;
                # transparent only where all three do.
                flags = None
                for c, want in enumerate(struct.unpack(">HHH", trns)):
                    table = bytes(0xFF if i == want else 0
                                  for i in range(256))
                    chan = int.from_bytes(
                        data[c::3].translate(table), "little")
                    flags = chan if flags is None else flags & chan
                full = int.from_bytes(b"\xff" * count, "little")
                out[3::4] = (full ^ flags).to_bytes(count, "little")
            else:
                out[3::4] = b"\xff" * count
            return bytes(out)
        if color_type == 4:
            out[0::4] = data[0::2]
            out[1::4] = data[0::2]
            out[2::4] = data[0::2]
            out[3::4] = data[1::2]
            return bytes(out)
        if color_type == 0:
            out[0::4] = data
            out[1::4] = data
            out[2::4] = data
            if alpha16 is not None:
                out[3::4] = alpha16
            elif trns:
                want = struct.unpack(">H", trns)[0]
                table = bytes(0 if i == want else 255
                              for i in range(256))
                out[3::4] = data.translate(table)
            else:
                out[3::4] = b"\xff" * count
            return bytes(out)
        # Palette: one translate table per channel.
        if data and max(data) * 3 + 3 > len(palette):
            raise PngError("%s: palette index out of range" % path)
        for c in range(3):
            table = bytes(palette[i * 3 + c] if i * 3 + c < len(palette)
                          else 0 for i in range(256))
            out[c::4] = data.translate(table)
        alpha = bytes(trns[i] if trns and i < len(trns) else 255
                      for i in range(256))
        out[3::4] = data.translate(alpha)
        return bytes(out)
    # Sub-byte depths (grayscale/palette): slow path, rare in shots.
    stride = (pw * channels * bit_depth + 7) // 8
    out = bytearray(count * 4)
    for py in range(ph):
        samples = _samples(rows[py * stride:(py + 1) * stride],
                           pw * channels, bit_depth)
        for px in range(pw):
            dst = (py * pw + px) * 4
            if color_type == 0:
                g = samples[px]
                # tRNS holds the unscaled sample value.
                raw = g // (255 // ((1 << bit_depth) - 1))
                alpha = 0 if trns and raw == struct.unpack(
                    ">H", trns)[0] else 255
                out[dst:dst + 4] = bytes((g, g, g, alpha))
            else:
                # Palette indices are not scaled values; recover.
                idx = samples[px] // (255 // ((1 << bit_depth) - 1))
                base = idx * 3
                if base + 3 > len(palette):
                    raise PngError("%s: palette index out of range" % path)
                out[dst:dst + 3] = palette[base:base + 3]
                out[dst + 3] = trns[idx] if trns and idx < len(trns) else 255
    return bytes(out)


def _diff_flags(deltas, tolerance):
    """One flag byte per pixel: 1 where any channel delta exceeds
    tolerance. deltas is _abs_diff_bytes output (RGBA order)."""
    n = len(deltas)
    buf = bytearray(2 * n)
    buf[0::2] = deltas
    lane256 = int.from_bytes(b"\x00\x01" * n, "little")
    tol_plus_1 = int.from_bytes(
        bytes(((tolerance + 1) & 0xFF, (tolerance + 1) >> 8)) * n, "little")
    low_mask = int.from_bytes(b"\xff\x00" * n, "little")
    gt = (((int.from_bytes(buf, "little") + lane256 - tol_plus_1)
           & lane256) >> 8) & low_mask
    flags = int.from_bytes(gt.to_bytes(2 * n, "little")[0::2], "little")
    collapsed = flags | (flags >> 8) | (flags >> 16) | (flags >> 24)
    return collapsed.to_bytes(n, "little")[0::4]


def encode_png_rgb(path, width, height, rgb):
    """Write an 8-bit RGB PNG (filter 0). Used for diff images."""
    def chunk(ctype, payload):
        crc = zlib.crc32(ctype + payload) & 0xFFFFFFFF
        return struct.pack(">I", len(payload)) + ctype + payload \
            + struct.pack(">I", crc)
    raw = bytearray()
    stride = width * 3
    for y in range(height):
        raw.append(0)
        raw += rgb[y * stride:(y + 1) * stride]
    png = PNG_SIG \
        + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)) \
        + chunk(b"IDAT", zlib.compress(bytes(raw), 6)) \
        + chunk(b"IEND", b"")
    with open(path, "wb") as fh:
        fh.write(png)


def compare_rgba(ref, new, tolerance, deltas=None):
    """ref/new: (w, h, rgba). Return stats dict (sizes must match).
    deltas may carry a precomputed _abs_diff_bytes(a, b)."""
    width, height, a = ref
    _, _, b = new
    total = width * height
    if a == b:
        return {"width": width, "height": height, "pixels": total,
                "diff_pixels": 0, "similarity": 100.0,
                "mean_abs_delta": 0.0, "max_delta": 0}
    if deltas is None:
        deltas = _abs_diff_bytes(a, b)
    diff_pixels = _diff_flags(deltas, tolerance).count(1)
    return {"width": width, "height": height, "pixels": total,
            "diff_pixels": diff_pixels,
            "similarity": 100.0 * (total - diff_pixels) / total,
            "mean_abs_delta": sum(deltas) / (total * 4),
            "max_delta": max(deltas) if deltas else 0}


def write_diff(path, ref, new, tolerance, deltas=None):
    """Diff image: differing pixels red over dimmed reference gray
    (red channel halved; exact luminance is not the point)."""
    width, height, a = ref
    _, _, b = new
    total = width * height
    if deltas is None:
        deltas = _abs_diff_bytes(a, b)
    # 0xff per differing pixel, 0x00 elsewhere.
    mask = int.from_bytes(_diff_flags(deltas, tolerance),
                          "little") * 255
    gray = a[0::4].translate(bytes(i // 2 for i in range(256)))
    gray_int = int.from_bytes(gray, "little")
    red = ((gray_int & ~mask) | mask).to_bytes(total, "little")
    green = (gray_int & ~mask).to_bytes(total, "little")
    rgb = bytearray(total * 3)
    rgb[0::3] = red
    rgb[1::3] = green
    rgb[2::3] = green
    parent = os.path.dirname(path)
    if parent:
        os.makedirs(parent, exist_ok=True)
    encode_png_rgb(path, width, height, bytes(rgb))


def compare_pair(ref_path, new_path, tolerance, diff_out=None):
    """Return (status, stats_or_message).
    status: pass-candidate stats dict, or 'error'/'size-mismatch'."""
    # Comparing a file with itself (same path, symlink, or
    # hardlink) is a 100% pass that proves nothing; in tree mode
    # it would fake a recapture. Likewise a diff written over
    # an input destroys the evidence for the next run.
    try:
        if os.path.exists(ref_path) and os.path.exists(new_path) \
                and os.path.samefile(ref_path, new_path):
            return "error", ("reference and new are the same file: %s"
                             % ref_path)
        if diff_out and os.path.exists(diff_out):
            for src in (ref_path, new_path):
                if os.path.exists(src) \
                        and os.path.samefile(diff_out, src):
                    return "error", ("diff output would overwrite "
                                     "input: %s" % diff_out)
    except OSError as exc:
        return "error", str(exc)
    try:
        ref = _decode_png(ref_path)
        new = _decode_png(new_path)
    except PngError as exc:
        return "error", str(exc)
    if ref[3] != new[3]:
        differing = sorted(
            t.decode("latin-1")
            for t in set(ref[3]) | set(new[3])
            if ref[3].get(t) != new[3].get(t))
        return "error", ("rendering metadata differs (%s): "
                         "same pixels would display differently"
                         % ", ".join(differing))
    ref, new = ref[:3], new[:3]
    if ref[0] != new[0] or ref[1] != new[1]:
        return "size-mismatch", "%dx%d vs %dx%d" % (
            ref[0], ref[1], new[0], new[1])
    deltas = None if ref[2] == new[2] \
        else _abs_diff_bytes(ref[2], new[2])
    stats = compare_rgba(ref, new, tolerance, deltas)
    if diff_out:
        try:
            write_diff(diff_out, ref, new, tolerance,
                       deltas if deltas is not None
                       else bytes(ref[0] * ref[1] * 4))
        except OSError as exc:
            return "error", "%s: %s" % (diff_out, exc.strerror or exc)
        stats["diff"] = diff_out
    return "compared", stats


def fmt_stats(stats):
    return ("similarity %.2f%%  diff %d/%d px  mean-delta %.2f  max-delta %d"
            % (stats["similarity"], stats["diff_pixels"], stats["pixels"],
               stats["mean_abs_delta"], stats["max_delta"]))


def cmd_pair(args):
    status, result = compare_pair(args.ref, args.new, args.tolerance,
                                  args.diff_out)
    if status == "error":
        print("ERROR: %s" % result, file=sys.stderr)
        return 2
    if status == "size-mismatch":
        print("SIZE-MISMATCH: %s vs %s (%s)"
              % (args.ref, args.new, result))
        return 1
    passed = result["similarity"] >= args.min_similarity
    if args.json:
        print(json.dumps({"ref": args.ref, "new": args.new,
                          "pass": passed, **result}, indent=2))
    else:
        print("%s: %s (threshold %.2f%%)"
              % ("PASS" if passed else "FAIL", fmt_stats(result),
                 args.min_similarity))
    return 0 if passed else 1


def load_manifest(path):
    rows = []
    seen = set()
    with open(path, "r", encoding="utf-8") as fh:
        for lineno, line in enumerate(fh, 1):
            line = line.rstrip("\n")
            if not line.strip() or line.startswith("#"):
                continue
            fields = line.split("\t")
            if len(fields) not in (4, 5):
                # Columns are surface/state/themes/size[/notes].
                # A sixth field (a tab inside the notes, a shifted
                # row) is silently dropped otherwise, inventing
                # scenes from the first four fields.
                raise PngError(
                    "%s:%d: want surface/state/themes/size[/notes]"
                    % (path, lineno))
            surface, state, themes, size = (f.strip() for f in fields[:4])
            # The size column is the capture geometry the scene
            # claims; a non-WxH size can never be checked
            # against the PNGs, so it is a manifest error, not
            # a scene that passes at any dimensions.
            dims = size.split("x")
            if len(dims) != 2 or not all(
                    d.isdigit() and int(d) > 0 for d in dims):
                raise PngError(
                    "%s:%d: manifest field size %r is not WxH"
                    % (path, lineno, size))
            for theme in themes.split(","):
                theme = theme.strip()
                # Empty fields invent scenes like "state--size.png";
                # separators escape the parity tree. The manifest
                # is hand-edited, so fail loudly on either.
                if not all((surface, state, theme, size)) or any(
                        "/" in f or "\\" in f or f in (".", "..")
                        for f in (surface, state, theme, size)):
                    raise PngError(
                        "%s:%d: empty or path-escaping manifest field"
                        % (path, lineno))
                # Case-only duplicates name the same files on a
                # case-insensitive capture filesystem and would
                # count one pair as two scenes.
                key = tuple(f.lower() for f in
                            (surface, state, theme, size))
                if key in seen:
                    raise PngError("%s:%d: duplicate scene %s"
                                   % (path, lineno, "/".join(key)))
                seen.add(key)
                rows.append({"surface": surface, "state": state,
                             "theme": theme, "size": size,
                             "file": "%s-%s-%s.png" % (state, theme, size)})
    if not rows:
        raise PngError("%s: manifest has no scenes" % path)
    return rows


def cmd_tree(args):
    # Explicit empty values are caller bugs, not defaults: an
    # empty --surface compared every surface, and an empty
    # --root compared whatever tree the cwd happened to hold.
    if args.surface == "":
        print("ERROR: --surface is empty", file=sys.stderr)
        return 2
    if not args.root:
        print("ERROR: --root is empty", file=sys.stderr)
        return 2
    if not args.manifest:
        print("ERROR: --manifest is empty", file=sys.stderr)
        return 2
    try:
        rows = load_manifest(args.manifest)
    except (PngError, OSError, UnicodeDecodeError) as exc:
        print("ERROR: %s" % exc, file=sys.stderr)
        return 2
    if args.surface:
        rows = [r for r in rows if r["surface"] == args.surface]
        if not rows:
            print("ERROR: no manifest scenes for surface %r" % args.surface,
                  file=sys.stderr)
            return 2

    counts = {"pass": 0, "fail": 0, "missing": 0, "error": 0,
              "size-mismatch": 0, "unlisted": 0}
    results = []
    expected = set()
    for row in rows:
        label = "%s/%s" % (row["surface"], row["file"])
        ref_path = os.path.join(args.root, row["surface"],
                                "reference", row["file"])
        new_path = os.path.join(args.root, row["surface"],
                                "new", row["file"])
        expected.add(os.path.normpath(ref_path))
        expected.add(os.path.normpath(new_path))
        missing = [p for p in (ref_path, new_path) if not os.path.isfile(p)]
        if missing:
            counts["missing"] += 1
            for p in missing:
                print("MISSING: %s" % p)
            results.append({**row, "status": "missing",
                            "missing": missing})
            continue
        diff_out = None
        if args.write_diffs:
            diff_out = os.path.join(
                args.root, row["surface"], "diffs",
                row["file"][:-4] + ".diff.png")
        status, result = compare_pair(ref_path, new_path,
                                      args.tolerance, diff_out)
        if status == "error":
            counts["error"] += 1
            print("ERROR: %s: %s" % (label, result))
            results.append({**row, "status": "error", "error": result})
        elif status == "size-mismatch":
            counts["size-mismatch"] += 1
            print("SIZE-MISMATCH: %s (%s)" % (label, result))
            results.append({**row, "status": "size-mismatch",
                            "detail": result})
        elif "%dx%d" % (result["width"], result["height"]) \
                != row["size"]:
            # Both captures at the same wrong geometry compare
            # 100% identical and passed: the manifest size is
            # part of the scene, so a pair shot at another
            # window size is a size mismatch, not parity.
            counts["size-mismatch"] += 1
            detail = "%dx%d vs manifest %s" % (
                result["width"], result["height"], row["size"])
            print("SIZE-MISMATCH: %s (%s)" % (label, detail))
            results.append({**row, "status": "size-mismatch",
                            "detail": detail})
        else:
            passed = result["similarity"] >= args.min_similarity
            counts["pass" if passed else "fail"] += 1
            print("%s: %s  %s" % ("PASS" if passed else "FAIL", label,
                                   fmt_stats(result)))
            results.append({**row,
                            "status": "pass" if passed else "fail",
                            **result})

    # Anything on disk the manifest does not expect: stale or
    # misnamed captures. Warning only, never coverage.
    surfaces = sorted({r["surface"] for r in rows})
    for surface in surfaces:
        for side in ("reference", "new"):
            folder = os.path.join(args.root, surface, side)
            if not os.path.isdir(folder):
                continue
            for name in sorted(os.listdir(folder)):
                path = os.path.join(folder, name)
                if name.lower().endswith(".png") \
                        and os.path.normpath(path) not in expected:
                    counts["unlisted"] += 1
                    print("UNLISTED: %s (not in manifest)" % path)

    total = len(rows)
    print("parity: %d scenes, %d pass, %d fail, %d missing, "
          "%d size-mismatch, %d error, %d unlisted"
          % (total, counts["pass"], counts["fail"], counts["missing"],
             counts["size-mismatch"], counts["error"], counts["unlisted"]))
    if args.json:
        print(json.dumps({"counts": counts, "results": results}, indent=2))
    if counts["error"] or (counts["missing"] and not args.allow_missing):
        return 2
    if counts["fail"] or counts["size-mismatch"]:
        return 1
    if counts["pass"] == 0:
        # Everything missing under --allow-missing: nothing was
        # compared, so nothing passed. Never report success.
        print("parity: no pairs compared; not a pass", file=sys.stderr)
        return 2
    return 0


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Compare parity screenshot pairs (see module doc).")
    def common(ap, suppress):
        # Also accepted after the subcommand: run.sh passes extra
        # args through after `tree`, so `run.sh --min-similarity
        # 97` must work. SUPPRESS defaults keep a value given
        # before the subcommand from being overwritten.
        d = argparse.SUPPRESS if suppress else None
        ap.add_argument("--tolerance", type=int,
                        default=d if suppress else 8,
                        help="per-channel delta that still counts as "
                             "same pixel (default 8)")
        ap.add_argument("--min-similarity", type=float,
                        default=d if suppress else 95.0,
                        help="pass threshold, %% of pixels within "
                             "tolerance (default 95.0, uncalibrated)")
        ap.add_argument("--json", action="store_true",
                        default=d if suppress else False,
                        help="also print machine-readable results")

    common(parser, suppress=False)
    sub = parser.add_subparsers(dest="command", required=True)

    p_pair = sub.add_parser("pair", help="compare two PNG files")
    p_pair.add_argument("ref")
    p_pair.add_argument("new")
    p_pair.add_argument("--diff-out", help="write a diff PNG here")
    common(p_pair, suppress=True)
    p_pair.set_defaults(func=cmd_pair)

    here = os.path.dirname(os.path.abspath(__file__))
    p_tree = sub.add_parser("tree", help="compare the manifest tree")
    p_tree.add_argument("--root", default="parity",
                        help="parity tree root (default ./parity)")
    p_tree.add_argument("--manifest",
                        default=os.path.join(here, "manifest.tsv"))
    p_tree.add_argument("--surface", help="only this surface")
    p_tree.add_argument("--write-diffs", action="store_true",
                        help="write parity/<surface>/diffs/*.diff.png "
                             "(gitignored)")
    p_tree.add_argument("--allow-missing", action="store_true",
                        help="missing captures do not force exit 2 "
                             "(still listed; zero compared pairs "
                             "still exits 2)")
    common(p_tree, suppress=True)
    p_tree.set_defaults(func=cmd_tree)

    args = parser.parse_args(argv)
    if not 0 <= args.tolerance <= 255:
        parser.error("--tolerance must be 0-255")
    if not 0.0 <= args.min_similarity <= 100.0:
        parser.error("--min-similarity must be 0-100")
    return args.func(args)


if __name__ == "__main__":
    sys.exit(main())
