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
    /// Endpoint/credential discovery failed.
    #[error("discovery failed: {0}")]
    Discovery(String),
    /// A call exceeded its deadline.
    #[error("call timed out: {0}")]
    Timeout(String),
    /// The daemon speaks a different protocol version (fatal).
    #[error("protocol version mismatch: expected {expected}, daemon reports {got}")]
    ProtocolVersion {
        /// Version this client speaks.
        expected: u32,
        /// Version the daemon reported.
        got: u32,
    },
    /// Wire-level protocol failure.
    #[error(transparent)]
    Protocol(#[from] koko_protocol::error::ProtocolError),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_names_the_failure() {
        let cases: Vec<(ClientError, &str)> = vec![
            (
                ClientError::Unreachable {
                    endpoint: "ws://127.0.0.1:4173/ws".into(),
                    source: std::io::Error::from(std::io::ErrorKind::ConnectionRefused),
                },
                "daemon unreachable at ws://127.0.0.1:4173/ws:",
            ),
            (
                ClientError::AuthFailed("bad token".into()),
                "authentication failed: bad token",
            ),
            (
                ClientError::Rpc {
                    code: -32000,
                    message: "nope".into(),
                },
                "rpc error -32000: nope",
            ),
            (ClientError::ConnectionLost, "connection lost"),
            (
                ClientError::Discovery("no daemon.token".into()),
                "discovery failed: no daemon.token",
            ),
            (
                ClientError::Timeout("threads.list".into()),
                "call timed out: threads.list",
            ),
            (
                ClientError::ProtocolVersion {
                    expected: 1,
                    got: 2,
                },
                "protocol version mismatch: expected 1, daemon reports 2",
            ),
        ];
        for (err, prefix) in cases {
            assert!(err.to_string().starts_with(prefix), "{err}");
        }
    }

    #[test]
    fn protocol_error_passes_through_transparently() {
        let err = ClientError::from(koko_protocol::error::ProtocolError::FrameTooLarge {
            size: 20,
            max: 16,
        });
        assert_eq!(err.to_string(), "frame too large: 20 bytes (max 16)");
        // Transparent: source forwards to the inner error's
        // source (none for a frame-size failure).
        assert!(std::error::Error::source(&err).is_none());
    }

    #[test]
    fn error_sources_only_where_an_inner_error_exists() {
        use std::error::Error as _;
        // Unreachable wraps the I/O failure as its source, so
        // callers walking the chain reach the OS error.
        let err = ClientError::Unreachable {
            endpoint: "ws://127.0.0.1:4173/ws".into(),
            source: std::io::Error::from(std::io::ErrorKind::ConnectionRefused),
        };
        let source = err.source().expect("io source");
        assert_eq!(
            source
                .downcast_ref::<std::io::Error>()
                .map(std::io::Error::kind),
            Some(std::io::ErrorKind::ConnectionRefused)
        );
        // Message-only variants have no inner error to expose.
        for err in [
            ClientError::AuthFailed("bad token".into()),
            ClientError::Rpc {
                code: -32000,
                message: "nope".into(),
            },
            ClientError::ConnectionLost,
            ClientError::Discovery("none".into()),
            ClientError::Timeout("threads.list".into()),
            ClientError::ProtocolVersion {
                expected: 1,
                got: 2,
            },
        ] {
            assert!(err.source().is_none(), "{err}");
        }
        // A malformed-frame protocol error forwards the serde
        // error as its source through the transparent variant.
        let serde_err = serde_json::from_str::<serde_json::Value>("{nope").unwrap_err();
        let err = ClientError::from(koko_protocol::error::ProtocolError::from(serde_err));
        assert!(err.to_string().starts_with("malformed frame: "));
        assert!(err.source().is_some());
    }
}
