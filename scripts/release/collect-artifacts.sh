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

hex_u64le() { # <hex> <byte-offset>: -1 past 2^47 (no user image)
  local h=$1 o=$(($2 * 2)) hi
  hi=$(hex_u32le "$h" $(($2 + 4)))
  if [ "$hi" -gt 32767 ]; then
    printf '%d' -1
  else
    printf '%d' $((hi * 4294967296 + $(hex_u32le "$h" "$2")))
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

# Identity gates mirrored from verify-mvp-artifact.sh /
# dry-run.sh (quality43/44): structure alone counted any
# DLL-characteristic PE as koko_logic.dll, any loadable
# library as libkoko_logic.so/.dylib, and any padded exe
# (or another app's Inno installer) as koko-setup.exe.
# Collect checksummed all three as the distributable.
# Keep these copies in step with the verifier's.

size_of() { { wc -c < "$1"; } 2>/dev/null | tr -d ' '; }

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

# Extension is not content: a text file renamed .exe/.apk
# passed the extension and non-empty checks and was
# checksummed as the distributable. Check the container
# magic every real artifact of these kinds carries.
check_magic() { # <path>
  # entry must stay local: collect_sidecars walks its tree in
  # $entry and size-checks it after check_magic returns, so
  # the zip branch assigning entry= clobbered the caller's
  # path (nested apk/msix already hit this).
  local lower hex want name entry
  lower=$(printf '%s' "$1" | tr 'A-Z' 'a-z')
  name=$(basename "$lower")
  case "$lower" in
    *.exe|*.dll) want=4d5a ;;            # MZ
    *.msi) want=d0cf11e0 ;;              # OLE compound file
    *.msix|*.apk|*.aab|*.zip) want=504b ;; # PK zip
    *.so|*.so.*) want=7f454c46 ;;        # ELF
    # Mach-O magics are four spellings (thin/fat, both
    # endian); macho_ok below is the gate, no single prefix.
    *.dylib|*.dylib.*) want= ;;
    *) return 0 ;;
  esac
  if [ -n "$want" ]; then
    hex=$(head -c 4 "$1" 2>/dev/null | od -An -tx1 | tr -d ' \n')
    case "$hex" in
      "$want"*) ;;
      *)
        echo "error: file has wrong magic (want $want): $1" >&2
        exit 1 ;;
    esac
  fi
  # Magic alone is a stub: MZ with no PE signature, a PE
  # signature with no COFF header/sections behind it, or PK
  # whose central directory does not list the payload entry
  # (the name in stored data is not an entry) is a truncated
  # or renamed container, not a distributable.
  case "$lower" in
    *.exe|*.dll)
      local off_hex off sig size coff machine sections opt_size
      local opt_magic table_start table_end i sec raw_size raw_ptr
      local have_raw=0 entry_hex entry_rva entry_ok=0 vsize va
      local sec_chars span subsystem_hex subsystem
      local opt_hex opt_read dirs_at num_dirs image_base
      local section_align file_align win32_version size_of_image
      local size_of_headers stack_reserve stack_commit
      local heap_reserve heap_commit loader_flags headers_mapped
      local mapped image_end min_raw sec_ranges dir_i dir_rva
      local dir_size dir_ok rest cert_hex cert_len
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
      if [ "$off" -lt 64 ] || [ $((off % 4)) -ne 0 ] || [ $((off + 24)) -gt "$size" ] ||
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
      if [ $((characteristics & 2)) -eq 0 ]; then
        echo "error: PE file has no executable characteristic: $1" >&2
        exit 1
      fi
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
      # PE32/PE32+ only (ROM is not a Win32 image), optional
      # header long enough for the standard+Windows fields,
      # magic matching the machine width: see the verifier.
      case "$opt_magic" in
        0b01)
          case "$machine" in
            332|448|452|496|20530|25138) ;;
            *) echo "error: PE machine/optional-header mismatch: $1" >&2
               exit 1 ;;
          esac
          [ "$opt_size" -ge 96 ] || {
            echo "error: PE optional header is truncated: $1" >&2
            exit 1; } ;;
        0b02)
          case "$machine" in
            34404|43620|42561|42574|512|20580|20776|25188) ;;
            *) echo "error: PE machine/optional-header mismatch: $1" >&2
               exit 1 ;;
          esac
          [ "$opt_size" -ge 112 ] || {
            echo "error: PE optional header is truncated: $1" >&2
            exit 1; } ;;
        *)
          echo "error: PE file has a bad optional header: $1" >&2
          exit 1 ;;
      esac
      entry_hex=$(dd if="$1" bs=1 skip=$((off + 40)) count=4 \
        2>/dev/null | od -An -tx1 | tr -d ' \n')
      [ "${#entry_hex}" -eq 8 ] || {
        echo "error: PE optional header is truncated: $1" >&2; exit 1; }
      entry_rva=$(hex_u32le "$entry_hex" 0)
      # Subsystem must be Windows GUI (2) or console (3): a
      # native/EFI image checksummed here as the distributable
      # is a PE the loader refuses as a Win32 app.
      subsystem_hex=$(dd if="$1" bs=1 skip=$((off + 92)) count=2 \
        2>/dev/null | od -An -tx1 | tr -d ' \n')
      [ "${#subsystem_hex}" -eq 4 ] || {
        echo "error: PE optional header is truncated: $1" >&2; exit 1; }
      subsystem=$(hex_u16le "$subsystem_hex" 0)
      case "$subsystem" in
        2|3) ;;
        *) echo "error: PE subsystem $subsystem is not Windows GUI/console: $1" >&2
           exit 1 ;;
      esac
      table_start=$((off + 24 + opt_size))
      table_end=$((table_start + sections * 40))
      if [ "$table_end" -gt "$size" ]; then
        echo "error: PE section table is outside the file: $1" >&2
        exit 1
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
      opt_hex=$(dd if="$1" bs=1 \
        skip=$((off + 24)) count="$opt_read" 2>/dev/null |
        od -v -An -tx1 | tr -d ' \n')
      if [ "${#opt_hex}" -ne $((opt_read * 2)) ]; then
        echo "error: PE optional header/data directory is invalid (truncated-optional-header): $1" >&2; exit 1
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
        echo "error: PE optional header/data directory is invalid (bad-data-directory-count): $1" >&2; exit 1
      fi
      section_align=$(hex_u32le "$opt_hex" 32)
      file_align=$(hex_u32le "$opt_hex" 36)
      win32_version=$(hex_u32le "$opt_hex" 48)
      size_of_image=$(hex_u32le "$opt_hex" 56)
      size_of_headers=$(hex_u32le "$opt_hex" 60)
      if [ "$image_base" -le 0 ] ||
         [ $((image_base % 65536)) -ne 0 ]; then
        echo "error: PE optional header/data directory is invalid (bad-image-base): $1" >&2; exit 1
      fi
      if [ "$file_align" -lt 512 ] || [ "$file_align" -gt 65536 ] ||
         [ $((file_align & (file_align - 1))) -ne 0 ] ||
         [ "$section_align" -le 0 ] ||
         [ $((section_align & (section_align - 1))) -ne 0 ] ||
         [ "$section_align" -lt "$file_align" ] ||
         { [ "$section_align" -lt 4096 ] &&
           [ "$section_align" -ne "$file_align" ]; }; then
        echo "error: PE optional header/data directory is invalid (bad-alignment): $1" >&2; exit 1
      fi
      if [ "$win32_version" -ne 0 ] || [ "$loader_flags" -ne 0 ]; then
        echo "error: PE optional header/data directory is invalid (reserved-optional-field): $1" >&2; exit 1
      fi
      if [ "$size_of_headers" -lt "$table_end" ] ||
         [ $((size_of_headers % file_align)) -ne 0 ] ||
         [ "$size_of_headers" -gt "$size" ]; then
        echo "error: PE optional header/data directory is invalid (bad-size-of-headers): $1" >&2; exit 1
      fi
      headers_mapped=$(( (size_of_headers + section_align - 1) /
        section_align * section_align ))
      if [ $((size_of_image % section_align)) -ne 0 ] ||
         [ "$size_of_image" -lt "$headers_mapped" ]; then
        echo "error: PE optional header/data directory is invalid (bad-size-of-image): $1" >&2; exit 1
      fi
      if [ "$stack_reserve" -le 0 ] || [ "$stack_commit" -le 0 ] ||
         [ "$stack_commit" -gt "$stack_reserve" ] ||
         [ "$heap_reserve" -le 0 ] || [ "$heap_commit" -le 0 ] ||
         [ "$heap_commit" -gt "$heap_reserve" ]; then
        echo "error: PE optional header/data directory is invalid (bad-stack-heap): $1" >&2; exit 1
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
        sec=$(dd if="$1" bs=1 skip=$((table_start + i * 40)) \
          count=40 2>/dev/null | od -An -tx1 | tr -d ' \n')
        if [ "${#sec}" -ne 80 ]; then
          echo "error: PE section table/data is outside or overlapping: $1" >&2; exit 1
        fi
        vsize=$(hex_u32le "$sec" 8)
        va=$(hex_u32le "$sec" 12)
        raw_size=$(hex_u32le "$sec" 16)
        raw_ptr=$(hex_u32le "$sec" 20)
        sec_chars=$(hex_u32le "$sec" 36)
        span=$vsize
        [ "$raw_size" -gt "$span" ] && span=$raw_size
        # Mapped span: virtual size rounded to
        # SectionAlignment (raw size when virtual is 0);
        # raw bytes past it are not mapped however real
        # they look in the file.
        mapped=$vsize
        [ "$mapped" -eq 0 ] && mapped=$raw_size
        mapped=$(( (mapped + section_align - 1) /
          section_align * section_align ))
        if [ "$raw_size" -gt 0 ]; then
          if [ "$raw_ptr" -lt "$table_end" ] ||
             [ $((raw_ptr % file_align)) -ne 0 ] ||
             [ $((raw_ptr + raw_size)) -gt "$size" ]; then
            echo "error: PE section table/data is outside or overlapping: $1" >&2; exit 1
          fi
          have_raw=1
          if [ "$min_raw" -eq 0 ] ||
             [ "$raw_ptr" -lt "$min_raw" ]; then
            min_raw=$raw_ptr
          fi
          for range in $raw_ranges; do
            if [ "$raw_ptr" -lt "${range##*:}" ] &&
               [ "${range%%:*}" -lt $((raw_ptr + raw_size)) ]; then
              echo "error: PE section table/data is outside or overlapping: $1" >&2; exit 1
            fi
          done
          raw_ranges="$raw_ranges $raw_ptr:$((raw_ptr + raw_size))"
        fi
        if [ "$span" -gt 0 ]; then
          if [ "$va" -eq 0 ] ||
             [ $((va % section_align)) -ne 0 ] ||
             [ "$va" -lt "$headers_mapped" ] ||
             [ $((va + mapped)) -gt 4294967296 ]; then
            echo "error: PE section table/data is outside or overlapping: $1" >&2; exit 1
          fi
          for range in $va_ranges; do
            if [ "$va" -lt "${range##*:}" ] &&
               [ "${range%%:*}" -lt $((va + mapped)) ]; then
              echo "error: PE section table/data is outside or overlapping: $1" >&2; exit 1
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
        echo "error: PE file has no section data in file: $1" >&2
        exit 1
      fi
      # Entry point in an executable section's raw bytes (a
      # dll may have entry 0; an exe may not): see verifier.
      if [ "$entry_ok" -ne 1 ]; then
        case "$lower" in
          *.dll) [ "$entry_rva" -eq 0 ] || {
            echo "error: PE entry point outside executable section: $1" >&2
            exit 1; } ;;
          *) echo "error: PE entry point outside executable section: $1" >&2
             exit 1 ;;
        esac
      fi

      if [ "$size_of_image" -lt "$image_end" ]; then
        echo "error: PE optional header/data directory is invalid (bad-size-of-image): $1" >&2; exit 1
      fi
      if [ "$min_raw" -gt 0 ] &&
         [ "$size_of_headers" -gt "$min_raw" ]; then
        echo "error: PE optional header/data directory is invalid (bad-size-of-headers): $1" >&2; exit 1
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
                echo "error: PE optional header/data directory is invalid (certificate-table-outside-file): $1" >&2; exit 1
              fi
              for range in $raw_ranges; do
                if [ "$dir_rva" -lt "${range##*:}" ] &&
                   [ "${range%%:*}" -lt $((dir_rva + dir_size)) ]; then
                  echo "error: PE optional header/data directory is invalid (certificate-table-outside-file): $1" >&2; exit 1
                fi
              done
              cert_hex=$(dd if="$1" bs=1 \
                skip=$((dir_rva)) count=4 2>/dev/null |
                od -An -tx1 | tr -d ' \n')
              if [ "${#cert_hex}" -ne 8 ]; then
                echo "error: PE optional header/data directory is invalid (certificate-table-outside-file): $1" >&2; exit 1
              fi
              cert_len=$(hex_u32le "$cert_hex" 0)
              if [ "$cert_len" -lt 8 ] ||
                 [ $((cert_len % 8)) -ne 0 ] ||
                 [ "$cert_len" -gt "$dir_size" ]; then
                echo "error: PE optional header/data directory is invalid (bad-certificate-length): $1" >&2; exit 1
              fi
            fi ;;
          7|15)
            if [ "$dir_rva" -ne 0 ] || [ "$dir_size" -ne 0 ]; then
              echo "error: PE optional header/data directory is invalid (reserved-data-directory): $1" >&2; exit 1
            fi ;;
          8)
            if [ "$dir_size" -ne 0 ]; then
              echo "error: PE optional header/data directory is invalid (bad-global-pointer-directory): $1" >&2; exit 1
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
                { echo "error: PE optional header/data directory is invalid (bad-global-pointer-directory): $1" >&2; exit 1 ; }
            fi ;;
          *)
            if { [ "$dir_rva" -eq 0 ] &&
                 [ "$dir_size" -ne 0 ]; } ||
               { [ "$dir_rva" -ne 0 ] &&
                 [ "$dir_size" -eq 0 ]; }; then
              echo "error: PE optional header/data directory is invalid (half-empty-data-directory): $1" >&2; exit 1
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
                { echo "error: PE optional header/data directory is invalid (data-directory-outside-sections): $1" >&2; exit 1 ; }
            fi ;;
        esac
        dir_i=$((dir_i + 1))
      done
      # Name identity, as in the verifier/dry-run: a payload
      # wearing the logic module's name must carry the
      # exact_logic_* exports the host resolves, and
      # koko-setup.exe must be Koko's Inno installer (SetupID
      # field in the appended data, payload overlay, Koko
      # version resource), not any PE renamed -- wherever it
      # rides: explicit/search artifact, sidecar, or nested
      # in a sidecar tree. Other PEs keep the structural gate.
      case "$name" in
        koko_logic.dll|libkoko_logic.dll)
          if ! logic_exports_ok "$1" 0 "$size"; then
            echo "error: logic module has no exact_logic_* exports: $1" >&2
            exit 1
          fi ;;
        koko-setup.exe)
          local installer_rc=0
          installer_ok "$1" || installer_rc=$?
          case "$installer_rc" in
            0) ;;
            3)
              echo "error: installer is not Koko's (installer-not-koko): $1" >&2
              exit 1 ;;
            *)
              echo "error: koko-setup.exe is not an Inno Setup installer: $1" >&2
              exit 1 ;;
          esac ;;
      esac
      ;;
    *.msi)
      # Four OLE bytes plus zeros collected as an installer:
      # the full 8-byte signature, a sane CFB header (major
      # 3/4 with its sector shift, mini shift, 4096 cutoff),
      # FAT/directory sectors inside the file, and a root
      # directory entry are the structure every real MSI
      # carries, as PE/zip got in earlier rounds.
      local hdr size major shift sector total num_fat first_dir
      local dir_hex name_len obj_type fat0
      hdr=$(head -c 512 "$1" 2>/dev/null | od -v -An -tx1 | tr -d ' \n')
      size=$(wc -c < "$1" 2>/dev/null | tr -d ' ')
      case "$size" in ''|*[!0-9]*) size=0 ;; esac
      if [ "${#hdr}" -ne 1024 ] ||
         [ "${hdr:0:16}" != d0cf11e0a1b11ae1 ] ||
         [ "${hdr:56:4}" != feff ]; then
        echo "error: msi has no OLE compound-file header: $1" >&2
        exit 1
      fi
      major=$(hex_u16le "$hdr" 26)
      shift=$(hex_u16le "$hdr" 30)
      case "$major:$shift" in
        3:9|4:12) ;;
        *)
          echo "error: msi CFB major/sector-shift is not 3/9 or 4/12: $1" >&2
          exit 1 ;;
      esac
      sector=$((1 << shift))
      total=$(((size - 512) / sector))
      num_fat=$(hex_u32le "$hdr" 44)
      first_dir=$(hex_u32le "$hdr" 48)
      fat0=$(hex_u32le "$hdr" 76)
      if [ "$(hex_u16le "$hdr" 32)" -ne 6 ] ||
         [ "$(hex_u32le "$hdr" 56)" -ne 4096 ] ||
         [ $((size - 512)) -lt "$sector" ] ||
         [ $(((size - 512) % sector)) -ne 0 ] ||
         [ "$num_fat" -lt 1 ] || [ "$num_fat" -gt "$total" ] ||
         [ "$first_dir" -ge "$total" ] ||
         [ "$fat0" -ge "$total" ]; then
        echo "error: msi CFB header sectors lie outside the file: $1" >&2
        exit 1
      fi
      dir_hex=$(dd if="$1" bs=1 skip=$((512 + first_dir * sector)) \
        count=128 2>/dev/null | od -v -An -tx1 | tr -d ' \n')
      name_len=$(hex_u16le "$dir_hex" 64)
      obj_type=$(hex_u16le "$dir_hex" 66)
      if [ "${#dir_hex}" -ne 256 ] || [ "$name_len" -lt 2 ] ||
         [ "$name_len" -gt 64 ] || [ $((name_len % 2)) -ne 0 ] ||
         [ $((obj_type % 256)) -ne 5 ]; then
        echo "error: msi CFB directory has no root entry: $1" >&2
        exit 1
      fi
      ;;
    *.msix|*.apk|*.aab|*.zip)
      if ! tail -c 65558 "$1" 2>/dev/null |
           grep -aqF "$(printf 'PK\005\006')"; then
        echo "error: zip artifact is truncated (no end of central directory): $1" >&2
        exit 1
      fi
      case "$lower" in
        *.msix) entry=AppxManifest.xml ;;
        *.zip) entry= ;;
        *) entry=AndroidManifest.xml ;;
      esac
      if ! zip_cd_has_entry "$1" "$entry"; then
        echo "error: zip artifact central directory has no ${entry:-payload} entry: $1" >&2
        exit 1
      fi
      ;;
    *.so|*.so.*)
      # No magic/structure gate at all before: 100 KiB of
      # anything named *.so in a sidecar tree checksummed as
      # payload. Structural ELF for every .so, plus the
      # exact_logic_* dynamic symbols for the module's name,
      # mirroring the verifier's release-lib/extra-payload
      # scans.
      if ! elf_ok "$1"; then
        echo "error: file is not a loadable ELF shared object ($elf_reason): $1" >&2
        exit 1
      fi
      case "$name" in
        koko_logic.so|koko_logic.so.*|\
        libkoko_logic.so|libkoko_logic.so.*)
          if ! logic_symbols_ok "$1" elf; then
            echo "error: logic module has no exact_logic_* symbols: $1" >&2
            exit 1
          fi ;;
      esac
      ;;
    *.dylib|*.dylib.*)
      if ! macho_ok "$1"; then
        echo "error: file is not a loadable Mach-O dylib ($macho_reason): $1" >&2
        exit 1
      fi
      case "$name" in
        koko_logic.dylib|koko_logic.dylib.*|\
        libkoko_logic.dylib|libkoko_logic.dylib.*)
          if ! logic_symbols_ok "$1" macho; then
            echo "error: logic module has no exact_logic_* symbols: $1" >&2
            exit 1
          fi ;;
      esac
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
    # find -L, not find: a symlinked sidecar tree (assets ->
    # elsewhere) yielded only the link itself to a plain find,
    # so every inner check below saw nothing while cp -RL
    # copied the whole target tree unchecked. A symlink loop
    # or unreadable subtree makes find fail; that failure must
    # not vanish into the process substitution either.
    if ! find -L "$sidecar" -print0 >/dev/null 2>&1; then
      echo "error: sidecar tree cannot be walked (loop/unreadable): $sidecar" >&2
      exit 1
    fi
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
          *.exe|*.dll|*.msi|*.msix|*.apk|*.aab|*.zip|*.so|*.so.*|\
          *.dylib|*.dylib.*)
            check_stem "$entry"
            check_magic "$entry"
            check_artifact_size "$entry" ;;
        esac
      fi
    done < <(find -L "$sidecar" -print0 2>/dev/null)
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
