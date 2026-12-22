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
  still owed — no layout setting exists in this repo's schema
  yet (see "Compact layout setting gap" below).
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
- Fixed (follow-up, corrected): the model-picker popover in
  both composer copies is 404px border-box (was 404px
  content-box, ~418px painted, briefly capped at 322px). The
  cap rested on a y=331 bottom-edge reading that neither the
  pre-cap seeded Geist capture (bottom y=412, top clipped at
  the workspace card) nor the local bitmap harness
  reproduces: the authored bottom anchor places the panel at
  y=9..413 in both. The real divergence was clipping: the
  workspace card's `overflow="hidden"` cut the panel (and
  the completion popover, whose reference top is also y=9)
  at the card's top edge y=47, hiding the Favorites header
  over the title bar. The workspace card no longer clips;
  its scrollports clip their own content. All eight agent
  rows paint inside the frame.
- Fixed (follow-up): composer toolbar labels in both composer
  copies (permission 140px, effort 100px, model 160px) and the
  draft checkout-bar labels (checkout 200px, branch 240px) now
  truncate (`line-clamp=1` + `max-width`) like the chips above.
  Permission/model labels already hide while the dock is open,
  but with the dock closed at narrow widths — and for the
  always-shown effort label and unbounded branch names — the
  toolbar row (no `flex-wrap`) could overflow the composer.
  Caps only bite past the cap, so normal-width layout is
  unchanged; painted ellipsis still needs a live host.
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

## Compact layout setting gap (2026-12-19)

Upstream koko shipped "compact composer layouts + legacy style,
Attached/Flat outlines" (0.3.0 #1067, 0.3.2 #1123, per
`docs/alignment-2026-12-19.md`). That one line is the only
evidence in this repo. Checked 2026-12-19, no corresponding
setting exists anywhere it could live:

- Daemon settings: `Settings` in `crates/koko-protocol`
  (`settings.rs`) has no composer/layout/appearance field; the
  flattened `extra` map names access, computer use,
  orchestration, network, compaction, `accounts_shared`,
  `thread_cleanup` — no layout key is read anywhere in
  `apps/koko/data`.
- Client-local prefs: `LocalPrefs` in `koko-core`
  (`settings_model/prefs.rs`) carries theme, materials, zoom,
  transcript density, ask-before-close, file wrap/editor,
  onboarding, notes home — no composer layout. The prefs files
  the data layer reads/writes (`appearance.json`, app prefs
  with `ui.zoom`/`transcript.density`, gpuix-ui, notes-home)
  have no layout key, and the Appearance settings sections
  (theme/size/transcript/variants) have no layout row.
- Contract: `ComposerState` has no layout field; both composer
  copies render one fixed style (20px radius, 1px hairline
  border, `12px 16px 13px` padding, 28px toolbar buttons).

So there is no real setting to wire end-to-end. Inventing a
prefs key, option values, settings copy, and Attached/Flat
outline metrics would be a fake setting with guessed parity —
the same placebo-control problem as the UltraCode toggle
above. What is missing to do this honestly, in order:

1. Upstream schema: the actual storage (daemon settings key
   vs client-local prefs file + key name), the value set
   (is it legacy/compact, Attached/Flat as a separate outline
   choice, or one combined enum?), and the default.
2. Settings copy: row title/description/option labels as
   shipped upstream, and which Appearance section it sits in.
3. Painted metrics per style (radius, border, padding,
   toolbar arrangement) from v0.3.2 captures — the parity
   recapture already owed — since "Attached" vs "Flat"
   outlines cannot be derived from the alignment line.

Once (1) exists in `koko-protocol`/`LocalPrefs`, wiring is
mechanical and mirrors transcript density: settings row
firing `settingsLocal`, prefs load/persist, a `ComposerState`
layout field, and conditional composer-box styles in both
contract copies. Until then the reachable compact work is
the narrow-width behaviour in the audit above (chip/label
truncation, popover guards, compact floor), which is done;
the layout-style choice itself stays owed, not faked.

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

Follow-up (2026-12-19, forma colour tokens): the 21
`lower-colour-one-scheme` warnings are now cleared too
(22 warnings -> 1). The Claude provider orange, the
blocked/failed/info attention dots, and the settings theme
preview mock colours are forma tokens in `app.forma`
(`provider.claude`, `attention.blocked`/`failed`/`info`,
`preview.*`), each `light-dark(x, x)` with the exact literal
it replaced, so rendered colours are unchanged in both
schemes; the preview mock still depicts light and dark UI
side by side without following the current scheme.

Kept, deliberately (CI enforces the ceiling:
`scripts/check-exact-warnings.sh`, ceiling 1, in the contract
job):

- 1 `lower-row-lookup`, the last warning (rechecked
  2026-12-19, exact at pin 23ac7cd): "each row of
  `shellDockRows` searches `patchLines` (a nested `for`), so
  an update walks every row times every item (1,000 × 1,000
  is about 100 ms on a Mac): join it in the data module,
  giving each row the field it reads", at the
  `for pl in patchLines` inside the `shellDockRows` loop.
  The rows-times-items walk never happens: the patch column
  sits under `d.kind == "file" && d.value != "" &&
  shellChanges.expandedPath == d.value`, `expandedPath` is a
  single path string in the data module, and the changes
  panel emits one file row per changed path, so at most one
  row iterates `patchLines`; every other row evaluates only
  the two guard comparisons. Actual cost is rows × guard +
  1 × patch lines. The analyzer cannot see the guard's
  uniqueness, and every restructure that silences it is
  worse or unprovable without a running host:
  - Data-module join (the checker's suggestion): giving
    `DockContentRow` a patch-lines field is a Rust/shape
    change that bloats every dock row's payload and refresh
    with lines only one row shows, or moves the patch out
    from under its file row.
  - Hoisting the patch loop out of the rows loop renders it
    after all rows instead of under the expanded file: a
    layout and scroll behavior change.
  - Splitting rows into before/after derives around a
    hoisted patch duplicates the row markup (or introduces
    the contract's first child component), takes the first
    path match where the current guard renders under every
    matching file row, and moves rows across loop parents
    as expansion changes, so keyed identity/remount behavior
    is unproven; empty `expandedPath`, no matching row, and
    a non-file row sharing the value all need extra guards.
  - Extracting the patch column into a child component
    taking the list and comment action as props only hides
    the nesting from the analyzer; the contract is a single
    `Koko` component today, and reconciliation equivalence
    cannot be verified hostless.
  Revisit only if the data module ever emits multiple file
  rows per path or the patch stops being single-expansion;
  then the warning becomes a real rows-times-items cost.
  Separate latent bug found while verifying the guard,
  fixed 2026-12-19: explorer-panel file rows carry
  `value == ""` (dock_rows.rs, `ShellPanel::Explorer`),
  and `expanded_path` defaults to and is cleared to `""`
  ("none"), so the guard matched every explorer row and
  rendered an empty patch column under each. The guard
  now also requires `d.value != ""`, which cannot affect
  intended patch display (changes-panel file rows carry
  the file path as `value`). The same empty-sentinel
  pattern in the dock row highlight (`d.value ==
  shellChanges.turnId` / `== shellChanges.commit`, both
  defaulting to `""`) got the same `d.value != ""`
  requirement; turn/commit row values are daemon ids and
  hashes, never constructed empty, so that half is
  hardening only. Other contract equality guards compare
  ids, keys, or option values where empty is either a
  legitimate selectable value or never constructed, and
  were left alone.
