//! Tool activity lines and tool-output text.
//! Split from `transcript.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{ToolCall, Value};

// ---------------------------------------------------------------------------
// Tool activity lines
// ---------------------------------------------------------------------------

/// Whether a tool call has finished (verb tense for its row).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolCompletion {
    /// The call settled; past tense.
    Complete,
    /// The call is still in flight; present tense.
    Running,
}

/// Whether the turn owning a work block is still running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TurnActivity {
    Running,
    Settled,
}

impl TurnActivity {
    pub(super) fn is_running(self) -> bool {
        matches!(self, Self::Running)
    }
}

/// A folded run's activity: settled, running with live work, or
/// running and waiting on the next step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RunActivity {
    Settled,
    Running,
    Waiting,
}

impl RunActivity {
    pub(super) fn is_running(self) -> bool {
        matches!(self, Self::Running | Self::Waiting)
    }

    pub(super) fn is_waiting(self) -> bool {
        matches!(self, Self::Waiting)
    }
}

/// Whether a thinking row is live or settled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ThinkingState {
    Live,
    Settled,
}

/// Which segment of an assistant message a delta extends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SegmentKind {
    Text,
    Thinking,
}

/// How a tool result was delivered (truncated and/or failed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ToolResultFlags {
    pub(super) omitted: bool,
    pub(super) is_error: bool,
}

/// A tool row's verb + detail.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolLine {
    /// Activity kind (`command`/`read`/`edit`/...).
    pub kind: &'static str,
    /// Verb ("Ran", "Reading", ...).
    pub verb: String,
    /// Detail text (path, command, query...).
    pub detail: String,
    /// Detail renders in mono.
    pub mono: bool,
}

pub(super) fn verb(kind: &str, completion: ToolCompletion) -> &'static str {
    match (kind, completion) {
        ("command", ToolCompletion::Complete) => "Ran",
        ("command", ToolCompletion::Running) => "Running",
        ("read", ToolCompletion::Complete) => "Read",
        ("read", ToolCompletion::Running) => "Reading",
        ("search", ToolCompletion::Complete) => "Searched",
        ("search", ToolCompletion::Running) => "Searching",
        ("list", ToolCompletion::Complete) => "Listed",
        ("list", ToolCompletion::Running) => "Listing",
        ("write", ToolCompletion::Complete) => "Wrote",
        ("write", ToolCompletion::Running) => "Writing",
        ("edit", ToolCompletion::Complete) => "Edited",
        ("edit", ToolCompletion::Running) => "Editing",
        ("fetch", ToolCompletion::Complete) => "Fetched",
        ("fetch", ToolCompletion::Running) => "Fetching",
        ("delegate", ToolCompletion::Complete) => "Delegated",
        ("delegate", ToolCompletion::Running) => "Delegating",
        ("plan", ToolCompletion::Complete) => "Updated the plan",
        ("plan", ToolCompletion::Running) => "Updating the plan",
        ("image", ToolCompletion::Complete) => "Viewed",
        ("image", ToolCompletion::Running) => "Viewing",
        (_, ToolCompletion::Complete) => "Used",
        (_, ToolCompletion::Running) => "Using",
    }
}

pub(super) fn line(kind: &'static str, detail: String, completion: ToolCompletion) -> ToolLine {
    ToolLine {
        kind,
        verb: verb(kind, completion).to_string(),
        detail,
        mono: true,
    }
}

pub(super) fn input_string(input: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| {
        input
            .get(key)
            .and_then(Value::as_str)
            // Blank is absent: a whitespace-only command/query
            // must fall through to the next key (or the title)
            // instead of rendering an empty detail.
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
    })
}

fn compact_path(value: Option<String>) -> String {
    let Some(value) = value else {
        return String::new();
    };
    if value == "." {
        return "current directory".to_string();
    }
    if value == ".." {
        return "parent directory".to_string();
    }
    let clean = value
        .strip_prefix("file://")
        .unwrap_or(&value)
        .trim_end_matches(['\\', '/']);
    let parts: Vec<&str> = clean.split(['\\', '/']).filter(|p| !p.is_empty()).collect();
    if parts.len() > 2 {
        format!("…/{}", parts[parts.len() - 2..].join("/"))
    } else {
        parts.join("/")
    }
}

pub(super) fn normalized(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .flat_map(char::to_lowercase)
        .collect()
}

pub(super) fn leaf_name(name: &str) -> String {
    let leaf = name.rsplit(['.', '/', ':']).next().unwrap_or(name);
    normalized(leaf)
}

fn changed_paths(input: &Value) -> Vec<String> {
    let mut paths = Vec::new();
    if let Some(patch) = input_string(input, &["patch", "diff"]) {
        for line in patch.lines() {
            if let Some(path) = line.strip_prefix("+++ ") {
                // A tab separates the path from the header
                // timestamp in classic unified diffs.
                let path = path
                    .split('\t')
                    .next()
                    .unwrap_or(path)
                    .trim()
                    .trim_start_matches("b/");
                if path != "/dev/null" && !paths.contains(&path.to_string()) {
                    paths.push(path.to_string());
                }
            }
        }
    }
    paths
}

/// Derives a tool row's activity line (common kinds; long-tail
/// names humanize).
#[must_use]
/// A titled call ("Read tests/checkout.rs", ACP-style) as a line:
/// the leading verb names the kind, the rest is the detail.
fn title_line(title: Option<String>, completion: ToolCompletion) -> Option<ToolLine> {
    let title = title?;
    let (word, rest) = title.trim_start().split_once(char::is_whitespace)?;
    let kind = match word.to_lowercase().as_str() {
        "reading" | "read" => "read",
        "searching" | "searched" => "search",
        "listing" | "listed" => "list",
        "running" | "ran" => "command",
        "editing" | "edited" => "edit",
        "writing" | "wrote" => "write",
        "fetching" | "fetched" => "fetch",
        "delegating" | "delegated" => "delegate",
        "viewing" | "viewed" => "image",
        _ => return None,
    };
    Some(line(kind, rest.trim().to_string(), completion))
}

/// A command call's title as its detail: a leading command word
/// is stripped only as a whole word ("Run: tests" loses the
/// prefix, "Runner diagnostics" keeps its title intact).
fn command_title_detail(title: String) -> String {
    let stripped = ["run", "execute", "command", "terminal"]
        .iter()
        .find_map(|prefix| {
            let rest = title.get(prefix.len()..)?;
            let whole_word = title[..prefix.len()].eq_ignore_ascii_case(prefix)
                && rest
                    .chars()
                    .next()
                    .is_none_or(|c| !c.is_ascii_alphanumeric());
            whole_word.then(|| rest.trim_start_matches([':', '-', ' ']).to_string())
        })
        .unwrap_or(title);
    stripped.trim().to_string()
}

/// Provider-agnostic, tense-aware activity for a tool call.
#[must_use]
pub fn tool_line(call: &ToolCall, completion: ToolCompletion) -> ToolLine {
    let name = &call.name;
    let leaf = leaf_name(name);
    let input = &call.input;
    let is = |set: &[&str]| set.contains(&leaf.as_str());

    if is(&[
        "bash",
        "shell",
        "command",
        "exec",
        "execute",
        "runcommand",
        "terminal",
        "execcommand",
    ]) || leaf.contains("bash")
    {
        if let Some(command) = input_string(input, &["command", "cmd"]) {
            return line("command", command, completion);
        }
        if let Some(titled) = title_line(input_string(input, &["title"]), completion) {
            return titled;
        }
        let target = input_string(input, &["title"]).map(command_title_detail);
        return line(
            "command",
            target
                .filter(|t| normalized(t) != "terminal")
                .unwrap_or_default(),
            completion,
        );
    }
    if is(&[
        "read", "readfile", "view", "viewfile", "getfile", "openfile",
    ]) || leaf.starts_with("read")
    {
        let path = input_string(input, &["file_path", "filePath", "path"]);
        let detail = compact_path(path);
        if !detail.is_empty() {
            return line("read", detail, completion);
        }
        let titled = title_line(input_string(input, &["title"]), completion);
        return line(
            "read",
            titled.map_or_else(String::new, |t| t.detail),
            completion,
        );
    }
    if is(&["write", "writefile", "createfile", "create"]) {
        let path = input_string(input, &["file_path", "filePath", "path"]);
        return line("write", compact_path(path), completion);
    }
    if is(&[
        "edit",
        "editfile",
        "updatefile",
        "applypatch",
        "patch",
        "multiedit",
    ]) || leaf.starts_with("edit")
    {
        let paths = changed_paths(input);
        let detail = if paths.is_empty() {
            let direct = compact_path(input_string(input, &["file_path", "filePath", "path"]));
            if direct.is_empty() {
                title_line(input_string(input, &["title"]), completion)
                    .map_or_else(String::new, |t| t.detail)
            } else {
                direct
            }
        } else {
            paths.join(", ")
        };
        return line("edit", detail, completion);
    }
    if let Some(found) = search_tool_line(&leaf, input, completion) {
        return found;
    }
    if let Some(command) = input_string(input, &["command", "cmd"]) {
        return line("command", command, completion);
    }
    let detail = input_string(input, &["title", "query", "path", "file_path", "filePath"])
        .unwrap_or_default();
    let label = humanize_tool_name(name);
    line(
        "other",
        if detail.is_empty() { label } else { detail },
        completion,
    )
}

/// Search/list/web/delegate/plan/image tool lines.
fn search_tool_line(leaf: &str, input: &Value, completion: ToolCompletion) -> Option<ToolLine> {
    let is = |set: &[&str]| set.contains(&leaf);
    // Before the generic search branch: "searchweb" also starts
    // with "search" but names the web, not the codebase.
    if is(&["websearch", "searchweb"]) {
        let query = input_string(input, &["query"]);
        return Some(line(
            "search",
            query.map_or_else(|| "the web".to_string(), |q| format!("the web for {q}")),
            completion,
        ));
    }
    if is(&["grep", "search", "find", "glob", "ripgrep", "codesearch"])
        || leaf.starts_with("search")
    {
        let query = input_string(input, &["pattern", "query"]);
        let path = compact_path(input_string(input, &["path", "directory", "cwd"]));
        let detail = match (query, path.is_empty()) {
            (Some(q), false) => format!("for {q} in {path}"),
            (Some(q), true) => format!("for {q}"),
            (None, false) => format!("in {path}"),
            (None, true) => input_string(input, &["title"]).map_or_default(|t| {
                t.split_once(char::is_whitespace)
                    .filter(|(w, _)| {
                        matches!(
                            w.to_lowercase().as_str(),
                            "search" | "searching" | "searched" | "find"
                        )
                    })
                    .map_or_else(|| t.clone(), |(_, rest)| rest.trim().to_string())
            }),
        };
        return Some(line("search", detail, completion));
    }
    if is(&["ls", "list", "listfiles", "listdir"]) || leaf.starts_with("list") {
        let path = compact_path(input_string(input, &["path", "directory", "cwd"]));
        return Some(line(
            "list",
            if path.is_empty() {
                "current directory".to_string()
            } else {
                path
            },
            completion,
        ));
    }
    if is(&["webfetch", "fetch", "fetchurl", "httpget"]) {
        return Some(line(
            "fetch",
            input_string(input, &["url", "uri", "query"]).unwrap_or_default(),
            completion,
        ));
    }
    if is(&["task", "delegate", "spawnagent", "subagent", "agent"]) {
        return Some(line(
            "delegate",
            input_string(input, &["description", "prompt", "title"]).unwrap_or_default(),
            completion,
        ));
    }
    if is(&["todowrite", "plan", "updateplan", "todoread"]) {
        return Some(line("plan", String::new(), completion));
    }
    if is(&["viewimage", "image", "imagegen", "generateimage"]) {
        return Some(line(
            "image",
            input_string(input, &["path", "file_path", "filePath", "title"])
                .unwrap_or_else(|| "an image".to_string()),
            completion,
        ));
    }
    None
}

fn humanize_tool_name(name: &str) -> String {
    let leaf = name.rsplit(['.', '/', ':']).next().unwrap_or(name);
    let chars: Vec<char> = leaf.chars().collect();
    let mut out = String::new();
    for (i, &ch) in chars.iter().enumerate() {
        if ch == '_' || ch == '-' {
            out.push(' ');
        } else if ch.is_ascii_uppercase()
            && i > 0
            && (chars[i - 1].is_ascii_lowercase()
                // Acronym boundary: the capital starting a new
                // word after a run of capitals ("URLPath").
                || (chars[i - 1].is_ascii_uppercase()
                    && chars.get(i + 1).is_some_and(char::is_ascii_lowercase)))
        {
            out.push(' ');
            // Keep an acronym's capitals ("getURL" -> "get URL");
            // a lone capital starts a lowercase word.
            if chars.get(i + 1).is_some_and(char::is_ascii_uppercase) {
                out.push(ch);
            } else {
                out.extend(ch.to_lowercase());
            }
        } else {
            out.push(ch);
        }
    }
    let out = out.trim().to_string();
    if out.is_empty() {
        name.to_string()
    } else {
        out
    }
}

/// Tool result text extraction: strings pass through; objects look
/// for text-bearing fields; anything else pretty-prints.
#[must_use]
pub fn tool_output_text(output: &Value) -> String {
    match output {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        Value::Object(map) => {
            for key in ["text", "output", "stdout", "result", "content", "message"] {
                if let Some(s) = map.get(key).and_then(Value::as_str) {
                    return s.to_string();
                }
            }
            // Content-block arrays (provider-native).
            if let Some(blocks) = map.get("content").and_then(Value::as_array) {
                let mut out = String::new();
                for block in blocks {
                    if let Some(s) = block.get("text").and_then(Value::as_str) {
                        out.push_str(s);
                    }
                }
                if !out.is_empty() {
                    return out;
                }
            }
            serde_json::to_string_pretty(output).unwrap_or_default()
        }
        Value::Array(items) => {
            let mut out = String::new();
            for item in items {
                if let Some(s) = item.get("text").and_then(Value::as_str) {
                    out.push_str(s);
                }
            }
            if out.is_empty() {
                serde_json::to_string_pretty(output).unwrap_or_default()
            } else {
                out
            }
        }
        other => other.to_string(),
    }
}

/// Language for a tool result surface: from the read tool's file
/// extension, else `text`.
#[must_use]
pub fn tool_result_language(call: &ToolCall) -> String {
    let leaf = leaf_name(&call.name);
    if (leaf.starts_with("read") || leaf == "view")
        && let Some(path) = input_string(&call.input, &["file_path", "filePath", "path"])
    {
        // Extension of the file name only: a dotted directory
        // ("a.b/Makefile"), a trailing dot, and a dotfile with
        // no stem extension all fall back to plain text.
        let name = path.rsplit(['/', '\\']).next().unwrap_or(&path);
        if let Some((stem, ext)) = name.rsplit_once('.')
            && !stem.is_empty()
            && !ext.is_empty()
            && ext.len() <= 12
            && ext.bytes().all(|b| b.is_ascii_alphanumeric())
        {
            return ext.to_ascii_lowercase();
        }
    }
    "text".to_string()
}
