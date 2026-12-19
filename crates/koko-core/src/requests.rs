//! Interactive request view-models (M5): approval/question card
//! classification, option rows, wells, the question state machine,
//! and transcript record copy. Pure data in, pure data out — the
//! data crate owns interaction state, the shell renders.

use koko_protocol::requests::{
    AsyncQuestionRequest, RequestAnswerer, UserInputAnswer, UserInputAttachment, UserInputQuestion,
    answer_floor_ms, catastrophic_delete_target, is_computer_consent, is_plan_approval,
    is_user_input_tool, plan_exit_form, validate_answers,
};
use koko_protocol::transcript::{ApprovalDecision, ApprovalRequest};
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
    match request.tool_name.as_str() {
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
    match provider_kind {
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
    if let Some(cmd) = input_str(input, &["command", "cmd"]) {
        return cmd.to_string();
    }
    if let Some(argv) = input.get("argv").and_then(Value::as_array) {
        return argv
            .iter()
            .filter_map(Value::as_str)
            .map(shell_quote)
            .collect::<Vec<_>>()
            .join(" ");
    }
    if let Some(raw) = input.get("raw") {
        return command_text(raw);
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
#[must_use]
pub fn command_segments(command: &str) -> Vec<String> {
    let mut segments = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = command.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if (c == '&' || c == '|') && chars.get(i + 1) == Some(&c) {
            segments.push(current.trim().to_string());
            current = String::new();
            i += 2;
        } else if c == ';' || c == '|' {
            segments.push(current.trim().to_string());
            current = String::new();
            i += 1;
        } else {
            current.push(c);
            i += 1;
        }
    }
    if !current.trim().is_empty() {
        segments.push(current.trim().to_string());
    }
    segments.retain(|s| !s.is_empty());
    if segments.is_empty() && !command.trim().is_empty() {
        segments.push(command.trim().to_string());
    }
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
    match provider_kind {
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
        "opencode" => Some(format!("Always allow every {} request", request.tool_name)),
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
            if request.summary.is_empty() {
                format!("Allow {}?", request.tool_name)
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
            description: if provider_kind == "codex" {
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
        reason_forwards: provider_kind == "claude-code" || request.tool_name.starts_with("koko_"),
    }
}

/// The daemon's computer-use consent card: allow for this turn, for
/// this session, and (background only) always for this app; decline
/// last. Copy matches the reference card.
fn computer_consent_card(request: &ApprovalRequest, provider_kind: &str) -> ApprovalCard {
    let agent = agent_name(provider_kind);
    let app = input_str(&request.input, &["app"]).unwrap_or("this app");
    let foreground = input_str(&request.input, &["mode"]) == Some("foreground");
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
        Some(created) => (created + floor - now_ms).max(0),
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
    answers.iter().any(|answer| {
        answer.id == form.question
            && answer.answers.first().is_some_and(|first| {
                first == &form.approve_label || first == &form.approve_option_id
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
            split_path(&path).0.clone()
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

// ---------------------------------------------------------------------------
// Question state machine
// ---------------------------------------------------------------------------

/// Interaction state for one blocking question request.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct QuestionState {
    /// Current step (0-based); `questions.len()` = review.
    pub step: usize,
    /// Picked option labels per question.
    pub picked: Vec<Vec<String>>,
    /// Custom text per question.
    pub custom: Vec<String>,
    /// Attachments per question.
    pub attachments: Vec<Vec<UserInputAttachment>>,
    /// Keyboard cursor row (options + custom row last).
    pub cursor: usize,
    /// Whether the custom field is open on the current step.
    pub custom_open: bool,
    /// A send is in flight.
    pub sending: bool,
    /// The user picked or typed something per question. A pre-picked
    /// default is not touched, so it is never restored as the
    /// user's own words after the question expires.
    pub touched: Vec<bool>,
}

impl QuestionState {
    /// Fresh state for a question set; single-select pre-picks the
    /// first option so Return can send immediately.
    #[must_use]
    pub fn new(questions: &[UserInputQuestion]) -> Self {
        let picked = questions
            .iter()
            .map(|q| {
                if q.multi_select {
                    Vec::new()
                } else {
                    q.options.first().map_or_default(|o| vec![o.label.clone()])
                }
            })
            .collect();
        let custom_open = questions
            .first()
            .is_some_and(|q| q.options.is_empty() && q.allow_custom && !q.secret);
        Self {
            step: 0,
            picked,
            custom: vec![String::new(); questions.len()],
            attachments: vec![Vec::new(); questions.len()],
            cursor: 0,
            custom_open,
            sending: false,
            touched: vec![false; questions.len()],
        }
    }

    /// Whether step `i` currently has an answer.
    #[must_use]
    pub fn answered(&self, questions: &[UserInputQuestion], i: usize) -> bool {
        let Some(question) = questions.get(i) else {
            return false;
        };
        let has_text = self.picked.get(i).is_some_and(|p| !p.is_empty())
            || self.custom.get(i).is_some_and(|c| !c.trim().is_empty());
        has_text
            || (question.allow_custom && self.attachments.get(i).is_some_and(|a| !a.is_empty()))
    }

    /// Whether the current step (or review) can advance/send.
    #[must_use]
    pub fn can_advance(&self, questions: &[UserInputQuestion]) -> bool {
        if self.sending {
            return false;
        }
        if self.step >= questions.len() {
            return (0..questions.len()).all(|i| self.answered(questions, i));
        }
        self.answered(questions, self.step)
    }

    /// Primary button label.
    #[must_use]
    pub fn primary_label(&self, questions: &[UserInputQuestion]) -> &'static str {
        if self.sending {
            "Sending…"
        } else if questions.len() <= 1 || self.step >= questions.len() {
            "Send"
        } else if self.step + 1 == questions.len() {
            "Review"
        } else {
            "Next"
        }
    }

    /// Builds normalized answers.
    ///
    /// # Errors
    ///
    /// Returns the daemon mismatch copy when the answers do not
    /// satisfy the questions.
    pub fn answers(
        &self,
        questions: &[UserInputQuestion],
    ) -> Result<Vec<UserInputAnswer>, &'static str> {
        let answers: Vec<UserInputAnswer> = questions
            .iter()
            .enumerate()
            .map(|(i, q)| {
                let mut texts = self.picked.get(i).cloned().unwrap_or_default();
                let custom = self.custom.get(i).map_or_default(|c| c.trim().to_string());
                if !custom.is_empty() {
                    if q.multi_select {
                        texts.push(custom);
                    } else if texts.is_empty() || q.secret || !q.allow_custom {
                        // No picked option (or an exact/secret
                        // question): the written text is the answer.
                        texts = vec![custom];
                    } else {
                        // Single choice plus a note: [option, note],
                        // the shape the daemon accepts since 0.2.9.
                        texts.truncate(1);
                        texts.push(custom);
                    }
                }
                UserInputAnswer {
                    id: q.id.clone(),
                    answers: texts,
                    attachments: self.attachments.get(i).cloned().unwrap_or_default(),
                }
            })
            .collect();
        if let Some(error) = validate_answers(questions, &answers) {
            Err(error)
        } else {
            Ok(answers)
        }
    }
}

/// Interaction state for one async question request.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AsyncState {
    /// Picked option per question (single-select).
    pub picked: Vec<Option<String>>,
    /// Custom text per question.
    pub custom: Vec<String>,
    /// A send is in flight.
    pub sending: bool,
    /// The user picked or typed something per question.
    pub touched: Vec<bool>,
}

impl AsyncState {
    /// Fresh state sized to the request.
    #[must_use]
    pub fn new(request: &AsyncQuestionRequest) -> Self {
        Self {
            picked: vec![None; request.questions.len()],
            custom: vec![String::new(); request.questions.len()],
            sending: false,
            touched: vec![false; request.questions.len()],
        }
    }

    /// Joined answers (`', '` per question), or None when incomplete.
    #[must_use]
    pub fn joined(&self, request: &AsyncQuestionRequest) -> Option<Vec<String>> {
        let mut out = Vec::new();
        for (i, _) in request.questions.iter().enumerate() {
            let custom = self.custom.get(i).map_or_default(|c| c.trim());
            if !custom.is_empty() {
                out.push(custom.to_string());
            } else if let Some(Some(pick)) = self.picked.get(i) {
                out.push(pick.clone());
            } else {
                return None;
            }
        }
        Some(out)
    }
}

// ---------------------------------------------------------------------------
// Expired-question restore
// ---------------------------------------------------------------------------

/// The composer line one restored answer takes, the way "Reply in
/// chat" formats it: the question collapsed to one line, then the
/// answer. Nothing here sends anything.
#[must_use]
pub fn reply_in_chat_message(question: &str, answer: &str) -> String {
    let title = question.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("For \u{201c}{title}\u{201d}: {answer}")
}

/// The composer lines a question draft restores after the question
/// expires (daemon restart): touched answers only, in question
/// order, secret questions never. A pre-picked default the user
/// never touched contributes nothing.
#[must_use]
pub fn question_restore_lines(
    questions: &[UserInputQuestion],
    state: &QuestionState,
) -> Vec<String> {
    questions
        .iter()
        .enumerate()
        .filter_map(|(i, question)| {
            if question.secret || !state.touched.get(i).copied().unwrap_or(false) {
                return None;
            }
            let mut values = state.picked.get(i).cloned().unwrap_or_default();
            let custom = state
                .custom
                .get(i)
                .map_or_default(|text| text.trim().to_string());
            if !custom.is_empty() {
                values.push(custom);
            }
            if values.is_empty() {
                return None;
            }
            let title = if question.question.is_empty() {
                &question.id
            } else {
                &question.question
            };
            Some(reply_in_chat_message(title, &values.join(", ")))
        })
        .collect()
}

/// The composer lines an async-question draft restores after it
/// expires: touched answers only, in question order.
#[must_use]
pub fn async_restore_lines(request: &AsyncQuestionRequest, state: &AsyncState) -> Vec<String> {
    request
        .questions
        .iter()
        .enumerate()
        .filter_map(|(i, question)| {
            if !state.touched.get(i).copied().unwrap_or(false) {
                return None;
            }
            let custom = state
                .custom
                .get(i)
                .map_or_default(|text| text.trim().to_string());
            let value = if custom.is_empty() {
                state.picked.get(i).cloned().flatten()?
            } else {
                custom
            };
            Some(reply_in_chat_message(&question.title, &value))
        })
        .collect()
}

/// Merge restored lines into composer text: lines already present
/// are skipped, the rest append after the existing draft. The
/// existing text is never rewritten.
#[must_use]
pub fn merge_restore_text(existing: &str, lines: &[String]) -> String {
    let fresh: Vec<&str> = lines
        .iter()
        .map(String::as_str)
        .filter(|line| !line.is_empty() && !existing.contains(line))
        .collect();
    if fresh.is_empty() {
        return existing.to_string();
    }
    let joined = fresh.join("\n\n");
    if existing.trim().is_empty() {
        joined
    } else {
        format!("{}\n\n{joined}", existing.trim_end())
    }
}

// ---------------------------------------------------------------------------
// Transcript record copy
// ---------------------------------------------------------------------------

/// How an approval was settled: by the reader, or automatically
/// under Full access.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalOrigin {
    /// Allowed automatically by Full access.
    FullAccess,
    /// Settled by the reader (or still waiting on them).
    Manual,
}

/// One-line transcript record for an approval block.
#[must_use]
pub fn record_text(
    request: &ApprovalRequest,
    decision: Option<&ApprovalDecision>,
    origin: ApprovalOrigin,
    answered_by: Option<&RequestAnswerer>,
) -> String {
    let kind = card_kind(request);
    if let Some(answerer) = answered_by {
        let title = if answerer.title.is_empty() {
            "an agent"
        } else {
            &answerer.title
        };
        return format!("Answered by {title}");
    }
    if origin == ApprovalOrigin::FullAccess {
        return format!("Allowed by Full access — {}", summary_or_tool(request));
    }
    let user_input = kind == CardKind::Question
        || matches!(
            kind,
            CardKind::Confirm | CardKind::Select | CardKind::TextForm
        );
    match decision {
        None => {
            if user_input {
                "Waiting for your input".to_string()
            } else {
                format!("Waiting to approve {}", summary_or_tool(request))
            }
        }
        Some(ApprovalDecision::AllowOnce | ApprovalDecision::AllowAlways) => {
            if user_input {
                "Answers submitted".to_string()
            } else {
                format!("Approved {}", summary_or_tool(request))
            }
        }
        Some(ApprovalDecision::Submit { .. }) => "Answers submitted".to_string(),
        Some(ApprovalDecision::Deny { reason }) => {
            if reason.as_deref() == Some("daemon restarted") && user_input {
                "This question expired when Koko restarted.".to_string()
            } else if user_input {
                "Input request declined".to_string()
            } else {
                format!("Declined {}", summary_or_tool(request))
            }
        }
        Some(ApprovalDecision::Unknown) => {
            format!("Waiting to approve {}", summary_or_tool(request))
        }
    }
}

fn summary_or_tool(request: &ApprovalRequest) -> String {
    if request.summary.is_empty() {
        request.tool_name.clone()
    } else {
        request.summary.clone()
    }
}

/// Composer placeholder while a request is pending (reference
/// priority order).
#[must_use]
pub fn pending_placeholder(request: &ApprovalRequest) -> &'static str {
    match card_kind(request) {
        CardKind::Question
        | CardKind::Confirm
        | CardKind::Select
        | CardKind::TextForm
        | CardKind::Elicitation => "Answer the questions above",
        CardKind::Secret
        | CardKind::Askpass
        | CardKind::CoordinatorBrief
        | CardKind::CoordinatorSettings
        | CardKind::CoordinatorNotes
        | CardKind::Pick
        | CardKind::Login
        | CardKind::Permission => "Choose above to continue",
        _ => "Resolve this approval request to continue",
    }
}

/// Typing-hint copy while a blocking card is held behind typing.
#[must_use]
pub fn typing_hint(request: &ApprovalRequest, provider_kind: &str) -> String {
    let agent = agent_name(provider_kind);
    let cap = {
        let mut chars = agent.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            None => agent.to_string(),
        }
    };
    let lead = match card_kind(request) {
        CardKind::Question | CardKind::Confirm | CardKind::Select | CardKind::TextForm => {
            format!("{cap} has a question")
        }
        CardKind::Askpass => format!("{cap} needs a password"),
        CardKind::Secret => format!("{cap} needs a key"),
        CardKind::Login => format!("{cap} needs a sign-in code"),
        CardKind::CoordinatorBrief | CardKind::CoordinatorSettings | CardKind::CoordinatorNotes => {
            format!("{cap} has a proposal")
        }
        _ => format!("{cap} needs your input"),
    };
    format!("{lead} · it opens when you pause")
}

#[cfg(test)]
mod tests {
    use super::*;
    use koko_protocol::requests::UserInputOption;

    fn request(tool: &str, input: Value) -> ApprovalRequest {
        ApprovalRequest {
            id: "a1".into(),
            tool_name: tool.into(),
            input,
            summary: "bash: git status".into(),
            ..Default::default()
        }
    }

    #[test]
    fn bash_card_has_reference_rows() {
        let card = approval_card(
            &request(
                "Bash",
                serde_json::json!({"command": "git status && git diff"}),
            ),
            "claude-code",
            "/home/test/project",
        );
        assert_eq!(card.title, "Run this command?");
        assert_eq!(card.options[0].label, "Run once");
        assert_eq!(
            card.options.last().unwrap().label,
            "Decline and tell Claude what to do instead"
        );
        assert_eq!(card.well.lines, vec!["git status", "git diff"]);
        assert!(card.reason_forwards);
        assert_eq!(card.chip, "project");
    }

    #[test]
    fn edit_card_builds_diff_well() {
        let card = approval_card(
            &request(
                "Edit",
                serde_json::json!({
                    "file_path": "src/main.rs",
                    "old_string": "a\nb\nc",
                    "new_string": "a\nx\nc"
                }),
            ),
            "codex",
            "",
        );
        assert_eq!(card.title, "Apply this edit?");
        assert_eq!(card.well.file, "main.rs");
        assert_eq!(card.well.added, 1);
        assert_eq!(card.well.removed, 1);
        assert_eq!(card.options[1].label, "Allow edits for this session");
        assert!(!card.reason_forwards);
    }

    #[test]
    fn acp_shows_generic_session_row() {
        let card = approval_card(
            &request("execute", serde_json::json!({"command": "ls"})),
            "acp",
            "/home/test/workspace/koko-v2-work/seed-projects/alpha",
        );
        assert_eq!(card.options.len(), 3);
        assert_eq!(card.options[1].label, "Allow this for this session");
        assert_eq!(card.chip, "…o-v2-work/seed-projects/alpha");
    }

    #[test]
    fn question_state_steps_and_validates() {
        let questions = vec![
            UserInputQuestion {
                id: "Layout?".into(),
                question: "Layout?".into(),
                options: vec![
                    UserInputOption {
                        label: "Grid".into(),
                        ..Default::default()
                    },
                    UserInputOption {
                        label: "List".into(),
                        ..Default::default()
                    },
                ],
                allow_custom: true,
                ..Default::default()
            },
            UserInputQuestion {
                id: "Scope?".into(),
                question: "Scope?".into(),
                multi_select: true,
                options: vec![UserInputOption {
                    label: "Workspace".into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
        ];
        let mut state = QuestionState::new(&questions);
        assert_eq!(state.primary_label(&questions), "Next");
        assert!(state.can_advance(&questions));
        state.step = 1;
        assert_eq!(state.primary_label(&questions), "Review");
        assert!(!state.can_advance(&questions));
        state.picked[1] = vec!["Workspace".into()];
        assert!(state.can_advance(&questions));
        let answers = state.answers(&questions).unwrap();
        assert_eq!(answers[0].answers, vec!["Grid"]);
        assert_eq!(answers[1].answers, vec!["Workspace"]);
    }

    #[test]
    fn record_copy_matches_reference() {
        let req = request("Bash", serde_json::json!({}));
        assert_eq!(
            record_text(&req, None, ApprovalOrigin::Manual, None),
            "Waiting to approve bash: git status"
        );
        assert_eq!(
            record_text(
                &req,
                Some(&ApprovalDecision::AllowOnce),
                ApprovalOrigin::FullAccess,
                None,
            ),
            "Allowed by Full access — bash: git status"
        );
        assert_eq!(
            record_text(
                &req,
                Some(&ApprovalDecision::Deny {
                    reason: Some("no".into())
                }),
                ApprovalOrigin::Manual,
                None
            ),
            "Declined bash: git status"
        );
    }

    #[test]
    fn single_choice_custom_text_becomes_a_note() {
        let questions = vec![UserInputQuestion {
            id: "Layout?".into(),
            question: "Layout?".into(),
            options: vec![UserInputOption {
                label: "Grid".into(),
                ..Default::default()
            }],
            allow_custom: true,
            ..Default::default()
        }];
        let mut state = QuestionState::new(&questions);
        state.custom[0] = "denser on mobile".into();
        let answers = state.answers(&questions).unwrap();
        assert_eq!(answers[0].answers, vec!["Grid", "denser on mobile"]);
    }

    #[test]
    fn computer_consent_card_rows_and_floor() {
        let background = approval_card(
            &request(
                "koko_computer_use",
                serde_json::json!({"app": "Safari", "mode": "background"}),
            ),
            "claude-code",
            "",
        );
        let labels: Vec<&str> = background
            .options
            .iter()
            .map(|o| o.label.as_str())
            .collect();
        assert_eq!(
            labels,
            vec![
                "Allow for this turn",
                "Allow for this session",
                "Always allow Safari in the background",
                "Decline and tell Claude what to do instead"
            ]
        );
        assert_eq!(background.title, "Let this chat use Safari?");
        assert_eq!(background.chip, "Computer use");
        assert!(background.reason_forwards);
        assert_eq!(
            background.options[2].decision,
            ApprovalDecision::Submit {
                response: serde_json::json!({ "scope": "always" })
            }
        );
        let foreground = approval_card(
            &request(
                "koko_computer_use",
                serde_json::json!({"app": "Safari", "mode": "foreground"}),
            ),
            "claude-code",
            "",
        );
        assert_eq!(
            foreground.options.len(),
            3,
            "no Always row in the foreground"
        );
        assert_eq!(
            foreground.title,
            "Let this chat take over your cursor in Safari?"
        );

        let consent = request("koko_computer_use", serde_json::json!({"app": "Safari"}));
        assert_eq!(answer_floor_remaining_ms(&consent, Some(1_000), 1_000), 750);
        assert_eq!(answer_floor_remaining_ms(&consent, Some(1_000), 1_749), 1);
        assert_eq!(answer_floor_remaining_ms(&consent, Some(1_000), 1_750), 0);
        assert_eq!(answer_floor_remaining_ms(&consent, None, 1_000), 0);
        let bash = request("Bash", serde_json::json!({"command": "ls"}));
        assert_eq!(answer_floor_remaining_ms(&bash, Some(1_000), 1_000), 0);
    }

    #[test]
    fn catastrophic_delete_confirm_names_target_once_only() {
        let mut card_request = request("Bash", serde_json::json!({"command": "rm -rf /srv/data"}));
        card_request.summary =
            koko_protocol::requests::catastrophic_confirmation_reason("/srv/data");
        let card = approval_card(&card_request, "claude-code", "/work/app");
        assert_eq!(card.title, "Delete /srv/data recursively?");
        assert_eq!(card.meta, card_request.summary);
        let labels: Vec<&str> = card.options.iter().map(|o| o.label.as_str()).collect();
        assert_eq!(
            labels,
            vec!["Delete once", "Decline and tell Claude what to do instead"],
            "no session row on a catastrophic confirm"
        );
        assert_eq!(card.well.kind, "command");
    }

    #[test]
    fn plan_note_beside_approval_blocks_the_send() {
        let plan = request(
            "AskUserQuestion",
            serde_json::json!({
                "questions": [{ "question": "Proceed?", "options": [{ "label": "Proceed" }, { "label": "Refine" }] }],
                "koko_plan_exit": { "approve_option_id": "proceed", "options": [{ "id": "proceed", "label": "Proceed" }, { "id": "refine", "label": "Refine" }] }
            }),
        );
        let answers = |texts: Vec<&str>| {
            vec![UserInputAnswer {
                id: "Proceed?".into(),
                answers: texts.into_iter().map(str::to_string).collect(),
                attachments: Vec::new(),
            }]
        };
        assert!(!plan_note_blocks_approval(&plan, &answers(vec!["Proceed"])));
        assert!(plan_note_blocks_approval(
            &plan,
            &answers(vec!["Proceed", "but smaller"])
        ));
        assert!(!plan_note_blocks_approval(
            &plan,
            &answers(vec!["Refine", "smaller first"])
        ));
    }

    #[test]
    fn expired_restore_keeps_only_touched_non_secret_answers() {
        let questions = vec![
            UserInputQuestion {
                id: "Layout?".into(),
                question: "Layout?\nPick one".into(),
                options: vec![UserInputOption {
                    label: "Grid".into(),
                    ..Default::default()
                }],
                allow_custom: true,
                ..Default::default()
            },
            UserInputQuestion {
                id: "Token?".into(),
                question: "Token?".into(),
                secret: true,
                allow_custom: true,
                ..Default::default()
            },
            UserInputQuestion {
                id: "Tone?".into(),
                question: "Tone?".into(),
                options: vec![UserInputOption {
                    label: "Warm".into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
        ];
        let mut state = QuestionState::new(&questions);
        // Untouched pre-picks restore nothing.
        assert_eq!(
            question_restore_lines(&questions, &state),
            Vec::<String>::new()
        );
        state.touched[0] = true;
        state.custom[0] = "denser on mobile".into();
        state.touched[1] = true;
        state.custom[1] = "hunter2".into();
        let lines = question_restore_lines(&questions, &state);
        assert_eq!(
            lines,
            vec!["For \u{201c}Layout? Pick one\u{201d}: Grid, denser on mobile"]
        );
        // Merge appends after the draft and never duplicates a line.
        let merged = merge_restore_text("my draft  \n", &lines);
        assert_eq!(merged, format!("my draft\n\n{}", lines[0]));
        assert_eq!(merge_restore_text(&merged, &lines), merged);
        assert_eq!(merge_restore_text("", &lines), lines[0]);
    }
}
