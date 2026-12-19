# M9 — Transcript/composer catch-up

Roadmap items: compact layouts + chips, queue pause/merge/reorder,
steer reporting, image viewer, visual full screen, fork/pin/recap/
export/share, UltraCode toggle. Acceptance: parity re-capture on
touched states; 1,000-message scroll gate.

## Present

- Steer mode toggle, queue edit/steer/remove, lightbox zoom,
  mermaid flagging, save-to-note, hand-off.
- Export: thread header Export copies the loaded transcript as
  Markdown (`koko_core::transcript::export_markdown`); thinking
  omitted, tools named not dumped, paged threads export loaded
  blocks only.
- Pasted text/images/files render as compact inline chips
  (#1019): 28px wrapping chips in both composers, pasted content
  titled `Pasted text` / `Pasted image` (`AttachmentKind` in
  koko-core) instead of its synthetic storage name; remove,
  re-attach, stale/failed states and the budget line unchanged.
  Compact composer layout styles (legacy, Attached/Flat outlines)
  still owed — no layout setting exists yet.
- Perf gate measures the live announce path: `build_rows` over
  1,500 blocks, 2.201 ms median vs 8.33 ms budget
  (`docs/release-perf-gate.md`). Painted scroll and idle CPU
  still need a real host.

## Blocked on daemon protocol (not faked client-side)

- Queue pause/merge/reorder: protocol has only
  `queue.add/update/list/remove`. No pause, merge, or reorder
  method exists to call.
- UltraCode toggle, fork-from-turn, pin-message, recap: no
  method or settings field in `koko-protocol` names them.
  Adding client-only toggles would be placebo controls.
- Wiki/math rendering: no renderer decision recorded; needs a
  dependency stop-and-ask before adding one.

## Still owed

- Parity re-capture both themes vs koko v0.3.2 for touched
  states, once Exact verify runs and a reference capture exists.
- Compact layouts + chips audit against v0.3.2 screenshots.
