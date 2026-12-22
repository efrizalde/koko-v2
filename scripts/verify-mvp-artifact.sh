#!/usr/bin/env bash
# Smoke-verify a staged MVP artifact directory before upload.
#
# Usage: verify-mvp-artifact.sh <kind> <dir> [artifact-base-name]
#   kind: windows-exact | macos | web | windows-tauri | attempt |
#         release-lib (release.yml workspace build: logic cdylib;
#         no refusal outcome -- cargo either produced a non-trivial
#         library or the artifact is invalid and nothing uploads)
#
# Three outcomes, never a fourth:
#   real     Expected payload files are present and non-trivial
#            (size floors below, MZ/PK magic where applicable).
#            "Real" means the bits exist; it is not a usability or
#            release claim (see docs/packaging-status.md).
#   refusal  The framework refused and the directory holds only the
#            build log (+ README). Labelled NOT-A-BUILD.txt inside
#            the artifact and -REFUSAL-NOT-A-BUILD- in the artifact
#            name, so it can never be mistaken for a usable build.
#   invalid  A payload file is present but missing siblings or
#            trivially small (e.g. a stub .exe). Exit 1: the job
#            fails and nothing is uploaded.
#
# Always writes MANIFEST.txt (kind, status, per-file size + SHA-256)
# and SHA256SUMS.txt (payload files, sha256sum -c compatible) into
# <dir>, appends a table to $GITHUB_STEP_SUMMARY when set, and emits
# status=/artifact_name= to $GITHUB_OUTPUT when set. Artifact name is
# <base>-<sha>, or <base>-REFUSAL-NOT-A-BUILD-<sha> for refusals.
#
# Size floors are grounded in verified artifacts, with headroom:
# app.plan was 537 KB and exact-windows.exe 8.9 MB (run 50458429468,
# docs/packaging-status.md); the Geist TTFs in
# apps/koko/assets/fonts/ are 126-149 KB each. Floors catch
# stubs/empty files, they do not prove the app runs.
#
# Exit codes: 0 real/refusal, 1 invalid, 2 usage or I/O error
# (a manifest/marker/output that cannot be written must fail the
# job, never upload an unlabelled artifact).
set -uo pipefail

if [ $# -lt 2 ] || [ $# -gt 3 ]; then
  echo "usage: verify-mvp-artifact.sh <kind> <dir> [artifact-base-name]" >&2
  exit 2
fi
kind=$1
dir=$2
if [ $# -eq 3 ]; then
  base=$3
else
  base="koko-mvp-$kind"
fi

[ -d "$dir" ] || { echo "error: not a directory: $dir" >&2; exit 2; }
# The base and sha land in $GITHUB_OUTPUT as key=value lines; a
# newline in either would inject extra outputs (e.g. a forged
# status=real on a refusal). Restrict both to artifact-name chars.
case "$base" in
  ''|*[!A-Za-z0-9._-]*)
    echo "error: artifact base name '$base' has unsafe characters" >&2
    exit 2 ;;
esac
# Set-but-empty CI env is a caller bug, not "local"/"no output":
# an empty GITHUB_OUTPUT silently drops the status the workflow
# gates on, and an empty GITHUB_SHA mislabels the artifact local.
for ci_var in GITHUB_SHA GITHUB_OUTPUT GITHUB_STEP_SUMMARY; do
  if [ -n "${!ci_var+x}" ] && [ -z "${!ci_var}" ]; then
    echo "error: $ci_var is set but empty" >&2
    exit 2
  fi
done
case "${GITHUB_SHA:-}" in
  *[!A-Za-z0-9._-]*)
    echo "error: GITHUB_SHA has unsafe characters" >&2
    exit 2 ;;
esac
# The sha lands in MANIFEST.txt as the commit claim; dry-run.sh
# only accepts a 7-40 char lowercase hex sha (or local) there.
# Accepting "banana" here labelled the artifact with a commit
# that never existed and produced a manifest dry-run rejects.
if [ -n "${GITHUB_SHA:-}" ]; then
  case "$GITHUB_SHA" in
    *[!0-9a-f]*)
      echo "error: GITHUB_SHA '$GITHUB_SHA' is not a hex commit sha" >&2
      exit 2 ;;
  esac
  if [ "${#GITHUB_SHA}" -lt 7 ] || [ "${#GITHUB_SHA}" -gt 40 ]; then
    echo "error: GITHUB_SHA '$GITHUB_SHA' is not a 7-40 char sha" >&2
    exit 2
  fi
fi
# Normalise a trailing slash so relative paths strip cleanly.
case "$dir" in
  /) ;;
  *) dir=${dir%/} ;;
esac

# $GITHUB_OUTPUT/$GITHUB_STEP_SUMMARY are appended after the
# manifest is written: pointing either inside the artifact dir
# ships an unchecksummed file under a real/refusal label, and
# pointing one at MANIFEST.txt appends status=/artifact_name=
# lines to the manifest itself while the run still exits 0.
# Compare canonical paths (relative spellings, .., symlinked
# parents and leaf symlinks included), as collect-artifacts.sh
# does for its staging dir.
canon_path() { # <path> -> absolute, ./.. and symlinks resolved
  local path=$1 parent base target hops=0
  case "$path" in
    /*) ;;
    *) path="$PWD/$path" ;;
  esac
  while [ -L "$path" ] && [ "$hops" -lt 40 ]; do
    target=$(readlink "$path") || break
    case "$target" in
      /*) path=$target ;;
      *) path="$(dirname "$path")/$target" ;;
    esac
    hops=$((hops + 1))
  done
  if [ -d "$path" ]; then
    (cd "$path" && pwd -P)
    return
  fi
  parent=$(dirname "$path")
  base=$(basename "$path")
  if [ -d "$parent" ]; then
    printf '%s/%s\n' "$(cd "$parent" && pwd -P)" "$base"
    return
  fi
  printf '%s\n' "$path" | awk -F/ '{
    n = 0
    for (i = 1; i <= NF; i++) {
      if ($i == "" || $i == ".") continue
      if ($i == "..") { if (n > 0) n--; continue }
      parts[++n] = $i
    }
    out = ""
    for (i = 1; i <= n; i++) out = out "/" parts[i]
    print (out == "" ? "/" : out)
  }'
}
dir_canon=$(canon_path "$dir")
case "$dir_canon" in /) dir_prefix="" ;; *) dir_prefix=$dir_canon ;; esac
for ci_var in GITHUB_OUTPUT GITHUB_STEP_SUMMARY; do
  [ -n "${!ci_var:-}" ] || continue
  case "$(canon_path "${!ci_var}")" in
    "$dir_canon"|"$dir_prefix"/*)
      echo "error: $ci_var is inside the artifact directory: ${!ci_var}" >&2
      exit 2 ;;
  esac
  # A hardlink outside the tree to a payload file has an
  # outside canonical path but the same inode: appending
  # status lines after checksumming mutates the shipped
  # file and its SHA256SUMS entry stops verifying.
  if [ -f "${!ci_var}" ]; then
    while IFS= read -r -d '' tree_file; do
      if [ "${!ci_var}" -ef "$tree_file" ]; then
        echo "error: $ci_var is a hardlink to artifact file: $tree_file" >&2
        exit 2
      fi
    done < <(find "$dir" -type f -print0 2>/dev/null)
  fi
done

# Without a SHA-256 tool every file would record 'unreadable'
# in the manifest and ride along unchecksummed under a real or
# refusal label; that is an I/O error, not an artifact verdict.
if ! command -v sha256sum >/dev/null 2>&1 &&
   ! command -v shasum >/dev/null 2>&1; then
  echo "error: neither sha256sum nor shasum on PATH" >&2
  exit 2
fi

MIN_EXE=1048576    # 1 MiB: real preview/Tauri exes are several MB
MIN_PLAN=102400    # 100 KiB: verified app.plan is 537 KB
MIN_HELLO=128      # hello.plan sanity plan; real build is 257B (run 50496857731)
MIN_ZIP=1048576    # 1 MiB: a real .app zip is well above this
MIN_SITE=10240     # 10 KiB total static site payload
MIN_HTML=512
MIN_LIB=102400     # 100 KiB: logic cdylib links the whole data layer
MIN_FONT=65536     # 64 KiB: shipped Geist TTFs are 126-149 KB each

status=""
detail=""
problems=""

size_of() { { wc -c < "$1"; } 2>/dev/null | tr -d ' '; }

# require_file <path> <min-bytes> <label>
require_file() {
  if [ ! -f "$1" ]; then
    problems="$problems missing:$3"
    return
  fi
  size=$(size_of "$1")
  case "$size" in
    # An unreadable file yields no size; comparing "" with -lt
    # errors and would silently pass the floor check.
    ''|*[!0-9]*)
      case " $problems " in
        *" unreadable:"*) ;;
        *) problems="$problems unreadable:$3" ;;
      esac
      ;;
    *)
      if [ "$size" -lt "$2" ]; then
        problems="$problems trivial:$3(${size}B<$2B)"
      fi
      ;;
  esac
}

# require_magic <path> <two-char-magic> <label>
require_magic() {
  if [ -f "$1" ] && [ "$(head -c 2 "$1" 2>/dev/null | tr -d '\0')" != "$2" ]; then
    problems="$problems bad-magic:$3(expected-$2)"
  fi
}

# require_magic_hex <path> <space-separated allowed hex prefixes> <label>
require_magic_hex() {
  [ -f "$1" ] || return 0
  hex=$(head -c 16 "$1" 2>/dev/null | od -An -tx1 | tr -d ' \n')
  for allowed in $2; do
    case "$hex" in "$allowed"*) return 0 ;; esac
  done
  problems="$problems bad-magic:$3(got-${hex:-none})"
}

# font_structure_ok <path> <offset> <length> [face]: sfnt face at
# that slice is structurally a font, mirroring
# bundle-windows-exe.py check_font. Magic + size alone counted
# four magic bytes over padding (a truncated Geist padded back
# to size, a bit-flipped table) as a shipped face: the artifact
# verified real and DirectWrite silently fell back to Segoe
# UI. Table directory bounds, required tables, and every table
# checksum (plus the whole-font checksum) are the evidence a
# truncation or bit flip destroys; the tables must also agree
# (glyph count vs loca/hmtx/post, a Unicode cmap mapping to
# outlined glyphs, usable metrics), or a one-empty-glyph face
# with right name/weight and matching checksums verified as
# the shipped Geist while DirectWrite fell back for all text.
# python3 stdlib only, like
# the zip integrity check; a missing python3 fails closed.
# With a required face name, exit 3 (not 1) when the face is
# structurally a font but not the shipped face that name
# claims (PostScript name / OS/2 weight mismatch).
font_structure_ok() {
  python3 - "$1" "$2" "$3" "${4-}" <<'PYEOF_FONT'
import struct
import sys

path, offset, length = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
face = sys.argv[4] if len(sys.argv) > 4 else ""
try:
    with open(path, "rb") as fh:
        fh.seek(offset)
        data = fh.read(length)
except OSError:
    sys.exit(1)
if len(data) != length:
    sys.exit(1)


def checksum(raw):
    raw += b"\0" * ((-len(raw)) % 4)
    return sum(struct.unpack(">%dI" % (len(raw) // 4), raw)) \
        & 0xFFFFFFFF


def check_sfnt(base):
    if len(data) < base + 12:
        return False
    sfnt, num_tables, search_range, entry_selector, \
        range_shift = struct.unpack_from(">IHHHH", data, base)
    if sfnt not in (0x00010000, 0x74727565, 0x4F54544F):
        return False
    if not 1 <= num_tables <= 256:
        return False
    want_selector = num_tables.bit_length() - 1
    if entry_selector != want_selector \
            or search_range != 16 * (1 << want_selector) \
            or range_shift != 16 * num_tables - search_range:
        return False
    dir_end = base + 12 + 16 * num_tables
    if dir_end > len(data):
        return False
    tables = {}
    for i in range(num_tables):
        tag, table_sum, table_off, table_len = \
            struct.unpack_from(">4sIII", data, base + 12 + 16 * i)
        if any(c < 0x20 or c > 0x7E for c in tag):
            return False
        if tag in tables:
            return False
        if table_off < dir_end or table_off + table_len > len(data):
            return False
        tables[tag] = (table_sum, table_off, table_len)
    required = {b"head", b"hhea", b"maxp", b"hmtx", b"cmap",
                b"name", b"post", b"OS/2"}
    if required - tables.keys():
        return False
    if not {b"glyf", b"CFF ", b"CFF2"} & tables.keys():
        return False
    if b"glyf" in tables and b"loca" not in tables:
        return False
    for tag, (table_sum, table_off, table_len) in tables.items():
        raw = data[table_off:table_off + table_len]
        if tag == b"head":
            if table_len != 54:
                return False
            if struct.unpack_from(">I", raw, 12)[0] != 0x5F0F3CF5:
                return False
            raw = raw[:8] + b"\0\0\0\0" + raw[12:]
        if checksum(raw) != table_sum:
            return False
    # One table's bytes are not another's: overlapping ranges
    # make two tags claim the same evidence.
    spans = sorted((offset, offset + length)
                   for _sum, offset, length in tables.values()
                   if length)
    if any(spans[i][1] > spans[i + 1][0]
           for i in range(len(spans) - 1)):
        return False

    # Bytes no table owns are not evidence either: nonzero
    # gap/trailing bytes (whole-font checksum repaired via
    # head) and unaligned table offsets passed as the shipped
    # face while carrying a payload no reader parses, and an
    # sfnt flavour naming the other outline format (OTTO over
    # glyf, 1.0 over CFF) is two claims about one face.
    if any(length and offset % 4
           for _sum, offset, length in tables.values()):
        return False
    if base == 0:
        pos = 0
        for start, end in sorted([(0, dir_end)] + spans):
            if any(data[pos:start]):
                return False
            pos = max(pos, end)
        if any(data[pos:]):
            return False
    if sfnt == 0x4F54544F:
        if b"glyf" in tables or b"loca" in tables \
                or not {b"CFF ", b"CFF2"} & tables.keys():
            return False
    elif {b"CFF ", b"CFF2"} & tables.keys():
        return False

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
            return False
        gasp_bits = 0x0003 if u16(gasp, 0) == 0 else 0x000F
        gasp_ppems = [u16(gasp, 4 + 4 * i)
                      for i in range(u16(gasp, 2))]
        if gasp_ppems[-1] != 0xFFFF or any(
                a >= b for a, b in zip(gasp_ppems,
                                       gasp_ppems[1:])) \
                or any(u16(gasp, 6 + 4 * i) & ~gasp_bits
                       for i in range(u16(gasp, 2))):
            return False
    head = table(b"head")
    # Version and direction hint are not decoration: a head
    # claiming another version, or a hint outside -2..2, is
    # a face layout engines read differently from the gate.
    if u32(head, 0) != 0x00010000 \
            or i16(head, 48) not in (-2, -1, 0, 1, 2):
        return False
    if not 16 <= u16(head, 18) <= 16384:
        return False
    if i16(head, 36) > i16(head, 40) \
            or i16(head, 38) > i16(head, 42):
        return False
    if u16(head, 44) & ~0x7F:
        return False
    loc_format = i16(head, 50)
    if loc_format not in (0, 1) or i16(head, 52) != 0:
        return False
    maxp = table(b"maxp")
    if len(maxp) < 6:
        return False
    num_glyphs = u16(maxp, 4)
    if b"glyf" in tables:
        if u32(maxp, 0) != 0x00010000 or len(maxp) != 32:
            return False
        if u16(maxp, 14) not in (1, 2):
            return False
    elif u32(maxp, 0) != 0x00005000 or len(maxp) != 6:
        return False
    if num_glyphs < 2:
        return False
    hhea = table(b"hhea")
    if len(hhea) != 36 or u32(hhea, 0) != 0x00010000:
        return False
    if i16(hhea, 4) <= i16(hhea, 6) or u16(hhea, 10) == 0 \
            or i16(hhea, 32) != 0:
        return False
    if any(i16(hhea, at) for at in (24, 26, 28, 30)) \
            or (i16(hhea, 18) == 0 and i16(hhea, 20) == 0):
        # Reserved fields are zero and the caret slope is a
        # direction: both-zero rise/run names no caret a
        # layout engine can place.
        return False
    num_hmetrics = u16(hhea, 34)
    if not 1 <= num_hmetrics <= num_glyphs:
        return False
    if len(table(b"hmtx")) != 4 * num_hmetrics \
            + 2 * (num_glyphs - num_hmetrics):
        # Trailing hmtx bytes are metrics no glyph owns;
        # a short table is bearings read from the next table.
        return False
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
        return False
    os2 = table(b"OS/2")
    os2_version = u16(os2, 0) if len(os2) >= 2 else 99
    os2_len = {0: 68, 1: 78, 2: 96, 3: 96, 4: 96, 5: 100}
    if os2_version not in os2_len \
            or len(os2) != os2_len[os2_version]:
        return False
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
        return False
    if os2_version >= 2 and (i16(os2, 86) <= 0
                             or i16(os2, 88) <= 0):
        return False
    fs_selection = u16(os2, 62)
    if fs_selection & ~0x3FF \
            or fs_selection & 0x20 and fs_selection & 0x40:
        return False
    if os2_version >= 1 and (i16(os2, 68) <= i16(os2, 70)
                             or u16(os2, 74) + u16(os2, 76) == 0):
        return False
    post = table(b"post")
    if len(post) < 32 or u32(post, 0) not in (
            0x00010000, 0x00020000, 0x00025000, 0x00030000,
            0x00040000):
        return False
    post_format = u32(post, 0)
    if post_format in (0x00010000, 0x00030000) \
            and len(post) != 32:
        return False
    if post_format == 0x00025000 \
            and len(post) != 32 + num_glyphs:
        return False
    if post_format == 0x00040000 \
            and len(post) != 32 + 2 * num_glyphs:
        return False
    if post_format == 0x00020000:
        if len(post) < 34 + 2 * num_glyphs \
                or u16(post, 32) != num_glyphs:
            return False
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
                return False
            custom.append(post[pos + 1:pos + 1 + size])
            pos += 1 + size
        if len(set(custom)) != len(custom) \
                or {idx - 258 for idx in indices if idx >= 258} \
                != set(range(len(custom))):
            return False
    name = table(b"name")
    if len(name) < 6 or u16(name, 0) not in (0, 1):
        return False
    name_count, name_storage = u16(name, 2), u16(name, 4)
    records_end = 6 + 12 * name_count
    lang_tags = []
    if u16(name, 0) == 1:
        if records_end + 2 > len(name):
            return False
        lang_count = u16(name, records_end)
        for i in range(lang_count):
            at = records_end + 2 + 4 * i
            if at + 4 > len(name):
                return False
            lang_tags.append((u16(name, at), u16(name, at + 2)))
        records_end += 2 + 4 * lang_count
    if records_end > len(name) or name_storage != records_end:
        # A gap before string storage is bytes no record
        # owns; storage inside the records reads them as text.
        return False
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
            return False
        prev_key = key
        if platform == 0 and encoding > 6 \
                or platform == 3 and encoding not in (
                    0, 1, 2, 3, 4, 5, 6, 10):
            return False
        name_strings.append(
            (platform, encoding, str_len, str_off))
    name_strings += [(3, 1, str_len, str_off)
                     for str_len, str_off in lang_tags]
    for platform, encoding, str_len, str_off in name_strings:
        if str_len == 0 \
                or name_storage + str_off + str_len > len(name):
            return False
        raw = name[name_storage + str_off:
                   name_storage + str_off + str_len]
        if platform == 0 or (platform == 3
                             and encoding in (0, 1, 10)):
            if str_len % 2:
                return False
            try:
                text = raw.decode("utf-16-be")
            except UnicodeDecodeError:
                return False
            if any((ord(c) < 32 and c != "\n")
                   or 127 <= ord(c) <= 159 for c in text):
                return False
        elif any((c < 32 and c != 10) or c == 127 for c in raw):
            return False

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
            return False
        name_pos = max(name_pos, end)
    if any(name[name_storage + name_pos:]):
        return False
    outlined_ids = None
    if b"glyf" in tables:
        glyf = table(b"glyf")
        loca = table(b"loca")
        entry = 2 if loc_format == 0 else 4
        if len(loca) != entry * (num_glyphs + 1):
            return False
        if loc_format == 0:
            offsets = [2 * v for v in struct.unpack(
                ">%dH" % (num_glyphs + 1), loca)]
        else:
            offsets = list(struct.unpack(
                ">%dI" % (num_glyphs + 1), loca))
        if any(a > b for a, b in zip(offsets, offsets[1:])) \
                or offsets[-1] > len(glyf):
            return False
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
                return False
            contours = i16(glyf, start)
            bbox = (i16(glyf, start + 2), i16(glyf, start + 4),
                    i16(glyf, start + 6), i16(glyf, start + 8))
            if contours == 0 or bbox[0] > bbox[2] \
                    or bbox[1] > bbox[3]:
                return False
            boxes[i] = bbox
            if i < num_hmetrics:
                lsb = i16(hmtx, 4 * i + 2)
            else:
                lsb = i16(hmtx, 4 * num_hmetrics
                          + 2 * (i - num_hmetrics))
            if lsb != bbox[0]:
                return False
            if contours > 0:
                if bbox[0] >= bbox[2] or bbox[1] >= bbox[3] \
                        or end - start < 12 + 2 * contours:
                    return False
                end_pts = struct.unpack_from(
                    ">%dH" % contours, glyf, start + 10)
                if any(a >= b for a, b in
                       zip(end_pts, end_pts[1:])) \
                        or end_pts[0] < 2:
                    return False
                total_pts = end_pts[-1] + 1
                pos = start + 10 + 2 * contours
                glyph_instructions[i] = u16(glyf, pos)
                pos += 2 + glyph_instructions[i]
                if pos > end:
                    return False
                flags = []
                while len(flags) < total_pts:
                    if pos >= end:
                        return False
                    flag = glyf[pos]
                    pos += 1
                    if flag & 0x80:
                        return False
                    repeat = 1
                    if flag & 0x08:
                        if pos >= end:
                            return False
                        repeat += glyf[pos]
                        pos += 1
                    flags.extend([flag] * repeat)
                if len(flags) != total_pts:
                    return False
                coords = []
                for short_bit, same_bit in ((0x02, 0x10),
                                            (0x04, 0x20)):
                    vals = []
                    cur = 0
                    for flag in flags:
                        if flag & short_bit:
                            if pos >= end:
                                return False
                            step = glyf[pos]
                            pos += 1
                            cur += step if flag & same_bit \
                                else -step
                        elif not flag & same_bit:
                            if pos + 2 > end:
                                return False
                            cur += i16(glyf, pos)
                            pos += 2
                        vals.append(cur)
                    coords.append(vals)
                if (min(coords[0]), min(coords[1]),
                        max(coords[0]), max(coords[1])) != bbox:
                    return False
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
                    return False
                if end - pos > 3 or any(glyf[pos:end]):
                    return False
                simple_stats[i] = (total_pts, contours)
                outlined_ids.add(i)
            else:
                pos = start + 10
                comps = []
                parts = []
                comp_flags = 0
                while True:
                    if pos + 4 > end:
                        return False
                    comp_flags, comp = struct.unpack_from(
                        ">HH", glyf, pos)
                    pos += 4
                    if comp_flags & ~0x1FFF \
                            or comp >= num_glyphs or comp == i:
                        return False
                    comps.append(comp)
                    if comp_flags & 0x0800 and comp_flags & 0x1000:
                        return False
                    if comp_flags & 0x0001:
                        if pos + 4 > end:
                            return False
                        arg_fmt = ">hh" if comp_flags & 0x0002 \
                            else ">HH"
                        arg1, arg2 = struct.unpack_from(
                            arg_fmt, glyf, pos)
                        pos += 4
                    else:
                        if pos + 2 > end:
                            return False
                        arg_fmt = ">bb" if comp_flags & 0x0002 \
                            else ">BB"
                        arg1, arg2 = struct.unpack_from(
                            arg_fmt, glyf, pos)
                        pos += 2
                    if comp_flags & 0x00C8 not in (
                            0, 0x0008, 0x0040, 0x0080):
                        return False
                    matrix = (16384, 0, 0, 16384)
                    if comp_flags & 0x0008:
                        if pos + 2 > end or i16(glyf, pos) == 0:
                            return False
                        scale = i16(glyf, pos)
                        matrix = (scale, 0, 0, scale)
                        pos += 2
                    elif comp_flags & 0x0040:
                        if pos + 4 > end \
                                or i16(glyf, pos) == 0 \
                                or i16(glyf, pos + 2) == 0:
                            return False
                        matrix = (i16(glyf, pos), 0, 0,
                                  i16(glyf, pos + 2))
                        pos += 4
                    elif comp_flags & 0x0080:
                        if pos + 8 > end:
                            return False
                        matrix = tuple(i16(glyf, pos + 2 * k)
                                       for k in range(4))
                        if matrix[0] * matrix[3] \
                                - matrix[1] * matrix[2] == 0:
                            return False
                        pos += 8
                    parts.append((comp, comp_flags, arg1, arg2,
                                  matrix))
                    if pos > end:
                        return False
                    if not comp_flags & 0x0020:
                        break
                glyph_instructions[i] = 0
                if comp_flags & 0x0100:
                    if pos + 2 > end \
                            or pos + 2 + u16(glyf, pos) > end:
                        return False
                    glyph_instructions[i] = u16(glyf, pos)
                    pos += 2 + glyph_instructions[i]
                if end - pos > 3 or any(glyf[pos:end]):
                    return False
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
                return False
            if verdict:
                outlined_ids.add(gid)
        if not any(g >= 1 for g in outlined_ids):
            return False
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
                return False
            widths = [boxes[i][2] - boxes[i][0] if i in boxes
                      else 0 for i in range(num_glyphs)]
            if i16(hhea, 14) != min(
                    advances[i] - bearings[i] - widths[i]
                    for i in range(num_glyphs)) \
                    or i16(hhea, 16) != max(
                        bearings[i] + widths[i]
                        for i in range(num_glyphs)):
                return False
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
            return False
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
            return False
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
                        return False
            else:
                accumulated = 0
                for comp, flags, arg1, arg2, _m in parts:
                    comp_points = totals(comp, set())[0]
                    if not flags & 0x0002 and (
                            arg1 >= accumulated
                            or arg2 >= comp_points):
                        return False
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
            return False
        if cff2:
            top_len = struct.unpack_from(">H", cff, 3)[0]
            if cff[2] + top_len > len(cff):
                return False
            top = cff_dict(cff[cff[2]:cff[2] + top_len])
        else:
            pos = cff[2]
            for _index in range(4):
                parsed = cff_index(pos)
                if parsed is None:
                    return False
                pos, items = parsed
                if _index in (0, 1) and len(items) != 1:
                    return False
                if _index == 1:
                    top = cff_dict(items[0])
        if top is None or 17 not in top \
                or len(top[17]) != 1 \
                or not isinstance(top[17][0], int):
            return False
        if 18 in top and (len(top[18]) != 2 or any(
                not isinstance(v, int) for v in top[18])
                or top[18][0] < 0 or top[18][1] < 0
                or top[18][0] + top[18][1] > len(cff)):
            return False
        charset_span = None
        if not cff2 and 15 in top:
            if len(top[15]) != 1 \
                    or not isinstance(top[15][0], int):
                return False
            charset_at = top[15][0]
            if charset_at > 2:
                if charset_at >= len(cff):
                    return False
                charset_fmt = cff[charset_at]
                if charset_fmt == 0:
                    charset_end = charset_at + 1 \
                        + 2 * (num_glyphs - 1)
                    if charset_end > len(cff):
                        return False
                    charset_span = (charset_at, charset_end)
                elif charset_fmt in (1, 2):
                    covered = 1
                    at = charset_at + 1
                    entry = 3 if charset_fmt == 1 else 4
                    while covered < num_glyphs:
                        if at + entry > len(cff):
                            return False
                        left = cff[at + 2] if charset_fmt == 1 \
                            else struct.unpack_from(
                                ">H", cff, at + 2)[0]
                        covered += left + 1
                        at += entry
                    if covered != num_glyphs:
                        return False
                    charset_span = (charset_at, at)
                else:
                    return False
        parsed = cff_index(top[17][0], wide=cff2)
        if parsed is None or len(parsed[1]) != num_glyphs:
            return False
        # A charset short of num_glyphs entries reads its
        # tail out of the CharStrings INDEX beside it; the
        # two spans may not claim the same bytes.
        if charset_span is not None and \
                charset_span[0] < parsed[0] and \
                top[17][0] < charset_span[1]:
            return False
        outlined_ids = set()
        for gid, raw in enumerate(parsed[1]):
            if not raw:
                return False
            verdict = charstring_draws(raw)
            if verdict is None:
                return False
            if verdict:
                outlined_ids.add(gid)
        if not any(g >= 1 for g in outlined_ids):
            return False
    cmap = table(b"cmap")
    if len(cmap) < 4 or u16(cmap, 0) != 0:
        return False
    num_subtables = u16(cmap, 2)
    if num_subtables == 0 or 4 + 8 * num_subtables > len(cmap):
        return False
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
            return False
        prev_encoding = (platform, encoding)
        if sub_off < 4 + 8 * num_subtables \
                or sub_off + 2 > len(cmap):
            return False
        fmt = u16(cmap, sub_off)
        if fmt not in (0, 2, 4, 6, 8, 10, 12, 13, 14):
            return False
        if fmt == 14:
            if sub_off + 6 > len(cmap):
                return False
            sub_len = u32(cmap, sub_off + 2)
        elif fmt in (8, 10, 12, 13):
            if sub_off + 8 > len(cmap):
                return False
            sub_len = u32(cmap, sub_off + 4)
        else:
            if sub_off + 4 > len(cmap):
                return False
            sub_len = u16(cmap, sub_off + 2)
        if sub_len < 4 or sub_off + sub_len > len(cmap):
            return False
        sub = cmap[sub_off:sub_off + sub_len]
        sub_spans.append((sub_off, sub_off + sub_len))
        # Formats the mapping walk does not read were only
        # length-bounded: a format 6/12 with a nonzero
        # reserved/language field or trailing bytes, a
        # format 0 of the wrong size, or a format 14 whose
        # variation selectors and UVS tables point nowhere
        # counted as encoding evidence beside the real map.
        if fmt == 0 and (sub_len != 262 or u16(sub, 4) != 0):
            return False
        if fmt == 2 and (sub_len < 518 or u16(sub, 4) != 0):
            return False
        if fmt == 6 and (sub_len < 10 or u16(sub, 4) != 0
                         or sub_len != 10 + 2 * u16(sub, 8)
                         or u16(sub, 6) + u16(sub, 8) > 65536):
            return False
        if fmt in (8, 10, 12, 13) and (
                sub_len < 12 or u16(sub, 2) != 0
                or u32(sub, 8) != 0):
            return False
        if fmt == 8 and (sub_len < 8204
                         or sub_len != 8204 + 12 * u32(sub, 8200)):
            return False
        if fmt == 10 and (sub_len < 20
                          or sub_len != 20 + 2 * u32(sub, 16)
                          or u32(sub, 12) + u32(sub, 16)
                          > 0x110000):
            return False
        if fmt in (12, 13) and (sub_len < 16
                                or sub_len
                                != 16 + 12 * u32(sub, 12)):
            return False
        if fmt == 14:
            if sub_len < 10 + 11 * u32(sub, 6):
                return False
            records_end = 10 + 11 * u32(sub, 6)
            prev_selector = -1
            for rec in range(u32(sub, 6)):
                at = 10 + 11 * rec
                selector = int.from_bytes(sub[at:at + 3], "big")
                if not (0xFE00 <= selector <= 0xFE0F
                        or 0xE0100 <= selector <= 0xE01EF) \
                        or selector <= prev_selector:
                    return False
                prev_selector = selector
                for kind, off_at in ((0, at + 3), (1, at + 7)):
                    uvs_off = u32(sub, off_at)
                    if uvs_off == 0:
                        continue
                    if uvs_off < records_end \
                            or uvs_off + 4 > sub_len:
                        return False
                    count = u32(sub, uvs_off)
                    entry = 4 if kind == 0 else 5
                    if uvs_off + 4 + entry * count > sub_len:
                        return False
                    prev_code = -1
                    for k in range(count):
                        at2 = uvs_off + 4 + entry * k
                        code = int.from_bytes(
                            sub[at2:at2 + 3], "big")
                        if code <= prev_code or code > 0x10FFFF:
                            return False
                        if kind == 0:
                            prev_code = code + sub[at2 + 3]
                            if prev_code > 0x10FFFF:
                                return False
                        else:
                            prev_code = code
                            glyph = u16(sub, at2 + 3)
                            if glyph == 0 or glyph >= num_glyphs:
                                return False
        unicode_sub = platform == 0 or (
            platform == 3 and encoding in (1, 10))
        if not unicode_sub:
            continue
        glyphs = []
        if fmt == 4:
            if sub_len < 16 or u16(sub, 6) % 2:
                return False
            seg_count = u16(sub, 6) // 2
            if seg_count == 0 or seg_count > 4096 \
                    or sub_len < 16 + 8 * seg_count:
                return False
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
                return False
            if ends[-1] != 0xFFFF or any(
                    s > e for s, e in zip(starts, ends)) \
                    or any(ends[k] >= starts[k + 1]
                           for k in range(seg_count - 1)):
                return False
            total_codes = 0
            referenced_end = 16 + 8 * seg_count
            for seg in range(seg_count - 1):
                total_codes += ends[seg] - starts[seg] + 1
                if total_codes > 1048576:
                    return False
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
                            return False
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
                return False
        elif fmt == 6:
            if sub_len < 10:
                return False
            count = u16(sub, 8)
            if sub_len < 10 + 2 * count:
                return False
            glyphs = [g for g in struct.unpack_from(
                ">%dH" % count, sub, 10) if g]
            if outlined_ids is not None and \
                    outlined_ids & set(glyphs):
                mapped_outlined = True
        elif fmt in (12, 13):
            if sub_len < 16:
                return False
            groups = u32(sub, 12)
            if sub_len < 16 + 12 * groups:
                return False
            prev_end = -1
            for g in range(groups):
                first, last, glyph = struct.unpack_from(
                    ">III", sub, 16 + 12 * g)
                if first > last or last > 0x10FFFF \
                        or first <= prev_end:
                    return False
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
            return False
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
                return False
    cmap_pos = 0
    for start, end in sorted(
            [(0, 4 + 8 * num_subtables)] + sub_spans):
        if any(cmap[cmap_pos:start]):
            return False
        cmap_pos = max(cmap_pos, end)
    if any(cmap[cmap_pos:]):
        return False
    if mapped and outlined_ids is not None \
            and not mapped_outlined:
        return False
    if not mapped:
        return False
    return base != 0 or checksum(data) == 0xB1B0AFBA


if data[:4] == b"ttcf":
    if len(data) < 12:
        sys.exit(1)
    version, num_fonts = struct.unpack_from(">II", data, 4)
    header_end = 12 + 4 * num_fonts \
        + (12 if version == 0x00020000 else 0)
    if version not in (0x00010000, 0x00020000) \
            or not 1 <= num_fonts <= 64 \
            or header_end > len(data):
        sys.exit(1)
    # Face offsets are distinct, aligned, and past the
    # header (a duplicate offset is one face counted as
    # two; an offset into the header parses the header as
    # a face), and a version-2 DSIG claim must name a
    # signature inside the file or be absent entirely.
    face_offsets = [struct.unpack_from(
        ">I", data, 12 + 4 * i)[0] for i in range(num_fonts)]
    if len(set(face_offsets)) != num_fonts or any(
            off < header_end or off % 4 or off + 12 > len(data)
            for off in face_offsets):
        sys.exit(1)
    if version == 0x00020000:
        dsig_tag, dsig_len, dsig_off = struct.unpack_from(
            ">III", data, 12 + 4 * num_fonts)
        if dsig_tag == 0x44534947:
            if dsig_len < 8 or dsig_off + dsig_len > len(data):
                sys.exit(1)
        elif dsig_tag or dsig_len or dsig_off:
            sys.exit(1)
    ok = all(check_sfnt(off) for off in face_offsets)
else:
    ok = check_sfnt(0)
if not ok:
    sys.exit(1)
if face:
    # Face identity, mirroring bundle-windows-exe.py
    # font_identity_problem: a required filename is a claim
    # (Geist-Regular copied over Geist-Bold, or another
    # family's face renamed, is structurally a font and
    # verified real while that weight rendered as another
    # face). Exit 3, distinct from structure's 1, so callers
    # name bad-font-identity, not bad-font-structure. The
    # name-table PostScript name and OS/2 weight class are
    # the evidence DirectWrite selects by.
    identity = {
        "Geist-Regular.ttf": ("Geist-Regular", 400),
        "Geist-Medium.ttf": ("Geist-Medium", 500),
        "Geist-SemiBold.ttf": ("Geist-SemiBold", 600),
        "Geist-Bold.ttf": ("Geist-Bold", 700),
        "GeistMono-Regular.ttf": ("GeistMono-Regular", 400),
    }
    if face not in identity:
        # An extra face beside the shipped set makes no
        # identity claim; structure above is its whole gate.
        sys.exit(0)
    if data[:4] == b"ttcf" or len(data) < 12:
        sys.exit(3)
    want_ps, want_weight = identity[face]
    num_tables = struct.unpack_from(">H", data, 4)[0]
    if not 1 <= num_tables <= 256 \
            or 12 + 16 * num_tables > len(data):
        sys.exit(3)
    tables = {}
    for i in range(num_tables):
        tag, _sum, table_off, table_len = struct.unpack_from(
            ">4sIII", data, 12 + 16 * i)
        tables[tag] = (table_off, table_len)
    if b"name" not in tables or b"OS/2" not in tables:
        sys.exit(3)
    os2_off, os2_len = tables[b"OS/2"]
    if os2_len < 6 or os2_off + os2_len > len(data) \
            or struct.unpack_from(">H", data, os2_off + 4)[0] \
            != want_weight:
        sys.exit(3)
    # Style bits are the other identity DirectWrite
    # selects by: name/weight edited to Bold on a regular
    # face still carries regular fsSelection/macStyle.
    if os2_len < 64 or b"head" not in tables:
        sys.exit(3)
    fs_selection = struct.unpack_from(
        ">H", data, os2_off + 62)[0]
    head_off, head_len = tables[b"head"]
    if head_len < 46 or head_off + head_len > len(data):
        sys.exit(3)
    mac_style = struct.unpack_from(
        ">H", data, head_off + 44)[0]
    if want_weight >= 700:
        if not fs_selection & 0x20 or fs_selection & 0x40 \
                or not mac_style & 1:
            sys.exit(3)
    elif fs_selection & 0x20 or mac_style & 1:
        sys.exit(3)
    name_off, name_len = tables[b"name"]
    if name_len < 6 or name_off + name_len > len(data):
        sys.exit(3)
    _fmt, count, storage = struct.unpack_from(
        ">HHH", data, name_off)
    if 6 + 12 * count > name_len or storage > name_len:
        sys.exit(3)
    ps_names = []
    unicode_ps = 0
    for i in range(count):
        platform, _enc, _lang, name_id, str_len, str_off = \
            struct.unpack_from(
                ">HHHHHH", data, name_off + 6 + 12 * i)
        if name_id != 6:
            continue
        if str_off > name_len \
                or str_len > name_len - storage - str_off:
            sys.exit(3)
        start = name_off + storage + str_off
        raw = data[start:start + str_len]
        if platform in (0, 3):
            unicode_ps += 1
            try:
                ps_names.append(raw.decode("utf-16-be"))
            except UnicodeDecodeError:
                sys.exit(3)
        elif platform == 1:
            ps_names.append(raw.decode("latin-1"))
        else:
            sys.exit(3)
    # Every PostScript record must agree with the claim: one
    # correct record beside a conflicting one is two
    # identities, and the loader picks, not the gate.
    if not unicode_ps or any(ps != want_ps for ps in ps_names):
        sys.exit(3)
sys.exit(0)
PYEOF_FONT
}

# require_font_structure <path> <label> [face]: a loose
# shipped face; with a required face name, also its identity
# (PostScript name + OS/2 weight), so Geist-Regular copied
# over Geist-Bold is named, not verified as the shipped set.
require_font_structure() {
  [ -f "$1" ] || return 0
  local size font_status
  size=$(size_of "$1")
  case "$size" in
    ''|*[!0-9]*) return 0 ;; # unreadable already named
  esac
  font_structure_ok "$1" 0 "$size" "${3-}"
  font_status=$?
  case "$font_status" in
    0) ;;
    3) problems="$problems bad-font-identity:$2" ;;
    *) problems="$problems bad-font-structure:$2" ;;
  esac
}

# logic_exports_ok <path> <offset> <length>: the PE slice is
# the exact logic module, mirroring bundle-windows-exe.py
# check_logic_exports. PE structure alone counted any
# DLL-characteristic image as koko_logic.dll: the host
# resolves the exact_logic_* exports by name with
# GetProcAddress and refuses a dll without them (another
# cdylib renamed, or this one truncated in its export
# section), so the export directory -- names sorted for the
# binary search, ordinals inside the function table, each
# required name landing on code in an executable section,
# not a forwarder string -- is the identity evidence.
# python3 stdlib only; a missing python3 fails closed.
logic_exports_ok() {
  python3 - "$1" "$2" "$3" <<'PYEOF_EXPORTS'
import struct
import sys

path, offset, length = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
try:
    with open(path, "rb") as fh:
        fh.seek(offset)
        data = fh.read(length)
except OSError:
    sys.exit(1)
if len(data) != length:
    sys.exit(1)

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


sys.exit(0 if logic_exports_problem(data) is None else 1)
PYEOF_EXPORTS
}

# logic_symbols_ok <path> <elf|macho>: the ELF/Mach-O logic
# module identity, mirroring logic_exports_ok for PE. ELF/
# Mach-O structure alone counted any loadable library
# renamed libkoko_logic.so/.dylib -- another cdylib, or this
# one with its dynamic symbols stripped -- as the module a
# Linux/macOS host dlopens and resolves exact_logic_* from.
# The tables the loader walks are the evidence (ELF
# PT_DYNAMIC symtab + hash tables, Mach-O export trie and/or
# symtab external-defined range), each required name a
# defined function in executable memory, not an undefined
# import, a data object, a hidden/private entry, or a
# reexport of another image's symbol. python3 stdlib only;
# a missing python3 fails closed.
logic_symbols_ok() {
  python3 - "$1" "$2" <<'PYEOF_SYMBOLS'
import struct
import sys

REQUIRED = (
    b"exact_logic_abi",
    b"exact_logic_alloc",
    b"exact_logic_call",
    b"exact_logic_create",
    b"exact_logic_dealloc",
    b"exact_logic_destroy",
    b"exact_logic_output",
    b"exact_logic_output_len",
)


def elf_problem(data):
    """None when the ELF dynamic symbol table exports every
    exact_logic_* function the host resolves with dlsym, else
    why not. Structure alone counted any loadable .so renamed
    libkoko_logic.so -- another cdylib, or this one with its
    dynamic symbols stripped/zeroed -- as the logic module.
    The tables dlsym actually walks are the evidence: the
    PT_DYNAMIC symtab/strtab, the hash table(s) lookup goes
    through (a stamped symtab the hash cannot reach resolves
    nothing), and each required name a defined, default-or-
    protected-visibility global/weak function in an executable
    PT_LOAD's file bytes, not an undefined import, a data
    object, or a hidden symbol."""
    if len(data) < 64 or data[:4] != b"\x7fELF":
        return "no ELF header"
    ei_class, ei_data = data[4], data[5]
    if ei_class not in (1, 2) or ei_data not in (1, 2):
        return "bad ELF class/encoding"
    en = "<" if ei_data == 1 else ">"
    is64 = ei_class == 2
    e_type = struct.unpack_from(en + "H", data, 16)[0]
    if e_type != 3:  # ET_DYN: an EXEC cannot be dlopened
        return "not a shared object"
    if is64:
        phoff = struct.unpack_from(en + "Q", data, 32)[0]
        ehsize, phentsize, phnum = struct.unpack_from(
            en + "HHH", data, 52)
        want_phentsize = 56
    else:
        phoff = struct.unpack_from(en + "I", data, 28)[0]
        ehsize, phentsize, phnum = struct.unpack_from(
            en + "HHH", data, 40)
        want_phentsize = 32
    if phentsize != want_phentsize or phnum < 1 or phnum > 4096 \
            or phoff < ehsize \
            or phoff + phnum * phentsize > len(data):
        return "program headers outside file"
    loads = []  # (offset, vaddr, filesz, flags)
    dynamic = None
    for i in range(phnum):
        at = phoff + i * phentsize
        if is64:
            p_type, p_flags, p_off, p_va, _pa, p_fsz, _msz, _al = \
                struct.unpack_from(en + "IIQQQQQQ", data, at)
        else:
            p_type, p_off, p_va, _pa, p_fsz, _msz, p_flags, _al = \
                struct.unpack_from(en + "IIIIIIII", data, at)
        if p_type == 1:  # PT_LOAD
            if p_off + p_fsz > len(data):
                return "load segment outside file"
            loads.append((p_off, p_va, p_fsz, p_flags))
        elif p_type == 2:  # PT_DYNAMIC
            dynamic = (p_off, p_fsz)
    if not loads:
        return "no load segment"
    if dynamic is None:
        return "no dynamic segment"

    def va_off(va, length):
        # The PT_LOAD whose file bytes hold the virtual range
        # is the mapping the loader uses; a range past filesz
        # is zero-fill, not a table.
        for p_off, p_va, p_fsz, _flags in loads:
            if p_va <= va and va + length <= p_va + p_fsz:
                off = p_off + (va - p_va)
                if off + length <= len(data):
                    return off
                return None
        return None

    dyn_off, dyn_fsz = dynamic
    ent = 16 if is64 else 8
    if dyn_fsz < ent or dyn_fsz % ent \
            or dyn_off + dyn_fsz > len(data):
        return "dynamic segment outside file"
    tags = {}
    for at in range(dyn_off, dyn_off + dyn_fsz, ent):
        if is64:
            tag, val = struct.unpack_from(en + "qQ", data, at)
        else:
            tag, val = struct.unpack_from(en + "iI", data, at)
        if tag == 0:  # DT_NULL
            break
        tags.setdefault(tag, val)
    else:
        return "dynamic segment has no terminator"
    # DT_SYMTAB/DT_STRTAB/DT_STRSZ: without them dlsym has
    # no names to resolve at all.
    if not {5, 6, 10} <= tags.keys():
        return "no dynamic symbol/string table"
    syment = 24 if is64 else 16
    if tags.get(11, syment) != syment:  # DT_SYMENT
        return "bad dynamic symbol entry size"
    strsz = tags[10]
    if strsz < 2 or strsz > len(data):
        return "dynamic string table outside file"
    str_off = va_off(tags[5], strsz)
    if str_off is None:
        return "dynamic string table outside file"
    strtab = data[str_off:str_off + strsz]
    if strtab[0] != 0:
        return "dynamic string table has no empty first string"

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

    # Symbol count and lookup reachability come from the hash
    # table(s): dlsym finds a name only through them, so a
    # symtab entry no hash chain reaches is not an export.
    # At least one table must exist and bound the symtab.
    counts = []
    gnu = None
    if 0x6FFFFEF5 in tags:  # DT_GNU_HASH
        at = va_off(tags[0x6FFFFEF5], 16)
        if at is None:
            return "gnu hash table outside file"
        nbuckets, symoffset, bloom_size, bloom_shift = \
            struct.unpack_from(en + "IIII", data, at)
        word = 8 if is64 else 4
        if nbuckets < 1 or nbuckets > 0x100000 \
                or bloom_size < 1 or bloom_size > 0x100000 \
                or symoffset < 1:
            return "bad gnu hash header"
        bloom_at = at + 16
        buckets_at = bloom_at + bloom_size * word
        chain_at = buckets_at + nbuckets * 4
        if chain_at > len(data):
            return "gnu hash table outside file"
        buckets = struct.unpack_from(
            en + "%dI" % nbuckets, data, buckets_at)
        top = max(buckets)
        if top < symoffset:
            return "gnu hash table names no symbols"
        count = top
        while True:
            idx = count - symoffset
            if chain_at + 4 * (idx + 1) > len(data) \
                    or count > 0x1000000:
                return "gnu hash chain outside file"
            val = struct.unpack_from(
                en + "I", data, chain_at + 4 * idx)[0]
            count += 1
            if val & 1:
                break
        counts.append(count)
        gnu = (nbuckets, symoffset, bloom_size, bloom_shift,
               bloom_at, buckets, chain_at)
    sysv = None
    if 4 in tags:  # DT_HASH
        at = va_off(tags[4], 8)
        if at is None:
            return "hash table outside file"
        nbucket, nchain = struct.unpack_from(en + "II", data, at)
        if nbucket < 1 or nbucket > 0x100000 or nchain < 1 \
                or at + 8 + 4 * (nbucket + nchain) > len(data):
            return "hash table outside file"
        counts.append(nchain)
        sysv = (nbucket, nchain, at)
    if not counts:
        return "no dynamic hash table"
    if len(set(counts)) != 1:
        return "dynamic hash tables disagree on symbol count"
    count = counts[0]
    sym_off = va_off(tags[6], count * syment)
    if sym_off is None:
        return "dynamic symbol table outside file"

    def sym_name(idx):
        at = sym_off + idx * syment
        st_name = struct.unpack_from(en + "I", data, at)[0]
        if st_name >= strsz:
            return None
        end = strtab.find(b"\0", st_name)
        if end <= st_name:
            return None
        return strtab[st_name:end]

    defined = {}
    for idx in range(count):
        name = sym_name(idx)
        if name is None or name not in REQUIRED:
            continue
        at = sym_off + idx * syment
        if is64:
            _n, info, other, shndx, value, _size = \
                struct.unpack_from(en + "IBBHQQ", data, at)
        else:
            _n, value, _size, info, other, shndx = \
                struct.unpack_from(en + "IIIBBH", data, at)
        if shndx == 0:  # undefined import, not this module's
            continue
        defined.setdefault(name, []).append(
            (idx, info, other, shndx, value))

    def in_exec_load(value):
        return any(flags & 1 and p_va <= value < p_va + p_fsz
                   for _off, p_va, p_fsz, flags in loads)

    for name in REQUIRED:
        entries = defined.get(name, [])
        if len(entries) != 1:
            return "missing dynamic symbol %s" % name.decode()
        idx, info, other, shndx, value = entries[0]
        bind, typ = info >> 4, info & 0xF
        if bind not in (1, 2):  # GLOBAL / WEAK
            return "dynamic symbol %s is not global" % name.decode()
        if typ not in (2, 10):  # FUNC / GNU_IFUNC
            return "dynamic symbol %s is not a function" \
                % name.decode()
        if other & 3 not in (0, 3):  # DEFAULT / PROTECTED
            return "dynamic symbol %s is hidden" % name.decode()
        if shndx >= 0xFF00:  # ABS/COMMON/reserved, not code here
            return "dynamic symbol %s is not defined here" \
                % name.decode()
        if not in_exec_load(value):
            return "dynamic symbol %s not in executable load" \
                % name.decode()
        # Reachable through every hash table present: glibc
        # walks .gnu.hash, musl the SysV table; a name only
        # one of them reaches does not resolve everywhere.
        if gnu is not None:
            nbuckets, symoffset, bloom_size, bloom_shift, \
                bloom_at, buckets, chain_at = gnu
            h = gnu_hash(name)
            wordbits = 64 if is64 else 32
            bloom = struct.unpack_from(
                en + ("Q" if is64 else "I"), data,
                bloom_at + ((h // wordbits) % bloom_size)
                * (wordbits // 8))[0]
            if not (bloom >> (h % wordbits)) & 1 \
                    or not (bloom >> ((h >> bloom_shift)
                                      % wordbits)) & 1:
                return "dynamic symbol %s not in gnu hash" \
                    % name.decode()
            start = buckets[h % nbuckets]
            found = False
            i = start
            while start >= symoffset and i < count:
                val = struct.unpack_from(
                    en + "I", data,
                    chain_at + 4 * (i - symoffset))[0]
                if (val | 1) == (h | 1) and sym_name(i) == name:
                    found = True
                    break
                if val & 1:
                    break
                i += 1
            if not found:
                return "dynamic symbol %s not in gnu hash" \
                    % name.decode()
        if sysv is not None:
            nbucket, _nchain, at = sysv
            buckets_at = at + 8
            chain_at = buckets_at + 4 * nbucket
            i = struct.unpack_from(
                en + "I", data,
                buckets_at + 4 * (elf_hash(name) % nbucket))[0]
            found = False
            steps = 0
            while i != 0 and i < count and steps <= count:
                if sym_name(i) == name:
                    found = True
                    break
                i = struct.unpack_from(
                    en + "I", data, chain_at + 4 * i)[0]
                steps += 1
            if not found:
                return "dynamic symbol %s not in hash table" \
                    % name.decode()
    return None


def _uleb(data, pos, end):
    result = 0
    shift = 0
    while pos < end and shift < 64:
        byte = data[pos]
        pos += 1
        result |= (byte & 0x7F) << shift
        if not byte & 0x80:
            return result, pos
        shift += 7
    return None, pos


def _trie_exports(data, off, size):
    """{name: (flags, address)} from a dyld export trie, or
    None when the trie does not parse inside its range."""
    end = off + size
    if off < 0 or size < 1 or end > len(data):
        return None
    exports = {}
    stack = [(off, b"")]
    visited = 0
    while stack:
        pos, prefix = stack.pop()
        visited += 1
        if visited > 0x100000 or pos < off or pos >= end:
            return None
        term_size, pos = _uleb(data, pos, end)
        if term_size is None or pos + term_size > end:
            return None
        if term_size:
            flags, p = _uleb(data, pos, pos + term_size)
            if flags is None:
                return None
            if flags & 0x2:  # REEXPORT: another image's symbol
                exports[prefix] = (flags, 0)
            else:
                addr, p = _uleb(data, p, pos + term_size)
                if addr is None:
                    return None
                exports[prefix] = (flags, addr)
            pos += term_size
        if pos >= end:
            return None
        children = data[pos]
        pos += 1
        for _ in range(children):
            label_end = data.find(b"\0", pos, end)
            if label_end < 0:
                return None
            label = data[pos:label_end]
            node, pos = _uleb(data, label_end + 1, end)
            if node is None or node >= size:
                return None
            stack.append((off + node, prefix + label))
    return exports


def _macho_thin_problem(data, base, size):
    """None when one thin 64-bit Mach-O slice exports every
    _exact_logic_* function dyld resolves, else why not."""
    if size < 32 or base + size > len(data):
        return "slice outside file"
    magic = data[base:base + 4]
    if magic == b"\xcf\xfa\xed\xfe":
        en = "<"
    elif magic == b"\xfe\xed\xfa\xcf":
        en = ">"
    else:
        return "no Mach-O header"
    _magic, _cpu, _sub, filetype, ncmds, sizeofcmds = \
        struct.unpack_from(en + "IIIIII", data, base)
    if filetype not in (6, 8):  # DYLIB / BUNDLE, not EXECUTE
        return "not a dylib"
    if ncmds < 1 or ncmds > 4096 or 32 + sizeofcmds > size:
        return "load commands outside file"
    segments = []  # (vmaddr, vmsize, fileoff, filesize, initprot)
    sections = []  # (addr, size, flags, segment index)
    symtab = None
    dysymtab = None
    trie = None
    pos = base + 32
    end = pos + sizeofcmds
    for _ in range(ncmds):
        if pos + 8 > end:
            return "load commands outside file"
        cmd, cmdsize = struct.unpack_from(en + "II", data, pos)
        if cmdsize < 8 or cmdsize % 8 or pos + cmdsize > end:
            return "bad load command"
        raw = cmd & 0x7FFFFFFF
        if raw == 0x19:  # LC_SEGMENT_64
            if cmdsize < 72:
                return "bad segment command"
            _c, _s, _name, vmaddr, vmsize, fileoff, filesize, \
                _maxprot, initprot, nsects, _flags = \
                struct.unpack_from(en + "II16sQQQQiiII", data, pos)
            if cmdsize < 72 + nsects * 80:
                return "segment sections outside command"
            if filesize and fileoff + filesize > size:
                return "segment outside file"
            segments.append(
                (vmaddr, vmsize, fileoff, filesize, initprot))
            for j in range(nsects):
                at = pos + 72 + j * 80
                _sn, _sg, addr, ssize, _off, _al, _ro, _nrel, \
                    sflags = struct.unpack_from(
                        en + "16s16sQQIIIII", data, at)
                sections.append(
                    (addr, ssize, sflags, len(segments) - 1))
        elif raw == 0x2:  # LC_SYMTAB
            if cmdsize < 24:
                return "bad symtab command"
            symtab = struct.unpack_from(en + "IIII", data, pos + 8)
        elif raw == 0xB:  # LC_DYSYMTAB
            if cmdsize < 80:
                return "bad dysymtab command"
            fields = struct.unpack_from(en + "18I", data, pos + 8)
            dysymtab = (fields[2], fields[3])  # iextdef, nextdef
        elif raw == 0x33:  # LC_DYLD_EXPORTS_TRIE
            if cmdsize < 16:
                return "bad exports trie command"
            trie = struct.unpack_from(en + "II", data, pos + 8)
        elif raw == 0x22:  # LC_DYLD_INFO(_ONLY): export range
            if cmdsize < 48:
                return "bad dyld info command"
            exp_off, exp_size = struct.unpack_from(
                en + "II", data, pos + 40)
            if exp_size:
                trie = (exp_off, exp_size)
        pos += cmdsize
    if pos != end:
        return "load commands do not sum to sizeofcmds"
    if not segments:
        return "no segment"

    def in_exec_segment(addr):
        return any(initprot & 4 and vmaddr <= addr
                   < vmaddr + max(vmsize, filesize)
                   for vmaddr, vmsize, _fo, filesize, initprot
                   in segments)

    # dyld resolves through the export trie when one is
    # present, else the symtab's external defined range. A
    # table that is present but does not carry the symbols
    # is evidence against the image, not a table to skip:
    # a stamped symtab beside a trie without the names (or
    # the reverse) is not the module dyld loads.
    if trie is None and symtab is None:
        return "no symbol table or export trie"
    if trie is not None:
        exports = _trie_exports(data, base + trie[0], trie[1]) \
            if trie[0] + trie[1] <= size else None
        if exports is None:
            return "export trie outside file"
        for name in REQUIRED:
            got = exports.get(b"_" + name)
            if got is None:
                return "missing export %s" % name.decode()
            flags, addr = got
            if flags & 0x2:
                return "export %s is a reexport" % name.decode()
            if not addr or not in_exec_segment(addr):
                return "export %s not in executable segment" \
                    % name.decode()
    if symtab is not None:
        symoff, nsyms, stroff, strsize = symtab
        if nsyms < 1 or nsyms > 0x1000000 \
                or symoff + nsyms * 16 > size \
                or stroff + strsize > size or strsize < 2:
            return "symbol table outside file"
        strtab = data[base + stroff:base + stroff + strsize]
        found = {}
        for idx in range(nsyms):
            at = base + symoff + idx * 16
            n_strx, n_type, n_sect, _desc, n_value = \
                struct.unpack_from(en + "IBBH Q".replace(" ", ""),
                                   data, at)
            if n_strx >= strsize:
                continue
            name_end = strtab.find(b"\0", n_strx)
            if name_end <= n_strx:
                continue
            name = strtab[n_strx:name_end]
            if name[1:] in REQUIRED and name[:1] == b"_":
                found.setdefault(name[1:], []).append(
                    (idx, n_type, n_sect, n_value))
        for name in REQUIRED:
            entries = found.get(name, [])
            ok = False
            for idx, n_type, n_sect, n_value in entries:
                # Defined external in a section: N_EXT set,
                # N_PEXT clear, type N_SECT. An undefined
                # import or a private/local entry of the same
                # name is not this module's export.
                if not n_type & 0x01 or n_type & 0x10 \
                        or n_type & 0x0E != 0x0E:
                    continue
                if dysymtab is not None and not (
                        dysymtab[0] <= idx
                        < dysymtab[0] + dysymtab[1]):
                    continue
                if n_sect < 1 or n_sect > len(sections):
                    continue
                addr, ssize, sflags, seg_idx = sections[n_sect - 1]
                if not sflags & 0x80000400:  # instruction attrs
                    continue
                if not segments[seg_idx][4] & 4:  # VM_PROT_EXECUTE
                    continue
                if not addr <= n_value < addr + ssize:
                    continue
                ok = True
            if not ok:
                return "missing defined symbol %s" % name.decode()
    return None


def macho_problem(data):
    """None when every slice of the (possibly fat) Mach-O
    exports the exact_logic_* functions. Structure alone
    counted any loadable dylib renamed libkoko_logic.dylib
    as the logic module."""
    if len(data) < 4:
        return "no Mach-O header"
    magic = data[:4]
    if magic in (b"\xcf\xfa\xed\xfe", b"\xfe\xed\xfa\xcf"):
        return _macho_thin_problem(data, 0, len(data))
    if magic in (b"\xca\xfe\xba\xbe", b"\xbe\xba\xfe\xca"):
        en = ">" if magic == b"\xca\xfe\xba\xbe" else "<"
        if len(data) < 8:
            return "bad fat header"
        nfat = struct.unpack_from(en + "I", data, 4)[0]
        if nfat < 1 or nfat > 16 or 8 + nfat * 20 > len(data):
            return "bad fat header"
        for i in range(nfat):
            _cpu, _sub, off, sz, _align = struct.unpack_from(
                en + "IIIII", data, 8 + i * 20)
            problem = _macho_thin_problem(data, off, sz)
            if problem:
                return problem
        return None
    return "no Mach-O header"


path, kind = sys.argv[1], sys.argv[2]
try:
    with open(path, "rb") as fh:
        blob = fh.read()
except OSError:
    sys.exit(1)
problem = elf_problem(blob) if kind == "elf" \
    else macho_problem(blob)
sys.exit(0 if problem is None else 1)
PYEOF_SYMBOLS
}

# installer_ok <path>: koko-setup.exe is Koko's Inno Setup
# installer, not any padded exe carrying the SetupID string
# in its section padding and not another app's real Inno
# installer renamed. Exit 1 = not an Inno installer with a
# payload overlay, 3 = Inno installer but not Koko's (see
# the version-resource evidence in the python below).
# python3 stdlib only; a missing python3 fails closed as 1.
installer_ok() {
  python3 - "$1" <<'PYEOF_INSTALLER'
import re
import struct
import sys

path = sys.argv[1]
try:
    with open(path, "rb") as fh:
        data = fh.read()
except OSError:
    sys.exit(1)

# Exit 1: not an Inno Setup installer carrying a payload.
# Exit 3: an Inno installer, but not Koko's (another app's
# installer renamed koko-setup.exe). A substring search for
# the SetupID alone counted both: the marker stamped into a
# padded host exe's section padding, and any real Inno
# installer for anything else, verified as the installer a
# tester double-clicks. The evidence a real koko-setup.exe
# (packaging/windows/koko.iss) carries: the SetupID as its
# 64-byte NUL-padded field in the appended setup data past
# the PE sections, an overlay big enough to be the
# compressed single-file build it wraps, and the version
# resource Inno writes from the .iss -- its own Comments
# line and VersionInfoDescription naming Koko -- inside
# .rsrc, where Explorer/SmartScreen read it.
if len(data) < 64 or not data.startswith(b"MZ"):
    sys.exit(1)
(off,) = struct.unpack_from("<I", data, 60)
if off < 64 or off + 24 > len(data) \
        or data[off:off + 4] != b"PE\0\0":
    sys.exit(1)
sections = struct.unpack_from("<H", data, off + 6)[0]
(opt_size,) = struct.unpack_from("<H", data, off + 20)
table = off + 24 + opt_size
if not 1 <= sections <= 96 or table + sections * 40 > len(data):
    sys.exit(1)
overlay_at = 0
rsrc = b""
raw_ranges = []
va_ranges = []
for i in range(sections):
    at = table + i * 40
    name = data[at:at + 8].split(b"\0")[0]
    vsize, va, raw_size, raw_ptr = struct.unpack_from(
        "<IIII", data, at + 8)
    # Every section is mapped (see the verifier's PE gate):
    # a sibling section over the headers, or raw/virtual
    # ranges overlapping, is not the installer Inno wrote
    # however real the SetupID overlay behind it looks.
    span = max(vsize, raw_size)
    if raw_size:
        if raw_ptr < table + sections * 40 \
                or raw_ptr + raw_size > len(data):
            sys.exit(1)
        if any(raw_ptr < end and start < raw_ptr + raw_size
               for start, end in raw_ranges):
            sys.exit(1)
        raw_ranges.append((raw_ptr, raw_ptr + raw_size))
        overlay_at = max(overlay_at, raw_ptr + raw_size)
        if name == b".rsrc":
            rsrc = data[raw_ptr:raw_ptr + raw_size]
    if span:
        if va == 0 or va + span > 0x100000000:
            sys.exit(1)
        if any(va < end and start < va + span
               for start, end in va_ranges):
            sys.exit(1)
        va_ranges.append((va, va + span))
# The installer wraps the whole single-file koko.exe
# (lzma2/ultra64 solid, packaging/windows/koko.iss); the
# appended setup data is megabytes, not a marker in the
# padding of a 1 MiB padded exe. Floor at the exe floor.
if len(data) - overlay_at < 1048576:
    sys.exit(1)
setup_id = None
for match in re.finditer(
        rb"Inno Setup Setup Data \((\d+)\.(\d+)\.(\d+)\)",
        data[overlay_at:]):
    start = overlay_at + match.start()
    field = data[start:start + 64]
    # TSetupID is a 64-byte field: the text, then NUL
    # padding to the full width, in the appended data.
    if len(field) == 64 \
            and field[len(match.group()):] == \
            b"\0" * (64 - len(match.group())) \
            and int(match.group(1)) >= 6:
        setup_id = match
        break
if setup_id is None:
    sys.exit(1)
if "This installation was built with Inno Setup." \
        .encode("utf-16le") not in rsrc:
    sys.exit(1)
if "Koko for Windows (unsigned dev build)" \
        .encode("utf-16le") not in rsrc:
    sys.exit(3)
sys.exit(0)
PYEOF_INSTALLER
}

# require_nonblank <path> <label>: a log/README of one newline is
# no evidence anything ran; size >= 1 counted it as a companion.
require_nonblank() {
  if [ ! -f "$1" ]; then
    problems="$problems missing:$2"
  elif ! grep -aq '[^[:space:]]' "$1" 2>/dev/null; then
    problems="$problems blank:$2"
  fi
}

# Little-endian field readers over a hex string.
hex_u16le() { # <hex> <byte-offset>
  local h=$1 o=$(($2 * 2))
  printf '%d' $((16#${h:o+2:2}${h:o:2}))
}
hex_u32le() { # <hex> <byte-offset>
  local h=$1 o=$(($2 * 2))
  printf '%d' $((16#${h:o+6:2}${h:o+4:2}${h:o+2:2}${h:o:2}))
}

hex_u64le() { # <hex> <byte-offset>: -1 past 2^47 (no user image)
  local h=$1 o=$(($2 * 2)) hi
  hi=$(hex_u32le "$h" $(($2 + 4)))
  if [ "$hi" -gt 32767 ]; then
    printf '%d' -1
  else
    printf '%d' $((hi * 4294967296 + $(hex_u32le "$h" "$2")))
  fi
}

# pe_at_ok <path> <offset> <length>: structural PE check over a
# byte range -- the whole file for loose exes/dlls, the entry
# range for the dll inside a bundle (MZ alone there counted a
# padded stub as the logic module while the loose dll beside it
# was PE-checked). MZ + a PE\0\0 signature padded to the size
# floor is the same stub with four more bytes. A real PE also
# carries a COFF header (known machine, at least one section),
# an optional header with PE32/PE32+ magic, a section table
# inside the range, and section raw data inside the range.
# Sets $pe_reason on failure.
pe_reason=""
pe_machine=""
pe_at_ok() { # <path> <offset> <length> [exe|dll]
  local path=$1 base=$2 size=$3 kind=${4:-} off_hex off sig coff machine sections
  local opt_size opt_magic table_start table_end i sec raw_size raw_ptr
  local characteristics entry_hex entry_rva have_raw=0 entry_ok=0
  local vsize va sec_chars span subsystem_hex subsystem
  local opt_hex opt_read dirs_at num_dirs image_base
  local section_align file_align win32_version size_of_image
  local size_of_headers stack_reserve stack_commit heap_reserve
  local heap_commit loader_flags headers_mapped mapped image_end
  local min_raw sec_ranges dir_i dir_rva dir_size dir_ok rest
  local cert_hex cert_len
  pe_reason=""
  pe_machine=""
  off_hex=$(dd if="$path" bs=1 skip=$((base + 60)) count=4 2>/dev/null |
    od -An -tx1 | tr -d ' \n')
  if [ "${#off_hex}" -ne 8 ]; then
    pe_reason=no-dos-header; return 1
  fi
  off=$((16#${off_hex:6:2}${off_hex:4:2}${off_hex:2:2}${off_hex:0:2}))
  sig=$(dd if="$path" bs=1 skip=$((base + off)) count=4 2>/dev/null |
    od -An -tx1 | tr -d ' \n')
  if [ "$off" -lt 64 ] || [ $((off % 4)) -ne 0 ] || [ $((off + 24)) -gt "$size" ] ||
     [ "$sig" != 50450000 ]; then
    pe_reason=no-pe-signature; return 1
  fi
  coff=$(dd if="$path" bs=1 skip=$((base + off + 4)) count=20 2>/dev/null |
    od -An -tx1 | tr -d ' \n')
  if [ "${#coff}" -ne 40 ]; then
    pe_reason=no-coff-header; return 1
  fi
  machine=$(hex_u16le "$coff" 0)
  pe_machine=$machine
  sections=$(hex_u16le "$coff" 2)
  opt_size=$(hex_u16le "$coff" 16)
  if [ "$machine" -eq 0 ] || [ "$sections" -lt 1 ] ||
     [ "$sections" -gt 96 ] || [ "$opt_size" -lt 2 ]; then
    pe_reason=bad-coff-header; return 1
  fi
  # IMAGE_FILE_DLL (0x2000): an exe image wearing a .dll name
  # (or a dll image as an .exe) is structurally a PE the
  # loader refuses; name alone must not count it as the kind
  # it claims. Kind comes from the caller/extension.
  # IMAGE_FILE_EXECUTABLE_IMAGE (0x0002) likewise: without it
  # the file claims not to be a runnable image at all.
  characteristics=$(hex_u16le "$coff" 18)
  if [ $((characteristics & 2)) -eq 0 ]; then
    pe_reason=missing-executable-characteristic; return 1
  fi
  case "$kind" in
    dll)
      [ $((characteristics & 8192)) -ne 0 ] ||
        { pe_reason=missing-dll-characteristic; return 1; } ;;
    exe)
      [ $((characteristics & 8192)) -eq 0 ] ||
        { pe_reason=dll-characteristic-on-exe; return 1; } ;;
  esac
  opt_magic=$(dd if="$path" bs=1 skip=$((base + off + 24)) count=2 \
    2>/dev/null | od -An -tx1 | tr -d ' \n')
  # PE32 / PE32+ only: a ROM optional header (0x107) is not a
  # Win32 image the loader runs, and an optional header too
  # short for the standard+Windows fields (96/112 bytes) has
  # no entry point, image base or subsystem to load with.
  # The magic must match the machine width: an AMD64 header
  # over a PE32 optional header (or I386 over PE32+) is
  # refused as an invalid image however real each half looks.
  case "$opt_magic" in
    0b01)
      [ "$opt_size" -ge 96 ] ||
        { pe_reason=truncated-optional-header; return 1; }
      case "$machine" in
        332|448|452|496|20530|25138) ;; # I386 ARM ARMNT PPC RV32 LA32
        *) pe_reason=machine-optional-header-mismatch; return 1 ;;
      esac ;;
    0b02)
      [ "$opt_size" -ge 112 ] ||
        { pe_reason=truncated-optional-header; return 1; }
      case "$machine" in
        34404|43620|42561|42574|512|20580|20776|25188) ;;
        *) pe_reason=machine-optional-header-mismatch; return 1 ;;
      esac ;;
    *) pe_reason=bad-optional-header; return 1 ;;
  esac
  entry_hex=$(dd if="$path" bs=1 skip=$((base + off + 40)) count=4 \
    2>/dev/null | od -An -tx1 | tr -d ' \n')
  if [ "${#entry_hex}" -ne 8 ]; then
    pe_reason=truncated-optional-header; return 1
  fi
  entry_rva=$(hex_u32le "$entry_hex" 0)
  # Subsystem (optional header +68 in both PE32 and PE32+):
  # a native (1), WinCE (9) or EFI (10-13) image is
  # structurally a PE the Windows loader refuses as a Win32
  # app; only GUI (2) and console (3) run on the tester's
  # machine, however real the sections look.
  subsystem_hex=$(dd if="$path" bs=1 skip=$((base + off + 92)) count=2 \
    2>/dev/null | od -An -tx1 | tr -d ' \n')
  if [ "${#subsystem_hex}" -ne 4 ]; then
    pe_reason=truncated-optional-header; return 1
  fi
  subsystem=$(hex_u16le "$subsystem_hex" 0)
  case "$subsystem" in
    2|3) ;;
    *) pe_reason=bad-subsystem; return 1 ;;
  esac
  table_start=$((off + 24 + opt_size))
  table_end=$((table_start + sections * 40))
  if [ "$table_end" -gt "$size" ]; then
    pe_reason=section-table-outside-file; return 1
  fi

  # The rest of the optional header is the loader's map:
  # image base, alignments, image/header sizes, stack/heap
  # and the data directories were never read, so an image
  # whose sections look real but whose map is nonsense
  # (zero/non-power alignments, SizeOfImage smaller than
  # the sections it must hold, headers claiming section
  # bytes, commit over reserve, a directory table running
  # into the section table, import/TLS/reloc directories
  # pointing past EOF or into BSS) passed beside one good
  # .text while the loader refuses it.
  opt_read=$opt_size
  [ "$opt_read" -gt 240 ] && opt_read=240
  opt_hex=$(dd if="$path" bs=1 \
    skip=$((base + off + 24)) count="$opt_read" 2>/dev/null |
    od -v -An -tx1 | tr -d ' \n')
  if [ "${#opt_hex}" -ne $((opt_read * 2)) ]; then
    pe_reason=truncated-optional-header; return 1
  fi
  if [ "$opt_magic" = 0b02 ]; then
    dirs_at=112
    image_base=$(hex_u64le "$opt_hex" 24)
    stack_reserve=$(hex_u64le "$opt_hex" 72)
    stack_commit=$(hex_u64le "$opt_hex" 80)
    heap_reserve=$(hex_u64le "$opt_hex" 88)
    heap_commit=$(hex_u64le "$opt_hex" 96)
    loader_flags=$(hex_u32le "$opt_hex" 104)
  else
    dirs_at=96
    image_base=$(hex_u32le "$opt_hex" 28)
    stack_reserve=$(hex_u32le "$opt_hex" 72)
    stack_commit=$(hex_u32le "$opt_hex" 76)
    heap_reserve=$(hex_u32le "$opt_hex" 80)
    heap_commit=$(hex_u32le "$opt_hex" 84)
    loader_flags=$(hex_u32le "$opt_hex" 88)
  fi
  num_dirs=$(hex_u32le "$opt_hex" $((dirs_at - 4)))
  if [ "$num_dirs" -gt 16 ] ||
     [ "$opt_size" -lt $((dirs_at + 8 * num_dirs)) ]; then
    pe_reason=bad-data-directory-count; return 1
  fi
  section_align=$(hex_u32le "$opt_hex" 32)
  file_align=$(hex_u32le "$opt_hex" 36)
  win32_version=$(hex_u32le "$opt_hex" 48)
  size_of_image=$(hex_u32le "$opt_hex" 56)
  size_of_headers=$(hex_u32le "$opt_hex" 60)
  if [ "$image_base" -le 0 ] ||
     [ $((image_base % 65536)) -ne 0 ]; then
    pe_reason=bad-image-base; return 1
  fi
  if [ "$file_align" -lt 512 ] || [ "$file_align" -gt 65536 ] ||
     [ $((file_align & (file_align - 1))) -ne 0 ] ||
     [ "$section_align" -le 0 ] ||
     [ $((section_align & (section_align - 1))) -ne 0 ] ||
     [ "$section_align" -lt "$file_align" ] ||
     { [ "$section_align" -lt 4096 ] &&
       [ "$section_align" -ne "$file_align" ]; }; then
    pe_reason=bad-alignment; return 1
  fi
  if [ "$win32_version" -ne 0 ] || [ "$loader_flags" -ne 0 ]; then
    pe_reason=reserved-optional-field; return 1
  fi
  if [ "$size_of_headers" -lt "$table_end" ] ||
     [ $((size_of_headers % file_align)) -ne 0 ] ||
     [ "$size_of_headers" -gt "$size" ]; then
    pe_reason=bad-size-of-headers; return 1
  fi
  headers_mapped=$(( (size_of_headers + section_align - 1) /
    section_align * section_align ))
  if [ $((size_of_image % section_align)) -ne 0 ] ||
     [ "$size_of_image" -lt "$headers_mapped" ]; then
    pe_reason=bad-size-of-image; return 1
  fi
  if [ "$stack_reserve" -le 0 ] || [ "$stack_commit" -le 0 ] ||
     [ "$stack_commit" -gt "$stack_reserve" ] ||
     [ "$heap_reserve" -le 0 ] || [ "$heap_commit" -le 0 ] ||
     [ "$heap_commit" -gt "$heap_reserve" ]; then
    pe_reason=bad-stack-heap; return 1
  fi
  image_end=$headers_mapped
  min_raw=0
  sec_ranges=""
  # Every section is mapped, not just the one carrying the
  # entry point: a sibling section whose raw data lies past
  # EOF (or over the headers), raw ranges claiming the same
  # file bytes twice, or virtual ranges overlapping each
  # other (or the header page at RVA 0) passed beside one
  # good .text while the loader refuses the image.
  local raw_ranges="" va_ranges="" range
  i=0
  while [ "$i" -lt "$sections" ]; do
    sec=$(dd if="$path" bs=1 skip=$((base + table_start + i * 40)) \
      count=40 2>/dev/null | od -An -tx1 | tr -d ' \n')
    if [ "${#sec}" -ne 80 ]; then
      pe_reason=section-table-outside-file; return 1
    fi
    vsize=$(hex_u32le "$sec" 8)
    va=$(hex_u32le "$sec" 12)
    raw_size=$(hex_u32le "$sec" 16)
    raw_ptr=$(hex_u32le "$sec" 20)
    sec_chars=$(hex_u32le "$sec" 36)
    span=$vsize
    [ "$raw_size" -gt "$span" ] && span=$raw_size
    # Mapped span: virtual size rounded to SectionAlignment
    # (raw size when virtual is 0); raw bytes past it are
    # not mapped however real they look in the file.
    mapped=$vsize
    [ "$mapped" -eq 0 ] && mapped=$raw_size
    mapped=$(( (mapped + section_align - 1) /
      section_align * section_align ))
    if [ "$raw_size" -gt 0 ]; then
      if [ "$raw_ptr" -lt "$table_end" ] ||
         [ $((raw_ptr % file_align)) -ne 0 ] ||
         [ $((raw_ptr + raw_size)) -gt "$size" ]; then
        pe_reason=section-data-outside-file; return 1
      fi
      have_raw=1
      if [ "$min_raw" -eq 0 ] || [ "$raw_ptr" -lt "$min_raw" ]; then
        min_raw=$raw_ptr
      fi
      for range in $raw_ranges; do
        if [ "$raw_ptr" -lt "${range##*:}" ] &&
           [ "${range%%:*}" -lt $((raw_ptr + raw_size)) ]; then
          pe_reason=overlapping-section-data; return 1
        fi
      done
      raw_ranges="$raw_ranges $raw_ptr:$((raw_ptr + raw_size))"
    fi
    if [ "$span" -gt 0 ]; then
      if [ "$va" -eq 0 ] ||
         [ $((va % section_align)) -ne 0 ] ||
         [ "$va" -lt "$headers_mapped" ] ||
         [ $((va + mapped)) -gt 4294967296 ]; then
        pe_reason=bad-section-virtual-range; return 1
      fi
      for range in $va_ranges; do
        if [ "$va" -lt "${range##*:}" ] &&
           [ "${range%%:*}" -lt $((va + mapped)) ]; then
          pe_reason=overlapping-section-virtual-range; return 1
        fi
      done
      va_ranges="$va_ranges $va:$((va + mapped))"
      sec_ranges="$sec_ranges $va:$mapped:$raw_size"
      [ $((va + mapped)) -gt "$image_end" ] &&
        image_end=$((va + mapped))
    fi
    # The entry point must land in raw bytes of a section
    # marked executable: entry RVA 0, or one pointing at
    # headers/data/a non-executable section, starts
    # nowhere the loader can run. A dll may have no
    # DllMain (entry 0); an exe may not.
    if [ "$raw_size" -gt 0 ] &&
       [ "$entry_rva" -ge "$va" ] &&
       [ "$entry_rva" -lt $((va + mapped)) ] &&
       [ $((entry_rva - va)) -lt "$raw_size" ] &&
       [ $((sec_chars & 536870912)) -ne 0 ]; then
      entry_ok=1
    fi
    i=$((i + 1))
  done
  if [ "$have_raw" -ne 1 ]; then
    pe_reason=no-section-data-in-file; return 1
  fi
  if [ "$entry_ok" -ne 1 ] &&
     ! { [ "$kind" = dll ] && [ "$entry_rva" -eq 0 ]; }; then
    pe_reason=entry-point-outside-executable-section; return 1
  fi

  if [ "$size_of_image" -lt "$image_end" ]; then
    pe_reason=bad-size-of-image; return 1
  fi
  if [ "$min_raw" -gt 0 ] &&
     [ "$size_of_headers" -gt "$min_raw" ]; then
    pe_reason=bad-size-of-headers; return 1
  fi
  # Every declared data directory is walked by the loader
  # (imports, TLS callbacks, relocations, load config) or
  # read as identity evidence (exports, resources, debug):
  # a directory pointing past EOF, into BSS zeroes, or over
  # the headers is not the image the sections claim. The
  # certificate table is the one file-offset directory;
  # architecture/reserved are reserved-zero, global-ptr
  # carries no size.
  dir_i=0
  while [ "$dir_i" -lt "$num_dirs" ]; do
    dir_rva=$(hex_u32le "$opt_hex" $((dirs_at + 8 * dir_i)))
    dir_size=$(hex_u32le "$opt_hex" $((dirs_at + 8 * dir_i + 4)))
    case "$dir_i" in
      4)
        if [ "$dir_rva" -ne 0 ] || [ "$dir_size" -ne 0 ]; then
          if [ "$dir_size" -lt 8 ] ||
             [ $((dir_rva % 8)) -ne 0 ] ||
             [ "$dir_rva" -lt "$size_of_headers" ] ||
             [ $((dir_rva + dir_size)) -gt "$size" ]; then
            pe_reason=certificate-table-outside-file; return 1
          fi
          for range in $raw_ranges; do
            if [ "$dir_rva" -lt "${range##*:}" ] &&
               [ "${range%%:*}" -lt $((dir_rva + dir_size)) ]; then
              pe_reason=certificate-table-outside-file; return 1
            fi
          done
          cert_hex=$(dd if="$path" bs=1 \
            skip=$((base + dir_rva)) count=4 2>/dev/null |
            od -An -tx1 | tr -d ' \n')
          if [ "${#cert_hex}" -ne 8 ]; then
            pe_reason=certificate-table-outside-file; return 1
          fi
          cert_len=$(hex_u32le "$cert_hex" 0)
          if [ "$cert_len" -lt 8 ] ||
             [ $((cert_len % 8)) -ne 0 ] ||
             [ "$cert_len" -gt "$dir_size" ]; then
            pe_reason=bad-certificate-length; return 1
          fi
        fi ;;
      7|15)
        if [ "$dir_rva" -ne 0 ] || [ "$dir_size" -ne 0 ]; then
          pe_reason=reserved-data-directory; return 1
        fi ;;
      8)
        if [ "$dir_size" -ne 0 ]; then
          pe_reason=bad-global-pointer-directory; return 1
        fi
        if [ "$dir_rva" -ge "$size_of_headers" ]; then
          dir_ok=0
          for range in $sec_ranges; do
            va=${range%%:*}
            rest=${range#*:}
            mapped=${rest%%:*}
            if [ "$dir_rva" -ge "$va" ] &&
               [ "$dir_rva" -lt $((va + mapped)) ]; then
              dir_ok=1
            fi
          done
          [ "$dir_ok" -eq 1 ] ||
            { pe_reason=bad-global-pointer-directory; return 1 ; }
        fi ;;
      *)
        if { [ "$dir_rva" -eq 0 ] &&
             [ "$dir_size" -ne 0 ]; } ||
           { [ "$dir_rva" -ne 0 ] &&
             [ "$dir_size" -eq 0 ]; }; then
          pe_reason=half-empty-data-directory; return 1
        fi
        if [ "$dir_rva" -ne 0 ] &&
           [ $((dir_rva + dir_size)) -gt "$size_of_headers" ]; then
          dir_ok=0
          for range in $sec_ranges; do
            va=${range%%:*}
            rest=${range#*:}
            mapped=${rest%%:*}
            raw_size=${rest##*:}
            if [ "$dir_rva" -ge "$va" ] &&
               [ $((dir_rva + dir_size)) -le $((va + mapped)) ] &&
               [ $((dir_rva - va + dir_size)) -le "$raw_size" ]; then
              dir_ok=1
            fi
          done
          [ "$dir_ok" -eq 1 ] ||
            { pe_reason=data-directory-outside-sections; return 1 ; }
        fi ;;
    esac
    dir_i=$((dir_i + 1))
  done
  return 0
}

# require_pe <path> <label>: kind from the path extension, so
# a .dll must carry IMAGE_FILE_DLL and an .exe must not.
require_pe() {
  [ -f "$1" ] || return 0
  local size kind=""
  size=$(size_of "$1")
  case "$size" in ''|*[!0-9]*) size=0 ;; esac
  case "$(basename "$1" | tr 'A-Z' 'a-z')" in
    *.dll) kind=dll ;;
    *.exe) kind=exe ;;
  esac
  pe_at_ok "$1" 0 "$size" "$kind" ||
    problems="$problems bad-pe:$2($pe_reason)"
}

hex_u16be() { # <hex> <byte-offset>
  local h=$1 o=$(($2 * 2))
  printf '%d' $((16#${h:o:2}${h:o+2:2}))
}
hex_u32be() { # <hex> <byte-offset>
  local h=$1 o=$(($2 * 2))
  printf '%d' $((16#${h:o:2}${h:o+2:2}${h:o+4:2}${h:o+6:2}))
}

# elf_ok <path>: ELF magic + class/data/version bytes padded to
# the size floor is still a stub -- no loader maps it. A real
# shared object/executable carries an ELF header of the class's
# size, a known type (EXEC/DYN), a machine, and a program
# header table inside the file. Sets $elf_reason on failure.
elf_reason=""
elf_ok() {
  local path=$1 size hdr class data type machine version
  local phoff phentsize phnum ehsize want_ehsize want_phentsize
  elf_reason=""
  size=$(size_of "$path")
  case "$size" in ''|*[!0-9]*) elf_reason=unreadable; return 1 ;; esac
  hdr=$(head -c 64 "$path" 2>/dev/null | od -An -tx1 | tr -d ' \n')
  if [ "${#hdr}" -ne 128 ] || [ "${hdr:0:8}" != 7f454c46 ]; then
    elf_reason=no-elf-header; return 1
  fi
  class=${hdr:8:2}; data=${hdr:10:2}
  case "$class" in
    01) want_ehsize=52; want_phentsize=32 ;;
    02) want_ehsize=64; want_phentsize=56 ;;
    *) elf_reason=bad-class; return 1 ;;
  esac
  case "$data" in 01|02) ;; *) elf_reason=bad-data-encoding; return 1 ;; esac
  # Field offsets differ by class; u16/u32 readers by encoding.
  # 64-bit phoff is a u64 at 32: a table beyond 4 GiB is not a
  # dev library, and shell arithmetic must never wrap it.
  if [ "$class" = 02 ]; then
    if [ "$data" = 01 ]; then
      type=$(hex_u16le "$hdr" 16); machine=$(hex_u16le "$hdr" 18)
      version=$(hex_u32le "$hdr" 20)
      [ "${hdr:72:8}" = 00000000 ] || { elf_reason=phoff-outside-file; return 1; }
      phoff=$(hex_u32le "$hdr" 32)
      ehsize=$(hex_u16le "$hdr" 52); phentsize=$(hex_u16le "$hdr" 54)
      phnum=$(hex_u16le "$hdr" 56)
    else
      type=$(hex_u16be "$hdr" 16); machine=$(hex_u16be "$hdr" 18)
      version=$(hex_u32be "$hdr" 20)
      [ "${hdr:64:8}" = 00000000 ] || { elf_reason=phoff-outside-file; return 1; }
      phoff=$(hex_u32be "$hdr" 36)
      ehsize=$(hex_u16be "$hdr" 52); phentsize=$(hex_u16be "$hdr" 54)
      phnum=$(hex_u16be "$hdr" 56)
    fi
  else
    if [ "$data" = 01 ]; then
      type=$(hex_u16le "$hdr" 16); machine=$(hex_u16le "$hdr" 18)
      version=$(hex_u32le "$hdr" 20); phoff=$(hex_u32le "$hdr" 28)
      ehsize=$(hex_u16le "$hdr" 40); phentsize=$(hex_u16le "$hdr" 42)
      phnum=$(hex_u16le "$hdr" 44)
    else
      type=$(hex_u16be "$hdr" 16); machine=$(hex_u16be "$hdr" 18)
      version=$(hex_u32be "$hdr" 20); phoff=$(hex_u32be "$hdr" 28)
      ehsize=$(hex_u16be "$hdr" 40); phentsize=$(hex_u16be "$hdr" 42)
      phnum=$(hex_u16be "$hdr" 44)
    fi
  fi
  case "$type" in 2|3) ;; *) elf_reason=bad-type; return 1 ;; esac
  [ "$machine" -ne 0 ] || { elf_reason=no-machine; return 1; }
  [ "$version" -eq 1 ] || { elf_reason=bad-version; return 1; }
  [ "$ehsize" -eq "$want_ehsize" ] ||
    { elf_reason=bad-header-size; return 1; }
  # PN_XNUM (0xffff) puts the real count in section header 0;
  # no dev library has 64k program headers, and treating the
  # sentinel as a count would demand a table outside the file.
  if [ "$phnum" -lt 1 ] || [ "$phnum" -eq 65535 ] ||
     [ "$phentsize" -ne "$want_phentsize" ] ||
     [ "$phoff" -lt "$want_ehsize" ] ||
     [ $((phoff + phnum * phentsize)) -gt "$size" ]; then
    elf_reason=program-headers-outside-file; return 1
  fi
  # The table existing is not a loadable image: a header over
  # zeroed program headers (PT_NULL only) maps nothing. At
  # least one PT_LOAD must carry file bytes inside the file,
  # with memsz covering filesz and a power-of-two alignment
  # the vaddr/offset pair actually satisfies.
  local i ph ptype poff pvaddr pfilesz pmemsz palign have_load=0
  i=0
  while [ "$i" -lt "$phnum" ]; do
    ph=$(dd if="$path" bs=1 skip=$((phoff + i * phentsize)) \
      count="$phentsize" 2>/dev/null | od -An -tx1 | tr -d ' \n')
    if [ "${#ph}" -ne $((phentsize * 2)) ]; then
      elf_reason=program-headers-outside-file; return 1
    fi
    if [ "$class" = 02 ]; then
      # u64 fields: offset/filesz/memsz/align beyond 4 GiB is
      # not a dev library; the high halves must be zero so
      # shell arithmetic never wraps them into range.
      if [ "$data" = 01 ]; then
        ptype=$(hex_u32le "$ph" 0)
        [ "${ph:24:8}" = 00000000 ] && [ "${ph:72:8}" = 00000000 ] &&
          [ "${ph:88:8}" = 00000000 ] && [ "${ph:104:8}" = 00000000 ] ||
          { elf_reason=load-segment-outside-file; return 1; }
        poff=$(hex_u32le "$ph" 8); pvaddr=$(hex_u32le "$ph" 16)
        pfilesz=$(hex_u32le "$ph" 32); pmemsz=$(hex_u32le "$ph" 40)
        palign=$(hex_u32le "$ph" 48)
      else
        ptype=$(hex_u32be "$ph" 0)
        [ "${ph:16:8}" = 00000000 ] && [ "${ph:64:8}" = 00000000 ] &&
          [ "${ph:80:8}" = 00000000 ] && [ "${ph:96:8}" = 00000000 ] ||
          { elf_reason=load-segment-outside-file; return 1; }
        poff=$(hex_u32be "$ph" 12); pvaddr=$(hex_u32be "$ph" 20)
        pfilesz=$(hex_u32be "$ph" 36); pmemsz=$(hex_u32be "$ph" 44)
        palign=$(hex_u32be "$ph" 52)
      fi
    elif [ "$data" = 01 ]; then
      ptype=$(hex_u32le "$ph" 0); poff=$(hex_u32le "$ph" 4)
      pvaddr=$(hex_u32le "$ph" 8); pfilesz=$(hex_u32le "$ph" 16)
      pmemsz=$(hex_u32le "$ph" 20); palign=$(hex_u32le "$ph" 28)
    else
      ptype=$(hex_u32be "$ph" 0); poff=$(hex_u32be "$ph" 4)
      pvaddr=$(hex_u32be "$ph" 8); pfilesz=$(hex_u32be "$ph" 16)
      pmemsz=$(hex_u32be "$ph" 20); palign=$(hex_u32be "$ph" 28)
    fi
    if [ "$ptype" -eq 1 ]; then
      if [ "$pfilesz" -lt 1 ] || [ "$pmemsz" -lt "$pfilesz" ] ||
         [ $((poff + pfilesz)) -gt "$size" ]; then
        elf_reason=load-segment-outside-file; return 1
      fi
      if [ "$palign" -gt 1 ]; then
        if [ $((palign & (palign - 1))) -ne 0 ] ||
           [ $((pvaddr % palign)) -ne $((poff % palign)) ]; then
          elf_reason=load-segment-misaligned; return 1
        fi
      fi
      have_load=1
    fi
    i=$((i + 1))
  done
  [ "$have_load" -eq 1 ] ||
    { elf_reason=no-load-segment; return 1; }
  return 0
}

# require_elf <path> <label>
require_elf() {
  [ -f "$1" ] || return 0
  elf_ok "$1" || problems="$problems bad-elf:$2($elf_reason)"
}

# macho_thin_ok <path> <base> <size>: one thin 64-bit Mach-O
# inside a byte range. Sets $macho_reason on failure.
macho_thin_ok() {
  local path=$1 base=$2 size=$3 hdr magic cputype filetype ncmds
  local sizeofcmds endian pos end i cmd_hex cmd cmdsize seg
  local fileoff filesize have_segment=0
  hdr=$(dd if="$path" bs=1 skip="$base" count=32 2>/dev/null |
    od -An -tx1 | tr -d ' \n')
  magic=${hdr:0:8}
  case "$magic" in
    feedfacf) endian=be ;;
    cffaedfe) endian=le ;;
    *) macho_reason=no-macho-header; return 1 ;;
  esac
  [ "${#hdr}" -eq 64 ] || { macho_reason=no-header; return 1; }
  if [ "$endian" = be ]; then
    cputype=$(hex_u32be "$hdr" 4); filetype=$(hex_u32be "$hdr" 12)
    ncmds=$(hex_u32be "$hdr" 16); sizeofcmds=$(hex_u32be "$hdr" 20)
  else
    cputype=$(hex_u32le "$hdr" 4); filetype=$(hex_u32le "$hdr" 12)
    ncmds=$(hex_u32le "$hdr" 16); sizeofcmds=$(hex_u32le "$hdr" 20)
  fi
  # A 64-bit magic over a 32-bit (or zero) cputype is not an
  # image dyld maps; CPU_ARCH_ABI64 must be set.
  if [ $((cputype & 16777216)) -eq 0 ] ||
     [ $((cputype & 16777215)) -eq 0 ]; then
    macho_reason=bad-cputype; return 1
  fi
  case "$filetype" in
    2|6|8) ;; # EXECUTE / DYLIB / BUNDLE
    *) macho_reason=bad-filetype; return 1 ;;
  esac
  if [ "$ncmds" -lt 1 ] || [ "$sizeofcmds" -lt $((ncmds * 8)) ] ||
     [ $((32 + sizeofcmds)) -gt "$size" ]; then
    macho_reason=load-commands-outside-file; return 1
  fi
  # The command bytes existing is not a loadable image: zeroed
  # commands (cmd=0, cmdsize=0) map nothing. Every command
  # must be a known, 8-aligned size landing exactly on the
  # next, the sizes must sum to sizeofcmds, and at least one
  # LC_SEGMENT_64 must carry file bytes inside the range.
  pos=$((base + 32)); end=$((pos + sizeofcmds)); i=0
  while [ "$i" -lt "$ncmds" ]; do
    cmd_hex=$(dd if="$path" bs=1 skip="$pos" count=8 2>/dev/null |
      od -An -tx1 | tr -d ' \n')
    [ "${#cmd_hex}" -eq 16 ] ||
      { macho_reason=load-commands-outside-file; return 1; }
    if [ "$endian" = be ]; then
      cmd=$(hex_u32be "$cmd_hex" 0); cmdsize=$(hex_u32be "$cmd_hex" 4)
    else
      cmd=$(hex_u32le "$cmd_hex" 0); cmdsize=$(hex_u32le "$cmd_hex" 4)
    fi
    cmd=$((cmd & 2147483647)) # strip LC_REQ_DYLD
    if [ "$cmd" -lt 1 ] || [ "$cmd" -gt 96 ] ||
       [ "$cmdsize" -lt 8 ] || [ $((cmdsize % 8)) -ne 0 ] ||
       [ $((pos + cmdsize)) -gt "$end" ]; then
      macho_reason=bad-load-command; return 1
    fi
    if [ "$cmd" -eq 25 ]; then # LC_SEGMENT_64
      [ "$cmdsize" -ge 72 ] ||
        { macho_reason=bad-load-command; return 1; }
      seg=$(dd if="$path" bs=1 skip="$pos" count=72 2>/dev/null |
        od -An -tx1 | tr -d ' \n')
      [ "${#seg}" -eq 144 ] ||
        { macho_reason=bad-load-command; return 1; }
      if [ "$endian" = be ]; then
        [ "${seg:80:8}" = 00000000 ] && [ "${seg:96:8}" = 00000000 ] ||
          { macho_reason=segment-outside-file; return 1; }
        fileoff=$(hex_u32be "$seg" 44); filesize=$(hex_u32be "$seg" 52)
      else
        [ "${seg:88:8}" = 00000000 ] && [ "${seg:104:8}" = 00000000 ] ||
          { macho_reason=segment-outside-file; return 1; }
        fileoff=$(hex_u32le "$seg" 40); filesize=$(hex_u32le "$seg" 48)
      fi
      if [ "$filesize" -gt 0 ]; then
        [ $((fileoff + filesize)) -le "$size" ] ||
          { macho_reason=segment-outside-file; return 1; }
        have_segment=1
      fi
    fi
    pos=$((pos + cmdsize)); i=$((i + 1))
  done
  [ "$pos" -eq "$end" ] ||
    { macho_reason=bad-load-command; return 1; }
  [ "$have_segment" -eq 1 ] ||
    { macho_reason=no-segment-data; return 1; }
  # Stash for the fat-slice cputype cross-check.
  macho_cputype=$cputype
  return 0
}

# macho_ok <path>: Mach-O magic padded to the floor is the same
# stub. A real 64-bit Mach-O carries a filetype, load commands
# inside the file; a fat binary's arch slices lie inside it
# and are themselves real thin images, not padding.
# Sets $macho_reason on failure.
macho_reason=""
macho_cputype=0
macho_ok() {
  local path=$1 size hdr magic
  local nfat i off sz fat_cputype fat_align
  macho_reason=""
  size=$(size_of "$path")
  case "$size" in ''|*[!0-9]*) macho_reason=unreadable; return 1 ;; esac
  hdr=$(head -c 512 "$path" 2>/dev/null | od -An -tx1 | tr -d ' \n')
  magic=${hdr:0:8}
  case "$magic" in
    feedfacf|cffaedfe)
      macho_thin_ok "$path" 0 "$size" ;;
    cafebabe|bebafeca)
      [ "${#hdr}" -ge 16 ] || { macho_reason=no-header; return 1; }
      if [ "$magic" = cafebabe ]; then
        nfat=$(hex_u32be "$hdr" 4)
      else
        nfat=$(hex_u32le "$hdr" 4)
      fi
      if [ "$nfat" -lt 1 ] || [ "$nfat" -gt 16 ] ||
         [ $((8 + nfat * 20)) -gt "$size" ]; then
        macho_reason=bad-fat-header; return 1
      fi
      i=0
      while [ "$i" -lt "$nfat" ]; do
        if [ "$magic" = cafebabe ]; then
          fat_cputype=$(hex_u32be "$hdr" $((8 + i * 20)))
          off=$(hex_u32be "$hdr" $((8 + i * 20 + 8)))
          sz=$(hex_u32be "$hdr" $((8 + i * 20 + 12)))
          fat_align=$(hex_u32be "$hdr" $((8 + i * 20 + 16)))
        else
          fat_cputype=$(hex_u32le "$hdr" $((8 + i * 20)))
          off=$(hex_u32le "$hdr" $((8 + i * 20 + 8)))
          sz=$(hex_u32le "$hdr" $((8 + i * 20 + 12)))
          fat_align=$(hex_u32le "$hdr" $((8 + i * 20 + 16)))
        fi
        if [ "$sz" -lt 32 ] || [ "$off" -lt $((8 + nfat * 20)) ] ||
           [ $((off + sz)) -gt "$size" ] ||
           [ "$fat_align" -gt 15 ] ||
           [ $((off % (1 << fat_align))) -ne 0 ]; then
          macho_reason=fat-slice-outside-file; return 1
        fi
        # The slice content is the evidence: padding at the
        # claimed offset/size, or a slice for another arch
        # than the fat header names, is not a universal
        # binary dyld can pick from.
        macho_thin_ok "$path" "$off" "$sz" || return 1
        [ "$macho_cputype" -eq "$fat_cputype" ] ||
          { macho_reason=fat-slice-cputype-mismatch; return 1; }
        i=$((i + 1))
      done
      ;;
    *)
      macho_reason=no-macho-header; return 1 ;;
  esac
}

# require_macho <path> <label>
require_macho() {
  [ -f "$1" ] || return 0
  macho_ok "$1" || problems="$problems bad-macho:$2($macho_reason)"
}

# bundle_check <path>: koko.exe is the single-file build only
# if it carries the appended bundle scripts/bundle-windows-exe.py
# writes (payload entries + 36-byte EXACTBNDL1 footer). MZ/PE/size
# alone counted a bare copy of exact-windows.exe renamed koko.exe
# as the double-click build -- the file a tester opens first --
# and the workflow's bundle step failure is only logged, so this
# gate is the one that must catch a missing/forged bundle.
# Entries must parse exactly to the footer, with app.plan and
# koko_logic.dll at the same floors as the loose files and the
# full shipped Geist face set plus its licence, every face
# structurally a font; duplicates (case-insensitive, as
# Windows extraction sees them) and names the bundler never
# writes are forged or stale staging. Sets $bundle_reason.
bundle_reason=""
bundle_check() {
  local path=$1 size footer payload_len count pos end i
  local name_len name name_lower data_len data_start font_magic
  local seen="" have_plan=0 have_dll=0 have_font=0
  local faces="" have_licence=0 face
  bundle_reason=""
  size=$(size_of "$path")
  case "$size" in ''|*[!0-9]*) bundle_reason=unreadable; return 1 ;; esac
  if [ "$size" -lt 36 ]; then bundle_reason=no-footer; return 1; fi
  footer=$(tail -c 36 "$path" 2>/dev/null | od -An -tx1 | tr -d ' \n')
  if [ "${#footer}" -ne 72 ] ||
     [ "${footer:0:32}" != 4558414354424e444c31000000000000 ]; then
    bundle_reason=no-footer; return 1
  fi
  # payload_len/count are u64/u32; a payload over 4 GiB is not a
  # preview artifact, and shell arithmetic must never wrap it.
  if [ "${footer:40:8}" != 00000000 ]; then
    bundle_reason=payload-outside-file; return 1
  fi
  payload_len=$(hex_u32le "$footer" 16)
  count=$(hex_u32le "$footer" 24)
  if [ "$count" -lt 3 ] || [ "$count" -gt 1024 ]; then
    bundle_reason=bad-entry-count; return 1
  fi
  end=$((size - 36))
  pos=$((end - payload_len))
  # The host exe in front of the payload meets the same floor
  # as the loose exact-windows.exe.
  if [ "$pos" -lt "$MIN_EXE" ]; then
    bundle_reason=payload-outside-file; return 1
  fi
  # The host PE must be whole within its own range: checking
  # koko.exe as one file let a host whose section table/raw
  # data ran into the appended payload count as the exe.
  pe_at_ok "$path" 0 "$pos" exe ||
    { bundle_reason=bad-host-pe; return 1; }
  local host_machine=$pe_machine
  # The footer's FNV-1a checksum over the payload is the only
  # integrity evidence for the bundled bytes: structure alone
  # counted a bit-flipped plan/dll/font (or a payload spliced
  # under a copied footer) as the single-file build. awk with
  # 32-bit halves: doubles cannot hold a 64-bit product, and
  # the xor table keeps the byte loop off the bit loop.
  local want="" got
  i=35
  while [ "$i" -ge 28 ]; do
    want="$want${footer:$((i * 2)):2}"
    i=$((i - 1))
  done
  got=$(tail -c +$((pos + 1)) "$path" 2>/dev/null |
    head -c "$payload_len" | od -v -An -tu1 | awk '
    BEGIN { hi = 3421674724; lo = 2216829733
      for (a = 0; a < 256; a++) for (b = 0; b < 256; b++) {
        x = 0; bit = 1
        for (k = 0; k < 8; k++) {
          if ((int(a / bit) % 2) != (int(b / bit) % 2)) x += bit
          bit *= 2
        }
        xort[a * 256 + b] = x
      } }
    { for (i = 1; i <= NF; i++) {
        lo = lo - (lo % 256) + xort[(lo % 256) * 256 + $i]
        prod = lo * 435; carry = int(prod / 4294967296)
        hi = (hi * 435 + lo * 256 + carry) % 4294967296
        lo = prod - carry * 4294967296
      } }
    END { printf "%08x%08x", hi, lo }')
  if [ "$got" != "$want" ]; then
    bundle_reason=checksum-mismatch; return 1
  fi
  i=0
  while [ "$i" -lt "$count" ]; do
    if [ $((pos + 2)) -gt "$end" ]; then
      bundle_reason=entry-truncated; return 1
    fi
    name_len=$(hex_u16le "$(dd if="$path" bs=1 skip="$pos" count=2 \
      2>/dev/null | od -An -tx1 | tr -d ' \n')" 0)
    case "$name_len" in ''|*[!0-9]*) bundle_reason=entry-truncated; return 1 ;; esac
    if [ "$name_len" -lt 1 ] || [ "$name_len" -gt 1024 ] ||
       [ $((pos + 2 + name_len + 8)) -gt "$end" ]; then
      bundle_reason=entry-truncated; return 1
    fi
    # Printable ASCII only, no backslash or Windows-invalid
    # <>:"|?*: control bytes, a Windows separator, or a colon
    # (alternate-data-stream separator) in an entry name do
    # not extract under the bundled name.
    name=$(dd if="$path" bs=1 skip=$((pos + 2)) count="$name_len" \
      2>/dev/null | od -An -tx1 | tr -d ' \n' | awk '
      function hv(c) { return index("0123456789abcdef", c) - 1 }
      { hex = hex $0 }
      END {
        name = ""
        for (j = 1; j <= length(hex); j += 2) {
          b = hv(substr(hex, j, 1)) * 16 + hv(substr(hex, j + 1, 1))
          if (b < 32 || b > 126 || b == 92 || b == 60 || b == 62 \
              || b == 58 || b == 34 || b == 124 || b == 63 \
              || b == 42) exit 1
          name = name sprintf("%c", b)
        }
        print name
      }') || { bundle_reason=unsafe-entry-name; return 1; }
    if [ "${#name}" -ne "$name_len" ]; then
      bundle_reason=unsafe-entry-name; return 1
    fi
    local len_hex
    len_hex=$(dd if="$path" bs=1 skip=$((pos + 2 + name_len)) count=8 \
      2>/dev/null | od -An -tx1 | tr -d ' \n')
    if [ "${#len_hex}" -ne 16 ] || [ "${len_hex:8:8}" != 00000000 ]; then
      bundle_reason=entry-truncated; return 1
    fi
    data_len=$(hex_u32le "$len_hex" 0)
    data_start=$((pos + 2 + name_len + 8))
    if [ "$data_len" -lt 1 ] || [ $((data_start + data_len)) -gt "$end" ]; then
      bundle_reason=entry-truncated; return 1
    fi
    name_lower=$(printf '%s' "$name" | tr 'A-Z' 'a-z')
    case " $seen " in
      *" $name_lower "*)
        bundle_reason=duplicate-entry; return 1 ;;
    esac
    seen="$seen $name_lower"
    # Reserved device stems (fonts/CON.ttf, fonts/com1.txt)
    # cannot be created on Windows extraction; the bundler
    # rejects them and whole-tree scans reject them, so a
    # forged bundle entry must not pass either.
    local leaf stem
    leaf=${name##*/}
    stem=${leaf%%.*}
    while case "$stem" in *' '|*.) true ;; *) false ;; esac; do
      stem=${stem%?}
    done
    case "$(printf '%s' "$stem" | tr 'A-Z' 'a-z')" in
      con|prn|aux|nul|com[1-9]|lpt[1-9])
        bundle_reason=reserved-entry-name; return 1 ;;
    esac
    case "$name" in
      app.plan)
        have_plan=1
        [ "$data_len" -ge "$MIN_PLAN" ] ||
          { bundle_reason=trivial-app.plan; return 1; } ;;
      koko_logic.dll)
        have_dll=1
        [ "$data_len" -ge "$MIN_LIB" ] ||
          { bundle_reason=trivial-koko_logic.dll; return 1; }
        pe_at_ok "$path" "$data_start" "$data_len" dll ||
          { bundle_reason=bad-dll-pe; return 1; }
        # A PE dll without the exact_logic_* exports is not
        # the logic module (see logic_exports_ok): the host
        # refuses it on the tester's machine.
        logic_exports_ok "$path" "$data_start" "$data_len" ||
          { bundle_reason=bad-dll-exports; return 1; }
        # An ARM64 module in an x64 host (or the reverse) is a
        # PE the loader refuses in-process; the bundler rejects
        # it, so a forged/stale bundle must not pass here.
        [ "$pe_machine" = "$host_machine" ] ||
          { bundle_reason=dll-machine-mismatch; return 1; } ;;
      fonts/*.ttf|fonts/*.otf|fonts/*.ttc|fonts/*.TTF|fonts/*.OTF|fonts/*.TTC)
        case "${name#fonts/}" in
          */*|.*|*' '*|*.)
            bundle_reason=unsafe-entry-name; return 1 ;;
        esac
        have_font=1
        faces="$faces ${name#fonts/}"
        [ "$data_len" -ge "$MIN_FONT" ] ||
          { bundle_reason=trivial-font-entry; return 1; }
        font_magic=$(dd if="$path" bs=1 skip="$data_start" count=4 \
          2>/dev/null | od -An -tx1 | tr -d ' \n')
        case "$font_magic" in
          00010000|74727565|4f54544f|74746366) ;;
          *) bundle_reason=bad-font-magic; return 1 ;;
        esac
        # Magic over padding is not a face (see
        # font_structure_ok): a truncated/bit-flipped Geist
        # verified real here and fell back on the tester.
        # A required face name also proves its identity:
        # Geist-Regular bundled as Geist-Bold is structurally
        # a font and rendered that weight as Regular.
        font_structure_ok "$path" "$data_start" "$data_len" \
          "${name#fonts/}"
        case $? in
          0) ;;
          3) bundle_reason=bad-font-identity; return 1 ;;
          *) bundle_reason=bad-font-structure; return 1 ;;
        esac ;;
      fonts/*)
        # Licence/readme companions the bundler copies verbatim;
        # anything else under fonts/ is not a staged face -- an
        # .exe/.dll entry here extracts beside the real module.
        case "${name#fonts/}" in
          */*|.*|*' '*|*.)
            bundle_reason=unsafe-entry-name; return 1 ;;
        esac
        case "$name_lower" in
          *.txt|*.md|fonts/license|fonts/licence|fonts/notice|\
          fonts/readme|fonts/ofl|fonts/copying) ;;
          *) bundle_reason=unexpected-entry; return 1 ;;
        esac
        # The OFL licence travels with the faces it covers; a
        # blank or stub entry is not it. No grep -q in a pipe:
        # it exits on the first non-blank byte, dd takes
        # SIGPIPE, and pipefail turns a real licence into
        # missing-font-licence (MVP run 50850832381).
        if [ "$name" = "fonts/OFL.txt" ] && [ "$data_len" -ge 1 ] &&
           dd if="$path" bs=1 skip="$data_start" count="$data_len" \
             2>/dev/null | grep -a '[^[:space:]]' >/dev/null; then
          have_licence=1
        fi ;;
      *)
        bundle_reason=unexpected-entry; return 1 ;;
    esac
    pos=$((data_start + data_len))
    i=$((i + 1))
  done
  if [ "$pos" -ne "$end" ]; then
    bundle_reason=trailing-payload; return 1
  fi
  [ "$have_plan" -eq 1 ] || { bundle_reason=missing-app.plan; return 1; }
  [ "$have_dll" -eq 1 ] || { bundle_reason=missing-koko_logic.dll; return 1; }
  [ "$have_font" -eq 1 ] || { bundle_reason=no-font-entry; return 1; }
  # The shipped set, not any one face: a bundle missing
  # Geist-Bold verified real and that weight silently fell
  # back to Segoe UI on the tester. Same list as the loose
  # fonts/ gate and the bundler.
  for face in Geist-Regular.ttf Geist-Medium.ttf \
              Geist-SemiBold.ttf Geist-Bold.ttf \
              GeistMono-Regular.ttf; do
    case " $faces " in
      *" $face "*) ;;
      *) bundle_reason="missing-font-face-$face"; return 1 ;;
    esac
  done
  [ "$have_licence" -eq 1 ] ||
    { bundle_reason=missing-font-licence; return 1; }
  return 0
}

# require_bundle <path> <label>
require_bundle() {
  [ -f "$1" ] || return 0
  if ! bundle_check "$1"; then
    problems="$problems bad-bundle:$2($bundle_reason)"
  fi
}

# zip_entry_integrity_py: stdin lines from zip_cd_has_entry,
# one per entry: local-offset name-len local-extra-len
# comp-size uncomp-size method flags crc local-comp
# local-uncomp; argv: path cd-offset. Exit 0 only when every
# entry's data actually decompresses to the declared size
# with the declared CRC32 (see zip_cd_has_entry). python3
# stdlib only; the bundler these gates ship beside already
# requires python3, and a missing python3 fails the check
# closed rather than passing unverified bytes.
zip_entry_integrity_py=$(cat <<'PYEOF'
import struct
import sys
import zlib

path = sys.argv[1]
cd_offset = int(sys.argv[2])
entries = []
for line in sys.stdin:
    fields = line.split()
    if not fields:
        continue
    if len(fields) != 10:
        sys.exit(1)
    entries.append(tuple(int(f) for f in fields))
if not entries:
    sys.exit(1)

ranges = []
with open(path, "rb") as fh:
    for (local_offset, name_len, local_extra, comp, uncomp,
         method, flags, crc, local_comp,
         local_uncomp) in entries:
        data_start = local_offset + 30 + name_len + local_extra
        data_end = data_start + comp
        # Saturated local sizes must be backed by a zip64
        # extra repeating the directory values; the header
        # fields alone claim 4 GiB of nothing.
        if local_comp == 0xFFFFFFFF or \
                local_uncomp == 0xFFFFFFFF:
            fh.seek(local_offset + 30 + name_len)
            extra = fh.read(local_extra)
            if len(extra) != local_extra:
                sys.exit(1)
            z64 = None
            pos = 0
            while pos + 4 <= len(extra):
                tag, length = struct.unpack_from(
                    "<HH", extra, pos)
                if pos + 4 + length > len(extra):
                    sys.exit(1)
                if tag == 1:
                    z64 = extra[pos + 4:pos + 4 + length]
                    break
                pos += 4 + length
            if z64 is None:
                sys.exit(1)
            pos = 0
            if local_uncomp == 0xFFFFFFFF:
                if len(z64) < pos + 8 or struct.unpack_from(
                        "<Q", z64, pos)[0] != uncomp:
                    sys.exit(1)
                pos += 8
            if local_comp == 0xFFFFFFFF:
                if len(z64) < pos + 8 or struct.unpack_from(
                        "<Q", z64, pos)[0] != comp:
                    sys.exit(1)
        # Stream the data: stored bytes as-is, deflate through
        # a raw inflater capped at uncomp + 1 produced bytes,
        # so a size lie or zip bomb is rejected without
        # materializing the entry.
        fh.seek(data_start)
        remaining = comp
        produced = 0
        actual_crc = 0
        inflater = None
        if method == 8:
            inflater = zlib.decompressobj(-15)
        while remaining > 0:
            chunk = fh.read(min(1048576, remaining))
            if not chunk:
                sys.exit(1)
            remaining -= len(chunk)
            if inflater is None:
                produced += len(chunk)
                actual_crc = zlib.crc32(chunk, actual_crc)
                continue
            while chunk:
                try:
                    out = inflater.decompress(
                        chunk, uncomp + 1 - produced)
                except zlib.error:
                    sys.exit(1)
                produced += len(out)
                actual_crc = zlib.crc32(out, actual_crc)
                if produced > uncomp:
                    sys.exit(1)
                if not out and \
                        inflater.unconsumed_tail == chunk:
                    sys.exit(1)
                chunk = inflater.unconsumed_tail
        if inflater is not None:
            # A truncated stream never reaches end-of-stream;
            # bytes after it inside the compressed extent are
            # trailing garbage no extractor reads as the entry.
            if not inflater.eof or inflater.unused_data:
                sys.exit(1)
        if produced != uncomp or \
                actual_crc & 0xFFFFFFFF != crc:
            sys.exit(1)
        # A flagged data descriptor must repeat the directory
        # crc/sizes (signature optional, zip64 widths when
        # saturated) and end before the central directory.
        # Exactly one layout may match: an ambiguous parse
        # lets the next entry start inside the descriptor.
        desc_len = 0
        if flags & 0x08:
            fh.seek(data_end)
            raw = fh.read(24)
            matches = []
            for signed in (True, False):
                for width in (4, 8):
                    off = 4 if signed else 0
                    total = off + 4 + 2 * width
                    if len(raw) < total:
                        continue
                    if signed and raw[:4] != b"PK\x07\x08":
                        continue
                    fmt = "<I" if width == 4 else "<Q"
                    d_crc = struct.unpack_from(
                        "<I", raw, off)[0]
                    d_comp = struct.unpack_from(
                        fmt, raw, off + 4)[0]
                    d_uncomp = struct.unpack_from(
                        fmt, raw, off + 4 + width)[0]
                    if (d_crc, d_comp, d_uncomp) == \
                            (crc, comp, uncomp):
                        matches.append(total)
            if len(matches) != 1:
                sys.exit(1)
            desc_len = matches[0]
        end = data_end + desc_len
        if end > cd_offset:
            sys.exit(1)
        ranges.append((local_offset, end))

# Entry ranges (header + data + descriptor) must not overlap:
# two records claiming the same bytes extract one payload
# under two names.
ranges.sort()
for i in range(1, len(ranges)):
    if ranges[i][0] < ranges[i - 1][1]:
        sys.exit(1)
PYEOF
)

# zip_cd_has_entry <path> <entry-name-or-empty>: the central
# directory (not stored file data, not the archive comment)
# lists an entry named <entry-name>, as a whole name, a path
# ending in /<entry-name>, or -- for a needle starting with '.'
# like .app/Contents/Info.plist -- a path ending in the needle.
# Empty needle: the central directory parses and lists at
# least one entry. The matched entry's local header must also
# exist at the offset the directory claims, with the same
# name: a directory forged over padding names files no unzip
# could extract. Grepping the whole file for the entry string
# counted it in stored data or a comment as the payload.
# Structure is not integrity: every entry's data must also
# decompress to its declared size with its declared CRC32,
# and a flagged data descriptor must repeat the directory
# values, or the directory is naming corrupt bytes.
zip_cd_has_entry() {
  local path=$1 needle=$2 size tail_len meta cd_offset cd_size
  local count match local_offset name_len name_hex local_hex
  local comp_size uncomp_size nonempty local_extra
  local entries entry method flags crc matched spec range_start
  local range_end local_method local_flags local_crc
  local local_comp local_uncomp
  size=$(size_of "$path")
  case "$size" in ''|*[!0-9]*) return 1 ;; esac
  [ "$size" -ge 22 ] || return 1
  tail_len=$size
  [ "$tail_len" -le 65558 ] || tail_len=65558
  # Locate the end-of-central-directory record in the tail and
  # print "<cd-offset> <cd-size> <entry-count>", or "Z <eocd>"
  # when the fields are zip64-saturated. The record must end
  # exactly at EOF (comment length included) and, outside
  # zip64, the directory must end exactly where it starts:
  # prepended/appended junk shifts every offset the directory
  # claims, and these artifacts are never self-extracting.
  meta=$(tail -c "$tail_len" "$path" 2>/dev/null |
    od -v -An -tx1 | tr -d ' \n' | awk \
    -v size="$size" -v tail_len="$tail_len" '
    function hv(c) { return index("0123456789abcdef", c) - 1 }
    function byte_at(p) {
      return hv(substr(hex, p * 2 + 1, 1)) * 16 \
           + hv(substr(hex, p * 2 + 2, 1))
    }
    function u16(p) { return byte_at(p) + byte_at(p + 1) * 256 }
    function u32(p) { return u16(p) + u16(p + 2) * 65536 }
    { hex = hex $0 }
    END {
      for (pos = tail_len - 22; pos >= 0; pos--) {
        if (substr(hex, pos * 2 + 1, 8) != "504b0506") continue
        if (pos + 22 + u16(pos + 20) != tail_len) continue
        if (u16(pos + 4) != 0 || u16(pos + 6) != 0) exit
        count = u16(pos + 10); cd_size = u32(pos + 12)
        cd_offset = u32(pos + 16); eocd = size - tail_len + pos
        if (count == 65535 || cd_size == 4294967295 \
            || cd_offset == 4294967295) {
          print "Z", eocd; exit
        }
        if (u16(pos + 8) != count || count < 1) exit
        if (cd_offset + cd_size != eocd) exit
        print cd_offset, cd_size, count; exit
      }
    }')
  [ -n "$meta" ] || return 1
  if [ "${meta%% *}" = Z ]; then
    # Zip64: locator (20 bytes) immediately before the EOCD,
    # then the zip64 record it points at carries the real
    # count/size/offset as 64-bit fields.
    local eocd=${meta##* } locator record
    [ "$eocd" -ge 20 ] || return 1
    locator=$(tail -c +$((eocd - 19)) "$path" 2>/dev/null |
      head -c 20 | od -v -An -tx1 | tr -d ' \n' | awk '
      function hv(c) { return index("0123456789abcdef", c) - 1 }
      function byte_at(p) {
        return hv(substr(hex, p * 2 + 1, 1)) * 16 \
             + hv(substr(hex, p * 2 + 2, 1))
      }
      function u32(p) {
        return byte_at(p) + byte_at(p + 1) * 256 \
             + byte_at(p + 2) * 65536 + byte_at(p + 3) * 16777216
      }
      { hex = hex $0 }
      END {
        if (substr(hex, 1, 8) != "504b0607") exit
        if (u32(4) != 0) exit
        print u32(8) + u32(12) * 4294967296
      }')
    case "$locator" in ''|*[!0-9]*) return 1 ;; esac
    record=$(tail -c +$((locator + 1)) "$path" 2>/dev/null |
      head -c 56 | od -v -An -tx1 | tr -d ' \n' | awk \
      -v locator="$locator" -v eocd="$eocd" '
      function hv(c) { return index("0123456789abcdef", c) - 1 }
      function byte_at(p) {
        return hv(substr(hex, p * 2 + 1, 1)) * 16 \
             + hv(substr(hex, p * 2 + 2, 1))
      }
      function u32(p) {
        return byte_at(p) + byte_at(p + 1) * 256 \
             + byte_at(p + 2) * 65536 + byte_at(p + 3) * 16777216
      }
      function u64(p) { return u32(p) + u32(p + 4) * 4294967296 }
      { hex = hex $0 }
      END {
        if (length(hex) < 112) exit
        if (substr(hex, 1, 8) != "504b0606") exit
        if (u32(16) != 0 || u32(20) != 0) exit
        count = u64(32); cd_size = u64(40); cd_offset = u64(48)
        if (count < 1 || u64(24) != count) exit
        if (cd_offset + cd_size > locator) exit
        if (locator + 56 > eocd) exit
        print cd_offset, cd_size, count
      }')
    [ -n "$record" ] || return 1
    meta=$record
  fi
  set -- $meta
  cd_offset=$1; cd_size=$2; count=$3
  case "$cd_offset$cd_size$count" in *[!0-9]*|'') return 1 ;; esac
  # A directory smaller than 46 bytes per entry, or larger
  # than the file, is forged; cap the hex dump the parser eats.
  [ "$cd_size" -ge $((count * 46)) ] || return 1
  [ "$cd_size" -le 67108864 ] || return 1
  [ $((cd_offset + cd_size)) -le "$size" ] || return 1
  entries=$(tail -c +$((cd_offset + 1)) "$path" 2>/dev/null |
    head -c "$cd_size" | od -v -An -tx1 | tr -d ' \n' | awk \
    -v count="$count" -v cd_size="$cd_size" -v needle="$needle" '
    function hv(c) { return index("0123456789abcdef", c) - 1 }
    function byte_at(p) {
      return hv(substr(hex, p * 2 + 1, 1)) * 16 \
           + hv(substr(hex, p * 2 + 2, 1))
    }
    function u16(p) { return byte_at(p) + byte_at(p + 1) * 256 }
    function u32(p) { return u16(p) + u16(p + 2) * 65536 }
    { hex = hex $0 }
    END {
      if (length(hex) != cd_size * 2) exit 1
      pos = 0; matched = 0; nonempty = 0
      for (i = 0; i < count; i++) {
        if (substr(hex, pos * 2 + 1, 8) != "504b0102") exit 1
        made_by = u16(pos + 4)
        flags = u16(pos + 8)
        method = u16(pos + 10)
        crc = u32(pos + 16)
        comp_size = u32(pos + 20)
        uncomp_size = u32(pos + 24)
        name_len = u16(pos + 28)
        extra_len = u16(pos + 30)
        comment_len = u16(pos + 32)
        local_offset = u32(pos + 42)
        ext_attrs = u32(pos + 38)
        if (pos + 46 + name_len + extra_len + comment_len \
            > cd_size) exit 1
        if (name_len < 1) exit 1
        # Encrypted/strong-encrypted entries extract to
        # nothing without a password; methods beyond
        # stored/deflate are not what any artifact tool here
        # writes and several extractors refuse them. A
        # directory listing either is not a payload.
        if (flags % 2 == 1 || int(flags / 64) % 2 == 1) exit 1
        if (method != 0 && method != 8) exit 1
        # Zip64 extra field carries the real values for
        # saturated fields, in uncomp/comp/offset order.
        # Reading them (instead of waving the directory match
        # through) keeps a forged saturated entry from
        # claiming bytes no local header backs. Values past
        # 4 GiB are not these artifacts.
        if (uncomp_size == 4294967295 || comp_size == 4294967295 \
            || local_offset == 4294967295) {
          epos = pos + 46 + name_len; eend = epos + extra_len
          z64 = -1
          while (epos + 4 <= eend) {
            if (u16(epos) == 1) { z64 = epos + 4; zlen = u16(epos + 2); break }
            epos += 4 + u16(epos + 2)
          }
          if (z64 < 0 || z64 + zlen > eend) exit 1
          if (uncomp_size == 4294967295) {
            if (zlen < 8 || u32(z64 + 4) != 0) exit 1
            uncomp_size = u32(z64); z64 += 8; zlen -= 8
          }
          if (comp_size == 4294967295) {
            if (zlen < 8 || u32(z64 + 4) != 0) exit 1
            comp_size = u32(z64); z64 += 8; zlen -= 8
          }
          if (local_offset == 4294967295) {
            if (zlen < 8 || u32(z64 + 4) != 0) exit 1
            local_offset = u32(z64); z64 += 8; zlen -= 8
          }
        }
        if (method == 0 && comp_size != uncomp_size) exit 1
        if (uncomp_size > 0) nonempty = 1
        name = ""
        for (j = 0; j < name_len; j++) {
          b = byte_at(pos + 46 + j)
          # Control bytes and backslash separators do not
          # extract under the listed name.
          if (b < 32 || b == 127 || b == 92) exit 1
          name = name sprintf("%c", b)
        }
        # Absolute paths, drive letters and .. components
        # extract outside the destination tree; a payload
        # zip carrying one beside the real entry is hostile
        # or forged, never a build artifact.
        if (substr(name, 1, 1) == "/") exit 1
        if (name ~ /^[A-Za-z]:/) exit 1
        nparts = split(name, parts, "/")
        for (j = 1; j <= nparts; j++)
          if (parts[j] == "..") exit 1
        is_dir = (substr(name, length(name), 1) == "/")
        if (is_dir && (comp_size != 0 || uncomp_size != 0)) exit 1
        # Duplicate names (case-insensitive, ./ and trailing
        # slash normalized) overwrite each other on
        # extraction; which bytes survive is unzip order.
        norm = tolower(name)
        while (substr(norm, 1, 2) == "./") norm = substr(norm, 3)
        if (substr(norm, length(norm), 1) == "/")
          norm = substr(norm, 1, length(norm) - 1)
        if (norm == "" || (norm in seen)) exit 1
        seen[norm] = 1
        # Unix symlink/fifo/device entries extract as links
        # or special files, not payload bytes.
        if (int(made_by / 256) == 3) {
          mode = int(ext_attrs / 65536)
          ftype = int(mode / 4096) % 16
          if (ftype != 0 && ftype != 8 && ftype != 4) exit 1
        }
        is_match = (needle != "" && (name == needle \
            || substr(name, length(name) - length(needle)) \
               == "/" needle \
            || (substr(needle, 1, 1) == "." \
                && substr(name, \
                     length(name) - length(needle) + 1) \
                   == needle)))
        if (is_match) {
          if (uncomp_size == 0) exit 1
          matched = 1
        }
        printf "%.0f %d %s %.0f %.0f %d %d %.0f %d\n", local_offset, \
          name_len, substr(hex, (pos + 46) * 2 + 1, name_len * 2), \
          comp_size, uncomp_size, method, flags, crc, is_match
        pos += 46 + name_len + extra_len + comment_len
      }
      if (pos != cd_size) exit 1
      if (needle != "" && !matched) exit 1
      if (needle == "" && !nonempty) exit 1
    }')
  # awk exits mid-list on an invalid entry after printing the
  # valid prefix; the status, not non-emptiness, is the verdict.
  [ $? -eq 0 ] && [ -n "$entries" ] || return 1
  # Every entry, not just the matched one, must have the
  # local header its directory record claims, with the same
  # name/method and (absent a data descriptor) crc/sizes,
  # and its data must lie before the central directory. A
  # directory forged over padding -- or one real entry
  # beside forged siblings -- names bytes no unzip extracts.
  spec=""
  while IFS=' ' read -r local_offset name_len name_hex comp_size \
        uncomp_size method flags crc matched; do
    [ $((local_offset + 30 + name_len)) -le "$cd_offset" ] || return 1
    local_hex=$(tail -c +$((local_offset + 1)) "$path" 2>/dev/null |
      head -c $((30 + name_len)) | od -v -An -tx1 | tr -d ' \n')
    [ "${#local_hex}" -eq $(((30 + name_len) * 2)) ] || return 1
    [ "${local_hex:0:8}" = 504b0304 ] || return 1
    [ "$(hex_u16le "$local_hex" 26)" -eq "$name_len" ] || return 1
    [ "${local_hex:60}" = "$name_hex" ] || return 1
    local_flags=$(hex_u16le "$local_hex" 6)
    local_method=$(hex_u16le "$local_hex" 8)
    [ "$local_method" -eq "$method" ] || return 1
    [ $((local_flags % 2)) -eq 0 ] || return 1
    # Descriptor and strong-encryption bits must agree between
    # the local header and the directory: extractors follow
    # the local header, so a directory claiming no descriptor
    # over a local header that has one (or the reverse) names
    # different data extents to different readers.
    [ $((local_flags / 8 % 2)) -eq $((flags / 8 % 2)) ] || return 1
    [ $((local_flags / 64 % 2)) -eq $((flags / 64 % 2)) ] || return 1
    local_crc=$(hex_u32le "$local_hex" 14)
    local_comp=$(hex_u32le "$local_hex" 18)
    local_uncomp=$(hex_u32le "$local_hex" 22)
    if [ $((flags / 8 % 2)) -eq 0 ]; then
      [ "$local_crc" -eq "$crc" ] || return 1
      if [ "$local_comp" -ne 4294967295 ]; then
        [ "$local_comp" -eq "$comp_size" ] || return 1
      fi
      if [ "$local_uncomp" -ne 4294967295 ]; then
        [ "$local_uncomp" -eq "$uncomp_size" ] || return 1
      fi
    else
      # With a data descriptor the local fields are zero,
      # zip64-saturated, or the real values; a third value is
      # a forged header no extractor agrees with. The
      # descriptor itself is verified in the integrity pass.
      if [ "$local_crc" -ne 0 ]; then
        [ "$local_crc" -eq "$crc" ] || return 1
      fi
      if [ "$local_comp" -ne 0 ] &&
         [ "$local_comp" -ne 4294967295 ]; then
        [ "$local_comp" -eq "$comp_size" ] || return 1
      fi
      if [ "$local_uncomp" -ne 0 ] &&
         [ "$local_uncomp" -ne 4294967295 ]; then
        [ "$local_uncomp" -eq "$uncomp_size" ] || return 1
      fi
    fi
    local_extra=$(hex_u16le "$local_hex" 28)
    range_start=$local_offset
    range_end=$((local_offset + 30 + name_len + local_extra + comp_size))
    [ "$range_end" -le "$cd_offset" ] || return 1
    spec="$spec$range_start $name_len $local_extra $comp_size $uncomp_size $method $flags $crc $local_comp $local_uncomp
"
  done <<EOF
$entries
EOF
  # Integrity pass over the spec lines above: entry data
  # CRC32/inflate, data-descriptor values, saturated local
  # sizes backed by zip64 extras, and non-overlapping entry
  # ranges. Unverifiable (no python3, unreadable data) is
  # invalid, never a pass.
  printf '%s' "$spec" | python3 -c "$zip_entry_integrity_py" \
    "$path" "$cd_offset" 2>/dev/null || return 1
  return 0
}

# require_zip <path> <label> <entry-name>: PK magic alone is a
# truncated/renamed zip, and the entry name in stored data is
# not an entry. The central directory must list the payload.
require_zip() {
  [ -f "$1" ] || return 0
  # No grep -q in a pipe (SIGPIPE + pipefail, see the OFL
  # licence check in bundle_check).
  if ! tail -c 65558 "$1" 2>/dev/null |
       grep -aF "$(printf 'PK\005\006')" >/dev/null; then
    problems="$problems bad-zip:$2(no-end-of-central-directory)"
  elif ! zip_cd_has_entry "$1" "$3"; then
    problems="$problems bad-zip:$2(no-$3-entry)"
  fi
}

# -iname: a payload staged as .ZIP/.EXE is still the payload;
# case-sensitive matching labelled it a refusal (exit 0) and
# the real bits shipped as NOT-A-BUILD.
first_match() { find "$dir" -maxdepth 2 -iname "$1" -type f 2>/dev/null | head -1; }

# count_matches <name-pattern>: number of matching regular files.
# More than one payload zip/exe is ambiguous staging (first_match
# would pick by find order and ignore a stub sibling), so the
# macos/windows-tauri kinds reject it below.
count_matches() {
  find "$dir" -maxdepth 2 -iname "$1" -type f -print0 2>/dev/null |
    tr -cd '\0' | wc -c | tr -d ' '
}

# Payload staged deeper than the expected depth (or as a
# directory wearing the payload name) is invisible to the
# maxdepth-2/-type f searches above: the kind then reads as a
# refusal and the real bits ship inside a NOT-A-BUILD artifact,
# or ride checksummed-but-unchecked beside a real payload.
# Either shape is broken staging, never a refusal.
# misplaced_payload <name-pattern> <label>
misplaced_payload() {
  local deep nonfile
  deep=$(find "$dir" -mindepth 3 -iname "$1" -type f -print -quit \
    2>/dev/null)
  [ -z "$deep" ] ||
    problems="$problems misplaced:$2($(safe_label "$deep"))"
  nonfile=$(find "$dir" -mindepth 1 -maxdepth 2 -iname "$1" \
    ! -type f ! -type l -print -quit 2>/dev/null)
  [ -z "$nonfile" ] ||
    problems="$problems not-a-file:$2($(safe_label "$nonfile"))"
}

# safe_label <path>: basename for problems/detail, unless the
# name itself contains newline/CR/backslash -- echoing it would
# inject forged lines into MANIFEST.txt's detail (the scan below
# already marks such names invalid; the label must not add
# manifest lines of its own).
safe_label() {
  case "$(basename "$1")" in
    *$'\n'*|*$'\r'*|*\\*) printf '(bad-filename)' ;;
    *[$'\x01'-$'\x08'$'\x0a'-$'\x1f'$'\x7f']*) printf '(bad-filename)' ;;
    *) basename "$1" ;;
  esac
}

# refusal_payload [<web>]: a refusal is log-only by definition.
# A payload-extension file under any other name (random.zip in a
# macos refusal, other.exe in a tauri refusal) cleared the
# extra-payload scan below and shipped inside a NOT-A-BUILD
# artifact -- the bits were real, only the label said refusal.
# Web refusals also reject a stray page: index.html outside
# site/ is the site payload with the directory dropped.
refusal_payload() {
  local payload rel
  local pats=(-iname '*.exe' -o -iname '*.dll' -o -iname '*.zip'
    -o -iname '*.msi' -o -iname '*.msix' -o -iname '*.apk'
    -o -iname '*.aab' -o -iname '*.so' -o -iname '*.so.*'
    -o -iname '*.dylib' -o -iname '*.dylib.*')
  if [ "${1:-}" = web ]; then
    pats+=(-o -iname '*.html' -o -iname '*.htm')
  fi
  while IFS= read -r -d '' payload; do
    rel=${payload#"$dir"/}
    case "$rel" in
      *$'\n'*|*$'\r'*|*\\*) rel='(bad-filename)' ;;
      *[$'\x01'-$'\x08'$'\x0a'-$'\x1f'$'\x7f']*) rel='(bad-filename)' ;;
    esac
    problems="$problems refusal-payload:$rel"
  done < <(find "$dir" -type f \( "${pats[@]}" \) \
    -print0 2>/dev/null)
}

# refusal_bundled_exe: the windows-exact refusal legitimately
# carries the bare host exes + dll (README: host alone is not
# Koko), but koko.exe, koko-setup.exe (the installer wrapping
# it), or any exe carrying a valid appended bundle under
# another name is the single-file build itself. The workflow
# only bundles/installs when app.plan staged, so one here
# without app.plan is stale staging hiding a usable build
# behind a NOT-A-BUILD label.
refusal_bundled_exe() {
  local exe rel lower
  while IFS= read -r -d '' exe; do
    lower=$(basename "$exe" | tr 'A-Z' 'a-z')
    if [ "$lower" != koko.exe ] && [ "$lower" != koko-setup.exe ] &&
       ! bundle_check "$exe"; then
      continue
    fi
    rel=${exe#"$dir"/}
    case "$rel" in
      *$'\n'*|*$'\r'*|*\\*) rel='(bad-filename)' ;;
      *[$'\x01'-$'\x08'$'\x0a'-$'\x1f'$'\x7f']*) rel='(bad-filename)' ;;
    esac
    problems="$problems refusal-payload:$rel"
  done < <(find "$dir" -type f -iname '*.exe' -print0 2>/dev/null)
}

# Whole-tree scan: symlinks and newline/backslash filenames would
# be omitted from (or corrupt) MANIFEST/SHA256SUMS, letting
# unchecksummed payload ride along in the uploaded artifact.
# Either makes the artifact invalid. The raw name is never echoed
# into problems/detail: a newline in it would inject manifest
# lines of its own.
scan=$(mktemp "${TMPDIR:-/tmp}/koko-verify-scan.XXXXXX") || exit 2
trap 'rm -f "$scan"' EXIT
find "$dir" -mindepth 1 -print0 > "$scan" || {
  echo "error: cannot list artifact directory: $dir" >&2
  exit 2
}
seen_lower=""
while IFS= read -r -d '' entry; do
  rel=${entry#"$dir"/}
  case "$rel" in
    *$'\n'*|*$'\r'*|*\\*)
      # CR too: sha256sum escapes such names with a leading
      # backslash, the hash parse below then records the file
      # 'unreadable' and omits it from SHA256SUMS while the
      # status stays real/refusal -- unchecksummed payload.
      problems="$problems bad-filename:(newline-cr-or-backslash)"
      continue
      ;;
  esac
  # Control characters (tab excepted: sha256sum/manifest carry
  # it) inject terminal escapes into the manifest/log this
  # script prints and the step summary it writes.
  case "$rel" in
    *[$'\x01'-$'\x08'$'\x0a'-$'\x1f'$'\x7f']*)
      # Never echo the raw name into problems/detail either.
      problems="$problems bad-filename:(control-character)"
      continue ;;
  esac
  # The Windows-invalid set <>:"|?* cannot be created on a
  # Windows extraction (a colon is an alternate-data-stream
  # separator, so koko:evil.exe extracts as a stream of koko).
  # Gated to the kinds extracted on Windows; a macOS/web
  # artifact may legitimately carry a colon.
  case "$kind" in
    windows-exact|windows-tauri|release-lib)
      case "$rel" in
        *[\<\>\:\"\|?*]*)
          problems="$problems windows-invalid-name:$rel" ;;
      esac ;;
  esac
  # Paths differing only by case (app.plan beside a stub
  # APP.PLAN, Assets/ beside assets) are distinct here but
  # overwrite each other on a Windows/macOS extraction, so
  # which bits survive is extraction order, not staging.
  # Windows-unsafe components: reserved device names (CON.txt is
  # still CON) cannot be created on extraction, and a trailing
  # dot/space is stripped there, renaming or colliding the file
  # the checksums describe.
  old_ifs=$IFS; IFS=/; set -f
  for component in $rel; do
    case "$component" in
      *.|*' ')
        problems="$problems windows-unsafe-name:$rel" ;;
    esac
    comp_base=${component%%.*}
    # "CON .txt": the trailing space in the stem is stripped on
    # Windows and the reserved device name still resolves.
    while case "$comp_base" in *' '|*.) true ;; *) false ;; esac; do
      comp_base=${comp_base%?}
    done
    comp_base=$(printf '%s' "$comp_base" | tr 'a-z' 'A-Z')
    case "$comp_base" in
      CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])
        problems="$problems windows-reserved-name:$rel" ;;
    esac
  done
  IFS=$old_ifs; set +f
  lower=$(printf '%s' "$rel" | tr 'A-Z' 'a-z')
  case $'\n'"$seen_lower"$'\n' in
    *$'\n'"$lower"$'\n'*)
      problems="$problems case-duplicate:$rel" ;;
    *) seen_lower="$seen_lower"$'\n'"$lower" ;;
  esac
  if [ -d "$entry" ] && [ ! -L "$entry" ]; then
    continue
  elif [ -L "$entry" ]; then
    problems="$problems symlink:$rel"
  elif [ ! -f "$entry" ]; then
    # FIFO/socket/device: omitted from MANIFEST/SHA256SUMS by the
    # -type f listing below, so it would ride along unchecksummed
    # (and can hang an uploader that tries to read it).
    problems="$problems special-file:$rel"
  elif [ ! -r "$entry" ]; then
    # Unreadable payload cannot be sized/hashed; it must not ride
    # along unchecksummed. Invalid, not an I/O error: the staging
    # is wrong, and the manifest below still records it.
    problems="$problems unreadable:$rel"
  fi
done < "$scan"

case "$kind" in
  windows-exact)
    if [ -e "$dir/app.plan" ] && [ ! -f "$dir/app.plan" ]; then
      # A directory (or FIFO) named app.plan is broken staging,
      # not a refusal: its contents would ride in a log-only
      # labelled artifact.
      problems="$problems not-a-file:app.plan"
      status=refusal
      detail="app.plan exists but is not a regular file"
    elif [ -f "$dir/app.plan" ]; then
      # A plan exists, so this claims to be the real preview: every
      # documented file must be present and non-trivial.
      require_file "$dir/app.plan" "$MIN_PLAN" app.plan
      require_file "$dir/exact-windows-form.exe" "$MIN_EXE" exact-windows-form.exe
      require_file "$dir/exact-windows.exe" "$MIN_EXE" exact-windows.exe
      require_file "$dir/hello.plan" "$MIN_HELLO" hello.plan
      require_nonblank "$dir/windows-plan.log" windows-plan.log
      require_nonblank "$dir/README.txt" README.txt
      # The host loads plan fonts from a fonts/ directory beside
      # the exe (EXACT_WINDOWS_FONTS overrides); without the
      # shipped Geist faces the plan silently falls back to
      # Segoe UI/Consolas, so a real preview must carry them.
      for font in Geist-Regular.ttf Geist-Medium.ttf \
                  Geist-SemiBold.ttf Geist-Bold.ttf \
                  GeistMono-Regular.ttf; do
        require_file "$dir/fonts/$font" "$MIN_FONT" "fonts/$font"
        # Size alone counted a padded garbage file as a Geist
        # face; TTF/OTF/TTC magic is the container evidence,
        # and the sfnt structure/checksums are the face
        # evidence magic over padding cannot fake.
        require_magic_hex "$dir/fonts/$font" \
          "00010000 74727565 4f54544f 74746366" "fonts/$font"
        require_font_structure "$dir/fonts/$font" "fonts/$font" "$font"
      done
      require_nonblank "$dir/fonts/OFL.txt" fonts/OFL.txt
      # Extra faces beside the Geist set are payload too: the
      # host loads the whole fonts/ directory, and a garbage or
      # stub .ttf rode checksummed but unchecked because the
      # extra-payload scan below has no font extensions.
      while IFS= read -r -d '' extra_font; do
        rel=${extra_font#"$dir"/}
        case "$rel" in
          *$'\n'*|*$'\r'*|*\\*) rel='(bad-filename)' ;;
        esac
        case " $problems " in *":$rel"*) continue ;; esac
        require_file "$extra_font" "$MIN_FONT" "$rel"
        require_magic_hex "$extra_font" \
          "00010000 74727565 4f54544f 74746366" "$rel"
        require_font_structure "$extra_font" "$rel"
      done < <(find "$dir" -type f \
        \( -iname '*.ttf' -o -iname '*.otf' -o -iname '*.ttc' \) \
        -print0 2>/dev/null)
      require_magic "$dir/exact-windows-form.exe" MZ exact-windows-form.exe
      require_magic "$dir/exact-windows.exe" MZ exact-windows.exe
      require_pe "$dir/exact-windows-form.exe" exact-windows-form.exe
      # Capture per file, guarded: require_pe on a missing file
      # leaves $pe_machine stale from the previous check.
      form_machine=""
      [ -f "$dir/exact-windows-form.exe" ] && form_machine=$pe_machine
      require_pe "$dir/exact-windows.exe" exact-windows.exe
      host_machine=""
      [ -f "$dir/exact-windows.exe" ] && host_machine=$pe_machine
      # One machine for the whole set: only the dll was compared
      # to the host, so an ARM64 form host (or koko.exe, below)
      # beside x64 hosts labelled real is a preview whose pieces
      # cannot run on the same tester machine.
      if [ -n "$host_machine" ] && [ -n "$form_machine" ] &&
         [ "$form_machine" != "$host_machine" ]; then
        problems="$problems form-machine-mismatch:exact-windows-form.exe"
      fi
      # Single-file double-click build: host + plan + dll +
      # fonts appended (scripts/bundle-windows-exe.py). It is
      # the file a tester actually opens, so it must be present
      # and larger than the bare host it wraps.
      require_file "$dir/koko.exe" "$MIN_EXE" koko.exe
      require_magic "$dir/koko.exe" MZ koko.exe
      require_pe "$dir/koko.exe" koko.exe
      koko_machine=""
      [ -f "$dir/koko.exe" ] && koko_machine=$pe_machine
      if [ -n "$host_machine" ] && [ -n "$koko_machine" ] &&
         [ "$koko_machine" != "$host_machine" ]; then
        problems="$problems koko-machine-mismatch:koko.exe"
      fi
      require_bundle "$dir/koko.exe" koko.exe
      # Unsigned per-user installer wrapping koko.exe
      # (packaging/windows/koko.iss, Inno Setup): the file a
      # tester double-clicks to install. It compresses the
      # whole single-file build, so the exe floor applies;
      # the workflow silent-installs it and runs the
      # installed --check-bundle before this gate.
      require_file "$dir/koko-setup.exe" "$MIN_EXE" koko-setup.exe
      require_magic "$dir/koko-setup.exe" MZ koko-setup.exe
      require_pe "$dir/koko-setup.exe" koko-setup.exe
      setup_machine=""
      [ -f "$dir/koko-setup.exe" ] && setup_machine=$pe_machine
      # Inno Setup 6's loader is 32-bit I386 (332) even when it
      # installs a 64-bit app; that or the host machine runs on
      # the tester's box, an ARM64/other-arch installer does not.
      if [ -n "$setup_machine" ] && [ "$setup_machine" != 332 ] &&
         [ -n "$host_machine" ] &&
         [ "$setup_machine" != "$host_machine" ]; then
        problems="$problems setup-machine-mismatch:koko-setup.exe"
      fi
      if [ -f "$dir/koko-setup.exe" ]; then
        # Size/MZ/PE alone counted any padded exe renamed
        # koko-setup.exe -- including a byte copy of the host
        # or of koko.exe itself -- as the installer a tester
        # double-clicks, and the SetupID substring alone
        # counted that marker stamped into section padding
        # and any other app's real Inno installer. The gate
        # is the payload evidence (see installer_ok): the
        # 64-byte SetupID field in the appended setup data,
        # an overlay big enough to be the compressed build
        # it wraps, and Koko's version resource in .rsrc;
        # the bundled build carrying a copied marker still
        # fails the bundle/copy checks below.
        installer_ok "$dir/koko-setup.exe"
        case $? in
          0) ;;
          3) problems="$problems installer-not-koko:koko-setup.exe" ;;
          *) problems="$problems not-inno-setup:koko-setup.exe" ;;
        esac
        if bundle_check "$dir/koko-setup.exe"; then
          problems="$problems bundled-installer:koko-setup.exe"
        fi
        for other in koko.exe exact-windows.exe \
                     exact-windows-form.exe; do
          if [ -f "$dir/$other" ] &&
             cmp -s "$dir/koko-setup.exe" "$dir/$other"; then
            problems="$problems installer-copy-of-$other:koko-setup.exe"
          fi
        done
      fi
      # The preview is inert without the logic module: the
      # README runs exact-windows.exe with EXACT_WINDOWS_MODULE
      # pointing at koko_logic.dll, and the workflow refuses to
      # stage app.plan without it. The verifier labelling a
      # dll-less (or stub-dll) tree real was the silent pass
      # the workflow check existed to paper over.
      require_file "$dir/koko_logic.dll" "$MIN_LIB" koko_logic.dll
      require_magic "$dir/koko_logic.dll" MZ koko_logic.dll
      require_pe "$dir/koko_logic.dll" koko_logic.dll
      # Same machine as the host that loads it: an ARM64
      # module beside x64 hosts labelled real is a preview
      # that cannot start (bundled copy checked in bundle).
      if [ -f "$dir/koko_logic.dll" ] &&
         [ -n "$host_machine" ] && [ -n "$pe_machine" ] &&
         [ "$pe_machine" != "$host_machine" ]; then
        problems="$problems dll-machine-mismatch:koko_logic.dll"
      fi
      # The loose module the README points the host at must
      # carry the exact_logic_* exports it resolves by name,
      # like the bundled copy (see logic_exports_ok).
      if [ -f "$dir/koko_logic.dll" ]; then
        dll_size=$(size_of "$dir/koko_logic.dll")
        case "$dll_size" in
          ''|*[!0-9]*) ;;
          *)
            logic_exports_ok "$dir/koko_logic.dll" 0 "$dll_size" ||
              problems="$problems bad-logic-exports:koko_logic.dll"
            ;;
        esac
      fi
      status=real
      detail="Exact Windows preview bits present (data:/symbol: images render, routed text fields type, live refresh works; no degrade flag needed or exists (fork 348a723a19), koko.exe is the single-file double-click build (plan+dll+fonts bundled, no terminal or env vars) and koko-setup.exe is its unsigned per-user Inno Setup installer (silent install/uninstall tested in CI, SmartScreen warns until a code-signing cert exists); declared fetches/handlers, decorations, row insets, window-policy work; drag-over dispatch landed (fork 82036c8df3, device-untested); attachment upload body_from crosses the module seam (fork 09018564b8, device-untested); untested on a real device, not a usable app claim yet)"
    else
      require_nonblank "$dir/windows-plan.log" windows-plan.log
      refusal_bundled_exe
      status=refusal
      detail="no app.plan: contract build refused; log only, host exes alone are not Koko"
    fi
    ;;
  macos)
    misplaced_payload 'Koko-macos-unsigned-*.zip' macos-zip
    zip_count=$(count_matches 'Koko-macos-unsigned-*.zip')
    if [ "$zip_count" -gt 1 ]; then
      problems="$problems multiple:macos-zip($zip_count)"
    fi
    zip=$(first_match 'Koko-macos-unsigned-*.zip')
    require_nonblank "$dir/macos-build.log" macos-build.log
    if [ -n "$zip" ]; then
      require_file "$zip" "$MIN_ZIP" "$(safe_label "$zip")"
      require_magic "$zip" PK "$(safe_label "$zip")"
      require_zip "$zip" "$(safe_label "$zip")" ".app/Contents/Info.plist"
      status=real
      detail="unsigned macOS .app zip present"
    else
      refusal_payload
      status=refusal
      detail="no .app zip: exact build macos refused; log only"
    fi
    ;;
  web)
    require_nonblank "$dir/web-build.log" web-build.log
    if [ -e "$dir/site" ] && [ ! -d "$dir/site" ]; then
      # A regular file (or FIFO) named site is broken staging,
      # not a refusal: it would ride in a log-only artifact.
      problems="$problems not-a-directory:site"
      status=refusal
      detail="site exists but is not a directory"
    elif [ -d "$dir/site" ]; then
      total=0
      while IFS= read -r -d '' site_file; do
        sz=$(size_of "$site_file"); total=$((total + ${sz:-0}))
      done < <(find "$dir/site" -type f -print0 2>/dev/null)
      [ "${total:-0}" -ge "$MIN_SITE" ] ||
        problems="$problems trivial:site(${total:-0}B<$MIN_SITE""B)"
      # Any one real page satisfies the floor; find order must
      # not let a trivial stub page fail a real site (or the
      # reverse: the total floor above still gates the site).
      html_ok=0
      html_seen=0
      while IFS= read -r -d '' html; do
        html_seen=1
        html_size=$(size_of "$html")
        case "$html_size" in
          ''|*[!0-9]*) ;;
          *)
            # Size alone counted a padded zero file as a page;
            # markup starts with '<' (after BOM/whitespace).
            first_char=$(head -c 4096 "$html" 2>/dev/null |
              tr -d '\000\357\273\277' |
              awk 'match($0, /[^ \t\r\n]/) {
                     print substr($0, RSTART, 1); exit }')
            if [ "$html_size" -ge "$MIN_HTML" ] &&
               [ "$first_char" = '<' ]; then
              html_ok=1
            fi
            ;;
        esac
      done < <(find "$dir/site" -iname '*.html' -type f -print0 2>/dev/null)
      if [ "$html_seen" -eq 0 ]; then
        problems="$problems missing:site-html"
      elif [ "$html_ok" -eq 0 ]; then
        problems="$problems trivial:site-html(<${MIN_HTML}B)"
      fi
      status=real
      detail="static web site present"
    else
      refusal_payload web
      status=refusal
      detail="no site/: static web build refused; log only"
    fi
    ;;
  windows-tauri)
    misplaced_payload 'Koko-MVP-windows-unsigned-*.exe' tauri-exe
    exe_count=$(count_matches 'Koko-MVP-windows-unsigned-*.exe')
    if [ "$exe_count" -gt 1 ]; then
      problems="$problems multiple:tauri-exe($exe_count)"
    fi
    exe=$(first_match 'Koko-MVP-windows-unsigned-*.exe')
    if [ -n "$exe" ]; then
      require_file "$exe" "$MIN_EXE" "$(safe_label "$exe")"
      require_magic "$exe" MZ "$(safe_label "$exe")"
      require_pe "$exe" "$(safe_label "$exe")"
      status=real
      detail="unsigned Tauri shell exe present"
    else
      require_nonblank "$dir/README.txt" README.txt
      refusal_payload
      status=refusal
      detail="no .exe: no web site to embed; refusal log only"
    fi
    ;;
  attempt)
    # Any non-empty *-build.log proves the attempt ran; picking
    # one by find order would let an empty sibling log fail a
    # real attempt (or hide behind a non-empty one).
    log_seen=0
    log_ok=0
    while IFS= read -r -d '' log; do
      log_seen=1
      grep -aq '[^[:space:]]' "$log" 2>/dev/null && log_ok=1
    done < <(find "$dir" -maxdepth 1 -name '*-build.log' -type f -print0 2>/dev/null)
    if [ "$log_seen" -eq 0 ]; then
      problems="$problems missing:build-log"
    elif [ "$log_ok" -eq 0 ]; then
      problems="$problems trivial:build-log(0B<1B)"
    fi
    big=""
    if [ -e "$dir/output" ] && [ ! -d "$dir/output" ]; then
      # A file named output is broken staging, not a refusal.
      problems="$problems not-a-directory:output"
    elif [ -d "$dir/output" ]; then
      big=$(find "$dir/output" -type f -size +1048575c 2>/dev/null | head -1)
    fi
    if [ -n "$big" ]; then
      status=real
      detail="attempt produced non-trivial output (unverified, not a usable build claim)"
    else
      status=refusal
      detail="attempt produced no non-trivial output; refusal log only"
    fi
    ;;
  release-lib)
    # release.yml workspace build. cargo failing already failed the
    # job, so there is no refusal to record: no payload (or only a
    # trivial/wrong-format one) is invalid and nothing uploads.
    require_nonblank "$dir/README.txt" README.txt
    payload_count=0
    while IFS= read -r -d '' payload; do
      payload_count=$((payload_count + 1))
      name=$(basename "$payload" | tr 'A-Z' 'a-z')
      require_file "$payload" "$MIN_LIB" "$(safe_label "$payload")"
      case "$name" in
        *.dll|*.exe)
          require_magic "$payload" MZ "$(safe_label "$payload")"
          require_pe "$payload" "$(safe_label "$payload")"
          # A payload wearing the logic module's name is
          # that module or it is mislabelled bits: the
          # exact_logic_* exports are its identity (other
          # workspace libraries keep the generic PE gate).
          case "$name" in
            koko_logic.dll|libkoko_logic.dll)
              payload_size=$(size_of "$payload")
              case "$payload_size" in
                ''|*[!0-9]*) ;;
                *)
                  logic_exports_ok "$payload" 0 "$payload_size" ||
                    problems="$problems bad-logic-exports:$(safe_label "$payload")"
                  ;;
              esac
              ;;
          esac
          ;;
        # Structural ELF/Mach-O, not magic alone: a padded
        # magic stub is not a library a loader can map. A
        # payload wearing the logic module's name must also
        # export the exact_logic_* functions the host
        # resolves (see logic_symbols_ok), as the dll must
        # carry its exports; other libraries keep the
        # generic structural gate.
        *.so|*.so.*)
          require_elf "$payload" "$(safe_label "$payload")"
          case "$name" in
            koko_logic.so|koko_logic.so.*|\
            libkoko_logic.so|libkoko_logic.so.*)
              [ -n "$elf_reason" ] ||
                logic_symbols_ok "$payload" elf ||
                problems="$problems bad-logic-symbols:$(safe_label "$payload")"
              ;;
          esac
          ;;
        *.dylib|*.dylib.*)
          require_macho "$payload" "$(safe_label "$payload")"
          case "$name" in
            koko_logic.dylib|koko_logic.dylib.*|\
            libkoko_logic.dylib|libkoko_logic.dylib.*)
              [ -n "$macho_reason" ] ||
                logic_symbols_ok "$payload" macho ||
                problems="$problems bad-logic-symbols:$(safe_label "$payload")"
              ;;
          esac
          ;;
      esac
    # -iname/versioned: an uppercase .DLL or a libkoko.so.1 stub
    # beside a real .so used to ride
    # along checksummed but never size/magic checked.
    done < <(find "$dir" -maxdepth 1 -type f \
      \( -iname '*.dll' -o -iname '*.dylib' -o -iname '*.dylib.*' \
         -o -iname '*.so' -o -iname '*.so.*' \
         -o -iname '*.exe' \) -print0 2>/dev/null)
    if [ "$payload_count" -eq 0 ]; then
      problems="$problems missing:payload-library"
    fi
    # A library below the top level is never size/magic
    # checked above; beside a real top-level payload a nested
    # stub would ride along checksummed but unverified.
    nested_lib=$(find "$dir" -mindepth 2 -type f \
      \( -iname '*.dll' -o -iname '*.dylib' -o -iname '*.so' \
         -o -iname '*.exe' \) -print -quit 2>/dev/null)
    [ -z "$nested_lib" ] ||
      problems="$problems misplaced:payload-library($(safe_label "$nested_lib"))"
    status=real
    detail="unsigned dev workspace libraries present (logic cdylib; not an app or installer)"
    ;;
  *)
    echo "error: unknown kind: $kind" >&2
    exit 2
    ;;
esac

# Extra payload beside the expected files: a stub .exe/.dll/
# .zip/.so riding in a real (or refusal) artifact was
# checksummed but never size/magic checked, so the artifact
# carried bits no gate had looked at. Every payload-extension
# file in the tree must clear the library floor and its
# container structure, expected files included (they are
# checked stricter above; duplicates are not re-reported).
# web is exempt (site content is the payload, any file type)
# and attempt is exempt (unverified by design, labelled so).
case "$kind" in
  windows-exact|macos|windows-tauri|release-lib)
    while IFS= read -r -d '' payload; do
      rel=${payload#"$dir"/}
      # A newline in the name must not inject manifest lines
      # via the problems/detail label (scan above already
      # marks such names invalid).
      case "$rel" in
        *$'\n'*|*$'\r'*|*\\*) rel='(bad-filename)' ;;
        *[$'\x01'-$'\x08'$'\x0a'-$'\x1f'$'\x7f']*) rel='(bad-filename)' ;;
      esac
      name=$(basename "$payload")
      lower=$(printf '%s' "$name" | tr 'A-Z' 'a-z')
      case " $problems " in
        *":$name"*|*":$rel"*) continue ;;
      esac
      case "${name%.*}" in
        '')
          problems="$problems empty-stem:$rel"
          continue ;;
      esac
      payload_size=$(size_of "$payload")
      case "$payload_size" in
        ''|*[!0-9]*)
          problems="$problems unreadable:$rel"
          continue ;;
      esac
      if [ "$payload_size" -lt "$MIN_LIB" ]; then
        problems="$problems trivial-payload:$rel(${payload_size}B<$MIN_LIB""B)"
        continue
      fi
      case "$lower" in
        *.exe|*.dll)
          require_magic "$payload" MZ "$rel"
          require_pe "$payload" "$rel"
          # Name identity anywhere in the tree, as in the
          # release-lib scan: a stray koko_logic.dll without
          # the module's exports is mislabelled bits.
          case "$lower" in
            koko_logic.dll|libkoko_logic.dll)
              [ -n "$pe_reason" ] ||
                logic_exports_ok "$payload" 0 "$payload_size" ||
                problems="$problems bad-logic-exports:$rel"
              ;;
          esac
          ;;
        *.zip|*.msix|*.apk|*.aab)
          require_magic "$payload" PK "$rel"
          zip_cd_has_entry "$payload" "" ||
            problems="$problems bad-zip:$rel(no-central-directory)" ;;
        *.msi)
          require_magic_hex "$payload" "d0cf11e0" "$rel" ;;
        *.so|*.so.*)
          require_elf "$payload" "$rel"
          # Name identity anywhere in the tree, as in the
          # release-lib scan: a stray libkoko_logic.so
          # without the module's dynamic symbols is
          # mislabelled bits.
          case "$lower" in
            koko_logic.so|koko_logic.so.*|\
            libkoko_logic.so|libkoko_logic.so.*)
              [ -n "$elf_reason" ] ||
                logic_symbols_ok "$payload" elf ||
                problems="$problems bad-logic-symbols:$rel"
              ;;
          esac
          ;;
        *.dylib|*.dylib.*)
          require_macho "$payload" "$rel"
          case "$lower" in
            koko_logic.dylib|koko_logic.dylib.*|\
            libkoko_logic.dylib|libkoko_logic.dylib.*)
              [ -n "$macho_reason" ] ||
                logic_symbols_ok "$payload" macho ||
                problems="$problems bad-logic-symbols:$rel"
              ;;
          esac
          ;;
      esac
    done < <(find "$dir" -type f \
      \( -iname '*.exe' -o -iname '*.dll' -o -iname '*.zip' \
         -o -iname '*.msi' -o -iname '*.msix' -o -iname '*.apk' \
         -o -iname '*.aab' -o -iname '*.so' -o -iname '*.so.*' \
         -o -iname '*.dylib' -o -iname '*.dylib.*' \) \
      -print0 2>/dev/null)
    ;;
esac

if [ -n "$problems" ]; then
  status=invalid
  detail="payload present but incomplete/trivial:$problems"
fi

sha_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  else
    shasum -a 256 "$1" | awk '{print $1}'
  fi
}

# Refusal labelling inside the artifact; a real artifact must not
# carry a stale NOT-A-BUILD marker from an earlier staging.
if [ "$status" = refusal ]; then
  # Remove first: writing through a NOT-A-BUILD.txt symlink
  # overwrites its target outside the artifact (the scan
  # already marks the tree invalid; it must not also be a
  # write primitive), exactly as MANIFEST/SHA256SUMS below.
  rm -f "$dir/NOT-A-BUILD.txt" || {
    echo "error: cannot remove stale $dir/NOT-A-BUILD.txt" >&2
    exit 2
  }
  {
    echo "NOT A BUILD - DO NOT TRY TO RUN THIS"
    echo "====================================="
    echo "Kind: $kind"
    echo "Why: $detail"
    echo "This artifact contains only the framework refusal log"
    echo "(+ README). There is no app in it. Known blockers and"
    echo "what a real artifact would contain: docs/packaging-status.md"
    echo "Unsigned dev MVP workflow; not a release."
  } > "$dir/NOT-A-BUILD.txt" || {
    echo "error: cannot write $dir/NOT-A-BUILD.txt" >&2
    exit 2
  }
else
  rm -f "$dir/NOT-A-BUILD.txt" || {
    echo "error: cannot remove stale $dir/NOT-A-BUILD.txt" >&2
    exit 2
  }
fi

# Manifest + checksums over payload files (generated files excluded
# so re-running the script is idempotent). Spaces in names are fine
# in sha256sum format; newline/backslash names were rejected as
# invalid above, and symlinks likewise, so find -type f here lists
# exactly the files the artifact carries.
manifest="$dir/MANIFEST.txt"
sums="$dir/SHA256SUMS.txt"
rm -f "$manifest" "$sums" || {
  echo "error: cannot clear stale manifest/checksums in $dir" >&2
  exit 2
}
{
  echo "kind: $kind"
  echo "status: $status"
  echo "detail: $detail"
  echo "commit: ${GITHUB_SHA:-local}"
  echo "files:"
} > "$manifest" || {
  echo "error: cannot write $manifest" >&2
  exit 2
}
: > "$sums" || {
  echo "error: cannot write $sums" >&2
  exit 2
}
# NUL-delimited listing: a newline filename (already invalid
# above) must not split into phantom entries here; it is skipped
# so the manifest of an invalid artifact still gets written.
(cd "$dir" && find . -type f -print0 | LC_ALL=C sort -z) |
while IFS= read -r -d '' rel; do
  rel=${rel#./}
  case "$rel" in
    MANIFEST.txt|SHA256SUMS.txt) continue ;;
    *$'\n'*|*$'\r'*|*\\*) continue ;;
    *[$'\x01'-$'\x08'$'\x0a'-$'\x1f'$'\x7f']*) continue ;;
  esac
  hash=$(sha_of "$dir/$rel" 2>/dev/null)
  size=$(size_of "$dir/$rel")
  # A short/garbage hex hash from a broken sha256sum/shasum
  # would write a SHA256SUMS that verifies nothing while the
  # status stays real/refusal; only a full 64-hex digest counts.
  [ "${#hash}" -eq 64 ] || hash=""
  case "$hash:$size" in
    *[!0-9a-f:]*|:*|*:)
      if [ -r "$dir/$rel" ]; then
        # Readable file, broken hash/size tool: an I/O error.
        # Recording it 'unreadable' and omitting it from
        # SHA256SUMS would ship it unchecksummed under a
        # real/refusal label with exit 0.
        echo "error: cannot hash readable file: $rel" >&2
        exit 1
      fi
      # Unreadable file: already invalid above; record it in the
      # manifest without a checksum instead of dying before the
      # invalid verdict (exit 1) can print.
      printf '  %s  unreadable  sha256:none\n' "$rel" \
        >> "$manifest" || exit 1
      continue
      ;;
  esac
  printf '%s  %s\n' "$hash" "$rel" >> "$sums" || exit 1
  printf '  %s  %s bytes  sha256:%s\n' "$rel" "$size" "$hash" \
    >> "$manifest" || exit 1
done || {
  echo "error: cannot write manifest/checksums in $dir" >&2
  exit 2
}

if [ "$status" = refusal ]; then
  artifact_name="$base-REFUSAL-NOT-A-BUILD-${GITHUB_SHA:-local}"
else
  artifact_name="$base-${GITHUB_SHA:-local}"
fi

echo "verify-mvp-artifact: kind=$kind status=$status"
echo "  $detail"
echo "  artifact_name=$artifact_name"
cat "$manifest" || exit 2

if [ -n "${GITHUB_OUTPUT:-}" ]; then
  {
    echo "status=$status"
    echo "artifact_name=$artifact_name"
  } >> "$GITHUB_OUTPUT" || {
    echo "error: cannot write GITHUB_OUTPUT: $GITHUB_OUTPUT" >&2
    exit 2
  }
fi

if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
  {
    echo "### Artifact: $kind — $status"
    echo ""
    echo "$detail"
    echo ""
    echo "Artifact: \`$artifact_name\`"
    echo ""
    echo "| file | bytes | sha256 |"
    echo "| --- | ---: | --- |"
    (cd "$dir" && find . -type f -print0 | LC_ALL=C sort -z) |
    while IFS= read -r -d '' rel; do
      rel=${rel#./}
      case "$rel" in
        MANIFEST.txt|SHA256SUMS.txt) continue ;;
        *$'\n'*|*$'\r'*|*\\*) continue ;;
        *[$'\x01'-$'\x08'$'\x0a'-$'\x1f'$'\x7f']*) continue ;;
      esac
      esc=$(printf '%s' "$rel" | sed 's/|/\\|/g; s/`/\\`/g')
      echo "| $esc | $(size_of "$dir/$rel") | \`$(sha_of "$dir/$rel")\` |"
    done || exit 2
    echo ""
  } >> "$GITHUB_STEP_SUMMARY" || {
    echo "error: cannot write GITHUB_STEP_SUMMARY: $GITHUB_STEP_SUMMARY" >&2
    exit 2
  }
fi

[ "$status" != invalid ] || {
  echo "error: invalid $kind artifact:$problems" >&2
  echo "refusing to upload a partial/trivial payload as a build" >&2
  exit 1
}
exit 0
