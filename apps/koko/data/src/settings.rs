//! Settings/usage data mapping (M6): request builders and row shapes
//! for the settings surface, kept pure so they test without a daemon
//! or the Exact host.
//!
//! Wiring note (honest gap): this module is not yet mounted in
//! `lib.rs`'s resource/mutation table, and `app.contract` has no
//! settings section yet — the rail settings button and usage page are
//! still placeholders. Mounting needs the Exact checkout to verify
//! (`bun exact.mjs verify`), which this branch does not carry. The
//! shapes below are the contract the UI section should consume;
//! integration mounts them without changing core/protocol.

use std::collections::BTreeSet;

use koko_core::settings::{
    account_rows, rail_usage, search_settings, usage_row_caption, IconSelection, PrivacyMask,
    SettingsState, PREDOWNLOADED_PACKS,
};
use koko_protocol::settings::{
    methods, AccountsListResult, SettingsUpdateParams, UsageLimitsParams, UsageLimitsResult,
    UsageSummaryParams, UsageSummaryResult,
};
use serde_json::{json, Value};

/// One RPC the data layer should send: method + params.
#[derive(Debug, Clone, PartialEq)]
pub struct RpcCall {
    /// Wire method name.
    pub method: &'static str,
    /// JSON params.
    pub params: Value,
}

/// `settings.get` — the whole document.
#[must_use]
pub fn settings_get_call() -> RpcCall {
    RpcCall { method: methods::SETTINGS_GET, params: json!({}) }
}

/// `settings.update` from the edited state, or `None` when clean.
/// The caller reports the outcome via `SettingsState::loaded` /
/// `SettingsState::rejected` so a refusal keeps the draft.
pub fn settings_update_call(state: &mut SettingsState) -> Option<RpcCall> {
    let params: SettingsUpdateParams = state.begin_save()?;
    Some(RpcCall {
        method: methods::SETTINGS_UPDATE,
        params: serde_json::to_value(params).unwrap_or(Value::Null),
    })
}

/// `usage.limits` for the rail card / Settings: cached-first (stale
/// providers arrive via `usage.limits.changed`), all accounts, pooled
/// across machines, untracked providers excluded — main's rail read.
#[must_use]
pub fn rail_limits_call(untracked: &BTreeSet<String>, refresh: bool) -> RpcCall {
    let params = UsageLimitsParams {
        untracked_providers: untracked.clone(),
        cached: !refresh,
        refresh,
        all_accounts: true,
        pooled: true,
        ..Default::default()
    };
    RpcCall {
        method: methods::USAGE_LIMITS,
        params: serde_json::to_value(params).unwrap_or(Value::Null),
    }
}

/// `usage.summary` grouped by provider, pooled, API-equivalent priced.
#[must_use]
pub fn usage_summary_call(utc_offset_minutes: i32) -> RpcCall {
    let params = UsageSummaryParams {
        pooled: true,
        api_equivalent: true,
        utc_offset_minutes: Some(utc_offset_minutes),
        ..Default::default()
    };
    RpcCall {
        method: methods::USAGE_SUMMARY,
        params: serde_json::to_value(params).unwrap_or(Value::Null),
    }
}

/// `providers.accounts.list` (identity cache bypassed on refresh).
#[must_use]
pub fn accounts_list_call(refresh: bool) -> RpcCall {
    RpcCall {
        method: methods::ACCOUNTS_LIST,
        params: json!({ "refresh": refresh }),
    }
}

/// Rail usage rows as contract-ready JSON: what is left, tightest
/// first, stale captions named. No fake values: a provider with no
/// windows carries `tightestRemaining: null`, not zero.
#[must_use]
pub fn rail_usage_rows(result: &UsageLimitsResult, untracked: &BTreeSet<String>) -> Vec<Value> {
    rail_usage(result, untracked)
        .into_iter()
        .map(|entry| {
            json!({
                "provider": entry.provider,
                "label": entry.label,
                "instance": entry.instance,
                "tightestRemaining": entry.tightest_remaining,
                "caption": entry.caption.unwrap_or_default(),
                "refreshing": entry.refreshing,
                "resetCredits": entry.reset_credits,
                "resetRedeemable": entry.reset_redeemable,
                "windows": entry.windows.iter().map(|w| json!({
                    "name": w.name,
                    "remainingPercent": w.remaining_percent,
                    "windowMinutes": w.window_minutes,
                    "resetsAt": w.resets_at,
                    "exhausted": w.exhausted,
                })).collect::<Vec<_>>(),
            })
        })
        .collect()
}

/// Usage summary rows with honest captions (unmeasured/unpriced named).
#[must_use]
pub fn usage_summary_rows(result: &UsageSummaryResult) -> Vec<Value> {
    result
        .rows
        .iter()
        .map(|row| {
            json!({
                "key": row.key,
                "provider": row.provider,
                "turns": row.turns,
                "unmeasuredTurns": row.unmeasured_turns,
                "costUsd": row.cost_usd,
                "costEstimated": row.cost_estimated,
                "unpriced": row.unpriced,
                "caption": usage_row_caption(row),
            })
        })
        .collect()
}

/// Account rows with privacy masking applied to identity detail.
#[must_use]
pub fn account_list_rows(result: &AccountsListResult, mask: PrivacyMask) -> Vec<Value> {
    account_rows(&result.accounts, mask)
        .into_iter()
        .map(|row| {
            json!({
                "kind": row.kind,
                "instance": row.instance,
                "name": row.name,
                "detail": row.detail,
                "status": format!("{:?}", row.status),
                "isDefault": row.is_default,
                "canSignOut": row.can_sign_out,
            })
        })
        .collect()
}

/// Settings search hits: exact control landing targets (#893).
#[must_use]
pub fn settings_search_rows(query: &str) -> Vec<Value> {
    search_settings(query)
        .into_iter()
        .map(|hit| {
            json!({
                "controlId": hit.id,
                "tab": hit.tab,
                "section": hit.section,
                "title": hit.title,
            })
        })
        .collect()
}

/// Icon picker rows: the six predownloaded sets, selection marked.
/// Downloadable catalogue packs join this list once pack download /
/// install (fetch + sanitize + SHA-256 verify) lands; until then they
/// are not offered, rather than offered and broken.
#[must_use]
pub fn icon_pack_rows(selection: &IconSelection) -> Vec<Value> {
    PREDOWNLOADED_PACKS
        .iter()
        .map(|pack| {
            json!({
                "id": pack.id,
                "name": pack.name,
                "subtitle": pack.subtitle,
                "predownloaded": pack.predownloaded,
                "tintable": pack.tintable,
                "selected": selection.selected() == pack.id,
                "installed": true,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use koko_protocol::settings::SettingsDocument;

    #[test]
    fn rail_call_matches_main_read_shape() {
        let call = rail_limits_call(&BTreeSet::from(["pi".to_string()]), false);
        assert_eq!(call.method, "usage.limits");
        assert_eq!(call.params["cached"], true);
        assert_eq!(call.params["all_accounts"], true);
        assert_eq!(call.params["pooled"], true);
        assert_eq!(call.params["untracked_providers"][0], "pi");
    }

    #[test]
    fn update_call_only_when_dirty() {
        let mut state = SettingsState::default();
        assert!(settings_update_call(&mut state).is_none());
        state.loaded(SettingsDocument::from_value(json!({"notifications": true})));
        assert!(settings_update_call(&mut state).is_none());
        state.set("notifications", json!(false));
        let call = settings_update_call(&mut state).expect("dirty");
        assert_eq!(call.method, "settings.update");
        assert_eq!(call.params["settings"]["notifications"], false);
        assert_eq!(call.params["base"]["notifications"], true);
    }

    #[test]
    fn search_and_icon_rows() {
        let hits = settings_search_rows("privacy mask");
        assert_eq!(hits[0]["controlId"], "appearance.privacy-mask");
        let rows = icon_pack_rows(&IconSelection::default());
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[0]["id"], "anime");
        assert_eq!(rows[0]["selected"], true);
    }
}
