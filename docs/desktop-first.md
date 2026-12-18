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
from this Linux host (Rust 1.99.1 workspace pin):

- `x86_64-pc-windows-msvc`
- `aarch64-apple-darwin`
- `x86_64-unknown-linux-gnu`

That covers protocol/client/core/platform/ui. The Exact app
shell (`apps/koko`) builds per-platform through Exact verbs
(`windows`, `mac`, `linux`); those runs are still owed, as is
`bun exact.mjs verify` driver tests and parity recapture.
