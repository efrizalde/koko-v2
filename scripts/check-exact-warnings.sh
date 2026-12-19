#!/usr/bin/env bash
# Exact contract warning ceiling.
#
# `exact check` exits 0 with warnings, so CI would silently accept
# new contract warnings (perf cliffs, colour/plural slips) forever.
# This gate fails when the warning count exceeds the ceiling.
#
# Ceiling is 1: the single remaining warning is the documented,
# bounded lower-row-lookup on shellDockRows (see
# docs/m9-transcript-composer.md). Lower the ceiling when it is
# fixed; raising it needs the same justification in that doc.
#
# Usage:
#   scripts/check-exact-warnings.sh            # run exact check
#   scripts/check-exact-warnings.sh LOGFILE    # parse a saved log
# Env: EXACT_BIN (default: exact on PATH),
#      EXACT_WARNING_CEILING (default: 1)
set -u

if [ $# -gt 1 ]; then
  echo "usage: check-exact-warnings.sh [LOGFILE]" >&2
  exit 2
fi

ceiling=${EXACT_WARNING_CEILING:-1}
case "$ceiling" in
  ''|*[!0-9]*)
    echo "error: EXACT_WARNING_CEILING '$ceiling' is not a count" >&2
    exit 2 ;;
esac
# A ceiling beyond shell integer range makes [ -gt ] error out and
# the gate silently pass; no real warning count needs 10 digits.
if [ "${#ceiling}" -gt 9 ]; then
  echo "error: EXACT_WARNING_CEILING '$ceiling' is not a count" >&2
  exit 2
fi

# Read the logfile before cd so a relative path resolves against
# the caller's cwd, not the repo root.
if [ $# -ge 1 ]; then
  out=$(cat "$1") || exit 1
  status=0
fi
cd "$(dirname "$0")/.." || exit 1

if [ $# -ge 1 ]; then
  :
else
  out=$(cd apps/koko && "${EXACT_BIN:-exact}" check app.contract 2>&1)
  status=$?
fi
printf '%s\n' "$out"

if [ "$status" -ne 0 ]; then
  echo "error: exact check failed (exit $status)" >&2
  exit "$status"
fi

# Strip ANSI colour escapes before counting: a log saved from a
# terminal (or a colour-forcing exact) prefixes each warning
# with ESC[...m, and '^warning' would count none of them.
esc=$(printf '\033')
count=$(printf '%s\n' "$out" \
  | sed "s/$esc\[[0-9;]*m//g" | grep -c '^warning\[' || true)
echo "exact check warnings: $count (ceiling $ceiling)"
if [ "$count" -gt "$ceiling" ]; then
  echo "error: $count exact warnings exceed ceiling $ceiling;" >&2
  echo "fix the new warning(s) or justify raising the ceiling in" >&2
  echo "docs/m9-transcript-composer.md and this script." >&2
  exit 1
fi
