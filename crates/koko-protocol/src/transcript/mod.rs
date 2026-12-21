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
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum EventOrigin {
    /// The thread's own agent.
    #[default]
    Root,
    /// A delegated subagent's activity (metadata, never the answer).
    Agent {
        /// Runtime task id of the subagent.
        task_id: String,
        /// Provider-side thread id, when known.
        provider_thread_id: Option<String>,
    },
    /// Origin kind this client does not know.
    Unknown,
}

impl<'de> Deserialize<'de> for EventOrigin {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Wire {
            Root,
            Agent {
                #[serde(default)]
                task_id: String,
                #[serde(default)]
                provider_thread_id: Option<String>,
            },
        }
        let wire = crate::decode_trimmed_tagged(deserializer, "kind", Some(&["root", "agent"]))?;
        Ok(match wire {
            None => Self::Unknown,
            Some(Wire::Root) => Self::Root,
            Some(Wire::Agent {
                task_id,
                provider_thread_id,
            }) => Self::Agent {
                task_id,
                provider_thread_id,
            },
        })
    }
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
#[derive(Debug, Clone)]
pub enum ContentPart {
    /// Plain text.
    Text {
        /// The text.
        text: String,
    },
    /// Inline base64 image.
    Image {
        /// MIME type.
        media_type: String,
        /// Base64 bytes.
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
        asset_id: String,
        /// File name.
        name: String,
        /// MIME type.
        media_type: String,
        /// Size in bytes.
        size: u64,
    },
    /// A file mentioned with `@`.
    FileMention {
        /// Path as written.
        path: String,
    },
    /// A referenced thread.
    ThreadReference {
        /// Referenced thread id.
        thread_id: String,
        /// Its title.
        title: String,
        /// Its project, when known.
        project_id: Option<String>,
    },
    /// A skill invocation.
    Skill {
        /// Skill name.
        name: String,
        /// Skill path.
        path: String,
    },
    /// A generic mention.
    Mention {
        /// Mention name.
        name: String,
        /// Mention path.
        path: String,
        /// Display name override.
        display_name: Option<String>,
    },
    /// A message delivered from another thread.
    ThreadMessage {
        /// Message id.
        message_id: String,
        /// Sending thread id.
        from_thread_id: Option<String>,
        /// Sending thread title.
        from_title: String,
        /// Why it was sent.
        purpose: String,
        /// Message it replies to.
        reply_to: Option<String>,
        /// Message body (Markdown).
        body: String,
    },
    /// Delegated-agent results folded into the prompt.
    AgentResults {
        /// Result items (raw; rendered as cards).
        items: Vec<Value>,
    },
    /// A small system row, never a user bubble.
    SystemRow {
        /// Row kind (`coordinator_setup`, `schedule`, ...).
        kind: String,
        /// Row text.
        text: String,
    },
    /// Part type this client does not know.
    Unknown,
}

impl<'de> Deserialize<'de> for ContentPart {
    #[allow(
        clippy::too_many_lines,
        reason = "one wire arm per part kind, splitting scatters it"
    )]
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(tag = "type", rename_all = "snake_case")]
        enum Wire {
            Text {
                text: String,
            },
            Image {
                #[serde(default)]
                media_type: String,
                #[serde(default)]
                data: String,
            },
            Media {
                media: MediaRef,
            },
            Attachment {
                #[serde(default)]
                asset_id: String,
                #[serde(default)]
                name: String,
                #[serde(default)]
                media_type: String,
                #[serde(default)]
                size: u64,
            },
            FileMention {
                #[serde(default)]
                path: String,
            },
            ThreadReference {
                #[serde(default)]
                thread_id: String,
                #[serde(default)]
                title: String,
                #[serde(default)]
                project_id: Option<String>,
            },
            Skill {
                #[serde(default)]
                name: String,
                #[serde(default)]
                path: String,
            },
            Mention {
                #[serde(default)]
                name: String,
                #[serde(default)]
                path: String,
                #[serde(default)]
                display_name: Option<String>,
            },
            ThreadMessage {
                #[serde(default)]
                message_id: String,
                #[serde(default)]
                from_thread_id: Option<String>,
                #[serde(default)]
                from_title: String,
                #[serde(default)]
                purpose: String,
                #[serde(default)]
                reply_to: Option<String>,
                #[serde(default)]
                body: String,
            },
            AgentResults {
                #[serde(default)]
                items: Vec<Value>,
            },
            SystemRow {
                #[serde(default)]
                kind: String,
                #[serde(default)]
                text: String,
            },
        }
        let wire = crate::decode_trimmed_tagged(
            deserializer,
            "type",
            Some(&[
                "text",
                "image",
                "media",
                "attachment",
                "file_mention",
                "thread_reference",
                "skill",
                "mention",
                "thread_message",
                "agent_results",
                "system_row",
            ]),
        )?;
        Ok(match wire {
            None => Self::Unknown,
            Some(Wire::Text { text }) => Self::Text { text },
            Some(Wire::Image { media_type, data }) => Self::Image { media_type, data },
            Some(Wire::Media { media }) => Self::Media { media },
            Some(Wire::Attachment {
                asset_id,
                name,
                media_type,
                size,
            }) => Self::Attachment {
                asset_id,
                name,
                media_type,
                size,
            },
            Some(Wire::FileMention { path }) => Self::FileMention { path },
            Some(Wire::ThreadReference {
                thread_id,
                title,
                project_id,
            }) => Self::ThreadReference {
                thread_id,
                title,
                project_id,
            },
            Some(Wire::Skill { name, path }) => Self::Skill { name, path },
            Some(Wire::Mention {
                name,
                path,
                display_name,
            }) => Self::Mention {
                name,
                path,
                display_name,
            },
            Some(Wire::ThreadMessage {
                message_id,
                from_thread_id,
                from_title,
                purpose,
                reply_to,
                body,
            }) => Self::ThreadMessage {
                message_id,
                from_thread_id,
                from_title,
                purpose,
                reply_to,
                body,
            },
            Some(Wire::AgentResults { items }) => Self::AgentResults { items },
            Some(Wire::SystemRow { kind, text }) => Self::SystemRow { kind, text },
        })
    }
}

// An unknown part's payload was dropped at decode; sending
// it back as {"type":"unknown"} would silently destroy it
// on queue edit/resend, so serialization fails instead.
impl Serialize for ContentPart {
    #[allow(
        clippy::too_many_lines,
        reason = "one wire arm per part kind, splitting scatters it"
    )]
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        #[serde(tag = "type", rename_all = "snake_case")]
        enum Wire<'a> {
            Text {
                text: &'a str,
            },
            Image {
                media_type: &'a str,
                data: &'a str,
            },
            Media {
                media: &'a MediaRef,
            },
            Attachment {
                asset_id: &'a str,
                name: &'a str,
                media_type: &'a str,
                size: u64,
            },
            FileMention {
                path: &'a str,
            },
            ThreadReference {
                thread_id: &'a str,
                title: &'a str,
                project_id: &'a Option<String>,
            },
            Skill {
                name: &'a str,
                path: &'a str,
            },
            Mention {
                name: &'a str,
                path: &'a str,
                display_name: &'a Option<String>,
            },
            ThreadMessage {
                message_id: &'a str,
                from_thread_id: &'a Option<String>,
                from_title: &'a str,
                purpose: &'a str,
                reply_to: &'a Option<String>,
                body: &'a str,
            },
            AgentResults {
                items: &'a [Value],
            },
            SystemRow {
                kind: &'a str,
                text: &'a str,
            },
        }
        let wire = match self {
            Self::Text { text } => Wire::Text { text },
            Self::Image { media_type, data } => Wire::Image { media_type, data },
            Self::Media { media } => Wire::Media { media },
            Self::Attachment {
                asset_id,
                name,
                media_type,
                size,
            } => Wire::Attachment {
                asset_id,
                name,
                media_type,
                size: *size,
            },
            Self::FileMention { path } => Wire::FileMention { path },
            Self::ThreadReference {
                thread_id,
                title,
                project_id,
            } => Wire::ThreadReference {
                thread_id,
                title,
                project_id,
            },
            Self::Skill { name, path } => Wire::Skill { name, path },
            Self::Mention {
                name,
                path,
                display_name,
            } => Wire::Mention {
                name,
                path,
                display_name,
            },
            Self::ThreadMessage {
                message_id,
                from_thread_id,
                from_title,
                purpose,
                reply_to,
                body,
            } => Wire::ThreadMessage {
                message_id,
                from_thread_id,
                from_title,
                purpose,
                reply_to,
                body,
            },
            Self::AgentResults { items } => Wire::AgentResults { items },
            Self::SystemRow { kind, text } => Wire::SystemRow { kind, text },
            Self::Unknown => {
                return Err(serde::ser::Error::custom(
                    "unknown content part cannot be sent back",
                ));
            }
        };
        wire.serialize(serializer)
    }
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MediaEncoding {
    /// Plain base64 of the bytes.
    #[default]
    Base64,
    /// `data:<mime>;base64,<base64>`.
    DataUrl,
    /// An encoding this client predates. It must not fail the
    /// whole `MediaRef` (and with it the transcript entry):
    /// the hash/mime/size still describe the stored bytes.
    Unknown,
}

crate::trimmed_wire_enum!(MediaEncoding {
    "base64" => Base64,
    "data_url" => DataUrl
});

impl MediaEncoding {
    /// Wire string. `Unknown` reads as the base64 default, so
    /// it must never go back on the wire as the literal
    /// `"unknown"` a derive would emit.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DataUrl => "data_url",
            Self::Base64 | Self::Unknown => "base64",
        }
    }
}

impl Serialize for MediaEncoding {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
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
#[derive(Debug, Clone, PartialEq)]
pub enum ApprovalDecision {
    /// Submitted a structured response.
    Submit {
        /// The response payload.
        response: Value,
    },
    /// Allowed once.
    AllowOnce,
    /// Allowed always.
    AllowAlways,
    /// Denied.
    Deny {
        /// Denial reason.
        reason: Option<String>,
    },
    /// Decision this client does not know.
    Unknown,
}

impl<'de> Deserialize<'de> for ApprovalDecision {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(tag = "decision", rename_all = "snake_case")]
        enum Wire {
            Submit {
                #[serde(default)]
                response: Value,
            },
            AllowOnce,
            AllowAlways,
            Deny {
                #[serde(default)]
                reason: Option<String>,
            },
        }
        let wire = crate::decode_trimmed_tagged(
            deserializer,
            "decision",
            Some(&["submit", "allow_once", "allow_always", "deny"]),
        )?;
        Ok(match wire {
            None => Self::Unknown,
            Some(Wire::Submit { response }) => Self::Submit { response },
            Some(Wire::AllowOnce) => Self::AllowOnce,
            Some(Wire::AllowAlways) => Self::AllowAlways,
            Some(Wire::Deny { reason }) => Self::Deny { reason },
        })
    }
}

// Like unknown content parts: an unknown decision's payload
// was dropped at decode, so it cannot be sent back as
// {"decision":"unknown"}.
impl Serialize for ApprovalDecision {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        #[serde(tag = "decision", rename_all = "snake_case")]
        enum Wire<'a> {
            Submit {
                response: &'a Value,
            },
            AllowOnce,
            AllowAlways,
            Deny {
                #[serde(skip_serializing_if = "Option::is_none")]
                reason: &'a Option<String>,
            },
        }
        let wire = match self {
            Self::Submit { response } => Wire::Submit { response },
            Self::AllowOnce => Wire::AllowOnce,
            Self::AllowAlways => Wire::AllowAlways,
            Self::Deny { reason } => Wire::Deny { reason },
            Self::Unknown => {
                return Err(serde::ser::Error::custom(
                    "unknown approval decision cannot be sent back",
                ));
            }
        };
        wire.serialize(serializer)
    }
}

/// Why a turn stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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
    Unknown,
}

crate::trimmed_wire_enum!(StopReason {
    "completed" => Completed,
    "interrupted" => Interrupted,
    "max_turns" => MaxTurns,
    "error" => Error
});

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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NoticeLevel {
    /// Informational.
    #[default]
    Info,
    /// Warning.
    Warning,
    /// Error.
    Error,
    /// Level this client does not know.
    Unknown,
}

crate::trimmed_wire_enum!(NoticeLevel {
    "info" => Info,
    "warning" => Warning,
    "error" => Error
});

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
        // Same normalization the work-row phase applies: a
        // padded/cased status is still that status, or the
        // row reads live in one place and done in another.
        matches!(
            self.status.trim().to_lowercase().as_str(),
            "pending" | "running" | "waiting" | "stopping"
        )
    }

    /// Whether the task ended in failure. Same normalization
    /// as `is_active` and the work-row phase (`error` counts
    /// as failed there), so every surface agrees.
    #[must_use]
    pub fn is_failed(&self) -> bool {
        matches!(
            self.status.trim().to_lowercase().as_str(),
            "failed" | "error"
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

mod entry;
mod event;

pub use entry::*;
pub use event::*;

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
        self.files
            .iter()
            .fold(0u64, |acc, f| acc.saturating_add(f.additions))
    }

    /// Total deletions across files.
    #[must_use]
    pub fn total_deletions(&self) -> u64 {
        self.files
            .iter()
            .fold(0u64, |acc, f| acc.saturating_add(f.deletions))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn runtime_task_active_statuses() {
        for (status, active) in [
            ("pending", true),
            ("running", true),
            ("waiting", true),
            ("stopping", true),
            ("completed", false),
            ("failed", false),
            ("", false),
            ("future_state", false),
        ] {
            let task = RuntimeTask {
                status: status.to_string(),
                ..RuntimeTask::default()
            };
            assert_eq!(task.is_active(), active, "{status}");
        }
    }

    #[test]
    fn runtime_task_padded_or_cased_status_stays_active() {
        // The work-row phase trims/lowercases the same
        // status; is_active must agree or the row reads
        // live in one place and done in another.
        for status in [" running ", "Running", "PENDING", "\twaiting\n"] {
            let task = RuntimeTask {
                status: status.to_string(),
                ..RuntimeTask::default()
            };
            assert!(task.is_active(), "{status:?}");
        }
        for status in [" completed ", "Failed", "  "] {
            let task = RuntimeTask {
                status: status.to_string(),
                ..RuntimeTask::default()
            };
            assert!(!task.is_active(), "{status:?}");
        }
    }

    #[test]
    fn event_origin_root_only_for_root() {
        let root: EventOrigin = serde_json::from_value(json!({"kind": "root"})).unwrap();
        assert!(root.is_root());
        let agent: EventOrigin =
            serde_json::from_value(json!({"kind": "agent", "task_id": "t1"})).unwrap();
        assert!(!agent.is_root());
        // A future origin kind is metadata, never the root answer.
        let future: EventOrigin = serde_json::from_value(json!({"kind": "swarm"})).unwrap();
        assert_eq!(future, EventOrigin::Unknown);
        assert!(!future.is_root());
        assert!(EventOrigin::default().is_root());
    }

    #[test]
    fn diff_totals_sum_across_files() {
        let empty = ThreadsDiffResult::default();
        assert_eq!(empty.total_additions(), 0);
        assert_eq!(empty.total_deletions(), 0);
        let diff: ThreadsDiffResult = serde_json::from_value(json!({
            "files": [
                {"path": "a.rs", "additions": 10, "deletions": 2},
                {"path": "b.rs", "additions": 0, "deletions": 7, "binary": true},
                {"path": "c.rs"}
            ]
        }))
        .unwrap();
        assert_eq!(diff.total_additions(), 10);
        assert_eq!(diff.total_deletions(), 9);
    }

    #[test]
    fn diff_totals_saturate_instead_of_overflowing() {
        // A malformed daemon payload must not panic (debug) or wrap
        // to a small total (release).
        let diff: ThreadsDiffResult = serde_json::from_value(json!({
            "files": [
                {"path": "a", "additions": u64::MAX, "deletions": u64::MAX},
                {"path": "b", "additions": 1, "deletions": 2}
            ]
        }))
        .unwrap();
        assert_eq!(diff.total_additions(), u64::MAX);
        assert_eq!(diff.total_deletions(), u64::MAX);
    }

    #[test]
    fn media_ref_unknown_encoding_still_decodes() {
        // A future encoding must not sink the whole media ref:
        // hash/mime/size remain usable, and re-serializing
        // never emits the literal "unknown".
        let media: MediaRef = serde_json::from_value(json!({
            "hash": "abc", "mime": "image/png", "size": 42,
            "encoding": "zstd_base64"
        }))
        .unwrap();
        assert_eq!(media.encoding, MediaEncoding::Unknown);
        assert_eq!(media.hash, "abc");
        assert_eq!(media.size, 42);
        assert_eq!(serde_json::to_value(&media).unwrap()["encoding"], "base64");
        let known: MediaRef = serde_json::from_value(json!({"encoding": "data_url"})).unwrap();
        assert_eq!(known.encoding, MediaEncoding::DataUrl);
        assert_eq!(
            serde_json::to_value(&known).unwrap()["encoding"],
            "data_url"
        );
        // Absent encoding is the base64 default.
        let absent: MediaRef = serde_json::from_value(json!({})).unwrap();
        assert_eq!(absent.encoding, MediaEncoding::Base64);
    }

    #[test]
    fn runtime_task_failed_statuses_normalize_like_active() {
        for status in ["failed", " Failed ", "ERROR", "\terror\n"] {
            let task = RuntimeTask {
                status: status.to_string(),
                ..RuntimeTask::default()
            };
            assert!(task.is_failed(), "{status:?}");
            assert!(!task.is_active(), "{status:?}");
        }
        for status in ["running", "completed", "stopped", "", "future_state"] {
            let task = RuntimeTask {
                status: status.to_string(),
                ..RuntimeTask::default()
            };
            assert!(!task.is_failed(), "{status:?}");
        }
    }
}
