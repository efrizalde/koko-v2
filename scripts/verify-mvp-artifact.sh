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
pe_at_ok() { # <path> <offset> <length> [exe|dll]
  local path=$1 base=$2 size=$3 kind=${4:-} off_hex off sig coff machine sections
  local opt_size opt_magic table_start table_end i sec raw_size raw_ptr
  local characteristics
  pe_reason=""
  off_hex=$(dd if="$path" bs=1 skip=$((base + 60)) count=4 2>/dev/null |
    od -An -tx1 | tr -d ' \n')
  if [ "${#off_hex}" -ne 8 ]; then
    pe_reason=no-dos-header; return 1
  fi
  off=$((16#${off_hex:6:2}${off_hex:4:2}${off_hex:2:2}${off_hex:0:2}))
  sig=$(dd if="$path" bs=1 skip=$((base + off)) count=4 2>/dev/null |
    od -An -tx1 | tr -d ' \n')
  if [ "$off" -lt 64 ] || [ $((off + 24)) -gt "$size" ] ||
     [ "$sig" != 50450000 ]; then
    pe_reason=no-pe-signature; return 1
  fi
  coff=$(dd if="$path" bs=1 skip=$((base + off + 4)) count=20 2>/dev/null |
    od -An -tx1 | tr -d ' \n')
  if [ "${#coff}" -ne 40 ]; then
    pe_reason=no-coff-header; return 1
  fi
  machine=$(hex_u16le "$coff" 0)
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
  characteristics=$(hex_u16le "$coff" 18)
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
  case "$opt_magic" in
    0b01|0b02|0701) ;; # PE32 / PE32+ / ROM, little-endian
    *) pe_reason=bad-optional-header; return 1 ;;
  esac
  table_start=$((off + 24 + opt_size))
  table_end=$((table_start + sections * 40))
  if [ "$table_end" -gt "$size" ]; then
    pe_reason=section-table-outside-file; return 1
  fi
  i=0
  while [ "$i" -lt "$sections" ]; do
    sec=$(dd if="$path" bs=1 skip=$((base + table_start + i * 40)) \
      count=40 2>/dev/null | od -An -tx1 | tr -d ' \n')
    if [ "${#sec}" -eq 80 ]; then
      raw_size=$(hex_u32le "$sec" 16)
      raw_ptr=$(hex_u32le "$sec" 20)
      if [ "$raw_size" -gt 0 ] && [ "$raw_ptr" -ge "$table_end" ] &&
         [ $((raw_ptr + raw_size)) -le "$size" ]; then
        return 0
      fi
    fi
    i=$((i + 1))
  done
  pe_reason=no-section-data-in-file
  return 1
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
  return 0
}

# require_elf <path> <label>
require_elf() {
  [ -f "$1" ] || return 0
  elf_ok "$1" || problems="$problems bad-elf:$2($elf_reason)"
}

# macho_ok <path>: Mach-O magic padded to the floor is the same
# stub. A real 64-bit Mach-O carries a filetype, load commands
# inside the file; a fat binary's arch slices lie inside it.
# Sets $macho_reason on failure.
macho_reason=""
macho_ok() {
  local path=$1 size hdr magic filetype ncmds sizeofcmds
  local nfat i off sz
  macho_reason=""
  size=$(size_of "$path")
  case "$size" in ''|*[!0-9]*) macho_reason=unreadable; return 1 ;; esac
  hdr=$(head -c 512 "$path" 2>/dev/null | od -An -tx1 | tr -d ' \n')
  magic=${hdr:0:8}
  case "$magic" in
    feedfacf|cffaedfe)
      [ "${#hdr}" -ge 64 ] || { macho_reason=no-header; return 1; }
      if [ "$magic" = feedfacf ]; then
        filetype=$(hex_u32be "$hdr" 12); ncmds=$(hex_u32be "$hdr" 16)
        sizeofcmds=$(hex_u32be "$hdr" 20)
      else
        filetype=$(hex_u32le "$hdr" 12); ncmds=$(hex_u32le "$hdr" 16)
        sizeofcmds=$(hex_u32le "$hdr" 20)
      fi
      case "$filetype" in
        2|6|8) ;; # EXECUTE / DYLIB / BUNDLE
        *) macho_reason=bad-filetype; return 1 ;;
      esac
      if [ "$ncmds" -lt 1 ] || [ "$sizeofcmds" -lt $((ncmds * 8)) ] ||
         [ $((32 + sizeofcmds)) -gt "$size" ]; then
        macho_reason=load-commands-outside-file; return 1
      fi
      ;;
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
          off=$(hex_u32be "$hdr" $((8 + i * 20 + 8)))
          sz=$(hex_u32be "$hdr" $((8 + i * 20 + 12)))
        else
          off=$(hex_u32le "$hdr" $((8 + i * 20 + 8)))
          sz=$(hex_u32le "$hdr" $((8 + i * 20 + 12)))
        fi
        if [ "$sz" -lt 32 ] || [ "$off" -lt $((8 + nfat * 20)) ] ||
           [ $((off + sz)) -gt "$size" ]; then
          macho_reason=fat-slice-outside-file; return 1
        fi
        i=$((i + 1))
      done
      ;;
    *)
      macho_reason=no-macho-header; return 1 ;;
  esac
  return 0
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
# koko_logic.dll at the same floors as the loose files and at
# least one real font face; duplicates (case-insensitive, as
# Windows extraction sees them) and names the bundler never
# writes are forged or stale staging. Sets $bundle_reason.
bundle_reason=""
bundle_check() {
  local path=$1 size footer payload_len count pos end i
  local name_len name name_lower data_len data_start font_magic
  local seen="" have_plan=0 have_dll=0 have_font=0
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
          { bundle_reason=bad-dll-pe; return 1; } ;;
      fonts/*.ttf|fonts/*.otf|fonts/*.ttc|fonts/*.TTF|fonts/*.OTF|fonts/*.TTC)
        case "${name#fonts/}" in
          */*|.*|*' '*|*.)
            bundle_reason=unsafe-entry-name; return 1 ;;
        esac
        have_font=1
        [ "$data_len" -ge "$MIN_FONT" ] ||
          { bundle_reason=trivial-font-entry; return 1; }
        font_magic=$(dd if="$path" bs=1 skip="$data_start" count=4 \
          2>/dev/null | od -An -tx1 | tr -d ' \n')
        case "$font_magic" in
          00010000|74727565|4f54544f|74746366) ;;
          *) bundle_reason=bad-font-magic; return 1 ;;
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
        esac ;;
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
  return 0
}

# require_bundle <path> <label>
require_bundle() {
  [ -f "$1" ] || return 0
  if ! bundle_check "$1"; then
    problems="$problems bad-bundle:$2($bundle_reason)"
  fi
}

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
zip_cd_has_entry() {
  local path=$1 needle=$2 size tail_len meta cd_offset cd_size
  local count match local_offset name_len name_hex local_hex
  local comp_size uncomp_size nonempty local_extra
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
  match=$(tail -c +$((cd_offset + 1)) "$path" 2>/dev/null |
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
      if (length(hex) != cd_size * 2) exit
      pos = 0; found = ""
      for (i = 0; i < count; i++) {
        if (substr(hex, pos * 2 + 1, 8) != "504b0102") exit
        name_len = u16(pos + 28)
        extra_len = u16(pos + 30)
        comment_len = u16(pos + 32)
        local_offset = u32(pos + 42)
        comp_size = u32(pos + 20)
        uncomp_size = u32(pos + 24)
        if (uncomp_size > 0) nonempty = 1
        if (pos + 46 + name_len + extra_len + comment_len \
            > cd_size) exit
        name = ""
        for (j = 0; j < name_len; j++)
          name = name sprintf("%c", byte_at(pos + 46 + j))
        if (needle == "" || name == needle \
            || substr(name, length(name) - length(needle)) \
               == "/" needle \
            || (substr(needle, 1, 1) == "." \
                && substr(name, \
                     length(name) - length(needle) + 1) \
                   == needle)) {
          if (found == "")
            found = local_offset " " name_len " " \
              substr(hex, (pos + 46) * 2 + 1, name_len * 2) \
              " " comp_size " " uncomp_size
        }
        pos += 46 + name_len + extra_len + comment_len
      }
      if (pos != cd_size) exit
      if (found != "") print found, nonempty + 0
    }')
  [ -n "$match" ] || return 1
  set -- $match
  local_offset=$1; name_len=$2; name_hex=$3
  comp_size=$4; uncomp_size=$5; nonempty=$6
  if [ -z "$needle" ]; then
    # A directory of empty entries is a forged payload zip:
    # every entry extracts to nothing.
    [ "$nonempty" = 1 ]
    return
  fi
  # The matched entry must carry bytes: an empty Info.plist /
  # AndroidManifest.xml entry (or a directory entry wearing
  # the name) is not the payload. Zip64-saturated sizes live
  # in the extra field; the directory match is the evidence
  # available there, as with the local offset below.
  if [ "$uncomp_size" -eq 0 ]; then return 1; fi
  # A zip64 local offset lives in the extra field; the
  # directory match alone is the evidence available there.
  [ "$local_offset" -ne 4294967295 ] || return 0
  [ $((local_offset + 30 + name_len)) -le "$size" ] || return 1
  local_hex=$(tail -c +$((local_offset + 1)) "$path" 2>/dev/null |
    head -c $((30 + name_len)) | od -v -An -tx1 | tr -d ' \n')
  [ "${#local_hex}" -eq $(((30 + name_len) * 2)) ] || return 1
  [ "${local_hex:0:8}" = 504b0304 ] || return 1
  [ "$(hex_u16le "$local_hex" 26)" -eq "$name_len" ] || return 1
  [ "${local_hex:60}" = "$name_hex" ] || return 1
  # The entry data must lie before the central directory: a
  # directory claiming compressed bytes past the directory (or
  # past EOF) names data no unzip could extract.
  if [ "$comp_size" -ne 4294967295 ]; then
    local_extra=$(hex_u16le "$local_hex" 28)
    [ $((local_offset + 30 + name_len + local_extra + comp_size)) \
      -le "$cd_offset" ] || return 1
  fi
}

# require_zip <path> <label> <entry-name>: PK magic alone is a
# truncated/renamed zip, and the entry name in stored data is
# not an entry. The central directory must list the payload.
require_zip() {
  [ -f "$1" ] || return 0
  if ! tail -c 65558 "$1" 2>/dev/null |
       grep -aqF "$(printf 'PK\005\006')"; then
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
# Koko), but koko.exe -- or any exe carrying a valid appended
# bundle under another name -- is the single-file build itself.
# The workflow only bundles when app.plan staged, so one here
# without app.plan is stale staging hiding a usable build
# behind a NOT-A-BUILD label.
refusal_bundled_exe() {
  local exe rel lower
  while IFS= read -r -d '' exe; do
    lower=$(basename "$exe" | tr 'A-Z' 'a-z')
    if [ "$lower" != koko.exe ] && ! bundle_check "$exe"; then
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
        # face; TTF/OTF/TTC magic is the container evidence.
        require_magic_hex "$dir/fonts/$font" \
          "00010000 74727565 4f54544f 74746366" "fonts/$font"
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
      done < <(find "$dir" -type f \
        \( -iname '*.ttf' -o -iname '*.otf' -o -iname '*.ttc' \) \
        -print0 2>/dev/null)
      require_magic "$dir/exact-windows-form.exe" MZ exact-windows-form.exe
      require_magic "$dir/exact-windows.exe" MZ exact-windows.exe
      require_pe "$dir/exact-windows-form.exe" exact-windows-form.exe
      require_pe "$dir/exact-windows.exe" exact-windows.exe
      # Single-file double-click build: host + plan + dll +
      # fonts appended (scripts/bundle-windows-exe.py). It is
      # the file a tester actually opens, so it must be present
      # and larger than the bare host it wraps.
      require_file "$dir/koko.exe" "$MIN_EXE" koko.exe
      require_magic "$dir/koko.exe" MZ koko.exe
      require_pe "$dir/koko.exe" koko.exe
      require_bundle "$dir/koko.exe" koko.exe
      # The preview is inert without the logic module: the
      # README runs exact-windows.exe with EXACT_WINDOWS_MODULE
      # pointing at koko_logic.dll, and the workflow refuses to
      # stage app.plan without it. The verifier labelling a
      # dll-less (or stub-dll) tree real was the silent pass
      # the workflow check existed to paper over.
      require_file "$dir/koko_logic.dll" "$MIN_LIB" koko_logic.dll
      require_magic "$dir/koko_logic.dll" MZ koko_logic.dll
      require_pe "$dir/koko_logic.dll" koko_logic.dll
      status=real
      detail="Exact Windows preview bits present (data:/symbol: images render, routed text fields type, live refresh works; no degrade flag needed or exists (fork 348a723a19), koko.exe is the single-file double-click build (plan+dll+fonts bundled, no terminal or env vars); declared fetches/handlers, decorations, row insets, window-policy work; drag-over dispatch landed (fork 82036c8df3, device-untested); attachment upload body_from crosses the module seam (fork 8b8171150e, device-untested); untested on a real device, not a usable app claim yet)"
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
          require_pe "$payload" "$(safe_label "$payload")" ;;
        # Structural ELF/Mach-O, not magic alone: a padded
        # magic stub is not a library a loader can map.
        *.so|*.so.*)
          require_elf "$payload" "$(safe_label "$payload")" ;;
        *.dylib|*.dylib.*)
          require_macho "$payload" "$(safe_label "$payload")" ;;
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
          require_pe "$payload" "$rel" ;;
        *.zip|*.msix|*.apk|*.aab)
          require_magic "$payload" PK "$rel"
          zip_cd_has_entry "$payload" "" ||
            problems="$problems bad-zip:$rel(no-central-directory)" ;;
        *.msi)
          require_magic_hex "$payload" "d0cf11e0" "$rel" ;;
        *.so|*.so.*)
          require_elf "$payload" "$rel" ;;
        *.dylib|*.dylib.*)
          require_macho "$payload" "$rel" ;;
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
