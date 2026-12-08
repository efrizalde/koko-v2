# M1 performance (Linux x86_64, dev VM)

Measured 2026-12-09 against kokod 0.1.6 (debug build, isolated data
dir, port 4174) on the 1.5-CPU / ~6 GB dev VM. Numbers are this
machine's; macOS/Windows/iOS/Android numbers need CI runners or
owner machines and land with their platform milestones.

## Rust client (release binary, 1.7 MB)

- Process start -> connection Ready: 432 / 23 / 143 / 14 / 18 ms.
  **p50: 23 ms.** Connect sequence alone (upgrade -> `daemon.info`
  -> lists -> subscribe): 11-19 ms warm.
- Idle (2 s post-connect hold): VmRSS 3.4 MB, 0 CPU ticks at 1 s.
  Whole run: max RSS 11.4 MiB, total user CPU 0.003 s. The client is
  event-driven; the only periodic work is the 20 s heartbeat.

## Exact shell (Linux host, host-dev optimized profile, 67 MB binary)

- Boot to settled first frame via the agent harness (includes bun
  harness startup + host spawn + bake + screenshot encode):
  2469 / 3042 / 2505 / 3049 / 2747 ms. **p50: 2747 ms.** This is a
  harness-observed upper bound, not an app-only cold start; the
  app-side connect inside it is the 23 ms above.
- Idle, 25 s real-clock drive: runner work counters show zero
  component re-evaluations at idle (every component `evaluated 0`
  after settle; resources asked over the window: link 1, shell 4,
  projects 2, threads 2 — the 20 s heartbeat). Host process VmRSS
  47.5 MB, flat across the window. Host CPU in the headless drive
  window: ~0.47 s over 5 s (headless painter + real-clock drive
  loop); app-level work is zero by the counters. A windowed desktop
  idle measurement is still owed and needs a real display session.
- Frame behavior: the shell is a static tree at M1 (no scrollable
  transcript yet); the 1,000-message scroll budget is measured at M3.

## Budgets carried forward

- Cold start p50 per platform: report-only at M1 (Linux harness
  number above); per-platform app-only numbers at M6/CI.
- Transcript scroll (1,000 messages): M3, budget 0 dropped frames.
- Idle: app-level zero work verified by counters; windowed host idle
  CPU to confirm on a desktop session.
