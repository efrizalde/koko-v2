#!/usr/bin/env python3
"""Self-tests for scripts/parity/compare.py + manifest.tsv.

Stdlib only. Fixture PNGs are generated here (own encoder: colour
types 0/2/3/4/6, bit depths 2/8/16, all row filters, Adam7), so
the decoder is tested against independently encoded bytes, and
the CLI is exercised end to end for exit codes. No captures, no
network, seconds.

Usage: python3 scripts/parity/test_parity.py
Exit 0 = all checks passed.
"""

import importlib.util
import os
import struct
import subprocess
import sys
import tempfile
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
COMPARE = os.path.join(HERE, "compare.py")
MANIFEST = os.path.join(HERE, "manifest.tsv")

sys.dont_write_bytecode = True  # keep __pycache__ out of the tree
spec = importlib.util.spec_from_file_location("parity_compare", COMPARE)
compare = importlib.util.module_from_spec(spec)
spec.loader.exec_module(compare)

pass_count = 0
fail_count = 0


def check(name, condition, detail=""):
    global pass_count, fail_count
    if condition:
        pass_count += 1
    else:
        fail_count += 1
        print("FAIL: %s %s" % (name, detail), file=sys.stderr)


# --- fixture PNG encoder (independent of compare.py) ---------------

def _chunk(ctype, payload):
    crc = zlib.crc32(ctype + payload) & 0xFFFFFFFF
    return struct.pack(">I", len(payload)) + ctype + payload \
        + struct.pack(">I", crc)


def _filter_row(ftype, row, prev, bpp):
    out = bytearray(len(row))
    for i, val in enumerate(row):
        a = row[i - bpp] if i >= bpp else 0
        b = prev[i] if prev else 0
        c = prev[i - bpp] if prev and i >= bpp else 0
        if ftype == 0:
            pred = 0
        elif ftype == 1:
            pred = a
        elif ftype == 2:
            pred = b
        elif ftype == 3:
            pred = (a + b) >> 1
        else:
            p = a + b - c
            pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
            pred = a if (pa <= pb and pa <= pc) else (b if pb <= pc else c)
        out[i] = (val - pred) & 0xFF
    return bytes([ftype]) + bytes(out)


def _pack_samples(samples, bit_depth):
    if bit_depth == 8:
        return bytes(samples)
    if bit_depth == 16:
        out = bytearray()
        for s in samples:
            out += struct.pack(">H", (s << 8) | s)
        return bytes(out)
    per_byte = 8 // bit_depth
    out = bytearray((len(samples) + per_byte - 1) // per_byte)
    for i, s in enumerate(samples):
        shift = 8 - bit_depth * (i % per_byte + 1)
        out[i // per_byte] |= (s & ((1 << bit_depth) - 1)) << shift
    return bytes(out)


def encode_png(path, rows, color_type=6, bit_depth=8, filter_type=0,
               interlace=0, palette=None):
    """rows: list of rows of RGBA tuples. Palette: list of RGB tuples;
    pixel colour must appear in it (alpha via tRNS not exercised)."""
    height = len(rows)
    width = len(rows[0])
    channels = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}[color_type]

    def samples_of(px):
        r, g, b, a = px
        if color_type == 6:
            return [r, g, b, a]
        if color_type == 2:
            return [r, g, b]
        if color_type == 4:
            return [r, a]
        if color_type == 0:
            if bit_depth < 8:  # store the raw sub-byte level
                return [r // (255 // ((1 << bit_depth) - 1))]
            return [r]
        return [palette.index((r, g, b))]  # colour type 3

    passes = compare.ADAM7 if interlace else [(0, 0, 1, 1)]
    raw = bytearray()
    bpp = max(1, (channels * bit_depth + 7) // 8)
    for x0, y0, dx, dy in passes:
        prev = None
        for y in range(y0, height, dy):
            samples = []
            for x in range(x0, width, dx):
                samples += samples_of(rows[y][x])
            if not samples:
                continue
            packed = _pack_samples(samples, bit_depth)
            raw += _filter_row(filter_type, packed, prev, bpp)
            prev = packed
    png = compare.PNG_SIG + _chunk(
        b"IHDR", struct.pack(">IIBBBBB", width, height, bit_depth,
                             color_type, 0, 0, interlace))
    if palette is not None:
        png += _chunk(b"PLTE", b"".join(bytes(c) for c in palette))
    png += _chunk(b"IDAT", zlib.compress(bytes(raw)))
    png += _chunk(b"IEND", b"")
    with open(path, "wb") as fh:
        fh.write(png)


def solid(width, height, rgba):
    return [[rgba] * width for _ in range(height)]


def run_cli(*argv):
    proc = subprocess.run([sys.executable, COMPARE] + list(argv),
                          capture_output=True, text=True)
    return proc.returncode, proc.stdout + proc.stderr


def main():
    tmp = tempfile.mkdtemp(prefix="koko-parity-tests.")
    path = lambda name: os.path.join(tmp, name)  # noqa: E731

    base = solid(10, 10, (30, 60, 90, 255))
    encode_png(path("base.png"), base)

    # Identical pair (a copy, not the same file): 100%, exit 0.
    encode_png(path("base-copy.png"), base)
    code, out = run_cli("pair", path("base.png"), path("base-copy.png"))
    check("identical pair exit 0", code == 0, out)
    check("identical pair 100%", "similarity 100.00%" in out, out)

    # 5 of 100 pixels changed hard: similarity exactly 95.0.
    changed = [row[:] for row in base]
    for i in range(5):
        changed[0][i] = (255, 0, 0, 255)
    encode_png(path("changed5.png"), changed)
    code, out = run_cli("pair", path("base.png"), path("changed5.png"))
    check("5px diff at default threshold passes", code == 0, out)
    check("5px diff similarity 95.00", "similarity 95.00%" in out, out)
    code, out = run_cli("--min-similarity", "95.1", "pair",
                        path("base.png"), path("changed5.png"))
    check("5px diff below raised threshold exits 1", code == 1, out)

    # 6 of 100 changed: 94.0, fails default threshold.
    changed[0][5] = (255, 0, 0, 255)
    encode_png(path("changed6.png"), changed)
    code, out = run_cli("pair", path("base.png"), path("changed6.png"))
    check("6px diff exits 1", code == 1, out)
    check("6px diff similarity 94.00", "similarity 94.00%" in out, out)

    # Tolerance boundary: delta == tolerance counts as same.
    near = solid(4, 4, (30 + 8, 60, 90, 255))
    encode_png(path("near8.png"), near)
    encode_png(path("base4.png"), solid(4, 4, (30, 60, 90, 255)))
    code, out = run_cli("pair", path("base4.png"), path("near8.png"))
    check("delta == tolerance is same", code == 0
          and "similarity 100.00%" in out, out)
    far = solid(4, 4, (30 + 9, 60, 90, 255))
    encode_png(path("far9.png"), far)
    code, out = run_cli("pair", path("base4.png"), path("far9.png"))
    check("delta > tolerance differs everywhere", code == 1
          and "similarity 0.00%" in out, out)
    code, out = run_cli("--tolerance", "0", "pair",
                        path("base4.png"), path("near8.png"))
    check("tolerance 0 is exact", code == 1, out)

    # Missing / unreadable / not-a-PNG: exit 2, never a pass.
    code, out = run_cli("pair", path("base.png"), path("nope.png"))
    check("missing file exits 2", code == 2 and "ERROR" in out, out)
    with open(path("junk.png"), "wb") as fh:
        fh.write(b"not a png at all")
    code, out = run_cli("pair", path("base.png"), path("junk.png"))
    check("non-PNG exits 2", code == 2 and "not a PNG" in out, out)
    with open(path("base.png"), "rb") as fh:
        head = fh.read(40)
    with open(path("truncated.png"), "wb") as fh:
        fh.write(head)
    code, out = run_cli("pair", path("base.png"), path("truncated.png"))
    check("truncated PNG exits 2", code == 2, out)

    # Size mismatch: exit 1, named.
    encode_png(path("small.png"), solid(5, 10, (30, 60, 90, 255)))
    code, out = run_cli("pair", path("base.png"), path("small.png"))
    check("size mismatch exits 1", code == 1
          and "SIZE-MISMATCH" in out and "10x10 vs 5x10" in out, out)

    # Decoder coverage: same pixels, many encodings, all 100%.
    varied = [[(x * 16 % 256, y * 16 % 256, (x + y) * 8 % 256, 255)
               for x in range(13)] for y in range(11)]
    encode_png(path("varied.png"), varied)
    for ftype in range(5):
        encode_png(path("filter%d.png" % ftype), varied,
                   filter_type=ftype)
        code, out = run_cli("pair", path("varied.png"),
                            path("filter%d.png" % ftype))
        check("filter %d decodes identically" % ftype,
              code == 0 and "100.00%" in out, out)
    encode_png(path("rgb.png"), varied, color_type=2)
    encode_png(path("rgba16.png"), varied, bit_depth=16)
    encode_png(path("interlaced.png"), varied, interlace=1,
               filter_type=4)
    for name in ("rgb.png", "rgba16.png", "interlaced.png"):
        code, out = run_cli("pair", path("varied.png"), path(name))
        check("%s decodes identically" % name,
              code == 0 and "100.00%" in out, out)
    gray = [[(v, v, v, 255) for v in (0, 85, 170, 255)] for _ in range(3)]
    encode_png(path("gray-rgba.png"), gray)
    encode_png(path("gray.png"), gray, color_type=0)
    encode_png(path("gray-alpha.png"), gray, color_type=4)
    encode_png(path("gray2.png"), gray, color_type=0, bit_depth=2)
    for name in ("gray.png", "gray-alpha.png", "gray2.png"):
        code, out = run_cli("pair", path("gray-rgba.png"), path(name))
        check("%s decodes identically" % name,
              code == 0 and "100.00%" in out, out)
    palette = [(255, 0, 0), (0, 255, 0), (0, 0, 255), (30, 60, 90)]
    pal_rows = [[palette[(x + y) % 4] + (255,) for x in range(9)]
                for y in range(7)]
    encode_png(path("pal-rgba.png"), pal_rows)
    encode_png(path("pal8.png"), pal_rows, color_type=3, palette=palette)
    encode_png(path("pal2.png"), pal_rows, color_type=3, bit_depth=2,
               palette=palette)
    for name in ("pal8.png", "pal2.png"):
        code, out = run_cli("pair", path("pal-rgba.png"), path(name))
        check("%s decodes identically" % name,
              code == 0 and "100.00%" in out, out)

    # Diff image: written, decodable, red exactly on differing px.
    code, out = run_cli("pair", path("base.png"), path("changed6.png"),
                        "--diff-out", path("diff.png"))
    check("diff-out run exits 1 (below threshold)", code == 1, out)
    w, h, rgba = compare.decode_png(path("diff.png"))
    reds = sum(1 for i in range(0, w * h * 4, 4)
               if rgba[i:i + 3] == b"\xff\x00\x00")
    check("diff image marks 6 red pixels", (w, h, reds) == (10, 10, 6),
          "got %dx%d reds=%d" % (w, h, reds))

    # SWAR stats vs naive per-pixel brute force on noisy pixels.
    import random
    rng = random.Random(20261219)
    noisy_a = [[tuple(rng.randrange(256) for _ in range(4))
                for _ in range(37)] for _ in range(23)]
    noisy_b = [[tuple(min(255, max(0, c + rng.randrange(-40, 41)))
                      for c in px) for px in row] for row in noisy_a]
    encode_png(path("noisy-a.png"), noisy_a, filter_type=4)
    encode_png(path("noisy-b.png"), noisy_b, filter_type=1)
    for tol in (0, 8, 39, 255):
        stats = compare.compare_rgba(
            compare.decode_png(path("noisy-a.png")),
            compare.decode_png(path("noisy-b.png")), tol)
        diff = sum(1 for ra, rb in zip(noisy_a, noisy_b)
                   for pa, pb in zip(ra, rb)
                   if max(abs(x - y) for x, y in zip(pa, pb)) > tol)
        total_delta = sum(abs(x - y) for ra, rb in zip(noisy_a, noisy_b)
                          for pa, pb in zip(ra, rb)
                          for x, y in zip(pa, pb))
        check("SWAR stats match brute force tol=%d" % tol,
              stats["diff_pixels"] == diff
              and abs(stats["mean_abs_delta"]
                      - total_delta / (37 * 23 * 4)) < 1e-9
              and stats["max_delta"] == max(
                  abs(x - y) for ra, rb in zip(noisy_a, noisy_b)
                  for pa, pb in zip(ra, rb) for x, y in zip(pa, pb)),
              str(stats))

    # Tree mode fixtures.
    root = os.path.join(tmp, "parity")
    manifest = path("manifest.tsv")
    with open(manifest, "w", encoding="utf-8") as fh:
        fh.write("# fixture\n"
                 "shell\tempty\tdark,light\t10x10\t\n"
                 "shell\tbroken\tdark\t10x10\t\n"
                 "dock\tfiles\tdark\t10x10\t\n")
    for surface in ("shell", "dock"):
        for side in ("reference", "new"):
            os.makedirs(os.path.join(root, surface, side))
    encode_png(os.path.join(root, "shell/reference/empty-dark-10x10.png"),
               base)
    encode_png(os.path.join(root, "shell/new/empty-dark-10x10.png"), base)
    encode_png(os.path.join(root, "shell/reference/empty-light-10x10.png"),
               base)
    encode_png(os.path.join(root, "shell/new/empty-light-10x10.png"), base)
    encode_png(os.path.join(root, "shell/reference/broken-dark-10x10.png"),
               base)
    encode_png(os.path.join(root, "shell/new/broken-dark-10x10.png"),
               changed)  # 94%: below threshold
    # dock/files new side missing entirely.
    encode_png(os.path.join(root, "dock/reference/files-dark-10x10.png"),
               base)

    code, out = run_cli("tree", "--root", root, "--manifest", manifest)
    check("tree missing+fail exits 2 (missing wins)", code == 2, out)
    check("tree reports PASS/FAIL/MISSING",
          "PASS: shell/empty-dark" in out
          and "FAIL: shell/broken-dark" in out
          and "MISSING:" in out and "dock" in out, out)
    check("tree summary counts",
          "4 scenes, 2 pass, 1 fail, 1 missing" in out, out)
    code, out = run_cli("tree", "--root", root, "--manifest", manifest,
                        "--allow-missing")
    check("tree --allow-missing with a fail exits 1", code == 1, out)
    code, out = run_cli("tree", "--root", root, "--manifest", manifest,
                        "--surface", "dock", "--allow-missing")
    check("tree all-missing never passes", code == 2
          and "no pairs compared" in out, out)
    code, out = run_cli("tree", "--root", root, "--manifest", manifest,
                        "--surface", "nope")
    check("tree unknown surface exits 2", code == 2, out)

    # Fix the fail, drop an unlisted file in: exit 0, still warned.
    encode_png(os.path.join(root, "shell/new/broken-dark-10x10.png"), base)
    encode_png(os.path.join(root, "dock/new/files-dark-10x10.png"), base)
    encode_png(os.path.join(root, "shell/new/stale-dark-10x10.png"), base)
    code, out = run_cli("tree", "--root", root, "--manifest", manifest,
                        "--write-diffs")
    check("tree all pass exits 0 despite unlisted", code == 0, out)
    check("tree unlisted reported", "UNLISTED:" in out
          and "stale-dark" in out, out)
    check("tree diff written",
          os.path.isfile(os.path.join(
              root, "shell/diffs/empty-dark-10x10.diff.png")), out)

    # Duplicate manifest row is an error, not silent double-count.
    with open(manifest, "a", encoding="utf-8") as fh:
        fh.write("shell\tempty\tdark\t10x10\t\n")
    code, out = run_cli("tree", "--root", root, "--manifest", manifest)
    check("duplicate manifest scene exits 2", code == 2
          and "duplicate" in out, out)

    # Both captures at the same wrong geometry compare 100%
    # identical; the manifest size is part of the scene, so
    # the pair is a size mismatch, not a pass.
    wrong_manifest = path("wrong-size.tsv")
    with open(wrong_manifest, "w", encoding="utf-8") as fh:
        fh.write("shell\tempty\tdark\t20x10\t\n")
    encode_png(os.path.join(
        root, "shell/reference/empty-dark-20x10.png"), base)
    encode_png(os.path.join(
        root, "shell/new/empty-dark-20x10.png"), base)
    code, out = run_cli("tree", "--root", root,
                        "--manifest", wrong_manifest)
    check("tree wrong-geometry pair exits 1", code == 1
          and "SIZE-MISMATCH" in out and "manifest 20x10" in out, out)
    # A size that is not WxH can never be checked against the
    # captures; it is a manifest error, not any-size scenes.
    bad_size_manifest = path("bad-size.tsv")
    with open(bad_size_manifest, "w", encoding="utf-8") as fh:
        fh.write("shell\tempty\tdark\tbig\t\n")
    code, out = run_cli("tree", "--root", root,
                        "--manifest", bad_size_manifest)
    check("tree malformed manifest size exits 2", code == 2
          and "not WxH" in out, out)

    # Real manifest: loads, covers the owed surfaces, both themes.
    rows = compare.load_manifest(MANIFEST)
    surfaces = {r["surface"] for r in rows}
    check("manifest covers owed surfaces",
          surfaces == {"shell", "sidebar", "transcript", "composer",
                       "settings", "dock", "projects", "requests"},
          str(surfaces))
    check("manifest has both themes everywhere",
          all(sum(1 for r in rows
                  if r["surface"] == s and r["state"] == st) == 2
              for s, st in {(r["surface"], r["state"]) for r in rows}))
    check("manifest scene count sane", len(rows) >= 150, str(len(rows)))

    # Usage errors exit 2.
    code, out = run_cli("--tolerance", "999", "pair",
                        path("base.png"), path("base-copy.png"))
    check("bad tolerance exits 2", code == 2, out)

    # Global options after the subcommand too: run.sh passes
    # extra args after `tree`, and its header documents
    # `run.sh --min-similarity 97`.
    code, out = run_cli("pair", path("base.png"),
                        path("changed5.png"), "--min-similarity", "95.1")
    check("min-similarity after subcommand", code == 1, out)
    code, out = run_cli("--min-similarity", "95.1", "pair",
                        path("base.png"), path("changed5.png"))
    check("min-similarity before subcommand still works",
          code == 1, out)
    code, out = run_cli("pair", path("base4.png"), path("near8.png"),
                        "--tolerance", "0")
    check("tolerance after subcommand", code == 1
          and "unrecognized" not in out, out)

    # Malformed IHDRs are exit 2, never a pass or a traceback.
    def raw_png(name, ihdr, idat=b""):
        with open(path(name), "wb") as fh:
            fh.write(compare.PNG_SIG + _chunk(b"IHDR", ihdr)
                     + _chunk(b"IDAT", zlib.compress(idat))
                     + _chunk(b"IEND", b""))
    raw_png("zero.png", struct.pack(">IIBBBBB", 0, 0, 8, 6, 0, 0, 0))
    code, out = run_cli("pair", path("zero.png"), path("base.png"))
    check("zero-dimension PNG exits 2, not 100% pass",
          code == 2 and "zero" in out, out)
    raw_png("short-ihdr.png", b"\x00\x00")
    code, out = run_cli("pair", path("short-ihdr.png"), path("base.png"))
    check("short IHDR exits 2 without traceback",
          code == 2 and "Traceback" not in out, out)
    raw_png("huge.png",
            struct.pack(">IIBBBBB", 100000, 100000, 8, 6, 0, 0, 0))
    code, out = run_cli("pair", path("huge.png"), path("base.png"))
    check("implausible dimensions exit 2 without traceback",
          code == 2 and "Traceback" not in out, out)
    # IDAT decompressing past the IHDR geometry is corrupt, not
    # silently truncated to the expected size.
    raw_png("bomb.png", struct.pack(">IIBBBBB", 1, 1, 8, 6, 0, 0, 0),
            idat=b"\x00" * 100000)
    code, out = run_cli("pair", path("bomb.png"), path("base.png"))
    check("oversized image data exits 2", code == 2, out)

    # Unwritable diff-out is an error outcome (exit 2).
    code, out = run_cli("pair", path("base.png"),
                        path("changed5.png"), "--diff-out",
                        os.path.join(path("base.png"), "sub", "d.png"))
    check("unwritable diff-out exits 2 without traceback",
          code == 2 and "Traceback" not in out, out)

    # Manifest fields: empty or path-escaping rows are errors.
    for name, row in (("empty-field", "shell\t\tdark\t10x10\t\n"),
                      ("escape-field",
                       "../etc\tempty\tdark\t10x10\t\n")):
        bad_manifest = path(name + ".tsv")
        with open(bad_manifest, "w", encoding="utf-8") as fh:
            fh.write(row)
        code, out = run_cli("tree", "--root", root,
                            "--manifest", bad_manifest)
        check("manifest %s exits 2" % name,
              code == 2 and "manifest field" in out, out)


    # Same file on both sides is a fake 100% pass, however it is
    # spelled: same path, hardlink, or symlink.
    code, out = run_cli("pair", path("base.png"), path("base.png"))
    check("same-file pair exits 2, not 100% pass",
          code == 2 and "same file" in out, out)
    os.link(path("base.png"), path("base-hardlink.png"))
    code, out = run_cli("pair", path("base.png"),
                        path("base-hardlink.png"))
    check("hardlinked pair exits 2", code == 2
          and "same file" in out, out)
    # A diff written over an input destroys the evidence.
    code, out = run_cli("pair", path("base.png"),
                        path("changed5.png"),
                        "--diff-out", path("base.png"))
    check("diff-out over input exits 2", code == 2
          and "overwrite" in out, out)

    # Corrupt/truncated captures that still decode pixel-complete
    # are errors: bad chunk CRC, missing IEND, IDAT stream cut
    # before its Adler trailer, duplicate IHDR.
    with open(path("base.png"), "rb") as fh:
        good = fh.read()
    bad_crc = bytearray(good)
    bad_crc[29] ^= 0xFF  # IHDR CRC byte
    with open(path("bad-crc.png"), "wb") as fh:
        fh.write(bytes(bad_crc))
    code, out = run_cli("pair", path("bad-crc.png"), path("base.png"))
    check("bad CRC exits 2", code == 2 and "CRC" in out, out)
    with open(path("no-iend.png"), "wb") as fh:
        fh.write(good[:-12])
    code, out = run_cli("pair", path("no-iend.png"), path("base.png"))
    check("missing IEND exits 2", code == 2 and "IEND" in out, out)
    chunks = []
    pos = 8
    while pos < len(good):
        ln, typ = struct.unpack(">I4s", good[pos:pos + 8])
        chunks.append((typ, good[pos + 8:pos + 8 + ln]))
        pos += 12 + ln
    no_adler = compare.PNG_SIG + b"".join(
        _chunk(typ, payload[:-4] if typ == b"IDAT" else payload)
        for typ, payload in chunks)
    with open(path("no-adler.png"), "wb") as fh:
        fh.write(no_adler)
    code, out = run_cli("pair", path("no-adler.png"), path("base.png"))
    check("truncated IDAT stream exits 2",
          code == 2 and "truncated IDAT" in out, out)
    dup_ihdr = compare.PNG_SIG + _chunk(
        b"IHDR", struct.pack(">IIBBBBB", 10, 10, 8, 6, 0, 0, 0)) \
        + good[8:]
    with open(path("dup-ihdr.png"), "wb") as fh:
        fh.write(dup_ihdr)
    code, out = run_cli("pair", path("dup-ihdr.png"), path("base.png"))
    check("duplicate IHDR exits 2",
          code == 2 and "duplicate IHDR" in out, out)

    # Manifest shape: a sixth column or non-UTF-8 bytes are
    # exit 2, not silently dropped / a traceback.
    six = path("six-fields.tsv")
    with open(six, "w", encoding="utf-8") as fh:
        fh.write("shell\tempty\tdark\t10x10\tnote\textra\n")
    code, out = run_cli("tree", "--root", root, "--manifest", six)
    check("manifest sixth field exits 2", code == 2, out)
    uni = path("unicode.tsv")
    with open(uni, "wb") as fh:
        fh.write(b"shell\tempty\tdark\t10x10\t\n\xff\xfe bad\n")
    code, out = run_cli("tree", "--root", root, "--manifest", uni)
    check("non-UTF-8 manifest exits 2 without traceback",
          code == 2 and "Traceback" not in out, out)

    # Gray/RGB tRNS transparency is part of the image: differing
    # only in which colour is transparent is a real diff, not a
    # 100% pass. (Palette tRNS was already applied.)
    def hand_png(name, width, height, bit_depth, color_type, raw,
                 before_idat=b"", after=b""):
        png = compare.PNG_SIG + _chunk(
            b"IHDR", struct.pack(">IIBBBBB", width, height, bit_depth,
                                 color_type, 0, 0, 0)) \
            + before_idat \
            + _chunk(b"IDAT", zlib.compress(raw)) \
            + _chunk(b"IEND", b"") + after
        with open(path(name), "wb") as fh:
            fh.write(png)
        return path(name)

    gray = hand_png("gray.png", 2, 1, 8, 0, b"\x00\x0a\x14")
    gray_trns = hand_png("gray-trns.png", 2, 1, 8, 0, b"\x00\x0a\x14",
                         _chunk(b"tRNS", struct.pack(">H", 10)))
    code, out = run_cli("pair", gray, gray_trns)
    check("gray tRNS transparency differs",
          code == 1 and "similarity 50.00%" in out, out)
    rgb = hand_png("rgb.png", 1, 1, 8, 2, b"\x00\x0a\x14\x1e")
    rgb_trns = hand_png("rgb-trns.png", 1, 1, 8, 2, b"\x00\x0a\x14\x1e",
                        _chunk(b"tRNS", struct.pack(">HHH", 10, 20, 30)))
    code, out = run_cli("pair", rgb, rgb_trns)
    check("RGB tRNS transparency differs",
          code == 1 and "similarity 0.00%" in out, out)
    # tRNS beside an alpha channel is malformed, not ignorable.
    rgba_trns = hand_png("rgba-trns.png", 1, 1, 8, 6,
                         b"\x00\x0a\x14\x1e\xff",
                         _chunk(b"tRNS", struct.pack(">H", 10)))
    code, out = run_cli("pair", rgba_trns, path("base.png"))
    check("tRNS with alpha type exits 2",
          code == 2 and "tRNS" in out, out)
    # Chunk structure: trailing garbage, duplicate PLTE (last
    # used to win silently), PLTE before IHDR.
    trailing = hand_png("trailing.png", 1, 1, 8, 0, b"\x00\x0a",
                        after=b"GARBAGE")
    code, out = run_cli("pair", trailing, gray)
    check("trailing data after IEND exits 2",
          code == 2 and "trailing data" in out, out)
    dup_plte = hand_png(
        "dup-plte.png", 1, 1, 8, 3, b"\x00\x00",
        _chunk(b"PLTE", bytes([255, 0, 0]))
        + _chunk(b"PLTE", bytes([0, 0, 255])))
    code, out = run_cli("pair", dup_plte, gray)
    check("duplicate PLTE exits 2",
          code == 2 and "duplicate PLTE" in out, out)
    plte_first = path("plte-first.png")
    with open(plte_first, "wb") as fh:
        fh.write(compare.PNG_SIG
                 + _chunk(b"PLTE", bytes([255, 0, 0]))
                 + _chunk(b"IHDR", struct.pack(
                     ">IIBBBBB", 1, 1, 8, 3, 0, 0, 0))
                 + _chunk(b"IDAT", zlib.compress(b"\x00\x00"))
                 + _chunk(b"IEND", b""))
    code, out = run_cli("pair", plte_first, gray)
    check("PLTE before IHDR exits 2",
          code == 2 and "first chunk" in out, out)
    # Text chunks are not compared (not rendering) but must be
    # well-formed: a keyword with no terminator, a zTXt payload
    # that is not zlib, or invalid iTXt UTF-8 used to compare
    # as a clean screenshot. tIME must be a real calendar date.
    for name, extra in (
            ("text-no-nul", _chunk(b"tEXt", b"keywordonly")),
            ("text-double-space", _chunk(b"tEXt", b"a  b\x00x")),
            ("text-nul-in-text", _chunk(b"tEXt", b"k\x00a\x00b")),
            ("ztxt-garbage", _chunk(b"zTXt", b"k\x00\x00notzlib")),
            ("ztxt-bad-method",
             _chunk(b"zTXt", b"k\x00\x01" + zlib.compress(b"x"))),
            ("itxt-bad-utf8",
             _chunk(b"iTXt", b"k\x00\x00\x00en\x00k\x00\xff\xfe")),
            ("itxt-bad-flag",
             _chunk(b"iTXt", b"k\x00\x02\x00en\x00k\x00x")),
            ("time-feb31", _chunk(b"tIME", struct.pack(
                ">HBBBBB", 2026, 2, 31, 0, 0, 0))),
            ("time-year0", _chunk(b"tIME", struct.pack(
                ">HBBBBB", 0, 1, 1, 0, 0, 0))),
            ("time-short", _chunk(b"tIME", b"\x07\xea\x01"))):
        bad = hand_png(name + ".png", 1, 1, 8, 2, b"\x00\x0a\x14\x1e",
                       extra)
        code, out = run_cli("pair", bad, rgb)
        check("malformed %s exits 2" % name, code == 2, out)
    # Well-formed text/tIME still passes and is not compared:
    # differing timestamps or comments are not a rendering diff.
    noted = hand_png(
        "noted.png", 1, 1, 8, 2, b"\x00\x0a\x14\x1e",
        _chunk(b"tEXt", b"Comment\x00seeded capture")
        + _chunk(b"zTXt", b"Note\x00\x00" + zlib.compress(b"hi"))
        + _chunk(b"iTXt", b"Title\x00\x00\x00en\x00Title\x00hi")
        + _chunk(b"tIME", struct.pack(">HBBBBB", 2026, 2, 28,
                                      12, 0, 0)))
    code, out = run_cli("pair", noted, rgb)
    check("well-formed text/tIME passes uncompared",
          code == 0 and "similarity 100.00%" in out, out)

    print("test_parity: %d passed, %d failed" % (pass_count, fail_count))
    return 0 if fail_count == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
