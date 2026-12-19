#!/usr/bin/env bash
# Single source of truth for the koko-v2 version: [workspace.package]
# version in the root Cargo.toml. Every workspace crate inherits it
# (version.workspace = true); the Tauri MVP shell (separate workspace)
# must match by hand. apps/koko/app.json and package.json carry no
# version field at the Exact pin, so nothing to sync there.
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
for f in crates/*/Cargo.toml apps/koko/data/Cargo.toml apps/koko/logic/Cargo.toml; do
  grep -qE '^[ \t]*version\.workspace[ \t]*=[ \t]*true[ \t]*(#.*)?$' "$f" || {
    echo "error: $f does not inherit the workspace version" >&2; bad=1; }
done

tauri_cargo=mvp/tauri/src-tauri/Cargo.toml
tauri_version=$(toml_version "$tauri_cargo" package)
if [ "$tauri_version" != "$ws" ]; then
  echo "error: $tauri_cargo [package] version '${tauri_version:-missing}'" >&2
  echo "does not match workspace $ws" >&2
  bad=1
fi
# First "version" value in tauri.conf.json (the top-level one; the
# file carries no nested version key). Matching any occurrence of
# the workspace string anywhere in the file would pass on an
# unrelated field while the app version drifted.
tauri_json=mvp/tauri/src-tauri/tauri.conf.json
json_version=$(awk '{
  if (match($0, /"version"[ \t]*:[ \t]*"[^"]*"/)) {
    s = substr($0, RSTART, RLENGTH)
    sub(/.*"version"[ \t]*:[ \t]*"/, "", s)
    sub(/"$/, "", s)
    print s
    exit
  }
}' "$tauri_json")
if [ "$json_version" != "$ws" ]; then
  echo "error: $tauri_json version '${json_version:-missing}'" >&2
  echo "does not match workspace $ws" >&2
  bad=1
fi
[ "$bad" -eq 0 ] || exit 1

if [ $# -ge 1 ]; then
  [ "$1" = "v$ws" ] || {
    echo "error: tag $1 != v$ws (workspace version)" >&2
    echo "bump [workspace.package] version and CHANGELOG.md first" >&2
    exit 1; }
  echo "tag $1 matches workspace version"
fi
