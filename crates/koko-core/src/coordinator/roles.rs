//! Coordinator roles, per-project overrides, and effective
//! settings. Split from `coordinator.rs` verbatim; public paths
//! are re-exported by the parent module.

use std::collections::BTreeMap;

use koko_protocol::composer::ProviderStatus;
use koko_protocol::model::ProviderInstance;
use koko_protocol::surfaces::ProjectsUpdateParams;
use serde_json::{Map, Value, json};

use crate::settings_model::{
    CoordinatorAutonomy, CoordinatorWorkspace, validate_max_children, validate_rotation_budget,
};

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
        // A provider with no kind is no provider: keeping it would
        // persist `{"kind":""}` and label the chip blank instead
        // of falling back to the inherited default.
        let provider = self.provider.clone().and_then(|mut provider| {
            provider.kind = provider.kind.trim().to_string();
            if provider.kind.is_empty() {
                return None;
            }
            provider.instance = provider.instance.trim().to_string();
            if provider.instance.is_empty() {
                provider.instance = "default".to_string();
            }
            Some(provider)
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
    let kind = kind.trim();
    let model = model.trim();
    // A blank kind/model names nothing: it must not match
    // a malformed blank catalog row and borrow its name.
    if kind.is_empty() || model.is_empty() {
        return model.to_string();
    }
    statuses
        .iter()
        .find(|status| status.kind.trim() == kind)
        .and_then(|status| {
            // A direct id beats another row's resolved alias.
            status
                .models
                .iter()
                .find(|candidate| candidate.id.trim() == model)
                .or_else(|| {
                    status.models.iter().find(|candidate| {
                        candidate
                            .resolved_id
                            .as_deref()
                            .is_some_and(|resolved| resolved.trim() == model)
                    })
                })
        })
        .map_or_else(
            || model.to_string(),
            |candidate| match candidate.display_name.trim() {
                "" => model.to_string(),
                display => display.to_string(),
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
            // Out-of-range counts are corrupt, not choices:
            // re-sending them would put values the daemon
            // refuses (0 children, a 1-token budget) on the
            // wire; dropping them leaves the default in force.
            lead_max_children: self.lead_max_children.filter(|n| validate_max_children(*n)),
            rotation_budget_tokens: self
                .rotation_budget_tokens
                .filter(|n| validate_rotation_budget(*n)),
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
            coordinator: Some(Some(self.to_json())),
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
    // Global defaults clean like project overrides: a blank
    // or padded stored default is unset/trimmed, not an
    // effective role that labels blank.
    let mut role_defaults: BTreeMap<CoordinatorRole, RoleDefault> = defaults
        .role_defaults
        .iter()
        .filter_map(|(role, value)| value.cleaned().map(|cleaned| (*role, cleaned)))
        .collect();
    if let Some(project) = project {
        for (role, value) in &project.role_defaults {
            // An empty role default is unset (the chip reads it as
            // inherited), so it must not wipe the global default.
            if let Some(cleaned) = value.cleaned() {
                role_defaults.insert(*role, cleaned);
            }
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
            .filter(|n| validate_max_children(*n))
            .or_else(|| {
                defaults
                    .lead_max_children
                    .filter(|n| validate_max_children(*n))
            })
            .unwrap_or(BUILTIN_MAX_CHILDREN),
        rotation_budget_tokens: project
            .and_then(|overrides| overrides.rotation_budget_tokens)
            .filter(|n| validate_rotation_budget(*n))
            .or_else(|| {
                defaults
                    .rotation_budget_tokens
                    .filter(|n| validate_rotation_budget(*n))
            })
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
