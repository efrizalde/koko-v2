#!/usr/bin/env bash
# Measure idle CPU of a running process on Linux (ADR 0001:
# effectively zero idle CPU). Samples utime+stime from
# /proc/<pid>/stat over a window and reports percent of one core.
#
# Usage: measure-idle.sh <pid> [seconds] [budget-percent]
# Exit code is non-zero when the measured idle CPU exceeds the
# budget (default 1% of one core over 30 s). Windows and Android
# procedures live in docs/release-perf-gate.md.
set -euo pipefail

pid="${1:?usage: measure-idle.sh <pid> [seconds] [budget-percent]}"
seconds="${2:-30}"
budget="${3:-1}"

case "$pid" in
  ''|*[!0-9]*) echo "error: pid '$pid' is not a number" >&2; exit 2 ;;
esac
case "$seconds" in
  ''|*[!0-9.]*|0|0.0)
    echo "error: seconds '$seconds' is not a positive number" >&2
    exit 2 ;;
esac
case "$budget" in
  ''|*[!0-9.]*)
    echo "error: budget '$budget' is not a number" >&2; exit 2 ;;
esac

ticks() {
  # Fields 14/15 (utime/stime) sit after the parenthesised comm,
  # which may contain spaces; strip through the last ')' first.
  local stat rest
  stat=$(cat "/proc/$pid/stat")
  rest=${stat##*) }
  # shellcheck disable=SC2086
  set -- $rest
  echo $(( ${12} + ${13} ))
}

hz=$(getconf CLK_TCK)
start=$(ticks)
sleep "$seconds"
end=$(ticks)

awk -v delta="$((end - start))" -v hz="$hz" -v secs="$seconds" \
    -v budget="$budget" -v pid="$pid" 'BEGIN {
  pct = (delta / hz) / secs * 100
  printf "pid %s idle CPU: %.3f%% of one core over %ss (budget %s%%)\n", \
         pid, pct, secs, budget
  exit !(pct <= budget)
}'
