//! Settings/usage data mapping (M6): request builders and row shapes
//! for the settings surface, kept pure so they test without a daemon
//! or the Exact host.
//!
//! Mounted: privacy masking and icon set render in the settings
//! page Appearance tab, masked accounts and usage-left in Accounts.
//! Privacy masking also covers the M5 account rows/detail, the
//! Antigravity sign-in line, pairing/device sign-in codes, and
//! login-card identity via `SettingsCtx::privacy` /
//! `PrivacyMask::display_secret`. Editable inputs (paste-code,
//! pairing address) and link hrefs stay verbatim: masking is
//! display-only and must not corrupt what submits. Icon-pack
//! glyphs are hand-authored SVG in `koko_core::icons`, delivered
//! as data URLs on file/change/tab/project rows, roots/browse/
//! scan/member folder rows, add-project entries, non-image
//! attachment chips, file/image/folder completion rows, and
//! command-palette project rows; picking a set re-skins those
//! rows and the picker previews each pack. Downloadable packs are
//! not offered: no catalogue, artwork, or install protocol exists
//! in this repo or `koko-protocol` yet (see `koko_core::icons`).
//! The settings document has one owner, the M5 page store
//! (`settings_ui::SettingsUi::store`); this module never issues
//! `settings.get`/`settings.update` and keeps no document copy.
//! Parity captures are still owed before any parity claim.

use std::collections::BTreeSet;

use koko_core::settings::{
    IconSelection, MaskState, PREDOWNLOADED_PACKS, PrefsReadability, PrivacyMask, account_rows,
    rail_usage, search_settings, stale_machines, usage_row_caption,
};
use koko_protocol::settings::{
    AccountsListResult, UsageLimitsParams, UsageLimitsResult, UsageSummaryParams,
    UsageSummaryResult, methods,
};
use serde::Deserialize;
use serde_json::{Value, json};

/// Whether a settings read bypasses the daemon cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshMode {
    /// Re-read live, bypassing cached values.
    Forced,
    /// Cached-first read.
    Cached,
}

/// One RPC the data layer should send: method + params.
#[derive(Debug, Clone, PartialEq)]
pub struct RpcCall {
    /// Wire method name.
    pub method: &'static str,
    /// JSON params.
    pub params: Value,
}

/// `usage.limits` for the rail card / Settings: cached-first (stale
/// providers arrive via `usage.limits.changed`), all accounts, pooled
/// across machines, untracked providers excluded — main's rail read.
#[must_use]
pub fn rail_limits_call(untracked: &BTreeSet<String>, mode: RefreshMode) -> RpcCall {
    let params = UsageLimitsParams {
        untracked_providers: untracked.clone(),
        cached: mode == RefreshMode::Cached,
        refresh: mode == RefreshMode::Forced,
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
pub fn accounts_list_call(mode: RefreshMode) -> RpcCall {
    RpcCall {
        method: methods::ACCOUNTS_LIST,
        params: json!({ "refresh": mode == RefreshMode::Forced }),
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
/// A pooled answer missing fresh machine data gets a trailing
/// Machines row naming the stale/unreachable machines, so the
/// totals above never read as complete when they are not.
#[must_use]
pub fn usage_summary_rows(result: &UsageSummaryResult) -> Vec<Value> {
    let mut rows: Vec<Value> = result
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
        .collect();
    let stale = stale_machines(result);
    if !stale.is_empty() {
        let names: Vec<&str> = stale
            .iter()
            .map(|name| {
                if name.trim().is_empty() {
                    "unnamed machine"
                } else {
                    name
                }
            })
            .collect();
        rows.push(json!({
            "key": "__stale-machines",
            "provider": "Machines",
            "caption": format!(
                "Stale or unreachable: {} \u{2014} totals may be incomplete.",
                names.join(", ")
            ),
        }));
    }
    rows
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

    #[test]
    fn rail_call_matches_main_read_shape() {
        let call = rail_limits_call(&BTreeSet::from(["pi".to_string()]), RefreshMode::Cached);
        assert_eq!(call.method, "usage.limits");
        assert_eq!(call.params["cached"], true);
        assert_eq!(call.params["all_accounts"], true);
        assert_eq!(call.params["pooled"], true);
        assert_eq!(call.params["untracked_providers"][0], "pi");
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

    #[test]
    fn forced_reads_bypass_caches() {
        let rail = rail_limits_call(&BTreeSet::new(), RefreshMode::Forced);
        // cached=false serializes as absent, never true.
        assert_ne!(rail.params["cached"], true);
        assert_eq!(rail.params["refresh"], true);
        let accounts = accounts_list_call(RefreshMode::Forced);
        assert_eq!(accounts.method, "providers.accounts.list");
        assert_eq!(accounts.params["refresh"], true);
        let cached = accounts_list_call(RefreshMode::Cached);
        assert_eq!(cached.params["refresh"], false);
    }

    #[test]
    fn usage_summary_call_carries_offset_and_pooling() {
        let call = usage_summary_call(540);
        assert_eq!(call.method, "usage.summary");
        assert_eq!(call.params["pooled"], true);
        assert_eq!(call.params["api_equivalent"], true);
        assert_eq!(call.params["utc_offset_minutes"], 540);
        // A negative offset (west of UTC) passes through signed.
        assert_eq!(usage_summary_call(-300).params["utc_offset_minutes"], -300);
    }

    #[test]
    fn usage_summary_rows_name_stale_machines() {
        let summary: UsageSummaryResult = serde_json::from_value(json!({
            "rows": [{ "key": "claude", "provider": "claude", "turns": 3 }],
            "machines": [
                { "machine_id": "m1", "name": "laptop", "reachable": true },
                { "machine_id": "m2", "name": "desk", "reachable": true, "stale": true },
                { "machine_id": "m3", "name": "", "reachable": false }
            ]
        }))
        .unwrap();
        let rows = usage_summary_rows(&summary);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1]["key"], "__stale-machines");
        assert_eq!(rows[1]["provider"], "Machines");
        assert_eq!(
            rows[1]["caption"],
            "Stale or unreachable: desk, unnamed machine \u{2014} totals may be incomplete."
        );

        // All machines fresh: no Machines row, totals stand alone.
        let fresh: UsageSummaryResult = serde_json::from_value(json!({
            "rows": [{ "key": "claude", "provider": "claude", "turns": 3 }],
            "machines": [{ "machine_id": "m1", "name": "laptop", "reachable": true }]
        }))
        .unwrap();
        assert_eq!(usage_summary_rows(&fresh).len(), 1);
    }

    #[test]
    fn prefs_absent_file_keeps_defaults() {
        let mut ui = SettingsUi::default();
        ui.load_prefs(None);
        assert!(ui.prefs_loaded);
        assert!(!ui.privacy.enabled());
        assert_eq!(ui.icons.selected(), "anime");
    }

    #[test]
    fn prefs_readable_file_restores_mask_and_icon_set() {
        let mut ui = SettingsUi::default();
        ui.load_prefs(Some(r#"{"privacyMask":true,"iconSet":"kawaii"}"#));
        assert!(ui.prefs_loaded);
        assert!(ui.privacy.enabled());
        assert_eq!(ui.icons.selected(), "kawaii");
        // What was loaded is what persists back out.
        let saved: Value = serde_json::from_str(&ui.prefs_json()).expect("prefs json");
        assert_eq!(saved["privacyMask"], true);
        assert_eq!(saved["iconSet"], "kawaii");
    }

    #[test]
    fn prefs_padded_icon_set_restores_the_chosen_pack() {
        let mut ui = SettingsUi::default();
        ui.load_prefs(Some(r#"{"iconSet":" kawaii "}"#));
        assert_eq!(ui.icons.selected(), "kawaii");
    }

    #[test]
    fn prefs_unreadable_file_fails_closed_with_masking_on() {
        let mut ui = SettingsUi::default();
        ui.load_prefs(Some("{not json"));
        assert!(ui.prefs_loaded);
        assert!(ui.privacy.enabled());
    }

    #[test]
    fn prefs_missing_fields_and_unknown_icon_set_fall_back() {
        let mut ui = SettingsUi::default();
        ui.load_prefs(Some(r#"{"iconSet":"no-such-pack"}"#));
        assert!(!ui.privacy.enabled());
        // An unknown saved set resolves to a predownloaded one,
        // never a selection the picker cannot render.
        let rows = icon_pack_rows(&ui.icons);
        assert_eq!(rows.iter().filter(|r| r["selected"] == true).count(), 1);
    }

    #[test]
    fn prefs_wrong_shape_fails_closed_not_open() {
        // Present-but-wrong-shaped prefs are unreadable: reading
        // them as "mask absent" would unmask saved identities.
        for text in [
            "[]",
            "42",
            "\"masked\"",
            "null",
            r#"{"privacyMask":"true"}"#,
            r#"{"privacyMask":1}"#,
            r#"{"iconSet":3}"#,
        ] {
            let mut ui = SettingsUi::default();
            ui.load_prefs(Some(text));
            assert!(ui.privacy.enabled(), "{text}");
        }
        // An empty object is a readable file with defaults.
        let mut ui = SettingsUi::default();
        ui.load_prefs(Some("{}"));
        assert!(!ui.privacy.enabled());
    }

    #[test]
    fn rail_usage_rows_shape_null_tightest_and_untracked() {
        let result: UsageLimitsResult = serde_json::from_value(json!({
            "providers": [
                { "provider": "pi", "limits": [] },
                { "provider": "claude-code", "limits": [
                    { "name": "Weekly", "used_percent": 25.0,
                      "window_minutes": 10080, "resets_at": 1767225600 }
                ] },
                { "provider": "codex", "limits": [
                    { "name": "Weekly", "used_percent": 99.0 }
                ] }
            ],
            "refreshing": ["claude-code"]
        }))
        .unwrap();
        let rows = rail_usage_rows(&result, &BTreeSet::from(["codex".to_string()]));
        assert_eq!(rows.len(), 2, "untracked provider excluded");
        assert_eq!(rows[0]["provider"], "claude-code");
        assert_eq!(rows[0]["tightestRemaining"], 75.0);
        assert_eq!(rows[0]["refreshing"], true);
        assert_eq!(rows[0]["windows"][0]["name"], "Weekly");
        assert_eq!(rows[0]["windows"][0]["remainingPercent"], 75.0);
        assert_eq!(rows[0]["windows"][0]["windowMinutes"], 10080);
        // No windows: tightest is null, never a fabricated zero.
        assert_eq!(rows[1]["provider"], "pi");
        assert!(rows[1]["tightestRemaining"].is_null());
        assert_eq!(rows[1]["windows"].as_array().map(Vec::len), Some(0));
    }

    #[test]
    fn account_list_rows_mask_identity_when_mask_on() {
        let result: AccountsListResult = serde_json::from_value(json!({
            "accounts": [{
                "provider": { "kind": "claude-code", "instance": "default" },
                "name": "person@example.com",
                "identity": { "email": "person@example.com", "plan": "Max" },
                "status": "signed_in",
                "is_default": true,
                "can_sign_out": true
            }]
        }))
        .unwrap();
        let masked = account_list_rows(
            &result,
            PrivacyMask::from_saved(Some(true), PrefsReadability::Readable),
        );
        assert_eq!(masked.len(), 1);
        assert_eq!(masked[0]["kind"], "claude-code");
        assert_eq!(masked[0]["instance"], "default");
        assert_eq!(masked[0]["status"], "SignedIn");
        assert_eq!(masked[0]["isDefault"], true);
        assert_eq!(masked[0]["canSignOut"], true);
        assert_ne!(masked[0]["name"], "person@example.com");
        assert!(
            !masked[0]["detail"]
                .as_str()
                .unwrap_or_default()
                .contains("person@example.com"),
            "masked detail leaks the email: {}",
            masked[0]["detail"]
        );
        let plain = account_list_rows(&result, PrivacyMask::default());
        assert_eq!(plain[0]["name"], "person@example.com");
    }

    #[test]
    fn settings_search_and_icon_rows_empty_and_selected() {
        assert!(settings_search_rows("").is_empty());
        assert!(settings_search_rows("no-such-control-xyz").is_empty());
        let mut selection = IconSelection::default();
        selection.select("kawaii");
        let rows = icon_pack_rows(&selection);
        let selected: Vec<&Value> = rows.iter().filter(|r| r["selected"] == true).collect();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0]["id"], "kawaii");
        assert!(rows.iter().all(|r| r["installed"] == true));
    }
}

// ---- mounted surface ----
//
// Privacy masking and the icon selection are per-device client
// state, persisted to app storage like the sidebar UI state.
// Usage/accounts are daemon state read on open; the settings
// document itself is owned by the M5 page store.

use crate::shapes::{self, ContractValue};
use crate::{Koko, arg_str_opt};
use exact_data_seam::{Answer, DataError, Outcome, Store, Value as ExactValue};
use koko_client::link::LinkEvent;

/// App-storage file holding per-device settings UI state.
pub const SETTINGS_UI_STATE_PATH: &str = "app:/data/settings-ui.json";

/// All settings-panel state.
#[derive(Debug, Default)]
pub struct SettingsUi {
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
    /// The prefs read has been issued: a re-ask while it
    /// is in flight answers from memory instead of
    /// issuing a second read whose parse would reload
    /// the file over edits made since (as the sidebar
    /// state load).
    pub prefs_load_requested: bool,
    /// The mask was set before the prefs loaded: the
    /// live choice is newer than the file's and the
    /// load must not replace it (including a choice
    /// returned to the default, which a value merge
    /// could not tell from untouched).
    pub privacy_touched: bool,
    /// The icon set was picked before the prefs loaded,
    /// as `privacy_touched`.
    pub icons_touched: bool,
    /// A pre-load edit owes a persist once the load
    /// lands: writing before then would replace the
    /// file with the not-yet-loaded other field.
    pub prefs_persist_owed: bool,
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
        // Only the first parse loads: a second read
        // issued before the first landed would reload
        // the file over edits made since.
        if self.prefs_loaded {
            return;
        }
        // Absent file = defaults (mask off, Anime). A file that is
        // present but unreadable fails closed: masking on (#1130).
        // A field edited while the read was in flight is
        // newer than the file and stands either way.
        match text {
            None => {}
            Some(text) => match serde_json::from_str::<Value>(text) {
                // A present file that is not a prefs object, or
                // whose fields carry the wrong type, is unreadable
                // too: reading it as "mask absent" would fail open
                // and unmask identities the saved file hid.
                Ok(v)
                    if v.is_object()
                        && v.get("privacyMask").is_none_or(Value::is_boolean)
                        && v.get("iconSet").is_none_or(Value::is_string) =>
                {
                    if !self.privacy_touched {
                        self.privacy = PrivacyMask::from_saved(
                            v.get("privacyMask").and_then(Value::as_bool),
                            PrefsReadability::Readable,
                        );
                    }
                    if !self.icons_touched {
                        // A padded saved pack names the pack it
                        // pads; resolving it verbatim would fall
                        // back to the default set every restart.
                        let saved = v.get("iconSet").and_then(Value::as_str).map(str::trim);
                        self.icons = IconSelection::resolve(saved, BTreeSet::new());
                    }
                }
                _ => {
                    if !self.privacy_touched {
                        self.privacy = PrivacyMask::from_saved(None, PrefsReadability::Unreadable);
                    }
                }
            },
        }
        self.prefs_loaded = true;
    }

    /// The prefs read, issued once.
    fn load_prefs_request(&mut self) -> Answer {
        self.prefs_load_requested = true;
        Answer::Later(crate::host::storage_request(
            "fs.readFile",
            json!({ "path": SETTINGS_UI_STATE_PATH }),
        ))
    }

    fn persist_prefs(&mut self) -> Answer {
        if self.prefs_loaded {
            return Answer::Later(crate::host::storage_request(
                "fs.atomicWriteFile",
                json!({ "path": SETTINGS_UI_STATE_PATH, "text": self.prefs_json() }),
            ));
        }
        // Never write before the prefs load: the file
        // carries both fields, so writing the
        // not-yet-loaded one (mask off, Anime) over the
        // saved value loses it. The write stays owed
        // and flushes from the load's parse; an edit
        // before any ask issues the read itself.
        self.prefs_persist_owed = true;
        if self.prefs_load_requested {
            Answer::Now(shapes::Reply { ok: true }.to_value())
        } else {
            self.load_prefs_request()
        }
    }
}

impl Koko {
    /// Providers excluded from usage tracking, from the one
    /// settings document (M5 store).
    fn untracked_providers(&self) -> BTreeSet<String> {
        self.settings_page
            .store
            .as_ref()
            .map(|store| store.current().to_document().untracked_providers())
            .unwrap_or_default()
    }

    /// Panel reads: rail limits, usage summary,
    /// accounts. Cached-first limits; `refresh` re-reads live.
    fn settings_panel_open(&mut self, mode: RefreshMode) -> Vec<String> {
        if !self.link.is_live() {
            self.settings_panel.error = "Not connected to the daemon yet.".to_string();
            return Vec::new();
        }
        self.settings_panel.loading = true;
        self.settings_panel.error.clear();
        let untracked = self.untracked_providers();
        let offset = i32::try_from(self.utc_offset_min).unwrap_or(0);
        let calls = [
            rail_limits_call(&untracked, mode),
            usage_summary_call(offset),
            accounts_list_call(mode),
        ];
        // Each read tags its own slot by generation: a
        // refresh supersedes the open's still-in-flight
        // reads, whose answers must not repaint the
        // panel (or settle its loading) with older data.
        // Summary/accounts tag panel slots, not the
        // method names: the shell usage page's summary
        // (period buckets) and the settings page's
        // accounts list are different reads of the same
        // methods and must neither supersede nor paint
        // this panel. Limits share the usage page's
        // slot, as their answers already paint both.
        let tags = [
            methods::USAGE_LIMITS,
            "settings.panel.summary",
            "settings.panel.accounts",
        ];
        let mut frames = Vec::new();
        for (call, base) in calls.into_iter().zip(tags) {
            let tag = self.tagged_surface(base);
            let out = self.link.surface_call(&tag, call.method, call.params);
            frames.extend(out.send);
        }
        frames
    }

    /// Folds settings surface events; called from `fold` like the
    /// composer's. Returns nothing: reads are user-driven.
    pub(crate) fn fold_settings(&mut self, event: &LinkEvent) {
        match event {
            LinkEvent::Surface { tag, result } => {
                // The panel's reads and the usage page's
                // limits fetch tag by generation; a
                // superseded fetch drops here too instead
                // of repainting the panel (and settling
                // its loading) with older data. The
                // changed push folds as before. A tagged
                // `usage.summary` is the shell usage
                // page's period read, not the panel's:
                // only the panel slot (or a legacy
                // untagged tag) paints the summary.
                let Some(base) = self.surface_tag_current(tag) else {
                    return;
                };
                let untagged = tag == &base;
                let ui = &mut self.settings_panel;
                // An unreadable fetch answer settles like
                // its failure: loading clears, the error
                // shows, the cache stays. The changed
                // push is no fetch: an unreadable one
                // drops without settling the panel.
                let readable = match base.as_str() {
                    methods::USAGE_LIMITS => match UsageLimitsResult::deserialize(result) {
                        Ok(limits) => {
                            ui.limits = Some(limits);
                            true
                        }
                        Err(_) => false,
                    },
                    methods::USAGE_LIMITS_CHANGED => {
                        // Readable push folds and settles
                        // loading as before; unreadable
                        // drops with the panel untouched.
                        let Ok(limits) = UsageLimitsResult::deserialize(result) else {
                            return;
                        };
                        ui.limits = Some(limits);
                        true
                    }
                    "settings.panel.summary" => match UsageSummaryResult::deserialize(result) {
                        Ok(summary) => {
                            ui.summary = Some(summary);
                            true
                        }
                        Err(_) => false,
                    },
                    methods::USAGE_SUMMARY if untagged => {
                        match UsageSummaryResult::deserialize(result) {
                            Ok(summary) => {
                                ui.summary = Some(summary);
                                true
                            }
                            Err(_) => false,
                        }
                    }
                    "settings.panel.accounts" => match AccountsListResult::deserialize(result) {
                        Ok(accounts) => {
                            ui.accounts = Some(accounts);
                            true
                        }
                        Err(_) => false,
                    },
                    methods::ACCOUNTS_LIST if untagged => {
                        match AccountsListResult::deserialize(result) {
                            Ok(accounts) => {
                                ui.accounts = Some(accounts);
                                true
                            }
                            Err(_) => false,
                        }
                    }
                    _ => return,
                };
                if !readable {
                    ui.error = "Koko sent an answer this build could not read.".to_string();
                }
                ui.loading = false;
                self.announce();
            }
            LinkEvent::SurfaceFailed { tag, message } => {
                // Only failures from calls this surface issued; other
                // surfaces report on their own pages. A
                // superseded panel/usage-page fetch paints
                // no error over the panel either, and the
                // shell usage page's tagged summary failure
                // is its own.
                let Some(base) = self.surface_tag_current(tag) else {
                    return;
                };
                let panel_slot = matches!(
                    base.as_str(),
                    "settings.panel.summary" | "settings.panel.accounts" | methods::USAGE_LIMITS
                ) || (tag == &base
                    && matches!(
                        base.as_str(),
                        methods::USAGE_SUMMARY | methods::ACCOUNTS_LIST
                    ));
                if !panel_slot {
                    return;
                }
                let ui = &mut self.settings_panel;
                ui.error = message.clone();
                ui.loading = false;
                self.announce();
            }
            _ => {}
        }
    }

    /// Settings panel header state value.
    pub(crate) fn settings_panel_value(&self) -> ExactValue {
        let ui = &self.settings_panel;
        let store = self.settings_page.store.as_ref();
        shapes::SettingsPanelState {
            loaded: store.is_some(),
            loading: ui.loading,
            error: ui.error.clone(),
            privacy_mask: ui.privacy.enabled(),
            notifications: store.is_none_or(|store| store.current().notifications),
            dirty: false,
            saving: store.is_some_and(|store| store.write_in_flight()),
            icon_set: ui.icons.selected().to_string(),
        }
        .to_value()
    }

    /// Rail usage rows value (what is left, tightest first).
    pub(crate) fn rail_usage_value(&self) -> ExactValue {
        let ui = &self.settings_panel;
        let rows = match &ui.limits {
            None => Vec::new(),
            Some(limits) => rail_usage_rows(limits, &self.untracked_providers())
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
        let rows = match &self.settings_panel.summary {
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
        let ui = &self.settings_panel;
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
            settings_search_rows(&self.settings_panel.search)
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
            icon_pack_rows(&self.settings_panel.icons)
                .into_iter()
                .map(|row| {
                    shapes::IconPackRow {
                        preview_folder: koko_core::icons::icon_data_url(
                            row["id"].as_str().unwrap_or_default(),
                            koko_core::icons::IconKind::Folder,
                        ),
                        preview_file: koko_core::icons::icon_data_url(
                            row["id"].as_str().unwrap_or_default(),
                            koko_core::icons::IconKind::Code,
                        ),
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
                if !self.settings_panel.prefs_loaded && !self.settings_panel.prefs_load_requested {
                    return Ok(self.settings_panel.load_prefs_request());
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
                let frames = self.settings_panel_open(RefreshMode::Cached);
                self.send_frames(store, &frames);
                reply()
            }
            "settingsRefresh" => {
                let frames = self.settings_panel_open(RefreshMode::Forced);
                self.send_frames(store, &frames);
                reply()
            }
            "settingsPanelSearch" => {
                // A missing/non-string query keeps the live
                // one; an explicit "" still clears it.
                if let Some(query) = arg_str_opt(args, 0) {
                    self.settings_panel.search = query;
                }
                reply()
            }
            "setPrivacyMask" => {
                // A missing/non-bool arg names no mask state:
                // reading it as off would unmask identities
                // and persist the unmasking.
                let Some(ExactValue::Bool(next)) = args.first() else {
                    return reply();
                };
                if self.settings_panel.privacy.set(if *next {
                    MaskState::Masked
                } else {
                    MaskState::Unmasked
                }) {
                    self.settings_panel.privacy_touched = true;
                    return Ok(self.settings_panel.persist_prefs());
                }
                reply()
            }
            "pickIconPack" => {
                // An unknown/blank pack id resolves to the
                // default set; picking it would reset (and
                // persist) over the chosen pack.
                let Some(id) =
                    arg_str_opt(args, 0).filter(|id| self.settings_panel.icons.can_draw(id))
                else {
                    return reply();
                };
                self.settings_panel.icons.select(&id);
                self.settings_panel.icons_touched = true;
                Ok(self.settings_panel.persist_prefs())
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
            "settingsPanel" | "setPrivacyMask" | "pickIconPack" => {
                if !self.settings_panel.prefs_loaded {
                    // The prefs read landed (issued by the
                    // panel ask or by a pre-load edit):
                    // merge it under any edits made while
                    // it was in flight, then flush the
                    // persist those edits owed. The write
                    // parses back here with the prefs
                    // loaded and answers below.
                    let text = crate::host::storage_response(outcome)
                        .ok()
                        .and_then(|result| {
                            result
                                .get("base64")
                                .and_then(|b| b.as_str())
                                .and_then(|b64| crate::base64_decode(b64).ok())
                                .and_then(|bytes| String::from_utf8(bytes).ok())
                        });
                    self.settings_panel.load_prefs(text.as_deref());
                    if self.settings_panel.prefs_persist_owed {
                        self.settings_panel.prefs_persist_owed = false;
                        return Ok(self.settings_panel.persist_prefs());
                    }
                }
                // Persist write landed (or storage absent;
                // in-memory stands), or a second read
                // parse after the load: nothing reloads.
                if source == "settingsPanel" {
                    Ok(Answer::Now(self.settings_panel_value()))
                } else {
                    Ok(Answer::Now(shapes::Reply { ok: true }.to_value()))
                }
            }
            _ => Err(DataError::UnknownSource(source.into())),
        }
    }
}
