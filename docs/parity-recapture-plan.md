# Parity recapture plan (M11)

Audit 2026-12-19 against `feat/integration-m5-m11` at `cf81bee`;
re-audited same day at `6030b64` — capture counts below are
unchanged and nothing has been re-captured since. Reference:
koko main `b482d8f` (v0.3.2). No new screenshots are
claimed here; this lists exactly what is owed and what host each
capture needs. Existing captures predate M5–M11 surfaces and the
Exact 3 contract migration, so even previously-paired surfaces
need a fresh pass where the contract changed under them.
Surfaces landed since `cf81bee` join the owed list below:
group-from-scan and add-project group scan step, members/map
panels, schedule runs, notes search/tidy offer, icon-pack glyph
rows, dock history paging.

## What exists

| Surface | Captures | Era | Status |
| :--- | :--- | :--- | :--- |
| shell | 22 files, paired | M1, 2026-12-09 | Stale: dock, settings gear, search palette, org controls added since |
| sidebar | 32 files, paired | M2 | Stale: snooze/promote/reopen hover, Activity/Projects toggle, search paging |
| transcript | 33 files, paired | M3 | Stale: export button, compact chips, find segments, diff comments |
| composer | 61 files, 15 states × 2 themes, 94.4–97.4% | M4, 2026-12-10 | Stale: compact attachment/quote chips, chip wrap, field-sizing/line-height/user-select removed in Exact 3 migration |
| settings | LOG only, zero screenshots | M6 audit | Never captured |
| dock (files/editor/changes/history/pulls/previews) | none | M7 | Never captured |
| projects/schedules/notes/tasks/search | none | M8 | Never captured |
| requests/approvals/questions | none | M5 | Never captured |

## Recapture list (both themes, 1280×820 unless noted)

Reference and new app at identical window size, same seeded
daemon, clock pinned to capture moment (per existing LOG method).

1. **Shell**: empty, onboarding, connecting, disconnected,
   reconnecting banner (re-shoot; contract changed), plus new:
   dock open (each tab), settings open, search palette open.
2. **Sidebar**: populated, selected, failed, search palette,
   search empty, project collapsed, min 208 / max 480, plus
   hover states (snooze/promote/reopen/settle/wake), Activity
   vs Projects toggle, archived tab, search Load-more page.
3. **Transcript**: empty, failed, rich tail/top/mid, work
   expanded, streaming, approval, plus export affordance,
   find-in-thread segments, compact chips, lightbox, queue tray.
4. **Composer**: all 15 M4 states, plus compact chips
   (pasted text/image/file), narrow-width chip wrap, diff
   comments queued.
5. **Settings** (first capture): each tab, search hits landing,
   privacy on (masked accounts), usage/accounts, icon picker.
6. **Dock** (first capture): files list, editor dirty/clean,
   changes with staged/unstaged, stash, commit draft, history
   (masked commands), pulls list, preview tab, terminal.
7. **Projects** (first capture): projects list, schedules/
   notes/tasks lists + editor + preview, commit graph, roots.
8. **Requests** (first capture): approval card, question card,
   account rows masked/unmasked.

## Host required

- Reference shots: GPUIX app + seeded daemon, headless Linux
  (Xvfb + lavapipe, `KOKO_OPAQUE=1`, `KOKO_APPEARANCE` per shot)
  as in M1–M4. Glass/vibrancy parity additionally needs macOS
  and Windows captures — not available on this VM.
- New-app shots: Exact agent driver against the same seeded
  daemon. Blocked today: hostless driver session lacks
  format-7 constructs (paste/drop/decorations/file picker/
  selection/pan), and Linux plan refuses module calls +
  clipboard writer. Recapture needs either framework support
  for those constructs or a macOS/Windows host running the
  built app. Until then parity percentages stay at their
  M1–M4 values and must not be quoted as current.

## Rules

- Only final accepted pairs committed, compressed; intermediates
  gitignored (existing `parity/README.md` rule).
- Diffs logged per surface LOG.md: found / fixed / accepted
  with reason. No percentage without a paired capture.
- Hover states: driver has no hover op (M2 note); capture via
  real host or record as reasoning+unit-test covered, not shot.

## Driver tests (re-run 2026-12-19)

`exact test` still runs nothing hostless: every test fails on
the same missing format-7 constructs. Categorized:

- Real composer features, keep: `handlers.event.paste` (2),
  `handlers.drop-target` (2), `prop.decorations` (2),
  `command.showOpenFilePicker` (3),
  `command.setSelectionRange` (1),
  `handlers.event.selectionchange` (2).
- Layout-bearing, keep: `list.row-percentage-inset` (5) —
  the 80% max-width user/pending bubbles; converting to fixed
  px would change layout vs the reference, so it waits for
  framework support rather than a cosmetic rewrite.
- Already removed as cosmetic in earlier slices: rotate,
  field-sizing, line-height, user-select, outline, transform.

No test is fixable today without deleting a real feature or
changing reference layout. Re-run after each Exact pin bump.
The pure logic behind paste/drop/pick/diff-comments is covered
at core level instead (`docs/m9-transcript-composer.md`,
driver-test format-7 equivalents); the host constructs
themselves remain untestable hostless.
