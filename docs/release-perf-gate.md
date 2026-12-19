# Perf gate — 1,000-message scroll + idle CPU (ADR 0001)

ADR 0001 budgets: zero dropped frames scrolling a
1,000-message transcript; effectively zero idle CPU. What
exists today (`docs/perf-m3.md`, `docs/perf-m4.md`) proves the
list is virtualized (row instances proportional to the window,
not the corpus) and that idle produces zero new component
instances/evaluations headless. It does not prove painted
frame rate during scroll, or windowed idle CPU. This gate
splits the budget into what CI can measure honestly and what
needs a real host, and never reports one as the other.

## CI gate (CPU-side work per frame)

`crates/koko-core/examples/perf_gate.rs` builds the perf-m3
fixture shape in-process — 500 turns, 1,000 messages (user +
assistant Markdown, every 10th turn a Rust fence, every 5th a
list) plus settlement blocks — and times, as medians over 51
repetitions after a warm-up:

| Measurement | Budget | Why |
| :--- | :--- | :--- |
| Snapshot fold (`entry_to_block` × 1,500 entries) | 50 ms | Thread-open cost, not per frame. |
| `group_turns` over all blocks | 8.33 ms | Worst case if grouping ever runs over the whole transcript in one frame; half a 60 Hz frame, leaving the other half to paint. |
| Scroll-window derive (80-block window, successive offsets) | 8.33 ms | Per-frame work while scrolling a virtualized list. |
| `build_rows` over all blocks (live announce) | 8.33 ms | The data crate rebuilds every transcript row on each announce; this is the per-frame cost the app actually pays while streaming, unlike the window derive. |
| Prepend a 40-turn page (merge + sort) | 8.33 ms | Paging older turns must not hitch the scroll (perf-m3 page size). |

Run it the way CI does (`.github/workflows/ci.yml` perf-gate
job; `release.yml` does not run it):

```sh
cargo run --release -p koko-core --example perf_gate > perf-gate.log
bash scripts/release/check-perf-medians.sh perf-gate.log
```

Exit code is non-zero when a median exceeds its budget.

First measured run (2026-12-19, local Linux VM, x86_64,
Rust 1.99.1 release build, branch
`ci/release-windows-android` at `ac7e01c`; three consecutive
runs, medians-of-51 each):

| Measurement | Run 1 | Run 2 | Run 3 | Budget |
| :--- | ---: | ---: | ---: | ---: |
| Snapshot fold | 0.306 ms | 0.311 ms | 0.301 ms | 50 ms |
| `group_turns` all blocks | 0.341 ms | 0.336 ms | 0.337 ms | 8.33 ms |
| Scroll-window derive | 0.022 ms | 0.019 ms | 0.019 ms | 8.33 ms |
| Prepend 40-turn page | 2.737 ms | 2.664 ms | 3.315 ms | 8.33 ms |

Follow-up run (2026-12-19, same VM, after adding the
`build_rows` live-announce measurement): snapshot fold
0.433 ms, `group_turns` 0.432 ms, scroll-window 0.021 ms,
`build_rows` all blocks 2.201 ms, prepend 1.934 ms. All PASS,
exit 0. `build_rows` is now the closest to its budget
(~3.8x headroom) and the number to watch; the window derive
was never the live path.

Shape/Value conversion (2026-12-19, same VM, release,
`cargo run --release -p koko-data --example value_gate`):
`TranscriptRow::to_value` x1,500 rows median 0.572 ms and
0.556 ms across two runs (~0.38 us/row), well inside the
8.33 ms half-frame budget. Conversion is not the bottleneck;
`build_rows` (2.201 ms) remains the number to watch. Note
`value_gate` is a manual measurement only — it is not run in CI,
so conversion cost is ungated and could regress silently;
only the five `perf_gate` measurements above gate. It already
exits non-zero over 8.333 ms, so wiring it is one CI step
(`cargo run --release -p koko-data --example value_gate`,
workflow slice); it has no calibrated ceiling because two
local runs are not a basis — record CI medians first, then
calibrate like the table below. Painted scroll and windowed
idle CPU remain unmeasured (below).

All runs above PASS, exit 0. Against the follow-up medians the
headroom is: fold ~115×, `group_turns` ~19×, scroll-window
~400×, `build_rows` ~3.8×, prepend ~4.3×. That makes this gate
a regression ceiling, not a tight bound: `group_turns` could
regress 10×, or the fold 100×, and the half-frame budgets
alone would still pass; the calibrated ceilings below tighten
that to ~3× the worst observed CI median. This VM
is shared and throttled, so treat the absolutes as upper
bounds, not named-hardware numbers.

## CI medians (recorded) and calibrated ceilings

The gate runs in CI on every PR (perf job, one of 10 CI
checks, ubuntu-24.04, Rust 1.100.1). Five CI runs from
2026-12-19 evening UTC (50520290030, 50523894483,
50526850431, 50527335916, 50530644289 — not one commit;
small code drift between them is part of the spread) gave
these median ranges. Until now they existed only in workflow
run logs, untrended; this table is the durable record.

| Measurement | CI median range (ms) | Worst (ms) | Budget (ms) | Headroom vs worst |
| :--- | ---: | ---: | ---: | ---: |
| `snapshot fold (1000 messages)` | 0.167–0.260 | 0.260 | 50 | ~192× |
| `group_turns (all blocks)` | 0.156–0.257 | 0.257 | 8.333 | ~32× |
| `scroll window derive (80 blocks)` | 0.009–0.014 | 0.014 | 8.333 | ~595× |
| `build_rows (all blocks, live announce)` | 0.984–1.473 | 1.473 | 8.333 | ~5.7× |
| `prepend 40-turn page` | 0.832–1.369 | 1.369 | 8.333 | ~6.1× |

Run-to-run spread (worst/best) is 1.5–1.65× — runner speed,
not median noise (median of 51). `scripts/release/
check-perf-medians.sh` enforces per-measurement ceilings at
~3× the worst CI median above:

| Measurement | Ceiling (ms) | Basis |
| :--- | ---: | :--- |
| `snapshot fold (1000 messages)` | 0.80 | 3× 0.260, rounded up |
| `group_turns (all blocks)` | 0.80 | 3× 0.257, rounded up |
| `scroll window derive (80 blocks)` | 0.05 | 3× 0.014, rounded up |
| `build_rows (all blocks, live announce)` | 4.50 | 3× 1.473, rounded up |
| `prepend 40-turn page` | 4.20 | 3× 1.369, rounded up |

3×, not the ~2× once floated for M11 calibration: five
samples from one evening is a thin basis, the observed
spread is already 1.65×, and the slower local VM's prepend
median (3.315 ms) would fail a 2×-worst-CI ceiling (2.74 ms)
with no code regression. 3× still catches a 3× regression
against the worst observed CI run, where the half-frame
budgets catch only 6–595×. Ceilings are calibrated to
GitHub's ubuntu-24.04 runners; slower local hardware can
exceed them — compare ratios on one machine, absolutes on
the runner class. Recalibrate from recorded runs as more CI
samples land; never loosen a ceiling to make a red run green
without recording why here, and never loosen the perf_gate
budgets past half a frame without an ADR note.

The ceilings are wired into CI: the `ci.yml` perf job runs
two steps so perf_gate's own exit code still gates with no
pipefail assumption —

```sh
cargo run --release -p koko-core --example perf_gate > perf-gate.log
bash scripts/release/check-perf-medians.sh perf-gate.log
```

A green CI perf job therefore proves "no measurement blew
past half a frame" and "no median exceeded ~3× the worst
observed CI median" — loose ceilings, not "perf is at
budget", and nothing about painted frames or idle. Do not
read it as more. Coverage itself is guarded:
`scripts/release/check-perf-coverage.sh` (run by the CI
scripts job via `scripts/test-scripts.sh`) fails if a
measurement, fixture scale, repetition count, budget
constant or its uses, ceiling, CI step, or the honesty
disclaimers in this doc are removed or loosened without the
others being updated — including if `value_gate` or
`measure-idle` starts running in CI while this doc still
calls it manual, or if the `check-perf-medians` CI step is
dropped while this doc still claims the ceilings gate. A green
perf job cannot silently mean less than this table. No new
dependency: std `Instant` only, so the stop-and-ask
dependency gate is untouched. Criterion can replace the
harness later if statistical rigor is wanted; that is a
dependency decision.

Honest limits: this measures fold/group/derive CPU on the CI
runner, in-process, on a synthetic fixture. It says nothing
about Markdown layout, image decode, paint/compositing, the
data crate's full announce path beyond `build_rows` (row
conversion is manual-only, above), cold start, or memory
growth — which is where dropped frames and idle cost would
actually come from. A green gate is necessary, not
sufficient.

## What remains unmeasured, and what would measure it

No number in this doc is a painted-frame or windowed-idle
number. Precisely, still unmeasured:

| Unmeasured | Why | Host/run that measures it |
| :--- | :--- | :--- |
| Painted scroll frame times (all platforms) | No running windowed host with a seeded 1,000-message daemon in CI or on this VM; Windows preview has routed text fields, inline Svg + host commands, declared plan fetches, and paste/selection/pan/drop handlers but is device-untested and degrade-gated (exactly three constructs: `list.row-percentage-inset`, `list.window-policy`, `prop.decorations`) | Per-release procedure below: Windows + PresentMon or driver `perf` op, Android `gfxinfo framestats`/Perfetto, Linux driver counters + compositor trace |
| Windowed idle CPU/RSS (all platforms) | Same missing host; headless zero-evaluation counts are not CPU | Settled app + transcript open, 30 s window per platform below; Linux tooling (`measure-idle.sh`) is ready and self-tested, it just needs the real pid |
| Shape/Value conversion in CI | `value_gate` not wired (workflow slice); only two local medians exist | One CI step (above), record medians, then calibrate a ceiling |
| Markdown layout, image decode, paint/compositing cost | In-process CPU fixture excludes the renderer entirely | Painted-scroll run above, with the perf-m3 fixture's fences/lists/images |
| Full announce path beyond `build_rows` + conversion | Serialization/host transfer of the row tree is not timed anywhere | Running host under streaming announce, driver `perf` counters |
| Cold start, memory growth over a session | No host, no long-running process to sample | Release host: time-to-interactive on the seeded daemon; RSS sampled across scroll/stream (Linux: `measure-idle.sh` prints RSS at both window ends) |
| 120 Hz frame budget | All budgets assume 60 Hz half-frame | Painted run on a 120 Hz panel, budget scaled to 8.3 ms/frame |

## Painted scroll (real host, per release)

On each release platform, with a seeded daemon holding the
1,000-message thread (perf-m3 fixture):

1. Open the thread at 1280×820 (desktop) or the device's
   native size (Android), let it settle, page older turns
   until ≥90 turns are loaded.
2. Scroll top→bottom→top at a steady pace for ~30 s while
   recording frame times: Windows — PresentMon or the Exact
   agent driver's `perf` op; Android — `adb shell dumpsys
   gfxinfo <package> framestats` (or Perfetto); Linux —
   driver `perf` counters plus a compositor frame callback
   trace where available.
3. Report: frames over 16.7 ms (dropped at 60 Hz; scale for
   120 Hz panels), p50/p95/p99 frame time, and the machine.
   Budget: zero dropped frames attributable to the app;
   compositor/GPU-bound misses are reported as such, not
   hidden.
4. Record the numbers in the milestone perf doc next to the
   CI gate output from the same commit.

Headless counters (instances mounted, evaluations) remain the
regression signal between releases; they are not frame rate.

## Idle CPU (real host, per release)

Budget: effectively zero — operationalized as ≤1% of one core
over a 30 s settled window, transcript open, no turn running,
heartbeat (one `daemon.info` per 20 s) included.

- Linux: `bash scripts/release/measure-idle.sh <pid> 30 1`
  (samples `/proc/<pid>/stat` utime+stime over the actual
  elapsed window; exits non-zero over budget; detects pid
  reuse via starttime; refuses zombie/stopped processes,
  which would pass at 0.000% while proving nothing; warns
  when the window is too short to resolve the budget at
  clock-tick granularity; prints VmRSS at both ends). It
  counts the named process only — child processes (helpers,
  a separately spawned daemon) need their own pid measured.
- Windows (PowerShell): sample `(Get-Process Koko).CPU`
  (total processor seconds) 30 s apart; percent of one core =
  `ΔCPU / 30 × 100`. Repeat with the window minimized and
  with `keepRunning` tray state if enabled.
- Android: `adb shell dumpsys cpuinfo | grep <package>` over
  the window, or `adb shell top -b -n 2 -d 30 -p <pid>`;
  report with screen on, app foregrounded, then backgrounded.

Record idle RSS in the same window (perf-m1 baseline:
47.5 MB host VmRSS on Linux, flat; on Linux `measure-idle.sh`
prints it, other platforms read it alongside the CPU sample).
None of this runs in CI — windowed idle CPU/RSS is a manual
per-release measurement, unmeasured until a real host runs
it. Any polling regression shows up here first: ADR 0001
allows event-driven wakeups only, plus the 20 s heartbeat.

## Where numbers live

Milestone perf docs (`docs/perf-m*.md`) keep the history; the
release checklist requires the current numbers, from the
release commit, before a tag is cut. CI gate output is in the
CI workflow run log. Numbers measured on shared CI
runners are upper bounds — ratios across commits are the
signal, absolutes belong to named hardware.
