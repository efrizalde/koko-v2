#!/usr/bin/env python3
"""Append plan + logic dll + fonts to exact-windows.exe -> koko.exe.

One double-clickable file: the host reads the appended bundle
(host/windows/src/bundle.rs in efrizalde/exact), extracts the
dll and fonts once to LocalAppData, and runs with no arguments
and no environment variables.

Usage:
  bundle-windows-exe.py <exact-windows.exe> <app.plan> <koko_logic.dll> <fonts-dir> <out.exe>

Inputs are validated before anything is written: an empty plan,
a non-PE dll, an empty/garbage fonts dir, or an output path that
aliases an input used to bundle silently into a koko.exe that
only failed on the tester's machine (the workflow logs the
bundle step and relies on verify-mvp-artifact.sh to gate, and
that gate now parses the bundle footer too). The size floors
and the required Geist face set mirror that gate: a sub-floor
plan/dll/host or a fonts dir missing faces bundled exit 0 into
a koko.exe the verifier then rejected (or, for a missing face,
one that silently fell back to Segoe UI for that weight), and
a font face was four magic bytes over padding -- a truncated
or bit-flipped Geist bundled and verified as a real face while
DirectWrite refused it, and any DLL-characteristic PE counted
as the logic module although the host resolves the
exact_logic_* exports by name and refuses a dll without them,
and a required face was any structurally valid font under
that filename -- Geist-Regular copied over Geist-Bold, or
another family's face renamed, bundled as the shipped set
while that weight silently rendered as another face, so a
required name now also proves its PostScript name and OS/2
weight class.
Exit 2 on any invalid input, with no output file written or
replaced.
"""

import os
import struct
import sys
import tempfile
from pathlib import Path

MAGIC = b"EXACTBNDL1\0\0\0\0\0\0"
FOOTER_LEN = len(MAGIC) + 8 + 4 + 8
FONT_MAGICS = (b"\x00\x01\x00\x00", b"true", b"OTTO", b"ttcf")
FONT_SUFFIXES = (".ttf", ".otf", ".ttc")
# Floors and the shipped face set mirror verify-mvp-artifact.sh
# (MIN_EXE/MIN_PLAN/MIN_LIB/MIN_FONT and its Geist list): the
# bundler must not produce a koko.exe its own gate rejects, and
# a bundle missing a face is not the single-file build even
# when every entry present is well-formed.
MIN_EXE = 1048576
MIN_PLAN = 102400
MIN_LIB = 102400
MIN_FONT = 65536
REQUIRED_FACES = (
    "Geist-Regular.ttf",
    "Geist-Medium.ttf",
    "Geist-SemiBold.ttf",
    "Geist-Bold.ttf",
    "GeistMono-Regular.ttf",
)
# Face identity, not just face structure: filename -> (name
# table PostScript name, OS/2 usWeightClass) of the shipped
# face in apps/koko/assets/fonts/. A structurally valid font
# under a required name -- Geist-Regular copied over
# Geist-Bold by a staging slip, or any other family's face
# renamed -- bundled and verified real while that weight
# silently rendered as another (or fell back). The filename
# is the claim; the name table and weight class are the
# evidence DirectWrite actually selects by.
FACE_IDENTITY = {
    "Geist-Regular.ttf": ("Geist-Regular", 400),
    "Geist-Medium.ttf": ("Geist-Medium", 500),
    "Geist-SemiBold.ttf": ("Geist-SemiBold", 600),
    "Geist-Bold.ttf": ("Geist-Bold", 700),
    "GeistMono-Regular.ttf": ("GeistMono-Regular", 400),
}
FONT_LICENCE = "OFL.txt"
# The exports the Windows host resolves by name with
# GetProcAddress before it runs a single turn (fork
# host/windows/src/module.rs resolve()): a dll without them
# -- any other cdylib renamed koko_logic.dll, or this one
# truncated in its export section -- is a PE the loader maps
# and the host then refuses, exactly like a stub.
REQUIRED_EXPORTS = (
    b"exact_logic_abi",
    b"exact_logic_alloc",
    b"exact_logic_call",
    b"exact_logic_create",
    b"exact_logic_dealloc",
    b"exact_logic_destroy",
    b"exact_logic_output",
    b"exact_logic_output_len",
)
# Non-face companions the staged fonts dir carries (OFL.txt).
# Anything else -- an .exe/.dll dropped into fonts/ -- would be
# extracted under LocalAppData beside the real module.
COMPANION_SUFFIXES = (".txt", ".md")
COMPANION_STEMS = {"license", "licence", "notice", "readme", "ofl", "copying"}
RESERVED_STEMS = (
    {"con", "prn", "aux", "nul"}
    | {f"com{i}" for i in range(1, 10)}
    | {f"lpt{i}" for i in range(1, 10)}
)


class BundleError(Exception):
    pass


def fnv1a(data: bytes) -> int:
    h = 0xCBF29CE484222325
    for byte in data:
        h = ((h ^ byte) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return h


def bundle(exe: bytes, entries: list[tuple[str, bytes]]) -> bytes:
    payload = b""
    for name, data in entries:
        payload += struct.pack("<H", len(name.encode())) + name.encode()
        payload += struct.pack("<Q", len(data)) + data
    footer = MAGIC + struct.pack("<QIQ", len(payload), len(entries), fnv1a(payload))
    return exe + payload + footer


def check_round_trip(out: bytes, entries: list[tuple[str, bytes]]) -> None:
    """Re-parse the built bundle the way the host will; a mismatch
    here is a bundler bug and must not ship as a plausible exe."""
    if len(out) < FOOTER_LEN or out[-FOOTER_LEN:-FOOTER_LEN + len(MAGIC)] != MAGIC:
        raise BundleError("internal: built bundle has no footer magic")
    payload_len, count, checksum = struct.unpack("<QIQ", out[-20:])
    payload = out[len(out) - FOOTER_LEN - payload_len:len(out) - FOOTER_LEN]
    if len(payload) != payload_len or count != len(entries):
        raise BundleError("internal: built bundle footer disagrees with entries")
    if fnv1a(payload) != checksum:
        raise BundleError("internal: built bundle checksum mismatch")
    pos = 0
    for name, data in entries:
        if pos + 2 > len(payload):
            raise BundleError("internal: built bundle payload truncated")
        (name_len,) = struct.unpack_from("<H", payload, pos)
        pos += 2
        got_name = payload[pos:pos + name_len]
        pos += name_len
        if pos + 8 > len(payload):
            raise BundleError("internal: built bundle payload truncated")
        (data_len,) = struct.unpack_from("<Q", payload, pos)
        pos += 8
        if got_name != name.encode() or payload[pos:pos + data_len] != data:
            raise BundleError(f"internal: built bundle entry {name} corrupted")
        pos += data_len
    if pos != len(payload):
        raise BundleError("internal: built bundle payload has trailing bytes")


def read_input(path: Path, label: str) -> bytes:
    if not path.is_file():
        raise BundleError(f"{label} is not a regular file: {path}")
    try:
        data = path.read_bytes()
    except OSError as exc:
        raise BundleError(f"cannot read {label} {path}: {exc}") from exc
    if not data:
        raise BundleError(f"{label} is empty: {path}")
    return data


def check_pe(data: bytes, label: str, path: Path,
             want_dll: bool = False) -> int:
    """Structural PE check, mirroring verify-mvp-artifact.sh.

    MZ alone is a DOS stub wearing an .exe/.dll name: it bundled
    exit 0 and only failed on the tester's machine. A real PE
    carries a PE signature at e_lfanew, a COFF header (known
    machine, sections), a PE32/PE32+ optional header, and
    section raw data inside the file. Returns the COFF machine
    type so the caller can refuse a dll built for another arch
    than the host (an ARM64 dll beside an x64 host bundled exit
    0 and only failed to load on the tester's machine)."""
    def fail(why: str) -> None:
        raise BundleError(f"{label} is not a PE image ({why}): {path}")
    if len(data) < 64 or not data.startswith(b"MZ"):
        fail("no DOS header")
    (off,) = struct.unpack_from("<I", data, 60)
    if off < 64 or off % 4 or off + 24 > len(data) \
            or data[off:off + 4] != b"PE\0\0":
        fail("no PE signature")
    machine, sections = struct.unpack_from("<HH", data, off + 4)
    (opt_size,) = struct.unpack_from("<H", data, off + 20)
    if machine == 0 or not 1 <= sections <= 96 or opt_size < 2:
        fail("bad COFF header")
    # IMAGE_FILE_DLL: an exe image wearing the dll's name (or a
    # dll image as the host) is structurally a PE and bundled
    # exit 0, but the loader refuses it on the tester's machine
    # exactly like a stub.
    (characteristics,) = struct.unpack_from("<H", data, off + 22)
    if bool(characteristics & 0x2000) != want_dll:
        fail("DLL characteristic set" if characteristics & 0x2000
             else "DLL characteristic missing")
    if not characteristics & 0x0002:
        fail("executable characteristic missing")
    (opt_magic,) = struct.unpack_from("<H", data, off + 24)
    # PE32/PE32+ only (a ROM optional header is not a Win32
    # image), long enough for the standard+Windows fields,
    # and matching the machine width: see the verifier.
    machines_32 = {0x014C, 0x01C0, 0x01C4, 0x01F0, 0x5032, 0x6232}
    machines_64 = {0x8664, 0xAA64, 0xA641, 0xA64E, 0x0200,
                   0x5064, 0x5128, 0x6264}
    if opt_magic == 0x10B:
        if opt_size < 96 or machine not in machines_32:
            fail("bad optional header")
    elif opt_magic == 0x20B:
        if opt_size < 112 or machine not in machines_64:
            fail("bad optional header")
    else:
        fail("bad optional header")
    if off + 24 + opt_size > len(data):
        fail("section table outside file")
    # Subsystem (optional header +68 in both PE32 and PE32+):
    # a native (1), WinCE (9) or EFI (10-13) image is
    # structurally a PE with an entry point in an executable
    # section, and bundled exit 0, but the Windows loader
    # refuses it as a Win32 app exactly like a stub. Only
    # GUI (2) and console (3) run on the tester's machine.
    (subsystem,) = struct.unpack_from("<H", data, off + 92)
    if subsystem not in (2, 3):
        fail(f"subsystem {subsystem} is not Windows GUI/console")
    (entry_rva,) = struct.unpack_from("<I", data, off + 40)
    table = off + 24 + opt_size
    if table + sections * 40 > len(data):
        fail("section table outside file")
    # The rest of the optional header is the loader's map:
    # image base, alignments, image/header sizes, stack/heap
    # and the data directories were never read, so an image
    # whose sections look real but whose map is nonsense
    # (zero/non-power alignments, SizeOfImage smaller than
    # the sections it must hold, headers claiming section
    # bytes, commit over reserve, a directory table running
    # into the section table, import/TLS/reloc directories
    # pointing past EOF or into BSS) bundled exit 0 and only
    # failed on the tester's machine. See the verifier.
    opt = off + 24
    plus = opt_magic == 0x20B
    dirs_at = 112 if plus else 96
    (num_dirs,) = struct.unpack_from("<I", data, opt + dirs_at - 4)
    if num_dirs > 16 or opt_size < dirs_at + 8 * num_dirs:
        fail("bad data directory count")
    if plus:
        (image_base,) = struct.unpack_from("<Q", data, opt + 24)
        stack_reserve, stack_commit, heap_reserve, \
            heap_commit = struct.unpack_from(
                "<QQQQ", data, opt + 72)
        (loader_flags,) = struct.unpack_from("<I", data, opt + 104)
    else:
        (image_base,) = struct.unpack_from("<I", data, opt + 28)
        stack_reserve, stack_commit, heap_reserve, \
            heap_commit = struct.unpack_from(
                "<IIII", data, opt + 72)
        (loader_flags,) = struct.unpack_from("<I", data, opt + 88)
    section_align, file_align = struct.unpack_from(
        "<II", data, opt + 32)
    (win32_version,) = struct.unpack_from("<I", data, opt + 48)
    size_of_image, size_of_headers = struct.unpack_from(
        "<II", data, opt + 56)
    def pow2(x: int) -> bool:
        return x > 0 and x & (x - 1) == 0
    def align_up(x: int, a: int) -> int:
        return (x + a - 1) // a * a
    if image_base == 0 or image_base % 65536 \
            or image_base >= 1 << 47:
        fail("bad image base")
    if not pow2(file_align) or not 512 <= file_align <= 65536 \
            or not pow2(section_align) \
            or section_align < file_align \
            or (section_align < 4096
                and section_align != file_align):
        fail("bad section/file alignment")
    if win32_version or loader_flags:
        fail("reserved optional header field set")
    if size_of_headers < table + sections * 40 \
            or size_of_headers % file_align \
            or size_of_headers > len(data):
        fail("bad size of headers")
    if size_of_image % section_align \
            or size_of_image < align_up(size_of_headers,
                                         section_align):
        fail("bad size of image")
    if not stack_reserve or not stack_commit \
            or stack_commit > stack_reserve \
            or not heap_reserve or not heap_commit \
            or heap_commit > heap_reserve:
        fail("bad stack/heap reserve/commit")
    have_raw = False
    entry_ok = want_dll and entry_rva == 0
    raw_ranges: list[tuple[int, int]] = []
    va_ranges: list[tuple[int, int]] = []
    sec_ranges: list[tuple[int, int, int]] = []
    image_end = align_up(size_of_headers, section_align)
    for i in range(sections):
        vsize, va, raw_size, raw_ptr = struct.unpack_from(
            "<IIII", data, table + i * 40 + 8)
        (sec_chars,) = struct.unpack_from(
            "<I", data, table + i * 40 + 36)
        # Every section is mapped, not just the entry one:
        # a sibling section past EOF, raw/virtual ranges
        # overlapping, or a section over the header page
        # bundled beside one good .text (see the verifier).
        # The mapped span is the virtual size rounded to
        # SectionAlignment (raw size when virtual is 0):
        # raw bytes past it are not mapped however real
        # they look in the file, and a section VA/raw
        # pointer off its alignment is refused outright.
        span = max(vsize, raw_size)
        mapped = align_up(vsize or raw_size, section_align)
        if raw_size:
            if raw_ptr < table + sections * 40 \
                    or raw_ptr % file_align \
                    or raw_ptr + raw_size > len(data):
                fail("section data outside file")
            have_raw = True
            if any(raw_ptr < end and start < raw_ptr + raw_size
                   for start, end in raw_ranges):
                fail("overlapping section data")
            raw_ranges.append((raw_ptr, raw_ptr + raw_size))
        if span:
            if va == 0 or va % section_align \
                    or va < align_up(size_of_headers,
                                     section_align) \
                    or va + mapped > 0x100000000:
                fail("bad section virtual range")
            if any(va < end and start < va + mapped
                   for start, end in va_ranges):
                fail("overlapping section virtual range")
            va_ranges.append((va, va + mapped))
            sec_ranges.append((va, mapped, raw_size))
            image_end = max(image_end, va + mapped)
        # Entry point in mapped raw bytes of an executable
        # section (a dll may have entry 0; a host may not).
        if raw_size and va <= entry_rva < va + mapped \
                and entry_rva - va < raw_size \
                and sec_chars & 0x20000000:
            entry_ok = True
    if not have_raw:
        fail("no section data in file")
    if not entry_ok:
        fail("entry point outside executable section")
    if size_of_image < image_end:
        fail("size of image smaller than sections")
    if raw_ranges and size_of_headers > min(
            start for start, _end in raw_ranges):
        fail("size of headers over section data")
    # Every declared data directory is walked by the loader
    # (imports, TLS callbacks, relocations, load config)
    # or read as identity evidence (exports, resources,
    # debug): a directory pointing past EOF, into BSS
    # zeroes, or over the headers is not the image the
    # sections claim. The certificate table is the one
    # file-offset directory; architecture/reserved are
    # reserved-zero, global-ptr carries no size.
    for i in range(num_dirs):
        dir_rva, dir_size = struct.unpack_from(
            "<II", data, opt + dirs_at + 8 * i)
        if i == 4:  # certificate table: file offset
            if dir_rva == 0 and dir_size == 0:
                continue
            if dir_size < 8 or dir_rva % 8 \
                    or dir_rva < size_of_headers \
                    or dir_rva + dir_size > len(data) \
                    or any(dir_rva < end
                           and start < dir_rva + dir_size
                           for start, end in raw_ranges):
                fail("certificate table outside file")
            (cert_len,) = struct.unpack_from("<I", data, dir_rva)
            if cert_len < 8 or cert_len % 8 \
                    or cert_len > dir_size:
                fail("bad certificate length")
            continue
        if i in (7, 15):  # architecture / reserved
            if dir_rva or dir_size:
                fail("reserved data directory set")
            continue
        if i == 8:  # global pointer: address, no size
            if dir_size or (dir_rva
                            and dir_rva >= size_of_headers
                            and not any(
                                va <= dir_rva < va + mapped
                                for va, mapped, _raw
                                in sec_ranges)):
                fail("bad global pointer directory")
            continue
        if (dir_rva == 0) != (dir_size == 0):
            fail("half-empty data directory")
        if dir_rva == 0:
            continue
        if dir_rva + dir_size <= size_of_headers:
            continue
        if not any(va <= dir_rva
                   and dir_rva + dir_size <= va + mapped
                   and dir_rva - va + dir_size <= raw_size
                   for va, mapped, raw_size in sec_ranges):
            fail("data directory outside sections")
    return machine


def logic_exports_problem(data: bytes) -> str | None:
    """None when the PE export directory carries every export
    the host resolves by name, else why not. PE structure
    alone counted any DLL-characteristic image as the logic
    module: the export directory is the identity evidence,
    and its tables must be the ones GetProcAddress walks --
    names sorted for its binary search, ordinals inside the
    function table, and each required name landing on code
    in an executable section, not on a forwarder string
    pointing at some other dll's function."""
    if len(data) < 64 or not data.startswith(b"MZ"):
        return "no DOS header"
    (off,) = struct.unpack_from("<I", data, 60)
    if off < 64 or off + 24 > len(data) or data[off:off + 4] != b"PE\0\0":
        return "no PE signature"
    sections = struct.unpack_from("<H", data, off + 6)[0]
    (opt_size,) = struct.unpack_from("<H", data, off + 20)
    (opt_magic,) = struct.unpack_from("<H", data, off + 24)
    if opt_magic == 0x20B:
        dirs_at = off + 24 + 112
    elif opt_magic == 0x10B:
        dirs_at = off + 24 + 96
    else:
        return "bad optional header"
    if opt_size < dirs_at - (off + 24) + 8 \
            or dirs_at + 8 > len(data):
        return "no export data directory"
    (num_dirs,) = struct.unpack_from("<I", data, dirs_at - 4)
    export_rva, export_size = struct.unpack_from("<II", data, dirs_at)
    if num_dirs < 1 or export_rva == 0 or export_size < 40:
        return "no export directory"
    table = off + 24 + opt_size
    if not 1 <= sections <= 96 or table + sections * 40 > len(data):
        return "section table outside file"
    spans = []
    for i in range(sections):
        vsize, va, raw_size, raw_ptr = struct.unpack_from(
            "<IIII", data, table + i * 40 + 8)
        (sec_chars,) = struct.unpack_from(
            "<I", data, table + i * 40 + 36)
        spans.append((va, max(vsize, raw_size), raw_size,
                      raw_ptr, sec_chars))

    def rva_off(rva: int, length: int) -> tuple[int, int] | None:
        # The section whose virtual span holds the RVA is the
        # mapping the loader uses; the bytes must also lie in
        # that section's raw data inside the file (a span
        # padded past raw_size is zeroes, not a table).
        for va, span, raw_size, raw_ptr, sec_chars in spans:
            if va <= rva < va + span:
                delta = rva - va
                if delta + length > raw_size \
                        or raw_ptr + delta + length > len(data):
                    return None
                return raw_ptr + delta, sec_chars
        return None

    def read_name(rva: int) -> bytes | None:
        got = rva_off(rva, 1)
        if got is None:
            return None
        start = got[0]
        end = data.find(b"\0", start, start + 513)
        if end <= start:
            return None
        name = data[start:end]
        if any(c < 0x21 or c > 0x7E for c in name):
            return None
        return name

    got = rva_off(export_rva, 40)
    if got is None:
        return "export directory outside file"
    (_chars, _stamp, _major, _minor, name_rva, _base,
     num_funcs, num_names, addr_funcs, addr_names,
     addr_ordinals) = struct.unpack_from("<IIHHIIIIIII", data, got[0])
    if num_funcs < len(REQUIRED_EXPORTS) \
            or num_names < len(REQUIRED_EXPORTS) \
            or num_names > num_funcs or num_funcs > 0x100000:
        return "export table declares too few functions"
    if name_rva and read_name(name_rva) is None:
        return "export directory name outside file"
    tables = []
    for addr, count, width in ((addr_funcs, num_funcs, 4),
                               (addr_names, num_names, 4),
                               (addr_ordinals, num_names, 2)):
        got = rva_off(addr, count * width)
        if got is None:
            return "export table outside file"
        tables.append(got[0])
    funcs_at, names_at, ordinals_at = tables
    seen: list[bytes] = []
    for i in range(num_names):
        (name_rva_i,) = struct.unpack_from("<I", data, names_at + 4 * i)
        name = read_name(name_rva_i)
        if name is None:
            return "export name outside file"
        if seen and name <= seen[-1]:
            return "export names not sorted for GetProcAddress"
        seen.append(name)
        (ordinal,) = struct.unpack_from(
            "<H", data, ordinals_at + 2 * i)
        if ordinal >= num_funcs:
            return "export ordinal outside function table"
        (func_rva,) = struct.unpack_from(
            "<I", data, funcs_at + 4 * ordinal)
        if func_rva == 0:
            return "named export has no function"
        if name in REQUIRED_EXPORTS:
            if export_rva <= func_rva < export_rva + export_size:
                return f"export {name.decode()} is a forwarder"
            target = rva_off(func_rva, 1)
            if target is None or not target[1] & 0x20000000:
                return f"export {name.decode()} not in " \
                    "executable section"
    missing = [name.decode() for name in REQUIRED_EXPORTS
               if name not in seen]
    if missing:
        return f"missing exports {missing}"
    return None


def check_logic_exports(data: bytes, label: str, path: Path) -> None:
    problem = logic_exports_problem(data)
    if problem:
        raise BundleError(
            f"{label} is not the exact logic module "
            f"({problem}): {path} (the host resolves "
            "exact_logic_* by name and would refuse it)")


def _font_checksum(data: bytes) -> int:
    data += b"\0" * ((-len(data)) % 4)
    return sum(struct.unpack(f">{len(data) // 4}I", data)) \
        & 0xFFFFFFFF


def _check_sfnt(data: bytes, base: int) -> str | None:
    """One sfnt face at base; None when structurally a font.

    Magic alone counted four bytes over padding (or a truncated
    Geist padded back to size, or a bit-flipped table) as a
    shipped face: the bundle verified real and DirectWrite
    silently fell back. The table directory must fit, every
    table must lie inside the file past the directory, the
    tables a text face cannot render without must be present,
    and every table checksum (plus the whole-font checksum
    for a standalone face) must match, which is exactly the
    evidence a truncation or bit flip destroys. Structure
    alone still counted a face with one empty glyph, a cmap
    subtable of four zero bytes, zeroed hhea/OS/2 metrics and
    a version-0 OS/2 of version-4 length as the shipped
    Geist: identity (name + weight) was right and every
    checksum matched, but no codepoint mapped to a glyph
    with an outline, so DirectWrite fell back for all text.
    The tables must also agree with each other (glyph count
    vs loca/hmtx/post, a Unicode cmap mapping to real
    glyphs, metrics a layout engine can use).
    """
    if len(data) < base + 12:
        return "truncated offset table"
    sfnt, num_tables, search_range, entry_selector, \
        range_shift = struct.unpack_from(">IHHHH", data, base)
    if sfnt not in (0x00010000, 0x74727565, 0x4F54544F):
        return "bad sfnt version"
    if not 1 <= num_tables <= 256:
        return "bad table count"
    want_selector = num_tables.bit_length() - 1
    if entry_selector != want_selector \
            or search_range != 16 * (1 << want_selector) \
            or range_shift != 16 * num_tables - search_range:
        return "bad offset-table search fields"
    dir_end = base + 12 + 16 * num_tables
    if dir_end > len(data):
        return "table directory outside file"
    tables: dict[bytes, tuple[int, int, int]] = {}
    for i in range(num_tables):
        tag, checksum, offset, length = struct.unpack_from(
            ">4sIII", data, base + 12 + 16 * i)
        if any(c < 0x20 or c > 0x7E for c in tag):
            return "non-printable table tag"
        if tag in tables:
            return f"duplicate table {tag!r}"
        if offset < dir_end or offset + length > len(data):
            return f"table {tag!r} outside file"
        tables[tag] = (checksum, offset, length)
    required = {b"head", b"hhea", b"maxp", b"hmtx", b"cmap",
                b"name", b"post", b"OS/2"}
    missing = sorted(required - tables.keys())
    if missing:
        return f"missing tables {missing}"
    if not {b"glyf", b"CFF ", b"CFF2"} & tables.keys():
        return "no outline table"
    if b"glyf" in tables and b"loca" not in tables:
        return "glyf without loca"
    for tag, (checksum, offset, length) in tables.items():
        raw = data[offset:offset + length]
        if tag == b"head":
            if length != 54:
                return "head table length is not 54"
            if struct.unpack_from(">I", raw, 12)[0] != 0x5F0F3CF5:
                return "bad head magic"
            # checkSumAdjustment is zeroed for the table sum.
            raw = raw[:8] + b"\0\0\0\0" + raw[12:]
        if _font_checksum(raw) != checksum:
            return f"table {tag!r} checksum mismatch"
    # One table's bytes are not another's: overlapping ranges
    # make two tags claim the same evidence.
    spans = sorted((offset, offset + length)
                   for _sum, offset, length in tables.values()
                   if length)
    if any(spans[i][1] > spans[i + 1][0]
           for i in range(len(spans) - 1)):
        return "overlapping tables"

    # Bytes no table owns are not evidence either: nonzero
    # gap/trailing bytes (whole-font checksum repaired via
    # head) and unaligned table offsets passed as the shipped
    # face while carrying a payload no reader parses, and an
    # sfnt flavour naming the other outline format (OTTO over
    # glyf, 1.0 over CFF) is two claims about one face.
    if any(length and offset % 4
           for _sum, offset, length in tables.values()):
        return "unaligned table offset"
    if base == 0:
        pos = 0
        for start, end in sorted([(0, dir_end)] + spans):
            if any(data[pos:start]):
                return "nonzero bytes outside tables"
            pos = max(pos, end)
        if any(data[pos:]):
            return "nonzero bytes outside tables"
    if sfnt == 0x4F54544F:
        if b"glyf" in tables or b"loca" in tables \
                or not {b"CFF ", b"CFF2"} & tables.keys():
            return "OTTO flavour without CFF outlines"
    elif {b"CFF ", b"CFF2"} & tables.keys():
        return "TrueType flavour with CFF outlines"

    def table(tag):
        _sum, offset, length = tables[tag]
        return data[offset:offset + length]

    def u16(raw, at):
        return struct.unpack_from(">H", raw, at)[0]

    def i16(raw, at):
        return struct.unpack_from(">h", raw, at)[0]

    def u32(raw, at):
        return struct.unpack_from(">I", raw, at)[0]

    if b"gasp" in tables:
        # Grid-fitting ranges were never read: a version no
        # reader defines, ranges out of order or not ending
        # at 0xFFFF, or behaviour bits outside the version
        # counted as the shipped hinting policy.
        gasp = table(b"gasp")
        if len(gasp) < 4 or u16(gasp, 0) not in (0, 1) \
                or len(gasp) != 4 + 4 * u16(gasp, 2) \
                or u16(gasp, 2) == 0:
            return "bad gasp table"
        gasp_bits = 0x0003 if u16(gasp, 0) == 0 else 0x000F
        gasp_ppems = [u16(gasp, 4 + 4 * i)
                      for i in range(u16(gasp, 2))]
        if gasp_ppems[-1] != 0xFFFF or any(
                a >= b for a, b in zip(gasp_ppems,
                                       gasp_ppems[1:])) \
                or any(u16(gasp, 6 + 4 * i) & ~gasp_bits
                       for i in range(u16(gasp, 2))):
            return "bad gasp ranges"
    head = table(b"head")
    # Version and direction hint are not decoration: a head
    # claiming another version, or a hint outside -2..2, is
    # a face layout engines read differently from the gate.
    if u32(head, 0) != 0x00010000 \
            or i16(head, 48) not in (-2, -1, 0, 1, 2):
        return "bad head version/direction hint"
    if not 16 <= u16(head, 18) <= 16384:
        return "head unitsPerEm out of range"
    if i16(head, 36) > i16(head, 40) \
            or i16(head, 38) > i16(head, 42):
        return "head bounding box inverted"
    if u16(head, 44) & ~0x7F:
        return "head macStyle reserved bits set"
    loc_format = i16(head, 50)
    if loc_format not in (0, 1) or i16(head, 52) != 0:
        return "bad head loca/glyph format"
    maxp = table(b"maxp")
    if len(maxp) < 6:
        return "short maxp table"
    num_glyphs = u16(maxp, 4)
    if b"glyf" in tables:
        if u32(maxp, 0) != 0x00010000 or len(maxp) != 32:
            return "maxp is not version 1.0 for glyf outlines"
        if u16(maxp, 14) not in (1, 2):
            return "maxp maxZones outside 1..2"
    elif u32(maxp, 0) != 0x00005000 or len(maxp) != 6:
        return "maxp is not version 0.5 for CFF outlines"
    if num_glyphs < 2:
        return "maxp declares no glyphs past .notdef"
    hhea = table(b"hhea")
    if len(hhea) != 36 or u32(hhea, 0) != 0x00010000:
        return "bad hhea table"
    if i16(hhea, 4) <= i16(hhea, 6) or u16(hhea, 10) == 0 \
            or i16(hhea, 32) != 0:
        return "hhea metrics unusable"
    if any(i16(hhea, at) for at in (24, 26, 28, 30)) \
            or (i16(hhea, 18) == 0 and i16(hhea, 20) == 0):
        # Reserved fields are zero and the caret slope is a
        # direction: both-zero rise/run names no caret a
        # layout engine can place.
        return "hhea reserved/caret fields bad"
    num_hmetrics = u16(hhea, 34)
    if not 1 <= num_hmetrics <= num_glyphs:
        return "hhea numberOfHMetrics outside glyph count"
    if len(table(b"hmtx")) != 4 * num_hmetrics \
            + 2 * (num_glyphs - num_hmetrics):
        # Trailing hmtx bytes are metrics no glyph owns;
        # a short table is bearings read from the next table.
        return "hmtx length disagrees with glyph count"
    hmtx_all = table(b"hmtx")
    advances = []
    bearings = []
    for i in range(num_glyphs):
        if i < num_hmetrics:
            advances.append(u16(hmtx_all, 4 * i))
            bearings.append(i16(hmtx_all, 4 * i + 2))
        else:
            advances.append(u16(hmtx_all, 4 * (num_hmetrics - 1)))
            bearings.append(i16(
                hmtx_all, 4 * num_hmetrics + 2 * (i - num_hmetrics)))
    if u16(hhea, 10) != max(advances) \
            or i16(hhea, 12) != min(bearings):
        # advanceWidthMax/minLeftSideBearing are defined as
        # these extrema; a drifted copy clips or shifts text
        # in engines that trust hhea over hmtx.
        return "hhea advance/bearing extrema disagree"
    os2 = table(b"OS/2")
    os2_version = u16(os2, 0) if len(os2) >= 2 else 99
    os2_len = {0: 68, 1: 78, 2: 96, 3: 96, 4: 96, 5: 100}
    if os2_version not in os2_len \
            or len(os2) != os2_len[os2_version]:
        return "OS/2 version/length disagree"
    fs_type = u16(os2, 8)
    if not 1 <= u16(os2, 4) <= 1000 \
            or not 1 <= u16(os2, 6) <= 9 \
            or fs_type & ~0x030E \
            or bin(fs_type & 0x000E).count("1") > 1 \
            or any(not 0x20 <= c <= 0x7E for c in os2[58:62]) \
            or u16(os2, 64) > u16(os2, 66):
        # Weight/width classes outside their ranges, reserved
        # or mutually exclusive embedding bits, a vendor id
        # that is not printable ASCII, or a first char past
        # the last: selection and licensing read these, and
        # the identity gate only pinned weight for the five
        # shipped names.
        return "OS/2 class/embedding/vendor fields bad"
    if os2_version >= 2 and (i16(os2, 86) <= 0
                             or i16(os2, 88) <= 0):
        return "OS/2 x/cap height unusable"
    fs_selection = u16(os2, 62)
    if fs_selection & ~0x3FF \
            or fs_selection & 0x20 and fs_selection & 0x40:
        return "OS/2 fsSelection contradictory"
    if os2_version >= 1 and (i16(os2, 68) <= i16(os2, 70)
                             or u16(os2, 74) + u16(os2, 76) == 0):
        return "OS/2 typo/win metrics unusable"
    post = table(b"post")
    if len(post) < 32 or u32(post, 0) not in (
            0x00010000, 0x00020000, 0x00025000, 0x00030000,
            0x00040000):
        return "bad post table"
    post_format = u32(post, 0)
    if post_format in (0x00010000, 0x00030000) \
            and len(post) != 32:
        return "post table length disagrees with format"
    if post_format == 0x00025000 \
            and len(post) != 32 + num_glyphs:
        return "post table length disagrees with format"
    if post_format == 0x00040000 \
            and len(post) != 32 + 2 * num_glyphs:
        return "post table length disagrees with format"
    if post_format == 0x00020000:
        if len(post) < 34 + 2 * num_glyphs \
                or u16(post, 32) != num_glyphs:
            return "post glyph count disagrees with maxp"
        # The index array was bounded but never read: an
        # index past the custom names, a custom name no
        # glyph references, a duplicate or non-printable
        # name, or bytes the Pascal strings do not consume
        # counted as glyph naming no reader can resolve.
        indices = struct.unpack_from(
            ">%dH" % num_glyphs, post, 34)
        pos = 34 + 2 * num_glyphs
        custom = []
        while pos < len(post):
            size = post[pos]
            if size == 0 or pos + 1 + size > len(post) \
                    or any(not 33 <= c <= 126
                           for c in post[pos + 1:pos + 1 + size]):
                return "post custom glyph name bad"
            custom.append(post[pos + 1:pos + 1 + size])
            pos += 1 + size
        if len(set(custom)) != len(custom) \
                or {idx - 258 for idx in indices if idx >= 258} \
                != set(range(len(custom))):
            return "post glyph name index outside table"
    name = table(b"name")
    if len(name) < 6 or u16(name, 0) not in (0, 1):
        return "bad name table"
    name_count, name_storage = u16(name, 2), u16(name, 4)
    records_end = 6 + 12 * name_count
    lang_tags = []
    if u16(name, 0) == 1:
        if records_end + 2 > len(name):
            return "name langTag records outside table"
        lang_count = u16(name, records_end)
        for i in range(lang_count):
            at = records_end + 2 + 4 * i
            if at + 4 > len(name):
                return "name langTag records outside table"
            lang_tags.append((u16(name, at), u16(name, at + 2)))
        records_end += 2 + 4 * lang_count
    if records_end > len(name) or name_storage != records_end:
        # A gap before string storage is bytes no record
        # owns; storage inside the records reads them as text.
        return "name records outside table"
    # Records are sorted by platform/encoding/language/id
    # with no duplicates (PostScript duplicates are the
    # identity gate's to name), on encodings those platforms
    # define, and every string decodes in its encoding
    # without control characters: only the PostScript
    # records were ever read, so a second family record, an
    # unsorted table a binary search misses, or a licence
    # string of controls counted as the shipped identity.
    prev_key = None
    name_strings = []
    for i in range(name_count):
        platform, encoding, language, name_id, str_len, \
            str_off = struct.unpack_from(
                ">HHHHHH", name, 6 + 12 * i)
        key = (platform, encoding, language, name_id)
        if prev_key is not None and key <= prev_key \
                and not (key == prev_key and name_id == 6):
            return "name records unsorted or duplicated"
        prev_key = key
        if platform == 0 and encoding > 6 \
                or platform == 3 and encoding not in (
                    0, 1, 2, 3, 4, 5, 6, 10):
            return "name record encoding undefined"
        name_strings.append(
            (platform, encoding, str_len, str_off))
    name_strings += [(3, 1, str_len, str_off)
                     for str_len, str_off in lang_tags]
    for platform, encoding, str_len, str_off in name_strings:
        if str_len == 0 \
                or name_storage + str_off + str_len > len(name):
            return "name string outside table"
        raw = name[name_storage + str_off:
                   name_storage + str_off + str_len]
        if platform == 0 or (platform == 3
                             and encoding in (0, 1, 10)):
            if str_len % 2:
                return "name string is not UTF-16BE"
            try:
                text = raw.decode("utf-16-be")
            except UnicodeDecodeError:
                return "name string is not UTF-16BE"
            if any((ord(c) < 32 and c != "\n")
                   or 127 <= ord(c) <= 159 for c in text):
                return "name string has control characters"
        elif any((c < 32 and c != 10) or c == 127 for c in raw):
            return "name string has control characters"

    # String-storage bytes no record (or language tag)
    # references are a second, unread identity in the same
    # table; shared strings stay legitimate, so coverage is
    # the union of the referenced spans.
    name_pos = 0
    for start, end in sorted(
            (str_off, str_off + str_len)
            for _p, _e, str_len, str_off in name_strings):
        if any(name[name_storage + name_pos:
                    name_storage + start]):
            return "unreferenced name storage bytes"
        name_pos = max(name_pos, end)
    if any(name[name_storage + name_pos:]):
        return "unreferenced name storage bytes"
    outlined_ids = None
    if b"glyf" in tables:
        glyf = table(b"glyf")
        loca = table(b"loca")
        entry = 2 if loc_format == 0 else 4
        if len(loca) != entry * (num_glyphs + 1):
            return "loca length disagrees with glyph count"
        if loc_format == 0:
            offsets = [2 * v for v in struct.unpack(
                ">%dH" % (num_glyphs + 1), loca)]
        else:
            offsets = list(struct.unpack(
                ">%dI" % (num_glyphs + 1), loca))
        if any(a > b for a, b in zip(offsets, offsets[1:])) \
                or offsets[-1] > len(glyf):
            return "loca offsets outside glyf"
        # Outline data, not just its header: a glyph whose
        # contour end points, flags or coordinates run past
        # its loca span (or whose header bbox lies about the
        # points), and a composite naming itself, a glyph
        # past the count, or only empty components, counted
        # as the outlined glyph above while rendering
        # nothing. Simple outlines must parse to their last
        # coordinate inside the span and agree with the bbox;
        # composites must name real components and at least
        # one component that itself renders. A contour of
        # fewer than three points, or with every point on one
        # line, encloses no area however wide its bbox spans
        # on the diagonal, so a glyph whose every contour is
        # like that renders nothing (one such contour beside
        # real ones is legitimate and occurs in real fonts);
        # a composite scaled by zero (or by
        # a singular matrix, or with several scale spellings
        # at once) collapses its component the same way; and
        # bytes past the last coordinate/component are only
        # the zero padding to a 4-byte boundary, never data
        # no reader parses. The hmtx left side bearing is
        # the glyph xMin by definition, so a bearing that
        # disagrees shifts the outline from its metrics.
        hmtx = table(b"hmtx")
        components = {}
        composite_parts = {}
        boxes = {}
        simple_stats = {}
        glyph_instructions = {}
        outlined_ids = set()
        for i in range(num_glyphs):
            start, end = offsets[i], offsets[i + 1]
            if start == end:
                continue
            if end - start < 10:
                return 'glyph outline truncated'
            contours = i16(glyf, start)
            bbox = (i16(glyf, start + 2), i16(glyf, start + 4),
                    i16(glyf, start + 6), i16(glyf, start + 8))
            if contours == 0 or bbox[0] > bbox[2] \
                    or bbox[1] > bbox[3]:
                return 'glyph outline header unusable'
            boxes[i] = bbox
            if i < num_hmetrics:
                lsb = i16(hmtx, 4 * i + 2)
            else:
                lsb = i16(hmtx, 4 * num_hmetrics
                          + 2 * (i - num_hmetrics))
            if lsb != bbox[0]:
                return 'glyph lsb disagrees with xMin'
            if contours > 0:
                if bbox[0] >= bbox[2] or bbox[1] >= bbox[3] \
                        or end - start < 12 + 2 * contours:
                    return 'glyph outline truncated'
                end_pts = struct.unpack_from(
                    ">%dH" % contours, glyf, start + 10)
                if any(a >= b for a, b in
                       zip(end_pts, end_pts[1:])) \
                        or end_pts[0] < 2:
                    return 'glyph contour end points bad'
                total_pts = end_pts[-1] + 1
                pos = start + 10 + 2 * contours
                glyph_instructions[i] = u16(glyf, pos)
                pos += 2 + glyph_instructions[i]
                if pos > end:
                    return 'glyph instructions truncated'
                flags = []
                while len(flags) < total_pts:
                    if pos >= end:
                        return 'glyph flags truncated'
                    flag = glyf[pos]
                    pos += 1
                    if flag & 0x80:
                        return 'glyph flag reserved bit set'
                    repeat = 1
                    if flag & 0x08:
                        if pos >= end:
                            return 'glyph flags truncated'
                        repeat += glyf[pos]
                        pos += 1
                    flags.extend([flag] * repeat)
                if len(flags) != total_pts:
                    return 'glyph flag count disagrees'
                coords = []
                for short_bit, same_bit in ((0x02, 0x10),
                                            (0x04, 0x20)):
                    vals = []
                    cur = 0
                    for flag in flags:
                        if flag & short_bit:
                            if pos >= end:
                                return 'glyph coords truncated'
                            step = glyf[pos]
                            pos += 1
                            cur += step if flag & same_bit \
                                else -step
                        elif not flag & same_bit:
                            if pos + 2 > end:
                                return 'glyph coords truncated'
                            cur += i16(glyf, pos)
                            pos += 2
                        vals.append(cur)
                    coords.append(vals)
                if (min(coords[0]), min(coords[1]),
                        max(coords[0]), max(coords[1])) != bbox:
                    return 'glyph bbox disagrees with points'
                pts = list(zip(coords[0], coords[1]))
                first = 0
                renders_area = False
                for last in end_pts:
                    contour_pts = list(dict.fromkeys(
                        pts[first:last + 1]))
                    first = last + 1
                    if len(contour_pts) < 3:
                        continue
                    (x0, y0), (x1, y1) = contour_pts[:2]
                    if not all((x - x0) * (y1 - y0)
                               == (y - y0) * (x1 - x0)
                               for x, y in contour_pts):
                        renders_area = True
                if not renders_area:
                    return 'glyph contour degenerate'
                if end - pos > 3 or any(glyf[pos:end]):
                    return 'glyph trailing bytes bad'
                simple_stats[i] = (total_pts, contours)
                outlined_ids.add(i)
            else:
                pos = start + 10
                comps = []
                parts = []
                comp_flags = 0
                while True:
                    if pos + 4 > end:
                        return 'composite glyph truncated'
                    comp_flags, comp = struct.unpack_from(
                        ">HH", glyf, pos)
                    pos += 4
                    if comp_flags & ~0x1FFF \
                            or comp >= num_glyphs or comp == i:
                        return 'composite component bad'
                    comps.append(comp)
                    if comp_flags & 0x0800 and comp_flags & 0x1000:
                        return "composite offset scaling bad"
                    if comp_flags & 0x0001:
                        if pos + 4 > end:
                            return "composite glyph truncated"
                        arg_fmt = ">hh" if comp_flags & 0x0002 \
                            else ">HH"
                        arg1, arg2 = struct.unpack_from(
                            arg_fmt, glyf, pos)
                        pos += 4
                    else:
                        if pos + 2 > end:
                            return "composite glyph truncated"
                        arg_fmt = ">bb" if comp_flags & 0x0002 \
                            else ">BB"
                        arg1, arg2 = struct.unpack_from(
                            arg_fmt, glyf, pos)
                        pos += 2
                    if comp_flags & 0x00C8 not in (
                            0, 0x0008, 0x0040, 0x0080):
                        return "composite scale flags bad"
                    matrix = (16384, 0, 0, 16384)
                    if comp_flags & 0x0008:
                        if pos + 2 > end or i16(glyf, pos) == 0:
                            return "composite scale zero"
                        scale = i16(glyf, pos)
                        matrix = (scale, 0, 0, scale)
                        pos += 2
                    elif comp_flags & 0x0040:
                        if pos + 4 > end \
                                or i16(glyf, pos) == 0 \
                                or i16(glyf, pos + 2) == 0:
                            return "composite scale zero"
                        matrix = (i16(glyf, pos), 0, 0,
                                  i16(glyf, pos + 2))
                        pos += 4
                    elif comp_flags & 0x0080:
                        if pos + 8 > end:
                            return "composite glyph truncated"
                        matrix = tuple(i16(glyf, pos + 2 * k)
                                       for k in range(4))
                        if matrix[0] * matrix[3] \
                                - matrix[1] * matrix[2] == 0:
                            return "composite scale zero"
                        pos += 8
                    parts.append((comp, comp_flags, arg1, arg2,
                                  matrix))
                    if pos > end:
                        return 'composite glyph truncated'
                    if not comp_flags & 0x0020:
                        break
                glyph_instructions[i] = 0
                if comp_flags & 0x0100:
                    if pos + 2 > end \
                            or pos + 2 + u16(glyf, pos) > end:
                        return "composite instructions bad"
                    glyph_instructions[i] = u16(glyf, pos)
                    pos += 2 + glyph_instructions[i]
                if end - pos > 3 or any(glyf[pos:end]):
                    return "composite trailing bytes bad"
                components[i] = comps
                composite_parts[i] = parts

        def renders(gid, seen):
            if gid in outlined_ids:
                return True
            if gid in seen or len(seen) > 64:
                return None
            if gid not in components:
                return False
            seen = seen | {gid}
            vals = [renders(c, seen) for c in components[gid]]
            if any(v is None for v in vals):
                return None
            return any(vals)

        for gid in components:
            verdict = renders(gid, set())
            if verdict is None:
                return 'composite glyph cycle'
            if verdict:
                outlined_ids.add(gid)
        if not any(g >= 1 for g in outlined_ids):
            return "no glyph past .notdef has an outline"
        # The summary tables must agree with the outlines
        # they summarise: head's bbox is the union of glyph
        # bboxes, hhea's minRSB/xMaxExtent are extrema over
        # advance/bearing/width, a composite's bbox is the
        # tight enclosure of its transformed components,
        # point-matching names points that exist, and maxp's
        # maxima cover the points/contours/components/
        # depth/instructions actually present. Each drifted
        # copy passed every checksum while engines trusting
        # the summary clipped, shifted, or under-allocated
        # the glyphs the gate had just verified.
        if boxes:
            union = (min(b[0] for b in boxes.values()),
                     min(b[1] for b in boxes.values()),
                     max(b[2] for b in boxes.values()),
                     max(b[3] for b in boxes.values()))
            if union != tuple(i16(head, at)
                              for at in (36, 38, 40, 42)):
                return "head bbox disagrees with glyphs"
            widths = [boxes[i][2] - boxes[i][0] if i in boxes
                      else 0 for i in range(num_glyphs)]
            if i16(hhea, 14) != min(
                    advances[i] - bearings[i] - widths[i]
                    for i in range(num_glyphs)) \
                    or i16(hhea, 16) != max(
                        bearings[i] + widths[i]
                        for i in range(num_glyphs)):
                return "hhea bearing extrema disagree"
        totals_memo = {}

        def totals(gid, seen):
            if gid in totals_memo:
                return totals_memo[gid]
            if gid in seen:
                return None
            if gid in simple_stats:
                result = (*simple_stats[gid], 0)
            elif gid in components:
                sub = [totals(c, seen | {gid})
                       for c in components[gid]]
                if any(v is None for v in sub):
                    return None
                result = (sum(v[0] for v in sub),
                          sum(v[1] for v in sub),
                          1 + max(v[2] for v in sub))
            else:
                result = (0, 0, 0)
            totals_memo[gid] = result
            return result

        comp_totals = [totals(gid, set()) for gid in components]
        if any(v is None for v in comp_totals):
            return "composite glyph cycle"
        if u16(maxp, 6) < max(
                (v[0] for v in simple_stats.values()), default=0) \
                or u16(maxp, 8) < max(
                    (v[1] for v in simple_stats.values()),
                    default=0) \
                or u16(maxp, 10) < max(
                    (v[0] for v in comp_totals), default=0) \
                or u16(maxp, 12) < max(
                    (v[1] for v in comp_totals), default=0) \
                or u16(maxp, 26) < max(
                    [len(table(tag)) for tag in (b"fpgm", b"prep")
                     if tag in tables]
                    + list(glyph_instructions.values()),
                    default=0) \
                or u16(maxp, 28) < max(
                    (len(c) for c in components.values()),
                    default=0) \
                or u16(maxp, 30) < max(
                    (v[2] for v in comp_totals), default=0):
            return "maxp maxima understate the outlines"
        for gid, parts in composite_parts.items():
            if all(flags & 0x0002 for _c, flags, _a, _b, _m
                   in parts):
                xs = []
                ys = []
                for comp, _flags, dx, dy, matrix in parts:
                    if comp not in boxes:
                        continue
                    box = boxes[comp]
                    for x in (box[0], box[2]):
                        for y in (box[1], box[3]):
                            xs.append(matrix[0] * x
                                      + matrix[1] * y
                                      + dx * 16384)
                            ys.append(matrix[2] * x
                                      + matrix[3] * y
                                      + dy * 16384)
                if xs:
                    tight = (min(xs) // 16384,
                             min(ys) // 16384,
                             -((-max(xs)) // 16384),
                             -((-max(ys)) // 16384))
                    diagonal = all(
                        m[1] == 0 and m[2] == 0
                        for _c, _f, _a, _b, m in parts)
                    inside = (tight[0] <= boxes[gid][0]
                              and tight[1] <= boxes[gid][1]
                              and boxes[gid][2] <= tight[2]
                              and boxes[gid][3] <= tight[3])
                    if boxes[gid] != tight and (
                            diagonal or not inside):
                        return (
                            "composite bbox disagrees with parts")
            else:
                accumulated = 0
                for comp, flags, arg1, arg2, _m in parts:
                    comp_points = totals(comp, set())[0]
                    if not flags & 0x0002 and (
                            arg1 >= accumulated
                            or arg2 >= comp_points):
                        return (
                            "composite point match outside glyph")
                    accumulated += comp_points
    else:
        # A CFF table was only length-bounded: four bytes
        # under an OTTO header, with the Geist name/weight
        # beside it, counted as an outlined face while no
        # glyph had a charstring. Parse the INDEXes, the
        # Top DICT's CharStrings/charset offsets, and every
        # charstring's tokens; at least one glyph must draw.
        cff2 = b"CFF2" in tables
        cff = table(b"CFF2" if cff2 else b"CFF ")

        def cff_index(at, wide=False):
            count_size = 4 if wide else 2
            if at < 0 or at + count_size > len(cff):
                return None
            count = int.from_bytes(
                cff[at:at + count_size], "big")
            if count == 0:
                return (at + count_size, [])
            if at + count_size + 1 > len(cff):
                return None
            off_size = cff[at + count_size]
            if not 1 <= off_size <= 4:
                return None
            offsets_at = at + count_size + 1
            data_at = offsets_at + off_size * (count + 1)
            if data_at > len(cff):
                return None
            offsets = [int.from_bytes(
                cff[offsets_at + off_size * i:
                    offsets_at + off_size * (i + 1)], "big")
                for i in range(count + 1)]
            if offsets[0] != 1 or any(
                    a > b for a, b in zip(offsets,
                                          offsets[1:])) \
                    or data_at + offsets[-1] - 1 > len(cff):
                return None
            items = [cff[data_at + offsets[i] - 1:
                         data_at + offsets[i + 1] - 1]
                     for i in range(count)]
            return (data_at + offsets[-1] - 1, items)

        def cff_dict(raw):
            operands = []
            operators = {}
            i = 0
            while i < len(raw):
                byte = raw[i]
                if byte == 12:
                    if i + 1 >= len(raw):
                        return None
                    if (12, raw[i + 1]) in operators:
                        return None
                    operators[(12, raw[i + 1])] = operands
                    operands = []
                    i += 2
                elif byte <= 21:
                    if byte in operators:
                        return None
                    operators[byte] = operands
                    operands = []
                    i += 1
                elif byte == 28:
                    if i + 2 >= len(raw):
                        return None
                    operands.append(struct.unpack_from(
                        ">h", raw, i + 1)[0])
                    i += 3
                elif byte == 29:
                    if i + 4 >= len(raw):
                        return None
                    operands.append(struct.unpack_from(
                        ">i", raw, i + 1)[0])
                    i += 5
                elif byte == 30:
                    i += 1
                    digits = ""
                    while i < len(raw):
                        nibbles = (raw[i] >> 4, raw[i] & 15)
                        i += 1
                        for nibble in nibbles:
                            if nibble == 15:
                                break
                            if nibble == 13:
                                return None
                            digits += {10: ".", 11: "E",
                                       12: "E-", 14: "-"}.get(
                                           nibble, str(nibble))
                        else:
                            continue
                        break
                    else:
                        return None
                    try:
                        operands.append(float(
                            digits.replace(" ", "")))
                    except ValueError:
                        return None
                elif 32 <= byte <= 246:
                    operands.append(byte - 139)
                    i += 1
                elif 247 <= byte <= 254:
                    if i + 1 >= len(raw):
                        return None
                    base = 108 if byte <= 250 else -108
                    step = 256 * (byte - (247 if byte <= 250
                                          else 251))
                    operands.append(
                        base + step + raw[i + 1]
                        if byte <= 250 else
                        base - step - raw[i + 1])
                    i += 2
                else:
                    return None
                if len(operands) > 48:
                    return None
            return operators if not operands else None

        def charstring_draws(raw):
            # Token walk: operands, stem counts for hint
            # masks, known operators only, endchar last
            # (CFF1). Returns True/False for draws, None
            # for a charstring no reader parses.
            operands = 0
            stems = 0
            draws = False
            i = 0
            while i < len(raw):
                byte = raw[i]
                if byte == 28:
                    if i + 2 >= len(raw):
                        return None
                    operands += 1
                    i += 3
                elif byte == 255:
                    if i + 4 >= len(raw):
                        return None
                    operands += 1
                    i += 5
                elif 32 <= byte <= 254:
                    operands += 1
                    i += 2 if byte >= 247 else 1
                    if i > len(raw):
                        return None
                elif byte == 12:
                    if i + 1 >= len(raw) or raw[i + 1] not in (
                            6, 7, 35, 36, 37, 38):
                        return None
                    if raw[i + 1] == 6:
                        return draws or True \
                            if i + 2 == len(raw) else None
                    draws = True
                    operands = 0
                    i += 2
                elif byte in (19, 20):
                    # Stem operands may precede the mask
                    # without an hstem/vstem operator.
                    stems += operands // 2
                    mask = (stems + 7) // 8
                    if i + 1 + mask > len(raw):
                        return None
                    operands = 0
                    i += 1 + mask
                elif byte == 14:
                    if i + 1 != len(raw):
                        return None
                    # Four operands are the deprecated seac
                    # form: a composite, not an empty glyph.
                    return draws or operands >= 4
                elif byte in (1, 3, 18, 23):
                    stems += operands // 2
                    operands = 0
                    i += 1
                elif byte in (4, 5, 6, 7, 8, 21, 22, 24, 25,
                              26, 27, 30, 31):
                    draws = True
                    operands = 0
                    i += 1
                elif byte in (10, 29):
                    if operands < 1:
                        return None
                    # The subroutine may carry the outline;
                    # subr bodies are not walked here.
                    draws = True
                    operands = 0
                    i += 1
                elif cff2 and byte in (15, 16):
                    # vsindex/blend: variation operators,
                    # not outlines.
                    operands = 0
                    i += 1
                else:
                    return None
                if operands > (513 if cff2 else 48):
                    return None
            return draws if cff2 else None

        if len(cff) < 4 or cff[0] != (2 if cff2 else 1) \
                or cff[2] < (5 if cff2 else 4) \
                or cff[2] > len(cff) \
                or (not cff2 and not 1 <= cff[3] <= 4):
            return "bad CFF header"
        if cff2:
            top_len = struct.unpack_from(">H", cff, 3)[0]
            if cff[2] + top_len > len(cff):
                return "CFF2 Top DICT outside table"
            top = cff_dict(cff[cff[2]:cff[2] + top_len])
        else:
            pos = cff[2]
            for _index in range(4):
                parsed = cff_index(pos)
                if parsed is None:
                    return "bad CFF INDEX"
                pos, items = parsed
                if _index in (0, 1) and len(items) != 1:
                    return "CFF Name/Top INDEX count is not 1"
                if _index == 1:
                    top = cff_dict(items[0])
        if top is None or 17 not in top \
                or len(top[17]) != 1 \
                or not isinstance(top[17][0], int):
            return "CFF Top DICT has no CharStrings offset"
        if 18 in top and (len(top[18]) != 2 or any(
                not isinstance(v, int) for v in top[18])
                or top[18][0] < 0 or top[18][1] < 0
                or top[18][0] + top[18][1] > len(cff)):
            return "CFF Private DICT outside table"
        charset_span = None
        if not cff2 and 15 in top:
            if len(top[15]) != 1 \
                    or not isinstance(top[15][0], int):
                return "bad CFF charset offset"
            charset_at = top[15][0]
            if charset_at > 2:
                if charset_at >= len(cff):
                    return "CFF charset outside table"
                charset_fmt = cff[charset_at]
                if charset_fmt == 0:
                    charset_end = charset_at + 1 \
                        + 2 * (num_glyphs - 1)
                    if charset_end > len(cff):
                        return "CFF charset truncated"
                    charset_span = (charset_at, charset_end)
                elif charset_fmt in (1, 2):
                    covered = 1
                    at = charset_at + 1
                    entry = 3 if charset_fmt == 1 else 4
                    while covered < num_glyphs:
                        if at + entry > len(cff):
                            return "CFF charset truncated"
                        left = cff[at + 2] if charset_fmt == 1 \
                            else struct.unpack_from(
                                ">H", cff, at + 2)[0]
                        covered += left + 1
                        at += entry
                    if covered != num_glyphs:
                        return "CFF charset glyph count"
                    charset_span = (charset_at, at)
                else:
                    return "bad CFF charset format"
        parsed = cff_index(top[17][0], wide=cff2)
        if parsed is None or len(parsed[1]) != num_glyphs:
            return "CFF CharStrings count disagrees"
        # A charset short of num_glyphs entries reads its
        # tail out of the CharStrings INDEX beside it; the
        # two spans may not claim the same bytes.
        if charset_span is not None and \
                charset_span[0] < parsed[0] and \
                top[17][0] < charset_span[1]:
            return "CFF charset overlaps CharStrings"
        outlined_ids = set()
        for gid, raw in enumerate(parsed[1]):
            if not raw:
                return "empty CFF charstring"
            verdict = charstring_draws(raw)
            if verdict is None:
                return "unparseable CFF charstring"
            if verdict:
                outlined_ids.add(gid)
        if not any(g >= 1 for g in outlined_ids):
            return "no CFF glyph draws"
    cmap = table(b"cmap")
    if len(cmap) < 4 or u16(cmap, 0) != 0:
        return "bad cmap table"
    num_subtables = u16(cmap, 2)
    if num_subtables == 0 or 4 + 8 * num_subtables > len(cmap):
        return "cmap encoding records outside table"
    mapped = False
    mapped_outlined = False
    prev_encoding = None
    sub_spans = []
    for i in range(num_subtables):
        platform, encoding, sub_off = struct.unpack_from(
            ">HHI", cmap, 4 + 8 * i)
        if prev_encoding is not None \
                and (platform, encoding) <= prev_encoding:
            # Encoding records are sorted with no duplicates;
            # a second record for one platform/encoding is a
            # second mapping a reader may pick instead.
            return "cmap encoding records unsorted"
        prev_encoding = (platform, encoding)
        if sub_off < 4 + 8 * num_subtables \
                or sub_off + 2 > len(cmap):
            return "cmap subtable outside table"
        fmt = u16(cmap, sub_off)
        if fmt not in (0, 2, 4, 6, 8, 10, 12, 13, 14):
            return "unknown cmap subtable format"
        if fmt == 14:
            if sub_off + 6 > len(cmap):
                return "cmap subtable truncated"
            sub_len = u32(cmap, sub_off + 2)
        elif fmt in (8, 10, 12, 13):
            if sub_off + 8 > len(cmap):
                return "cmap subtable truncated"
            sub_len = u32(cmap, sub_off + 4)
        else:
            if sub_off + 4 > len(cmap):
                return "cmap subtable truncated"
            sub_len = u16(cmap, sub_off + 2)
        if sub_len < 4 or sub_off + sub_len > len(cmap):
            return "cmap subtable length outside table"
        sub = cmap[sub_off:sub_off + sub_len]
        sub_spans.append((sub_off, sub_off + sub_len))
        # Formats the mapping walk does not read were only
        # length-bounded: a format 6/12 with a nonzero
        # reserved/language field or trailing bytes, a
        # format 0 of the wrong size, or a format 14 whose
        # variation selectors and UVS tables point nowhere
        # counted as encoding evidence beside the real map.
        if fmt == 0 and (sub_len != 262 or u16(sub, 4) != 0):
            return "bad cmap format 0"
        if fmt == 2 and (sub_len < 518 or u16(sub, 4) != 0):
            return "bad cmap format 2"
        if fmt == 6 and (sub_len < 10 or u16(sub, 4) != 0
                         or sub_len != 10 + 2 * u16(sub, 8)
                         or u16(sub, 6) + u16(sub, 8) > 65536):
            return "bad cmap format 6"
        if fmt in (8, 10, 12, 13) and (
                sub_len < 12 or u16(sub, 2) != 0
                or u32(sub, 8) != 0):
            return "bad cmap reserved/language field"
        if fmt == 8 and (sub_len < 8204
                         or sub_len != 8204 + 12 * u32(sub, 8200)):
            return "bad cmap format 8"
        if fmt == 10 and (sub_len < 20
                          or sub_len != 20 + 2 * u32(sub, 16)
                          or u32(sub, 12) + u32(sub, 16)
                          > 0x110000):
            return "bad cmap format 10"
        if fmt in (12, 13) and (sub_len < 16
                                or sub_len
                                != 16 + 12 * u32(sub, 12)):
            return "bad cmap format 12/13 length"
        if fmt == 14:
            if sub_len < 10 + 11 * u32(sub, 6):
                return "bad cmap format 14 length"
            records_end = 10 + 11 * u32(sub, 6)
            prev_selector = -1
            for rec in range(u32(sub, 6)):
                at = 10 + 11 * rec
                selector = int.from_bytes(sub[at:at + 3], "big")
                if not (0xFE00 <= selector <= 0xFE0F
                        or 0xE0100 <= selector <= 0xE01EF) \
                        or selector <= prev_selector:
                    return "bad cmap variation selector"
                prev_selector = selector
                for kind, off_at in ((0, at + 3), (1, at + 7)):
                    uvs_off = u32(sub, off_at)
                    if uvs_off == 0:
                        continue
                    if uvs_off < records_end \
                            or uvs_off + 4 > sub_len:
                        return "cmap UVS table outside"
                    count = u32(sub, uvs_off)
                    entry = 4 if kind == 0 else 5
                    if uvs_off + 4 + entry * count > sub_len:
                        return "cmap UVS table outside"
                    prev_code = -1
                    for k in range(count):
                        at2 = uvs_off + 4 + entry * k
                        code = int.from_bytes(
                            sub[at2:at2 + 3], "big")
                        if code <= prev_code or code > 0x10FFFF:
                            return "bad cmap UVS code"
                        if kind == 0:
                            prev_code = code + sub[at2 + 3]
                            if prev_code > 0x10FFFF:
                                return "bad cmap UVS code"
                        else:
                            prev_code = code
                            glyph = u16(sub, at2 + 3)
                            if glyph == 0 or glyph >= num_glyphs:
                                return (
                                    "cmap UVS glyph outside count")
        unicode_sub = platform == 0 or (
            platform == 3 and encoding in (1, 10))
        if not unicode_sub:
            continue
        glyphs = []
        if fmt == 4:
            if sub_len < 16 or u16(sub, 6) % 2:
                return "bad cmap format 4"
            seg_count = u16(sub, 6) // 2
            if seg_count == 0 or seg_count > 4096 \
                    or sub_len < 16 + 8 * seg_count:
                return "bad cmap format 4 segments"
            ends = struct.unpack_from(
                ">%dH" % seg_count, sub, 14)
            starts = struct.unpack_from(
                ">%dH" % seg_count, sub, 16 + 2 * seg_count)
            deltas = struct.unpack_from(
                ">%dh" % seg_count, sub, 16 + 4 * seg_count)
            range_off_at = 16 + 6 * seg_count
            range_offs = struct.unpack_from(
                ">%dH" % seg_count, sub, range_off_at)
            seg_selector = seg_count.bit_length() - 1
            if u16(sub, 4) != 0 \
                    or u16(sub, 8) != 2 * (1 << seg_selector) \
                    or u16(sub, 10) != seg_selector \
                    or u16(sub, 12) != 2 * seg_count \
                    - u16(sub, 8) \
                    or u16(sub, 14 + 2 * seg_count) != 0:
                return 'bad cmap format 4 header'
            if ends[-1] != 0xFFFF or any(
                    s > e for s, e in zip(starts, ends)) \
                    or any(ends[k] >= starts[k + 1]
                           for k in range(seg_count - 1)):
                return "bad cmap format 4 segment bounds"
            total_codes = 0
            referenced_end = 16 + 8 * seg_count
            for seg in range(seg_count - 1):
                total_codes += ends[seg] - starts[seg] + 1
                if total_codes > 1048576:
                    return "bad cmap format 4 segments"
                if range_offs[seg]:
                    referenced_end = max(
                        referenced_end,
                        range_off_at + 2 * seg + range_offs[seg]
                        + 2 * (ends[seg] - starts[seg] + 1))
                    for code in range(starts[seg],
                                      ends[seg] + 1):
                        at = range_off_at + 2 * seg \
                            + range_offs[seg] \
                            + 2 * (code - starts[seg])
                        if at + 2 > sub_len:
                            return "cmap glyph array outside"
                        glyph = u16(sub, at)
                        if glyph:
                            glyphs.append(
                                (glyph + deltas[seg]) % 65536)
                            if outlined_ids is not None and \
                                    (glyph + deltas[seg]) \
                                    % 65536 in outlined_ids:
                                mapped_outlined = True
                else:
                    # The segment maps an interval of glyph
                    # ids (wrapping at 65536): glyph 0 alone
                    # is .notdef, not a mapping, and any id
                    # past the glyph count is out of range.
                    lo = (starts[seg] + deltas[seg]) % 65536
                    span = ends[seg] - starts[seg]
                    if lo + span >= 65536:
                        intervals = [(lo, 65535),
                                     (0, lo + span - 65536)]
                    else:
                        intervals = [(lo, lo + span)]
                    for a, b in intervals:
                        if outlined_ids is not None and any(
                                a <= g <= b
                                for g in outlined_ids):
                            mapped_outlined = True
                        if b >= num_glyphs:
                            glyphs.append(b)
                        elif b >= 1:
                            glyphs.append(max(a, 1))
            if sub_len != referenced_end:
                # Glyph-array bytes no segment references are
                # a second, unread mapping in the same table.
                return "cmap format 4 trailing glyph array"
        elif fmt == 6:
            if sub_len < 10:
                return "bad cmap format 6"
            count = u16(sub, 8)
            if sub_len < 10 + 2 * count:
                return "cmap format 6 entries outside"
            glyphs = [g for g in struct.unpack_from(
                ">%dH" % count, sub, 10) if g]
            if outlined_ids is not None and \
                    outlined_ids & set(glyphs):
                mapped_outlined = True
        elif fmt in (12, 13):
            if sub_len < 16:
                return "bad cmap format 12/13"
            groups = u32(sub, 12)
            if sub_len < 16 + 12 * groups:
                return "cmap groups outside subtable"
            prev_end = -1
            for g in range(groups):
                first, last, glyph = struct.unpack_from(
                    ">III", sub, 16 + 12 * g)
                if first > last or last > 0x10FFFF \
                        or first <= prev_end:
                    return "bad cmap group bounds"
                prev_end = last
                if glyph:
                    glyphs.append(glyph)
                    if fmt == 12:
                        glyphs.append(glyph + last - first)
                    if outlined_ids is not None and any(
                            glyph <= g <= glyph
                            + (last - first if fmt == 12 else 0)
                            for g in outlined_ids):
                        mapped_outlined = True
        if any(g >= num_glyphs for g in glyphs):
            return "cmap maps past glyph count"
        if glyphs:
            mapped = True

    # Subtable bytes no record owns, and subtables that
    # partially overlap (one mapping's tail read as another
    # mapping's header), counted as encoding evidence;
    # identical shared subtables (the real Geist 0,3 / 3,1
    # pair) stay legitimate.
    for i, (start, end) in enumerate(sub_spans):
        for other_start, other_end in sub_spans[i + 1:]:
            if start < other_end and other_start < end \
                    and (start, end) != (other_start,
                                          other_end):
                return "cmap subtables partially overlap"
    cmap_pos = 0
    for start, end in sorted(
            [(0, 4 + 8 * num_subtables)] + sub_spans):
        if any(cmap[cmap_pos:start]):
            return "unreferenced cmap bytes"
        cmap_pos = max(cmap_pos, end)
    if any(cmap[cmap_pos:]):
        return "unreferenced cmap bytes"
    if mapped and outlined_ids is not None \
            and not mapped_outlined:
        return 'cmap maps only to empty glyphs'
    if not mapped:
        return "no Unicode cmap maps to a glyph"
    if base == 0 and _font_checksum(data) != 0xB1B0AFBA:
        return "whole-font checksum mismatch"
    return None


def check_font(data: bytes, label: str, path: Path) -> None:
    problem = None
    if data[:4] == b"ttcf":
        if len(data) < 12:
            problem = "truncated TTC header"
        else:
            version, num_fonts = struct.unpack_from(">II", data, 4)
            header_end = 12 + 4 * num_fonts \
                + (12 if version == 0x00020000 else 0)
            if version not in (0x00010000, 0x00020000) \
                    or not 1 <= num_fonts <= 64:
                problem = "bad TTC header"
            elif header_end > len(data):
                problem = "TTC offset table outside file"
            else:
                # Distinct, aligned face offsets past the
                # header, and a version-2 DSIG claim naming
                # a signature inside the file or absent.
                face_offsets = [struct.unpack_from(
                    ">I", data, 12 + 4 * i)[0]
                    for i in range(num_fonts)]
                if len(set(face_offsets)) != num_fonts or any(
                        off < header_end or off % 4
                        or off + 12 > len(data)
                        for off in face_offsets):
                    problem = "bad TTC face offsets"
                if not problem and version == 0x00020000:
                    dsig_tag, dsig_len, dsig_off = \
                        struct.unpack_from(
                            ">III", data, 12 + 4 * num_fonts)
                    if dsig_tag == 0x44534947:
                        if dsig_len < 8 or dsig_off + dsig_len \
                                > len(data):
                            problem = "bad TTC DSIG claim"
                    elif dsig_tag or dsig_len or dsig_off:
                        problem = "bad TTC DSIG claim"
                for i, offset in enumerate(face_offsets):
                    if problem:
                        break
                    problem = _check_sfnt(data, offset)
                    if problem:
                        problem = f"TTC face {i}: {problem}"
                        break
    else:
        problem = _check_sfnt(data, 0)
    if problem:
        raise BundleError(
            f"{label} is not a structurally valid font "
            f"({problem}): {path}")


def font_identity_problem(data: bytes, filename: str) -> str | None:
    """None when the face is the shipped face its filename
    claims, else why not. Mirrored in verify-mvp-artifact.sh
    and release/dry-run.sh font_structure_ok."""
    want_ps, want_weight = FACE_IDENTITY[filename]
    if data[:4] == b"ttcf":
        # A collection under a single-face name: which face
        # DirectWrite picks from it is not the claimed one
        # by construction.
        return "TTC collection under a single-face name"
    if len(data) < 12:
        return "truncated offset table"
    num_tables = struct.unpack_from(">H", data, 4)[0]
    if not 1 <= num_tables <= 256 or 12 + 16 * num_tables > len(data):
        return "bad table directory"
    tables: dict[bytes, tuple[int, int]] = {}
    for i in range(num_tables):
        tag, _sum, offset, length = struct.unpack_from(
            ">4sIII", data, 12 + 16 * i)
        tables[tag] = (offset, length)
    if b"name" not in tables or b"OS/2" not in tables:
        return "missing name/OS/2 table"
    os2_off, os2_len = tables[b"OS/2"]
    if os2_len < 6 or os2_off + os2_len > len(data):
        return "OS/2 table outside file"
    weight = struct.unpack_from(">H", data, os2_off + 4)[0]
    if weight != want_weight:
        return f"OS/2 weight {weight}, want {want_weight}"
    # The style bits are the other identity DirectWrite
    # selects by: a regular face with its PostScript name and
    # weight class edited to Bold still carries regular
    # fsSelection/macStyle, and the loader's bold synthesis
    # decision reads those, not the filename.
    if os2_len < 64:
        return "OS/2 table too short for fsSelection"
    fs_selection = struct.unpack_from(">H", data, os2_off + 62)[0]
    head = tables.get(b"head")
    if head is None or head[1] < 46 \
            or head[0] + head[1] > len(data):
        return "missing head table for macStyle"
    mac_style = struct.unpack_from(">H", data, head[0] + 44)[0]
    if want_weight >= 700:
        if not fs_selection & 0x20 or fs_selection & 0x40 \
                or not mac_style & 1:
            return "bold weight without bold style bits"
    elif fs_selection & 0x20 or mac_style & 1:
        return "non-bold weight with bold style bits"
    name_off, name_len = tables[b"name"]
    if name_len < 6 or name_off + name_len > len(data):
        return "name table outside file"
    _fmt, count, storage = struct.unpack_from(">HHH", data, name_off)
    if 6 + 12 * count > name_len or storage > name_len:
        return "name table records outside table"
    ps_names: list[str] = []
    unicode_ps = 0
    for i in range(count):
        platform, _enc, _lang, name_id, length, offset = \
            struct.unpack_from(">HHHHHH", data, name_off + 6 + 12 * i)
        if name_id != 6:
            continue
        start = name_off + storage + offset
        if offset > name_len or length > name_len - storage - offset:
            return "PostScript name string outside name table"
        raw = data[start:start + length]
        if platform in (0, 3):
            unicode_ps += 1
            try:
                ps_names.append(raw.decode("utf-16-be"))
            except UnicodeDecodeError:
                return "PostScript name is not UTF-16BE"
        elif platform == 1:
            ps_names.append(raw.decode("latin-1"))
        else:
            return f"PostScript name on unknown platform {platform}"
    if not unicode_ps:
        return "no Unicode PostScript name record"
    # Every record must agree: one correct record beside a
    # conflicting one is two identities, and which one a
    # loader reads is its choice, not the bundle's.
    if any(ps != want_ps for ps in ps_names):
        return f"PostScript name {ps_names}, want {want_ps!r}"
    return None


def check_entry_name(name: str) -> None:
    # A filename that is not valid UTF-8 arrives with surrogate
    # escapes; bundle() encodes names strictly, so it used to
    # crash with a traceback (exit 1) instead of the documented
    # exit 2 with no output.
    try:
        encoded = name.encode("utf-8")
    except UnicodeEncodeError:
        raise BundleError(
            f"entry name is not valid UTF-8: {name!r}") from None
    if len(encoded) > 0xFFFF:
        raise BundleError(f"entry name too long: {name!r}")
    # The host extracts entries under LocalAppData on Windows:
    # control chars, backslashes, the Windows-invalid set
    # <>:"|?* (a colon is an alternate-data-stream separator,
    # so fonts/a:b.ttf extracts as a stream of fonts/a, not a
    # face), trailing dots/spaces and reserved device stems do
    # not survive that round-trip under the bundled name.
    # Non-ASCII, a space, or a leading dot in the leaf bundled
    # exit 0 into a koko.exe verify-mvp-artifact.sh then rejects
    # as unsafe-entry-name: the bundler must not produce a
    # bundle its own gate calls forged.
    if any(ord(c) < 0x20 or ord(c) > 0x7E for c in name) \
            or any(c in '\\<>:"|?* ' for c in name):
        raise BundleError(f"entry name has unsafe characters: {name!r}")
    leaf = name.rsplit("/", 1)[-1]
    if leaf in ("", ".", "..") or leaf.startswith(".") \
            or leaf.endswith((".", " ")):
        raise BundleError(f"entry name is not a plain file name: {name!r}")
    # "con .ttf": Windows strips the trailing space in the stem
    # and still resolves the reserved device name.
    if leaf.split(".", 1)[0].strip(" .").lower() in RESERVED_STEMS:
        raise BundleError(f"entry name is a reserved Windows name: {name!r}")


def collect_fonts(fonts_dir: Path) -> list[tuple[str, bytes]]:
    if not fonts_dir.is_dir():
        raise BundleError(f"fonts dir is not a directory: {fonts_dir}")
    entries: list[tuple[str, bytes]] = []
    seen: set[str] = set()
    faces: set[str] = set()
    have_licence = False
    for child in sorted(fonts_dir.iterdir(), key=lambda p: p.name):
        # A subdirectory (or fifo/broken symlink) used to be
        # skipped silently: a nested font simply never shipped.
        if not child.is_file():
            raise BundleError(
                f"fonts dir entry is not a regular file: {child} "
                "(nested fonts are not bundled; flatten the dir)")
        name = f"fonts/{child.name}"
        check_entry_name(name)
        # Windows extraction is case-insensitive: Geist.ttf and
        # geist.ttf would collide and one face would win silently.
        if name.lower() in seen:
            raise BundleError(f"duplicate font entry (case-insensitive): {name}")
        seen.add(name.lower())
        data = read_input(child, f"font entry {child.name}")
        if child.suffix.lower() in FONT_SUFFIXES:
            # Mixed-case suffix (Geist.TtF): verify-mvp-artifact
            # only admits fonts/*.ttf and fonts/*.TTF spellings,
            # so this bundled exit 0 into a koko.exe its own
            # gate then rejected as unexpected-entry.
            if child.suffix not in FONT_SUFFIXES and \
                    child.suffix != child.suffix.upper():
                raise BundleError(
                    f"font entry {child.name} has a mixed-case "
                    "suffix; rename it .ttf/.TTF-style")
            if not data.startswith(FONT_MAGICS):
                raise BundleError(
                    f"font entry {child.name} has no TTF/OTF/TTC magic")
            if len(data) < MIN_FONT:
                raise BundleError(
                    f"font entry {child.name} is {len(data)} bytes, "
                    f"under the {MIN_FONT}-byte face floor")
            check_font(data, f"font entry {child.name}", child)
            if child.name in FACE_IDENTITY:
                problem = font_identity_problem(data, child.name)
                if problem:
                    raise BundleError(
                        f"font entry {child.name} is not the "
                        f"shipped face its name claims ({problem}): "
                        f"{child} (that weight would silently "
                        "render as another face)")
            faces.add(child.name)
        elif child.suffix.lower() not in COMPANION_SUFFIXES \
                and not (child.suffix == ""
                         and child.stem.lower() in COMPANION_STEMS):
            # The stem alone must not qualify a file: license.exe
            # / readme.dll matched the companion stems and bundled
            # an executable into fonts/, extracted beside the real
            # module. A companion is a .txt/.md, or a bare
            # licence/readme name with no suffix at all.
            raise BundleError(
                f"fonts dir entry is not a font face or licence/"
                f"readme companion: {child}")
        if child.name == FONT_LICENCE and data.strip():
            have_licence = True
        entries.append((name, data))
    # The shipped set, not any one face: a staging copy that
    # dropped Geist-Bold (or the licence) bundled exit 0 and
    # the missing weight silently fell back on the tester.
    missing = [face for face in REQUIRED_FACES if face not in faces]
    if missing:
        raise BundleError(
            f"fonts dir is missing shipped faces {missing}: "
            f"{fonts_dir} (the plan would silently fall back "
            "to Segoe UI for those weights)")
    if not have_licence:
        raise BundleError(
            f"fonts dir holds no non-blank {FONT_LICENCE}: "
            f"{fonts_dir} (the faces ship under the OFL; the "
            "licence travels with them)")
    return entries


def main(argv: list[str]) -> int:
    if len(argv) != 6:
        print(__doc__, file=sys.stderr)
        return 2
    exe_path, plan_path, dll_path, fonts_dir, out_path = map(Path, argv[1:])
    try:
        # Output aliasing an input destroys that input after it is
        # read (out == dll leaves a bundle wearing the dll's name,
        # which the artifact verifier's MZ/PE check then passes),
        # and an output inside the fonts dir pollutes the next
        # bundle's font set. Inputs aliasing each other bundle
        # one file under two names.
        resolved = [p.resolve() for p in (exe_path, plan_path, dll_path)]
        if len(set(resolved)) != len(resolved):
            raise BundleError("exe, plan and dll paths must be distinct files")
        # Hardlinks alias under different resolved paths: one
        # file bundled as both plan and dll (or host) is the
        # same silent alias the path check refuses.
        for a in (exe_path, plan_path, dll_path):
            for b in (exe_path, plan_path, dll_path):
                if a is not b and a.exists() and b.exists() \
                        and os.path.samefile(a, b):
                    raise BundleError(
                        "exe, plan and dll paths must be distinct files")
        if out_path.resolve() in resolved:
            raise BundleError(f"output path aliases an input: {out_path}")
        if out_path.resolve().parent == fonts_dir.resolve():
            raise BundleError(
                f"output path is inside the fonts dir: {out_path}")
        if not out_path.resolve().parent.is_dir():
            raise BundleError(
                f"output directory does not exist: {out_path.parent}")

        exe = read_input(exe_path, "host exe")
        exe_machine = check_pe(exe, "host exe", exe_path)
        if len(exe) < MIN_EXE:
            raise BundleError(
                f"host exe is {len(exe)} bytes, under the "
                f"{MIN_EXE}-byte floor: {exe_path}")
        if len(exe) >= FOOTER_LEN and \
                exe[-FOOTER_LEN:-FOOTER_LEN + len(MAGIC)] == MAGIC:
            raise BundleError(
                f"host exe is already a bundle: {exe_path} "
                "(bundling it again buries a stale payload)")
        plan = read_input(plan_path, "app.plan")
        if len(plan) < MIN_PLAN:
            raise BundleError(
                f"app.plan is {len(plan)} bytes, under the "
                f"{MIN_PLAN}-byte floor: {plan_path} (a stub "
                "plan is not Koko's UI)")
        dll = read_input(dll_path, "koko_logic.dll")
        dll_machine = check_pe(dll, "koko_logic.dll", dll_path,
                               want_dll=True)
        if len(dll) < MIN_LIB:
            raise BundleError(
                f"koko_logic.dll is {len(dll)} bytes, under the "
                f"{MIN_LIB}-byte floor: {dll_path}")
        if dll_machine != exe_machine:
            raise BundleError(
                f"koko_logic.dll machine 0x{dll_machine:04x} does not "
                f"match host exe machine 0x{exe_machine:04x}: {dll_path} "
                "(the module would not load in the host process)")
        check_logic_exports(dll, "koko_logic.dll", dll_path)

        entries = [("app.plan", plan), ("koko_logic.dll", dll)]
        entries += collect_fonts(fonts_dir)
        for name, _ in entries:
            check_entry_name(name)

        out = bundle(exe, entries)
        check_round_trip(out, entries)

        # Write via a temp file in the output dir + rename, so a
        # failed/interrupted write never leaves a truncated
        # koko.exe for the verifier to misjudge.
        fd, tmp_name = tempfile.mkstemp(
            dir=out_path.resolve().parent, prefix=".koko-bundle-")
        try:
            with os.fdopen(fd, "wb") as tmp:
                tmp.write(out)
            os.replace(tmp_name, out_path)
        except BaseException:
            try:
                os.unlink(tmp_name)
            except OSError:
                pass
            raise
    except BundleError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    except OSError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2
    print(f"{out_path}: {len(out)} bytes, {len(entries)} bundled entries")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
