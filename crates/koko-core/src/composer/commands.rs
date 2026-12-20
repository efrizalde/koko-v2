//! Local slash commands, provider command catalogs, and the
//! native command specs the completion menu offers.

use std::collections::BTreeSet;

use koko_protocol::composer::{ProviderCommand, SkillInfo, SkillScope};

use super::completion::ChatScope;

/// Local slash commands (client-handled).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalCommand {
    /// Continue a saved session.
    Resume,
    /// Browse saved sessions.
    Sessions,
    /// Compact context.
    Compact,
    /// Start a fresh agent session.
    Clear,
    /// Start a new thread.
    New,
    /// Release the idle agent.
    Reconnect,
    /// Interrupt the running turn.
    Stop,
    /// Show agents and background processes.
    Activity,
    /// Start and coordinate helper agents.
    Agents,
    /// Attach files or images.
    Attach,
    /// Open a terminal in this thread.
    Terminal,
    /// Show the changes panel.
    Changes,
    /// Browse the project files.
    Files,
    /// Branch/commit/PR controls.
    Environment,
    /// Create a pull request.
    PullRequest,
    /// Archive this thread.
    Archive,
    /// Open settings.
    Settings,
    /// Review token usage and cost.
    Usage,
}

impl LocalCommand {
    /// Wire/display name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Resume => "resume",
            Self::Sessions => "sessions",
            Self::Compact => "compact",
            Self::Clear => "clear",
            Self::New => "new",
            Self::Reconnect => "reconnect",
            Self::Stop => "stop",
            Self::Activity => "activity",
            Self::Agents => "agents",
            Self::Attach => "attach",
            Self::Terminal => "terminal",
            Self::Changes => "changes",
            Self::Files => "files",
            Self::Environment => "environment",
            Self::PullRequest => "pr",
            Self::Archive => "archive",
            Self::Settings => "settings",
            Self::Usage => "usage",
        }
    }

    /// One-line hint shown beside the name.
    #[must_use]
    pub fn hint(self, scope: ChatScope) -> &'static str {
        match self {
            Self::Resume => "Continue a saved session",
            Self::Sessions => "Browse saved sessions",
            Self::Compact => "Compact context and keep conversation history",
            Self::Clear => "Start a fresh agent session; the transcript stays",
            Self::New => {
                if scope == ChatScope::Free {
                    "Start a new free chat"
                } else {
                    "Start a new thread in this project"
                }
            }
            Self::Reconnect => "Release the idle agent; resume history on your next message",
            Self::Stop => "Interrupt the running turn",
            Self::Activity => "Show agents and background processes",
            Self::Agents => "Start and coordinate helper agents",
            Self::Attach => "Attach files or images",
            Self::Terminal => "Open a terminal in this thread",
            Self::Changes => "Show the changes panel",
            Self::Files => "Browse the project files",
            Self::Environment => "Show branch, commit and pull request controls",
            Self::PullRequest => "Create a pull request from this thread",
            Self::Archive => "Archive this thread",
            Self::Settings => "Open settings",
            Self::Usage => "Review token usage and cost",
        }
    }

    /// Row label (capitalised name).
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Resume => "Resume",
            Self::Sessions => "Sessions",
            Self::Compact => "Compact",
            Self::Clear => "Clear",
            Self::New => "New",
            Self::Reconnect => "Reconnect",
            Self::Stop => "Stop",
            Self::Activity => "Activity",
            Self::Agents => "Agents",
            Self::Attach => "Attach",
            Self::Terminal => "Terminal",
            Self::Changes => "Changes",
            Self::Files => "Files",
            Self::Environment => "Environment",
            Self::PullRequest => "PR",
            Self::Archive => "Archive",
            Self::Settings => "Settings",
            Self::Usage => "Usage",
        }
    }
}

/// A dock panel a local command can open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockPanel {
    /// Agents and background processes.
    Activity,
    /// Helper agents.
    Agents,
    /// Changed files / diff.
    Changes,
    /// Project file explorer.
    Explorer,
}

/// What running a local command does (M5 surface routing).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalCommandAction {
    /// Open the Resume session dialog.
    OpenSessionsDialog,
    /// Compact the thread's context (`threads.compact`).
    CompactContext,
    /// Start a fresh agent session (`threads.session.clear`).
    ClearSession,
    /// Start a new draft.
    NewDraft,
    /// Release the idle agent (`threads.release`) and toast.
    ReleaseAgent,
    /// Interrupt the running turn (`threads.interrupt`).
    StopTurn,
    /// Open a dock panel.
    OpenDock(DockPanel),
    /// Open the file picker.
    AttachFiles,
    /// Create a terminal (`terminals.create`, 100×24).
    CreateTerminal,
    /// Create a pull request (`github.pr.create`).
    CreatePullRequest,
    /// Archive the thread (with the Undo toast).
    ArchiveThread,
    /// Open Settings.
    OpenSettings,
    /// Open the Usage page.
    OpenUsage,
}

impl LocalCommand {
    /// The surface action this command routes to.
    #[must_use]
    pub fn surface_action(self) -> LocalCommandAction {
        match self {
            Self::Resume | Self::Sessions => LocalCommandAction::OpenSessionsDialog,
            Self::Compact => LocalCommandAction::CompactContext,
            Self::Clear => LocalCommandAction::ClearSession,
            Self::New => LocalCommandAction::NewDraft,
            Self::Reconnect => LocalCommandAction::ReleaseAgent,
            Self::Stop => LocalCommandAction::StopTurn,
            Self::Activity => LocalCommandAction::OpenDock(DockPanel::Activity),
            Self::Agents => LocalCommandAction::OpenDock(DockPanel::Agents),
            Self::Attach => LocalCommandAction::AttachFiles,
            Self::Terminal => LocalCommandAction::CreateTerminal,
            Self::Changes | Self::Environment => LocalCommandAction::OpenDock(DockPanel::Changes),
            Self::Files => LocalCommandAction::OpenDock(DockPanel::Explorer),
            Self::PullRequest => LocalCommandAction::CreatePullRequest,
            Self::Archive => LocalCommandAction::ArchiveThread,
            Self::Settings => LocalCommandAction::OpenSettings,
            Self::Usage => LocalCommandAction::OpenUsage,
        }
    }

    /// Toast shown after the command lands, when one applies.
    #[must_use]
    pub fn completion_toast(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Reconnect => Some((
                "Agent released",
                "Your next message resumes the saved conversation.",
            )),
            Self::PullRequest => Some(("Pull request opened", "It is linked in the transcript.")),
            _ => None,
        }
    }
}

/// Terminal size `/terminal` creates.
pub const TERMINAL_COLS: u32 = 100;
/// Terminal rows `/terminal` creates.
pub const TERMINAL_ROWS: u32 = 24;

/// Names a harness may also define; its own short name prefixes
/// collisions so both stay reachable.
pub const LOCAL_COMMAND_NAMES: [&str; 17] = [
    "resume",
    "sessions",
    "clear",
    "new",
    "stop",
    "activity",
    "agents",
    "reconnect",
    "attach",
    "changes",
    "terminal",
    "files",
    "environment",
    "pr",
    "archive",
    "settings",
    "usage",
];

const CONTROL_COMMANDS: [&str; 9] = [
    "model",
    "effort",
    "fast",
    "switch",
    "new",
    "resume",
    "fork",
    "clear",
    "approvals",
];
const OMP_TERMINAL_COMMANDS: [&str; 10] = [
    "stats",
    "trace",
    "browser",
    "ssh",
    "marketplace",
    "share",
    "computer",
    "move",
    "wt",
    "fullscreen",
];

/// Provider kinds are wire words: padding/casing from a
/// daemon build must not change gating or labels.
fn kind_word(kind: &str) -> String {
    kind.trim().to_lowercase()
}

fn provider_short_name(kind: &str) -> &str {
    match kind_word(kind).as_str() {
        "claude-code" => "claude",
        "antigravity" => "agy",
        "grok-build" => "grok",
        _ => kind.trim(),
    }
}

/// Provider display label (`Claude Code`, `Codex`, ...).
#[must_use]
pub fn provider_label(kind: &str) -> String {
    match kind_word(kind).as_str() {
        "claude-code" => "Claude Code".to_string(),
        "codex" => "Codex".to_string(),
        "opencode" => "OpenCode".to_string(),
        "pi" => "pi".to_string(),
        "omp" => "Oh My Pi".to_string(),
        "cursor" => "Cursor".to_string(),
        "antigravity" => "Antigravity".to_string(),
        "grok-build" => "Grok Build".to_string(),
        "acp" => "ACP".to_string(),
        _ => kind.trim().to_string(),
    }
}

/// Whether the provider can steer a running turn (UI gating;
/// the daemon is authoritative and may fall back to queueing).
#[must_use]
pub fn can_steer(kind: &str) -> bool {
    matches!(
        kind_word(kind).as_str(),
        "claude-code" | "codex" | "cursor" | "pi" | "omp"
    )
}

/// Whether the thread has a live provider session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderSession {
    /// A provider session exists to compact.
    Present,
    /// No provider session yet.
    Absent,
}

/// Whether `/compact` applies to this provider.
#[must_use]
pub fn can_compact(kind: &str, session: ProviderSession) -> bool {
    session == ProviderSession::Present
        && matches!(
            kind_word(kind).as_str(),
            "codex" | "pi" | "omp" | "opencode" | "cursor" | "claude-code"
        )
}

/// ACP `$name` commands as synthetic skills (`acp://skill/...`).
#[must_use]
pub fn agent_command_skills(commands: &[ProviderCommand], provider_kind: &str) -> Vec<SkillInfo> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut out = Vec::new();
    for command in commands {
        if kind_word(provider_kind) != "acp" || !command.name.trim_start().starts_with('$') {
            continue;
        }
        let name = command.name.trim_start()[1..].trim();
        if name.is_empty() || !seen.insert(name.to_lowercase()) {
            continue;
        }
        out.push(SkillInfo {
            name: name.to_string(),
            display_name: None,
            description: if command.description.trim().is_empty() {
                None
            } else {
                Some(command.description.trim().to_string())
            },
            path: format!("acp://skill/{}", percent_encode(name)),
            scope: SkillScope::Other,
            enabled: true,
            home: None,
            plugin: None,
        });
    }
    out
}

fn percent_encode(s: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for byte in s.bytes() {
        if byte.is_ascii_alphanumeric() || "-_.~".contains(byte as char) {
            out.push(byte as char);
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// A native command prepared for listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeCommandSpec {
    /// Display name (short-prefixed on collision).
    pub name: String,
    /// Row label.
    pub label: String,
    /// Raw invocation inserted as text.
    pub invocation: String,
    /// Description.
    pub description: String,
}

/// Filters + renames harness commands for the `/` list.
#[must_use]
pub fn native_command_specs(
    commands: &[ProviderCommand],
    provider_kind: &str,
) -> Vec<NativeCommandSpec> {
    let kind = kind_word(provider_kind);
    // One row per invocation: the same command listed
    // twice (padded/cased) is one command, first wins.
    let mut seen: BTreeSet<String> = BTreeSet::new();
    commands
        .iter()
        .filter(|c| {
            let name = c.name.trim();
            // A blank name invokes nothing; padded/cased
            // control names are still control commands.
            if name.is_empty()
                || c.source
                    .as_deref()
                    .is_some_and(|source| source.trim().eq_ignore_ascii_case("skill"))
                || CONTROL_COMMANDS
                    .iter()
                    .any(|control| name.eq_ignore_ascii_case(control))
            {
                return false;
            }
            if kind == "acp" && name.starts_with('$') {
                return false;
            }
            if kind == "omp"
                && OMP_TERMINAL_COMMANDS
                    .iter()
                    .any(|terminal| name.eq_ignore_ascii_case(terminal))
            {
                return false;
            }
            if kind == "antigravity"
                && ["browser", "schedule"]
                    .iter()
                    .any(|hidden| name.eq_ignore_ascii_case(hidden))
            {
                return false;
            }
            !name.eq_ignore_ascii_case("compact") || (kind == "omp" && !c.subcommands.is_empty())
        })
        .filter(|c| seen.insert(c.name.trim().to_lowercase()))
        .map(|c| {
            let raw = c.name.trim();
            let name = if raw.eq_ignore_ascii_case("compact")
                || LOCAL_COMMAND_NAMES
                    .iter()
                    .any(|local| raw.eq_ignore_ascii_case(local))
            {
                format!("{}:{}", provider_short_name(provider_kind), raw)
            } else {
                raw.to_string()
            };
            NativeCommandSpec {
                label: command_label(&name),
                name,
                invocation: raw.to_string(),
                description: c.description.trim().to_string(),
            }
        })
        .collect()
}

fn command_label(name: &str) -> String {
    let words = name.replace(['-', '_'], " ");
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}
