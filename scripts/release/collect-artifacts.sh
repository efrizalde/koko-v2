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
        # A needle starting with "=" is an exact entry name:
        # an APK/MSIX manifest at sub/AndroidManifest.xml (or
        # ./AndroidManifest.xml) is not the package manifest
        # the installer reads at the root, and the AAB one is
        # exactly base/manifest/AndroidManifest.xml. The
        # suffix match above is for .app/Contents/Info.plist.
        is_match = (needle != "" && \
            ((substr(needle, 1, 1) == "=" \
              && name == substr(needle, 2)) \
            || (substr(needle, 1, 1) != "=" && (name == needle \
            || substr(name, length(name) - length(needle)) \
               == "/" needle \
            || (substr(needle, 1, 1) == "." \
                && substr(name, \
                     length(name) - length(needle) + 1) \
                   == needle)))))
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

# ELF/Mach-O structural checks mirror dry-run.sh elf_ok/
# macho_ok: check_magic below listed *.so/*.dylib as
# nested payload but had no branch for them, so garbage
# (or magic padded to the floor) staged and checksummed
# as a runtime library no loader maps.
file_size() { { wc -c < "$1"; } 2>/dev/null | tr -d ' '; }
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
  size=$(file_size "$path")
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
  size=$(file_size "$path")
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
  local lower hex want entry
  lower=$(printf '%s' "$1" | tr 'A-Z' 'a-z')
  case "$lower" in
    *.exe|*.dll) want=4d5a ;;            # MZ
    *.msi) want=d0cf11e0 ;;              # OLE compound file
    *.msix|*.apk|*.aab|*.zip) want=504b ;; # PK zip
    *.so|*.so.*) want=7f454c46 ;;        # ELF
    *.dylib|*.dylib.*) want=macho ;;
    *.ttf|*.otf|*.ttc) want=font ;;
    *) return 0 ;;
  esac
  hex=$(head -c 4 "$1" 2>/dev/null | od -An -tx1 | tr -d ' \n')
  case "$want" in
    macho)
      case "$hex" in
        feedfacf|cffaedfe|cafebabe|bebafeca) ;;
        *) echo "error: file has wrong magic (want Mach-O): $1" >&2
           exit 1 ;;
      esac ;;
    font)
      case "$hex" in
        00010000|74727565|4f54544f|74746366) ;;
        *) echo "error: file has wrong magic (want font): $1" >&2
           exit 1 ;;
      esac ;;
    *)
      case "$hex" in
        "$want"*) ;;
        *) echo "error: file has wrong magic (want $want): $1" >&2
           exit 1 ;;
      esac ;;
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
      local have_raw=0 entry_hex entry_rva entry_ok=0 vsize va
      local sec_chars span subsystem_hex subsystem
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
      i=0
      while [ "$i" -lt "$sections" ]; do
        sec=$(dd if="$1" bs=1 skip=$((table_start + i * 40)) \
          count=40 2>/dev/null | od -An -tx1 | tr -d ' \n')
        if [ "${#sec}" -eq 80 ]; then
          vsize=$(hex_u32le "$sec" 8)
          va=$(hex_u32le "$sec" 12)
          raw_size=$(hex_u32le "$sec" 16)
          raw_ptr=$(hex_u32le "$sec" 20)
          sec_chars=$(hex_u32le "$sec" 36)
          if [ "$raw_size" -gt 0 ] &&
             [ "$raw_ptr" -ge "$table_end" ] &&
             [ $((raw_ptr + raw_size)) -le "$size" ]; then
            have_raw=1
            span=$vsize
            [ "$raw_size" -gt "$span" ] && span=$raw_size
            if [ "$entry_rva" -ge "$va" ] &&
               [ "$entry_rva" -lt $((va + span)) ] &&
               [ $((entry_rva - va)) -lt "$raw_size" ] &&
               [ $((sec_chars & 536870912)) -ne 0 ]; then
              entry_ok=1
            fi
          fi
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
      # Exact manifest locations (see zip_cd_has_entry): a
      # nested or ./-prefixed manifest is not the package
      # manifest, however valid the zip around it.
      case "$lower" in
        *.msix) entry="=AppxManifest.xml" ;;
        *.apk) entry="=AndroidManifest.xml" ;;
        *.aab) entry="=base/manifest/AndroidManifest.xml" ;;
        *) entry="" ;;
      esac
      if ! zip_cd_has_entry "$1" "$entry"; then
        echo "error: zip artifact central directory has no ${entry#=} entry: $1" >&2
        exit 1
      fi
      ;;
    *.so|*.so.*)
      if ! elf_ok "$1"; then
        echo "error: ELF file is not a loadable image ($elf_reason): $1" >&2
        exit 1
      fi
      ;;
    *.dylib|*.dylib.*)
      if ! macho_ok "$1"; then
        echo "error: Mach-O file is not a loadable image ($macho_reason): $1" >&2
        exit 1
      fi
      ;;
  esac
}

# dup_key <path>: extraction-collision key. ASCII case
# folding alone missed Ä.txt beside ä.txt (NTFS/APFS fold
# them together) and NFC beside NFD spellings (APFS
# normalizes them together); both pairs staged/counted as
# two files where extraction keeps one.
dup_key() {
  case "$1" in
    *[!$' -~']*)
      printf '%s' "$1" | python3 -c '
import sys, unicodedata
s = sys.stdin.buffer.read().decode("utf-8", "surrogateescape")
sys.stdout.buffer.write(unicodedata.normalize(
    "NFC", s).casefold().encode("utf-8", "surrogateescape"))' ;;
    *) printf '%s' "$1" | tr 'A-Z' 'a-z' ;;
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
      CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9]|'CONIN$'|'CONOUT$')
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
      entry_lower=$(dup_key "${entry#"$dir"/}")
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
          # Fonts were not in the payload list at all: a
          # garbage or 10-byte .ttf staged unchecked beside
          # the real faces. Magic + the verifier font floor.
          *.ttf|*.otf|*.ttc)
            check_stem "$entry"
            check_magic "$entry"
            font_size=$(wc -c < "$entry" 2>/dev/null | tr -d ' ')
            case "$font_size" in ''|*[!0-9]*) font_size=0 ;; esac
            if [ "$font_size" -lt 65536 ]; then
              echo "error: font entry is trivial (${font_size}B<65536B): $entry" >&2
              exit 1
            fi ;;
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
