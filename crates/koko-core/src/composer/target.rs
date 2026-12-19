//! Composer target, model/effort/permission resolution, and
//! the provider-usage projection for the context ring.

use koko_protocol::composer::{
    ContextUsage, PermissionMode, PromptCache, ProviderModel, ProviderStatus, ProviderUsage,
    SessionTarget, ThreadTargetState, UsageLimit,
};
use koko_protocol::model::ProviderInstance;

/// Merged provider-usage projection for the context ring.
#[derive(Debug, Clone, Default)]
pub struct UsageProjection {
    /// Context occupancy.
    pub context: Option<ContextUsage>,
    /// Rate-limit windows.
    pub limits: Vec<UsageLimit>,
    /// Prompt-cache warmth.
    pub prompt_cache: Option<PromptCache>,
}

/// Ring tone by pressure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RingTone {
    /// Comfortable.
    Normal,
    /// ≥80% somewhere.
    Warning,
    /// ≥95% somewhere.
    Critical,
}

impl UsageProjection {
    /// Seeds from a snapshot usage value.
    pub fn seed(&mut self, usage: &ProviderUsage) {
        self.context = usage.context;
        self.limits = usage.limits.clone().unwrap_or_default();
        self.prompt_cache.clone_from(&usage.prompt_cache);
    }

    /// Merges a live update: context/cache replace when present;
    /// limits merge per window (by `window_minutes`, else name).
    pub fn merge(&mut self, usage: &ProviderUsage) {
        if usage.context.is_some() {
            self.context = usage.context;
        }
        if usage.prompt_cache.is_some() {
            self.prompt_cache.clone_from(&usage.prompt_cache);
        }
        if let Some(limits) = &usage.limits {
            for limit in limits {
                let slot = self.limits.iter_mut().find(|existing| {
                    match (existing.window_minutes, limit.window_minutes) {
                        (Some(a), Some(b)) => a == b,
                        _ => existing.name == limit.name,
                    }
                });
                match slot {
                    Some(existing) => *existing = limit.clone(),
                    None => self.limits.push(limit.clone()),
                }
            }
        }
    }

    /// Session transition: nothing carries over.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Session cleared / context rotated: context + cache go.
    pub fn clear_context(&mut self) {
        self.context = None;
        self.prompt_cache = None;
    }

    /// Context percent (None without a usable window).
    #[must_use]
    pub fn context_percent(&self) -> Option<f64> {
        let context = self.context?;
        if context.window_tokens == 0 {
            return None;
        }
        #[allow(clippy::cast_precision_loss, reason = "display-only magnitude")]
        Some(context.used_tokens as f64 / context.window_tokens as f64 * 100.0)
    }

    /// Whether the ring renders at all.
    #[must_use]
    pub fn has_data(&self) -> bool {
        self.context.is_some() || self.prompt_cache.is_some() || !self.limits.is_empty()
    }

    /// Tone from the worst pressure (context or any limit).
    #[must_use]
    pub fn tone(&self) -> RingTone {
        let mut worst = self.context_percent().unwrap_or(0.0);
        for limit in &self.limits {
            worst = worst.max(limit.used_percent);
        }
        if worst >= 95.0 {
            RingTone::Critical
        } else if worst >= 80.0 {
            RingTone::Warning
        } else {
            RingTone::Normal
        }
    }
}

/// The composer's resolved target for one surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComposerTarget {
    /// Harness + account.
    pub provider: ProviderInstance,
    /// Model selector (None = agent default).
    pub model: Option<String>,
    /// Effort value (None = default).
    pub effort: Option<String>,
    /// Effective permission mode.
    pub mode: PermissionMode,
    /// Mode change waiting for settle.
    pub pending_mode: Option<PermissionMode>,
    /// The thread pins an explicit account.
    pub account_override: bool,
    /// Latest turn was cut by an account limit.
    pub quota_limited: bool,
    /// Resolved account cannot run here.
    pub account_unavailable: bool,
    /// One-tap alternative account while limited.
    pub suggested_account: Option<String>,
}

impl Default for ComposerTarget {
    fn default() -> Self {
        Self {
            provider: ProviderInstance {
                kind: "claude-code".to_string(),
                instance: "default".to_string(),
            },
            model: None,
            effort: None,
            mode: PermissionMode::Supervised,
            pending_mode: None,
            account_override: false,
            quota_limited: false,
            account_unavailable: false,
            suggested_account: None,
        }
    }
}

impl ComposerTarget {
    /// Builds from a `threads.target.get` state.
    #[must_use]
    pub fn from_state(state: &ThreadTargetState) -> Self {
        Self {
            provider: state.target.provider.clone(),
            model: state.target.model.clone(),
            effort: state.target.effort.clone(),
            mode: state.effective_permission_mode,
            pending_mode: state.pending_permission_mode,
            account_override: state.account_override,
            quota_limited: state.quota_limited,
            account_unavailable: state.account_unavailable,
            suggested_account: state.suggested_account.clone(),
        }
    }

    /// The wire target for `threads.target.set` / create.
    #[must_use]
    pub fn session_target(&self) -> SessionTarget {
        SessionTarget {
            provider: self.provider.clone(),
            model: self.model.clone(),
            effort: self.effort.clone(),
        }
    }
}

/// Finds the catalog model a selector names (by id or alias).
#[must_use]
pub fn find_model<'a>(
    status: &'a ProviderStatus,
    selector: Option<&str>,
) -> Option<&'a ProviderModel> {
    let selector = selector?;
    status
        .models
        .iter()
        .find(|m| m.id == selector || m.resolved_id.as_deref() == Some(selector))
        .or_else(|| {
            status
                .models
                .iter()
                .find(|m| m.variants.iter().any(|v| v.id == selector))
        })
}

/// The catalog default model, when the catalog marks one.
#[must_use]
pub fn default_model(status: &ProviderStatus) -> Option<&ProviderModel> {
    status
        .models
        .iter()
        .find(|m| m.is_default)
        .or_else(|| status.models.first())
}

/// The model the chip resolves to: the explicit pick, else the
/// catalog-marked default. No first-model fallback — an unmarked
/// catalog leaves the chip on the provider name.
#[must_use]
pub fn resolved_model<'a>(
    status: &'a ProviderStatus,
    selector: Option<&str>,
) -> Option<&'a ProviderModel> {
    find_model(status, selector).or_else(|| status.models.iter().find(|m| m.is_default))
}

/// Efforts the target can pick: variant → model → status.
#[must_use]
pub fn effort_options(
    status: &ProviderStatus,
    model: Option<&ProviderModel>,
    selector: Option<&str>,
) -> Vec<String> {
    if let (Some(model), Some(selector)) = (model, selector)
        && let Some(variant) = model.variants.iter().find(|v| v.id == selector)
        && !variant.efforts.is_empty()
    {
        return variant.efforts.clone();
    }
    if let Some(model) = model
        && !model.efforts.is_empty()
    {
        return model.efforts.clone();
    }
    status.supported_efforts.clone()
}

/// Default effort for a model pick: keep the current effort
/// when the new model offers it, else the model's default.
#[must_use]
pub fn preserved_effort(
    current: Option<&str>,
    status: &ProviderStatus,
    model: &ProviderModel,
) -> Option<String> {
    let options = effort_options(status, Some(model), Some(&model.id));
    if let Some(current) = current
        && options.iter().any(|o| o == current)
    {
        return Some(current.to_string());
    }
    model
        .default_effort
        .clone()
        .or_else(|| options.first().cloned())
}

/// Effort display label (`xhigh` → `X-High`).
#[must_use]
pub fn effort_label(effort: &str) -> String {
    if effort == "xhigh" {
        return "X-High".to_string();
    }
    let mut chars = effort.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// Permission-mode picker row copy.
#[must_use]
pub fn permission_mode_label(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::Supervised | PermissionMode::Unknown => "Ask for approval",
        PermissionMode::AcceptEdits => "Approve edits",
        PermissionMode::Auto => "Approve for me",
        PermissionMode::FullAccess => "Full access",
    }
}

/// Clamps a mode to what a provider supports (draft default).
#[must_use]
pub fn clamp_permission_mode(
    mode: PermissionMode,
    status: Option<&ProviderStatus>,
) -> PermissionMode {
    let Some(status) = status else {
        return mode;
    };
    if status.supported_permission_modes.is_empty()
        || status.supported_permission_modes.contains(&mode)
    {
        mode
    } else {
        status.supported_permission_modes[0]
    }
}

/// Outcome of picking a permission mode for a thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PermissionPick {
    /// The mode in force after the pick, as far as the client knows:
    /// a change made mid-turn stays pending on the daemon, so the
    /// effective mode does not move until the daemon applies it.
    pub effective: PermissionMode,
    /// The mode waiting to apply at the next turn boundary, if any.
    pub pending: Option<PermissionMode>,
    /// The mode to send in `threads.update`, if the pick changes
    /// anything. Re-picking the effective mode while a change is
    /// pending sends it again: that is how the daemon cancels the
    /// pending change. Re-picking with nothing pending sends nothing.
    pub send: Option<PermissionMode>,
    /// This pick cancels a pending change.
    pub cancels_pending: bool,
}

/// Resolves a permission-mode pick against the effective and pending
/// modes. The daemon applies a mid-turn change at the next turn
/// boundary and cancels it when the current mode is restored before
/// then; the client mirrors that instead of optimistically showing
/// the picked mode as already in force.
#[must_use]
pub fn permission_pick(
    effective: PermissionMode,
    pending: Option<PermissionMode>,
    picked: PermissionMode,
) -> PermissionPick {
    if picked == effective {
        PermissionPick {
            effective,
            pending: None,
            send: pending.map(|_| picked),
            cancels_pending: pending.is_some(),
        }
    } else if pending == Some(picked) {
        PermissionPick {
            effective,
            pending,
            send: None,
            cancels_pending: false,
        }
    } else {
        PermissionPick {
            effective,
            pending: Some(picked),
            send: Some(picked),
            cancels_pending: false,
        }
    }
}
