# Performance — M2 (sidebar)

Measured 2026-12-09 on the Linux VM (1.5 vCPU, shared with other
work; treat absolutes as upper bounds, ratios as the signal).

## 500-thread list

Seeded daemon with 510 threads (500 bulk + the parity seed),
app driven headless at 1280×820:

- The runner's component counters report **561 component
  instances created in total** for the whole shell with 510
  threads in the daemon: the sidebar `list` is virtualized and
  constructs only the visible window of rows (the model caps
  each project at 8 rows plus disclosures, and the list
  materializes roughly a screenful), so row construction does
  not scale with thread count.
- After settle, a second `perf` read shows **zero evaluated
  components** — the shell idles with no re-evaluation work,
  matching the M1 idle result. Event folding is incremental:
  daemon events upsert single threads and re-ask only the rows
  resource; list refreshes use `threads.list` with `since_seq`
  so steady-state traffic is proportional to changes, not to
  the 500-thread corpus.
- Boot-to-settled in the harness (spawn + bake + connect +
  first populated frame) completed inside the 4s real-clock
  drive window; the harness overhead dominates, as in M1.

## Budgets carried forward

- Cold start p50 per platform and the 1,000-message transcript
  scroll budget remain M3/M6 measurements (transcript lands in
  M3, per-platform numbers need CI or owner hardware).
- Idle memory/CPU: unchanged architecture from M1 (no polling;
  heartbeat is one `daemon.info` per 20s on the link).
