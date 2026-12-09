# Performance — M3 (transcript)

Measured 2026-12-10 on the Linux VM (1.5 vCPU, shared with other
work; treat absolutes as upper bounds, ratios as the signal).

## 1,000-message transcript

Fixture: a thread with 500 turns / 1,000 messages (user +
assistant Markdown, every 10th turn a Rust fence, every 5th a
list), app driven headless at 1280×820 against the seeded daemon.

- **Open** (first page: 10 turns ≈ 52 rows): 397 component
  instances total for the whole shell; 29 transcript row
  instances mounted. The list is virtualized — only the visible
  window of rows exists as components.
- **Paging older turns:** reachstart loads 40-turn pages
  (`transcript_limit: 120`, whole turns). After 90 turns are
  loaded (≈452 rows in state): 604 component instances total,
  51 row instances mounted. Row construction stays proportional
  to the window, not the corpus. Prepend anchoring holds: the
  view stays on the anchored batches, no snap to the tail.
- **Prompt rail** costs one tick component per loaded prompt
  (90 instances at 90 turns). Acceptable at this scale; a
  canvas-style rail would remove the linear term.
- **Idle:** with the transcript open and settled, a 5 s window
  shows zero new component instances and zero evaluations. The
  100 ms tick only re-announces rows when the fold changed
  (66 ms pacing while streaming) and once per second while a
  turn runs, so elapsed labels advance without re-asking rows.
- **Streaming:** daemon deltas fold into the open segment;
  view commits pace at 66 ms for the live segment only.

## Budgets carried forward

- Cold start p50 per platform still needs CI or owner hardware
  (M6). The harness boot-to-settled time on this VM is
  dominated by harness overhead, as in M1/M2.
- Frame-rate measurement during scroll needs a painted host;
  the headless counters above show the work per frame is
  window-sized, which is the part the app controls.
- Idle memory/CPU: no polling; heartbeat is one `daemon.info`
  per 20 s on the link.
