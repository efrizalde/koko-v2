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
cd "$(dirname "$0")/../.."

ws=$(awk '/^\[workspace\.package\]/{f=1} f && /^version = /{gsub(/"/,"",$3); print $3; exit}' Cargo.toml)
[ -n "$ws" ] || { echo "error: no workspace.package version in Cargo.toml" >&2; exit 1; }
echo "workspace version: $ws"

bad=0
for f in crates/*/Cargo.toml apps/koko/data/Cargo.toml apps/koko/logic/Cargo.toml; do
  grep -qx 'version\.workspace = true' "$f" || {
    echo "error: $f does not inherit the workspace version" >&2; bad=1; }
done
for f in mvp/tauri/src-tauri/Cargo.toml mvp/tauri/src-tauri/tauri.conf.json; do
  grep -qF "\"$ws\"" "$f" || {
    echo "error: $f version does not match workspace $ws" >&2; bad=1; }
done
[ "$bad" -eq 0 ] || exit 1

if [ $# -ge 1 ]; then
  [ "$1" = "v$ws" ] || {
    echo "error: tag $1 != v$ws (workspace version)" >&2
    echo "bump [workspace.package] version and CHANGELOG.md first" >&2
    exit 1; }
  echo "tag $1 matches workspace version"
fi
