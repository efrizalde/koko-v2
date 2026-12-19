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
# Compare canonical paths: "./dist/windows", an absolute path,
# "dist/../dist/windows", or a symlinked parent must not slip
# past a prefix check on the spelling the caller happened to use.
canon() { # <path> -> absolute, ./.. resolved, symlinks resolved
  # for the part that exists (the leaf may not exist yet).
  local path=$1 dir base
  case "$path" in
    /*) ;;
    *) path="$PWD/$path" ;;
  esac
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
  *$'\n'*|*\\*)
    echo "error: artifact name has newline/backslash: $artifact" >&2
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
    # The explicit-artifact path rejects empty files; a search
    # hit must not get a weaker check and checksum a stub.
    [ -s "$file" ] || {
      echo "error: artifact is empty: $file" >&2
      exit 1
    }
    case "$(basename "$file")" in
      *$'\n'*|*\\*)
        echo "error: artifact name has newline/backslash: $file" >&2
        exit 1 ;;
    esac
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
      # printf, not sed "s|$|  $f|": a filename containing & or |
      # would corrupt (or inject into) the checksum line.
      hash=$(certutil -hashfile "$f" SHA256 | sed -n '2p' | tr -d ' \r')
      printf '%s  %s\n' "$hash" "$f"
    done > SHA256SUMS.txt
  fi
  cat SHA256SUMS.txt
)
