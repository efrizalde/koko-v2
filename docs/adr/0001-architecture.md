# ADR 0001: Layered Rust workspace with unidirectional data flow

Status: accepted (M1)

> Re-audit note (2026-12-20, HEAD `f3aff17`): the quality-gate
> list below is the decision, not all of it is wired. fmt/clippy
> `-D warnings`, workspace `unsafe_code = "forbid"`, and typed
> errors are in force and CI-gated (10 jobs, including the
> `cargo-deny` license/advisory/bans/sources gate in `deny.toml`);
> accessibility/i18n are not yet designed into components in any
> verifiable way. Treat that one as open, not done.

## Context

Koko v2 rebuilds the Koko client in Rust on a declarative-UI framework,
speaking the unchanged kokod JSON-RPC 2.0 protocol, matching the reference
app's design 1:1 across macOS, Windows, Linux, iOS, Android, and web. The
architecture must stay maintainable and scalable for years and hit strict
performance budgets (zero dropped frames scrolling a 1,000-message
transcript; effectively zero idle CPU).

## Decision

A layered Cargo workspace with one-way dependencies:

- `koko-protocol` — wire types and codecs only. No I/O, no UI. Property-
  and fuzz-tested round-trips; decoders treat network input as untrusted.
- `koko-client` — transport (WebSocket), pairing, multi-machine
  connections, reconnect with jittered backoff, offline outbox, event
  streaming with backpressure and bounded queues. UI-free; tested against
  a fake daemon.
- `koko-core` — domain state. Single-writer store; unidirectional data
  flow (intent -> reducer -> view state); side effects isolated in an
  effect layer with structured cancellation.
- `koko-ui` — design tokens (single source of truth for color, spacing,
  typography, motion, density; light/dark, zoom, and reduced-motion are
  token variants), view-state types, declarative components that consume
  view state only.
- `koko-platform` — OS adapters behind traits: window materials
  (vibrancy/Mica/backdrop blur), secret storage, notifications, file
  pickers, IME. `cfg`-gated; core never calls OS APIs directly.
- `apps/koko` — thin composition root: wiring and lifecycle only.

Performance rules: virtualized lists; Markdown parsing, highlighting, and
image decode off the UI path with bounded caches; surgical delta updates
from the event stream; no polling at idle (event-driven wakeups only);
benchmark gates in CI.

Quality gates: rustfmt + clippy `-D warnings`, `cargo-deny` for licenses
and advisories, no `unsafe` (`forbid` at workspace level), typed errors in
libraries, structured tracing with secret redaction, ADRs for structural
choices, accessibility and i18n (en + id-ID) designed into components.

## Consequences

- Each layer is testable in isolation; the protocol and client layers are
  reusable by future surfaces (CLI, tests) without UI baggage.
- Platform differences are contained in one crate, which is where 1:1
  material parity (vibrancy vs Mica vs blur) is implemented and documented.
- The cost is discipline: no reaching across layers for convenience.
