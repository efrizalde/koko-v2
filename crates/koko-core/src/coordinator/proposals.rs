//! Proposal cards (brief, settings, notes, git) the Coordinator
//! raises. Split from `coordinator.rs` verbatim; public paths
//! are re-exported by the parent module.

use koko_protocol::composer::ProviderStatus;
use koko_protocol::model::ProviderInstance;
use serde_json::Value;

use super::roles::RoleDefault;
use crate::settings_model::{CoordinatorAutonomy, CoordinatorWorkspace, rotation_budget_label};

/// A git action a coordinator card can propose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitAction {
    /// Push a branch.
    Push {
        /// Remote name.
        remote: String,
        /// Branch name.
        branch: String,
        /// Commits ahead.
        ahead: u32,
    },
    /// Push and open a pull request.
    OpenPr {
        /// Remote name.
        remote: String,
        /// Branch name.
        branch: String,
        /// Commits ahead.
        ahead: u32,
        /// PR title.
        title: String,
        /// Base branch.
        base: String,
    },
    /// Merge a pull request.
    MergePr {
        /// PR number.
        number: u32,
        /// PR title.
        title: String,
        /// Squash (true) or merge commit (false).
        squash: bool,
        /// Checks summary.
        checks: ChecksSummary,
    },
}

/// Pull-request checks summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChecksSummary {
    /// Total checks.
    pub total: u32,
    /// Passed checks.
    pub passed: u32,
    /// Failed checks.
    pub failed: u32,
    /// Pending checks.
    pub pending: u32,
    /// Skipped checks.
    pub skipped: u32,
}

/// Checks line and tone.
#[must_use]
pub fn checks_label(checks: ChecksSummary) -> Option<(String, ChecksTone)> {
    if checks.total == 0 {
        return None;
    }
    // A malformed breakdown can exceed the total; never print
    // more checks than exist.
    let checks = ChecksSummary {
        total: checks.total,
        passed: checks.passed.min(checks.total),
        failed: checks.failed.min(checks.total),
        pending: checks.pending.min(checks.total),
        skipped: checks.skipped.min(checks.total),
    };
    let plural = |count: u32, word: &str| {
        format!(
            "{count} {} {word}",
            if count == 1 { "check" } else { "checks" }
        )
    };
    if checks.failed > 0 {
        Some((plural(checks.failed, "failing"), ChecksTone::Bad))
    } else if checks.pending > 0 {
        Some((plural(checks.pending, "running"), ChecksTone::Pending))
    } else if checks.passed == 0 && checks.skipped > 0 {
        // Nothing ran: "0 checks passed" would read as success.
        Some((plural(checks.skipped, "skipped"), ChecksTone::Ok))
    } else if checks.passed == 0 {
        // A total with no breakdown (neutral/cancelled only, or
        // a malformed summary): no honest line to show.
        None
    } else {
        Some((plural(checks.passed, "passed"), ChecksTone::Ok))
    }
}

/// Checks line tone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChecksTone {
    /// All passed.
    Ok,
    /// Some failing.
    Bad,
    /// Some running.
    Pending,
}

/// One checkbox row on a proposal card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposalChange {
    /// Field path (`lead_autonomy`, `role_defaults.review`, note path...).
    pub path: String,
    /// Row label.
    pub label: String,
    /// Old value label.
    pub old_label: String,
    /// New value label.
    pub new_label: String,
    /// Checked for acceptance.
    pub selected: bool,
}

impl ProposalChange {
    /// Test id for the row.
    #[must_use]
    pub fn test_id(&self, kind: ProposalKind) -> String {
        match kind {
            ProposalKind::Notes => format!("coordinator-note-{}", self.path),
            _ => format!("coordinator-setting-{}", self.path),
        }
    }
}

/// Proposal card family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProposalKind {
    /// Project brief.
    Brief,
    /// Coordinator settings.
    Settings,
    /// Memory-note changes.
    Notes,
    /// Git approval.
    Git,
}

/// A coordinator proposal card, ready to render.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProposalCard {
    /// Card family.
    pub kind: ProposalKind,
    /// Card title.
    pub title: String,
    /// Detail line under the title.
    pub detail: String,
    /// Footnote, when one applies.
    pub footnote: Option<String>,
    /// Accept button label.
    pub accept_label: String,
    /// Decline button label.
    pub decline_label: &'static str,
    /// Saving label while the answer flies.
    pub saving_label: &'static str,
    /// Checkbox rows (settings/notes).
    pub changes: Vec<ProposalChange>,
    /// Editable brief text (brief cards).
    pub brief_text: Option<String>,
    /// Warning line (merge cards).
    pub warning: Option<String>,
    /// Checks line (merge cards).
    pub checks: Option<(String, ChecksTone)>,
}

impl ProposalCard {
    /// Selected change paths (the accepted set). A path
    /// listed twice is accepted once — the count on the
    /// accept button must match what applying sends — and a
    /// blank path names no change to apply.
    #[must_use]
    pub fn accepted_paths(&self) -> Vec<String> {
        let mut paths: Vec<String> = Vec::new();
        for change in self.changes.iter().filter(|change| change.selected) {
            let path = change.path.trim();
            if !path.is_empty() && !paths.iter().any(|kept| kept == path) {
                paths.push(path.to_string());
            }
        }
        paths
    }

    /// Accept label for the current selection.
    #[must_use]
    pub fn current_accept_label(&self) -> String {
        match self.kind {
            ProposalKind::Settings | ProposalKind::Notes => {
                let count = self.accepted_paths().len();
                format!(
                    "Apply {count} {}",
                    if count == 1 { "change" } else { "changes" }
                )
            }
            _ => self.accept_label.clone(),
        }
    }

    /// Whether accept is enabled.
    #[must_use]
    pub fn accept_enabled(&self) -> bool {
        match self.kind {
            ProposalKind::Brief => self
                .brief_text
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty()),
            ProposalKind::Settings | ProposalKind::Notes => !self.accepted_paths().is_empty(),
            ProposalKind::Git => true,
        }
    }
}

/// Brief card detail.
pub const BRIEF_DETAIL: &str =
    "From your setup answers. Edit anything before saving; only you can change the brief.";
/// Brief card footnote.
pub const BRIEF_FOOTNOTE: &str = "You can change it later in the Project tab.";
/// Brief empty-save hint.
pub const BRIEF_EMPTY_HINT: &str = "Write the brief before saving it, or decline.";
/// Settings card detail.
pub const SETTINGS_DETAIL: &str = "For this project. Untick anything you want to keep.";
/// Notes card detail.
pub const NOTES_DETAIL: &str = "Each change adds a dated claim. A replaced line is struck through. Untick anything you want to keep.";
/// Merge warning.
pub const MERGE_WARNING: &str = "This can't be undone from Koko.";
/// Answer-failure line.
pub const ANSWER_FAILED: &str = "Unable to send your answer. Check the connection and try again.";

/// Whether a brief card replaces the saved brief or saves a new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BriefSave {
    /// Replace the existing project brief.
    ReplaceExisting,
    /// Save as the project brief (none saved yet).
    SaveNew,
}

/// Builds a brief proposal card.
#[must_use]
pub fn brief_card(text: &str, save: BriefSave) -> ProposalCard {
    ProposalCard {
        kind: ProposalKind::Brief,
        title: if save == BriefSave::ReplaceExisting {
            "Replace the project brief?".to_string()
        } else {
            "Save this as the project brief?".to_string()
        },
        detail: BRIEF_DETAIL.to_string(),
        footnote: Some(BRIEF_FOOTNOTE.to_string()),
        accept_label: "Save brief".to_string(),
        decline_label: "Decline",
        saving_label: "Saving\u{2026}",
        changes: Vec::new(),
        brief_text: Some(text.to_string()),
        warning: None,
        checks: None,
    }
}

/// Builds a settings proposal card.
#[must_use]
pub fn settings_card(changes: Vec<ProposalChange>) -> ProposalCard {
    ProposalCard {
        kind: ProposalKind::Settings,
        title: "Apply these Coordinator settings?".to_string(),
        detail: SETTINGS_DETAIL.to_string(),
        footnote: None,
        accept_label: String::new(),
        decline_label: "Decline",
        saving_label: "Saving\u{2026}",
        changes,
        brief_text: None,
        warning: None,
        checks: None,
    }
}

/// Builds a notes proposal card.
#[must_use]
pub fn notes_card(changes: Vec<ProposalChange>) -> ProposalCard {
    // The title counts the changes applying can send:
    // blank paths name none and a duplicated path is one
    // change, however the rows are ticked.
    let mut paths: Vec<&str> = Vec::new();
    for change in &changes {
        let path = change.path.trim();
        if !path.is_empty() && !paths.contains(&path) {
            paths.push(path);
        }
    }
    let count = paths.len();
    ProposalCard {
        kind: ProposalKind::Notes,
        title: format!(
            "Apply {count} note {}?",
            if count == 1 { "change" } else { "changes" }
        ),
        detail: NOTES_DETAIL.to_string(),
        footnote: None,
        accept_label: String::new(),
        decline_label: "Decline",
        saving_label: "Saving\u{2026}",
        changes,
        brief_text: None,
        warning: None,
        checks: None,
    }
}

fn commits_label(count: u32) -> String {
    format!("{count} {}", if count == 1 { "commit" } else { "commits" })
}

/// Builds a git proposal card.
#[must_use]
pub fn git_card(action: &GitAction) -> ProposalCard {
    // Blank branch/remote/base/title parts drop out instead
    // of leaving "Push ?" / "to send to ." dangling, and a
    // zero PR number names no PR to merge.
    let send_detail = |ahead: u32, remote: &str| {
        if remote.trim().is_empty() {
            format!("{} to send.", commits_label(ahead))
        } else {
            format!("{} to send to {}.", commits_label(ahead), remote.trim())
        }
    };
    let (title, detail, accept_label, warning, checks) = match action {
        GitAction::Push {
            remote,
            branch,
            ahead,
        } => (
            if branch.trim().is_empty() {
                "Push this branch?".to_string()
            } else {
                format!("Push {}?", branch.trim())
            },
            send_detail(*ahead, remote),
            "Push".to_string(),
            None,
            None,
        ),
        GitAction::OpenPr {
            remote,
            branch,
            ahead,
            base,
            ..
        } => (
            if branch.trim().is_empty() {
                "Push and open a pull request?".to_string()
            } else {
                format!("Push {} and open a pull request?", branch.trim())
            },
            if base.trim().is_empty() {
                send_detail(*ahead, remote)
            } else if remote.trim().is_empty() {
                format!("{} ahead of {}.", commits_label(*ahead), base.trim())
            } else {
                format!(
                    "{} ahead of {} on {}.",
                    commits_label(*ahead),
                    base.trim(),
                    remote.trim()
                )
            },
            "Push and open PR".to_string(),
            None,
            None,
        ),
        GitAction::MergePr {
            number,
            title,
            squash,
            checks,
        } => (
            if *number == 0 {
                format!(
                    "{} this pull request?",
                    if *squash { "Squash-merge" } else { "Merge" }
                )
            } else {
                format!(
                    "{} PR #{number}?",
                    if *squash { "Squash-merge" } else { "Merge" }
                )
            },
            title.trim().to_string(),
            "Merge PR".to_string(),
            Some(MERGE_WARNING.to_string()),
            checks_label(*checks),
        ),
    };
    ProposalCard {
        kind: ProposalKind::Git,
        title,
        detail,
        footnote: None,
        accept_label,
        decline_label: "Decline",
        saving_label: "Saving\u{2026}",
        changes: Vec::new(),
        brief_text: None,
        warning,
        checks,
    }
}

/// Readable label for a settings-proposal value.
#[must_use]
pub fn setting_value_label(
    path: &str,
    value: Option<&Value>,
    statuses: &[ProviderStatus],
) -> String {
    let Some(value) = value else {
        return "Default".to_string();
    };
    // Integral floats (2.0) are the same count a JSON
    // encoder may spell either way; fractional/negative
    // values stay raw rather than rounding into a label.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "guarded finite integral float in u64 range"
    )]
    let value_u64 = value.as_u64().or_else(|| {
        value
            .as_f64()
            .filter(|n| {
                n.is_finite() && n.fract() == 0.0 && *n >= 0.0 && *n < 18_446_744_073_709_551_616.0
            })
            .map(|n| n as u64)
    });
    match path.trim() {
        "lead_autonomy" => value
            .as_str()
            .and_then(CoordinatorAutonomy::from_wire)
            .map_or_else(
                || value.to_string(),
                |autonomy| autonomy.label().to_string(),
            ),
        "lead_workspace" => value
            .as_str()
            .and_then(CoordinatorWorkspace::from_wire)
            .map_or_else(
                || value.to_string(),
                |workspace| workspace.label().to_string(),
            ),
        "lead_push_without_asking" => {
            if value.as_bool() == Some(true) {
                "Without asking".to_string()
            } else {
                "Ask first".to_string()
            }
        }
        "rotation_budget_tokens" => {
            value_u64.map_or_else(|| value.to_string(), rotation_budget_label)
        }
        "lead_max_children" => value_u64.map_or_else(
            || value.to_string(),
            |count| format!("{count} {}", if count == 1 { "agent" } else { "agents" }),
        ),
        _ if path.trim().starts_with("role_defaults.") => role_default_from_json(value)
            .and_then(|role| role.label(statuses))
            .unwrap_or_else(|| "Default".to_string()),
        _ => match value {
            // A blank proposed value reads as no value, not
            // as an empty row label.
            Value::String(text) if text.trim().is_empty() => "Default".to_string(),
            Value::String(text) => text.trim().to_string(),
            other => other.to_string(),
        },
    }
}

fn role_default_from_json(value: &Value) -> Option<RoleDefault> {
    let map = value.as_object()?;
    let provider = map.get("provider").and_then(|provider| {
        Some(ProviderInstance {
            kind: provider.get("kind")?.as_str()?.to_string(),
            instance: provider
                .get("instance")
                .and_then(Value::as_str)
                .unwrap_or("default")
                .to_string(),
        })
    });
    Some(RoleDefault {
        provider,
        model: map.get("model").and_then(Value::as_str).map(str::to_string),
        effort: map
            .get("effort")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

/// Card family for an approval tool name.
#[must_use]
pub fn proposal_kind_for_tool(tool_name: &str) -> Option<ProposalKind> {
    // Padded names still classify (card_kind trims too); case
    // stays significant — tool names are identifiers.
    match tool_name.trim() {
        "koko_coordinator_brief" => Some(ProposalKind::Brief),
        "koko_coordinator_settings" => Some(ProposalKind::Settings),
        "koko_coordinator_notes" => Some(ProposalKind::Notes),
        "koko_git" => Some(ProposalKind::Git),
        _ => None,
    }
}
