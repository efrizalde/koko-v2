#!/usr/bin/env bash
# Self-tests for the release/packaging shell scripts in scripts/.
#
# Usage: scripts/test-scripts.sh
#
# Exercises verify-mvp-artifact.sh (real/refusal/invalid outcomes,
# MANIFEST/SHA256SUMS, NOT-A-BUILD labelling), check-version.sh
# (tag match/mismatch), check-exact-warnings.sh (ceiling parsing),
# release/dry-run.sh (artifact dirs, --strict, changelog/tag
# states), collect-artifacts.sh and measure-idle.sh against temp
# fixtures. No network, seconds. check-version/dry-run read the
# real repo (version, changelog) -- that is their job; the
# changelog/tag states dry-run must distinguish (development,
# pre-tag finalized, undated heading, tagged) run on a fixture
# repo the script is copied into, so the real tree is untouched.
#
# CI note: no workflow runs this yet; wiring it needs a
# .github/workflows edit (one step: bash scripts/test-scripts.sh).
set -u
cd "$(dirname "$0")/.." || exit 1
ROOT=$PWD

TMP=$(mktemp -d "${TMPDIR:-/tmp}/koko-script-tests.XXXXXX") || exit 1
trap 'rm -rf "$TMP"' EXIT

pass=0
fail=0
OUT=""
STATUS=0

# run <cmd...>: capture combined output in $OUT, exit code in $STATUS
run() {
  OUT=$("$@" 2>&1)
  STATUS=$?
}

ok() { pass=$((pass + 1)); }
bad() {
  fail=$((fail + 1))
  echo "FAIL: $1" >&2
  [ -n "$OUT" ] && printf '%s\n' "$OUT" | sed 's/^/    /' >&2
  OUT=""
}

expect_status() { # <name> <wanted-status>
  if [ "$STATUS" -eq "$2" ]; then ok; else
    bad "$1: exit $STATUS, want $2"
  fi
}
expect_nonzero() { # <name>
  if [ "$STATUS" -ne 0 ]; then ok; else bad "$1: exit 0, want nonzero"; fi
}
expect_contains() { # <name> <needle> [haystack]
  case "${3:-$OUT}" in
    *"$2"*) ok ;;
    *) bad "$1: missing '$2'" ;;
  esac
}
expect_file() { # <name> <path>
  if [ -f "$2" ]; then ok; else bad "$1: no file $2"; fi
}
expect_no_file() { # <name> <path>
  if [ ! -e "$2" ]; then ok; else bad "$1: unexpected file $2"; fi
}

# make_file <path> <bytes> [magic-prefix]
make_file() {
  mkdir -p "$(dirname "$1")"
  head -c "$2" /dev/zero > "$1"
  if [ $# -ge 3 ]; then
    printf '%s' "$3" | dd of="$1" bs=1 conv=notrunc 2>/dev/null
  fi
}
make_text() { # <path> <text>
  mkdir -p "$(dirname "$1")"
  printf '%s\n' "$2" > "$1"
}

VERIFY="bash $ROOT/scripts/verify-mvp-artifact.sh"
# shellcheck disable=SC2086
verify() { run $VERIFY "$@"; }

sums_verify() { # <name> <dir>
  run bash -c 'cd "$1" && sha256sum -c SHA256SUMS.txt' _ "$2"
  expect_status "$1: SHA256SUMS verifies" 0
}

echo "== verify-mvp-artifact: windows-exact =="
d=$TMP/win-real
make_file "$d/app.plan" 200000
make_file "$d/exact-windows-form.exe" 1100000 MZ
make_file "$d/exact-windows.exe" 1100000 MZ
make_file "$d/hello.plan" 257
make_text "$d/windows-plan.log" "built"
make_text "$d/README.txt" "preview"
GITHUB_OUTPUT=$TMP/gh-out GITHUB_STEP_SUMMARY=$TMP/gh-summary \
  run bash "$ROOT/scripts/verify-mvp-artifact.sh" windows-exact "$d" koko-mvp-windows-exact-preview
expect_status "windows-exact real" 0
expect_contains "windows-exact real status" "status=real"
expect_file "windows-exact real manifest" "$d/MANIFEST.txt"
expect_contains "manifest status real" "status: real" "$(cat "$d/MANIFEST.txt")"
expect_no_file "real has no NOT-A-BUILD" "$d/NOT-A-BUILD.txt"
expect_contains "artifact name has no REFUSAL" \
  "artifact_name=koko-mvp-windows-exact-preview-" "$(cat "$TMP/gh-out")"
case "$(cat "$TMP/gh-out")" in
  *REFUSAL*) bad "real artifact name labelled REFUSAL" ;;
  *) ok ;;
esac
expect_contains "step summary written" "windows-exact — real" "$(cat "$TMP/gh-summary")"
sums_verify "windows-exact real" "$d"
# Re-running is idempotent: identical checksums, still real.
cp "$d/SHA256SUMS.txt" "$TMP/sums-first"
verify windows-exact "$d"
expect_status "windows-exact real re-run" 0
run cmp "$TMP/sums-first" "$d/SHA256SUMS.txt"
expect_status "re-run checksums identical" 0

d=$TMP/win-refusal
make_text "$d/windows-plan.log" "refused: form regions"
GITHUB_OUTPUT=$TMP/gh-out2 run bash "$ROOT/scripts/verify-mvp-artifact.sh" \
  windows-exact "$d" koko-mvp-windows-exact-preview
expect_status "windows-exact refusal" 0
expect_contains "refusal status" "status=refusal"
expect_file "refusal NOT-A-BUILD" "$d/NOT-A-BUILD.txt"
expect_contains "refusal name labelled" \
  "artifact_name=koko-mvp-windows-exact-preview-REFUSAL-NOT-A-BUILD-" \
  "$(cat "$TMP/gh-out2")"
expect_contains "manifest status refusal" "status: refusal" "$(cat "$d/MANIFEST.txt")"
sums_verify "windows-exact refusal" "$d"
# Same dir later staged real: stale NOT-A-BUILD must be removed.
make_file "$d/app.plan" 200000
make_file "$d/exact-windows-form.exe" 1100000 MZ
make_file "$d/exact-windows.exe" 1100000 MZ
make_file "$d/hello.plan" 257
make_text "$d/README.txt" "preview"
verify windows-exact "$d"
expect_status "refusal dir restaged real" 0
expect_no_file "stale NOT-A-BUILD removed" "$d/NOT-A-BUILD.txt"

d=$TMP/win-invalid-missing
make_file "$d/app.plan" 200000
make_text "$d/windows-plan.log" "built"
make_text "$d/README.txt" "preview"
verify windows-exact "$d"
expect_status "windows-exact missing exes invalid" 1
expect_contains "invalid names missing exe" "missing:exact-windows.exe"
expect_contains "manifest status invalid" "status: invalid" "$(cat "$d/MANIFEST.txt")"

d=$TMP/win-invalid-stub
make_file "$d/app.plan" 200000
make_file "$d/exact-windows-form.exe" 837 MZ
make_file "$d/exact-windows.exe" 1100000 MZ
make_file "$d/hello.plan" 257
make_text "$d/windows-plan.log" "built"
make_text "$d/README.txt" "preview"
verify windows-exact "$d"
expect_status "windows-exact stub exe invalid" 1
expect_contains "invalid names trivial exe" "trivial:exact-windows-form.exe"

d=$TMP/win-invalid-magic
make_file "$d/app.plan" 200000
make_file "$d/exact-windows-form.exe" 1100000 MZ
make_file "$d/exact-windows.exe" 1100000 ZZ
make_file "$d/hello.plan" 257
make_text "$d/windows-plan.log" "built"
make_text "$d/README.txt" "preview"
verify windows-exact "$d"
expect_status "windows-exact bad magic invalid" 1
expect_contains "invalid names bad magic" "bad-magic:exact-windows.exe"

d=$TMP/win-invalid-nolog
mkdir -p "$d"
verify windows-exact "$d"
expect_status "windows-exact empty dir invalid (no refusal log)" 1

echo "== verify-mvp-artifact: macos / web / windows-tauri / attempt =="
d=$TMP/mac-real
make_text "$d/macos-build.log" "built"
make_file "$d/Koko-macos-unsigned-abc.zip" 1100000 PK
verify macos "$d"
expect_status "macos real" 0
expect_contains "macos real status" "status=real"
sums_verify "macos real" "$d"

d=$TMP/mac-refusal
make_text "$d/macos-build.log" "refused: host.macos.store"
verify macos "$d"
expect_status "macos refusal" 0
expect_file "macos refusal NOT-A-BUILD" "$d/NOT-A-BUILD.txt"

d=$TMP/mac-invalid
make_text "$d/macos-build.log" "built"
make_file "$d/Koko-macos-unsigned-abc.zip" 900 PK
verify macos "$d"
expect_status "macos trivial zip invalid" 1

d=$TMP/web-real
make_text "$d/web-build.log" "built"
make_file "$d/site/index.html" 20000 "<html>"
verify web "$d"
expect_status "web real" 0
sums_verify "web real" "$d"

d=$TMP/web-refusal
make_text "$d/web-build.log" "refused: no carrier"
verify web "$d"
expect_status "web refusal" 0
expect_contains "web refusal status" "status=refusal"

d=$TMP/web-invalid
make_text "$d/web-build.log" "built"
make_file "$d/site/index.html" 100 "<html>"
verify web "$d"
expect_status "web trivial site invalid" 1

d=$TMP/tauri-real
make_file "$d/Koko-MVP-windows-unsigned-abc.exe" 1100000 MZ
verify windows-tauri "$d"
expect_status "windows-tauri real" 0

d=$TMP/tauri-refusal
make_text "$d/README.txt" "no site to embed"
verify windows-tauri "$d"
expect_status "windows-tauri refusal" 0
expect_file "tauri refusal NOT-A-BUILD" "$d/NOT-A-BUILD.txt"

d=$TMP/tauri-invalid
make_file "$d/Koko-MVP-windows-unsigned-abc.exe" 1100000 ZZ
verify windows-tauri "$d"
expect_status "windows-tauri bad magic invalid" 1

d=$TMP/attempt-real
make_text "$d/linux-build.log" "built"
make_file "$d/output/koko" 1100000
verify attempt "$d"
expect_status "attempt real" 0

d=$TMP/attempt-refusal
make_text "$d/linux-build.log" "refused"
verify attempt "$d"
expect_status "attempt refusal" 0
expect_contains "attempt refusal status" "status=refusal"

d=$TMP/attempt-invalid
mkdir -p "$d"
verify attempt "$d"
expect_status "attempt without log invalid" 1

echo "== verify-mvp-artifact: release-lib / usage =="
d=$TMP/lib-real
make_text "$d/README.txt" "dev libraries"
make_file "$d/libkoko_logic.so" 200000 "$(printf '\177ELF')"
verify release-lib "$d"
expect_status "release-lib .so real" 0
sums_verify "release-lib real" "$d"

d=$TMP/lib-space
make_text "$d/README.txt" "dev libraries"
make_file "$d/my lib.dll" 200000 MZ
verify release-lib "$d"
expect_status "release-lib payload with space in name" 0

d=$TMP/lib-none
make_text "$d/README.txt" "dev libraries"
verify release-lib "$d"
expect_status "release-lib no payload invalid (no refusal outcome)" 1
expect_no_file "release-lib invalid has no NOT-A-BUILD" "$d/NOT-A-BUILD.txt"

d=$TMP/lib-badmagic
make_text "$d/README.txt" "dev libraries"
make_file "$d/koko_logic.dll" 200000 ZZ
verify release-lib "$d"
expect_status "release-lib bad magic invalid" 1

verify bogus-kind "$TMP/lib-real"
expect_status "unknown kind" 2
verify macos "$TMP/does-not-exist"
expect_status "missing dir" 2

echo "== check-version =="
ws=$(awk '/^\[workspace\.package\]/{f=1} f && /^version = /{gsub(/"/,"",$3); print $3; exit}' "$ROOT/Cargo.toml")
run bash "$ROOT/scripts/release/check-version.sh"
expect_status "check-version internal consistency" 0
run bash "$ROOT/scripts/release/check-version.sh" "v$ws"
expect_status "check-version matching tag" 0
run bash "$ROOT/scripts/release/check-version.sh" "v$ws-mismatch"
expect_status "check-version mismatched tag" 1
run bash "$ROOT/scripts/release/check-version.sh" "$ws"
expect_status "check-version tag without v prefix" 1

echo "== check-exact-warnings =="
make_text "$TMP/log0" "check ok"
printf 'warning[lower-row-lookup]: bounded\n' > "$TMP/log1"
printf 'warning[a]: one\nwarning[b]: two\n' > "$TMP/log2"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log0"
expect_status "0 warnings under ceiling" 0
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log1"
expect_status "1 warning at ceiling" 0
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log2"
expect_status "2 warnings over ceiling" 1
EXACT_WARNING_CEILING=2 run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log2"
expect_status "2 warnings at raised ceiling" 0
EXACT_WARNING_CEILING=0 run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log1"
expect_status "1 warning over zero ceiling" 1
EXACT_WARNING_CEILING=abc run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/log2"
expect_nonzero "non-numeric ceiling must not silently pass"
run bash "$ROOT/scripts/check-exact-warnings.sh" "$TMP/no-such-log"
expect_nonzero "missing logfile"
# Relative logfile resolves against the caller's cwd, not repo root.
cp "$TMP/log1" "$TMP/rel.log"
run bash -c 'cd "$1" && bash "$2/scripts/check-exact-warnings.sh" rel.log' _ "$TMP" "$ROOT"
expect_status "relative logfile from caller cwd" 0
# EXACT_BIN path: failing exact propagates; warning output is gated.
printf '#!/bin/sh\necho boom >&2\nexit 7\n' > "$TMP/exact-fail"
printf '#!/bin/sh\necho "warning[a]: one"\necho "warning[b]: two"\n' > "$TMP/exact-warn"
chmod +x "$TMP/exact-fail" "$TMP/exact-warn"
EXACT_BIN="$TMP/exact-fail" run bash "$ROOT/scripts/check-exact-warnings.sh"
expect_status "exact failure propagates" 7
EXACT_BIN="$TMP/exact-warn" run bash "$ROOT/scripts/check-exact-warnings.sh"
expect_status "exact warnings over ceiling" 1

echo "== collect-artifacts =="
mkdir -p "$TMP/collect/src/sub" "$TMP/collect/src/.exact/checkout"
make_file "$TMP/collect/src/sub/koko.exe" 5000 MZ
make_file "$TMP/collect/src/.exact/checkout/framework.exe" 5000 MZ
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows src' _ "$TMP/collect" "$ROOT"
expect_status "collect windows search" 0
expect_file "collect copied exe" "$TMP/collect/dist/windows/koko.exe"
expect_no_file "collect excludes framework checkout" "$TMP/collect/dist/windows/framework.exe"
run bash -c 'cd "$1/dist/windows" && sha256sum -c SHA256SUMS.txt' _ "$TMP/collect"
expect_status "collect checksums verify" 0
# Stale file from an earlier run must not ride along.
make_file "$TMP/collect/dist/windows/stale.exe" 5000 MZ
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows src' _ "$TMP/collect" "$ROOT"
expect_status "collect re-run" 0
expect_no_file "collect drops stale artifact" "$TMP/collect/dist/windows/stale.exe"

mkdir -p "$TMP/collect2/build/assets"
make_file "$TMP/collect2/build/koko.exe" 5000 MZ
make_file "$TMP/collect2/build/runtime.dll" 5000 MZ
make_text "$TMP/collect2/build/assets/app.txt" "asset"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/koko.exe' _ "$TMP/collect2" "$ROOT"
expect_status "collect explicit artifact" 0
expect_file "collect sidecar dll" "$TMP/collect2/dist/windows/runtime.dll"
expect_file "collect sidecar assets" "$TMP/collect2/dist/windows/assets/app.txt"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" windows unused build/missing.exe' _ "$TMP/collect2" "$ROOT"
expect_status "collect missing explicit artifact" 1
mkdir -p "$TMP/collect3/empty"
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" android empty' _ "$TMP/collect3" "$ROOT"
expect_status "collect nothing found" 1
run bash -c 'cd "$1" && bash "$2/scripts/release/collect-artifacts.sh" plan9 empty' _ "$TMP/collect3" "$ROOT"
expect_status "collect unknown platform" 2

echo "== measure-idle =="
sleep 5 &
sleeper=$!
run bash "$ROOT/scripts/release/measure-idle.sh" "$sleeper" 1 50
expect_status "idle sleeper under budget" 0
expect_contains "idle report" "idle CPU"
bash -c 'while :; do :; done' &
busy=$!
run bash "$ROOT/scripts/release/measure-idle.sh" "$busy" 1 1
expect_nonzero "busy loop over budget"
kill "$sleeper" "$busy" 2>/dev/null
wait "$sleeper" "$busy" 2>/dev/null
run bash "$ROOT/scripts/release/measure-idle.sh" 999999 1 1
expect_nonzero "nonexistent pid"
run bash "$ROOT/scripts/release/measure-idle.sh" $$ 0 1
expect_nonzero "zero-second window rejected"
run bash "$ROOT/scripts/release/measure-idle.sh" $$ abc 1
expect_nonzero "non-numeric seconds rejected"

echo "== dry-run =="
run bash "$ROOT/scripts/release/dry-run.sh"
expect_status "dry-run repo checks" 0
expect_contains "dry-run states not release-ready" "NOT RELEASE-READY"
run bash "$ROOT/scripts/release/dry-run.sh" --strict
expect_status "dry-run --strict fails while blockers open" 1
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/win-real"
expect_status "dry-run real artifact dir" 0
expect_contains "dry-run counts real" "1 real, 0 refusal"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/mac-refusal"
expect_status "dry-run refusal artifact dir" 0
expect_contains "dry-run counts refusal as not a build" "0 real, 1 refusal"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/does-not-exist"
expect_status "dry-run missing dir" 1
mkdir -p "$TMP/unlabelled"
make_text "$TMP/unlabelled/build.log" "log only"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/unlabelled"
expect_status "dry-run unlabelled dir" 1
cp -R "$TMP/win-real" "$TMP/corrupt"
printf 'tampered\n' >> "$TMP/corrupt/README.txt"
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/corrupt"
expect_status "dry-run corrupted checksum" 1
cp -R "$TMP/mac-refusal" "$TMP/refusal-nomarker"
rm "$TMP/refusal-nomarker/NOT-A-BUILD.txt"
# Removing the marker also breaks its checksum; regenerate sums so
# only the missing-marker check can fail.
(cd "$TMP/refusal-nomarker" && sha256sum macos-build.log > SHA256SUMS.txt)
run bash "$ROOT/scripts/release/dry-run.sh" "$TMP/refusal-nomarker"
expect_status "dry-run refusal without marker" 1
# Relative artifact dir resolves against the caller's cwd.
run bash -c 'cd "$1" && bash "$2/scripts/release/dry-run.sh" win-real' _ "$TMP" "$ROOT"
expect_status "dry-run relative dir from caller cwd" 0
run bash "$ROOT/scripts/release/dry-run.sh" --bogus
expect_status "dry-run unknown flag" 2
expect_contains "dry-run unknown flag named" "unknown option"

# Changelog/tag states, on a fixture repo: dry-run + check-version
# copied in (they cd relative to themselves), minimal files for
# every check they run, git repo so tag state is controllable.
FIX="$TMP/dry-fixture"
mkdir -p "$FIX/scripts/release" "$FIX/crates/x" "$FIX/apps/koko/data" \
  "$FIX/apps/koko/logic" "$FIX/mvp/tauri/src-tauri" "$FIX/docs"
cp "$ROOT/scripts/release/dry-run.sh" "$ROOT/scripts/release/check-version.sh" \
  "$FIX/scripts/release/"
printf '[workspace.package]\nversion = "0.1.0"\n' > "$FIX/Cargo.toml"
for f in crates/x/Cargo.toml apps/koko/data/Cargo.toml apps/koko/logic/Cargo.toml; do
  printf 'version.workspace = true\n' > "$FIX/$f"
done
printf 'version = "0.1.0"\n' > "$FIX/mvp/tauri/src-tauri/Cargo.toml"
printf '{"version": "0.1.0"}\n' > "$FIX/mvp/tauri/src-tauri/tauri.conf.json"
make_text "$FIX/README.md" "not released"
make_text "$FIX/docs/release-checklist.md" "not release-ready"
fixture_changelog() { printf '%s\n' "$1" > "$FIX/CHANGELOG.md"; }
fixture_changelog '# Changelog
Not released yet.

## [Unreleased]

- work'
(cd "$FIX" && git init -q && git add -A &&
  git -c user.email=test@example.invalid -c user.name=test commit -qm fixture)
run bash "$FIX/scripts/release/dry-run.sh"
expect_status "dry-run fixture development state" 0
expect_contains "dry-run fixture no tag" "no v0.1.0 tag"
# Pre-tag: dated heading, Unreleased kept -- finalized, not a
# false release claim (release-checklist step 2 state).
fixture_changelog '# Changelog
Not released yet.

## [Unreleased]

## [0.1.0] - 2026-12-20

- work'
run bash "$FIX/scripts/release/dry-run.sh"
expect_status "dry-run pre-tag dated heading" 0
expect_contains "dry-run names pre-tag state" "pre-tag state"
# Pre-tag with Unreleased already removed.
fixture_changelog '# Changelog
Not released yet.

## [0.1.0] - 2026-12-20

- work'
run bash "$FIX/scripts/release/dry-run.sh"
expect_status "dry-run pre-tag without Unreleased" 0
expect_contains "dry-run finalized without Unreleased" "finalized changelog"
# A heading for another version is history, not a claim on 0.1.0.
fixture_changelog '# Changelog
Not released yet.

## [Unreleased]

- work

## [0.0.9] - 2026-12-01

- old'
run bash "$FIX/scripts/release/dry-run.sh"
expect_status "dry-run other-version heading is history" 0
# Undated heading: unfinished finalization, fails with the fix.
fixture_changelog '# Changelog
Not released yet.

## [Unreleased]

## [0.1.0]

- work'
run bash "$FIX/scripts/release/dry-run.sh"
expect_status "dry-run undated heading" 1
expect_contains "dry-run undated heading named" "has no date"
# Neither Unreleased nor a version heading.
fixture_changelog '# Changelog
Not released yet.

- work'
run bash "$FIX/scripts/release/dry-run.sh"
expect_status "dry-run changelog with no sections" 1
expect_contains "dry-run missing sections named" "neither an [Unreleased] section"
# Tagged: pre-tag gate cannot prove a release, dated heading or not.
fixture_changelog '# Changelog
Not released yet.

## [0.1.0] - 2026-12-20

- work'
(cd "$FIX" && git tag v0.1.0)
run bash "$FIX/scripts/release/dry-run.sh"
expect_status "dry-run tagged with dated heading" 1
expect_contains "dry-run tagged named" "tag v0.1.0 exists"
fixture_changelog '# Changelog
Not released yet.

## [Unreleased]

- work'
run bash "$FIX/scripts/release/dry-run.sh"
expect_status "dry-run tagged without heading" 1
expect_contains "dry-run tagged without heading named" "no [0.1.0] heading"

echo "== parity compare =="
run python3 "$ROOT/scripts/parity/test_parity.py"
expect_status "parity compare self-tests" 0
expect_contains "parity self-tests all pass" "0 failed"

echo "== script hygiene =="
for s in scripts/check-exact-warnings.sh scripts/verify-mvp-artifact.sh \
         scripts/release/check-version.sh scripts/release/collect-artifacts.sh \
         scripts/release/dry-run.sh scripts/release/measure-idle.sh \
         scripts/parity/run.sh \
         scripts/test-scripts.sh; do
  run bash -n "$ROOT/$s"
  expect_status "bash -n $s" 0
  if [ -x "$ROOT/$s" ]; then ok; else bad "$s not executable"; fi
done

echo
echo "test-scripts: $pass passed, $fail failed"
[ "$fail" -eq 0 ]
