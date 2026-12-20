# Desktop first, mobile-ready (2026-12-19)

Priority set by Grope: desktop app first, mobile later. The
daemon-facing layers and desktop app stay ready for every
platform and able to receive mobile after, without building
mobile surfaces now.

## What that means

- Protocol (`koko-protocol`), client transport (`koko-client`),
  core state (`koko-core`), platform traits (`koko-platform`),
  and UI tokens (`koko-ui`) stay platform-neutral: no desktop-only
  assumption in wire types, no OS API outside `koko-platform`.
- Mobile-only roadmap items (M10 bottom bar, two-pane, mobile
  schedules/limit card, pairing UI) wait. Their protocol needs
  (machines, network, updates, crash) still land in protocol/
  client so a mobile shell can attach later.
- Desktop targets are the release gate: Windows, macOS, Linux.
  Android/iOS artifacts are not release blockers until mobile
  starts; signed APK keystore is deferred with them.

## Verified 2026-12-19

`cargo check --workspace` passes for all three desktop targets
from this Linux host (then Rust 1.99.1; the workspace pin has
since moved to 1.100.1, `rust-toolchain.toml`):

- `x86_64-pc-windows-msvc`
- `aarch64-apple-darwin`
- `x86_64-unknown-linux-gnu`

That covers protocol/client/core/platform/ui. Since then CI
runs a native desktop check matrix (windows/macos/ubuntu
`cargo check --workspace`, `.github/workflows/ci.yml`), the
Exact contract check with a warning ceiling of 1, and the
MVP-build workflow attempts every platform build and records
framework refusals as `*-REFUSAL-NOT-A-BUILD-*` artifacts
(`docs/packaging-status.md`): only the Windows Exact preview
produces a real payload — now with native module, daemon
HTTP/WebSocket carrier, live refresh, `data:`/`symbol:`
image rendering, routed text fields, inline Svg +
host commands, declared plan fetches, and
paste/selection/pan/drop handlers from the Exact fork — and
it is still untested on a real Windows machine. Degrade
mode is gone (fork `348a723a19`: end lists, percentage row
insets, and decorations landed; `EXACT_WINDOWS_DEGRADE` was
removed and `--check-plan` admission with only
`EXACT_WINDOWS_MODULE` set is now required; MVP run
50550362680 produced the real 17.9MB no-degrade artifact;
the artifact now also carries the single-file `koko.exe`
double-click build, measured in MVP run 50566195978, plus
`koko-setup.exe`, an unsigned per-user Inno Setup installer
merged at `fc2cd5f` from `4d3db02` with silent
install/uninstall tested in CI; both device-untested by
Grope, signing a Grope decision, not release-ready),
drag-over dispatch landed on fork `82036c8df3` (OLE drop target, device-untested) and attachment upload
`body_from` plus styled field paint landed on fork
`8b8171150e`, line-clamp on fork `02147f8d00`, and the
form label clamp field on fork `09018564b8`, and
indeterminate progress paint on fork `3576fac7e3`, and
IME/mid-text editing on fork `a6be2ba2be`, and authored
line-height/letter-spacing in DirectWrite labels on
fork `b97758dc9f` (seeded bitmap-harness re-score merged (sidebar 94.68%
light / 94.62% dark, transcript 85.30% / 85.23%, composer 93.64% /
93.75% — bitmap floor only, no parity claim; seeded
DirectWrite/Geist numbers landed at `0fb2172`, MVP run
50663825220 — sidebar 94.68% / 94.61%, transcript 85.51% /
85.43%, composer draft 93.47% / 93.60%, model-picker
90.45% / 91.36% light/dark)),
and symbol tint, http(s) images, and multi-run
DirectWrite measure on fork `d68d5e229b` (slice 17;
all device-untested), so it is not a usable build yet.
Still owed: hostless driver tests (blocked
on format-7 constructs — paste/drop/decorations/file picker)
and parity recapture (needs a running host).
