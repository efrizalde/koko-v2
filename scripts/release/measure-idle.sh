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

if [ $# -lt 1 ] || [ $# -gt 3 ]; then
  echo "usage: measure-idle.sh <pid> [seconds] [budget-percent]" >&2
  exit 2
fi
pid=$1
seconds="${2:-30}"
budget="${3:-1}"

case "$pid" in
  ''|*[!0-9]*) echo "error: pid '$pid' is not a number" >&2; exit 2 ;;
esac
if [ -z "$(printf '%s' "$pid" | tr -d '0')" ]; then
  echo "error: pid '$pid' is not a process id" >&2
  exit 2
fi
# One optional decimal point with digits on at least one side.
# "1.2.3" or "." must not reach awk/sleep, where they would be
# silently truncated to a different window/budget than asked.
valid_number() {
  case "$1" in
    ''|*[!0-9.]*|*.*.*|.) return 1 ;;
    *) return 0 ;;
  esac
}
if ! valid_number "$seconds" ||
   [ -z "$(printf '%s' "$seconds" | tr -d '0.')" ]; then
  echo "error: seconds '$seconds' is not a positive number" >&2
  exit 2
fi
if ! valid_number "$budget"; then
  echo "error: budget '$budget' is not a number" >&2
  exit 2
fi

ticks() {
  # Fields 14/15 (utime/stime) sit after the parenthesised comm,
  # which may contain spaces; strip through the last ')' first.
  local stat rest
  stat=$(cat "/proc/$pid/stat" 2>/dev/null) || return 1
  rest=${stat##*) }
  # shellcheck disable=SC2086
  set -- $rest
  [ $# -ge 13 ] || return 1
  echo $(( ${12} + ${13} ))
}

hz=$(getconf CLK_TCK)
case "$hz" in
  ''|*[!0-9]*)
    echo "error: getconf CLK_TCK returned '$hz'" >&2
    exit 2 ;;
esac
start=$(ticks) || {
  echo "error: cannot read /proc/$pid/stat (process gone?)" >&2
  exit 1
}
sleep "$seconds"
end=$(ticks) || {
  echo "error: process $pid exited during the measurement window" >&2
  exit 1
}
if [ "$end" -lt "$start" ]; then
  # Tick counters only grow; a decrease means the pid was reused
  # by a different process mid-window, and the negative delta
  # would otherwise pass any budget.
  echo "error: tick counter went backwards for pid $pid (pid reused?)" >&2
  exit 1
fi

awk -v delta="$((end - start))" -v hz="$hz" -v secs="$seconds" \
    -v budget="$budget" -v pid="$pid" 'BEGIN {
  pct = (delta / hz) / secs * 100
  printf "pid %s idle CPU: %.3f%% of one core over %ss (budget %s%%)\n", \
         pid, pct, secs, budget
  exit !(pct <= budget)
}'
