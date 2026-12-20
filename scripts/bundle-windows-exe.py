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
that gate now parses the bundle footer too). Exit 2 on any
invalid input, with no output file written or replaced.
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
# Non-face companions the staged fonts dir carries (OFL.txt).
# Anything else -- an .exe/.dll dropped into fonts/ -- would be
# extracted under LocalAppData beside the real module.
COMPANION_SUFFIXES = (".txt", ".md")
COMPANION_STEMS = {"license", "licence", "notice", "readme", "ofl", "copying"}
RESERVED_STEMS = (
    {"con", "prn", "aux", "nul", "conin$", "conout$"}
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
    font_count = 0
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
            font_count += 1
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
        entries.append((name, data))
    if font_count == 0:
        raise BundleError(
            f"fonts dir holds no .ttf/.otf/.ttc face: {fonts_dir} "
            "(the plan would silently fall back to Segoe UI)")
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
        if len(exe) >= FOOTER_LEN and \
                exe[-FOOTER_LEN:-FOOTER_LEN + len(MAGIC)] == MAGIC:
            raise BundleError(
                f"host exe is already a bundle: {exe_path} "
                "(bundling it again buries a stale payload)")
        plan = read_input(plan_path, "app.plan")
        dll = read_input(dll_path, "koko_logic.dll")
        dll_machine = check_pe(dll, "koko_logic.dll", dll_path,
                               want_dll=True)
        if dll_machine != exe_machine:
            raise BundleError(
                f"koko_logic.dll machine 0x{dll_machine:04x} does not "
                f"match host exe machine 0x{exe_machine:04x}: {dll_path} "
                "(the module would not load in the host process)")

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
