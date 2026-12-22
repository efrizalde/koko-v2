//! Composer domain logic (M4): drafts, the token engine,
//! completion ranking, pending sends, the follow-up queue,
//! target/usage models, and send-enable rules.
//!
//! The composer edits plain text; recognised tokens (`@path`,
//! `@"Title"`, `$skill`, `@image1`) become wire parts only when
//! picker-backed (or catalog-backed for skills/plugins). The
//! same token scan drives editor decorations and send-time
//! assembly, so what paints as a chip is what sends as a part.

/// Formats a UUID v7 (time-ordered) from a millisecond timestamp
/// and 10 random bytes. Client thread ids are v7 so the daemon
/// can order them like its own.
#[must_use]
pub fn uuid_v7(now_ms: u64, rand: [u8; 10]) -> String {
    let mut b = [0u8; 16];
    b[0..6].copy_from_slice(&now_ms.to_be_bytes()[2..8]);
    b[6] = 0x70 | (rand[0] & 0x0f);
    b[7] = rand[1];
    b[8] = 0x80 | (rand[2] & 0x3f);
    b[9..16].copy_from_slice(&rand[3..10]);
    format_uuid(&b)
}

/// Formats a UUID v4 from 16 random bytes (client message ids).
#[must_use]
pub fn uuid_v4(mut rand: [u8; 16]) -> String {
    rand[6] = 0x40 | (rand[6] & 0x0f);
    rand[8] = 0x80 | (rand[8] & 0x3f);
    format_uuid(&rand)
}

fn format_uuid(b: &[u8; 16]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(36);
    for (i, byte) in b.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Whether an id is the nil UUID (queued sends report it).
#[must_use]
pub fn is_nil_uuid(id: &str) -> bool {
    id.is_empty() || id == "00000000-0000-0000-0000-000000000000"
}

/// Length of `s` in UTF-16 code units (editor offsets).
#[must_use]
pub fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// Byte offset for a UTF-16 offset (clamped to a char boundary).
#[must_use]
pub fn utf16_to_byte(s: &str, utf16: usize) -> usize {
    let mut units = 0;
    for (byte, ch) in s.char_indices() {
        if units >= utf16 {
            return byte;
        }
        units += ch.len_utf16();
    }
    s.len()
}

/// UTF-16 offset for a byte offset (clamped to a char boundary).
#[must_use]
pub fn byte_to_utf16(s: &str, byte: usize) -> usize {
    let mut units = 0;
    for (b, ch) in s.char_indices() {
        if b >= byte {
            return units;
        }
        units += ch.len_utf16();
    }
    units
}

/// Longest quote selection a chip keeps (chars).
pub const MAX_QUOTE_CHARS: usize = 4000;
/// Quote chips one draft may hold.
pub const MAX_QUOTES: usize = 8;
/// Attachment budget per message (client-enforced).
pub const MAX_ATTACHMENTS: usize = 20;
/// Attachment byte budget per message (client-enforced).
pub const MAX_ATTACHMENT_BYTES: u64 = 100 * 1024 * 1024;
/// Single-upload cap the daemon enforces.
pub const MAX_UPLOAD_BYTES: u64 = 50 * 1024 * 1024;
/// Text pastes at or above this size become attachments.
pub const LARGE_PASTE_BYTES: usize = 32 * 1024;
/// Accepted pending sends drop after this long without their event.
pub const ACCEPTED_TTL_MS: i64 = 60_000;

mod commands;
mod completion;
mod draft;
mod pending;
mod secret;
mod secret_catch;
mod stash;
mod target;
mod tokens;

pub use commands::*;
pub use completion::*;
pub use draft::*;
pub use pending::*;
pub use secret::*;
pub use secret_catch::*;
pub use stash::*;
pub use target::*;
pub use tokens::*;

#[cfg(test)]
mod tests;
