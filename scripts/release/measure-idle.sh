#!/usr/bin/env bash
# Measure idle CPU of a running process on Linux (ADR 0001:
# effectively zero idle CPU). Samples utime+stime from
# /proc/<pid>/stat over a window and reports percent of one core,
# plus VmRSS at both ends of the window (the release perf gate
# asks for idle RSS in the same window; see
# docs/release-perf-gate.md).
#
# Usage: measure-idle.sh <pid> [seconds] [budget-percent]
# Exit code is non-zero when the measured idle CPU exceeds the
# budget (default 1% of one core over 30 s). Windows and Android
# procedures live in docs/release-perf-gate.md.
#
# Scope: utime+stime is the named process only. Child processes
# (helpers, a separately spawned daemon) are not counted --
# cutime/cstime only cover reaped children and would lump work
# from before the window into it. Measure each long-lived
# process by its own pid.
#
# KOKO_PROC_ROOT overrides /proc; it exists so the self-tests in
# scripts/test-scripts.sh can drive stat fixtures (pid reuse,
# tick deltas, comm parsing) deterministically. It is a local
# measurement tool, not a trust boundary.
set -euo pipefail

if [ $# -lt 1 ] || [ $# -gt 3 ]; then
  echo "usage: measure-idle.sh <pid> [seconds] [budget-percent]" >&2
  exit 2
fi
pid=$1
# No :- defaults: an explicit empty window/budget is a caller
# bug, not a request for 30 s / 1%, and must not measure a
# different window than the one asked for.
seconds="${2-30}"
budget="${3-1}"
# Set-but-empty is a caller bug, not a request for the real
# /proc: a fixture run would silently measure a real pid.
if [ -n "${KOKO_PROC_ROOT+x}" ] && [ -z "$KOKO_PROC_ROOT" ]; then
  echo "error: KOKO_PROC_ROOT is set but empty" >&2
  exit 2
fi
proc_root="${KOKO_PROC_ROOT:-/proc}"

case "$pid" in
  ''|*[!0-9]*) echo "error: pid '$pid' is not a number" >&2; exit 2 ;;
  # /proc has no leading-zero entries; "007" would otherwise be
  # reported as a vanished process instead of a typo.
  0[0-9]*) echo "error: pid '$pid' has a leading zero" >&2; exit 2 ;;
esac
if [ "$pid" = "0" ]; then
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
# Absurd magnitudes are caller bugs, not measurements: a
# 30-digit budget overflows awk to infinity and passes any
# CPU, and a 30-digit window sleeps past any release gate.
# A day-long window and a 100000%-of-one-core budget bound
# every honest use with orders of magnitude to spare.
if ! LC_ALL=C awk -v s="$seconds" -v b="$budget" \
     'BEGIN { exit !(s <= 86400 && b <= 100000) }'; then
  echo "error: seconds/budget out of range: $seconds/$budget" >&2
  exit 2
fi

# Prints "<utime+stime ticks> <starttime> <state> <comm>" for $pid.
# Starttime (field 22, process start in ticks since boot)
# identifies the process instance: if it changes across the
# window the pid was reused and the tick delta belongs to a
# different process, however plausible it looks.
sample() {
  local stat rest
  stat=$(cat "$proc_root/$pid/stat" 2>/dev/null) || return 1
  # Fields 14/15 (utime/stime) and 22 (starttime) sit after the
  # parenthesised comm, which may contain spaces and parens;
  # strip through the last ')' first. After that, $1 is field 3
  # (state), so utime/stime/starttime are $12/$13/$20.
  rest=${stat##*) }
  # shellcheck disable=SC2086
  set -- $rest
  [ $# -ge 20 ] || return 1
  case "${12}${13}${20}" in
    *[!0-9]*) return 1 ;;
  esac
  # Tick/starttime fields past 15 digits overflow shell
  # arithmetic into a wrapped (possibly negative) delta that
  # passes any budget; no real process accumulates them.
  if [ "${#12}" -gt 15 ] || [ "${#13}" -gt 15 ] ||
     [ "${#20}" -gt 15 ]; then
    return 1
  fi
  # comm (between the first '(' and last ')') is the identity
  # an exec changes while starttime stays put: a process that
  # execs 'sleep' mid-window is not the app idling.
  local comm=${stat#*(}
  comm=${comm%)*}
  echo "$(( ${12} + ${13} )) ${20} $1 $comm"
}

# A zombie (Z), dead (X/x), or stopped (T/t) process burns no
# CPU by construction, so it would pass any idle budget while
# proving nothing about the running app. Refuse to measure one
# at either end of the window instead of reporting 0.000%.
check_state() { # <state> <when>
  case "$1" in
    Z|X|x|I)
      # I is an idle kernel thread: 0.000% by construction, same
      # non-measurement as a zombie.
      echo "error: process $pid is $2 in state $1 (dead/zombie/idle); not measurable" >&2
      exit 1 ;;
    T|t)
      echo "error: process $pid is $2 in state $1 (stopped); resume it before measuring" >&2
      exit 1 ;;
    D)
      # Uninterruptible sleep: stuck in the kernel, burning no
      # CPU by construction like a stopped process. An idle app
      # sampled in D is hung on I/O, not proven idle; retry when
      # it is actually running/sleeping normally.
      echo "error: process $pid is $2 in state D (uninterruptible sleep); not measurable" >&2
      exit 1 ;;
    R|S)
      # Running / interruptible sleep: the only states a live
      # user process idles in. Everything else (W paging,
      # K wakekill, P parked, or a state letter this script
      # does not know) burns no CPU by construction or is not
      # understood, so it proves nothing about idle.
      ;;
    *)
      echo "error: process $pid is $2 in state $1 (not running/sleeping); not measurable" >&2
      exit 1 ;;
  esac
}

# VmRSS in KiB, or empty when status has none (kernel thread,
# already gone). RSS is reported, never gated, so a missing
# value degrades to n/a instead of failing the measurement.
rss_kib() {
  # Numeric only: a malformed VmRSS would otherwise reach the
  # report's %.1f and print as a plausible-looking 0.0 MB.
  awk '/^VmRSS:/ && $2 ~ /^[0-9]+$/ { print $2; exit }' \
    "$proc_root/$pid/status" 2>/dev/null || true
}

# Monotonic seconds for the elapsed window. /proc/uptime never
# steps; EPOCHREALTIME (wall clock) can step forward under NTP
# mid-window and dilute the percentage into a silent pass.
# Fixture proc roots without an uptime file fall back to
# EPOCHREALTIME, then to the requested window.
monotonic_now() {
  local up
  up=$(awk '$1 ~ /^[0-9]+(\.[0-9]+)?$/ { print $1; exit }' \
    "$proc_root/uptime" 2>/dev/null)
  if [ -n "$up" ]; then
    printf '%s\n' "$up"
    return
  fi
  local t=${EPOCHREALTIME:-}
  printf '%s\n' "${t//,/.}"
}

hz=$(getconf CLK_TCK)
case "$hz" in
  ''|*[!0-9]*|0)
    echo "error: getconf CLK_TCK returned '$hz'" >&2
    exit 2 ;;
esac
# An absurd tick rate dilutes every percentage toward zero:
# a shimmed getconf answering 999999999 reported a busy loop
# at 0.000% and passed any budget. USER_HZ is 100 on Linux
# (1000 on some arches, 1024 on Alpha); nothing honest is
# outside 10..10000, and outside it nothing was measured.
if [ "$hz" -lt 10 ] || [ "$hz" -gt 10000 ]; then
  echo "error: getconf CLK_TCK returned '$hz', not a tick rate" >&2
  exit 2
fi
start_sample=$(sample) || {
  echo "error: cannot read $proc_root/$pid/stat (process gone?)" >&2
  exit 1
}
start=${start_sample%% *}
start_rest=${start_sample#* }
start_time=${start_rest%% *}
start_state_comm=${start_rest#* }
check_state "${start_state_comm%% *}" "already"
start_comm=${start_state_comm#* }
rss_start=$(rss_kib)
# Denominator is the actual elapsed window, not the requested
# one: sleep overshoots on a loaded host, and dividing by the
# requested seconds would inflate the percentage.
t0=$(monotonic_now)
# Sample through the window, not only at its ends: a process
# stopped (SIGSTOP) for most of the window and resumed before
# the end sample, or one that execs another program (comm
# changes, starttime does not), proved nothing about the app
# idling while passing both endpoint checks.
remaining=$seconds
while LC_ALL=C awk -v r="$remaining" 'BEGIN { exit !(r > 0) }'; do
  slice=$(LC_ALL=C awk -v r="$remaining" \
    'BEGIN { print (r < 0.5) ? r : 0.5 }')
  sleep "$slice"
  remaining=$(LC_ALL=C awk -v r="$remaining" -v s="$slice" \
    'BEGIN { d = r - s; print (d > 0) ? d : 0 }')
  mid_sample=$(sample) || {
    echo "error: process $pid exited during the measurement window" >&2
    exit 1
  }
  mid_rest=${mid_sample#* }
  mid_time=${mid_rest%% *}
  mid_state_comm=${mid_rest#* }
  check_state "${mid_state_comm%% *}" "during the window"
  if [ "$mid_time" != "$start_time" ]; then
    echo "error: pid $pid was reused during the window (starttime changed)" >&2
    exit 1
  fi
  if [ "${mid_state_comm#* }" != "$start_comm" ]; then
    echo "error: pid $pid changed identity during the window (exec)" >&2
    exit 1
  fi
done
t1=$(monotonic_now)
end_sample=$(sample) || {
  echo "error: process $pid exited during the measurement window" >&2
  exit 1
}
end=${end_sample%% *}
end_rest=${end_sample#* }
end_time=${end_rest%% *}
end_state_comm=${end_rest#* }
check_state "${end_state_comm%% *}" "now"
rss_end=$(rss_kib)
if [ "$end_time" != "$start_time" ]; then
  echo "error: pid $pid was reused during the window (starttime changed)" >&2
  exit 1
fi
if [ "${end_state_comm#* }" != "$start_comm" ]; then
  echo "error: pid $pid changed identity during the window (exec/reuse)" >&2
  exit 1
fi
if [ "$end" -lt "$start" ]; then
  # Tick counters only grow for one process instance; a decrease
  # means the sample is not the process that started the window,
  # and the negative delta would otherwise pass any budget.
  echo "error: tick counter went backwards for pid $pid" >&2
  exit 1
fi

elapsed=$seconds
if [ -n "$t0" ] && [ -n "$t1" ]; then
  elapsed=$(LC_ALL=C awk -v a="$t0" -v b="$t1" \
    'BEGIN { d = b - a; print (d > 0) ? d : "" }')
  [ -n "$elapsed" ] || elapsed=$seconds
fi
# The denominator must be the window that was asked for, give
# or take scheduling overshoot: /proc/uptime includes suspend
# time and the wall-clock fallback steps under NTP, so a
# laptop suspended (or a clock stepped) mid-window stretched
# a 1 s request into a claimed 3600 s window and diluted a
# busy process under any budget. Far past the requested
# window, the measurement is not of this window at all.
if LC_ALL=C awk -v e="$elapsed" -v s="$seconds" \
     'BEGIN { exit !(e > s * 1.5 + 2) }'; then
  echo "error: elapsed ${elapsed}s far exceeds the requested" \
       "${seconds}s window (suspend/clock step); not measurable" >&2
  exit 1
fi
# The mirror image: elapsed far UNDER the requested window
# means the window was never observed -- the sampling loop
# decrements requested slices whether or not sleep actually
# slept (a shimmed/no-op sleep, or one interrupted by a
# signal each slice), so a busy process reported 0.000% over
# 0.01s of a requested 1s window and passed any budget. Real
# sleep overshoots, never undershoots by half.
if LC_ALL=C awk -v e="$elapsed" -v s="$seconds" \
     'BEGIN { exit !(e < s * 0.5) }'; then
  echo "error: elapsed ${elapsed}s far under the requested" \
       "${seconds}s window (sleep did not sleep); not measurable" >&2
  exit 1
fi

# LC_ALL=C: the report is parsed by humans and scripts alike;
# a comma-decimal locale must not turn 0.033% into "0,033%".
LC_ALL=C awk -v delta="$((end - start))" -v hz="$hz" -v secs="$elapsed" \
    -v requested="$seconds" -v budget="$budget" -v pid="$pid" \
    -v rss_start="$rss_start" -v rss_end="$rss_end" 'BEGIN {
  pct = (delta / hz) / secs * 100
  # Tick quantization: utime+stime moves in 1/hz steps, so one
  # tick over this window is tick_pct percent. When that is
  # coarser than half the budget, the window cannot resolve
  # the budget (a 1 s window at 100 Hz: one tick = the whole
  # 1% budget) and a pass/fail is mostly rounding. Warn; the
  # documented 30 s window resolves 0.033% against 1%.
  tick_pct = 100 / (hz * secs)
  if (tick_pct * 2 > budget)
    printf "warning: one clock tick is %.3f%% over this " \
           "window, coarser than half the %s%% budget; " \
           "use a longer window\n", tick_pct, budget > "/dev/stderr"
  printf "pid %s idle CPU: %.3f%% of one core over %.2fs " \
         "(requested %ss, budget %s%%)\n", \
         pid, pct, secs, requested, budget
  if (rss_start != "" && rss_end != "")
    printf "pid %s RSS: %.1f MB -> %.1f MB\n", \
           pid, rss_start / 1024, rss_end / 1024
  else
    printf "pid %s RSS: n/a\n", pid
  exit !(pct <= budget)
}'
