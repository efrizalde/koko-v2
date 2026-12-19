#!/usr/bin/env bash
# Release dry-run: check everything that can be checked without
# cutting a release, and state plainly why this is not one yet.
#
# Usage: dry-run.sh [--strict] [artifact-dir ...]
#
#   No artifact dirs: version consistency (check-version.sh),
#   changelog state, and tag state only. Changelog/tag states:
#   [Unreleased] with no version heading (development), or a
#   dated "## [X.Y.Z] - YYYY-MM-DD" heading with no tag yet
#   (pre-tag: changelog finalized, tag not cut -- the state
#   docs/release-checklist.md step 2 produces) both pass; an
#   undated version heading, or a tag (this script is the
#   pre-tag gate and cannot prove verified release artifacts),
#   fails.
#   Artifact dirs: each downloaded/extracted artifact directory
#   must carry MANIFEST.txt + SHA256SUMS.txt (written by
#   scripts/verify-mvp-artifact.sh), checksums must verify, and
#   the manifest status is reported. A refusal artifact
#   (status: refusal, *-REFUSAL-NOT-A-BUILD-*) is counted as
#   NOT A BUILD, never as a platform covered. A directory
#   without a manifest fails: an unlabelled log or stub must
#   never pass as a build. Both mvp-build.yml and release.yml
#   run the verifier before upload, so every artifact they
#   produce carries the manifest this check requires.
#
# Exit status: 0 when every check that ran passed. The known
# blockers below are reported, not hidden; --strict additionally
# exits 1 while any blocker is open, for use as a release gate.
# Passing this script never means release-ready: see
# docs/release-checklist.md.
set -uo pipefail

strict=0
dirs=()
end_of_options=0
for arg in "$@"; do
  if [ "$end_of_options" -eq 1 ]; then
    case "$arg" in
      /*) dirs+=("$arg") ;;
      *) dirs+=("$PWD/$arg") ;;
    esac
    continue
  fi
  case "$arg" in
    --) end_of_options=1 ;;
    --strict) strict=1 ;;
    --*)
      echo "dry-run: unknown option: $arg" >&2
      echo "usage: dry-run.sh [--strict] [--] [artifact-dir ...]" >&2
      exit 2 ;;
    # Absolutize before cd so relative dirs resolve against the
    # caller's cwd, not the repo root.
    /*) dirs+=("$arg") ;;
    *) dirs+=("$PWD/$arg") ;;
  esac
done
cd "$(dirname "$0")/../.."

fail=0
note() { echo "dry-run: $*"; }
bad() { echo "dry-run: FAIL: $*" >&2; fail=1; }

# 1. Version single source + tag equality rules.
if bash scripts/release/check-version.sh; then
  note "version consistency ok"
else
  bad "check-version.sh failed"
fi
# Same parsing as check-version.sh's toml_version (whitespace and
# quote variants are valid TOML); an empty $ws here would silently
# skip the heading/tag checks below.
ws=$(awk '
  /^\[/ { line = $0; sub(/[ \t]#.*$/, "", line)
           gsub(/[ \t]/, "", line); f = (line == "[workspace.package]") }
  f && /^[ \t]*version[ \t]*=/ {
    if (match($0, /"[^"]*"/) || match($0, /'\''[^'\'']*'\''/)) {
      print substr($0, RSTART + 1, RLENGTH - 2); exit
    }
  }' Cargo.toml)
[ -n "$ws" ] || bad "cannot read workspace version from Cargo.toml"

# 2. Changelog/tag state. Development state: [Unreleased], no
#    version heading. Pre-tag state (checklist step 2): entries
#    moved under a dated "## [$ws] - YYYY-MM-DD" heading, tag
#    not cut yet -- legitimate, not a false release claim, and
#    [Unreleased] may already be gone. An undated heading is an
#    unfinished finalization. Headings for other versions are
#    history and ignored.
heading=""
if [ -n "$ws" ]; then
  heading=$(awk -v h="## [$ws]" 'index($0, h) == 1 { print; exit }' CHANGELOG.md)
  # A second heading for the same version (or a second
  # [Unreleased]) is a malformed changelog; first-wins parsing
  # would hide the duplicate and whichever state it claims.
  heading_count=$(awk -v h="## [$ws]" 'index($0, h) == 1 { n++ } END { print n + 0 }' CHANGELOG.md)
  [ "$heading_count" -le 1 ] ||
    bad "CHANGELOG.md has $heading_count [$ws] headings, want at most 1"
fi
unreleased_count=$(grep -c '^## \[Unreleased\]' CHANGELOG.md || true)
[ "$unreleased_count" -le 1 ] ||
  bad "CHANGELOG.md has $unreleased_count [Unreleased] headings, want at most 1"
tagged=0
if ! git rev-parse --git-dir >/dev/null 2>&1; then
  # Not a git checkout (or git is broken): tag state is unknown,
  # and "no tag" must not be claimed on no evidence.
  bad "cannot determine tag state: not a git checkout"
elif [ -n "$ws" ] && git rev-parse -q --verify "refs/tags/v$ws" >/dev/null 2>&1; then
  tagged=1
fi
if grep -q '^## \[Unreleased\]' CHANGELOG.md; then
  note "CHANGELOG.md has an [Unreleased] section"
elif [ -n "$heading" ]; then
  note "CHANGELOG.md has no [Unreleased] section (finalized changelog)"
else
  bad "CHANGELOG.md has neither an [Unreleased] section nor a [$ws] heading"
fi
if [ -n "$heading" ]; then
  # Real calendar date, not just digit shape: 2026-02-31 is an
  # unfinished finalization however well-formed it looks.
  heading_date_ok=0
  if [[ "$heading" =~ \ -\ ([0-9]{4})-([0-9]{2})-([0-9]{2})$ ]]; then
    hy=$((10#${BASH_REMATCH[1]}))
    hm=$((10#${BASH_REMATCH[2]}))
    hd=$((10#${BASH_REMATCH[3]}))
    case "$hm" in
      1|3|5|7|8|10|12) hmax=31 ;;
      4|6|9|11) hmax=30 ;;
      2)
        hmax=28
        if [ $((hy % 4)) -eq 0 ] &&
           { [ $((hy % 100)) -ne 0 ] || [ $((hy % 400)) -eq 0 ]; }; then
          hmax=29
        fi ;;
      *) hmax=0 ;;
    esac
    if [ "$hd" -ge 1 ] && [ "$hd" -le "$hmax" ]; then
      heading_date_ok=1
    fi
  fi
  if [ "$heading_date_ok" -eq 1 ]; then
    if [ "$tagged" -eq 0 ]; then
      note "pre-tag state: CHANGELOG.md finalized as [$ws], tag v$ws not cut yet"
    fi
  else
    bad "CHANGELOG.md heading '$heading' has no valid date; date it '## [$ws] - YYYY-MM-DD' before tagging"
  fi
fi

# 3. Tag state: this script is the pre-tag gate; a v<workspace>
#    tag claims this version shipped, which no dry-run can prove.
if [ "$tagged" -eq 1 ]; then
  if [ -n "$heading" ]; then
    bad "tag v$ws exists but no verified release artifacts do"
  else
    bad "tag v$ws exists but CHANGELOG.md has no [$ws] heading"
  fi
else
  note "no v${ws:-?} tag (correct: nothing released)"
fi

# 4. Honesty markers: the three public docs must keep saying so.
for f in README.md CHANGELOG.md docs/release-checklist.md; do
  if grep -qi 'not release\|not released\|no release' "$f"; then
    note "$f states not-released"
  else
    bad "$f no longer states not-released"
  fi
done

# 5. Artifact directories, when given.
real=0
refusals=0
seen_dirs=""
# ${dirs[@]+...} keeps empty-array expansion safe under set -u on
# bash 3.2 (macOS system bash).
for dir in ${dirs[@]+"${dirs[@]}"}; do
  if [ ! -d "$dir" ]; then
    bad "not a directory: $dir"
    continue
  fi
  # The same artifact passed twice (any spelling, or via a
  # symlink) must not count as two platforms covered.
  canon_dir=$(cd "$dir" && pwd -P)
  case $'\n'"$seen_dirs"$'\n' in
    *$'\n'"$canon_dir"$'\n'*)
      bad "$dir is the same artifact directory as an earlier argument"
      continue
      ;;
  esac
  seen_dirs="$seen_dirs"$'\n'"$canon_dir"
  if [ ! -f "$dir/MANIFEST.txt" ] || [ ! -f "$dir/SHA256SUMS.txt" ]; then
    bad "$dir lacks MANIFEST.txt/SHA256SUMS.txt (unverified artifact)"
    continue
  fi
  if (cd "$dir" && sha256sum -c SHA256SUMS.txt >/dev/null 2>&1) ||
     (cd "$dir" && shasum -a 256 -c SHA256SUMS.txt >/dev/null 2>&1); then
    note "$dir checksums verify"
  else
    bad "$dir SHA256SUMS.txt does not verify"
    continue
  fi
  # Checksums verifying is not enough: SHA256SUMS must list
  # exactly the files present (minus the manifest/sums pair), or
  # an unlisted payload could ride along unverified, and a
  # symlink would be invisible to both lists. The manifest is
  # not itself checksummed, so also cross-check its claims
  # against the tree (status below, NOT-A-BUILD marker).
  if [ -n "$(find "$dir" -type l 2>/dev/null | head -1)" ]; then
    bad "$dir contains a symlink (unchecksummed payload)"
    continue
  fi
  listed=$(awk '{ print substr($0, 67) }' "$dir/SHA256SUMS.txt" |
    LC_ALL=C sort)
  # Only the top-level pair is excluded: a nested MANIFEST.txt
  # is payload the verifier checksummed, and excluding it here
  # by basename would fail a genuine artifact (or hide a file).
  actual=$(cd "$dir" && find . -type f ! -path ./MANIFEST.txt \
    ! -path ./SHA256SUMS.txt | sed 's|^\./||' | LC_ALL=C sort)
  if [ "$listed" != "$actual" ]; then
    bad "$dir SHA256SUMS.txt does not list exactly the artifact files"
    continue
  fi
  # The manifest is not itself checksummed, so its shape is the
  # only evidence the verifier wrote it: exactly one each of
  # kind/status/detail/commit/files, kind a known verifier kind.
  # A hand-written 'status: real' alone must not count as a build.
  manifest_bad=0
  for key in kind status detail commit files; do
    key_count=$(grep -c "^$key:" "$dir/MANIFEST.txt" || true)
    if [ "$key_count" -ne 1 ]; then
      bad "$dir manifest has $key_count $key lines, want exactly 1"
      manifest_bad=1
    fi
  done
  [ "$manifest_bad" -eq 0 ] || continue
  kind=$(sed -n 's/^kind: //p' "$dir/MANIFEST.txt" | head -1 | tr -d '\r')
  case "$kind" in
    windows-exact|macos|web|windows-tauri|attempt|release-lib) ;;
    *)
      bad "$dir manifest kind '${kind:-missing}' is not a verifier kind"
      continue
      ;;
  esac
  # The manifest's own claims must agree with the tree: the
  # files: list names exactly the payload present, commit is a
  # sha (or local), detail is non-empty. A hand-written manifest
  # with the right five keys and a hello.txt payload used to
  # count as a real windows-exact build.
  manifest_list=$(awk '
    /^files:[ \t]*\r?$/ { in_files = 1; next }
    in_files {
      line = $0; sub(/\r$/, "", line)
      if (line !~ /^  /) { bad = 1; next }
      if (match(line, /  [0-9]+ bytes  sha256:[0-9a-f]+$/)) {
        hex = substr(line, RSTART)
        sub(/.*sha256:/, "", hex)
        if (length(hex) != 64) { bad = 1; next }
        print substr(line, 3, RSTART - 3)
      } else bad = 1
    }
    END { if (!in_files || bad) exit 1 }
  ' "$dir/MANIFEST.txt" | LC_ALL=C sort)
  if [ $? -ne 0 ] || [ "$manifest_list" != "$actual" ]; then
    bad "$dir manifest files: list does not match the artifact files"
    continue
  fi
  commit=$(sed -n 's/^commit: //p' "$dir/MANIFEST.txt" | head -1 | tr -d '\r')
  case "$commit" in
    local) ;;
    *[!0-9a-f]*|'')
      bad "$dir manifest commit '${commit:-missing}' is not a sha or local"
      continue
      ;;
    *)
      if [ "${#commit}" -lt 7 ] || [ "${#commit}" -gt 40 ]; then
        bad "$dir manifest commit '$commit' is not a sha or local"
        continue
      fi
      ;;
  esac
  detail=$(sed -n 's/^detail: //p' "$dir/MANIFEST.txt" | head -1 | tr -d '\r')
  if [ -z "$detail" ]; then
    bad "$dir manifest detail is empty"
    continue
  fi
  status=$(sed -n 's/^status: //p' "$dir/MANIFEST.txt" | head -1 | tr -d '\r')
  # Kind payload: status=real must carry the payload files the
  # verifier requires for that kind, and status=refusal must
  # not carry them (the verifier would not have labelled that
  # tree a refusal). Presence only; sizes/magic were the
  # verifier's job at staging time and checksums pin the bits.
  payload=0
  case "$kind" in
    windows-exact)
      if [ -f "$dir/app.plan" ] && [ -f "$dir/exact-windows.exe" ] &&
         [ -f "$dir/exact-windows-form.exe" ] && [ -f "$dir/hello.plan" ]; then
        payload=1
      fi
      [ -e "$dir/app.plan" ] && payload_partial=1 || payload_partial=0
      ;;
    macos)
      [ -n "$(find "$dir" -maxdepth 2 -name 'Koko-macos-unsigned-*.zip' -type f -print -quit 2>/dev/null)" ] && payload=1
      payload_partial=$payload
      ;;
    web)
      if [ -d "$dir/site" ] &&
         [ -n "$(find "$dir/site" -iname '*.html' -type f -print -quit 2>/dev/null)" ]; then
        payload=1
      fi
      [ -d "$dir/site" ] && payload_partial=1 || payload_partial=0
      ;;
    windows-tauri)
      [ -n "$(find "$dir" -maxdepth 2 -name 'Koko-MVP-windows-unsigned-*.exe' -type f -print -quit 2>/dev/null)" ] && payload=1
      payload_partial=$payload
      ;;
    attempt)
      if [ -d "$dir/output" ] &&
         [ -n "$(find "$dir/output" -type f -size +1048575c -print -quit 2>/dev/null)" ]; then
        payload=1
      fi
      payload_partial=$payload
      ;;
    release-lib)
      [ -n "$(find "$dir" -maxdepth 1 -type f \( -name '*.dll' -o -name '*.dylib' -o -name '*.so' -o -name '*.exe' \) -print -quit 2>/dev/null)" ] && payload=1
      payload_partial=$payload
      ;;
  esac
  case "$status" in
    real)
      if [ -f "$dir/NOT-A-BUILD.txt" ]; then
        bad "$dir claims status=real but carries NOT-A-BUILD.txt"
        continue
      fi
      if [ "$payload" -ne 1 ]; then
        bad "$dir claims status=real ($kind) but the kind payload is absent"
        continue
      fi
      real=$((real + 1))
      note "$dir status=real (bits present; usability unproven)"
      ;;
    refusal)
      if [ "$kind" = release-lib ]; then
        bad "$dir claims status=refusal but release-lib has no refusal outcome"
        continue
      fi
      if [ "$payload_partial" -eq 1 ]; then
        bad "$dir claims status=refusal ($kind) but carries kind payload"
        continue
      fi
      refusals=$((refusals + 1))
      note "$dir status=refusal (NOT A BUILD; platform not covered)"
      [ -f "$dir/NOT-A-BUILD.txt" ] ||
        bad "$dir is a refusal without NOT-A-BUILD.txt"
      ;;
    *)
      bad "$dir manifest status '${status:-missing}' is not real/refusal"
      ;;
  esac
done
if [ "${#dirs[@]}" -gt 0 ]; then
  note "artifacts: $real real, $refusals refusal (not builds)"
fi

# 6. Known blockers, stated every run so a green dry-run is
#    never read as release-ready. Keep in sync with
#    docs/release-checklist.md; delete a line only when its
#    blocker genuinely clears.
blockers=(
  "Windows: no exact packager; preview host untested on a real device; data:/symbol: images render, routed text fields type (caret-at-end/single-line/no-IME), live refresh works; no degrade flag needed or exists (fork 348a723a19); declared fetches/handlers, decorations, row insets, window-policy work"
  "macOS: no .app, exact build refuses on host.macos.store binding"
  "Linux: no build, clipboard copyText forces Rust query worker beside module calls"
  "Web/Tauri: static emitter cannot carry the live daemon link, no site, no Tauri .exe"
  "Android: plan refused, no signed APK (mobile deferred)"
  "Version line undecided: workspace $ws vs koko main 0.3.2 (human decision)"
  "Installer/signing/notarization undecided, nothing signed (human decision)"
  "Parity recapture and painted scroll/idle perf proof still owed"
)
note "NOT RELEASE-READY. Open blockers (docs/release-checklist.md):"
for b in "${blockers[@]}"; do
  note "  - $b"
done

if [ "$fail" -ne 0 ]; then
  note "dry-run checks FAILED"
  exit 1
fi
note "dry-run checks passed (this is not a release)"
if [ "$strict" -eq 1 ]; then
  note "--strict: exiting 1 while blockers above are open"
  exit 1
fi
exit 0
