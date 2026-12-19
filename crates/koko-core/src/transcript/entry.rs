//! Snapshot-entry conversion to blocks, plus user-message text, attachment, and origin helpers.
//! Split from `transcript.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{Block, ContentPart, EventOrigin, MarkerKind, TranscriptEntry, UserMessage, Value};

/// Converts a snapshot entry to a block (non-root assistant/image
/// entries are activity, not transcript rows).
#[must_use]
pub fn entry_to_block(entry: &TranscriptEntry) -> Option<Block> {
    Some(match entry {
        TranscriptEntry::User {
            id,
            turn_id,
            seq,
            message,
            at,
        } => Block::User {
            id: id.clone(),
            turn_id: turn_id.clone(),
            seq: *seq,
            at: at.clone(),
            message: message.clone(),
        },
        TranscriptEntry::Assistant { .. }
        | TranscriptEntry::ToolCall { .. }
        | TranscriptEntry::Image { .. } => return content_entry_to_block(entry),
        TranscriptEntry::Approval {
            turn_id,
            seq,
            approval,
            decision,
            auto,
        } => Block::Approval {
            turn_id: turn_id.clone(),
            seq: *seq,
            approval: approval.clone(),
            decision: decision.clone(),
            auto: *auto,
            answered_by: None,
        },
        TranscriptEntry::TurnSummary {
            turn_id,
            seq,
            stop_reason,
            usage,
            cost_usd,
            duration_ms,
            terminal_message_id,
            error,
            problem,
            at,
        } => Block::TurnEnd {
            turn_id: turn_id.clone(),
            seq: *seq,
            at: at.clone(),
            stop_reason: *stop_reason,
            usage: *usage,
            cost_usd: *cost_usd,
            duration_ms: *duration_ms,
            terminal_message_id: terminal_message_id.clone(),
            error: error.clone(),
            problem: problem.clone(),
        },
        TranscriptEntry::RuntimeTask {
            turn_id, seq, task, ..
        } => Block::RuntimeTask {
            turn_id: turn_id.clone(),
            seq: *seq,
            task: task.clone(),
        },
        TranscriptEntry::Notice {
            turn_id,
            seq,
            level,
            text,
            data,
            problem,
            at,
        } => Block::Notice {
            turn_id: turn_id.clone(),
            seq: *seq,
            at: at.clone(),
            level: *level,
            text: text.clone(),
            data: data.clone(),
            problem: problem.clone(),
        },
        TranscriptEntry::Visual { .. }
        | TranscriptEntry::BrowserOpen { .. }
        | TranscriptEntry::Reverted { .. }
        | TranscriptEntry::OutsideRepoChanged { .. }
        | TranscriptEntry::PullRequestLinked { .. } => marker_entry_to_block(entry),
        TranscriptEntry::Rotation { .. }
        | TranscriptEntry::SessionCleared { .. }
        | TranscriptEntry::SettingsChanged { .. }
        | TranscriptEntry::History { .. } => rotation_entry_to_block(entry),
        TranscriptEntry::Unknown { .. } => return None,
    })
}

/// Converts assistant/tool/image entries to blocks (non-root
/// output is activity, not transcript rows).
fn content_entry_to_block(entry: &TranscriptEntry) -> Option<Block> {
    Some(match entry {
        TranscriptEntry::Assistant {
            id,
            turn_id,
            seq,
            origin,
            segment,
            text,
            thinking,
            thinking_complete,
            complete,
            at,
        } => {
            if !origin.is_root() {
                return None;
            }
            Block::Assistant {
                id: id.clone(),
                segment: *segment,
                turn_id: turn_id.clone(),
                seq: *seq,
                at: at.clone(),
                text: text.clone(),
                thinking: thinking.clone(),
                thinking_complete: *thinking_complete,
                complete: *complete,
            }
        }
        TranscriptEntry::ToolCall {
            turn_id,
            seq,
            origin,
            call,
            output,
            output_omitted,
            stream_omitted,
            is_error,
            complete,
            at,
            mcp_app,
        } => {
            if !origin.is_root() {
                return None;
            }
            Block::Tool {
                turn_id: turn_id.clone(),
                seq: *seq,
                at: at.clone(),
                call: call.clone(),
                output: output.clone(),
                stream: String::new(),
                output_omitted: *output_omitted,
                stream_omitted: *stream_omitted,
                is_error: *is_error,
                complete: *complete,
                mcp_app: mcp_app.clone(),
            }
        }
        TranscriptEntry::Image {
            id,
            turn_id,
            seq,
            origin,
            source,
            media,
            at,
        } => {
            if !origin.is_root() {
                return None;
            }
            Block::Image {
                id: id.clone(),
                turn_id: turn_id.clone(),
                seq: *seq,
                at: at.clone(),
                source: source.clone(),
                media: media.clone(),
            }
        }
        _ => return None,
    })
}

/// Converts visual/divider/link entries to blocks.
fn marker_entry_to_block(entry: &TranscriptEntry) -> Block {
    match entry {
        TranscriptEntry::Visual {
            turn_id,
            seq,
            visual,
            ..
        } => Block::Visual {
            turn_id: turn_id.clone(),
            seq: *seq,
            visual: visual.clone(),
        },
        TranscriptEntry::BrowserOpen {
            turn_id,
            seq,
            request,
            resolution,
            at,
        } => Block::Marker {
            turn_id: turn_id.clone(),
            seq: *seq,
            at: at.clone(),
            kind: MarkerKind::BrowserOpen {
                host: request
                    .get("host")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                resolved: resolution.is_some(),
            },
        },
        TranscriptEntry::Reverted {
            turn_id,
            seq,
            commit,
            at,
        } => Block::Marker {
            turn_id: turn_id.clone(),
            seq: *seq,
            at: at.clone(),
            kind: MarkerKind::Reverted {
                commit: commit.clone(),
            },
        },
        TranscriptEntry::OutsideRepoChanged {
            turn_id,
            seq,
            repos,
            at,
        } => Block::Marker {
            turn_id: turn_id.clone(),
            seq: *seq,
            at: at.clone(),
            kind: MarkerKind::OutsideRepoChanged {
                names: repos
                    .iter()
                    .filter_map(|r| r.get("name").and_then(Value::as_str))
                    .map(str::to_string)
                    .collect(),
            },
        },
        TranscriptEntry::PullRequestLinked {
            turn_id,
            seq,
            link,
            at,
        } => Block::Marker {
            turn_id: turn_id.clone(),
            seq: *seq,
            at: at.clone(),
            kind: MarkerKind::PullRequest { link: link.clone() },
        },
        _ => Block::Marker {
            turn_id: entry.turn_id().to_string(),
            seq: entry.seq(),
            at: String::new(),
            kind: MarkerKind::SessionCleared,
        },
    }
}

/// Converts rotation/settings/history entries to marker blocks.
fn rotation_entry_to_block(entry: &TranscriptEntry) -> Block {
    match entry {
        TranscriptEntry::Rotation {
            turn_id,
            seq,
            reason,
            pending,
            used_tokens,
            window_tokens,
            at,
            ..
        } => Block::Marker {
            turn_id: turn_id.clone(),
            seq: *seq,
            at: at.clone(),
            kind: MarkerKind::Rotation {
                reason: reason.clone(),
                pending: *pending,
                used_tokens: *used_tokens,
                window_tokens: *window_tokens,
            },
        },
        TranscriptEntry::SessionCleared { turn_id, seq, at } => Block::Marker {
            turn_id: turn_id.clone(),
            seq: *seq,
            at: at.clone(),
            kind: MarkerKind::SessionCleared,
        },
        TranscriptEntry::SettingsChanged {
            turn_id,
            seq,
            provider,
            model,
            effort,
            at,
            ..
        } => Block::Marker {
            turn_id: turn_id.clone(),
            seq: *seq,
            at: at.clone(),
            kind: MarkerKind::SettingsChanged {
                provider: crate::sidebar::provider_label(&provider.kind).to_string(),
                model: model.clone(),
                effort: effort.clone(),
            },
        },
        TranscriptEntry::History {
            turn_id,
            seq,
            from_machine_name,
            from_title,
            items,
            omitted,
            at,
        } => Block::Marker {
            turn_id: turn_id.clone(),
            seq: *seq,
            at: at.clone(),
            kind: MarkerKind::History {
                from_machine_name: from_machine_name.clone(),
                from_title: from_title.clone(),
                items: items.clone(),
                omitted: *omitted,
            },
        },
        _ => Block::Marker {
            turn_id: entry.turn_id().to_string(),
            seq: entry.seq(),
            at: String::new(),
            kind: MarkerKind::SessionCleared,
        },
    }
}

/// User-message text for rendering: text parts joined, mentions
/// inlined as `@path`, system rows excluded (they render apart).
#[must_use]
pub fn user_text(message: &UserMessage) -> String {
    let mut out = String::new();
    for part in &message.parts {
        match part {
            ContentPart::Text { text } => out.push_str(text),
            ContentPart::FileMention { path } => {
                out.push('@');
                out.push_str(path);
            }
            ContentPart::Mention {
                name, display_name, ..
            } => {
                out.push('@');
                out.push_str(display_name.as_deref().unwrap_or(name));
            }
            ContentPart::Skill { name, .. } => {
                out.push('$');
                out.push_str(name);
            }
            _ => {}
        }
    }
    out
}

/// Whether a user message is a system row (renders small, not a
/// bubble).
#[must_use]
pub fn system_row_text(message: &UserMessage) -> Option<String> {
    message.parts.iter().find_map(|part| match part {
        ContentPart::SystemRow { text, .. } => Some(text.clone()),
        _ => None,
    })
}

/// Attachment chips of a user message: (name, `media_type`, `asset_id`).
#[must_use]
pub fn user_attachments(message: &UserMessage) -> Vec<(String, String, String)> {
    message
        .parts
        .iter()
        .filter_map(|part| match part {
            ContentPart::Attachment {
                asset_id,
                name,
                media_type,
                ..
            } => Some((name.clone(), media_type.clone(), asset_id.clone())),
            _ => None,
        })
        .collect()
}

/// Image sources in a user message (rendered as thumbnails
/// above the bubble): inline data URLs and media assets.
#[must_use]
pub fn user_images(message: &UserMessage) -> Vec<String> {
    message
        .parts
        .iter()
        .filter_map(|part| match part {
            ContentPart::Image { media_type, data } => {
                Some(format!("data:{media_type};base64,{data}"))
            }
            ContentPart::Media { media } => Some(format!("asset:{}", media.hash)),
            _ => None,
        })
        .collect()
}

/// Whether a block is root-origin assistant output (helper for
/// grouping; blocks only ever hold root output).
#[must_use]
pub fn is_root(origin: &EventOrigin) -> bool {
    origin.is_root()
}
