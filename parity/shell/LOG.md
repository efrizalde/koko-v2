# Parity log — app shell (M1)

Status: M1 entry complete — reference and new-app captures paired,
compares run, diffs recorded below.

## Reference capture

Captured 2026-12-09 from the reference app (GPUIX desktop) running
headless on Linux (Xvfb + Mesa lavapipe, the CI-proven route), against
an isolated dev daemon (fresh state: 0 projects, 0 threads). All shots
1280×820 (the app's default window size), Solid material scope
(`KOKO_OPAQUE=1`) — this VM has no compositor blur, so vibrancy/Mica
parity still needs macOS/Windows captures. Theme pinned per shot via
`KOKO_APPEARANCE`. Captured with the app's own automation screenshot
route (wgpu readback), every shot visually verified.

Reference shots live in `reference/`:

| State | Dark | Light | Notes |
| :--- | :--- | :--- | :--- |
| Empty shell (Draft "Free chat") | empty-dark | empty-light | Steady state: rail, sidebar (Koko header, This computer, New chat, Resume session, Projects empty, Recents), Draft headline + composer surface |
| Onboarding (first-run hero) | onboarding-dark | onboarding-light | First run replaces the shell entirely |
| Connecting (Welcome) | connecting-dark | connecting-light | "Connecting to This computer"; frames predate the spinner's 400ms delayed appearance |
| Disconnected (Welcome unavailable + failed banner) | disconnected-dark | disconnected-light | Red dot, failure line, Reconnect button |
| Reconnecting banner over Draft | banner-reconnecting-dark | banner-reconnecting-light | Daemon killed mid-session |
| Machines intro dialog | network-intro-dark | network-intro-light | Bonus: dialog over the Draft |

### Reference gaps (documented, with reasons)

- **Failed banner over the Draft**: not reachable — ordinary daemon
  death retries forever by design; an auth-rejection daemon swap left
  the hub in `reconnecting`. The failed banner composition is captured
  over the unavailable Welcome instead.
- **Welcome/empty ("Add a project to begin")**: unreachable in this
  build's flow — onboarding covers it pre-completion, Draft replaces
  it after.
- **Populated/hover/focused states**: need seeded threads; the sidebar
  milestone (M2) captures those.
- **Glass materials**: Solid scope only here (see above).

## New-app capture

Captured 2026-12-09 from the Exact Linux host (headless agent
driver, deterministic clock, 1280×820) against the same isolated
dev daemon (0 projects, 0 threads). New shots live in `new/`.
Compare percentages are the framework's built-in screenshot compare
against the reference shot of the same state/theme.

| State | Theme | Window | Reference | New | Compare |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Empty shell | dark | 1280×820 | reference/empty-dark-1280x820.png | new/empty-dark-1280x820.png | 98.7% |
| Empty shell | light | 1280×820 | reference/empty-light-1280x820.png | new/empty-light-1280x820.png | 98.8% |
| Connecting | dark | 1280×820 | reference/connecting-dark-1280x820.png | new/connecting-dark-1280x820.png | 99.0% |
| Connecting | light | 1280×820 | reference/connecting-light-1280x820.png | new/connecting-light-1280x820.png | 99.2% |
| Connecting, spinner shown (+500ms) | light | 1280×820 | — (reference frames predate the 400ms spinner delay) | new/connecting-spinner-light-1280x820.png | — |
| Disconnected | dark | 1280×820 | reference/disconnected-dark-1280x820.png | new/disconnected-dark-1280x820.png | 98.4% |
| Disconnected | light | 1280×820 | reference/disconnected-light-1280x820.png | new/disconnected-light-1280x820.png | 98.6% |
| Reconnecting banner | dark | 1280×820 | reference/banner-reconnecting-dark-1280x820.png | new/banner-reconnecting-dark-1280x820.png | 98.7% |
| Reconnecting banner | light | 1280×820 | reference/banner-reconnecting-light-1280x820.png | new/banner-reconnecting-light-1280x820.png | 98.7% |

Capture notes: connecting states were held open against a blackhole
endpoint (accepts TCP, never answers) so the phase stays Connecting;
the reconnecting banner was captured by killing the dev daemon
mid-drive; disconnected by pointing the app at an empty data dir.

### Diffs found and fixed (three rounds)

- Platform-default boxed buttons and boxed composer field → authored
  borderless faces (`transparent` + `border="none"`), filled rows
  keep token backgrounds.
- Composer too wide / content-box overflow → 736px border-box card,
  input height 40px (card 107px tall, matching the reference box).
- Fallback font (DejaVu) → bundled Geist/Geist Mono (OFL) via forma
  family tokens.
- Text "K" placeholder logo → twin-K inline SVG with theme-token
  stroke (file SVGs do not tint on the Linux painter).
- Draft block ~80px low → top-anchored at the reference offset;
  workspace card 1-2px off → insets 1/9/9/1; sidebar 16px too wide
  (content-box) → border-box 256px, which also recentered the
  composer on the reference box.
- Banner pill off-center → centered wrapper over the content card.
- Machine status dot stayed green while reconnecting → dot reads
  the shell connection state, not the link resource's last settled
  value.
- Connecting spinner rendered from t=0 → gated on the core's
  400ms `show_spinner` (reference frames predate the delay; the
  +500ms spinner shot is recorded separately).

### Diffs accepted at M1 (with reasons)

- **Icon glyphs**: rail/sidebar/composer icons are platform symbols,
  not the reference's custom glyph set. Accepted for M1; icon parity
  (inline SVG glyph set) is an M2 decision.
- **Banner failure wording** (disconnected): ours reads "Koko's
  daemon isn't running on this computer." for the no-daemon
  scenario; the reference capture's failure line is scenario text
  from its own capture route. Composition (dot, line, Reconnect)
  matches; wording is scenario-specific by design.
- **Remaining ~1.2-1.6% pixel delta**: text antialiasing/weight
  rendering differences between painters and sub-pixel text
  placement in the sidebar rows and Draft headline block. Geometry
  boxes match (compare reports no box deltas on the empty states).
- **Glass materials**: Solid scope only on this VM (no compositor
  blur); vibrancy/Mica/backdrop parity needs macOS/Windows/web
  captures at their platform milestones.
- **Onboarding + Welcome/empty surfaces**: reference onboarding is
  captured; the new app's onboarding/welcome surfaces land at M5
  (M1 ships the post-onboarding steady state the reference captures
  show). Welcome subcopy in the M1 build is placeholder text pending
  the M5 capture.
- **Populated/hover/focused**: M2 (seeded threads).
