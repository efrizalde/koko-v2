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
- Icon-pack glyphs (M6) on completion rows that depict a file:
  `@` file/attachment rows classify by name/path, the Files
  command draws the folder glyph; thread/skill/plugin/command
  rows have no file to classify and keep their symbol roles.
  Command-palette project rows carry the pack folder glyph;
  palette command/thread/space rows and search-palette thread
  hits likewise keep symbols (no file/project path to draw).
  Picking a pack refreshes completion and palette rows too.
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
  states. `exact check app.contract` already runs in CI;
  what is missing is a running host plus reference captures,
  so painted parity is still unproven.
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
- Compact floor (2026-12-19): Exact 3 contract has no width/
  media condition (vocab checked at pin) and no resize event,
  so a true breakpoint cannot be expressed contract-side yet.
  Interim: content `min-width` 416 -> 0 (flex shrink); sidebar
  keeps 208 + manual collapse.
- Dock width decision (2026-12-19): the dock floor is 416
  everywhere — contract `min-width`, data-layer clamp
  (`DOCK_MIN_WIDTH..=DOCK_MAX_WIDTH` = 416..=1600), and the
  platform pan clamp. Evidence: 416 was the contract dock
  `min-width` before the compact-floor interim, `docs/m2-plan.md`
  records the content+dock floor as 416, and the data/platform
  clamps never moved. The interim 280 rendered flex-shrink
  floor had no v0.3.2 parity evidence, so it is removed rather
  than kept as a second, divergent value. Tradeoff, stated
  plainly: with the dock open, windows narrower than roughly
  sidebar 208 + dock 416 can overflow again until a real
  breakpoint exists; collapse-sidebar-vs-shrink-content parity
  vs v0.3.2 is still owed at recapture, and this revisits if
  Exact gains width conditions.

## Driver-test format-7 equivalents (2026-12-19)

Hostless Exact driver tests cannot express paste, drop,
decorations, or file-picker constructs, so the pure logic
behind them is covered at core level instead
(`crates/koko-core` tests, run by the existing CI Rust job):

- Paste/drop/pick intake decisions: attachment budget refusals
  (single-upload cap, count cap, cumulative byte cap, check
  precedence), label allocation (`imageN`/`fileN`, gap reuse
  after removal, independent counters), chip kind/title for
  picked image, pasted image, pasted text, and plain file
  (including same-name/wrong-media impostors).
- Send assembly: mentioned attachment part rides once after
  its first `@label`, unmentioned attachments append in draft
  order, still-uploading attachments never reach the wire;
  `draft_from_parts` restores pasted-image (failed/re-attach),
  pasted-text, and picked attachments with re-allocated labels.
- Send gate: uploading outranks stale; stale asks for
  re-attach.
- Diff comments: blank-body queue rejection, index removal,
  drain-exactly-once ordering, and the append join
  (`dock::append_diff_comments_text`, the pure seam; the data
  layer's `append_diff_comments` now delegates to it, so the
  two cannot drift).

Gaps with no pure core seam (not faked): the host constructs
themselves (clipboard read, drop payload, file-picker dialog,
editor decorations), and the intake orchestration that lives
in `apps/koko/data` — duplicate-file refusal in
`add_attachment`, the `LARGE_PASTE_BYTES` branch in
`paste_large`, upload staging/fold (`fold_upload`, including
pasted-text restore-inline on failure), and caret/persistence
wiring around the diff-comment append. Those need either a
host-capable driver format or a data-layer test harness;
core tests above pin every decision they delegate to core.

## Contract check warnings kept intentionally (2026-12-19)

`exact check app.contract` went from 41 warnings to 22. Fixed:
4 `lower-count-plural` (turn/folder/root/thread now singular at
1) and all 15 `lower-termination-bound`, via caps far above
what the data module can produce (effort levels 1024 chars,
agent kinds 4096, attachment-name detail 8192 — attachments
cap at 20 — shortcut 64, models/files 8192 entries).
`composerMarks` is capped at 512 decoration spans (8192 chars
of `start,end,name` segments, each segment 32 chars): a draft
with more than 512 recognized tokens loses highlight spans
past 512; the draft text and sending are unaffected. That cap
is the tightest the termination analyzer accepts.

Kept, deliberately:

- 21 `lower-colour-one-scheme`: the Claude provider orange
  `#e08a5f`, the blocked/failed/info status dots
  (`#f0b100`/`#fb2c36`/`#2b7fff`), and the settings theme
  preview mock, which depicts light and dark UI side by side
  and must not follow the current scheme. These colours are
  identical in both schemes by design (brand/status/parity);
  `light-dark(x, x)` still warns, and naming a role or
  inventing a dark variant would change the rendered colour.
  The clean fix is forma tokens in `app.forma` (e.g.
  `provider.claude = light-dark(#e08a5f, #e08a5f)`), which is
  outside a contract-only change.
- 1 `lower-row-lookup`: `patchLines` renders inside the
  `shellDockRows` loop, but only under the single expanded
  file row (`d.kind == "file" && shellChanges.expandedPath ==
  d.value`), so at most one row ever iterates it. The
  analyzer cannot see the guard's uniqueness; the suggested
  data-module join would move the patch out from under its
  file row or duplicate it per row.
