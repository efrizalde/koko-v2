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
root="${2:-apps/koko}"
artifact="${3:-}"
out="dist/$platform"

case "$platform" in
  windows) patterns=('*.exe' '*.msi' '*.msix') ;;
  android) patterns=('*.apk' '*.aab') ;;
  *) echo "unknown platform: $platform" >&2; exit 2 ;;
esac

# The staging dir is wiped below; refuse inputs inside it rather
# than deleting the very artifact/search tree we were handed.
case "$artifact" in
  "$out"|"$out"/*)
    echo "error: artifact $artifact is inside staging dir $out" >&2
    exit 2 ;;
esac
case "$root" in
  "$out"|"$out"/*)
    echo "error: search root $root is inside staging dir $out" >&2
    exit 2 ;;
esac
if [ -z "$artifact" ] && [ ! -d "$root" ]; then
  echo "error: search root is not a directory: $root" >&2
  exit 2
fi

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
  cp "$artifact" "$out/"
  echo "collected: $artifact"
  found=$((found + 1))
  # Runtime files Exact ships beside the executable (assets/,
  # deck/, shaders/, redistributable DLLs) are part of the
  # artifact; a lone .exe without them may not run.
  dir=$(dirname "$artifact")
  for sidecar in "$dir"/*.dll "$dir"/assets "$dir"/deck "$dir"/shaders; do
    if [ -e "$sidecar" ]; then
      cp -R "$sidecar" "$out/"
      echo "collected sidecar: $sidecar"
    fi
  done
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
    find "$root" -path '*/.exact/checkout' -prune -o \
      -type f -name "$pattern" -print0 >> "$list" || {
      echo "error: search under $root failed" >&2
      exit 1
    }
  done
  seen=""
  while IFS= read -r -d '' file; do
    name=$(basename "$file")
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
    cp "$file" "$out/"
    echo "collected: $file"
    found=$((found + 1))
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
    find . -type f ! -name SHA256SUMS.txt -print0 \
      | sort -z | xargs -0 sha256sum -- > SHA256SUMS.txt
  else
    # Git Bash on windows-latest ships sha256sum; this fallback is
    # for a bare MSYS2/MinGW shell without coreutils.
    find . -type f ! -name SHA256SUMS.txt | sort | while IFS= read -r f; do
      certutil -hashfile "$f" SHA256 | sed -n '2p' | tr -d ' \r' \
        | sed "s|\$|  $f|"
    done > SHA256SUMS.txt
  fi
  cat SHA256SUMS.txt
)
