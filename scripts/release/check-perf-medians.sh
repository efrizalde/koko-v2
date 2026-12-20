#!/usr/bin/env bash
# Calibrated regression ceilings for perf_gate medians.
#
# perf_gate's own budgets are half a 60 Hz frame (8.333 ms) and
# 50 ms for the fold. Measured CI medians sit 6x-900x under
# those, so the gate as wired only catches a blow past half a
# frame, not a 3x regression. This script reads perf_gate
# stdout and enforces per-measurement ceilings calibrated at
# ~3x the worst median from five CI runs on 2026-12-19
# (ubuntu-24.04, Rust 1.100.1; runs and ranges recorded in
# docs/release-perf-gate.md). 3x, not the 2x the doc once
# floated: five samples from one evening, run-to-run spread
# already 1.65x, and the slower local VM's prepend median
# (3.315 ms) would fail a 2x-worst-CI ceiling. Recalibrate
# from recorded runs; never loosen a ceiling to make a red
# run green without recording why in the doc.
#
# Wired into CI: the ci.yml perf job runs perf_gate and this
# checker as two steps, so perf_gate's own exit code still
# gates and no pipefail assumption is made:
#
#   cargo run --release -p koko-core --example perf_gate > perf-gate.log
#   bash scripts/release/check-perf-medians.sh perf-gate.log
#
# A green CI perf job therefore proves the half-frame budgets
# and these loose (~3x worst observed CI median) ceilings --
# not painted-frame or idle numbers. Ceilings are
# calibrated to GitHub's ubuntu-24.04 runners; slower local
# hardware can exceed them without a code regression -- compare
# ratios on one machine, absolutes on the runner class.
# check-perf-coverage.sh guards these values against the doc.
#
# Usage: check-perf-medians.sh [perf-gate-log]   (default stdin)
# Exit 1: a median over its ceiling, a missing/duplicate/
# unknown measurement, a FAIL line, or no final PASS line.
# Exit 2: usage error or unreadable input.
set -u

if [ $# -gt 1 ]; then
  echo "usage: check-perf-medians.sh [perf-gate-log]" >&2
  exit 2
fi
# No :- default: an explicit empty path is a caller bug, not
# a request to read stdin.
input="${1-/dev/stdin}"
if [ $# -eq 1 ] && { [ ! -r "$input" ] || [ -d "$input" ]; }; then
  # A directory is "readable" but read fails on it mid-loop,
  # which used to surface as an unbound-variable crash.
  echo "error: cannot read '$input'" >&2
  exit 2
fi

# Canonical ceilings, ms: perf_gate label|ceiling|budget.
# The budget column is perf_gate's own printed budget (fold
# 50 ms, per-frame 8.333 ms): a log whose budget column was
# loosened must not pass on ceilings alone while claiming
# PASS against a budget nobody calibrated.
# Keep in sync with docs/release-perf-gate.md (coverage-guarded).
ceilings='snapshot fold (1000 messages)|0.80|50.000
group_turns (all blocks)|0.80|8.333
scroll window derive (80 blocks)|0.05|8.333
build_rows (all blocks, live announce)|4.50|8.333
prepend 40-turn page|4.20|8.333'

ceiling_for() { # <label> -> "ceiling budget" or empty
  printf '%s\n' "$ceilings" | awk -F'|' -v l="$1" \
    '$1 == l { print $2, $3; exit }'
}

fail=0
seen=""
pass_line=0
while IFS= read -r line || [ -n "$line" ]; do
  # A log saved on Windows arrives CRLF; the CR is not part of
  # the verdict and must not make every line unparseable.
  line=${line%$'\r'}
  # A log saved from a terminal (or a colour-forcing runner)
  # wraps the verdict in ANSI escapes, a BOM, or NBSP/ZWSP
  # padding: 'ESC[31mperf gate: FAIL' spliced beside the
  # canonical PASS matched no verdict spelling and was
  # ignored, so the log passed on the PASS alone. Strip the
  # decoration before any matching, as check-exact-warnings
  # does for diagnostics.
  esc=$(printf '\033'); bel=$(printf '\007')
  bom=$(printf '\357\273\277'); nbsp=$(printf '\302\240')
  zwsp=$(printf '\342\200\213'); zwnj=$(printf '\342\200\214')
  zwj=$(printf '\342\200\215'); wj=$(printf '\342\201\240')
  # The rest of the decoration family, as check-exact-warnings
  # normalizes it: Unicode spaces, soft hyphen and friends
  # split 'perf gate'/'median' so a spliced FAIL or an extra
  # measurement matched no drift spelling and was ignored
  # while the canonical lines passed.
  uspace=$(printf '\342\200'); uspace_lo=$(printf '\200')
  uspace_hi=$(printf '\212'); nnbsp=$(printf '\342\200\257')
  mmsp=$(printf '\342\201\237'); idsp=$(printf '\343\200\200')
  ogham=$(printf '\341\232\200'); shy=$(printf '\302\255')
  mvs=$(printf '\341\240\216'); cgj=$(printf '\314\217')
  vs16=$(printf '\357\270\217'); fwcolon=$(printf '\357\274\232')
  # LC_ALL=C: byte-range brackets match nothing in a UTF-8
  # locale, where the U+2000-U+200A spaces survived intact.
  line=$(printf '%s' "$line" | tr '\013\014' '  ' \
    | LC_ALL=C sed -E -e "s/$esc[]PX^_][^$bel$esc]*($bel|$esc\\\\)//g" \
    | LC_ALL=C sed -e "s/$bom//g" -e "s/$nbsp/ /g" -e "s/$zwsp//g" \
          -e "s/$zwnj//g" -e "s/$zwj//g" -e "s/$wj//g" \
          -e "s/$uspace[$uspace_lo-$uspace_hi]/ /g" \
          -e "s/$nnbsp/ /g" -e "s/$mmsp/ /g" -e "s/$idsp/ /g" \
          -e "s/$ogham/ /g" -e "s/$fwcolon/:/g" \
          -e "s/$shy//g" -e "s/$mvs//g" -e "s/$cgj//g" \
          -e "s/$vs16//g" \
          -e "s/$esc\[[0-?]*[ -\/]*[@-~]//g" \
          -e "s/$esc[()][A-Za-z0-9]//g" \
          -e "s/$esc[@-Z\\\\-_]//g")
  # Drift detection is case-insensitive: an extra measurement
  # spelled 'Median' or a 'PERF GATE: FAIL' line was ignored
  # outright, so a spliced log carrying both still passed on
  # the five canonical lines. Exact spellings are matched on
  # $line below; anything median/verdict-shaped in another case
  # is unparseable drift, never silence.
  lower=$(printf '%s' "$line" | tr 'A-Z' 'a-z')
  # Leading whitespace is drift too: an indented
  # '  perf gate: FAIL' spliced beside the canonical PASS was
  # ignored outright, so the log passed on the PASS alone.
  trimmed=$(printf '%s' "$lower" | sed 's/^[[:space:]]*//')
  case "$line" in
    "perf gate: PASS"|"perf gate: FAIL") ;;
    *)
      # A verdict anywhere in the line, not only at its start:
      # 'perf gate : FAIL', 'perf-gate: FAIL', or a timestamped
      # '...Z perf gate: FAIL' spliced beside the canonical
      # PASS matched no prefix spelling and was ignored.
      # Underscore spelling and colon-less verdicts
      # ('perf_gate: FAIL', 'perf gate FAIL') are the same
      # spliced verdict with no colon to match on.
      # Standalone verdict spellings beyond bare FAIL/FAILED
      # ('FAILURE', 'FAIL: 2 measurements', '[FAIL]') and a
      # labelled verdict ('result: FAIL') spliced beside the
      # canonical PASS were ignored the same way.
      if [[ $lower =~ (^|[^a-z])perf[[:space:]_-]gate([[:space:]]*:|[[:space:]]+(pass|passed|fail|failed|failure)([^a-z]|$)) ]] ||
         [[ $trimmed =~ ^(\[|\()?(fail|failed|failure)(\]|\))?([:!]|[[:space:]]*[:.-][[:space:]].*)?$ ]] ||
         [[ $trimmed =~ ^(result|verdict|status|outcome)[[:space:]]*[:=][[:space:]]*(fail|failed|failure)([^a-z]|$) ]]; then
        echo "perf medians: unparseable verdict line: $line" >&2
        fail=1
        continue
      fi ;;
  esac
  case "$line" in
    *": median "*" ms, budget "*" ms, "*) ;;
    *)
      case "$lower" in
        *median*)
          # A measurement line in a drifted format (median=1.0ms,
          # Median: 1.0) is a measurement nobody calibrated;
          # skipping it silently narrows what a green gate means,
          # exactly like dropping the line.
          echo "perf medians: unparseable median line: $line" >&2
          fail=1
          continue ;;
      esac ;;
  esac
  case "$line" in
    "perf gate: PASS")
      # Exactly one PASS, after the measurements: a spliced log
      # (PASS from one run, medians from another) or a second
      # PASS line is not one perf_gate run's evidence.
      if [ "$pass_line" -ne 0 ]; then
        echo "perf medians: duplicate 'perf gate: PASS' line" >&2
        fail=1
      fi
      pass_line=1; continue ;;
    "perf gate: FAIL")
      echo "perf medians: perf_gate reported FAIL" >&2
      fail=1
      continue ;;
    "perf gate:"*)
      # A verdict line in a drifted spelling (PASS with a
      # suffix, FAIL (3 measurements)) is not the verdict this
      # checker calibrated against; ignoring it would let a
      # spliced or reworded log pass on medians alone.
      echo "perf medians: unparseable verdict line: $line" >&2
      fail=1
      continue ;;
    *": median "*" ms, budget "*" ms, "*) ;;
    *) continue ;;
  esac
  if [ "$pass_line" -ne 0 ]; then
    echo "perf medians: measurement after 'perf gate: PASS' line" >&2
    fail=1
  fi
  # perf_gate prints exactly three decimals ({:.3}); any other
  # precision is format drift, and a sub-precision median like
  # 0.0001 slipped under the zero check below while claiming a
  # resolution the timer print never had.
  if [[ $line =~ ^(.+):\ median\ ([0-9]+\.[0-9]{3})\ ms,\ budget\ ([0-9]+\.[0-9]{3})\ ms,\ (PASS|FAIL)$ ]]; then
    label="${BASH_REMATCH[1]}"
    median="${BASH_REMATCH[2]}"
    budget="${BASH_REMATCH[3]}"
    verdict="${BASH_REMATCH[4]}"
  else
    echo "perf medians: unparseable median line: $line" >&2
    fail=1
    continue
  fi
  ceiling_line=$(ceiling_for "$label")
  ceiling=${ceiling_line%% *}
  want_budget=${ceiling_line##* }
  if [ -z "$ceiling" ]; then
    # A measurement perf_gate gained but nobody calibrated:
    # fail loudly instead of letting it ride ungated.
    echo "perf medians: no ceiling calibrated for '$label'" >&2
    fail=1
    continue
  fi
  case "|$seen|" in
    *"|$label|"*)
      echo "perf medians: duplicate measurement '$label'" >&2
      fail=1
      continue ;;
  esac
  seen="$seen|$label"
  # A zero median at perf_gate's 3-decimal print precision means
  # the timer or fixture produced nothing: every canonical
  # measurement (1,000-message fold down to an 80-block derive)
  # is orders of magnitude above 0.5 us. Zeroes would pass every
  # ceiling by construction, so they are a broken run, not speed.
  # Numeric, not spelling: 0.000 is the zero at print precision.
  if LC_ALL=C awk -v m="$median" 'BEGIN { exit !(m == 0) }'; then
    echo "perf medians: '$label' median is zero (broken timer/fixture)" >&2
    fail=1
  fi
  if [ "$budget" != "$want_budget" ]; then
    echo "perf medians: '$label' budget $budget ms != canonical $want_budget ms" >&2
    fail=1
  fi
  if [ "$verdict" != "PASS" ]; then
    echo "perf medians: '$label' blew its perf_gate budget" >&2
    fail=1
  fi
  if LC_ALL=C awk -v m="$median" -v c="$ceiling" \
       'BEGIN { exit !(m > c) }'; then
    echo "perf medians: $label median $median ms over ceiling $ceiling ms" >&2
    fail=1
  else
    echo "perf medians: $label median $median ms <= ceiling $ceiling ms"
  fi
done < <(tr '\r' '\n' < "$input")
# CR is a line separator, not only CRLF padding: a terminal
# log's 'building...<CR>perf gate: FAIL' hid the verdict
# mid-line where no prefix spelling matched it.

# Every canonical measurement must have been seen; a truncated
# log must not pass by measuring less.
while IFS='|' read -r label _ceiling; do
  case "|$seen|" in
    *"|$label|"*) ;;
    *)
      echo "perf medians: missing measurement '$label'" >&2
      fail=1 ;;
  esac
done <<EOF
$ceilings
EOF
if [ "$pass_line" -ne 1 ]; then
  echo "perf medians: no 'perf gate: PASS' line (truncated or failed run)" >&2
  fail=1
fi

if [ "$fail" -ne 0 ]; then
  echo "perf medians: FAIL" >&2
  exit 1
fi
echo "perf medians: OK (5 measurements under calibrated ceilings)"
