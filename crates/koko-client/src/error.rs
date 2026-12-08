//! Client-layer errors.

/// Errors surfaced by the daemon client.
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    /// The daemon could not be reached at the configured endpoint.
    #[error("daemon unreachable at {endpoint}: {source}")]
    Unreachable {
        /// Endpoint that failed.
        endpoint: String,
        /// Underlying I/O error.
        source: std::io::Error,
    },
    /// The daemon rejected the session credentials (pairing required).
    #[error("authentication failed: {0}")]
    AuthFailed(String),
    /// The daemon returned a JSON-RPC error for a request.
    #[error("rpc error {code}: {message}")]
    Rpc {
        /// JSON-RPC error code.
        code: i64,
        /// Error message.
        message: String,
    },
    /// The connection dropped while requests were in flight.
    #[error("connection lost")]
    ConnectionLost,
    /// Wire-level protocol failure.
    #[error(transparent)]
    Protocol(#[from] koko_protocol::error::ProtocolError),
}
