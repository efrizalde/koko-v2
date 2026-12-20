#!/usr/bin/env bash
# Collect release artifacts produced by an Exact native verb into
# dist/<platform>/ and write SHA-256 checksums next to them.
#
# Usage: collect-artifacts.sh <windows|android> [search-root] [artifact]
#
# The Exact native verbs build in a generated workspace under the
# app directory and report the artifact's absolute path with
# `--json`; pass that path as [artifact] when known (Windows).
# Without it, this script searches by extension instead of
# hard-coding a framework-owned output path. It fails loudly when
# nothing is found: a release job must never upload an empty or
# fabricated artifact.
set -euo pipefail

if [ $# -lt 1 ] || [ $# -gt 3 ]; then
  echo "usage: collect-artifacts.sh <windows|android> [search-root] [artifact]" >&2
  exit 2
fi
platform=$1
# No :- default: an explicit empty search root is a caller
# bug, not a request for the default tree.
root="${2-apps/koko}"
artifact="${3:-}"
out="dist/$platform"
# An explicit empty root/artifact is a caller bug, not a request
# for the default tree / search mode: an empty artifact silently
# searched the root and collected whatever stale bits it found.
if [ $# -ge 2 ] && [ -z "$root" ]; then
  echo "error: search root is empty" >&2; exit 2
fi
if [ $# -ge 3 ] && [ -z "$artifact" ]; then
  echo "error: artifact path is empty" >&2; exit 2
fi

case "$platform" in
  windows) patterns=('*.exe' '*.msi' '*.msix') ;;
  android) patterns=('*.apk' '*.aab') ;;
  *) echo "unknown platform: $platform" >&2; exit 2 ;;
esac

# The staging dir is wiped below; refuse inputs inside it rather
# than deleting the very artifact/search tree we were handed.
# Compare canonical paths: "./dist/windows", an absolute path,
# "dist/../dist/windows", or a symlinked parent must not slip
# past a prefix check on the spelling the caller happened to use.
canon() { # <path> -> absolute, ./.. resolved, symlinks resolved
  # for the part that exists (the leaf may not exist yet).
  local path=$1 dir base target hops=0
  case "$path" in
    /*) ;;
    *) path="$PWD/$path" ;;
  esac
  # Resolve a leaf symlink too: an artifact link outside the
  # staging dir pointing into it would pass a spelling check,
  # then the staging wipe deletes its target before the copy.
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
  dir=$(dirname "$path")
  base=$(basename "$path")
  if [ -d "$dir" ]; then
    printf '%s/%s\n' "$(cd "$dir" && pwd -P)" "$base"
    return
  fi
  # Nothing exists: resolve . and .. lexically.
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
staging_canon=$(canon "$out")
for input in "$artifact" "$root"; do
  [ -n "$input" ] || continue
  case "$(canon "$input")" in
    "$staging_canon"|"$staging_canon"/*)
      echo "error: input $input is inside staging dir $out" >&2
      exit 2 ;;
  esac
done
# Newline/backslash in an artifact name corrupts the checksum
# listing (and the duplicate-name check below); refuse outright,
# as verify-mvp-artifact.sh does for staged artifacts.
case "$(basename "$artifact")" in
  *$'\n'*|*$'\r'*|*\\*)
    echo "error: artifact name has newline/CR/backslash: $artifact" >&2
    exit 2 ;;
esac
if [ -z "$artifact" ] && [ ! -d "$root" ]; then
  echo "error: search root is not a directory: $root" >&2
  exit 2
fi
if [ -z "$artifact" ]; then
  # Searching inside the framework checkout itself (any
  # spelling) would collect the framework's own binaries as
  # the app; the prune in the search only covers a checkout
  # nested under the root.
  case "$(canon "$root")" in
    */.exact/checkout|*/.exact/checkout/*)
      echo "error: search root is inside the framework checkout: $root" >&2
      exit 2 ;;
  esac
fi

# Little-endian field readers over a hex string.
hex_u16le() { # <hex> <byte-offset>
  local h=$1 o=$(($2 * 2))
  printf '%d' $((16#${h:o+2:2}${h:o:2}))
}
hex_u32le() { # <hex> <byte-offset>
  local h=$1 o=$(($2 * 2))
  printf '%d' $((16#${h:o+6:2}${h:o+4:2}${h:o+2:2}${h:o:2}))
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
  size=$(wc -c < "$path" 2>/dev/null | tr -d ' ')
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

# Extension is not content: a text file renamed .exe/.apk
# passed the extension and non-empty checks and was
# checksummed as the distributable. Check the container
# magic every real artifact of these kinds carries.
check_magic() { # <path>
  local lower hex want
  lower=$(printf '%s' "$1" | tr 'A-Z' 'a-z')
  case "$lower" in
    *.exe|*.dll) want=4d5a ;;            # MZ
    *.msi) want=d0cf11e0 ;;              # OLE compound file
    *.msix|*.apk|*.aab) want=504b ;;    # PK zip
    *) return 0 ;;
  esac
  hex=$(head -c 4 "$1" 2>/dev/null | od -An -tx1 | tr -d ' \n')
  case "$hex" in
    "$want"*) ;;
    *)
      echo "error: file has wrong magic (want $want): $1" >&2
      exit 1 ;;
  esac
  # Magic alone is a stub: MZ with no PE signature, a PE
  # signature with no COFF header/sections behind it, or PK
  # whose central directory does not list the payload entry
  # (the name in stored data is not an entry) is a truncated
  # or renamed container, not a distributable.
  case "$lower" in
    *.exe|*.dll)
      local off_hex off sig size coff machine sections opt_size
      local opt_magic table_start table_end i sec raw_size raw_ptr
      local have_raw=0
      off_hex=$(dd if="$1" bs=1 skip=60 count=4 2>/dev/null |
        od -An -tx1 | tr -d ' \n')
      size=$(wc -c < "$1" 2>/dev/null | tr -d ' ')
      case "$size" in ''|*[!0-9]*) size=0 ;; esac
      if [ "${#off_hex}" -ne 8 ]; then
        echo "error: PE file has no DOS header: $1" >&2; exit 1
      fi
      off=$((16#${off_hex:6:2}${off_hex:4:2}${off_hex:2:2}${off_hex:0:2}))
      sig=$(dd if="$1" bs=1 skip="$off" count=4 2>/dev/null |
        od -An -tx1 | tr -d ' \n')
      if [ "$off" -lt 64 ] || [ $((off + 24)) -gt "$size" ] ||
         [ "$sig" != 50450000 ]; then
        echo "error: PE file has no PE signature: $1" >&2; exit 1
      fi
      coff=$(dd if="$1" bs=1 skip=$((off + 4)) count=20 2>/dev/null |
        od -An -tx1 | tr -d ' \n')
      if [ "${#coff}" -ne 40 ]; then
        echo "error: PE file has no COFF header: $1" >&2; exit 1
      fi
      machine=$(hex_u16le "$coff" 0)
      sections=$(hex_u16le "$coff" 2)
      opt_size=$(hex_u16le "$coff" 16)
      if [ "$machine" -eq 0 ] || [ "$sections" -lt 1 ] ||
         [ "$sections" -gt 96 ] || [ "$opt_size" -lt 2 ]; then
        echo "error: PE file has a bad COFF header: $1" >&2; exit 1
      fi
      # IMAGE_FILE_DLL must match the extension: an exe image
      # renamed .dll (or the reverse) is a PE the loader
      # refuses, checksummed here as the distributable.
      local characteristics
      characteristics=$(hex_u16le "$coff" 18)
      case "$lower" in
        *.dll)
          if [ $((characteristics & 8192)) -eq 0 ]; then
            echo "error: .dll has no DLL characteristic: $1" >&2
            exit 1
          fi ;;
        *.exe)
          if [ $((characteristics & 8192)) -ne 0 ]; then
            echo "error: .exe carries the DLL characteristic: $1" >&2
            exit 1
          fi ;;
      esac
      opt_magic=$(dd if="$1" bs=1 skip=$((off + 24)) count=2 \
        2>/dev/null | od -An -tx1 | tr -d ' \n')
      case "$opt_magic" in
        0b01|0b02|0701) ;;
        *)
          echo "error: PE file has a bad optional header: $1" >&2
          exit 1 ;;
      esac
      table_start=$((off + 24 + opt_size))
      table_end=$((table_start + sections * 40))
      if [ "$table_end" -gt "$size" ]; then
        echo "error: PE section table is outside the file: $1" >&2
        exit 1
      fi
      i=0
      while [ "$i" -lt "$sections" ]; do
        sec=$(dd if="$1" bs=1 skip=$((table_start + i * 40)) \
          count=40 2>/dev/null | od -An -tx1 | tr -d ' \n')
        if [ "${#sec}" -eq 80 ]; then
          raw_size=$(hex_u32le "$sec" 16)
          raw_ptr=$(hex_u32le "$sec" 20)
          if [ "$raw_size" -gt 0 ] &&
             [ "$raw_ptr" -ge "$table_end" ] &&
             [ $((raw_ptr + raw_size)) -le "$size" ]; then
            have_raw=1
          fi
        fi
        i=$((i + 1))
      done
      if [ "$have_raw" -ne 1 ]; then
        echo "error: PE file has no section data in file: $1" >&2
        exit 1
      fi
      ;;
    *.msix|*.apk|*.aab)
      if ! tail -c 65558 "$1" 2>/dev/null |
           grep -aqF "$(printf 'PK\005\006')"; then
        echo "error: zip artifact is truncated (no end of central directory): $1" >&2
        exit 1
      fi
      case "$lower" in
        *.msix) entry=AppxManifest.xml ;;
        *) entry=AndroidManifest.xml ;;
      esac
      if ! zip_cd_has_entry "$1" "$entry"; then
        echo "error: zip artifact central directory has no $entry entry: $1" >&2
        exit 1
      fi
      ;;
  esac
}

# check_windows_name <relative-path>: reserved device names,
# trailing dot/space components, the Windows-invalid set
# <>:"|?* (a colon is an alternate-data-stream separator, so
# koko:evil.exe extracts as a stream of koko, not the app) and
# control characters cannot survive extraction on Windows
# under the name the checksums describe.
check_windows_name() {
  local rel=$1 component comp_base old_ifs=$IFS
  case "$rel" in
    *[\<\>\:\"\|?*]*)
      echo "error: name has Windows-invalid characters: $rel" >&2
      exit 1 ;;
    *[$'\x01'-$'\x08'$'\x0a'-$'\x1f'$'\x7f']*)
      echo "error: name has control characters: $rel" >&2
      exit 1 ;;
  esac
  IFS=/; set -f
  for component in $rel; do
    case "$component" in
      *.|*' ')
        IFS=$old_ifs; set +f
        echo "error: name has trailing dot/space component: $rel" >&2
        exit 1 ;;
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
        IFS=$old_ifs; set +f
        echo "error: name is a Windows reserved device name: $rel" >&2
        exit 1 ;;
    esac
  done
  IFS=$old_ifs; set +f
}

# check_artifact_size <path>: non-empty + container structure
# still counted a few-KB PE/zip stub as the distributable; the
# verifier's payload floor for the logic library alone is
# 100 KiB, and a distributable carrying the app cannot be
# smaller than the library it embeds.
check_artifact_size() {
  local size
  size=$(wc -c < "$1" 2>/dev/null | tr -d ' ')
  case "$size" in
    ''|*[!0-9]*)
      echo "error: cannot size artifact: $1" >&2; exit 1 ;;
  esac
  if [ "$size" -lt 102400 ]; then
    echo "error: artifact is trivially small (${size}B < 102400B): $1" >&2
    exit 1
  fi
}

# check_stem <path>: a distributable named only by its
# extension (.exe, .dll) has no name to ship under; the
# extension patterns match it and it checksummed as the app.
check_stem() {
  local name
  name=$(basename "$1")
  if [ -z "${name%.*}" ]; then
    echo "error: artifact name is only an extension: $1" >&2
    exit 1
  fi
}

# Runtime files Exact ships beside the executable (assets/,
# deck/, shaders/, redistributable DLLs) are part of the
# artifact; a lone .exe without them may not run. Collected
# for explicit and search-found artifacts alike: the search
# path used to checksum a lone exe as a complete artifact.
collected_sidecar_sources=""
collect_sidecars() { # <artifact-dir>
  local dir=$1 sidecar name entry lower existing
  local seen_entry_lower entry_lower
  # Case-insensitive names: the artifact search accepts
  # KOKO.EXE, so a RUNTIME.DLL / Assets sidecar beside it must
  # not be invisible here and ship missing from the artifact.
  for sidecar in "$dir"/* "$dir"/.[!.]*; do
    [ -e "$sidecar" ] || [ -L "$sidecar" ] || continue
    name=$(basename "$sidecar")
    lower=$(printf '%s' "$name" | tr 'A-Z' 'a-z')
    case "$lower" in
      *.dll|assets|deck|shaders) ;;
      *) continue ;;
    esac
    # A broken symlink sidecar fails [ -e ] and used to be
    # skipped silently: the artifact then ships without the
    # runtime file it was staged with. Same for an empty dll
    # or an empty assets/deck/shaders tree -- present in name,
    # absent in substance, and invisible in the checksums.
    if [ -L "$sidecar" ] && [ ! -e "$sidecar" ]; then
      echo "error: sidecar is a broken symlink: $sidecar" >&2
      exit 1
    fi
    # Type is part of the sidecar contract: a directory wearing
    # runtime.dll (or a regular file named assets) copied as-is
    # and checksummed, but no loader opens it as the runtime.
    case "$lower" in
      *.dll)
        if [ ! -f "$sidecar" ]; then
          echo "error: sidecar dll is not a regular file: $sidecar" >&2
          exit 1
        fi ;;
      assets|deck|shaders)
        if [ ! -d "$sidecar" ]; then
          echo "error: sidecar $name is not a directory: $sidecar" >&2
          exit 1
        fi ;;
    esac
    # Duplicate names compare case-insensitively: a.dll and
    # A.DLL are distinct here but overwrite each other on a
    # Windows extraction, exactly like duplicate artifacts.
    # Dotfile sidecars (.runtime.dll) count too: the plain
    # glob missed them and a second copy silently overwrote
    # the first in the staging dir.
    for existing in "$out"/* "$out"/.[!.]*; do
      [ -e "$existing" ] || [ -L "$existing" ] || continue
      [ "$(basename "$existing" | tr 'A-Z' 'a-z')" = "$lower" ] || continue
      # Same sidecar beside two search-found artifacts in one
      # directory: already collected. A different directory's
      # same-named sidecar would silently overwrite/merge.
      case $'\n'"$collected_sidecar_sources"$'\n' in
        *$'\n'"$sidecar"$'\n'*) continue 2 ;;
      esac
      echo "error: duplicate sidecar name $name (from $sidecar)" >&2
      echo "collecting would silently overwrite/merge sidecars;" >&2
      echo "pass the intended artifact path explicitly" >&2
      exit 1
    done
    if [ -f "$sidecar" ] && [ ! -s "$sidecar" ]; then
      echo "error: sidecar is empty: $sidecar" >&2
      exit 1
    fi
    if [ -d "$sidecar" ] &&
       [ -z "$(find -L "$sidecar" -type f -print -quit 2>/dev/null)" ]; then
      echo "error: sidecar directory has no files: $sidecar" >&2
      exit 1
    fi
    # A .dll sidecar with no MZ magic is not a runtime library,
    # however it was named.
    if [ -f "$sidecar" ]; then
      check_stem "$sidecar"
      check_magic "$sidecar"
    fi
    # Names anywhere in a sidecar tree land in SHA256SUMS;
    # newline/CR/backslash corrupts or escapes that listing
    # exactly as it would for the artifact itself. Symlinks and
    # special files inside the tree were copied as-is and then
    # omitted from SHA256SUMS (find -type f): unchecksummed
    # payload, or a broken link shipping as a runtime file.
    # Symlinks to real files/dirs are dereferenced by cp -RL
    # below so the artifact is self-contained and checksummed;
    # anything else (broken link, FIFO, socket) is an error.
    seen_entry_lower=""
    while IFS= read -r -d '' entry; do
      case "${entry#"$dir"/}" in
        *$'\n'*|*$'\r'*|*\\*)
          echo "error: sidecar name has newline/CR/backslash: $sidecar" >&2
          exit 1 ;;
      esac
      check_windows_name "${entry#"$dir"/}"
      # Case-only duplicates inside the tree (assets/A.txt
      # beside assets/a.txt) overwrite each other on a
      # Windows extraction, exactly like top-level duplicates.
      entry_lower=$(printf '%s' "${entry#"$dir"/}" | tr 'A-Z' 'a-z')
      case $'\n'"$seen_entry_lower"$'\n' in
        *$'\n'"$entry_lower"$'\n'*)
          echo "error: case-duplicate name inside sidecar: $entry" >&2
          exit 1 ;;
        *) seen_entry_lower="$seen_entry_lower"$'\n'"$entry_lower" ;;
      esac
      if [ -L "$entry" ]; then
        if [ ! -f "$entry" ] && [ ! -d "$entry" ]; then
          echo "error: sidecar entry is a broken/special symlink: $entry" >&2
          exit 1
        fi
      elif [ ! -f "$entry" ] && [ ! -d "$entry" ]; then
        echo "error: sidecar entry is a special file: $entry" >&2
        exit 1
      fi
      # Payload files anywhere in the sidecar tree (the top
      # .dll, a helper .exe/.dll nested in assets/) clear the
      # same magic + 100 KiB floor as the artifact itself: a
      # stub runtime.dll or garbage assets/evil.dll was copied
      # and checksummed as part of the distributable while the
      # verifier's extra-payload scan would reject the same
      # tree. Symlinks are followed here; cp -RL dereferences.
      if [ -f "$entry" ]; then
        entry_lower=$(basename "$entry" | tr 'A-Z' 'a-z')
        case "$entry_lower" in
          *.exe|*.dll|*.msi|*.msix|*.apk|*.aab|*.so|*.so.*|\
          *.dylib|*.dylib.*)
            check_stem "$entry"
            check_magic "$entry"
            check_artifact_size "$entry" ;;
        esac
      fi
    done < <(find "$sidecar" -print0 2>/dev/null)
    cp -RL "$sidecar" "$out/"
    echo "collected sidecar: $sidecar"
    collected_sidecar_sources="$collected_sidecar_sources"$'\n'"$sidecar"
  done
}

# Start from an empty staging dir: a stale artifact from an
# earlier run must never be checksummed/uploaded as this run's.
rm -rf "$out"
mkdir -p "$out"
found=0
if [ -n "$artifact" ]; then
  [ -f "$artifact" ] || { echo "error: artifact not found: $artifact" >&2; exit 1; }
  # An explicit path bypasses the extension search, so check it
  # here: collecting an .apk (or an empty stub) as the Windows
  # artifact would checksum and upload the wrong bits.
  lower=$(printf '%s' "$artifact" | tr 'A-Z' 'a-z')
  ext_ok=0
  for pattern in "${patterns[@]}"; do
    # shellcheck disable=SC2254
    case "$lower" in $pattern) ext_ok=1 ;; esac
  done
  if [ "$ext_ok" -ne 1 ]; then
    echo "error: artifact $artifact does not match $platform (${patterns[*]})" >&2
    exit 1
  fi
  [ -s "$artifact" ] || { echo "error: artifact is empty: $artifact" >&2; exit 1; }
  check_windows_name "$(basename "$artifact")"
  check_stem "$artifact"
  check_magic "$artifact"
  check_artifact_size "$artifact"
  cp "$artifact" "$out/"
  echo "collected: $artifact"
  found=$((found + 1))
  # Sidecars live beside the real file: an artifact symlink's
  # own directory holds whatever the link was staged with,
  # not the runtime files the executable needs.
  collect_sidecars "$(dirname "$(canon "$artifact")")"
fi
if [ -z "$artifact" ]; then
  # List first, copy second: a find failure (unreadable subtree)
  # must fail loudly instead of vanishing into a process
  # substitution, and two same-named artifacts in different
  # directories must not silently overwrite each other in dist/.
  list=$(mktemp "${TMPDIR:-/tmp}/koko-collect.XXXXXX")
  trap 'rm -f "$list"' EXIT
  for pattern in "${patterns[@]}"; do
    # Exclude the framework checkout: its own binaries are not the app.
    # Both prune spellings: root=".exact" yields paths starting
    # ".exact/checkout", which '*/.exact/checkout' does not match.
    # -iname: a KOKO.EXE the explicit path accepts (it lowercases
    # before matching) must not be invisible to the search.
    # Symlinked hits are listed too and rejected below: -type f
    # alone silently skipped one beside a real artifact.
    find "$root" \( -path '*/.exact/checkout' \
        -o -path '.exact/checkout' \) -prune -o \
      \( -type f -o -type l \) -iname "$pattern" -print0 >> "$list" || {
      echo "error: search under $root failed" >&2
      exit 1
    }
  done
  seen=""
  while IFS= read -r -d '' file; do
    # Case-insensitive: Koko.exe and koko.exe are distinct here
    # but overwrite each other on a Windows extraction.
    name=$(basename "$file" | tr 'A-Z' 'a-z')
    case $'\n'"$seen"$'\n' in
      *$'\n'"$name"$'\n'*)
        echo "error: duplicate artifact name $name under $root" >&2
        echo "collecting would silently overwrite one with the other;" >&2
        echo "pass the intended artifact path explicitly" >&2
        exit 1
        ;;
    esac
    seen="$seen"$'\n'"$name"
  done < "$list"
  while IFS= read -r -d '' file; do
    # The explicit-artifact path rejects empty files; a search
    # hit must not get a weaker check and checksum a stub.
    [ -s "$file" ] || {
      echo "error: artifact is empty: $file" >&2
      exit 1
    }
    if [ -L "$file" ]; then
      echo "error: search-found artifact is a symlink: $file" >&2
      echo "pass the intended artifact path explicitly" >&2
      exit 1
    fi
    check_windows_name "$(basename "$file")"
    check_stem "$file"
    check_magic "$file"
    case "$(basename "$file")" in
      *$'\n'*|*$'\r'*|*\\*)
        echo "error: artifact name has newline/CR/backslash: $file" >&2
        exit 1 ;;
    esac
    check_artifact_size "$file"
    cp "$file" "$out/"
    echo "collected: $file"
    found=$((found + 1))
    collect_sidecars "$(dirname "$file")"
  done < "$list"
fi

if [ "$found" -eq 0 ]; then
  echo "error: no $platform artifact (${patterns[*]}) under $root" >&2
  echo "the native verb did not produce a distributable file;" >&2
  echo "see docs/release-checklist.md before changing this script" >&2
  exit 1
fi

# Checksums in sha256sum format so users can verify with
# `sha256sum -c SHA256SUMS.txt` (or Get-FileHash on Windows).
(
  cd "$out"
  if command -v sha256sum >/dev/null 2>&1; then
    # Only the top-level sums file is excluded: a nested
    # assets/SHA256SUMS.txt is payload, and excluding it by
    # basename shipped it unchecksummed.
    find . -type f ! -path ./SHA256SUMS.txt -print0 \
      | sort -z | xargs -0 sha256sum -- > SHA256SUMS.txt
  else
    # Git Bash on windows-latest ships sha256sum; this fallback is
    # for a bare MSYS2/MinGW shell without coreutils.
    find . -type f ! -path ./SHA256SUMS.txt | sort | while IFS= read -r f; do
      # printf, not sed "s|$|  $f|": a filename containing & or |
      # would corrupt (or inject into) the checksum line.
      hash=$(certutil -hashfile "$f" SHA256 | sed -n '2p' | tr -d ' \r')
      # A failed/localised certutil run yields an empty or
      # non-hex second line; writing it anyway would ship a
      # SHA256SUMS that verifies nothing, with exit 0.
      case "$hash" in
        *[!0-9a-fA-F]*|'')
          echo "error: certutil gave no SHA-256 for $f" >&2
          exit 1 ;;
      esac
      if [ "${#hash}" -ne 64 ]; then
        echo "error: certutil gave no SHA-256 for $f" >&2
        exit 1
      fi
      printf '%s  %s\n' "$hash" "$f"
    done > SHA256SUMS.txt
  fi
  cat SHA256SUMS.txt
)
