# Parity log — app shell (M1)

Status: reference captured; new-app captures pending Exact shell.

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

## Entries

| State | Theme | Window | Reference | New | Diffs |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Empty shell | dark | 1280×820 | reference/empty-dark-1280x820.png | pending | — |
| Empty shell | light | 1280×820 | reference/empty-light-1280x820.png | pending | — |
| Connecting | dark | 1280×820 | reference/connecting-dark-1280x820.png | pending | — |
| Connecting | light | 1280×820 | reference/connecting-light-1280x820.png | pending | — |
| Disconnected | dark | 1280×820 | reference/disconnected-dark-1280x820.png | pending | — |
| Disconnected | light | 1280×820 | reference/disconnected-light-1280x820.png | pending | — |
| Reconnecting banner | dark | 1280×820 | reference/banner-reconnecting-dark-1280x820.png | pending | — |
| Reconnecting banner | light | 1280×820 | reference/banner-reconnecting-light-1280x820.png | pending | — |
