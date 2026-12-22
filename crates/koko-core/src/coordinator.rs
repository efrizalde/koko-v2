//! Coordinator domain model (M5): the coordinator draft, the
//! `coordinator.open` parameter builder and its validation,
//! the create-race decision, thread chrome deltas, per-project
//! override settings, and the proposal cards (brief, settings,
//! notes, git) the Coordinator raises.

use koko_protocol::composer::{PermissionMode, ProviderStatus};
use koko_protocol::model::{ProviderInstance, ThreadSummary};
use koko_protocol::surfaces::{CoordinatorOpenParams, CoordinatorOpenResult};

/// Draft eyebrow for a coordinator draft.
pub const DRAFT_EYEBROW: &str = "Let\u{2019}s coordinate in";
/// Draft eyebrow for an ordinary thread draft.
pub const THREAD_DRAFT_EYEBROW: &str = "Let\u{2019}s work in";
/// Hint under the coordinator draft heading.
pub const DRAFT_HINT: &str =
    "Tell the Coordinator about this project. It asks a few questions to set itself up.";
/// Coordinator draft placeholder.
pub const DRAFT_PLACEHOLDER: &str =
    "Describe the outcome, constraints, and what success looks like";
/// Send-disabled reason with no project picked.
pub const NO_PROJECT_REASON: &str = "Choose a project for the Coordinator.";
/// Refusal for an image-only opening.
pub const IMAGE_ONLY_REASON: &str = "Tell the Coordinator about the project first.";
/// Sidebar create-row label.
pub const CREATE_ROW_LABEL: &str = "Create coordinator";
/// Coordinator row label in the sidebar.
pub const OPEN_ROW_LABEL: &str = "Open coordinator";
/// Titlebar label on a coordinator thread.
pub const TITLEBAR_LABEL: &str = "Project coordinator";
/// Refresh-context action label.
pub const REFRESH_CONTEXT_LABEL: &str = "Refresh context";
/// Refresh-context label while rotating.
pub const REFRESHING_CONTEXT_LABEL: &str = "Refreshing context\u{2026}";
/// Tooltip for the edits-not-blocked chip.
pub const EDITS_NOT_BLOCKED_HINT: &str =
    "Codex and Cursor can't block file edits, so the Coordinator follows its instructions only.";
/// Harness-switch guard copy while a turn runs.
pub const SWITCH_RUNNING_GUARD: &str =
    "Finish or stop the Coordinator's current turn before changing its harness.";
/// Validation error: no usable harness.
pub const NO_HARNESS_ERROR: &str = "Choose an available harness for the Coordinator.";
/// Validation error: effort the model does not offer.
pub const BAD_EFFORT_ERROR: &str = "Choose an available effort for the Coordinator.";
/// Validation error: unsupported permission mode.
pub const BAD_PERMISSION_ERROR: &str = "Choose a permission mode supported by this provider.";

/// What a draft is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DraftPurpose {
    /// An ordinary thread.
    #[default]
    Thread,
    /// The project's Coordinator.
    Coordinator,
}

/// What a draft send carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftContent {
    /// Words (attachments may ride along).
    Text,
    /// Attachments but no words.
    ImageOnly,
}

/// A draft's purpose and project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoordinatorDraft {
    /// Draft purpose.
    pub purpose: DraftPurpose,
    /// Picked project, when one is picked.
    pub project_id: Option<String>,
    /// Picked project name.
    pub project_name: Option<String>,
}

impl CoordinatorDraft {
    /// A coordinator draft for a project.
    #[must_use]
    pub fn coordinator(project_id: Option<String>, project_name: Option<String>) -> Self {
        Self {
            purpose: DraftPurpose::Coordinator,
            project_id,
            project_name,
        }
    }

    /// Draft storage key.
    #[must_use]
    pub fn draft_key(&self) -> String {
        // Padding is not identity, and a blank project id
        // is no project: neither may split one draft's
        // storage across spellings.
        let id = self
            .project_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty());
        match (self.purpose, id) {
            (DraftPurpose::Coordinator, Some(id)) => format!("coordinator:{id}"),
            (DraftPurpose::Coordinator, None) => "coordinator:none".to_string(),
            (DraftPurpose::Thread, Some(id)) => format!("project:{id}"),
            (DraftPurpose::Thread, None) => "project:free".to_string(),
        }
    }

    /// Eyebrow line above the project picker.
    #[must_use]
    pub fn eyebrow(&self) -> &'static str {
        match self.purpose {
            DraftPurpose::Coordinator => DRAFT_EYEBROW,
            DraftPurpose::Thread => THREAD_DRAFT_EYEBROW,
        }
    }

    /// Hint line, when the purpose carries one.
    #[must_use]
    pub fn hint(&self) -> Option<&'static str> {
        match self.purpose {
            DraftPurpose::Coordinator => Some(DRAFT_HINT),
            DraftPurpose::Thread => None,
        }
    }

    /// Composer placeholder.
    #[must_use]
    pub fn placeholder(&self) -> String {
        match self.purpose {
            DraftPurpose::Coordinator => DRAFT_PLACEHOLDER.to_string(),
            DraftPurpose::Thread => match self
                .project_name
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty())
            {
                Some(name) => format!("What should we work on in {name}?"),
                None => "What should we work on?".to_string(),
            },
        }
    }

    /// Validates a send from this draft.
    ///
    /// # Errors
    ///
    /// Returns the user-facing reason when the send is refused.
    pub fn validate_send(&self, text: &str, content: DraftContent) -> Result<(), &'static str> {
        if self.purpose != DraftPurpose::Coordinator {
            return Ok(());
        }
        // A blank project id names no project.
        if self
            .project_id
            .as_deref()
            .is_none_or(|id| id.trim().is_empty())
        {
            return Err(NO_PROJECT_REASON);
        }
        if content == DraftContent::ImageOnly || text.trim().is_empty() {
            return Err(IMAGE_ONLY_REASON);
        }
        Ok(())
    }

    /// Picking another project keeps the coordinator purpose.
    pub fn pick_project(&mut self, project_id: String, project_name: String) {
        self.project_id = Some(project_id);
        self.project_name = Some(project_name);
    }
}

/// The harness/model/effort/permission a coordinator opens with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoordinatorTarget {
    /// Harness + instance.
    pub provider: ProviderInstance,
    /// Model selector, when picked.
    pub model: Option<String>,
    /// Effort, when picked.
    pub effort: Option<String>,
    /// Permission mode, when picked.
    pub permission_mode: Option<PermissionMode>,
}

/// Validates a target against the provider catalog and fills
/// defaults (instance, permission mode).
///
/// # Errors
///
/// Returns the user-facing validation message when the harness,
/// effort, or permission mode cannot be used.
pub fn validate_target(
    target: &CoordinatorTarget,
    statuses: &[ProviderStatus],
) -> Result<CoordinatorTarget, &'static str> {
    // Kind is trimmed like model/effort below, and a blank
    // kind names no harness even if a malformed catalog row
    // carries one. The catalog side trims too: padding on a
    // catalog row is not a different harness.
    let kind = target.provider.kind.trim();
    let provider = statuses
        .iter()
        .find(|candidate| !kind.is_empty() && candidate.kind.trim() == kind)
        .filter(|candidate| candidate.available)
        .ok_or(NO_HARNESS_ERROR)?;
    let model = target
        .model
        .as_deref()
        .map(str::trim)
        .filter(|model| !model.is_empty())
        .map(str::to_string);
    let effort = target
        .effort
        .as_deref()
        .map(str::trim)
        .filter(|effort| !effort.is_empty())
        .map(str::to_string);
    if let Some(effort) = &effort {
        // The same resolution the composer chip uses:
        // variant selector -> model -> provider. A variant
        // id (`fast+1m`) is a sendable selector, so its own
        // effort list governs, not the provider's.
        let picked = crate::composer::find_model(provider, model.as_deref());
        let offered = crate::composer::effort_options(provider, picked, model.as_deref());
        if !offered.is_empty() && !offered.iter().any(|entry| entry == effort) {
            return Err(BAD_EFFORT_ERROR);
        }
    }
    let supported_modes = &provider.supported_permission_modes;
    let permission_mode = match target.permission_mode {
        Some(mode) => {
            if !supported_modes.is_empty() && !supported_modes.contains(&mode) {
                return Err(BAD_PERMISSION_ERROR);
            }
            Some(mode)
        }
        None => {
            if supported_modes.is_empty() || supported_modes.contains(&PermissionMode::Supervised) {
                Some(PermissionMode::Supervised)
            } else {
                supported_modes.first().copied()
            }
        }
    };
    let picked_instance = target.provider.instance.trim();
    let instance = if picked_instance.is_empty() {
        // Blank catalog entries name no account: skip them
        // when defaulting instead of sending one verbatim.
        let mut usable = provider
            .instances
            .iter()
            .map(|entry| entry.trim())
            .filter(|entry| !entry.is_empty());
        if usable.clone().any(|entry| entry == "default") {
            "default".to_string()
        } else {
            usable
                .next()
                .map_or_else(|| "default".to_string(), str::to_string)
        }
    } else {
        picked_instance.to_string()
    };
    Ok(CoordinatorTarget {
        provider: ProviderInstance {
            kind: kind.to_string(),
            instance,
        },
        model,
        effort,
        permission_mode,
    })
}

/// Builds `coordinator.open` params from a validated target.
#[must_use]
pub fn build_open_params(
    project_id: &str,
    target: &CoordinatorTarget,
    opening_message: Option<&str>,
    thread_id: Option<&str>,
    message_id: Option<&str>,
) -> CoordinatorOpenParams {
    // Ids clean like the opening message: blank names no
    // thread/message (absent, not an empty-string id the
    // daemon must refuse), padding is not part of the id.
    let clean_id = |id: Option<&str>| {
        id.map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_string)
    };
    CoordinatorOpenParams {
        project_id: project_id.trim().to_string(),
        provider: target.provider.clone(),
        model: target.model.clone(),
        effort: target.effort.clone(),
        permission_mode: target.permission_mode,
        opening_message: opening_message
            .map(str::trim)
            .filter(|message| !message.is_empty())
            .map(str::to_string),
        thread_id: clean_id(thread_id),
        message_id: clean_id(message_id),
    }
}

/// What to do with a coordinator send.
#[derive(Debug, Clone, PartialEq)]
pub enum CoordinatorSendDecision {
    /// A coordinator already exists locally: select and send normally.
    SendNormal {
        /// Existing coordinator thread id.
        thread_id: String,
    },
    /// Open one with these params.
    Open {
        /// `coordinator.open` params.
        params: CoordinatorOpenParams,
    },
    /// Another client won the create race: resend the opening
    /// message to the winner and follow it.
    ResendToWinner {
        /// Winning coordinator thread id.
        thread_id: String,
    },
    /// Our open created (or returned) the optimistic thread.
    Opened {
        /// Coordinator thread id.
        thread_id: String,
        /// Whether this call created it.
        created: bool,
    },
}

/// Before-send decision: existing coordinator or open.
#[must_use]
pub fn decide_before_send(
    existing_coordinator_id: Option<&str>,
    params: CoordinatorOpenParams,
) -> CoordinatorSendDecision {
    // A blank existing id names no coordinator to send to;
    // padding is not part of a real one.
    match existing_coordinator_id
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        Some(thread_id) => CoordinatorSendDecision::SendNormal {
            thread_id: thread_id.to_string(),
        },
        None => CoordinatorSendDecision::Open { params },
    }
}

/// After-open decision: our thread, or a race winner to resend to.
#[must_use]
pub fn decide_after_open(
    optimistic_thread_id: &str,
    result: &CoordinatorOpenResult,
) -> CoordinatorSendDecision {
    // Padding is not part of the id on either side: a
    // padded echo of our own thread is still ours, not a
    // race winner to resend to.
    let thread_id = result.thread.id.trim();
    if thread_id == optimistic_thread_id.trim() {
        CoordinatorSendDecision::Opened {
            thread_id: thread_id.to_string(),
            created: result.created,
        }
    } else {
        CoordinatorSendDecision::ResendToWinner {
            thread_id: thread_id.to_string(),
        }
    }
}

/// Whether a thread is a project's Coordinator.
#[must_use]
pub fn is_coordinator_thread(thread: &ThreadSummary) -> bool {
    thread
        .coordinator_project_id
        .as_deref()
        .is_some_and(|id| !id.trim().is_empty())
}

/// Composer placeholder on an idle coordinator thread.
#[must_use]
pub fn thread_placeholder(project_name: &str) -> String {
    // A blank name names no project; padding is not part
    // of the name either.
    let project_name = project_name.trim();
    let project_name = if project_name.is_empty() {
        "this project"
    } else {
        project_name
    };
    format!("What should we work on in {project_name}?")
}

/// Whether the daemon can block file edits for this harness.
#[must_use]
pub fn edits_enforced(kind: &str) -> bool {
    // Padding is not part of the kind (case stays
    // significant, matching the wire spelling).
    matches!(kind.trim(), "claude-code" | "opencode" | "pi" | "omp")
}

/// The edits-not-blocked chip, when the harness cannot block.
#[must_use]
pub fn edits_not_blocked_chip(kind: &str) -> Option<String> {
    if edits_enforced(kind) {
        None
    } else {
        Some(format!(
            "Edits not blocked on {}",
            crate::composer::provider_label(kind)
        ))
    }
}

/// Whether a turn is running on the Coordinator thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnActivity {
    /// A turn is running (or awaiting approval).
    Running,
    /// No turn is running.
    Idle,
}

/// Whether a context refresh is rotating the Coordinator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextRefresh {
    /// Rotation is in flight.
    Rotating,
    /// No rotation is in flight.
    Idle,
}

/// Whether background tasks are active on the thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundTasks {
    /// Processes or monitors are active.
    Active,
    /// Nothing is active in the background.
    Inactive,
}

/// Why a harness switch is blocked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchBlock {
    /// A turn is running.
    Running,
    /// Context rotation is in flight.
    Rotating,
    /// Background tasks are active.
    BackgroundTasks,
}

impl SwitchBlock {
    /// Guard copy.
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Self::Running => SWITCH_RUNNING_GUARD,
            Self::Rotating => {
                "Wait for the Coordinator to finish refreshing its context before changing its harness."
            }
            Self::BackgroundTasks => {
                "Wait for the Coordinator's background tasks to finish before changing its harness."
            }
        }
    }
}

/// Harness-switch block, when one applies.
#[must_use]
pub fn harness_switch_block(
    turn: TurnActivity,
    refresh: ContextRefresh,
    background: BackgroundTasks,
) -> Option<SwitchBlock> {
    if turn == TurnActivity::Running {
        Some(SwitchBlock::Running)
    } else if refresh == ContextRefresh::Rotating {
        Some(SwitchBlock::Rotating)
    } else if background == BackgroundTasks::Active {
        Some(SwitchBlock::BackgroundTasks)
    } else {
        None
    }
}

/// Whether Refresh context is available.
#[must_use]
pub fn refresh_context_available(turn: TurnActivity, refresh: ContextRefresh) -> bool {
    turn == TurnActivity::Idle && refresh == ContextRefresh::Idle
}

mod proposals;
mod roles;

pub use proposals::*;
pub use roles::*;

#[cfg(test)]
mod tests;
