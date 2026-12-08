//! Protocol-layer errors.

/// Errors from encoding/decoding wire frames.
#[derive(Debug, thiserror::Error)]
pub enum ProtocolError {
    /// A frame exceeded the maximum accepted size.
    #[error("frame too large: {size} bytes (max {max})")]
    FrameTooLarge {
        /// Observed frame size.
        size: usize,
        /// Configured maximum.
        max: usize,
    },
    /// A frame was not valid JSON or did not match the expected shape.
    #[error("malformed frame: {0}")]
    Malformed(#[from] serde_json::Error),
}

/// Maximum accepted inbound frame size (16 MiB). Attachments travel over
/// HTTP asset endpoints, not the RPC socket, so RPC frames stay small.
pub const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

/// Checks a raw frame against [`MAX_FRAME_BYTES`] before decoding.
///
/// # Errors
/// Returns [`ProtocolError::FrameTooLarge`] when the frame exceeds the cap.
pub fn check_frame_size(frame: &[u8]) -> Result<(), ProtocolError> {
    if frame.len() > MAX_FRAME_BYTES {
        return Err(ProtocolError::FrameTooLarge {
            size: frame.len(),
            max: MAX_FRAME_BYTES,
        });
    }
    Ok(())
}
