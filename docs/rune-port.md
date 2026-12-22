# Rune port plan

Status: **plan only, awaiting Grope approval** (2026-12-22). No Rune code
has been written. Direction: fully port Koko to Rust Rune
(`anomalyco/rune`, MIT, the native UI framework behind OpenCode 2.6),
replacing Exact. Reference is **koko v1** (`efrizalde/koko`, v0.3.2,
main `b482d8f`): port v1 behaviour/UI 1:1 onto Rune. v2 code is reused
only where it faithfully matches v1; **v1 wins any conflict**.

Current v2 state this plan starts from: Exact/Rust rebuild on
`feat/integration-m5-m11` (draft PR #11), ~90–91% measured, mean
seeded surfaces ~93.5% (sidebar 95.4, composer 95.3, transcript 91.9,
picker 91.0 light), Windows single exe + unsigned Inno installer
CI-proven, device test still zero, kokod required for data.

## 1. Rune pin and verified API surface

Verified 2026-12-22 by reading the repo (README, `crates/rune/README.md`,
`crates/rune-kit/README.md`, `crates/rune-cli/README.md`, `PLAN.md`,
`AGENTS.md`, `examples/hello`), not from memory:

- **Pin:** `dev` branch rev `82a3204237eab1f7bf89c5acae1ad5564d2e2dcf`
  (dev HEAD at research time; `dev` is fast-forward-only, never
  rewritten). Rune is pre-release; pinning a dev rev is the supported
  consumption mode. Record the pin in `docs/framework-pin.md` next to
  the Exact pin, bump deliberately, never float.
- **Dependency shape:** one line —
  `rune = { git = "https://github.com/anomalyco/rune", rev = "<pin>" }`.
  Zero vendored crates, no `[patch.crates-io]` needed downstream.
  Companion crates at the same rev: `rune-kit` (components),
  `rune-headless` (ARIA behaviour primitives), `rune-mermaid`,
  `rune-highlights`. Every Rune line must share one URL + one rev
  (`rune check` / `scripts/check_rune_pins.py` enforce it).
- **Toolchain:** Rune pins Rust 1.99.1; koko-v2 pins 1.100.1. Plan:
  keep 1.100.1, prove with a spike build (R0); only move the pin if
  Rune actually breaks on it. Edition 2024 both sides.
- **Core model:** plain Rust views `fn view(s: &S, cx: &mut Cx<S>) -> El`
  built from `row()` / `col()` / `el()` / `text()`; explicit `.key(..)`
  retained identity; queued handlers `.on_press(|s: &mut S| ..)` and
  `.on_press(|s, tx| ..)` mutate state between frames, then view
  re-runs; springs retarget without re-running view. Entry:
  `rune::run(AppSpec::new(title, size, State::default, view))` with
  named `scenes` for headless states. No view macros.
- **Layout:** own engine (Flexbox/Grid/Block, Taffy-derived store).
  Traps to respect from day one: `flex-shrink: 0` default (children
  overflow unless `.shrink()`/`.grow()`/`.truncate()`), text
  single-line until `.wrap()`, borders consume 0 layout pt unless
  `.border_layout()`, scroll viewports need bounded ancestor height +
  `.min_h(0.0)` chain, alignment does not propagate through wrappers.
- **Lists/perf:** `El::virtual_rows` (visible + overscan, no view
  re-run on pure scroll), `rune::memo`, `Selector<T>`/`region` tracked
  reads, `Live<T>` for scroll/zoom/meters with zero view commits.
  Idle window draws nothing.
- **Background work:** `rune::task::spawn` / `serve` off UI thread,
  `rune::Latest<T>` latest-wins debounced queries, `rune::machine`
  explicit state machines with `Attempt` fencing for modal/timed
  flows. This is where the daemon client lives (see §3).
- **Text/editing:** own text engine (HarfRust + skrifa shaping),
  `TextEdit` model with rich marks, blocks, pills, multi-caret, undo;
  native IME bridges on Windows/macOS/Wayland/Android/iOS/web;
  spellcheck per-OS. Composer-grade editing is built in, not bolted on.
- **Components (`rune-kit`):** themable via semantic `Kit` tokens
  (palette/elevation/type/radius/motion/glyphs/metrics),
  `Kit::from_palette` or full custom `Kit`. Covers Button, Switch,
  SegmentedControl, Checkbox, Slider, Select/Combobox (virtualized
  fuzzy listbox), Menu/context menu, Dialog, Popover, Tooltip, Toast,
  TextInput/TextArea (composer mode, submit-on-Return default),
  app shell (`SplitView`, `Sidebar` with virtual rows + drag reorder,
  `Toolbar`, `Page`), virtualized `Tree`/`FileTree` and `Table`,
  streaming Markdown (CommonMark + GFM, selectable, find highlights,
  diff fences, syntax highlighting, Mermaid), and a virtualized
  unified/split `DiffView` with inline review annotations.
  **We do not adopt the OpenCode theme** (`themes/opencode`); Koko
  gets its own `Kit` from v1 tokens (Geist, v1 palette/radii/metrics).
- **Headless verification (the parity weapon):** every app renders to
  PNG headless (`-- --snap out.png --scene <name>`), dumps the element
  tree, and accepts scripted input; `Runtime` in tests drives frames
  on a virtual clock and asserts presented rects. This replaces the
  Exact seeded-capture harness with something strictly better:
  deterministic scenes, no host window, runs on Linux CI.
- **Platforms:** macOS (native Metal), Windows (wgpu D3D12 + WARP
  fallback; MSVC toolchain, VS C++ build tools only), Linux (Vulkan,
  Wayland/X11, runtime-dlopen'd libxkbcommon/libwayland), web, iOS,
  Android. Accessibility via AccessKit incl. Windows UI Automation.
  Clipboard/drag/drop, file pickers, menus, tray, global shortcuts,
  notifications are framework surface, not fork work.
- **CLI (`rune-cli`, same rev):** `rune new` scaffold, `rune dev`
  (hot patch on macOS/Linux; watch-and-restart on Windows),
  `rune check` (pin/lockfile alignment), `rune doctor`,
  `rune bundle` — deterministic signed desktop packages: macOS
  `.app`/`.dmg`, **Windows portable dir / `.zip` / `.msix`** (signtool
  from env credentials), Linux FHS/`.tar.gz`/`.deb`/AppImage, with
  SHA-256/BLAKE3 receipts. `rune android build` packs/signs APKs
  later (mobile stays deferred, desktop first).

What this removes vs Exact: the entire `efrizalde/exact` fork surface
(Windows host, plan admission, carrier, DirectWrite paint, bundle
footer) becomes upstream framework behaviour. No plan format, no
logic cdylib, no host process — one Rust binary linking core/data
directly.

## 2. v1 surface inventory (the port target)

v1 main: 5,160 files. Desktop UI is `apps/gpuix/src` (1,916 TS/TSX
files) over Rust crates (`koko-daemon` 456 files, `koko-drivers`,
`koko-protocol`, `koko-store`, `koko-client`, `koko-cli`, `koko-git`);
`apps/mobile` is Expo (deferred). UI surface areas by file count,
which is also a rough port-weight ranking:

| Area | Files | Notes |
| --- | ---: | --- |
| transcript | 245 | markdown, tool calls, diffs, streaming, find |
| composer | 154 | editor, chips, pickers, attachments, slash/mentions |
| dock | 129 | changes/files/editor/history/pulls/previews/notes |
| pulls | 121 | PR list/detail/review |
| shell | 84 | window, rail, split, titlebar, shortcuts |
| platform/nav | 154 | OS bridges, routing, deep links |
| settings | 76 | accounts, providers, privacy, icons, schedules |
| kit | 73 | v1 component kit → Rune `Kit` mapping |
| requests | 70 | approvals/permissions queue |
| preview | 64 | artifact/web previews |
| tasks | 63 | task board |
| terminal | 50 | embedded terminal |
| machines | 50 | remote machines/pairing |
| onboarding | 47 | first-run, sign-in |
| sidebar | 31 | spaces/projects/threads tree |
| notes | 27 | notes editor |
| dialogs | 25 | modals |
| spaces/groups | 34 | org model |
| schedules | 12 | cron UI |
| search/find | 12 | palette + in-thread find |
| rest | ~200 | accounts, usage, skills, plugins, archive, devices, environments, subagents, coordinator, live progress, motion, drag, split, tabs, tree, windows, privacy, fork, recap |

Daemon/protocol are **not** ported: kokod stays the data backend,
same wire protocol, same `KOKO_URL`/`KOKO_TOKEN` discovery story.

## 3. Reuse vs rewrite map (v2 → Rune)

v2 today: ~192k lines Rust. `apps/koko/data` 91.9k (Exact data-seam
shapes + logic), `koko-core` 72.9k, `koko-protocol` 17.2k,
`koko-client` 8.9k, `koko-platform` 0.6k, `koko-ui` 0.4k (tokens).

| v2 piece | Verdict | Why |
| --- | --- | --- |
| `koko-protocol` (17.2k) | **Reuse as-is** | Wire types/methods vs kokod; framework-free. Audit vs v1 protocol drift first (v1 wins). |
| `koko-client` (8.9k) | **Reuse, re-host** | Daemon HTTP/WS client, backoff, discovery. Move its driving loop onto `rune::task::serve`; events land in state via `Tx` wake. No Exact carrier in between. |
| `koko-core` (72.9k) | **Reuse selectively** | View-models/state logic for sidebar, transcript, composer, dock, projects, requests, settings, menus, find, onboarding — the parts that faithfully match v1. Exact-shaped pieces (plan emission, shape structs, host-command encoding) are deleted, not ported. Expect to keep the majority; measure per module during R1 audit, don't guess now. |
| `apps/koko/data` (91.9k) | **Mine, then delete** | Generated Exact shapes + seam glue die. Hand-written logic inside (settle guards, masking, busy-state rules, ~1,000 tests' worth of behaviour) is extracted into core or the Rune app where it matches v1. This is the biggest audit item. |
| `koko-ui` tokens (0.4k) | **Translate** | Token values (exact v1 colours, Geist stacks, radii) become the Koko `Kit`; the crate itself goes away. |
| `koko-platform` (0.6k) | **Mostly delete** | Gesture/transfer seams Rune provides natively; keep only Koko-specific policy. |
| Exact app (`app.contract`, `app.forma`, `exact.mjs`, logic cdylib) | **Delete at cutover** | Kept building until Rune parity gate (§5), then removed in one commit. |
| `efrizalde/exact` fork | **Freeze, then archive** | No new slices once R2 starts; archive after cutover. |
| Parity harness (seeded capture, compare.py) | **Reuse method, new driver** | Same reference PNGs, same Δ8/255 metric, same seeded daemon state; capture via Rune `--snap` scenes instead of Windows CI clicks. |
| Packaging scripts (Inno, verify-mvp-artifact, SHA256SUMS) | **Reuse** | Installer/verification discipline carries over; payload becomes the Rune exe. Evaluate `rune bundle` MSIX/zip as replacement only after parity. |
| Tests (~1,700 core+data, 1,800+ script checks) | **Keep green throughout** | Behaviour tests move with the code they cover; script gates retarget to the new artifact shape. |

New code is therefore mostly: `apps/koko-rune` (binary crate: state,
views per surface, `Kit`, scenes), plus core extractions. Views are
written fresh against v1, using v2 view-models where they match.

## 4. Milestones with parity gates

Parity metric unchanged: seeded scenes at 1280×820 vs v0.3.2
references, % pixels within Δ8/255, light + dark, reported per
surface, never inflated. A milestone closes only when its gate is
measured, CI is green, and the Windows exe artifact exists.

- **R0 — Spike (proof, throwaway-able).** New crate `apps/koko-rune`
  on `feat/rune-port`, Rune pinned, hello-grade shell: window opens,
  Geist loads, `--snap` PNG renders headless on Linux CI, Windows CI
  builds a double-click exe (no terminal, no env). Gate: exe artifact
  + snap PNG in CI; toolchain question (1.100.1 vs Rune's 1.99.1)
  answered with evidence. *This is the first reportable milestone.*
- **R1 — Shell + sidebar.** App state skeleton, daemon client on
  `task::serve`, connection/discovery states, rail + sidebar
  (spaces/projects/threads, virtual rows), Koko `Kit` v1. Gate:
  sidebar ≥95% seeded (match current Exact 95.4) light/dark.
- **R2 — Transcript + composer.** Streaming markdown (kit Markdown +
  custom tool-call/diff blocks), virtualized turns, composer editor
  (TextArea composer mode, chips, attachments, model/effort picker
  popover). Gate: transcript ≥91.9, composer ≥95.3, picker ≥91.0 —
  i.e. at or above today's Exact numbers, then keep climbing.
- **R3 — Dock + projects.** Changes (kit DiffView), files (FileTree),
  editor, history, pulls, previews, notes; projects CRUD/org
  controls. Gate: seeded captures for each dock tab vs v1 refs
  (new reference captures where none exist — settings/dock/projects
  have no Exact-era pairs).
- **R4 — Settings + requests + rest.** Settings (accounts/providers/
  privacy/icons/schedules), requests queue, search palette, find,
  onboarding, machines, terminal, tasks, usage, skills, dialogs.
  Gate: surface inventory §2 fully checked off or explicitly
  deferred with Grope's say-so; no placebo controls.
- **R5 — Packaging + cutover.** Windows single exe + per-user Inno
  installer refreshed from Rune build (unsigned, SmartScreen warning
  stated), silent install/uninstall CI test, SHA256SUMS; macOS/Linux
  desktop checks; Exact path deleted, fork archived, docs/milestones
  rewritten. Gate: mean seeded surfaces ≥93.5 (today's Exact mean)
  **and** every surface ≥ its Exact number; only then is Rune the
  default build. Signing remains Grope's cert decision; signed APK
  remains the mobile milestone after desktop.

Order note: R1 before R2 because sidebar is the cheapest surface to
prove the state/client/Kit spine on; transcript/composer are the
product and get the proven spine.

## 5. Branch, PR, heartbeat changes

- **Branch:** `feat/rune-port` off `feat/integration-m5-m11`. Exact
  path keeps building on integration; Rune work never blocks it.
  Merge Rune slices into integration only at milestone gates (R0
  spike may land as-is behind no default). This plan doc rides
  `feat/rune-port-plan` for approval first.
- **PR:** new draft PR for `feat/rune-port` once R0 exists; PR #11
  stays the Exact integration PR until cutover, then closes.
- **CI:** existing 10 jobs keep running. Add: Rune headless snap job
  (Linux, seeded scenes → parity %), Windows Rune exe build in
  `mvp-build.yml` alongside the Exact artifact until cutover.
  `cargo-deny` must pass on the Rune graph (MIT; check transitive
  licences in R0). No-JS check unchanged (still zero JS/TS).
- **Heartbeat/swarm:** retarget lanes — docs/tests/testscore/quality
  continue on integration; add a Rune lane working `feat/rune-port`
  in its own worktree. Reporting rule unchanged: silent until
  verified 90++ / usable build / hard block; R0 exe + first surface
  parity % are the first things worth surfacing. GOAL.md gains a
  Rune section; this file is the roadmap of record.

## 6. Windows packaging

- Build: `x86_64-pc-windows-msvc` on `windows-latest`, release
  profile, GUI subsystem (no console), Geist fonts embedded or
  shipped beside the exe — decide in R0 by measuring exe size and
  first-frame; preference is single self-contained exe like today.
- Deliverable shape unchanged: `koko-windows-single.zip`
  (double-click `koko.exe`, no terminal, no env vars) +
  `koko-windows-installer.zip` (per-user Inno, no admin, silent
  install/uninstall CI-tested). kokod must run for data (or
  `KOKO_URL`+`KOKO_TOKEN`); unsigned → SmartScreen may warn
  ("More info → Run anyway"). Stated in one line, every time.
- `rune bundle` (portable zip / MSIX + receipts) evaluated in R5 as
  a possible Inno replacement; not adopted on faith.
- GPU: wgpu D3D12 with WARP fallback — must verify on a GPU-less
  Windows runner and, eventually, Grope's device. CPU fallback
  behaviour on Windows specifically is an R0 check, not an assumption.

## 7. Risks and blockers

1. **Pre-release framework, fast-moving dev.** Pin discipline +
   `rune check` in CI; bumps are deliberate commits with parity
   re-measure. No PRs accepted upstream — bugs go via issues, their
   agents turn them around; we cannot fork-fix quickly like Exact.
   Mitigation: R0 spike exercises our riskiest surfaces early
   (virtualized transcript, markdown streaming, IME composer,
   anchored popovers) before committing R1+.
2. **Toolchain skew** (Rune 1.99.1 vs ours 1.100.1) and
   clippy-pedantic `-D warnings` over a huge new dep graph.
   Answered in R0; worst case pin moves to Rune's channel.
3. **Build weight.** Rune is a big workspace (17,957 files); cold CI
   builds and local VM builds get slower. Mitigation: sccache/cargo
   cache in Actions, `CARGO_BUILD_JOBS=2` locally, headless snap on
   Linux instead of Windows capture clicks.
4. **Text rendering delta.** Rune's own text engine vs v1/Geist
   metrics — parity % will move; could be better or worse than
   DirectWrite. Measured at R1/R2 gates, not argued.
5. **v2 logic drift from v1.** 91.9k lines of data-seam code may
   encode Exact-era compromises. The R1 audit (per-module keep/
   extract/delete against v1) is on the critical path; v1 wins.
6. **Missing kit pieces.** Terminal emulation, some dock previews,
   and Koko-specific blocks (tool calls, subagents, coordinator)
   likely need custom `El` work. Inventoried per milestone; no
   faked features, gaps named plainly.
7. **Device test still zero.** Rune doesn't fix this; it makes the
   artifact simpler (one exe, no bundle footer), which is the best
   shot at Grope actually running it. Still not verified 90++
   until he does.
8. **Security-flagged checkout.** The local `rune-checkout` clone
   tripped an execution-risk check; research was read-only from it.
   Building against the pinned git rev via Cargo (normal dependency
   fetch in CI) needs Grope's explicit go-ahead before R0 runs
   locally — CI-first until then.

## 8. Decisions for Grope

1. Approve plan / adjust milestone order?
2. R0 spike may fetch/build Rune at the pinned rev (local + CI)?
3. Exact path: freeze at R2 start (recommended) or keep polishing
   in parallel until cutover?
4. Signing: still deferred (unsigned installer) — confirm.
