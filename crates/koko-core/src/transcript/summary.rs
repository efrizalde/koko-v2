//! Settled-work summary phrases and live action labels.
//! Split from `transcript.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::tool_line::{RunActivity, ToolCompletion, ToolLine, input_string, tool_line};
use super::work::WorkMember;
use super::{Block, ToolCall, TranscriptState, Value};

fn basename(path: &str) -> String {
    let base = path
        .trim_end_matches(['\\', '/'])
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(path);
    // A root path ("/", "C:\\") has no basename; naming the
    // path itself beats a dangling "Read " with no target.
    if base.is_empty() {
        path.trim().to_string()
    } else {
        base.to_string()
    }
}

pub(super) fn cut(text: &str, max: usize) -> String {
    if max == 0 {
        return String::new();
    }
    if text.chars().count() > max {
        let kept: String = text.chars().take(max - 1).collect();
        format!("{}…", kept.trim_end())
    } else {
        text.to_string()
    }
}

/// Files a read/edit call acted on, for distinct counting.
fn summary_file_keys(call: &ToolCall, detail: &str) -> Vec<String> {
    // Distinct files: one call naming the same path twice
    // (or padded) is still one file, in the phrase count
    // and in the "and N more" tail alike.
    fn distinct(paths: Vec<String>) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for path in paths {
            let path = path.trim().to_string();
            if !path.is_empty() && !out.contains(&path) {
                out.push(path);
            }
        }
        out
    }
    if let Some(changes) = call.input.get("changes").and_then(Value::as_array) {
        let paths: Vec<String> = changes
            .iter()
            .filter_map(|c| input_string(c, &["path", "file_path", "filePath"]))
            .collect();
        let paths = distinct(paths);
        if !paths.is_empty() {
            return paths;
        }
    }
    if let Some(direct) = input_string(&call.input, &["file_path", "filePath", "path"]) {
        return distinct(vec![direct]);
    }
    let detail = detail.trim();
    if detail.is_empty() || detail == "a file" {
        return Vec::new();
    }
    distinct(
        detail
            .split(", ")
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect(),
    )
}

/// "Read reserve.ts", "Ran bun test", "Searched for chunkWork": a
/// call's action with its target, or `None` when it names none.
fn action_string(call: &ToolCall, completion: ToolCompletion) -> Option<String> {
    let tl = tool_line(call, completion);
    match tl.kind {
        "read" | "edit" | "write" => {
            let keys = summary_file_keys(call, &tl.detail);
            let first = keys.first()?;
            let more = if keys.len() > 1 {
                format!(" and {} more", keys.len() - 1)
            } else {
                String::new()
            };
            Some(format!("{} {}{}", tl.verb, basename(first), more))
        }
        "command" | "search" => {
            if tl.detail.is_empty() {
                None
            } else {
                Some(format!("{} {}", tl.verb, cut(&tl.detail, 48)))
            }
        }
        _ => None,
    }
}

fn live_action(call: &ToolCall) -> String {
    if let Some(named) = action_string(call, ToolCompletion::Running) {
        return named;
    }
    let tl = tool_line(call, ToolCompletion::Running);
    if tl.detail.is_empty() {
        tl.verb
    } else {
        format!("{} {}", tl.verb, tl.detail)
    }
}

fn summary_category(kind: &str) -> &'static str {
    match kind {
        "command" => "command",
        "edit" | "write" => "edit",
        "read" => "read",
        "search" | "list" | "fetch" => "search",
        "delegate" => "agent",
        _ => "tool",
    }
}

fn summary_phrase(category: &str, count: usize) -> String {
    let plural = |one: &str| {
        if count == 1 {
            one.to_string()
        } else {
            format!("{one}s")
        }
    };
    match category {
        "command" => format!("ran {count} {}", plural("command")),
        "edit" => format!("edited {count} {}", plural("file")),
        "read" => format!("read {count} {}", plural("file")),
        "search" => format!("searched {count} {}", plural("time")),
        "agent" => format!("delegated {count} {}", plural("task")),
        _ => format!("used {count} {}", plural("tool")),
    }
}

/// "edited 2 files", "ran 3 commands", … in summary order; reads and
/// edits count distinct files.
fn summary_phrases(settled: &[&ToolCall]) -> Vec<String> {
    const ORDER: [&str; 6] = ["edit", "command", "read", "search", "agent", "tool"];
    let mut counts: Vec<(&str, usize)> = Vec::new();
    let mut file_keys: Vec<(&str, Vec<String>)> = Vec::new();
    for call in settled {
        let tl = tool_line(call, ToolCompletion::Complete);
        let category = summary_category(tl.kind);
        if category == "read" || category == "edit" {
            let keys = summary_file_keys(call, &tl.detail);
            if !keys.is_empty() {
                match file_keys.iter_mut().find(|(c, _)| *c == category) {
                    Some((_, seen)) => {
                        for key in keys {
                            if !seen.contains(&key) {
                                seen.push(key);
                            }
                        }
                    }
                    None => file_keys.push((category, keys)),
                }
                continue;
            }
        }
        match counts.iter_mut().find(|(c, _)| *c == category) {
            Some((_, n)) => *n += 1,
            None => counts.push((category, 1)),
        }
    }
    for (category, keys) in file_keys {
        match counts.iter_mut().find(|(c, _)| *c == category) {
            Some((_, n)) => *n += keys.len(),
            None => counts.push((category, keys.len())),
        }
    }
    ORDER
        .iter()
        .filter_map(|category| {
            counts
                .iter()
                .find(|(c, _)| c == category)
                .filter(|(_, n)| *n > 0)
                .map(|(_, n)| summary_phrase(category, *n))
        })
        .collect()
}

fn join_summary_phrases(phrases: &[String]) -> String {
    if phrases.is_empty() {
        return "Used tools".to_string();
    }
    let text = phrases.join(" · ");
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => text,
    }
}

fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().collect::<String>() + chars.as_str(),
        None => text.to_string(),
    }
}

pub(super) fn upper_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => text.to_string(),
    }
}

/// The newest thing still happening in a run: a call in flight, or
/// reasoning still streaming.
fn run_live_tail(
    state: &TranscriptState,
    members: &[WorkMember],
    activity: RunActivity,
) -> Option<String> {
    let running = activity.is_running();
    let waiting = activity.is_waiting();
    for member in members.iter().rev() {
        match member {
            WorkMember::Block(idx) => match &state.blocks[*idx] {
                Block::Tool { call, complete, .. } if !complete => {
                    return Some(live_action(call));
                }
                Block::Assistant {
                    text,
                    thinking_complete,
                    complete,
                    ..
                } if running && !complete && !thinking_complete && text.is_empty() => {
                    return Some("Thinking".to_string());
                }
                _ => {}
            },
            WorkMember::AssistantThinking(idx) => {
                if let Block::Assistant {
                    text,
                    thinking_complete,
                    complete,
                    ..
                } = &state.blocks[*idx]
                    && running
                    && !complete
                    && !thinking_complete
                    && text.is_empty()
                {
                    return Some("Thinking".to_string());
                }
            }
            _ => {}
        }
    }
    if waiting {
        Some("Thinking".to_string())
    } else {
        None
    }
}

/// A run's summary line: settled counts, the live tail, failures apart.
pub(super) fn run_summary(
    state: &TranscriptState,
    members: &[WorkMember],
    activity: RunActivity,
) -> (String, String, String) {
    let mut settled: Vec<&ToolCall> = Vec::new();
    let mut failed = 0usize;
    let mut background = 0usize;
    let mut thought = false;
    for member in members {
        match member {
            WorkMember::Block(idx) => match &state.blocks[*idx] {
                Block::Tool {
                    call,
                    complete,
                    is_error,
                    ..
                } => {
                    if *is_error {
                        failed += 1;
                    } else if *complete {
                        settled.push(call);
                    }
                }
                Block::RuntimeTask { .. } => background += 1,
                Block::Assistant { thinking, .. }
                    if thinking.as_ref().is_some_and(|t| !t.trim().is_empty()) =>
                {
                    thought = true;
                }
                _ => {}
            },
            WorkMember::AssistantThinking(_) | WorkMember::AnswerThinking => thought = true,
            WorkMember::AssistantText(_) => {}
        }
    }
    let live = run_live_tail(state, members, activity);
    let sole = if settled.is_empty() {
        None
    } else {
        let first = action_string(settled[0], ToolCompletion::Complete);
        match first {
            Some(action)
                if settled.iter().all(|c| {
                    action_string(c, ToolCompletion::Complete).as_deref() == Some(action.as_str())
                }) =>
            {
                Some(action)
            }
            _ => None,
        }
    };
    let mut phrases = match sole {
        Some(action) => vec![action],
        None => summary_phrases(&settled),
    };
    if background > 0 {
        phrases.push(format!(
            "started {background} background {}",
            if background == 1 { "task" } else { "tasks" }
        ));
    }
    let label = if !phrases.is_empty() {
        join_summary_phrases(&phrases)
    } else if live.is_none() && failed == 0 {
        if thought {
            "Thought".to_string()
        } else {
            "Used tools".to_string()
        }
    } else {
        String::new()
    };
    let live_out = live.map_or_else(String::new, |l| {
        if label.is_empty() {
            upper_first(&l)
        } else {
            lower_first(&l)
        }
    });
    let failed_out = if failed == 0 {
        String::new()
    } else if !label.is_empty() || !live_out.is_empty() {
        format!("{failed} failed")
    } else if failed == 1 {
        "1 call failed".to_string()
    } else {
        format!("{failed} calls failed")
    };
    (label, live_out, failed_out)
}

/// A failed call's row label: "Failed to search for markPaid …".
pub(super) fn failed_tool_label(tl: &ToolLine) -> String {
    if tl.kind == "other" {
        return if tl.detail.is_empty() {
            "Tool call failed".to_string()
        } else {
            format!("Failed to use {}", tl.detail)
        };
    }
    let action = match tl.kind {
        "command" => "run a command",
        "read" => "read",
        "search" => "search",
        "list" => "list",
        "write" => "write",
        "edit" => "edit",
        "fetch" => "fetch",
        "delegate" => "delegate",
        _ => "use the tool",
    };
    if tl.detail.is_empty() {
        format!("Failed to {action}")
    } else {
        format!("Failed to {action} {}", tl.detail)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cut_caps_at_max_chars_including_zero_and_one() {
        assert_eq!(cut("hello", 10), "hello");
        assert_eq!(cut("hello", 5), "hello");
        assert_eq!(cut("hello", 4), "hel\u{2026}");
        assert_eq!(cut("hello", 1), "\u{2026}");
        // A zero cap keeps nothing; it must not underflow
        // the kept-char count.
        assert_eq!(cut("hello", 0), "");
        assert_eq!(cut("", 0), "");
        // The cap counts chars, not bytes, and the ellipsis
        // replaces the last kept char's slot.
        assert_eq!(cut("\u{e9}\u{e9}\u{e9}", 2), "\u{e9}\u{2026}");
        // Trailing space before the cut is trimmed, so the
        // ellipsis never dangles after a blank.
        assert_eq!(cut("ab cd", 4), "ab\u{2026}");
    }

    #[test]
    fn summary_file_keys_count_each_file_once() {
        // The same path named twice in one call (padded or
        // not) is one distinct file; the detail fallback
        // dedupes the same way.
        let call = ToolCall {
            id: "c1".to_string(),
            name: "Edit".to_string(),
            input: serde_json::json!({"changes": [
                {"path": "src/a.rs"},
                {"path": " src/a.rs "},
                {"file_path": "src/b.rs"},
                {"path": "src/b.rs"}
            ]}),
            parent_id: None,
        };
        assert_eq!(
            summary_file_keys(&call, ""),
            ["src/a.rs".to_string(), "src/b.rs".to_string()]
        );
        assert_eq!(summary_phrases(&[&call]), ["edited 2 files"]);
        let bare = ToolCall {
            input: serde_json::json!({}),
            ..call
        };
        assert_eq!(
            summary_file_keys(&bare, "a.rs, a.rs,  b.rs "),
            ["a.rs".to_string(), "b.rs".to_string()]
        );
    }

    #[test]
    fn basename_of_root_path_names_the_path() {
        // A root has no basename; the summary must not read
        // "Read " with the target dropped.
        assert_eq!(basename("/"), "/");
        assert_eq!(basename("src/"), "src");
        assert_eq!(basename("src/main.rs"), "main.rs");
        assert_eq!(basename(r"C:\work\main.rs"), "main.rs");
        let call = ToolCall {
            id: "c1".to_string(),
            name: "Read".to_string(),
            input: serde_json::json!({"file_path": "/"}),
            parent_id: None,
        };
        assert_eq!(
            action_string(&call, ToolCompletion::Complete).as_deref(),
            Some("Read /")
        );
    }
}
