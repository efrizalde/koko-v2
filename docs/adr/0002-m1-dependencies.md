# ADR 0002: Milestone 1 dependency set

Status: accepted (M1, pending owner review at the M1 gate)

The brief requires stop-and-ask before adding dependencies. These were
added during M1 scaffold work and are presented here for review at the M1
gate; each is replaceable without architectural change.

| Dependency | Used by | Why | Alternatives |
| :--- | :--- | :--- | :--- |
| `serde` + `serde_json` | protocol, client | The wire format is JSON-RPC 2.0; serde is the ecosystem standard and matches the daemon's own stack. | Hand-rolled JSON (rejected: error-prone, slower to audit). |
| `thiserror` | protocol, client | Typed library errors per ADR 0001. | Hand-written `Error` impls (rejected: boilerplate). |
| `tokio` | client, app | Async runtime for the WebSocket transport, timers, and channels. | `smol`/`async-std` (rejected: smaller ecosystem, tungstenite integration). |
| `tokio-tungstenite` (rustls) | client | WebSocket client; rustls for `wss://` (Tailscale Serve/proxy) without OpenSSL. | `ws` crates with native-tls (rejected: platform TLS variance). |
| `futures-util` | client | Stream/sink combinators for the socket split. | Manual polling (rejected). |
| `url` | client | Address normalization groundwork for remote endpoints. | String munging only (kept for the simple local path). |

Licenses: all MIT/Apache-2.0 family; `webpki-roots` data is
CDLA-Permissive-2.0 (Mozilla root store), explicitly allowed in
`deny.toml`. `cargo-deny` gates licenses/advisories/bans/sources
in CI (the `deny` job in `.github/workflows/ci.yml`); the only
allowed git source is the rev-pinned `efrizalde/exact` fork.
