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

# No :- default: an explicitly empty ceiling is a caller bug,
# not a request for the default, and must not pass silently.
ceiling=${EXACT_WARNING_CEILING-1}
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
# Set-but-empty EXACT_BIN is a caller bug, not the default
# binary: it used to surface as ': command not found' exit 127,
# indistinguishable from a broken exact install.
if [ -n "${EXACT_BIN+x}" ] && [ -z "$EXACT_BIN" ]; then
  echo "error: EXACT_BIN is set but empty" >&2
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
  out=$(cd apps/koko && "${EXACT_BIN-exact}" check app.contract 2>&1)
  status=$?
fi
printf '%s\n' "$out"

if [ "$status" -ne 0 ]; then
  echo "error: exact check failed (exit $status)" >&2
  exit "$status"
fi

# Empty output is no evidence a check ran: a truncated logfile,
# or EXACT_BIN pointing at /bin/true, would otherwise pass the
# ceiling with zero warnings by construction.
if [ -z "$(printf '%s' "$out" | tr -d ' \t\r\n')" ]; then
  echo "error: exact check produced no output; nothing was verified" >&2
  exit 1
fi

# Strip ANSI escapes and a UTF-8 BOM before counting: a log saved
# from a terminal (or a colour-forcing exact) prefixes each
# warning with ESC[...m, and '^warning' would count none of them.
# Count 'warning[' and 'warning:' alike, indented or not: if the
# diagnostic format drifts, the gate must keep counting warnings
# rather than silently counting zero of a new spelling.
esc=$(printf '\033')
bel=$(printf '\007')
bom=$(printf '\357\273\277')
# CR is a line separator too: a terminal log's progress line
# overwritten by a warning ("building...\rwarning[a]: ...")
# is one physical line, and '^warning' counted none of it.
# OSC/DCS/APC string sequences (hyperlinks and friends) prefix
# a warning the same way CSI colour does.
# CSI is ESC[ + parameter bytes (0x30-0x3F: digits ; : < = > ?)
# + intermediate bytes (0x20-0x2F) + a final byte (0x40-0x7E).
# The old [0-9;?]* class missed the colon form truecolor SGR
# (ESC[38:2::255:0:0m) and private-parameter sequences
# (ESC[>4;2m): the surviving final 'm' sat directly before
# 'warning' and the count pattern needs a non-letter there, so
# every such warning counted as zero. Single-character Fe
# escapes (ESC M, ESC 7, ...) prefix a warning the same way.
clean=$(printf '%s\n' "$out" | tr '\r' '\n' \
  | sed -E -e "s/$esc[]PX^_][^$bel$esc]*($bel|$esc\\\\)//g" \
  | sed -e "s/^$bom//" -e "s/$esc\[[0-?]*[ -\/]*[@-~]//g" \
        -e "s/$esc[()][A-Za-z0-9]//g" \
        -e "s/$esc[@-Z\\\\-_]//g")
# Error diagnostics fail the gate even in logfile mode, where
# there is no exit status to propagate: a saved log of a failed
# check (errors, no warnings) would otherwise pass the ceiling
# with zero warnings by construction. Bracketed and
# space-before-colon spellings ([warning] / warning :) count
# too: they are the same diagnostic under format drift, and
# counting zero of them passes any ceiling by construction.
# Count occurrences, not lines: grep -c counted a line holding
# two diagnostics ("warning: a; warning: b", or adjacent
# "warning:warning:") once, so a spliced/compacted log passed
# the ceiling with warnings to spare. The awk scan consumes
# each whole diagnostic, including a bracketed code: the real
# format "warning[check.warning] finding: ..." is ONE warning,
# and rescanning inside the brackets counted its code as a
# second one.
count_diag() { # <error|warning>
  printf '%s\n' "$clean" | awk -v word="$1" '
    {
      line = tolower($0)
      pat = "(^|[^a-z])(\\[[ \t]*)?" word \
            "[ \t]*(\\]|\\[|:|\\(([a-z0-9_-][a-z0-9_-]+|[a-rt-z0-9_-])\\):)"
      while (match(line, pat)) {
        n++
        matched = substr(line, RSTART, RLENGTH)
        line = substr(line, RSTART + RLENGTH)
        if (substr(matched, length(matched)) == "[") {
          close_at = index(line, "]")
          if (close_at > 0) line = substr(line, close_at + 1)
        }
      }
    }
    END { print n + 0 }'
}
errors=$(count_diag error)
if [ "$errors" -gt 0 ]; then
  echo "error: exact check reported $errors error(s)" >&2
  exit 1
fi
count=$(count_diag warning)
echo "exact check warnings: $count (ceiling $ceiling)"
if [ "$count" -gt "$ceiling" ]; then
  echo "error: $count exact warnings exceed ceiling $ceiling;" >&2
  echo "fix the new warning(s) or justify raising the ceiling in" >&2
  echo "docs/m9-transcript-composer.md and this script." >&2
  exit 1
fi
