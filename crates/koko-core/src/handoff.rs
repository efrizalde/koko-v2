//! Agent hand-off seed builder (M5): the text transcript a new
//! thread is seeded with when a conversation is handed to
//! another agent, plus target-provider validation.
//!
//! The seed is a verbatim preamble followed by `User:` /
//! `Assistant:` / `Tool {name}:` lines in transcript order; tool
//! inputs are clipped to 200 characters. There is no hand-off
//! RPC — the data layer seeds `threads.create` with this text
//! in the same project.

use koko_protocol::transcript::{ContentPart, UserMessage};
use serde_json::Value;

use crate::transcript::{Block, TranscriptState, system_row_text, user_text};

/// Verbatim hand-off preamble lines.
pub const HANDOFF_PREAMBLE: [&str; 3] = [
    "You are taking over a coding session that another agent started in this repository. Continue from where it left off.",
    "Do not redo completed work. Read the transcript, then ask what to do next if the last request is already done.",
    "Transcript so far:",
];

/// Tool inputs in the seed are clipped to this many characters.
pub const HANDOFF_TOOL_INPUT_CHARS: usize = 200;

/// Why a hand-off target was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HandoffError {
    /// The target is the thread's current provider.
    SameProvider,
    /// The target provider is not available in this environment.
    NotAvailable,
}

impl std::fmt::Display for HandoffError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SameProvider => write!(f, "Choose a different agent to hand off to."),
            Self::NotAvailable => {
                write!(f, "No other agent is installed in this environment.")
            }
        }
    }
}

impl std::error::Error for HandoffError {}

fn handoff_user_text(message: &UserMessage) -> String {
    if system_row_text(message).is_some() {
        return String::new();
    }
    let mut out = user_text(message);
    if out.trim().is_empty() {
        // Whitespace-only text must not prefix the seeded body,
        // and separate thread messages stay separate lines
        // instead of running together.
        out.clear();
        for part in &message.parts {
            if let ContentPart::ThreadMessage { body, .. } = part {
                // A blank relayed body contributes no line:
                // it must not prefix or trail the real ones.
                if body.trim().is_empty() {
                    continue;
                }
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(body);
            }
        }
    }
    out
}

fn tool_input_text(input: &Value) -> String {
    let raw = match input {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => serde_json::to_string(other).unwrap_or_default(),
    };
    raw.chars().take(HANDOFF_TOOL_INPUT_CHARS).collect()
}

/// One seed line for a block, when the block contributes to the
/// hand-off transcript.
fn seed_line(block: &Block) -> Option<String> {
    match block {
        Block::User { message, .. } => {
            let text = handoff_user_text(message);
            if text.trim().is_empty() {
                None
            } else {
                Some(format!("User: {text}"))
            }
        }
        Block::Assistant { text, .. } => {
            if text.trim().is_empty() {
                None
            } else {
                Some(format!("Assistant: {text}"))
            }
        }
        Block::Tool { call, .. } => {
            let input = tool_input_text(&call.input);
            // Padding is not part of the tool name, and a
            // whitespace-only input is no input (bare line,
            // like null/empty) rather than trailing blanks.
            // A blank name names no tool: the line would
            // seed as `Tool :` noise, so it contributes
            // nothing, like an empty text block.
            let name = call.name.trim();
            if name.is_empty() {
                return None;
            }
            if input.trim().is_empty() {
                Some(format!("Tool {name}:"))
            } else {
                Some(format!("Tool {name}: {input}"))
            }
        }
        _ => None,
    }
}

/// Builds the hand-off seed text from transcript blocks.
#[must_use]
pub fn build_handoff_seed(blocks: &[Block]) -> String {
    let mut out = HANDOFF_PREAMBLE.join("\n");
    out.push('\n');
    for block in blocks {
        if let Some(line) = seed_line(block) {
            out.push('\n');
            out.push_str(&line);
        }
    }
    out
}

/// Builds the hand-off seed for an open thread's state.
#[must_use]
pub fn handoff_seed_for_thread(state: &TranscriptState) -> String {
    build_handoff_seed(&state.blocks)
}

/// Hand-off target providers: available providers other than the
/// current one, deduplicated, in the given order.
#[must_use]
pub fn handoff_targets<'a>(
    available: impl IntoIterator<Item = &'a str>,
    current: &str,
) -> Vec<&'a str> {
    let mut targets: Vec<&str> = Vec::new();
    for provider in available {
        // A blank provider names no agent to hand off to,
        // and padding is not identity: " codex " is the
        // current provider / a duplicate, offered trimmed.
        let provider = provider.trim();
        if !provider.is_empty() && provider != current.trim() && !targets.contains(&provider) {
            targets.push(provider);
        }
    }
    targets
}

/// Validates a chosen hand-off target.
///
/// # Errors
///
/// Returns [`HandoffError::SameProvider`] when `target` is the
/// current provider and [`HandoffError::NotAvailable`] when it
/// is not in `available`.
pub fn validate_handoff_target(
    target: &str,
    current: &str,
    available: &[&str],
) -> Result<(), HandoffError> {
    if target.trim() == current.trim() && !target.trim().is_empty() {
        return Err(HandoffError::SameProvider);
    }
    // A blank target is unavailable even if a malformed
    // catalog lists it; padding does not make a listed
    // provider a different one.
    if target.trim().is_empty() || !available.iter().any(|a| a.trim() == target.trim()) {
        return Err(HandoffError::NotAvailable);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use koko_protocol::transcript::{ToolCall, UserMessage};
    use serde_json::json;

    fn user_block(text: &str) -> Block {
        Block::User {
            id: "m1".to_string(),
            turn_id: "turn1".to_string(),
            seq: 1,
            at: String::new(),
            message: UserMessage {
                parts: vec![ContentPart::Text {
                    text: text.to_string(),
                }],
            },
        }
    }

    fn assistant_block(text: &str) -> Block {
        Block::Assistant {
            id: "a1".to_string(),
            segment: 0,
            turn_id: "turn1".to_string(),
            seq: 2,
            at: String::new(),
            text: text.to_string(),
            thinking: Some("private reasoning".to_string()),
            thinking_complete: true,
            complete: true,
        }
    }

    fn tool_block(input: Value) -> Block {
        Block::Tool {
            turn_id: "turn1".to_string(),
            seq: 3,
            at: String::new(),
            call: ToolCall {
                id: "c1".to_string(),
                name: "Bash".to_string(),
                input,
                parent_id: None,
            },
            output: Some(json!("secret output")),
            stream: String::new(),
            output_omitted: false,
            stream_omitted: false,
            is_error: false,
            complete: true,
            mcp_app: None,
        }
    }

    #[test]
    fn seed_has_verbatim_preamble_and_lines() {
        let blocks = vec![
            user_block("fix the checkout bug"),
            assistant_block("Looking into it."),
            tool_block(json!({"command": "bun test"})),
        ];
        let seed = build_handoff_seed(&blocks);
        assert!(seed.starts_with(
            "You are taking over a coding session that another agent started in this repository. Continue from where it left off.\nDo not redo completed work. Read the transcript, then ask what to do next if the last request is already done.\nTranscript so far:"
        ));
        assert!(seed.contains("\nUser: fix the checkout bug"));
        assert!(seed.contains("\nAssistant: Looking into it."));
        assert!(seed.contains("\nTool Bash: {\"command\":\"bun test\"}"));
        // Reasoning and tool output stay out of the seed.
        assert!(!seed.contains("private reasoning"));
        assert!(!seed.contains("secret output"));
    }

    #[test]
    fn tool_input_is_clipped_to_200_chars() {
        let long = "x".repeat(500);
        let seed = build_handoff_seed(&[tool_block(json!({"command": long}))]);
        let tool_line = seed.lines().find(|l| l.starts_with("Tool Bash:")).unwrap();
        let input = tool_line.strip_prefix("Tool Bash: ").unwrap();
        assert_eq!(input.chars().count(), HANDOFF_TOOL_INPUT_CHARS);
    }

    #[test]
    fn system_rows_and_empty_blocks_are_skipped() {
        let system = Block::User {
            id: "m0".to_string(),
            turn_id: "turn1".to_string(),
            seq: 0,
            at: String::new(),
            message: UserMessage {
                parts: vec![ContentPart::SystemRow {
                    kind: "schedule".to_string(),
                    text: "scheduled".to_string(),
                }],
            },
        };
        let seed = build_handoff_seed(&[system, assistant_block("   ")]);
        assert!(!seed.contains("scheduled"));
        assert!(!seed.contains("Assistant:"));
    }

    #[test]
    fn targets_exclude_current_and_validate() {
        let available = ["claude-code", "codex", "codex", "opencode"];
        assert_eq!(
            handoff_targets(available, "claude-code"),
            vec!["codex", "opencode"]
        );
        assert!(validate_handoff_target("codex", "claude-code", &available).is_ok());
        assert_eq!(
            validate_handoff_target("claude-code", "claude-code", &available),
            Err(HandoffError::SameProvider)
        );
        assert_eq!(
            validate_handoff_target("cursor", "claude-code", &available),
            Err(HandoffError::NotAvailable)
        );
    }

    #[test]
    fn seed_for_empty_thread_is_preamble_only() {
        let state = TranscriptState::default();
        assert_eq!(
            handoff_seed_for_thread(&state),
            format!("{}\n", HANDOFF_PREAMBLE.join("\n"))
        );
        // Same-provider wins even when the target is also unknown.
        assert_eq!(
            validate_handoff_target("codex", "codex", &[]),
            Err(HandoffError::SameProvider)
        );
        assert_eq!(handoff_targets([], "codex").len(), 0);
        assert_eq!(handoff_targets(["codex"], "codex"), Vec::<&str>::new());
    }

    #[test]
    fn tool_input_shapes_and_unicode_clip() {
        // Null input renders as a bare tool line; strings pass
        // through unquoted; other JSON is compact-serialized.
        let seed = build_handoff_seed(&[tool_block(Value::Null)]);
        assert!(seed.contains("\nTool Bash:\n") || seed.ends_with("\nTool Bash:"));
        let seed = build_handoff_seed(&[tool_block(json!("plain text"))]);
        assert!(seed.contains("\nTool Bash: plain text"));
        let seed = build_handoff_seed(&[tool_block(json!(42))]);
        assert!(seed.contains("\nTool Bash: 42"));
        // Clipping counts characters, never splitting a
        // multi-byte character at the boundary.
        let seed = build_handoff_seed(&[tool_block(json!("\u{1f600}".repeat(300)))]);
        let line = seed.lines().find(|l| l.starts_with("Tool Bash:")).unwrap();
        let input = line.strip_prefix("Tool Bash: ").unwrap();
        assert_eq!(input.chars().count(), HANDOFF_TOOL_INPUT_CHARS);
        assert!(input.chars().all(|c| c == '\u{1f600}'));
    }

    #[test]
    fn thread_message_body_seeds_when_no_text_parts() {
        let block = Block::User {
            id: "m2".to_string(),
            turn_id: "turn1".to_string(),
            seq: 4,
            at: String::new(),
            message: UserMessage {
                parts: vec![ContentPart::ThreadMessage {
                    message_id: "tm1".to_string(),
                    from_thread_id: Some("t9".to_string()),
                    from_title: "Other".to_string(),
                    purpose: String::new(),
                    reply_to: None,
                    body: "results are in".to_string(),
                }],
            },
        };
        let seed = build_handoff_seed(&[block]);
        assert!(seed.contains("\nUser: results are in"));
    }
    fn thread_message_block(text: Option<&str>, bodies: &[&str]) -> Block {
        let mut parts: Vec<ContentPart> = text
            .map(|text| ContentPart::Text {
                text: text.to_string(),
            })
            .into_iter()
            .collect();
        parts.extend(
            bodies
                .iter()
                .enumerate()
                .map(|(index, body)| ContentPart::ThreadMessage {
                    message_id: format!("tm{index}"),
                    from_thread_id: None,
                    from_title: "Other".to_string(),
                    purpose: String::new(),
                    reply_to: None,
                    body: (*body).to_string(),
                }),
        );
        Block::User {
            id: "m3".to_string(),
            turn_id: "turn1".to_string(),
            seq: 5,
            at: String::new(),
            message: UserMessage { parts },
        }
    }

    #[test]
    fn thread_message_bodies_stay_separate_lines() {
        // Two relayed messages must not run together, and
        // whitespace-only typed text must not prefix them.
        let seed = build_handoff_seed(&[thread_message_block(
            Some("   "),
            &["first result", "second result"],
        )]);
        assert!(
            seed.contains("\nUser: first result\nsecond result"),
            "{seed}"
        );
        // Typed text wins: relayed bodies are not duplicated
        // alongside it.
        let seed = build_handoff_seed(&[thread_message_block(
            Some("my own words"),
            &["relayed body"],
        )]);
        assert!(seed.contains("\nUser: my own words"), "{seed}");
        assert!(!seed.contains("relayed body"), "{seed}");
    }

    #[test]
    fn error_display_and_empty_tool_input() {
        assert_eq!(
            HandoffError::SameProvider.to_string(),
            "Choose a different agent to hand off to."
        );
        assert_eq!(
            HandoffError::NotAvailable.to_string(),
            "No other agent is installed in this environment."
        );
        // An empty-string input is a bare tool line, like null;
        // booleans and arrays serialize compactly.
        let seed = build_handoff_seed(&[tool_block(json!(""))]);
        assert!(seed.ends_with("\nTool Bash:"), "{seed}");
        let seed = build_handoff_seed(&[tool_block(json!(true))]);
        assert!(seed.contains("\nTool Bash: true"), "{seed}");
        let seed = build_handoff_seed(&[tool_block(json!(["a", 1]))]);
        assert!(seed.contains("\nTool Bash: [\"a\",1]"), "{seed}");
        // Targets keep first-seen order and case is exact.
        assert_eq!(
            handoff_targets(["Codex", "codex", "Codex"], "codex"),
            vec!["Codex"]
        );
    }

    #[test]
    fn blank_providers_are_not_handoff_targets() {
        // A blank catalog entry names no agent: it is never
        // offered and never validates, even when listed.
        assert_eq!(
            handoff_targets(["", "  ", "codex"], "claude-code"),
            vec!["codex"]
        );
        assert_eq!(
            validate_handoff_target("", "claude-code", &["", "codex"]),
            Err(HandoffError::NotAvailable)
        );
        assert_eq!(
            validate_handoff_target("  ", "claude-code", &["  ", "codex"]),
            Err(HandoffError::NotAvailable)
        );
    }

    #[test]
    fn padded_providers_are_the_same_provider() {
        assert_eq!(
            handoff_targets(
                [" codex ", "codex", " claude-code", "cursor"],
                "claude-code"
            ),
            vec!["codex", "cursor"]
        );
        assert_eq!(
            validate_handoff_target(" codex ", "claude-code", &["codex"]),
            Ok(())
        );
        assert_eq!(
            validate_handoff_target("codex", " codex ", &["codex", "cursor"]),
            Err(HandoffError::SameProvider)
        );
    }

    #[test]
    fn blank_relayed_bodies_and_padded_tool_lines() {
        // Blank relayed bodies contribute no line: they must
        // not prefix or trail the real bodies with blanks.
        let seed = build_handoff_seed(&[thread_message_block(
            None,
            &["  ", "first result", "", "second result", " "],
        )]);
        assert!(
            seed.contains("\nUser: first result\nsecond result"),
            "{seed}"
        );
        assert!(!seed.contains("second result\n"), "{seed}");
        // All-blank bodies seed no user line at all.
        let seed = build_handoff_seed(&[thread_message_block(None, &["", "  "])]);
        assert!(!seed.contains("User:"), "{seed}");

        // A padded tool name trims; a whitespace-only input
        // is a bare tool line like null/empty.
        let mut block = tool_block(json!("   "));
        if let Block::Tool { call, .. } = &mut block {
            call.name = " Bash ".to_string();
        }
        let seed = build_handoff_seed(&[block]);
        assert!(seed.ends_with("\nTool Bash:"), "{seed}");
    }

    #[test]
    fn blank_tool_name_seeds_no_line() {
        // A blank tool name names no tool: the seed must
        // not carry a `Tool :` noise line, with or without
        // input; real tool lines still seed.
        for name in ["", "   "] {
            let mut block = tool_block(json!({"command": "bun test"}));
            if let Block::Tool { call, .. } = &mut block {
                call.name = name.to_string();
            }
            let seed = build_handoff_seed(&[block, tool_block(json!(null))]);
            assert!(!seed.contains("Tool :"), "{seed}");
            assert!(seed.ends_with("\nTool Bash:"), "{seed}");
        }
    }
}
