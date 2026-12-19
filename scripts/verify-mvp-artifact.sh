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
# docs/packaging-status.md). Floors catch stubs/empty files, they do
# not prove the app runs.
set -u

kind="${1:?usage: verify-mvp-artifact.sh <kind> <dir> [artifact-base-name]}"
dir="${2:?usage: verify-mvp-artifact.sh <kind> <dir> [artifact-base-name]}"
base="${3:-koko-mvp-$kind}"

[ -d "$dir" ] || { echo "error: not a directory: $dir" >&2; exit 2; }

MIN_EXE=1048576    # 1 MiB: real preview/Tauri exes are several MB
MIN_PLAN=102400    # 100 KiB: verified app.plan is 537 KB
MIN_HELLO=128      # hello.plan sanity plan; real build is 257B (run 50496857731)
MIN_ZIP=1048576    # 1 MiB: a real .app zip is well above this
MIN_SITE=10240     # 10 KiB total static site payload
MIN_HTML=512
MIN_LIB=102400     # 100 KiB: logic cdylib links the whole data layer

status=""
detail=""
problems=""

size_of() { wc -c < "$1" | tr -d ' '; }

# require_file <path> <min-bytes> <label>
require_file() {
  if [ ! -f "$1" ]; then
    problems="$problems missing:$3"
  elif [ "$(size_of "$1")" -lt "$2" ]; then
    problems="$problems trivial:$3($(size_of "$1")B<$2B)"
  fi
}

# require_magic <path> <two-char-magic> <label>
require_magic() {
  if [ -f "$1" ] && [ "$(head -c 2 "$1" | tr -d '\0')" != "$2" ]; then
    problems="$problems bad-magic:$3(expected-$2)"
  fi
}

# require_magic_hex <path> <space-separated allowed 4-byte hex> <label>
require_magic_hex() {
  [ -f "$1" ] || return 0
  hex=$(head -c 4 "$1" | od -An -tx1 | tr -d ' \n')
  case " $2 " in
    *" $hex "*) ;;
    *) problems="$problems bad-magic:$3(got-${hex:-none})" ;;
  esac
}

first_match() { find "$dir" -maxdepth 2 -name "$1" -type f 2>/dev/null | head -1; }

case "$kind" in
  windows-exact)
    if [ -f "$dir/app.plan" ]; then
      # A plan exists, so this claims to be the real preview: every
      # documented file must be present and non-trivial.
      require_file "$dir/app.plan" "$MIN_PLAN" app.plan
      require_file "$dir/exact-windows-form.exe" "$MIN_EXE" exact-windows-form.exe
      require_file "$dir/exact-windows.exe" "$MIN_EXE" exact-windows.exe
      require_file "$dir/hello.plan" "$MIN_HELLO" hello.plan
      require_file "$dir/windows-plan.log" 1 windows-plan.log
      require_file "$dir/README.txt" 1 README.txt
      require_magic "$dir/exact-windows-form.exe" MZ exact-windows-form.exe
      require_magic "$dir/exact-windows.exe" MZ exact-windows.exe
      status=real
      detail="Exact Windows preview bits present (degrade mode; inputs/images inert, not a usable app yet)"
    else
      require_file "$dir/windows-plan.log" 1 windows-plan.log
      status=refusal
      detail="no app.plan: contract build refused; log only, host exes alone are not Koko"
    fi
    ;;
  macos)
    zip=$(first_match 'Koko-macos-unsigned-*.zip')
    require_file "$dir/macos-build.log" 1 macos-build.log
    if [ -n "$zip" ]; then
      require_file "$zip" "$MIN_ZIP" "$(basename "$zip")"
      require_magic "$zip" PK "$(basename "$zip")"
      status=real
      detail="unsigned macOS .app zip present"
    else
      status=refusal
      detail="no .app zip: exact build macos refused; log only"
    fi
    ;;
  web)
    require_file "$dir/web-build.log" 1 web-build.log
    if [ -d "$dir/site" ]; then
      total=0
      while IFS= read -r -d '' site_file; do
        total=$((total + $(size_of "$site_file")))
      done < <(find "$dir/site" -type f -print0 2>/dev/null)
      html=$(find "$dir/site" -name '*.html' -type f 2>/dev/null | head -1)
      [ "${total:-0}" -ge "$MIN_SITE" ] ||
        problems="$problems trivial:site(${total:-0}B<$MIN_SITE""B)"
      if [ -z "$html" ]; then
        problems="$problems missing:site-html"
      else
        require_file "$html" "$MIN_HTML" site-html
      fi
      status=real
      detail="static web site present"
    else
      status=refusal
      detail="no site/: static web build refused; log only"
    fi
    ;;
  windows-tauri)
    exe=$(first_match 'Koko-MVP-windows-unsigned-*.exe')
    if [ -n "$exe" ]; then
      require_file "$exe" "$MIN_EXE" "$(basename "$exe")"
      require_magic "$exe" MZ "$(basename "$exe")"
      status=real
      detail="unsigned Tauri shell exe present"
    else
      require_file "$dir/README.txt" 1 README.txt
      status=refusal
      detail="no .exe: no web site to embed; refusal log only"
    fi
    ;;
  attempt)
    log=$(find "$dir" -maxdepth 1 -name '*-build.log' -type f 2>/dev/null | head -1)
    [ -n "$log" ] || problems="$problems missing:build-log"
    big=""
    if [ -d "$dir/output" ]; then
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
    require_file "$dir/README.txt" 1 README.txt
    payload_count=0
    while IFS= read -r -d '' payload; do
      payload_count=$((payload_count + 1))
      name=$(basename "$payload")
      require_file "$payload" "$MIN_LIB" "$name"
      case "$name" in
        *.dll|*.exe) require_magic "$payload" MZ "$name" ;;
        *.so) require_magic_hex "$payload" "7f454c46" "$name" ;;
        # Mach-O 64-bit either endian, or universal/fat binary.
        *.dylib)
          require_magic_hex "$payload" \
            "feedfacf cffaedfe cafebabe bebafeca" "$name" ;;
      esac
    done < <(find "$dir" -maxdepth 1 -type f \
      \( -name '*.dll' -o -name '*.dylib' -o -name '*.so' \
         -o -name '*.exe' \) -print0 2>/dev/null)
    if [ "$payload_count" -eq 0 ]; then
      problems="$problems missing:payload-library"
    fi
    status=real
    detail="unsigned dev workspace libraries present (logic cdylib; not an app or installer)"
    ;;
  *)
    echo "error: unknown kind: $kind" >&2
    exit 2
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
  } > "$dir/NOT-A-BUILD.txt"
else
  rm -f "$dir/NOT-A-BUILD.txt"
fi

# Manifest + checksums over payload files (generated files excluded
# so re-running the script is idempotent). Artifact file names have
# no spaces/newlines by construction in mvp-build.yml.
manifest="$dir/MANIFEST.txt"
sums="$dir/SHA256SUMS.txt"
rm -f "$manifest" "$sums"
{
  echo "kind: $kind"
  echo "status: $status"
  echo "detail: $detail"
  echo "commit: ${GITHUB_SHA:-local}"
  echo "files:"
} > "$manifest"
: > "$sums"
(cd "$dir" && find . -type f | LC_ALL=C sort) | while IFS= read -r rel; do
  rel=${rel#./}
  case "$rel" in MANIFEST.txt|SHA256SUMS.txt) continue ;; esac
  printf '%s  %s\n' "$(sha_of "$dir/$rel")" "$rel" >> "$sums"
  printf '  %s  %s bytes  sha256:%s\n' "$rel" "$(size_of "$dir/$rel")" \
    "$(sha_of "$dir/$rel")" >> "$manifest"
done

if [ "$status" = refusal ]; then
  artifact_name="$base-REFUSAL-NOT-A-BUILD-${GITHUB_SHA:-local}"
else
  artifact_name="$base-${GITHUB_SHA:-local}"
fi

echo "verify-mvp-artifact: kind=$kind status=$status"
echo "  $detail"
echo "  artifact_name=$artifact_name"
cat "$manifest"

if [ -n "${GITHUB_OUTPUT:-}" ]; then
  {
    echo "status=$status"
    echo "artifact_name=$artifact_name"
  } >> "$GITHUB_OUTPUT"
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
    (cd "$dir" && find . -type f | LC_ALL=C sort) | while IFS= read -r rel; do
      rel=${rel#./}
      case "$rel" in MANIFEST.txt|SHA256SUMS.txt) continue ;; esac
      echo "| $rel | $(size_of "$dir/$rel") | \`$(sha_of "$dir/$rel")\` |"
    done
    echo ""
  } >> "$GITHUB_STEP_SUMMARY"
fi

[ "$status" != invalid ] || {
  echo "error: invalid $kind artifact:$problems" >&2
  echo "refusing to upload a partial/trivial payload as a build" >&2
  exit 1
}
exit 0
