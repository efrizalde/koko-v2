//! Interactive request view-models (M5): approval/question card
//! classification, option rows, wells, the question state machine,
//! and transcript record copy. Pure data in, pure data out — the
//! data crate owns interaction state, the shell renders.

use koko_protocol::requests::{
    UserInputAnswer, answer_floor_ms, catastrophic_delete_target, is_computer_consent,
    is_plan_approval, is_user_input_tool, plan_exit_form,
};
use koko_protocol::transcript::{ApprovalDecision, ApprovalRequest};

mod interaction;

pub use interaction::*;
use serde_json::Value;

/// What kind of card a request renders as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardKind {
    /// Shell command approval.
    Command,
    /// File read approval.
    Read,
    /// File edit approval.
    Edit,
    /// File creation approval.
    Create,
    /// Plan approval (`ExitPlanMode`).
    Plan,
    /// Permission grant (Codex profile / generic grant).
    Grant,
    /// Normalized questions.
    Question,
    /// Pi `ui_confirm` form.
    Confirm,
    /// Pi `ui_select` form.
    Select,
    /// Pi `ui_input`/`ui_editor` form.
    TextForm,
    /// MCP elicitation form.
    Elicitation,
    /// Sign-in card (progress-driven).
    Login,
    /// OS permission card (progress-driven).
    Permission,
    /// Secret value card.
    Secret,
    /// Password/askpass card.
    Askpass,
    /// Coordinator brief proposal.
    CoordinatorBrief,
    /// Coordinator settings proposal.
    CoordinatorSettings,
    /// Coordinator notes proposal.
    CoordinatorNotes,
    /// Pick card.
    Pick,
    /// Generic tool approval.
    Tool,
}

/// Classifies a request into its card kind.
#[must_use]
pub fn card_kind(request: &ApprovalRequest) -> CardKind {
    match request.tool_name.trim() {
        "koko_request_login" => CardKind::Login,
        "koko_request_permission" => CardKind::Permission,
        "koko_request_secret" => CardKind::Secret,
        "koko_askpass" => CardKind::Askpass,
        "koko_coordinator_brief" => CardKind::CoordinatorBrief,
        "koko_coordinator_settings" => CardKind::CoordinatorSettings,
        "koko_coordinator_notes" => CardKind::CoordinatorNotes,
        "koko_request_pick" => CardKind::Pick,
        "ui_confirm" => CardKind::Confirm,
        "ui_select" => CardKind::Select,
        "ui_input" | "ui_editor" => CardKind::TextForm,
        "ExitPlanMode" => CardKind::Plan,
        name if !request.questions.is_empty() || is_user_input_tool(name) => CardKind::Question,
        name if is_elicitation(request) => {
            let _ = name;
            CardKind::Elicitation
        }
        "Bash" | "bash" | "execute" | "shell" => CardKind::Command,
        "Read" | "read" | "view" => CardKind::Read,
        "Edit" | "edit" | "apply_patch" => CardKind::Edit,
        "Write" | "write" | "create" => CardKind::Create,
        _ => {
            if request.input.get("command").is_some() || request.input.get("cmd").is_some() {
                CardKind::Command
            } else if request.input.get("changes").is_some()
                || request.input.get("permissions").is_some()
            {
                CardKind::Grant
            } else if request.input.get("old_string").is_some()
                || request.input.get("edits").is_some()
                || request.input.get("patch").is_some()
                || request.input.get("diff").is_some()
            {
                CardKind::Edit
            } else if request.input.get("content").is_some() {
                CardKind::Create
            } else {
                CardKind::Tool
            }
        }
    }
}

fn is_elicitation(request: &ApprovalRequest) -> bool {
    request.input.get("requestedSchema").is_some() || request.input.get("mode").is_some()
}

/// Whether the card replaces the composer while open.
#[must_use]
pub fn is_blocking(kind: CardKind) -> bool {
    matches!(
        kind,
        CardKind::Question
            | CardKind::Confirm
            | CardKind::Select
            | CardKind::TextForm
            | CardKind::Elicitation
            | CardKind::Secret
            | CardKind::Askpass
            | CardKind::CoordinatorBrief
            | CardKind::CoordinatorSettings
            | CardKind::CoordinatorNotes
            | CardKind::Pick
    )
}

/// Agent display name used in card copy.
#[must_use]
pub fn agent_name(provider_kind: &str) -> &'static str {
    match provider_kind.trim().to_lowercase().as_str() {
        "claude-code" => "Claude",
        "codex" => "Codex",
        "opencode" => "OpenCode",
        "pi" | "omp" => "Pi",
        "cursor" => "Cursor",
        "grok-build" => "Grok",
        _ => "the agent",
    }
}

/// One numbered option row on an approval card.
#[derive(Debug, Clone, PartialEq)]
pub struct CardOption {
    /// Row label.
    pub label: String,
    /// Supporting description.
    pub description: String,
    /// Decision this row sends.
    pub decision: ApprovalDecision,
    /// True for the decline row (opens the note field).
    pub decline: bool,
}

/// The well (preview area) of an approval card.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CardWell {
    /// Well kind (`command`/`diff`/`file`/`plan`/`grant`/`text`).
    pub kind: &'static str,
    /// Well lines (diff rows carry +/- marks in `marks`).
    pub lines: Vec<String>,
    /// Per-line marks for diffs (`+`/`-`/space), else empty.
    pub marks: Vec<String>,
    /// File basename for diff/file wells.
    pub file: String,
    /// Directory for diff/file wells.
    pub dir: String,
    /// Added lines (diff).
    pub added: usize,
    /// Removed lines (diff).
    pub removed: usize,
}

/// The approval card view-model.
#[derive(Debug, Clone, PartialEq)]
pub struct ApprovalCard {
    /// Card title.
    pub title: String,
    /// Meta line under the title.
    pub meta: String,
    /// Header chip (folder tail or kind label).
    pub chip: String,
    /// Option rows, decline last.
    pub options: Vec<CardOption>,
    /// Preview well.
    pub well: CardWell,
    /// Whether a decline reason forwards through the permission
    /// response (Claude/daemon cards) vs queues as a message.
    pub reason_forwards: bool,
}

fn input_str<'a>(input: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| input.get(k).and_then(Value::as_str))
}

fn command_text(input: &Value) -> String {
    command_text_depth(input, 0)
}

fn command_text_depth(input: &Value, depth: usize) -> String {
    // A blank command spelling names nothing; it must not
    // shadow a real argv/raw command under another key.
    if let Some(cmd) = ["command", "cmd"]
        .iter()
        .filter_map(|k| input.get(k).and_then(Value::as_str))
        .find(|cmd| !cmd.trim().is_empty())
    {
        return cmd.to_string();
    }
    if let Some(argv) = input.get("argv").and_then(Value::as_array) {
        let joined = argv
            .iter()
            .filter_map(Value::as_str)
            .map(shell_quote)
            .collect::<Vec<_>>()
            .join(" ");
        if !joined.is_empty() {
            return joined;
        }
    }
    // `raw` wrappers nest only a level or two in practice;
    // a malformed payload must not recurse without bound.
    if depth < 8
        && let Some(raw) = input.get("raw")
    {
        return command_text_depth(raw, depth + 1);
    }
    String::new()
}

fn shell_quote(word: &str) -> String {
    if word
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_./:=@%+".contains(c))
        && !word.is_empty()
    {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

/// Splits a command into shell segments on `&&`, `||`, `;`, `|`.
/// Operators inside quotes, backticks, parentheses (subshells
/// and `$(...)`), or escaped with a backslash do not split:
/// the approval card must show the command as the shell reads
/// it, not fragments of a quoted string.
#[must_use]
pub fn command_segments(command: &str) -> Vec<String> {
    let mut segments = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = command.chars().collect();
    let mut i = 0;
    let mut quote: Option<char> = None;
    let mut depth = 0usize;
    while i < chars.len() {
        let c = chars[i];
        match quote {
            Some('\'') => {
                // Backslash is literal inside single quotes.
                current.push(c);
                if c == '\'' {
                    quote = None;
                }
                i += 1;
            }
            Some(q) => {
                current.push(c);
                if c == '\\' && q == '"' {
                    if let Some(next) = chars.get(i + 1) {
                        current.push(*next);
                        i += 1;
                    }
                } else if c == q {
                    quote = None;
                }
                i += 1;
            }
            None => {
                if c == '\\' {
                    current.push(c);
                    if let Some(next) = chars.get(i + 1) {
                        current.push(*next);
                        i += 1;
                    }
                    i += 1;
                } else if c == '\'' || c == '"' || c == '`' {
                    quote = Some(c);
                    current.push(c);
                    i += 1;
                } else if c == '(' {
                    depth += 1;
                    current.push(c);
                    i += 1;
                } else if c == ')' {
                    depth = depth.saturating_sub(1);
                    current.push(c);
                    i += 1;
                } else if depth == 0 && (c == '&' || c == '|') && chars.get(i + 1) == Some(&c) {
                    segments.push(current.trim().to_string());
                    current = String::new();
                    i += 2;
                } else if depth == 0 && (c == ';' || c == '|') {
                    segments.push(current.trim().to_string());
                    current = String::new();
                    i += 1;
                } else {
                    current.push(c);
                    i += 1;
                }
            }
        }
    }
    if !current.trim().is_empty() {
        segments.push(current.trim().to_string());
    }
    segments.retain(|s| !s.is_empty());
    segments
}

fn split_path(path: &str) -> (String, String) {
    match path.rfind('/') {
        Some(idx) => (path[..idx].to_string(), path[idx + 1..].to_string()),
        None => (String::new(), path.to_string()),
    }
}

/// LCS line diff producing (mark, line) pairs.
fn diff_lines(old: &str, new: &str) -> Vec<(char, String)> {
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    let (n, m) = (old_lines.len(), new_lines.len());
    if n == 0 && m == 0 {
        return Vec::new();
    }
    // Bounded LCS table; fall back to replace-all for huge inputs.
    if n.saturating_mul(m) > 200_000 {
        let mut out: Vec<(char, String)> =
            old_lines.iter().map(|l| ('-', (*l).to_string())).collect();
        out.extend(new_lines.iter().map(|l| ('+', (*l).to_string())));
        return out;
    }
    let mut table = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            table[i][j] = if old_lines[i] == new_lines[j] {
                table[i + 1][j + 1] + 1
            } else {
                table[i + 1][j].max(table[i][j + 1])
            };
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if old_lines[i] == new_lines[j] {
            out.push((' ', old_lines[i].to_string()));
            i += 1;
            j += 1;
        } else if table[i + 1][j] >= table[i][j + 1] {
            out.push(('-', old_lines[i].to_string()));
            i += 1;
        } else {
            out.push(('+', new_lines[j].to_string()));
            j += 1;
        }
    }
    while i < n {
        out.push(('-', old_lines[i].to_string()));
        i += 1;
    }
    while j < m {
        out.push(('+', new_lines[j].to_string()));
        j += 1;
    }
    out
}

fn diff_well(request: &ApprovalRequest) -> CardWell {
    let input = &request.input;
    let path = input_str(input, &["file_path", "path", "filePath"])
        .unwrap_or_default()
        .to_string();
    let (dir, file) = split_path(&path);
    let mut pairs: Vec<(char, String)> = Vec::new();
    if let (Some(old), Some(new)) = (
        input_str(input, &["old_string", "oldString"]),
        input_str(input, &["new_string", "newString"]),
    ) {
        pairs = diff_lines(old, new);
    } else if let Some(edits) = input.get("edits").and_then(Value::as_array) {
        for edit in edits {
            let old = input_str(edit, &["old_string", "oldString"]).unwrap_or_default();
            let new = input_str(edit, &["new_string", "newString"]).unwrap_or_default();
            pairs.extend(diff_lines(old, new));
        }
    } else if let Some(content) = input_str(input, &["content"]) {
        pairs = content.lines().map(|l| ('+', l.to_string())).collect();
    } else if let Some(patch) = input_str(input, &["patch", "diff"]) {
        for line in patch.lines() {
            if line.starts_with("+++") || line.starts_with("---") || line.starts_with("@@") {
                continue;
            }
            if let Some(rest) = line.strip_prefix('+') {
                pairs.push(('+', rest.to_string()));
            } else if let Some(rest) = line.strip_prefix('-') {
                pairs.push(('-', rest.to_string()));
            } else {
                pairs.push((' ', line.trim_start_matches(' ').to_string()));
            }
        }
    } else if let Some(changes) = input.get("changes").and_then(Value::as_array) {
        for change in changes {
            let old = input_str(change, &["old_content", "old"]).unwrap_or_default();
            let new = input_str(change, &["new_content", "new", "content"]).unwrap_or_default();
            pairs.extend(diff_lines(old, new));
        }
    }
    let added = pairs.iter().filter(|(m, _)| *m == '+').count();
    let removed = pairs.iter().filter(|(m, _)| *m == '-').count();
    CardWell {
        kind: "diff",
        lines: pairs.iter().map(|(_, l)| l.clone()).collect(),
        marks: pairs.iter().map(|(m, _)| m.to_string()).collect(),
        file,
        dir,
        added,
        removed,
    }
}

/// Whether the harness supports a session/always row for this
/// request, and its label. `None` hides the row.
fn session_row(request: &ApprovalRequest, provider_kind: &str, kind: CardKind) -> Option<String> {
    match provider_kind.trim().to_lowercase().as_str() {
        "claude-code" => {
            if request.suggestions.is_empty() {
                Some("Allow for this session".to_string())
            } else {
                Some("Allow the permission changes Claude suggests".to_string())
            }
        }
        "codex" => Some(
            match kind {
                CardKind::Command => "Allow commands for this session",
                CardKind::Edit | CardKind::Create => "Allow edits for this session",
                _ => "Allow this exact request for this session",
            }
            .to_string(),
        ),
        "pi" | "omp" => request.tool_call_id.as_ref().map(|_| {
            match kind {
                CardKind::Command => "Allow this exact command for this session",
                CardKind::Edit | CardKind::Create => "Allow this exact edit for this session",
                CardKind::Read => "Allow this exact read for this session",
                _ => "Allow this exact call for this session",
            }
            .to_string()
        }),
        "opencode" => Some(format!(
            "Always allow every {} request",
            request.tool_name.trim()
        )),
        // Generic ACP: the reference card offers the session row
        // with the generic scope; persistence stays provider-owned
        // (the daemon degrades to once without a session grant).
        "acp" => Some("Allow this for this session".to_string()),
        "cursor" => Some("Always allow this request".to_string()),
        _ => Some("Allow for this session".to_string()),
    }
}

/// Builds the approval card for a tool-approval request.
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "single surface builder, splitting scatters it"
)]
pub fn approval_card(request: &ApprovalRequest, provider_kind: &str, cwd: &str) -> ApprovalCard {
    if is_computer_consent(request) {
        return computer_consent_card(request, provider_kind);
    }
    let kind = card_kind(request);
    let agent = agent_name(provider_kind);
    let input = &request.input;
    let catastrophic = catastrophic_delete_target(request).map(str::to_string);
    let (title, once_label) = match kind {
        CardKind::Command if catastrophic.is_some() => (
            format!(
                "Delete {} recursively?",
                catastrophic.as_deref().unwrap_or_default()
            ),
            "Delete once",
        ),
        CardKind::Command => ("Run this command?".to_string(), "Run once"),
        CardKind::Read => (format!("Let {agent} read this file?"), "Allow once"),
        CardKind::Edit => ("Apply this edit?".to_string(), "Apply edit"),
        CardKind::Create => ("Create this file?".to_string(), "Create file"),
        CardKind::Plan => (
            "Start implementing this plan?".to_string(),
            "Start implementing",
        ),
        CardKind::Grant => (
            if request.summary.is_empty() {
                "Grant these permissions?".to_string()
            } else {
                format!("{}?", request.summary.trim_end_matches('?'))
            },
            "Grant once",
        ),
        _ => (
            if request.summary.trim().is_empty() {
                format!("Allow {}?", request.tool_name.trim())
            } else {
                format!("{}?", request.summary.trim_end_matches('?'))
            },
            "Allow once",
        ),
    };
    let well = match kind {
        CardKind::Command => CardWell {
            kind: "command",
            lines: command_segments(&command_text(input)),
            ..Default::default()
        },
        CardKind::Edit | CardKind::Create => diff_well(request),
        CardKind::Read => {
            let path = input_str(input, &["file_path", "path", "filePath"])
                .unwrap_or_default()
                .to_string();
            let (dir, file) = split_path(&path);
            CardWell {
                kind: "file",
                lines: vec![path],
                file,
                dir,
                ..Default::default()
            }
        }
        CardKind::Plan => CardWell {
            kind: "plan",
            lines: input_str(input, &["plan"])
                .unwrap_or_default()
                .lines()
                .map(str::to_string)
                .collect(),
            ..Default::default()
        },
        CardKind::Grant => CardWell {
            kind: "grant",
            lines: grant_lines(input),
            ..Default::default()
        },
        _ => CardWell {
            kind: "text",
            lines: request.summary.lines().map(str::to_string).collect(),
            ..Default::default()
        },
    };
    let mut options = vec![CardOption {
        label: once_label.to_string(),
        description: String::new(),
        decision: ApprovalDecision::AllowOnce,
        decline: false,
    }];
    // A catastrophic-delete confirm is once-only: no session or
    // always row may turn it into a remembered grant.
    if catastrophic.is_none()
        && let Some(label) = session_row(request, provider_kind, kind)
    {
        options.push(CardOption {
            label,
            description: if provider_kind.trim().eq_ignore_ascii_case("codex") {
                "Until the permission mode changes".to_string()
            } else {
                String::new()
            },
            decision: ApprovalDecision::AllowAlways,
            decline: false,
        });
    }
    options.push(CardOption {
        label: if kind == CardKind::Plan {
            format!("Keep planning and tell {agent} what to change")
        } else {
            format!("Decline and tell {agent} what to do instead")
        },
        description: String::new(),
        decision: ApprovalDecision::Deny { reason: None },
        decline: true,
    });
    let meta = if catastrophic.is_some() {
        // The daemon's confirmation reason, verbatim: it names the
        // resolved target and why Full access still asks.
        request.summary.clone()
    } else if kind == CardKind::Plan && well.lines.is_empty() {
        "Review the plan above before continuing.".to_string()
    } else {
        String::new()
    };
    ApprovalCard {
        title,
        meta,
        chip: chip_for(request, kind, cwd),
        options,
        well,
        reason_forwards: provider_kind.trim().eq_ignore_ascii_case("claude-code")
            || request.tool_name.trim_start().starts_with("koko_"),
    }
}

/// The daemon's computer-use consent card: allow for this turn, for
/// this session, and (background only) always for this app; decline
/// last. Copy matches the reference card.
fn computer_consent_card(request: &ApprovalRequest, provider_kind: &str) -> ApprovalCard {
    let agent = agent_name(provider_kind);
    let app = input_str(&request.input, &["app"])
        .map(str::trim)
        .filter(|app| !app.is_empty())
        .unwrap_or("this app");
    let foreground = input_str(&request.input, &["mode"])
        .is_some_and(|mode| mode.trim().eq_ignore_ascii_case("foreground"));
    let mut options = vec![
        CardOption {
            label: "Allow for this turn".to_string(),
            description: String::new(),
            decision: ApprovalDecision::AllowOnce,
            decline: false,
        },
        CardOption {
            label: "Allow for this session".to_string(),
            description: String::new(),
            decision: ApprovalDecision::AllowAlways,
            decline: false,
        },
    ];
    if !foreground {
        options.push(CardOption {
            label: format!("Always allow {app} in the background"),
            description: String::new(),
            decision: ApprovalDecision::Submit {
                response: serde_json::json!({ "scope": "always" }),
            },
            decline: false,
        });
    }
    options.push(CardOption {
        label: format!("Decline and tell {agent} what to do instead"),
        description: String::new(),
        decision: ApprovalDecision::Deny { reason: None },
        decline: true,
    });
    ApprovalCard {
        title: if foreground {
            format!("Let this chat take over your cursor in {app}?")
        } else {
            format!("Let this chat use {app}?")
        },
        meta: if foreground {
            format!(
                "{app} comes to the front while the agent works. Avoid typing until it finishes."
            )
        } else {
            "It works in the background. Your cursor and keyboard stay yours.".to_string()
        },
        chip: "Computer use".to_string(),
        options,
        well: CardWell::default(),
        reason_forwards: true,
    }
}

/// Milliseconds until `request` may be answered, given when it was
/// created (`created_ms`, unix ms; `None` when unparseable) and the
/// current time. Computer-consent cards ignore answers for their
/// first 750 ms; every other card answers at once. An unknown
/// creation time never blocks: the daemon enforces the floor too,
/// and its refusal copy reaches the card.
#[must_use]
pub fn answer_floor_remaining_ms(
    request: &ApprovalRequest,
    created_ms: Option<i64>,
    now_ms: i64,
) -> i64 {
    let floor = answer_floor_ms(request);
    if floor == 0 {
        return 0;
    }
    match created_ms {
        // Saturating: a creation time at either i64 extreme
        // (corrupt clock / far-future timestamp) clamps to
        // "wait the floor" or "answer now", never overflows.
        Some(created) => created
            .saturating_add(floor)
            .saturating_sub(now_ms)
            .clamp(0, floor),
        None => 0,
    }
}

/// Whether `answers` pick a plan-exit form's approval option but
/// carry extra text, so sending them would silently not approve the
/// plan (the daemon flips Plan only on the approval option alone).
/// The client holds the send and says so instead of losing either
/// the approval or the note.
#[must_use]
pub fn plan_note_blocks_approval(request: &ApprovalRequest, answers: &[UserInputAnswer]) -> bool {
    let Some(form) = plan_exit_form(request) else {
        return false;
    };
    let decision = ApprovalDecision::Submit {
        response: koko_protocol::requests::normalized_submit(answers),
    };
    if is_plan_approval(request, &decision) {
        return false;
    }
    // Padding is not a different answer: a padded id or
    // picked label must not slip the note past this guard
    // (the daemon-side approval check stays exact; this
    // client guard only ever holds more sends, never fewer).
    answers.iter().any(|answer| {
        answer.id.trim() == form.question.trim()
            && answer.answers.first().is_some_and(|first| {
                let first = first.trim();
                first == form.approve_label.trim() || first == form.approve_option_id.trim()
            })
            && answer.answers.len() > 1
    })
}

fn grant_lines(input: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(perms) = input.get("permissions").and_then(Value::as_object) {
        for (key, value) in perms {
            let name = match key.as_str() {
                "network" => "Access the network",
                "file_system" | "filesystem" => "Access outside the workspace",
                "shell" | "commands" => "Run commands",
                other => other,
            };
            let target = value.as_str().unwrap_or_default();
            lines.push(if target.is_empty() {
                name.to_string()
            } else {
                format!("{name} — {target}")
            });
        }
    }
    if lines.is_empty() {
        lines.push("Grant these permissions".to_string());
    }
    lines
}

fn chip_for(request: &ApprovalRequest, kind: CardKind, cwd: &str) -> String {
    if kind == CardKind::Plan {
        return "Plan mode".to_string();
    }
    // The folder chip names the workspace folder: the request's
    // own cwd when it carries one, else the thread's workspace,
    // else the folder of an absolute file path.
    let input_cwd = input_str(&request.input, &["cwd"]).unwrap_or_default();
    let folder = if !input_cwd.is_empty() {
        input_cwd.to_string()
    } else if !cwd.is_empty() {
        cwd.to_string()
    } else {
        let path = input_str(&request.input, &["file_path", "path"])
            .map(str::to_string)
            .or_else(|| {
                request
                    .input
                    .get("locations")
                    .and_then(Value::as_array)
                    .and_then(|locations| locations.first())
                    .and_then(|location| location.get("path"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_default();
        if path.starts_with('/') {
            split_path(&path).0
        } else {
            String::new()
        }
    };
    if folder.is_empty() {
        return String::new();
    }
    folder_label(&folder)
}

/// `$HOME`-relative folder label, tail-truncated to `…` plus 29
/// chars when longer than 30 chars.
fn folder_label(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    let relative = ["/home/", "/Users/"]
        .iter()
        .find_map(|prefix| trimmed.strip_prefix(prefix))
        .and_then(|rest| rest.split_once('/'))
        .map_or(trimmed, |(_, rest)| rest);
    let chars: Vec<char> = relative.chars().collect();
    if chars.len() > 30 {
        let tail: String = chars[chars.len() - 29..].iter().collect();
        format!("…{tail}")
    } else {
        relative.to_string()
    }
}

#[cfg(test)]
mod tests;
