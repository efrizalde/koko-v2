//! Coordinator domain model (M5): the coordinator draft, the
//! `coordinator.open` parameter builder and its validation,
//! the create-race decision, thread chrome deltas, per-project
//! override settings, and the proposal cards (brief, settings,
//! notes, git) the Coordinator raises.

use std::collections::BTreeMap;

use koko_protocol::composer::{PermissionMode, ProviderStatus};
use koko_protocol::model::{ProviderInstance, ThreadSummary};
use koko_protocol::surfaces::{CoordinatorOpenParams, CoordinatorOpenResult, ProjectsUpdateParams};
use serde_json::{Map, Value, json};

use crate::settings_model::{CoordinatorAutonomy, CoordinatorWorkspace, rotation_budget_label};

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
        match (self.purpose, &self.project_id) {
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
            DraftPurpose::Thread => match &self.project_name {
                Some(name) => format!("What should we work on in {name}?"),
                None => "What should we work on?".to_string(),
            },
        }
    }

    /// Validates a send from this draft. `image_only` means the
    /// draft carries attachments but no words.
    ///
    /// # Errors
    ///
    /// Returns the user-facing reason when the send is refused.
    pub fn validate_send(&self, text: &str, image_only: bool) -> Result<(), &'static str> {
        if self.purpose != DraftPurpose::Coordinator {
            return Ok(());
        }
        if self.project_id.is_none() {
            return Err(NO_PROJECT_REASON);
        }
        if image_only || text.trim().is_empty() {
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

/// Title for a coordinator thread.
#[must_use]
pub fn coordinator_title(project_name: &str) -> String {
    format!("{project_name} coordinator")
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
    let provider = statuses
        .iter()
        .find(|candidate| candidate.kind == target.provider.kind)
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
        let offered: &[String] = model
            .as_deref()
            .and_then(|model_id| {
                provider.models.iter().find(|candidate| {
                    candidate.id == model_id || candidate.resolved_id.as_deref() == Some(model_id)
                })
            })
            .map_or(&provider.supported_efforts, |candidate| {
                candidate.efforts.as_slice()
            });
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
    let instance = if target.provider.instance.trim().is_empty() {
        if provider.instances.iter().any(|entry| entry == "default") {
            "default".to_string()
        } else {
            provider
                .instances
                .first()
                .cloned()
                .unwrap_or_else(|| "default".to_string())
        }
    } else {
        target.provider.instance.clone()
    };
    Ok(CoordinatorTarget {
        provider: ProviderInstance {
            kind: target.provider.kind.clone(),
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
    CoordinatorOpenParams {
        project_id: project_id.to_string(),
        provider: target.provider.clone(),
        model: target.model.clone(),
        effort: target.effort.clone(),
        permission_mode: target.permission_mode,
        opening_message: opening_message
            .map(str::trim)
            .filter(|message| !message.is_empty())
            .map(str::to_string),
        thread_id: thread_id.map(str::to_string),
        message_id: message_id.map(str::to_string),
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
    match existing_coordinator_id {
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
    if result.thread.id == optimistic_thread_id {
        CoordinatorSendDecision::Opened {
            thread_id: result.thread.id.clone(),
            created: result.created,
        }
    } else {
        CoordinatorSendDecision::ResendToWinner {
            thread_id: result.thread.id.clone(),
        }
    }
}

/// Whether a thread is a project's Coordinator.
#[must_use]
pub fn is_coordinator_thread(thread: &ThreadSummary) -> bool {
    thread.coordinator_project_id.is_some()
}

/// Composer placeholder on an idle coordinator thread.
#[must_use]
pub fn thread_placeholder(project_name: &str) -> String {
    format!("What should we work on in {project_name}?")
}

/// Whether the daemon can block file edits for this harness.
#[must_use]
pub fn edits_enforced(kind: &str) -> bool {
    matches!(kind, "claude-code" | "opencode" | "pi" | "omp")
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
    running: bool,
    rotating: bool,
    active_background_tasks: bool,
) -> Option<SwitchBlock> {
    if running {
        Some(SwitchBlock::Running)
    } else if rotating {
        Some(SwitchBlock::Rotating)
    } else if active_background_tasks {
        Some(SwitchBlock::BackgroundTasks)
    } else {
        None
    }
}

/// Whether Refresh context is available.
#[must_use]
pub fn refresh_context_available(running: bool, rotating: bool) -> bool {
    !running && !rotating
}

/// Kinds of delegated work with a default model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CoordinatorRole {
    /// Research.
    Research,
    /// Implementation.
    Implementation,
    /// Review.
    Review,
    /// Design.
    Design,
    /// Test.
    Test,
}

impl CoordinatorRole {
    /// All roles, in listing order.
    pub const ALL: [Self; 5] = [
        Self::Research,
        Self::Implementation,
        Self::Review,
        Self::Design,
        Self::Test,
    ];

    /// Wire value.
    #[must_use]
    pub fn wire(self) -> &'static str {
        match self {
            Self::Research => "research",
            Self::Implementation => "implementation",
            Self::Review => "review",
            Self::Design => "design",
            Self::Test => "test",
        }
    }

    /// Row label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Research => "Research",
            Self::Implementation => "Implementation",
            Self::Review => "Review",
            Self::Design => "Design",
            Self::Test => "Test",
        }
    }
}

/// A role's default harness/model.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RoleDefault {
    /// Harness + instance.
    pub provider: Option<ProviderInstance>,
    /// Model selector.
    pub model: Option<String>,
    /// Effort.
    pub effort: Option<String>,
}

impl RoleDefault {
    /// Drops empty fields; None when nothing is left.
    #[must_use]
    pub fn cleaned(&self) -> Option<Self> {
        let provider = self.provider.clone().map(|mut provider| {
            if provider.instance.trim().is_empty() {
                provider.instance = "default".to_string();
            }
            provider
        });
        let model = self
            .model
            .as_deref()
            .map(str::trim)
            .filter(|model| !model.is_empty())
            .map(str::to_string);
        let effort = self
            .effort
            .as_deref()
            .map(str::trim)
            .filter(|effort| !effort.is_empty())
            .map(str::to_string);
        if provider.is_none() && model.is_none() && effort.is_none() {
            None
        } else {
            Some(Self {
                provider,
                model,
                effort,
            })
        }
    }

    /// Chip label (`Opus 5.5 · high`, or the harness name).
    #[must_use]
    pub fn label(&self, statuses: &[ProviderStatus]) -> Option<String> {
        let cleaned = self.cleaned()?;
        let kind = cleaned
            .provider
            .as_ref()
            .map(|provider| provider.kind.as_str());
        let name = match (&cleaned.model, kind) {
            (Some(model), Some(kind)) => Some(model_display_name(statuses, kind, model)),
            (Some(model), None) => Some(model.clone()),
            (None, Some(kind)) => Some(crate::composer::provider_label(kind)),
            (None, None) => None,
        };
        let parts: Vec<String> = [name, cleaned.effort].into_iter().flatten().collect();
        if parts.is_empty() {
            None
        } else {
            Some(parts.join(" \u{b7} "))
        }
    }

    fn to_json(&self) -> Value {
        let mut map = Map::new();
        if let Some(provider) = &self.provider {
            map.insert(
                "provider".to_string(),
                json!({ "kind": provider.kind, "instance": provider.instance }),
            );
        }
        if let Some(model) = &self.model {
            map.insert("model".to_string(), json!(model));
        }
        if let Some(effort) = &self.effort {
            map.insert("effort".to_string(), json!(effort));
        }
        Value::Object(map)
    }
}

/// A model's catalog name, else its id.
#[must_use]
pub fn model_display_name(statuses: &[ProviderStatus], kind: &str, model: &str) -> String {
    statuses
        .iter()
        .find(|status| status.kind == kind)
        .and_then(|status| {
            status.models.iter().find(|candidate| {
                candidate.id == model || candidate.resolved_id.as_deref() == Some(model)
            })
        })
        .map_or_else(
            || model.to_string(),
            |candidate| {
                if candidate.display_name.is_empty() {
                    model.to_string()
                } else {
                    candidate.display_name.clone()
                }
            },
        )
}

/// Per-project coordinator overrides (unset fields follow the
/// global defaults).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CoordinatorOverrides {
    /// Role defaults by role.
    pub role_defaults: BTreeMap<CoordinatorRole, RoleDefault>,
    /// Autonomy override.
    pub lead_autonomy: Option<CoordinatorAutonomy>,
    /// Workspace override.
    pub lead_workspace: Option<CoordinatorWorkspace>,
    /// Push-without-asking override.
    pub lead_push_without_asking: Option<bool>,
    /// Max-children override.
    pub lead_max_children: Option<u32>,
    /// Rotation-budget override.
    pub rotation_budget_tokens: Option<u64>,
}

impl CoordinatorOverrides {
    /// The cleaned override object; None clears the override.
    #[must_use]
    pub fn cleaned(&self) -> Option<Self> {
        let mut roles = BTreeMap::new();
        for role in CoordinatorRole::ALL {
            if let Some(cleaned) = self.role_defaults.get(&role).and_then(RoleDefault::cleaned) {
                roles.insert(role, cleaned);
            }
        }
        let cleaned = Self {
            role_defaults: roles,
            lead_autonomy: self.lead_autonomy,
            lead_workspace: self.lead_workspace,
            lead_push_without_asking: self.lead_push_without_asking,
            lead_max_children: self.lead_max_children,
            rotation_budget_tokens: self.rotation_budget_tokens,
        };
        if cleaned.role_defaults.is_empty()
            && cleaned.lead_autonomy.is_none()
            && cleaned.lead_workspace.is_none()
            && cleaned.lead_push_without_asking.is_none()
            && cleaned.lead_max_children.is_none()
            && cleaned.rotation_budget_tokens.is_none()
        {
            None
        } else {
            Some(cleaned)
        }
    }

    /// Wire JSON for `projects.update { coordinator }`
    /// (JSON null clears).
    #[must_use]
    pub fn to_json(&self) -> Value {
        let Some(cleaned) = self.cleaned() else {
            return Value::Null;
        };
        let mut map = Map::new();
        if !cleaned.role_defaults.is_empty() {
            let roles: Map<String, Value> = cleaned
                .role_defaults
                .iter()
                .map(|(role, value)| (role.wire().to_string(), value.to_json()))
                .collect();
            map.insert("role_defaults".to_string(), Value::Object(roles));
        }
        if let Some(autonomy) = cleaned.lead_autonomy {
            map.insert("lead_autonomy".to_string(), json!(autonomy.wire()));
        }
        if let Some(workspace) = cleaned.lead_workspace {
            map.insert("lead_workspace".to_string(), json!(workspace.wire()));
        }
        if let Some(push) = cleaned.lead_push_without_asking {
            map.insert("lead_push_without_asking".to_string(), json!(push));
        }
        if let Some(max_children) = cleaned.lead_max_children {
            map.insert("lead_max_children".to_string(), json!(max_children));
        }
        if let Some(budget) = cleaned.rotation_budget_tokens {
            map.insert("rotation_budget_tokens".to_string(), json!(budget));
        }
        Value::Object(map)
    }

    /// `projects.update` params carrying these overrides.
    #[must_use]
    pub fn to_update_params(&self, project_id: &str) -> ProjectsUpdateParams {
        ProjectsUpdateParams {
            project_id: project_id.to_string(),
            name: None,
            space_id: None,
            coordinator: Some(self.to_json()),
        }
    }

    /// Overrides with one role set (or cleared with None).
    #[must_use]
    pub fn with_role(&self, role: CoordinatorRole, value: Option<RoleDefault>) -> Self {
        let mut next = self.clone();
        match value {
            Some(value) => {
                next.role_defaults.insert(role, value);
            }
            None => {
                next.role_defaults.remove(&role);
            }
        }
        next
    }
}

/// Global coordinator defaults (Settings › Delegation).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CoordinatorDefaults {
    /// Role defaults by role.
    pub role_defaults: BTreeMap<CoordinatorRole, RoleDefault>,
    /// Autonomy default.
    pub lead_autonomy: Option<CoordinatorAutonomy>,
    /// Workspace default.
    pub lead_workspace: Option<CoordinatorWorkspace>,
    /// Push-without-asking default.
    pub lead_push_without_asking: Option<bool>,
    /// Max-children default.
    pub lead_max_children: Option<u32>,
    /// Rotation-budget default.
    pub rotation_budget_tokens: Option<u64>,
}

/// Coordinator settings in force for a project.
#[derive(Debug, Clone, PartialEq)]
pub struct EffectiveCoordinatorSettings {
    /// Role defaults by role.
    pub role_defaults: BTreeMap<CoordinatorRole, RoleDefault>,
    /// Autonomy in force.
    pub lead_autonomy: CoordinatorAutonomy,
    /// Workspace in force.
    pub lead_workspace: CoordinatorWorkspace,
    /// Push-without-asking in force.
    pub lead_push_without_asking: bool,
    /// Max children in force.
    pub lead_max_children: u32,
    /// Rotation budget in force.
    pub rotation_budget_tokens: u64,
}

/// Built-in values when neither project nor Settings sets one.
pub const BUILTIN_MAX_CHILDREN: u32 = 6;
/// Built-in rotation budget.
pub const BUILTIN_ROTATION_BUDGET: u64 = 200_000;

/// Resolves effective settings: project override, then the
/// global default, then the built-in.
#[must_use]
pub fn effective_settings(
    defaults: &CoordinatorDefaults,
    project: Option<&CoordinatorOverrides>,
) -> EffectiveCoordinatorSettings {
    let mut role_defaults = defaults.role_defaults.clone();
    if let Some(project) = project {
        for (role, value) in &project.role_defaults {
            role_defaults.insert(*role, value.clone());
        }
    }
    EffectiveCoordinatorSettings {
        role_defaults,
        lead_autonomy: project
            .and_then(|overrides| overrides.lead_autonomy)
            .or(defaults.lead_autonomy)
            .unwrap_or_default(),
        lead_workspace: project
            .and_then(|overrides| overrides.lead_workspace)
            .or(defaults.lead_workspace)
            .unwrap_or_default(),
        lead_push_without_asking: project
            .and_then(|overrides| overrides.lead_push_without_asking)
            .or(defaults.lead_push_without_asking)
            .unwrap_or(false),
        lead_max_children: project
            .and_then(|overrides| overrides.lead_max_children)
            .or(defaults.lead_max_children)
            .unwrap_or(BUILTIN_MAX_CHILDREN),
        rotation_budget_tokens: project
            .and_then(|overrides| overrides.rotation_budget_tokens)
            .or(defaults.rotation_budget_tokens)
            .unwrap_or(BUILTIN_ROTATION_BUDGET),
    }
}

/// What a role's chip says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoleChip {
    /// Set here.
    Set {
        /// Chip label.
        label: String,
    },
    /// Inherited from Settings.
    Inherited {
        /// Chip label (`Default · ...`).
        label: String,
    },
    /// Follows the Coordinator.
    Coordinator {
        /// Chip label.
        label: String,
    },
}

/// Chip label for an unset role.
pub const SAME_AS_COORDINATOR: &str = "Same as the Coordinator";
/// Chip label for a role following the default.
pub const USE_DEFAULT_LABEL: &str = "Use the default";

/// The chip for a role in a project section.
#[must_use]
pub fn role_chip(
    role: CoordinatorRole,
    defaults: &CoordinatorDefaults,
    project: Option<&CoordinatorOverrides>,
    statuses: &[ProviderStatus],
) -> RoleChip {
    if let Some(own) = project
        .and_then(|overrides| overrides.role_defaults.get(&role))
        .and_then(|value| value.label(statuses))
    {
        return RoleChip::Set { label: own };
    }
    if let Some(inherited) = defaults
        .role_defaults
        .get(&role)
        .and_then(|value| value.label(statuses))
    {
        return RoleChip::Inherited {
            label: format!("Default \u{b7} {inherited}"),
        };
    }
    RoleChip::Coordinator {
        label: SAME_AS_COORDINATOR.to_string(),
    }
}

/// Reset-settings confirm title.
pub const RESET_TITLE: &str = "Reset this project's Coordinator settings?";
/// Reset-settings confirm detail.
pub const RESET_DETAIL: &str = "It goes back to the defaults in Settings \u{203a} Delegation.";
/// Reset label.
pub const RESET_LABEL: &str = "Reset";
/// Redo-setup confirm title.
pub const REDO_TITLE: &str = "Redo setup?";
/// Redo-setup confirm detail.
pub const REDO_DETAIL: &str =
    "The Coordinator will interview you again. Your brief stays until you save a new one.";
/// Redo-setup label.
pub const REDO_LABEL: &str = "Redo setup";
/// Save-failure toast for coordinator settings.
pub const SAVE_FAILED_TOAST: &str =
    "Unable to save the Coordinator settings. Check the connection and try again.";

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
    /// Selected change paths (the accepted set).
    #[must_use]
    pub fn accepted_paths(&self) -> Vec<String> {
        self.changes
            .iter()
            .filter(|change| change.selected)
            .map(|change| change.path.clone())
            .collect()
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

/// Builds a brief proposal card.
#[must_use]
pub fn brief_card(text: &str, replaces: bool) -> ProposalCard {
    ProposalCard {
        kind: ProposalKind::Brief,
        title: if replaces {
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
    let count = changes.len();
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
    let (title, detail, accept_label, warning, checks) = match action {
        GitAction::Push {
            remote,
            branch,
            ahead,
        } => (
            format!("Push {branch}?"),
            format!("{} to send to {remote}.", commits_label(*ahead)),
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
            format!("Push {branch} and open a pull request?"),
            if base.is_empty() {
                format!("{} to send to {remote}.", commits_label(*ahead))
            } else {
                format!("{} ahead of {base} on {remote}.", commits_label(*ahead))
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
            format!(
                "{} PR #{number}?",
                if *squash { "Squash-merge" } else { "Merge" }
            ),
            title.clone(),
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
    match path {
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
        "rotation_budget_tokens" => value
            .as_u64()
            .map_or_else(|| value.to_string(), rotation_budget_label),
        "lead_max_children" => value.as_u64().map_or_else(
            || value.to_string(),
            |count| format!("{count} {}", if count == 1 { "agent" } else { "agents" }),
        ),
        _ if path.starts_with("role_defaults.") => role_default_from_json(value)
            .and_then(|role| role.label(statuses))
            .unwrap_or_else(|| "Default".to_string()),
        _ => match value {
            Value::String(text) => text.clone(),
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
    match tool_name {
        "koko_coordinator_brief" => Some(ProposalKind::Brief),
        "koko_coordinator_settings" => Some(ProposalKind::Settings),
        "koko_coordinator_notes" => Some(ProposalKind::Notes),
        "koko_git" => Some(ProposalKind::Git),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(kind: &str, modes: Vec<PermissionMode>) -> ProviderStatus {
        ProviderStatus {
            kind: kind.to_string(),
            display_name: kind.to_string(),
            available: true,
            binary_path: None,
            version: None,
            unavailable_reason: None,
            supported_permission_modes: modes,
            supports_fork: false,
            supports_model_switch: false,
            supports_effort_switch: false,
            supported_efforts: vec!["low".to_string(), "high".to_string()],
            models: Vec::new(),
            instances: vec!["default".to_string()],
        }
    }

    #[test]
    fn draft_keys_and_validation() {
        let mut draft =
            CoordinatorDraft::coordinator(Some("p1".to_string()), Some("Alpha".to_string()));
        assert_eq!(draft.draft_key(), "coordinator:p1");
        assert_eq!(draft.eyebrow(), DRAFT_EYEBROW);
        assert_eq!(draft.validate_send("ship it", false), Ok(()));
        assert_eq!(draft.validate_send("", true), Err(IMAGE_ONLY_REASON));
        draft.pick_project("p2".to_string(), "Beta".to_string());
        assert_eq!(draft.purpose, DraftPurpose::Coordinator);
        let no_project = CoordinatorDraft::coordinator(None, None);
        assert_eq!(
            no_project.validate_send("hi", false),
            Err(NO_PROJECT_REASON)
        );
    }

    #[test]
    fn target_validation_defaults_supervised() {
        let statuses = vec![status(
            "claude-code",
            vec![PermissionMode::Supervised, PermissionMode::Auto],
        )];
        let target = CoordinatorTarget {
            provider: ProviderInstance {
                kind: "claude-code".to_string(),
                instance: String::new(),
            },
            model: None,
            effort: Some("high".to_string()),
            permission_mode: None,
        };
        let validated = validate_target(&target, &statuses).expect("valid");
        assert_eq!(validated.permission_mode, Some(PermissionMode::Supervised));
        assert_eq!(validated.provider.instance, "default");
        let bad_effort = CoordinatorTarget {
            effort: Some("max".to_string()),
            ..target.clone()
        };
        assert_eq!(
            validate_target(&bad_effort, &statuses),
            Err(BAD_EFFORT_ERROR)
        );
        let bad_mode = CoordinatorTarget {
            permission_mode: Some(PermissionMode::FullAccess),
            ..target
        };
        assert_eq!(
            validate_target(&bad_mode, &statuses),
            Err(BAD_PERMISSION_ERROR)
        );
        assert_eq!(
            validate_target(
                &CoordinatorTarget {
                    provider: ProviderInstance {
                        kind: "codex".to_string(),
                        instance: "default".to_string(),
                    },
                    model: None,
                    effort: None,
                    permission_mode: None,
                },
                &statuses,
            ),
            Err(NO_HARNESS_ERROR)
        );
    }

    #[test]
    fn race_decision_resends_to_winner() {
        let params = build_open_params(
            "p1",
            &CoordinatorTarget {
                provider: ProviderInstance {
                    kind: "codex".to_string(),
                    instance: "default".to_string(),
                },
                model: None,
                effort: None,
                permission_mode: Some(PermissionMode::Supervised),
            },
            Some("hello"),
            Some("mine"),
            Some("msg1"),
        );
        assert!(matches!(
            decide_before_send(None, params),
            CoordinatorSendDecision::Open { .. }
        ));
        let result: CoordinatorOpenResult = serde_json::from_value(json!({
            "thread": { "id": "winner", "project_id": "p1", "title": "Alpha coordinator" },
            "created": false
        }))
        .expect("result");
        assert_eq!(
            decide_after_open("mine", &result),
            CoordinatorSendDecision::ResendToWinner {
                thread_id: "winner".to_string()
            }
        );
    }

    #[test]
    fn chrome_deltas() {
        assert_eq!(
            edits_not_blocked_chip("codex").as_deref(),
            Some("Edits not blocked on Codex")
        );
        assert!(edits_not_blocked_chip("claude-code").is_none());
        assert_eq!(
            harness_switch_block(true, false, false),
            Some(SwitchBlock::Running)
        );
        assert!(!refresh_context_available(false, true));
        assert_eq!(
            thread_placeholder("Alpha"),
            "What should we work on in Alpha?"
        );
    }

    #[test]
    fn overrides_clean_and_effective() {
        let empty = CoordinatorOverrides::default();
        assert_eq!(empty.to_json(), Value::Null);
        let overrides = CoordinatorOverrides {
            lead_autonomy: Some(CoordinatorAutonomy::Act),
            ..CoordinatorOverrides::default()
        };
        assert_eq!(overrides.to_json()["lead_autonomy"], json!("act"));
        let effective = effective_settings(&CoordinatorDefaults::default(), Some(&overrides));
        assert_eq!(effective.lead_autonomy, CoordinatorAutonomy::Act);
        assert_eq!(effective.lead_max_children, BUILTIN_MAX_CHILDREN);
        assert_eq!(effective.rotation_budget_tokens, BUILTIN_ROTATION_BUDGET);
    }

    #[test]
    fn proposal_cards_copy_and_labels() {
        let brief = brief_card("Ship the thing.", false);
        assert_eq!(brief.title, "Save this as the project brief?");
        assert_eq!(brief.accept_label, "Save brief");
        assert!(brief.accept_enabled());
        let settings = settings_card(vec![
            ProposalChange {
                path: "lead_autonomy".to_string(),
                label: "Before starting work".to_string(),
                old_label: "Propose large".to_string(),
                new_label: "Act".to_string(),
                selected: true,
            },
            ProposalChange {
                path: "lead_workspace".to_string(),
                label: "Agents work in".to_string(),
                old_label: "This checkout".to_string(),
                new_label: "Own worktree".to_string(),
                selected: false,
            },
        ]);
        assert_eq!(settings.current_accept_label(), "Apply 1 change");
        assert_eq!(settings.accepted_paths(), vec!["lead_autonomy".to_string()]);
        assert_eq!(
            settings.changes[0].test_id(ProposalKind::Settings),
            "coordinator-setting-lead_autonomy"
        );
        let git = git_card(&GitAction::MergePr {
            number: 42,
            title: "Fix login".to_string(),
            squash: true,
            checks: ChecksSummary {
                total: 3,
                passed: 3,
                ..ChecksSummary::default()
            },
        });
        assert_eq!(git.title, "Squash-merge PR #42?");
        assert_eq!(git.warning.as_deref(), Some(MERGE_WARNING));
        assert_eq!(git.checks.expect("checks").0, "3 checks passed");
    }
}
