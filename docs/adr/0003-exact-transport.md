# ADR 0003: Daemon transport inside the Exact shell

Status: accepted (M1); mechanics partly superseded by Exact 3

> Re-audit note (2026-12-20, HEAD `19a3ee8`): the decision
> (host-mediated socket, ticket exchange, pure protocol/client
> logic) stands, but Exact 3 changed the mechanics — there is
> no kept `store.socket()` handle or `changed.topic(...)`;
> frames stage via `Store::stage_socket` and announcements via
> `native.changed(topic)`, which on the Windows fork rev
> refresh resources live (`docs/exact3-data-layer.md`,
> `docs/exact-fork-plan.md`). The web consequence below did not
> hold: the static web emitter cannot carry the live daemon
> link source at all (`docs/web-mvp.md`), so there is no web
> build today. Pairing UI has since landed with settings (M6).

## Context

Exact's Rust data sources are synchronous (`query`/`answer`/`parse`) and
networking is host-mediated: a source answers `Answer::Later` with a
host request (fetch, storage, socket) and finishes in `parse`. The
kokod protocol needs a long-lived, two-way WebSocket with auth at the
upgrade. Browsers cannot set WS headers; kokod already solves this for
its TS client with a 30-second single-use ticket (`POST /session` with
Bearer, then `GET /ws?ticket=...`), which is also Exact's documented
socket-ticket pattern.

## Decision

- The Exact data crate (`apps/koko/data`) owns the daemon link through
  Exact's host-run two-way socket: a `ticket` source exchanges the
  stored token for a fresh ticket per attempt; the socket source opens
  `Request::socket(ws://.../ws?ticket=...)` under a `net.websocket`
  grant; `parse` is the frame mapper (open -> keep `store.socket()`
  handle -> send `daemon.info`; frames -> correlate responses, fold
  events into `koko-core` state; closed -> schedule reconnect).
- Mutations send RPC frames via the kept socket handle and answer
  `Answer::Now`; results land through the mapper and wake resources via
  `changed.topic("daemon")` (the `changes` handle), so the UI re-asks
  only what observed the topic.
- All protocol logic (envelopes, correlation, lanes, backoff, session
  sequence) lives in `koko-protocol`/`koko-client` as pure, testable
  Rust; the data crate is a thin host adapter. The tokio transport in
  `koko-client` remains the dev/CLI harness and the fake-daemon test
  path; the Exact shell uses the host socket so web and native share
  one behavior.
- Credentials: the device token lives in the platform secret store
  (`secret.keep`). Local desktop dev may read the daemon's bootstrap
  token/port files from the data dir (native hosts only); pairing
  (6-digit code -> `kyb_` token) is the shipped path and lands with
  the settings milestone. Tickets are single-use, never logged, and
  a reconnect always mints a fresh one.
- Reconnect: 500ms -> 15s jittered backoff (reference behavior),
  heartbeat `daemon.info` every 20s, resubscribe from last applied
  `seq`; `events.lagged` triggers immediate resubscribe.

## Consequences

- One transport behavior across web and native; no JS anywhere.
- The web wasm host refuses two-way sockets by name; the web target
  therefore uses the JS-target host path (same Rust source, host-run
  socket) — verified at the web milestone, not assumed.
- Frame-level unit tests run against the tokio transport + a fake
  daemon; the host-socket adapter is covered by driver tests.
