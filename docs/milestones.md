# Milestones

Work proceeds one surface at a time. Each milestone ends with a parity
report (side-by-side screenshots, performance numbers, known gaps).
Per the owner's 2026-12-09 direction, milestones run back-to-back
without a review gate between them; results and breakthrough
screenshots are reported as they land.

Reference baseline re-aligned 2026-12-19 against koko main v0.3.2
(`b482d8f`); see `docs/alignment-2026-12-19.md` for the audit, the
protocol-drift list, and acceptance criteria per milestone. Parity
captures from before that date are kokod 0.1.6-era and must be
re-captured against current main before claiming 1:1.

Status at integration HEAD `cb0c385` (2026-12-21): M1–M4 done;
M5–M9 slices have landed on `feat/integration-m5-m11` (draft
PR #11) but are not parity-proven — recapture needs a running
host (`docs/parity-recapture-plan.md`), so no overall
completion percentage is claimed. The parity slice `3fff56f`
(sidebar indent, popover anchors, 1px hairlines, icons) is
measured against reference PNGs and headless captures only;
it does not close the recapture owed. M10 mobile surfaces are
deferred per `docs/desktop-first.md` (protocol pieces only);
M11 is in progress and not release-ready — no verified Windows
exe, no signed APK, and human decisions still open on the
version line and signing (the dev installer shape is settled:
unsigned per-user `koko-setup.exe`, merged at `fc2cd5f` from
`4d3db02`, silent install/uninstall tested in CI,
device-untested by Grope; signing is a Grope decision)
(`docs/release-checklist.md`). CI runs 10 jobs, including the
`cargo-deny` license/advisory/bans/sources gate (run
50698823372 on HEAD `68a1c0a`, all 10 passing;
CI run 50702308715 failed the Rust job on
`5192ab8` (blank-name stale machine dropped),
fixed by `cb0c385`, new CI pending;
round 77 merged — docs49
`6d203eb`, tests61, testscore51, then
`cb0c385` blank-name stale-machine fix;
round 76 — docs48 `46e93e0`, tests60 `d41008b`
failed fetches retry, image cache byte-capped,
testscore50 `2ef337a` instant stamp sorts, search
paging edges;
parity merge `0fb2172` landed the seeded Geist
capture and numbers from MVP run 50663825220 on
integration; fork slice 18 landed (editor authored
fonts `db770b5e98`, inline Svg bound paint
`51c85e30e5`, baseline verdict `0462d21671`, merged
fork head `7e8893f2a3`; recorded `7dbdf76`, MVP
fork-tests wired `5dfaffa`; MVP run 50692839168 on
integration `3642192` settled failed (Windows Exact
preview job), no artifact claimed from it; MVP run 50701718111 in progress on
integration `68a1c0a`, no result claimed
from it in this audit);
quality40 scripts slice still dirty/in flight; honest
estimate ~89%, not 90%, device test still zero,
unsigned exe/installer). The Windows preview
artifact is real and no-degrade (measured in
MVP run 50566195978 at `436819b`, 28.8MB, plan admitted with only
`EXACT_WINDOWS_MODULE` set, and now also carrying the
single-file `koko.exe` double-click build with plan, dll,
and fonts bundled) but still device-untested,
with drag-over dispatch landed on fork 82036c8df3 (device-untested),
attachment upload `body_from` and styled field paint landed
on fork 8b8171150e, line-clamp on fork 02147f8d00, and the
form label clamp field on fork 09018564b8, and
indeterminate progress paint on fork 3576fac7e3, and
IME/mid-text editing on fork a6be2ba2be, and authored
line-height/letter-spacing in DirectWrite labels on
fork b97758dc9f (host branch; seeded bitmap-harness re-score merged
(sidebar 94.68% light / 94.62% dark, transcript 85.30% / 85.23%,
composer 93.64% / 93.75% — bitmap floor only, no parity claim;
seeded DirectWrite/Geist numbers landed at `0fb2172`, MVP run
50663825220 — sidebar 94.68% / 94.61%, transcript 85.51% /
85.43%, composer draft 93.47% / 93.60%, model-picker 90.45% /
91.36% light/dark)), and symbol
tint, http(s) images, and multi-run DirectWrite measure
on fork d68d5e229b (slice 17; all device-untested), and
the five Geist TTFs +
`OFL.txt` staged in the artifact's `fonts/` folder, with
the host built with the `directwrite` feature since
`059780a` so shipped `koko.exe` paints DirectWrite Geist
labels instead of the bitmap strike (bundled fonts were
never loaded before that fix; headless boot-shell capture
in the MVP job, light plus dark since `7aa04a7`, is scratch
evidence, not a parity claim — light DirectWrite deltas
measured in MVP run 50619739256 and light+dark in run
50627816742 (dark connecting mean-delta 1.73 bitmap →
1.48 DirectWrite Geist, empty-dark 3.22 → 2.96; the dark
scratch plan needed its Geist font assets staged beside
`app.contract`, `582f266`), `docs/exact-fork-plan.md`
slice 16).

1. **M1 — App shell + window materials + theme system.** Done.
2. **M2 — Thread list / sidebar.** Done.
3. **M3 — Transcript** (Markdown, code blocks, tool cards, images).
   Done: parity log in `parity/transcript/LOG.md`, performance in
   `docs/perf-m3.md`.
4. **M4 — Composer** (text editing, IME, attachments, mentions). Complete 2026-12-10: multiline editor with token decorations, @/$// completion, attachments, send/queue/steer, model/effort/permission pickers, context ring, draft persistence. Parity 94.4–97.4% across 15 states × 2 themes (`parity/composer/LOG.md`), driver tests 20/20.
5. **M5 — Protocol re-baseline + requests/approvals/questions.**
   `approvals.list`, `requests.act`, `threads.answer`; approval cards
   with concrete paths/commands and masked secrets, plan approval,
   permission-change cancel, catastrophic-delete confirm.
6. **M6 — Settings, accounts, usage, privacy, icons.** Settings search
   to the exact control, customized/restore-default, usage/limits
   card, privacy masking, pickable icon sets (downloadable packs
   still blocked: no fetch/sanitize/verify install path or
   catalogue artwork in-repo — `crates/koko-core/src/icons.rs`).
7. **M7 — Dock.** Files/editor, changes/Git, terminal, preview, pulls.
8. **M8 — Projects, sidebar refresh, schedules, notes/tasks, search.**
   Multi-folder projects, Projects/Activity views, settle/snooze/tags.
9. **M9 — Transcript/composer catch-up.** Compact layouts and chips,
   queue pause/merge/reorder, steer reporting, image viewer, visual
   full screen, fork/pin/recap/export/share. The ADR 0001
   1,000-message scroll gate's CPU side runs in CI here,
   including the calibrated medians ceilings wired into the
   perf job (`docs/release-perf-gate.md`); painted scroll/idle
   on a real host is still unmeasured.
10. **M10 — Mobile layouts, machines/network, updates/crash.**
    Deferred (desktop first); only protocol/client readiness
    lands until mobile starts.
11. **M11 — Release parity + performance hardening.** Full-surface
    parity sweep and ADR 0001 budgets proven, benchmark gates in CI.

Stop-and-ask gates at any milestone: adding a dependency, changing the
protocol, deviating from 1:1 design, or working around a framework
limitation in a way that changes behavior.
