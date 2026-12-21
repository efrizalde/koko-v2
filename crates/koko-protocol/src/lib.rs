//! Wire types and codecs for the `kokod` daemon protocol.
//!
//! The daemon speaks JSON-RPC 2.0. This crate re-declares the wire format
//! in fresh Rust (the reference protocol crate is the spec; nothing is
//! copied). It performs no I/O: [`koko-client`](../koko_client/index.html)
//! owns transport, this crate owns shapes.
//!
//! Decoders treat daemon/network input as untrusted: frame sizes are
//! bounded and malformed input yields typed errors, never panics.

/// Deserialize a plain wire-word enum whose decoded value is
/// sent back to the daemon (whole-document re-saves, draft
/// updates, params copied from a read). Padding is not part
/// of the wire word: a padded known word is that variant,
/// not `Unknown` — otherwise the re-save silently replaces
/// it with the fallback word (`" auto "` downgrading to
/// supervised, `" group "` to single, a padded scope
/// failing to serialize at all). Case stays exact, and a
/// genuinely unknown or blank word still decodes as
/// `Unknown`, like `#[serde(other)]` did.
macro_rules! trimmed_wire_enum {
    ($ty:ty { $($word:literal => $variant:ident),+ $(,)? }) => {
        impl<'de> serde::Deserialize<'de> for $ty {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                let word = <String as serde::Deserialize>::deserialize(deserializer)?;
                Ok(match word.trim() {
                    $($word => Self::$variant,)+
                    _ => Self::Unknown,
                })
            }
        }
    };
}
pub(crate) use trimmed_wire_enum;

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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::composer::PermissionMode;
    use crate::projects::{
        NoteScope, ProjectKind, RootAccess, ScheduleDelivery, ScheduleMissed,
        ScheduleSessionsOnDelete, ScheduleThreadPolicy, TaskBatchMode, TaskScope,
    };
    use crate::settings::{OlderAfter, UpdateTrack, UsageGroup};
    use crate::transcript::MediaEncoding;

    #[test]
    fn padded_resaved_wire_words_decode_as_themselves() {
        // Every plain enum that is sent back after a read:
        // padding must not turn a known word into Unknown,
        // whose re-save is the fallback word (or, for the
        // scopes, a serialization failure).
        macro_rules! padded {
            ($ty:ty, $word:literal, $variant:expr) => {{
                let padded: $ty = serde_json::from_value(json!(concat!(" ", $word, " "))).unwrap();
                assert_eq!(padded, $variant, $word);
                assert_eq!(serde_json::to_value(padded).unwrap(), json!($word));
                let unknown: $ty = serde_json::from_value(json!("future_word")).unwrap();
                assert_eq!(unknown, <$ty>::Unknown, $word);
                let blank: $ty = serde_json::from_value(json!("  ")).unwrap();
                assert_eq!(blank, <$ty>::Unknown, $word);
            }};
        }
        padded!(PermissionMode, "auto", PermissionMode::Auto);
        padded!(ProjectKind, "group", ProjectKind::Group);
        padded!(RootAccess, "read_write", RootAccess::ReadWrite);
        padded!(NoteScope, "thread", NoteScope::Thread);
        padded!(TaskScope, "project", TaskScope::Project);
        padded!(
            ScheduleThreadPolicy,
            "fresh_session",
            ScheduleThreadPolicy::FreshSession
        );
        padded!(
            ScheduleDelivery,
            "steer_or_start",
            ScheduleDelivery::SteerOrStart
        );
        padded!(ScheduleMissed, "skip", ScheduleMissed::Skip);
        padded!(
            ScheduleSessionsOnDelete,
            "delete",
            ScheduleSessionsOnDelete::Delete
        );
        padded!(TaskBatchMode, "combined", TaskBatchMode::Combined);
        padded!(UpdateTrack, "dev", UpdateTrack::Dev);
        padded!(OlderAfter, "never", OlderAfter::Never);
        padded!(UsageGroup, "day_hour", UsageGroup::DayHour);
        padded!(MediaEncoding, "data_url", MediaEncoding::DataUrl);
        // Case stays exact: only padding is forgiven.
        let cased: PermissionMode = serde_json::from_value(json!(" Auto ")).unwrap();
        assert_eq!(cased, PermissionMode::Unknown);
    }
}
