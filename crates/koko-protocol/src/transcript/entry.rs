use super::{
    ApprovalDecision, ApprovalRequest, EventOrigin, HtmlVisual, MediaRef, NoticeLevel,
    PullRequestLink, RuntimeTask, StopReason, ToolCall, Usage, UserMessage,
};
use crate::model::{Problem, ProviderInstance};
use serde::Deserialize;
use serde_json::Value;

/// One projected transcript row. See the module docs for the
/// tolerant-decode contract.
#[derive(Debug, Clone)]
pub enum TranscriptEntry {
    /// A user prompt.
    User {
        /// Message id.
        id: String,
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// The prompt.
        message: UserMessage,
        /// Timestamp.
        at: String,
    },
    /// One segment of an assistant message.
    Assistant {
        /// Message id; `(id, segment)` is the stable key.
        id: String,
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// Producer.
        origin: EventOrigin,
        /// Segment index within the message.
        segment: u32,
        /// Raw Markdown text.
        text: String,
        /// Reasoning text, when present.
        thinking: Option<String>,
        /// Reasoning closed before completion.
        thinking_complete: bool,
        /// Message finished.
        complete: bool,
        /// Timestamp.
        at: String,
    },
    /// A tool invocation and its result.
    ToolCall {
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// Producer.
        origin: EventOrigin,
        /// The call.
        call: ToolCall,
        /// Settled output (absent while running or omitted).
        output: Option<Value>,
        /// Settled output exists but was not inlined.
        output_omitted: bool,
        /// Settled stream exists but was not inlined.
        stream_omitted: bool,
        /// The call failed.
        is_error: bool,
        /// The call finished.
        complete: bool,
        /// Timestamp.
        at: String,
        /// Attached MCP app (raw).
        mcp_app: Option<Value>,
    },
    /// An agent-produced image.
    Image {
        /// Image id.
        id: String,
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// Producer.
        origin: EventOrigin,
        /// URL/path/data source (empty when `media` is set).
        source: String,
        /// Stored media reference.
        media: Option<MediaRef>,
        /// Timestamp.
        at: String,
    },
    /// A permission/question card and its outcome.
    Approval {
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// The request.
        approval: ApprovalRequest,
        /// The decision, once answered.
        decision: Option<ApprovalDecision>,
        /// Answered by permission mode without a human.
        auto: bool,
    },
    /// Turn settlement record.
    TurnSummary {
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// Why the turn stopped.
        stop_reason: StopReason,
        /// Token usage.
        usage: Usage,
        /// Cost in USD, when known.
        cost_usd: Option<f64>,
        /// Turn duration.
        duration_ms: u64,
        /// The message that is the final answer.
        terminal_message_id: Option<String>,
        /// Failure text, when failed.
        error: Option<String>,
        /// Classified failure cause.
        problem: Option<Problem>,
        /// Timestamp.
        at: String,
    },
    /// A background task row, updated in place.
    RuntimeTask {
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// The task snapshot.
        task: RuntimeTask,
        /// Timestamp.
        at: String,
    },
    /// A provider/daemon notice.
    Notice {
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// Severity.
        level: NoticeLevel,
        /// Notice text.
        text: String,
        /// Structured payload.
        data: Option<Value>,
        /// Classified cause for error notices.
        problem: Option<Problem>,
        /// Timestamp.
        at: String,
    },
    /// An HTML visual.
    Visual {
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// The visual.
        visual: HtmlVisual,
        /// Answer record (raw).
        answer: Option<Value>,
        /// Timestamp.
        at: String,
    },
    /// A browser-open request.
    BrowserOpen {
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// Request (raw).
        request: Value,
        /// Resolution (raw).
        resolution: Option<Value>,
        /// Timestamp.
        at: String,
    },
    /// Workspace reverted to before a turn.
    Reverted {
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// Commit reverted to.
        commit: String,
        /// Timestamp.
        at: String,
    },
    /// A checkout outside the thread's repo changed.
    OutsideRepoChanged {
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// Changed repos (raw).
        repos: Vec<Value>,
        /// Timestamp.
        at: String,
    },
    /// A pull request was linked.
    PullRequestLinked {
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// The link.
        link: PullRequestLink,
        /// Timestamp.
        at: String,
    },
    /// Context rotation marker.
    Rotation {
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// Rotation id.
        rotation_id: String,
        /// Reason (`budget`/`idle`/`manual`/`harness_switch`).
        reason: String,
        /// Handoff still being written.
        pending: bool,
        /// Tokens used at rotation.
        used_tokens: u64,
        /// Window size, when known.
        window_tokens: Option<u64>,
        /// Timestamp.
        at: String,
    },
    /// A fresh provider session began here.
    SessionCleared {
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// Timestamp.
        at: String,
    },
    /// Provider/model changed before the next turn.
    SettingsChanged {
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// New provider.
        provider: ProviderInstance,
        /// New model.
        model: Option<String>,
        /// New effort.
        effort: Option<String>,
        /// Previous model.
        previous_model: Option<String>,
        /// Previous effort.
        previous_effort: Option<String>,
        /// Timestamp.
        at: String,
    },
    /// Conversation carried over from a moved thread.
    History {
        /// Owning turn.
        turn_id: String,
        /// First-visible seq.
        seq: i64,
        /// Source machine name.
        from_machine_name: String,
        /// Source thread title.
        from_title: String,
        /// Carried items (raw).
        items: Vec<Value>,
        /// Items omitted.
        omitted: u32,
        /// Timestamp.
        at: String,
    },
    /// Entry role this client does not know.
    Unknown {
        /// The raw entry JSON.
        raw: Value,
    },
}

impl TranscriptEntry {
    /// First-visible seq (0 for unknown entries without one).
    #[must_use]
    pub fn seq(&self) -> i64 {
        match self {
            Self::User { seq, .. }
            | Self::Assistant { seq, .. }
            | Self::ToolCall { seq, .. }
            | Self::Image { seq, .. }
            | Self::Approval { seq, .. }
            | Self::TurnSummary { seq, .. }
            | Self::RuntimeTask { seq, .. }
            | Self::Notice { seq, .. }
            | Self::Visual { seq, .. }
            | Self::BrowserOpen { seq, .. }
            | Self::Reverted { seq, .. }
            | Self::OutsideRepoChanged { seq, .. }
            | Self::PullRequestLinked { seq, .. }
            | Self::Rotation { seq, .. }
            | Self::SessionCleared { seq, .. }
            | Self::SettingsChanged { seq, .. }
            | Self::History { seq, .. } => *seq,
            Self::Unknown { raw } => get_i64(raw, "seq"),
        }
    }

    /// Owning turn id (empty for unknown entries without one).
    #[must_use]
    pub fn turn_id(&self) -> &str {
        match self {
            Self::User { turn_id, .. }
            | Self::Assistant { turn_id, .. }
            | Self::ToolCall { turn_id, .. }
            | Self::Image { turn_id, .. }
            | Self::Approval { turn_id, .. }
            | Self::TurnSummary { turn_id, .. }
            | Self::RuntimeTask { turn_id, .. }
            | Self::Notice { turn_id, .. }
            | Self::Visual { turn_id, .. }
            | Self::BrowserOpen { turn_id, .. }
            | Self::Reverted { turn_id, .. }
            | Self::OutsideRepoChanged { turn_id, .. }
            | Self::PullRequestLinked { turn_id, .. }
            | Self::Rotation { turn_id, .. }
            | Self::SessionCleared { turn_id, .. }
            | Self::SettingsChanged { turn_id, .. }
            | Self::History { turn_id, .. } => turn_id,
            Self::Unknown { raw } => raw
                .get("turn_id")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        }
    }
}

pub(super) fn get_str(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

pub(super) fn get_i64(v: &Value, key: &str) -> i64 {
    // A seq past i64::MAX arrives as a u64 JSON number;
    // `as_i64` alone would read it as absent (0, the oldest
    // possible seq) instead of the newest.
    match v.get(key) {
        Some(value) => value
            .as_i64()
            .or_else(|| value.as_u64().map(|n| i64::try_from(n).unwrap_or(i64::MAX)))
            .unwrap_or(0),
        None => 0,
    }
}

/// Unsigned count/duration field: the full u64 range is
/// legitimate here, so decode through `as_u64` (negative or
/// mistyped values read as 0).
pub(super) fn get_u64(v: &Value, key: &str) -> u64 {
    v.get(key).and_then(Value::as_u64).unwrap_or(0)
}

/// Optional unsigned field; negative/mistyped reads as absent.
pub(super) fn get_opt_u64(v: &Value, key: &str) -> Option<u64> {
    v.get(key).and_then(Value::as_u64)
}

pub(super) fn get_bool(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(false)
}

pub(super) fn get_opt_str(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_string)
}

pub(super) fn decode<T: serde::de::DeserializeOwned + Default>(v: &Value, key: &str) -> T {
    v.get(key)
        .and_then(|x| T::deserialize(x).ok())
        .unwrap_or_default()
}

pub(super) fn decode_opt<T: serde::de::DeserializeOwned>(v: &Value, key: &str) -> Option<T> {
    v.get(key).and_then(|x| T::deserialize(x).ok())
}

impl<'de> Deserialize<'de> for TranscriptEntry {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let v = Value::deserialize(deserializer)?;
        Ok(decode_entry(&v))
    }
}

/// Decode one entry from its JSON object, tolerantly.
#[must_use]
pub fn decode_entry(v: &Value) -> TranscriptEntry {
    let turn_id = get_str(v, "turn_id");
    let seq = get_i64(v, "seq");
    let at = get_str(v, "at");
    // Padding is not part of the role word: a padded role
    // is that row, not an invisible unknown. Case stays
    // exact, like every other wire spelling.
    match v
        .get("role")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
    {
        "visual"
        | "browser_open"
        | "reverted"
        | "outside_repo_changed"
        | "pull_request_linked"
        | "rotation"
        | "session_cleared"
        | "settings_changed"
        | "history" => decode_marker_entry(v, turn_id, seq, at),
        "user" => TranscriptEntry::User {
            id: get_str(v, "id"),
            turn_id,
            seq,
            message: decode(v, "message"),
            at,
        },
        "assistant" => TranscriptEntry::Assistant {
            id: get_str(v, "id"),
            turn_id,
            seq,
            origin: decode(v, "origin"),
            segment: u32::try_from(get_i64(v, "segment")).unwrap_or(0),
            text: get_str(v, "text"),
            thinking: get_opt_str(v, "thinking"),
            thinking_complete: get_bool(v, "thinking_complete"),
            complete: get_bool(v, "complete"),
            at,
        },
        "tool_call" => TranscriptEntry::ToolCall {
            turn_id,
            seq,
            origin: decode(v, "origin"),
            call: decode(v, "call"),
            output: v.get("output").cloned(),
            output_omitted: get_bool(v, "output_omitted"),
            stream_omitted: get_bool(v, "stream_omitted"),
            is_error: get_bool(v, "is_error"),
            complete: get_bool(v, "complete"),
            at,
            mcp_app: v.get("mcp_app").cloned(),
        },
        "image" => TranscriptEntry::Image {
            id: get_str(v, "id"),
            turn_id,
            seq,
            origin: decode(v, "origin"),
            source: get_str(v, "source"),
            media: decode_opt(v, "media"),
            at,
        },
        "approval" => TranscriptEntry::Approval {
            turn_id,
            seq,
            approval: decode(v, "approval"),
            decision: decode_opt(v, "decision"),
            auto: get_bool(v, "auto"),
        },
        "turn_summary" => TranscriptEntry::TurnSummary {
            turn_id,
            seq,
            stop_reason: decode(v, "stop_reason"),
            usage: decode(v, "usage"),
            cost_usd: v.get("cost_usd").and_then(Value::as_f64),
            duration_ms: get_u64(v, "duration_ms"),
            terminal_message_id: get_opt_str(v, "terminal_message_id"),
            error: get_opt_str(v, "error"),
            problem: decode_opt(v, "problem"),
            at,
        },
        "runtime_task" => TranscriptEntry::RuntimeTask {
            turn_id,
            seq,
            task: decode(v, "task"),
            at,
        },
        "notice" => TranscriptEntry::Notice {
            turn_id,
            seq,
            level: decode(v, "level"),
            text: get_str(v, "text"),
            data: v.get("data").filter(|x| !x.is_null()).cloned(),
            problem: decode_opt(v, "problem"),
            at,
        },
        _ => TranscriptEntry::Unknown { raw: v.clone() },
    }
}

/// Decodes the marker-family entries (visuals, dividers, links).
fn decode_marker_entry(v: &Value, turn_id: String, seq: i64, at: String) -> TranscriptEntry {
    match v
        .get("role")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
    {
        "visual" => TranscriptEntry::Visual {
            turn_id,
            seq,
            visual: decode(v, "visual"),
            answer: v.get("answer").cloned(),
            at,
        },
        "browser_open" => TranscriptEntry::BrowserOpen {
            turn_id,
            seq,
            request: v.get("request").cloned().unwrap_or(Value::Null),
            resolution: v.get("resolution").cloned(),
            at,
        },
        "reverted" => TranscriptEntry::Reverted {
            turn_id,
            seq,
            commit: get_str(v, "commit"),
            at,
        },
        "outside_repo_changed" => TranscriptEntry::OutsideRepoChanged {
            turn_id,
            seq,
            repos: v
                .get("repos")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
            at,
        },
        "pull_request_linked" => TranscriptEntry::PullRequestLinked {
            turn_id,
            seq,
            link: decode(v, "link"),
            at,
        },
        "rotation" => TranscriptEntry::Rotation {
            turn_id,
            seq,
            rotation_id: get_str(v, "rotation_id"),
            reason: get_str(v, "reason"),
            pending: get_bool(v, "pending"),
            used_tokens: get_u64(v, "used_tokens"),
            window_tokens: get_opt_u64(v, "window_tokens"),
            at,
        },
        "session_cleared" => TranscriptEntry::SessionCleared { turn_id, seq, at },
        "settings_changed" => TranscriptEntry::SettingsChanged {
            turn_id,
            seq,
            provider: decode(v, "provider"),
            model: get_opt_str(v, "model"),
            effort: get_opt_str(v, "effort"),
            previous_model: get_opt_str(v, "previous_model"),
            previous_effort: get_opt_str(v, "previous_effort"),
            at,
        },
        "history" => TranscriptEntry::History {
            turn_id,
            seq,
            from_machine_name: get_str(v, "from_machine_name"),
            from_title: get_str(v, "from_title"),
            items: v
                .get("items")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
            omitted: u32::try_from(get_i64(v, "omitted")).unwrap_or(0),
            at,
        },
        _ => TranscriptEntry::Unknown { raw: v.clone() },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn unknown_role_preserves_raw_identity() {
        let e = decode_entry(&json!({"role": "future", "seq": -3, "turn_id": "t9"}));
        assert!(matches!(e, TranscriptEntry::Unknown { .. }));
        assert_eq!(e.seq(), -3);
        assert_eq!(e.turn_id(), "t9");
        // Non-object / mistyped identity reads as empty, not panic.
        for v in [json!(null), json!("user"), json!({"role": "x", "seq": "9"})] {
            let e = decode_entry(&v);
            assert_eq!(e.seq(), 0, "{v}");
            assert_eq!(e.turn_id(), "", "{v}");
        }
    }

    #[test]
    fn padded_role_decodes_as_that_row() {
        // Padding is not part of the role word; the row must
        // not vanish into Unknown. Marker roles included.
        assert!(matches!(
            decode_entry(&json!({"role": " user ", "seq": 1})),
            TranscriptEntry::User { .. }
        ));
        assert!(matches!(
            decode_entry(&json!({"role": "\tsession_cleared\n", "seq": 2})),
            TranscriptEntry::SessionCleared { .. }
        ));
        // Case is still an exact wire spelling.
        assert!(matches!(
            decode_entry(&json!({"role": " User ", "seq": 3})),
            TranscriptEntry::Unknown { .. }
        ));
    }

    #[test]
    fn negative_counts_clamp_to_zero() {
        match decode_entry(&json!({
            "role": "assistant", "segment": -1, "text": "hi", "complete": "yes"
        })) {
            TranscriptEntry::Assistant {
                segment, complete, ..
            } => {
                assert_eq!(segment, 0);
                assert!(!complete);
            }
            other => panic!("{other:?}"),
        }
        match decode_entry(&json!({"role": "turn_summary", "duration_ms": -100})) {
            TranscriptEntry::TurnSummary { duration_ms, .. } => assert_eq!(duration_ms, 0),
            other => panic!("{other:?}"),
        }
        match decode_entry(&json!({"role": "history", "omitted": -2, "items": "nope"})) {
            TranscriptEntry::History { omitted, items, .. } => {
                assert_eq!(omitted, 0);
                assert_eq!(items, [] as [serde_json::Value; 0]);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn rotation_window_tokens_reject_negative() {
        for (window, expected) in [(json!(-1), None), (json!(0), Some(0)), (json!("x"), None)] {
            match decode_entry(&json!({
                "role": "rotation", "used_tokens": -5, "window_tokens": window
            })) {
                TranscriptEntry::Rotation {
                    used_tokens,
                    window_tokens,
                    ..
                } => {
                    assert_eq!(used_tokens, 0);
                    assert_eq!(window_tokens, expected);
                }
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn sparse_entries_default_every_field() {
        match decode_entry(&json!({"role": "tool_call"})) {
            TranscriptEntry::ToolCall {
                output,
                mcp_app,
                complete,
                ..
            } => {
                assert_eq!(output, None);
                assert_eq!(mcp_app, None);
                assert!(!complete);
            }
            other => panic!("{other:?}"),
        }
        match decode_entry(&json!({"role": "outside_repo_changed", "repos": {"a": 1}})) {
            TranscriptEntry::OutsideRepoChanged { repos, .. } => {
                assert_eq!(repos, [] as [serde_json::Value; 0]);
            }
            other => panic!("{other:?}"),
        }
        match decode_entry(&json!({"role": "browser_open"})) {
            TranscriptEntry::BrowserOpen {
                request,
                resolution,
                ..
            } => {
                assert_eq!(request, Value::Null);
                assert_eq!(resolution, None);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn marker_roles_decode_with_identity_intact() {
        // Every marker role keeps seq/turn_id for ordering and
        // grouping even when its payload fields are absent.
        for role in [
            "visual",
            "browser_open",
            "reverted",
            "outside_repo_changed",
            "pull_request_linked",
            "rotation",
            "session_cleared",
            "settings_changed",
            "history",
        ] {
            let e = decode_entry(&json!({"role": role, "seq": 42, "turn_id": "t1"}));
            assert!(
                !matches!(e, TranscriptEntry::Unknown { .. }),
                "{role} must decode as its marker variant"
            );
            assert_eq!(e.seq(), 42, "{role}");
            assert_eq!(e.turn_id(), "t1", "{role}");
        }
        // Role names are exact wire spellings, not folded.
        assert!(matches!(
            decode_entry(&json!({"role": "Visual", "seq": 1})),
            TranscriptEntry::Unknown { .. }
        ));
        assert!(matches!(
            decode_entry(&json!({"role": "session-cleared", "seq": 1})),
            TranscriptEntry::Unknown { .. }
        ));
    }

    #[test]
    fn oversized_counts_clamp_instead_of_wrapping() {
        // A count past u32 must not wrap into a small segment
        // or omitted tally that reorders the transcript.
        match decode_entry(&json!({
            "role": "assistant", "segment": 4_294_967_296_i64, "text": "hi"
        })) {
            TranscriptEntry::Assistant { segment, .. } => assert_eq!(segment, 0),
            other => panic!("{other:?}"),
        }
        match decode_entry(&json!({"role": "history", "omitted": i64::MAX})) {
            TranscriptEntry::History { omitted, .. } => assert_eq!(omitted, 0),
            other => panic!("{other:?}"),
        }
        // The exact u32 ceiling still decodes.
        match decode_entry(&json!({"role": "history", "omitted": 4_294_967_295_i64})) {
            TranscriptEntry::History { omitted, .. } => assert_eq!(omitted, u32::MAX),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn notice_and_summary_optional_fields_stay_absent() {
        // Explicit null data is no data; a present payload is
        // kept verbatim for the notice renderer.
        match decode_entry(&json!({"role": "notice", "text": "hi", "data": null})) {
            TranscriptEntry::Notice { data, text, .. } => {
                assert_eq!(data, None);
                assert_eq!(text, "hi");
            }
            other => panic!("{other:?}"),
        }
        match decode_entry(&json!({"role": "notice", "data": {"code": 7}})) {
            TranscriptEntry::Notice { data, .. } => {
                assert_eq!(data, Some(json!({"code": 7})));
            }
            other => panic!("{other:?}"),
        }
        // A mistyped cost reads as absent, not zero-priced.
        match decode_entry(&json!({"role": "turn_summary", "cost_usd": "1.25"})) {
            TranscriptEntry::TurnSummary { cost_usd, .. } => assert_eq!(cost_usd, None),
            other => panic!("{other:?}"),
        }
        match decode_entry(&json!({"role": "turn_summary", "cost_usd": 0})) {
            TranscriptEntry::TurnSummary { cost_usd, .. } => assert_eq!(cost_usd, Some(0.0)),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn unsigned_fields_decode_full_u64_range() {
        // duration/used/window are u64 fields: a value past
        // i64::MAX is a legitimate JSON number, not absent.
        match decode_entry(&json!({"role": "turn_summary", "duration_ms": u64::MAX})) {
            TranscriptEntry::TurnSummary { duration_ms, .. } => {
                assert_eq!(duration_ms, u64::MAX);
            }
            other => panic!("{other:?}"),
        }
        match decode_entry(&json!({
            "role": "rotation", "used_tokens": u64::MAX, "window_tokens": u64::MAX
        })) {
            TranscriptEntry::Rotation {
                used_tokens,
                window_tokens,
                ..
            } => {
                assert_eq!(used_tokens, u64::MAX);
                assert_eq!(window_tokens, Some(u64::MAX));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn seq_past_i64_max_saturates_not_zero() {
        // Ordering must see a huge seq as newest, never as the
        // seq-0 oldest entry, known role or unknown.
        for role in ["user", "future"] {
            let e = decode_entry(&json!({"role": role, "seq": u64::MAX, "turn_id": "t"}));
            assert_eq!(e.seq(), i64::MAX, "{role}");
        }
        let e = decode_entry(&json!({"role": "user", "seq": -7}));
        assert_eq!(e.seq(), -7);
    }
}
