#!/usr/bin/env python3
"""Append plan + logic dll + fonts to exact-windows.exe -> koko.exe.

One double-clickable file: the host reads the appended bundle
(host/windows/src/bundle.rs in efrizalde/exact), extracts the
dll and fonts once to LocalAppData, and runs with no arguments
and no environment variables.

Usage:
  bundle-windows-exe.py <exact-windows.exe> <app.plan> <koko_logic.dll> <fonts-dir> <out.exe>
"""

import struct
import sys
from pathlib import Path

MAGIC = b"EXACTBNDL1\0\0\0\0\0\0"


def fnv1a(data: bytes) -> int:
    h = 0xCBF29CE484222325
    for byte in data:
        h = ((h ^ byte) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return h


def bundle(exe: bytes, entries: list[tuple[str, bytes]]) -> bytes:
    payload = b""
    for name, data in entries:
        payload += struct.pack("<H", len(name)) + name.encode()
        payload += struct.pack("<Q", len(data)) + data
    footer = MAGIC + struct.pack("<QIQ", len(payload), len(entries), fnv1a(payload))
    return exe + payload + footer


def main(argv: list[str]) -> int:
    if len(argv) != 6:
        print(__doc__, file=sys.stderr)
        return 2
    exe_path, plan_path, dll_path, fonts_dir, out_path = map(Path, argv[1:])
    entries = [
        ("app.plan", plan_path.read_bytes()),
        ("koko_logic.dll", dll_path.read_bytes()),
    ]
    for font in sorted(fonts_dir.iterdir()):
        if font.is_file():
            entries.append((f"fonts/{font.name}", font.read_bytes()))
    out = bundle(exe_path.read_bytes(), entries)
    out_path.write_bytes(out)
    print(f"{out_path}: {len(out)} bytes, {len(entries)} bundled entries")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
