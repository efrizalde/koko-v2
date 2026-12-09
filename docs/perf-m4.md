# M4 performance

Measured 2026-12-10 on the Linux host (agent `perf` counters,
1280×820, seeded daemon).

## Composer typing

- The editor text lives in Contract state, so a keystroke paints
  without a data round-trip; the data mirror (`composerEdit`)
  re-asks only the composer and completion resources.
- Typing a 98-character message: **0 new component instances**
  (247 instances before and after), no additional evaluations
  beyond the settle frame. Completion searches fire only while a
  trigger (`@`, `$`, `/`) is active and are deduplicated by query.
- Idle 5 s after typing: zero new instances, zero evaluations —
  the 500 ms composer pulse only expires accepted sends and
  flushes a dirty draft persist; with nothing dirty it answers
  without touching the view.

## Send path

- Send is optimistic: the pending bubble renders in the same frame
  as Enter (keyed by the client message id), then swaps for the
  daemon's `turn_started` echo. Queue and steer follow the same
  pattern against the tray.
- Driver tests against the ACP replay daemon cover the full loop:
  type → Enter → real streaming turn → answer, with no failed-send
  state in between (20/20 driver tests green).

## Draft persistence

- Drafts persist debounced (400 ms) to `app:/data/composer.json`,
  capped at 100 entries; a reload restores text, attachments and
  quotes (token references stay in-memory by design, matching the
  reference).
