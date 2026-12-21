use crate::model::{Problem, ProviderInstance};
use serde_json::Value;

use super::entry::{decode, decode_opt, get_bool, get_opt_str, get_str, get_u64};
use super::{
    ApprovalDecision, ApprovalRequest, EventOrigin, MediaRef, NoticeLevel, PullRequestLink,
    RuntimeTask, StopReason, ToolCall, Usage, UserMessage,
};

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
    // Padding is not part of the kind word: a padded kind
    // is that event, not a silently dropped unknown.
    match body
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
    {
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
            duration_ms: get_u64(body, "duration_ms"),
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
        | "async_questions_requested"
        | "async_questions_answered"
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
    // Padding is not part of the kind word: a padded kind
    // is that event, not a silently dropped unknown.
    match body
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
    {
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
                .map_or_default(|items| {
                    items
                        .iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                }),
            message_id: get_str(body, "message_id"),
        },
        "approval_auto_allowed" => TranscriptEvent::ApprovalAutoAllowed {
            approval: decode(body, "approval"),
        },
        "provider_notice" => TranscriptEvent::ProviderNotice {
            level: decode(body, "level"),
            text: get_str(body, "text"),
            data: body.get("data").filter(|v| !v.is_null()).cloned(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn async_questions_events_are_routed() {
        let req = decode_event(&json!({
            "kind": "async_questions_requested",
            "request": {"id": "q1", "questions": [{"title": "Ship?", "options": ["yes"]}]}
        }));
        match req {
            TranscriptEvent::AsyncQuestionsRequested { request } => {
                assert_eq!(request.id, "q1");
                assert_eq!(request.questions[0].options, ["yes"]);
            }
            other => panic!("expected AsyncQuestionsRequested, got {other:?}"),
        }
        let ans = decode_event(&json!({
            "kind": "async_questions_answered", "request_id": "q1",
            "answers": ["yes", 42, null, "later"], "message_id": "m1"
        }));
        match ans {
            TranscriptEvent::AsyncQuestionsAnswered {
                request_id,
                answers,
                message_id,
            } => {
                assert_eq!(request_id, "q1");
                // Non-string answers are dropped, order kept.
                assert_eq!(answers, ["yes", "later"]);
                assert_eq!(message_id, "m1");
            }
            other => panic!("expected AsyncQuestionsAnswered, got {other:?}"),
        }
    }

    #[test]
    fn padded_kind_decodes_as_that_event() {
        // Padding is not part of the kind word, in the main
        // and request-family decoders alike.
        let event = decode_event(&json!({
            "kind": " assistant_text_delta ",
            "message_id": "m1",
            "delta": "hi"
        }));
        assert!(matches!(
            event,
            TranscriptEvent::AssistantTextDelta { delta, .. } if delta == "hi"
        ));
        let event = decode_event(&json!({"kind": "\tsession_cleared\n"}));
        assert!(matches!(event, TranscriptEvent::SessionCleared));
        // Case stays exact.
        let event = decode_event(&json!({"kind": " Session_Cleared "}));
        assert!(matches!(event, TranscriptEvent::Unknown));
    }

    #[test]
    fn unknown_missing_and_non_object_kinds_decode_unknown() {
        for body in [
            json!({"kind": "future_event"}),
            json!({"kind": 7}),
            json!({}),
            json!(null),
            json!("turn_started"),
            json!(["turn_started"]),
        ] {
            assert!(
                matches!(decode_event(&body), TranscriptEvent::Unknown),
                "{body}"
            );
        }
    }

    #[test]
    fn turn_completed_clamps_malformed_numbers() {
        let neg = decode_event(&json!({
            "kind": "turn_completed", "duration_ms": -5, "cost_usd": "free"
        }));
        match neg {
            TranscriptEvent::TurnCompleted {
                duration_ms,
                cost_usd,
                terminal_message_id,
                ..
            } => {
                assert_eq!(duration_ms, 0);
                assert_eq!(cost_usd, None);
                assert_eq!(terminal_message_id, None);
            }
            other => panic!("{other:?}"),
        }
        let big = decode_event(&json!({
            "kind": "turn_completed", "duration_ms": i64::MAX, "cost_usd": 0
        }));
        match big {
            TranscriptEvent::TurnCompleted {
                duration_ms,
                cost_usd,
                ..
            } => {
                assert_eq!(duration_ms, i64::MAX as u64);
                assert_eq!(cost_usd, Some(0.0));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn sparse_tool_and_notice_events_default() {
        match decode_event(&json!({"kind": "tool_call_completed"})) {
            TranscriptEvent::ToolCallCompleted {
                tool_call_id,
                output,
                output_omitted,
                is_error,
            } => {
                assert_eq!(tool_call_id, "");
                assert_eq!(output, Value::Null);
                assert!(!output_omitted && !is_error);
            }
            other => panic!("{other:?}"),
        }
        // Explicit null data stays distinguishable from absent only
        // as None vs None: both decode to no payload, never panic.
        for body in [
            json!({"kind": "provider_notice", "text": "hi"}),
            json!({"kind": "provider_notice", "text": "hi", "data": null}),
            json!({"kind": "provider_notice", "text": 3, "problem": "junk"}),
        ] {
            match decode_event(&body) {
                TranscriptEvent::ProviderNotice { data, problem, .. } => {
                    assert_eq!(data, None);
                    assert!(problem.is_none());
                }
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn wrong_typed_fields_fall_back_not_panic() {
        match decode_event(&json!({
            "kind": "assistant_message_completed", "message_id": 9,
            "text": ["x"], "thinking": false
        })) {
            TranscriptEvent::AssistantMessageCompleted {
                message_id,
                text,
                thinking,
                ..
            } => {
                assert!(message_id.is_empty() && text.is_empty());
                assert_eq!(thinking, None);
            }
            other => panic!("{other:?}"),
        }
        match decode_event(&json!({"kind": "context_rotated", "session_kept": "yes"})) {
            TranscriptEvent::ContextRotated { session_kept } => assert!(!session_kept),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn turn_started_and_steered_carry_message_parts() {
        use crate::transcript::ContentPart;
        let started = decode_event(&json!({
            "kind": "turn_started", "message_id": "m1",
            "message": {"parts": [
                {"type": "text", "text": "fix it"},
                {"type": "file_mention", "path": "src/main.rs"},
                {"type": "future_part", "blob": 1}
            ]}
        }));
        match started {
            TranscriptEvent::TurnStarted {
                message_id,
                message,
            } => {
                assert_eq!(message_id, "m1");
                assert_eq!(message.parts.len(), 3);
                assert!(matches!(
                    &message.parts[0],
                    ContentPart::Text { text } if text == "fix it"
                ));
                // Unknown part types degrade in place, they do
                // not drop the whole prompt.
                assert!(matches!(message.parts[2], ContentPart::Unknown));
            }
            other => panic!("{other:?}"),
        }
        let steered = decode_event(&json!({
            "kind": "message_steered", "message_id": "m2",
            "message": {"parts": [{"type": "text", "text": "also tests"}]}
        }));
        assert!(matches!(
            steered,
            TranscriptEvent::MessageSteered { message_id, .. } if message_id == "m2"
        ));
        assert!(matches!(
            decode_event(&json!({"kind": "turn_resumed"})),
            TranscriptEvent::TurnResumed
        ));
        assert!(matches!(
            decode_event(&json!({"kind": "session_cleared"})),
            TranscriptEvent::SessionCleared
        ));
    }

    #[test]
    fn runtime_task_and_queue_events_decode() {
        // All three lifecycle kinds fold into one variant.
        for kind in [
            "runtime_task_started",
            "runtime_task_updated",
            "runtime_task_completed",
        ] {
            match decode_event(&json!({
                "kind": kind,
                "task": {"id": "task1", "kind": "agent",
                         "status": "running", "title": "Explore"}
            })) {
                TranscriptEvent::RuntimeTask { task } => {
                    assert_eq!(task.id, "task1");
                    assert!(task.is_active());
                }
                other => panic!("{kind}: {other:?}"),
            }
        }
        match decode_event(&json!({
            "kind": "message_queued",
            "message": {"id": "q1", "thread_id": "t1",
                        "message": {"parts": [{"type": "text", "text": "next"}]}}
        })) {
            TranscriptEvent::MessageQueued { message } => {
                assert_eq!(message.id, "q1");
                assert_eq!(message.thread_id, "t1");
            }
            other => panic!("{other:?}"),
        }
        match decode_event(&json!({
            "kind": "message_queue_updated",
            "message": {"id": "q1", "thread_id": "t1"}
        })) {
            TranscriptEvent::MessageQueueUpdated { message } => {
                assert_eq!(message.id, "q1");
                assert_eq!(message.message.parts.len(), 0);
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            decode_event(&json!({"kind": "message_removed", "message_id": "q1"})),
            TranscriptEvent::MessageRemoved { message_id } if message_id == "q1"
        ));
    }

    #[test]
    fn approval_resolution_and_marker_events_decode() {
        use crate::transcript::ApprovalDecision;
        match decode_event(&json!({
            "kind": "approval_resolved", "approval_id": "a1",
            "decision": {"decision": "deny", "reason": "too broad"},
            "answered_by": {"thread_id": "t9", "title": "Coordinator"}
        })) {
            TranscriptEvent::ApprovalResolved {
                approval_id,
                decision,
                answered_by,
            } => {
                assert_eq!(approval_id, "a1");
                assert!(matches!(
                    decision,
                    Some(ApprovalDecision::Deny { reason })
                        if reason.as_deref() == Some("too broad")
                ));
                assert_eq!(answered_by.map(|a| a.title).as_deref(), Some("Coordinator"));
            }
            other => panic!("{other:?}"),
        }
        // A future decision kind decodes as Unknown, not as a
        // missing decision the UI would re-prompt for.
        match decode_event(&json!({
            "kind": "approval_resolved", "approval_id": "a2",
            "decision": {"decision": "allow_for_session"}
        })) {
            TranscriptEvent::ApprovalResolved { decision, .. } => {
                assert!(matches!(decision, Some(ApprovalDecision::Unknown)));
            }
            other => panic!("{other:?}"),
        }
        match decode_event(&json!({
            "kind": "workspace_reverted",
            "commit": "abc123", "to_turn_id": "turn4"
        })) {
            TranscriptEvent::WorkspaceReverted { commit, to_turn_id } => {
                assert_eq!(commit, "abc123");
                assert_eq!(to_turn_id, "turn4");
            }
            other => panic!("{other:?}"),
        }
        match decode_event(&json!({
            "kind": "pull_request_linked",
            "link": {"owner": "efrizalde", "repo": "koko",
                     "number": 11, "reason": "created"}
        })) {
            TranscriptEvent::PullRequestLinked { link } => {
                assert_eq!(link.number, 11);
                assert_eq!(link.reason, "created");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn provider_and_settings_events_decode() {
        match decode_event(&json!({
            "kind": "turn_settings_changed",
            "provider": {"kind": "codex", "instance": "work"},
            "model": "gpt-x", "effort": "high",
            "previous_model": "gpt-w", "previous_effort": null
        })) {
            TranscriptEvent::TurnSettingsChanged {
                provider,
                model,
                previous_effort,
                ..
            } => {
                assert_eq!(provider.kind, "codex");
                assert_eq!(model.as_deref(), Some("gpt-x"));
                assert_eq!(previous_effort, None);
            }
            other => panic!("{other:?}"),
        }
        match decode_event(&json!({
            "kind": "session_transitioned",
            "from": {"kind": "claude-code", "instance": "default"},
            "to": {"kind": "codex", "instance": "default"}
        })) {
            TranscriptEvent::SessionTransitioned { from, to } => {
                assert_eq!(from.kind, "claude-code");
                assert_eq!(to.kind, "codex");
            }
            other => panic!("{other:?}"),
        }
        match decode_event(&json!({
            "kind": "provider_commands_updated",
            "commands": [{"name": "compact", "aliases": ["c"],
                          "subcommands": [{"name": "now"}]}]
        })) {
            TranscriptEvent::ProviderCommandsUpdated { commands } => {
                assert_eq!(commands[0].aliases, ["c"]);
                assert_eq!(commands[0].subcommands[0].name, "now");
            }
            other => panic!("{other:?}"),
        }
        match decode_event(&json!({
            "kind": "provider_usage_updated",
            "usage": {"context": {"used_tokens": 10, "window_tokens": 100},
                      "limits": [{"name": "5h", "used_percent": 42.5}]}
        })) {
            TranscriptEvent::ProviderUsageUpdated { usage } => {
                assert_eq!(usage.context.map(|c| c.used_tokens), Some(10));
                assert_eq!(usage.limits.as_ref().map(|l| l[0].used_percent), Some(42.5));
            }
            other => panic!("{other:?}"),
        }
        // Image events keep the media reference beside the
        // (empty) inline source.
        match decode_event(&json!({
            "kind": "image_received", "id": "img1", "source": "",
            "media": {"hash": "abc", "mime": "image/png", "size": 99,
                      "encoding": "future_encoding"}
        })) {
            TranscriptEvent::ImageReceived { media, .. } => {
                let media = media.expect("media ref");
                assert_eq!(media.hash, "abc");
                assert_eq!(media.size, 99);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn turn_completed_duration_decodes_full_u64_range() {
        match decode_event(&json!({"kind": "turn_completed", "duration_ms": u64::MAX})) {
            TranscriptEvent::TurnCompleted { duration_ms, .. } => {
                assert_eq!(duration_ms, u64::MAX);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn unknown_parts_and_decisions_never_serialize_back() {
        use crate::transcript::{ApprovalDecision, UserMessage};
        // The payload was dropped at decode; sending the part
        // back as {"type":"unknown"} would destroy it, so
        // serialization fails instead.
        let message: UserMessage = serde_json::from_value(json!({
            "parts": [{"type": "hologram", "asset": "a1"},
                      {"type": "text", "text": "hi"}]
        }))
        .unwrap();
        assert!(serde_json::to_value(&message).is_err());
        let decision: ApprovalDecision =
            serde_json::from_value(json!({"decision": "defer", "until": "tomorrow"})).unwrap();
        assert!(serde_json::to_value(&decision).is_err());
        // Known values still round-trip exactly.
        let known: UserMessage = serde_json::from_value(json!({
            "parts": [{"type": "text", "text": "hi"},
                      {"type": "attachment", "asset_id": "a1", "name": "x.png",
                       "media_type": "image/png", "size": 3}]
        }))
        .unwrap();
        assert_eq!(
            serde_json::to_value(&known).unwrap(),
            json!({"parts": [{"type": "text", "text": "hi"},
                             {"type": "attachment", "asset_id": "a1", "name": "x.png",
                              "media_type": "image/png", "size": 3}]})
        );
        assert_eq!(
            serde_json::to_value(ApprovalDecision::Deny { reason: None }).unwrap(),
            json!({"decision": "deny"})
        );
    }
}
