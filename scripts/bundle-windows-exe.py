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
    if off < 64 or off + 24 > len(data) or data[off:off + 4] != b"PE\0\0":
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
    have_raw = False
    entry_ok = want_dll and entry_rva == 0
    for i in range(sections):
        vsize, va, raw_size, raw_ptr = struct.unpack_from(
            "<IIII", data, table + i * 40 + 8)
        (sec_chars,) = struct.unpack_from(
            "<I", data, table + i * 40 + 36)
        if raw_size and table + sections * 40 <= raw_ptr \
                and raw_ptr + raw_size <= len(data):
            have_raw = True
            # Entry point in raw bytes of an executable
            # section (a dll may have entry 0; a host may not).
            if va <= entry_rva < va + max(vsize, raw_size) \
                    and entry_rva - va < raw_size \
                    and sec_chars & 0x20000000:
                entry_ok = True
    if not have_raw:
        fail("no section data in file")
    if not entry_ok:
        fail("entry point outside executable section")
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
    evidence a truncation or bit flip destroys.
    """
    if len(data) < base + 12:
        return "truncated offset table"
    sfnt, num_tables = struct.unpack_from(">IH", data, base)
    if sfnt not in (0x00010000, 0x74727565, 0x4F54544F):
        return "bad sfnt version"
    if not 1 <= num_tables <= 256:
        return "bad table count"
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
            if length < 54:
                return "short head table"
            if struct.unpack_from(">I", raw, 12)[0] != 0x5F0F3CF5:
                return "bad head magic"
            # checkSumAdjustment is zeroed for the table sum.
            raw = raw[:8] + b"\0\0\0\0" + raw[12:]
        if _font_checksum(raw) != checksum:
            return f"table {tag!r} checksum mismatch"
    _, maxp_off, maxp_len = tables[b"maxp"]
    if maxp_len < 6 or struct.unpack_from(
            ">H", data, maxp_off + 4)[0] == 0:
        return "maxp declares no glyphs"
    _, cmap_off, cmap_len = tables[b"cmap"]
    if cmap_len < 4 or struct.unpack_from(
            ">H", data, cmap_off + 2)[0] == 0:
        return "cmap declares no subtables"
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
            if version not in (0x00010000, 0x00020000) \
                    or not 1 <= num_fonts <= 64:
                problem = "bad TTC header"
            elif 12 + 4 * num_fonts > len(data):
                problem = "TTC offset table outside file"
            else:
                for i in range(num_fonts):
                    (offset,) = struct.unpack_from(
                        ">I", data, 12 + 4 * i)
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
