//! Wire types and codecs for the `kokod` daemon protocol.
//!
//! The daemon speaks JSON-RPC 2.0. This crate re-declares the wire format
//! in fresh Rust (the reference protocol crate is the spec; nothing is
//! copied). It performs no I/O: [`koko-client`](../koko_client/index.html)
//! owns transport, this crate owns shapes.
//!
//! Decoders treat daemon/network input as untrusted: frame sizes are
//! bounded and malformed input yields typed errors, never panics.

/// Deserialize a plain wire-word enum. Padding is not part
/// of the wire word: a padded known word is that variant,
/// not the fallback — otherwise a value sent back to the
/// daemon is silently replaced with the fallback word
/// (`" auto "` downgrading to supervised, `" group "` to
/// single, a padded scope failing to serialize at all),
/// and a display-only word reads as unknown (`" running "`
/// thread status, `" question "` request kind). Case stays
/// exact, and a genuinely unknown or blank word still
/// decodes as the fallback, like `#[serde(other)]` did;
/// the `strict` form has no fallback and still refuses.
macro_rules! trimmed_wire_enum {
    ($ty:ty { $($word:literal => $variant:ident),+ $(,)? }) => {
        crate::trimmed_wire_enum!($ty, Unknown { $($word => $variant),+ });
    };
    ($ty:ty, $fallback:ident { $($word:literal => $variant:ident),+ $(,)? }) => {
        impl<'de> serde::Deserialize<'de> for $ty {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                let word = <String as serde::Deserialize>::deserialize(deserializer)?;
                Ok(match word.trim() {
                    $($word => Self::$variant,)+
                    _ => Self::$fallback,
                })
            }
        }
    };
    // No fallback variant: a padded known word decodes, an
    // unknown or blank word still refuses, as the derive did.
    (strict $ty:ty { $($word:literal => $variant:ident),+ $(,)? }) => {
        impl<'de> serde::Deserialize<'de> for $ty {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                let word = <String as serde::Deserialize>::deserialize(deserializer)?;
                match word.trim() {
                    $($word => Ok(Self::$variant),)+
                    other => Err(serde::de::Error::unknown_variant(
                        other,
                        &[$($word),+],
                    )),
                }
            }
        }
    };
}
pub(crate) use trimmed_wire_enum;

/// Decode an internally tagged enum (`{"kind": " daily ", ..}`)
/// forgiving padding around the tag word, like
/// [`trimmed_wire_enum`] does for plain words: a padded known
/// tag is that variant, not `Unknown` (whose payload was
/// dropped and which cannot be sent back). When `known` is
/// given, an unknown or blank string tag returns `Ok(None)`
/// for the caller to map to its `Unknown` variant, like
/// `#[serde(other)]` did; a missing or non-string tag still
/// refuses through the shadow `W` decode. With `known` absent
/// (strict enums) every tag goes through `W`, so unknown tags
/// still refuse.
pub(crate) fn decode_trimmed_tagged<'de, D, W>(
    deserializer: D,
    tag: &str,
    known: Option<&[&str]>,
) -> Result<Option<W>, D::Error>
where
    D: serde::Deserializer<'de>,
    W: serde::de::DeserializeOwned,
{
    let mut value = <serde_json::Value as serde::Deserialize>::deserialize(deserializer)?;
    if let Some(object) = value.as_object_mut()
        && let Some(serde_json::Value::String(word)) = object.get_mut(tag)
    {
        let trimmed = word.trim().to_string();
        if known.is_some_and(|words| !words.contains(&trimmed.as_str())) {
            return Ok(None);
        }
        *word = trimmed;
    }
    W::deserialize(value)
        .map(Some)
        .map_err(serde::de::Error::custom)
}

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
    #[test]
    fn padded_remaining_wire_words_decode_as_themselves() {
        // The rest of the plain wire-word enums: padding must
        // not turn a known word into Unknown/Other (a padded
        // " question " request kind reading as unknown, a
        // padded " needs_review " task status losing its
        // board column, a padded " running " thread status
        // reading as not running), nor hard-fail the one
        // strict enum (PR actions).
        use crate::composer::{AccountStatus as ComposerAccountStatus, SkillScope};
        use crate::dock::{FileEntryKind, PrActionKind, PreviewProbeError, TerminalActivityKind};
        use crate::model::ThreadStatus;
        use crate::projects::{
            FederationSkipReason, MemberStatus, NoteCategory, ProjectNoteRole, RootProblemKind,
            ScheduleRunOutcome, ScheduleRunTrigger, TaskRunState, TaskStatus, ThreadFindPart,
            ThreadFindRole,
        };
        use crate::requests::{PendingRequestKind, RequestKind, RequestPhase};
        use crate::settings::{AccountStatus, LimitsSource, LimitsStale};
        use crate::transcript::{NoticeLevel, StopReason};

        macro_rules! padded {
            ($ty:ty, $word:literal, $variant:expr) => {{
                let padded: $ty = serde_json::from_value(json!(concat!(" ", $word, " "))).unwrap();
                assert_eq!(padded, $variant, $word);
                let unknown: $ty = serde_json::from_value(json!("future_word")).unwrap();
                assert_eq!(unknown, <$ty>::Unknown, $word);
                let blank: $ty = serde_json::from_value(json!("  ")).unwrap();
                assert_eq!(blank, <$ty>::Unknown, $word);
            }};
        }
        macro_rules! padded_other {
            ($ty:ty, $word:literal, $variant:expr) => {{
                let padded: $ty = serde_json::from_value(json!(concat!(" ", $word, " "))).unwrap();
                assert_eq!(padded, $variant, $word);
                let unknown: $ty = serde_json::from_value(json!("future_word")).unwrap();
                assert_eq!(unknown, <$ty>::Other, $word);
                let blank: $ty = serde_json::from_value(json!("  ")).unwrap();
                assert_eq!(blank, <$ty>::Other, $word);
            }};
        }
        padded!(
            ComposerAccountStatus,
            "needs_sign_in",
            ComposerAccountStatus::NeedsSignIn
        );
        padded_other!(SkillScope, "plugin", SkillScope::Plugin);
        padded_other!(FileEntryKind, "directory", FileEntryKind::Directory);
        padded_other!(
            PreviewProbeError,
            "connection_refused",
            PreviewProbeError::ConnectionRefused
        );
        padded_other!(
            TerminalActivityKind,
            "command_finished",
            TerminalActivityKind::CommandFinished
        );
        padded!(
            ThreadStatus,
            "awaiting-approval",
            ThreadStatus::AwaitingApproval
        );
        padded!(MemberStatus, "not_git", MemberStatus::NotGit);
        padded!(
            RootProblemKind,
            "contains_main",
            RootProblemKind::ContainsMain
        );
        padded!(
            FederationSkipReason,
            "timed_out",
            FederationSkipReason::TimedOut
        );
        padded!(ProjectNoteRole, "brief", ProjectNoteRole::Brief);
        padded!(NoteCategory, "gotcha", NoteCategory::Gotcha);
        padded!(ThreadFindRole, "assistant", ThreadFindRole::Assistant);
        padded!(ThreadFindPart, "tool_output", ThreadFindPart::ToolOutput);
        padded!(ScheduleRunTrigger, "catch_up", ScheduleRunTrigger::CatchUp);
        padded!(
            ScheduleRunOutcome,
            "succeeded",
            ScheduleRunOutcome::Succeeded
        );
        padded!(TaskStatus, "needs_review", TaskStatus::NeedsReview);
        padded!(TaskRunState, "interrupted", TaskRunState::Interrupted);
        padded!(PendingRequestKind, "question", PendingRequestKind::Question);
        padded!(RequestKind, "terminal", RequestKind::Terminal);
        padded!(RequestPhase, "paste_code", RequestPhase::PasteCode);
        padded!(LimitsSource, "quota_source", LimitsSource::QuotaSource);
        padded!(LimitsStale, "from_last_run", LimitsStale::FromLastRun);
        padded!(AccountStatus, "signed_in", AccountStatus::SignedIn);
        padded!(StopReason, "max_turns", StopReason::MaxTurns);
        padded!(NoticeLevel, "warning", NoticeLevel::Warning);
        // The strict enum: padded known decodes, unknown and
        // blank still refuse instead of inventing an action.
        let action: PrActionKind = serde_json::from_value(json!(" enable_auto_merge ")).unwrap();
        assert_eq!(action, PrActionKind::EnableAutoMerge);
        assert!(serde_json::from_value::<PrActionKind>(json!("future_word")).is_err());
        assert!(serde_json::from_value::<PrActionKind>(json!("  ")).is_err());
    }

    #[test]
    fn padded_tagged_wire_words_decode_as_themselves() {
        // Tagged enums: a padded tag is that variant, not
        // Unknown — Unknown timing/machine/content/decision
        // values cannot be sent back at all, so a padded
        // " daily " schedule or " text " part broke the
        // whole draft/queue re-save. Unknown or blank tags
        // still decode as Unknown; the two strict tagged
        // enums still refuse unknown tags.
        use crate::dock::PreviewTargetInfo;
        use crate::projects::{ScheduleMachine, ScheduleTiming};
        use crate::surfaces::DiffSource;
        use crate::transcript::{ApprovalDecision, ContentPart, EventOrigin};

        let timing: ScheduleTiming =
            serde_json::from_value(json!({"kind": " daily ", "time": "09:00"})).unwrap();
        assert_eq!(
            timing,
            ScheduleTiming::Daily {
                time: "09:00".to_string()
            }
        );
        assert_eq!(
            serde_json::to_value(&timing).unwrap(),
            json!({"kind": "daily", "time": "09:00"})
        );
        let machine: ScheduleMachine =
            serde_json::from_value(json!({"kind": " fixed ", "machine_id": "m1", "name": "box"}))
                .unwrap();
        assert_eq!(
            machine,
            ScheduleMachine::Fixed {
                machine_id: "m1".to_string(),
                name: "box".to_string()
            }
        );
        let part: ContentPart =
            serde_json::from_value(json!({"type": " text ", "text": "hi"})).unwrap();
        assert!(matches!(part, ContentPart::Text { ref text } if text == "hi"));
        assert_eq!(
            serde_json::to_value(&part).unwrap(),
            json!({"type": "text", "text": "hi"})
        );
        let decision: ApprovalDecision =
            serde_json::from_value(json!({"decision": " allow_once "})).unwrap();
        assert_eq!(decision, ApprovalDecision::AllowOnce);
        let origin: EventOrigin = serde_json::from_value(json!({"kind": " root "})).unwrap();
        assert_eq!(origin, EventOrigin::Root);
        assert!(origin.is_root());

        // Unknown/blank/cased tags keep the old meaning.
        let timing: ScheduleTiming =
            serde_json::from_value(json!({"kind": "future", "time": "09:00"})).unwrap();
        assert_eq!(timing, ScheduleTiming::Unknown);
        let timing: ScheduleTiming = serde_json::from_value(json!({"kind": "  "})).unwrap();
        assert_eq!(timing, ScheduleTiming::Unknown);
        let part: ContentPart =
            serde_json::from_value(json!({"type": " Text ", "text": "hi"})).unwrap();
        assert!(matches!(part, ContentPart::Unknown));
        // Missing or non-string tags still refuse.
        assert!(serde_json::from_value::<ScheduleTiming>(json!({"time": "09:00"})).is_err());
        assert!(serde_json::from_value::<ScheduleTiming>(json!({"kind": 7})).is_err());

        let target: PreviewTargetInfo =
            serde_json::from_value(json!({"kind": " server ", "url": "http://x", "port": 8080}))
                .unwrap();
        assert_eq!(
            target,
            PreviewTargetInfo::Server {
                url: "http://x".to_string(),
                port: 8080
            }
        );
        assert!(serde_json::from_value::<PreviewTargetInfo>(json!({"kind": "future"})).is_err());
        let source: DiffSource =
            serde_json::from_value(json!({"kind": " turn ", "turn_id": "t1"})).unwrap();
        assert_eq!(
            source,
            DiffSource::Turn {
                turn_id: "t1".to_string()
            }
        );
        assert!(serde_json::from_value::<DiffSource>(json!({"kind": "  "})).is_err());
    }
}
