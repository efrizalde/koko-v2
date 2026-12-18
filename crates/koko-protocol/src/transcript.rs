//! Transcript wire types (M3): the `threads.get` snapshot projection and
//! the transcript-mutating event payloads.
//!
//! The daemon projects its event log into role-tagged
//! [`TranscriptEntry`] rows; clients seed from the snapshot and fold
//! live events with seq dedupe. Decoding is tolerant: an entry or
//! event kind this client does not know decodes to an `Unknown`
//! variant carrying the raw JSON, never a hard failure — additive
//! daemon changes must not break an older client.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::{Problem, ProviderInstance};

/// Params of `threads.get`.
#[derive(Debug, Clone, Serialize, Default)]
pub struct ThreadsGetParams {
    /// Thread to read.
    pub thread_id: String,
    /// Newest N entries (1..=500); omit for full history.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transcript_limit: Option<u32>,
    /// Entries strictly before this seq cursor.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before_seq: Option<i64>,
    /// Freeze the projection at this seq while paging.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub through_seq: Option<i64>,
    /// `Some(false)` omits large settled tool results.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_tool_output: Option<bool>,
    /// Completed tool streams become `stream_omitted` markers.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub defer_tool_stream: bool,
    /// Page starts at a turn boundary.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub whole_turns: bool,
    /// Return only the transcript page (thread-wide state empty).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub transcript_only: bool,
    /// First-page budget.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_budget: Option<TranscriptPageBudget>,
}

/// Budget for a first transcript page.
#[derive(Debug, Clone, Serialize)]
pub struct TranscriptPageBudget {
    /// Whole turns to include.
    pub turns: u32,
    /// Row cap.
    pub max_rows: u32,
    /// Byte cap (pre-hydration).
    pub max_bytes: u64,
}

/// Result of `threads.get`: the UI snapshot.
#[derive(Debug, Clone, Deserialize)]
pub struct ThreadsGetResult {
    /// Full thread record (kept raw; the sidebar model decodes its
    /// subset separately).
    pub thread: Value,
    /// Projected transcript rows, oldest first.
    #[serde(default)]
    pub transcript: Vec<TranscriptEntry>,
    /// Cursor for the next older page.
    #[serde(default)]
    pub next_before_seq: Option<i64>,
    /// Event head read before projecting (snapshot/live seam).
    #[serde(default)]
    pub as_of_seq: Option<i64>,
    /// Unanswered approval cards.
    #[serde(default)]
    pub pending_approvals: Vec<ApprovalRequest>,
    /// Unanswered async question cards (raw; M5 renders them).
    #[serde(default)]
    pub pending_questions: Vec<crate::requests::AsyncQuestionRequest>,
    /// Slash-command catalog for the composer.
    #[serde(default)]
    pub provider_commands: Vec<crate::composer::ProviderCommand>,
    /// Provider usage snapshot (context occupancy + limits).
    #[serde(default)]
    pub provider_usage: Option<crate::composer::ProviderUsage>,
    /// Thread notes (raw).
    #[serde(default)]
    pub notes: Value,
    /// Live background tasks.
    #[serde(default)]
    pub runtime_tasks: Vec<RuntimeTask>,
}

/// Params of `threads.tool_output`.
#[derive(Debug, Clone, Serialize)]
pub struct ThreadsToolOutputParams {
    /// Thread owning the call.
    pub thread_id: String,
    /// Tool call to hydrate.
    pub tool_call_id: String,
    /// Disambiguates reused provider ids.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_seq: Option<i64>,
    /// Freeze at this seq.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub through_seq: Option<i64>,
    /// Include the streamed output text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_tool_stream: Option<bool>,
}

/// Result of `threads.tool_output`.
#[derive(Debug, Clone, Deserialize)]
pub struct ThreadsToolOutputResult {
    /// The settled output value.
    #[serde(default)]
    pub output: Value,
    /// Whether the call failed.
    #[serde(default)]
    pub is_error: bool,
    /// Streamed output text, when requested and present.
    #[serde(default)]
    pub stream: Option<String>,
    /// Stream exists but was not inlined.
    #[serde(default)]
    pub stream_omitted: bool,
}

/// Who produced a piece of transcript content.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Default)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EventOrigin {
    /// The thread's own agent.
    #[default]
    Root,
    /// A delegated subagent's activity (metadata, never the answer).
    Agent {
        /// Runtime task id of the subagent.
        #[serde(default)]
        task_id: String,
        /// Provider-side thread id, when known.
        #[serde(default)]
        provider_thread_id: Option<String>,
    },
    /// Origin kind this client does not know.
    #[serde(other)]
    Unknown,
}

impl EventOrigin {
    /// Whether this is the thread's own (root) output.
    #[must_use]
    pub fn is_root(&self) -> bool {
        matches!(self, Self::Root)
    }
}

/// A user prompt: ordered content parts.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UserMessage {
    /// The parts.
    #[serde(default)]
    pub parts: Vec<ContentPart>,
}

/// One part of a user message.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentPart {
    /// Plain text.
    Text {
        /// The text.
        text: String,
    },
    /// Inline base64 image.
    Image {
        /// MIME type.
        #[serde(default)]
        media_type: String,
        /// Base64 bytes.
        #[serde(default)]
        data: String,
    },
    /// Content-addressed media.
    Media {
        /// The media reference.
        media: MediaRef,
    },
    /// A daemon-served upload.
    Attachment {
        /// Asset id (`GET /assets/{id}`).
        #[serde(default)]
        asset_id: String,
        /// File name.
        #[serde(default)]
        name: String,
        /// MIME type.
        #[serde(default)]
        media_type: String,
        /// Size in bytes.
        #[serde(default)]
        size: u64,
    },
    /// A file mentioned with `@`.
    FileMention {
        /// Path as written.
        #[serde(default)]
        path: String,
    },
    /// A referenced thread.
    ThreadReference {
        /// Referenced thread id.
        #[serde(default)]
        thread_id: String,
        /// Its title.
        #[serde(default)]
        title: String,
        /// Its project, when known.
        #[serde(default)]
        project_id: Option<String>,
    },
    /// A skill invocation.
    Skill {
        /// Skill name.
        #[serde(default)]
        name: String,
        /// Skill path.
        #[serde(default)]
        path: String,
    },
    /// A generic mention.
    Mention {
        /// Mention name.
        #[serde(default)]
        name: String,
        /// Mention path.
        #[serde(default)]
        path: String,
        /// Display name override.
        #[serde(default)]
        display_name: Option<String>,
    },
    /// A message delivered from another thread.
    ThreadMessage {
        /// Message id.
        #[serde(default)]
        message_id: String,
        /// Sending thread id.
        #[serde(default)]
        from_thread_id: Option<String>,
        /// Sending thread title.
        #[serde(default)]
        from_title: String,
        /// Why it was sent.
        #[serde(default)]
        purpose: String,
        /// Message it replies to.
        #[serde(default)]
        reply_to: Option<String>,
        /// Message body (Markdown).
        #[serde(default)]
        body: String,
    },
    /// Delegated-agent results folded into the prompt.
    AgentResults {
        /// Result items (raw; rendered as cards).
        #[serde(default)]
        items: Vec<Value>,
    },
    /// A small system row, never a user bubble.
    SystemRow {
        /// Row kind (`coordinator_setup`, `schedule`, ...).
        #[serde(default)]
        kind: String,
        /// Row text.
        #[serde(default)]
        text: String,
    },
    /// Part type this client does not know.
    #[serde(other)]
    Unknown,
}

/// Content-addressed media bytes stored outside the event log
/// (fetched via `GET /assets/{hash}`).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MediaRef {
    /// Lowercase hex SHA-256 of the bytes.
    #[serde(default)]
    pub hash: String,
    /// MIME type.
    #[serde(default)]
    pub mime: String,
    /// Size in bytes.
    #[serde(default)]
    pub size: u64,
    /// How the replaced value was written (`base64` / `data_url`).
    #[serde(default)]
    pub encoding: MediaEncoding,
}

/// How a media value was written before content addressing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MediaEncoding {
    /// Plain base64 of the bytes.
    #[default]
    Base64,
    /// `data:<mime>;base64,<base64>`.
    DataUrl,
}

/// A tool invocation.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct ToolCall {
    /// Provider call id.
    #[serde(default)]
    pub id: String,
    /// Tool name.
    #[serde(default)]
    pub name: String,
    /// Provider-native input JSON.
    #[serde(default)]
    pub input: Value,
    /// Parent call id for nested (subagent) calls.
    #[serde(default)]
    pub parent_id: Option<String>,
}

/// A permission/question request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ApprovalRequest {
    /// Request id.
    #[serde(default)]
    pub id: String,
    /// Owning thread.
    #[serde(default)]
    pub thread_id: String,
    /// Owning turn.
    #[serde(default)]
    pub turn_id: String,
    /// Tool call it gates, when any.
    #[serde(default)]
    pub tool_call_id: Option<String>,
    /// Tool name.
    #[serde(default)]
    pub tool_name: String,
    /// Provider-native input JSON.
    #[serde(default)]
    pub input: Value,
    /// Human summary.
    #[serde(default)]
    pub summary: String,
    /// Suggested answers (raw).
    #[serde(default)]
    pub suggestions: Vec<Value>,
    /// Creation timestamp.
    #[serde(default)]
    pub created_at: String,
    /// Normalized questions (empty for plain approvals).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<crate::requests::UserInputQuestion>,
}

/// How an approval was decided.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum ApprovalDecision {
    /// Submitted a structured response.
    Submit {
        /// The response payload.
        #[serde(default)]
        response: Value,
    },
    /// Allowed once.
    AllowOnce,
    /// Allowed always.
    AllowAlways,
    /// Denied.
    Deny {
        /// Denial reason.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    /// Decision this client does not know.
    #[serde(other)]
    Unknown,
}

/// Why a turn stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    /// Finished normally.
    #[default]
    Completed,
    /// Interrupted by the user.
    Interrupted,
    /// Hit the turn limit.
    MaxTurns,
    /// Failed.
    Error,
    /// Reason this client does not know.
    #[serde(other)]
    Unknown,
}

/// Token usage of a turn.
#[derive(Debug, Clone, Copy, Deserialize, Default)]
pub struct Usage {
    /// Input tokens.
    #[serde(default)]
    pub input_tokens: u64,
    /// Output tokens.
    #[serde(default)]
    pub output_tokens: u64,
    /// Cache-read tokens.
    #[serde(default)]
    pub cache_read_tokens: u64,
    /// Cache-write tokens.
    #[serde(default)]
    pub cache_write_tokens: u64,
}

/// Notice severity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NoticeLevel {
    /// Informational.
    #[default]
    Info,
    /// Warning.
    Warning,
    /// Error.
    Error,
    /// Level this client does not know.
    #[serde(other)]
    Unknown,
}

/// A background runtime task (agent/process/monitor).
#[derive(Debug, Clone, Deserialize, Default)]
pub struct RuntimeTask {
    /// Task id.
    #[serde(default)]
    pub id: String,
    /// Owning thread.
    #[serde(default)]
    pub thread_id: String,
    /// Turn that launched it.
    #[serde(default)]
    pub origin_turn_id: String,
    /// Seq that first made it visible.
    #[serde(default)]
    pub started_seq: i64,
    /// Latest update seq.
    #[serde(default)]
    pub updated_seq: i64,
    /// `agent` / `process` / `monitor`.
    #[serde(default)]
    pub kind: String,
    /// Lifecycle status.
    #[serde(default)]
    pub status: String,
    /// Display title.
    #[serde(default)]
    pub title: String,
    /// Detail line.
    #[serde(default)]
    pub detail: Option<String>,
    /// Launching tool call.
    #[serde(default)]
    pub tool_call_id: Option<String>,
    /// Parent task id.
    #[serde(default)]
    pub parent_id: Option<String>,
    /// Last tool the task ran.
    #[serde(default)]
    pub last_tool_name: Option<String>,
    /// Whether it runs in the background.
    #[serde(default)]
    pub backgrounded: bool,
    /// Start timestamp.
    #[serde(default)]
    pub started_at: String,
    /// Completion timestamp.
    #[serde(default)]
    pub completed_at: Option<String>,
}

impl RuntimeTask {
    /// Whether the task is still active.
    #[must_use]
    pub fn is_active(&self) -> bool {
        matches!(
            self.status.as_str(),
            "pending" | "running" | "waiting" | "stopping"
        )
    }
}

/// An agent-published HTML visual (rendered as a card in M3;
/// the sandboxed surface itself is a later surface).
#[derive(Debug, Clone, Deserialize, Default)]
pub struct HtmlVisual {
    /// Visual id.
    #[serde(default)]
    pub id: String,
    /// Title.
    #[serde(default)]
    pub title: String,
    /// Height cap in CSS px.
    #[serde(default)]
    pub height: u32,
}

/// A pull request a turn created or pushed to.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct PullRequestLink {
    /// Repo owner.
    #[serde(default)]
    pub owner: String,
    /// Repo name.
    #[serde(default)]
    pub repo: String,
    /// PR number.
    #[serde(default)]
    pub number: u64,
    /// PR URL.
    #[serde(default)]
    pub url: String,
    /// `created` or `pushed`.
    #[serde(default)]
    pub reason: String,
}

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
            Self::Unknown { raw } => raw.get("seq").and_then(Value::as_i64).unwrap_or(0),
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

fn get_str(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn get_i64(v: &Value, key: &str) -> i64 {
    v.get(key).and_then(Value::as_i64).unwrap_or(0)
}

fn get_bool(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn get_opt_str(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_string)
}

fn decode<T: serde::de::DeserializeOwned + Default>(v: &Value, key: &str) -> T {
    v.get(key)
        .and_then(|x| serde_json::from_value(x.clone()).ok())
        .unwrap_or_default()
}

fn decode_opt<T: serde::de::DeserializeOwned>(v: &Value, key: &str) -> Option<T> {
    v.get(key)
        .and_then(|x| serde_json::from_value(x.clone()).ok())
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
    match v.get("role").and_then(Value::as_str).unwrap_or_default() {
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
            duration_ms: u64::try_from(get_i64(v, "duration_ms")).unwrap_or(0),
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
            data: v.get("data").cloned(),
            problem: decode_opt(v, "problem"),
            at,
        },
        _ => TranscriptEntry::Unknown { raw: v.clone() },
    }
}

/// Decodes the marker-family entries (visuals, dividers, links).
fn decode_marker_entry(v: &Value, turn_id: String, seq: i64, at: String) -> TranscriptEntry {
    match v.get("role").and_then(Value::as_str).unwrap_or_default() {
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
            used_tokens: u64::try_from(get_i64(v, "used_tokens")).unwrap_or(0),
            window_tokens: v
                .get("window_tokens")
                .and_then(Value::as_i64)
                .and_then(|n| u64::try_from(n).ok()),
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

/// A transcript-mutating event payload, decoded from a raw event body
/// by `kind`. Unknown kinds decode to [`TranscriptEvent::Unknown`].
#[derive(Debug, Clone)]
pub enum TranscriptEvent {
    /// A turn opened with its prompt.
    TurnStarted {
        /// Prompt message id.
        message_id: String,
        /// The prompt.
        message: UserMessage,
    },
    /// A settled turn reopened.
    TurnResumed,
    /// A mid-turn user message.
    MessageSteered {
        /// Message id.
        message_id: String,
        /// The message.
        message: UserMessage,
    },
    /// Incremental answer text.
    AssistantTextDelta {
        /// Message id.
        message_id: String,
        /// Producer.
        origin: EventOrigin,
        /// Text chunk.
        delta: String,
    },
    /// Incremental reasoning text.
    AssistantThinkingDelta {
        /// Message id.
        message_id: String,
        /// Producer.
        origin: EventOrigin,
        /// Text chunk.
        delta: String,
    },
    /// Reasoning finished for a message.
    AssistantThinkingCompleted {
        /// Message id.
        message_id: String,
        /// Producer.
        origin: EventOrigin,
    },
    /// A message finalized with its full text.
    AssistantMessageCompleted {
        /// Message id.
        message_id: String,
        /// Producer.
        origin: EventOrigin,
        /// Full final text.
        text: String,
        /// Full reasoning text.
        thinking: Option<String>,
    },
    /// An image arrived.
    ImageReceived {
        /// Image id.
        id: String,
        /// Producer.
        origin: EventOrigin,
        /// URL/path/data source.
        source: String,
        /// Stored media reference.
        media: Option<MediaRef>,
    },
    /// A turn completed.
    TurnCompleted {
        /// Why it stopped.
        stop_reason: StopReason,
        /// Token usage.
        usage: Usage,
        /// Cost in USD.
        cost_usd: Option<f64>,
        /// Turn duration.
        duration_ms: u64,
        /// The final-answer message.
        terminal_message_id: Option<String>,
    },
    /// A turn failed.
    TurnFailed {
        /// Failure text.
        error: String,
        /// Classified cause.
        problem: Option<Problem>,
    },
    /// A tool call started.
    ToolCallStarted {
        /// The call.
        call: ToolCall,
        /// Producer.
        origin: EventOrigin,
    },
    /// Streamed tool output.
    ToolCallOutputDelta {
        /// Tool call id.
        tool_call_id: String,
        /// Output chunk.
        delta: String,
    },
    /// A tool call finished.
    ToolCallCompleted {
        /// Tool call id.
        tool_call_id: String,
        /// Settled output.
        output: Value,
        /// Output exists but was not inlined.
        output_omitted: bool,
        /// The call failed.
        is_error: bool,
    },
    /// An MCP app attached to a call.
    McpAppAttached {
        /// Tool call id.
        tool_call_id: String,
        /// The app (raw).
        app: Value,
    },
    /// A runtime task snapshot (started/updated/completed).
    RuntimeTask {
        /// The task.
        task: RuntimeTask,
    },
    /// An approval was requested.
    ApprovalRequested {
        /// The request.
        approval: ApprovalRequest,
    },
    /// An approval was resolved.
    ApprovalResolved {
        /// Request id.
        approval_id: String,
        /// The decision.
        decision: Option<ApprovalDecision>,
        /// Delegating agent that answered, when not the user.
        answered_by: Option<crate::requests::RequestAnswerer>,
    },
    /// Async questions were requested.
    AsyncQuestionsRequested {
        /// The request.
        request: crate::requests::AsyncQuestionRequest,
    },
    /// Async questions were answered.
    AsyncQuestionsAnswered {
        /// Request id.
        request_id: String,
        /// The answers given.
        answers: Vec<String>,
        /// The user message the answers became.
        message_id: String,
    },
    /// Permission mode auto-allowed a call.
    ApprovalAutoAllowed {
        /// The request.
        approval: ApprovalRequest,
    },
    /// A provider/daemon notice.
    ProviderNotice {
        /// Severity.
        level: NoticeLevel,
        /// Notice text.
        text: String,
        /// Structured payload.
        data: Option<Value>,
        /// Classified cause.
        problem: Option<Problem>,
    },
    /// A checkpoint updated (edited-files data path).
    CheckpointUpdated {
        /// Checkpoint (raw).
        checkpoint: Value,
    },
    /// Workspace reverted.
    WorkspaceReverted {
        /// Commit reverted to.
        commit: String,
        /// Turn reverted to.
        to_turn_id: String,
    },
    /// A pull request was linked.
    PullRequestLinked {
        /// The link.
        link: PullRequestLink,
    },
    /// A fresh provider session began.
    SessionCleared,
    /// Turn settings changed.
    TurnSettingsChanged {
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
    },
    /// A follow-up entered the daemon queue.
    MessageQueued {
        /// The queued message.
        message: crate::composer::QueuedMessage,
    },
    /// A queued follow-up was removed.
    MessageRemoved {
        /// Removed message id.
        message_id: String,
    },
    /// A queued follow-up was edited.
    MessageQueueUpdated {
        /// The updated message.
        message: crate::composer::QueuedMessage,
    },
    /// The harness's slash-command catalog changed.
    ProviderCommandsUpdated {
        /// The new catalog.
        commands: Vec<crate::composer::ProviderCommand>,
    },
    /// Provider usage (context occupancy / limits) changed.
    ProviderUsageUpdated {
        /// The new usage snapshot.
        usage: crate::composer::ProviderUsage,
    },
    /// The thread moved to another account/harness session.
    SessionTransitioned {
        /// Previous provider.
        from: ProviderInstance,
        /// New provider.
        to: ProviderInstance,
    },
    /// The provider session was replaced by a fresh one.
    ContextRotated {
        /// The refresh failed and the old session carries on.
        session_kept: bool,
    },
    /// Kind this client does not fold (thread-wide or unknown).
    Unknown,
}

/// Decode a transcript event from a raw event body (`kind`-tagged).
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "single surface builder, splitting scatters it"
)]
pub fn decode_event(body: &Value) -> TranscriptEvent {
    match body.get("kind").and_then(Value::as_str).unwrap_or_default() {
        "turn_started" => TranscriptEvent::TurnStarted {
            message_id: get_str(body, "message_id"),
            message: decode(body, "message"),
        },
        "turn_resumed" => TranscriptEvent::TurnResumed,
        "message_steered" => TranscriptEvent::MessageSteered {
            message_id: get_str(body, "message_id"),
            message: decode(body, "message"),
        },
        "assistant_text_delta" => TranscriptEvent::AssistantTextDelta {
            message_id: get_str(body, "message_id"),
            origin: decode(body, "origin"),
            delta: get_str(body, "delta"),
        },
        "assistant_thinking_delta" => TranscriptEvent::AssistantThinkingDelta {
            message_id: get_str(body, "message_id"),
            origin: decode(body, "origin"),
            delta: get_str(body, "delta"),
        },
        "assistant_thinking_completed" => TranscriptEvent::AssistantThinkingCompleted {
            message_id: get_str(body, "message_id"),
            origin: decode(body, "origin"),
        },
        "assistant_message_completed" => TranscriptEvent::AssistantMessageCompleted {
            message_id: get_str(body, "message_id"),
            origin: decode(body, "origin"),
            text: get_str(body, "text"),
            thinking: get_opt_str(body, "thinking"),
        },
        "image_received" => TranscriptEvent::ImageReceived {
            id: get_str(body, "id"),
            origin: decode(body, "origin"),
            source: get_str(body, "source"),
            media: decode_opt(body, "media"),
        },
        "turn_completed" => TranscriptEvent::TurnCompleted {
            stop_reason: decode(body, "stop_reason"),
            usage: decode(body, "usage"),
            cost_usd: body.get("cost_usd").and_then(Value::as_f64),
            duration_ms: u64::try_from(get_i64(body, "duration_ms")).unwrap_or(0),
            terminal_message_id: get_opt_str(body, "terminal_message_id"),
        },
        "turn_failed" => TranscriptEvent::TurnFailed {
            error: get_str(body, "error"),
            problem: decode_opt(body, "problem"),
        },
        "tool_call_started" => TranscriptEvent::ToolCallStarted {
            call: decode(body, "call"),
            origin: decode(body, "origin"),
        },
        "tool_call_output_delta" => TranscriptEvent::ToolCallOutputDelta {
            tool_call_id: get_str(body, "tool_call_id"),
            delta: get_str(body, "delta"),
        },
        "tool_call_completed" => TranscriptEvent::ToolCallCompleted {
            tool_call_id: get_str(body, "tool_call_id"),
            output: body.get("output").cloned().unwrap_or(Value::Null),
            output_omitted: get_bool(body, "output_omitted"),
            is_error: get_bool(body, "is_error"),
        },
        "mcp_app_attached" => TranscriptEvent::McpAppAttached {
            tool_call_id: get_str(body, "tool_call_id"),
            app: body.get("app").cloned().unwrap_or(Value::Null),
        },
        "runtime_task_started" | "runtime_task_updated" | "runtime_task_completed" => {
            TranscriptEvent::RuntimeTask {
                task: decode(body, "task"),
            }
        }
        "message_queued" => TranscriptEvent::MessageQueued {
            message: decode(body, "message"),
        },
        "message_removed" => TranscriptEvent::MessageRemoved {
            message_id: get_str(body, "message_id"),
        },
        "message_queue_updated" => TranscriptEvent::MessageQueueUpdated {
            message: decode(body, "message"),
        },
        "provider_commands_updated" => TranscriptEvent::ProviderCommandsUpdated {
            commands: decode(body, "commands"),
        },
        "provider_usage_updated" => TranscriptEvent::ProviderUsageUpdated {
            usage: decode(body, "usage"),
        },
        "session_transitioned" => TranscriptEvent::SessionTransitioned {
            from: decode(body, "from"),
            to: decode(body, "to"),
        },
        "context_rotated" => TranscriptEvent::ContextRotated {
            session_kept: get_bool(body, "session_kept"),
        },
        "approval_requested"
        | "user_input_requested"
        | "approval_resolved"
        | "approval_auto_allowed"
        | "provider_notice"
        | "checkpoint_updated"
        | "workspace_reverted"
        | "pull_request_linked"
        | "session_cleared"
        | "turn_settings_changed" => decode_request_event(body),
        _ => TranscriptEvent::Unknown,
    }
}

/// Decodes request/notice/marker event kinds.
fn decode_request_event(body: &Value) -> TranscriptEvent {
    match body.get("kind").and_then(Value::as_str).unwrap_or_default() {
        "approval_requested" | "user_input_requested" => TranscriptEvent::ApprovalRequested {
            approval: decode(body, "approval"),
        },
        "approval_resolved" => TranscriptEvent::ApprovalResolved {
            approval_id: get_str(body, "approval_id"),
            decision: decode_opt(body, "decision"),
            answered_by: decode_opt(body, "answered_by"),
        },
        "async_questions_requested" => TranscriptEvent::AsyncQuestionsRequested {
            request: decode(body, "request"),
        },
        "async_questions_answered" => TranscriptEvent::AsyncQuestionsAnswered {
            request_id: get_str(body, "request_id"),
            answers: body
                .get("answers")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            message_id: get_str(body, "message_id"),
        },
        "approval_auto_allowed" => TranscriptEvent::ApprovalAutoAllowed {
            approval: decode(body, "approval"),
        },
        "provider_notice" => TranscriptEvent::ProviderNotice {
            level: decode(body, "level"),
            text: get_str(body, "text"),
            data: body.get("data").cloned(),
            problem: decode_opt(body, "problem"),
        },
        "checkpoint_updated" => TranscriptEvent::CheckpointUpdated {
            checkpoint: body.get("checkpoint").cloned().unwrap_or(Value::Null),
        },
        "workspace_reverted" => TranscriptEvent::WorkspaceReverted {
            commit: get_str(body, "commit"),
            to_turn_id: get_str(body, "to_turn_id"),
        },
        "pull_request_linked" => TranscriptEvent::PullRequestLinked {
            link: decode(body, "link"),
        },
        "session_cleared" => TranscriptEvent::SessionCleared,
        "turn_settings_changed" => TranscriptEvent::TurnSettingsChanged {
            provider: decode(body, "provider"),
            model: get_opt_str(body, "model"),
            effort: get_opt_str(body, "effort"),
            previous_model: get_opt_str(body, "previous_model"),
            previous_effort: get_opt_str(body, "previous_effort"),
        },
        _ => TranscriptEvent::Unknown,
    }
}

/// One changed file in a `threads.diff` result.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Default)]
pub struct DiffFile {
    /// File path relative to the thread cwd.
    #[serde(default)]
    pub path: String,
    /// Previous path for renames.
    #[serde(default)]
    pub old_path: Option<String>,
    /// Change status (`added`/`modified`/`deleted`/`renamed`/...).
    #[serde(default)]
    pub status: String,
    /// Lines added.
    #[serde(default)]
    pub additions: u64,
    /// Lines deleted.
    #[serde(default)]
    pub deletions: u64,
    /// Binary file.
    #[serde(default)]
    pub binary: bool,
    /// Group-thread member this file belongs to.
    #[serde(default)]
    pub repo: Option<String>,
}

/// Result of `threads.diff`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct ThreadsDiffResult {
    /// Base ref.
    #[serde(default)]
    pub from: String,
    /// Head ref.
    #[serde(default)]
    pub to: String,
    /// Changed files.
    #[serde(default)]
    pub files: Vec<DiffFile>,
    /// Unified diff text (empty when nothing changed).
    #[serde(default)]
    pub patch: String,
    /// Patch was cut to the transport limit.
    #[serde(default)]
    pub patch_truncated: bool,
    /// Per-member summaries for group threads (raw).
    #[serde(default)]
    pub repos: Vec<Value>,
}

impl ThreadsDiffResult {
    /// Total additions across files.
    #[must_use]
    pub fn total_additions(&self) -> u64 {
        self.files.iter().map(|f| f.additions).sum()
    }

    /// Total deletions across files.
    #[must_use]
    pub fn total_deletions(&self) -> u64 {
        self.files.iter().map(|f| f.deletions).sum()
    }
}
