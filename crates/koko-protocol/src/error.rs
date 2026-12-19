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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_size_accepts_empty_and_exactly_max() {
        assert!(check_frame_size(&[]).is_ok());
        assert!(check_frame_size(b"{}").is_ok());
        let at_max = vec![b'x'; MAX_FRAME_BYTES];
        assert!(check_frame_size(&at_max).is_ok());
    }

    #[test]
    fn frame_size_rejects_one_byte_over_max() {
        let over = vec![b'x'; MAX_FRAME_BYTES + 1];
        let err = check_frame_size(&over).unwrap_err();
        assert!(matches!(
            err,
            ProtocolError::FrameTooLarge { size, max }
                if size == MAX_FRAME_BYTES + 1 && max == MAX_FRAME_BYTES
        ));
        assert_eq!(
            err.to_string(),
            format!(
                "frame too large: {} bytes (max {MAX_FRAME_BYTES})",
                MAX_FRAME_BYTES + 1
            )
        );
    }

    #[test]
    fn malformed_wraps_serde_error_with_prefix() {
        let serde_err = serde_json::from_str::<serde_json::Value>("{nope").unwrap_err();
        let err = ProtocolError::from(serde_err);
        assert!(matches!(err, ProtocolError::Malformed(_)));
        assert!(err.to_string().starts_with("malformed frame: "));
    }
}
