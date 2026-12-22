//! Client for the `kokod` daemon: transport, pairing, reconnect, offline
//! queue, and event streaming.
//!
//! This crate is UI-free. [`koko-core`](../koko_core/index.html) consumes
//! its event stream and issues commands through it; the app shell never
//! touches a socket directly.
//!
//! M1 scope: connect to a local daemon, authenticate a paired session,
//! issue requests, and stream notifications with reconnect. Pairing UX,
//! multi-machine fan-out, and the persistent offline outbox land with the
//! milestones that surface them.

pub mod backoff;
pub mod connection;
pub mod discovery;
pub mod dock;
pub mod error;
pub mod link;
#[cfg(feature = "transport")]
pub mod session;
#[cfg(feature = "transport")]
pub mod transport;
