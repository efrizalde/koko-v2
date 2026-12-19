#!/usr/bin/env bash
# Guard the perf gate's coverage against silent shrinkage.
#
# The CI perf job gates on perf_gate's exit code only, so
# deleting or renaming a measurement, loosening a budget
# constant, or dropping the CI step would keep every check
# green while measuring less. This script cross-checks the
# three places that must agree:
#
#   crates/koko-core/examples/perf_gate.rs  (what is measured)
#   docs/release-perf-gate.md               (what is claimed)
#   .github/workflows/ci.yml                (what CI runs)
#
# plus measure-idle.sh's defaults against the documented idle
# procedure, and the doc's honesty markers for what is NOT
# measured (painted scroll, value_gate). It measures nothing
# itself; painted scroll and windowed idle still need a real
# host (docs/release-perf-gate.md).
#
# Usage: check-perf-coverage.sh [repo-root]
# Exit 1 lists every disagreement; fix the code, the doc, and
# this script's canonical list together, in one commit.
set -u

root="${1:-$(cd "$(dirname "$0")/../.." && pwd)}"
gate_rs="$root/crates/koko-core/examples/perf_gate.rs"
doc="$root/docs/release-perf-gate.md"
ci="$root/.github/workflows/ci.yml"
idle="$root/scripts/release/measure-idle.sh"

fail=0
need() { # <file> <fixed-string> <what>
  if [ ! -f "$1" ]; then
    echo "perf coverage: missing file $1" >&2
    fail=1
  elif ! grep -qF -- "$2" "$1"; then
    echo "perf coverage: $3 -- '$2' not in ${1#"$root"/}" >&2
    fail=1
  fi
}

# CI must actually run the gate, in release mode (debug timings
# would blow the half-frame budgets and mean nothing).
need "$ci" "cargo run --release -p koko-core --example perf_gate" \
  "CI perf job does not run perf_gate"

# Canonical measurements: perf_gate label | doc table phrase.
# A measurement removed from either side fails here instead of
# silently narrowing what a green gate means.
while IFS='|' read -r label phrase; do
  need "$gate_rs" "$label" "measurement missing from perf_gate"
  need "$doc" "$phrase" "measurement missing from perf-gate doc"
done <<'EOF'
snapshot fold (1000 messages)|Snapshot fold
group_turns (all blocks)|`group_turns` over all blocks
scroll window derive (80 blocks)|Scroll-window derive
build_rows (all blocks, live announce)|`build_rows` over all blocks
prepend 40-turn page|Prepend a 40-turn page
EOF

# Budgets: half a 60 Hz frame per-frame, 50 ms one-shot fold.
# Changing a constant without updating the doc (and this list)
# is exactly the silent loosening this script exists to catch.
need "$gate_rs" "Duration::from_micros(8_333)" "per-frame budget changed"
need "$gate_rs" "Duration::from_millis(50)" "fold budget changed"
need "$doc" "8.33 ms" "per-frame budget missing from doc"
need "$doc" "50 ms" "fold budget missing from doc"

# Idle procedure: script defaults must stay the documented
# 30 s window at 1% of one core (ADR 0001 operationalization).
need "$idle" 'seconds="${2:-30}"' "measure-idle default window changed"
need "$idle" 'budget="${3:-1}"' "measure-idle default budget changed"
need "$doc" "measure-idle.sh <pid> 30 1" "idle procedure missing from doc"

# Honesty markers: the doc must keep saying what the gate does
# not prove. Losing these turns a CPU-side ceiling into an
# implied frame-rate claim.
need "$doc" "Painted scroll" "painted-scroll section missing from doc"
need "$doc" "unmeasured" "unmeasured disclaimer missing from doc"
need "$doc" "value_gate" "value_gate status missing from doc"
need "$doc" "not run in CI" "value_gate CI status missing from doc"

if [ "$fail" -ne 0 ]; then
  echo "perf coverage: FAIL" >&2
  exit 1
fi
echo "perf coverage: OK (5 measurements, budgets, CI step, idle defaults)"
