//! Wire types and codecs for the `kokod` daemon protocol.
//!
//! The daemon speaks JSON-RPC 2.0. This crate re-declares the wire format
//! in fresh Rust (the reference protocol crate is the spec; nothing is
//! copied). It performs no I/O: [`koko-client`](../koko_client/index.html)
//! owns transport, this crate owns shapes.
//!
//! Decoders treat daemon/network input as untrusted: frame sizes are
//! bounded and malformed input yields typed errors, never panics.

pub mod composer;
pub mod dock;
pub mod envelope;
pub mod error;
pub mod methods;
pub mod model;
pub mod projects; // M8 (W4)
pub mod requests;
pub mod settings;
pub mod surfaces;
pub mod transcript;
