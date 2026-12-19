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

## Compact/chips audit (2026-12-19, contract-level)

Checked `apps/koko/app.contract` transcript/composer at narrow
widths (no live host yet, so this is layout-structure audit, not
painted verification):

- Fixed: attachment and quote chip rows in both composer copies
  had no `flex-wrap` — chips overflowed the composer at narrow
  widths. Now wrap; file-attachment chip capped at container
  width (`max-width="100%"` on the 240px chip). Onboarding
  harness chips wrap too.
- OK already: transcript column 736px/`max-width:100%`, user and
  pending bubbles `max-width:80%`, composer popovers (stash,
  permission, model picker, context) fixed width with
  `max-width:100%`, prose/user text wrap.
- Fixed (follow-up): request chip (folder path, unbounded) and
  coordinator titlebar chip now truncate like attachment chips
  (`line-clamp=1` + `max-width:240px`; request chip row capped
  at container width, `min-width=0`). Onboarding harness chip
  label/error truncate the same way (180px/240px, row capped).
  `line-clamp` is already the contract's truncation pattern, so
  no host support question remains at contract level; painted
  ellipsis still needs a live host to confirm.
- Fixed (follow-up): offset composer popovers in both composer
  copies guard against their own offset —
  `max-width:calc(100% - <offset>)` for permission (left 80px),
  context (right 60px), effort (right 120px, previously no cap
  at all), draft checkout (left 24px) and branch (left 180px)
  menus; add-menu (left 0, 260px) gained `max-width:100%` like
  stash/model-picker. Guards only bite below width+offset, so
  normal-width layout is unchanged. Residual: popovers are
  content-box (no `box-sizing`), so padding/border can still
  overhang by ~13px at the extreme — same as the pre-existing
  stash/model-picker `max-width:100%` pattern; fixing that
  would shrink normal-width content, so it waits for parity
  recapture.
- Still owed / not fixed blind: content column `min-width:416px`
  plus sidebar `min-width:208px` means windows under ~640px
  overflow horizontally. Needs a compact breakpoint decision
  (collapse sidebar vs shrink content) against v0.3.2
  screenshots — parity recapture item, not guessed here.
