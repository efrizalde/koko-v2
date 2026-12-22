//! Composer target, model/effort/permission resolution, and
//! the provider-usage projection for the context ring.

use koko_protocol::composer::{
    ContextUsage, PermissionMode, PromptCache, ProviderModel, ProviderStatus, ProviderUsage,
    SessionTarget, ThreadTargetState, UsageLimit,
};
use koko_protocol::model::ProviderInstance;

/// A wire word with padding removed; blank names nothing.
fn clean_word(word: Option<&str>) -> Option<String> {
    word.map(str::trim)
        .filter(|word| !word.is_empty())
        .map(str::to_string)
}

/// Effort lists with blank entries dropped, padding trimmed,
/// and duplicates collapsed (first occurrence wins): a list
/// of blanks offers nothing and must not block the fallback.
fn clean_efforts(efforts: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for effort in efforts {
        let effort = effort.trim();
        if !effort.is_empty() && !out.iter().any(|seen| seen == effort) {
            out.push(effort.to_string());
        }
    }
    out
}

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
        // Dedupe like a merge: a snapshot carrying one
        // window twice must not keep a stale copy a later
        // update can never reach (it would pin the tone).
        self.limits = Vec::new();
        if let Some(limits) = &usage.limits {
            for limit in limits {
                self.upsert_limit(limit);
            }
        }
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
                self.upsert_limit(limit);
            }
        }
    }

    fn upsert_limit(&mut self, limit: &UsageLimit) {
        // Identity is a real window length or a non-blank
        // name (trimmed): blank names and zero-minute windows
        // name no window, so distinct limits carrying them
        // must not collapse into one slot.
        let slot = self.limits.iter_mut().find(|existing| {
            match (existing.window_minutes, limit.window_minutes) {
                (Some(a), Some(b)) if a > 0 && b > 0 => a == b,
                _ => {
                    let name = limit.name.trim();
                    !name.is_empty() && existing.name.trim() == name
                }
            }
        });
        if let Some(existing) = slot {
            let mut next = limit.clone();
            next.name = next.name.trim().to_string();
            // An update that omits the window (matched
            // by name) or the name (matched by window)
            // keeps the identity it matched on, instead
            // of erasing it for the next update.
            if next.window_minutes.is_none() {
                next.window_minutes = existing.window_minutes;
            }
            if next.name.trim().is_empty() {
                next.name.clone_from(&existing.name);
            }
            *existing = next;
        } else {
            let mut limit = limit.clone();
            limit.name = limit.name.trim().to_string();
            self.limits.push(limit);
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
            // Blank model/effort/account words name nothing
            // (absent, not an empty selector sent back);
            // padding is not part of any of them.
            provider: ProviderInstance {
                kind: state.target.provider.kind.trim().to_string(),
                instance: state.target.provider.instance.trim().to_string(),
            },
            model: clean_word(state.target.model.as_deref()),
            effort: clean_word(state.target.effort.as_deref()),
            mode: state.effective_permission_mode,
            pending_mode: state.pending_permission_mode,
            account_override: state.account_override,
            quota_limited: state.quota_limited,
            account_unavailable: state.account_unavailable,
            suggested_account: clean_word(state.suggested_account.as_deref()),
        }
    }

    /// The wire target for `threads.target.set` / create.
    #[must_use]
    pub fn session_target(&self) -> SessionTarget {
        SessionTarget {
            provider: ProviderInstance {
                kind: self.provider.kind.trim().to_string(),
                instance: self.provider.instance.trim().to_string(),
            },
            model: clean_word(self.model.as_deref()),
            effort: clean_word(self.effort.as_deref()),
        }
    }
}

/// Finds the catalog model a selector names (by id or alias).
#[must_use]
pub fn find_model<'a>(
    status: &'a ProviderStatus,
    selector: Option<&str>,
) -> Option<&'a ProviderModel> {
    // A blank selector names no model (it must not match a
    // blank-id catalog row); padding is not part of the id.
    let selector = selector.map(str::trim).filter(|s| !s.is_empty())?;
    // A direct id beats another row's resolved alias, the
    // same way it beats a variant id below.
    status
        .models
        .iter()
        .find(|m| m.id.trim() == selector)
        .or_else(|| {
            status
                .models
                .iter()
                .find(|m| m.resolved_id.as_deref().map(str::trim) == Some(selector))
        })
        .or_else(|| {
            status
                .models
                .iter()
                .find(|m| m.variants.iter().any(|v| v.id.trim() == selector))
        })
}

/// The catalog default model, when the catalog marks one.
#[must_use]
pub fn default_model(status: &ProviderStatus) -> Option<&ProviderModel> {
    // A blank-id row can never be picked or sent; it is not
    // a usable default or first-model fallback.
    status
        .models
        .iter()
        .find(|m| m.is_default && !m.id.trim().is_empty())
        .or_else(|| status.models.iter().find(|m| !m.id.trim().is_empty()))
}

/// The model the chip resolves to: the explicit pick, else the
/// catalog-marked default. No first-model fallback — an unmarked
/// catalog leaves the chip on the provider name.
#[must_use]
pub fn resolved_model<'a>(
    status: &'a ProviderStatus,
    selector: Option<&str>,
) -> Option<&'a ProviderModel> {
    find_model(status, selector).or_else(|| {
        status
            .models
            .iter()
            .find(|m| m.is_default && !m.id.trim().is_empty())
    })
}

/// Efforts the target can pick: variant → model → status.
#[must_use]
pub fn effort_options(
    status: &ProviderStatus,
    model: Option<&ProviderModel>,
    selector: Option<&str>,
) -> Vec<String> {
    if let (Some(model), Some(selector)) = (model, selector)
        && let Some(variant) = model
            .variants
            .iter()
            .find(|v| v.id.trim() == selector.trim())
    {
        let efforts = clean_efforts(&variant.efforts);
        if !efforts.is_empty() {
            return efforts;
        }
    }
    if let Some(model) = model {
        let efforts = clean_efforts(&model.efforts);
        if !efforts.is_empty() {
            return efforts;
        }
    }
    clean_efforts(&status.supported_efforts)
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
    if let Some(current) = clean_word(current)
        && options.iter().any(|o| o == &current)
    {
        return Some(current);
    }
    // A blank default names nothing, and a default the model
    // does not offer would be refused on send; both fall to
    // the first offered effort.
    clean_word(model.default_effort.as_deref())
        .filter(|default| options.is_empty() || options.iter().any(|o| o == default))
        .or_else(|| options.first().cloned())
}

/// Effort display label (`xhigh` → `X-High`). Only the exact
/// wire value gets the special label; padding is trimmed so
/// it cannot leak into the label.
#[must_use]
pub fn effort_label(effort: &str) -> String {
    let effort = effort.trim();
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
        || (mode != PermissionMode::Unknown && status.supported_permission_modes.contains(&mode))
    {
        mode
    } else {
        // An unknown supported word reads as supervised on
        // the wire; clamp to that, not to the unknown itself.
        match status.supported_permission_modes[0] {
            PermissionMode::Unknown => PermissionMode::Supervised,
            first => first,
        }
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

#[cfg(test)]
mod tests {
    use koko_protocol::composer::ModelVariant;

    use super::*;

    fn model(id: &str) -> ProviderModel {
        ProviderModel {
            id: id.to_string(),
            ..ProviderModel::default()
        }
    }

    fn status(models: Vec<ProviderModel>) -> ProviderStatus {
        ProviderStatus {
            models,
            supported_efforts: vec!["low".to_string(), "high".to_string()],
            ..ProviderStatus::default()
        }
    }

    #[test]
    fn find_model_matches_id_resolved_and_variant() {
        let mut alias = model("fast");
        alias.resolved_id = Some("fast-2026".to_string());
        alias.variants = vec![ModelVariant {
            id: "fast+1m".to_string(),
            ..ModelVariant::default()
        }];
        let catalog = status(vec![model("slow"), alias]);
        assert_eq!(find_model(&catalog, Some("slow")).unwrap().id, "slow");
        assert_eq!(find_model(&catalog, Some("fast-2026")).unwrap().id, "fast");
        assert_eq!(find_model(&catalog, Some("fast+1m")).unwrap().id, "fast");
        assert!(find_model(&catalog, Some("missing")).is_none());
        assert!(find_model(&catalog, None).is_none());
        assert!(find_model(&catalog, Some("")).is_none());
    }

    #[test]
    fn find_model_prefers_direct_match_over_earlier_variant() {
        // A variant id on an earlier row must not shadow a later
        // row whose own id is the selector.
        let mut first = model("first");
        first.variants = vec![ModelVariant {
            id: "shared".to_string(),
            ..ModelVariant::default()
        }];
        let catalog = status(vec![first, model("shared")]);
        assert_eq!(find_model(&catalog, Some("shared")).unwrap().id, "shared");
        // Same for a resolved alias on an earlier row.
        let mut alias = model("first");
        alias.resolved_id = Some("shared".to_string());
        let catalog = status(vec![alias, model("shared")]);
        assert_eq!(find_model(&catalog, Some("shared")).unwrap().id, "shared");
        assert_eq!(find_model(&catalog, Some("first")).unwrap().id, "first");
    }

    #[test]
    fn resolved_model_has_no_first_model_fallback() {
        let catalog = status(vec![model("a"), model("b")]);
        assert!(resolved_model(&catalog, None).is_none());
        assert!(resolved_model(&catalog, Some("missing")).is_none());
        // default_model is the one with the first-model fallback.
        assert_eq!(default_model(&catalog).unwrap().id, "a");

        let mut marked = model("b");
        marked.is_default = true;
        let catalog = status(vec![model("a"), marked]);
        assert_eq!(resolved_model(&catalog, None).unwrap().id, "b");
        assert_eq!(resolved_model(&catalog, Some("a")).unwrap().id, "a");
        assert_eq!(default_model(&catalog).unwrap().id, "b");
        assert!(default_model(&status(Vec::new())).is_none());
        assert!(resolved_model(&status(Vec::new()), None).is_none());
    }

    #[test]
    fn effort_options_variant_then_model_then_status() {
        let mut picked = model("m");
        picked.efforts = vec!["medium".to_string()];
        picked.variants = vec![
            ModelVariant {
                id: "m+fast".to_string(),
                efforts: vec!["low".to_string()],
                ..ModelVariant::default()
            },
            ModelVariant {
                id: "m+plain".to_string(),
                ..ModelVariant::default()
            },
        ];
        let catalog = status(vec![picked.clone()]);
        assert_eq!(
            effort_options(&catalog, Some(&picked), Some("m+fast")),
            ["low"]
        );
        // A variant with no efforts of its own falls to the model.
        assert_eq!(
            effort_options(&catalog, Some(&picked), Some("m+plain")),
            ["medium"]
        );
        assert_eq!(effort_options(&catalog, Some(&picked), None), ["medium"]);
        assert_eq!(
            effort_options(&catalog, Some(&picked), Some("other")),
            ["medium"]
        );
        let bare = model("bare");
        assert_eq!(
            effort_options(&catalog, Some(&bare), Some("bare")),
            ["low", "high"]
        );
        assert_eq!(effort_options(&catalog, None, None), ["low", "high"]);
    }

    #[test]
    fn preserved_effort_keeps_offered_else_default_else_first() {
        let catalog = status(Vec::new());
        let mut picked = model("m");
        picked.efforts = vec!["low".to_string(), "high".to_string()];
        picked.default_effort = Some("high".to_string());
        assert_eq!(
            preserved_effort(Some("low"), &catalog, &picked).as_deref(),
            Some("low")
        );
        assert_eq!(
            preserved_effort(Some("xhigh"), &catalog, &picked).as_deref(),
            Some("high")
        );
        assert_eq!(
            preserved_effort(None, &catalog, &picked).as_deref(),
            Some("high")
        );
        picked.default_effort = None;
        assert_eq!(
            preserved_effort(None, &catalog, &picked).as_deref(),
            Some("low")
        );
        // No model efforts: the status list is the option set.
        let bare = model("bare");
        assert_eq!(
            preserved_effort(Some("high"), &catalog, &bare).as_deref(),
            Some("high")
        );
        assert_eq!(
            preserved_effort(Some("max"), &catalog, &bare).as_deref(),
            Some("low")
        );
        let empty = ProviderStatus::default();
        assert_eq!(preserved_effort(None, &empty, &bare), None);
    }

    #[test]
    fn effort_and_permission_labels() {
        assert_eq!(effort_label("xhigh"), "X-High");
        assert_eq!(effort_label("high"), "High");
        assert_eq!(effort_label("low"), "Low");
        assert_eq!(effort_label(""), "");
        assert_eq!(effort_label("x"), "X");
        // Only the exact wire value gets the special label;
        // padding trims instead of leaking into the label.
        assert_eq!(effort_label("xHigh"), "XHigh");
        assert_eq!(effort_label(" xhigh "), "X-High");
        assert_eq!(effort_label(" high "), "High");
        assert_eq!(effort_label("  "), "");
        assert_eq!(
            permission_mode_label(PermissionMode::Supervised),
            "Ask for approval"
        );
        assert_eq!(
            permission_mode_label(PermissionMode::Unknown),
            "Ask for approval"
        );
        assert_eq!(
            permission_mode_label(PermissionMode::AcceptEdits),
            "Approve edits"
        );
        assert_eq!(
            permission_mode_label(PermissionMode::Auto),
            "Approve for me"
        );
        assert_eq!(
            permission_mode_label(PermissionMode::FullAccess),
            "Full access"
        );
    }

    #[test]
    fn clamp_permission_mode_only_when_unsupported() {
        assert_eq!(
            clamp_permission_mode(PermissionMode::FullAccess, None),
            PermissionMode::FullAccess
        );
        let mut catalog = status(Vec::new());
        // Empty support list means "no restriction declared".
        assert_eq!(
            clamp_permission_mode(PermissionMode::FullAccess, Some(&catalog)),
            PermissionMode::FullAccess
        );
        catalog.supported_permission_modes = vec![PermissionMode::Supervised, PermissionMode::Auto];
        assert_eq!(
            clamp_permission_mode(PermissionMode::Auto, Some(&catalog)),
            PermissionMode::Auto
        );
        assert_eq!(
            clamp_permission_mode(PermissionMode::FullAccess, Some(&catalog)),
            PermissionMode::Supervised
        );
        assert_eq!(
            clamp_permission_mode(PermissionMode::Unknown, Some(&catalog)),
            PermissionMode::Supervised
        );
    }

    #[test]
    fn composer_target_from_state_and_session_round_trip() {
        let state = ThreadTargetState {
            target: SessionTarget {
                provider: ProviderInstance {
                    kind: "codex".to_string(),
                    instance: "work".to_string(),
                },
                model: Some("gpt".to_string()),
                effort: Some("high".to_string()),
            },
            effective_permission_mode: PermissionMode::Auto,
            pending_permission_mode: Some(PermissionMode::FullAccess),
            account_override: true,
            quota_limited: true,
            account_unavailable: true,
            suggested_account: Some("personal".to_string()),
            ..ThreadTargetState::default()
        };
        let target = ComposerTarget::from_state(&state);
        assert_eq!(target.provider.kind, "codex");
        assert_eq!(target.mode, PermissionMode::Auto);
        assert_eq!(target.pending_mode, Some(PermissionMode::FullAccess));
        assert!(target.account_override && target.quota_limited && target.account_unavailable);
        assert_eq!(target.suggested_account.as_deref(), Some("personal"));
        // The wire target carries provider/model/effort only.
        assert_eq!(target.session_target(), state.target);

        let fallback = ComposerTarget::default();
        assert_eq!(fallback.provider.kind, "claude-code");
        assert_eq!(fallback.mode, PermissionMode::Supervised);
        assert_eq!(fallback.session_target().model, None);
    }

    fn usage(used: u64, window: u64, limits: Vec<UsageLimit>) -> ProviderUsage {
        ProviderUsage {
            context: Some(ContextUsage {
                used_tokens: used,
                window_tokens: window,
            }),
            limits: Some(limits),
            prompt_cache: None,
        }
    }

    fn limit(name: &str, percent: f64, minutes: Option<u64>) -> UsageLimit {
        UsageLimit {
            name: name.to_string(),
            used_percent: percent,
            window_minutes: minutes,
            resets_at: None,
        }
    }

    #[test]
    fn usage_projection_has_data_and_clear_keeps_limits() {
        let mut projection = UsageProjection::default();
        assert!(!projection.has_data());
        assert_eq!(projection.context_percent(), None);
        assert_eq!(projection.tone(), RingTone::Normal);

        projection.seed(&usage(50, 200, vec![limit("5h", 10.0, Some(300))]));
        assert!(projection.has_data());
        assert_eq!(projection.context_percent(), Some(25.0));

        projection.clear_context();
        assert_eq!(projection.context_percent(), None);
        // Limits survive a context rotation, so the ring stays.
        assert!(projection.has_data());
        assert_eq!(projection.limits.len(), 1);

        projection.reset();
        assert!(!projection.has_data());
        assert!(projection.limits.is_empty());
    }

    #[test]
    fn usage_tone_boundaries_and_degenerate_windows() {
        let mut projection = UsageProjection::default();
        // Zero window: no percent, no panic, limits still count.
        projection.seed(&usage(10, 0, vec![limit("5h", 79.9, Some(300))]));
        assert_eq!(projection.context_percent(), None);
        assert_eq!(projection.tone(), RingTone::Normal);
        projection.merge(&usage(0, 0, vec![limit("5h", 80.0, Some(300))]));
        assert_eq!(projection.tone(), RingTone::Warning);
        projection.merge(&usage(0, 0, vec![limit("5h", 94.9, Some(300))]));
        assert_eq!(projection.tone(), RingTone::Warning);
        projection.merge(&usage(0, 0, vec![limit("5h", 95.0, Some(300))]));
        assert_eq!(projection.tone(), RingTone::Critical);
        // Over-full context is critical on its own.
        projection.seed(&usage(300, 200, Vec::new()));
        assert_eq!(projection.context_percent(), Some(150.0));
        assert_eq!(projection.tone(), RingTone::Critical);
        // A NaN limit never poisons the tone.
        projection.seed(&usage(0, 200, vec![limit("bad", f64::NAN, None)]));
        assert_eq!(projection.tone(), RingTone::Normal);
        // Negative percents are no pressure; infinite is.
        projection.seed(&usage(0, 200, vec![limit("neg", -50.0, None)]));
        assert_eq!(projection.tone(), RingTone::Normal);
        projection.seed(&usage(0, 200, vec![limit("inf", f64::INFINITY, None)]));
        assert_eq!(projection.tone(), RingTone::Critical);
    }

    #[test]
    fn usage_seed_dedupes_duplicate_windows_last_wins() {
        let mut projection = UsageProjection::default();
        // One window spelled twice in a snapshot: the later
        // entry is the current one, and no stale copy stays
        // behind for a later update to miss.
        projection.seed(&usage(
            0,
            200,
            vec![
                limit("5h", 99.0, Some(300)),
                limit("weekly", 5.0, Some(10_080)),
                limit("5h", 10.0, Some(300)),
            ],
        ));
        assert_eq!(projection.limits.len(), 2);
        assert_eq!(projection.tone(), RingTone::Normal);
        projection.merge(&usage(0, 0, vec![limit("5h", 20.0, Some(300))]));
        assert_eq!(projection.limits.len(), 2);
        assert_eq!(projection.limits[0].used_percent, 20.0);
        // Name-keyed duplicates (no window) dedupe too.
        projection.seed(&usage(
            0,
            200,
            vec![limit("session", 99.0, None), limit("session", 1.0, None)],
        ));
        assert_eq!(projection.limits.len(), 1);
        assert_eq!(projection.tone(), RingTone::Normal);
    }

    #[test]
    fn usage_merge_keeps_matched_identity() {
        let mut projection = UsageProjection::default();
        projection.seed(&usage(0, 200, vec![limit("5h", 10.0, Some(300))]));
        // An update matched by name that omits the window
        // keeps it, so the next window-keyed update still
        // lands on the same slot instead of duplicating.
        projection.merge(&usage(0, 0, vec![limit("5h", 50.0, None)]));
        assert_eq!(projection.limits.len(), 1);
        assert_eq!(projection.limits[0].window_minutes, Some(300));
        projection.merge(&usage(0, 0, vec![limit("renamed", 60.0, Some(300))]));
        assert_eq!(projection.limits.len(), 1);
        assert_eq!(projection.limits[0].name, "renamed");
        // A blank name matched by window keeps the label.
        projection.merge(&usage(0, 0, vec![limit("", 70.0, Some(300))]));
        assert_eq!(projection.limits.len(), 1);
        assert_eq!(projection.limits[0].name, "renamed");
        assert_eq!(projection.limits[0].used_percent, 70.0);
        // Same name, different windows are different limits.
        projection.merge(&usage(0, 0, vec![limit("renamed", 5.0, Some(10_080))]));
        assert_eq!(projection.limits.len(), 2);
    }

    #[test]
    fn blank_model_rows_and_padded_selectors_name_nothing() {
        let mut blank_default = model("  ");
        blank_default.is_default = true;
        let mut alias = model(" fast ");
        alias.resolved_id = Some(" fast-2026 ".to_string());
        alias.variants = vec![ModelVariant {
            id: " fast+1m ".to_string(),
            ..ModelVariant::default()
        }];
        let catalog = status(vec![blank_default, alias]);
        // Padding is not part of a selector or a catalog id.
        assert_eq!(find_model(&catalog, Some(" fast ")).unwrap().id, " fast ");
        assert_eq!(
            find_model(&catalog, Some("fast-2026")).unwrap().id,
            " fast "
        );
        assert_eq!(find_model(&catalog, Some("fast+1m")).unwrap().id, " fast ");
        // A blank selector matches no row, blank-id or not.
        assert!(find_model(&catalog, Some("   ")).is_none());
        // A blank-id default is unusable; resolution and the
        // first-model fallback skip it.
        assert!(resolved_model(&catalog, None).is_none());
        assert_eq!(default_model(&catalog).unwrap().id, " fast ");
        let only_blank = status(vec![model("")]);
        assert!(default_model(&only_blank).is_none());
    }

    #[test]
    fn blank_effort_lists_fall_through_and_duplicates_collapse() {
        let mut picked = model("m");
        picked.efforts = vec![" ".to_string(), " high ".to_string(), "high".to_string()];
        picked.variants = vec![ModelVariant {
            id: "m+fast".to_string(),
            efforts: vec![String::new(), "  ".to_string()],
            ..ModelVariant::default()
        }];
        let catalog = status(vec![picked.clone()]);
        // An all-blank variant list offers nothing and must
        // not block the model's list.
        assert_eq!(
            effort_options(&catalog, Some(&picked), Some(" m+fast ")),
            ["high"]
        );
        // Padded current effort is kept under its real name.
        assert_eq!(
            preserved_effort(Some(" high "), &catalog, &picked).as_deref(),
            Some("high")
        );
        // Blank and unoffered defaults fall to first offered.
        picked.default_effort = Some("  ".to_string());
        assert_eq!(
            preserved_effort(None, &catalog, &picked).as_deref(),
            Some("high")
        );
        picked.default_effort = Some("max".to_string());
        assert_eq!(
            preserved_effort(None, &catalog, &picked).as_deref(),
            Some("high")
        );
        // An all-blank model list falls to the status list,
        // itself cleaned.
        picked.efforts = vec![" ".to_string()];
        let mut catalog = status(vec![picked.clone()]);
        catalog.supported_efforts = vec![" low ".to_string(), "low".to_string(), String::new()];
        assert_eq!(effort_options(&catalog, Some(&picked), None), ["low"]);
    }

    #[test]
    fn blank_target_words_are_absent_not_empty_selectors() {
        let state = ThreadTargetState {
            target: SessionTarget {
                provider: ProviderInstance {
                    kind: " codex ".to_string(),
                    instance: " work ".to_string(),
                },
                model: Some("  ".to_string()),
                effort: Some(" high ".to_string()),
            },
            suggested_account: Some("   ".to_string()),
            ..ThreadTargetState::default()
        };
        let target = ComposerTarget::from_state(&state);
        assert_eq!(target.provider.kind, "codex");
        assert_eq!(target.provider.instance, "work");
        assert_eq!(target.model, None);
        assert_eq!(target.effort.as_deref(), Some("high"));
        assert_eq!(target.suggested_account, None);
        let wire = target.session_target();
        assert_eq!(wire.model, None);
        assert_eq!(wire.effort.as_deref(), Some("high"));
        // Unknown supported words clamp to supervised, their
        // wire meaning, never to the unknown itself.
        let mut catalog = status(Vec::new());
        catalog.supported_permission_modes = vec![PermissionMode::Unknown, PermissionMode::Auto];
        assert_eq!(
            clamp_permission_mode(PermissionMode::FullAccess, Some(&catalog)),
            PermissionMode::Supervised
        );
        assert_eq!(
            clamp_permission_mode(PermissionMode::Unknown, Some(&catalog)),
            PermissionMode::Supervised
        );
    }

    #[test]
    fn blank_usage_windows_do_not_collapse_distinct_limits() {
        let mut projection = UsageProjection::default();
        // Blank names and zero-minute windows name no window:
        // each such limit keeps its own slot and its tone.
        projection.seed(&usage(
            0,
            200,
            vec![
                limit("", 99.0, None),
                limit("  ", 10.0, None),
                limit("a", 20.0, Some(0)),
                limit("b", 30.0, Some(0)),
            ],
        ));
        assert_eq!(projection.limits.len(), 4);
        assert_eq!(projection.tone(), RingTone::Critical);
        // Padded names are the same window as their trimmed
        // spelling, stored trimmed.
        projection.seed(&usage(0, 200, vec![limit(" 5h ", 10.0, None)]));
        projection.merge(&usage(0, 0, vec![limit("5h", 85.0, None)]));
        assert_eq!(projection.limits.len(), 1);
        assert_eq!(projection.limits[0].name, "5h");
        assert_eq!(projection.tone(), RingTone::Warning);
    }
}
