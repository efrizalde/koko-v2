# Koko v2

A Rust-only, all-platform client for `kokod`, the Koko daemon. Koko v2 is a
ground-up rebuild of the Koko app on a declarative-UI framework: interface in
the framework's UI language, all logic in Rust, zero JavaScript/TypeScript.

The current Koko app is the reference implementation and design source of
truth. Koko v2 matches its design 1:1 — layout, spacing, typography, colors,
iconography, motion, materials, and states — verified screen-by-screen with
screenshot-to-screenshot parity testing (see `parity/`).

The daemon and its wire protocol do not change. Koko v2 speaks the same
JSON-RPC 2.0 protocol as every other Koko client.

## Status

Milestones M1–M4 are complete (shell, sidebar, transcript, composer;
M4 parity 94.4–97.4%, driver tests 20/20). M5 onward is re-aligned
against koko main v0.3.2 — see `docs/alignment-2026-12-19.md`.
Milestones run back-to-back, each ending with a parity report.
See `docs/milestones.md`.

## Layout

| Crate | Role |
| :--- | :--- |
| `crates/koko-protocol` | Wire types + codecs for the kokod protocol. Pure data, no I/O. |
| `crates/koko-client` | Transport, pairing, reconnect, offline queue, event streaming. |
| `crates/koko-core` | Domain state: single-writer store, unidirectional data flow. |
| `crates/koko-ui` | Design tokens, view state, declarative UI components. |
| `crates/koko-platform` | OS adapters (window materials, keychain, notifications). |
| `apps/koko` | The app shell binary (composition root). |

Dependencies flow one way only: `ui -> core -> client -> protocol`;
`platform` adapts OS services behind traits used by `core`/`ui`.

## Contributing

See `CONTRIBUTING.md` for the commit convention, PR process, and the
screenshot-parity workflow. Architecture decisions live in `docs/adr/`.
