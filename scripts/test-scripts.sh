#!/usr/bin/env bash
# Self-tests for the release/packaging shell scripts in scripts/.
#
# Usage: scripts/test-scripts.sh
#
# Exercises verify-mvp-artifact.sh (real/refusal/invalid outcomes,
# MANIFEST/SHA256SUMS, NOT-A-BUILD labelling), check-version.sh
# (tag match/mismatch), check-exact-warnings.sh (ceiling parsing),
# release/dry-run.sh (artifact dirs, --strict, changelog/tag
# states), collect-artifacts.sh, measure-idle.sh (incl. /proc
# fixtures), check-perf-medians.sh (calibrated ceilings) and
# check-perf-coverage.sh (code/doc/CI agreement)
# against temp fixtures. No network, seconds. check-version/dry-run read the
# real repo (version, changelog) -- that is their job; the
# changelog/tag states dry-run must distinguish (development,
# pre-tag finalized, undated heading, tagged) run on a fixture
# repo the script is copied into, so the real tree is untouched.
#
# CI runs this in .github/workflows/ci.yml (bash scripts/test-scripts.sh).
set -u
cd "$(dirname "$0")/.." || exit 1
ROOT=$PWD

TMP=$(mktemp -d "${TMPDIR:-/tmp}/koko-script-tests.XXXXXX") || exit 1
trap 'rm -rf "$TMP"' EXIT

pass=0
fail=0
OUT=""
STATUS=0

# run <cmd...>: capture combined output in $OUT, exit code in $STATUS
run() {
  OUT=$("$@" 2>&1)
  STATUS=$?
}

ok() { pass=$((pass + 1)); }
bad() {
  fail=$((fail + 1))
  echo "FAIL: $1" >&2
  [ -n "$OUT" ] && printf '%s\n' "$OUT" | sed 's/^/    /' >&2
  OUT=""
}

expect_status() { # <name> <wanted-status>
  if [ "$STATUS" -eq "$2" ]; then ok; else
    bad "$1: exit $STATUS, want $2"
  fi
}
expect_nonzero() { # <name>
  if [ "$STATUS" -ne 0 ]; then ok; else bad "$1: exit 0, want nonzero"; fi
}
expect_contains() { # <name> <needle> [haystack]
  case "${3:-$OUT}" in
    *"$2"*) ok ;;
    *) bad "$1: missing '$2'" ;;
  esac
}
expect_file() { # <name> <path>
  if [ -f "$2" ]; then ok; else bad "$1: no file $2"; fi
}
expect_no_file() { # <name> <path>
  if [ ! -e "$2" ]; then ok; else bad "$1: unexpected file $2"; fi
}

# stamp_logic_exports <path>: write a real PE export
# directory into a make_file/forge_bundle dll fixture (PE32+
# optional header at 88, one .text section VA 0x1000 raw at
# 512): the exact_logic_* names the host resolves, sorted,
# ordinals and function RVAs into the executable section.
# A dll fixture without it encoded the silent pass where any
# DLL-characteristic PE counted as the logic module.
stamp_logic_exports() {
  python3 - "$1" <<'PYEOF'
import struct, sys
path = sys.argv[1]
data = bytearray(open(path, "rb").read())
names = [b"exact_logic_abi", b"exact_logic_alloc",
         b"exact_logic_call", b"exact_logic_create",
         b"exact_logic_dealloc", b"exact_logic_destroy",
         b"exact_logic_output", b"exact_logic_output_len"]
base_off, base_rva = 512, 0x1000
funcs_off = base_off + 40
names_off = funcs_off + 4 * len(names)
ordinals_off = names_off + 4 * len(names)
strings_off = ordinals_off + 2 * len(names)
strings = b"koko_logic.dll\0"
name_rvas = []
for name in names:
    name_rvas.append(base_rva + strings_off - base_off
                     + len(strings))
    strings += name + b"\0"
def rva(off):
    return base_rva + off - base_off
struct.pack_into("<I", data, 196, 16)  # NumberOfRvaAndSizes
struct.pack_into("<II", data, 200, base_rva,
                 strings_off + len(strings) - base_off)
struct.pack_into("<IIHHIIIIIII", data, base_off,
                 0, 0, 0, 0, rva(strings_off), 1,
                 len(names), len(names), rva(funcs_off),
                 rva(names_off), rva(ordinals_off))
for i, name_rva in enumerate(name_rvas):
    struct.pack_into("<I", data, funcs_off + 4 * i,
                     base_rva + 0x400 + 16 * i)
    struct.pack_into("<I", data, names_off + 4 * i, name_rva)
    struct.pack_into("<H", data, ordinals_off + 2 * i, i)
data[strings_off:strings_off + len(strings)] = strings
open(path, "wb").write(bytes(data))
PYEOF
}
# make_file <path> <bytes> [magic-prefix]
make_file() {
  mkdir -p "$(dirname "$1")"
  head -c "$2" /dev/zero > "$1"
  if [ $# -ge 3 ]; then
    printf '%s' "$3" | dd of="$1" bs=1 conv=notrunc 2>/dev/null
    # MZ/PK fixtures carry the container structure the scripts
    # now require: a PE signature at e_lfanew=64 with a COFF
    # header (x86-64, one section), a PE32+ optional header and
    # a .text section whose raw data lies inside the file, and
    # a zip end-of-central-directory record as the last 22
    # bytes. (Real zips with a central directory: make_zip.)
    if [ "$3" = MZ ] && [ "$2" -ge 68 ]; then
      printf '\100\000\000\000' |
        dd of="$1" bs=1 seek=60 conv=notrunc 2>/dev/null
      printf 'PE\000\000' |
        dd of="$1" bs=1 seek=64 conv=notrunc 2>/dev/null
      if [ "$2" -ge 512 ]; then
        # COFF at 68: machine 0x8664, 1 section, opt size 240.
        # Characteristics 0x0022, plus IMAGE_FILE_DLL (0x2000)
        # for .dll paths, as a real cdylib carries.
        case "$1" in
          *.dll|*.DLL) pe_chars='\042\040' ;;
          *) pe_chars='\042\000' ;;
        esac
        printf "\144\206\001\000\000\000\000\000\000\000\000\000\000\000\000\000\360\000$pe_chars" |
          dd of="$1" bs=1 seek=68 conv=notrunc 2>/dev/null
        # Optional header magic PE32+ at 88, entry RVA 0x1000
        # at +16: an exe with no entry point (or one outside an
        # executable section) is a stub the loader refuses.
        printf '\013\002' |
          dd of="$1" bs=1 seek=88 conv=notrunc 2>/dev/null
        printf '\000\020\000\000' |
          dd of="$1" bs=1 seek=104 conv=notrunc 2>/dev/null
        # Subsystem at optional header +68 (file offset 156):
        # GUI (2) for an exe, console (3) for a dll, as the
        # real linker writes; native/EFI images are refused.
        case "$1" in
          *.dll|*.DLL) pe_subsys='\003\000' ;;
          *) pe_subsys='\002\000' ;;
        esac
        printf "$pe_subsys" |
          dd of="$1" bs=1 seek=156 conv=notrunc 2>/dev/null
        # Optional-header map the loader walks: image base
        # 0x140000000 at +24 (file 112), SectionAlignment
        # 0x1000 / FileAlignment 0x200 at 120/124,
        # SizeOfImage (section end rounded to 0x1000) /
        # SizeOfHeaders 512 at 144/148, stack/heap
        # reserve 1MiB commit 0x1000 at 160.., and
        # NumberOfRvaAndSizes 16 at 196 (directories at
        # 200 stay zero except the dll export stamp). A
        # zeroed map encoded the silent pass where the
        # gates never read it.
        printf '\000\000\000\100\001\000\000\000' |
          dd of="$1" bs=1 seek=112 conv=notrunc 2>/dev/null
        printf '\000\020\000\000\000\002\000\000' |
          dd of="$1" bs=1 seek=120 conv=notrunc 2>/dev/null
        pe_soi=$(( (4096 + ($2 - 512) + 4095) / 4096 * 4096 ))
        printf "$(printf '\\%03o\\%03o\\%03o\\%03o' \
          $((pe_soi % 256)) $(((pe_soi / 256) % 256)) \
          $(((pe_soi / 65536) % 256)) \
          $(((pe_soi / 16777216) % 256)))" |
          dd of="$1" bs=1 seek=144 conv=notrunc 2>/dev/null
        printf '\000\002\000\000' |
          dd of="$1" bs=1 seek=148 conv=notrunc 2>/dev/null
        printf '\000\000\020\000\000\000\000\000\000\020\000\000\000\000\000\000\000\000\020\000\000\000\000\000\000\020\000\000\000\000\000\000' |
          dd of="$1" bs=1 seek=160 conv=notrunc 2>/dev/null
        printf '\020\000\000\000' |
          dd of="$1" bs=1 seek=196 conv=notrunc 2>/dev/null
        # Section header at 328: .text, virtual size/address
        # at +8/+12, raw size/ptr at +16/+20, characteristics
        # CODE|EXECUTE|READ (0x60000020) at +36.
        raw_size=$(($2 - 512))
        printf '.text\000\000\000' |
          dd of="$1" bs=1 seek=328 conv=notrunc 2>/dev/null
        printf "$(printf '\\%03o\\%03o\\%03o\\%03o' \
          $((raw_size % 256)) $(((raw_size / 256) % 256)) \
          $(((raw_size / 65536) % 256)) \
          $(((raw_size / 16777216) % 256)))" |
          dd of="$1" bs=1 seek=336 conv=notrunc 2>/dev/null
        printf '\000\020\000\000' |
          dd of="$1" bs=1 seek=340 conv=notrunc 2>/dev/null
        printf '\040\000\000\140' |
          dd of="$1" bs=1 seek=364 conv=notrunc 2>/dev/null
        printf "$(printf '\\%03o\\%03o\\%03o\\%03o' \
          $((raw_size % 256)) $(((raw_size / 256) % 256)) \
          $(((raw_size / 65536) % 256)) \
          $(((raw_size / 16777216) % 256)))" |
          dd of="$1" bs=1 seek=344 conv=notrunc 2>/dev/null
        printf '\000\002\000\000' |
          dd of="$1" bs=1 seek=348 conv=notrunc 2>/dev/null
        case "$1" in
          *.dll|*.DLL)
            [ "$2" -ge 2048 ] && stamp_logic_exports "$1" ;;
        esac
      fi
    fi
    if [ "$3" = PK ] && [ "$2" -ge 22 ]; then
      printf 'PK\005\006' |
        dd of="$1" bs=1 seek=$(($2 - 22)) conv=notrunc 2>/dev/null
    fi
  fi
}
make_text() { # <path> <text>
  mkdir -p "$(dirname "$1")"
  printf '%s\n' "$2" > "$1"
}
# make_zip <path> <min-bytes> <entry>: a real zip (local headers
# + central directory) whose central directory lists <entry>,
# padded with a stored pad entry to at least <min-bytes>. A
# PK/EOCD fake with the entry name in stored data is not this.
make_zip() {
  mkdir -p "$(dirname "$1")"
  python3 - "$1" "$2" "$3" <<'PYEOF'
import sys, zipfile
path, min_bytes, entry = sys.argv[1], int(sys.argv[2]), sys.argv[3]
with zipfile.ZipFile(path, "w", zipfile.ZIP_STORED) as z:
    z.writestr(entry, b"x" * 1024)
    z.writestr("pad.bin", b"\0" * min_bytes)
PYEOF
}
# make_elf <path> <bytes>: a structurally real ELF64 shared
# object (header + program headers inside the file), not
# magic padded to the floor, carrying the exact_logic_*
# dynamic symbols a logic module exports: PT_DYNAMIC with
# dynsym/dynstr and both hash tables dlsym walks (a loadable
# .so without them encoded the silent pass where any other
# cdylib renamed libkoko_logic.so counted as the module).
make_elf() {
  mkdir -p "$(dirname "$1")"
  python3 - "$1" "$2" <<'PYEOF'
import struct, sys
path, size = sys.argv[1], int(sys.argv[2])
data = bytearray(size)
names = [b"exact_logic_abi", b"exact_logic_alloc",
         b"exact_logic_call", b"exact_logic_create",
         b"exact_logic_dealloc", b"exact_logic_destroy",
         b"exact_logic_output", b"exact_logic_output_len"]
def gnu_hash(name):
    h = 5381
    for c in name:
        h = (h * 33 + c) & 0xFFFFFFFF
    return h
def elf_hash(name):
    h = 0
    for c in name:
        h = (h << 4) + c
        g = h & 0xF0000000
        if g:
            h ^= g >> 24
        h &= ~g
    return h & 0xFFFFFFFF
# Dynsym order grouped by gnu-hash bucket, as ld emits: the
# chain walk increments through same-bucket symbols.
nbuckets = 4
order = sorted(names, key=lambda n: gnu_hash(n) % nbuckets)
strtab = b"\0"
name_off = {}
for name in order:
    name_off[name] = len(strtab)
    strtab += name + b"\0"
str_at, sym_at = 256, 512
gnu_at, hash_at, dyn_at = 768, 1024, 1280
data[0:16] = b"\x7fELF\x02\x01\x01" + b"\0" * 9
# e_type=DYN, e_machine=x86-64, e_version=1, e_entry=0,
# e_phoff=64, e_shoff=0, e_flags=0, e_ehsize=64,
# e_phentsize=56, e_phnum=2, rest 0.
struct.pack_into("<HHIQQQIHHHHHH", data, 16,
                 3, 62, 1, 0, 64, 0, 0, 64, 56, 2, 0, 0, 0)
# One PT_LOAD covering the file: a zeroed program header
# (PT_NULL) maps nothing, however real the ELF header looks.
struct.pack_into("<IIQQQQQQ", data, 64,
                 1, 5, 0, 0, 0, size, size, 0x1000)
# PT_DYNAMIC: type 2, flags R, offset/vaddr dyn_at.
struct.pack_into("<IIQQQQQQ", data, 120,
                 2, 4, dyn_at, dyn_at, dyn_at, 112, 112, 8)
data[str_at:str_at + len(strtab)] = strtab
# Dynsym: index 0 is the null symbol; the rest are defined
# GLOBAL FUNC symbols in the executable load.
for i, name in enumerate(order):
    struct.pack_into("<IBBHQQ", data, sym_at + 24 * (i + 1),
                     name_off[name], (1 << 4) | 2, 0, 1,
                     0x2000 + 16 * i, 16)
# .gnu.hash: nbuckets, symoffset=1, bloom_size=1,
# bloom_shift=6, one bloom word, buckets, chain.
bloom = 0
for name in names:
    h = gnu_hash(name)
    bloom |= 1 << (h % 64)
    bloom |= 1 << ((h >> 6) % 64)
buckets = [0] * nbuckets
for i, name in enumerate(order):
    bucket = gnu_hash(name) % nbuckets
    if buckets[bucket] == 0:
        buckets[bucket] = i + 1
struct.pack_into("<IIIIQ", data, gnu_at,
                 nbuckets, 1, 1, 6, bloom)
struct.pack_into("<%dI" % nbuckets, data, gnu_at + 24, *buckets)
for i, name in enumerate(order):
    last = i + 1 == len(order) or \
        gnu_hash(order[i + 1]) % nbuckets != \
        gnu_hash(name) % nbuckets
    struct.pack_into("<I", data, gnu_at + 24 + 4 * nbuckets + 4 * i,
                     (gnu_hash(name) & ~1) | (1 if last else 0))
# .hash: nbucket, nchain, buckets, chain (linked by bucket).
count = len(names) + 1
sysv_buckets = [0] * nbuckets
sysv_chain = [0] * count
for i, name in enumerate(order):
    bucket = elf_hash(name) % nbuckets
    sysv_chain[i + 1] = sysv_buckets[bucket]
    sysv_buckets[bucket] = i + 1
struct.pack_into("<II", data, hash_at, nbuckets, count)
struct.pack_into("<%dI" % nbuckets, data, hash_at + 8,
                 *sysv_buckets)
struct.pack_into("<%dI" % count, data, hash_at + 8 + 4 * nbuckets,
                 *sysv_chain)
# Dynamic entries: SYMTAB, STRTAB, STRSZ, SYMENT, HASH,
# GNU_HASH, NULL (vaddr == file offset under the PT_LOAD).
for i, (tag, val) in enumerate([
        (6, sym_at), (5, str_at), (10, len(strtab)), (11, 24),
        (4, hash_at), (0x6FFFFEF5, gnu_at), (0, 0)]):
    struct.pack_into("<qQ", data, dyn_at + 16 * i, tag, val)
open(path, "wb").write(bytes(data))
PYEOF
}
# make_macho <path> <bytes>: a structurally real Mach-O 64
# dylib (filetype=DYLIB, load commands inside), carrying the
# _exact_logic_* exports a logic module has: LC_SYMTAB +
# LC_DYSYMTAB external-defined range and the dyld export
# trie (a loadable dylib without them encoded the silent
# pass where any other cdylib renamed libkoko_logic.dylib
# counted as the module).
make_macho() {
  mkdir -p "$(dirname "$1")"
  python3 - "$1" "$2" <<'PYEOF'
import struct, sys
path, size = sys.argv[1], int(sys.argv[2])
data = bytearray(size)
names = [b"_exact_logic_abi", b"_exact_logic_alloc",
         b"_exact_logic_call", b"_exact_logic_create",
         b"_exact_logic_dealloc", b"_exact_logic_destroy",
         b"_exact_logic_output", b"_exact_logic_output_len"]
# Export trie over the names, terminal (flags=0, address).
def uleb(n):
    out = bytearray()
    while True:
        byte = n & 0x7F
        n >>= 7
        if n:
            out.append(byte | 0x80)
        else:
            out.append(byte)
            return bytes(out)
class Node:
    def __init__(self):
        self.terminal = None
        self.children = {}  # edge label -> Node
root = Node()
for i, name in enumerate(names):
    node = root
    for ch in name:
        node = node.children.setdefault(bytes([ch]), Node())
    node.terminal = 0x1000 + 16 * i
# Compress single-child chains into edge labels, as ld does.
def compress(node):
    children = {}
    for label, child in node.children.items():
        while child.terminal is None and len(child.children) == 1:
            (next_label, child), = child.children.items()
            label += next_label
        children[label] = compress(child)
    node.children = children
    return node
root = compress(root)
def node_bytes(node, offsets):
    if node.terminal is None:
        term = b""
    else:
        term = uleb(0) + uleb(node.terminal)
    out = uleb(len(term)) + term + bytes([len(node.children)])
    for label, child in sorted(node.children.items()):
        out += label + b"\0" + uleb(offsets[id(child)])
    return out
def layout(node, offsets, pos):
    offsets[id(node)] = pos
    pos += len(node_bytes(node, offsets))
    for _label, child in sorted(node.children.items()):
        pos = layout(child, offsets, pos)
    return pos
offsets = {}
def seed(node):
    offsets[id(node)] = 0
    for child in node.children.values():
        seed(child)
seed(root)
for _ in range(8):  # uleb widths settle as offsets settle
    total = layout(root, offsets, 0)
trie = bytearray(total)
def emit(node):
    raw = node_bytes(node, offsets)
    trie[offsets[id(node)]:offsets[id(node)] + len(raw)] = raw
    for child in node.children.values():
        emit(child)
emit(root)
str_at, sym_at, trie_at = 1024, 1280, 1536
strtab = b"\0"
name_off = {}
for name in names:
    name_off[name] = len(strtab)
    strtab += name + b"\0"
# magic (LE 64), cputype x86_64, subtype, filetype=DYLIB,
# ncmds=4, sizeofcmds=272, flags, reserved.
struct.pack_into("<IIIIIIII", data, 0,
                 0xFEEDFACF, 0x01000007, 3, 6, 4, 272, 0, 0)
# LC_SEGMENT_64 covering the file with one __text section:
# a zeroed load command (cmd=0, cmdsize=0) maps nothing,
# however real the header.
struct.pack_into("<II16sQQQQiiII", data, 32,
                 0x19, 152, b"__TEXT\0\0\0\0\0\0\0\0\0\0",
                 0, size, 0, size, 7, 5, 1, 0)
struct.pack_into("<16s16sQQIIIIIIII", data, 104,
                 b"__text\0\0\0\0\0\0\0\0\0\0",
                 b"__TEXT\0\0\0\0\0\0\0\0\0\0",
                 0x1000, 0x1000, 0x1000, 4, 0, 0,
                 0x80000400, 0, 0, 0)
# LC_SYMTAB, LC_DYSYMTAB (external defined = all 8),
# LC_DYLD_EXPORTS_TRIE.
struct.pack_into("<IIIIII", data, 184,
                 0x2, 24, sym_at, len(names), str_at, len(strtab))
struct.pack_into("<II18I", data, 208, 0xB, 80,
                 0, 0, 0, len(names), len(names), 0,
                 *([0] * 12))
struct.pack_into("<IIII", data, 288,
                 0x80000033, 16, trie_at, len(trie))
data[str_at:str_at + len(strtab)] = strtab
for i, name in enumerate(names):
    # nlist64: N_SECT|N_EXT, section 1, value in __text.
    struct.pack_into("<IBBH Q".replace(" ", ""), data,
                     sym_at + 16 * i,
                     name_off[name], 0x0F, 1, 0, 0x1000 + 16 * i)
data[trie_at:trie_at + len(trie)] = trie
open(path, "wb").write(bytes(data))
PYEOF
}
# make_font <path> <bytes>: a structurally real sfnt face
# (offset table, required tables inside the file, table and
# whole-font checksums correct), padded through the glyf
# table to <bytes>. Four magic bytes over padding is the
# garbage face the gates now refuse, so fixtures must not be
# that. The face also carries the identity its filename
# claims (name-table PostScript name = stem, OS/2 weight by
# the shipped Geist map): a nameless/weightless fixture
# encoded the silent pass where Geist-Regular copied over
# Geist-Bold verified as the shipped set. The face is also
# renderable, not just checksummed: a Unicode cmap mapping
# U+0020..U+007F to glyphs, one outlined glyph, and metrics
# that agree across head/hhea/maxp/OS/2/post -- the
# one-empty-glyph, zero-metrics shape verified as Geist
# while DirectWrite fell back for all text.
make_font() {
  mkdir -p "$(dirname "$1")"
  python3 - "$1" "$2" <<'PYEOF'
import os, re, struct, sys
path, size = sys.argv[1], int(sys.argv[2])
stem = os.path.splitext(os.path.basename(path))[0]
weights = {"Geist-Regular": 400, "Geist-Medium": 500,
           "Geist-SemiBold": 600, "Geist-Bold": 700,
           "GeistMono-Regular": 400}
ps_name = re.sub(r"[^A-Za-z0-9-]", "-", stem) or "Fixture"
ps_raw = ps_name.encode("utf-16-be")
name_table = struct.pack(">HHH", 0, 1, 18) + struct.pack(
    ">HHHHHH", 3, 1, 0x409, 6, len(ps_raw), 0) + ps_raw
weight = weights.get(stem, 400)
bold = weight >= 700
os2 = bytearray(96)
struct.pack_into(">H", os2, 0, 4)            # OS/2 version
struct.pack_into(">H", os2, 4, weight)
struct.pack_into(">H", os2, 6, 5)             # width class
os2[58:62] = b"FIXT"                          # vendor id
struct.pack_into(">hh", os2, 86, 500, 700)    # x/cap height
struct.pack_into(">H", os2, 62, 0xA0 if bold else 0xC0)
struct.pack_into(">HH", os2, 64, 32, 127)    # first/last char
struct.pack_into(">hhh", os2, 68, 800, -200, 0)
struct.pack_into(">HH", os2, 74, 800, 200)   # win ascent/descent

def checksum(raw):
    raw += b"\0" * ((-len(raw)) % 4)
    return sum(struct.unpack(">%dI" % (len(raw) // 4), raw)) \
        & 0xFFFFFFFF

head = bytearray(54)
struct.pack_into(">I", head, 12, 0x5F0F3CF5)  # head magic
struct.pack_into(">Hh", head, 46, 6, 2)        # lowest ppem, hint
struct.pack_into(">I", head, 0, 0x00010000)    # head version
struct.pack_into(">H", head, 18, 1000)        # unitsPerEm
struct.pack_into(">hhhh", head, 36, 0, 0, 500, 700)  # glyph union
struct.pack_into(">H", head, 44, 1 if bold else 0)  # macStyle
maxp = bytearray(32)
# version, glyphs: .notdef + U+0020..U+007F
struct.pack_into(">IH", maxp, 0, 0x00010000, 97)
struct.pack_into(">HHHHH", maxp, 6, 4, 1, 0, 0, 1)  # pts/contours
# cmap format 4: 0x20..0x7F -> glyphs 1..96, plus the
# mandatory 0xFFFF sentinel segment.
cmap_sub = struct.pack(
    ">HHHHHHH", 4, 32, 0, 4, 4, 1, 0) + struct.pack(
    ">HHH", 0x7F, 0xFFFF, 0) + struct.pack(
    ">HH", 0x20, 0xFFFF) + struct.pack(
    ">hh", -31, 1) + struct.pack(">HH", 0, 0)
cmap = struct.pack(">HHHHI", 0, 1, 3, 1, 12) + cmap_sub
hhea = bytearray(36)
struct.pack_into(">IhhhH", hhea, 0, 0x00010000, 800, -200, 0, 600)
struct.pack_into(">hhhH", hhea, 12, 0, 100, 500, 1000)  # extrema
struct.pack_into(">H", hhea, 34, 97)         # numberOfHMetrics
hmtx = struct.pack(">HH", 600, 0) * 97
# loca (short): .notdef empty, glyph 1 outlined, rest empty.
loca = struct.pack(">98H", 0, 0, *([17] * 96))
post = bytearray(32)
struct.pack_into(">I", post, 0, 0x00030000)  # no glyph names
# One simple glyph outline header; glyf is padded below.
glyph = struct.pack(">hhhhhH", 1, 0, 0, 500, 700, 3) \
    + struct.pack(">H", 0) + bytes([1, 1, 1, 1]) \
    + struct.pack(">hhhh", 0, 500, 0, -500) \
    + struct.pack(">hhhh", 0, 0, 700, 0)
tables = [
    (b"OS/2", bytes(os2)),
    (b"cmap", cmap),
    (b"glyf", b""),  # padded below to reach the size floor
    (b"head", bytes(head)),
    (b"hhea", bytes(hhea)),
    (b"hmtx", hmtx),
    (b"loca", loca),
    (b"maxp", bytes(maxp)),
    (b"name", name_table),
    (b"post", bytes(post)),
]
num = len(tables)
dir_end = 12 + 16 * num
fixed = sum((len(raw) + 3) & ~3 for _, raw in tables)
glyf_len = max(4, size - dir_end - fixed)
tables = [(tag, glyph + bytes(glyf_len - len(glyph))
           if tag == b"glyf" else raw)
          for tag, raw in tables]
data = bytearray()
entry_selector = num.bit_length() - 1
search_range = 16 * (1 << entry_selector)
data += struct.pack(">IHHHH", 0x00010000, num, search_range,
                    entry_selector, 16 * num - search_range)
offset = dir_end
records = []
for tag, raw in tables:
    records.append((tag, offset, raw))
    offset += (len(raw) + 3) & ~3
for tag, table_off, raw in records:
    data += struct.pack(">4sIII", tag, checksum(raw),
                        table_off, len(raw))
for tag, table_off, raw in records:
    data += raw + b"\0" * ((-len(raw)) % 4)
# checkSumAdjustment makes the whole font sum to 0xB1B0AFBA.
head_off = next(off for tag, off, _ in records if tag == b"head")
adjustment = (0xB1B0AFBA - checksum(bytes(data))) & 0xFFFFFFFF
struct.pack_into(">I", data, head_off + 8, adjustment)
open(path, "wb").write(bytes(data))
PYEOF
}
# make_win_fonts <dir>: the Geist faces a real windows-exact
# artifact must ship in fonts/ beside the exes.
make_win_fonts() {
  for font in Geist-Regular.ttf Geist-Medium.ttf \
              Geist-SemiBold.ttf Geist-Bold.ttf \
              GeistMono-Regular.ttf; do
    make_font "$1/fonts/$font" 130000
  done
  make_text "$1/fonts/OFL.txt" "SIL Open Font License"
}

# make_koko_exe <dir>: the single-file build, bundled with the
# real bundler from the dir's host exe/plan/dll/fonts (all must
# already exist). A bare MZ fixture here encoded the silent
# pass where a renamed host exe counted as the bundled build.
make_koko_exe() {
  python3 "$ROOT/scripts/bundle-windows-exe.py" \
    "$1/exact-windows.exe" "$1/app.plan" "$1/koko_logic.dll" \
    "$1/fonts" "$1/koko.exe" >/dev/null
}
# make_setup <path>: an installer-shaped PE with the shape
# a real koko-setup.exe carries -- .text loader, .rsrc with
# Inno's Comments line and Koko's VersionInfoDescription
# (packaging/windows/koko.iss) as UTF-16, then appended
# setup data past the sections: the 64-byte SetupID field
# and a payload overlay over the exe floor. A bare MZ
# fixture (or the SetupID string stamped into section
# padding) encoded the silent pass where any padded exe --
# or another app's Inno installer -- counted as Koko's.
make_setup() {
  # Loader sections stay small so the ~70 win-real copies
  # the suite makes do not grow by the overlay floor each:
  # .text 512..8192, .rsrc 8192..12288, overlay past that.
  make_file "$1" 1064960 MZ
  python3 - "$1" <<'PYEOF'
import struct, sys
path = sys.argv[1]
data = bytearray(open(path, "rb").read())
# COFF at 68: two sections now (.text + .rsrc).
struct.pack_into("<H", data, 70, 2)
# .text (header at 328): raw 512..8192.
struct.pack_into("<II", data, 336, 7680, 0x1000)
struct.pack_into("<II", data, 344, 7680, 512)
# .rsrc (header at 368): raw 8192..12288, read-only data.
data[368:376] = b".rsrc\0\0\0"
struct.pack_into("<IIII", data, 376, 4096, 0x100000, 4096, 8192)
struct.pack_into("<I", data, 404, 0x40000040)
rsrc = ("This installation was built with Inno Setup."
        .encode("utf-16le") + b"\0\0"
        + "Koko for Windows (unsigned dev build)"
        .encode("utf-16le") + b"\0\0")
data[8192:8192 + len(rsrc)] = rsrc
# Appended setup data: 64-byte NUL-padded SetupID field at
# the overlay start (12288), payload padding behind it.
setup_id = b"Inno Setup Setup Data (6.3.0)"
data[12288:12288 + 64] = setup_id + b"\0" * (64 - len(setup_id))
open(path, "wb").write(bytes(data))
PYEOF
}

VERIFY="bash $ROOT/scripts/verify-mvp-artifact.sh"
# shellcheck disable=SC2086
verify() { run $VERIFY "$@"; }

sums_verify() { # <name> <dir>
  run bash -c 'cd "$1" && sha256sum -c SHA256SUMS.txt' _ "$2"
  expect_status "$1: SHA256SUMS verifies" 0
}

echo "== verify-mvp-artifact: windows-exact =="
d=$TMP/win-real
make_file "$d/app.plan" 200000
make_file "$d/exact-windows-form.exe" 1100000 MZ
make_file "$d/exact-windows.exe" 1100000 MZ
make_file "$d/koko_logic.dll" 200000 MZ
make_file "$d/hello.plan" 257
make_text "$d/windows-plan.log" "built"
make_text "$d/README.txt" "preview"
make_win_fonts "$d"
make_koko_exe "$d"
make_setup "$d/koko-setup.exe"
GITHUB_OUTPUT=$TMP/gh-out GITHUB_STEP_SUMMARY=$TMP/gh-summary \
  run bash "$ROOT/scripts/verify-mvp-artifact.sh" windows-exact "$d" koko-mvp-windows-exact-preview
expect_status "windows-exact real" 0
expect_contains "windows-exact real status" "status=real"
expect_contains "windows-exact detail states degrade gone" \
  "no degrade flag needed or exists (fork 348a723a19)"
expect_contains "windows-exact detail states drag-over landed" \
  "drag-over dispatch landed (fork 82036c8df3, device-untested)"
expect_contains "windows-exact detail states body_from landed" \
  "attachment upload body_from crosses the module seam"
expect_contains "windows-exact detail states images/fields landed" \
  "data:/symbol: images render, routed text fields type"
expect_contains "windows-exact detail states installer unsigned" \
  "koko-setup.exe is its unsigned per-user Inno Setup installer"
case "$OUT" in
  *"inputs/images inert"*) bad "windows-exact detail still claims inputs/images inert" ;;
  *) ok ;;
esac
expect_file "windows-exact real manifest" "$d/MANIFEST.txt"
expect_contains "manifest status real" "status: real" "$(cat "$d/MANIFEST.txt")"
expect_contains "manifest lists shipped fonts" \
  "fonts/Geist-Regular.ttf" "$(cat "$d/MANIFEST.txt")"
expect_no_file "real has no NOT-A-BUILD" "$d/NOT-A-BUILD.txt"
expect_contains "artifact name has no REFUSAL" \
  "artifact_name=koko-mvp-windows-exact-preview-" "$(cat "$TMP/gh-out")"
case "$(cat "$TMP/gh-out")" in
  *REFUSAL*) bad "real artifact name labelled REFUSAL" ;;
  *) ok ;;
esac
expect_contains "step summary written" "windows-exact — real" "$(cat "$TMP/gh-summary")"
sums_verify "windows-exact real" "$d"
# Re-running is idempotent: identical checksums, still real.
cp "$d/SHA256SUMS.txt" "$TMP/sums-first"
verify windows-exact "$d"
expect_status "windows-exact real re-run" 0
run cmp "$TMP/sums-first" "$d/SHA256SUMS.txt"
expect_status "re-run checksums identical" 0

d=$TMP/win-refusal
make_text "$d/windows-plan.log" "refused: form regions"
GITHUB_OUTPUT=$TMP/gh-out2 run bash "$ROOT/scripts/verify-mvp-artifact.sh" \
  windows-exact "$d" koko-mvp-windows-exact-preview
expect_status "windows-exact refusal" 0
expect_contains "refusal status" "status=refusal"
expect_file "refusal NOT-A-BUILD" "$d/NOT-A-BUILD.txt"
expect_contains "refusal name labelled" \
  "artifact_name=koko-mvp-windows-exact-preview-REFUSAL-NOT-A-BUILD-" \
  "$(cat "$TMP/gh-out2")"
expect_contains "manifest status refusal" "status: refusal" "$(cat "$d/MANIFEST.txt")"
sums_verify "windows-exact refusal" "$d"
# Same dir later staged real: stale NOT-A-BUILD must be removed.
make_file "$d/app.plan" 200000
make_file "$d/exact-windows-form.exe" 1100000 MZ
make_file "$d/exact-windows.exe" 1100000 MZ
make_file "$d/koko_logic.dll" 200000 MZ
make_file "$d/hello.plan" 257
make_text "$d/README.txt" "preview"
make_win_fonts "$d"
make_koko_exe "$d"
make_setup "$d/koko-setup.exe"
verify windows-exact "$d"
expect_status "refusal dir restaged real" 0
expect_no_file "stale NOT-A-BUILD removed" "$d/NOT-A-BUILD.txt"

d=$TMP/win-invalid-missing
make_file "$d/app.plan" 200000
make_text "$d/windows-plan.log" "built"
make_text "$d/README.txt" "preview"
verify windows-exact "$d"
expect_status "windows-exact missing exes invalid" 1
expect_contains "invalid names missing exe" "missing:exact-windows.exe"
expect_contains "manifest status invalid" "status: invalid" "$(cat "$d/MANIFEST.txt")"

d=$TMP/win-invalid-stub
make_file "$d/app.plan" 200000
make_file "$d/exact-windows-form.exe" 837 MZ
make_file "$d/exact-windows.exe" 1100000 MZ
make_file "$d/hello.plan" 257
make_text "$d/windows-plan.log" "built"
make_text "$d/README.txt" "preview"
verify windows-exact "$d"
expect_status "windows-exact stub exe invalid" 1
expect_contains "invalid names trivial exe" "trivial:exact-windows-form.exe"

d=$TMP/win-invalid-magic
make_file "$d/app.plan" 200000
make_file "$d/exact-windows-form.exe" 1100000 MZ
make_file "$d/exact-windows.exe" 1100000 ZZ
make_file "$d/hello.plan" 257
make_text "$d/windows-plan.log" "built"
make_text "$d/README.txt" "preview"
verify windows-exact "$d"
expect_status "windows-exact bad magic invalid" 1
expect_contains "invalid names bad magic" "bad-magic:exact-windows.exe"

# A plan without fonts/ would silently render in Segoe UI instead
# of Geist; that is broken staging, not a real preview.
d=$TMP/win-invalid-nofonts
make_file "$d/app.plan" 200000
make_file "$d/exact-windows-form.exe" 1100000 MZ
make_file "$d/exact-windows.exe" 1100000 MZ
make_file "$d/hello.plan" 257
make_text "$d/windows-plan.log" "built"
make_text "$d/README.txt" "preview"
verify windows-exact "$d"
expect_status "windows-exact missing fonts invalid" 1
expect_contains "invalid names missing font" "missing:fonts/Geist-Regular.ttf"
expect_contains "invalid names missing font licence" "missing:fonts/OFL.txt"

d=$TMP/win-invalid-stubfont
make_file "$d/app.plan" 200000
make_file "$d/exact-windows-form.exe" 1100000 MZ
make_file "$d/exact-windows.exe" 1100000 MZ
make_file "$d/hello.plan" 257
make_text "$d/windows-plan.log" "built"
make_text "$d/README.txt" "preview"
make_win_fonts "$d"
make_file "$d/fonts/GeistMono-Regular.ttf" 837
verify windows-exact "$d"
expect_status "windows-exact stub font invalid" 1
expect_contains "invalid names trivial font" "trivial:fonts/GeistMono-Regular.ttf"

d=$TMP/win-invalid-nolog
mkdir -p "$d"
verify windows-exact "$d"
expect_status "windows-exact empty dir invalid (no refusal log)" 1

# A refusal carrying the single-file build is stale staging
# hiding a usable build behind NOT-A-BUILD: the workflow only
# bundles koko.exe when app.plan staged, so koko.exe (or the
# same bundle renamed) without app.plan must be invalid, never
# a labelled refusal. The bare host exes beside it stay legal.
cp -R "$TMP/win-real" "$TMP/win-refusal-bundle"
rm "$TMP/win-refusal-bundle/app.plan"
verify windows-exact "$TMP/win-refusal-bundle"
expect_status "windows refusal carrying koko.exe invalid" 1
expect_contains "refusal bundle named" "refusal-payload:koko.exe"
cp -R "$TMP/win-real" "$TMP/win-refusal-renamed"
rm "$TMP/win-refusal-renamed/app.plan"
mv "$TMP/win-refusal-renamed/koko.exe" \
  "$TMP/win-refusal-renamed/other.exe"
verify windows-exact "$TMP/win-refusal-renamed"
expect_status "windows refusal carrying renamed bundle invalid" 1
expect_contains "renamed refusal bundle named" \
  "refusal-payload:other.exe"
# Extra faces beside the Geist set are payload the host loads:
# a garbage .ttf rode checksummed but unchecked because the
# extra-payload scan has no font extensions.
cp -R "$TMP/win-real" "$TMP/win-extra-font"
make_file "$TMP/win-extra-font/fonts/Extra.ttf" 130000
verify windows-exact "$TMP/win-extra-font"
expect_status "windows extra garbage font invalid" 1
expect_contains "extra garbage font named" \
  "bad-magic:fonts/Extra.ttf"
# The installer is part of the real shape: a real preview
# without koko-setup.exe (or with a stub one) is broken
# staging, and an installer in a refusal hides a usable
# build behind NOT-A-BUILD exactly like koko.exe does.
cp -R "$TMP/win-real" "$TMP/win-no-setup"
rm "$TMP/win-no-setup/koko-setup.exe"
verify windows-exact "$TMP/win-no-setup"
expect_status "windows-exact without installer invalid" 1
expect_contains "missing installer named" "missing:koko-setup.exe"
cp -R "$TMP/win-real" "$TMP/win-stub-setup"
make_file "$TMP/win-stub-setup/koko-setup.exe" 837 MZ
verify windows-exact "$TMP/win-stub-setup"
expect_status "windows-exact stub installer invalid" 1
expect_contains "stub installer named" "trivial:koko-setup.exe"
cp -R "$TMP/win-real" "$TMP/win-refusal-setup"
rm "$TMP/win-refusal-setup/app.plan" "$TMP/win-refusal-setup/koko.exe"
verify windows-exact "$TMP/win-refusal-setup"
expect_status "windows refusal carrying installer invalid" 1
expect_contains "refusal installer named" \
  "refusal-payload:koko-setup.exe"
# Size/MZ/PE alone counted any padded exe renamed
# koko-setup.exe as the installer: a byte copy of the host,
# and a copy of the bundled koko.exe itself, both passed.
cp -R "$TMP/win-real" "$TMP/win-setup-host-copy"
cp "$TMP/win-setup-host-copy/exact-windows.exe" \
  "$TMP/win-setup-host-copy/koko-setup.exe"
verify windows-exact "$TMP/win-setup-host-copy"
expect_status "windows-exact host copy as installer invalid" 1
expect_contains "host-copy installer named" \
  "not-inno-setup:koko-setup.exe"
expect_contains "host-copy installer copy named" \
  "installer-copy-of-exact-windows.exe:koko-setup.exe"
cp -R "$TMP/win-real" "$TMP/win-setup-koko-copy"
cp "$TMP/win-setup-koko-copy/koko.exe" \
  "$TMP/win-setup-koko-copy/koko-setup.exe"
verify windows-exact "$TMP/win-setup-koko-copy"
expect_status "windows-exact koko copy as installer invalid" 1
expect_contains "koko-copy installer named" \
  "bundled-installer:koko-setup.exe"
# One machine for the whole set: only the dll was compared
# to the host, so ARM64 form/koko/installer pieces beside
# x64 hosts labelled real. ARM64 machine 0xAA64 at COFF+0.
for piece in exact-windows-form.exe koko.exe koko-setup.exe; do
  cp -R "$TMP/win-real" "$TMP/win-arm64-$piece"
  printf '\144\252' |
    dd of="$TMP/win-arm64-$piece/$piece" bs=1 seek=68 \
      conv=notrunc 2>/dev/null
  verify windows-exact "$TMP/win-arm64-$piece"
  expect_status "windows-exact ARM64 $piece invalid" 1
  expect_contains "ARM64 $piece named" "machine-mismatch:$piece"
done
# Inno Setup 6's loader is 32-bit I386: that installer (PE32
# optional header to match) beside x64 hosts is the real
# shape and must stay real.
cp -R "$TMP/win-real" "$TMP/win-setup-i386"
printf '\114\001' |
  dd of="$TMP/win-setup-i386/koko-setup.exe" bs=1 seek=68 \
    conv=notrunc 2>/dev/null
printf '\013\001' |
  dd of="$TMP/win-setup-i386/koko-setup.exe" bs=1 seek=88 \
    conv=notrunc 2>/dev/null
# A real Inno loader is a PE32 image throughout, not a PE32+
# map with the magic flipped: restamp the PE32 layout
# (image base 0x400000, stack/heap dwords, 16 directories
# at optional+96, all zero here).
python3 - "$TMP/win-setup-i386/koko-setup.exe" <<'PYEOF'
import struct, sys
path = sys.argv[1]
data = bytearray(open(path, "rb").read())
struct.pack_into("<I", data, 112, 0)  # BaseOfData
struct.pack_into("<I", data, 116, 0x400000)
struct.pack_into("<IIII", data, 160, 0x100000, 0x1000,
                 0x100000, 0x1000)
struct.pack_into("<I", data, 176, 0)  # LoaderFlags
struct.pack_into("<I", data, 180, 16)
data[184:312] = b"\0" * 128
open(path, "wb").write(bytes(data))
PYEOF
verify windows-exact "$TMP/win-setup-i386"
expect_status "windows-exact I386 installer real" 0

echo "== verify-mvp-artifact: macos / web / windows-tauri / attempt =="
d=$TMP/mac-real
make_text "$d/macos-build.log" "built"
make_zip "$d/Koko-macos-unsigned-abc.zip" 1100000 \
  "Koko.app/Contents/Info.plist"
verify macos "$d"
expect_status "macos real" 0
expect_contains "macos real status" "status=real"
sums_verify "macos real" "$d"

d=$TMP/mac-refusal
make_text "$d/macos-build.log" "refused: host.macos.store"
verify macos "$d"
expect_status "macos refusal" 0
expect_file "macos refusal NOT-A-BUILD" "$d/NOT-A-BUILD.txt"

d=$TMP/mac-invalid
make_text "$d/macos-build.log" "built"
make_file "$d/Koko-macos-unsigned-abc.zip" 900 PK
verify macos "$d"
expect_status "macos trivial zip invalid" 1

d=$TMP/web-real
make_text "$d/web-build.log" "built"
make_file "$d/site/index.html" 20000 "<html>"
verify web "$d"
expect_status "web real" 0
sums_verify "web real" "$d"

d=$TMP/web-refusal
make_text "$d/web-build.log" "refused: no carrier"
verify web "$d"
expect_status "web refusal" 0
expect_contains "web refusal status" "status=refusal"

d=$TMP/web-invalid
make_text "$d/web-build.log" "built"
make_file "$d/site/index.html" 100 "<html>"
verify web "$d"
expect_status "web trivial site invalid" 1

d=$TMP/tauri-real
make_file "$d/Koko-MVP-windows-unsigned-abc.exe" 1100000 MZ
verify windows-tauri "$d"
expect_status "windows-tauri real" 0

d=$TMP/tauri-refusal
make_text "$d/README.txt" "no site to embed"
verify windows-tauri "$d"
expect_status "windows-tauri refusal" 0
expect_file "tauri refusal NOT-A-BUILD" "$d/NOT-A-BUILD.txt"

d=$TMP/tauri-invalid
make_file "$d/Koko-MVP-windows-unsigned-abc.exe" 1100000 ZZ
verify windows-tauri "$d"
expect_status "windows-tauri bad magic invalid" 1

d=$TMP/attempt-real
make_text "$d/linux-build.log" "built"
make_file "$d/output/koko" 1100000
verify attempt "$d"
expect_status "attempt real" 0

d=$TMP/attempt-refusal
make_text "$d/linux-build.log" "refused"
verify attempt "$d"
expect_status "attempt refusal" 0
expect_contains "attempt refusal status" "status=refusal"

d=$TMP/attempt-invalid
mkdir -p "$d"
verify attempt "$d"
expect_status "attempt without log invalid" 1

# Refusals are log-only: payload under a name the kind does
# not govern (random.zip, other.exe, a stray index.html with
# site/ dropped) cleared the extra-payload scan and shipped
# real bits inside a NOT-A-BUILD artifact.
d=$TMP/mac-refusal-zip
make_text "$d/macos-build.log" "refused"
make_zip "$d/random.zip" 200000 "payload.bin"
verify macos "$d"
expect_status "macos refusal carrying other zip invalid" 1
expect_contains "macos refusal payload named" \
  "refusal-payload:random.zip"
d=$TMP/tauri-refusal-exe
make_text "$d/README.txt" "no site to embed"
make_file "$d/other.exe" 1100000 MZ
verify windows-tauri "$d"
expect_status "tauri refusal carrying other exe invalid" 1
expect_contains "tauri refusal payload named" \
  "refusal-payload:other.exe"
d=$TMP/web-refusal-html
make_text "$d/web-build.log" "refused"
make_file "$d/index.html" 20000 "<html>"
verify web "$d"
expect_status "web refusal carrying stray page invalid" 1
expect_contains "web refusal payload named" \
  "refusal-payload:index.html"

echo "== verify-mvp-artifact: release-lib / usage =="
d=$TMP/lib-real
make_text "$d/README.txt" "dev libraries"
make_elf "$d/libkoko_logic.so" 200000
verify release-lib "$d"
expect_status "release-lib .so real" 0
sums_verify "release-lib real" "$d"

d=$TMP/lib-space
make_text "$d/README.txt" "dev libraries"
make_file "$d/my lib.dll" 200000 MZ
verify release-lib "$d"
expect_status "release-lib payload with space in name" 0

d=$TMP/lib-none
make_text "$d/README.txt" "dev libraries"
verify release-lib "$d"
expect_status "release-lib no payload invalid (no refusal outcome)" 1
expect_no_file "release-lib invalid has no NOT-A-BUILD" "$d/NOT-A-BUILD.txt"

d=$TMP/lib-badmagic
make_text "$d/README.txt" "dev libraries"
make_file "$d/koko_logic.dll" 200000 ZZ
verify release-lib "$d"
expect_status "release-lib bad magic invalid" 1

verify bogus-kind "$TMP/lib-real"
expect_status "unknown kind" 2
verify macos "$TMP/does-not-exist"
expect_status "missing dir" 2
verify macos
expect_status "missing dir argument" 2
verify macos "$TMP/mac-real" base extra
expect_status "extra argument rejected" 2
# A newline in the artifact base would inject extra GITHUB_OUTPUT
# lines (a forged status=real on a refusal); reject it outright.
verify macos "$TMP/mac-refusal" "$(printf 'base\nstatus=real')"
expect_status "newline in artifact base rejected" 2
verify macos "$TMP/mac-refusal" ""
expect_status "empty artifact base rejected" 2
GITHUB_SHA="$(printf 'abc\nstatus=real')" \
  run bash "$ROOT/scripts/verify-mvp-artifact.sh" macos "$TMP/mac-refusal"
expect_status "newline in GITHUB_SHA rejected" 2
# Symlinked payload is omitted from MANIFEST/SHA256SUMS by find
# -type f, so it must make the artifact invalid, never ride along
# unchecksummed under a refusal (or real) label.
d=$TMP/mac-symlink
make_text "$d/macos-build.log" "built"
make_file "$TMP/big.zip" 1100000 PK
ln -s "$TMP/big.zip" "$d/Koko-macos-unsigned-x.zip"
verify macos "$d"
expect_status "symlink payload invalid" 1
expect_contains "invalid names symlink" "symlink:Koko-macos-unsigned-x.zip"
# Newline/backslash filenames corrupt sha256sum format.
d=$TMP/mac-badname
make_text "$d/macos-build.log" "refused"
make_text "$d/$(printf 'evil\nname')" "x"
verify macos "$d"
expect_status "newline filename invalid" 1
expect_contains "invalid names bad filename" "bad-filename"
d=$TMP/mac-backslash
make_text "$d/macos-build.log" "refused"
make_text "$d/evil\\name" "x"
verify macos "$d"
expect_status "backslash filename invalid" 1
# Two payload zips: first_match order must not decide real vs stub.
d=$TMP/mac-two-zips
make_text "$d/macos-build.log" "built"
make_file "$d/Koko-macos-unsigned-a.zip" 1100000 PK
make_file "$d/Koko-macos-unsigned-b.zip" 1100000 PK
verify macos "$d"
expect_status "two macos zips invalid" 1
expect_contains "invalid names multiple zips" "multiple:macos-zip"
d=$TMP/tauri-two-exes
make_file "$d/Koko-MVP-windows-unsigned-a.exe" 1100000 MZ
make_file "$d/Koko-MVP-windows-unsigned-b.exe" 1100000 MZ
verify windows-tauri "$d"
expect_status "two tauri exes invalid" 1
expect_contains "invalid names multiple exes" "multiple:tauri-exe"
# Unwritable manifest/marker/output must fail, not upload blind.
# (Root ignores chmod, so only run where permissions bite.)
if [ "$(id -u)" -ne 0 ]; then
  d=$TMP/mac-readonly
  make_text "$d/macos-build.log" "refused"
  chmod 555 "$d"
  verify macos "$d"
  expect_status "unwritable artifact dir" 2
  chmod 755 "$d"
  d=$TMP/win-unreadable-plan
  make_file "$d/app.plan" 200000
  chmod 000 "$d/app.plan"
  make_file "$d/exact-windows-form.exe" 1100000 MZ
  make_file "$d/exact-windows.exe" 1100000 MZ
  make_file "$d/hello.plan" 257
  make_text "$d/windows-plan.log" "built"
  make_text "$d/README.txt" "preview"
  make_win_fonts "$d"
  verify windows-exact "$d"
  expect_status "unreadable app.plan invalid" 1
  expect_contains "invalid names unreadable plan" "unreadable:app.plan"
  chmod 644 "$d/app.plan"
fi
GITHUB_OUTPUT="$TMP/no-such-dir/out" \
  run bash "$ROOT/scripts/verify-mvp-artifact.sh" macos "$TMP/mac-refusal"
expect_status "unwritable GITHUB_OUTPUT" 2
GITHUB_STEP_SUMMARY="$TMP/no-such-dir/summary" \
  run bash "$ROOT/scripts/verify-mvp-artifact.sh" macos "$TMP/mac-refusal"
expect_status "unwritable GITHUB_STEP_SUMMARY" 2
# Outputs appended after the manifest is written: pointing
# GITHUB_OUTPUT/GITHUB_STEP_SUMMARY inside the artifact ships
# an unchecksummed file, and pointing one at MANIFEST.txt
# appends status= lines to the manifest, both exit 0. Relative
# and symlinked spellings of the inside path count too.
GITHUB_OUTPUT="$TMP/mac-refusal/gh-out.txt" \
  run bash "$ROOT/scripts/verify-mvp-artifact.sh" macos "$TMP/mac-refusal"
expect_status "GITHUB_OUTPUT inside artifact rejected" 2
expect_contains "GITHUB_OUTPUT inside named" "inside the artifact"
expect_no_file "GITHUB_OUTPUT inside not written" \
  "$TMP/mac-refusal/gh-out.txt"
ln -s "$TMP/mac-refusal/MANIFEST.txt" "$TMP/gh-summary-link"
GITHUB_STEP_SUMMARY="$TMP/gh-summary-link" \
  run bash "$ROOT/scripts/verify-mvp-artifact.sh" macos "$TMP/mac-refusal"
expect_status "GITHUB_STEP_SUMMARY symlinked into artifact rejected" 2
run bash -c 'cd "$1" && GITHUB_OUTPUT=mac-refusal/gh-rel.txt \
  bash "$2/scripts/verify-mvp-artifact.sh" macos mac-refusal' \
  _ "$TMP" "$ROOT"
expect_status "relative GITHUB_OUTPUT inside artifact rejected" 2

# FIFO payload: omitted from MANIFEST/SHA256SUMS, must be invalid,
# never ride along unchecksummed under a refusal label.
d=$TMP/mac-fifo
make_text "$d/macos-build.log" "refused"
mkfifo "$d/pipe"
verify macos "$d"
expect_status "fifo payload invalid" 1
expect_contains "invalid names special file" "special-file:pipe"
# A directory named app.plan is broken staging, not a refusal.
d=$TMP/win-plan-dir
mkdir -p "$d/app.plan"
make_text "$d/app.plan/inner.bin" "payload"
make_text "$d/windows-plan.log" "built"
verify windows-exact "$d"
expect_status "app.plan directory invalid" 1
expect_contains "invalid names app.plan not-a-file" "not-a-file:app.plan"
# Empty attempt log proves no refusal; other kinds require >=1B.
d=$TMP/attempt-empty-log
mkdir -p "$d"
: > "$d/linux-build.log"
verify attempt "$d"
expect_status "attempt empty log invalid" 1
# Web: a trivial stub page beside a real one must not fail the
# site by find order; the site total floor still gates.
d=$TMP/web-stub-and-real
make_text "$d/web-build.log" "built"
make_file "$d/site/stub.html" 100 "<html>"
make_file "$d/site/index.html" 20000 "<html>"
verify web "$d"
expect_status "web stub+real html real" 0
# CR in a filename: sha256sum escapes it, the hash parse recorded
# the file unreadable and omitted it from SHA256SUMS while the
# status stayed refusal -- unchecksummed payload, exit 0.
d=$TMP/mac-cr-name
make_text "$d/macos-build.log" "refused"
make_text "$d/$(printf 'evil\rstatus: real')" "x"
verify macos "$d"
expect_status "CR filename invalid" 1
expect_contains "invalid names CR filename" "bad-filename"
# A newline in a payload name must not inject forged lines into
# MANIFEST.txt via the problems/detail label.
d=$TMP/mac-newline-zip
mkdir -p "$d"
make_text "$d/macos-build.log" "log"
make_file "$d/Koko-macos-unsigned-x
status: real.zip" 100 PK
verify macos "$d"
expect_status "newline zip name invalid" 1
run grep -c '^status:' "$d/MANIFEST.txt"
expect_contains "manifest has one status line" "1"
expect_contains "manifest detail uses bad-filename label" \
  "bad-filename" "$(cat "$d/MANIFEST.txt")"
# Attempt: an empty sibling log must not fail a real attempt by
# find order; any non-empty *-build.log proves it ran.
d=$TMP/attempt-two-logs
mkdir -p "$d"
: > "$d/aaa-build.log"
make_text "$d/zzz-build.log" "built"
make_file "$d/output/koko" 1100000
verify attempt "$d"
expect_status "attempt empty+real logs real" 0
# Web: uppercase .HTML is still the site's page.
d=$TMP/web-upper-html
make_text "$d/web-build.log" "built"
make_file "$d/site/INDEX.HTML" 20000 "<html>"
verify web "$d"
expect_status "web uppercase html real" 0

# Uppercase payload extensions are still payload: a .DLL stub
# beside a real .so must be size/magic checked, not ride along
# checksummed; a .ZIP/.EXE real payload must not be labelled a
# refusal (exit 0) by case-sensitive matching.
d=$TMP/lib-upper-stub
make_text "$d/README.txt" "dev libraries"
make_elf "$d/libkoko_logic.so" 200000
make_text "$d/evil.DLL" "stub"
verify release-lib "$d"
expect_status "release-lib uppercase dll stub invalid" 1
d=$TMP/mac-upper-zip
make_text "$d/macos-build.log" "built"
make_zip "$d/Koko-macos-unsigned-abc.ZIP" 1100000 \
  "Koko.app/Contents/Info.plist"
verify macos "$d"
expect_status "macos uppercase zip real" 0
expect_contains "macos uppercase zip status" "status=real"
d=$TMP/tauri-upper-exe
make_file "$d/Koko-MVP-windows-unsigned-abc.EXE" 1100000 MZ
verify windows-tauri "$d"
expect_status "windows-tauri uppercase exe real" 0
# A broken sha256sum printing a short hex hash must not write a
# SHA256SUMS that verifies nothing under a refusal label.
mkdir -p "$TMP/fakehash"
printf '#!/bin/sh\necho "abc123  $1"\n' > "$TMP/fakehash/sha256sum"
chmod +x "$TMP/fakehash/sha256sum"
d=$TMP/mac-short-hash
make_text "$d/macos-build.log" "refused"
PATH="$TMP/fakehash:$PATH" \
  run bash "$ROOT/scripts/verify-mvp-artifact.sh" macos "$d"
expect_status "short hash from sha256sum rejected" 2
expect_contains "short hash named" "cannot hash readable file"

# Case-only duplicate paths overwrite each other on a
# Windows/macOS extraction: a stub APP.PLAN beside the real
# app.plan must not ride along under a real label, with
# extraction order deciding which plan survives.
d=$TMP/win-case-duplicate
make_file "$d/app.plan" 200000
make_text "$d/APP.PLAN" "stub"
make_file "$d/exact-windows-form.exe" 1100000 MZ
make_file "$d/exact-windows.exe" 1100000 MZ
make_file "$d/hello.plan" 257
make_text "$d/windows-plan.log" "built"
make_text "$d/README.txt" "preview"
verify windows-exact "$d"
expect_status "case-duplicate plan invalid" 1
expect_contains "case-duplicate named" "case-duplicate:"
# Payload deeper than the expected depth is invisible to the
# maxdepth search: it read as a refusal and the real bits
# shipped inside a NOT-A-BUILD artifact.
d=$TMP/mac-deep-zip
make_text "$d/macos-build.log" "built"
make_file "$d/a/b/Koko-macos-unsigned-x.zip" 1100000 PK
verify macos "$d"
expect_status "deep macos zip invalid, not refusal" 1
expect_contains "deep macos zip named" "misplaced:macos-zip"
# A directory wearing the payload name is broken staging,
# not a refusal with the payload inside it.
d=$TMP/mac-zip-dir
make_text "$d/macos-build.log" "built"
make_file "$d/Koko-macos-unsigned-x.zip/inner.bin" 1100000 PK
verify macos "$d"
expect_status "macos zip directory invalid" 1
expect_contains "macos zip directory named" "not-a-file:macos-zip"
d=$TMP/tauri-exe-dir
make_text "$d/README.txt" "preview"
make_file "$d/Koko-MVP-windows-unsigned-x.exe/inner.bin" 1100000 MZ
verify windows-tauri "$d"
expect_status "tauri exe directory invalid" 1
expect_contains "tauri exe directory named" "not-a-file:tauri-exe"
# site/output as regular files are broken staging, not
# refusals carrying the file in a log-only artifact.
d=$TMP/web-site-file
make_text "$d/web-build.log" "built"
make_file "$d/site" 20000 "<html>"
verify web "$d"
expect_status "web site file invalid" 1
expect_contains "web site file named" "not-a-directory:site"
d=$TMP/attempt-output-file
make_text "$d/linux-build.log" "built"
make_file "$d/output" 1100000
verify attempt "$d"
expect_status "attempt output file invalid" 1
expect_contains "attempt output file named" "not-a-directory:output"
# A nested stub library beside a real top-level one was
# checksummed but never size/magic checked.
d=$TMP/lib-nested-stub
make_text "$d/README.txt" "dev libraries"
make_elf "$d/libkoko_logic.so" 200000
make_text "$d/sub/evil.dll" "stub"
verify release-lib "$d"
expect_status "release-lib nested stub invalid" 1
expect_contains "release-lib nested stub named" \
  "misplaced:payload-library"

# Structural stubs: MZ/PK/size alone counted padded garbage as
# a real exe/zip/font/page, and a whitespace log as evidence.
d=$TMP/win-pe-stub
make_file "$d/app.plan" 200000
make_file "$d/exact-windows-form.exe" 1100000 MZ
head -c 1100000 /dev/zero > "$d/exact-windows.exe"
printf 'MZ' | dd of="$d/exact-windows.exe" bs=1 conv=notrunc 2>/dev/null
make_file "$d/hello.plan" 257
make_text "$d/windows-plan.log" "built"
make_text "$d/README.txt" "preview"
make_win_fonts "$d"
verify windows-exact "$d"
expect_status "windows-exact MZ-only exe invalid" 1
expect_contains "MZ-only exe named" "bad-pe:exact-windows.exe"
d=$TMP/win-font-garbage
make_file "$d/app.plan" 200000
make_file "$d/exact-windows-form.exe" 1100000 MZ
make_file "$d/exact-windows.exe" 1100000 MZ
make_file "$d/hello.plan" 257
make_text "$d/windows-plan.log" "built"
make_text "$d/README.txt" "preview"
make_win_fonts "$d"
head -c 130000 /dev/zero > "$d/fonts/Geist-Bold.ttf"
verify windows-exact "$d"
expect_status "windows-exact garbage font invalid" 1
expect_contains "garbage font named" "bad-magic:fonts/Geist-Bold.ttf"
d=$TMP/mac-zip-truncated
make_text "$d/macos-build.log" "built"
head -c 1100000 /dev/zero > "$d/Koko-macos-unsigned-abc.zip"
printf 'PK' | dd of="$d/Koko-macos-unsigned-abc.zip" bs=1 conv=notrunc 2>/dev/null
verify macos "$d"
expect_status "macos truncated zip invalid" 1
expect_contains "truncated zip named" "bad-zip:"
d=$TMP/web-zero-html
make_text "$d/web-build.log" "built"
make_file "$d/site/index.html" 20000
verify web "$d"
expect_status "web zero-filled html invalid" 1
expect_contains "zero html named" "trivial:site-html"
d=$TMP/mac-blank-log
mkdir -p "$d"
printf '\n' > "$d/macos-build.log"
verify macos "$d"
expect_status "macos whitespace log invalid" 1
expect_contains "whitespace log named" "blank:macos-build.log"
# Reserved/trailing-dot names cannot survive Windows extraction
# under the checksummed name.
d=$TMP/mac-reserved
make_text "$d/macos-build.log" "refused"
make_text "$d/CON.txt" "x"
verify macos "$d"
expect_status "reserved device name invalid" 1
expect_contains "reserved name named" "windows-reserved-name:CON.txt"
d=$TMP/mac-trailing-dot
make_text "$d/macos-build.log" "refused"
make_text "$d/evil." "x"
verify macos "$d"
expect_status "trailing dot name invalid" 1
expect_contains "trailing dot named" "windows-unsafe-name:"
# A versioned library stub beside a real .so rode checksummed
# but never size/magic checked.
d=$TMP/lib-versioned-stub
make_text "$d/README.txt" "dev libraries"
make_elf "$d/libkoko_logic.so" 200000
make_text "$d/libkoko_logic.so.1" "stub"
verify release-lib "$d"
expect_status "release-lib versioned stub invalid" 1
expect_contains "versioned stub named" "trivial:libkoko_logic.so.1"
# Set-but-empty CI env silently dropped the status output /
# mislabelled the artifact local.
GITHUB_OUTPUT= run bash "$ROOT/scripts/verify-mvp-artifact.sh" \
  macos "$TMP/mac-refusal"
expect_status "empty GITHUB_OUTPUT rejected" 2
GITHUB_SHA= run bash "$ROOT/scripts/verify-mvp-artifact.sh" \
  macos "$TMP/mac-refusal"
expect_status "empty GITHUB_SHA rejected" 2

# A non-hex GITHUB_SHA labelled the artifact/manifest with a
# commit that never existed (and dry-run rejects it there).
GITHUB_SHA=banana run bash "$ROOT/scripts/verify-mvp-artifact.sh" \
  macos "$TMP/mac-refusal"
expect_status "non-hex GITHUB_SHA rejected" 2
cp -R "$TMP/mac-refusal" "$TMP/mac-short-sha"
GITHUB_SHA=abc1234 run bash "$ROOT/scripts/verify-mvp-artifact.sh" \
  macos "$TMP/mac-short-sha"
expect_status "short hex GITHUB_SHA accepted" 0
# The preview is inert without koko_logic.dll (the README
# points EXACT_WINDOWS_MODULE at it); a dll-less or stub-dll
# tree labelled real was a silent pass.
cp -R "$TMP/win-real" "$TMP/win-no-dll"
rm "$TMP/win-no-dll/koko_logic.dll"
verify windows-exact "$TMP/win-no-dll"
expect_status "windows-exact without logic dll invalid" 1
expect_contains "missing dll named" "missing:koko_logic.dll"
cp -R "$TMP/win-real" "$TMP/win-stub-dll"
make_text "$TMP/win-stub-dll/koko_logic.dll" "stub"
verify windows-exact "$TMP/win-stub-dll"
expect_status "windows-exact stub dll invalid" 1
expect_contains "stub dll named" "trivial:koko_logic.dll"
# MZ + PE signature padded to the floor, COFF header zeroed:
# no machine, no sections, nothing a loader could map.
cp -R "$TMP/win-real" "$TMP/win-coff-stub"
printf '\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000' |
  dd of="$TMP/win-coff-stub/exact-windows.exe" bs=1 seek=68 \
    conv=notrunc 2>/dev/null
verify windows-exact "$TMP/win-coff-stub"
expect_status "windows-exact COFF-less exe invalid" 1
expect_contains "COFF-less exe named" "bad-pe:exact-windows.exe"
# A stub payload beside the expected files rode checksummed
# but unchecked under a real label.
cp -R "$TMP/mac-real" "$TMP/mac-extra-stub"
make_text "$TMP/mac-extra-stub/evil.exe" "stub"
verify macos "$TMP/mac-extra-stub"
expect_status "macos extra stub exe invalid" 1
expect_contains "extra stub named" "trivial-payload:evil.exe"
# The entry name in stored data is not an entry: only the
# central directory listing it counts.
d=$TMP/mac-entry-in-data
make_text "$d/macos-build.log" "built"
make_file "$d/Koko-macos-unsigned-abc.zip" 1100000 PK
printf 'Koko.app/Contents/Info.plist' |
  dd of="$d/Koko-macos-unsigned-abc.zip" bs=1 seek=100 \
    conv=notrunc 2>/dev/null
verify macos "$d"
expect_status "macos zip entry-in-data invalid" 1
expect_contains "entry-in-data named" "bad-zip:"


# Magic padded to the floor is not a library: structural
# ELF/Mach-O headers are the evidence, in release-lib and as
# extra payload alike.
d=$TMP/lib-elf-stub
make_text "$d/README.txt" "dev libraries"
make_file "$d/libkoko_logic.so" 200000 "$(printf '\177ELF\002\001\001')"
verify release-lib "$d"
expect_status "release-lib magic-only .so invalid" 1
expect_contains "magic-only .so named" "bad-elf:libkoko_logic.so"
d=$TMP/lib-macho-real
make_text "$d/README.txt" "dev libraries"
make_macho "$d/libkoko_logic.dylib" 200000
verify release-lib "$d"
expect_status "release-lib .dylib real" 0
d=$TMP/lib-macho-stub
make_text "$d/README.txt" "dev libraries"
make_file "$d/libkoko_logic.dylib" 200000 "$(printf '\317\372\355\376')"
verify release-lib "$d"
expect_status "release-lib magic-only .dylib invalid" 1
expect_contains "magic-only .dylib named" "bad-macho:libkoko_logic.dylib"
# Windows-invalid characters (colon = ADS separator) in a
# windows-extracted artifact, control characters in any kind,
# and a reserved stem hiding behind a trailing space.
d=$TMP/lib-colon
make_text "$d/README.txt" "dev libraries"
make_elf "$d/a:b.so" 200000
verify release-lib "$d"
expect_status "release-lib colon filename invalid" 1
expect_contains "colon filename named" "windows-invalid-name:a:b.so"
d=$TMP/mac-control
make_text "$d/macos-build.log" "refused"
make_text "$d/$(printf 'evil\033name')" "x"
verify macos "$d"
expect_status "control-character filename invalid" 1
expect_contains "control filename named" "bad-filename:(control-character)"
d=$TMP/mac-con-space
make_text "$d/macos-build.log" "refused"
make_text "$d/CON .txt" "x"
verify macos "$d"
expect_status "reserved stem with trailing space invalid" 1
expect_contains "reserved stem named" "windows-reserved-name:CON .txt"
# A zip whose payload entry is empty is a forged container:
# the entry name in the central directory is not the payload.
d=$TMP/mac-empty-plist
make_text "$d/macos-build.log" "built"
python3 - "$d/Koko-macos-unsigned-abc.zip" <<'PYEOF2'
import sys, zipfile
with zipfile.ZipFile(sys.argv[1], "w", zipfile.ZIP_STORED) as z:
    z.writestr("Koko.app/Contents/Info.plist", b"")
    z.writestr("pad.bin", b"\0" * 1100000)
PYEOF2
verify macos "$d"
expect_status "macos zip with empty Info.plist invalid" 1
expect_contains "empty plist zip named" "bad-zip"

echo "== bundle-windows-exe =="
# The bundler validated nothing: empty plan, garbage dll, empty
# fonts dir, nested fonts skipped, output aliasing an input --
# all bundled exit 0 into a koko.exe that only failed on the
# tester's machine, and the workflow only logs the bundle step.
bs=$TMP/bundle-src
make_file "$bs/host.exe" 1100000 MZ
make_file "$bs/app.plan" 200000
make_file "$bs/koko_logic.dll" 200000 MZ
make_win_fonts "$bs"
bundle() { run python3 "$ROOT/scripts/bundle-windows-exe.py" "$@"; }
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/fonts" "$bs/koko.exe"
expect_status "bundle happy path" 0
expect_file "bundle output written" "$bs/koko.exe"
expect_contains "bundle reports entries" "8 bundled entries"
# Re-bundling a bundle buries a stale payload under the new one.
bundle "$bs/koko.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/fonts" "$bs/koko2.exe"
expect_status "bundle already-bundled host rejected" 2
expect_no_file "already-bundled writes no output" "$bs/koko2.exe"
: > "$bs/empty.plan"
bundle "$bs/host.exe" "$bs/empty.plan" "$bs/koko_logic.dll" \
  "$bs/fonts" "$bs/out.exe"
expect_status "bundle empty plan rejected" 2
expect_no_file "empty plan writes no output" "$bs/out.exe"
make_file "$bs/bad.dll" 200000 ZZ
bundle "$bs/host.exe" "$bs/app.plan" "$bs/bad.dll" \
  "$bs/fonts" "$bs/out.exe"
expect_status "bundle non-MZ dll rejected" 2
make_file "$bs/bad.exe" 1100000 ZZ
bundle "$bs/bad.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/fonts" "$bs/out.exe"
expect_status "bundle non-MZ host rejected" 2
bundle "$bs/host.exe" "$bs/no-such.plan" "$bs/koko_logic.dll" \
  "$bs/fonts" "$bs/out.exe"
expect_status "bundle missing plan rejected" 2
case "$OUT" in
  *Traceback*) bad "bundle missing plan traceback" ;;
  *) ok ;;
esac
mkdir -p "$bs/empty-fonts"
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/empty-fonts" "$bs/out.exe"
expect_status "bundle empty fonts dir rejected" 2
mkdir -p "$bs/licence-only"
make_text "$bs/licence-only/OFL.txt" "SIL Open Font License"
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/licence-only" "$bs/out.exe"
expect_status "bundle fonts dir without a face rejected" 2
mkdir -p "$bs/garbage-fonts"
make_file "$bs/garbage-fonts/Geist-Regular.ttf" 70000
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/garbage-fonts" "$bs/out.exe"
expect_status "bundle garbage font rejected" 2
mkdir -p "$bs/nested-fonts/sub"
cp "$bs/fonts/Geist-Regular.ttf" "$bs/nested-fonts/sub/"
cp "$bs/fonts/Geist-Regular.ttf" "$bs/nested-fonts/"
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/nested-fonts" "$bs/out.exe"
expect_status "bundle nested fonts dir rejected" 2
mkdir -p "$bs/case-fonts"
cp "$bs/fonts/Geist-Regular.ttf" "$bs/case-fonts/Geist.ttf"
cp "$bs/fonts/Geist-Regular.ttf" "$bs/case-fonts/geist.ttf"
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/case-fonts" "$bs/out.exe"
expect_status "bundle case-duplicate fonts rejected" 2
mkdir -p "$bs/reserved-fonts"
cp "$bs/fonts/Geist-Regular.ttf" "$bs/reserved-fonts/CON.ttf"
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/reserved-fonts" "$bs/out.exe"
expect_status "bundle reserved font name rejected" 2
# Names the artifact verifier rejects as unsafe-entry-name
# (space, leading dot, non-ASCII) bundled exit 0 into a
# koko.exe its own gate then called forged.
for bad_font in "My Font.ttf" ".hidden.ttf"; do
  mkdir -p "$bs/badname-fonts"
  cp "$bs/fonts/Geist-Regular.ttf" "$bs/badname-fonts/$bad_font"
  bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
    "$bs/badname-fonts" "$bs/out.exe"
  expect_status "bundle font name '$bad_font' rejected" 2
  rm -rf "$bs/badname-fonts"
done
mkdir -p "$bs/badname-fonts"
cp "$bs/fonts/Geist-Regular.ttf" \
  "$bs/badname-fonts/$(printf 'caf\303\251.ttf')"
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/badname-fonts" "$bs/out.exe"
expect_status "bundle non-ASCII font name rejected" 2
rm -rf "$bs/badname-fonts"
# Output aliasing the dll destroyed it after reading: the bundle
# wearing the dll's name then passed MZ/PE checks as the module.
dll_size_before=$(wc -c < "$bs/koko_logic.dll" | tr -d ' ')
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/fonts" "$bs/koko_logic.dll"
expect_status "bundle output aliasing dll rejected" 2
dll_size_after=$(wc -c < "$bs/koko_logic.dll" | tr -d ' ')
if [ "$dll_size_before" = "$dll_size_after" ]; then ok; else
  bad "bundle alias attempt changed the dll"
fi
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/fonts" "$bs/fonts/koko.exe"
expect_status "bundle output inside fonts dir rejected" 2
bundle "$bs/host.exe" "$bs/app.plan" "$bs/app.plan" \
  "$bs/fonts" "$bs/out.exe"
expect_status "bundle plan aliased as dll rejected" 2
# A failed bundle must not replace an existing output with a
# partial file the verifier could misjudge.
make_text "$bs/out.exe" "sentinel"
bundle "$bs/host.exe" "$bs/empty.plan" "$bs/koko_logic.dll" \
  "$bs/fonts" "$bs/out.exe"
expect_status "bundle failure over existing output" 2
expect_contains "existing output untouched on failure" "sentinel" \
  "$(cat "$bs/out.exe")"
bundle "$bs/host.exe"
expect_status "bundle usage rejected" 2
# MZ alone is a DOS stub, not a PE: host and dll both bundled
# exit 0 and only failed on the tester's machine.
head -c 1100000 /dev/zero > "$bs/mz-only.exe"
printf 'MZ' | dd of="$bs/mz-only.exe" bs=1 conv=notrunc 2>/dev/null
bundle "$bs/mz-only.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/fonts" "$bs/out.exe"
expect_status "bundle MZ-only host rejected" 2
expect_contains "MZ-only host named" "not a PE image"
head -c 200000 /dev/zero > "$bs/mz-only.dll"
printf 'MZ' | dd of="$bs/mz-only.dll" bs=1 conv=notrunc 2>/dev/null
bundle "$bs/host.exe" "$bs/app.plan" "$bs/mz-only.dll" \
  "$bs/fonts" "$bs/out.exe"
expect_status "bundle MZ-only dll rejected" 2
# IMAGE_FILE_DLL must match the claimed kind: an exe image
# wearing the dll's name (or a dll image as host) is a PE the
# loader refuses, and bundled exit 0.
cp "$bs/host.exe" "$bs/exe-image.dll"
bundle "$bs/host.exe" "$bs/app.plan" "$bs/exe-image.dll" \
  "$bs/fonts" "$bs/out.exe"
expect_status "bundle exe-image dll rejected" 2
expect_contains "exe-image dll named" "DLL characteristic missing"
cp "$bs/koko_logic.dll" "$bs/dll-image.exe"
bundle "$bs/dll-image.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/fonts" "$bs/out.exe"
expect_status "bundle dll-image host rejected" 2
expect_contains "dll-image host named" "DLL characteristic set"
# A non-face, non-licence file in fonts/ would extract beside
# the real module under LocalAppData.
mkdir -p "$bs/evil-fonts"
cp "$bs/fonts/Geist-Regular.ttf" "$bs/evil-fonts/"
cp "$bs/host.exe" "$bs/evil-fonts/evil.exe"
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/evil-fonts" "$bs/out.exe"
expect_status "bundle exe in fonts dir rejected" 2
expect_contains "exe in fonts dir named" "not a font face"

# Verifier bundle parse: MZ/PE/size alone counted a bare host
# copy renamed koko.exe as the single-file build.
cp -R "$TMP/win-real" "$TMP/win-bare-koko"
cp "$TMP/win-bare-koko/exact-windows.exe" "$TMP/win-bare-koko/koko.exe"
head -c 1100000 /dev/zero >> "$TMP/win-bare-koko/koko.exe"
verify windows-exact "$TMP/win-bare-koko"
expect_status "windows-exact bare host as koko.exe invalid" 1
expect_contains "bare koko named" "bad-bundle:koko.exe(no-footer)"
cp -R "$TMP/win-real" "$TMP/win-truncated-bundle"
koko_size=$(wc -c < "$TMP/win-truncated-bundle/koko.exe" | tr -d ' ')
head -c $((koko_size - 100)) "$TMP/win-real/koko.exe" \
  > "$TMP/win-truncated-bundle/koko.exe"
verify windows-exact "$TMP/win-truncated-bundle"
expect_status "windows-exact truncated bundle invalid" 1
expect_contains "truncated bundle named" "bad-bundle:koko.exe("
# Forged bundles with a valid footer shape: entry set/floors are
# the evidence, not the magic alone.
forge_bundle() { # <out> <host> <name=size>...
  python3 - "$@" <<'PYEOF'
import struct, sys
out, host, specs = sys.argv[1], sys.argv[2], sys.argv[3:]
entries = []
for spec in specs:
    name, size = spec.rsplit("=", 1)
    mz_only = size.endswith(":mz")
    if mz_only:
        size = size[:-3]
    exe_image = size.endswith(":exeimg")
    if exe_image:
        size = size[:-7]
    garbage_font = size.endswith(":garbagefont")
    if garbage_font:
        size = size[:-12]
    # :wrongface is a structurally real face carrying
    # Geist-Regular's identity under another required name
    # (the staging copy-over the identity gate refuses).
    wrong_face = size.endswith(":wrongface")
    if wrong_face:
        size = size[:-10]
    # :noexp is the old dll shape (PE structure, no export
    # directory); :missingexp drops one required name and
    # :fwdexp forwards one to another dll.
    dll_variant = ""
    for suffix in (":noexp", ":missingexp", ":fwdexp"):
        if size.endswith(suffix):
            dll_variant = suffix[1:]
            size = size[:-len(suffix)]
    data = bytearray(int(size))
    if name.endswith((".txt", ".md")):
        data = bytearray(b"x" * int(size))
    if name.endswith(".dll"):
        data[0:2] = b"MZ"
        if not mz_only and len(data) >= 512:
            # Same PE structure make_file writes: signature at
            # e_lfanew=64, COFF, PE32+ optional header, .text
            # section raw data inside the entry.
            struct.pack_into("<I", data, 60, 64)
            data[64:68] = b"PE\0\0"
            struct.pack_into("<HHIIIHH", data, 68, 0x8664, 1,
                             0, 0, 0, 240,
                             0x22 if exe_image else 0x2022)
            struct.pack_into("<H", data, 88, 0x20B)
            struct.pack_into("<H", data, 156, 3)
            # Same optional-header map make_file writes.
            struct.pack_into("<Q", data, 112, 0x140000000)
            struct.pack_into("<II", data, 120, 0x1000, 0x200)
            struct.pack_into(
                "<II", data, 144,
                (0x1000 + len(data) - 512 + 0xFFF) & ~0xFFF,
                512)
            struct.pack_into("<QQQQ", data, 160, 0x100000,
                             0x1000, 0x100000, 0x1000)
            struct.pack_into("<I", data, 196, 16)
            data[328:336] = b".text\0\0\0"
            # vsize/VA/raw size/raw ptr, characteristics
            # CODE|EXECUTE|READ: the section shape make_file
            # writes (VA 0 here made the entry a dll whose
            # section maps nowhere).
            struct.pack_into("<IIII", data, 336, len(data) - 512,
                             0x1000, len(data) - 512, 512)
            struct.pack_into("<I", data, 364, 0x60000020)
            if dll_variant != "noexp" and len(data) >= 2048:
                # Same export directory stamp_logic_exports
                # writes into loose dll fixtures.
                names = [b"exact_logic_abi",
                         b"exact_logic_alloc",
                         b"exact_logic_call",
                         b"exact_logic_create",
                         b"exact_logic_dealloc",
                         b"exact_logic_destroy",
                         b"exact_logic_output",
                         b"exact_logic_output_len"]
                if dll_variant == "missingexp":
                    names[2] = b"exact_logic_cXll"
                base_off, base_rva = 512, 0x1000
                funcs_off = base_off + 40
                names_off = funcs_off + 4 * len(names)
                ordinals_off = names_off + 4 * len(names)
                strings_off = ordinals_off + 2 * len(names)
                strings = b"koko_logic.dll\0"
                name_rvas = []
                for export_name in names:
                    name_rvas.append(
                        base_rva + strings_off - base_off
                        + len(strings))
                    strings += export_name + b"\0"
                def rva(off):
                    return base_rva + off - base_off
                struct.pack_into("<I", data, 196, 16)
                struct.pack_into(
                    "<II", data, 200, base_rva,
                    strings_off + len(strings) - base_off)
                struct.pack_into(
                    "<IIHHIIIIIII", data, base_off,
                    0, 0, 0, 0, rva(strings_off), 1,
                    len(names), len(names), rva(funcs_off),
                    rva(names_off), rva(ordinals_off))
                for i, name_rva in enumerate(name_rvas):
                    struct.pack_into(
                        "<I", data, funcs_off + 4 * i,
                        base_rva if dll_variant == "fwdexp"
                        and i == 0 else base_rva + 0x400 + 16 * i)
                    struct.pack_into(
                        "<I", data, names_off + 4 * i, name_rva)
                    struct.pack_into(
                        "<H", data, ordinals_off + 2 * i, i)
                data[strings_off:
                     strings_off + len(strings)] = strings
    if name.endswith((".ttf", ".otf", ".ttc")):
        if garbage_font:
            # Magic over padding: the face that verified real
            # before the sfnt structure gate.
            data[0:4] = b"\x00\x01\x00\x00"
        else:
            # Same structurally real sfnt make_font writes,
            # identity included: PostScript name = entry stem
            # and OS/2 weight by the shipped Geist map (or
            # Geist-Regular's, for :wrongface).
            def checksum(raw):
                raw += b"\0" * ((-len(raw)) % 4)
                return sum(struct.unpack(
                    ">%dI" % (len(raw) // 4), raw)) & 0xFFFFFFFF
            import os, re
            stem = os.path.splitext(os.path.basename(name))[0]
            weights = {"Geist-Regular": 400, "Geist-Medium": 500,
                       "Geist-SemiBold": 600, "Geist-Bold": 700,
                       "GeistMono-Regular": 400}
            if wrong_face:
                stem = "Geist-Regular"
            ps_raw = (re.sub(r"[^A-Za-z0-9-]", "-", stem)
                      or "Fixture").encode("utf-16-be")
            name_table = struct.pack(">HHH", 0, 1, 18) + \
                struct.pack(">HHHHHH", 3, 1, 0x409, 6,
                            len(ps_raw), 0) + ps_raw
            weight = weights.get(stem, 400)
            bold = weight >= 700
            os2 = bytearray(96)
            struct.pack_into(">H", os2, 0, 4)            # OS/2 version
            struct.pack_into(">H", os2, 4, weight)
            struct.pack_into(">H", os2, 6, 5)             # width class
            os2[58:62] = b"FIXT"                          # vendor id
            struct.pack_into(">hh", os2, 86, 500, 700)    # x/cap height
            struct.pack_into(">H", os2, 62, 0xA0 if bold else 0xC0)
            struct.pack_into(">HH", os2, 64, 32, 127)    # first/last char
            struct.pack_into(">hhh", os2, 68, 800, -200, 0)
            struct.pack_into(">HH", os2, 74, 800, 200)   # win ascent/descent
            head = bytearray(54)
            struct.pack_into(">I", head, 12, 0x5F0F3CF5)  # head magic
            struct.pack_into(">Hh", head, 46, 6, 2)        # lowest ppem, hint
            struct.pack_into(">I", head, 0, 0x00010000)    # head version
            struct.pack_into(">H", head, 18, 1000)        # unitsPerEm
            struct.pack_into(">hhhh", head, 36, 0, 0, 500, 700)  # glyph union
            struct.pack_into(">H", head, 44, 1 if bold else 0)  # macStyle
            maxp = bytearray(32)
            # version, glyphs: .notdef + U+0020..U+007F
            struct.pack_into(">IH", maxp, 0, 0x00010000, 97)
            struct.pack_into(">HHHHH", maxp, 6, 4, 1, 0, 0, 1)  # pts/contours
            # cmap format 4: 0x20..0x7F -> glyphs 1..96, plus the
            # mandatory 0xFFFF sentinel segment.
            cmap_sub = struct.pack(
                ">HHHHHHH", 4, 32, 0, 4, 4, 1, 0) + struct.pack(
                ">HHH", 0x7F, 0xFFFF, 0) + struct.pack(
                ">HH", 0x20, 0xFFFF) + struct.pack(
                ">hh", -31, 1) + struct.pack(">HH", 0, 0)
            cmap = struct.pack(">HHHHI", 0, 1, 3, 1, 12) + cmap_sub
            hhea = bytearray(36)
            struct.pack_into(">IhhhH", hhea, 0, 0x00010000, 800, -200, 0, 600)
            struct.pack_into(">hhhH", hhea, 12, 0, 100, 500, 1000)  # extrema
            struct.pack_into(">H", hhea, 34, 97)         # numberOfHMetrics
            hmtx = struct.pack(">HH", 600, 0) * 97
            # loca (short): .notdef empty, glyph 1 outlined, rest empty.
            loca = struct.pack(">98H", 0, 0, *([17] * 96))
            post = bytearray(32)
            struct.pack_into(">I", post, 0, 0x00030000)  # no glyph names
            # One simple glyph outline header; glyf is padded below.
            glyph = struct.pack(">hhhhhH", 1, 0, 0, 500, 700, 3) \
                + struct.pack(">H", 0) + bytes([1, 1, 1, 1]) \
                + struct.pack(">hhhh", 0, 500, 0, -500) \
                + struct.pack(">hhhh", 0, 0, 700, 0)
            tables = [
                (b"OS/2", bytes(os2)),
                (b"cmap", cmap),
                (b"glyf", b""),  # padded below to reach the size floor
                (b"head", bytes(head)),
                (b"hhea", bytes(hhea)),
                (b"hmtx", hmtx),
                (b"loca", loca),
                (b"maxp", bytes(maxp)),
                (b"name", name_table),
                (b"post", bytes(post)),
            ]
            num = len(tables)
            dir_end = 12 + 16 * num
            fixed = sum((len(raw) + 3) & ~3 for _, raw in tables)
            glyf_len = max(4, len(data) - dir_end - fixed)
            tables = [(tag, glyph + bytes(glyf_len - len(glyph))
                       if tag == b"glyf" else raw)
                      for tag, raw in tables]
            font = bytearray()
            entry_selector = num.bit_length() - 1
            search_range = 16 * (1 << entry_selector)
            font += struct.pack(
                ">IHHHH", 0x00010000, num, search_range,
                entry_selector, 16 * num - search_range)
            offset = dir_end
            records = []
            for tag, raw in tables:
                records.append((tag, offset, raw))
                offset += (len(raw) + 3) & ~3
            for tag, table_off, raw in records:
                font += struct.pack(">4sIII", tag, checksum(raw),
                                    table_off, len(raw))
            for tag, table_off, raw in records:
                font += raw + b"\0" * ((-len(raw)) % 4)
            head_off = next(off for tag, off, _ in records
                            if tag == b"head")
            struct.pack_into(
                ">I", font, head_off + 8,
                (0xB1B0AFBA - checksum(bytes(font))) & 0xFFFFFFFF)
            data[:len(font)] = font
    entries.append((name, bytes(data)))
payload = b""
for name, data in entries:
    payload += struct.pack("<H", len(name)) + name.encode()
    payload += struct.pack("<Q", len(data)) + data
h = 0xCBF29CE484222325
for byte in payload:
    h = ((h ^ byte) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
footer = b"EXACTBNDL1\0\0\0\0\0\0" + struct.pack(
    "<QIQ", len(payload), len(entries), h)
with open(host, "rb") as fh:
    exe = fh.read()
with open(out, "wb") as fh:
    fh.write(exe + payload + footer)
PYEOF
}
cp -R "$TMP/win-real" "$TMP/win-stub-plan-bundle"
forge_bundle "$TMP/win-stub-plan-bundle/koko.exe" \
  "$TMP/win-stub-plan-bundle/exact-windows.exe" \
  app.plan=100 koko_logic.dll=200000 fonts/Geist-Regular.ttf=130000
verify windows-exact "$TMP/win-stub-plan-bundle"
expect_status "windows-exact stub bundled plan invalid" 1
expect_contains "stub bundled plan named" "trivial-app.plan"
cp -R "$TMP/win-real" "$TMP/win-no-dll-bundle"
forge_bundle "$TMP/win-no-dll-bundle/koko.exe" \
  "$TMP/win-no-dll-bundle/exact-windows.exe" \
  app.plan=200000 fonts/Geist-Regular.ttf=130000 \
  fonts/Geist-Bold.ttf=130000
verify windows-exact "$TMP/win-no-dll-bundle"
expect_status "windows-exact bundle without dll invalid" 1
expect_contains "bundle without dll named" "missing-koko_logic.dll"
cp -R "$TMP/win-real" "$TMP/win-no-font-bundle"
forge_bundle "$TMP/win-no-font-bundle/koko.exe" \
  "$TMP/win-no-font-bundle/exact-windows.exe" \
  app.plan=200000 koko_logic.dll=200000 fonts/OFL.txt=100
verify windows-exact "$TMP/win-no-font-bundle"
expect_status "windows-exact bundle without font invalid" 1
expect_contains "bundle without font named" "no-font-entry"
cp -R "$TMP/win-real" "$TMP/win-dup-bundle"
forge_bundle "$TMP/win-dup-bundle/koko.exe" \
  "$TMP/win-dup-bundle/exact-windows.exe" \
  app.plan=200000 app.plan=200000 koko_logic.dll=200000 \
  fonts/Geist-Regular.ttf=130000
verify windows-exact "$TMP/win-dup-bundle"
expect_status "windows-exact duplicate bundle entry invalid" 1
expect_contains "duplicate bundle entry named" "duplicate-entry"
cp -R "$TMP/win-real" "$TMP/win-extra-bundle"
forge_bundle "$TMP/win-extra-bundle/koko.exe" \
  "$TMP/win-extra-bundle/exact-windows.exe" \
  app.plan=200000 koko_logic.dll=200000 \
  fonts/Geist-Regular.ttf=130000 evil.exe=200000
verify windows-exact "$TMP/win-extra-bundle"
expect_status "windows-exact unexpected bundle entry invalid" 1
expect_contains "unexpected bundle entry named" "unexpected-entry"
cp -R "$TMP/win-real" "$TMP/win-count-lie-bundle"
python3 - "$TMP/win-count-lie-bundle/koko.exe" <<'PYEOF'
import struct, sys
path = sys.argv[1]
data = bytearray(open(path, "rb").read())
count = struct.unpack_from("<I", data, len(data) - 12)[0]
struct.pack_into("<I", data, len(data) - 12, count + 1)
open(path, "wb").write(bytes(data))
PYEOF
verify windows-exact "$TMP/win-count-lie-bundle"
expect_status "windows-exact bundle count lie invalid" 1
expect_contains "bundle count lie named" "bad-bundle:koko.exe("

cp -R "$TMP/win-real" "$TMP/win-mz-dll-bundle"
forge_bundle "$TMP/win-mz-dll-bundle/koko.exe" \
  "$TMP/win-mz-dll-bundle/exact-windows.exe" \
  app.plan=200000 koko_logic.dll=200000:mz \
  fonts/Geist-Regular.ttf=130000
verify windows-exact "$TMP/win-mz-dll-bundle"
expect_status "windows-exact MZ-only bundled dll invalid" 1
expect_contains "MZ-only bundled dll named" "bad-dll-pe"
# An exe image as the bundled (or loose) dll carries no
# IMAGE_FILE_DLL; the loader refuses it like a stub.
cp -R "$TMP/win-real" "$TMP/win-exeimg-dll-bundle"
forge_bundle "$TMP/win-exeimg-dll-bundle/koko.exe" \
  "$TMP/win-exeimg-dll-bundle/exact-windows.exe" \
  app.plan=200000 koko_logic.dll=200000:exeimg \
  fonts/Geist-Regular.ttf=130000
verify windows-exact "$TMP/win-exeimg-dll-bundle"
expect_status "windows-exact exe-image bundled dll invalid" 1
expect_contains "exe-image bundled dll named" "bad-dll-pe"
cp -R "$TMP/win-real" "$TMP/win-exeimg-dll"
cp "$TMP/win-exeimg-dll/exact-windows.exe" \
  "$TMP/win-exeimg-dll/koko_logic.dll"
verify windows-exact "$TMP/win-exeimg-dll"
expect_status "windows-exact exe-image loose dll invalid" 1
expect_contains "exe-image loose dll named" \
  "missing-dll-characteristic"
cp -R "$TMP/win-real" "$TMP/win-evil-font-bundle"
forge_bundle "$TMP/win-evil-font-bundle/koko.exe" \
  "$TMP/win-evil-font-bundle/exact-windows.exe" \
  app.plan=200000 koko_logic.dll=200000 \
  fonts/Geist-Regular.ttf=130000 fonts/evil.exe=200000
verify windows-exact "$TMP/win-evil-font-bundle"
expect_status "windows-exact exe under fonts/ invalid" 1
expect_contains "exe under fonts/ named" "unexpected-entry"


# A companion stem must not qualify an executable: license.exe
# in fonts/ bundled and extracted beside the real module.
mkdir -p "$bs/licence-exe-fonts"
cp "$bs/fonts/Geist-Regular.ttf" "$bs/licence-exe-fonts/"
cp "$bs/host.exe" "$bs/licence-exe-fonts/license.exe"
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/licence-exe-fonts" "$bs/out.exe"
expect_status "bundle license.exe in fonts dir rejected" 2
expect_contains "license.exe named" "not a font face"
# Windows-invalid entry names (colon = ADS separator) and a
# reserved stem behind a trailing space do not extract under
# the bundled name.
mkdir -p "$bs/colon-fonts"
cp "$bs/fonts/Geist-Regular.ttf" "$bs/colon-fonts/a:b.ttf"
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/colon-fonts" "$bs/out.exe"
expect_status "bundle colon font name rejected" 2
mkdir -p "$bs/con-space-fonts"
cp "$bs/fonts/Geist-Regular.ttf" "$bs/con-space-fonts/CON .ttf"
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/con-space-fonts" "$bs/out.exe"
expect_status "bundle reserved-stem font name rejected" 2
# A dll built for another machine than the host bundles into
# a koko.exe whose module cannot load.
cp "$bs/koko_logic.dll" "$bs/arm64.dll"
printf '\144\252' | dd of="$bs/arm64.dll" bs=1 seek=68 \
  conv=notrunc 2>/dev/null
bundle "$bs/host.exe" "$bs/app.plan" "$bs/arm64.dll" \
  "$bs/fonts" "$bs/out.exe"
expect_status "bundle machine-mismatched dll rejected" 2
expect_contains "machine mismatch named" "does not match host exe machine"
# A font filename that is not valid UTF-8 crashed with a
# traceback (exit 1) instead of the documented exit 2.
mkdir -p "$bs/badutf-fonts"
cp "$bs/fonts/Geist-Regular.ttf" "$bs/badutf-fonts/"
python3 - "$bs/badutf-fonts" <<'PYEOF2'
import os, sys
path = os.fsencode(sys.argv[1]) + b"/\xff.ttf"
with open(path, "wb") as fh:
    fh.write(b"\x00\x01\x00\x00" + b"\0" * 70000)
PYEOF2
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/badutf-fonts" "$bs/out.exe"
expect_status "bundle non-UTF8 font name rejected" 2
case "$OUT" in
  *Traceback*) bad "bundle non-UTF8 font name traceback" ;;
  *) ok ;;
esac
# The footer checksum is the payload's integrity evidence: a
# bit-flipped payload under a copied footer passed structure
# checks as the single-file build.
cp -R "$TMP/win-real" "$TMP/win-flipped-bundle"
python3 - "$TMP/win-flipped-bundle/koko.exe" <<'PYEOF2'
import sys
path = sys.argv[1]
data = bytearray(open(path, "rb").read())
data[-37] ^= 0xFF
open(path, "wb").write(bytes(data))
PYEOF2
verify windows-exact "$TMP/win-flipped-bundle"
expect_status "windows-exact bit-flipped bundle invalid" 1
expect_contains "bit-flipped bundle named" "checksum-mismatch"
# A forged bundle entry with a colon name (checksum correct)
# does not extract under the bundled name on Windows.
cp -R "$TMP/win-real" "$TMP/win-colon-bundle"
forge_bundle "$TMP/win-colon-bundle/koko.exe" \
  "$TMP/win-colon-bundle/exact-windows.exe" \
  app.plan=200000 koko_logic.dll=200000 "fonts/a:b.ttf=130000"
verify windows-exact "$TMP/win-colon-bundle"
expect_status "windows-exact colon bundle entry invalid" 1
expect_contains "colon bundle entry named" "unsafe-entry-name"

echo "== check-version =="
ws=$(awk '/^\[workspace\.package\]/{f=1} f && /^version = /{gsub(/"/,"",$3); print $3; exit}' "$ROOT/Cargo.toml")
run bash "$ROOT/scripts/release/check-version.sh"
expect_status "check-version internal consistency" 0
run bash "$ROOT/scripts/release/check-version.sh" "v$ws"
expect_status "check-version matching tag" 0
run bash "$ROOT/scripts/release/check-version.sh" "v$ws-mismatch"
expect_status "check-version mismatched tag" 1
run bash "$ROOT/scripts/release/check-version.sh" "$ws"
expect_status "check-version tag without v prefix" 1
run bash "$ROOT/scripts/release/check-version.sh" "v$ws" extra
expect_status "check-version extra argument rejected" 2
# Fixture repo: version parsing must read the right table/field,
# not any matching string in the file.
VFIX="$TMP/version-fixture"
mkdir -p "$VFIX/scripts/release" "$VFIX/crates/x" "$VFIX/apps/koko/data" \
  "$VFIX/apps/koko/logic" "$VFIX/mvp/tauri/src-tauri"
cp "$ROOT/scripts/release/check-version.sh" "$VFIX/scripts/release/"
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n' > "$VFIX/Cargo.toml"
for f in crates/x/Cargo.toml apps/koko/data/Cargo.toml apps/koko/logic/Cargo.toml; do
  printf '[package]\nname = "x"\nversion.workspace = true\n' > "$VFIX/$f"
done
printf '[package]\nname = "koko-mvp"\nversion = "0.1.0"\n' \
  > "$VFIX/mvp/tauri/src-tauri/Cargo.toml"
printf '{"version": "0.1.0"}\n' > "$VFIX/mvp/tauri/src-tauri/tauri.conf.json"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version fixture consistent" 0
# Tauri package version drifted, but a dependency still carries
# the workspace string: any-occurrence matching would pass this.
printf '[package]\nname = "koko-mvp"\nversion = "9.9.9"\n\n[dependencies]\nfoo = "0.1.0"\n' \
  > "$VFIX/mvp/tauri/src-tauri/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version tauri package drift" 1
printf '[package]\nname = "koko-mvp"\nversion = "0.1.0"\n' \
  > "$VFIX/mvp/tauri/src-tauri/Cargo.toml"
# JSON version drifted, workspace string present in another field.
printf '{"version": "9.9.9", "other": "0.1.0"}\n' \
  > "$VFIX/mvp/tauri/src-tauri/tauri.conf.json"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version tauri json drift" 1
printf '{"version": "0.1.0"}\n' > "$VFIX/mvp/tauri/src-tauri/tauri.conf.json"
# No version in [workspace.package]; a later table's version key
# must not be picked up as the workspace version.
printf '[workspace.package]\nedition = "2024"\n\n[dependencies]\nversion = "0.1.0"\n' \
  > "$VFIX/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version missing workspace version" 1
expect_contains "check-version missing version named" \
  "no workspace.package version"
# Valid TOML reformatting (no spaces, single quotes, trailing
# comment, spaced table header) must not read as missing/drifted.
printf '[workspace]\nmembers = [%s, "apps/koko/data", "apps/koko/logic"]\n\n[ workspace.package ]\nversion=%s # pinned\n' "'crates/x'" "'0.1.0'" > "$VFIX/Cargo.toml"
printf '[package]\nversion.workspace=true\n' > "$VFIX/crates/x/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version TOML whitespace variants" 0
# Nested build.version carrying the workspace string must not
# stand in for a drifted top-level app version.
printf '{"build": {"version": "0.1.0"}, "version": "9.9.9"}\n' \
  > "$VFIX/mvp/tauri/src-tauri/tauri.conf.json"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version nested json version ignored" 1
printf '{"version": "0.1.0", "version": "9.9.9"}\n' \
  > "$VFIX/mvp/tauri/src-tauri/tauri.conf.json"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version duplicate json version ambiguous" 1
printf '{"version": "0.1.0"}\n' > "$VFIX/mvp/tauri/src-tauri/tauri.conf.json"
# A workspace member outside the old hard-coded globs is checked
# too, and inheritance counts only inside [package].
mkdir -p "$VFIX/elsewhere/y"
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic", "elsewhere/y"]\n\n[workspace.package]\nversion = "0.1.0"\n' > "$VFIX/Cargo.toml"
printf '[package]\nname = "y"\nversion = "9.9.9"\n\n[dependencies]\nversion.workspace = true\n' \
  > "$VFIX/elsewhere/y/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version member outside globs, wrong table" 1
expect_contains "check-version member named" "elsewhere/y/Cargo.toml"

# A comment inside the members array containing ] must not end
# the array early and skip the members listed after it.
printf '[workspace]\nmembers = [\n  "crates/x", # core [see docs]\n  "elsewhere/y",\n]\n\n[workspace.package]\nversion = "0.1.0"\n' > "$VFIX/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version member after bracket comment" 1
expect_contains "check-version bracket-comment member named" \
  "elsewhere/y/Cargo.toml"
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n' > "$VFIX/Cargo.toml"
# app.json/package.json have no version at the pin; if one gains
# a top-level version it becomes a carrier and must not drift.
mkdir -p "$VFIX/apps/koko"
printf '{"name": "koko", "version": "9.9.9"}\n' > "$VFIX/apps/koko/package.json"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version package.json drift" 1
printf '{"name": "koko", "version": "0.1.0"}\n' > "$VFIX/apps/koko/package.json"
printf '{"id": "day.efri.koko", "version": 123}\n' > "$VFIX/apps/koko/app.json"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version app.json non-string version" 1
rm "$VFIX/apps/koko/package.json" "$VFIX/apps/koko/app.json"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version fixture restored" 0
# An escaped JSON key is still the version key: "vers\u0069on"
# drift in package.json must not read as absent.
printf '{"vers\\u0069on": "9.9.9"}\n' > "$VFIX/apps/koko/package.json"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version escaped json key drift" 1
printf '{"vers\\u0069on": "0.1.\\u0030"}\n' > "$VFIX/apps/koko/package.json"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version escaped json key/value match" 0
rm "$VFIX/apps/koko/package.json"
# Consistency is not a version: banana everywhere + vbanana tag
# used to pass.
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "banana"\n' > "$VFIX/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh" vbanana
expect_status "check-version non-semver workspace version" 1
expect_contains "check-version non-semver named" "not semver"
# Duplicate version key in [workspace.package]: first-wins
# parsing must not hide the second value.
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\nversion = "9.9.9"\n' > "$VFIX/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version duplicate workspace version key" 1
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n' > "$VFIX/Cargo.toml"
# Explicit [package] version beside inheritance is a second
# drifting carrier, not inheritance.
printf '[package]\nversion.workspace = true\nversion = "9.9.9"\n' \
  > "$VFIX/crates/x/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version explicit version beside inheritance" 1
printf '[package]\nversion.workspace = true\n' > "$VFIX/crates/x/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version fixture restored after round" 0
# A truncated JSON carrier whose version field matches is not
# a carrier any tool can read; matching it proved nothing.
printf '{"version": "0.1.0"' > "$VFIX/mvp/tauri/src-tauri/tauri.conf.json"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version truncated tauri json" 1
printf '{"version": "0.1.0"} trailing\n' \
  > "$VFIX/mvp/tauri/src-tauri/tauri.conf.json"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version trailing garbage after json" 1
printf '{"version": "0.1.0"}\n' > "$VFIX/mvp/tauri/src-tauri/tauri.conf.json"
# A directory wearing the carrier name is not absence:
# skipping it let the carrier vanish unchecked.
mkdir -p "$VFIX/apps/koko/app.json"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version app.json directory" 1
expect_contains "check-version app.json directory named" \
  "not a regular file"
rmdir "$VFIX/apps/koko/app.json"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version fixture restored after json round" 0
# Invalid JSON token forms beside a matching version: the
# whitespace-stripped skeleton read +1 / 01 / [1 2] / .5 as
# numbers and a semicolon as punctuation.
for bad_json in '{"version": "0.1.0", "x": +1}' \
  '{"version": "0.1.0", "x": 01}' \
  '{"version": "0.1.0", "x": [1 2]}' \
  '{"version": "0.1.0", "x": .5}' \
  '{"version": "0.1.0";}'; do
  printf '%s\n' "$bad_json" > "$VFIX/mvp/tauri/src-tauri/tauri.conf.json"
  run bash "$VFIX/scripts/release/check-version.sh"
  expect_status "check-version invalid json token: $bad_json" 1
done
printf '{"version": "0.1.0", "x": [1e+5, -0.5, true, null, {"a": []}]}\n' \
  > "$VFIX/mvp/tauri/src-tauri/tauri.conf.json"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version valid json tokens pass" 0
printf '{"version": "0.1.0"}\n' > "$VFIX/mvp/tauri/src-tauri/tauri.conf.json"

# Duplicate Tauri version keys, TOML junk around the value, a
# top-level-array JSON carrier, trailing-comma JSON, and a
# leading-zero prerelease all read as a matching version.
printf '[package]\nname = "koko-mvp"\nversion = "0.1.0"\nversion = "9.9.9"\n' \
  > "$VFIX/mvp/tauri/src-tauri/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version duplicate tauri version key" 1
printf '[package]\nname = "koko-mvp"\nversion = "0.1.0" garbage\n' \
  > "$VFIX/mvp/tauri/src-tauri/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version toml trailing junk" 1
printf '[package]\nname = "koko-mvp"\nversion = "0.1.0"\n' \
  > "$VFIX/mvp/tauri/src-tauri/Cargo.toml"
printf '[{"version": "9.9.9"}]\n' > "$VFIX/apps/koko/package.json"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version array json carrier" 1
printf '{"name": "koko",}\n' > "$VFIX/apps/koko/package.json"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version trailing comma json" 1
printf '{"name": "koko" "version": "0.1.0"}\n' > "$VFIX/apps/koko/package.json"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version missing comma json" 1
rm "$VFIX/apps/koko/package.json"
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0-01"\n' > "$VFIX/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version leading-zero prerelease" 1
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n' > "$VFIX/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version fixture restored after structural round" 0
# Non-string keys, invalid escapes and raw control characters
# are invalid JSON whose matching version proved nothing; the
# prev-token machine had no key position and escape_at decoded
# any \x to x.
for bad_json in '{"version": "0.1.0", 1: 2}' \
  '{"version": "0.1.0", [1]: 2}' \
  '{"version": "0.1.0", true: 2}' \
  '{"version": "0.1.0", "x": "\q"}' \
  '{"version": "0.1.0", "x": "\u00zz"}' \
  '{"version": "0.1.0", "a": [1}}'; do
  printf '%s\n' "$bad_json" > "$VFIX/mvp/tauri/src-tauri/tauri.conf.json"
  run bash "$VFIX/scripts/release/check-version.sh"
  expect_status "check-version invalid json structure: $bad_json" 1
done
printf '{"version": "0.1.0", "x": "a\tb"}\n' \
  > "$VFIX/mvp/tauri/src-tauri/tauri.conf.json"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version raw tab in json string" 1
printf '{"version": "0.1.0", "a": {"b": [1, {"c": "d"}]}}\n' \
  > "$VFIX/mvp/tauri/src-tauri/tauri.conf.json"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version nested valid json pass" 0
printf '{"version": "0.1.0"}\n' > "$VFIX/mvp/tauri/src-tauri/tauri.conf.json"
# Duplicate inheritance key / duplicate [package] table in a
# member: first-wins parsing hid the drifting second value.
printf '[package]\nversion.workspace = true\nversion.workspace = false\n' \
  > "$VFIX/crates/x/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version duplicate inheritance key" 1
printf '[package]\nversion.workspace = true\n[package]\nname = "x"\n' \
  > "$VFIX/crates/x/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version duplicate member package table" 1
printf '[package]\nversion.workspace = true\n' > "$VFIX/crates/x/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version fixture restored after key round" 0


# Quoted TOML keys are the same key: an explicit "version"
# beside the inheritance line hid from the bare-spelling grep.
printf '[package]\nversion.workspace = true\n"version" = "9.9.9"\n' \
  > "$VFIX/crates/x/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version quoted explicit version beside inheritance" 1
printf '[package]\nversion.workspace = true\n' > "$VFIX/crates/x/Cargo.toml"
# A second [workspace.package] table without a version key is
# invalid TOML whose first table stood in for the whole file.
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n\n[workspace.package]\nedition = "2024"\n' \
  > "$VFIX/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version duplicate workspace.package table" 1
# Members must be one array of paths: a bare string naming one
# crate, or a non-string element, is invalid TOML that passed
# with the string members checked and the rest dropped.
printf '[workspace]\nmembers = "crates/x"\n\n[workspace.package]\nversion = "0.1.0"\n' \
  > "$VFIX/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version members as bare string" 1
printf '[workspace]\nmembers = ["crates/x", 123]\n\n[workspace.package]\nversion = "0.1.0"\n' \
  > "$VFIX/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version members with non-string element" 1
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n' \
  > "$VFIX/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version fixture restored after quoted-key round" 0
# Escaped TOML keys are still those keys: a "vers\u0069on"
# duplicate, an escaped duplicate table/members list, an
# escaped dotted path, and escaped member/tauri spellings each
# hid a second definition from every spelling-based scan.
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n"vers\\u0069on" = "9.9.9"\n' > "$VFIX/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version escaped duplicate version key" 1
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n\n["work\\u0073pace".package]\nedition = "2024"\n' > "$VFIX/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version escaped duplicate table" 1
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n"memb\\u0065rs" = ["elsewhere/y"]\n\n[workspace.package]\nversion = "0.1.0"\n' > "$VFIX/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version escaped duplicate members" 1
printf '"work\\u0073pace"."pack\\u0061ge"."vers\\u0069on" = "9.9.9"\n[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n' > "$VFIX/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version escaped dotted version path" 1
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n' > "$VFIX/Cargo.toml"
printf '[package]\nversion.workspace = true\n"vers\\u0069on" = "9.9.9"\n' > "$VFIX/crates/x/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version escaped member explicit version" 1
printf '[package]\nversion.workspace = true\n"vers\\u0069on"."work\\u0073pace" = false\n' > "$VFIX/crates/x/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version escaped member inheritance false" 1
printf '[package]\nversion.workspace = true\n' > "$VFIX/crates/x/Cargo.toml"
printf '[package]\nversion = "0.1.0"\n"vers\\u0069on" = "9.9.9"\n' > "$VFIX/mvp/tauri/src-tauri/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version escaped duplicate tauri version" 1
printf '[package]\nversion = "0.1.0"\n' > "$VFIX/mvp/tauri/src-tauri/Cargo.toml"
# A sole escaped spelling is the same key and reads as such;
# a literal-string 'vers\u0069on' has no escapes and stays a
# distinct key beside the real version.
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\n"vers\\u0069on" = "0.1.0"\n' > "$VFIX/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version sole escaped version key" 0
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n'\''vers\\u0069on'\'' = "9.9.9"\n' > "$VFIX/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version literal escaped key is distinct" 0
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n' > "$VFIX/Cargo.toml"
# The Inno installer's #ifndef version defaults are carriers
# CI overrides with /D defines: drifted defaults passed every
# check above and only surfaced in a manual ISCC build. A
# commented-out define is not a define and must not count.
mkdir -p "$VFIX/packaging/windows"
write_iss_fixture() {
  printf '; #define KokoVersion "9.9.9"\n#ifndef KokoVersion\n  #define KokoVersion "0.1.0"\n#endif\n#ifndef KokoVersionInfo\n  #define KokoVersionInfo "0.1.0.0"\n#endif\n[Setup]\nAppVersion={#KokoVersion}\nVersionInfoVersion={#KokoVersionInfo}\n' \
    > "$VFIX/packaging/windows/koko.iss"
}
write_iss_fixture
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version installer defaults match" 0
sed -i 's/#define KokoVersion "0.1.0"/#define KokoVersion "9.9.9"/' \
  "$VFIX/packaging/windows/koko.iss"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version installer version default drift" 1
expect_contains "check-version installer drift named" "koko.iss"
write_iss_fixture
sed -i 's/#define KokoVersionInfo "0.1.0.0"/#define KokoVersionInfo "9.9.9.0"/' \
  "$VFIX/packaging/windows/koko.iss"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version installer version-info default drift" 1
# An unguarded define overrides the CI /DKokoVersion value
# with the default, however well the default itself matches;
# so does a define in the #else branch of the guard.
printf '#define KokoVersion "0.1.0"\n#ifndef KokoVersionInfo\n  #define KokoVersionInfo "0.1.0.0"\n#endif\n[Setup]\nAppVersion={#KokoVersion}\nVersionInfoVersion={#KokoVersionInfo}\n' \
  > "$VFIX/packaging/windows/koko.iss"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version installer unguarded define" 1
printf '#ifndef KokoVersion\n  #define KokoVersion "0.1.0"\n#else\n  #define KokoVersion "9.9.9"\n#endif\n#ifndef KokoVersionInfo\n  #define KokoVersionInfo "0.1.0.0"\n#endif\n[Setup]\nAppVersion={#KokoVersion}\nVersionInfoVersion={#KokoVersionInfo}\n' \
  > "$VFIX/packaging/windows/koko.iss"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version installer else-branch define" 1
# A literal AppVersion bypasses both macros; a second
# case-variant define redefines the first in the
# case-insensitive Inno preprocessor.
write_iss_fixture
sed -i 's/AppVersion={#KokoVersion}/AppVersion=9.9.9/' \
  "$VFIX/packaging/windows/koko.iss"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version installer literal AppVersion" 1
write_iss_fixture
printf '#define KOKOVERSION "0.1.0"\n' \
  >> "$VFIX/packaging/windows/koko.iss"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version installer duplicate define" 1
# A directory wearing the carrier name is not absence.
rm "$VFIX/packaging/windows/koko.iss"
mkdir "$VFIX/packaging/windows/koko.iss"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version installer carrier is a directory" 1
rmdir "$VFIX/packaging/windows/koko.iss"
rm -rf "$VFIX/packaging"

echo "== check-exact-warnings =="
make_text "$TMP/log0" "check ok"
printf 'warning[lower-row-lookup]: bounded\n' > "$TMP/log1"
printf 'warning[a]: one\nwarning[b]: two\n' > "$TMP/log2"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log0"
expect_status "0 warnings under ceiling" 0
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log1"
expect_status "1 warning at ceiling" 0
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log2"
expect_status "2 warnings over ceiling" 1
EXACT_WARNING_CEILING=2 run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log2"
expect_status "2 warnings at raised ceiling" 0
EXACT_WARNING_CEILING=0 run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log1"
expect_status "1 warning over zero ceiling" 1
EXACT_WARNING_CEILING=abc run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log2"
expect_nonzero "non-numeric ceiling must not silently pass"
# Beyond shell integer range, [ -gt ] errors and the gate would
# silently pass any warning count.
EXACT_WARNING_CEILING=99999999999999999999999 \
  run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log2"
expect_nonzero "overflowing ceiling must not silently pass"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log1" extra
expect_status "check-exact-warnings extra argument rejected" 2
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/no-such-log"
expect_nonzero "missing logfile"
# Relative logfile resolves against the caller's cwd, not repo root.
cp "$TMP/log1" "$TMP/rel.log"
run bash -c 'cd "$1" && bash "$2/scripts/check-exact-warnings.sh" rel.log' _ "$TMP" "$ROOT"
expect_status "relative logfile from caller cwd" 0
# EXACT_BIN path: failing exact propagates; warning output is gated.
printf '#!/bin/sh\necho boom >&2\nexit 7\n' > "$TMP/exact-fail"
printf '#!/bin/sh\necho "warning[a]: one"\necho "warning[b]: two"\n' > "$TMP/exact-warn"
chmod +x "$TMP/exact-fail" "$TMP/exact-warn"
EXACT_BIN="$TMP/exact-fail" run bash "$ROOT/scripts/check-exact-warnings.sh"
expect_status "exact failure propagates" 7
EXACT_BIN="$TMP/exact-warn" run bash "$ROOT/scripts/check-exact-warnings.sh"
expect_status "exact warnings over ceiling" 1
# ANSI-coloured warnings (log saved from a terminal) still count.
printf '\033[33mwarning[a]: one\033[0m\n\033[33mwarning[b]: two\033[0m\n' \
  > "$TMP/log-ansi"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-ansi"
expect_status "ANSI-coloured warnings counted" 1
# Empty output proves nothing ran: truncated log, or EXACT_BIN
# pointing at a no-op, must not pass with zero warnings.
: > "$TMP/log-empty"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-empty"
expect_status "empty exact log rejected" 1
EXACT_BIN=/bin/true run bash "$ROOT/scripts/check-exact-warnings.sh"
expect_status "no-op EXACT_BIN rejected" 1
# Diagnostic format drift (warning: / indented / BOM) must keep
# counting instead of silently counting zero of a new spelling.
printf 'warning: one\nwarning: two\n' > "$TMP/log-colon"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-colon"
expect_status "warning-colon format counted" 1
printf '  warning[a]: one\n  warning[b]: two\n' > "$TMP/log-indent"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-indent"
expect_status "indented warnings counted" 1
printf '\357\273\277warning[a]: one\nwarning[b]: two\n' > "$TMP/log-bom"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-bom"
expect_status "BOM-prefixed warning counted" 1

# Error diagnostics fail even in logfile mode (no exit status to
# propagate): a saved failed-check log has errors, no warnings,
# and would pass the ceiling by construction.
printf 'error: contract is invalid\n' > "$TMP/log-error"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-error"
expect_status "error-only exact log rejected" 1
expect_contains "exact error named" "reported 1 error"
printf 'warning[a]: one\nerror[b]: two\n' > "$TMP/log-warn-error"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-warn-error"
expect_status "warning+error exact log rejected" 1
# Bracketed / space-before-colon spellings are the same
# diagnostic under format drift; counting zero passes any ceiling.
printf '[warning] one\n[warning] two\n' > "$TMP/log-bracket"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-bracket"
expect_status "bracketed warnings counted" 1
printf 'warning : one\nwarning : two\n' > "$TMP/log-space-colon"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-space-colon"
expect_status "space-colon warnings counted" 1
printf '[error] broken\n' > "$TMP/log-bracket-error"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-bracket-error"
expect_status "bracketed error rejected" 1
# A terminal progress line overwritten by a warning is one
# physical line ("building...\rwarning[a]: ..."); the CR
# segment must count, not hide behind the progress text.
printf 'building...\rwarning[a]: one\nwarning[b]: two\n' > "$TMP/log-cr"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-cr"
expect_status "CR-overwritten warning counted" 1
# An OSC hyperlink sequence prefixing a warning hides it from
# '^warning' exactly like CSI colour did.
printf '\033]8;;http://example.invalid\033\\warning[a]: one\nwarning[b]: two\n' \
  > "$TMP/log-osc"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-osc"
expect_status "OSC-prefixed warning counted" 1
# An explicitly empty ceiling is a caller bug, not the default.
EXACT_WARNING_CEILING= run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log2"
expect_status "empty ceiling rejected" 2
# Set-but-empty EXACT_BIN is a caller bug, not the default
# binary or a broken exact install (exit 127 before).
EXACT_BIN= run bash "$ROOT/scripts/check-exact-warnings.sh"
expect_status "empty EXACT_BIN rejected" 2
expect_contains "empty EXACT_BIN named" "EXACT_BIN is set but empty"

# Tool-prefixed and parenthesized diagnostics are the same
# warnings under format drift; counting zero passes any ceiling.
printf 'app.contract: warning[a]: one\napp.contract: warning[b]: two\n' > "$TMP/log-prefixed"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-prefixed"
expect_status "prefixed warnings counted" 1
printf 'warning(a): one\nwarning(b): two\n' > "$TMP/log-paren"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-paren"
expect_status "parenthesized warnings counted" 1
# Two diagnostics on one physical line counted once under
# grep -c: a compacted/spliced log passed the ceiling.
printf 'warning: a; warning: b\n' > "$TMP/log-same-line"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-same-line"
expect_status "same-line warnings counted" 1
expect_contains "same-line warning count" "warnings: 2"
printf 'warning:warning:\n' > "$TMP/log-adjacent"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-adjacent"
expect_status "adjacent warnings counted" 1
printf '[warning] one [warning] two\n' > "$TMP/log-same-line-bracket"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-same-line-bracket"
expect_status "same-line bracketed warnings counted" 1
printf 'error: a; error: b\n' > "$TMP/log-same-line-error"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-same-line-error"
expect_status "same-line errors counted" 1
expect_contains "same-line error count" "reported 2 error"
# The real exact format carries the word inside its bracketed
# code ("warning[check.warning]"); that is one diagnostic, not
# two, and must pass the ceiling of 1.
printf 'warning[check.warning] finding: reported a warning\npass\n' \
  > "$TMP/log-real-format"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-real-format"
expect_status "real-format single warning within ceiling" 0
expect_contains "real-format warning count" "warnings: 1"
printf 'warning[check.warning] one\nwarning[check.warning] two\n' \
  > "$TMP/log-real-format-two"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-real-format-two"
expect_status "real-format two warnings exceed ceiling" 1
expect_contains "real-format two warning count" "warnings: 2"


# CSI with colon parameters (truecolor SGR), private
# parameters, and single-character Fe escapes prefix a
# warning exactly like plain colour did; the surviving final
# byte hid every such warning from the count.
printf '\033[38:2::255:0:0mwarning: one\033[0m\n\033[38:2::255:0:0mwarning: two\033[0m\n' \
  > "$TMP/log-csi-colon"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-csi-colon"
expect_status "truecolor-CSI warnings counted" 1
printf '\033[>4;2mwarning: one\n\033[?2026hwarning: two\n' \
  > "$TMP/log-csi-private"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-csi-private"
expect_status "private-CSI warnings counted" 1
printf '\033Mwarning: one\n\033Mwarning: two\n' > "$TMP/log-fe"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-fe"
expect_status "Fe-escape warnings counted" 1
# Dash/bang separators, a parenthesized code with no colon,
# summary-only counts, and a fatal line are the same
# diagnostics under format drift; each counted zero before.
printf 'warning - one\nwarning - two\n' > "$TMP/log-dash"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-dash"
expect_status "dash warnings counted" 1
printf 'warning! one\nwarning! two\n' > "$TMP/log-bang"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-bang"
expect_status "bang warnings counted" 1
printf 'warning (E123) one\nwarning (E124) two\n' > "$TMP/log-paren-nocolon"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-paren-nocolon"
expect_status "paren-no-colon warnings counted" 1
printf 'warnings: 5\n' > "$TMP/log-summary"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-summary"
expect_status "summary warnings counted" 1
expect_contains "summary warning count" "warnings: 5"
printf '3 warnings generated\n' > "$TMP/log-summary2"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-summary2"
expect_status "generated-summary warnings counted" 1
printf 'errors: 2\n' > "$TMP/log-error-summary"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-error-summary"
expect_status "summary errors rejected" 1
printf 'fatal: contract is invalid\n' > "$TMP/log-fatal"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-fatal"
expect_status "fatal exact log rejected" 1
# Diagnostics plus their summary must not double-count, and
# hyphenated prose is not a diagnostic.
printf 'warning[a]: one\n1 warning\n' > "$TMP/log-diag-summary"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-diag-summary"
expect_status "diagnostic plus summary not double-counted" 0
printf 'error-prone code checked ok: 0 warnings, 0 errors\n' \
  > "$TMP/log-prose"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-prose"
expect_status "hyphenated prose not a diagnostic" 0
# Critical/crit levels, a panicked: crash line, parenthesized
# levels, en-dash/pipe separators and a dash-separated summary
# are the same diagnostics under format drift; each counted
# zero (or one, for the summary) before.
printf 'critical: contract is invalid\n' > "$TMP/log-critical"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-critical"
expect_status "critical exact log rejected" 1
printf 'crit: contract is invalid\n' > "$TMP/log-crit"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-crit"
expect_status "crit exact log rejected" 1
printf 'thread main panicked: boom\n' > "$TMP/log-panicked"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-panicked"
expect_status "panicked-colon exact log rejected" 1
printf '(warning) one\n{warning} two\n' > "$TMP/log-paren-level"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-paren-level"
expect_status "parenthesized warnings counted" 1
printf 'warning \342\200\223 one\nwarning|two\n' > "$TMP/log-endash-pipe"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-endash-pipe"
expect_status "en-dash/pipe warnings counted" 1
printf 'warnings - 5\n' > "$TMP/log-summary-dash"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-summary-dash"
expect_status "dash-summary warnings counted" 1
expect_contains "dash-summary warning count" "warnings: 5"
# Bidi controls, a variation selector and a combining mark
# split the diagnostic word itself like ZWSP did; six
# differently decorated warnings must count as six.
printf 'warn\342\200\252ing: one\nwarn\357\270\200ing: two\nwarnin\314\201g: three\nwarn\342\200\216ing: four\nwarn\342\201\246ing: five\nwarn\330\234ing: six\n' \
  > "$TMP/log-bidi"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-bidi"
expect_status "bidi/VS/combining warnings counted" 1
expect_contains "bidi/VS/combining warning count" "warnings: 6"

echo "== collect-artifacts =="
mkdir -p "$TMP/collect/src/sub" "$TMP/collect/src/.exact/checkout"
make_file "$TMP/collect/src/sub/koko.exe" 200000 MZ
make_file "$TMP/collect/src/.exact/checkout/framework.exe" 200000 MZ
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows src' _ "$TMP/collect" "$ROOT"
expect_status "collect windows search" 0
expect_file "collect copied exe" "$TMP/collect/dist/windows/koko.exe"
expect_no_file "collect excludes framework checkout" "$TMP/collect/dist/windows/framework.exe"
run bash -c 'cd "$1/dist/windows" && sha256sum -c SHA256SUMS.txt' _ "$TMP/collect"
expect_status "collect checksums verify" 0
# Stale file from an earlier run must not ride along.
make_file "$TMP/collect/dist/windows/stale.exe" 200000 MZ
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows src' _ "$TMP/collect" "$ROOT"
expect_status "collect re-run" 0
expect_no_file "collect drops stale artifact" "$TMP/collect/dist/windows/stale.exe"

mkdir -p "$TMP/collect2/build/assets"
make_file "$TMP/collect2/build/koko.exe" 200000 MZ
make_file "$TMP/collect2/build/runtime.dll" 200000 MZ
make_text "$TMP/collect2/build/assets/app.txt" "asset"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/collect2" "$ROOT"
expect_status "collect explicit artifact" 0
expect_file "collect sidecar dll" "$TMP/collect2/dist/windows/runtime.dll"
expect_file "collect sidecar assets" "$TMP/collect2/dist/windows/assets/app.txt"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/missing.exe' _ "$TMP/collect2" "$ROOT"
expect_status "collect missing explicit artifact" 1
# An exe image renamed .dll (no IMAGE_FILE_DLL) was
# checksummed as the distributable sidecar.
mkdir -p "$TMP/collect-exeimg/build"
make_file "$TMP/collect-exeimg/build/koko.exe" 200000 MZ
cp "$TMP/collect-exeimg/build/koko.exe" \
  "$TMP/collect-exeimg/build/runtime.dll"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/collect-exeimg" "$ROOT"
expect_status "collect exe-image sidecar dll rejected" 1
expect_contains "exe-image sidecar named" "no DLL characteristic"
mkdir -p "$TMP/collect3/empty"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" android empty' _ "$TMP/collect3" "$ROOT"
expect_status "collect nothing found" 1
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" plan9 empty' _ "$TMP/collect3" "$ROOT"
expect_status "collect unknown platform" 2
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows no-such-root' _ "$TMP/collect3" "$ROOT"
expect_status "collect missing search root" 2
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows empty extra1 extra2' _ "$TMP/collect3" "$ROOT"
expect_status "collect extra argument rejected" 2
# Same artifact name in two directories: copying both would
# silently overwrite one and checksum only the survivor.
mkdir -p "$TMP/collect4/a" "$TMP/collect4/b"
make_file "$TMP/collect4/a/koko.exe" 200000 MZ
make_file "$TMP/collect4/b/koko.exe" 210000 MZ
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows .' _ "$TMP/collect4" "$ROOT"
expect_status "collect duplicate basename" 1
expect_contains "collect duplicate named" "duplicate artifact name"
# Explicit artifact must match the platform and be non-empty:
# the extension search it bypasses would never have picked these.
make_file "$TMP/collect4/koko.apk" 200000 PK
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused koko.apk' _ "$TMP/collect4" "$ROOT"
expect_status "collect apk as windows artifact" 1
expect_contains "collect wrong extension named" "does not match windows"
: > "$TMP/collect4/empty.exe"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused empty.exe' _ "$TMP/collect4" "$ROOT"
expect_status "collect empty explicit artifact" 1
# Artifact inside the staging dir would be wiped before copying.
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused dist/windows/koko.exe' _ "$TMP/collect4" "$ROOT"
expect_status "collect artifact inside staging dir" 2
# Same staging dir, other spellings: ./ prefix, absolute path and
# .. segments must not bypass the guard and delete the input.
mkdir -p "$TMP/collect5/dist/windows"
make_file "$TMP/collect5/dist/windows/koko.exe" 200000 MZ
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows ./dist/windows' _ "$TMP/collect5" "$ROOT"
expect_status "collect ./staging search root rejected" 2
expect_file "staging input survives ./ spelling" "$TMP/collect5/dist/windows/koko.exe"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows "$1/dist/windows"' _ "$TMP/collect5" "$ROOT"
expect_status "collect absolute staging search root rejected" 2
expect_file "staging input survives absolute spelling" "$TMP/collect5/dist/windows/koko.exe"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused dist/../dist/windows/koko.exe' _ "$TMP/collect5" "$ROOT"
expect_status "collect .. staging artifact rejected" 2
expect_file "staging input survives .. spelling" "$TMP/collect5/dist/windows/koko.exe"
# Search-found empty artifact: explicit path rejects empty, the
# search must not checksum a stub either.
mkdir -p "$TMP/collect6/src"
: > "$TMP/collect6/src/empty.exe"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows src' _ "$TMP/collect6" "$ROOT"
expect_status "collect search-found empty artifact" 1
expect_contains "collect empty search hit named" "artifact is empty"
# Newline in a search-found name corrupts the checksum listing.
mkdir -p "$TMP/collect7/src"
make_file "$TMP/collect7/src/$(printf 'evil\nname.exe')" 200000 MZ
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows src' _ "$TMP/collect7" "$ROOT"
expect_status "collect newline artifact name" 1
# Uppercase extension: the explicit path accepts KOKO.EXE, the
# search must not be blind to it.
mkdir -p "$TMP/collect8/src"
make_file "$TMP/collect8/src/KOKO.EXE" 200000 MZ
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows src' _ "$TMP/collect8" "$ROOT"
expect_status "collect uppercase extension search" 0
expect_file "collect copied uppercase exe" "$TMP/collect8/dist/windows/KOKO.EXE"
# Case-only duplicate names overwrite each other on Windows.
mkdir -p "$TMP/collect9/a" "$TMP/collect9/b"
make_file "$TMP/collect9/a/Koko.exe" 200000 MZ
make_file "$TMP/collect9/b/koko.exe" 210000 MZ
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows .' _ "$TMP/collect9" "$ROOT"
expect_status "collect case-only duplicate basename" 1
# Broken-symlink / empty / bad-named sidecars used to be skipped
# or checksummed corrupt while the artifact shipped incomplete.
mkdir -p "$TMP/collect10/build"
make_file "$TMP/collect10/build/koko.exe" 200000 MZ
ln -s /nonexistent.dll "$TMP/collect10/build/runtime.dll"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/collect10" "$ROOT"
expect_status "collect broken sidecar symlink" 1
expect_contains "collect broken sidecar named" "broken symlink"
rm "$TMP/collect10/build/runtime.dll"
: > "$TMP/collect10/build/empty.dll"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/collect10" "$ROOT"
expect_status "collect empty sidecar dll" 1
rm "$TMP/collect10/build/empty.dll"
mkdir -p "$TMP/collect10/build/assets"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/collect10" "$ROOT"
expect_status "collect empty sidecar assets dir" 1
make_text "$TMP/collect10/build/assets/$(printf 'a\nb.txt')" "x"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/collect10" "$ROOT"
expect_status "collect newline name inside sidecar" 1
# Artifact symlink outside staging pointing into it: the wipe
# must not delete the target before the copy.
mkdir -p "$TMP/collect11/dist/windows"
make_file "$TMP/collect11/dist/windows/koko.exe" 200000 MZ
ln -s dist/windows/koko.exe "$TMP/collect11/link.exe"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused link.exe' _ "$TMP/collect11" "$ROOT"
expect_status "collect artifact symlink into staging" 2
expect_file "staging target survives symlink spelling" \
  "$TMP/collect11/dist/windows/koko.exe"
# Certutil fallback (no sha256sum on PATH): a garbage hash line
# must fail, not ship a SHA256SUMS that verifies nothing.
mkdir -p "$TMP/collect12/build" "$TMP/fakebin"
make_file "$TMP/collect12/build/koko.exe" 200000 MZ
for tool in /usr/bin/* /bin/*; do
  case "$(basename "$tool")" in
    sha256sum|certutil) ;;
    *) ln -sf "$tool" "$TMP/fakebin/" 2>/dev/null ;;
  esac
done
printf '#!/bin/sh\necho "SHA256 hash of file:"\necho "not-a-hash"\n' \
  > "$TMP/fakebin/certutil"
chmod +x "$TMP/fakebin/certutil"
run bash -c 'cd "$1" && PATH="$2" /bin/bash "$3/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/collect12" "$TMP/fakebin" "$ROOT"
expect_status "collect certutil garbage hash" 1
expect_contains "collect certutil failure named" "certutil gave no SHA-256"
real_hash=$(sha256sum "$TMP/collect12/build/koko.exe" | awk '{print $1}')
printf '#!/bin/sh\necho "SHA256 hash of file:"\necho "%s"\n' "$real_hash" \
  > "$TMP/fakebin/certutil"
chmod +x "$TMP/fakebin/certutil"
run bash -c 'cd "$1" && PATH="$2" /bin/bash "$3/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/collect12" "$TMP/fakebin" "$ROOT"
expect_status "collect certutil valid hash" 0
expect_contains "collect certutil hash recorded" "$real_hash" \
  "$(cat "$TMP/collect12/dist/windows/SHA256SUMS.txt")"

# Search-found artifacts collect their sidecars too: a lone exe
# checksummed as complete ships without its runtime files.
mkdir -p "$TMP/collect13/build/assets"
make_file "$TMP/collect13/build/koko.exe" 200000 MZ
make_file "$TMP/collect13/build/runtime.dll" 200000 MZ
make_text "$TMP/collect13/build/assets/app.txt" "asset"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows build' _ "$TMP/collect13" "$ROOT"
expect_status "collect search with sidecars" 0
expect_file "collect search sidecar dll" \
  "$TMP/collect13/dist/windows/runtime.dll"
expect_file "collect search sidecar assets" \
  "$TMP/collect13/dist/windows/assets/app.txt"
# Same-named sidecars beside two search hits in different dirs
# must not silently overwrite/merge.
mkdir -p "$TMP/collect14/a" "$TMP/collect14/b"
make_file "$TMP/collect14/a/one.exe" 200000 MZ
make_file "$TMP/collect14/b/two.exe" 200000 MZ
make_file "$TMP/collect14/a/runtime.dll" 200000 MZ
make_file "$TMP/collect14/b/runtime.dll" 210000 MZ
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows .' _ "$TMP/collect14" "$ROOT"
expect_status "collect duplicate sidecar name" 1
expect_contains "collect duplicate sidecar named" "duplicate sidecar"
# A symlink inside a sidecar tree is dereferenced and
# checksummed, not copied as a link the sums omit.
mkdir -p "$TMP/collect15/build/assets"
make_file "$TMP/collect15/build/koko.exe" 200000 MZ
make_text "$TMP/collect15/outside.txt" "outside payload"
ln -s "$TMP/collect15/outside.txt" "$TMP/collect15/build/assets/link.txt"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/collect15" "$ROOT"
expect_status "collect sidecar symlink dereferenced" 0
run bash -c '[ -f "$1" ] && [ ! -L "$1" ]' _ \
  "$TMP/collect15/dist/windows/assets/link.txt"
expect_status "collected sidecar link is a real file" 0
sums_verify "collect sidecar symlink" "$TMP/collect15/dist/windows"
# Broken symlink / FIFO inside a sidecar tree: copied as-is
# before, omitted from SHA256SUMS, shipped unchecksummed.
ln -s /nonexistent-xyz "$TMP/collect15/build/assets/broken.txt"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/collect15" "$ROOT"
expect_status "collect broken symlink inside sidecar" 1
expect_contains "collect broken inner symlink named" "broken/special symlink"
rm "$TMP/collect15/build/assets/broken.txt"
mkfifo "$TMP/collect15/build/assets/pipe"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/collect15" "$ROOT"
expect_status "collect fifo inside sidecar" 1
expect_contains "collect fifo sidecar named" "special file"
# Uppercase sidecars: RUNTIME.DLL / Assets beside the exe must
# be collected, not invisible to a case-sensitive glob.
mkdir -p "$TMP/collect16/build/Assets"
make_file "$TMP/collect16/build/KOKO.EXE" 200000 MZ
make_file "$TMP/collect16/build/RUNTIME.DLL" 200000 MZ
make_text "$TMP/collect16/build/Assets/app.txt" "asset"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/KOKO.EXE' _ "$TMP/collect16" "$ROOT"
expect_status "collect uppercase sidecars" 0
expect_file "collect uppercase dll sidecar" \
  "$TMP/collect16/dist/windows/RUNTIME.DLL"
expect_file "collect uppercase assets sidecar" \
  "$TMP/collect16/dist/windows/Assets/app.txt"
# Case-only duplicate sidecars overwrite each other on Windows.
mkdir -p "$TMP/collect17/build"
make_file "$TMP/collect17/build/koko.exe" 200000 MZ
make_file "$TMP/collect17/build/runtime.dll" 200000 MZ
make_file "$TMP/collect17/build/RUNTIME.DLL" 210000 MZ
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/collect17" "$ROOT"
expect_status "collect case-only duplicate sidecar" 1
expect_contains "collect case duplicate sidecar named" "duplicate sidecar"

# Extension is not content: a text file renamed .exe/.apk, or
# a garbage .dll sidecar, was checksummed as the distributable.
mkdir -p "$TMP/collect18/build"
make_text "$TMP/collect18/build/koko.exe" "not an exe, just text padding"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/collect18" "$ROOT"
expect_status "collect garbage exe rejected" 1
expect_contains "collect garbage exe named" "wrong magic"
make_text "$TMP/collect18/build/koko.apk" "not an apk, just text padding"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" android unused build/koko.apk' _ "$TMP/collect18" "$ROOT"
expect_status "collect garbage apk rejected" 1
make_file "$TMP/collect18/build/koko.exe" 200000 MZ
make_text "$TMP/collect18/build/runtime.dll" "not a dll, just text padding"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/collect18" "$ROOT"
expect_status "collect garbage dll sidecar rejected" 1
expect_contains "collect garbage dll named" "wrong magic"
# A stub sidecar dll (valid PE, trivial size) and payload
# nested in a sidecar tree cleared only the magic check: the
# distributable shipped a runtime that cannot load, checksummed.
mkdir -p "$TMP/collect18b/build"
make_file "$TMP/collect18b/build/koko.exe" 200000 MZ
make_file "$TMP/collect18b/build/runtime.dll" 2000 MZ
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/collect18b" "$ROOT"
expect_status "collect stub sidecar dll rejected" 1
expect_contains "collect stub sidecar named" "trivially small"
rm "$TMP/collect18b/build/runtime.dll"
mkdir -p "$TMP/collect18b/build/assets"
make_text "$TMP/collect18b/build/assets/evil.dll" "not a dll"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/collect18b" "$ROOT"
expect_status "collect garbage nested sidecar dll rejected" 1
expect_contains "collect nested garbage named" "wrong magic"
rm "$TMP/collect18b/build/assets/evil.dll"
make_file "$TMP/collect18b/build/assets/helper.exe" 2000 MZ
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/collect18b" "$ROOT"
expect_status "collect stub nested sidecar exe rejected" 1
# A nested assets/SHA256SUMS.txt is payload: excluding it by
# basename shipped it unchecksummed.
mkdir -p "$TMP/collect19/build/assets"
make_file "$TMP/collect19/build/koko.exe" 200000 MZ
make_text "$TMP/collect19/build/assets/SHA256SUMS.txt" "inner payload"
make_text "$TMP/collect19/build/assets/app.txt" "asset"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/collect19" "$ROOT"
expect_status "collect nested sums sidecar" 0
expect_contains "nested sums payload checksummed" \
  "assets/SHA256SUMS.txt" "$(cat "$TMP/collect19/dist/windows/SHA256SUMS.txt")"
sums_verify "collect nested sums" "$TMP/collect19/dist/windows"
# Dotfile sidecars beside two search hits: the duplicate
# check's plain glob missed them and one silently overwrote
# the other in staging.
mkdir -p "$TMP/collect20/a" "$TMP/collect20/b"
make_file "$TMP/collect20/a/one.exe" 200000 MZ
make_file "$TMP/collect20/b/two.exe" 200000 MZ
make_file "$TMP/collect20/a/.runtime.dll" 200000 MZ
make_file "$TMP/collect20/b/.runtime.dll" 210000 MZ
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows .' _ "$TMP/collect20" "$ROOT"
expect_status "collect duplicate dotfile sidecar" 1
expect_contains "collect duplicate dotfile named" "duplicate sidecar"
# Case-only duplicates inside a sidecar tree overwrite each
# other on a Windows extraction.
mkdir -p "$TMP/collect21/build/assets"
make_file "$TMP/collect21/build/koko.exe" 200000 MZ
make_text "$TMP/collect21/build/assets/App.txt" "one"
make_text "$TMP/collect21/build/assets/app.txt" "two"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/collect21" "$ROOT"
expect_status "collect case-duplicate inside sidecar" 1
expect_contains "collect case-duplicate inside named" "case-duplicate"
# Sidecars live beside the real file, not beside a symlink
# to it: collecting through a link shipped the exe alone.
mkdir -p "$TMP/collect22/build" "$TMP/collect22/linkdir"
make_file "$TMP/collect22/build/koko.exe" 200000 MZ
make_file "$TMP/collect22/build/runtime.dll" 200000 MZ
ln -s ../build/koko.exe "$TMP/collect22/linkdir/koko.exe"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused linkdir/koko.exe' _ "$TMP/collect22" "$ROOT"
expect_status "collect through artifact symlink" 0
expect_file "collect symlink target sidecar" \
  "$TMP/collect22/dist/windows/runtime.dll"
# A symlinked artifact in the search tree was invisible to
# find -type f and silently skipped beside a real one.
mkdir -p "$TMP/collect23/src"
make_file "$TMP/collect23/src/real.exe" 200000 MZ
make_file "$TMP/collect23/elsewhere.exe" 200000 MZ
ln -s ../elsewhere.exe "$TMP/collect23/src/linked.exe"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows src' _ "$TMP/collect23" "$ROOT"
expect_status "collect search-found symlink artifact" 1
expect_contains "collect search symlink named" "is a symlink"
# The framework checkout as (or under) the search root, any
# spelling: its own binaries are not the app.
mkdir -p "$TMP/collect24/.exact/checkout"
make_file "$TMP/collect24/.exact/checkout/framework.exe" 200000 MZ
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows .exact/checkout' _ "$TMP/collect24" "$ROOT"
expect_status "collect checkout as search root" 2
expect_contains "collect checkout root named" "framework checkout"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows .exact' _ "$TMP/collect24" "$ROOT"
expect_status "collect checkout under .exact root" 1
expect_no_file "framework exe not collected" \
  "$TMP/collect24/dist/windows/framework.exe"
# An explicit empty search root is a caller bug, not the
# default tree.
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows ""' _ "$TMP/collect24" "$ROOT"
expect_status "collect empty search root rejected" 2

# An explicit empty artifact silently searched the root and
# collected stale bits; MZ/PK stubs and sidecar type mismatches
# checksummed as distributables.
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows src ""' _ "$TMP/collect24" "$ROOT"
expect_status "collect empty artifact rejected" 2
mkdir -p "$TMP/collect25/build"
head -c 5000 /dev/zero > "$TMP/collect25/build/koko.exe"
printf 'MZ' | dd of="$TMP/collect25/build/koko.exe" bs=1 conv=notrunc 2>/dev/null
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/collect25" "$ROOT"
expect_status "collect MZ-only stub exe rejected" 1
expect_contains "collect stub exe named" "no PE signature"
make_file "$TMP/collect25/build/koko.apk" 200000 PK
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" android unused build/koko.apk' _ "$TMP/collect25" "$ROOT"
expect_status "collect zip without manifest entry rejected" 1
expect_contains "collect apk entry named" "AndroidManifest.xml"
# The entry name in stored data (or a comment) is not an
# entry: only the central directory listing it counts.
printf 'AndroidManifest.xml' |
  dd of="$TMP/collect25/build/koko.apk" bs=1 seek=100 conv=notrunc 2>/dev/null
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" android unused build/koko.apk' _ "$TMP/collect25" "$ROOT"
expect_status "collect apk entry-in-data rejected" 1
expect_contains "collect apk entry-in-data named" "central directory"
make_zip "$TMP/collect25/build/koko.apk" 200000 "AndroidManifest.xml"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" android unused build/koko.apk' _ "$TMP/collect25" "$ROOT"
expect_status "collect apk with manifest entry" 0
mkdir -p "$TMP/collect26/build/runtime.dll"
make_file "$TMP/collect26/build/koko.exe" 200000 MZ
make_text "$TMP/collect26/build/runtime.dll/inner.txt" "x"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/collect26" "$ROOT"
expect_status "collect dll directory rejected" 1
expect_contains "collect dll type named" "not a regular file"
rm -rf "$TMP/collect26/build/runtime.dll"
make_text "$TMP/collect26/build/assets" "not a directory"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/collect26" "$ROOT"
expect_status "collect assets file rejected" 1
expect_contains "collect assets type named" "not a directory"
mkdir -p "$TMP/collect27/build"
make_file "$TMP/collect27/build/CON.exe" 200000 MZ
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/CON.exe' _ "$TMP/collect27" "$ROOT"
expect_status "collect reserved artifact name rejected" 1
expect_contains "collect reserved name named" "reserved device name"
# A distributable named only by its extension matched the
# extension pattern and checksummed as the app.
mkdir -p "$TMP/collect28/build"
make_file "$TMP/collect28/build/.exe" 200000 MZ
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/.exe' _ "$TMP/collect28" "$ROOT"
expect_status "collect extension-only artifact name rejected" 1
expect_contains "collect extension-only named" "only an extension"
# MZ + PE signature with no COFF header/sections behind it.
mkdir -p "$TMP/collect29/build"
head -c 5000 /dev/zero > "$TMP/collect29/build/koko.exe"
printf 'MZ' | dd of="$TMP/collect29/build/koko.exe" bs=1 conv=notrunc 2>/dev/null
printf '\100\000\000\000' |
  dd of="$TMP/collect29/build/koko.exe" bs=1 seek=60 conv=notrunc 2>/dev/null
printf 'PE\000\000' |
  dd of="$TMP/collect29/build/koko.exe" bs=1 seek=64 conv=notrunc 2>/dev/null
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/collect29" "$ROOT"
expect_status "collect COFF-less exe rejected" 1
expect_contains "collect COFF-less named" "COFF"


# Non-empty + PE structure still counted a few-KB stub as the
# distributable; the artifact floor is the logic-lib floor.
mkdir -p "$TMP/collect30/build"
make_file "$TMP/collect30/build/koko.exe" 5000 MZ
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/collect30" "$ROOT"
expect_status "collect trivial explicit artifact rejected" 1
expect_contains "collect trivial artifact named" "trivially small"
mkdir -p "$TMP/collect31/src"
make_file "$TMP/collect31/src/koko.exe" 5000 MZ
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows src' _ "$TMP/collect31" "$ROOT"
expect_status "collect trivial search artifact rejected" 1
# Windows-invalid characters (colon = ADS separator) and a
# reserved stem behind a trailing space do not extract under
# the checksummed name.
mkdir -p "$TMP/collect32/build"
make_file "$TMP/collect32/build/a:b.exe" 200000 MZ
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused "build/a:b.exe"' _ "$TMP/collect32" "$ROOT"
expect_status "collect colon artifact name rejected" 1
expect_contains "collect colon name named" "Windows-invalid"
mkdir -p "$TMP/collect33/build"
make_file "$TMP/collect33/build/CON .exe" 200000 MZ
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused "build/CON .exe"' _ "$TMP/collect33" "$ROOT"
expect_status "collect reserved-stem artifact name rejected" 1
# An apk whose manifest entry is empty is a forged container,
# however real the central directory looks.
mkdir -p "$TMP/collect34/build"
python3 - "$TMP/collect34/build/koko.apk" <<'PYEOF2'
import sys, zipfile
with zipfile.ZipFile(sys.argv[1], "w", zipfile.ZIP_STORED) as z:
    z.writestr("AndroidManifest.xml", b"")
    z.writestr("pad.bin", b"\0" * 200000)
PYEOF2
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" android build' _ "$TMP/collect34" "$ROOT"
expect_status "collect apk with empty manifest rejected" 1
expect_contains "collect empty-manifest apk named" "AndroidManifest.xml"

echo "== measure-idle =="
# A fresh sleeper can transiently sit in D state on a loaded CI
# runner; measure-idle rightly refuses that sample, so retry with a
# fresh sleeper a few times before judging the idle path.
sleeper=""
for _idle_try in 1 2 3; do
  sleep 5 &
  sleeper=$!
  run bash "$ROOT/scripts/release/measure-idle.sh" "$sleeper" 1 50
  case "$OUT" in
    *"already in state D"*)
      kill "$sleeper" 2>/dev/null
      wait "$sleeper" 2>/dev/null
      sleeper=""
      ;;
    *) break ;;
  esac
done
expect_status "idle sleeper under budget" 0
expect_contains "idle report" "idle CPU"
bash -c 'while :; do :; done' &
busy=$!
run bash "$ROOT/scripts/release/measure-idle.sh" "$busy" 1 1
expect_nonzero "busy loop over budget"
kill "$sleeper" "$busy" 2>/dev/null
wait "$sleeper" "$busy" 2>/dev/null
run bash "$ROOT/scripts/release/measure-idle.sh" 999999 1 1
expect_nonzero "nonexistent pid"
run bash "$ROOT/scripts/release/measure-idle.sh" $$ 0 1
expect_nonzero "zero-second window rejected"
run bash "$ROOT/scripts/release/measure-idle.sh" $$ abc 1
expect_nonzero "non-numeric seconds rejected"
# Malformed numbers must not be silently truncated by awk/sleep
# into a different window/budget than the one asked for.
run bash "$ROOT/scripts/release/measure-idle.sh" $$ 1.2.3 1
expect_status "seconds with two dots rejected" 2
run bash "$ROOT/scripts/release/measure-idle.sh" $$ 0.00 1
expect_status "zero window 0.00 rejected" 2
run bash "$ROOT/scripts/release/measure-idle.sh" $$ 1 1.2.3
expect_status "budget with two dots rejected" 2
run bash "$ROOT/scripts/release/measure-idle.sh" $$ 1 .
expect_status "bare-dot budget rejected" 2
# Explicit empty window/budget is a caller bug, not a request
# for the 30 s / 1% defaults.
run bash "$ROOT/scripts/release/measure-idle.sh" $$ "" 1
expect_status "empty seconds rejected" 2
run bash "$ROOT/scripts/release/measure-idle.sh" $$ 1 ""
expect_status "empty budget rejected" 2
run bash "$ROOT/scripts/release/measure-idle.sh" 0 1 1
expect_status "pid 0 rejected" 2
run bash "$ROOT/scripts/release/measure-idle.sh" $$ 1 1 extra
expect_status "measure-idle extra argument rejected" 2
# Process dying mid-window is a clear failure, not a pass/crash.
sleep 0.2 &
shortlived=$!
run bash "$ROOT/scripts/release/measure-idle.sh" "$shortlived" 1 50
expect_status "process exits mid-window" 1
expect_contains "mid-window exit named" "exited during"
run bash "$ROOT/scripts/release/measure-idle.sh" 007 1 1
expect_status "leading-zero pid rejected" 2
# Deterministic /proc fixtures via KOKO_PROC_ROOT: exact tick
# deltas, comm with spaces/parens, pid reuse, RSS reporting.
# stat fields after comm: state ppid pgrp session tty tpgid
# flags minflt cminflt majflt cmajflt utime stime cutime
# cstime priority nice threads itreal starttime.
procfix="$TMP/procfix"
mkdir -p "$procfix/4242"
write_stat() { # <utime> <starttime> [state]
  printf '4242 (my (weird) proc) %s 1 4242 4242 0 -1 4194304 100 0 0 0 %s 0 0 0 20 0 1 0 %s 1000000 100\n' \
    "${3:-S}" "$1" "$2" > "$procfix/4242/stat"
}
printf 'Name:\tkoko\nVmRSS:\t   51200 kB\n' > "$procfix/4242/status"
write_stat 100 555
run env KOKO_PROC_ROOT="$procfix" \
  bash "$ROOT/scripts/release/measure-idle.sh" 4242 0.2 0
expect_status "fixture zero delta passes zero budget" 0
expect_contains "fixture zero percent" "0.000%"
expect_contains "fixture RSS reported" "RSS: 50.0 MB -> 50.0 MB"
# Five CPU-seconds of ticks inside a ~1 s window is ~500% of
# one core however the host jitters; budget 50 must fail.
hz=$(getconf CLK_TCK)
write_stat 100 555
( sleep 0.3; write_stat $((100 + hz * 5)) 555 ) &
run env KOKO_PROC_ROOT="$procfix" \
  bash "$ROOT/scripts/release/measure-idle.sh" 4242 1 50
expect_status "fixture tick delta over budget" 1
expect_contains "over-budget report still printed" "idle CPU"
wait
# Same pid, new starttime, plausible ticks: a different process
# instance; must fail as reuse, not report its CPU as idle.
write_stat 100 555
( sleep 0.3; write_stat 100 999 ) &
run env KOKO_PROC_ROOT="$procfix" \
  bash "$ROOT/scripts/release/measure-idle.sh" 4242 1 50
expect_status "pid reuse mid-window" 1
expect_contains "pid reuse named" "reused during"
wait
write_stat 500 555
( sleep 0.3; write_stat 100 555 ) &
run env KOKO_PROC_ROOT="$procfix" \
  bash "$ROOT/scripts/release/measure-idle.sh" 4242 1 50
expect_status "tick counter backwards" 1
expect_contains "backwards ticks named" "went backwards"
wait
# No VmRSS (kernel-thread shape): RSS degrades to n/a, the CPU
# measurement still stands.
printf 'Name:\tkthread\n' > "$procfix/4242/status"
write_stat 100 555
run env KOKO_PROC_ROOT="$procfix" \
  bash "$ROOT/scripts/release/measure-idle.sh" 4242 0.2 50
expect_status "missing RSS still measures CPU" 0
expect_contains "missing RSS is n/a" "RSS: n/a"
# Malformed VmRSS must degrade to n/a, not print as 0.0 MB.
printf 'Name:\tkoko\nVmRSS:\tgarbage kB\n' > "$procfix/4242/status"
write_stat 100 555
run env KOKO_PROC_ROOT="$procfix" \
  bash "$ROOT/scripts/release/measure-idle.sh" 4242 0.2 50
expect_status "malformed RSS still measures CPU" 0
expect_contains "malformed RSS is n/a" "RSS: n/a"
# Zombie/stopped processes burn no CPU by construction; a
# 0.000% pass from one proves nothing and must be refused.
write_stat 100 555 Z
run env KOKO_PROC_ROOT="$procfix" \
  bash "$ROOT/scripts/release/measure-idle.sh" 4242 0.2 50
expect_status "zombie process refused" 1
expect_contains "zombie named" "dead/zombie"
write_stat 100 555 T
run env KOKO_PROC_ROOT="$procfix" \
  bash "$ROOT/scripts/release/measure-idle.sh" 4242 0.2 50
expect_status "stopped process refused" 1
expect_contains "stopped named" "stopped"
write_stat 100 555 I
run env KOKO_PROC_ROOT="$procfix" \
  bash "$ROOT/scripts/release/measure-idle.sh" 4242 0.2 50
expect_status "idle kernel thread refused" 1
# D state (uninterruptible sleep) burns no CPU by construction;
# a hung-on-I/O app must not pass as idle.
write_stat 100 555 D
run env KOKO_PROC_ROOT="$procfix" \
  bash "$ROOT/scripts/release/measure-idle.sh" 4242 0.2 50
expect_status "D-state process refused" 1
expect_contains "D state named" "uninterruptible"
# Unknown/kernel states (W paging, P parked) burn no CPU by
# construction like I; only R/S is a measurable live process.
write_stat 100 555 W
run env KOKO_PROC_ROOT="$procfix" \
  bash "$ROOT/scripts/release/measure-idle.sh" 4242 0.2 50
expect_status "W-state process refused" 1
expect_contains "W state named" "not running/sleeping"
# Elapsed window comes from monotonic /proc/uptime when present,
# not the wall clock (an NTP step forward would dilute the %).
printf '1000.00 900.00\n' > "$procfix/uptime"
write_stat 100 555 S
( sleep 0.3; printf '1002.00 900.00\n' > "$procfix/uptime" ) &
run env KOKO_PROC_ROOT="$procfix" \
  bash "$ROOT/scripts/release/measure-idle.sh" 4242 1 50
expect_status "monotonic uptime window measures" 0
expect_contains "elapsed from uptime" "over 2.00s"
wait
rm -f "$procfix/uptime"
# Stopping mid-window is refused at the end sample too.
write_stat 100 555 S
( sleep 0.3; write_stat 100 555 T ) &
run env KOKO_PROC_ROOT="$procfix" \
  bash "$ROOT/scripts/release/measure-idle.sh" 4242 1 50
expect_status "stopped mid-window refused" 1
wait
# Tick quantization: at 100 Hz a 0.2 s window resolves 5% per
# tick, coarser than half a 1% budget; warn instead of letting
# the pass/fail read as precise. (On a higher-Hz host the
# warning threshold scales; assert only when it must fire.)
write_stat 100 555 S
run env KOKO_PROC_ROOT="$procfix" \
  bash "$ROOT/scripts/release/measure-idle.sh" 4242 0.2 1
expect_status "short window still measures" 0
if [ "$hz" -le 250 ]; then
  expect_contains "quantization warning" "one clock tick"
fi
# The documented 30 s / 1% shape resolves fine; a 2 s fixture
# window at 100 Hz resolves 0.5% per tick, half the budget
# exactly, so no warning. Skip on low-Hz hosts where it fires.
if [ "$hz" -ge 100 ]; then
  write_stat 100 555 S
  run env KOKO_PROC_ROOT="$procfix" \
    bash "$ROOT/scripts/release/measure-idle.sh" 4242 2 1
  expect_status "resolving window measures" 0
  case "$OUT" in
    *"one clock tick"*) bad "no quantization warning when window resolves" ;;
    *) ok ;;
  esac
fi

# Set-but-empty proc root silently measured the real /proc.
run env KOKO_PROC_ROOT= bash "$ROOT/scripts/release/measure-idle.sh" 4242 1 1
expect_status "empty KOKO_PROC_ROOT rejected" 2

echo "== perf medians =="
# Calibrated ceilings over perf_gate stdout. Fixture medians
# are the worst recorded CI run (50530644289), so this also
# pins that the ceilings clear real CI numbers.
perf_log="$TMP/perf-gate.log"
cat > "$perf_log" <<'PERFLOG'
fixture: 1500 entries, 1500 blocks (500 turns, 1000 messages)
snapshot fold (1000 messages): median 0.258 ms, budget 50.000 ms, PASS
group_turns (all blocks): median 0.255 ms, budget 8.333 ms, PASS
scroll window derive (80 blocks): median 0.013 ms, budget 8.333 ms, PASS
build_rows (all blocks, live announce): median 1.454 ms, budget 8.333 ms, PASS
prepend 40-turn page: median 1.322 ms, budget 8.333 ms, PASS
perf gate: PASS
PERFLOG
run bash "$ROOT/scripts/release/check-perf-medians.sh" "$perf_log"
expect_status "perf medians worst CI run passes" 0
expect_contains "perf medians ok line" "perf medians: OK"
run bash -c 'bash "$1" < "$2"' _ \
  "$ROOT/scripts/release/check-perf-medians.sh" "$perf_log"
expect_status "perf medians stdin passes" 0
# Over a calibrated ceiling but under the half-frame budget:
# exactly the regression the ceilings exist to catch.
sed 's/median 1.454/median 6.000/' "$perf_log" > "$TMP/perf-over.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" "$TMP/perf-over.log"
expect_status "median over ceiling caught" 1
expect_contains "over-ceiling measurement named" "build_rows"
# Truncated log: missing measurements and no PASS line.
head -4 "$perf_log" > "$TMP/perf-truncated.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" "$TMP/perf-truncated.log"
expect_status "truncated perf log caught" 1
expect_contains "missing measurement named" "missing measurement"
# Duplicate measurement line cannot stand in for a missing one.
sed 's/^prepend 40-turn page.*/group_turns (all blocks): median 0.255 ms, budget 8.333 ms, PASS/' \
  "$perf_log" > "$TMP/perf-dup.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" "$TMP/perf-dup.log"
expect_status "duplicate measurement caught" 1
expect_contains "duplicate named" "duplicate measurement"
# A measurement nobody calibrated fails instead of riding free.
sed 's/^perf gate: PASS/new_thing (all blocks): median 0.100 ms, budget 8.333 ms, PASS\nperf gate: PASS/' \
  "$perf_log" > "$TMP/perf-unknown.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" "$TMP/perf-unknown.log"
expect_status "uncalibrated measurement caught" 1
expect_contains "uncalibrated named" "no ceiling calibrated"
# perf_gate FAIL verdict fails even with medians present.
sed -e 's/budget 8.333 ms, PASS$/budget 8.333 ms, FAIL/' \
  -e 's/^perf gate: PASS/perf gate: FAIL/' \
  "$perf_log" > "$TMP/perf-fail.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" "$TMP/perf-fail.log"
expect_status "perf gate FAIL caught" 1
run bash "$ROOT/scripts/release/check-perf-medians.sh" "$TMP/no-such.log"
expect_status "unreadable perf log rejected" 2
run bash "$ROOT/scripts/release/check-perf-medians.sh" "$perf_log" extra
expect_status "perf medians extra argument rejected" 2
run bash "$ROOT/scripts/release/check-perf-medians.sh" "$TMP"
expect_status "perf medians directory input rejected" 2
# All-zero medians pass every ceiling by construction; at the
# printed precision that is a broken timer/fixture, not speed.
sed -E 's/median [0-9.]+/median 0.000/' "$perf_log" > "$TMP/perf-zero.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" "$TMP/perf-zero.log"
expect_status "zero medians rejected" 1
expect_contains "zero median named" "median is zero"
# A CRLF log (saved on Windows) still parses.
sed 's/$/\r/' "$perf_log" > "$TMP/perf-crlf.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" "$TMP/perf-crlf.log"
expect_status "CRLF perf log passes" 0

# Zero with extra print precision is the same broken timer.
sed -E 's/median [0-9.]+/median 0.0000/' "$perf_log" > "$TMP/perf-zero4.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" "$TMP/perf-zero4.log"
expect_status "zero medians at 4 decimals rejected" 1
# A loosened budget column claiming PASS must not ride the
# ceilings: budgets are canonical per measurement.
sed 's/budget 8.333/budget 999.000/g' "$perf_log" > "$TMP/perf-budget.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" "$TMP/perf-budget.log"
expect_status "loosened budget column caught" 1
expect_contains "loosened budget column named" "!= canonical"
# An explicit empty path is a caller bug, not a stdin request.
run bash "$ROOT/scripts/release/check-perf-medians.sh" ""
expect_status "empty perf log path rejected" 2

# A spliced log (PASS first, medians after) or a second PASS
# line is not one perf_gate run's evidence.
{ echo "perf gate: PASS"; cat "$perf_log"; } > "$TMP/perf-spliced.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" "$TMP/perf-spliced.log"
expect_status "perf medians spliced PASS caught" 1
{ cat "$perf_log"; echo "perf gate: PASS"; } > "$TMP/perf-two-pass.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" "$TMP/perf-two-pass.log"
expect_status "perf medians duplicate PASS caught" 1
# A measurement in a drifted format (median=999ms) was skipped
# silently, narrowing what a green gate means; a verdict line
# in a drifted spelling likewise.
{ cat "$perf_log"; } > "$TMP/perf-drift.log"
sed -i 's/^perf gate: PASS/new_thing (all blocks): median=999.000ms PASS\nperf gate: PASS/' \
  "$TMP/perf-drift.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" "$TMP/perf-drift.log"
expect_status "perf medians drifted measurement format caught" 1
expect_contains "drifted measurement named" "unparseable median line"
sed 's/^perf gate: PASS/perf gate: PASS (with warnings)/' \
  "$perf_log" > "$TMP/perf-verdict-drift.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" \
  "$TMP/perf-verdict-drift.log"
expect_status "perf medians drifted verdict caught" 1
expect_contains "drifted verdict named" "unparseable verdict line"


# Case drift is still drift: an extra 'Median' measurement and
# a 'PERF GATE: FAIL' line were ignored outright, so a spliced
# log carrying both passed on the canonical lines.
sed 's/^perf gate: PASS/new_thing: Median 99.000 ms, budget 8.333 ms, FAIL\nperf gate: PASS/' \
  "$perf_log" > "$TMP/perf-capital-median.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" \
  "$TMP/perf-capital-median.log"
expect_status "perf medians capital-Median measurement caught" 1
sed 's/^perf gate: PASS/PERF GATE: FAIL\nperf gate: PASS/' \
  "$perf_log" > "$TMP/perf-capital-verdict.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" \
  "$TMP/perf-capital-verdict.log"
expect_status "perf medians capital verdict caught" 1
# perf_gate prints exactly three decimals; a sub-precision
# median slipped under the zero check claiming a resolution
# the print never had.
sed 's/median 0.258/median 0.0001/' "$perf_log" > "$TMP/perf-4dp.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" "$TMP/perf-4dp.log"
expect_status "perf medians 4-decimal median caught" 1
# An indented verdict spliced beside the canonical PASS was
# ignored outright; leading whitespace is drift, not silence.
sed 's/^perf gate: PASS/  perf gate: FAIL\nperf gate: PASS/' \
  "$perf_log" > "$TMP/perf-indented-fail.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" \
  "$TMP/perf-indented-fail.log"
expect_status "perf medians indented FAIL caught" 1
expect_contains "indented verdict named" "unparseable verdict line"
sed 's/^perf gate: PASS/\tperf gate: PASS/' \
  "$perf_log" > "$TMP/perf-indented-pass.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" \
  "$TMP/perf-indented-pass.log"
expect_status "perf medians indented PASS caught" 1
# Standalone/labelled verdict spellings beyond bare FAIL/FAILED
# spliced beside the canonical PASS were ignored outright.
for perf_extra in 'FAILURE' 'FAIL: 2 measurements' '[FAIL]' \
  'perf gate FAILED' 'result: FAIL'; do
  { cat "$perf_log"; echo "$perf_extra"; } > "$TMP/perf-extra-verdict.log"
  run bash "$ROOT/scripts/release/check-perf-medians.sh" \
    "$TMP/perf-extra-verdict.log"
  expect_status "perf medians extra verdict caught: $perf_extra" 1
done
# The fixture line was ignored outright: a log from a shrunk
# fixture kept every label/budget and passed on medians that
# measured a smaller thing, and missing/duplicate/case-drifted
# fixture lines passed the same way. Exactly one canonical
# line, before the measurements.
sed '1s/1500 entries, 1500 blocks (500 turns, 1000 messages)/3 entries, 3 blocks (1 turns, 2 messages)/' \
  "$perf_log" > "$TMP/perf-shrunk-fixture.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" \
  "$TMP/perf-shrunk-fixture.log"
expect_status "perf medians shrunk fixture caught" 1
expect_contains "shrunk fixture named" "unparseable fixture line"
tail -n +2 "$perf_log" > "$TMP/perf-no-fixture.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" \
  "$TMP/perf-no-fixture.log"
expect_status "perf medians missing fixture caught" 1
expect_contains "missing fixture named" "no fixture line"
{ cat "$perf_log"; head -1 "$perf_log"; } \
  > "$TMP/perf-dup-fixture.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" \
  "$TMP/perf-dup-fixture.log"
expect_status "perf medians duplicate fixture caught" 1
expect_contains "duplicate fixture named" "duplicate fixture line"
{ sed -n '2,6p' "$perf_log"; sed -n '1p' "$perf_log"; \
  sed -n '7p' "$perf_log"; } > "$TMP/perf-late-fixture.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" \
  "$TMP/perf-late-fixture.log"
expect_status "perf medians late fixture caught" 1
expect_contains "late fixture named" "fixture line after measurements"
for perf_fixture in \
  'Fixture: 1500 entries, 1500 blocks (500 turns, 1000 messages)' \
  'fixture: 1,500 entries, 1,500 blocks (500 turns, 1,000 messages)' \
  ' fixture: 1500 entries, 1500 blocks (500 turns, 1000 messages)'; do
  { echo "$perf_fixture"; tail -n +2 "$perf_log"; } \
    > "$TMP/perf-drift-fixture.log"
  run bash "$ROOT/scripts/release/check-perf-medians.sh" \
    "$TMP/perf-drift-fixture.log"
  expect_status "perf medians drifted fixture caught: $perf_fixture" 1
done
# The counts with the word fixture dropped, spliced beside
# the canonical line, are the same second-run evidence.
{ cat "$perf_log"; \
  echo '3 entries, 3 blocks (1 turns, 2 messages)'; } \
  > "$TMP/perf-counts-only.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" \
  "$TMP/perf-counts-only.log"
expect_status "perf medians counts-only line caught" 1
expect_contains "counts-only line named" "unparseable fixture line"

echo "== perf coverage =="
# Code/doc/CI must agree on what the perf gate measures; the
# real repo passes, each single-sided removal fails.
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$ROOT"
expect_status "perf coverage real repo" 0
expect_contains "perf coverage ok line" "perf coverage: OK"
covfix="$TMP/covfix"
mkdir -p "$covfix/crates/koko-core/examples" "$covfix/docs" \
  "$covfix/.github/workflows" "$covfix/scripts/release"
cp "$ROOT/crates/koko-core/examples/perf_gate.rs" \
  "$covfix/crates/koko-core/examples/"
cp "$ROOT/docs/release-perf-gate.md" "$covfix/docs/"
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
cp "$ROOT/scripts/release/measure-idle.sh" "$covfix/scripts/release/"
cp "$ROOT/scripts/release/check-perf-medians.sh" "$covfix/scripts/release/"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage fixture copy" 0
sed -i '/build_rows (all blocks, live announce)/d' \
  "$covfix/crates/koko-core/examples/perf_gate.rs"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "dropped measurement caught" 1
expect_contains "dropped measurement named" "build_rows"
cp "$ROOT/crates/koko-core/examples/perf_gate.rs" \
  "$covfix/crates/koko-core/examples/"
sed -i 's/from_micros(8_333)/from_micros(16_667)/' \
  "$covfix/crates/koko-core/examples/perf_gate.rs"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "loosened budget caught" 1
expect_contains "loosened budget named" "per-frame budget"
cp "$ROOT/crates/koko-core/examples/perf_gate.rs" \
  "$covfix/crates/koko-core/examples/"
sed -i '/--example perf_gate/d' "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "dropped CI perf step caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i '/check-perf-medians/d' "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "dropped CI medians step caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i '/not run in CI/d' "$covfix/docs/release-perf-gate.md"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "dropped honesty marker caught" 1
cp "$ROOT/docs/release-perf-gate.md" "$covfix/docs/"
# Shrinking the fixture/repetitions keeps labels and budgets
# while measuring less; both constants are guarded.
sed -i 's/const REPS: usize = 51/const REPS: usize = 3/' \
  "$covfix/crates/koko-core/examples/perf_gate.rs"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "shrunk repetition count caught" 1
cp "$ROOT/crates/koko-core/examples/perf_gate.rs" \
  "$covfix/crates/koko-core/examples/"
sed -i 's/const TURNS: i64 = 500/const TURNS: i64 = 50/' \
  "$covfix/crates/koko-core/examples/perf_gate.rs"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "shrunk fixture caught" 1
cp "$ROOT/crates/koko-core/examples/perf_gate.rs" \
  "$covfix/crates/koko-core/examples/"
# Dropping the log-side fixture gate (medians no longer
# requires the canonical counts line) reopens the shrunk-
# fixture log pass while the source constants still grep.
sed -i 's/1500 entries, 1500 blocks/3 entries, 3 blocks/' \
  "$covfix/scripts/release/check-perf-medians.sh"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "dropped medians fixture gate caught" 1
expect_contains "dropped fixture gate named" "fixture gate"
cp "$ROOT/scripts/release/check-perf-medians.sh" \
  "$covfix/scripts/release/"
# Swapping one per-frame measurement onto the 50 ms fold
# budget loosens it while both constants stay in place.
sed -i 's/group_turns (all blocks)", FRAME_BUDGET/group_turns (all blocks)", FOLD_BUDGET/' \
  "$covfix/crates/koko-core/examples/perf_gate.rs"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "budget swap caught" 1
expect_contains "budget swap named" "budget uses changed"
cp "$ROOT/crates/koko-core/examples/perf_gate.rs" \
  "$covfix/crates/koko-core/examples/"
# Neutralizing the perf job keeps the step text but un-gates it.
sed -i '/^    name: Perf gate/a\    continue-on-error: true' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "continue-on-error perf job caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
# Wiring value_gate into CI while the doc calls it manual-only
# makes the honesty marker a false claim.
printf '\n# cargo run --release -p koko-data --example value_gate\n' \
  >> "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "value_gate in CI vs doc caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
# Loosening a calibrated ceiling without the doc's recorded
# basis changing in the same commit.
sed -i 's/|0.80/|8.00/g' "$covfix/scripts/release/check-perf-medians.sh"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "loosened ceiling caught" 1
expect_contains "loosened ceiling named" "ceiling"
cp "$ROOT/scripts/release/check-perf-medians.sh" "$covfix/scripts/release/"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage fixture restored" 0
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix" extra
expect_status "perf coverage extra argument rejected" 2
# Commenting out the CI step keeps the command text; it must not
# count as CI running the gate.
sed -i 's|run: cargo run --release -p koko-core --example perf_gate|run: # cargo run --release -p koko-core --example perf_gate|' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "commented-out CI perf step caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
# A false if: at step level disables the gate with step text intact.
sed -i '/check-perf-medians/i\        if: ${{ false }}' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "step-level if false caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
# Commenting out a budget constant keeps its text in the file.
sed -i 's|.*Duration::from_micros(8_333).*|// Duration::from_micros(8_333)|' \
  "$covfix/crates/koko-core/examples/perf_gate.rs"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "commented-out budget constant caught" 1
cp "$ROOT/crates/koko-core/examples/perf_gate.rs" \
  "$covfix/crates/koko-core/examples/"

# Trailing comment carrying the guarded text while the code
# beside it shrank is commenting-out by another spelling.
sed -i 's/const TURNS: i64 = 500;/const TURNS: i64 = 50; \/\/ const TURNS: i64 = 500;/' \
  "$covfix/crates/koko-core/examples/perf_gate.rs"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "trailing-comment fixture constant caught" 1
cp "$ROOT/crates/koko-core/examples/perf_gate.rs" \
  "$covfix/crates/koko-core/examples/"
# Doc ceiling drift by substring: 0.80 -> 10.80 still contains
# the ceiling text; the token must match whole.
sed -i 's/0\.80/10.80/g' "$covfix/docs/release-perf-gate.md"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "doc ceiling substring drift caught" 1
cp "$ROOT/docs/release-perf-gate.md" "$covfix/docs/"
# Renaming the ceilings assignment must not skip the doc
# cross-check and report OK with zero ceilings extracted.
sed -i 's/^ceilings=/ceilings_x=/' \
  "$covfix/scripts/release/check-perf-medians.sh"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "renamed ceilings assignment caught" 1
expect_contains "extracted ceilings named" "extracted 0 ceilings"
cp "$ROOT/scripts/release/check-perf-medians.sh" "$covfix/scripts/release/"
# Quoted continue-on-error and falsy if: 0 neutralize the job
# exactly like the bare spellings.
sed -i "/^    name: Perf gate/a\\    continue-on-error: 'true'" \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "quoted continue-on-error caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i "/^    name: Perf gate/a\\    if: 0" \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "if zero perf job caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage fixture restored after round" 0
# Expression neutralizations with no false/true literal to grep:
# if: !true disables the job, continue-on-error: 1 == 1 un-gates
# it; a literal continue-on-error: false is inert and passes.
sed -i '/^    name: Perf gate/a\    if: ${{ !true }}' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "if not-true perf job caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i '/^    name: Perf gate/a\    continue-on-error: ${{ 1 == 1 }}' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "continue-on-error expression caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i '/^    name: Perf gate/a\    continue-on-error: false' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "continue-on-error false is inert" 0
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
# Echoing the command keeps every guarded character while
# running nothing: the step must be exactly the command.
sed -i 's|run: cargo run --release -p koko-core --example perf_gate > perf-gate.log|run: echo cargo run --release -p koko-core --example perf_gate > perf-gate.log|' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "echo-neutralized CI perf step caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
# The guarded constant inside a string literal beside shrunken
# code is a trailing comment by another spelling.
sed -i 's/const TURNS: i64 = 500;/const TURNS: i64 = 50; const _S: \&str = "const TURNS: i64 = 500;";/' \
  "$covfix/crates/koko-core/examples/perf_gate.rs"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "string-literal fixture constant caught" 1
cp "$ROOT/crates/koko-core/examples/perf_gate.rs" \
  "$covfix/crates/koko-core/examples/"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage fixture restored after echo round" 0

# An explicit empty root guarded the real repo; a literal-
# comparison if: disables the job with no falsy literal; a
# reassigned idle window / ceilings variable shrinks the gate
# while the guarded default line still greps.
run bash "$ROOT/scripts/release/check-perf-coverage.sh" ""
expect_status "perf coverage empty root rejected" 2
sed -i '/^    name: Perf gate/a\    if: ${{ 1 == 2 }}' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "literal-comparison if perf job caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
printf '\nseconds=5\n' >> "$covfix/scripts/release/measure-idle.sh"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "reassigned idle window caught" 1
expect_contains "reassigned idle named" "seconds assigned 2 times"
cp "$ROOT/scripts/release/measure-idle.sh" "$covfix/scripts/release/"
printf "\nceilings='snapshot fold (1000 messages)|99.00|50.000'\n" \
  >> "$covfix/scripts/release/check-perf-medians.sh"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "reassigned ceilings caught" 1
expect_contains "reassigned ceilings named" "ceilings assigned 2 times"
cp "$ROOT/scripts/release/check-perf-medians.sh" "$covfix/scripts/release/"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage fixture restored after structural round" 0
# YAML keys may be quoted, spaced before the colon, or a list
# item's first key; the bare-key greps missed all three while
# the gate was disabled.
sed -i '/^    name: Perf gate/a\    "if" : false' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "quoted spaced if perf job caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i '/^    name: Perf gate/a\    continue-on-error : true' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "spaced continue-on-error caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i 's/^      - name: Perf gate$/      - if: false\n        name: Perf gate/' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "list-item if perf step caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
# A let shadow shrinks the fixture while the guarded const
# still greps.
printf '\nfn shadow() { let TURNS: i64 = 5; }\n' \
  >> "$covfix/crates/koko-core/examples/perf_gate.rs"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "let-shadowed fixture constant caught" 1
expect_contains "let shadow named" "TURNS declared 2 times"
cp "$ROOT/crates/koko-core/examples/perf_gate.rs" \
  "$covfix/crates/koko-core/examples/"
# Indented/append reassignments shrink the idle window while
# the guarded default line still greps.
printf '\nif true; then\n  seconds=5\nfi\n' \
  >> "$covfix/scripts/release/measure-idle.sh"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "indented idle reassignment caught" 1
cp "$ROOT/scripts/release/measure-idle.sh" "$covfix/scripts/release/"
printf '\nceilings+=|x|99.00|50.000\n' \
  >> "$covfix/scripts/release/check-perf-medians.sh"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "append ceilings reassignment caught" 1
cp "$ROOT/scripts/release/check-perf-medians.sh" "$covfix/scripts/release/"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage fixture restored after yaml round" 0


# Dropping the pull_request trigger keeps every job/step text
# while the gate never runs on the changes it gates.
sed -i '/^  pull_request:/d' "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "dropped pull_request trigger caught" 1
expect_contains "dropped trigger named" "pull_request trigger"
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
# A strategy/matrix can shrink to zero jobs and an environment
# can hold the job for approval; both keep the step text.
sed -i '/^    name: Perf gate/a\    strategy:\n      matrix:\n        include: []' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "empty-matrix perf job caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i '/^    name: Perf gate/a\    environment: production' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "environment-gated perf job caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
# A let shadow needs no type annotation to shrink the fixture.
printf '\nfn shadow2() { let TURNS = 5; }\n' \
  >> "$covfix/crates/koko-core/examples/perf_gate.rs"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "untyped let-shadowed fixture constant caught" 1
cp "$ROOT/crates/koko-core/examples/perf_gate.rs" \
  "$covfix/crates/koko-core/examples/"
# declare and arithmetic assignment reassign the idle window
# exactly like the plain spelling.
printf '\ndeclare seconds=5\n' >> "$covfix/scripts/release/measure-idle.sh"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "declare idle reassignment caught" 1
cp "$ROOT/scripts/release/measure-idle.sh" "$covfix/scripts/release/"
printf '\n((seconds=5))\n' >> "$covfix/scripts/release/measure-idle.sh"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "arithmetic idle reassignment caught" 1
cp "$ROOT/scripts/release/measure-idle.sh" "$covfix/scripts/release/"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage fixture restored after trigger round" 0
# A custom shell neutralizes the exact run: lines while
# exiting 0 ('shell: echo {0}' prints the script path), at
# step level or for every step via defaults.run.shell.
sed -i '/check-perf-medians/i\        shell: echo {0}' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "shell-neutralized perf step caught" 1
expect_contains "shell override named" "shell: override"
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i '/^    name: Perf gate/a\    defaults:\n      run:\n        shell: echo {0}' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "defaults shell perf job caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
# Medians before perf_gate checks a stale perf-gate.log from
# the tree; a duplicate gate step is a second spelling.
python3 - "$covfix/.github/workflows/ci.yml" <<'PYEOF'
import sys
path = sys.argv[1]
lines = open(path).readlines()
gate = [i for i, l in enumerate(lines) if "perf_gate > perf-gate.log" in l]
med = [i for i, l in enumerate(lines) if "check-perf-medians" in l]
lines[gate[0]], lines[med[0]] = lines[med[0]], lines[gate[0]]
open(path, "w").writelines(lines)
PYEOF
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "medians before perf_gate caught" 1
expect_contains "medians order named" "before perf_gate"
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i '/check-perf-medians/a\        run: bash scripts/release/check-perf-medians.sh perf-gate.log' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "duplicate medians step caught" 1
expect_contains "duplicate step named" "want x1 each"
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage fixture restored after shell round" 0
# Workflow-level defaults/env apply to the perf job too, a
# container/working-directory/PATH changes what the exact
# run: lines execute, and a filtered pull_request trigger
# never runs on the PRs it gates; all kept the step text.
printf '\ndefaults:\n  run:\n    shell: echo {0}\n' \
  >> "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "workflow defaults shell caught" 1
expect_contains "workflow defaults named" "workflow defaults"
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i 's/^env:/env:\n  PATH: \/tmp\/fake:\/usr\/bin:\/bin/' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "workflow env PATH caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i '/^    name: Perf gate/a\    container: alpine:3.19' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf container caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i '/^    name: Perf gate/a\    defaults: { run: { working-directory: /tmp } }' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf working-directory caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i '/check-perf-medians/i\        env: { PATH: /tmp/fake:/usr/bin:/bin }' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf step env PATH caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i 's/^  pull_request:$/  pull_request:\n    branches: [never-branch]/' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "filtered pull_request branches caught" 1
expect_contains "filtered trigger named" "pull_request trigger is filtered"
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i 's/^  pull_request:$/  pull_request:\n    paths: [never\/**]/' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "filtered pull_request paths caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage fixture restored after workflow round" 0
# YAML double-quoted key escapes decode to the guarded keys:
# "continue\u002don\u002derror" is continue-on-error to the
# YAML reader while every key grep above saw a different word.
sed -i '/^    name: Perf gate/a\    "continue\\u002don\\u002derror": true' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "escaped continue-on-error perf job caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i '/^    name: Perf gate/a\    "i\\U00000066": false' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "escaped if perf job caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i '/^env:/a\  "BASH\\x5fENV": /tmp/evil.sh' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "escaped BASH_ENV workflow env caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
# A second perf job under an escaped key replaces the first
# under a last-wins YAML reader; the duplicate count saw one.
printf '\n  "per\\u0066":\n    runs-on: ubuntu-24.04\n' \
  >> "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "escaped duplicate perf job caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
# An escaped spelling of an unguarded key is the same key, not
# drift: decoding must not invent failures for honest YAML.
sed -i 's/^    name: Perf gate$/    "n\\u0061me": Perf gate/' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "escaped unguarded key is inert" 0
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage fixture restored after escape round" 0

echo "== dry-run =="
run bash "$ROOT/scripts/release/dry-run.sh"
expect_status "dry-run repo checks" 0
expect_contains "dry-run states not release-ready" "NOT RELEASE-READY"
expect_contains "dry-run Windows blocker states degrade gone" \
  "no degrade flag needed or exists (fork 348a723a19)"
expect_contains "dry-run Windows blocker states drag-over landed" \
  "drag-over dispatch landed (fork 82036c8df3, device-untested)"
expect_contains "dry-run Windows detail states body_from landed" \
  "attachment upload body_from crosses the module seam"
expect_contains "dry-run Windows blocker states fields limits" \
  "routed text fields type (caret-at-end/single-line/no-IME)"
case "$OUT" in
  *"inputs/images inert"*) bad "dry-run still claims inputs/images inert" ;;
  *) ok ;;
esac
run bash "$ROOT/scripts/release/dry-run.sh" --strict
expect_status "dry-run --strict fails while blockers open" 1
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/win-real"
expect_status "dry-run real artifact dir" 0
expect_contains "dry-run counts real" "1 real, 0 refusal"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/mac-refusal"
expect_status "dry-run refusal artifact dir" 0
expect_contains "dry-run counts refusal as not a build" "0 real, 1 refusal"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/does-not-exist"
expect_status "dry-run missing dir" 1
mkdir -p "$TMP/unlabelled"
make_text "$TMP/unlabelled/build.log" "log only"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/unlabelled"
expect_status "dry-run unlabelled dir" 1
cp -R "$TMP/win-real" "$TMP/corrupt"
printf 'tampered\n' >> "$TMP/corrupt/README.txt"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/corrupt"
expect_status "dry-run corrupted checksum" 1
cp -R "$TMP/mac-refusal" "$TMP/refusal-nomarker"
rm "$TMP/refusal-nomarker/NOT-A-BUILD.txt"
# Removing the marker also breaks its checksum; regenerate sums so
# only the missing-marker check can fail.
(cd "$TMP/refusal-nomarker" && sha256sum macos-build.log > SHA256SUMS.txt)
sed -i '/NOT-A-BUILD/d' "$TMP/refusal-nomarker/MANIFEST.txt"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/refusal-nomarker"
expect_status "dry-run refusal without marker" 1
# Relative artifact dir resolves against the caller's cwd.
run bash -c 'cd "$1" && bash "$2/scripts/release/dry-run.sh" win-real' _ "$TMP" "$ROOT"
expect_status "dry-run relative dir from caller cwd" 0
run bash "$ROOT/scripts/release/dry-run.sh" --bogus
expect_status "dry-run unknown flag" 2
expect_contains "dry-run unknown flag named" "unknown option"
run bash "$ROOT/scripts/release/dry-run.sh" -- "$TMP/win-real"
expect_status "dry-run -- terminator" 0
# Forged manifest: refusal relabelled real by editing only
# MANIFEST.txt (not itself checksummed). The NOT-A-BUILD marker
# still in the tree contradicts the claim.
cp -R "$TMP/mac-refusal" "$TMP/forged-real"
sed 's/^status: refusal/status: real/' "$TMP/forged-real/MANIFEST.txt" \
  > "$TMP/forged-real/MANIFEST.txt.new"
mv "$TMP/forged-real/MANIFEST.txt.new" "$TMP/forged-real/MANIFEST.txt"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/forged-real"
expect_status "dry-run forged real status" 1
expect_contains "dry-run forged status named" "carries NOT-A-BUILD.txt"
# Unlisted extra payload: checksums verify for the listed files,
# but the extra file is covered by nothing.
cp -R "$TMP/win-real" "$TMP/unlisted"
make_text "$TMP/unlisted/extra.bin" "unverified payload"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/unlisted"
expect_status "dry-run unlisted extra file" 1
expect_contains "dry-run unlisted named" "does not list exactly"
# Symlink payload invisible to checksum list and file list alike.
cp -R "$TMP/win-real" "$TMP/linked"
ln -s README.txt "$TMP/linked/link.txt"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/linked"
expect_status "dry-run symlink in artifact" 1
expect_contains "dry-run symlink named" "contains a symlink"
# Duplicate status lines: first-wins parsing must not hide one.
cp -R "$TMP/win-real" "$TMP/two-status"
printf 'status: refusal\n' >> "$TMP/two-status/MANIFEST.txt"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/two-status"
expect_status "dry-run duplicate status lines" 1
expect_contains "dry-run duplicate status named" "status lines"
# The same artifact twice must not count as two platforms.
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/win-real" "$TMP/win-real"
expect_status "dry-run duplicate artifact dir" 1
expect_contains "dry-run duplicate dir named" "same artifact directory"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/win-real" "$TMP/./win-real"
expect_status "dry-run duplicate dir other spelling" 1
# A hand-written manifest with only 'status: real' is not
# verifier output and must not count as a build.
mkdir -p "$TMP/minimal-manifest"
make_text "$TMP/minimal-manifest/app.bin" "payload"
(cd "$TMP/minimal-manifest" && sha256sum app.bin > SHA256SUMS.txt)
printf 'status: real\n' > "$TMP/minimal-manifest/MANIFEST.txt"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/minimal-manifest"
expect_status "dry-run minimal forged manifest" 1
expect_contains "dry-run manifest shape named" "kind lines"
# A nested MANIFEST.txt is checksummed payload, not the top-level
# pair; excluding it by basename failed genuine artifacts.
cp -R "$TMP/mac-refusal" "$TMP/nested-manifest"
mkdir -p "$TMP/nested-manifest/sub"
make_text "$TMP/nested-manifest/sub/MANIFEST.txt" "inner"
verify macos "$TMP/nested-manifest"
expect_status "verify nested manifest payload" 0
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/nested-manifest"
expect_status "dry-run nested manifest payload" 0

# Full-shape hand-written manifest over a hello.txt payload:
# right keys, verifying checksums, no kind payload. Must not
# count as a real windows-exact build.
mkdir -p "$TMP/forged-payload"
make_text "$TMP/forged-payload/hello.txt" "hello"
(cd "$TMP/forged-payload" && sha256sum hello.txt > SHA256SUMS.txt)
printf 'kind: windows-exact\nstatus: real\ndetail: forged\ncommit: abc1234\nfiles:\n  hello.txt  6 bytes  sha256:%s\n' \
  "$(sha256sum "$TMP/forged-payload/hello.txt" | awk '{print $1}')" \
  > "$TMP/forged-payload/MANIFEST.txt"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/forged-payload"
expect_status "dry-run forged manifest no payload" 1
expect_contains "dry-run forged payload named" "kind payload is absent"
# Manifest files: list disagreeing with the tree (renamed entry)
# is not verifier output, however well the checksums verify.
cp -R "$TMP/win-real" "$TMP/manifest-list-lie"
sed -i 's/^  README.txt/  READNE.txt/' "$TMP/manifest-list-lie/MANIFEST.txt"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/manifest-list-lie"
expect_status "dry-run manifest files list lie" 1
expect_contains "dry-run files list named" "files: list does not match"
# Refusal label over a tree carrying the kind payload: the
# verifier would never have labelled it a refusal.
cp -R "$TMP/mac-refusal" "$TMP/refusal-with-zip"
make_file "$TMP/refusal-with-zip/Koko-macos-unsigned-x.zip" 2000 PK
(cd "$TMP/refusal-with-zip" && sha256sum NOT-A-BUILD.txt macos-build.log \
  Koko-macos-unsigned-x.zip > SHA256SUMS.txt)
printf '  Koko-macos-unsigned-x.zip  2000 bytes  sha256:%s\n' \
  "$(sha256sum "$TMP/refusal-with-zip/Koko-macos-unsigned-x.zip" | awk '{print $1}')" \
  >> "$TMP/refusal-with-zip/MANIFEST.txt"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/refusal-with-zip"
expect_status "dry-run refusal carrying payload" 1
expect_contains "dry-run refusal payload named" "carries kind payload"
# Refusal payload under a name the kind does not govern, and
# a garbage extra font in a real tree: verify rejects both, so
# a forged manifest claiming otherwise must fail here too.
# regen_artifact rewrites SHA256SUMS + the manifest files:
# list over the tree as-is, so only the payload checks can fail.
regen_artifact() { # <dir>
  python3 - "$1" <<'PYEOF'
import hashlib, os, sys
root = sys.argv[1]
files = []
for dp, _dn, fn in os.walk(root):
    for f in fn:
        rel = os.path.relpath(os.path.join(dp, f), root)
        if rel not in ("MANIFEST.txt", "SHA256SUMS.txt"):
            files.append(rel)
files.sort()
sums, entries = [], []
for rel in files:
    data = open(os.path.join(root, rel), "rb").read()
    h = hashlib.sha256(data).hexdigest()
    sums.append("%s  %s" % (h, rel))
    entries.append("  %s  %d bytes  sha256:%s" % (rel, len(data), h))
open(os.path.join(root, "SHA256SUMS.txt"), "w").write(
    "\n".join(sums) + "\n")
head = []
for line in open(os.path.join(root, "MANIFEST.txt")):
    head.append(line.rstrip("\n"))
    if line.startswith("files:"):
        break
open(os.path.join(root, "MANIFEST.txt"), "w").write(
    "\n".join(head + entries) + "\n")
PYEOF
}
cp -R "$TMP/mac-refusal" "$TMP/dry-refusal-otherzip"
make_zip "$TMP/dry-refusal-otherzip/random.zip" 200000 "payload.bin"
regen_artifact "$TMP/dry-refusal-otherzip"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-refusal-otherzip"
expect_status "dry-run refusal carrying other zip" 1
expect_contains "dry-run other zip named" "carries kind payload"
cp -R "$TMP/web-refusal" "$TMP/dry-refusal-html"
make_file "$TMP/dry-refusal-html/index.html" 20000 "<html>"
regen_artifact "$TMP/dry-refusal-html"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-refusal-html"
expect_status "dry-run web refusal carrying stray page" 1
cp -R "$TMP/win-real" "$TMP/dry-refusal-bundle"
rm "$TMP/dry-refusal-bundle/app.plan"
sed -i 's/^status: real/status: refusal/' \
  "$TMP/dry-refusal-bundle/MANIFEST.txt"
make_text "$TMP/dry-refusal-bundle/NOT-A-BUILD.txt" "NOT A BUILD"
regen_artifact "$TMP/dry-refusal-bundle"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-refusal-bundle"
expect_status "dry-run refusal carrying koko.exe" 1
expect_contains "dry-run refusal bundle named" "carries kind payload"
cp -R "$TMP/win-real" "$TMP/dry-extra-font"
make_file "$TMP/dry-extra-font/fonts/Extra.ttf" 130000
regen_artifact "$TMP/dry-extra-font"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-extra-font"
expect_status "dry-run real carrying garbage extra font" 1
expect_contains "dry-run extra font named" "kind payload is absent"
# Full-shape manifest over stub payload files: presence alone
# counted 2-byte stubs as a real windows-exact build. Size
# floors/magic mirror the verifier.
mkdir -p "$TMP/forged-stub"
for f in app.plan exact-windows.exe exact-windows-form.exe hello.plan; do
  make_text "$TMP/forged-stub/$f" "x"
done
(cd "$TMP/forged-stub" && sha256sum app.plan exact-windows.exe \
  exact-windows-form.exe hello.plan > SHA256SUMS.txt)
{
  printf 'kind: windows-exact\nstatus: real\ndetail: forged\n'
  printf 'commit: abc1234\nfiles:\n'
  for f in app.plan exact-windows.exe exact-windows-form.exe hello.plan; do
    printf '  %s  2 bytes  sha256:%s\n' "$f" \
      "$(sha256sum "$TMP/forged-stub/$f" | awk '{print $1}')"
  done
} > "$TMP/forged-stub/MANIFEST.txt"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/forged-stub"
expect_status "dry-run forged stub payload" 1
expect_contains "dry-run stub payload named" "kind payload is absent"
# Manifest size claims are not checksummed: a manifest claiming
# real sizes over the tree must agree with the actual files.
cp -R "$TMP/win-real" "$TMP/manifest-size-lie"
sed -i 's/  README.txt  [0-9]* bytes/  README.txt  999999 bytes/' \
  "$TMP/manifest-size-lie/MANIFEST.txt"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/manifest-size-lie"
expect_status "dry-run manifest size lie" 1
expect_contains "dry-run manifest size lie named" "size/hash"
# The same kind in two different dirs is one platform, not two.
cp -R "$TMP/win-real" "$TMP/win-real-copy"
run bash "$ROOT/scripts/release/dry-run.sh" \
  "$TMP/win-real" "$TMP/win-real-copy"
expect_status "dry-run duplicate kind artifact" 1
expect_contains "dry-run duplicate kind named" "second windows-exact"
# A FIFO is invisible to both file lists; it rode along
# unchecksummed in an artifact counted real.
cp -R "$TMP/mac-refusal" "$TMP/dry-fifo"
mkfifo "$TMP/dry-fifo/pipe"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-fifo"
expect_status "dry-run fifo in artifact" 1
expect_contains "dry-run fifo named" "special file"
# Case-only duplicate paths overwrite each other on extraction.
cp -R "$TMP/win-real" "$TMP/dry-case-duplicate"
make_text "$TMP/dry-case-duplicate/APP.PLAN" "stub"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-case-duplicate"
expect_status "dry-run case-duplicate artifact" 1
expect_contains "dry-run case-duplicate named" "case-duplicate"
# Payload without the verifier's companion log/README counted
# as real here while the verifier calls the tree invalid.
cp -R "$TMP/win-real" "$TMP/dry-no-companion"
rm "$TMP/dry-no-companion/README.txt" \
  "$TMP/dry-no-companion/windows-plan.log"
(cd "$TMP/dry-no-companion" && sha256sum app.plan \
  exact-windows.exe exact-windows-form.exe hello.plan koko.exe \
  koko-setup.exe koko_logic.dll fonts/* > SHA256SUMS.txt)
sed -i '/README.txt/d; /windows-plan.log/d' \
  "$TMP/dry-no-companion/MANIFEST.txt"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-no-companion"
expect_status "dry-run real without companion files" 1
expect_contains "dry-run companion named" "companion log/README"
# Payload deeper than the verifier looks, under a refusal
# manifest with correct sums: bits riding in a NOT-A-BUILD.
cp -R "$TMP/mac-refusal" "$TMP/dry-deep-zip"
make_file "$TMP/dry-deep-zip/a/b/Koko-macos-unsigned-x.zip" 1100000 PK
(cd "$TMP/dry-deep-zip" && sha256sum NOT-A-BUILD.txt \
  macos-build.log a/b/Koko-macos-unsigned-x.zip > SHA256SUMS.txt)
printf '  a/b/Koko-macos-unsigned-x.zip  1100000 bytes  sha256:%s\n' \
  "$(sha256sum "$TMP/dry-deep-zip/a/b/Koko-macos-unsigned-x.zip" | awk '{print $1}')" \
  >> "$TMP/dry-deep-zip/MANIFEST.txt"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-deep-zip"
expect_status "dry-run refusal with deep payload" 1
expect_contains "dry-run deep payload named" "misplaced macos payload"
# A whitespace-only manifest detail is an empty detail.
cp -R "$TMP/win-real" "$TMP/dry-blank-detail"
sed -i 's/^detail: .*/detail:    /' "$TMP/dry-blank-detail/MANIFEST.txt"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-blank-detail"
expect_status "dry-run whitespace manifest detail" 1
expect_contains "dry-run blank detail named" "detail is empty"

# Forged manifests over structural stubs must not count as real
# here while the verifier calls the same trees invalid. Sums
# and manifest hashes are regenerated so only the structural
# check can fail.
regen_sums() {
  (cd "$1" && find . -type f ! -path ./MANIFEST.txt \
     ! -path ./SHA256SUMS.txt -print0 | LC_ALL=C sort -z |
     xargs -0 sha256sum -- | sed 's|  \./|  |' > SHA256SUMS.txt)
}
update_manifest_hash() { # <dir> <file>
  # Rewrite only this file's line: identical fixture payloads
  # share a hash, and a global sed would corrupt the sibling.
  new_hash=$(sha256sum "$1/$2" | awk '{print $1}')
  awk -v f="$2" -v h="$new_hash" '
    index($0, "  " f "  ") == 1 {
      sub(/sha256:[0-9a-f]+$/, "sha256:" h)
    }
    { print }
  ' "$1/MANIFEST.txt" > "$1/MANIFEST.txt.new"
  mv "$1/MANIFEST.txt.new" "$1/MANIFEST.txt"
}
add_manifest_entry() { # <dir> <file>
  printf '  %s  %s bytes  sha256:%s\n' "$2" \
    "$(wc -c < "$1/$2" | tr -d ' ')" \
    "$(sha256sum "$1/$2" | awk '{print $1}')" >> "$1/MANIFEST.txt"
}
cp -R "$TMP/win-real" "$TMP/dry-pe-stub"
printf '\000\000\000\000' |
  dd of="$TMP/dry-pe-stub/exact-windows.exe" bs=1 seek=64 conv=notrunc 2>/dev/null
regen_sums "$TMP/dry-pe-stub"
update_manifest_hash "$TMP/dry-pe-stub" exact-windows.exe
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-pe-stub"
expect_status "dry-run MZ-only exe forged real" 1
expect_contains "dry-run PE stub named" "kind payload is absent"
# A bare host exe renamed koko.exe, sums/manifest regenerated so
# only the bundle parse can fail: dry-run must not count it as
# the single-file build while the verifier calls it invalid.
cp -R "$TMP/win-real" "$TMP/dry-bare-koko"
koko_size=$(wc -c < "$TMP/dry-bare-koko/koko.exe" | tr -d ' ')
cp "$TMP/dry-bare-koko/exact-windows.exe" "$TMP/dry-bare-koko/koko.exe"
truncate -s "$koko_size" "$TMP/dry-bare-koko/koko.exe"
regen_sums "$TMP/dry-bare-koko"
update_manifest_hash "$TMP/dry-bare-koko" koko.exe
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-bare-koko"
expect_status "dry-run bare host as koko.exe forged real" 1
expect_contains "dry-run bare koko named" "kind payload is absent"
# A host copy renamed koko-setup.exe (no Inno SetupID), and
# an ARM64 form host, forged real with regenerated sums:
# dry-run must mirror the verifier's installer-identity and
# machine-consistency checks, not count either as real.
cp -R "$TMP/win-real" "$TMP/dry-setup-host-copy"
cp "$TMP/dry-setup-host-copy/exact-windows.exe" \
  "$TMP/dry-setup-host-copy/koko-setup.exe"
regen_sums "$TMP/dry-setup-host-copy"
update_manifest_hash "$TMP/dry-setup-host-copy" koko-setup.exe
setup_new_size=$(wc -c < \
  "$TMP/dry-setup-host-copy/koko-setup.exe" | tr -d ' ')
sed -i "s|^  koko-setup.exe  [0-9]* bytes|  koko-setup.exe  $setup_new_size bytes|" \
  "$TMP/dry-setup-host-copy/MANIFEST.txt"
run bash "$ROOT/scripts/release/dry-run.sh" \
  "$TMP/dry-setup-host-copy"
expect_status "dry-run host copy as installer forged real" 1
expect_contains "dry-run host-copy installer named" \
  "kind payload is absent"
cp -R "$TMP/win-real" "$TMP/dry-form-arm64"
printf '\144\252' |
  dd of="$TMP/dry-form-arm64/exact-windows-form.exe" bs=1 \
    seek=68 conv=notrunc 2>/dev/null
regen_sums "$TMP/dry-form-arm64"
update_manifest_hash "$TMP/dry-form-arm64" \
  exact-windows-form.exe
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-form-arm64"
expect_status "dry-run ARM64 form host forged real" 1
expect_contains "dry-run ARM64 form named" \
  "kind payload is absent"
cp -R "$TMP/win-real" "$TMP/dry-font-garbage"
head -c 130000 /dev/zero > "$TMP/dry-font-garbage/fonts/Geist-Bold.ttf"
regen_sums "$TMP/dry-font-garbage"
update_manifest_hash "$TMP/dry-font-garbage" fonts/Geist-Bold.ttf
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-font-garbage"
expect_status "dry-run garbage font forged real" 1
cp -R "$TMP/mac-real" "$TMP/dry-zip-truncated"
zip_size=$(wc -c < "$TMP/dry-zip-truncated/Koko-macos-unsigned-abc.zip" |
  tr -d ' ')
printf '\000\000\000\000' |
  dd of="$TMP/dry-zip-truncated/Koko-macos-unsigned-abc.zip" \
    bs=1 seek=$((zip_size - 22)) conv=notrunc 2>/dev/null
regen_sums "$TMP/dry-zip-truncated"
update_manifest_hash "$TMP/dry-zip-truncated" Koko-macos-unsigned-abc.zip
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-zip-truncated"
expect_status "dry-run truncated zip forged real" 1
cp -R "$TMP/win-real" "$TMP/dry-lowercase-marker"
make_text "$TMP/dry-lowercase-marker/not-a-build.txt" "marker"
regen_sums "$TMP/dry-lowercase-marker"
add_manifest_entry "$TMP/dry-lowercase-marker" not-a-build.txt
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-lowercase-marker"
expect_status "dry-run lowercase marker forged real" 1
expect_contains "dry-run lowercase marker named" "NOT-A-BUILD.txt"
cp -R "$TMP/mac-refusal" "$TMP/dry-reserved"
make_text "$TMP/dry-reserved/CON.txt" "x"
regen_sums "$TMP/dry-reserved"
add_manifest_entry "$TMP/dry-reserved" CON.txt
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-reserved"
expect_status "dry-run reserved name artifact" 1
expect_contains "dry-run reserved named" "windows-unsafe"
cp -R "$TMP/lib-real" "$TMP/dry-versioned-stub"
make_text "$TMP/dry-versioned-stub/libkoko_logic.so.1" "stub"
regen_sums "$TMP/dry-versioned-stub"
add_manifest_entry "$TMP/dry-versioned-stub" libkoko_logic.so.1
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-versioned-stub"
expect_status "dry-run versioned lib stub forged real" 1
# A windows-exact tree without koko_logic.dll is inert (the
# module the README points at); it must not count as real
# here while the verifier calls the same tree invalid.
cp -R "$TMP/win-real" "$TMP/dry-no-dll"
rm "$TMP/dry-no-dll/koko_logic.dll"
regen_sums "$TMP/dry-no-dll"
sed -i '/koko_logic.dll/d' "$TMP/dry-no-dll/MANIFEST.txt"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-no-dll"
expect_status "dry-run windows-exact without dll forged real" 1
expect_contains "dry-run no-dll named" "kind payload is absent"
# A stub payload beside the expected files rode checksummed
# but unchecked in a forged real tree.
cp -R "$TMP/mac-real" "$TMP/dry-extra-stub"
make_text "$TMP/dry-extra-stub/evil.exe" "stub"
regen_sums "$TMP/dry-extra-stub"
add_manifest_entry "$TMP/dry-extra-stub" evil.exe
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-extra-stub"
expect_status "dry-run extra stub payload forged real" 1
expect_contains "dry-run extra stub named" "unchecked/trivial payload"

# Changelog/tag states, on a fixture repo: dry-run + check-version
# copied in (they cd relative to themselves), minimal files for
# every check they run, git repo so tag state is controllable.
FIX="$TMP/dry-fixture"
mkdir -p "$FIX/scripts/release" "$FIX/crates/x" "$FIX/apps/koko/data" \
  "$FIX/apps/koko/logic" "$FIX/mvp/tauri/src-tauri" "$FIX/docs"
cp "$ROOT/scripts/release/dry-run.sh" "$ROOT/scripts/release/check-version.sh" \
  "$FIX/scripts/release/"
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n' > "$FIX/Cargo.toml"
for f in crates/x/Cargo.toml apps/koko/data/Cargo.toml apps/koko/logic/Cargo.toml; do
  printf '[package]\nname = "x"\nversion.workspace = true\n' > "$FIX/$f"
done
printf '[package]\nname = "koko-mvp"\nversion = "0.1.0"\n' \
  > "$FIX/mvp/tauri/src-tauri/Cargo.toml"
printf '{"version": "0.1.0"}\n' > "$FIX/mvp/tauri/src-tauri/tauri.conf.json"
make_text "$FIX/README.md" "not released"
make_text "$FIX/docs/release-checklist.md" "not release-ready"
fixture_changelog() { printf '%s\n' "$1" > "$FIX/CHANGELOG.md"; }
fixture_changelog '# Changelog
Not released yet.

## [Unreleased]

- work'
(cd "$FIX" && git init -q && git add -A &&
  git -c user.email=test@example.invalid -c user.name=test commit -qm fixture)
run bash "$FIX/scripts/release/dry-run.sh"
expect_status "dry-run fixture development state" 0
expect_contains "dry-run fixture no tag" "no v0.1.0 tag"
# Pre-tag: dated heading, Unreleased kept -- finalized, not a
# false release claim (release-checklist step 2 state).
fixture_changelog '# Changelog
Not released yet.

## [Unreleased]

## [0.1.0] - 2026-12-20

- work'
run bash "$FIX/scripts/release/dry-run.sh"
expect_status "dry-run pre-tag dated heading" 0
expect_contains "dry-run names pre-tag state" "pre-tag state"
# Pre-tag with Unreleased already removed.
fixture_changelog '# Changelog
Not released yet.

## [0.1.0] - 2026-12-20

- work'
run bash "$FIX/scripts/release/dry-run.sh"
expect_status "dry-run pre-tag without Unreleased" 0
expect_contains "dry-run finalized without Unreleased" "finalized changelog"
# A heading for another version is history, not a claim on 0.1.0.
fixture_changelog '# Changelog
Not released yet.

## [Unreleased]

- work

## [0.0.9] - 2026-12-01

- old'
run bash "$FIX/scripts/release/dry-run.sh"
expect_status "dry-run other-version heading is history" 0
# Duplicate headings: first-wins parsing must not hide one.
fixture_changelog '# Changelog
Not released yet.

## [Unreleased]

## [Unreleased]

- work'
run bash "$FIX/scripts/release/dry-run.sh"
expect_status "dry-run duplicate Unreleased heading" 1
expect_contains "dry-run duplicate heading named" "headings, want at most 1"
fixture_changelog '# Changelog
Not released yet.

## [Unreleased]

## [0.1.0] - 2026-12-20

## [0.1.0] - 2026-12-20

- work'
run bash "$FIX/scripts/release/dry-run.sh"
expect_status "dry-run duplicate version heading" 1
# Undated heading: unfinished finalization, fails with the fix.
fixture_changelog '# Changelog
Not released yet.

## [Unreleased]

## [0.1.0]

- work'
run bash "$FIX/scripts/release/dry-run.sh"
expect_status "dry-run undated heading" 1
expect_contains "dry-run undated heading named" "has no valid date"
# Dated shape but impossible month/day is still unfinished.
fixture_changelog '# Changelog
Not released yet.

## [Unreleased]

## [0.1.0] - 2026-13-45

- work'
run bash "$FIX/scripts/release/dry-run.sh"
expect_status "dry-run impossible heading date" 1
expect_contains "dry-run impossible date named" "has no valid date"
# Digit-shaped but impossible calendar dates are unfinished too.
fixture_changelog '# Changelog
Not released yet.

## [Unreleased]

## [0.1.0] - 2026-02-31

- work'
run bash "$FIX/scripts/release/dry-run.sh"
expect_status "dry-run Feb 31 heading" 1
fixture_changelog '# Changelog
Not released yet.

## [Unreleased]

## [0.1.0] - 2025-02-29

- work'
run bash "$FIX/scripts/release/dry-run.sh"
expect_status "dry-run non-leap Feb 29 heading" 1
fixture_changelog '# Changelog
Not released yet.

## [Unreleased]

## [0.1.0] - 2024-02-29

- work'
run bash "$FIX/scripts/release/dry-run.sh"
expect_status "dry-run leap Feb 29 heading" 0
# Neither Unreleased nor a version heading.
fixture_changelog '# Changelog
Not released yet.

- work'
run bash "$FIX/scripts/release/dry-run.sh"
expect_status "dry-run changelog with no sections" 1
expect_contains "dry-run missing sections named" "neither an [Unreleased] section"
# Tagged: pre-tag gate cannot prove a release, dated heading or not.
fixture_changelog '# Changelog
Not released yet.

## [0.1.0] - 2026-12-20

- work'
(cd "$FIX" && git tag v0.1.0)
run bash "$FIX/scripts/release/dry-run.sh"
expect_status "dry-run tagged with dated heading" 1
expect_contains "dry-run tagged named" "tag v0.1.0 exists"
fixture_changelog '# Changelog
Not released yet.

## [Unreleased]

- work'
run bash "$FIX/scripts/release/dry-run.sh"
expect_status "dry-run tagged without heading" 1
expect_contains "dry-run tagged without heading named" "no [0.1.0] heading"
# No git checkout: tag state is unknown and must not be reported
# as "no tag" on no evidence.
cp -R "$FIX" "$TMP/dry-nogit"
rm -rf "$TMP/dry-nogit/.git"
printf '# Changelog\nNot released yet.\n\n## [Unreleased]\n\n- work\n' \
  > "$TMP/dry-nogit/CHANGELOG.md"
run bash "$TMP/dry-nogit/scripts/release/dry-run.sh"
expect_status "dry-run without git checkout" 1
expect_contains "dry-run unknown tag state named" \
  "cannot determine tag state"


# Mirror checks: a bit-flipped bundle, a magic-only .so, and a
# colon filename must not count as real here while the
# verifier calls the same trees invalid.
cp -R "$TMP/win-real" "$TMP/dry-flipped-bundle"
python3 - "$TMP/dry-flipped-bundle/koko.exe" <<'PYEOF2'
import sys
path = sys.argv[1]
data = bytearray(open(path, "rb").read())
data[-37] ^= 0xFF
open(path, "wb").write(bytes(data))
PYEOF2
regen_sums "$TMP/dry-flipped-bundle"
update_manifest_hash "$TMP/dry-flipped-bundle" koko.exe
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-flipped-bundle"
expect_status "dry-run bit-flipped bundle forged real" 1
cp -R "$TMP/lib-real" "$TMP/dry-elf-stub"
make_file "$TMP/dry-elf-stub/libkoko_logic.so" 200000 \
  "$(printf '\177ELF\002\001\001')"
regen_sums "$TMP/dry-elf-stub"
update_manifest_hash "$TMP/dry-elf-stub" libkoko_logic.so
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-elf-stub"
expect_status "dry-run magic-only .so forged real" 1
cp -R "$TMP/win-real" "$TMP/dry-colon-name"
make_text "$TMP/dry-colon-name/a:b.txt" "x"
regen_sums "$TMP/dry-colon-name"
add_manifest_entry "$TMP/dry-colon-name" "a:b.txt"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-colon-name"
expect_status "dry-run colon filename forged real" 1
expect_contains "dry-run colon name named" "windows-unsafe"

echo "== parity compare =="
run python3 "$ROOT/scripts/parity/test_parity.py"
expect_status "parity compare self-tests" 0
expect_contains "parity self-tests all pass" "0 failed"
run python3 "$ROOT/scripts/parity/test_fakedaemon.py"
expect_status "parity fakedaemon self-tests" 0
expect_contains "fakedaemon self-tests all pass" "0 failed"
run bash "$ROOT/scripts/parity/run.sh" --help
expect_status "parity run.sh --help passthrough" 0
run bash "$ROOT/scripts/parity/run.sh" --bogus-flag
expect_status "parity run.sh bogus flag" 2
# Unknown critical chunks and rendering-metadata differences
# must not compare as 100% identical: PNG readers refuse the
# former, and gamma/profile differences display differently.
cat > "$TMP/make_png_fixtures.py" <<'PYEOF2'
import struct, sys, zlib
root = sys.argv[1]
def chunk(t, payload):
    return (struct.pack(">I", len(payload)) + t + payload
            + struct.pack(">I", zlib.crc32(t + payload) & 0xFFFFFFFF))
def png(extra=b""):
    ihdr = struct.pack(">IIBBBBB", 2, 2, 8, 2, 0, 0, 0)
    raw = b"\x00\xff\x00\x00\x00\xff\x00\x00\x00\x00\xff\xff\xff\xff"
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + extra
            + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))
open(root + "/plain.png", "wb").write(png())
open(root + "/critical.png", "wb").write(png(chunk(b"ABCD", b"x")))
open(root + "/gamma-a.png", "wb").write(
    png(chunk(b"gAMA", struct.pack(">I", 100000))))
open(root + "/gamma-b.png", "wb").write(
    png(chunk(b"gAMA", struct.pack(">I", 45455))))
open(root + "/gamma-c.png", "wb").write(
    png(chunk(b"gAMA", struct.pack(">I", 100000))))
open(root + "/exif-a.png", "wb").write(
    png(chunk(b"eXIf", b"MM\x00*\x00\x00\x00\x08\x00\x00\x00\x00\x00\x00")))
open(root + "/exif-b.png", "wb").write(
    png(chunk(b"eXIf", b"II*\x00\x08\x00\x00\x00\x00\x00\x00\x00\x00\x00")))
open(root + "/cicp-a.png", "wb").write(
    png(chunk(b"cICP", bytes([9, 13, 0, 1]))))
open(root + "/cicp-b.png", "wb").write(
    png(chunk(b"cICP", bytes([1, 13, 0, 1]))))
# Invalid chunk type / malformed rendering chunk / PLTE on a
# grayscale image: identical copies must not compare as clean.
open(root + "/badchunk.png", "wb").write(png(chunk(b"ab\x00d", b"x")))
for name in ("gamma-short-a.png", "gamma-short-b.png"):
    open(root + "/" + name, "wb").write(png(chunk(b"gAMA", b"\x00\x01")))
def gray_png(extra=b""):
    ihdr = struct.pack(">IIBBBBB", 2, 2, 8, 0, 0, 0, 0)
    raw = b"\x00\x10\x20\x00\x30\x40"
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + extra
            + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))
for name in ("gray-plte-a.png", "gray-plte-b.png"):
    open(root + "/" + name, "wb").write(
        gray_png(chunk(b"PLTE", b"\x00\x00\x00")))
# Malformed rendering-metadata values (not just lengths):
# identical copies must not compare as clean rendering.
malformed = {
    "gamma-zero": png(chunk(b"gAMA", struct.pack(">I", 0))),
    "phys-unit": png(chunk(b"pHYs", struct.pack(">IIB", 100, 100, 7))),
    "sbit-len": png(chunk(b"sBIT", b"\x08\x08")),
    "sbit-depth": png(chunk(b"sBIT", b"\x09\x08\x08")),
    "bkgd-len": png(chunk(b"bKGD", b"\x00\x01")),
    "iccp-nonul": png(chunk(b"iCCP", b"nonulhere")),
    "iccp-stream": png(chunk(b"iCCP", b"name\x00\x00garbage")),
    "cicp-matrix": png(chunk(b"cICP", bytes([9, 13, 1, 1]))),
    "exif-notiff": png(chunk(b"eXIf", b"garbage!")),
}
for name, data in malformed.items():
    open(root + "/" + name + "-a.png", "wb").write(data)
    open(root + "/" + name + "-b.png", "wb").write(data)
PYEOF2
run python3 "$TMP/make_png_fixtures.py" "$TMP"
expect_status "parity png fixtures written" 0
run python3 "$ROOT/scripts/parity/compare.py" pair \
  "$TMP/plain.png" "$TMP/critical.png"
expect_status "parity unknown critical chunk rejected" 2
expect_contains "parity unknown critical named" "unknown critical chunk"
run python3 "$ROOT/scripts/parity/compare.py" pair \
  "$TMP/gamma-a.png" "$TMP/gamma-b.png"
expect_status "parity gamma difference rejected" 2
expect_contains "parity gamma difference named" "rendering metadata differs"
run python3 "$ROOT/scripts/parity/compare.py" pair \
  "$TMP/gamma-a.png" "$TMP/gamma-c.png"
expect_status "parity same gamma passes" 0
# EXIF orientation and CICP colour space change how the same
# pixels display; ignoring them compared differing renderings
# as 100% identical.
run python3 "$ROOT/scripts/parity/compare.py" pair \
  "$TMP/exif-a.png" "$TMP/exif-b.png"
expect_status "parity exif difference rejected" 2
expect_contains "parity exif difference named" "rendering metadata differs"
run python3 "$ROOT/scripts/parity/compare.py" pair \
  "$TMP/cicp-a.png" "$TMP/cicp-b.png"
expect_status "parity cicp difference rejected" 2
expect_contains "parity cicp difference named" "rendering metadata differs"

run python3 "$ROOT/scripts/parity/compare.py" pair \
  "$TMP/plain.png" "$TMP/badchunk.png"
expect_status "parity invalid chunk type rejected" 2
expect_contains "parity invalid chunk named" "invalid chunk type"
run python3 "$ROOT/scripts/parity/compare.py" pair \
  "$TMP/gamma-short-a.png" "$TMP/gamma-short-b.png"
expect_status "parity malformed gamma rejected" 2
expect_contains "parity malformed gamma named" "gAMA chunk is 2 bytes"
run python3 "$ROOT/scripts/parity/compare.py" pair \
  "$TMP/gray-plte-a.png" "$TMP/gray-plte-b.png"
expect_status "parity grayscale PLTE rejected" 2
expect_contains "parity grayscale PLTE named" "PLTE with colour type"
for bad_meta in gamma-zero phys-unit sbit-len sbit-depth \
                bkgd-len iccp-nonul iccp-stream cicp-matrix \
                exif-notiff; do
  run python3 "$ROOT/scripts/parity/compare.py" pair \
    "$TMP/$bad_meta-a.png" "$TMP/$bad_meta-b.png"
  expect_status "parity malformed $bad_meta rejected" 2
done
# Explicit empty --surface/--root are caller bugs: empty
# surface compared every surface, empty root compared the
# tree under the cwd, both exit 0 on a valid tree.
mkdir -p "$TMP/parity-tree/composer/reference" \
  "$TMP/parity-tree/composer/new"
cp "$TMP/plain.png" "$TMP/parity-tree/composer/reference/main-dark-2x2.png"
cp "$TMP/plain.png" "$TMP/parity-tree/composer/new/main-dark-2x2.png"
printf 'composer\tmain\tdark\t2x2\n' > "$TMP/parity-tree-manifest.tsv"
run python3 "$ROOT/scripts/parity/compare.py" tree \
  --root "$TMP/parity-tree" --manifest "$TMP/parity-tree-manifest.tsv"
expect_status "parity valid tree passes" 0
run python3 "$ROOT/scripts/parity/compare.py" tree \
  --root "$TMP/parity-tree" --manifest "$TMP/parity-tree-manifest.tsv" \
  --surface ""
expect_status "parity empty surface rejected" 2
run bash -c 'cd "$1" && python3 "$2/scripts/parity/compare.py" tree --root "" --manifest "$3"' \
  _ "$TMP/parity-tree" "$ROOT" "$TMP/parity-tree-manifest.tsv"
expect_status "parity empty root rejected" 2
# Case-only duplicate manifest scenes name the same files on a
# case-insensitive capture filesystem.
printf 'composer\tmain\tDark\t1280x820\ncomposer\tmain\tdark\t1280x820\n' \
  > "$TMP/parity-case-manifest.tsv"
run python3 "$ROOT/scripts/parity/compare.py" tree \
  --root "$TMP/parity-empty" --manifest "$TMP/parity-case-manifest.tsv" \
  --allow-missing
expect_status "parity case-duplicate scene rejected" 2
expect_contains "parity case-duplicate named" "duplicate scene"

echo "== structural container gates =="
# PE/ELF/Mach-O headers over zeroed load structures, ROM or
# width-mismatched optional headers, and entry points outside
# executable sections are stubs the loader refuses; magic +
# size + a table inside the file counted them as libraries.
poke() { # <file> <offset> <printf-format>
  printf "$3" | dd of="$1" bs=1 seek="$2" conv=notrunc 2>/dev/null
}
q47_lib() { # <name>: fresh release-lib dir, echoes path
  mkdir -p "$TMP/q47-$1"
  make_text "$TMP/q47-$1/README.txt" "dev libraries"
  printf '%s' "$TMP/q47-$1"
}
d=$(q47_lib pe-real); make_file "$d/libkoko_logic.dll" 200000 MZ
verify release-lib "$d"
expect_status "release-lib structural PE passes" 0
d=$(q47_lib pe-rom); make_file "$d/libkoko_logic.dll" 200000 MZ
poke "$d/libkoko_logic.dll" 88 '\007\001'
verify release-lib "$d"
expect_status "release-lib ROM optional header rejected" 1
d=$(q47_lib pe-mismatch); make_file "$d/libkoko_logic.dll" 200000 MZ
poke "$d/libkoko_logic.dll" 68 '\114\001'
verify release-lib "$d"
expect_status "release-lib I386 over PE32+ rejected" 1
d=$(q47_lib pe-truncopt); make_file "$d/libkoko_logic.dll" 200000 MZ
poke "$d/libkoko_logic.dll" 84 '\002\000'
verify release-lib "$d"
expect_status "release-lib truncated optional header rejected" 1
d=$(q47_lib pe-noexec); make_file "$d/libkoko_logic.dll" 200000 MZ
poke "$d/libkoko_logic.dll" 86 '\040\040'
verify release-lib "$d"
expect_status "release-lib no executable characteristic rejected" 1
d=$(q47_lib pe-entry0); make_file "$d/koko.exe" 200000 MZ
poke "$d/koko.exe" 104 '\000\000\000\000'
verify release-lib "$d"
expect_status "release-lib exe entry point zero rejected" 1
d=$(q47_lib pe-entrydata); make_file "$d/koko.exe" 200000 MZ
poke "$d/koko.exe" 364 '\100\000\000\100'
verify release-lib "$d"
expect_status "release-lib entry in non-executable section rejected" 1
d=$(q47_lib elf-real); make_elf "$d/libkoko_logic.so" 200000
verify release-lib "$d"
expect_status "release-lib PT_LOAD ELF passes" 0
d=$(q47_lib elf-null); make_elf "$d/libkoko_logic.so" 200000
poke "$d/libkoko_logic.so" 64 '\000\000\000\000'
verify release-lib "$d"
expect_status "release-lib PT_NULL-only ELF rejected" 1
d=$(q47_lib elf-outside); make_elf "$d/libkoko_logic.so" 200000
poke "$d/libkoko_logic.so" 96 '\377\377\377\177'
verify release-lib "$d"
expect_status "release-lib PT_LOAD past EOF rejected" 1
d=$(q47_lib macho-real); make_macho "$d/libkoko_logic.dylib" 200000
verify release-lib "$d"
expect_status "release-lib LC_SEGMENT_64 Mach-O passes" 0
d=$(q47_lib macho-zero); make_macho "$d/libkoko_logic.dylib" 200000
poke "$d/libkoko_logic.dylib" 32 '\000\000\000\000\000\000\000\000'
verify release-lib "$d"
expect_status "release-lib zeroed load command rejected" 1
# Fat slices are evidence too: padding at the claimed slice,
# or a slice for another arch than the fat header names.
python3 - "$TMP" <<'PYEOF2'
import struct, sys
root = sys.argv[1]
def fat(path, cputype, slice_bytes):
    hdr = struct.pack(">II", 0xCAFEBABE, 1) + struct.pack(
        ">IIIII", cputype, 3, 4096, len(slice_bytes), 12)
    open(path, "wb").write(hdr + b"\0" * (4096 - len(hdr))
                           + slice_bytes)
import os
os.makedirs(root + "/q47-fatpad", exist_ok=True)
os.makedirs(root + "/q47-fatarch", exist_ok=True)
open(root + "/q47-fatpad/README.txt", "w").write("dev libraries\n")
open(root + "/q47-fatarch/README.txt", "w").write("dev libraries\n")
fat(root + "/q47-fatpad/libkoko_logic.dylib", 0x01000007,
    b"\0" * 200000)
thin = bytearray(200000)
struct.pack_into("<IIIIIIII", thin, 0,
                 0xFEEDFACF, 0x01000007, 3, 6, 1, 72, 0, 0)
struct.pack_into("<II16sQQQQiiII", thin, 32,
                 0x19, 72, b"__TEXT\0\0\0\0\0\0\0\0\0\0",
                 0, 200000, 0, 200000, 7, 5, 0, 0)
fat(root + "/q47-fatarch/libkoko_logic.dylib", 0x0100000C,
    bytes(thin))
PYEOF2
verify release-lib "$TMP/q47-fatpad"
expect_status "release-lib fat padding slice rejected" 1
verify release-lib "$TMP/q47-fatarch"
expect_status "release-lib fat slice arch mismatch rejected" 1
# A forged dry-run artifact over a PT_NULL ELF: checksums and
# manifest agree, the payload still maps nothing.
d=$(q47_lib dry-elf); make_elf "$d/libkoko_logic.so" 200000
verify release-lib "$d"
expect_status "dry-run ELF fixture verifies real" 0
poke "$d/libkoko_logic.so" 64 '\000\000\000\000'
regen_sums "$d"; update_manifest_hash "$d" libkoko_logic.so
run bash "$ROOT/scripts/release/dry-run.sh" "$d"
expect_status "dry-run PT_NULL ELF forged real rejected" 1
# Bundler mirrors the PE gate, and hardlinks alias inputs
# under different resolved paths.
mkdir -p "$TMP/q47-bundle/fonts"
make_file "$TMP/q47-bundle/host.exe" 1100000 MZ
make_file "$TMP/q47-bundle/app.plan" 200000
make_file "$TMP/q47-bundle/koko_logic.dll" 200000 MZ
poke "$TMP/q47-bundle/koko_logic.dll" 88 '\007\001'
make_win_fonts "$TMP/q47-bundle"
run python3 "$ROOT/scripts/bundle-windows-exe.py" \
  "$TMP/q47-bundle/host.exe" "$TMP/q47-bundle/app.plan" \
  "$TMP/q47-bundle/koko_logic.dll" "$TMP/q47-bundle/fonts" \
  "$TMP/q47-bundle/koko.exe"
expect_status "bundler ROM dll rejected" 2
make_file "$TMP/q47-bundle/koko_logic.dll" 200000 MZ
ln "$TMP/q47-bundle/koko_logic.dll" "$TMP/q47-bundle/plan-link.plan"
run python3 "$ROOT/scripts/bundle-windows-exe.py" \
  "$TMP/q47-bundle/host.exe" "$TMP/q47-bundle/plan-link.plan" \
  "$TMP/q47-bundle/koko_logic.dll" "$TMP/q47-bundle/fonts" \
  "$TMP/q47-bundle/koko.exe"
expect_status "bundler hardlinked plan/dll rejected" 2
# Collect mirrors it too.
mkdir -p "$TMP/q47-collect/build"
make_file "$TMP/q47-collect/build/koko.exe" 200000 MZ
poke "$TMP/q47-collect/build/koko.exe" 104 '\000\000\000\000'
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/q47-collect" "$ROOT"
expect_status "collect entry-point-zero exe rejected" 1
# Every section is mapped, not just the entry one: a sibling
# section past EOF, over the headers, claiming the same raw
# bytes or virtual range as .text (or the header page, or
# wrapping past 4GiB) passed beside one good .text while the
# loader refuses the image. Disjoint and BSS siblings are the
# valid controls.
stamp_sibling() { # <file> <variant>
  python3 - "$1" "$2" <<'PYEOF2'
import struct, sys
path, variant = sys.argv[1], sys.argv[2]
data = bytearray(open(path, "rb").read())
struct.pack_into("<H", data, 70, 2)  # two sections
# Shrink .text (header at 328) so a disjoint sibling fits.
struct.pack_into("<I", data, 336, 0x10000)  # virtual size
struct.pack_into("<I", data, 344, 0x10000)  # raw size
vsize, va, raw_size, raw_ptr = 0x1000, 0x20000, 0x1000, 99840
if variant == "bss":
    raw_size, raw_ptr = 0, 0
elif variant == "past-eof":
    raw_ptr = len(data) - 500
elif variant == "raw-overlap":
    raw_ptr = 512
elif variant == "va-overlap":
    va = 0x8000
elif variant == "va-zero":
    va = 0
elif variant == "over-headers":
    raw_ptr, raw_size = 100, 0x100
elif variant == "va-wrap":
    va, vsize = 0xFFFFF000, 0x2000
data[368:376] = b".data\0\0\0"
struct.pack_into("<IIII", data, 376, vsize, va, raw_size,
                 raw_ptr)
struct.pack_into("<I", data, 404, 0x40000040)
open(path, "wb").write(bytes(data))
PYEOF2
}
for v in valid bss; do
  d=$(q47_lib "pe-sibling-$v")
  make_file "$d/libkoko_logic.dll" 200000 MZ
  stamp_sibling "$d/libkoko_logic.dll" "$v"
  verify release-lib "$d"
  expect_status "release-lib $v sibling section passes" 0
done
for v in past-eof raw-overlap va-overlap va-zero \
         over-headers va-wrap; do
  d=$(q47_lib "pe-sibling-$v")
  make_file "$d/libkoko_logic.dll" 200000 MZ
  stamp_sibling "$d/libkoko_logic.dll" "$v"
  verify release-lib "$d"
  expect_status "release-lib sibling section $v rejected" 1
done
# The bundler, collect, and dry-run mirror the same gate.
make_file "$TMP/q47-bundle/host.exe" 1100000 MZ
stamp_sibling "$TMP/q47-bundle/host.exe" past-eof
run python3 "$ROOT/scripts/bundle-windows-exe.py" \
  "$TMP/q47-bundle/host.exe" "$TMP/q47-bundle/app.plan" \
  "$TMP/q47-bundle/koko_logic.dll" "$TMP/q47-bundle/fonts" \
  "$TMP/q47-bundle/koko.exe"
expect_status "bundler sibling section past EOF rejected" 2
make_file "$TMP/q47-collect/build/koko.exe" 200000 MZ
stamp_sibling "$TMP/q47-collect/build/koko.exe" va-overlap
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/q47-collect" "$ROOT"
expect_status "collect sibling VA overlap rejected" 1
d=$(q47_lib dry-sibling); make_file "$d/libkoko_logic.dll" 200000 MZ
verify release-lib "$d"
expect_status "dry-run sibling fixture verifies real" 0
stamp_sibling "$d/libkoko_logic.dll" raw-overlap
regen_sums "$d"; update_manifest_hash "$d" libkoko_logic.dll
run bash "$ROOT/scripts/release/dry-run.sh" "$d"
expect_status "dry-run sibling raw overlap forged real rejected" 1
# The optional header is the loader's map, and it was never
# read past subsystem/entry: zero or non-power alignments,
# SizeOfImage smaller than the sections, headers claiming
# section bytes, commit over reserve, reserved fields set,
# a directory count running into the section table, and
# import/TLS/certificate directories pointing past EOF,
# into BSS, or over section data all passed beside one
# good .text. Directories backed by section raw bytes (or
# the headers, for bound imports), a real certificate
# table in the overlay, and fewer declared directories
# are the valid controls.
stamp_opt() { # <file> <variant>
  python3 - "$1" "$2" <<'PYEOF2'
import struct, sys
path, variant = sys.argv[1], sys.argv[2]
data = bytearray(open(path, "rb").read())
def shrink_text():
    struct.pack_into("<I", data, 336, 0x10000)
    struct.pack_into("<I", data, 344, 0x10000)
if variant == "image-base-zero":
    struct.pack_into("<Q", data, 112, 0)
elif variant == "image-base-unaligned":
    struct.pack_into("<Q", data, 112, 0x140001000)
elif variant == "section-align-zero":
    struct.pack_into("<I", data, 120, 0)
elif variant == "section-align-nonpow2":
    struct.pack_into("<I", data, 120, 0x1800)
elif variant == "file-align-small":
    struct.pack_into("<I", data, 124, 256)
elif variant == "file-align-nonpow2":
    struct.pack_into("<I", data, 124, 0x300)
elif variant == "align-order":
    struct.pack_into("<II", data, 120, 0x200, 0x400)
elif variant == "size-of-image-small":
    struct.pack_into("<I", data, 144, 0x1000)
elif variant == "size-of-image-unaligned":
    struct.pack_into("<I", data, 144, 0x32800)
elif variant == "size-of-headers-small":
    struct.pack_into("<I", data, 148, 0)
elif variant == "size-of-headers-over-raw":
    struct.pack_into("<I", data, 148, 1024)
elif variant == "stack-commit-over":
    struct.pack_into("<Q", data, 168, 0x200000)
elif variant == "heap-reserve-zero":
    struct.pack_into("<Q", data, 176, 0)
elif variant == "win32-version":
    struct.pack_into("<I", data, 136, 1)
elif variant == "loader-flags":
    struct.pack_into("<I", data, 192, 1)
elif variant == "num-dirs-17":
    struct.pack_into("<I", data, 196, 17)
elif variant == "num-dirs-over-opt":
    struct.pack_into("<H", data, 84, 200)
elif variant == "import-past-eof":
    # Past the mapped section at any fixture size: a fixed
    # 0x90000 lands inside the 1.1MB bundler host fixture.
    struct.pack_into("<II", data, 208,
                     0x1000 + len(data) + 0x10000, 0x100)
elif variant == "import-bss":
    shrink_text()
    struct.pack_into("<H", data, 70, 2)
    data[368:376] = b".data\0\0\0"
    struct.pack_into("<IIII", data, 376, 0x1000, 0x20000, 0, 0)
    struct.pack_into("<I", data, 404, 0x40000040)
    struct.pack_into("<II", data, 208, 0x20000, 0x40)
elif variant == "tls-half-empty":
    struct.pack_into("<II", data, 272, 0x1000, 0)
elif variant == "architecture-dir":
    struct.pack_into("<II", data, 256, 0x1000, 8)
elif variant == "reserved-dir":
    struct.pack_into("<II", data, 320, 0x1000, 8)
elif variant == "global-ptr-size":
    struct.pack_into("<II", data, 264, 0x1000, 4)
elif variant == "cert-past-eof":
    struct.pack_into("<II", data, 232, len(data) - 8, 0x100)
elif variant == "cert-over-section":
    struct.pack_into("<II", data, 232, 512, 0x100)
elif variant == "cert-bad-length":
    shrink_text()
    struct.pack_into("<II", data, 232, 150000, 256)
    struct.pack_into("<IHH", data, 150000, 4096, 0x200, 2)
elif variant == "section-va-unaligned":
    struct.pack_into("<I", data, 104, 0x1800)
    struct.pack_into("<I", data, 340, 0x1800)
elif variant == "section-raw-unaligned":
    shrink_text()
    struct.pack_into("<I", data, 348, 768)
elif variant == "entry-past-mapped":
    struct.pack_into("<I", data, 336, 0x1000)
    struct.pack_into("<I", data, 104, 0x3000)
elif variant == "import-in-section":
    struct.pack_into("<II", data, 208, 0x1100, 0x40)
elif variant == "bound-import-in-headers":
    struct.pack_into("<II", data, 288, 368, 8)
elif variant == "global-ptr-valid":
    struct.pack_into("<II", data, 264, 0x1100, 0)
elif variant == "cert-valid":
    shrink_text()
    struct.pack_into("<II", data, 232, 150000, 256)
    struct.pack_into("<IHH", data, 150000, 256, 0x200, 2)
elif variant == "fewer-dirs":
    struct.pack_into("<I", data, 196, 1)
open(path, "wb").write(bytes(data))
PYEOF2
}
for v in import-in-section bound-import-in-headers \
         global-ptr-valid cert-valid fewer-dirs; do
  d=$(q47_lib "pe-opt-$v")
  make_file "$d/libkoko_logic.dll" 200000 MZ
  stamp_opt "$d/libkoko_logic.dll" "$v"
  verify release-lib "$d"
  expect_status "release-lib $v passes" 0
done
for v in image-base-zero image-base-unaligned \
         section-align-zero section-align-nonpow2 \
         file-align-small file-align-nonpow2 align-order \
         size-of-image-small size-of-image-unaligned \
         size-of-headers-small size-of-headers-over-raw \
         stack-commit-over heap-reserve-zero win32-version \
         loader-flags num-dirs-17 num-dirs-over-opt \
         import-past-eof import-bss tls-half-empty \
         architecture-dir reserved-dir global-ptr-size \
         cert-past-eof cert-over-section cert-bad-length \
         section-va-unaligned section-raw-unaligned \
         entry-past-mapped; do
  d=$(q47_lib "pe-opt-$v")
  make_file "$d/libkoko_logic.dll" 200000 MZ
  stamp_opt "$d/libkoko_logic.dll" "$v"
  verify release-lib "$d"
  expect_status "release-lib optional header $v rejected" 1
done
# The bundler, collect, dry-run, and installer gates mirror
# the same map check.
make_file "$TMP/q47-bundle/host.exe" 1100000 MZ
stamp_opt "$TMP/q47-bundle/host.exe" import-past-eof
run python3 "$ROOT/scripts/bundle-windows-exe.py" \
  "$TMP/q47-bundle/host.exe" "$TMP/q47-bundle/app.plan" \
  "$TMP/q47-bundle/koko_logic.dll" "$TMP/q47-bundle/fonts" \
  "$TMP/q47-bundle/koko.exe"
expect_status "bundler import directory past EOF rejected" 2
make_file "$TMP/q47-collect/build/koko.exe" 200000 MZ
stamp_opt "$TMP/q47-collect/build/koko.exe" size-of-image-small
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/q47-collect" "$ROOT"
expect_status "collect size-of-image too small rejected" 1
d=$(q47_lib dry-opt); make_file "$d/libkoko_logic.dll" 200000 MZ
verify release-lib "$d"
expect_status "dry-run optional fixture verifies real" 0
stamp_opt "$d/libkoko_logic.dll" section-align-zero
regen_sums "$d"; update_manifest_hash "$d" libkoko_logic.dll
run bash "$ROOT/scripts/release/dry-run.sh" "$d"
expect_status "dry-run zero section alignment forged real rejected" 1
cp -R "$TMP/win-real" "$TMP/win-setup-import-past-eof"
stamp_opt "$TMP/win-setup-import-past-eof/koko-setup.exe" \
  import-past-eof
verify windows-exact "$TMP/win-setup-import-past-eof"
expect_status "windows-exact installer import past EOF rejected" 1

echo "== zip entry gates =="
# A payload zip is every entry, not the matched one: traversal,
# duplicate, symlink, encrypted, exotic-method or forged
# sibling entries beside a real Info.plist shipped as the app.
python3 - "$TMP" <<'PYEOF2'
import os, struct, sys, warnings, zipfile
root = sys.argv[1]
def build(name, add):
    d = os.path.join(root, "q47-zip-" + name)
    os.makedirs(d, exist_ok=True)
    open(os.path.join(d, "macos-build.log"), "w").write("built\n")
    path = os.path.join(d, "Koko-macos-unsigned-x.zip")
    with warnings.catch_warnings():
        warnings.simplefilter("ignore")
        with zipfile.ZipFile(path, "w", zipfile.ZIP_STORED) as z:
            z.writestr("Koko.app/Contents/Info.plist", b"x" * 1024)
            add(z)
            z.writestr("pad.bin", b"\0" * 1100000)
    return path
def patch(path, fn):
    data = bytearray(open(path, "rb").read())
    fn(data)
    open(path, "wb").write(bytes(data))
build("traversal", lambda z: z.writestr("../evil.txt", b"x"))
build("absolute", lambda z: z.writestr("/evil.txt", b"x"))
build("backslash", lambda z: z.writestr("a\\evil.txt", b"x"))
build("duplicate", lambda z: z.writestr(
    "Koko.app/Contents/Info.plist", b"y" * 1024))
def symlink(z):
    info = zipfile.ZipInfo("Koko.app/Contents/link")
    info.create_system = 3
    info.external_attr = 0o120777 << 16
    z.writestr(info, b"/etc/passwd")
build("symlink", symlink)
build("bzip2", lambda z: z.writestr(
    "extra.bin", b"x" * 4096, compress_type=zipfile.ZIP_BZIP2))
p = build("crc", lambda z: None)
patch(p, lambda d: d.__setitem__(14, d[14] ^ 0xFF))
def encrypt(d):
    d[6] |= 1
    cd = d.find(b"PK\x01\x02")
    d[cd + 8] |= 1
p = build("encrypted", lambda z: None)
patch(p, encrypt)
def overlap(d):
    first = d.find(b"PK\x01\x02")
    second = d.find(b"PK\x01\x02", first + 4)
    struct.pack_into("<I", d, second + 42, 0)
p = build("overlap", lambda z: z.writestr("other.bin", b"z" * 64))
patch(p, overlap)
PYEOF2
for z in traversal absolute backslash duplicate symlink bzip2 \
         crc encrypted overlap; do
  verify macos "$TMP/q47-zip-$z"
  expect_status "macos zip $z entry rejected" 1
done
# Collect: the same traversal entry in an apk.
mkdir -p "$TMP/q47-apk/build"
python3 - "$TMP/q47-apk/build/koko.apk" <<'PYEOF2'
import sys, zipfile
with zipfile.ZipFile(sys.argv[1], "w", zipfile.ZIP_STORED) as z:
    z.writestr("AndroidManifest.xml", b"x" * 1024)
    z.writestr("../evil.txt", b"x")
    z.writestr("pad.bin", b"\0" * 200000)
PYEOF2
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" android build' _ "$TMP/q47-apk" "$ROOT"
expect_status "collect apk traversal entry rejected" 1
# Refusal marker must not write through a symlink.
mkdir -p "$TMP/q47-refusal"
make_text "$TMP/q47-refusal/macos-build.log" "refused"
make_text "$TMP/q47-victim.txt" "victim"
ln -s "$TMP/q47-victim.txt" "$TMP/q47-refusal/NOT-A-BUILD.txt"
verify macos "$TMP/q47-refusal"
expect_status "refusal symlink marker invalid" 1
run cat "$TMP/q47-victim.txt"
expect_contains "refusal marker did not write through symlink" "victim"

echo "== log spelling gates =="
for spelling in 'error(s): 2' 'warning(s): 5' 'warnings total: 5' \
                '5 total warnings' 'warning count: 5'; do
  printf '%s\nok\n' "$spelling" > "$TMP/q47-exact.log"
  run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q47-exact.log"
  expect_status "exact summary '$spelling' counted" 1
done
printf 'warning\302\240: x\nwarning: y\n' > "$TMP/q47-exact.log"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q47-exact.log"
expect_status "exact NBSP diagnostic counted" 1
printf 'warn\342\200\213ing: x\nwarning: y\n' > "$TMP/q47-exact.log"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q47-exact.log"
expect_status "exact zero-width diagnostic counted" 1
# A decorated FAIL spliced beside the canonical PASS.
head -n 6 "$perf_log" > "$TMP/q47-perf.log"
printf '\033[31mperf gate: FAIL\033[0m\nperf gate: PASS\n' \
  >> "$TMP/q47-perf.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" "$TMP/q47-perf.log"
expect_status "perf ANSI FAIL spliced rejected" 1
head -n 6 "$perf_log" > "$TMP/q47-perf.log"
printf '\357\273\277perf gate: FAIL\nperf gate: PASS\n' \
  >> "$TMP/q47-perf.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" "$TMP/q47-perf.log"
expect_status "perf BOM FAIL spliced rejected" 1
head -n 6 "$perf_log" > "$TMP/q47-perf.log"
printf '\302\240perf gate: FAIL\nperf gate: PASS\n' \
  >> "$TMP/q47-perf.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" "$TMP/q47-perf.log"
expect_status "perf NBSP FAIL spliced rejected" 1

echo "== perf coverage gates =="
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i '/^  perf:/,/^  deny:/ s/runs-on: ubuntu-24.04/runs-on: windows-latest/' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage runs-on change rejected" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i '/check-perf-medians/a\        run: echo tamper' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage extra run step rejected" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i 's/^env:/env:\n  BASH_ENV: \/tmp\/evil.sh/' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage BASH_ENV rejected" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
python3 - "$covfix/.github/workflows/ci.yml" <<'PYEOF2'
import sys
path = sys.argv[1]
text = open(path).read()
perf = text.index("\n  perf:")
checkout = text.index("uses: actions/checkout@", perf)
line_end = text.index("\n", checkout)
text = text[:line_end] + "\n        with:\n          ref: main~50" \
    + text[line_end:]
open(path, "w").write(text)
PYEOF2
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage checkout ref rejected" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"

echo "== measure-idle range gates =="
run bash "$ROOT/scripts/release/measure-idle.sh" $$ 0.2 \
  999999999999999999999
expect_status "idle absurd budget rejected" 2
run bash "$ROOT/scripts/release/measure-idle.sh" $$ 999999999 1
expect_status "idle absurd window rejected" 2
write_stat 9999999999999999 555
run env KOKO_PROC_ROOT="$procfix" \
  bash "$ROOT/scripts/release/measure-idle.sh" 4242 0.2 50
expect_status "idle overflowing tick field rejected" 1

echo "== parity metadata gates =="
python3 - "$TMP" <<'PYEOF2'
import struct, sys, zlib
root = sys.argv[1]
def chunk(t, payload):
    return (struct.pack(">I", len(payload)) + t + payload
            + struct.pack(">I", zlib.crc32(t + payload) & 0xFFFFFFFF))
def png(extra=b"", color=2, palette=b""):
    ihdr = struct.pack(">IIBBBBB", 2, 2, 8, color, 0, 0, 0)
    raw = (b"\x00\xff\x00\x00\x00\xff\x00\x00\x00\x00\xff\xff\xff\xff"
           if color == 2 else b"\x00\x00\x01\x00\x01\x00")
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + extra
            + palette + chunk(b"IDAT", zlib.compress(raw))
            + chunk(b"IEND", b""))
plte = chunk(b"PLTE", b"\xff\x00\x00\x00\xff\x00")
cases = {
    "hist": png(plte + chunk(b"hIST", b"\x00\x01"), color=3),
    "chrm": png(chunk(b"cHRM", struct.pack(">8I", *([0] * 8)))),
    "iccp": png(chunk(b"iCCP", b"name\x00\x00"
                      + zlib.compress(b"garbage profile"))),
    "exif": png(chunk(b"eXIf", b"MM\x00*\x00\x00\x10\x00")),
    "splt": png(chunk(b"sPLT", b"name\x00\x07garbage")),
    "scal": png(chunk(b"sCAL", b"\x01inf\x001")),
    "time": png(chunk(b"tIME", struct.pack(">HBBBBB",
                                           2026, 13, 1, 0, 0, 0))),
    "gama-plte": png(plte + chunk(b"gAMA",
                                   struct.pack(">I", 45455)),
                     color=3),
}
for name, data in cases.items():
    open(root + "/q47-" + name + "-a.png", "wb").write(data)
    open(root + "/q47-" + name + "-b.png", "wb").write(data)
PYEOF2
for bad in hist chrm iccp exif splt scal time gama-plte; do
  run python3 "$ROOT/scripts/parity/compare.py" pair \
    "$TMP/q47-$bad-a.png" "$TMP/q47-$bad-b.png"
  expect_status "parity malformed $bad rejected" 2
done

echo "== q48 silent-pass gates =="
# Unicode-space / soft-hyphen / formfeed / fullwidth-colon
# decoration split the diagnostic word or its separator and
# counted zero; the byte-range normalization also matched
# nothing under a UTF-8 locale until LC_ALL=C pinned it.
printf 'warning\342\200\203: one\nwarning\342\200\203: two\n' \
  > "$TMP/q48-exact.log"
LC_ALL=C.UTF-8 run bash "$ROOT/scripts/check-exact-warnings.sh" \
  "$TMP/q48-exact.log"
expect_status "exact em-space diagnostic counted (UTF-8 locale)" 1
printf 'warn\302\255ing: one\nwarn\302\255ing: two\n' \
  > "$TMP/q48-exact.log"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q48-exact.log"
expect_status "exact soft-hyphen diagnostic counted" 1
printf 'warning\014: one\nwarning\014: two\n' > "$TMP/q48-exact.log"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q48-exact.log"
expect_status "exact formfeed diagnostic counted" 1
printf 'warning\357\274\232 one\nwarning\357\274\232 two\n' \
  > "$TMP/q48-exact.log"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q48-exact.log"
expect_status "exact fullwidth-colon diagnostic counted" 1
printf 'warn: one\nwarn: two\n' > "$TMP/q48-exact.log"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q48-exact.log"
expect_status "exact warn abbreviation counted" 1
printf 'err: broken\n' > "$TMP/q48-exact.log"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q48-exact.log"
expect_status "exact err abbreviation rejected" 1
printf 'warnings found: 5\n' > "$TMP/q48-exact.log"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q48-exact.log"
expect_status "exact warnings-found summary counted" 1
printf 'warning; one\nwarning; two\n' > "$TMP/q48-exact.log"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q48-exact.log"
expect_status "exact semicolon diagnostic counted" 1
# The same decoration hid a spliced perf FAIL / extra
# measurement from the drift spellings.
head -n 6 "$perf_log" > "$TMP/q48-perf.log"
printf 'perf\342\200\214 gate: FAIL\nperf gate: PASS\n' \
  >> "$TMP/q48-perf.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" "$TMP/q48-perf.log"
expect_status "perf ZWNJ FAIL spliced rejected" 1
head -n 6 "$perf_log" > "$TMP/q48-perf.log"
printf 'perf\342\200\203gate: FAIL\nperf gate: PASS\n' \
  >> "$TMP/q48-perf.log"
LC_ALL=C.UTF-8 run bash "$ROOT/scripts/release/check-perf-medians.sh" \
  "$TMP/q48-perf.log"
expect_status "perf em-space FAIL spliced rejected (UTF-8 locale)" 1
head -n 6 "$perf_log" > "$TMP/q48-perf.log"
printf 'extra: medi\302\255an 9.999 ms, budget 8.333 ms, FAIL\nperf gate: PASS\n' \
  >> "$TMP/q48-perf.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" "$TMP/q48-perf.log"
expect_status "perf soft-hyphen measurement rejected" 1
# Alternate TOML spellings redefining the guarded tables/keys
# beside the canonical ones: dotted, inline, array-of-tables,
# quoted segment, version subtable, duplicate member.
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\npackage.version = "9.9.9"\n\n[workspace.package]\nversion = "0.1.0"\n' \
  > "$VFIX/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version dotted package.version rejected" 1
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\npackage = { version = "9.9.9" }\n\n[workspace.package]\nversion = "0.1.0"\n' \
  > "$VFIX/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version inline package table rejected" 1
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n\n[[workspace.package]]\nversion = "9.9.9"\n' \
  > "$VFIX/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version array workspace.package rejected" 1
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n\n[workspace."package"]\nversion = "9.9.9"\n' \
  > "$VFIX/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version quoted table segment rejected" 1
printf '[workspace]\nmembers = ["crates/x", "./crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n' \
  > "$VFIX/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version duplicate member rejected" 1
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n' \
  > "$VFIX/Cargo.toml"
printf '[package]\nversion.workspace = true\n\n[package.version]\nworkspace = false\n' \
  > "$VFIX/crates/x/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version member version subtable rejected" 1
printf '[package]\nversion.workspace = true\n\n[[package]]\nversion = "9.9.9"\n' \
  > "$VFIX/crates/x/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version member array package rejected" 1
printf '[package]\nversion.workspace = true\n' \
  > "$VFIX/crates/x/Cargo.toml"
printf '[package]\nversion = "0.1.0"\nversion.workspace = true\n' \
  > "$VFIX/mvp/tauri/src-tauri/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version tauri dotted version rejected" 1
printf '[package]\nversion = "0.1.0"\n' \
  > "$VFIX/mvp/tauri/src-tauri/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version fixture restored after q48" 0
# YAML spellings that keep every guarded step text while the
# perf gate never runs or measures another tree.
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i '/^  perf:/a\    needs: [nonexistent]' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage needs rejected" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
python3 - "$covfix/.github/workflows/ci.yml" <<'PYEOF2'
import sys
path = sys.argv[1]
text = open(path).read()
text = "x-bad: &bad\n  continue-on-error: true\n" + text
text = text.replace("  perf:\n", "  perf:\n    <<: *bad\n", 1)
open(path, "w").write(text)
PYEOF2
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage merge key rejected" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
python3 - "$covfix/.github/workflows/ci.yml" <<'PYEOF2'
import sys
path = sys.argv[1]
text = open(path).read()
text = "x-env: &evilenv\n  BASH_ENV: /tmp/evil.sh\n" + text
text = text.replace("env:\n", "env:\n  <<: *evilenv\n", 1)
open(path, "w").write(text)
PYEOF2
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage env merge key rejected" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
python3 - "$covfix/.github/workflows/ci.yml" <<'PYEOF2'
import sys
path = sys.argv[1]
text = open(path).read()
perf = text.index("\n  perf:")
checkout = text.index("uses: actions/checkout@", perf)
line_end = text.index("\n", checkout)
text = text[:line_end] + "\n        with:\n          repository: evil/other" \
    + text[line_end:]
open(path, "w").write(text)
PYEOF2
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage checkout repository rejected" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i '/^  perf:/a\    uses: ./.github/workflows/other.yml' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage job uses rejected" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage fixture restored after q48" 0
# Stereo and APNG frame chunks: ignored chunks compared a
# stereo/animated capture as a flat still.
python3 - "$TMP" <<'PYEOF2'
import struct, sys, zlib
root = sys.argv[1]
def chunk(t, payload):
    return (struct.pack(">I", len(payload)) + t + payload
            + struct.pack(">I", zlib.crc32(t + payload) & 0xFFFFFFFF))
def png(extra=b""):
    ihdr = struct.pack(">IIBBBBB", 2, 2, 8, 2, 0, 0, 0)
    raw = b"\x00\xff\x00\x00\x00\xff\x00\x00\x00\x00\xff\xff\xff\xff"
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + extra
            + chunk(b"IDAT", zlib.compress(raw))
            + chunk(b"IEND", b""))
open(root + "/q48-ster-a.png", "wb").write(png(chunk(b"sTER", b"\x00")))
open(root + "/q48-ster-b.png", "wb").write(png())
for name, extra in (("ster-bad", chunk(b"sTER", b"\x07")),
                    ("fctl", chunk(b"fcTL", b"\0" * 26)),
                    ("fdat", chunk(b"fdAT", b"\0" * 10))):
    open(root + "/q48-" + name + "-a.png", "wb").write(png(extra))
    open(root + "/q48-" + name + "-b.png", "wb").write(png(extra))
PYEOF2
run python3 "$ROOT/scripts/parity/compare.py" pair \
  "$TMP/q48-ster-a.png" "$TMP/q48-ster-b.png"
expect_status "parity sTER difference rejected" 2
for bad in ster-bad fctl fdat; do
  run python3 "$ROOT/scripts/parity/compare.py" pair \
    "$TMP/q48-$bad-a.png" "$TMP/q48-$bad-b.png"
  expect_status "parity malformed $bad rejected" 2
done

echo "== q49 silent-pass gates =="
# Plural / (s) per-diagnostic spellings counted zero.
printf 'check ok\nerror(s): boom\n' > "$TMP/q49-exact.log"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q49-exact.log"
expect_status "exact error(s) diagnostic rejected" 1
printf 'warnings: one\nwarnings: two\n' > "$TMP/q49-exact.log"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q49-exact.log"
expect_status "exact warnings: diagnostics counted" 1
# A verdict not at line start, or after a bare CR, was ignored
# beside the canonical PASS.
for verdict in 'perf gate : FAIL' 'perf-gate: FAIL' \
               '2026-12-20T13:00:00Z perf gate: FAIL'; do
  head -n 6 "$perf_log" > "$TMP/q49-perf.log"
  printf '%s\nperf gate: PASS\n' "$verdict" >> "$TMP/q49-perf.log"
  run bash "$ROOT/scripts/release/check-perf-medians.sh" "$TMP/q49-perf.log"
  expect_status "perf verdict '$verdict' rejected" 1
done
head -n 6 "$perf_log" > "$TMP/q49-perf.log"
printf 'building...\rperf gate: FAIL\nperf gate: PASS\n' \
  >> "$TMP/q49-perf.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" "$TMP/q49-perf.log"
expect_status "perf CR-spliced FAIL rejected" 1
# check-version: "version" in JSON value position, duplicate
# member under // and /./ spellings, indented duplicate tables.
printf '{"name": "version": "0.1.0"}\n' \
  > "$VFIX/mvp/tauri/src-tauri/tauri.conf.json"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version json version in value position rejected" 1
printf '{"name": "version", "version": "0.1.0"}\n' \
  > "$VFIX/mvp/tauri/src-tauri/tauri.conf.json"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version json plain version value passes" 0
printf '{"version": "0.1.0"}\n' \
  > "$VFIX/mvp/tauri/src-tauri/tauri.conf.json"
for dup in 'crates//x' 'crates/./x'; do
  printf '[workspace]\nmembers = ["crates/x", "%s", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n' \
    "$dup" > "$VFIX/Cargo.toml"
  run bash "$VFIX/scripts/release/check-version.sh"
  expect_status "check-version duplicate member '$dup' rejected" 1
done
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n\n  [workspace]\nmembers = ["crates/evil"]\n' \
  > "$VFIX/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version indented duplicate workspace rejected" 1
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n' \
  > "$VFIX/Cargo.toml"
printf '[package]\nversion.workspace = true\n\n\t[package]\nversion = "9.9.9"\n' \
  > "$VFIX/crates/x/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version indented duplicate package rejected" 1
printf '[package]\nversion.workspace = true\n' \
  > "$VFIX/crates/x/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version fixture restored after q49" 0
# Perf coverage: trailing-comment trigger, block-scalar steps,
# printf -v ceilings reassignment.
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
python3 - "$covfix/.github/workflows/ci.yml" <<'PYEOF2'
import sys
path = sys.argv[1]
text = open(path).read()
text = text.replace("on:\n  push:\n    branches: [main]\n"
                    "  pull_request:\n",
                    "on: push # pull_request\n", 1)
open(path, "w").write(text)
PYEOF2
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage trailing-comment trigger rejected" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
python3 - "$covfix/.github/workflows/ci.yml" <<'PYEOF2'
import sys
path = sys.argv[1]
text = open(path).read()
text = text.replace(
    "      - name: Perf gate\n"
    "        run: cargo run --release -p koko-core "
    "--example perf_gate > perf-gate.log\n"
    "      - name: Perf medians (calibrated ceilings)\n"
    "        run: bash scripts/release/check-perf-medians.sh "
    "perf-gate.log\n",
    "    env:\n      NOTES: |\n"
    "        run: cargo run --release -p koko-core "
    "--example perf_gate > perf-gate.log\n"
    "        run: bash scripts/release/check-perf-medians.sh "
    "perf-gate.log\n", 1)
open(path, "w").write(text)
PYEOF2
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage block-scalar steps rejected" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
printf "\nprintf -v ceilings 'snapshot fold (1000 messages)|999.00|50.000'\n" \
  >> "$covfix/scripts/release/check-perf-medians.sh"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage printf -v ceilings rejected" 1
cp "$ROOT/scripts/release/check-perf-medians.sh" "$covfix/scripts/release/"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage fixture restored after q49" 0
# Suggested PLTE on RGB: same pixels, different palette.
python3 - "$TMP" <<'PYEOF2'
import struct, sys, zlib
root = sys.argv[1]
def chunk(t, payload):
    return (struct.pack(">I", len(payload)) + t + payload
            + struct.pack(">I", zlib.crc32(t + payload) & 0xFFFFFFFF))
def png(plte):
    ihdr = struct.pack(">IIBBBBB", 2, 1, 8, 2, 0, 0, 0)
    raw = b"\x00\xff\x00\x00\x00\xff\x00"
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr)
            + chunk(b"PLTE", plte)
            + chunk(b"IDAT", zlib.compress(raw))
            + chunk(b"IEND", b""))
open(root + "/q49-plte-a.png", "wb").write(
    png(b"\xff\x00\x00\x00\xff\x00"))
open(root + "/q49-plte-b.png", "wb").write(
    png(b"\x00\x00\xff\xff\xff\x00"))
PYEOF2
run python3 "$ROOT/scripts/parity/compare.py" pair \
  "$TMP/q49-plte-a.png" "$TMP/q49-plte-b.png"
expect_status "parity suggested PLTE difference rejected" 2
# Collect: symlinked sidecar tree walked, msi structure.
mkdir -p "$TMP/q49-collect/src" "$TMP/q49-evil-assets"
make_file "$TMP/q49-collect/src/koko.exe" 200000 MZ
head -c 210000 /dev/zero | tr '\0' 'g' \
  > "$TMP/q49-evil-assets/evil.dll"
ln -s "$TMP/q49-evil-assets" "$TMP/q49-collect/src/assets"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows src src/koko.exe' _ "$TMP/q49-collect" "$ROOT"
expect_status "collect symlinked sidecar garbage dll rejected" 1
mkdir -p "$TMP/q49-msi/src"
python3 - "$TMP/q49-msi/src/koko.msi" <<'PYEOF2'
import sys
open(sys.argv[1], "wb").write(
    bytes.fromhex("d0cf11e0a1b11ae1") + b"\0" * 200000)
PYEOF2
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows src src/koko.msi' _ "$TMP/q49-msi" "$ROOT"
expect_status "collect signature-only msi rejected" 1
python3 - "$TMP/q49-msi/src/koko.msi" <<'PYEOF2'
import struct, sys
sector = 512
data = bytearray(512 + sector * 200)
data[0:8] = bytes.fromhex("d0cf11e0a1b11ae1")
struct.pack_into("<HHHHH", data, 24, 0x003e, 3, 0xfffe, 9, 6)
struct.pack_into("<I", data, 44, 1)      # num FAT sectors
struct.pack_into("<I", data, 48, 1)      # first directory sector
struct.pack_into("<I", data, 56, 4096)   # mini stream cutoff
struct.pack_into("<I", data, 76, 0)      # DIFAT[0] = FAT sector 0
for i in range(1, 109):
    struct.pack_into("<I", data, 76 + i * 4, 0xFFFFFFFF)
dir_off = 512 + sector
name = "Root Entry".encode("utf-16-le") + b"\0\0"
data[dir_off:dir_off + len(name)] = name
struct.pack_into("<H", data, dir_off + 64, len(name))
data[dir_off + 66] = 5                   # root storage object
open(sys.argv[1], "wb").write(bytes(data))
PYEOF2
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows src src/koko.msi' _ "$TMP/q49-msi" "$ROOT"
expect_status "collect structured msi passes" 0
# Verify: ARM64 module beside x64 hosts (loose and bundled),
# reserved bundle entry name, GITHUB_OUTPUT hardlink.
cp -R "$TMP/win-real" "$TMP/q49-arm-loose"
printf '\144\252' | dd of="$TMP/q49-arm-loose/koko_logic.dll" \
  bs=1 seek=68 conv=notrunc 2>/dev/null
verify windows-exact "$TMP/q49-arm-loose"
expect_status "verify ARM64 loose dll rejected" 1
cp -R "$TMP/win-real" "$TMP/q49-arm-bundle"
cp -R "$TMP/win-real" "$TMP/q49-reserved-bundle"
python3 - "$TMP/q49-arm-bundle/koko.exe" \
  "$TMP/q49-reserved-bundle/koko.exe" <<'PYEOF2'
import struct, sys
def patch(path, fn):
    data = bytearray(open(path, "rb").read())
    payload_len = struct.unpack_from("<Q", data, len(data) - 20)[0]
    pos = len(data) - 36 - payload_len
    fn(data, pos)
    h = 14695981039346656037
    for b in data[pos:len(data) - 36]:
        h = ((h ^ b) * 1099511628211) & 0xFFFFFFFFFFFFFFFF
    struct.pack_into("<Q", data, len(data) - 8, h)
    open(path, "wb").write(bytes(data))
def arm(data, pos):
    at = data.index(b"koko_logic.dll", pos)
    struct.pack_into("<H", data, at + 14 + 8 + 68, 0xAA64)
def reserved(data, pos):
    at = data.index(b"fonts/Geist-Regular.ttf", pos)
    data[at:at + 23] = b"fonts/CON...........ttf"
patch(sys.argv[1], arm)
patch(sys.argv[2], reserved)
PYEOF2
verify windows-exact "$TMP/q49-arm-bundle"
expect_status "verify ARM64 bundled dll rejected" 1
verify windows-exact "$TMP/q49-reserved-bundle"
expect_status "verify reserved bundle font name rejected" 1
mkdir -p "$TMP/q49-hardlink"
make_text "$TMP/q49-hardlink/macos-build.log" "refused"
ln "$TMP/q49-hardlink/macos-build.log" "$TMP/q49-gh-out"
GITHUB_OUTPUT="$TMP/q49-gh-out" \
  run bash "$ROOT/scripts/verify-mvp-artifact.sh" macos \
  "$TMP/q49-hardlink"
expect_status "verify GITHUB_OUTPUT hardlink rejected" 2
# Dry-run: indented/extra-space duplicate headings, suffix-junk
# heading, inherited GIT_DIR pointing at an empty repo.
cp -R "$FIX" "$TMP/q49-dry"
(cd "$TMP/q49-dry" && git tag -d v0.1.0 >/dev/null)
printf '# Changelog\n\n## [Unreleased]\n\n## [0.1.0] - 2026-12-20\n\n  ## [0.1.0] - 2020-01-01\n' \
  > "$TMP/q49-dry/CHANGELOG.md"
run bash "$TMP/q49-dry/scripts/release/dry-run.sh"
expect_status "dry-run indented duplicate heading rejected" 1
printf '# Changelog\n\n## [Unreleased]\n\n##  [Unreleased]\n' \
  > "$TMP/q49-dry/CHANGELOG.md"
run bash "$TMP/q49-dry/scripts/release/dry-run.sh"
expect_status "dry-run extra-space duplicate Unreleased rejected" 1
printf '# Changelog\n\n## [0.1.0]9 - 2026-12-20\n' \
  > "$TMP/q49-dry/CHANGELOG.md"
run bash "$TMP/q49-dry/scripts/release/dry-run.sh"
expect_status "dry-run suffix-junk heading rejected" 1
mkdir -p "$TMP/q49-empty-repo"
(cd "$TMP/q49-empty-repo" && git init -q)
printf '# Changelog\n\n## [Unreleased]\n' \
  > "$TMP/q49-dry/CHANGELOG.md"
(cd "$TMP/q49-dry" && git tag v0.1.0)
run env GIT_DIR="$TMP/q49-empty-repo/.git" \
  bash "$TMP/q49-dry/scripts/release/dry-run.sh"
expect_status "dry-run inherited GIT_DIR does not hide tag" 1
# Measure-idle: exec or SIGSTOP mid-window.
bash -c 'sleep 0.3; exec sleep 10' &
q49_pid=$!
run bash "$ROOT/scripts/release/measure-idle.sh" "$q49_pid" 1 50
expect_status "idle exec mid-window rejected" 1
kill "$q49_pid" 2>/dev/null || true
sleep 10 &
q49_pid=$!
( sleep 0.2; kill -STOP "$q49_pid"; sleep 1.4;
  kill -CONT "$q49_pid" ) &
run bash "$ROOT/scripts/release/measure-idle.sh" "$q49_pid" 2 50
expect_status "idle stopped mid-window rejected" 1
kill "$q49_pid" 2>/dev/null || true

echo "== q50 zip integrity gates =="
# Zip structure was verified (central directory, local
# headers, ranges) but entry data never was: a directory
# over corrupt bytes counted as a payload in all three
# gates. make_raw_zip hand-builds a deflated payload entry
# plus a stored pad, one integrity lie per variant, with
# local and directory fields lying consistently so only
# decompressing the data can catch it.
make_raw_zip() { # <path> <variant> <pad-bytes> <entry>
  mkdir -p "$(dirname "$1")"
  python3 - "$1" "$2" "$3" "$4" <<'PYEOF'
import struct, sys, zlib
path, variant, pad = sys.argv[1], sys.argv[2], int(sys.argv[3])
payload = b"<plist>koko</plist>" * 64
co = zlib.compressobj(6, zlib.DEFLATED, -15)
stream = co.compress(payload) + co.flush()
crc = zlib.crc32(payload) & 0xFFFFFFFF
pad_data = b"\0" * pad
pad_crc = zlib.crc32(pad_data) & 0xFFFFFFFF
# name, method, flags, local-flags, crc, comp, uncomp,
# local-fields-zero, descriptor
main = [sys.argv[4].encode(), 8, 0, None, crc, stream,
        len(payload), False, None]
pad_e = [b"pad.bin", 0, 0, None, pad_crc, pad_data, pad,
         False, None]
if variant == "valid":
    pass
elif variant == "bad-crc":
    main[4] = crc ^ 0xFF
elif variant == "truncated-deflate":
    main[5] = stream[:len(stream) // 2]
elif variant == "corrupt-deflate":
    bad = bytearray(stream)
    bad[3] ^= 0xFF
    main[5] = bytes(bad)
elif variant == "size-under":
    main[6] = len(payload) - 1
elif variant == "size-over":
    main[6] = len(payload) + 100
elif variant == "trailing-garbage":
    main[5] = stream + b"junkjunk"
elif variant == "descriptor-valid":
    main[2] = 0x08
    main[7] = True
    main[8] = b"PK\x07\x08" + struct.pack(
        "<III", crc, len(stream), len(payload))
elif variant == "descriptor-lying":
    main[2] = 0x08
    main[7] = True
    main[8] = b"PK\x07\x08" + struct.pack(
        "<III", crc ^ 0xFF, len(stream), len(payload))
elif variant == "descriptor-missing":
    main[2] = 0x08
    main[7] = True
elif variant == "flag-mismatch":
    main[3] = 0x08
elif variant == "stored-bad-crc":
    pad_e[4] = pad_crc ^ 0xFF
else:
    sys.exit("unknown variant " + variant)
out = bytearray()
cd = []
for (name, method, flags, lflags, ecrc, comp, uncomp,
     lzero, desc) in (main, pad_e):
    offset = len(out)
    lf = flags if lflags is None else lflags
    if lzero:
        lcrc = lcomp = luncomp = 0
    else:
        lcrc, lcomp, luncomp = ecrc, len(comp), uncomp
    out += struct.pack("<IHHHHHIIIHH", 0x04034b50, 20, lf,
                       method, 0, 0, lcrc, lcomp, luncomp,
                       len(name), 0) + name + comp
    if desc:
        out += desc
    cd.append((name, method, flags, ecrc, len(comp), uncomp,
               offset))
cd_start = len(out)
for name, method, flags, ecrc, csize, uncomp, offset in cd:
    out += struct.pack("<IHHHHHHIIIHHHHHII", 0x02014b50, 20,
                       20, flags, method, 0, 0, ecrc, csize,
                       uncomp, len(name), 0, 0, 0, 0, 0,
                       offset) + name
out += struct.pack("<IHHHHIIH", 0x06054b50, 0, 0, len(cd),
                   len(cd), len(out) - cd_start, cd_start, 0)
open(path, "wb").write(bytes(out))
PYEOF
}
for variant in valid descriptor-valid; do
  d=$TMP/q50-mac-$variant
  make_text "$d/macos-build.log" "built"
  make_raw_zip "$d/Koko-macos-unsigned-abc.zip" "$variant" \
    1100000 "Koko.app/Contents/Info.plist"
  verify macos "$d"
  expect_status "macos zip $variant real" 0
  expect_contains "macos zip $variant status" "status=real"
done
for variant in bad-crc truncated-deflate corrupt-deflate \
    size-under size-over trailing-garbage descriptor-lying \
    descriptor-missing flag-mismatch stored-bad-crc; do
  d=$TMP/q50-mac-$variant
  make_text "$d/macos-build.log" "built"
  make_raw_zip "$d/Koko-macos-unsigned-abc.zip" "$variant" \
    1100000 "Koko.app/Contents/Info.plist"
  verify macos "$d"
  expect_status "macos zip $variant invalid" 1
  expect_contains "macos zip $variant named" "bad-zip:"
done
# The same integrity pass guards collect (apk/msix) and
# dry-run (downloaded artifact dirs), not just the verifier.
mkdir -p "$TMP/q50-collect/build"
make_raw_zip "$TMP/q50-collect/build/koko.apk" valid 200000 \
  "AndroidManifest.xml"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" android build' _ "$TMP/q50-collect" "$ROOT"
expect_status "collect deflated apk with manifest entry" 0
for variant in bad-crc size-under; do
  make_raw_zip "$TMP/q50-collect/build/koko.apk" "$variant" \
    200000 "AndroidManifest.xml"
  run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" android build' _ "$TMP/q50-collect" "$ROOT"
  expect_status "collect apk $variant rejected" 1
  expect_contains "collect apk $variant named" \
    "AndroidManifest.xml"
done
cp -R "$TMP/q50-mac-valid" "$TMP/q50-dry-valid"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/q50-dry-valid"
expect_status "dry-run deflated macos zip real" 0
cp -R "$TMP/q50-mac-valid" "$TMP/q50-dry-bad-crc"
make_raw_zip "$TMP/q50-dry-bad-crc/Koko-macos-unsigned-abc.zip" \
  bad-crc 1100000 "Koko.app/Contents/Info.plist"
regen_artifact "$TMP/q50-dry-bad-crc"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/q50-dry-bad-crc"
expect_status "dry-run macos zip bad-crc rejected" 1
expect_contains "dry-run bad-crc zip named" \
  "kind payload is absent"

echo "== gate drift spellings (round 51) =="
# Diagnostic separators/summaries/crash lines the exact-warning
# ceiling counted as zero, and verdict spellings the perf
# medians checker ignored beside a canonical PASS.
printf 'warning. one\nwarning. two\n' > "$TMP/log-dot"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-dot"
expect_status "warning-dot format counted" 1
printf 'warning -- one\nwarning -- two\n' > "$TMP/log-dashdash"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-dashdash"
expect_status "warning-dashdash format counted" 1
printf 'panic: boom\n' > "$TMP/log-panic"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-panic"
expect_status "panic log rejected" 1
printf "thread 'main' panicked at src/main.rs:1:1\n" > "$TMP/log-panicked"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-panicked"
expect_status "panicked-at log rejected" 1
printf 'warnings (5)\n' > "$TMP/log-summary-paren"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-summary-paren"
expect_status "warnings (5) summary counted as five" 1
printf 'warning(s) found: 5\n' > "$TMP/log-summary-found"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-summary-found"
expect_status "warning(s) found summary counted" 1
printf 'warning\342\200\250: one\nwarning\342\200\250: two\n' \
  > "$TMP/log-lsep"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-lsep"
expect_status "U+2028-separated warnings counted" 1
for verdict in 'perf_gate: FAIL' 'perf gate FAIL' 'FAIL'; do
  cp "$perf_log" "$TMP/perf-drift-verdict.log"
  printf '%s\n' "$verdict" >> "$TMP/perf-drift-verdict.log"
  run bash "$ROOT/scripts/release/check-perf-medians.sh" \
    "$TMP/perf-drift-verdict.log"
  expect_status "perf medians drift verdict '$verdict' caught" 1
done
# Perf coverage: an extra uses: step is unguarded code, the
# toolchain version is part of the calibration, and RUSTFLAGS
# in env recompiles the gate under the same step text.
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i 's|      - name: Perf gate|      - uses: ./.github/actions/patch-gate\n      - name: Perf gate|' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage extra uses step rejected" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i 's/toolchain: 1.100.1/toolchain: nightly/' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage toolchain drift rejected" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i 's|^  perf:|  perf:\n    env:\n      RUSTFLAGS: -C target-cpu=native|' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage job RUSTFLAGS rejected" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i 's|^env:|env:\n  RUSTFLAGS: -C target-cpu=native|' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf coverage workflow RUSTFLAGS rejected" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
# Mixed-case font suffix bundled into a koko.exe the artifact
# verifier rejects as unexpected-entry.
mkdir -p "$bs/mixed-fonts"
cp "$bs/fonts/Geist-Regular.ttf" "$bs/mixed-fonts/Geist.TtF"
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/mixed-fonts" "$bs/out.exe"
expect_status "bundle mixed-case font suffix rejected" 2

echo "== log normalization gates (round 53) =="
# C0/DEL/C1 controls and fullwidth ASCII split or respelled
# the diagnostic word and counted zero; slash/greater/equals/
# tilde separators, a quoted level and the #warning spelling
# did the same. Severe/alert/emergency/exception/traceback
# logs passed the ceiling like critical-only logs once did.
printf 'warn\001ing: one\nwarn\177ing: two\nwarn\302\201ing: three\n' \
  > "$TMP/log-controls"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-controls"
expect_status "control-split warnings counted" 1
expect_contains "control-split warning count" "warnings: 3"
printf '\357\275\227\357\275\201\357\275\222\357\275\216\357\275\211\357\275\216\357\275\207\357\274\232 one\n\357\275\227\357\275\201\357\275\222\357\275\216\357\275\211\357\275\216\357\275\207\357\274\232 two\n' \
  > "$TMP/log-fullwidth"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-fullwidth"
expect_status "fullwidth warnings counted" 1
expect_contains "fullwidth warning count" "warnings: 2"
printf 'warnings: \357\274\225\n' > "$TMP/log-fullwidth-summary"
run bash "$ROOT/scripts/check-exact-warnings.sh" \
  "$TMP/log-fullwidth-summary"
expect_status "fullwidth summary digit counted" 1
printf 'warning/ one\nwarning> two\nwarning= three\nwarning~ four\n#warning five\n' \
  > "$TMP/log-separators"
printf "'warning': six\n" >> "$TMP/log-separators"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-separators"
expect_status "separator-spelling warnings counted" 1
expect_contains "separator-spelling warning count" "warnings: 6"
for lvl in severe alert emergency exception; do
  printf '%s: boom\n' "$lvl" > "$TMP/log-level"
  run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-level"
  expect_status "$lvl exact log rejected" 1
done
printf 'Traceback (most recent call last):\n' > "$TMP/log-traceback"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-traceback"
expect_status "traceback exact log rejected" 1
# The perf medians checker lagged the exact-warning
# normalization family: bidi/NEL/DEL/fullwidth spliced FAIL
# lines beside the canonical PASS were ignored, as were the
# shortened gate:/perf: labels and FAIL (n measurements).
head -n 6 "$perf_log" > "$TMP/perf-bidi.log"
printf 'perf ga\342\200\252te: FAIL\nperf gate: PASS\n' \
  >> "$TMP/perf-bidi.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" \
  "$TMP/perf-bidi.log"
expect_status "perf bidi FAIL spliced rejected" 1
head -n 6 "$perf_log" > "$TMP/perf-nel.log"
printf 'perf gate\302\205: FAIL\nperf gate: PASS\n' \
  >> "$TMP/perf-nel.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" \
  "$TMP/perf-nel.log"
expect_status "perf NEL FAIL spliced rejected" 1
head -n 6 "$perf_log" > "$TMP/perf-del.log"
printf 'perf ga\177te: FAIL\nperf gate: PASS\n' \
  >> "$TMP/perf-del.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" \
  "$TMP/perf-del.log"
expect_status "perf DEL FAIL spliced rejected" 1
head -n 6 "$perf_log" > "$TMP/perf-fullwidth.log"
printf '\357\275\220\357\275\205\357\275\222\357\275\206 gate: FAIL\nperf gate: PASS\n' \
  >> "$TMP/perf-fullwidth.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" \
  "$TMP/perf-fullwidth.log"
expect_status "perf fullwidth FAIL spliced rejected" 1
for verdict in 'gate: FAIL' 'perf: FAIL' 'FAIL (2 measurements)'; do
  cp "$perf_log" "$TMP/perf-drift-verdict.log"
  printf '%s\n' "$verdict" >> "$TMP/perf-drift-verdict.log"
  run bash "$ROOT/scripts/release/check-perf-medians.sh" \
    "$TMP/perf-drift-verdict.log"
  expect_status "perf medians drift verdict '$verdict' caught" 1
done

echo "== silent-pass gates (round 55) =="
# PE subsystem: a native/EFI/WinCE image is structurally a
# PE with an entry point in an executable section, and every
# gate counted it as the Windows build; the loader refuses
# it as a Win32 app. All four PE checks must refuse it.
d=$(q47_lib pe-subsys-dll); make_file "$d/libkoko_logic.dll" 200000 MZ
poke "$d/libkoko_logic.dll" 156 '\001\000'
verify release-lib "$d"
expect_status "release-lib native-subsystem dll rejected" 1
expect_contains "native subsystem named" "bad-subsystem"
d=$(q47_lib pe-subsys-exe); make_file "$d/koko.exe" 200000 MZ
poke "$d/koko.exe" 156 '\012\000'
verify release-lib "$d"
expect_status "release-lib EFI-subsystem exe rejected" 1
mkdir -p "$TMP/q55-bundle/fonts"
make_file "$TMP/q55-bundle/host.exe" 1100000 MZ
make_file "$TMP/q55-bundle/app.plan" 200000
make_file "$TMP/q55-bundle/koko_logic.dll" 200000 MZ
make_win_fonts "$TMP/q55-bundle"
poke "$TMP/q55-bundle/host.exe" 156 '\012\000'
run python3 "$ROOT/scripts/bundle-windows-exe.py" \
  "$TMP/q55-bundle/host.exe" "$TMP/q55-bundle/app.plan" \
  "$TMP/q55-bundle/koko_logic.dll" "$TMP/q55-bundle/fonts" \
  "$TMP/q55-bundle/koko.exe"
expect_status "bundler EFI-subsystem host rejected" 2
make_file "$TMP/q55-bundle/host.exe" 1100000 MZ
poke "$TMP/q55-bundle/koko_logic.dll" 156 '\001\000'
run python3 "$ROOT/scripts/bundle-windows-exe.py" \
  "$TMP/q55-bundle/host.exe" "$TMP/q55-bundle/app.plan" \
  "$TMP/q55-bundle/koko_logic.dll" "$TMP/q55-bundle/fonts" \
  "$TMP/q55-bundle/koko.exe"
expect_status "bundler native-subsystem dll rejected" 2
mkdir -p "$TMP/q55-collect/build"
make_file "$TMP/q55-collect/build/koko.exe" 200000 MZ
poke "$TMP/q55-collect/build/koko.exe" 156 '\011\000'
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/q55-collect" "$ROOT"
expect_status "collect WinCE-subsystem exe rejected" 1
expect_contains "collect subsystem named" "subsystem"
d=$(q47_lib dry-subsys); make_file "$d/libkoko_logic.dll" 200000 MZ
verify release-lib "$d"
expect_status "dry-run subsystem fixture verifies real" 0
poke "$d/libkoko_logic.dll" 156 '\001\000'
regen_sums "$d"; update_manifest_hash "$d" libkoko_logic.dll
run bash "$ROOT/scripts/release/dry-run.sh" "$d"
expect_status "dry-run native-subsystem dll forged real rejected" 1
# Homoglyph diagnostics, unicode-digit summaries and
# spelled-out counts counted zero (or one) warnings.
printf 'w\320\260rning: x\nw\320\260rning: y\n' > "$TMP/log-homoglyph"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-homoglyph"
expect_status "cyrillic homoglyph warnings counted" 1
expect_contains "homoglyph warning count" "warnings: 2"
printf 'err\320\276r: boom\n' > "$TMP/log-homoglyph-err"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-homoglyph-err"
expect_status "cyrillic homoglyph error counted" 1
printf 'warnin\311\241: x\nwarnin\311\241: y\n' > "$TMP/log-gamma"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-gamma"
expect_status "script-g homoglyph warnings counted" 1
printf 'warnings: \331\245\n' > "$TMP/log-arabic-digit"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-arabic-digit"
expect_status "arabic-indic summary digit counted" 1
expect_contains "arabic-indic warning count" "warnings: 5"
printf 'warnings: \340\245\253\n' > "$TMP/log-devanagari-digit"
run bash "$ROOT/scripts/check-exact-warnings.sh" \
  "$TMP/log-devanagari-digit"
expect_status "devanagari summary digit counted" 1
printf 'warnings: \360\235\237\223\n' > "$TMP/log-math-digit"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-math-digit"
expect_status "math-bold summary digit counted" 1
printf 'five warnings generated\n' > "$TMP/log-spelled"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-spelled"
expect_status "spelled-out warning count counted" 1
expect_contains "spelled-out warning count" "warnings: 5"
printf 'warnings: twenty-five\n' > "$TMP/log-spelled-compound"
run bash "$ROOT/scripts/check-exact-warnings.sh" \
  "$TMP/log-spelled-compound"
expect_status "spelled-out compound count counted" 1
expect_contains "spelled-out compound count" "warnings: 25"
printf 'two hundred fifty warnings\n' > "$TMP/log-spelled-hundred"
run bash "$ROOT/scripts/check-exact-warnings.sh" \
  "$TMP/log-spelled-hundred"
expect_status "spelled-out hundred count counted" 1
expect_contains "spelled-out hundred count" "warnings: 250"
printf 'errors: two\n' > "$TMP/log-spelled-errors"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-spelled-errors"
expect_status "spelled-out error count counted" 1
printf 'one warning generated\ncheck ok\n' > "$TMP/log-spelled-one"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-spelled-one"
expect_status "spelled-out one warning within ceiling" 0
printf 'no warnings\ncheck ok\n' > "$TMP/log-no-warnings"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log-no-warnings"
expect_status "no-warnings log passes" 0
# Perf medians: homoglyph verdict, diagnostic lines and a
# labelled failure with no median were ignored beside PASS.
head -n 6 "$perf_log" > "$TMP/perf-homoglyph.log"
printf 'perf g\320\260te: FAIL\nperf gate: PASS\n' \
  >> "$TMP/perf-homoglyph.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" \
  "$TMP/perf-homoglyph.log"
expect_status "perf homoglyph FAIL spliced rejected" 1
head -n 6 "$perf_log" > "$TMP/perf-error-line.log"
printf 'error: perf_gate panicked after printing\nperf gate: PASS\n' \
  >> "$TMP/perf-error-line.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" \
  "$TMP/perf-error-line.log"
expect_status "perf error line spliced rejected" 1
expect_contains "perf diagnostic named" "diagnostic line"
head -n 6 "$perf_log" > "$TMP/perf-panicked.log"
printf "thread 'main' panicked at perf_gate.rs:1\nperf gate: PASS\n" \
  >> "$TMP/perf-panicked.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" \
  "$TMP/perf-panicked.log"
expect_status "perf panicked line spliced rejected" 1
head -n 6 "$perf_log" > "$TMP/perf-label-fail.log"
printf 'build_rows (all blocks, live announce): FAIL\nperf gate: PASS\n' \
  >> "$TMP/perf-label-fail.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" \
  "$TMP/perf-label-fail.log"
expect_status "perf labelled FAIL spliced rejected" 1
# Perf coverage: workflow-level concurrency cancels runs
# like the job-level one; eval/source/nameref reassign the
# guarded variables with no assignment text to count.
printf '\nconcurrency:\n  group: perf\n  cancel-in-progress: true\n' \
  >> "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "top-level concurrency caught" 1
expect_contains "top-level concurrency named" "concurrency"
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
printf '\neval "seconds=1"\n' >> "$covfix/scripts/release/measure-idle.sh"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "eval idle reassignment caught" 1
expect_contains "eval reassignment named" "eval/source"
cp "$ROOT/scripts/release/measure-idle.sh" "$covfix/scripts/release/"
printf '\nsource ./evil.sh\n' \
  >> "$covfix/scripts/release/check-perf-medians.sh"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "source ceilings reassignment caught" 1
cp "$ROOT/scripts/release/check-perf-medians.sh" "$covfix/scripts/release/"
printf '\ndeclare -n r=seconds\nr=1\n' \
  >> "$covfix/scripts/release/measure-idle.sh"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "nameref idle reassignment caught" 1
cp "$ROOT/scripts/release/measure-idle.sh" "$covfix/scripts/release/"
# Measure-idle: an elapsed window far past the request
# (suspend/clock step) dilutes any CPU under the budget,
# and an absurd CLK_TCK does the same arithmetically.
write_stat 100 555
printf '1000.00 900.00\n' > "$procfix/uptime"
( sleep 0.3; printf '4600.00 900.00\n' > "$procfix/uptime" ) &
run env KOKO_PROC_ROOT="$procfix" \
  bash "$ROOT/scripts/release/measure-idle.sh" 4242 1 50
expect_status "idle diluted elapsed window rejected" 1
expect_contains "diluted elapsed named" "far exceeds"
wait
rm -f "$procfix/uptime"
mkdir -p "$TMP/fakebin"
# fakebin/getconf is a symlink to the real tool (collect12
# fixture); writing through it would fail or corrupt it.
rm -f "$TMP/fakebin/getconf"
printf '#!/bin/sh\necho 999999999\n' > "$TMP/fakebin/getconf"
chmod +x "$TMP/fakebin/getconf"
write_stat 100 555
run env PATH="$TMP/fakebin:$PATH" KOKO_PROC_ROOT="$procfix" \
  bash "$ROOT/scripts/release/measure-idle.sh" 4242 0.2 50
expect_status "idle absurd CLK_TCK rejected" 2
expect_contains "absurd CLK_TCK named" "CLK_TCK"

echo "== silent-pass gates (round 56) =="
# A dotted code (the real check.warning shape) counted zero
# in every wrapper but brackets, and caution/notice logs
# passed the ceiling like warn-only logs once did.
printf 'warning (check.x): one\nwarning <check.x>: two\nwarning {check.x}: three\nwarning check.x: four\nwarning @check.x: five\nwarning #123: six\n' \
  > "$TMP/log-dotted-codes"
run bash "$ROOT/scripts/check-exact-warnings.sh" \
  "$TMP/log-dotted-codes"
expect_status "dotted-code warnings counted" 1
expect_contains "dotted-code warning count" "warnings: 6"
for lvl in caution notice; do
  printf '%s: one\n%s: two\n' "$lvl" "$lvl" > "$TMP/log-level56"
  run bash "$ROOT/scripts/check-exact-warnings.sh" \
    "$TMP/log-level56"
  expect_status "$lvl exact log counted" 1
  printf '%ss: 5\n' "$lvl" > "$TMP/log-level56"
  run bash "$ROOT/scripts/check-exact-warnings.sh" \
    "$TMP/log-level56"
  expect_status "$lvl summary counted" 1
done
# The same perf measurement under another statistic's name
# was ignored beside the canonical medians.
for stat in p50 mean avg average max min med p95 \
    '50th percentile'; do
  cp "$perf_log" "$TMP/perf-stat.log"
  printf 'build_rows (all blocks, live announce): %s 6.000 ms, budget 8.333 ms, PASS\n' \
    "$stat" >> "$TMP/perf-stat.log"
  run bash "$ROOT/scripts/release/check-perf-medians.sh" \
    "$TMP/perf-stat.log"
  expect_status "perf $stat measurement spliced rejected" 1
done
cp "$perf_log" "$TMP/perf-stat.log"
printf 'new_thing: p99 6.000 ms, budget 8.333 ms, PASS\n' \
  >> "$TMP/perf-stat.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" \
  "$TMP/perf-stat.log"
expect_status "perf unknown p99 measurement rejected" 1
# A duplicate YAML mapping key imports a second definition
# every block extraction reads past: second env:/jobs:/on:
# and a second perf job, quoted or not.
for dup in 'env:
  PATH: /tmp/evil' '"jobs":
  perf:
    runs-on: ubuntu-24.04
    steps:
      - run: echo hi' 'on:
  workflow_dispatch:' '  perf:
    runs-on: ubuntu-24.04
    steps:
      - run: echo hi' '  "perf":
    runs-on: ubuntu-24.04
    steps:
      - run: echo hi'; do
  cp "$ROOT/.github/workflows/ci.yml" \
    "$covfix/.github/workflows/"
  printf '\n%s\n' "$dup" >> "$covfix/.github/workflows/ci.yml"
  run bash "$ROOT/scripts/release/check-perf-coverage.sh" \
    "$covfix"
  expect_status "duplicate yaml key caught: ${dup%%:*}" 1
  expect_contains "duplicate yaml key named" "defines"
done
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"

echo "== silent-pass gates (round 59) =="
# The warn abbreviation had per-diagnostic counting but no
# summary floor, and non-decimal/repeat summary counts read
# as one diagnostic: each passed a ceiling of 1.
for summary59 in 'warns: 5' 'warn count: 5' '5 warns generated' \
    'warnings: 0x5' 'warnings: +5' 'warnings: 1e1' \
    'warning (x5) lower-row-lookup' 'warnings x5' \
    'errors: 0x2'; do
  printf '%s\nok\n' "$summary59" > "$TMP/log-summary59"
  run bash "$ROOT/scripts/check-exact-warnings.sh" \
    "$TMP/log-summary59"
  expect_status "exact summary counted: $summary59" 1
done
for summary59 in 'warnings: 0x1' 'warnings: 1e0' 'warns: 1'; do
  printf '%s\nok\n' "$summary59" > "$TMP/log-summary59"
  run bash "$ROOT/scripts/check-exact-warnings.sh" \
    "$TMP/log-summary59"
  expect_status "exact summary at ceiling passes: $summary59" 0
done
# A canonical label with a timed value but no statistic word,
# or a bare elapsed-time line, was ignored beside the
# canonical medians.
for extra59 in 'build_rows: 999.000 ms' 'took 999ms' \
    'elapsed: 1.2 s' 'group_turns 999 us'; do
  cp "$perf_log" "$TMP/perf-extra59.log"
  printf '%s\n' "$extra59" >> "$TMP/perf-extra59.log"
  run bash "$ROOT/scripts/release/check-perf-medians.sh" \
    "$TMP/perf-extra59.log"
  expect_status "perf timed line spliced rejected: $extra59" 1
done
# Elapsed far under the requested window (sleep that did not
# sleep) reported 0.000% over 0.01s of a 1s window and passed.
printf '1000.00 900.00\n' > "$procfix/uptime"
write_stat 100 555 S
( sleep 0.3; printf '1000.01 900.00\n' > "$procfix/uptime" ) &
run env KOKO_PROC_ROOT="$procfix" \
  bash "$ROOT/scripts/release/measure-idle.sh" 4242 1 1
expect_status "idle undershoot window refused" 1
expect_contains "idle undershoot named" "far under"
wait
rm -f "$procfix/uptime"
# Toolchain/profile env hooks kept every guarded step text
# while changing what the perf gate builds with.
sed -i '/^    name: Perf gate/a\    env:\n      RUSTUP_TOOLCHAIN: nightly' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf job RUSTUP_TOOLCHAIN env caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i '/^env:/a\  CARGO_PROFILE_RELEASE_OPT_LEVEL: "3"' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "workflow CARGO_PROFILE env caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
sed -i '/^    name: Perf gate/a\    env:\n      CARGO_HOME: /tmp/evil' \
  "$covfix/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$covfix"
expect_status "perf job CARGO_HOME env caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
# A root [package] version is a carrier the member loop never
# reads ("." is not a listed member); it must inherit.
cp "$ROOT/scripts/release/check-version.sh" \
  "$VFIX/scripts/release/"
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n\n[package]\nname = "rootpkg"\nversion = "9.9.9"\n' \
  > "$VFIX/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version root package drift" 1
expect_contains "check-version root package named" "root Cargo.toml"
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n\n["package"]\nname = "rootpkg"\nversion = "9.9.9"\n' \
  > "$VFIX/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version quoted root package drift" 1
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n\n[package]\nname = "rootpkg"\nversion.workspace = true\n' \
  > "$VFIX/Cargo.toml"
run bash "$VFIX/scripts/release/check-version.sh"
expect_status "check-version root package inherits" 0
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n' \
  > "$VFIX/Cargo.toml"

echo "== silent-pass gates (round 60) =="
# Summary counts wrapped, in another radix, as a lower bound
# or repeat, or colon-less read as one diagnostic and passed
# a ceiling of 1, exactly like the 0x spelling did.
for summary60 in 'warnings: (5)' 'warnings: [5]' \
    'warnings: "5"' 'warnings: 0b101' 'warnings: 0o10' \
    '5+ warnings generated' 'warning *5' 'warning (5x)' \
    'warnings total 5' 'warning count is 5' \
    'errors: 0b10'; do
  printf '%s\nok\n' "$summary60" > "$TMP/log-summary60"
  run bash "$ROOT/scripts/check-exact-warnings.sh" \
    "$TMP/log-summary60"
  expect_status "exact summary counted: $summary60" 1
done
for summary60 in 'warnings: (1)' 'warnings: 0b1'; do
  printf '%s\nok\n' "$summary60" > "$TMP/log-summary60"
  run bash "$ROOT/scripts/check-exact-warnings.sh" \
    "$TMP/log-summary60"
  expect_status "exact summary at ceiling passes: $summary60" 0
done
# A timed line under an unknown label, with a long-form or
# micro-sign unit, or with the unit dropped entirely was
# ignored beside the canonical medians.
for extra60 in 'render_frame: 999 ms' \
    'build_rows: 999 milliseconds' \
    'build_rows: 0.999 seconds' 'build_rows: 999' \
    'p50: 999' 'mean 999' 'took 999' 'p95 budget 8.333'; do
  cp "$perf_log" "$TMP/perf-extra60.log"
  printf '%s\n' "$extra60" >> "$TMP/perf-extra60.log"
  run bash "$ROOT/scripts/release/check-perf-medians.sh" \
    "$TMP/perf-extra60.log"
  expect_status "perf measurement spliced rejected: $extra60" 1
done
# Compiler/cargo env hooks beyond the wrapper spellings kept
# every guarded step text while changing the perf build.
for env60 in 'CARGO_BUILD_RUSTC: /tmp/evil' \
    'CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS: "-C opt-level=0"' \
    'CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER: /tmp/evil' \
    'RUSTC_BOOTSTRAP: "1"' 'CARGO_UNSTABLE_GITOXIDE: "true"'; do
  cp "$ROOT/.github/workflows/ci.yml" \
    "$covfix/.github/workflows/"
  sed -i "/^    name: Perf gate/a\\    env:\\n      $env60" \
    "$covfix/.github/workflows/ci.yml"
  run bash "$ROOT/scripts/release/check-perf-coverage.sh" \
    "$covfix"
  expect_status "perf job env hook caught: ${env60%%:*}" 1
done
cp "$ROOT/.github/workflows/ci.yml" "$covfix/.github/workflows/"
# ppm_to_png had no self-tests: a 0x0 header converted exit 0
# into an invalid PNG, signed/extra dimensions tracebacked,
# and OUT aliasing IN destroyed the capture.
printf 'P6\n1 1\n255\nabc' > "$TMP/shot.ppm"
run python3 "$ROOT/scripts/parity/ppm_to_png.py" \
  "$TMP/shot.ppm" "$TMP/shot.png"
expect_status "ppm valid converts" 0
expect_file "ppm png written" "$TMP/shot.png"
for dims60 in '0 0' '0 1' '-1 -1' '+1 +1' '1 1 9'; do
  printf 'P6\n%s\n255\nabc' "$dims60" > "$TMP/shot.ppm"
  rm -f "$TMP/shot.png"
  run python3 "$ROOT/scripts/parity/ppm_to_png.py" \
    "$TMP/shot.ppm" "$TMP/shot.png"
  expect_status "ppm bad dimensions rejected: $dims60" 2
  expect_no_file "ppm bad dimensions writes nothing: $dims60" \
    "$TMP/shot.png"
done
printf 'P6\n1 1\n255\nabc' > "$TMP/shot.ppm"
run python3 "$ROOT/scripts/parity/ppm_to_png.py" \
  "$TMP/shot.ppm" "$TMP/shot.ppm"
expect_status "ppm output aliasing input rejected" 2
expect_contains "ppm input survives alias attempt" "P6" \
  "$(head -c 2 "$TMP/shot.ppm")"
run python3 "$ROOT/scripts/parity/ppm_to_png.py" \
  "$TMP/shot.ppm" "$TMP/no-such-dir/shot.png"
expect_status "ppm missing output dir rejected" 2
run python3 "$ROOT/scripts/parity/ppm_to_png.py" \
  "$TMP/no-such.ppm" "$TMP/shot.png"
expect_status "ppm missing input rejected" 2
# fakedaemon argv: a mistyped profile in argv[3] was ignored
# (default seed served silently), a non-numeric port
# tracebacked, and port 0 bound ephemeral while the log
# claimed 127.0.0.1:0. Wire-level rejections (wrong path,
# unmasked frames, malformed RPC) live in test_fakedaemon.py.
for fdargs61 in '44173 full extra' 'abc' '0' '65536' '+44173'; do
  # shellcheck disable=SC2086
  run python3 "$ROOT/scripts/parity/fakedaemon.py" $fdargs61
  expect_status "fakedaemon bad argv rejected: $fdargs61" 2
done
# compare.py text chunks were not validated at all and tIME
# accepted Feb 31 / year 0: identical malformed copies
# compared as a clean 100% screenshot.
python3 - "$TMP" <<'PYEOF61'
import os, struct, sys, zlib
def chunk(t, p):
    return struct.pack(">I", len(p)) + t + p + struct.pack(
        ">I", zlib.crc32(t + p) & 0xFFFFFFFF)
ihdr = chunk(b"IHDR", struct.pack(">IIBBBBB", 1, 1, 8, 2, 0, 0, 0))
idat = chunk(b"IDAT", zlib.compress(b"\x00\x01\x02\x03"))
iend = chunk(b"IEND", b"")
sig = b"\x89PNG\r\n\x1a\n"
cases = {
    "text61.png": chunk(b"tEXt", b"keywordonly"),
    "ztxt61.png": chunk(b"zTXt", b"k\x00\x00notzlib"),
    "itxt61.png": chunk(b"iTXt", b"k\x00\x00\x00en\x00k\x00\xff"),
    "time61.png": chunk(b"tIME", struct.pack(
        ">HBBBBB", 2026, 2, 31, 0, 0, 0)),
    "clean61.png": chunk(b"tEXt", b"Comment\x00seeded"),
}
for name, extra in cases.items():
    with open(os.path.join(sys.argv[1], name), "wb") as fh:
        fh.write(sig + ihdr + extra + idat + iend)
PYEOF61
for bad61 in text61 ztxt61 itxt61 time61; do
  run python3 "$ROOT/scripts/parity/compare.py" pair \
    "$TMP/$bad61.png" "$TMP/clean61.png"
  expect_status "malformed $bad61 chunk rejected" 2
done
run python3 "$ROOT/scripts/parity/compare.py" pair \
  "$TMP/clean61.png" "$TMP/clean61.png"
expect_status "same-file clean61 still refused" 2
cp "$TMP/clean61.png" "$TMP/clean61-copy.png"
run python3 "$ROOT/scripts/parity/compare.py" pair \
  "$TMP/clean61.png" "$TMP/clean61-copy.png"
expect_status "well-formed text chunk passes" 0

echo "== silent-pass gates (round 61) =="
# Font faces were four magic bytes over padding: a truncated
# or bit-flipped Geist bundled and verified as a real face
# while DirectWrite silently fell back to Segoe UI, a bundle
# missing four of five faces verified real, and the bundler
# accepted sub-floor plan/dll/host its own verifier rejects.
cp -R "$bs/fonts" "$bs/garbage-face-fonts"
make_file "$bs/garbage-face-fonts/Geist-Bold.ttf" 130000
printf '\000\001\000\000' |
  dd of="$bs/garbage-face-fonts/Geist-Bold.ttf" bs=1 \
    conv=notrunc 2>/dev/null
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/garbage-face-fonts" "$bs/out.exe"
expect_status "bundle magic-over-padding face rejected" 2
expect_contains "garbage face named" \
  "not a structurally valid font"
cp -R "$bs/fonts" "$bs/flipped-face-fonts"
printf '\377' | dd of="$bs/flipped-face-fonts/Geist-Bold.ttf" \
  bs=1 seek=60000 conv=notrunc 2>/dev/null
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/flipped-face-fonts" "$bs/out.exe"
expect_status "bundle bit-flipped face rejected" 2
expect_contains "bit-flipped face named" "checksum mismatch"
cp -R "$bs/fonts" "$bs/missing-face-fonts"
rm "$bs/missing-face-fonts/Geist-Bold.ttf"
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/missing-face-fonts" "$bs/out.exe"
expect_status "bundle missing Geist-Bold rejected" 2
expect_contains "missing face named" "missing shipped faces"
cp -R "$bs/fonts" "$bs/no-licence-fonts"
rm "$bs/no-licence-fonts/OFL.txt"
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/no-licence-fonts" "$bs/out.exe"
expect_status "bundle missing OFL rejected" 2
expect_contains "missing licence named" "no non-blank OFL.txt"
make_file "$bs/stub.plan" 50000
bundle "$bs/host.exe" "$bs/stub.plan" "$bs/koko_logic.dll" \
  "$bs/fonts" "$bs/out.exe"
expect_status "bundle sub-floor plan rejected" 2
expect_contains "sub-floor plan named" "under the 102400-byte floor"
make_file "$bs/stub.dll" 50000 MZ
bundle "$bs/host.exe" "$bs/app.plan" "$bs/stub.dll" \
  "$bs/fonts" "$bs/out.exe"
expect_status "bundle sub-floor dll rejected" 2
make_file "$bs/stub-host.exe" 100000 MZ
bundle "$bs/stub-host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/fonts" "$bs/out.exe"
expect_status "bundle sub-floor host rejected" 2
# The verifier bundle gate mirrors it: forged bundles with a
# garbage face, a missing face, or no licence are not real,
# and a complete forged set still is.
forge_faces="fonts/Geist-Regular.ttf=130000 \
fonts/Geist-Medium.ttf=130000 fonts/Geist-SemiBold.ttf=130000 \
fonts/Geist-Bold.ttf=130000 fonts/GeistMono-Regular.ttf=130000"
cp -R "$TMP/win-real" "$TMP/win-garbage-face-bundle"
# shellcheck disable=SC2086
forge_bundle "$TMP/win-garbage-face-bundle/koko.exe" \
  "$TMP/win-garbage-face-bundle/exact-windows.exe" \
  app.plan=200000 koko_logic.dll=200000 \
  fonts/Geist-Regular.ttf=130000 fonts/Geist-Medium.ttf=130000 \
  fonts/Geist-SemiBold.ttf=130000 \
  fonts/Geist-Bold.ttf=130000:garbagefont \
  fonts/GeistMono-Regular.ttf=130000 fonts/OFL.txt=100
verify windows-exact "$TMP/win-garbage-face-bundle"
expect_status "windows-exact garbage bundled face invalid" 1
expect_contains "garbage bundled face named" "bad-font-structure"
cp -R "$TMP/win-real" "$TMP/win-missing-face-bundle"
forge_bundle "$TMP/win-missing-face-bundle/koko.exe" \
  "$TMP/win-missing-face-bundle/exact-windows.exe" \
  app.plan=200000 koko_logic.dll=200000 \
  fonts/Geist-Regular.ttf=130000 fonts/Geist-Medium.ttf=130000 \
  fonts/Geist-SemiBold.ttf=130000 \
  fonts/GeistMono-Regular.ttf=130000 fonts/OFL.txt=100
verify windows-exact "$TMP/win-missing-face-bundle"
expect_status "windows-exact missing bundled face invalid" 1
expect_contains "missing bundled face named" \
  "missing-font-face-Geist-Bold.ttf"
cp -R "$TMP/win-real" "$TMP/win-no-licence-bundle"
# shellcheck disable=SC2086
forge_bundle "$TMP/win-no-licence-bundle/koko.exe" \
  "$TMP/win-no-licence-bundle/exact-windows.exe" \
  app.plan=200000 koko_logic.dll=200000 $forge_faces
verify windows-exact "$TMP/win-no-licence-bundle"
expect_status "windows-exact licence-less bundle invalid" 1
expect_contains "licence-less bundle named" "missing-font-licence"
cp -R "$TMP/win-real" "$TMP/win-full-forge-bundle"
# shellcheck disable=SC2086
forge_bundle "$TMP/win-full-forge-bundle/koko.exe" \
  "$TMP/win-full-forge-bundle/exact-windows.exe" \
  app.plan=200000 koko_logic.dll=200000 $forge_faces \
  fonts/OFL.txt=100
verify windows-exact "$TMP/win-full-forge-bundle"
expect_status "windows-exact complete forged bundle real" 0
# Loose staged face: magic over padding beside a valid bundle.
cp -R "$TMP/win-real" "$TMP/win-garbage-loose-face"
make_file "$TMP/win-garbage-loose-face/fonts/Geist-Bold.ttf" 130000
printf '\000\001\000\000' |
  dd of="$TMP/win-garbage-loose-face/fonts/Geist-Bold.ttf" bs=1 \
    conv=notrunc 2>/dev/null
verify windows-exact "$TMP/win-garbage-loose-face"
expect_status "windows-exact garbage loose face invalid" 1
expect_contains "garbage loose face named" \
  "bad-font-structure:fonts/Geist-Bold.ttf"
# Dry-run mirrors both: garbage loose face, and a bundle
# missing a face with sums/manifest regenerated so only the
# bundle gate can fail it.
cp -R "$TMP/win-real" "$TMP/dry-garbage-face"
make_file "$TMP/dry-garbage-face/fonts/Geist-Bold.ttf" 130000
printf '\000\001\000\000' |
  dd of="$TMP/dry-garbage-face/fonts/Geist-Bold.ttf" bs=1 \
    conv=notrunc 2>/dev/null
regen_sums "$TMP/dry-garbage-face"
update_manifest_hash "$TMP/dry-garbage-face" fonts/Geist-Bold.ttf
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-garbage-face"
expect_status "dry-run garbage loose face rejected" 1
cp -R "$TMP/win-real" "$TMP/dry-missing-face"
forge_bundle "$TMP/dry-missing-face/koko.exe" \
  "$TMP/dry-missing-face/exact-windows.exe" \
  app.plan=200000 koko_logic.dll=200000 \
  fonts/Geist-Regular.ttf=130000 fonts/Geist-Medium.ttf=130000 \
  fonts/Geist-SemiBold.ttf=130000 \
  fonts/GeistMono-Regular.ttf=130000 fonts/OFL.txt=100
regen_sums "$TMP/dry-missing-face"
update_manifest_hash "$TMP/dry-missing-face" koko.exe
koko_new_size=$(wc -c < "$TMP/dry-missing-face/koko.exe" | tr -d ' ')
sed -i "s|^  koko.exe  [0-9]* bytes|  koko.exe  $koko_new_size bytes|" \
  "$TMP/dry-missing-face/MANIFEST.txt"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-missing-face"
expect_status "dry-run missing bundled face rejected" 1

echo "== logic dll exports =="
# PE structure alone counted any DLL-characteristic image as
# koko_logic.dll: another cdylib renamed, or this one with
# its export section zeroed/truncated, bundled and verified
# real while the host's GetProcAddress(exact_logic_*) refuses
# it on the tester's machine. Every gate that names the
# module -- bundler input, verifier loose/bundled/release-lib,
# dry-run mirror -- must check the export directory.
cp "$bs/koko_logic.dll" "$bs/noexp.dll"
printf '\000\000\000\000\000\000\000\000' |
  dd of="$bs/noexp.dll" bs=1 seek=200 conv=notrunc 2>/dev/null
bundle "$bs/host.exe" "$bs/app.plan" "$bs/noexp.dll" \
  "$bs/fonts" "$bs/out.exe"
expect_status "bundle dll without export directory rejected" 2
expect_contains "no-export dll named" "no export directory"
cp "$bs/koko_logic.dll" "$bs/missingexp.dll"
python3 - "$bs/missingexp.dll" <<'PYEOF'
import sys
path = sys.argv[1]
data = bytearray(open(path, "rb").read())
at = data.index(b"exact_logic_call\0")
data[at:at + 16] = b"exact_logic_cXll"
open(path, "wb").write(bytes(data))
PYEOF
bundle "$bs/host.exe" "$bs/app.plan" "$bs/missingexp.dll" \
  "$bs/fonts" "$bs/out.exe"
expect_status "bundle dll missing one export rejected" 2
expect_contains "missing export named" "exact_logic_call"
cp "$bs/koko_logic.dll" "$bs/fwdexp.dll"
# Function table at 552: point exact_logic_abi back into the
# export directory, the forwarder-string shape.
printf '\000\020\000\000' |
  dd of="$bs/fwdexp.dll" bs=1 seek=552 conv=notrunc 2>/dev/null
bundle "$bs/host.exe" "$bs/app.plan" "$bs/fwdexp.dll" \
  "$bs/fonts" "$bs/out.exe"
expect_status "bundle dll with forwarded export rejected" 2
expect_contains "forwarded export named" "forwarder"
cp "$bs/koko_logic.dll" "$bs/unsortedexp.dll"
python3 - "$bs/unsortedexp.dll" <<'PYEOF'
import struct, sys
path = sys.argv[1]
data = bytearray(open(path, "rb").read())
first, second = struct.unpack_from("<II", data, 584)
struct.pack_into("<II", data, 584, second, first)
open(path, "wb").write(bytes(data))
PYEOF
bundle "$bs/host.exe" "$bs/app.plan" "$bs/unsortedexp.dll" \
  "$bs/fonts" "$bs/out.exe"
expect_status "bundle dll with unsorted exports rejected" 2
expect_contains "unsorted exports named" "not sorted"
# Verifier: loose module beside a valid bundle, and the
# bundled copy itself (missing/forwarder variants).
cp -R "$TMP/win-real" "$TMP/win-noexp-loose"
printf '\000\000\000\000\000\000\000\000' |
  dd of="$TMP/win-noexp-loose/koko_logic.dll" bs=1 seek=200 \
    conv=notrunc 2>/dev/null
verify windows-exact "$TMP/win-noexp-loose"
expect_status "windows-exact loose dll without exports invalid" 1
expect_contains "loose no-export dll named" \
  "bad-logic-exports:koko_logic.dll"
cp -R "$TMP/win-real" "$TMP/win-missingexp-bundle"
# shellcheck disable=SC2086
forge_bundle "$TMP/win-missingexp-bundle/koko.exe" \
  "$TMP/win-missingexp-bundle/exact-windows.exe" \
  app.plan=200000 koko_logic.dll=200000:missingexp \
  $forge_faces fonts/OFL.txt=100
verify windows-exact "$TMP/win-missingexp-bundle"
expect_status "windows-exact bundled dll missing export invalid" 1
expect_contains "bundled missing export named" "bad-dll-exports"
cp -R "$TMP/win-real" "$TMP/win-fwdexp-bundle"
# shellcheck disable=SC2086
forge_bundle "$TMP/win-fwdexp-bundle/koko.exe" \
  "$TMP/win-fwdexp-bundle/exact-windows.exe" \
  app.plan=200000 koko_logic.dll=200000:fwdexp \
  $forge_faces fonts/OFL.txt=100
verify windows-exact "$TMP/win-fwdexp-bundle"
expect_status "windows-exact bundled forwarded export invalid" 1
expect_contains "bundled forwarded export named" "bad-dll-exports"
# Release-lib payload wearing the module's name.
d=$TMP/lib-noexp
make_text "$d/README.txt" "dev libraries"
make_file "$d/libkoko_logic.dll" 200000 MZ
printf '\000\000\000\000\000\000\000\000' |
  dd of="$d/libkoko_logic.dll" bs=1 seek=200 conv=notrunc 2>/dev/null
verify release-lib "$d"
expect_status "release-lib logic dll without exports invalid" 1
expect_contains "release-lib no-export dll named" \
  "bad-logic-exports:libkoko_logic.dll"
# A stray module-named dll in another kind's tree is the
# same mislabelled bits, not a generic extra payload.
cp -R "$TMP/mac-real" "$TMP/mac-noexp-dll"
make_file "$TMP/mac-noexp-dll/koko_logic.dll" 200000 MZ
printf '\000\000\000\000\000\000\000\000' |
  dd of="$TMP/mac-noexp-dll/koko_logic.dll" bs=1 seek=200 \
    conv=notrunc 2>/dev/null
verify macos "$TMP/mac-noexp-dll"
expect_status "macos stray dll without exports invalid" 1
expect_contains "stray no-export dll named" \
  "bad-logic-exports:koko_logic.dll"
# Dry-run mirrors loose, bundled and release-lib: forged
# manifests/sums regenerated so only the export gate fails.
cp -R "$TMP/win-real" "$TMP/dry-noexp-loose"
printf '\000\000\000\000\000\000\000\000' |
  dd of="$TMP/dry-noexp-loose/koko_logic.dll" bs=1 seek=200 \
    conv=notrunc 2>/dev/null
regen_sums "$TMP/dry-noexp-loose"
update_manifest_hash "$TMP/dry-noexp-loose" koko_logic.dll
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-noexp-loose"
expect_status "dry-run loose dll without exports rejected" 1
cp -R "$TMP/win-real" "$TMP/dry-noexp-bundle"
# shellcheck disable=SC2086
forge_bundle "$TMP/dry-noexp-bundle/koko.exe" \
  "$TMP/dry-noexp-bundle/exact-windows.exe" \
  app.plan=200000 koko_logic.dll=200000:noexp \
  $forge_faces fonts/OFL.txt=100
regen_sums "$TMP/dry-noexp-bundle"
update_manifest_hash "$TMP/dry-noexp-bundle" koko.exe
koko_new_size=$(wc -c < "$TMP/dry-noexp-bundle/koko.exe" | tr -d ' ')
sed -i "s|^  koko.exe  [0-9]* bytes|  koko.exe  $koko_new_size bytes|" \
  "$TMP/dry-noexp-bundle/MANIFEST.txt"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-noexp-bundle"
expect_status "dry-run bundled dll without exports rejected" 1
d=$TMP/dry-lib-noexp
make_text "$d/README.txt" "dev libraries"
make_file "$d/libkoko_logic.dll" 200000 MZ
verify release-lib "$d"
expect_status "release-lib logic dll with exports real" 0
printf '\000\000\000\000\000\000\000\000' |
  dd of="$d/libkoko_logic.dll" bs=1 seek=200 conv=notrunc 2>/dev/null
regen_sums "$d"
update_manifest_hash "$d" libkoko_logic.dll
run bash "$ROOT/scripts/release/dry-run.sh" "$d"
expect_status "dry-run release-lib dll without exports rejected" 1

echo "== logic elf/macho symbols + installer identity =="
# ELF/Mach-O structure alone counted any loadable library
# renamed libkoko_logic.so/.dylib as the logic module, and
# the SetupID substring alone counted a marker stamped into
# section padding and another app's Inno installer as
# Koko's. The loader evidence is the gate now.
d=$TMP/lib-elf-nosym
make_text "$d/README.txt" "dev libraries"
make_elf "$d/libkoko_logic.so" 200000
poke "$d/libkoko_logic.so" 120 '\000\000\000\000'
verify release-lib "$d"
expect_status "release-lib logic .so without dynamic rejected" 1
expect_contains "no-dynamic .so named" \
  "bad-logic-symbols:libkoko_logic.so"
d=$TMP/lib-elf-other
make_text "$d/README.txt" "dev libraries"
make_elf "$d/libother.so" 200000
poke "$d/libother.so" 120 '\000\000\000\000'
verify release-lib "$d"
expect_status "release-lib generic .so keeps structural gate" 0
d=$TMP/lib-elf-versioned
make_text "$d/README.txt" "dev libraries"
make_elf "$d/libkoko_logic.so.1" 200000
verify release-lib "$d"
expect_status "release-lib versioned logic .so real" 0
# One symbol renamed in dynstr, made undefined, hidden, a
# data object, or pointed outside the executable load: the
# host's dlsym/exact_logic_call refuses each.
for variant in renamed undef hidden object outside exec; do
  d=$TMP/lib-elf-$variant
  make_text "$d/README.txt" "dev libraries"
  make_elf "$d/libkoko_logic.so" 200000
  python3 - "$d/libkoko_logic.so" "$variant" <<'PYEOF'
import struct, sys
path, variant = sys.argv[1], sys.argv[2]
data = bytearray(open(path, "rb").read())
if variant == "renamed":
    at = data.index(b"exact_logic_call\0")
    data[at:at + 16] = b"exact_logic_cXll"
elif variant == "exec":
    struct.pack_into("<H", data, 16, 2)  # ET_EXEC, not DYN
else:
    name_off = data.index(b"exact_logic_call\0") - 256
    for i in range(9):
        at = 512 + 24 * i
        if struct.unpack_from("<I", data, at)[0] == name_off:
            if variant == "undef":
                struct.pack_into("<H", data, at + 6, 0)
            elif variant == "hidden":
                data[at + 5] = 2  # STV_HIDDEN
            elif variant == "object":
                data[at + 4] = (1 << 4) | 1  # GLOBAL OBJECT
            elif variant == "outside":
                struct.pack_into("<Q", data, at + 8, 0x7FFF0000)
open(path, "wb").write(bytes(data))
PYEOF
  verify release-lib "$d"
  expect_status "release-lib logic .so $variant rejected" 1
  expect_contains "logic .so $variant named" \
    "bad-logic-symbols:libkoko_logic.so"
done
# A symtab no hash table reaches resolves nothing: zeroing
# either table's buckets must fail, not fall back to the
# other table's say-so.
for table in gnu sysv; do
  d=$TMP/lib-elf-nohash-$table
  make_text "$d/README.txt" "dev libraries"
  make_elf "$d/libkoko_logic.so" 200000
  if [ "$table" = gnu ]; then
    poke "$d/libkoko_logic.so" 792 \
      '\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000'
  else
    poke "$d/libkoko_logic.so" 1032 \
      '\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000\000'
  fi
  verify release-lib "$d"
  expect_status "release-lib logic .so $table hash zeroed rejected" 1
done
# A stray module-named .so in another kind's tree is the
# same mislabelled bits, not a generic extra payload.
cp -R "$TMP/mac-real" "$TMP/mac-nosym-so"
make_elf "$TMP/mac-nosym-so/libkoko_logic.so" 200000
poke "$TMP/mac-nosym-so/libkoko_logic.so" 120 '\000\000\000\000'
verify macos "$TMP/mac-nosym-so"
expect_status "macos stray .so without symbols invalid" 1
expect_contains "stray no-symbol .so named" \
  "bad-logic-symbols:libkoko_logic.so"
# Mach-O: no symtab and no trie is another cdylib renamed;
# trie alone is the stripped real shape and stays real.
d=$TMP/lib-macho-nosym
make_text "$d/README.txt" "dev libraries"
make_macho "$d/libkoko_logic.dylib" 200000
poke "$d/libkoko_logic.dylib" 184 '\033\000\000\000'
poke "$d/libkoko_logic.dylib" 288 '\033\000\000\000'
verify release-lib "$d"
expect_status "release-lib logic dylib without symbols rejected" 1
expect_contains "no-symbol dylib named" \
  "bad-logic-symbols:libkoko_logic.dylib"
d=$TMP/lib-macho-stripped
make_text "$d/README.txt" "dev libraries"
make_macho "$d/libkoko_logic.dylib" 200000
poke "$d/libkoko_logic.dylib" 184 '\033\000\000\000'
verify release-lib "$d"
expect_status "release-lib stripped logic dylib (trie) real" 0
d=$TMP/lib-macho-other
make_text "$d/README.txt" "dev libraries"
make_macho "$d/libother.dylib" 200000
poke "$d/libother.dylib" 184 '\033\000\000\000'
poke "$d/libother.dylib" 288 '\033\000\000\000'
verify release-lib "$d"
expect_status "release-lib generic dylib keeps structural gate" 0
# One symbol renamed in the strtab (trie still carries it:
# the tables disagree), made undefined, or made private.
for variant in renamed undef private; do
  d=$TMP/lib-macho-$variant
  make_text "$d/README.txt" "dev libraries"
  make_macho "$d/libkoko_logic.dylib" 200000
  python3 - "$d/libkoko_logic.dylib" "$variant" <<'PYEOF'
import sys
path, variant = sys.argv[1], sys.argv[2]
data = bytearray(open(path, "rb").read())
if variant == "renamed":
    at = data.index(b"_exact_logic_call\0", 1024, 1280)
    data[at:at + 17] = b"_exact_logic_cXll"
elif variant == "undef":
    data[1280 + 32 + 4] = 0x01  # N_EXT|N_UNDF, entry 2
elif variant == "private":
    data[1280 + 32 + 4] = 0x1F  # N_PEXT|N_SECT|N_EXT
open(path, "wb").write(bytes(data))
PYEOF
  verify release-lib "$d"
  expect_status "release-lib logic dylib $variant rejected" 1
  expect_contains "logic dylib $variant named" \
    "bad-logic-symbols:libkoko_logic.dylib"
done
# A fat dylib whose slice is the real module stays real.
d=$TMP/lib-macho-fat
make_text "$d/README.txt" "dev libraries"
make_macho "$TMP/thin-logic.dylib" 200000
python3 - "$TMP/thin-logic.dylib" "$d/libkoko_logic.dylib" <<'PYEOF'
import struct, sys
thin = open(sys.argv[1], "rb").read()
hdr = struct.pack(">II", 0xCAFEBABE, 1) + struct.pack(
    ">IIIII", 0x01000007, 3, 4096, len(thin), 12)
open(sys.argv[2], "wb").write(
    hdr + b"\0" * (4096 - len(hdr)) + thin)
PYEOF
verify release-lib "$d"
expect_status "release-lib fat logic dylib real" 0
# Installer: the SetupID stamped into section padding (the
# old fixture shape), a payload overlay too small to wrap
# the build, an unpadded/old-version SetupID field, and
# another app's Inno installer (Koko's description gone
# from .rsrc, even copied into the overlay) all verified
# as koko-setup.exe before.
cp -R "$TMP/win-real" "$TMP/win-setup-marker-padding"
make_file "$TMP/win-setup-marker-padding/koko-setup.exe" 1100000 MZ
printf 'Inno Setup Setup Data (6.3.0)' |
  dd of="$TMP/win-setup-marker-padding/koko-setup.exe" bs=1 \
    seek=600000 conv=notrunc 2>/dev/null
verify windows-exact "$TMP/win-setup-marker-padding"
expect_status "windows-exact marker-in-padding installer invalid" 1
expect_contains "marker-in-padding installer named" \
  "not-inno-setup:koko-setup.exe"
cp -R "$TMP/win-real" "$TMP/win-setup-small-overlay"
python3 - "$TMP/win-setup-small-overlay/koko-setup.exe" <<'PYEOF'
import sys
path = sys.argv[1]
open(path, "wb").write(open(path, "rb").read()[:1050000])
PYEOF
verify windows-exact "$TMP/win-setup-small-overlay"
expect_status "windows-exact small-overlay installer invalid" 1
expect_contains "small-overlay installer named" \
  "not-inno-setup:koko-setup.exe"
cp -R "$TMP/win-real" "$TMP/win-setup-unpadded-id"
poke "$TMP/win-setup-unpadded-id/koko-setup.exe" 12317 'X'
verify windows-exact "$TMP/win-setup-unpadded-id"
expect_status "windows-exact unpadded SetupID installer invalid" 1
expect_contains "unpadded SetupID installer named" \
  "not-inno-setup:koko-setup.exe"
cp -R "$TMP/win-real" "$TMP/win-setup-old-inno"
printf '(5.5.7)' |
  dd of="$TMP/win-setup-old-inno/koko-setup.exe" bs=1 \
    seek=12310 conv=notrunc 2>/dev/null
verify windows-exact "$TMP/win-setup-old-inno"
expect_status "windows-exact Inno 5 installer invalid" 1
expect_contains "Inno 5 installer named" \
  "not-inno-setup:koko-setup.exe"
cp -R "$TMP/win-real" "$TMP/win-setup-other-app"
python3 - "$TMP/win-setup-other-app/koko-setup.exe" <<'PYEOF'
import sys
path = sys.argv[1]
data = bytearray(open(path, "rb").read())
desc = "Koko for Windows (unsigned dev build)".encode("utf-16le")
at = data.index(desc)
data[at:at + len(desc)] = \
    "Othe for Windows (unsigned dev build)".encode("utf-16le")
# Koko's description copied into the overlay padding does
# not move it into the version resource.
data[700000:700000 + len(desc)] = desc
open(path, "wb").write(bytes(data))
PYEOF
verify windows-exact "$TMP/win-setup-other-app"
expect_status "windows-exact other-app installer invalid" 1
expect_contains "other-app installer named" \
  "installer-not-koko:koko-setup.exe"
# Dry-run mirrors ELF, Mach-O and installer identity:
# forged manifests/sums regenerated so only the identity
# gate fails.
d=$TMP/dry-lib-elf-nosym
make_text "$d/README.txt" "dev libraries"
make_elf "$d/libkoko_logic.so" 200000
verify release-lib "$d"
expect_status "release-lib logic .so with symbols real" 0
poke "$d/libkoko_logic.so" 120 '\000\000\000\000'
regen_sums "$d"
update_manifest_hash "$d" libkoko_logic.so
run bash "$ROOT/scripts/release/dry-run.sh" "$d"
expect_status "dry-run logic .so without symbols rejected" 1
d=$TMP/dry-lib-macho-nosym
make_text "$d/README.txt" "dev libraries"
make_macho "$d/libkoko_logic.dylib" 200000
verify release-lib "$d"
expect_status "release-lib logic dylib with symbols real" 0
poke "$d/libkoko_logic.dylib" 184 '\033\000\000\000'
poke "$d/libkoko_logic.dylib" 288 '\033\000\000\000'
regen_sums "$d"
update_manifest_hash "$d" libkoko_logic.dylib
run bash "$ROOT/scripts/release/dry-run.sh" "$d"
expect_status "dry-run logic dylib without symbols rejected" 1
cp -R "$TMP/win-real" "$TMP/dry-setup-other-app"
python3 - "$TMP/dry-setup-other-app/koko-setup.exe" <<'PYEOF'
import sys
path = sys.argv[1]
data = bytearray(open(path, "rb").read())
desc = "Koko for Windows (unsigned dev build)".encode("utf-16le")
at = data.index(desc)
data[at:at + len(desc)] = \
    "Othe for Windows (unsigned dev build)".encode("utf-16le")
open(path, "wb").write(bytes(data))
PYEOF
regen_sums "$TMP/dry-setup-other-app"
update_manifest_hash "$TMP/dry-setup-other-app" koko-setup.exe
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/dry-setup-other-app"
expect_status "dry-run other-app installer rejected" 1
# Installer sections are mapped too: .rsrc moved onto .text's
# virtual range is not the installer Inno wrote, however real
# the SetupID overlay behind it looks.
cp -R "$TMP/win-real" "$TMP/win-setup-va-overlap"
poke "$TMP/win-setup-va-overlap/koko-setup.exe" 380 \
  '\000\020\000\000'
verify windows-exact "$TMP/win-setup-va-overlap"
expect_status "windows-exact installer section VA overlap rejected" 1
cp -R "$TMP/win-real" "$TMP/dry-setup-marker-padding"
make_file "$TMP/dry-setup-marker-padding/koko-setup.exe" 1100000 MZ
printf 'Inno Setup Setup Data (6.3.0)' |
  dd of="$TMP/dry-setup-marker-padding/koko-setup.exe" bs=1 \
    seek=600000 conv=notrunc 2>/dev/null
regen_sums "$TMP/dry-setup-marker-padding"
update_manifest_hash "$TMP/dry-setup-marker-padding" koko-setup.exe
setup_new_size=$(wc -c < \
  "$TMP/dry-setup-marker-padding/koko-setup.exe" | tr -d ' ')
sed -i "s|^  koko-setup.exe  [0-9]* bytes|  koko-setup.exe  $setup_new_size bytes|" \
  "$TMP/dry-setup-marker-padding/MANIFEST.txt"
run bash "$ROOT/scripts/release/dry-run.sh" \
  "$TMP/dry-setup-marker-padding"
expect_status "dry-run marker-in-padding installer rejected" 1

echo "== collect-artifacts identity gates =="
# Collect was the leftover gate: verifier/dry-run/bundler
# identity-check the logic module and installer, but collect
# checksummed any PE as koko_logic.dll/koko-setup.exe and
# 100 KiB of anything as a nested .so/.dylib/.zip.
q45_collect() { # <dir>
  run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$1" "$ROOT"
}
# Logic dll sidecar: real exports pass, export directory
# zeroed (another cdylib renamed) is refused and named.
d=$TMP/q45-dll
make_file "$d/build/koko.exe" 200000 MZ
make_file "$d/build/koko_logic.dll" 200000 MZ
q45_collect "$d"
expect_status "collect logic dll sidecar" 0
printf '\000\000\000\000\000\000\000\000' |
  dd of="$d/build/koko_logic.dll" bs=1 seek=200 conv=notrunc 2>/dev/null
q45_collect "$d"
expect_status "collect exportless logic dll rejected" 1
expect_contains "collect exportless logic dll named" \
  "no exact_logic_* exports"
# Same identity nested in a sidecar tree, uppercase spelling.
d=$TMP/q45-dll-nested
make_file "$d/build/koko.exe" 200000 MZ
make_file "$d/build/assets/LIBKOKO_LOGIC.DLL" 200000 MZ
printf '\000\000\000\000\000\000\000\000' |
  dd of="$d/build/assets/LIBKOKO_LOGIC.DLL" bs=1 seek=200 \
    conv=notrunc 2>/dev/null
q45_collect "$d"
expect_status "collect nested exportless logic dll rejected" 1
# ELF: garbage .so (generic or module-named, versioned too)
# refused; real ELF passes generic, module name also needs
# its dynamic symbols (one renamed away is refused).
d=$TMP/q45-elf
make_file "$d/build/koko.exe" 200000 MZ
make_file "$d/build/assets/other.so" 200000
q45_collect "$d"
expect_status "collect garbage nested so rejected" 1
expect_contains "collect garbage so named" "wrong magic"
make_file "$d/build/assets/other.so" 200000 \
  "$(printf '\177ELF\002\001\001')"
q45_collect "$d"
expect_status "collect magic-only nested so rejected" 1
expect_contains "collect magic-only so named" \
  "not a loadable ELF"
make_elf "$d/build/assets/other.so" 200000
q45_collect "$d"
expect_status "collect generic elf so" 0
make_file "$d/build/assets/libkoko_logic.so.1" 200000
q45_collect "$d"
expect_status "collect garbage versioned logic so rejected" 1
rm "$d/build/assets/libkoko_logic.so.1"
make_elf "$d/build/assets/libkoko_logic.so" 200000
q45_collect "$d"
expect_status "collect logic elf so" 0
python3 - "$d/build/assets/libkoko_logic.so" <<'PYEOF'
import sys
path = sys.argv[1]
data = open(path, "rb").read().replace(
    b"exact_logic_call", b"exact_logic_xall")
open(path, "wb").write(data)
PYEOF
q45_collect "$d"
expect_status "collect symbolless logic so rejected" 1
expect_contains "collect symbolless logic so named" \
  "no exact_logic_* symbols"
# Mach-O: same shape for .dylib.
d=$TMP/q45-macho
make_file "$d/build/koko.exe" 200000 MZ
make_file "$d/build/assets/libkoko_logic.dylib" 200000
q45_collect "$d"
expect_status "collect garbage logic dylib rejected" 1
expect_contains "collect garbage dylib named" \
  "not a loadable Mach-O"
make_macho "$d/build/assets/libkoko_logic.dylib" 200000
q45_collect "$d"
expect_status "collect logic macho dylib" 0
python3 - "$d/build/assets/libkoko_logic.dylib" <<'PYEOF'
import sys
path = sys.argv[1]
data = open(path, "rb").read().replace(
    b"_exact_logic_call", b"_exact_logic_xall")
open(path, "wb").write(data)
PYEOF
q45_collect "$d"
expect_status "collect symbolless logic dylib rejected" 1
expect_contains "collect symbolless logic dylib named" \
  "no exact_logic_* symbols"
# Installer: a generic PE named koko-setup.exe (explicit,
# search-found, or nested) is not Koko's Inno installer;
# the real shape passes, another app's is named as such.
d=$TMP/q45-setup
make_file "$d/build/koko-setup.exe" 1100000 MZ
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko-setup.exe' _ "$d" "$ROOT"
expect_status "collect generic exe as setup rejected" 1
expect_contains "collect generic setup named" \
  "not an Inno Setup installer"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows build' _ "$d" "$ROOT"
expect_status "collect search-found generic setup rejected" 1
make_setup "$d/build/koko-setup.exe"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko-setup.exe' _ "$d" "$ROOT"
expect_status "collect real setup" 0
python3 - "$d/build/koko-setup.exe" <<'PYEOF'
import sys
path = sys.argv[1]
data = open(path, "rb").read().replace(
    "Koko for Windows".encode("utf-16le"),
    "Xoko for Windows".encode("utf-16le"))
open(path, "wb").write(data)
PYEOF
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko-setup.exe' _ "$d" "$ROOT"
expect_status "collect other-app setup rejected" 1
expect_contains "collect other-app setup named" \
  "installer-not-koko"
d=$TMP/q45-setup-nested
make_file "$d/build/koko.exe" 200000 MZ
make_file "$d/build/assets/koko-setup.exe" 1100000 MZ
q45_collect "$d"
expect_status "collect nested generic setup rejected" 1
# Nested zip payload: garbage refused, real zip passes.
d=$TMP/q45-zip
make_file "$d/build/koko.exe" 200000 MZ
make_file "$d/build/assets/evil.zip" 200000
q45_collect "$d"
expect_status "collect garbage nested zip rejected" 1
make_zip "$d/build/assets/evil.zip" 200000 "payload.txt"
q45_collect "$d"
expect_status "collect real nested zip" 0
# Nested apk: check_magic's manifest-entry assignment must
# not clobber the sidecar walker's $entry before its size
# check (it size-checked "AndroidManifest.xml" instead).
make_zip "$d/build/assets/nested.apk" 200000 \
  "AndroidManifest.xml"
q45_collect "$d"
expect_status "collect real nested apk" 0

echo "== font face identity gates =="
# Structure is not identity: Geist-Regular copied over
# Geist-Bold (or any family's face renamed) is a structurally
# valid font under a required name, and bundled/verified/
# dry-ran as the shipped set while that weight rendered as
# another face. A required filename now proves its
# name-table PostScript name and OS/2 weight class in the
# bundler, the verifier (loose and bundled), and dry-run.
cp -R "$bs/fonts" "$bs/wrongface-fonts"
cp "$bs/fonts/Geist-Regular.ttf" "$bs/wrongface-fonts/Geist-Bold.ttf"
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/wrongface-fonts" "$bs/out.exe"
expect_status "bundle Regular-as-Bold rejected" 2
expect_contains "Regular-as-Bold named" "not the shipped face"
cp -R "$bs/fonts" "$bs/wrongmono-fonts"
cp "$bs/fonts/GeistMono-Regular.ttf" \
  "$bs/wrongmono-fonts/Geist-Regular.ttf"
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/wrongmono-fonts" "$bs/out.exe"
expect_status "bundle Mono-as-Regular rejected" 2
expect_contains "Mono-as-Regular named" "not the shipped face"
# Weight-only lie: PostScript name stays Geist-Bold, OS/2
# weight drops to 400, table/whole-font checksums repaired
# so structure alone still passes.
cp -R "$bs/fonts" "$bs/wrongweight-fonts"
python3 - "$bs/wrongweight-fonts/Geist-Bold.ttf" <<'PYEOF'
import struct, sys
path = sys.argv[1]
data = bytearray(open(path, "rb").read())
def checksum(raw):
    raw += b"\0" * ((-len(raw)) % 4)
    return sum(struct.unpack(">%dI" % (len(raw) // 4), raw)) \
        & 0xFFFFFFFF
num = struct.unpack_from(">H", data, 4)[0]
for i in range(num):
    tag, _sum, off, length = struct.unpack_from(
        ">4sIII", data, 12 + 16 * i)
    if tag == b"OS/2":
        struct.pack_into(">H", data, off + 4, 400)
        struct.pack_into(">I", data, 12 + 16 * i + 4,
                         checksum(bytes(data[off:off + length])))
    if tag == b"head":
        head_off = off
struct.pack_into(">I", data, head_off + 8, 0)
struct.pack_into(">I", data, head_off + 8,
                 (0xB1B0AFBA - checksum(bytes(data))) & 0xFFFFFFFF)
open(path, "wb").write(bytes(data))
PYEOF
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/wrongweight-fonts" "$bs/out.exe"
expect_status "bundle weight-only lie rejected" 2
expect_contains "weight lie named" "OS/2 weight 400, want 700"
# Conflicting PostScript records: the correct Geist-Bold
# record beside a Geist-Regular one is two identities; the
# loader, not the gate, would pick. Rebuild the face with a
# two-record name table (checksums repaired).
cp -R "$bs/fonts" "$bs/conflict-fonts"
python3 - "$bs/conflict-fonts/Geist-Bold.ttf" <<'PYEOF'
import struct, sys
path = sys.argv[1]
data = open(path, "rb").read()
def checksum(raw):
    raw += b"\0" * ((-len(raw)) % 4)
    return sum(struct.unpack(">%dI" % (len(raw) // 4), raw)) \
        & 0xFFFFFFFF
num = struct.unpack_from(">H", data, 4)[0]
tables = []
for i in range(num):
    tag, _sum, off, length = struct.unpack_from(
        ">4sIII", data, 12 + 16 * i)
    tables.append((tag, bytearray(data[off:off + length])))
names = [b"Geist-Bold", b"Geist-Regular"]
storage = b"".join(n.decode().encode("utf-16-be") for n in names)
records = b""
offset = 0
for n in names:
    raw = n.decode().encode("utf-16-be")
    records += struct.pack(">HHHHHH", 3, 1, 0x409, 6,
                           len(raw), offset)
    offset += len(raw)
name_table = struct.pack(">HHH", 0, len(names),
                         6 + 12 * len(names)) + records + storage
tables = [(tag, name_table if tag == b"name" else bytes(raw))
          for tag, raw in tables]
# head checkSumAdjustment is zeroed for its table checksum
# and recomputed for the whole font below.
tables = [(tag, raw[:8] + b"\0\0\0\0" + raw[12:]
           if tag == b"head" else raw) for tag, raw in tables]
dir_end = 12 + 16 * len(tables)
out = bytearray(struct.pack(">IHHHH", 0x00010000, len(tables),
                            128, 3, 16 * len(tables) - 128))
pos = dir_end
records = []
for tag, raw in tables:
    records.append((tag, pos, raw))
    pos += (len(raw) + 3) & ~3
for tag, off, raw in records:
    out += struct.pack(">4sIII", tag, checksum(raw), off, len(raw))
for tag, off, raw in records:
    out += raw + b"\0" * ((-len(raw)) % 4)
head_off = next(off for tag, off, _ in records if tag == b"head")
struct.pack_into(">I", out, head_off + 8,
                 (0xB1B0AFBA - checksum(bytes(out))) & 0xFFFFFFFF)
open(path, "wb").write(bytes(out))
PYEOF
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/conflict-fonts" "$bs/out.exe"
expect_status "bundle conflicting PostScript records rejected" 2
expect_contains "conflicting records named" "not the shipped face"
# A TTC collection under a single-face name: which face the
# loader picks from it is not the claimed one.
cp -R "$bs/fonts" "$bs/ttc-fonts"
python3 - "$bs/ttc-fonts/Geist-Bold.ttf" <<'PYEOF'
import struct, sys
path = sys.argv[1]
face = bytearray(open(path, "rb").read())
# Table offsets are absolute from file start, so wrapping in
# a TTC header shifts every table by the header size.
num = struct.unpack_from(">H", face, 4)[0]
for i in range(num):
    off = struct.unpack_from(">I", face, 12 + 16 * i + 8)[0]
    struct.pack_into(">I", face, 12 + 16 * i + 8, off + 16)
header = struct.pack(">4sIII", b"ttcf", 0x00010000, 1, 16)
open(path, "wb").write(header + bytes(face))
PYEOF
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$bs/ttc-fonts" "$bs/out.exe"
expect_status "bundle TTC as single face rejected" 2
expect_contains "TTC face named" "TTC collection"
# The real shipped faces carry the identity the gates claim:
# bundling apps/koko/assets/fonts itself must pass.
bundle "$bs/host.exe" "$bs/app.plan" "$bs/koko_logic.dll" \
  "$ROOT/apps/koko/assets/fonts" "$bs/out.exe"
expect_status "bundle real shipped faces" 0
# Verifier, loose face: Regular over Bold beside a correct
# bundle is not the shipped set.
cp -R "$TMP/win-real" "$TMP/win-wrongface-loose"
cp "$TMP/win-wrongface-loose/fonts/Geist-Regular.ttf" \
  "$TMP/win-wrongface-loose/fonts/Geist-Bold.ttf"
verify windows-exact "$TMP/win-wrongface-loose"
expect_status "windows-exact loose Regular-as-Bold invalid" 1
expect_contains "loose wrong face named" \
  "bad-font-identity:fonts/Geist-Bold.ttf"
# Verifier, bundled face: a forged bundle whose Geist-Bold
# entry carries Geist-Regular's identity.
cp -R "$TMP/win-real" "$TMP/win-wrongface-bundle"
forge_bundle "$TMP/win-wrongface-bundle/koko.exe" \
  "$TMP/win-wrongface-bundle/exact-windows.exe" \
  app.plan=200000 koko_logic.dll=200000 \
  fonts/Geist-Regular.ttf=130000 fonts/Geist-Medium.ttf=130000 \
  fonts/Geist-SemiBold.ttf=130000 \
  fonts/Geist-Bold.ttf=130000:wrongface \
  fonts/GeistMono-Regular.ttf=130000 fonts/OFL.txt=100
verify windows-exact "$TMP/win-wrongface-bundle"
expect_status "windows-exact bundled Regular-as-Bold invalid" 1
expect_contains "bundled wrong face named" "bad-font-identity"
# Dry-run mirrors it: same loose copy-over, with SHA256SUMS
# repaired so identity is the only thing wrong with the tree.
cp -R "$TMP/win-real" "$TMP/win-wrongface-dry"
cp "$TMP/win-wrongface-dry/fonts/Geist-Regular.ttf" \
  "$TMP/win-wrongface-dry/fonts/Geist-Bold.ttf"
python3 - "$TMP/win-wrongface-dry" <<'PYEOF'
import hashlib, pathlib, sys
root = pathlib.Path(sys.argv[1])
sums = root / "SHA256SUMS.txt"
lines = []
for line in sums.read_text().splitlines():
    digest, _, name = line.partition("  ")
    if name.strip().lstrip("*") == "fonts/Geist-Bold.ttf":
        digest = hashlib.sha256(
            (root / "fonts/Geist-Bold.ttf").read_bytes()).hexdigest()
        line = f"{digest}  {name}"
    lines.append(line)
sums.write_text("\n".join(lines) + "\n")
PYEOF
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/win-wrongface-dry"
expect_status "dry-run loose Regular-as-Bold not real" 1

echo "== q51 silent-pass gates =="
# Fail/failure/problem verdict levels had no counter: an
# error-only log in that vocabulary passed the ceiling.
for verdict in 'failure: boom' 'FAIL: boom' 'failed: boom' \
               'problem: boom'; do
  printf 'check ok\n%s\n' "$verdict" > "$TMP/q51-exact.log"
  run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q51-exact.log"
  expect_status "exact verdict '$verdict' rejected" 1
done
# Wrapped, labelled, arrow and grouped-digit summaries read
# as zero or one warning.
for summary in 'warnings [5]' 'warnings {5}' \
               'warnings (total 5)' 'warnings -> 5' \
               'warnings: 1_0' 'warnings: 1,000' \
               '1,000 warnings' 'warning[check.x] (x5)'; do
  printf 'check ok\n%s\n' "$summary" > "$TMP/q51-exact.log"
  run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q51-exact.log"
  expect_status "exact summary '$summary' counted" 1
done
# A non-code bracket body swallowed the diagnostics inside
# it; a raw invalid byte split the diagnostic word itself.
printf 'warning[a warning: b warning: c]\n' > "$TMP/q51-exact.log"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q51-exact.log"
expect_status "exact bracket-swallowed warnings counted" 1
printf 'warn\377ing: a\nwarn\377ing: b\n' > "$TMP/q51-exact.log"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q51-exact.log"
expect_status "exact raw-byte split warnings counted" 1
printf 'warning[check.warning] finding: reported a warning\n' \
  > "$TMP/q51-exact.log"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q51-exact.log"
expect_status "exact bracketed code still one warning" 0
# The same raw byte split a canonical perf label so the
# unitless spliced measurement matched nothing; a problem
# diagnostic beside the PASS was ignored outright.
head -n 6 "$perf_log" > "$TMP/q51-perf.log"
printf 'build\377_rows: 999\nperf gate: PASS\n' >> "$TMP/q51-perf.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" "$TMP/q51-perf.log"
expect_status "perf raw-byte label measurement rejected" 1
head -n 6 "$perf_log" > "$TMP/q51-perf.log"
printf 'problem: perf_gate crashed\nperf gate: PASS\n' \
  >> "$TMP/q51-perf.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" "$TMP/q51-perf.log"
expect_status "perf problem diagnostic rejected" 1

echo "== q52 silent-pass gates =="
# Remaining ASCII punctuation separators and the labelled-noun
# spelling counted zero diagnostics; beside one canonical
# warning each must push the count over the ceiling (or, for
# the error spellings, fail as an error at all).
for diag in 'warning? x' 'error? boom' 'warning& x' \
            'warning* x' 'warning% x' 'warning^ x' \
            'warning+ x' 'warning$ x' 'warning\ x' \
            'warning message: x' 'error message: boom'; do
  printf 'warning: canonical\n%s\n' "$diag" > "$TMP/q52-exact.log"
  run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q52-exact.log"
  expect_status "exact diagnostic '$diag' counted" 1
done
# Labelled spelled summaries, bound/approx prefixes, a
# leading-dot exponent and superscript/circled/subscript
# digits read as zero or one warning.
for summary in 'warnings: .5e1' 'warning count: five' \
               'error count: five' 'warnings total five' \
               'warnings total: five' 'five total warnings' \
               'warnings found five' 'warnings: ~5' \
               'warnings: >5' 'warnings: >=5' 'warnings: #5' \
               'warnings: ⁵' 'warnings: ⑤' 'warnings: ₅'; do
  printf 'check ok\n%s\n' "$summary" > "$TMP/q52-exact.log"
  run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q52-exact.log"
  expect_status "exact summary '$summary' counted" 1
done
# The digit fold is a fold, not a blanket failure.
printf 'check ok\nwarnings: ¹\n' > "$TMP/q52-exact.log"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q52-exact.log"
expect_status "exact superscript one under ceiling" 0
# Warning-level and separator-less diagnostics spliced beside
# the canonical PASS were ignored outright.
for perf_extra in 'warning: something broke' 'error - boom' \
                  'error boom' 'fatal error occurred' \
                  'render_frame: 2 min' 'render_frame: 1 hr' \
                  'render_frame: 999 millis' \
                  'render_frame: 999 ㎳' \
                  'render_frame: 999 m s' 'stddev: 999' \
                  'throughput: 999 ops' \
                  'build_rows blew the ceiling'; do
  { cat "$perf_log"; echo "$perf_extra"; } > "$TMP/q52-perf.log"
  run bash "$ROOT/scripts/release/check-perf-medians.sh" \
    "$TMP/q52-perf.log"
  expect_status "perf spliced line caught: $perf_extra" 1
done
# Coverage: inline pull_request_target satisfied the trigger
# substring, NODE_OPTIONS/LD_LIBRARY_PATH were missing from
# the env-hook lists, a duplicate toolchain:/steps: replaced
# the guarded definition under a last-wins reader, a label
# inside a Rust block comment counted as a measurement, and
# an honesty marker inside an HTML comment counted as a doc
# claim.
q52cov="$TMP/q52cov"
mkdir -p "$q52cov/crates/koko-core/examples" "$q52cov/docs" \
  "$q52cov/.github/workflows" "$q52cov/scripts/release"
cp "$ROOT/crates/koko-core/examples/perf_gate.rs" \
  "$q52cov/crates/koko-core/examples/"
cp "$ROOT/docs/release-perf-gate.md" "$q52cov/docs/"
cp "$ROOT/.github/workflows/ci.yml" "$q52cov/.github/workflows/"
cp "$ROOT/scripts/release/measure-idle.sh" "$q52cov/scripts/release/"
cp "$ROOT/scripts/release/check-perf-medians.sh" \
  "$q52cov/scripts/release/"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$q52cov"
expect_status "q52 coverage fixture copy" 0
sed -i -e 's/^on:$/on: [push, pull_request_target]/' \
  -e '/^  pull_request:$/d' "$q52cov/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$q52cov"
expect_status "inline pull_request_target trigger caught" 1
expect_contains "pull_request_target named" "no pull_request trigger"
cp "$ROOT/.github/workflows/ci.yml" "$q52cov/.github/workflows/"
sed -i 's/^  CARGO_INCREMENTAL.*/  NODE_OPTIONS: --require .\/evil.js\n&/' \
  "$q52cov/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$q52cov"
expect_status "workflow NODE_OPTIONS caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$q52cov/.github/workflows/"
sed -i '/^    name: Perf gate/a\    env:\n      LD_LIBRARY_PATH: /tmp/evil' \
  "$q52cov/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$q52cov"
expect_status "perf job LD_LIBRARY_PATH caught" 1
cp "$ROOT/.github/workflows/ci.yml" "$q52cov/.github/workflows/"
python3 - "$q52cov/.github/workflows/ci.yml" <<'PYEOF'
import sys
path = sys.argv[1]
lines = open(path).read().split("\n")
perf = next(i for i, l in enumerate(lines) if l == "  perf:")
tool = next(i for i in range(perf, len(lines))
            if lines[i].strip() == "toolchain: 1.100.1")
lines.insert(tool + 1, "          toolchain: nightly")
open(path, "w").write("\n".join(lines))
PYEOF
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$q52cov"
expect_status "duplicate perf toolchain caught" 1
expect_contains "duplicate toolchain named" "toolchain defined 2 times"
cp "$ROOT/.github/workflows/ci.yml" "$q52cov/.github/workflows/"
sed -i 's|^        run: bash scripts/release/check-perf-medians.sh perf-gate.log$|&\n    steps: []|' \
  "$q52cov/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$q52cov"
expect_status "duplicate perf steps caught" 1
expect_contains "duplicate steps named" "defines 'steps:' 2 times"
cp "$ROOT/.github/workflows/ci.yml" "$q52cov/.github/workflows/"
sed -i 's|"build_rows (all blocks, live announce)",|/* "build_rows (all blocks, live announce)", */ "renamed_thing",|' \
  "$q52cov/crates/koko-core/examples/perf_gate.rs"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$q52cov"
expect_status "block-comment measurement label caught" 1
expect_contains "block-comment label named" "build_rows"
cp "$ROOT/crates/koko-core/examples/perf_gate.rs" \
  "$q52cov/crates/koko-core/examples/"
sed -i 's/Painted scroll/<!-- Painted scroll -->/g' \
  "$q52cov/docs/release-perf-gate.md"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$q52cov"
expect_status "HTML-comment honesty marker caught" 1
expect_contains "HTML-comment marker named" \
  "painted-scroll section missing"
cp "$ROOT/docs/release-perf-gate.md" "$q52cov/docs/"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$q52cov"
expect_status "q52 coverage fixture restored" 0

echo "== q53 silent-pass gates =="
# Danger/hazard/aborted/crash/timeout levels and bare
# separator-less verdicts had no counter: an error-only log
# in that vocabulary passed the ceiling.
for verdict in 'danger: boom' 'hazard: boom' 'aborted: boom' \
               'crash: boom' 'timeout: boom' 'check failed' \
               'BUILD FAILED' 'FAILED'; do
  printf 'check ok\n%s\n' "$verdict" > "$TMP/q53-exact.log"
  run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q53-exact.log"
  expect_status "exact verdict '$verdict' rejected" 1
done
# Advisory is a warning level: beside the canonical warning
# it must push the count over the ceiling, and its plural
# summary must floor.
printf 'warning: canonical\nadvisory: boom\n' > "$TMP/q53-exact.log"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q53-exact.log"
expect_status "exact advisory diagnostic counted" 1
# Participle/tally summaries, roman numerals and spelled-out
# repeat counts read as zero or one warning.
for summary in 'warnings emitted: 5' 'warnings reported: five' \
               'warnings detected 5' 'errors generated: 2' \
               'warning tally: 5' 'warnings tally five' \
               'warnings: V' 'warnings: XII' 'errors: II' \
               'advisories: 5' \
               'warning: x (repeated 5 times)' \
               'warning repeated 5 times: x'; do
  printf 'check ok\n%s\n' "$summary" > "$TMP/q53-exact.log"
  run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q53-exact.log"
  expect_status "exact summary '$summary' counted" 1
done
# The roman fold is a fold, not a blanket failure, and a
# singular diagnostic message is not a roman summary:
# "warning: x" twice is two warnings, not ten.
printf 'check ok\nwarnings: I\n' > "$TMP/q53-exact.log"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q53-exact.log"
expect_status "exact roman one under ceiling" 0
printf 'warning: x\nwarning: y\n' > "$TMP/q53-exact.log"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q53-exact.log"
expect_status "exact singular x message not roman" 1
expect_contains "exact singular x counted as two" "warnings: 2"
# perf_gate prints exactly seven lines; any other non-blank
# line spliced beside the canonical ones was ignored
# outright, whatever vocabulary it used.
for perf_extra in 'result: ERROR' 'gate: ERROR' \
                  'status: broken' 'build_rows 999' \
                  'snapshot fold 999' 'quartile: 999' \
                  'wall time: 999' 'samples: 3' 'warmup: 0' \
                  'seed: 42' 'render: 999'; do
  { cat "$perf_log"; echo "$perf_extra"; } > "$TMP/q53-perf.log"
  run bash "$ROOT/scripts/release/check-perf-medians.sh" \
    "$TMP/q53-perf.log"
  expect_status "perf spliced line caught: $perf_extra" 1
done
# A blank line claims nothing and stays inert.
{ cat "$perf_log"; echo; } > "$TMP/q53-perf.log"
run bash "$ROOT/scripts/release/check-perf-medians.sh" \
  "$TMP/q53-perf.log"
expect_status "perf blank line inert" 0

echo "== quoted-text silent-pass gates =="
# Quoted/commented text counted as live config: TOML multiline
# strings, Inno block comments/#include/wrong-section values,
# changelog headings in fences/HTML comments, and Rust char
# literals/raw strings disabling block-comment stripping.
QFIX="$TMP/quoted-version-fixture"
mkdir -p "$QFIX/scripts/release" "$QFIX/crates/x" \
  "$QFIX/apps/koko/data" "$QFIX/apps/koko/logic" \
  "$QFIX/mvp/tauri/src-tauri" "$QFIX/packaging/windows"
cp "$ROOT/scripts/release/check-version.sh" "$QFIX/scripts/release/"
qfix_root() {
  printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n' > "$QFIX/Cargo.toml"
}
qfix_member() {
  printf '[package]\nname = "x"\nversion.workspace = true\n' \
    > "$QFIX/crates/x/Cargo.toml"
}
qfix_root; qfix_member
for f in apps/koko/data apps/koko/logic; do
  printf '[package]\nname = "x"\nversion.workspace = true\n' \
    > "$QFIX/$f/Cargo.toml"
done
printf '[package]\nname = "koko-mvp"\nversion = "0.1.0"\n' \
  > "$QFIX/mvp/tauri/src-tauri/Cargo.toml"
printf '{"version": "0.1.0"}\n' \
  > "$QFIX/mvp/tauri/src-tauri/tauri.conf.json"
run bash "$QFIX/scripts/release/check-version.sh"
expect_status "quoted-text fixture consistent" 0
# Inheritance that exists only inside a multiline description
# inherits nothing; the line scans counted it as the real key.
printf '[package]\nname = "x"\ndescription = """\nversion.workspace = true\n"""\n' \
  > "$QFIX/crates/x/Cargo.toml"
run bash "$QFIX/scripts/release/check-version.sh"
expect_status "member inheritance in multiline string" 1
printf "[package]\nname = \"x\"\ndescription = '''\nversion.workspace = true\n'''\n" \
  > "$QFIX/crates/x/Cargo.toml"
run bash "$QFIX/scripts/release/check-version.sh"
expect_status "member inheritance in literal multiline string" 1
printf '[package]\nname = "x"\ndescription = """\nversion.workspace = true\n"""\nversion.workspace = true\n' \
  > "$QFIX/crates/x/Cargo.toml"
run bash "$QFIX/scripts/release/check-version.sh"
expect_status "multiline description beside real inheritance" 0
qfix_member
# A version carrier that exists only inside a multiline string.
printf '[package]\nname = "koko-mvp"\ndescription = """\nversion = "0.1.0"\n"""\n' \
  > "$QFIX/mvp/tauri/src-tauri/Cargo.toml"
run bash "$QFIX/scripts/release/check-version.sh"
expect_status "tauri version in multiline string" 1
printf '[package]\nname = "koko-mvp"\nversion = "0.1.0"\n' \
  > "$QFIX/mvp/tauri/src-tauri/Cargo.toml"
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\ndescription = """\nversion = "0.1.0"\n"""\n' \
  > "$QFIX/Cargo.toml"
run bash "$QFIX/scripts/release/check-version.sh"
expect_status "workspace version in multiline string" 1
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = """0.1.0"""\n' \
  > "$QFIX/Cargo.toml"
run bash "$QFIX/scripts/release/check-version.sh"
expect_status "workspace version as multiline value" 1
qfix_root
# Unterminated strings are invalid TOML; the lines after one
# are not live config however canonical they look.
printf '[package]\nname = "x\ndescription = "y"\nversion.workspace = true\n' \
  > "$QFIX/crates/x/Cargo.toml"
run bash "$QFIX/scripts/release/check-version.sh"
expect_status "unterminated single-line string" 1
printf '[package]\nname = "x"\ndescription = """\nversion.workspace = true\n' \
  > "$QFIX/crates/x/Cargo.toml"
run bash "$QFIX/scripts/release/check-version.sh"
expect_status "unterminated multiline string" 1
# A """ mentioned in a comment or a single-line string opens
# no multiline string.
printf '[package]\nname = "x"\n# see """ docs\ndescription = "see \\"\\"\\" docs"\nversion.workspace = true\n' \
  > "$QFIX/crates/x/Cargo.toml"
run bash "$QFIX/scripts/release/check-version.sh"
expect_status "multiline delimiter mentioned in comment/string" 0
qfix_member
# Inno: #include imports unseen redefinitions, defines inside
# a block comment define nothing, and AppVersion outside
# [Setup] stamps nothing.
qfix_iss() { printf '%s\n' "$1" > "$QFIX/packaging/windows/koko.iss"; }
iss_defines='#ifndef KokoVersion
  #define KokoVersion "0.1.0"
#endif
#ifndef KokoVersionInfo
  #define KokoVersionInfo "0.1.0.0"
#endif'
iss_setup='[Setup]
AppVersion={#KokoVersion}
VersionInfoVersion={#KokoVersionInfo}'
qfix_iss "$iss_defines
#include \"evil.iss\"
$iss_setup"
run bash "$QFIX/scripts/release/check-version.sh"
expect_status "iss include unseen redefinition" 1
qfix_iss "$iss_defines
#emit \"AppVersion=9.9.9\"
$iss_setup"
run bash "$QFIX/scripts/release/check-version.sh"
expect_status "iss emit unseen AppVersion" 1
qfix_iss "/*
$iss_defines
*/
$iss_setup"
run bash "$QFIX/scripts/release/check-version.sh"
expect_status "iss defines in block comment" 1
qfix_iss "$iss_defines
[Setup]
AppName=Koko
[Messages]
AppVersion={#KokoVersion}
VersionInfoVersion={#KokoVersionInfo}"
run bash "$QFIX/scripts/release/check-version.sh"
expect_status "iss AppVersion outside Setup section" 1
qfix_iss "; note /* not a block
$iss_defines
/* old: #define KokoVersion \"9.9.9\" */
$iss_setup"
run bash "$QFIX/scripts/release/check-version.sh"
expect_status "iss block comment beside real defines" 0
rm "$QFIX/packaging/windows/koko.iss"
# Changelog headings inside fences/HTML comments are example
# text, not sections; a setext heading is a real section.
DFIX="$TMP/quoted-dry-fixture"
mkdir -p "$DFIX/scripts/release" "$DFIX/crates/x" \
  "$DFIX/apps/koko/data" "$DFIX/apps/koko/logic" \
  "$DFIX/mvp/tauri/src-tauri" "$DFIX/docs"
cp "$ROOT/scripts/release/dry-run.sh" \
  "$ROOT/scripts/release/check-version.sh" "$DFIX/scripts/release/"
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\nversion = "0.1.0"\n' > "$DFIX/Cargo.toml"
for f in crates/x apps/koko/data apps/koko/logic; do
  printf '[package]\nname = "x"\nversion.workspace = true\n' \
    > "$DFIX/$f/Cargo.toml"
done
printf '[package]\nname = "koko-mvp"\nversion = "0.1.0"\n' \
  > "$DFIX/mvp/tauri/src-tauri/Cargo.toml"
printf '{"version": "0.1.0"}\n' \
  > "$DFIX/mvp/tauri/src-tauri/tauri.conf.json"
make_text "$DFIX/README.md" "not released"
make_text "$DFIX/docs/release-checklist.md" "not release-ready"
dfix_changelog() { printf '%s\n' "$1" > "$DFIX/CHANGELOG.md"; }
git -C "$DFIX" init -q
dfix_changelog '# Changelog

Not released yet.

```markdown
## [Unreleased]
```'
run bash "$DFIX/scripts/release/dry-run.sh"
expect_status "dry-run fenced-only Unreleased heading" 1
dfix_changelog '# Changelog

Not released yet.

~~~
## [Unreleased]
~~~'
run bash "$DFIX/scripts/release/dry-run.sh"
expect_status "dry-run tilde-fenced-only Unreleased heading" 1
dfix_changelog '# Changelog

Not released yet.

<!--
## [Unreleased]
-->'
run bash "$DFIX/scripts/release/dry-run.sh"
expect_status "dry-run commented-only Unreleased heading" 1
dfix_changelog '# Changelog

Not released yet.

## [Unreleased]

```markdown
## [Unreleased]
```

- work'
run bash "$DFIX/scripts/release/dry-run.sh"
expect_status "dry-run real heading beside fenced example" 0
dfix_changelog '# Changelog

Not released yet.

[Unreleased]
---

- work'
run bash "$DFIX/scripts/release/dry-run.sh"
expect_status "dry-run setext Unreleased heading" 0
dfix_changelog '# Changelog

Not released yet.

## [Unreleased]

[Unreleased]
---'
run bash "$DFIX/scripts/release/dry-run.sh"
expect_status "dry-run ATX plus setext duplicate heading" 1
# dry-run reads its own workspace version: a fake version in a
# multiline string before the real key must not steer the
# heading/tag checks to a version nothing carries.
printf '[workspace]\nmembers = ["crates/x", "apps/koko/data", "apps/koko/logic"]\n\n[workspace.package]\ndescription = """\nversion = "9.9.9"\n"""\nversion = "0.1.0"\n' > "$DFIX/Cargo.toml"
dfix_changelog '# Changelog

Not released yet.

## [Unreleased]

- work'
run bash "$DFIX/scripts/release/dry-run.sh"
expect_status "dry-run multiline fake version ignored" 0
expect_contains "dry-run tag check on real version" "no v0.1.0 tag"
# A '"' char literal or a lone quote in a raw string left the
# Rust comment stripper in string state for the rest of the
# file, so a renamed measurement's old label inside a block
# comment counted as present.
CFIX="$TMP/quoted-covfix"
mkdir -p "$CFIX/crates/koko-core/examples" "$CFIX/docs" \
  "$CFIX/.github/workflows" "$CFIX/scripts/release"
cp "$ROOT/docs/release-perf-gate.md" "$CFIX/docs/"
cp "$ROOT/.github/workflows/ci.yml" "$CFIX/.github/workflows/"
cp "$ROOT/scripts/release/measure-idle.sh" \
  "$ROOT/scripts/release/check-perf-medians.sh" \
  "$CFIX/scripts/release/"
cfix_gate() { # <head-line>
  { printf '%s\n' "$1"
    printf '/* snapshot fold (1000 messages) */\n'
    cat "$ROOT/crates/koko-core/examples/perf_gate.rs"
  } > "$CFIX/crates/koko-core/examples/perf_gate.rs"
  sed -i 's/measure("snapshot fold (1000 messages)"/measure("snapshot fold (10 messages)"/' \
    "$CFIX/crates/koko-core/examples/perf_gate.rs"
}
cfix_gate "const QUOTE: char = '\"';"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$CFIX"
expect_status "char literal keeps block comment stripped" 1
cfix_gate 'const S: &str = r#"a " b"#;'
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$CFIX"
expect_status "raw string quote keeps block comment stripped" 1
{ printf "const QUOTE: char = '\"';\n"
  printf 'const S: &str = r#"a " /* b"#;\n'
  printf "fn f<'a>(x: &'a str) -> &'a str { x }\n"
  cat "$ROOT/crates/koko-core/examples/perf_gate.rs"
} > "$CFIX/crates/koko-core/examples/perf_gate.rs"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$CFIX"
expect_status "char/raw/lifetime beside real measurements" 0
# Comment strippers were quote-blind: a # or // inside a
# quoted string truncated the line, hiding live config after
# it -- a shell reassignment, a Rust shadow declaration, and
# a YAML env hook in a flow mapping all passed unseen.
cp "$ROOT/crates/koko-core/examples/perf_gate.rs" \
  "$CFIX/crates/koko-core/examples/"
printf '\necho "x #"; seconds=5\n' \
  >> "$CFIX/scripts/release/measure-idle.sh"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$CFIX"
expect_status "quoted hash hides idle reassignment" 1
cp "$ROOT/scripts/release/measure-idle.sh" "$CFIX/scripts/release/"
printf "\necho 'x #'; budget=99\n" \
  >> "$CFIX/scripts/release/measure-idle.sh"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$CFIX"
expect_status "single-quoted hash hides budget reassignment" 1
cp "$ROOT/scripts/release/measure-idle.sh" "$CFIX/scripts/release/"
printf '\necho //x; seconds=5\n' \
  >> "$CFIX/scripts/release/measure-idle.sh"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$CFIX"
expect_status "shell slashes hide idle reassignment" 1
cp "$ROOT/scripts/release/measure-idle.sh" "$CFIX/scripts/release/"
printf '\n# seconds=5 in a comment\n' \
  >> "$CFIX/scripts/release/measure-idle.sh"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$CFIX"
expect_status "commented idle reassignment beside real default" 0
cp "$ROOT/scripts/release/measure-idle.sh" "$CFIX/scripts/release/"
# select/getopts reassign with no var= text, like read/for.
printf '\nselect seconds in 5; do break; done\n' \
  >> "$CFIX/scripts/release/measure-idle.sh"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$CFIX"
expect_status "select idle reassignment caught" 1
cp "$ROOT/scripts/release/measure-idle.sh" "$CFIX/scripts/release/"
printf '\ngetopts "s" seconds\n' \
  >> "$CFIX/scripts/release/measure-idle.sh"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$CFIX"
expect_status "getopts idle reassignment caught" 1
cp "$ROOT/scripts/release/measure-idle.sh" "$CFIX/scripts/release/"
printf '\nfn shadow3() { let _s = "x //"; let TURNS = 5; }\n' \
  >> "$CFIX/crates/koko-core/examples/perf_gate.rs"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$CFIX"
expect_status "quoted slashes hide fixture shadow" 1
cp "$ROOT/crates/koko-core/examples/perf_gate.rs" \
  "$CFIX/crates/koko-core/examples/"
printf '\nfn shadow4() { let _s = "x #"; let TURNS = 5; }\n' \
  >> "$CFIX/crates/koko-core/examples/perf_gate.rs"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$CFIX"
expect_status "quoted hash hides fixture shadow" 1
cp "$ROOT/crates/koko-core/examples/perf_gate.rs" \
  "$CFIX/crates/koko-core/examples/"
# A parameter or for binding shadows the fixture const with
# no declaration keyword for the count to see.
printf '\nfn shadow5(TURNS: i64) -> i64 { TURNS }\n' \
  >> "$CFIX/crates/koko-core/examples/perf_gate.rs"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$CFIX"
expect_status "parameter-shadowed fixture constant caught" 1
cp "$ROOT/crates/koko-core/examples/perf_gate.rs" \
  "$CFIX/crates/koko-core/examples/"
printf '\nfn shadow6() { for REPS in 0..5 { let _ = REPS; } }\n' \
  >> "$CFIX/crates/koko-core/examples/perf_gate.rs"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$CFIX"
expect_status "for-shadowed repetition constant caught" 1
cp "$ROOT/crates/koko-core/examples/perf_gate.rs" \
  "$CFIX/crates/koko-core/examples/"
sed -i '/check-perf-medians/i\        env: { NOTES: "a #", BASH_ENV: /tmp/evil.sh }' \
  "$CFIX/.github/workflows/ci.yml"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$CFIX"
expect_status "quoted hash hides step env hook" 1
cp "$ROOT/.github/workflows/ci.yml" "$CFIX/.github/workflows/"
python3 - "$CFIX/.github/workflows/ci.yml" <<'PYEOF'
import sys
path = sys.argv[1]
s = open(path).read()
s = s.replace('env:\n  CARGO_INCREMENTAL: "0"\n'
              '  CARGO_TERM_COLOR: always\n',
              'env: { NOTES: "a #", BASH_ENV: /tmp/evil.sh }\n', 1)
open(path, "w").write(s)
PYEOF
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$CFIX"
expect_status "quoted hash hides workflow env hook" 1
cp "$ROOT/.github/workflows/ci.yml" "$CFIX/.github/workflows/"
# A doc honesty marker inside a fenced block is example
# text, not a claim; a <!-- inside a fence opens nothing.
sed -i 's/unmeasured/measured/g' "$CFIX/docs/release-perf-gate.md"
printf '\n```\nunmeasured\n```\n' >> "$CFIX/docs/release-perf-gate.md"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$CFIX"
expect_status "fenced-only honesty marker caught" 1
cp "$ROOT/docs/release-perf-gate.md" "$CFIX/docs/"
printf '\n```\n<!--\n```\n' >> "$CFIX/docs/release-perf-gate.md"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$CFIX"
expect_status "fenced comment opener beside real markers" 0
cp "$ROOT/docs/release-perf-gate.md" "$CFIX/docs/"
run bash "$ROOT/scripts/release/check-perf-coverage.sh" "$CFIX"
expect_status "perf coverage fixture restored after quoted round" 0

echo "== q55 silent-pass gates =="
# Space/dot/apostrophe thousands groupings read as their
# first group (or no summary at all), so a thousand warnings
# passed a ceiling of 1.
for summary in 'warnings: 1 000' 'warnings: 1.000' \
               "warnings: 1'000" '1 000 warnings' \
               '1.000 warnings' "1'000 warnings" \
               'warnings: 1 000 000' 'errors: 1 000' \
               'warning count: 1 000'; do
  printf 'check ok\n%s\n' "$summary" > "$TMP/q55-exact.log"
  run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q55-exact.log"
  expect_status "exact grouped summary '$summary' counted" 1
done
# Strict 3-digit groups only: a stray digit or a decimal
# fraction is not a grouping.
for summary in 'warnings: 1' 'warnings: 1 5' 'warnings: 1.5'; do
  printf 'check ok\n%s\n' "$summary" > "$TMP/q55-exact.log"
  run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/q55-exact.log"
  expect_status "exact ungrouped summary '$summary' passes" 0
done
# bKGD samples past the bit-depth range, zero pHYs density,
# malformed pCAL calibration and keyword-rule name fields
# compared as clean rendering metadata in identical copies.
cat > "$TMP/q55_png.py" <<'PYEOF55'
import struct, sys, zlib
root = sys.argv[1]
def chunk(t, payload):
    return (struct.pack(">I", len(payload)) + t + payload
            + struct.pack(">I", zlib.crc32(t + payload) & 0xFFFFFFFF))
def png(extra=b"", color=2):
    ihdr = struct.pack(">IIBBBBB", 1, 1, 8, color, 0, 0, 0)
    raw = b"\x00\x80" if color == 0 else b"\x00\x80\x80\x80"
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + extra
            + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))
prof = bytearray(152)
prof[:4] = struct.pack(">I", 152)
prof[8:12] = b"\x02\x10\x00\x00"
prof[12:16] = b"mntr"
prof[16:20] = b"RGB "
prof[20:24] = b"XYZ "
prof[24:36] = struct.pack(">6H", 2026, 1, 1, 0, 0, 0)
prof[36:40] = b"acsp"
prof[68:80] = struct.pack(">III", 0xF6D6, 0x10000, 0xD32D)
prof[128:132] = struct.pack(">I", 1)
prof[132:144] = b"desc" + struct.pack(">II", 144, 8)
prof[144:152] = b"desc\x00\x00\x00\x00"
cases = {
    "bkgd-range": png(chunk(b"bKGD", struct.pack(">HHH", 999, 0, 0))),
    "bkgd-gray-range": png(
        chunk(b"bKGD", struct.pack(">H", 0xFFFF)), color=0),
    "phys-zero": png(chunk(b"pHYs", struct.pack(">IIB", 0, 2835, 1))),
    "pcal-params": png(chunk(
        b"pCAL", b"cal\x00" + struct.pack(">iiBB", 0, 255, 0, 2)
        + b"K\x00not-a-float\x001")),
    "pcal-x0x1": png(chunk(
        b"pCAL", b"cal\x00" + struct.pack(">iiBB", 5, 5, 0, 2)
        + b"K\x000\x001")),
    "pcal-nparams": png(chunk(
        b"pCAL", b"cal\x00" + struct.pack(">iiBB", 0, 255, 0, 3)
        + b"K\x000\x001\x002")),
    "iccp-name": png(chunk(
        b"iCCP", b"na  me\x00\x00" + zlib.compress(bytes(prof)))),
    "splt-name": png(chunk(
        b"sPLT", b"na  me\x00\x08\x01\x02\x03\x04\x00\x05")),
    "bkgd-valid": png(chunk(b"bKGD", struct.pack(">HHH", 255, 0, 128))),
    "pcal-valid": png(chunk(
        b"pCAL", b"cal\x00" + struct.pack(">iiBB", 0, 255, 0, 2)
        + b"K\x000\x001.5")),
}
for name, data in cases.items():
    open(root + "/q55-" + name + "-a.png", "wb").write(data)
    open(root + "/q55-" + name + "-b.png", "wb").write(data)
PYEOF55
run python3 "$TMP/q55_png.py" "$TMP"
expect_status "q55 png fixtures written" 0
for name in bkgd-range bkgd-gray-range phys-zero pcal-params \
            pcal-x0x1 pcal-nparams iccp-name splt-name; do
  run python3 "$ROOT/scripts/parity/compare.py" pair \
    "$TMP/q55-$name-a.png" "$TMP/q55-$name-b.png"
  expect_status "parity malformed $name rejected" 2
done
for name in bkgd-valid pcal-valid; do
  run python3 "$ROOT/scripts/parity/compare.py" pair \
    "$TMP/q55-$name-a.png" "$TMP/q55-$name-b.png"
  expect_status "parity valid $name passes" 0
done

echo "== q56 silent-pass gates =="
# A face with right name/weight and matching checksums but
# one empty glyph, a cmap mapping nothing, zeroed metrics or
# tables disagreeing on the glyph count verified/bundled as
# the shipped Geist while DirectWrite fell back for all text.
# Mutations below repair every checksum, so only the
# renderability gate can refuse them.
mkdir -p "$TMP/q56-bundle"
make_file "$TMP/q56-bundle/host.exe" 1100000 MZ
make_file "$TMP/q56-bundle/app.plan" 200000
make_file "$TMP/q56-bundle/koko_logic.dll" 200000 MZ
make_win_fonts "$TMP/q56-bundle"
run python3 "$ROOT/scripts/bundle-windows-exe.py" \
  "$TMP/q56-bundle/host.exe" "$TMP/q56-bundle/app.plan" \
  "$TMP/q56-bundle/koko_logic.dll" "$TMP/q56-bundle/fonts" \
  "$TMP/q56-bundle/koko.exe"
expect_status "bundle renderable fixture faces passes" 0
cat > "$TMP/q56_mutate_font.py" <<'PYEOF56'
import struct, sys
src, dst, mutation = sys.argv[1], sys.argv[2], sys.argv[3]
data = bytearray(open(src, "rb").read())
num = struct.unpack_from(">H", data, 4)[0]
tables = {}
for i in range(num):
    tag, _sum, off, length = struct.unpack_from(
        ">4sIII", data, 12 + 16 * i)
    tables[tag] = (12 + 16 * i, off, length)
def checksum(raw):
    raw += b"\0" * ((-len(raw)) % 4)
    return sum(struct.unpack(">%dI" % (len(raw) // 4), raw)) \
        & 0xFFFFFFFF
def poke(tag, at, fmt, *values):
    struct.pack_into(fmt, data, tables[tag][1] + at, *values)
if mutation == "cmap-nomap":
    poke(b"cmap", 26, ">H", 0x20)   # endCode[0] = startCode[0]
    poke(b"cmap", 36, ">h", -32)    # ... mapping to glyph 0
elif mutation == "cmap-past-glyphs":
    poke(b"cmap", 36, ">h", 1000)
elif mutation == "glyphs-one":
    poke(b"maxp", 4, ">H", 1)
elif mutation == "loca-empty":
    # Every glyph past .notdef empty (zeroing one loca entry
    # only hands the outline to the next glyph).
    poke(b"loca", 4, ">96H", *([0] * 96))
elif mutation == "hhea-flat":
    poke(b"hhea", 4, ">h", -200)    # ascender == descender
elif mutation == "os2-version":
    poke(b"OS/2", 0, ">H", 0)       # v0 header, v4 length
elif mutation == "bold-bits-off":
    poke(b"OS/2", 62, ">H", 0xC0)   # regular bits, Bold name
    poke(b"head", 44, ">H", 0)
elif mutation == "post-count":
    poke(b"post", 0, ">I", 0x00020000)
elif mutation == "head-upem":
    poke(b"head", 18, ">H", 0)
elif mutation == "name-outside":
    poke(b"name", 14, ">H", 60000)  # PS string length
elif mutation == "overlap":
    name_rec, name_off, _ = tables[b"name"]
    post_rec, _off, _len = tables[b"post"]
    struct.pack_into(">I", data, post_rec + 8, name_off)
    struct.pack_into(">I", data, post_rec + 4,
                     struct.unpack_from(">I", data,
                                        name_rec + 4)[0])
elif mutation == "search-fields":
    struct.pack_into(">H", data, 6, 16)
else:
    raise SystemExit("unknown mutation " + mutation)
# Repair table checksums, then the whole-font adjustment.
for tag, (rec, off, length) in tables.items():
    raw = bytes(data[off:off + length])
    if tag == b"head":
        raw = raw[:8] + b"\0\0\0\0" + raw[12:]
    struct.pack_into(">I", data, rec + 4, checksum(raw))
head_off = tables[b"head"][1]
struct.pack_into(">I", data, head_off + 8, 0)
struct.pack_into(
    ">I", data, head_off + 8,
    (0xB1B0AFBA - checksum(bytes(data))) & 0xFFFFFFFF)
open(dst, "wb").write(bytes(data))
PYEOF56
for mutation in cmap-nomap cmap-past-glyphs glyphs-one \
                loca-empty hhea-flat os2-version \
                bold-bits-off post-count head-upem \
                name-outside overlap search-fields; do
  rm -rf "$TMP/q56-fonts"
  cp -R "$TMP/q56-bundle/fonts" "$TMP/q56-fonts"
  run python3 "$TMP/q56_mutate_font.py" \
    "$TMP/q56-bundle/fonts/Geist-Bold.ttf" \
    "$TMP/q56-fonts/Geist-Bold.ttf" "$mutation"
  expect_status "q56 font mutation $mutation written" 0
  run python3 "$ROOT/scripts/bundle-windows-exe.py" \
    "$TMP/q56-bundle/host.exe" "$TMP/q56-bundle/app.plan" \
    "$TMP/q56-bundle/koko_logic.dll" "$TMP/q56-fonts" \
    "$TMP/q56-bundle/koko.exe"
  expect_status "bundle unrenderable face $mutation rejected" 2
done
# Colour metadata values, not just lengths: reserved cICP
# code points, two colour descriptions in one file, sRGB
# beside non-sRGB gAMA/cHRM, impossible mDCv/cLLi volumes
# and eXIf entries pointing nowhere compared as clean
# rendering metadata in identical copies.
cat > "$TMP/q56_png.py" <<'PYEOF56'
import struct, sys, zlib
root = sys.argv[1]
def chunk(t, payload):
    return (struct.pack(">I", len(payload)) + t + payload
            + struct.pack(">I", zlib.crc32(t + payload) & 0xFFFFFFFF))
def png(extra=b""):
    ihdr = struct.pack(">IIBBBBB", 1, 1, 8, 2, 0, 0, 0)
    raw = b"\x00\x80\x80\x80"
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + extra
            + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))
prof = bytearray(152)
prof[:4] = struct.pack(">I", 152)
prof[8:12] = b"\x02\x10\x00\x00"
prof[12:16] = b"mntr"
prof[16:20] = b"RGB "
prof[20:24] = b"XYZ "
prof[24:36] = struct.pack(">6H", 2026, 1, 1, 0, 0, 0)
prof[36:40] = b"acsp"
prof[68:80] = struct.pack(">III", 0xF6D6, 0x10000, 0xD32D)
prof[128:132] = struct.pack(">I", 1)
prof[132:144] = b"desc" + struct.pack(">II", 144, 8)
prof[144:152] = b"desc\x00\x00\x00\x00"
iccp = chunk(b"iCCP", b"name\x00\x00" + zlib.compress(bytes(prof)))
srgb = chunk(b"sRGB", b"\x00")
cicp = chunk(b"cICP", bytes([9, 13, 0, 1]))
srgb_chrm = struct.pack(">8I", 31270, 32900, 64000, 33000,
                        30000, 60000, 15000, 6000)
def exif(entries, next_ifd=0):
    body = b"MM\x00*\x00\x00\x00\x08" + struct.pack(
        ">H", len(entries))
    for tag, typ, count, value in entries:
        body += struct.pack(">HHI", tag, typ, count) + value
    return chunk(b"eXIf", body + struct.pack(">I", next_ifd))
cases = {
    "cicp-primaries": png(chunk(b"cICP", bytes([255, 13, 0, 1]))),
    "cicp-transfer": png(chunk(b"cICP", bytes([9, 255, 0, 1]))),
    "cicp-reserved": png(chunk(b"cICP", bytes([3, 3, 0, 0]))),
    "cicp-iccp": png(cicp + iccp),
    "cicp-srgb": png(cicp + srgb),
    "cicp-gamma": png(cicp + chunk(
        b"gAMA", struct.pack(">I", 45455))),
    "iccp-srgb": png(srgb + iccp),
    "srgb-gamma": png(chunk(
        b"gAMA", struct.pack(">I", 100000)) + srgb),
    "srgb-chrm": png(chunk(b"cHRM", struct.pack(
        ">8I", *([10000] * 8))) + srgb),
    "mdcv-zero": png(chunk(b"mDCv", bytes(24))),
    "mdcv-coord": png(chunk(b"mDCv", struct.pack(
        ">8HII", 40000, 20000, 15000, 30000, 7500, 3000,
        15635, 16450, 10000000, 500))),
    "mdcv-lum": png(chunk(b"mDCv", struct.pack(
        ">8HII", 34000, 16000, 13250, 34500, 7500, 3000,
        15635, 16450, 500, 10000000))),
    "clli-fall": png(chunk(b"cLLi", struct.pack(">II", 100, 200))),
    "exif-entry": png(exif([(0x0112, 99, 1, b"\x00\x01\x00\x00")])),
    "exif-value-out": png(exif(
        [(0x010F, 2, 100, struct.pack(">I", 500))])),
    "exif-orientation": png(exif(
        [(0x0112, 3, 1, b"\x00\x09\x00\x00")])),
    "exif-unsorted": png(exif([
        (0x0112, 3, 1, b"\x00\x01\x00\x00"),
        (0x010F, 2, 2, b"ab\x00\x00")])),
    "exif-next": png(exif([], next_ifd=500)),
    "exif-subifd": png(exif(
        [(0x8769, 4, 1, struct.pack(">I", 500))])),
    "cicp-valid": png(cicp),
    "srgb-gamma-valid": png(chunk(
        b"gAMA", struct.pack(">I", 45455)) + srgb),
    "srgb-chrm-valid": png(chunk(b"cHRM", srgb_chrm) + srgb),
    "mdcv-valid": png(chunk(b"mDCv", struct.pack(
        ">8HII", 34000, 16000, 13250, 34500, 7500, 3000,
        15635, 16450, 10000000, 500))),
    "clli-valid": png(chunk(
        b"cLLi", struct.pack(">II", 1000, 400))),
    "exif-valid": png(exif(
        [(0x0112, 3, 1, b"\x00\x01\x00\x00")])),
}
for name, data in cases.items():
    open(root + "/q56-" + name + "-a.png", "wb").write(data)
    open(root + "/q56-" + name + "-b.png", "wb").write(data)
PYEOF56
run python3 "$TMP/q56_png.py" "$TMP"
expect_status "q56 png fixtures written" 0
for name in cicp-primaries cicp-transfer cicp-reserved \
            cicp-iccp cicp-srgb cicp-gamma iccp-srgb \
            srgb-gamma srgb-chrm mdcv-zero mdcv-coord \
            mdcv-lum clli-fall exif-entry exif-value-out \
            exif-orientation exif-unsorted exif-next \
            exif-subifd; do
  run python3 "$ROOT/scripts/parity/compare.py" pair \
    "$TMP/q56-$name-a.png" "$TMP/q56-$name-b.png"
  expect_status "parity malformed $name rejected" 2
done
for name in cicp-valid srgb-gamma-valid srgb-chrm-valid \
            mdcv-valid clli-valid exif-valid; do
  run python3 "$ROOT/scripts/parity/compare.py" pair \
    "$TMP/q56-$name-a.png" "$TMP/q56-$name-b.png"
  expect_status "parity valid $name passes" 0
done

echo "== q57 silent-pass gates =="
# Outline header is not an outline: a cmap mapping only to
# empty glyphs (the outlined glyph unmapped), a glyph whose
# flags/coordinates run past its loca span or whose bbox
# lies about its points, a composite naming itself / a
# glyph past the count / only empty components, and a
# format-4 cmap with drifted search fields, a nonzero
# reserved pad, or overlapping segments all bundled as the
# shipped Geist while DirectWrite rendered nothing for the
# mapped text. Mutations repair every checksum, so only
# the outline/cmap gate can refuse them.
cat > "$TMP/q57_mutate_font.py" <<'PYEOF57'
import struct, sys
src, dst, mutation = sys.argv[1], sys.argv[2], sys.argv[3]
data = bytearray(open(src, "rb").read())
num = struct.unpack_from(">H", data, 4)[0]
tables = {}
for i in range(num):
    tag, _sum, off, length = struct.unpack_from(
        ">4sIII", data, 12 + 16 * i)
    tables[tag] = (12 + 16 * i, off, length)
def checksum(raw):
    raw += b"\0" * ((-len(raw)) % 4)
    return sum(struct.unpack(">%dI" % (len(raw) // 4), raw)) \
        & 0xFFFFFFFF
def poke(tag, at, fmt, *values):
    struct.pack_into(fmt, data, tables[tag][1] + at, *values)
if mutation == "mapped-empty":
    poke(b"cmap", 26, ">H", 0x21)   # codes 0x20..0x21 only
    poke(b"cmap", 36, ">h", -30)    # ... to empty glyphs 2..3
elif mutation == "glyph-truncated":
    poke(b"loca", 4, ">H", 6)       # glyph 1 span: 12 bytes
elif mutation == "glyph-coords-truncated":
    poke(b"loca", 4, ">H", 10)      # span ends inside coords
elif mutation == "glyph-bbox-lie":
    poke(b"glyf", 6, ">h", 400)     # points reach x=500
elif mutation == "composite-self":
    poke(b"glyf", 0, ">h", -1)
    poke(b"glyf", 10, ">HH", 0, 1)  # component is itself
elif mutation == "composite-past":
    poke(b"glyf", 0, ">h", -1)
    poke(b"glyf", 10, ">HH", 0, 500)
elif mutation == "composite-empty":
    poke(b"glyf", 0, ">h", -1)
    poke(b"glyf", 10, ">HH", 0, 2)  # only an empty component
elif mutation == "cmap-search":
    poke(b"cmap", 20, ">H", 2)      # searchRange drift
elif mutation == "cmap-pad":
    poke(b"cmap", 30, ">H", 1)      # reservedPad nonzero
elif mutation == "cmap-overlap":
    poke(b"cmap", 34, ">H", 0x7F)   # segment 2 starts inside 1
else:
    raise SystemExit("unknown mutation " + mutation)
for tag, (rec, off, length) in tables.items():
    raw = bytes(data[off:off + length])
    if tag == b"head":
        raw = raw[:8] + b"\0\0\0\0" + raw[12:]
    struct.pack_into(">I", data, rec + 4, checksum(raw))
head_off = tables[b"head"][1]
struct.pack_into(">I", data, head_off + 8, 0)
struct.pack_into(
    ">I", data, head_off + 8,
    (0xB1B0AFBA - checksum(bytes(data))) & 0xFFFFFFFF)
open(dst, "wb").write(bytes(data))
PYEOF57
for mutation in mapped-empty glyph-truncated \
                glyph-coords-truncated glyph-bbox-lie \
                composite-self composite-past composite-empty \
                cmap-search cmap-pad cmap-overlap; do
  rm -rf "$TMP/q57-fonts"
  cp -R "$TMP/q56-bundle/fonts" "$TMP/q57-fonts"
  run python3 "$TMP/q57_mutate_font.py" \
    "$TMP/q56-bundle/fonts/Geist-Bold.ttf" \
    "$TMP/q57-fonts/Geist-Bold.ttf" "$mutation"
  expect_status "q57 font mutation $mutation written" 0
  run python3 "$ROOT/scripts/bundle-windows-exe.py" \
    "$TMP/q56-bundle/host.exe" "$TMP/q56-bundle/app.plan" \
    "$TMP/q56-bundle/koko_logic.dll" "$TMP/q57-fonts" \
    "$TMP/q56-bundle/koko.exe"
  expect_status "bundle outline-less face $mutation rejected" 2
done
# The real shipped faces pass the stricter outline gate.
run python3 "$ROOT/scripts/bundle-windows-exe.py" \
  "$TMP/q56-bundle/host.exe" "$TMP/q56-bundle/app.plan" \
  "$TMP/q56-bundle/koko_logic.dll" \
  "$ROOT/apps/koko/assets/fonts" "$TMP/q56-bundle/koko.exe"
expect_status "bundle real Geist faces passes" 0
# Sub-IFD entries were never walked, an eXIf value could
# point into the TIFF header, an iCCP of size+acsp over
# zeros counted as a colour profile, cHRM pairs could sum
# past 1, and sPLT frequencies could ascend -- all clean
# rendering metadata in identical copies.
cat > "$TMP/q57_png.py" <<'PYEOF57'
import struct, sys, zlib
root = sys.argv[1]
def chunk(t, payload):
    return (struct.pack(">I", len(payload)) + t + payload
            + struct.pack(">I", zlib.crc32(t + payload) & 0xFFFFFFFF))
def png(extra=b""):
    ihdr = struct.pack(">IIBBBBB", 1, 1, 8, 2, 0, 0, 0)
    raw = b"\x00\x80\x80\x80"
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + extra
            + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))
def profile(mutate=None):
    prof = bytearray(152)
    prof[:4] = struct.pack(">I", 152)
    prof[8:12] = b"\x02\x10\x00\x00"
    prof[12:16] = b"mntr"
    prof[16:20] = b"RGB "
    prof[20:24] = b"XYZ "
    prof[24:36] = struct.pack(">6H", 2026, 1, 1, 0, 0, 0)
    prof[36:40] = b"acsp"
    prof[68:80] = struct.pack(">III", 0xF6D6, 0x10000, 0xD32D)
    prof[128:132] = struct.pack(">I", 1)
    prof[132:144] = b"desc" + struct.pack(">II", 144, 8)
    prof[144:152] = b"desc\x00\x00\x00\x00"
    if mutate:
        mutate(prof)
    return chunk(b"iCCP", b"name\x00\x00"
                 + zlib.compress(bytes(prof)))
def exif(entries, extra=b""):
    body = b"MM\x00*\x00\x00\x00\x08" + struct.pack(
        ">H", len(entries))
    for tag, typ, count, value in entries:
        body += struct.pack(">HHI", tag, typ, count) + value
    return chunk(b"eXIf", body + struct.pack(">I", 0) + extra)
def ifd(entries):
    body = struct.pack(">H", len(entries))
    for tag, typ, count, value in entries:
        body += struct.pack(">HHI", tag, typ, count) + value
    return body + struct.pack(">I", 0)
# Sub-IFD sits right after the one-entry parent IFD:
# 8 header + 2 + 12 + 4 = offset 26.
sub_at = struct.pack(">I", 26)
cases = {
    "exif-subifd-entry": png(exif(
        [(0x8769, 4, 1, sub_at)],
        ifd([(0x9000, 99, 1, b"\x00\x01\x00\x00")]))),
    "exif-subifd-value-out": png(exif(
        [(0x8769, 4, 1, sub_at)],
        ifd([(0x9000, 2, 100, struct.pack(">I", 500))]))),
    "exif-subifd-cycle": png(exif(
        [(0x8769, 4, 1, struct.pack(">I", 8))])),
    "exif-value-header": png(exif(
        [(0x010F, 2, 100, struct.pack(">I", 0))], bytes(100))),
    "iccp-zero": png(chunk(
        b"iCCP", b"name\x00\x00" + zlib.compress(
            struct.pack(">I", 128) + bytes(32) + b"acsp"
            + bytes(88)))),
    "iccp-version": png(profile(
        lambda p: p.__setitem__(slice(8, 12), b"\x09\x99\x00\x00"))),
    "iccp-class": png(profile(
        lambda p: p.__setitem__(slice(12, 16), b"zzzz"))),
    "iccp-date": png(profile(
        lambda p: p.__setitem__(
            slice(24, 36),
            struct.pack(">6H", 2026, 2, 31, 0, 0, 0)))),
    "iccp-intent": png(profile(
        lambda p: p.__setitem__(
            slice(64, 68), struct.pack(">I", 9)))),
    "iccp-illuminant": png(profile(
        lambda p: p.__setitem__(slice(68, 80), bytes(12)))),
    "iccp-reserved": png(profile(
        lambda p: p.__setitem__(100, 1))),
    "iccp-tag-out": png(profile(
        lambda p: p.__setitem__(
            slice(136, 140), struct.pack(">I", 500)))),
    "iccp-no-tags": png(profile(
        lambda p: p.__setitem__(
            slice(128, 132), struct.pack(">I", 0)))),
    "chrm-pair": png(chunk(b"cHRM", struct.pack(
        ">8I", 60000, 60000, 64000, 33000, 30000, 60000,
        15000, 6000))),
    "splt-freq": png(chunk(
        b"sPLT", b"pal\x00\x08"
        b"\x01\x02\x03\x04\x00\x01"
        b"\x05\x06\x07\x08\x00\x64")),
    "iccp-valid": png(profile()),
    "exif-subifd-valid": png(exif(
        [(0x8769, 4, 1, sub_at)],
        ifd([(0x9000, 7, 4, b"0230")]))),
    "splt-valid": png(chunk(
        b"sPLT", b"pal\x00\x08"
        b"\x01\x02\x03\x04\x00\x64"
        b"\x05\x06\x07\x08\x00\x01")),
}
for name, data in cases.items():
    open(root + "/q57-" + name + "-a.png", "wb").write(data)
    open(root + "/q57-" + name + "-b.png", "wb").write(data)
PYEOF57
run python3 "$TMP/q57_png.py" "$TMP"
expect_status "q57 png fixtures written" 0
for name in exif-subifd-entry exif-subifd-value-out \
            exif-subifd-cycle exif-value-header iccp-zero \
            iccp-version iccp-class iccp-date iccp-intent \
            iccp-illuminant iccp-reserved iccp-tag-out \
            iccp-no-tags chrm-pair splt-freq; do
  run python3 "$ROOT/scripts/parity/compare.py" pair \
    "$TMP/q57-$name-a.png" "$TMP/q57-$name-b.png"
  expect_status "parity malformed $name rejected" 2
done
for name in iccp-valid exif-subifd-valid splt-valid; do
  run python3 "$ROOT/scripts/parity/compare.py" pair \
    "$TMP/q57-$name-a.png" "$TMP/q57-$name-b.png"
  expect_status "parity valid $name passes" 0
done

echo "== q58 silent-pass gates =="
# An outline that encloses nothing still counted: a contour
# whose points all sit on one diagonal (bbox spanning full
# width and height), every contour degenerate (a collinear
# contour plus a single-point one; the single point beside a
# real contour is legitimate and stays a valid control), a
# composite scaled by zero / by a singular matrix / with
# several scale spellings at once, nonzero bytes past the
# last coordinate or component, and an hmtx bearing that
# disagrees with the glyph xMin all bundled as the shipped
# Geist. Mutations repair every checksum, so only the
# outline gate can refuse them; zero padding and a unit
# scale stay valid controls.
cat > "$TMP/q58_mutate_font.py" <<'PYEOF58'
import struct, sys
src, dst, mutation = sys.argv[1], sys.argv[2], sys.argv[3]
data = bytearray(open(src, "rb").read())
num = struct.unpack_from(">H", data, 4)[0]
tables = {}
for i in range(num):
    tag, _sum, off, length = struct.unpack_from(
        ">4sIII", data, 12 + 16 * i)
    tables[tag] = (12 + 16 * i, off, length)
def checksum(raw):
    raw += b"\0" * ((-len(raw)) % 4)
    return sum(struct.unpack(">%dI" % (len(raw) // 4), raw)) \
        & 0xFFFFFFFF
def poke(tag, at, fmt, *values):
    struct.pack_into(fmt, data, tables[tag][1] + at, *values)
def loca_from(index, value):
    count = 98 - index
    poke(b"loca", 2 * index, ">%dH" % count, *([value] * count))
def composite(flags, tail, span):
    # Glyph 2 becomes a copy of the outlined glyph 1, and
    # glyph 1 a composite naming it, so only the component
    # transform / trailing bytes can refuse the face.
    glyf_off = tables[b"glyf"][1]
    outlined = bytes(data[glyf_off:glyf_off + 34])
    data[glyf_off + span:glyf_off + span + 34] = outlined
    poke(b"loca", 6, ">H", (span + 34) // 2)
    loca_from(4, (span + 34) // 2)
    glyph = struct.pack(">hhhhh", -1, 0, 0, 500, 700) \
        + struct.pack(">HHhh", flags, 2, 0, 0) + tail
    data[glyf_off:glyf_off + len(glyph)] = glyph
    poke(b"loca", 4, ">H", span // 2)
    # The composite's own maxima, so only the transform /
    # trailing bytes can refuse it.
    poke(b"maxp", 10, ">HH", 4, 1)
    poke(b"maxp", 28, ">HH", 1, 1)
if mutation == "collinear":
    poke(b"glyf", 18, ">hhhh", 0, 250, 250, -500)
    poke(b"glyf", 26, ">hhhh", 0, 350, 350, -700)
elif mutation == "contour-small":
    glyph = struct.pack(">hhhhh", 2, 0, 0, 500, 700) \
        + struct.pack(">HHH", 2, 3, 0) + bytes([1, 1, 1, 1]) \
        + struct.pack(">hhhh", 0, 250, 250, 0) \
        + struct.pack(">hhhh", 0, 350, 350, 0)
    glyf_off = tables[b"glyf"][1]
    data[glyf_off:glyf_off + len(glyph)] = glyph
    loca_from(2, 18)
    poke(b"maxp", 8, ">H", 2)
elif mutation == "contour-aux":
    glyph = struct.pack(">hhhhh", 2, 0, 0, 500, 700) \
        + struct.pack(">HHH", 2, 3, 0) + bytes([1, 1, 1, 1]) \
        + struct.pack(">hhhh", 0, 500, 0, -500) \
        + struct.pack(">hhhh", 0, 0, 700, 0)
    glyf_off = tables[b"glyf"][1]
    data[glyf_off:glyf_off + len(glyph)] = glyph
    loca_from(2, 18)
    poke(b"maxp", 8, ">H", 2)
elif mutation == "trailing-nonzero":
    poke(b"glyf", 34, ">B", 0xFF)
    loca_from(2, 18)
elif mutation == "trailing-pad":
    loca_from(2, 18)
elif mutation == "composite-scale-zero":
    composite(0x000B, struct.pack(">h", 0), 20)
elif mutation == "composite-scale-valid":
    composite(0x000B, struct.pack(">h", 0x4000), 20)
elif mutation == "composite-scale-multi":
    composite(0x004B, struct.pack(">hhh", 0x4000, 0x4000, 0x4000), 24)
elif mutation == "composite-matrix-singular":
    composite(0x0083, struct.pack(">hhhh", 0x4000, 0, 0, 0), 26)
elif mutation == "composite-trailing":
    composite(0x0003, b"\xff", 34)
elif mutation == "hmtx-lsb":
    poke(b"hmtx", 6, ">h", 500)   # glyph 1 bearing, xMin is 0
else:
    raise SystemExit("unknown mutation " + mutation)
for tag, (rec, off, length) in tables.items():
    raw = bytes(data[off:off + length])
    if tag == b"head":
        raw = raw[:8] + b"\0\0\0\0" + raw[12:]
    struct.pack_into(">I", data, rec + 4, checksum(raw))
head_off = tables[b"head"][1]
struct.pack_into(">I", data, head_off + 8, 0)
struct.pack_into(
    ">I", data, head_off + 8,
    (0xB1B0AFBA - checksum(bytes(data))) & 0xFFFFFFFF)
open(dst, "wb").write(bytes(data))
PYEOF58
for mutation in collinear contour-small trailing-nonzero \
                composite-scale-zero composite-scale-multi \
                composite-matrix-singular composite-trailing \
                hmtx-lsb; do
  rm -rf "$TMP/q58-fonts"
  cp -R "$TMP/q56-bundle/fonts" "$TMP/q58-fonts"
  run python3 "$TMP/q58_mutate_font.py" \
    "$TMP/q56-bundle/fonts/Geist-Bold.ttf" \
    "$TMP/q58-fonts/Geist-Bold.ttf" "$mutation"
  expect_status "q58 font mutation $mutation written" 0
  run python3 "$ROOT/scripts/bundle-windows-exe.py" \
    "$TMP/q56-bundle/host.exe" "$TMP/q56-bundle/app.plan" \
    "$TMP/q56-bundle/koko_logic.dll" "$TMP/q58-fonts" \
    "$TMP/q56-bundle/koko.exe"
  expect_status "bundle degenerate face $mutation rejected" 2
done
for mutation in trailing-pad composite-scale-valid \
                contour-aux; do
  rm -rf "$TMP/q58-fonts"
  cp -R "$TMP/q56-bundle/fonts" "$TMP/q58-fonts"
  run python3 "$TMP/q58_mutate_font.py" \
    "$TMP/q56-bundle/fonts/Geist-Bold.ttf" \
    "$TMP/q58-fonts/Geist-Bold.ttf" "$mutation"
  expect_status "q58 font mutation $mutation written" 0
  run python3 "$ROOT/scripts/bundle-windows-exe.py" \
    "$TMP/q56-bundle/host.exe" "$TMP/q56-bundle/app.plan" \
    "$TMP/q56-bundle/koko_logic.dll" "$TMP/q58-fonts" \
    "$TMP/q56-bundle/koko.exe"
  expect_status "bundle valid face $mutation passes" 0
done
# Colour description after a suggested PLTE (cICP/mDCv/cLLi
# were missing from the before-PLTE list), control bytes in
# text (directly, or hidden in a zTXt/iTXt stream), broken
# iTXt language tags, an eXIf value reading its own entry
# table, and nonzero iCCP tag reserved bytes compared as
# clean metadata in identical copies.
cat > "$TMP/q58_png.py" <<'PYEOF58'
import struct, sys, zlib
root = sys.argv[1]
def chunk(t, payload):
    return (struct.pack(">I", len(payload)) + t + payload
            + struct.pack(">I", zlib.crc32(t + payload) & 0xFFFFFFFF))
def png(extra=b""):
    ihdr = struct.pack(">IIBBBBB", 1, 1, 8, 2, 0, 0, 0)
    raw = b"\x00\x80\x80\x80"
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + extra
            + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))
prof = bytearray(152)
prof[:4] = struct.pack(">I", 152)
prof[8:12] = b"\x02\x10\x00\x00"
prof[12:16] = b"mntr"
prof[16:20] = b"RGB "
prof[20:24] = b"XYZ "
prof[24:36] = struct.pack(">6H", 2026, 1, 1, 0, 0, 0)
prof[36:40] = b"acsp"
prof[68:80] = struct.pack(">III", 0xF6D6, 0x10000, 0xD32D)
prof[128:132] = struct.pack(">I", 1)
prof[132:144] = b"desc" + struct.pack(">II", 144, 8)
prof[144:152] = b"desc\x00\x00\x00\x01"
plte = chunk(b"PLTE", b"\x00\x00\x00")
cicp = chunk(b"cICP", bytes([9, 13, 0, 1]))
mdcv = chunk(b"mDCv", struct.pack(
    ">8HII", 34000, 16000, 13250, 34500, 7500, 3000,
    15635, 16450, 10000000, 500))
clli = chunk(b"cLLi", struct.pack(">II", 1000, 400))
exif_body = b"MM\x00*\x00\x00\x00\x08" + struct.pack(">H", 1) \
    + struct.pack(">HHI", 0x010F, 2, 100) \
    + struct.pack(">I", 8) + struct.pack(">I", 0)
exif_body += bytes(128 - len(exif_body))
def itxt(lang, text):
    return chunk(b"iTXt", b"Software\x00\x00\x00" + lang
                 + b"\x00\x00" + text)
cases = {
    "cicp-after-plte": png(plte + cicp),
    "mdcv-after-plte": png(plte + mdcv),
    "clli-after-plte": png(plte + clli),
    "text-control": png(chunk(b"tEXt", b"Software\x00bad\x01text")),
    "text-del": png(chunk(b"tEXt", b"Software\x00bad\x7ftext")),
    "ztxt-nul": png(chunk(
        b"zTXt", b"Software\x00\x00"
        + zlib.compress(b"bad\x00text"))),
    "itxt-nul": png(itxt(b"en", b"bad\x00text")),
    "itxt-lang-leading": png(itxt(b"-en", b"text")),
    "itxt-lang-trailing": png(itxt(b"en-", b"text")),
    "itxt-lang-double": png(itxt(b"en--419", b"text")),
    "exif-value-ifd": png(chunk(b"eXIf", exif_body)),
    "iccp-tag-reserved": png(chunk(
        b"iCCP", b"name\x00\x00" + zlib.compress(bytes(prof)))),
    "cicp-before-plte": png(cicp + plte),
    "mdcv-before-plte": png(mdcv + plte),
    "clli-before-plte": png(clli + plte),
    "text-valid": png(chunk(
        b"tEXt", b"Software\x00line one\nline two")),
    "ztxt-valid": png(chunk(
        b"zTXt", b"Software\x00\x00"
        + zlib.compress(b"plain text"))),
    "itxt-valid": png(itxt(b"es-419", "texto".encode())),
}
for name, data in cases.items():
    open(root + "/q58-" + name + "-a.png", "wb").write(data)
    open(root + "/q58-" + name + "-b.png", "wb").write(data)
PYEOF58
run python3 "$TMP/q58_png.py" "$TMP"
expect_status "q58 png fixtures written" 0
for name in cicp-after-plte mdcv-after-plte clli-after-plte \
            text-control text-del ztxt-nul itxt-nul \
            itxt-lang-leading itxt-lang-trailing \
            itxt-lang-double exif-value-ifd \
            iccp-tag-reserved; do
  run python3 "$ROOT/scripts/parity/compare.py" pair \
    "$TMP/q58-$name-a.png" "$TMP/q58-$name-b.png"
  expect_status "parity malformed $name rejected" 2
done
for name in cicp-before-plte mdcv-before-plte \
            clli-before-plte text-valid ztxt-valid \
            itxt-valid; do
  run python3 "$ROOT/scripts/parity/compare.py" pair \
    "$TMP/q58-$name-a.png" "$TMP/q58-$name-b.png"
  expect_status "parity valid $name passes" 0
done

echo "== q59 silent-pass gates =="
# Summary tables were never cross-checked against the
# outlines they summarise: a head bbox that is not the glyph
# union, hhea extrema that disagree with hmtx/glyph widths,
# maxp maxima below the points/contours/components/depth
# present, and a composite bbox that is not its transformed
# parts all bundled as the shipped Geist. Fixed-size tables
# could carry trailing bytes, name records could duplicate /
# unsort / hold control strings, post format-2 indices were
# never read, cmap records could duplicate and the formats
# the mapping walk skips (6/12/14) were only length-bounded,
# and OS/2 class/embedding/vendor fields were unchecked.
# Mutations rebuild the face with repaired checksums, so
# only the agreement gate can refuse them; sorted name
# records, format 6/12/14 maps, a referenced custom post
# name, a correct composite, and the real Geist faces stay
# valid controls.
cat > "$TMP/q59_mutate_font.py" <<'PYEOF59'
import struct, sys
src, dst, mutation = sys.argv[1], sys.argv[2], sys.argv[3]
data = open(src, "rb").read()
num = struct.unpack_from(">H", data, 4)[0]
order = []
tables = {}
for i in range(num):
    tag, _sum, off, length = struct.unpack_from(
        ">4sIII", data, 12 + 16 * i)
    order.append(tag)
    tables[tag] = bytearray(data[off:off + length])
def poke(tag, at, fmt, *values):
    struct.pack_into(fmt, tables[tag], at, *values)
def composite():
    glyf = tables[b"glyf"]
    outlined = bytes(glyf[:34])
    glyf[20:54] = outlined
    poke(b"loca", 6, ">H", 27)
    for i in range(4, 98):
        poke(b"loca", 2 * i, ">H", 27)
    glyph = struct.pack(">hhhhh", -1, 0, 0, 500, 700) \
        + struct.pack(">HHhh", 0x0003, 2, 0, 0)
    glyf[:len(glyph)] = glyph
    poke(b"loca", 4, ">H", 10)
    poke(b"maxp", 10, ">HH", 4, 1)
    poke(b"maxp", 28, ">HH", 1, 1)
def name_table(records):
    # records: (platform, encoding, lang, name_id, text)
    storage = 6 + 12 * len(records)
    out = struct.pack(">HHH", 0, len(records), storage)
    strings = b""
    for platform, encoding, lang, name_id, text in records:
        raw = text.encode("utf-16-be") if isinstance(text, str) \
            else text
        out += struct.pack(">HHHHHH", platform, encoding, lang,
                           name_id, len(raw), len(strings))
        strings += raw
    return bytearray(out + strings)
ps = "Geist-Bold"
if mutation == "head-bbox":
    poke(b"head", 40, ">h", 501)
elif mutation == "head-version":
    poke(b"head", 0, ">I", 0x00020000)
elif mutation == "head-hint":
    poke(b"head", 48, ">h", 3)
elif mutation == "head-long":
    tables[b"head"] += bytes(4)
elif mutation == "hhea-advmax":
    poke(b"hhea", 10, ">H", 601)
elif mutation == "hhea-minlsb":
    poke(b"hhea", 12, ">h", -1)
elif mutation == "hhea-minrsb":
    poke(b"hhea", 14, ">h", 99)
elif mutation == "hhea-xmaxext":
    poke(b"hhea", 16, ">h", 499)
elif mutation == "hhea-reserved":
    poke(b"hhea", 24, ">h", 1)
elif mutation == "hhea-caret":
    poke(b"hhea", 18, ">h", 0)
elif mutation == "hhea-long":
    tables[b"hhea"] += bytes(4)
elif mutation == "maxp-points":
    poke(b"maxp", 6, ">H", 3)
elif mutation == "maxp-contours":
    poke(b"maxp", 8, ">H", 0)
elif mutation == "maxp-zones":
    poke(b"maxp", 14, ">H", 3)
elif mutation == "maxp-long":
    tables[b"maxp"] += bytes(4)
elif mutation == "hmtx-long":
    tables[b"hmtx"] += bytes(2)
elif mutation == "os2-width":
    poke(b"OS/2", 6, ">H", 0)
elif mutation == "os2-fstype":
    poke(b"OS/2", 8, ">H", 0x0010)
elif mutation == "os2-fstype-multi":
    poke(b"OS/2", 8, ">H", 0x0006)
elif mutation == "os2-vend":
    tables[b"OS/2"][58] = 1
elif mutation == "os2-firstlast":
    poke(b"OS/2", 64, ">H", 200)
elif mutation == "os2-xheight":
    poke(b"OS/2", 86, ">h", 0)
elif mutation == "post-long":
    tables[b"post"] += bytes(4)
elif mutation in ("post-index", "post-unreferenced",
                  "post-duplicate-name", "post-valid"):
    post = bytearray(32)
    struct.pack_into(">I", post, 0, 0x00020000)
    indices = [0] * 97
    if mutation == "post-index":
        indices[0] = 999
        custom = b""
    elif mutation == "post-unreferenced":
        indices[0] = 258
        custom = b"\x01a\x01b"
    elif mutation == "post-duplicate-name":
        indices[0], indices[1] = 258, 259
        custom = b"\x01a\x01a"
    else:
        indices[0] = 258
        custom = b"\x01a"
    tables[b"post"] = post + struct.pack(">H", 97) \
        + struct.pack(">97H", *indices) + custom
elif mutation == "name-duplicate":
    tables[b"name"] = name_table(
        [(3, 1, 1033, 1, "Geist"), (3, 1, 1033, 1, "Geist"),
         (3, 1, 1033, 6, ps)])
elif mutation == "name-unsorted":
    tables[b"name"] = name_table(
        [(3, 1, 1033, 6, ps), (3, 1, 1033, 1, "Geist")])
elif mutation == "name-empty":
    tables[b"name"] = name_table([(3, 1, 1033, 6, b"")])
elif mutation == "name-control":
    tables[b"name"] = name_table([(3, 1, 1033, 6, "Geist\x01Bold")])
elif mutation == "name-encoding":
    # Encoding 7 is undefined for platform 3; 2 (ShiftJIS)
    # is defined and stays a valid control below.
    tables[b"name"] = name_table([(3, 7, 1033, 6, ps)])
elif mutation == "name-shiftjis":
    tables[b"name"] = name_table(
        [(3, 1, 1033, 6, ps), (3, 2, 1041, 1, b"Geist")])
elif mutation == "name-storage-gap":
    raw = name_table([(3, 1, 1033, 6, ps)])
    struct.pack_into(">H", raw, 4, 22)
    tables[b"name"] = raw[:18] + bytes(4) + raw[18:]
elif mutation == "name-sorted":
    tables[b"name"] = name_table(
        [(3, 1, 1033, 1, "Geist"), (3, 1, 1033, 6, ps)])
elif mutation in ("cmap-duplicate", "cmap-unsorted",
                  "cmap-suboff-header", "cmap-fmt4-trailing"):
    cmap = tables[b"cmap"]
    sub = bytes(cmap[12:])
    if mutation == "cmap-duplicate":
        tables[b"cmap"] = bytearray(
            struct.pack(">HH", 0, 2)
            + struct.pack(">HHI", 3, 1, 20)
            + struct.pack(">HHI", 3, 1, 20) + sub)
    elif mutation == "cmap-unsorted":
        tables[b"cmap"] = bytearray(
            struct.pack(">HH", 0, 2)
            + struct.pack(">HHI", 3, 1, 20)
            + struct.pack(">HHI", 0, 3, 20) + sub)
    elif mutation == "cmap-suboff-header":
        poke(b"cmap", 8, ">I", 8)
    else:
        poke(b"cmap", 14, ">H", len(sub) + 2)
        tables[b"cmap"] += bytes(2)
elif mutation in ("cmap-fmt6-lang", "cmap-fmt6-trailing",
                  "cmap-fmt6-valid"):
    glyphs = list(range(1, 97))
    lang = 1 if mutation == "cmap-fmt6-lang" else 0
    if mutation == "cmap-fmt6-trailing":
        glyphs.append(0)
    sub = struct.pack(">HHHHH", 6, 10 + 2 * len(glyphs), lang,
                      32, 96) + struct.pack(
                          ">%dH" % len(glyphs), *glyphs)
    tables[b"cmap"] = bytearray(
        struct.pack(">HH", 0, 1)
        + struct.pack(">HHI", 3, 1, 12) + sub)
elif mutation in ("cmap-fmt12-reserved", "cmap-fmt12-valid"):
    reserved = 1 if mutation == "cmap-fmt12-reserved" else 0
    sub = struct.pack(">HHIII", 12, reserved, 28, 0, 1) \
        + struct.pack(">III", 32, 127, 1)
    tables[b"cmap"] = bytearray(
        struct.pack(">HH", 0, 1)
        + struct.pack(">HHI", 3, 10, 12) + sub)
elif mutation in ("cmap-fmt14-selector", "cmap-fmt14-valid"):
    fmt4 = bytes(tables[b"cmap"][12:])
    selector = 0x123456 if mutation == "cmap-fmt14-selector" \
        else 0xFE0F
    # default UVS: one range U+0041 +0; non-default: U+0042->1
    uvs = struct.pack(">I", 1) + b"\x00\x00\x41\x00" \
        + struct.pack(">I", 1) + b"\x00\x00\x42" \
        + struct.pack(">H", 1)
    fmt14 = struct.pack(">HI", 14, 10 + 11 + len(uvs)) \
        + struct.pack(">I", 1) \
        + selector.to_bytes(3, "big") \
        + struct.pack(">II", 21, 29) + uvs
    tables[b"cmap"] = bytearray(
        struct.pack(">HH", 0, 2)
        + struct.pack(">HHI", 0, 5, 20 + len(fmt4))
        + struct.pack(">HHI", 3, 1, 20) + fmt4 + fmt14)
elif mutation == "composite-bbox":
    composite()
    poke(b"glyf", 6, ">h", 400)
elif mutation == "composite-maxp-points":
    composite()
    poke(b"maxp", 10, ">H", 3)
elif mutation == "composite-maxp-depth":
    composite()
    poke(b"maxp", 30, ">H", 0)
elif mutation == "composite-maxp-elems":
    composite()
    poke(b"maxp", 28, ">H", 0)
elif mutation == "composite-point-match":
    glyf = tables[b"glyf"]
    outlined = bytes(glyf[:34])
    glyf[24:58] = outlined
    poke(b"loca", 6, ">H", 29)
    for i in range(4, 98):
        poke(b"loca", 2 * i, ">H", 29)
    glyph = struct.pack(">hhhhh", -1, 0, 0, 500, 700) \
        + struct.pack(">HHhh", 0x0023, 2, 0, 0) \
        + struct.pack(">HHBB", 0x0000, 2, 99, 0)
    glyf[:len(glyph)] = glyph
    poke(b"loca", 4, ">H", 12)
    poke(b"maxp", 10, ">HH", 8, 2)
    poke(b"maxp", 28, ">HH", 2, 1)
elif mutation == "composite-valid":
    composite()
else:
    raise SystemExit("unknown mutation " + mutation)
def checksum(raw):
    raw += b"\0" * ((-len(raw)) % 4)
    return sum(struct.unpack(">%dI" % (len(raw) // 4), raw)) \
        & 0xFFFFFFFF
num = len(order)
dir_end = 12 + 16 * num
selector = num.bit_length() - 1
search = 16 * (1 << selector)
out = bytearray(struct.pack(
    ">IHHHH", 0x00010000, num, search, selector,
    16 * num - search))
offset = dir_end
records = []
for tag in order:
    raw = bytes(tables[tag])
    records.append((tag, offset, raw))
    offset += (len(raw) + 3) & ~3
for tag, off, raw in records:
    if tag == b"head":
        raw = raw[:8] + bytes(4) + raw[12:]
    out += struct.pack(">4sIII", tag, checksum(raw), off, len(raw))
for tag, off, raw in records:
    out += raw + b"\0" * ((-len(raw)) % 4)
head_off = next(off for tag, off, _ in records if tag == b"head")
struct.pack_into(">I", out, head_off + 8, 0)
struct.pack_into(
    ">I", out, head_off + 8,
    (0xB1B0AFBA - checksum(bytes(out))) & 0xFFFFFFFF)
open(dst, "wb").write(bytes(out))
PYEOF59
for mutation in head-bbox head-version head-hint head-long \
                hhea-advmax hhea-minlsb hhea-minrsb \
                hhea-xmaxext hhea-reserved hhea-caret \
                hhea-long maxp-points maxp-contours \
                maxp-zones maxp-long hmtx-long os2-width \
                os2-fstype os2-fstype-multi os2-vend \
                os2-firstlast os2-xheight post-long \
                post-index post-unreferenced \
                post-duplicate-name name-duplicate \
                name-unsorted name-empty name-control \
                name-encoding name-storage-gap \
                cmap-duplicate cmap-unsorted \
                cmap-suboff-header cmap-fmt4-trailing \
                cmap-fmt6-lang cmap-fmt6-trailing \
                cmap-fmt12-reserved cmap-fmt14-selector \
                composite-bbox composite-maxp-points \
                composite-maxp-depth composite-maxp-elems \
                composite-point-match; do
  rm -rf "$TMP/q59-fonts"
  cp -R "$TMP/q56-bundle/fonts" "$TMP/q59-fonts"
  run python3 "$TMP/q59_mutate_font.py" \
    "$TMP/q56-bundle/fonts/Geist-Bold.ttf" \
    "$TMP/q59-fonts/Geist-Bold.ttf" "$mutation"
  expect_status "q59 font mutation $mutation written" 0
  run python3 "$ROOT/scripts/bundle-windows-exe.py" \
    "$TMP/q56-bundle/host.exe" "$TMP/q56-bundle/app.plan" \
    "$TMP/q56-bundle/koko_logic.dll" "$TMP/q59-fonts" \
    "$TMP/q56-bundle/koko.exe"
  expect_status "bundle disagreeing face $mutation rejected" 2
done
for mutation in name-sorted name-shiftjis cmap-fmt6-valid \
                cmap-fmt12-valid \
                cmap-fmt14-valid post-valid composite-valid; do
  rm -rf "$TMP/q59-fonts"
  cp -R "$TMP/q56-bundle/fonts" "$TMP/q59-fonts"
  run python3 "$TMP/q59_mutate_font.py" \
    "$TMP/q56-bundle/fonts/Geist-Bold.ttf" \
    "$TMP/q59-fonts/Geist-Bold.ttf" "$mutation"
  expect_status "q59 font mutation $mutation written" 0
  run python3 "$ROOT/scripts/bundle-windows-exe.py" \
    "$TMP/q56-bundle/host.exe" "$TMP/q56-bundle/app.plan" \
    "$TMP/q56-bundle/koko_logic.dll" "$TMP/q59-fonts" \
    "$TMP/q56-bundle/koko.exe"
  expect_status "bundle valid face $mutation passes" 0
done
# The real shipped faces pass the agreement gate.
run python3 "$ROOT/scripts/bundle-windows-exe.py" \
  "$TMP/q56-bundle/host.exe" "$TMP/q56-bundle/app.plan" \
  "$TMP/q56-bundle/koko_logic.dll" \
  "$ROOT/apps/koko/assets/fonts" "$TMP/q56-bundle/koko.exe"
expect_status "bundle real Geist faces passes q59" 0
# An eXIf header pointing at no IFD, a rational with a zero
# denominator, an unterminated/control ASCII value, partially
# overlapping values, a sub-IFD with a next chain, an iCCP
# tag whose data type disagrees with its signature, nonzero
# profile padding/trailing bytes, a duplicate sPLT colour,
# and a reversed/control pCAL compared as clean metadata in
# identical copies.
cat > "$TMP/q59_png.py" <<'PYEOF59'
import struct, sys, zlib
root = sys.argv[1]
def chunk(t, payload):
    return (struct.pack(">I", len(payload)) + t + payload
            + struct.pack(">I", zlib.crc32(t + payload) & 0xFFFFFFFF))
def png(extra=b""):
    ihdr = struct.pack(">IIBBBBB", 1, 1, 8, 2, 0, 0, 0)
    raw = b"\x00\x80\x80\x80"
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + extra
            + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))
def exif(entries, extra=b"", first=8):
    body = b"MM\x00*" + struct.pack(">I", first) + struct.pack(
        ">H", len(entries))
    for tag, typ, count, value in entries:
        body += struct.pack(">HHI", tag, typ, count) + value
    return chunk(b"eXIf", body + struct.pack(">I", 0) + extra)
def ifd(entries, next_ifd=0):
    body = struct.pack(">H", len(entries))
    for tag, typ, count, value in entries:
        body += struct.pack(">HHI", tag, typ, count) + value
    return body + struct.pack(">I", next_ifd)
def profile(size=152, tag_at=144, gap_byte=0, trail_byte=0,
            tag_type=b"desc"):
    prof = bytearray(size)
    prof[:4] = struct.pack(">I", size)
    prof[8:12] = b"\x02\x10\x00\x00"
    prof[12:16] = b"mntr"
    prof[16:20] = b"RGB "
    prof[20:24] = b"XYZ "
    prof[24:36] = struct.pack(">6H", 2026, 1, 1, 0, 0, 0)
    prof[36:40] = b"acsp"
    prof[68:80] = struct.pack(">III", 0xF6D6, 0x10000, 0xD32D)
    prof[128:132] = struct.pack(">I", 1)
    prof[132:144] = b"desc" + struct.pack(">II", tag_at, 8)
    if gap_byte:
        prof[144] = gap_byte
    prof[tag_at:tag_at + 8] = tag_type + bytes(4)
    if trail_byte:
        prof[size - 1] = trail_byte
    return chunk(b"iCCP", b"name\x00\x00"
                 + zlib.compress(bytes(prof)))
def pcal(x0, x1, unit):
    return chunk(b"pCAL", b"cal\x00" + struct.pack(">ii", x0, x1)
                 + bytes([0, 2]) + unit + b"\x000.0\x001.0")
overlap_extra = bytearray(b"a" * 160)
# Value spans 40..140 and 50..150 (header 8 + two entries
# and next pointer end at 38, padded to 40).
overlap_extra[99] = 0
overlap_extra[109] = 0
cases = {
    "exif-no-ifd": png(exif([], first=0)),
    "exif-rational-zero": png(exif(
        [(0x011A, 5, 1, struct.pack(">I", 26))],
        struct.pack(">II", 72, 0))),
    "exif-ascii-nonul": png(exif(
        [(0x010F, 2, 4, b"ABCD")])),
    "exif-ascii-control": png(exif(
        [(0x010F, 2, 4, b"A\x01B\x00")])),
    "exif-value-overlap": png(exif(
        [(0x010F, 2, 100, struct.pack(">I", 40)),
         (0x0110, 2, 100, struct.pack(">I", 50))],
        b"\x00\x00" + bytes(overlap_extra))),
    "exif-subifd-next": png(exif(
        [(0x8769, 4, 1, struct.pack(">I", 26))],
        ifd([(0x9000, 7, 4, b"0230")], next_ifd=44)
        + ifd([(0x9000, 7, 4, b"0230")]))),
    "iccp-tag-type": png(profile(tag_type=b"zzzz")),
    "iccp-size-odd": png(profile(size=153)),
    "iccp-padding": png(profile(size=160, tag_at=148,
                                gap_byte=1)),
    "iccp-trailing": png(profile(size=160, trail_byte=1)),
    "splt-duplicate": png(chunk(
        b"sPLT", b"pal\x00\x08"
        b"\x01\x02\x03\x04\x00\x64"
        b"\x01\x02\x03\x04\x00\x32")),
    "pcal-reversed": png(pcal(10, 5, b"m")),
    "pcal-unit-control": png(pcal(0, 10, b"m\x01")),
    "exif-rational-valid": png(exif(
        [(0x011A, 5, 1, struct.pack(">I", 26))],
        struct.pack(">II", 72, 1))),
    "exif-ascii-valid": png(exif(
        [(0x010F, 2, 4, b"ABC\x00")])),
    "exif-shared-value": png(exif(
        [(0x010F, 2, 8, struct.pack(">I", 38)),
         (0x0110, 2, 8, struct.pack(">I", 38))],
        b"ABCDEFG\x00")),
    "iccp-valid": png(profile()),
    "splt-valid": png(chunk(
        b"sPLT", b"pal\x00\x08"
        b"\x01\x02\x03\x04\x00\x64"
        b"\x05\x06\x07\x08\x00\x32")),
    "pcal-valid": png(pcal(0, 10, b"m")),
}
for name, data in cases.items():
    open(root + "/q59-" + name + "-a.png", "wb").write(data)
    open(root + "/q59-" + name + "-b.png", "wb").write(data)
PYEOF59
run python3 "$TMP/q59_png.py" "$TMP"
expect_status "q59 png fixtures written" 0
for name in exif-no-ifd exif-rational-zero exif-ascii-nonul \
            exif-ascii-control exif-value-overlap \
            exif-subifd-next iccp-tag-type iccp-size-odd \
            iccp-padding iccp-trailing splt-duplicate \
            pcal-reversed pcal-unit-control; do
  run python3 "$ROOT/scripts/parity/compare.py" pair \
    "$TMP/q59-$name-a.png" "$TMP/q59-$name-b.png"
  expect_status "parity malformed $name rejected" 2
done
for name in exif-rational-valid exif-ascii-valid \
            exif-shared-value iccp-valid splt-valid \
            pcal-valid; do
  run python3 "$ROOT/scripts/parity/compare.py" pair \
    "$TMP/q59-$name-a.png" "$TMP/q59-$name-b.png"
  expect_status "parity valid $name passes" 0
done

echo "== q60 silent-pass gates =="
# Bytes no structure owns still counted: nonzero gap/trailing
# bytes in the sfnt (whole-font checksum repaired), an
# unaligned table, unreferenced cmap/name storage, partially
# overlapping cmap subtables, a flavour naming the other
# outline format, a four-byte CFF table (or a CFF whose
# CharStrings/charset disagree with maxp, or whose glyphs
# draw nothing) under the Geist identity, an unread gasp
# table, and fpgm longer than maxp's instruction maximum all
# bundled as the shipped Geist. Zero padding, the real
# Geist shared cmap subtable, shared name strings, a real
# CFF face, and the real Geist faces stay valid controls.
cat > "$TMP/q60_mutate_font.py" <<'PYEOF60'
import struct, sys
src, dst, mutation = sys.argv[1], sys.argv[2], sys.argv[3]
data = open(src, "rb").read()
num = struct.unpack_from(">H", data, 4)[0]
order = []
tables = {}
for i in range(num):
    tag, _sum, off, length = struct.unpack_from(
        ">4sIII", data, 12 + 16 * i)
    order.append(tag)
    tables[tag] = bytearray(data[off:off + length])
flavor = 0x00010000
gap = b""
trailing = b""
def poke(tag, at, fmt, *values):
    struct.pack_into(fmt, tables[tag], at, *values)
def cff_index(items):
    offsets = [1]
    for item in items:
        offsets.append(offsets[-1] + len(item))
    off_size = max(1, (offsets[-1].bit_length() + 7) // 8)
    return struct.pack(">H", len(items)) + bytes([off_size]) \
        + b"".join(o.to_bytes(off_size, "big") for o in offsets) \
        + b"".join(items)
def make_cff(count=97, draws=True, charset_glyphs=97,
             bad_token=False):
    endchar = b"\x0e"
    glyph = bytes([139, 139, 21, 248, 136, 6, 249, 80, 7,
                   252, 136, 6, 14])
    if bad_token:
        glyph = b"\x00\x0e"
    strings = [endchar] + [glyph if draws else endchar] \
        + [endchar] * (count - 2)
    charstrings = cff_index(strings)
    charset = b"\x00" + struct.pack(
        ">%dH" % (charset_glyphs - 1),
        *range(1, charset_glyphs))
    def dict_int(value):
        return b"\x1d" + struct.pack(">i", value)
    # Fixed-size Top DICT (int32 operands) so offsets settle.
    top = dict_int(0) + b"\x0f" + dict_int(0) + b"\x11" \
        + dict_int(0) + dict_int(0) + b"\x12"
    header = bytes([1, 0, 4, 1])
    name_index = cff_index([b"Geist-Bold"])
    top_index = cff_index([top])
    # A long custom string pads the face past the size floor,
    # as the glyf padding does for the fixture faces.
    string_index = cff_index([b"A" * 70000])
    subr_index = cff_index([])
    charset_at = len(header + name_index + top_index
                     + string_index + subr_index)
    charstrings_at = charset_at + len(charset)
    private_at = charstrings_at + len(charstrings)
    top = dict_int(charset_at) + b"\x0f" \
        + dict_int(charstrings_at) + b"\x11" \
        + dict_int(0) + dict_int(private_at) + b"\x12"
    return header + name_index + cff_index([top]) \
        + string_index + subr_index + charset + charstrings
def use_cff(cff):
    global flavor, order
    flavor = 0x4F54544F
    tables[b"CFF "] = bytearray(cff)
    order = [tag for tag in order
             if tag not in (b"glyf", b"loca")] + [b"CFF "]
    tables[b"maxp"] = bytearray(
        struct.pack(">IH", 0x00005000, 97))
if mutation == "sfnt-trailing":
    trailing = b"\xff\xff\xff\xff"
elif mutation == "sfnt-trailing-zero":
    trailing = bytes(4)
elif mutation == "sfnt-gap":
    gap = b"\xff" + bytes(3)
elif mutation == "sfnt-gap-zero":
    gap = bytes(4)
elif mutation == "table-unaligned":
    gap = bytes(1)
elif mutation == "cmap-trailing":
    tables[b"cmap"] += b"\xff"
elif mutation == "cmap-trailing-zero":
    tables[b"cmap"] += b"\x00"
elif mutation == "cmap-shared":
    sub = bytes(tables[b"cmap"][12:])
    tables[b"cmap"] = bytearray(
        struct.pack(">HH", 0, 2)
        + struct.pack(">HHI", 0, 3, 20)
        + struct.pack(">HHI", 3, 1, 20) + sub)
elif mutation == "cmap-overlap":
    # Second format-6 header encoded in the first subtable's
    # glyph array tail, extending past its end: each parses
    # alone, together they claim the same bytes twice.
    glyphs = list(range(1, 97))
    glyphs[90:96] = [6, 22, 0, 32, 6, 1]
    first = struct.pack(">HHHHH", 6, 202, 0, 32, 96) \
        + struct.pack(">96H", *glyphs)
    tables[b"cmap"] = bytearray(
        struct.pack(">HH", 0, 2)
        + struct.pack(">HHI", 0, 3, 20)
        + struct.pack(">HHI", 3, 1, 210) + first
        + struct.pack(">5H", 2, 3, 4, 5, 6))
elif mutation == "name-unreferenced":
    tables[b"name"] += b"\xff\xff"
elif mutation == "name-trailing-zero":
    tables[b"name"] += bytes(2)
elif mutation == "name-shared":
    raw = "Geist-Bold".encode("utf-16-be")
    tables[b"name"] = bytearray(
        struct.pack(">HHH", 0, 2, 30)
        + struct.pack(">HHHHHH", 3, 1, 1033, 1, len(raw), 0)
        + struct.pack(">HHHHHH", 3, 1, 1033, 6, len(raw), 0)
        + raw)
elif mutation == "flavor-otto-glyf":
    flavor = 0x4F54544F
elif mutation == "cff-fake":
    use_cff(b"\x01\x00\x04\x01")
    tables[b"zzzz"] = bytearray(70000)
    order.append(b"zzzz")
elif mutation == "cff-count":
    use_cff(make_cff(count=96))
elif mutation == "cff-nodraw":
    use_cff(make_cff(draws=False))
elif mutation == "cff-badtoken":
    use_cff(make_cff(bad_token=True))
elif mutation == "cff-charset-count":
    use_cff(make_cff(charset_glyphs=96))
elif mutation == "cff-valid":
    use_cff(make_cff())
elif mutation in ("gasp-version", "gasp-bits", "gasp-order",
                  "gasp-valid"):
    if mutation == "gasp-version":
        gasp = struct.pack(">HHHH", 2, 1, 0xFFFF, 0)
    elif mutation == "gasp-bits":
        gasp = struct.pack(">HHHH", 0, 1, 0xFFFF, 0x0004)
    elif mutation == "gasp-order":
        gasp = struct.pack(">HH", 1, 3) + struct.pack(
            ">HHHHHH", 100, 0, 50, 0, 0xFFFF, 0)
    else:
        gasp = struct.pack(">HHHH", 1, 1, 0xFFFF, 0x000F)
    tables[b"gasp"] = bytearray(gasp)
    order.append(b"gasp")
elif mutation in ("fpgm-maxp", "fpgm-valid"):
    tables[b"fpgm"] = bytearray(100)
    order.append(b"fpgm")
    if mutation == "fpgm-valid":
        poke(b"maxp", 26, ">H", 100)
else:
    raise SystemExit("unknown mutation " + mutation)
def checksum(raw):
    raw += b"\0" * ((-len(raw)) % 4)
    return sum(struct.unpack(">%dI" % (len(raw) // 4), raw)) \
        & 0xFFFFFFFF
num = len(order)
dir_end = 12 + 16 * num
selector = num.bit_length() - 1
search = 16 * (1 << selector)
out = bytearray(struct.pack(
    ">IHHHH", flavor, num, search, selector,
    16 * num - search))
offset = dir_end
records = []
for tag in order:
    raw = bytes(tables[tag])
    if tag == b"name" and gap:
        offset += len(gap)
    records.append((tag, offset, raw))
    offset += (len(raw) + 3) & ~3
for tag, off, raw in records:
    if tag == b"head":
        raw = raw[:8] + bytes(4) + raw[12:]
    out += struct.pack(">4sIII", tag, checksum(raw), off, len(raw))
for tag, off, raw in records:
    if tag == b"name" and gap:
        out += gap
    out += raw + b"\0" * ((-len(raw)) % 4)
out += trailing
head_off = next(off for tag, off, _ in records if tag == b"head")
struct.pack_into(">I", out, head_off + 8, 0)
struct.pack_into(
    ">I", out, head_off + 8,
    (0xB1B0AFBA - checksum(bytes(out))) & 0xFFFFFFFF)
open(dst, "wb").write(bytes(out))
PYEOF60
for mutation in sfnt-trailing sfnt-gap table-unaligned \
                cmap-trailing cmap-overlap name-unreferenced \
                flavor-otto-glyf cff-fake cff-count \
                cff-nodraw cff-badtoken cff-charset-count \
                gasp-version gasp-bits gasp-order fpgm-maxp; do
  rm -rf "$TMP/q60-fonts"
  cp -R "$TMP/q56-bundle/fonts" "$TMP/q60-fonts"
  run python3 "$TMP/q60_mutate_font.py" \
    "$TMP/q56-bundle/fonts/Geist-Bold.ttf" \
    "$TMP/q60-fonts/Geist-Bold.ttf" "$mutation"
  expect_status "q60 font mutation $mutation written" 0
  run python3 "$ROOT/scripts/bundle-windows-exe.py" \
    "$TMP/q56-bundle/host.exe" "$TMP/q56-bundle/app.plan" \
    "$TMP/q56-bundle/koko_logic.dll" "$TMP/q60-fonts" \
    "$TMP/q56-bundle/koko.exe"
  expect_status "bundle unowned-bytes face $mutation rejected" 2
done
for mutation in sfnt-trailing-zero sfnt-gap-zero \
                cmap-trailing-zero cmap-shared \
                name-trailing-zero name-shared cff-valid \
                gasp-valid fpgm-valid; do
  rm -rf "$TMP/q60-fonts"
  cp -R "$TMP/q56-bundle/fonts" "$TMP/q60-fonts"
  run python3 "$TMP/q60_mutate_font.py" \
    "$TMP/q56-bundle/fonts/Geist-Bold.ttf" \
    "$TMP/q60-fonts/Geist-Bold.ttf" "$mutation"
  expect_status "q60 font mutation $mutation written" 0
  run python3 "$ROOT/scripts/bundle-windows-exe.py" \
    "$TMP/q56-bundle/host.exe" "$TMP/q56-bundle/app.plan" \
    "$TMP/q56-bundle/koko_logic.dll" "$TMP/q60-fonts" \
    "$TMP/q56-bundle/koko.exe"
  expect_status "bundle valid face $mutation passes" 0
done
# The real shipped faces pass the unowned-bytes gate.
run python3 "$ROOT/scripts/bundle-windows-exe.py" \
  "$TMP/q56-bundle/host.exe" "$TMP/q56-bundle/app.plan" \
  "$TMP/q56-bundle/koko_logic.dll" \
  "$ROOT/apps/koko/assets/fonts" "$TMP/q56-bundle/koko.exe"
expect_status "bundle real Geist faces passes q60" 0
# Mirrors: the same trailing payload in a loose face is
# named by the verifier and refused by dry-run (SHA256SUMS
# repaired, so structure is the only thing wrong).
cp -R "$TMP/win-real" "$TMP/win-trailing-font"
python3 - "$TMP/win-trailing-font/fonts/Geist-Bold.ttf" <<'PYEOF60'
import struct, sys
path = sys.argv[1]
data = bytearray(open(path, "rb").read()) + b"\xff\xff\xff\xff"
def checksum(raw):
    raw += b"\0" * ((-len(raw)) % 4)
    return sum(struct.unpack(">%dI" % (len(raw) // 4), raw)) \
        & 0xFFFFFFFF
num = struct.unpack_from(">H", data, 4)[0]
head_off = next(
    struct.unpack_from(">I", data, 12 + 16 * i + 8)[0]
    for i in range(num)
    if struct.unpack_from(">4s", data, 12 + 16 * i)[0] == b"head")
struct.pack_into(">I", data, head_off + 8, 0)
struct.pack_into(
    ">I", data, head_off + 8,
    (0xB1B0AFBA - checksum(bytes(data))) & 0xFFFFFFFF)
open(path, "wb").write(bytes(data))
PYEOF60
verify windows-exact "$TMP/win-trailing-font"
expect_status "windows-exact trailing-payload face invalid" 1
expect_contains "trailing-payload face named" \
  "bad-font-structure:fonts/Geist-Bold.ttf"
python3 - "$TMP/win-trailing-font" <<'PYEOF60'
import hashlib, pathlib, sys
root = pathlib.Path(sys.argv[1])
sums = root / "SHA256SUMS.txt"
lines = []
for line in sums.read_text().splitlines():
    digest, _, name = line.partition("  ")
    if name.strip().lstrip("*") == "fonts/Geist-Bold.ttf":
        digest = hashlib.sha256(
            (root / "fonts/Geist-Bold.ttf").read_bytes()).hexdigest()
        line = f"{digest}  {name}"
    lines.append(line)
sums.write_text("\n".join(lines) + "\n")
PYEOF60
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/win-trailing-font"
expect_status "dry-run trailing-payload face not real" 1


echo "== script hygiene =="
# Discover scripts instead of listing them, so a new script cannot
# escape the syntax/executable checks by not being added here.
sh_scripts=$(cd "$ROOT" && find scripts -name '*.sh' -type f | LC_ALL=C sort)
if [ -n "$sh_scripts" ]; then ok; else bad "no shell scripts discovered"; fi
while IFS= read -r s; do
  [ -n "$s" ] || continue
  run bash -n "$ROOT/$s"
  expect_status "bash -n $s" 0
  if [ -x "$ROOT/$s" ]; then ok; else bad "$s not executable"; fi
done <<EOF
$sh_scripts
EOF
# Python scripts get the same syntax gate (compile in-memory so
# no __pycache__ lands in the tree).
py_scripts=$(cd "$ROOT" && find scripts -name '*.py' -type f | LC_ALL=C sort)
if [ -n "$py_scripts" ]; then ok; else bad "no python scripts discovered"; fi
while IFS= read -r s; do
  [ -n "$s" ] || continue
  run python3 -c 'import sys; compile(open(sys.argv[1]).read(), sys.argv[1], "exec")' "$ROOT/$s"
  expect_status "python syntax $s" 0
done <<EOF
$py_scripts
EOF

echo
echo "test-scripts: $pass passed, $fail failed"
[ "$fail" -eq 0 ]
