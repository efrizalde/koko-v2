#!/usr/bin/env bash
# Single source of truth for the koko-v2 version: [workspace.package]
# version in the root Cargo.toml. Every workspace crate inherits it
# (version.workspace = true); the Tauri MVP shell (separate workspace)
# must match by hand. apps/koko/app.json and package.json carry no
# version field at the Exact pin; if one gains a top-level
# version it must match too (checked below).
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

# toml_version <file> <table>: version value inside exactly that
# table. Stops at the next table header, so a version key in a
# later table (a dependency, say) can never stand in for a missing
# one, and the Tauri check reads [package] version, not any
# dependency that happens to share the workspace version string.
toml_version() {
  # Whitespace around '=' and single-quoted (literal) strings are
  # valid TOML; a reformatted Cargo.toml must not read as a
  # missing version. The value is the first quoted string.
  awk -v table="[$2]" '
    /^\[/ { line = $0; sub(/[ \t]#.*$/, "", line)
             gsub(/[ \t]/, "", line); f = (line == table) }
    f && /^[ \t]*version[ \t]*=/ {
      if (match($0, /"[^"]*"/) || match($0, /'\''[^'\'']*'\''/)) {
        print substr($0, RSTART + 1, RLENGTH - 2); exit
      }
    }
  ' "$1"
}

ws=$(toml_version Cargo.toml workspace.package)
[ -n "$ws" ] || { echo "error: no workspace.package version in Cargo.toml" >&2; exit 1; }
echo "workspace version: $ws"

bad=0
# Workspace members come from the root Cargo.toml, not a hard-coded
# glob list: a member added outside crates/*/ (or a glob matching
# nothing) would otherwise escape the inheritance check entirely
# while carrying its own drifting version.
members=$(awk '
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
  /^\[/ { line = $0; sub(/[ \t]#.*$/, "", line)
          gsub(/[ \t]/, "", line); f = (line == "[workspace]") }
  f && /^[ \t]*members[ \t]*=/ { in_members = 1 }
  in_members {
    rest = strip_comment($0)
    line = rest
    while (match(rest, /"[^"]*"|'\''[^'\'']*'\''/)) {
      print substr(rest, RSTART + 1, RLENGTH - 2)
      rest = substr(rest, RSTART + RLENGTH)
    }
    # A ] inside a quoted member path is not the array close.
    gsub(/"[^"]*"|'\''[^'\'']*'\''/, "", line)
    if (line ~ /\]/) in_members = 0
  }
' Cargo.toml)
if [ -z "$members" ]; then
  echo "error: no [workspace] members in Cargo.toml" >&2
  exit 1
fi
for member in $members; do
  case "$member" in
    /*|*..*)
      echo "error: workspace member '$member' escapes the repo" >&2
      bad=1
      continue
      ;;
  esac
  f="$member/Cargo.toml"
  # Inheritance counts only inside [package]: the same line under
  # [dependencies] or in a comment is not this crate inheriting.
  if ! awk '
    /^\[/ { line = $0; sub(/[ \t]#.*$/, "", line)
            gsub(/[ \t]/, "", line); f = (line == "[package]") }
    f && /^[ \t]*version\.workspace[ \t]*=[ \t]*true[ \t]*(#.*)?$/ { found = 1 }
    END { exit !found }
  ' "$f" 2>/dev/null; then
    echo "error: $f does not inherit the workspace version" >&2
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
# Top-level "version" value in a JSON file only. Matching the
# first occurrence anywhere would pass on a nested build.version
# (or a string mentioning the workspace version) while the app
# version drifted; duplicate top-level keys are ambiguous, and
# a non-string value is not a version. Prints the value, or
# __ABSENT__ / __BAD__. The awk scanner tracks brace depth and
# string/escape state, no JSON parser dependency for one field.
json_top_version() {
  awk '
  { buf = buf $0 "\n" }
  END {
    n = length(buf); depth = 0; i = 1; count = 0; value = ""; bad = 0
    while (i <= n) {
      c = substr(buf, i, 1)
      if (c == "\"") {
        # Parse one string token.
        j = i + 1; token = ""
        while (j <= n) {
          d = substr(buf, j, 1)
          if (d == "\\") { token = token substr(buf, j, 2); j += 2; continue }
          if (d == "\"") break
          token = token d; j++
        }
        if (depth == 1 && token == "version") {
          # Expect : "value" after the key.
          k = j + 1
          while (k <= n && substr(buf, k, 1) ~ /[ \t\r\n]/) k++
          if (substr(buf, k, 1) == ":") {
            k++
            while (k <= n && substr(buf, k, 1) ~ /[ \t\r\n]/) k++
            if (substr(buf, k, 1) == "\"") {
              m = k + 1; v = ""
              while (m <= n && substr(buf, m, 1) != "\"") {
                if (substr(buf, m, 1) == "\\") m++
                v = v substr(buf, m, 1); m++
              }
              count++; value = v; i = m + 1; continue
            }
            # Present but not a string: not a version at all.
            bad = 1
          }
        }
        i = j + 1; continue
      }
      if (c == "{" || c == "[") depth++
      else if (c == "}" || c == "]") depth--
      i++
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
  [ -f "$json_file" ] || continue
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
[ "$bad" -eq 0 ] || exit 1

if [ $# -ge 1 ]; then
  [ "$1" = "v$ws" ] || {
    echo "error: tag $1 != v$ws (workspace version)" >&2
    echo "bump [workspace.package] version and CHANGELOG.md first" >&2
    exit 1; }
  echo "tag $1 matches workspace version"
fi
