//! Settings/usage data mapping (M6): request builders and row shapes
//! for the settings surface, kept pure so they test without a daemon
//! or the Exact host.
//!
//! Mounted (local integration prep): `lib.rs` delegates the settings
//! resources/mutations here, and `app.contract` carries a delimited
//! M6 section (search, privacy mask, notifications, icon packs,
//! accounts, rail usage, usage summary) behind the rail settings and
//! usage buttons. Verified with the pinned Exact checkout
//! (`EXACT=<checkout> bun exact.mjs verify`); parity captures are
//! still owed before any parity claim.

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

// ---- mounted surface (local integration prep) ----
//
// The panel is mounted in `app.contract` (delimited M6 section) and
// fed through the link's generic surface calls (PR #5's names, so the
// branches merge cleanly). Privacy masking and the icon selection are
// per-device client state, persisted to app storage like the sidebar
// UI state; everything else is daemon state read on open and folded
// from `settings.changed` / `usage.limits.changed` notifications.

use exact_runner::{Answer, DataError, Outcome, Store, Value as ExactValue};
use koko_client::link::LinkEvent;
use koko_protocol::settings::SettingsDocument;

use crate::shapes::{self, ContractValue};
use crate::{Koko, arg_str};

/// App-storage file holding per-device settings UI state.
pub const SETTINGS_UI_STATE_PATH: &str = "app:/data/settings-ui.json";

/// All settings-panel state.
#[derive(Debug, Default)]
pub struct SettingsUi {
    /// Daemon settings document load/edit state.
    pub state: SettingsState,
    /// Per-device privacy-mask switch.
    pub privacy: PrivacyMask,
    /// Per-device icon-set selection.
    pub icons: IconSelection,
    /// Settings search query (mirrored from the Contract input).
    pub search: String,
    /// Last `usage.limits` result.
    pub limits: Option<UsageLimitsResult>,
    /// Last `usage.summary` result.
    pub summary: Option<UsageSummaryResult>,
    /// Last `providers.accounts.list` result.
    pub accounts: Option<AccountsListResult>,
    /// Last surface failure, in the daemon's words.
    pub error: String,
    /// A panel read is in flight.
    pub loading: bool,
    /// Per-device prefs have been read from app storage.
    pub prefs_loaded: bool,
}

impl SettingsUi {
    fn prefs_json(&self) -> String {
        json!({
            "privacyMask": self.privacy.enabled(),
            "iconSet": self.icons.selected(),
        })
        .to_string()
    }

    fn load_prefs(&mut self, text: Option<&str>) {
        // Absent file = defaults (mask off, Anime). A file that is
        // present but unreadable fails closed: masking on (#1130).
        match text {
            None => {}
            Some(text) => match serde_json::from_str::<Value>(text) {
                Ok(v) => {
                    self.privacy = PrivacyMask::from_saved(
                        v.get("privacyMask").and_then(Value::as_bool),
                        true,
                    );
                    let saved = v.get("iconSet").and_then(Value::as_str);
                    self.icons = IconSelection::resolve(saved, BTreeSet::new());
                }
                Err(_) => {
                    self.privacy = PrivacyMask::from_saved(None, false);
                }
            },
        }
        self.prefs_loaded = true;
    }

    fn persist_prefs(&self) -> Answer {
        Answer::Later(exact_data::storage::request(
            "fs.atomicWriteFile",
            json!({ "path": SETTINGS_UI_STATE_PATH, "text": self.prefs_json() }),
        ))
    }

    fn untracked(&self) -> BTreeSet<String> {
        self.state
            .draft()
            .map(SettingsDocument::untracked_providers)
            .unwrap_or_default()
    }
}

impl Koko {
    /// Panel reads: settings document, rail limits, usage summary,
    /// accounts. Cached-first limits; `refresh` re-reads live.
    fn settings_open(&mut self, refresh: bool) -> Vec<String> {
        if !self.link.is_live() {
            self.settings_ui.error = "Not connected to the daemon yet.".to_string();
            return Vec::new();
        }
        self.settings_ui.loading = true;
        self.settings_ui.error.clear();
        let untracked = self.settings_ui.untracked();
        let offset = i32::try_from(self.utc_offset_min).unwrap_or(0);
        let calls = [
            settings_get_call(),
            rail_limits_call(&untracked, refresh),
            usage_summary_call(offset),
            accounts_list_call(refresh),
        ];
        let mut frames = Vec::new();
        for call in calls {
            let out = self
                .link
                .surface_call(call.method, call.method, call.params);
            frames.extend(out.send);
        }
        frames
    }

    /// Folds settings surface events; called from `fold` like the
    /// composer's. Returns nothing: reads are user-driven.
    pub(crate) fn fold_settings(&mut self, event: &LinkEvent) {
        match event {
            LinkEvent::SettingsChanged { settings } => {
                self.settings_ui
                    .state
                    .loaded(SettingsDocument::from_value(settings.clone()));
                self.announce();
            }
            LinkEvent::Surface { tag, result } => {
                let ui = &mut self.settings_ui;
                match tag.as_str() {
                    methods::SETTINGS_GET => {
                        ui.state
                            .loaded(SettingsDocument::from_value(result.clone()));
                        ui.loading = false;
                    }
                    methods::SETTINGS_UPDATE => {
                        // The daemon answers with the saved document;
                        // an empty reply confirms the draft as-is.
                        let doc = SettingsDocument::from_value(result.clone());
                        if doc.to_value().as_object().is_some_and(|o| !o.is_empty()) {
                            ui.state.loaded(doc);
                        } else if let Some(draft) = ui.state.draft().cloned() {
                            ui.state.loaded(draft);
                        }
                    }
                    methods::USAGE_LIMITS | methods::USAGE_LIMITS_CHANGED => {
                        if let Ok(limits) =
                            serde_json::from_value::<UsageLimitsResult>(result.clone())
                        {
                            ui.limits = Some(limits);
                        }
                    }
                    methods::USAGE_SUMMARY => {
                        if let Ok(summary) =
                            serde_json::from_value::<UsageSummaryResult>(result.clone())
                        {
                            ui.summary = Some(summary);
                        }
                    }
                    methods::ACCOUNTS_LIST => {
                        if let Ok(accounts) =
                            serde_json::from_value::<AccountsListResult>(result.clone())
                        {
                            ui.accounts = Some(accounts);
                        }
                    }
                    _ => return,
                }
                self.announce();
            }
            LinkEvent::SurfaceFailed { tag, message } => {
                // Only failures from calls this surface issued; other
                // surfaces report on their own pages.
                if !matches!(
                    tag.as_str(),
                    methods::SETTINGS_GET
                        | methods::SETTINGS_UPDATE
                        | methods::USAGE_SUMMARY
                        | methods::USAGE_LIMITS
                        | methods::ACCOUNTS_LIST
                ) {
                    return;
                }
                let ui = &mut self.settings_ui;
                if tag == methods::SETTINGS_UPDATE {
                    // Draft kept, daemon reason surfaced (core rule).
                    ui.state.rejected(message.clone());
                }
                ui.error = message.clone();
                ui.loading = false;
                self.announce();
            }
            _ => {}
        }
    }

    /// Settings panel header state value.
    pub(crate) fn settings_panel_value(&self) -> ExactValue {
        let ui = &self.settings_ui;
        let draft = ui.state.draft();
        shapes::SettingsPanelState {
            loaded: draft.is_some(),
            loading: ui.loading,
            error: if ui.error.is_empty() {
                ui.state.last_error.clone().unwrap_or_default()
            } else {
                ui.error.clone()
            },
            privacy_mask: ui.privacy.enabled(),
            notifications: draft
                .and_then(|d| d.bool_at("notifications"))
                .unwrap_or(true),
            dirty: ui.state.is_dirty(),
            saving: ui.state.saving,
            icon_set: ui.icons.selected().to_string(),
        }
        .to_value()
    }

    /// Rail usage rows value (what is left, tightest first).
    pub(crate) fn rail_usage_value(&self) -> ExactValue {
        let ui = &self.settings_ui;
        let rows = match &ui.limits {
            None => Vec::new(),
            Some(limits) => rail_usage_rows(limits, &ui.untracked())
                .into_iter()
                .map(|row| {
                    let windows = row["windows"]
                        .as_array()
                        .map(|ws| {
                            ws.iter()
                                .map(|w| {
                                    format!(
                                        "{} {:.0}% left",
                                        w["name"].as_str().unwrap_or_default(),
                                        w["remainingPercent"].as_f64().unwrap_or_default()
                                    )
                                })
                                .collect::<Vec<_>>()
                                .join(" · ")
                        })
                        .unwrap_or_default();
                    shapes::RailUsageRow {
                        key: format!(
                            "{}:{}",
                            row["provider"].as_str().unwrap_or_default(),
                            row["instance"].as_str().unwrap_or_default()
                        ),
                        label: row["label"].as_str().unwrap_or_default().to_string(),
                        caption: row["caption"].as_str().unwrap_or_default().to_string(),
                        remaining: row["tightestRemaining"].as_f64().unwrap_or(-1.0),
                        has_remaining: row["tightestRemaining"].is_number(),
                        refreshing: row["refreshing"].as_bool().unwrap_or(false),
                        windows,
                    }
                    .to_value()
                })
                .collect(),
        };
        ExactValue::list(rows)
    }

    /// Usage summary rows value (honest captions).
    pub(crate) fn usage_summary_value(&self) -> ExactValue {
        let rows = match &self.settings_ui.summary {
            None => Vec::new(),
            Some(summary) => usage_summary_rows(summary)
                .into_iter()
                .map(|row| {
                    shapes::UsageSummaryRow {
                        key: row["key"].as_str().unwrap_or_default().to_string(),
                        label: row["provider"].as_str().unwrap_or_default().to_string(),
                        caption: row["caption"].as_str().unwrap_or_default().to_string(),
                    }
                    .to_value()
                })
                .collect(),
        };
        ExactValue::list(rows)
    }

    /// Account rows value (privacy masking applied).
    pub(crate) fn account_list_value(&self) -> ExactValue {
        let ui = &self.settings_ui;
        let rows = match &ui.accounts {
            None => Vec::new(),
            Some(accounts) => account_list_rows(accounts, ui.privacy)
                .into_iter()
                .map(|row| {
                    shapes::AccountListRow {
                        key: format!(
                            "{}:{}",
                            row["kind"].as_str().unwrap_or_default(),
                            row["instance"].as_str().unwrap_or_default()
                        ),
                        name: row["name"].as_str().unwrap_or_default().to_string(),
                        detail: row["detail"].as_str().unwrap_or_default().to_string(),
                        status: row["status"].as_str().unwrap_or_default().to_string(),
                        is_default: row["isDefault"].as_bool().unwrap_or(false),
                    }
                    .to_value()
                })
                .collect(),
        };
        ExactValue::list(rows)
    }

    /// Settings search rows value (exact-control hits).
    pub(crate) fn settings_search_value(&self) -> ExactValue {
        ExactValue::list(
            settings_search_rows(&self.settings_ui.search)
                .into_iter()
                .map(|row| {
                    shapes::SettingsSearchRow {
                        control_id: row["controlId"].as_str().unwrap_or_default().to_string(),
                        tab: row["tab"].as_str().unwrap_or_default().to_string(),
                        section: row["section"].as_str().unwrap_or_default().to_string(),
                        title: row["title"].as_str().unwrap_or_default().to_string(),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Icon pack rows value (predownloaded sets only, for now).
    pub(crate) fn icon_pack_value(&self) -> ExactValue {
        ExactValue::list(
            icon_pack_rows(&self.settings_ui.icons)
                .into_iter()
                .map(|row| {
                    shapes::IconPackRow {
                        id: row["id"].as_str().unwrap_or_default().to_string(),
                        name: row["name"].as_str().unwrap_or_default().to_string(),
                        subtitle: row["subtitle"].as_str().unwrap_or_default().to_string(),
                        selected: row["selected"].as_bool().unwrap_or(false),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Settings resources + mutations, delegated from `answer`.
    pub(crate) fn m6_settings_answer(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[ExactValue],
    ) -> Result<Answer, DataError> {
        let reply = || Ok(Answer::Now(shapes::Reply { ok: true }.to_value()));
        match source {
            "settingsPanel" => {
                store.observe_topic(crate::TOPIC);
                if !self.settings_ui.prefs_loaded {
                    return Ok(Answer::Later(exact_data::storage::request(
                        "fs.readFile",
                        json!({ "path": SETTINGS_UI_STATE_PATH }),
                    )));
                }
                Ok(Answer::Now(self.settings_panel_value()))
            }
            "railUsageRows" => {
                store.observe_topic(crate::TOPIC);
                Ok(Answer::Now(self.rail_usage_value()))
            }
            "usageSummaryRows" => {
                store.observe_topic(crate::TOPIC);
                Ok(Answer::Now(self.usage_summary_value()))
            }
            "accountListRows" => {
                store.observe_topic(crate::TOPIC);
                Ok(Answer::Now(self.account_list_value()))
            }
            "settingsSearchRows" => {
                store.observe_topic(crate::TOPIC);
                Ok(Answer::Now(self.settings_search_value()))
            }
            "iconPackRows" => {
                store.observe_topic(crate::TOPIC);
                Ok(Answer::Now(self.icon_pack_value()))
            }
            "settingsPanelOpen" => {
                let frames = self.settings_open(false);
                self.send_frames(store, &frames);
                reply()
            }
            "settingsRefresh" => {
                let frames = self.settings_open(true);
                self.send_frames(store, &frames);
                reply()
            }
            "settingsPanelSearch" => {
                self.settings_ui.search = arg_str(args, 0);
                reply()
            }
            "setPrivacyMask" => {
                let next = matches!(args.get(0), Some(ExactValue::Bool(true)));
                if self.settings_ui.privacy.set(next) {
                    return Ok(self.settings_ui.persist_prefs());
                }
                reply()
            }
            "pickIconPack" => {
                self.settings_ui.icons.select(&arg_str(args, 0));
                Ok(self.settings_ui.persist_prefs())
            }
            "setNotifications" => {
                let next = matches!(args.get(0), Some(ExactValue::Bool(true)));
                self.settings_ui.state.set("notifications", json!(next));
                if let Some(call) = settings_update_call(&mut self.settings_ui.state) {
                    let out = self
                        .link
                        .surface_call(call.method, call.method, call.params);
                    self.send_frames(store, &out.send);
                }
                reply()
            }
            _ => Err(DataError::UnknownSource(source.into())),
        }
    }

    /// Settings storage replies, delegated from `parse`.
    pub(crate) fn m6_settings_parse(
        &mut self,
        source: &str,
        outcome: Outcome,
    ) -> Result<Answer, DataError> {
        match source {
            "settingsPanel" => {
                let text = exact_data::storage::response(outcome)
                    .ok()
                    .and_then(|result| {
                        result
                            .get("base64")
                            .and_then(|b| b.as_str())
                            .and_then(|b64| crate::base64_decode(b64).ok())
                            .and_then(|bytes| String::from_utf8(bytes).ok())
                    });
                self.settings_ui.load_prefs(text.as_deref());
                Ok(Answer::Now(self.settings_panel_value()))
            }
            // Persist write landed (or storage absent; in-memory stands).
            "setPrivacyMask" | "pickIconPack" => {
                let _ = exact_data::storage::response(outcome);
                Ok(Answer::Now(shapes::Reply { ok: true }.to_value()))
            }
            _ => Err(DataError::UnknownSource(source.into())),
        }
    }
}
