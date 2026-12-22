#!/usr/bin/env bash
# Single source of truth for the koko-v2 version: [workspace.package]
# version in the root Cargo.toml. Every workspace crate inherits it
# (version.workspace = true); the Tauri MVP shell (separate workspace)
# must match by hand. apps/koko/app.json and package.json carry no
# version field at the Exact pin; if one gains a top-level
# version it must match too (checked below). The Inno installer's
# #ifndef version defaults are hand-matched carriers too: CI
# overrides them with /D defines, so a drifted default only
# surfaces in a manual ISCC build (checked below).
#
# Usage: check-version.sh [vX.Y.Z]
#   No argument: verify internal consistency only.
#   With a tag: also require the tag to equal v<workspace version>,
#   so a release tag can never name different bits than the crates.
set -euo pipefail

if [ $# -gt 1 ]; then
  echo "usage: check-version.sh [vX.Y.Z]" >&2
  exit 2
fi
cd "$(dirname "$0")/../.."

# Multiline strings ("""...""" / '''...''') are values, not
# config: a member whose only version.workspace = true sits
# inside a description = """...""" block inherits nothing, and
# a version = "0.1.0" inside one is not a carrier, yet every
# line-based scan below counted both. The shared awk prelude
# therefore blanks multiline-string content (delimiters kept,
# so version = """0.1.0""" still reads as junk, not a value)
# before decoding, tracking basic-string escapes and comments
# so a """ inside a single-line string or comment opens
# nothing. An unterminated string (single-line at EOL, or
# multiline at EOF) is invalid TOML whose following lines the
# scans would otherwise read as live config; the prelude
# poisons the scan output with __BAD__ so every count/value
# comparison fails closed.
#
# TOML basic-string escapes in a quoted key are still that key:
# "vers\u0069on" = "9.9.9" beside the checked version (or an
# escaped ["work\u0073pace".package] table, "memb\u0065rs"
# list, or dotted "work\u0073pace"."pack\u0061ge" path) is a
# second definition cargo reads and every spelling-based scan
# below missed, exactly like the quoted-key hiding the scans
# already guard. Every TOML awk below therefore starts by
# decoding \uXXXX / \UXXXXXXXX / \xXX escapes that yield a
# key/path character, inside double-quoted strings only:
# literal strings have no escapes, so 'vers\u0069on' stays the
# distinct key it is, and escapes yielding punctuation that
# would change token boundaries (\u002e inside a quoted key is
# part of that key, not a dotted separator) stay encoded.
toml_decode_awk=$(cat <<'AWKEOF'
function toml_hexval(s,   v, i, q) {
  v = 0
  for (i = 1; i <= length(s); i++) {
    q = index("0123456789abcdef", tolower(substr(s, i, 1)))
    if (q == 0) return -1
    v = v * 16 + q - 1
  }
  return v
}
function toml_decode(s,   out, i, c, n, w, code) {
  out = ""; i = 1
  while (i <= length(s)) {
    c = substr(s, i, 1)
    if (c == "'") {
      out = out c; i++
      while (i <= length(s)) {
        c = substr(s, i, 1); out = out c; i++
        if (c == "'") break
      }
      continue
    }
    if (c != "\"") { out = out c; i++; continue }
    out = out c; i++
    while (i <= length(s)) {
      c = substr(s, i, 1)
      if (c == "\\") {
        n = substr(s, i + 1, 1)
        w = (n == "u") ? 4 : (n == "U") ? 8 : (n == "x") ? 2 : 0
        if (w > 0) {
          code = toml_hexval(substr(s, i + 2, w))
          if (code >= 48 && code <= 57 || \
              code >= 65 && code <= 90 || \
              code >= 97 && code <= 122 || \
              code == 45 || code == 95 || code == 43 || \
              code == 47) {
            out = out sprintf("%c", code); i += 2 + w; continue
          }
        }
        out = out substr(s, i, 2); i += 2; continue
      }
      out = out c; i++
      if (c == "\"") break
    }
  }
  return out
}
function toml_sanitize(s,   out, i, n, c, d, run, k, closed) {
  out = ""; i = 1; n = length(s)
  while (i <= n) {
    c = substr(s, i, 1)
    if (ml != "") {
      if (ml == "\"" && c == "\\") { out = out "  "; i += 2; continue }
      if (c == ml) {
        run = 0
        while (substr(s, i + run, 1) == ml) run++
        # A run of 4-5 is content quotes just inside the
        # closing delimiter; 6+ is a second string glued on,
        # which no value position accepts.
        if (run > 5) toml_bad = 1
        if (run >= 3) {
          for (k = 3; k < run; k++) out = out " "
          out = out ml ml ml; i += run; ml = ""; continue
        }
        for (k = 0; k < run; k++) out = out " "
        i += run; continue
      }
      out = out " "; i++; continue
    }
    if (c == "#") { out = out substr(s, i); break }
    if (c == "\"" || c == "'") {
      if (substr(s, i, 3) == c c c) {
        out = out c c c; i += 3; ml = c; continue
      }
      out = out c; i++; closed = 0
      while (i <= n) {
        d = substr(s, i, 1); out = out d; i++
        if (c == "\"" && d == "\\" && i <= n) {
          out = out substr(s, i, 1); i++; continue
        }
        if (d == c) { closed = 1; break }
      }
      if (!closed) toml_bad = 1
      continue
    }
    out = out c; i++
  }
  return out
}
{ $0 = toml_decode(toml_sanitize($0)) }
END { if (toml_bad || ml != "") print "__BAD__" }
AWKEOF
)

# toml_version <file> <table>: version value inside exactly that
# table. Stops at the next table header, so a version key in a
# later table (a dependency, say) can never stand in for a missing
# one, and the Tauri check reads [package] version, not any
# dependency that happens to share the workspace version string.
toml_version() {
  # Whitespace around '=' and single-quoted (literal) strings are
  # valid TOML; a reformatted Cargo.toml must not read as a
  # missing version. The value is the first quoted string.
  # Quoted keys ("version" = ..., 'version' = ...) are the same
  # TOML key; reading only the bare spelling let a second,
  # quoted version key hide beside the one that was checked.
  awk -v table="[$2]" "$toml_decode_awk"'
    /^[ \t]*\[/ { line = $0; sub(/[ \t]#.*$/, "", line)
             gsub(/[ \t]/, "", line); f = (line == table) }
    f && /^[ \t]*("version"|'\''version'\''|version)[ \t]*=/ {
      # The quoted value must be the whole value: junk before it
      # (version = foo "0.1.0") or after it (version = "0.1.0"
      # garbage) is invalid TOML whose first quoted string used
      # to stand in for a version no parser would read.
      rest = $0
      sub(/^[ \t]*("version"|'\''version'\''|version)[ \t]*=[ \t]*/, "", rest)
      if (match(rest, /^"[^"]*"/) || match(rest, /^'\''[^'\'']*'\''/)) {
        tail = substr(rest, RLENGTH + 1)
        if (tail ~ /^[ \t]*(#.*)?$/) {
          print substr(rest, 2, RLENGTH - 2)
        } else print "__BAD__"
        exit
      }
      print "__BAD__"; exit
    }
  ' "$1"
}

# toml_alt_defs <file> <root|member|tauri>: alternate TOML
# spellings that define the guarded tables/keys a second time
# -- dotted keys (package.version = ... under [workspace],
# workspace.package.version at top level), inline tables
# (package = { version = ... }), array-of-tables headers
# ([[workspace.package]], [[package]]), a [package.version]
# subtable, quoted table segments ([workspace."package"]) and
# indented headers. Each is invalid TOML beside the canonical
# spelling (or a second carrier cargo reads instead), and the
# canonical-spelling counts above saw none of them: a drifted
# 9.9.9 beside the checked 0.1.0 passed. Prints 1 if any.
toml_alt_defs() {
  awk -v mode="$2" "$toml_decode_awk"'
    /^[ \t]*\[/ {
      line = $0; sub(/[ \t]#.*$/, "", line); gsub(/[ \t]/, "", line)
      bare = line; gsub(/["'\'']/, "", bare)
      if (mode == "root") {
        if (line ~ /^\[\[workspace(\.package)?\]\]/) bad = 1
        if (bare ~ /^\[\[?workspace\.package\.version(\.|\])/) bad = 1
        if ((bare == "[workspace]" || bare == "[workspace.package]") \
            && line != bare) bad = 1
        # A root [package] is a version carrier too (checked
        # for inheritance below); its quoted/array/subtable
        # spellings hide it from that check exactly like the
        # member spellings hide theirs.
        if (line ~ /^\[\[package\]\]/) bad = 1
        if (bare ~ /^\[\[?package\.version(\.|\])/) bad = 1
        if (bare == "[package]" && line != bare) bad = 1
      } else {
        if (line ~ /^\[\[package\]\]/) bad = 1
        if (bare ~ /^\[\[?package\.version(\.|\])/) bad = 1
        if (bare == "[package]" && line != bare) bad = 1
      }
      table = bare; next
    }
    mode == "root" && table == "" &&
      /^[ \t]*("workspace"|'\''workspace'\''|workspace)[ \t]*(\.|=)/ { bad = 1 }
    mode == "root" && table == "[workspace]" &&
      /^[ \t]*("package"|'\''package'\''|package)[ \t]*(\.|=)/ { bad = 1 }
    mode == "root" && table == "[workspace.package]" &&
      /^[ \t]*("version"|'\''version'\''|version)[ \t]*\./ { bad = 1 }
    mode == "root" && table == "[package]" &&
      /^[ \t]*("version"|'\''version'\''|version)[ \t]*\./ &&
      $0 !~ /^[ \t]*("version"|'\''version'\''|version)[ \t]*\.[ \t]*("workspace"|'\''workspace'\''|workspace)[ \t]*=/ { bad = 1 }
    mode != "root" && table == "" &&
      /^[ \t]*("package"|'\''package'\''|package)[ \t]*(\.|=)/ { bad = 1 }
    mode == "tauri" && table == "[package]" &&
      /^[ \t]*("version"|'\''version'\''|version)[ \t]*\./ { bad = 1 }
    mode == "member" && table == "[package]" &&
      /^[ \t]*("version"|'\''version'\''|version)[ \t]*\./ &&
      $0 !~ /^[ \t]*("version"|'\''version'\''|version)[ \t]*\.[ \t]*("workspace"|'\''workspace'\''|workspace)[ \t]*=/ { bad = 1 }
    END { print bad + 0 }
  ' "$1" 2>/dev/null
}

ws=$(toml_version Cargo.toml workspace.package)
[ -n "$ws" ] || { echo "error: no workspace.package version in Cargo.toml" >&2; exit 1; }
# Consistency alone is not a version: "banana" in every carrier
# (and a vbanana tag) used to pass. The workspace version is a
# release version, so it must be semver-shaped X.Y.Z with an
# optional prerelease/build suffix.
if ! printf '%s' "$ws" | grep -qE \
  '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-((0|[1-9][0-9]*|[0-9]*[A-Za-z-][0-9A-Za-z-]*)(\.(0|[1-9][0-9]*|[0-9]*[A-Za-z-][0-9A-Za-z-]*))*))?(\+[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$'; then
  echo "error: workspace version '$ws' is not semver X.Y.Z" >&2
  exit 1
fi
# A second version key in [workspace.package] is invalid TOML
# and first-wins parsing would hide whichever value drifted.
# A second [workspace.package] table (even without a version
# key) or a second [workspace] table is the same invalid TOML
# with the same first-wins hiding, so table counts gate too.
# Headers may be indented ('  [workspace]' is the same table);
# column-0-only matching missed the duplicate entirely.
ws_count=$(awk "$toml_decode_awk"'
  /^[ \t]*\[/ { line = $0; sub(/[ \t]#.*$/, "", line)
          gsub(/[ \t]/, "", line); f = (line == "[workspace.package]")
          if (f) tables++
          if (line == "[workspace]") ws_tables++ }
  f && /^[ \t]*("version"|'\''version'\''|version)[ \t]*=/ { n++ }
  END { print (n + 0) " " (tables + 0) " " (ws_tables + 0) }
' Cargo.toml)
if [ "$ws_count" != "1 1 1" ]; then
  echo "error: version/[workspace.package]/[workspace] counts" >&2
  echo "'$ws_count' in Cargo.toml, want '1 1 1'" >&2
  exit 1
fi
if [ "$(toml_alt_defs Cargo.toml root)" != "0" ]; then
  echo "error: Cargo.toml redefines workspace/package/version" >&2
  echo "in a dotted, inline, array-table or quoted spelling" >&2
  exit 1
fi
# A root [package] table makes the root manifest a crate and
# its version a carrier: [package] version = "9.9.9" beside
# [workspace.package] passed every check above, since the
# member loop only reads listed members and "." is not one.
# If present it must inherit exactly like a member.
root_pkg=$(awk "$toml_decode_awk"'
  /^[ \t]*\[/ { line = $0; sub(/[ \t]#.*$/, "", line)
          gsub(/[ \t]/, "", line); f = (line == "[package]")
          if (f) tables++ }
  f && /^[ \t]*("version"|'\''version'\''|version)[ \t]*=/ { explicit++ }
  f && /^[ \t]*("version"|'\''version'\''|version)[ \t]*\.[ \t]*("workspace"|'\''workspace'\''|workspace)[ \t]*=/ {
    keys++
    if ($0 ~ /^[ \t]*("version"|'\''version'\''|version)[ \t]*\.[ \t]*("workspace"|'\''workspace'\''|workspace)[ \t]*=[ \t]*true[ \t]*(#.*)?$/)
      trues++
  }
  END { print (tables + 0) " " (explicit + 0) " " (trues + 0) " " (keys + 0) }
' Cargo.toml)
case "$root_pkg" in
  "0 0 0 0"|"1 0 1 1") ;;
  *)
    echo "error: root Cargo.toml [package] does not inherit" >&2
    echo "the workspace version (counts '$root_pkg')" >&2
    exit 1 ;;
esac
echo "workspace version: $ws"

bad=0
# Workspace members come from the root Cargo.toml, not a hard-coded
# glob list: a member added outside crates/*/ (or a glob matching
# nothing) would otherwise escape the inheritance check entirely
# while carrying its own drifting version.
members=$(awk "$toml_decode_awk"'
  # Strip a TOML comment (# outside any string) first: a comment
  # inside the members array containing ] used to end the array
  # early, silently skipping every member listed after it, and
  # a quoted path in a comment invented a member.
  function strip_comment(s,   out, i, c, q) {
    out = ""; q = ""
    for (i = 1; i <= length(s); i++) {
      c = substr(s, i, 1)
      if (q == "\"" && c == "\\") { out = out c substr(s, i + 1, 1); i++; continue }
      if (q != "" && c == q) q = ""
      else if (q == "" && (c == "\"" || c == "'\''")) q = c
      else if (q == "" && c == "#") break
      out = out c
    }
    return out
  }
  /^[ \t]*\[/ { line = $0; sub(/[ \t]#.*$/, "", line)
          gsub(/[ \t]/, "", line); f = (line == "[workspace]") }
  f && /^[ \t]*("members"|'\''members'\''|members)[ \t]*=/ {
    # A second members key is invalid TOML; merging both arrays
    # would check members cargo never reads (or miss the set
    # it does). The value must be an array on this line:
    # members = "crates/x" is not a member list, however
    # plausible the one path it names looks.
    keys++
    if (keys > 1) bad = 1
    rest = strip_comment($0)
    sub(/^[ \t]*("members"|'\''members'\''|members)[ \t]*=[ \t]*/, "", rest)
    if (rest !~ /^\[/) bad = 1
    in_members = 1
  }
  in_members {
    rest = strip_comment($0)
    line = rest
    while (match(rest, /"[^"]*"|'\''[^'\'']*'\''/)) {
      print substr(rest, RSTART + 1, RLENGTH - 2)
      rest = substr(rest, RSTART + RLENGTH)
    }
    # A ] inside a quoted member path is not the array close.
    gsub(/"[^"]*"|'\''[^'\'']*'\''/, "", line)
    # Outside the strings, an array of paths holds only
    # brackets, commas and whitespace. A non-string element
    # (members = ["crates/x", 123]) is invalid TOML that used
    # to pass with the string members checked and the rest
    # silently dropped.
    check = line
    sub(/^[ \t]*("members"|'\''members'\''|members)[ \t]*=/, "", check)
    gsub(/(\[|\]|,|[ \t])/, "", check)
    if (check != "") bad = 1
    if (line ~ /\]/) in_members = 0
  }
  END { if (bad || in_members) print "__BAD__" }
' Cargo.toml)
if [ -z "$members" ]; then
  echo "error: no [workspace] members in Cargo.toml" >&2
  exit 1
fi
case "
$members
" in
  *"
__BAD__
"*)
    echo "error: [workspace] members is not a single array of paths" >&2
    exit 1 ;;
esac
seen_members=""
for member in $members; do
  case "$member" in
    /*|*..*)
      echo "error: workspace member '$member' escapes the repo" >&2
      bad=1
      continue
      ;;
  esac
  # The same member listed twice (./crates/x beside crates/x)
  # is a workspace cargo rejects; checking it twice and
  # passing proved nothing about the tree cargo would read.
  member_norm=$member
  while case "$member_norm" in ./*) true ;; *) false ;; esac; do
    member_norm=${member_norm#./}
  done
  # 'crates//x' and 'crates/./x' name the same member as
  # 'crates/x'; stripping only a leading ./ let the duplicate
  # through to be checked twice and pass.
  while case "$member_norm" in *//*|*/./*) true ;; *) false ;; esac; do
    member_norm=${member_norm//\/\//\/}
    member_norm=${member_norm//\/.\//\/}
  done
  member_norm=${member_norm%/.}
  member_norm=${member_norm%/}
  case "
$seen_members
" in
    *"
$member_norm
"*)
      echo "error: workspace member '$member' listed twice" >&2
      bad=1
      ;;
  esac
  seen_members="$seen_members
$member_norm"
  f="$member/Cargo.toml"
  # Inheritance counts only inside [package]: the same line under
  # [dependencies] or in a comment is not this crate inheriting.
  # Exactly one such key in exactly one [package] table: a second
  # version.workspace (true beside false) or a duplicate table is
  # invalid TOML whose first value used to stand in for the rest.
  inherit=$(awk "$toml_decode_awk"'
    /^[ \t]*\[/ { line = $0; sub(/[ \t]#.*$/, "", line)
            gsub(/[ \t]/, "", line); f = (line == "[package]")
            if (f) tables++ }
    f && /^[ \t]*("version"|'\''version'\''|version)[ \t]*\.[ \t]*("workspace"|'\''workspace'\''|workspace)[ \t]*=/ {
      keys++
      if ($0 ~ /^[ \t]*("version"|'\''version'\''|version)[ \t]*\.[ \t]*("workspace"|'\''workspace'\''|workspace)[ \t]*=[ \t]*true[ \t]*(#.*)?$/)
        trues++
    }
    END { print (trues + 0) " " (keys + 0) " " (tables + 0) }
  ' "$f" 2>/dev/null)
  if [ "$inherit" != "1 1 1" ]; then
    echo "error: $f does not inherit the workspace version" >&2
    bad=1
  fi
  # An explicit [package] version beside the inheritance line is
  # a second, drifting carrier (and invalid to cargo); the
  # inheritance grep alone would pass it.
  if awk "$toml_decode_awk"'
    /^[ \t]*\[/ { line = $0; sub(/[ \t]#.*$/, "", line)
            gsub(/[ \t]/, "", line); f = (line == "[package]") }
    f && /^[ \t]*("version"|'\''version'\''|version)[ \t]*=/ { found = 1 }
    END { exit !found }
  ' "$f" 2>/dev/null; then
    echo "error: $f sets an explicit [package] version beside inheritance" >&2
    bad=1
  fi
  if [ "$(toml_alt_defs "$f" member)" != "0" ]; then
    echo "error: $f redefines package/version in a dotted," >&2
    echo "inline, array-table or quoted spelling" >&2
    bad=1
  fi
done

tauri_cargo=mvp/tauri/src-tauri/Cargo.toml
tauri_version=$(toml_version "$tauri_cargo" package)
if [ "$tauri_version" != "$ws" ]; then
  echo "error: $tauri_cargo [package] version '${tauri_version:-missing}'" >&2
  echo "does not match workspace $ws" >&2
  bad=1
fi
# Duplicate [package] version keys (or a duplicate [package]
# table) in the Tauri manifest: first-wins parsing hid whichever
# value drifted, exactly as in [workspace.package] above.
tauri_count=$(awk "$toml_decode_awk"'
  /^[ \t]*\[/ { line = $0; sub(/[ \t]#.*$/, "", line)
          gsub(/[ \t]/, "", line); f = (line == "[package]")
          if (f) tables++ }
  f && /^[ \t]*("version"|'\''version'\''|version)[ \t]*=/ { n++ }
  END { print (n + 0) " " (tables + 0) }
' "$tauri_cargo" 2>/dev/null)
if [ "$tauri_count" != "1 1" ]; then
  echo "error: $tauri_cargo has version/table count '$tauri_count', want '1 1'" >&2
  bad=1
fi
if [ "$(toml_alt_defs "$tauri_cargo" tauri)" != "0" ]; then
  echo "error: $tauri_cargo redefines package/version in a" >&2
  echo "dotted, inline, array-table or quoted spelling" >&2
  bad=1
fi
# Top-level "version" value in a JSON file only. Matching the
# first occurrence anywhere would pass on a nested build.version
# (or a string mentioning the workspace version) while the app
# version drifted; duplicate top-level keys are ambiguous, and
# a non-string value is not a version. Prints the value, or
# __ABSENT__ / __BAD__. The awk scanner tracks brace depth and
# string/escape state, no JSON parser dependency for one field.
json_top_version() {
  awk '
  function hexval(s,   v, i, c, q) {
    v = 0
    for (i = 1; i <= length(s); i++) {
      c = substr(s, i, 1)
      q = index("0123456789abcdef", tolower(c))
      if (q == 0) return -1
      v = v * 16 + q - 1
    }
    return v
  }
  # Decode the JSON escape at buf[pos] (a backslash); returns
  # the decoded char with the escape width as the last char.
  # An escaped key ("vers\u0069on") is still the version key,
  # and an escaped value digit is still that digit: comparing
  # raw spellings let a drifted version hide behind escapes in
  # the optional app.json/package.json carriers. Non-ASCII
  # \uXXXX decodes to a placeholder that can never equal the
  # key or a semver value.
  function escape_at(pos,   e, code) {
    e = substr(buf, pos + 1, 1)
    if (e == "u") {
      code = hexval(substr(buf, pos + 2, 4))
      # \u without four hex digits is not an escape any parser
      # accepts; decoding it to a placeholder let invalid JSON
      # with a matching version pass as a readable carrier.
      if (code < 0) bad_escape = 1
      if (code >= 32 && code < 127) return sprintf("%c", code) "6"
      return "\001" "6"
    }
    if (e == "n") return "\n" "2"
    if (e == "t") return "\t" "2"
    if (e == "r") return "\r" "2"
    if (e == "b") return "\b" "2"
    if (e == "f") return "\f" "2"
    if (e == "\"" || e == "\\" || e == "/") return e "2"
    # \q and friends are not JSON escapes.
    bad_escape = 1
    return e "2"
  }
  { buf = buf $0 "\n" }
  END {
    n = length(buf); depth = 0; i = 1; count = 0; value = ""; bad = 0
    # Structural validity, not just the version field: a
    # truncated {"version": "0.1.0" (or trailing garbage after
    # the closing brace) is not a carrier any tool can read,
    # and matching its version proved nothing.
    seen_top = 0; closed_top = 0; skeleton = ""; first_sig = ""
    # prev is the previous significant token kind (value /
    # open / comma / colon). The skeleton below strips
    # whitespace, so [1 2] and [12] skeletonize identically
    # and +1 / 01 / .5 skeletonize as numbers; token grammar
    # and adjacency are checked here, where the spacing and
    # spelling still exist. Invalid JSON whose version string
    # matches is not a carrier any tool can read.
    prev = ""
    # stack holds the open containers ("{" / "[") so a value in
    # key position -- {1: 2}, {[1]: 2}, {true: 2} -- is invalid
    # JSON, not a carrier whose version happens to match; the
    # prev-token machine alone had no notion of key position.
    stack = ""
    while (i <= n) {
      c = substr(buf, i, 1)
      if (first_sig == "" && c !~ /[ \t\r\n]/) first_sig = c
      if (closed_top && c !~ /[ \t\r\n]/) bad = 1
      if (c ~ /[ \t\r\n]/) { i++; continue }
      if (c == "\"") {
        if (prev == "value") bad = 1
        # Parse one string token.
        j = i + 1; token = ""
        while (j <= n) {
          d = substr(buf, j, 1)
          # Raw control characters are not allowed in JSON
          # strings (the buf line joins make a raw newline in a
          # string visible here exactly as a parser sees it).
          if (d ~ /[\001-\037]/) bad = 1
          if (d == "\\") { r = escape_at(j)
            token = token substr(r, 1, length(r) - 1)
            j += substr(r, length(r)); continue }
          if (d == "\"") break
          token = token d; j++
        }
        if (j > n) bad = 1  # unterminated string
        if (depth == 1 && token == "version" &&
            prev != "open" && prev != "comma") {
          # "version" in value position followed by a colon
          # ({"name": "version": "0.1.0"}) is invalid JSON,
          # not the top-level key; capturing its following
          # string passed a carrier no JSON parser can read.
          # (A plain value "version" with no colon is fine.)
          k = j + 1
          while (k <= n && substr(buf, k, 1) ~ /[ \t\r\n]/) k++
          if (substr(buf, k, 1) == ":") bad = 1
        }
        if (depth == 1 && token == "version" &&
            (prev == "open" || prev == "comma")) {
          # Expect : "value" after the key.
          k = j + 1
          while (k <= n && substr(buf, k, 1) ~ /[ \t\r\n]/) k++
          if (substr(buf, k, 1) == ":") {
            k++
            while (k <= n && substr(buf, k, 1) ~ /[ \t\r\n]/) k++
            if (substr(buf, k, 1) == "\"") {
              m = k + 1; v = ""
              while (m <= n && substr(buf, m, 1) != "\"") {
                if (substr(buf, m, 1) == "\\") {
                  r = escape_at(m)
                  v = v substr(r, 1, length(r) - 1)
                  m += substr(r, length(r))
                } else { v = v substr(buf, m, 1); m++ }
              }
              if (m > n) bad = 1  # unterminated value string
              count++; value = v; skeleton = skeleton "\"S\":\"S\""
              prev = "value"; i = m + 1; continue
            }
            # Present but not a string: not a version at all.
            bad = 1
          }
        }
        skeleton = skeleton "\"S\""
        # A string right after { or , inside an object is a key;
        # the colon after it must follow a key, nothing else.
        if (substr(stack, length(stack), 1) == "{" &&
            (prev == "open" || prev == "comma")) prev = "key"
        else prev = "value"
        i = j + 1; continue
      }
      if (c ~ /[A-Za-z0-9.+-]/) {
        # One number/literal token: JSON grammar exactly.
        # +1, 01, .5, 1e, NaN, trueX are not JSON values,
        # however plausible the version beside them looks.
        j = i
        while (j <= n && substr(buf, j, 1) ~ /[A-Za-z0-9.+-]/) j++
        run = substr(buf, i, j - i)
        if (run !~ /^(true|false|null|-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?)$/)
          bad = 1
        if (prev == "value" || prev == "key") bad = 1
        if (substr(stack, length(stack), 1) == "{" &&
            (prev == "open" || prev == "comma")) bad = 1
        skeleton = skeleton "0"
        prev = "value"; i = j; continue
      }
      skeleton = skeleton c
      if (c == "{" || c == "[") {
        if (prev == "value" || prev == "key") bad = 1
        if (substr(stack, length(stack), 1) == "{" &&
            (prev == "open" || prev == "comma")) bad = 1
        prev = "open"
        stack = stack c
        depth++
        if (depth == 1) seen_top = 1
      } else if (c == "}" || c == "]") {
        if (prev == "comma" || prev == "colon" || prev == "key")
          bad = 1
        # A mismatched close ({"a": [1}) is not nesting a depth
        # counter can see.
        if ((c == "}") != (substr(stack, length(stack), 1) == "{"))
          bad = 1
        stack = substr(stack, 1, length(stack) - 1)
        prev = "value"
        depth--
        if (depth < 0) bad = 1
        if (depth == 0 && seen_top) closed_top = 1
      } else if (c == ",") {
        if (prev != "value") bad = 1
        prev = "comma"
      } else if (c == ":") {
        if (prev != "key") bad = 1
        prev = "colon"
      } else {
        # Semicolons and friends are not JSON punctuation.
        bad = 1
      }
      i++
    }
    if (bad_escape) bad = 1
    if (!seen_top || depth != 0) bad = 1
    # A top-level array/string is not a version carrier object:
    # its nested/absent version read as __ABSENT__ and the
    # optional carriers passed unchecked. Punctuation skeleton
    # (strings collapsed to "S") catches trailing/double commas
    # and empty slots a depth counter alone waves through.
    if (first_sig != "{") bad = 1
    if (skeleton ~ /(,,|,\}|,\]|\{,|\[,|:,|:\}|:\]|::)/) bad = 1
    # Adjacent value tokens with no comma/colon between them.
    if (skeleton ~ /("S""S"|"S"[0-9{\[]|[0-9}\]]"S"|[}\]][{\[])/) bad = 1
    if (skeleton ~ /[A-Za-z]/) {
      rest = skeleton
      gsub(/"S"|true|false|null|-?[0-9]+(\.[0-9]+)?([eE][+-]?[0-9]+)?/, "", rest)
      if (rest ~ /[A-Za-z]/) bad = 1
    }
    if (bad || count > 1) print "__BAD__"
    else if (count == 1) print value
    else print "__ABSENT__"
  }
' "$1"
}
tauri_json=mvp/tauri/src-tauri/tauri.conf.json
json_version=$(json_top_version "$tauri_json")
if [ "$json_version" != "$ws" ]; then
  echo "error: $tauri_json version '$json_version'" >&2
  echo "does not match workspace $ws" >&2
  bad=1
fi
# apps/koko/app.json and package.json carry no version field at
# the Exact pin, so absence is fine -- but if one gains a
# top-level version it becomes a version carrier and must not
# drift unchecked while every other carrier is gated.
for json_file in apps/koko/app.json apps/koko/package.json; do
  # Absence is fine; a directory/FIFO wearing the carrier name
  # is not absence -- skipping it let the carrier vanish
  # unchecked while every other carrier stayed gated.
  if [ ! -f "$json_file" ]; then
    if [ -e "$json_file" ] || [ -L "$json_file" ]; then
      echo "error: $json_file exists but is not a regular file" >&2
      bad=1
    fi
    continue
  fi
  json_version=$(json_top_version "$json_file")
  case "$json_version" in
    __ABSENT__|"$ws") ;;
    *)
      echo "error: $json_file version '$json_version'" >&2
      echo "does not match workspace $ws" >&2
      bad=1
      ;;
  esac
done
# packaging/windows/koko.iss defaults KokoVersion /
# KokoVersionInfo behind #ifndef so CI can override them with
# /DKokoVersion=...; nothing checked the defaults, so bumping
# the workspace version left a manual ISCC build stamping the
# old version into AppVersion/VersionInfo while every carrier
# above agreed. The defaults must match by hand like the
# Tauri shell, each define must stay #ifndef-guarded (an
# unguarded or #else-branch define overrides the CI /D value
# with the stale default), there must be exactly one of each
# (a second, case-variant define redefines the first in the
# case-insensitive Inno preprocessor), and AppVersion /
# VersionInfoVersion must expand the macros rather than carry
# a literal that bypasses both. Defines inside a /* ... */
# block comment are not defines, AppVersion outside [Setup]
# stamps nothing, and #include/#emit/#expr/#for/#sub import
# or generate lines this scan cannot see (an included file
# undefining KokoVersion redefined it unseen): all three
# spellings passed with the guarded text intact. Absence is fine (the MVP
# workflow names the file, so deleting it breaks that build
# loudly); a directory/FIFO wearing the name is not absence.
iss_file=packaging/windows/koko.iss
if [ ! -f "$iss_file" ]; then
  if [ -e "$iss_file" ] || [ -L "$iss_file" ]; then
    echo "error: $iss_file exists but is not a regular file" >&2
    bad=1
  fi
else
  iss_info=$(awk '
    function trim(s) {
      sub(/^[ \t]+/, "", s); sub(/[ \t]+$/, "", s); return s
    }
    {
      # Strip /* ... */ block comments (state across lines,
      # double-quoted strings honoured so a /* inside a
      # define value opens nothing): defines and AppVersion
      # inside one are comment text, not installer config.
      if (!in_block && $0 ~ /^[ \t]*;/) next
      line = ""; i = 1; n = length($0); in_str = 0
      while (i <= n) {
        c = substr($0, i, 1); d = substr($0, i, 2)
        if (in_block) {
          if (d == "*/") { in_block = 0; i += 2 } else i++
          continue
        }
        if (in_str) {
          line = line c
          if (c == "\"" && substr($0, i + 1, 1) == "\"") {
            line = line "\""; i += 2; continue
          }
          if (c == "\"") in_str = 0
          i++; continue
        }
        if (d == "//") break
        if (d == "/*") { in_block = 1; i += 2; continue }
        if (c == "\"") in_str = 1
        line = line c; i++
      }
      $0 = line
      lower = tolower($0)
      if (lower ~ /^[ \t]*;/) next
      if (lower ~ /^[ \t]*\/\//) next
      if (match(lower, /^[ \t]*\[[^]]*\]/)) {
        section = substr(lower, RSTART, RLENGTH)
        gsub(/[ \t\[\]]/, "", section)
        next
      }
      if (match(lower, /^[ \t]*#[ \t]*[a-z]+/)) {
        directive = substr(lower, RSTART, RLENGTH)
        gsub(/[ \t#]/, "", directive)
        rest = trim(substr($0, RSTART + RLENGTH))
        name = rest; sub(/[ \t].*$/, "", name); name = tolower(name)
        if (directive == "ifndef" || directive == "ifdef" ||
            directive == "if") {
          depth++
          if (directive == "ifndef" && name == "kokoversion" &&
              !kv_guard) { kv_guard = depth; kv_neg = 0 }
          if (directive == "ifndef" && name == "kokoversioninfo" &&
              !kvi_guard) { kvi_guard = depth; kvi_neg = 0 }
        } else if (directive == "else" || directive == "elif") {
          if (depth == kv_guard) kv_neg = 1
          if (depth == kvi_guard) kvi_neg = 1
        } else if (directive == "endif") {
          if (depth == kv_guard) kv_guard = 0
          if (depth == kvi_guard) kvi_guard = 0
          depth--
          if (depth < 0) { bad = 1; depth = 0 }
        } else if (directive == "include" || directive == "emit" ||
                   directive == "expr" || directive == "for" ||
                   directive == "sub" || directive == "endsub") {
          # Imported or generated lines are unseen config: an
          # included file can #undef/redefine the version, an
          # #emit can write a second AppVersion.
          bad = 1
        } else if (directive == "undef") {
          if (name ~ /^kokoversion/) bad = 1
        } else if (directive == "define" &&
                   name ~ /^kokoversion/) {
          value = trim(substr(rest, length(name) + 1))
          q = substr(value, 1, 1)
          if (q == "\"" || q == "'\''") {
            close_at = index(substr(value, 2), q)
            if (!close_at) { bad = 1; value = "" }
            else {
              tail = trim(substr(value, close_at + 2))
              value = substr(value, 2, close_at - 1)
              if (tail != "" && tail !~ /^;/ && tail !~ /^\/\//)
                bad = 1
            }
          } else {
            tail = value; sub(/^[^ \t;]+/, "", tail)
            sub(/[^ \t;].*$/, "", value)
            tail = trim(tail)
            if (value == "" ||
                (tail != "" && tail !~ /^;/ && tail !~ /^\/\//))
              bad = 1
          }
          if (value ~ /[| \t]/) bad = 1
          if (name == "kokoversion") {
            kv_count++; kv_value = value
            kv_guarded = (kv_guard && !kv_neg) ? 1 : 0
          } else if (name == "kokoversioninfo") {
            kvi_count++; kvi_value = value
            kvi_guarded = (kvi_guard && !kvi_neg) ? 1 : 0
          } else bad = 1
        }
        next
      }
      if (section == "setup" &&
          lower ~ /^[ \t]*appversion[ \t]*=/) {
        app_count++
        app_value = trim(substr($0, index($0, "=") + 1))
      } else if (section == "setup" &&
                 lower ~ /^[ \t]*versioninfoversion[ \t]*=/) {
        vi_count++
        vi_value = trim(substr($0, index($0, "=") + 1))
      }
    }
    END {
      if (depth != 0 || in_block) bad = 1
      printf "%d|%s|%d|%d|%s|%d|%d|%s|%d|%s|%d\n", \
        kv_count, kv_value, kv_guarded, \
        kvi_count, kvi_value, kvi_guarded, \
        app_count, tolower(app_value), \
        vi_count, tolower(vi_value), bad
    }
  ' "$iss_file")
  # VersionInfoVersion is a numeric quad, so its default is
  # the semver core plus .0 (a prerelease/build suffix cannot
  # appear there), while AppVersion carries the full version.
  iss_core=${ws%%[-+]*}
  if [ "$iss_info" != \
       "1|$ws|1|1|$iss_core.0|1|1|{#kokoversion}|1|{#kokoversioninfo}|0" ]; then
    echo "error: $iss_file version defaults/AppVersion do not" >&2
    echo "match workspace $ws (parsed '$iss_info')" >&2
    bad=1
  fi
fi
[ "$bad" -eq 0 ] || exit 1

if [ $# -ge 1 ]; then
  [ "$1" = "v$ws" ] || {
    echo "error: tag $1 != v$ws (workspace version)" >&2
    echo "bump [workspace.package] version and CHANGELOG.md first" >&2
    exit 1; }
  echo "tag $1 matches workspace version"
fi
