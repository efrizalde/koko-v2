# Koko v2

A Rust-only, all-platform client for `kokod`, the Koko daemon. Koko v2 is a
ground-up rebuild of the Koko app on a declarative-UI framework: interface in
the framework's UI language, all logic in Rust, zero JavaScript/TypeScript.

The current Koko app is the reference implementation and design source of
truth. Koko v2 aims to match its design 1:1 — layout, spacing, typography,
colors, iconography, motion, materials, and states — tracked with
screenshot-to-screenshot parity testing (see `parity/`). That match is not
proven yet: the current captures predate koko main v0.3.2 and a parity
re-capture against it is still owed (`docs/parity-recapture-plan.md`), so
no 1:1 claim until it lands.

The daemon and its wire protocol do not change. Koko v2 speaks the same
JSON-RPC 2.0 protocol as every other Koko client.

## Status

Not released. There is no signed artifact for any platform yet
(the Windows installer below is unsigned); do not treat CI
artifacts as a release. Most MVP workflow artifacts are
currently `*-REFUSAL-NOT-A-BUILD-*` logs
proving the framework refused that platform, not apps; the one
real payload, the Windows Exact preview (native module, daemon
HTTP/WebSocket carrier, and live refresh from the `efrizalde/exact`
fork), is untested on a real Windows machine. `data:`/`symbol:`
images render (fork `51c82860d2`; http(s) sources and symbol
tint landed on fork `d68d5e229b`, slice 17, with multi-run
DirectWrite measure; redirecting image URLs: capped-redirect
following landed on fork branch `feat/image-redirects`
(`42765d1f0f`), tests wired into MVP CI at `0765fe6`;
merge/windows-latest proof and device test not yet
claimed)
and routed text fields type (fork `0c4f4db4cc`;
single-line paint; IME/mid-text editing landed on fork
`a6be2ba2be`, device-untested), inline Svg
plus host commands render/run (fork `4515e5c130`), and declared
plan fetches plus paste/selection/pan/drop handlers landed
(fork `5f79a9b51d` + `2ef6bd2e5c`), and degrade mode is gone:
fork `348a723a19` landed the last three constructs
(end lists, percentage row insets, decorations), removed
`EXACT_WINDOWS_DEGRADE`, and the MVP workflow now requires
`--check-plan` admission with only `EXACT_WINDOWS_MODULE` set
(MVP run 50550362680: windows-exact-preview 17.9MB real;
`docs/packaging-status.md`, `docs/exact-fork-plan.md`).
The artifact now also carries a single-file `koko.exe`
double-click build (plan, `koko_logic.dll`, and Geist fonts
bundled inside it; no terminal or environment variables,
gated in CI on `koko.exe --check-bundle` with the
environment cleared; measured in MVP run 50566195978 at
`436819b`, 28.8MB artifact), with the unbundled pieces
kept beside it for debugging, plus `koko-setup.exe`: an
unsigned per-user Inno Setup installer
(`packaging/windows/koko.iss`) wrapping `koko.exe` --
double-click, no admin prompt, installs to
`%LOCALAPPDATA%\Programs\Koko` with a Start Menu shortcut
and uninstaller (desktop shortcut opt-in). CI
silent-installs it, runs the installed
`koko.exe --check-bundle`, and silent-uninstalls it on
every real build. It is unsigned because there is no
code-signing certificate yet (Grope decision), so Windows
SmartScreen warns about an unknown publisher
(More info > Run anyway); that is expected, not faked
away with self-signing.
It is still not a usable build yet: untested by Grope on a
real Windows machine (drag-over dispatch landed on fork 82036c8df3 and
attachment upload `body_from` plus styled field paint on
fork `8b8171150e`, line-clamp on fork `02147f8d00`, and
the form label clamp field on fork `09018564b8`, and
indeterminate progress paint on fork `3576fac7e3`, and
IME/mid-text editing on fork `a6be2ba2be`, all
device-untested). The MVP
artifact now also stages the five Geist TTFs + `OFL.txt` in
`fonts/` beside the exes. Since `059780a` the MVP job builds
the host with the `directwrite` feature so the shipped
`koko.exe` paints DirectWrite Geist labels; before that fix
it painted the bitmap strike and the bundled Geist fonts
were never loaded. A headless boot-shell capture (bitmap vs
DirectWrite+Geist, no daemon; dark boot shell added in
`7aa04a7`) rides the MVP job as scratch evidence, not a
parity claim. Its light run 50619739256 and light+dark
run 50627816742 are measured (bitmap vs DirectWrite deltas
in `docs/exact-fork-plan.md` slice 16 — dark connecting
mean-delta 1.73 → 1.48, empty-dark 3.22 → 2.96 — incl.
authored line-height/letter-spacing in DirectWrite
labels has since landed on fork `b97758dc9f`; the
seeded bitmap-harness re-score merged (sidebar 94.68% light / 94.62%
dark, transcript 85.30% / 85.23%, composer 93.64% / 93.75% — bitmap
floor only, no parity claim; seeded DirectWrite/Geist numbers
landed at `0fb2172` from MVP run 50663825220 — sidebar
94.68% / 94.61%, transcript 85.51% / 85.43%, composer draft
93.47% / 93.60%, model-picker 90.45% / 91.36% light/dark,
mean-delta better than the bitmap floor, still no parity
claim); latest seeded Geist numbers from MVP run
50701718111 (succeeded, first success after failures
50689079130, 50692839168, and 50696426391) — sidebar
94.65% / 94.58%, transcript 85.48% / 85.40%, composer
93.45% / 93.57%, model-picker 90.45% / 91.34%
light/dark, still no parity claim);
the build is still device-untested, not release-ready.

Milestones M1–M4 are complete (shell, sidebar, transcript, composer).
M5–M11 work (requests, settings, dock, projects, transcript polish,
packaging) is landing on the integration branch, re-aligned against
koko main v0.3.2 — see `docs/alignment-2026-12-19.md` and
`docs/milestones.md`. No overall completion percentage is claimed:
the landed slices are not parity-proven. Human decisions still
open: version line and signing (the installer shape is
settled for dev builds: unsigned per-user Inno Setup;
signing it needs a code-signing certificate).
Desktop first, mobile later
(`docs/desktop-first.md`). Per-platform packaging reality — what
builds, what the framework refuses, and why — is in
`docs/packaging-status.md`; release blockers are in
`docs/release-checklist.md`; history is in `CHANGELOG.md`.

## Build (development)

Rust toolchain is pinned in `rust-toolchain.toml` (1.100.1). The
workspace crates build and test anywhere:

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
```

The app shell (`apps/koko`) builds through the Exact framework at the
pin in `docs/framework-pin.md`; there is no packaged framework
release, so builds use a framework checkout / the `exact` CLI built
from it:

```sh
cd apps/koko && exact check app.contract
```

Platform app builds (`exact build macos|linux|android`, web;
there is no `exact build windows` packager, only a preview host)
currently refuse or are preview-only — see
`docs/packaging-status.md` before expecting a runnable app. Unsigned
dev MVP artifacts are produced by the "MVP build" GitHub Actions
workflow for device testing.

## Layout

| Crate | Role |
| :--- | :--- |
| `crates/koko-protocol` | Wire types + codecs for the kokod protocol. Pure data, no I/O. |
| `crates/koko-client` | Transport, pairing, reconnect, offline queue, event streaming. |
| `crates/koko-core` | Domain state: single-writer store, unidirectional data flow. |
| `crates/koko-ui` | Design tokens, view state, declarative UI components. |
| `crates/koko-platform` | OS adapters (window materials, keychain, notifications). |
| `apps/koko` | App shell: `app.contract` UI plus Rust `data`/`logic` crates. |
| `mvp/tauri` | Unsigned dev MVP test vehicle (Tauri shell), not a packager. |

Dependencies flow one way only: `ui -> core -> client -> protocol`;
`platform` adapts OS services behind traits used by `core`/`ui`.

## Contributing

See `CONTRIBUTING.md` for the commit convention, PR process, and the
screenshot-parity workflow. Architecture decisions live in `docs/adr/`.
