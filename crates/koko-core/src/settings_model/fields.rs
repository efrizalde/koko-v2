//! Shared-field (Mixed) detection, field value descriptions,
//! and validation for settings fields.

use std::collections::BTreeMap;

use koko_protocol::composer::PermissionMode;
use koko_protocol::settings::{BackgroundSettings, OlderAfter};
use serde_json::{Value, json};

/// Fields shared across machines (everything else is per-machine).
pub const SHARED_FIELDS: [&str; 15] = [
    "default_provider",
    "default_permission_mode",
    "worktrees_default",
    "automatic_worktree_cleanup",
    "generate_titles",
    "title_provider",
    "notifications",
    "auto_update_harnesses",
    "check_harness_versions",
    "auto_update_daemon",
    "update_track",
    "orchestration",
    "tell_agents_about_koko",
    "ask_deadlines",
    "older_after",
];

/// Whether a settings path is a shared field (including the
/// dynamic `providers.{kind}.model`).
#[must_use]
pub fn is_shared_field(path: &str) -> bool {
    // Padding around a segment is not part of the path,
    // like the settings document's own path reads.
    let mut parts = path.split('.').map(str::trim);
    match parts.next() {
        Some("providers") => {
            parts.next().is_some_and(|kind| !kind.is_empty())
                && parts.next() == Some("model")
                && parts.next().is_none()
        }
        Some(field) => parts.next().is_none() && SHARED_FIELDS.contains(&field),
        None => false,
    }
}

/// One machine's value for a shared field.
#[derive(Debug, Clone, PartialEq)]
pub struct NetworkFieldValue {
    /// Machine id.
    pub machine_id: String,
    /// Machine display name.
    pub machine_name: String,
    /// This is the machine the user is on.
    pub is_self: bool,
    /// The value, or None when unset there.
    pub value: Option<Value>,
}

/// A shared field as the network view reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct NetworkField {
    /// Settings path.
    pub path: String,
    /// Per-machine values.
    pub values: Vec<NetworkFieldValue>,
    /// Machines whose value has not arrived yet.
    pub pending_machines: Vec<String>,
}

/// The Mixed mark a disagreeing shared field carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MixedMark {
    /// "Waiting for {machines}" while values are outstanding.
    pub waiting_line: Option<String>,
    /// Menu label.
    pub menu_label: &'static str,
}

/// Whether two machines' values are the same setting: unset
/// only equals unset, and JSON numbers compare by value
/// (`1` on one machine, `1.0` on another is agreement).
fn same_value(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => !crate::settings::is_customized(x, y),
        _ => false,
    }
}

/// Whether the machines disagree on a field (unset counts).
#[must_use]
pub fn is_mixed(field: &NetworkField) -> bool {
    let mut distinct: Vec<&Option<Value>> = Vec::new();
    for entry in &field.values {
        if !distinct
            .iter()
            .any(|seen| same_value(seen.as_ref(), entry.value.as_ref()))
        {
            distinct.push(&entry.value);
        }
    }
    distinct.len() > 1
}

/// The Mixed mark for a field, when it is mixed.
#[must_use]
pub fn mixed_mark(field: &NetworkField) -> Option<MixedMark> {
    if !is_mixed(field) {
        return None;
    }
    let waiting_line = if field.pending_machines.is_empty() {
        None
    } else {
        Some(format!("Waiting for {}", field.pending_machines.join(", ")))
    };
    Some(MixedMark {
        waiting_line,
        menu_label: "On each machine",
    })
}

/// One "Use {value} on all machines" menu item.
#[derive(Debug, Clone, PartialEq)]
pub struct MixedUseItem {
    /// Menu label.
    pub label: String,
    /// Value to write everywhere.
    pub value: Option<Value>,
    /// Machines currently holding it.
    pub machines: Vec<String>,
}

/// The distinct values a Mixed menu offers.
#[must_use]
pub fn mixed_use_items(field: &NetworkField) -> Vec<MixedUseItem> {
    let mut items: Vec<MixedUseItem> = Vec::new();
    for entry in &field.values {
        if let Some(item) = items
            .iter_mut()
            .find(|item| same_value(item.value.as_ref(), entry.value.as_ref()))
        {
            item.machines.push(entry.machine_name.clone());
        } else {
            items.push(MixedUseItem {
                label: format!(
                    "Use {} on all machines",
                    describe_field_value(&field.path, entry.value.as_ref())
                ),
                value: entry.value.clone(),
                machines: vec![entry.machine_name.clone()],
            });
        }
    }
    items
}

/// Human label for a shared field's value.
#[must_use]
pub fn describe_field_value(path: &str, value: Option<&Value>) -> String {
    let Some(value) = value else {
        return "Not set".to_string();
    };
    // Paths and wire values compare trimmed + lowercased: a
    // padded/cased stored value still gets its picker label
    // instead of raw text or the unknown fallback.
    match path.trim() {
        "default_permission_mode" => value.as_str().map_or_else(
            || value.to_string(),
            |raw| permission_mode_name(parse_permission_mode(raw)).to_string(),
        ),
        "older_after" => value.as_str().map_or_else(
            || value.to_string(),
            |raw| older_after_label(parse_older_after(raw)).to_string(),
        ),
        _ => match value {
            Value::Bool(true) => "On".to_string(),
            Value::Bool(false) => "Off".to_string(),
            Value::String(text) => text.clone(),
            other => other.to_string(),
        },
    }
}

fn parse_permission_mode(raw: &str) -> PermissionMode {
    match raw.trim().to_lowercase().as_str() {
        "supervised" => PermissionMode::Supervised,
        "accept-edits" => PermissionMode::AcceptEdits,
        "auto" => PermissionMode::Auto,
        "full-access" => PermissionMode::FullAccess,
        _ => PermissionMode::Unknown,
    }
}

fn parse_older_after(raw: &str) -> OlderAfter {
    match raw.trim().to_lowercase().as_str() {
        "never" => OlderAfter::Never,
        "three_days" => OlderAfter::ThreeDays,
        "thirty_days" => OlderAfter::ThirtyDays,
        "seven_days" => OlderAfter::SevenDays,
        _ => OlderAfter::Unknown,
    }
}

/// Settings name for a permission mode.
#[must_use]
pub fn permission_mode_name(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::Supervised | PermissionMode::Unknown => "Supervised",
        PermissionMode::AcceptEdits => "Accept edits",
        PermissionMode::Auto => "Auto",
        PermissionMode::FullAccess => "Full access",
    }
}

/// One-line hint under a permission mode.
#[must_use]
pub fn permission_mode_hint(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::Supervised | PermissionMode::Unknown => {
            "Ask before editing files or running commands"
        }
        PermissionMode::AcceptEdits => "Edit files freely, ask before running commands",
        PermissionMode::Auto => "Ask only for actions that look unsafe",
        PermissionMode::FullAccess => "Any file, any command, the whole internet",
    }
}

/// Warning shown when Full access is picked.
pub const FULL_ACCESS_WARNING: &str = "Agents can change any file and reach the internet without asking. Use it only for folders you trust.";

/// Label for an Older threshold.
#[must_use]
pub fn older_after_label(older_after: OlderAfter) -> &'static str {
    match older_after {
        OlderAfter::Never => "Never",
        OlderAfter::ThreeDays => "3 days",
        OlderAfter::SevenDays | OlderAfter::Unknown => "7 days",
        OlderAfter::ThirtyDays => "30 days",
    }
}

/// Older choices in picker order.
pub const OLDER_CHOICES: [OlderAfter; 4] = [
    OlderAfter::Never,
    OlderAfter::ThreeDays,
    OlderAfter::SevenDays,
    OlderAfter::ThirtyDays,
];

/// Question-deadline cap choices (seconds, label).
pub const ASK_DEADLINE_CHOICES: [(u64, &str); 5] = [
    (300, "5 minutes"),
    (900, "15 minutes"),
    (1800, "30 minutes"),
    (3600, "1 hour"),
    (14400, "4 hours"),
];

/// Whether a deadline cap is inside the daemon's 60s–4h range.
#[must_use]
pub fn validate_ask_deadline_max(seconds: u64) -> bool {
    (60..=14400).contains(&seconds)
}

/// Compaction threshold range error (verbatim).
pub const COMPACTION_THRESHOLD_ERROR: &str =
    "Set the auto-compact threshold between 100 000 and 1 000 000 tokens, or choose Default.";

/// Validates an auto-compact threshold (None = Default).
///
/// # Errors
///
/// Returns [`COMPACTION_THRESHOLD_ERROR`] outside 100 000–1 000 000.
pub fn validate_compaction_threshold(tokens: Option<u64>) -> Result<(), &'static str> {
    match tokens {
        None => Ok(()),
        Some(value) if (100_000..=1_000_000).contains(&value) => Ok(()),
        Some(_) => Err(COMPACTION_THRESHOLD_ERROR),
    }
}

/// One numeric Background field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundField {
    /// Idle-session release delay.
    SessionIdle,
    /// Idle sessions kept.
    MaxIdleSessions,
    /// Idle-terminal close delay.
    TerminalIdle,
    /// Daemon idle exit.
    DaemonIdleExit,
}

impl BackgroundField {
    /// All numeric fields, in section order.
    pub const ALL: [Self; 4] = [
        Self::SessionIdle,
        Self::MaxIdleSessions,
        Self::TerminalIdle,
        Self::DaemonIdleExit,
    ];

    /// Row label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::SessionIdle => "Release idle sessions after",
            Self::MaxIdleSessions => "Idle sessions to keep",
            Self::TerminalIdle => "Close idle terminals after",
            Self::DaemonIdleExit => "Exit when idle after",
        }
    }

    /// Unit suffix.
    #[must_use]
    pub fn unit(self) -> &'static str {
        match self {
            Self::MaxIdleSessions => "sessions",
            _ => "minutes",
        }
    }

    /// Stepper step.
    #[must_use]
    pub fn step(self) -> u32 {
        match self {
            Self::MaxIdleSessions => 1,
            _ => 5,
        }
    }

    /// Current value from a settings document.
    #[must_use]
    pub fn value(self, background: &BackgroundSettings) -> u32 {
        match self {
            Self::SessionIdle => background.session_idle_minutes,
            Self::MaxIdleSessions => background.max_idle_sessions,
            Self::TerminalIdle => background.terminal_idle_minutes,
            Self::DaemonIdleExit => background.daemon_idle_exit_minutes,
        }
    }

    /// Applies a value.
    pub fn set(self, background: &mut BackgroundSettings, value: u32) {
        match self {
            Self::SessionIdle => background.session_idle_minutes = value,
            Self::MaxIdleSessions => background.max_idle_sessions = value,
            Self::TerminalIdle => background.terminal_idle_minutes = value,
            Self::DaemonIdleExit => background.daemon_idle_exit_minutes = value,
        }
    }

    /// Value label (`Off` for zero).
    #[must_use]
    pub fn value_label(self, value: u32) -> String {
        if value == 0 {
            "Off".to_string()
        } else if value == 1 {
            // Singular unit: "1 minute" / "1 session".
            let unit = self.unit();
            format!("1 {}", unit.strip_suffix('s').unwrap_or(unit))
        } else {
            format!("{value} {}", self.unit())
        }
    }
}

/// Validates a Background numeric value (0 = off, always valid).
#[must_use]
pub fn validate_background_value(field: BackgroundField, value: u32) -> bool {
    let _ = field;
    value <= 100_000
}

/// Coordinator autonomy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CoordinatorAutonomy {
    /// Start work right away.
    Act,
    /// Plan first for larger work.
    #[default]
    ProposeLarge,
    /// Plan before any work.
    ProposeAll,
}

impl CoordinatorAutonomy {
    /// Wire value.
    #[must_use]
    pub fn wire(self) -> &'static str {
        match self {
            Self::Act => "act",
            Self::ProposeLarge => "propose_large",
            Self::ProposeAll => "propose_first",
        }
    }

    /// From a wire value.
    #[must_use]
    pub fn from_wire(raw: &str) -> Option<Self> {
        // Padded values still parse; case stays significant.
        match raw.trim() {
            "act" => Some(Self::Act),
            "propose_large" => Some(Self::ProposeLarge),
            "propose_first" => Some(Self::ProposeAll),
            _ => None,
        }
    }

    /// Option label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Act => "Act",
            Self::ProposeLarge => "Propose large",
            Self::ProposeAll => "Propose all",
        }
    }

    /// Option hint.
    #[must_use]
    pub fn hint(self) -> &'static str {
        match self {
            Self::Act => "Starts work right away and reports when it's done.",
            Self::ProposeLarge => {
                "Small fixes start right away. Larger work and protocol changes get a plan first."
            }
            Self::ProposeAll => "Proposes a plan before any work.",
        }
    }
}

/// Where delegated agents work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CoordinatorWorkspace {
    /// The project's own checkout.
    #[default]
    Shared,
    /// A worktree per agent.
    Worktree,
}

impl CoordinatorWorkspace {
    /// Wire value.
    #[must_use]
    pub fn wire(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::Worktree => "worktree",
        }
    }

    /// From a wire value.
    #[must_use]
    pub fn from_wire(raw: &str) -> Option<Self> {
        // Padded values still parse; case stays significant.
        match raw.trim() {
            "shared" => Some(Self::Shared),
            "worktree" => Some(Self::Worktree),
            _ => None,
        }
    }

    /// Option label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Shared => "This checkout",
            Self::Worktree => "Own worktree",
        }
    }
}

/// Coordinator rotation budget choices (tokens; 0 = Off).
pub const ROTATION_BUDGET_CHOICES: [(u64, &str); 5] = [
    (100_000, "100k"),
    (200_000, "200k"),
    (400_000, "400k"),
    (0, "Off"),
    (u64::MAX, "Use default"),
];

/// Label for a rotation budget.
#[must_use]
pub fn rotation_budget_label(tokens: u64) -> String {
    match tokens {
        0 => "Off".to_string(),
        // The "Use default" choice's sentinel value; never show
        // it as a raw token count.
        u64::MAX => "Use default".to_string(),
        value if value % 1000 == 0 => format!("{}k", value / 1000),
        value => value.to_string(),
    }
}

/// Validates a rotation budget (0 = Off; otherwise at least 50k).
#[must_use]
pub fn validate_rotation_budget(tokens: u64) -> bool {
    tokens == 0 || tokens >= 50_000
}

/// Validates a max-children count (1–16).
#[must_use]
pub fn validate_max_children(count: u32) -> bool {
    (1..=16).contains(&count)
}

/// Validates a delegation depth (1–4).
#[must_use]
pub fn validate_delegation_depth(depth: u32) -> bool {
    (1..=4).contains(&depth)
}

/// JSON for a coordinator defaults patch inside `orchestration`.
#[must_use]
pub fn orchestration_patch(fields: &BTreeMap<String, Value>) -> Value {
    json!({ "orchestration": fields })
}
