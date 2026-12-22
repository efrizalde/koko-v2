//! Settings, usage, privacy, and icon-pack domain state (M6).
//!
//! Behavior ported from koko main `b482d8f` (v0.3.2), reimplemented:
//! - Settings search lands on the exact control (#893): a search index
//!   of sections and controls with keyword aliases; a hit names the
//!   tab, section, and control to land on (`settings/sections.ts`,
//!   `settings/anchor.ts` in main).
//! - Customized marker + restore-default (#886): a value differing
//!   from its default is customized; restoring writes the default
//!   (`settings/customized.ts`).
//! - Rail usage card around what is left (#1126): windows read as
//!   remaining percent, tightest first, with stale captions instead of
//!   silently presenting old values as fresh.
//! - Privacy masking (#1130): per-device, default off, display-only.
//!   Detection is best effort and says so: known key shapes, emails,
//!   named pairing codes, credentialed link parameters
//!   (`privacy/mask.ts`, `privacy/setting.ts`). Stored/sent/copied
//!   text is never touched.
//! - Icon sets/packs (#1087/#1100): six predownloaded sets ship in the
//!   app (Anime default); other catalogue styles are downloadable. A
//!   saved set that cannot draw reads as Anime, never blank glyphs
//!   (`icons/iconSets.ts`, `icons/iconPacks.ts`). Artwork itself is a
//!   packaging concern; this module owns selection state only.
//!
//! Daemon settings round-trip through `settings.get/update` with the
//! edited-from document as `base`; a rejected update keeps the local
//! draft and surfaces the daemon's reason (recovery, not data loss).

use std::collections::BTreeSet;

use koko_protocol::settings::{
    AccountStatus, AccountSummary, LimitsStale, ProviderLimits, SettingsDocument,
    SettingsUpdateParams, UsageLimitsResult, UsageRow, UsageSummaryResult,
};
use serde_json::Value;

mod icons;
mod privacy;

pub use icons::*;
pub use privacy::*;

// ---- settings search index (#893) ----

/// One searchable settings control: the exact landing target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsControl {
    /// Stable control id (landing target, survives title changes).
    pub id: &'static str,
    /// Tab the control lives on.
    pub tab: &'static str,
    /// Section id inside the tab.
    pub section: &'static str,
    /// Row title as shown.
    pub title: &'static str,
    /// Synonyms and former names/homes, space separated.
    pub keywords: &'static str,
}

const fn control(
    id: &'static str,
    tab: &'static str,
    section: &'static str,
    title: &'static str,
    keywords: &'static str,
) -> SettingsControl {
    SettingsControl {
        id,
        tab,
        section,
        title,
        keywords,
    }
}

/// Controls this milestone surfaces, plus the section-level entries a
/// search must still land correctly for. Adding/renaming a control in
/// the UI means updating its entry here in the same change; renamed
/// settings keep old words in `keywords` as aliases (main's rule).
pub const SETTINGS_CONTROLS: &[SettingsControl] = &[
    control(
        "general.default-provider",
        "general",
        "general-new-threads",
        "Default agent",
        "default provider agent new threads",
    ),
    control(
        "general.default-permission-mode",
        "general",
        "general-new-threads",
        "Default permissions",
        "permission mode approval full access",
    ),
    control(
        "general.generate-titles",
        "general",
        "general-threads",
        "Generate thread titles",
        "titles names rename",
    ),
    control(
        "general.notifications",
        "notifications",
        "agent-activity",
        "Agent notifications",
        "notify finishes fails input alerts badge",
    ),
    control(
        "appearance.theme",
        "appearance",
        "theme",
        "Theme",
        "light dark system color scheme",
    ),
    control(
        "appearance.icons",
        "appearance",
        "icons",
        "Icons",
        "icon set anime kawaii kubai current line clay glyphs pack download",
    ),
    control(
        "appearance.privacy-mask",
        "appearance",
        "privacy",
        "Mask sensitive details",
        "privacy mask hide secrets keys tokens emails pairing code share screen record",
    ),
    control(
        "appearance.message-column-width",
        "appearance",
        "transcript",
        "Message column width",
        "column width wide reading measure slider",
    ),
    control(
        "keyboard.shortcuts",
        "keyboard",
        "keyboard-shortcuts",
        "Shortcuts",
        "keyboard shortcuts keybindings hotkeys record rebind chord",
    ),
    control(
        "accounts.list",
        "accounts",
        "accounts",
        "Accounts",
        "accounts providers sign in login identity plan default account",
    ),
    control(
        "usage.untracked-providers",
        "accounts",
        "usage",
        "Usage tracking",
        "usage limits untracked providers exclude quota",
    ),
    control(
        "usage.quota-sources",
        "accounts",
        "usage",
        "Quota sources",
        "quota source http bearer limits custom",
    ),
    control(
        "about.reset",
        "about",
        "about-app",
        "Reset Koko",
        "reset fresh install factory erase",
    ),
];

/// Fold text for search: lowercase, collapse whitespace. (Main also
/// folds diacritics; that needs a table this slice does not carry yet.)
fn fold(text: &str) -> String {
    text.to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Search settings controls. Every query word must match the title or
/// keywords (prefix match per word, so "priv" finds Privacy); title
/// matches rank above keyword-only matches. An empty query returns no
/// hits: search results are not a browse list.
#[must_use]
pub fn search_settings(query: &str) -> Vec<&'static SettingsControl> {
    let query = fold(query);
    if query.is_empty() {
        return Vec::new();
    }
    let words: Vec<&str> = query.split(' ').collect();
    let mut scored: Vec<(u8, usize, &SettingsControl)> = Vec::new();
    for (index, entry) in SETTINGS_CONTROLS.iter().enumerate() {
        let title = fold(entry.title);
        let haystack = format!("{title} {}", fold(entry.keywords));
        let hay_words: Vec<&str> = haystack.split(' ').collect();
        if !words
            .iter()
            .all(|w| hay_words.iter().any(|h| h.starts_with(w)))
        {
            continue;
        }
        let title_hits = words
            .iter()
            .filter(|w| title.split(' ').any(|h| h.starts_with(*w)))
            .count();
        let rank = u8::from(title_hits != words.len());
        scored.push((rank, index, entry));
    }
    scored.sort_by_key(|(rank, index, _)| (*rank, *index));
    scored.into_iter().map(|(_, _, entry)| entry).collect()
}

// ---- customized marker + restore-default (#886) ----

/// Whether a value differs from its default (plain data only:
/// primitives, arrays, records). Object key order does not count;
/// `1` vs `1.0` does not count (JSON numbers compare by value).
#[must_use]
pub fn is_customized(value: &Value, fallback: &Value) -> bool {
    match (value, fallback) {
        (Value::Array(a), Value::Array(b)) => {
            a.len() != b.len() || a.iter().zip(b).any(|(x, y)| is_customized(x, y))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() != b.len()
                || a.iter()
                    .any(|(k, v)| b.get(k).is_none_or(|f| is_customized(v, f)))
        }
        (Value::Number(a), Value::Number(b)) => !numbers_equal(a, b),
        _ => value != fallback,
    }
}

/// JSON numbers compare by value (`1` == `1.0`), but integers
/// past f64's exact range still compare exactly: two distinct
/// large counts must not read as the same value.
fn numbers_equal(a: &serde_json::Number, b: &serde_json::Number) -> bool {
    if let (Some(x), Some(y)) = (a.as_i64(), b.as_i64()) {
        return x == y;
    }
    if let (Some(x), Some(y)) = (a.as_u64(), b.as_u64()) {
        return x == y;
    }
    // One side is a float. Comparing through f64 would round
    // a large integer to the float beside it (2^53+1 reads as
    // 2^53, u64::MAX as 2^64), so an integer only equals a
    // float that names it exactly.
    match (a.is_f64(), b.is_f64()) {
        (true, false) => a.as_f64().is_some_and(|f| integer_equals_float(b, f)),
        (false, true) => b.as_f64().is_some_and(|f| integer_equals_float(a, f)),
        _ => a.as_f64() == b.as_f64(),
    }
}

/// Whether the integer `n` is exactly the float `f`: `f` must
/// be integral and inside the integer's range, so the
/// conversion back cannot round or saturate.
#[allow(
    clippy::cast_sign_loss,
    clippy::cast_possible_truncation,
    reason = "range and integrality checked above, conversion is exact"
)]
fn integer_equals_float(n: &serde_json::Number, f: f64) -> bool {
    if !f.is_finite() || f.fract() != 0.0 {
        return false;
    }
    if let Some(u) = n.as_u64() {
        // 2^64 is the first float past u64::MAX.
        return (0.0..18_446_744_073_709_551_616.0).contains(&f) && f as u64 == u;
    }
    if let Some(i) = n.as_i64() {
        // -2^63 is representable; 2^63 is past i64::MAX.
        return (-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&f)
            && f as i64 == i;
    }
    false
}

/// One settings row's value state: current, default, and whether the
/// customized marker + restore action show.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingValue {
    /// Dotted path in the settings document.
    pub path: String,
    /// Current value (`None` = absent from the document).
    pub value: Option<Value>,
    /// Default value restore writes.
    pub default: Value,
}

impl SettingValue {
    /// Whether the customized marker shows. Absent reads as default
    /// unless the default itself is non-null data the daemon omits
    /// only when customized away — absent is the daemon's default
    /// encoding, so it never shows the marker.
    #[must_use]
    pub fn customized(&self) -> bool {
        self.value
            .as_ref()
            .is_some_and(|v| is_customized(v, &self.default))
    }
}

// ---- settings document state ----

/// Load/edit state for the daemon settings document.
///
/// `base` is the document as last read from (or confirmed by) the
/// daemon; `draft` is what the UI edits. An update sends both, so
/// fields another machine changed meanwhile survive. A rejected
/// update keeps the draft and records the reason; the next successful
/// read rebases only when there is no unsaved draft.
#[derive(Debug, Clone, Default)]
pub struct SettingsState {
    base: Option<SettingsDocument>,
    draft: Option<SettingsDocument>,
    /// Why the last update was rejected, in the daemon's words.
    pub last_error: Option<String>,
    /// An update is in flight.
    pub saving: bool,
}

impl SettingsState {
    /// Fold a `settings.get` (or confirmed update) result in. With an
    /// unsaved draft, only `base` moves: the draft is the user's work.
    pub fn loaded(&mut self, document: SettingsDocument) {
        let dirty = self.is_dirty();
        self.base = Some(document.clone());
        if !dirty {
            self.draft = Some(document);
        }
        self.saving = false;
    }

    /// The document the UI should render.
    #[must_use]
    pub fn draft(&self) -> Option<&SettingsDocument> {
        self.draft.as_ref()
    }

    /// Whether the draft differs from the last daemon-confirmed base.
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        match (&self.base, &self.draft) {
            (Some(base), Some(draft)) => base != draft,
            (None, Some(_)) => true,
            _ => false,
        }
    }

    /// Edit one dotted path in the draft. No-op before first load:
    /// editing a document we have not read would clobber it on save.
    pub fn set(&mut self, path: &str, value: Value) {
        if let Some(draft) = &mut self.draft {
            draft.set_path(path, value);
        }
    }

    /// Restore one path to its default in the draft (#886).
    pub fn restore_default(&mut self, path: &str, default: Value) {
        self.set(path, default);
    }

    /// Row state for one path against its default.
    #[must_use]
    pub fn value_state(&self, path: &str, default: Value) -> SettingValue {
        SettingValue {
            path: path.to_string(),
            value: self.draft.as_ref().and_then(|d| d.get_path(path).cloned()),
            default,
        }
    }

    /// Params for `settings.update`, or `None` when there is nothing
    /// to save. Marks the state saving; the caller reports the outcome
    /// through [`Self::loaded`] or [`Self::rejected`].
    pub fn begin_save(&mut self) -> Option<SettingsUpdateParams> {
        if !self.is_dirty() || self.saving {
            return None;
        }
        self.saving = true;
        self.last_error = None;
        Some(SettingsUpdateParams {
            settings: self.draft.clone()?,
            base: self.base.clone(),
        })
    }

    /// The daemon rejected the update: keep the draft, keep the reason.
    pub fn rejected(&mut self, reason: String) {
        self.saving = false;
        self.last_error = Some(reason);
    }

    /// Discard the draft back to the daemon-confirmed document.
    pub fn discard(&mut self) {
        self.draft = self.base.clone();
        self.last_error = None;
    }
}

// ---- usage projection: rail card around what is left (#1126) ----

/// Provider display name for a kind; unknown kinds show trimmed.
/// Kinds compare trimmed + lowercased, like the composer's label:
/// a padded/cased wire kind must not fall through to raw text.
#[must_use]
pub fn provider_label(kind: &str) -> &str {
    let kind = kind.trim();
    // Case-insensitive compare without allocating: the known
    // kinds are short ASCII words.
    let known = [
        ("claude-code", "Claude Code"),
        ("codex", "Codex"),
        ("opencode", "OpenCode"),
        ("pi", "Pi"),
        ("omp", "OMP"),
        ("cursor", "Cursor"),
        ("antigravity", "Antigravity"),
        ("grok-build", "Grok Build"),
        ("acp", "ACP agent"),
    ];
    known
        .iter()
        .find(|(word, _)| kind.eq_ignore_ascii_case(word))
        .map_or(kind, |(_, label)| label)
}

/// Caption for stale limit values; `None` shows no caption (fresh, or
/// a stale reason this client does not know — main's rule).
#[must_use]
pub fn stale_caption(stale: Option<LimitsStale>) -> Option<&'static str> {
    match stale {
        Some(LimitsStale::LoginRefresh) => Some("Sign-in refresh due; next session renews it"),
        Some(LimitsStale::Throttled) => Some("Usage reads are throttled"),
        Some(LimitsStale::Unavailable) => Some("Couldn't refresh usage"),
        Some(LimitsStale::SignedOut) => Some("Signed out"),
        Some(LimitsStale::FromLastRun) => Some("From the last run; not refreshed yet"),
        Some(LimitsStale::Unknown) | None => None,
    }
}

/// One limit window as the rail card reads it: what is left first.
#[derive(Debug, Clone, PartialEq)]
pub struct RailWindow {
    /// Window name as the provider reports it.
    pub name: String,
    /// Percent left, clamped to 0–100.
    pub remaining_percent: f64,
    /// Window length in minutes, when known.
    pub window_minutes: Option<u64>,
    /// Reset time (unix seconds), when known.
    pub resets_at: Option<i64>,
    /// The window's budget is spent.
    pub exhausted: bool,
}

/// One provider/account entry on the rail usage card.
#[derive(Debug, Clone, PartialEq)]
pub struct RailUsageEntry {
    /// Provider kind.
    pub provider: String,
    /// Display label (provider name, plus plan when reported).
    pub label: String,
    /// Account instance, on per-account entries.
    pub instance: Option<String>,
    /// Windows, tightest (least left) first.
    pub windows: Vec<RailWindow>,
    /// Least remaining percent across windows; `None` with no windows.
    pub tightest_remaining: Option<f64>,
    /// Stale caption, when values are not fresh.
    pub caption: Option<&'static str>,
    /// A live read for this provider is in flight.
    pub refreshing: bool,
    /// Banked reset credits available (0 = none reported).
    pub reset_credits: u32,
    /// A credit can be redeemed from here.
    pub reset_redeemable: bool,
}

/// Whether a live usage read for a provider is in flight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RefreshState {
    Refreshing,
    Idle,
}

fn rail_entry(entry: &ProviderLimits, refresh: RefreshState) -> RailUsageEntry {
    let mut windows: Vec<RailWindow> = entry
        .limits
        .iter()
        // A NaN used percent is unmeasured, not a remaining
        // percent: the window drops so the entry can read
        // unknown (sorts last) instead of carrying NaN into
        // the tightest-remaining sort and the JSON projection.
        .filter(|limit| !limit.used_percent.is_nan())
        .map(|limit| {
            let remaining = (100.0 - limit.used_percent).clamp(0.0, 100.0);
            RailWindow {
                name: limit.name.clone(),
                remaining_percent: remaining,
                window_minutes: limit.window_minutes,
                resets_at: limit.resets_at,
                exhausted: remaining <= 0.0,
            }
        })
        .collect();
    // Equal remaining percents tie-break by window identity
    // so a daemon that reorders its windows between reads
    // cannot flip the card's rows back and forth.
    windows.sort_by(|a, b| {
        a.remaining_percent
            .total_cmp(&b.remaining_percent)
            .then_with(|| a.name.trim().cmp(b.name.trim()))
            .then_with(|| a.window_minutes.cmp(&b.window_minutes))
            .then_with(|| a.resets_at.cmp(&b.resets_at))
    });
    // A blank/padded plan is no plan: it must not leave a
    // dangling separator (or its padding) in the label.
    let label = match entry.plan.as_deref().map(str::trim) {
        Some(plan) if !plan.is_empty() => {
            format!("{} · {plan}", provider_label(&entry.provider))
        }
        _ => provider_label(&entry.provider).to_string(),
    };
    RailUsageEntry {
        provider: entry.provider.clone(),
        label,
        instance: entry.instance.clone(),
        tightest_remaining: windows.first().map(|w| w.remaining_percent),
        windows,
        caption: stale_caption(entry.stale),
        refreshing: refresh == RefreshState::Refreshing,
        reset_credits: entry.reset_credits.map_or(0, |c| c.available),
        reset_redeemable: entry.reset_credits.is_some_and(|c| c.redeemable),
    }
}

/// Project a `usage.limits` result for the rail card: per-account
/// entries when the daemon sent them, else per-provider; entries with
/// the least left first; untracked providers excluded. Entries with
/// no windows sort last (unknown is not zero).
#[must_use]
pub fn rail_usage(result: &UsageLimitsResult, untracked: &BTreeSet<String>) -> Vec<RailUsageEntry> {
    // Provider kinds compare trimmed + lowercased on both
    // sides: a padded wire kind still matches its untracked /
    // refreshing entry instead of leaking onto the rail.
    fn listed<'a>(words: impl IntoIterator<Item = &'a String>, provider: &str) -> bool {
        words
            .into_iter()
            .any(|word| word.trim().eq_ignore_ascii_case(provider.trim()))
    }
    let source = if result.accounts.is_empty() {
        &result.providers
    } else {
        &result.accounts
    };
    let mut entries: Vec<RailUsageEntry> = source
        .iter()
        .filter(|entry| !listed(untracked, &entry.provider))
        .map(|entry| {
            rail_entry(
                entry,
                if listed(&result.refreshing, &entry.provider) {
                    RefreshState::Refreshing
                } else {
                    RefreshState::Idle
                },
            )
        })
        .collect();
    // Equal tightest percents tie-break by entry identity,
    // like the no-windows case always did: daemon order
    // alone would flip tied entries between reads.
    entries.sort_by(|a, b| {
        let tightest = match (a.tightest_remaining, b.tightest_remaining) {
            (Some(x), Some(y)) => x.total_cmp(&y),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        };
        tightest
            .then_with(|| a.label.cmp(&b.label))
            .then_with(|| a.provider.trim().cmp(b.provider.trim()))
            .then_with(|| {
                a.instance
                    .as_deref()
                    .map(str::trim)
                    .cmp(&b.instance.as_deref().map(str::trim))
            })
    });
    entries
}

/// Honest one-line summary of a usage row: unmeasured turns and
/// unpriced/estimated cost are named, never folded into zero.
#[must_use]
pub fn usage_row_caption(row: &UsageRow) -> String {
    let mut parts = vec![format!(
        "{} {}",
        row.turns,
        if row.turns == 1 { "turn" } else { "turns" }
    )];
    if row.unmeasured_turns > 0 {
        parts.push(format!("{} unmeasured", row.unmeasured_turns));
    }
    // A non-finite cost is unmeasured, not "$NaN"; a negative
    // one is a credit ("-$1.50", never "$-1.50").
    if row.cost_usd.is_finite() && (row.cost_usd != 0.0 || !row.unpriced) {
        // Sign follows the rounded amount: a sub-cent
        // credit (or -0.0) rounds to zero and must not
        // print "-$0.00"/"$-0.00".
        let magnitude = format!("{:.2}", row.cost_usd.abs());
        let mut cost = if row.cost_usd < 0.0 && magnitude != "0.00" {
            format!("-${magnitude}")
        } else {
            format!("${magnitude}")
        };
        if row.cost_estimated {
            cost.push_str(" est.");
        }
        parts.push(cost);
    }
    if row.unpriced {
        parts.push("some usage unpriced".to_string());
    }
    parts.join(" · ")
}

/// Whether a pooled summary is missing fresh machine data, and which
/// machines are stale (named, never silently dropped).
#[must_use]
pub fn stale_machines(result: &UsageSummaryResult) -> Vec<&str> {
    // One machine named twice (any padding) is named once.
    // A blank name stays as one "" entry: the caption layer
    // renders it "unnamed machine", and a stale machine is
    // never silently dropped from the warning.
    let mut out: Vec<&str> = Vec::new();
    for machine in result.machines.iter().filter(|m| m.stale || !m.reachable) {
        let name = machine.name.trim();
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

// ---- accounts projection ----

/// One account row for Settings/rail: identity masked on request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountRow {
    /// Provider kind.
    pub kind: String,
    /// Instance name.
    pub instance: String,
    /// Display name (masked when it is itself an email/secret shape).
    pub name: String,
    /// Detail line: email (masked when privacy masking is on) or plan.
    pub detail: String,
    /// Sign-in state.
    pub status: AccountStatus,
    /// New threads default to this account.
    pub is_default: bool,
    /// Sign-out is available.
    pub can_sign_out: bool,
}

/// Project account summaries to rows, applying privacy masking to the
/// identity detail. Default account first within each provider kind.
#[must_use]
pub fn account_rows(accounts: &[AccountSummary], mask: PrivacyMask) -> Vec<AccountRow> {
    let mut rows: Vec<AccountRow> = accounts
        .iter()
        .map(|account| {
            let identity = account.identity.as_ref();
            // Padding is not identity: a padded email that
            // is the account name still repeats it, and a
            // blank email/plan must not shadow the plan
            // beside it. Rows carry canonical spellings.
            let detail = identity
                .and_then(|i| i.email.as_deref())
                .map(str::trim)
                .filter(|email| !email.is_empty() && *email != account.name.trim())
                .or_else(|| {
                    identity
                        .and_then(|i| i.plan.as_deref())
                        .map(str::trim)
                        .filter(|plan| !plan.is_empty())
                })
                .unwrap_or_default();
            AccountRow {
                kind: account.provider.kind.trim().to_string(),
                instance: account.provider.instance.trim().to_string(),
                name: mask.display(account.name.trim()),
                detail: mask.display(detail),
                status: account.status,
                is_default: account.is_default,
                can_sign_out: account.can_sign_out,
            }
        })
        .collect();
    rows.sort_by(|a, b| {
        a.kind
            .cmp(&b.kind)
            .then(b.is_default.cmp(&a.is_default))
            .then(a.name.cmp(&b.name))
            // Instance is the identity left when names tie:
            // rows must not flip with daemon order.
            .then(a.instance.cmp(&b.instance))
            .then(a.detail.cmp(&b.detail))
    });
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use koko_protocol::composer::UsageLimit;
    use serde_json::json;

    #[test]
    fn search_lands_on_exact_control() {
        let hits = search_settings("mask secrets");
        assert_eq!(hits[0].id, "appearance.privacy-mask");
        assert_eq!(hits[0].section, "privacy");
        assert_eq!(search_settings("icon pack")[0].id, "appearance.icons");
        assert_eq!(search_settings("priv")[0].id, "appearance.privacy-mask");
        assert_eq!(search_settings("").len(), 0);
        assert_eq!(search_settings("nonexistentthing").len(), 0);
    }

    #[test]
    fn stale_machines_names_stale_and_unreachable_only() {
        let result: UsageSummaryResult = serde_json::from_value(json!({
            "machines": [
                { "machine_id": "m1", "name": "laptop", "reachable": true },
                { "machine_id": "m2", "name": "desk", "reachable": true, "stale": true },
                { "machine_id": "m3", "name": "attic", "reachable": false }
            ]
        }))
        .unwrap();
        assert_eq!(stale_machines(&result), ["desk", "attic"]);
        assert_eq!(
            stale_machines(&UsageSummaryResult::default()),
            [] as [&str; 0]
        );
        // A machine listed twice (any padding) is named
        // once; a blank name stays as one "" entry for the
        // caption layer's "unnamed machine".
        let dup: UsageSummaryResult = serde_json::from_value(json!({
            "machines": [
                { "machine_id": "m2", "name": " desk ", "reachable": true, "stale": true },
                { "machine_id": "m2b", "name": "desk", "reachable": false },
                { "machine_id": "m4", "name": "  ", "reachable": false }
            ]
        }))
        .unwrap();
        assert_eq!(stale_machines(&dup), ["desk", ""]);
    }

    #[test]
    fn customized_ignores_key_order_and_number_form() {
        assert!(!is_customized(
            &json!({"a": 1, "b": [2]}),
            &json!({"b": [2.0], "a": 1})
        ));
        assert!(is_customized(&json!({"a": 2}), &json!({"a": 1})));
        assert!(is_customized(&json!([1, 2]), &json!([1])));
        assert!(!is_customized(&json!("x"), &json!("x")));
    }

    #[test]
    fn customized_large_integers_compare_exactly() {
        // Past 2^53, neighbouring integers share one f64; they
        // must still count as different values.
        let a = json!(9_007_199_254_740_993_u64);
        let b = json!(9_007_199_254_740_992_u64);
        assert!(is_customized(&a, &b));
        assert!(!is_customized(&a, &a.clone()));
        assert!(is_customized(&json!(u64::MAX), &json!(-1)));
        assert!(!is_customized(&json!(-5), &json!(-5.0)));
        assert!(is_customized(&json!(-5), &json!(5)));
    }

    #[test]
    fn customized_integer_against_float_compares_exactly() {
        // An integer past f64's exact range must not read as
        // equal to the float it rounds to: the float spelling
        // is a different number, so the value is customized.
        assert!(is_customized(
            &json!(9_007_199_254_740_993_u64),
            &json!(9_007_199_254_740_992.0_f64)
        ));
        assert!(is_customized(
            &json!(-9_007_199_254_740_993_i64),
            &json!(-9_007_199_254_740_992.0_f64)
        ));
        // u64::MAX rounds up to 2^64 as f64; that float is
        // still not u64::MAX.
        assert!(is_customized(
            &json!(u64::MAX),
            &json!(18_446_744_073_709_551_616.0_f64)
        ));
        // Exactly representable integers still match their
        // float spelling, in both argument orders.
        assert!(!is_customized(
            &json!(9_007_199_254_740_992_u64),
            &json!(9_007_199_254_740_992.0_f64)
        ));
        assert!(!is_customized(&json!(2.0), &json!(2)));
        assert!(!is_customized(&json!(-0.0), &json!(0)));
        assert!(is_customized(&json!(1.5), &json!(1)));
        assert!(is_customized(&json!(1), &json!(1.5)));
    }

    #[test]
    fn settings_round_trip_and_rejection_recovery() {
        let mut state = SettingsState::default();
        state.set("notifications", json!(false)); // before load: no-op
        assert!(state.begin_save().is_none());
        state.loaded(SettingsDocument::from_value(
            json!({"notifications": true, "future": 1}),
        ));
        assert!(!state.is_dirty());
        state.set("notifications", json!(false));
        assert!(state.value_state("notifications", json!(true)).customized());
        let params = state.begin_save().expect("dirty");
        assert_eq!(params.settings.bool_at("notifications"), Some(false));
        assert_eq!(
            params.base.expect("base").bool_at("notifications"),
            Some(true)
        );
        assert!(state.begin_save().is_none(), "one save in flight");
        state.rejected("daemon said no".to_string());
        assert_eq!(state.last_error.as_deref(), Some("daemon said no"));
        assert!(state.is_dirty(), "draft survives rejection");
        // A fresh read rebases base but keeps the unsaved draft.
        state.loaded(SettingsDocument::from_value(
            json!({"notifications": true, "future": 2}),
        ));
        assert_eq!(
            state.draft().expect("draft").bool_at("notifications"),
            Some(false)
        );
        state.restore_default("notifications", json!(true));
        assert!(!state.value_state("notifications", json!(true)).customized());
        state.discard();
        assert!(!state.is_dirty());
    }

    #[test]
    fn privacy_masking_covers_known_shapes_only() {
        let text = "mail a@example.com key sk-ant-abcdefgh12345678 \
                    pairing code 123 456 link https://x.test/?token=abc123def \
                    TOKEN=supersecretvalue ordinary 123456 stays";
        let masked = mask_sensitive_text(text);
        assert!(!masked.contains("a@example.com"), "{masked}");
        assert!(!masked.contains("sk-ant-"), "{masked}");
        assert!(!masked.contains("123 456"), "{masked}");
        assert!(!masked.contains("abc123def"), "{masked}");
        assert!(!masked.contains("supersecretvalue"), "{masked}");
        assert!(masked.contains("ordinary 123456 stays"), "{masked}");
        assert_eq!(mask_sensitive_text("plain label"), "plain label");
        // Unreadable prefs fail closed; absent prefs default off.
        assert!(PrivacyMask::from_saved(None, PrefsReadability::Unreadable).enabled());
        assert!(!PrivacyMask::from_saved(None, PrefsReadability::Readable).enabled());
        assert!(!PrivacyMask::default().enabled());
    }

    #[test]
    fn icon_selection_falls_back_never_blank() {
        let mut selection = IconSelection::resolve(Some("deleted-pack"), BTreeSet::new());
        assert_eq!(selection.selected(), "anime");
        assert_eq!(selection.select("kawaii"), "kawaii");
        assert_eq!(selection.select("bauhaus"), "anime", "not installed yet");
        selection.mark_installed("bauhaus");
        assert_eq!(selection.select("bauhaus"), "bauhaus");
        selection.mark_deleted("bauhaus");
        assert_eq!(selection.selected(), "anime");
        assert_eq!(PREDOWNLOADED_PACKS.len(), 6);
    }

    #[test]
    fn icon_selection_resolve_and_delete_edges() {
        // A saved downloadable pack resolves when installed.
        let installed = BTreeSet::from(["bauhaus".to_string()]);
        let selection = IconSelection::resolve(Some("bauhaus"), installed);
        assert_eq!(selection.selected(), "bauhaus");
        assert!(selection.can_draw("bauhaus"));
        assert!(selection.can_draw("line"), "predownloaded always draws");
        assert!(!selection.can_draw("nope"));
        // No saved value and an empty saved value both read default.
        assert_eq!(
            IconSelection::resolve(None, BTreeSet::new()).selected(),
            "anime"
        );
        assert_eq!(
            IconSelection::resolve(Some(""), BTreeSet::new()).selected(),
            "anime"
        );
        // Deleting a non-active pack keeps the selection; deleting a
        // predownloaded id cannot blank it either (not deletable).
        let mut selection = IconSelection::resolve(Some("line"), BTreeSet::new());
        selection.mark_deleted("bauhaus");
        assert_eq!(selection.selected(), "line");
        selection.mark_deleted("line");
        assert_eq!(selection.selected(), "line");
        assert_eq!(selection.installed().len(), 0);
    }

    fn limits(provider: &str, used: f64) -> ProviderLimits {
        ProviderLimits {
            provider: provider.to_string(),
            limits: vec![UsageLimit {
                name: "Weekly".to_string(),
                used_percent: used,
                window_minutes: Some(10_080),
                resets_at: Some(1_767_225_600),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn rail_usage_reads_what_is_left_tightest_first() {
        let mut signed_out = limits("codex", 100.0);
        signed_out.stale = Some(LimitsStale::SignedOut);
        let result = UsageLimitsResult {
            providers: vec![limits("claude-code", 25.0), signed_out, limits("pi", 10.0)],
            refreshing: vec!["claude-code".to_string()],
            ..Default::default()
        };
        let entries = rail_usage(&result, &BTreeSet::from(["pi".to_string()]));
        assert_eq!(entries.len(), 2, "untracked excluded");
        assert_eq!(entries[0].provider, "codex");
        assert_eq!(entries[0].tightest_remaining, Some(0.0));
        assert!(entries[0].windows[0].exhausted);
        assert_eq!(entries[0].caption, Some("Signed out"));
        assert_eq!(entries[1].tightest_remaining, Some(75.0));
        assert!(entries[1].refreshing);
        assert_eq!(entries[1].label, "Claude Code");
    }

    #[test]
    fn rail_usage_ties_order_by_identity_not_daemon_order() {
        // Tied tightest percents (and tied windows inside an
        // entry) must read the same whichever order the
        // daemon listed them in, or the card flips rows
        // between reads.
        let window = |name: &str, minutes: u64| UsageLimit {
            name: name.to_string(),
            used_percent: 50.0,
            window_minutes: Some(minutes),
            resets_at: None,
        };
        let mut codex = limits("codex", 50.0);
        codex.limits = vec![window("Weekly", 10_080), window("Session", 300)];
        let mut claude = limits("claude-code", 50.0);
        claude.limits = vec![window("Session", 300), window("Weekly", 10_080)];
        let forward = rail_usage(
            &UsageLimitsResult {
                providers: vec![codex.clone(), claude.clone()],
                ..Default::default()
            },
            &BTreeSet::new(),
        );
        let reversed = rail_usage(
            &UsageLimitsResult {
                providers: vec![claude, codex],
                ..Default::default()
            },
            &BTreeSet::new(),
        );
        assert_eq!(forward, reversed);
        assert_eq!(forward[0].label, "Claude Code");
        assert_eq!(forward[0].windows[0].name, "Session");
        assert_eq!(forward[1].windows[0].name, "Session");
    }

    #[test]
    fn usage_caption_names_unknowns() {
        let row = UsageRow {
            key: "codex".to_string(),
            turns: 5,
            unmeasured_turns: 2,
            cost_usd: 1.5,
            cost_estimated: true,
            unpriced: true,
            ..Default::default()
        };
        assert_eq!(
            usage_row_caption(&row),
            "5 turns · 2 unmeasured · $1.50 est. · some usage unpriced"
        );
    }

    #[test]
    fn account_rows_mask_identity_when_asked() {
        let accounts: Vec<AccountSummary> = serde_json::from_value(json!([
            {"provider": {"kind": "codex", "instance": "work"}, "name": "Work",
             "status": "signed_in", "is_default": false,
             "identity": {"email": "a@example.com", "plan": "Pro"}},
            {"provider": {"kind": "codex", "instance": "b@example.com"}, "name": "b@example.com",
             "status": "signed_in", "is_default": true, "identity": {"plan": "Plus"}}
        ]))
        .expect("accounts");
        let mut mask = PrivacyMask::default();
        assert_eq!(account_rows(&accounts, mask)[1].detail, "a@example.com");
        mask.set(MaskState::Masked);
        let rows = account_rows(&accounts, mask);
        assert!(rows[0].is_default, "default first within kind");
        assert_eq!(rows[1].detail, MASK);
        assert!(rows.iter().all(|row| !row.name.contains('@')), "{rows:?}");
        assert_eq!(mask.display_secret("123 456"), MASK);
        assert_eq!(mask.display_secret(""), "");
        assert_eq!(PrivacyMask::default().display_secret("123 456"), "123 456");
    }

    #[test]
    fn account_rows_fold_padded_and_blank_identity() {
        let accounts: Vec<AccountSummary> = serde_json::from_value(json!([
            {"provider": {"kind": " codex ", "instance": " work "}, "name": " a@example.com ",
             "status": "signed_in", "is_default": true,
             "identity": {"email": "a@example.com", "plan": " Pro "}},
            {"provider": {"kind": "pi", "instance": "home"}, "name": " Home ",
             "status": "signed_in", "is_default": false,
             "identity": {"email": "  ", "plan": " Plus "}}
        ]))
        .expect("accounts");
        let rows = account_rows(&accounts, PrivacyMask::default());
        // Padded email repeating the name falls to the plan;
        // a blank email does not shadow it either. Rows
        // carry canonical spellings.
        assert_eq!(rows[0].kind, "codex");
        assert_eq!(rows[0].instance, "work");
        assert_eq!(rows[0].name, "a@example.com");
        assert_eq!(rows[0].detail, "Pro");
        assert_eq!(rows[1].name, "Home");
        assert_eq!(rows[1].detail, "Plus");
    }

    #[test]
    fn account_rows_tie_break_by_instance() {
        // Same kind, default flag, and name: the instance is
        // the identity left, so rows cannot flip with daemon
        // order between reads.
        let account = |instance: &str| {
            json!({"provider": {"kind": "codex", "instance": instance},
                   "name": "Work", "status": "signed_in", "is_default": false})
        };
        for accounts in [
            vec![account("b"), account("a")],
            vec![account("a"), account("b")],
        ] {
            let accounts: Vec<AccountSummary> =
                serde_json::from_value(json!(accounts)).expect("accounts");
            let instances: Vec<String> = account_rows(&accounts, PrivacyMask::default())
                .into_iter()
                .map(|row| row.instance)
                .collect();
            assert_eq!(instances, ["a", "b"]);
        }
    }

    #[test]
    fn stale_caption_covers_known_reasons_only() {
        assert_eq!(stale_caption(None), None);
        assert_eq!(stale_caption(Some(LimitsStale::Unknown)), None);
        for stale in [
            LimitsStale::LoginRefresh,
            LimitsStale::Throttled,
            LimitsStale::Unavailable,
            LimitsStale::SignedOut,
            LimitsStale::FromLastRun,
        ] {
            let caption = stale_caption(Some(stale)).expect("known reason has a caption");
            assert_ne!(caption, "");
        }
        assert_eq!(
            stale_caption(Some(LimitsStale::Throttled)),
            Some("Usage reads are throttled")
        );
    }

    #[test]
    fn usage_caption_singular_and_cost_edges() {
        let row = |turns: u64, cost_usd: f64, unpriced: bool| UsageRow {
            turns,
            cost_usd,
            unpriced,
            ..Default::default()
        };
        assert_eq!(usage_row_caption(&row(1, 0.5, false)), "1 turn · $0.50");
        assert_eq!(usage_row_caption(&row(0, 0.0, false)), "0 turns · $0.00");
        // Zero cost with unpriced usage: no "$0.00" pretending
        // the unpriced part was free.
        assert_eq!(
            usage_row_caption(&row(2, 0.0, true)),
            "2 turns · some usage unpriced"
        );
        // A credit keeps its sign in front of the dollar.
        assert_eq!(usage_row_caption(&row(3, -1.5, false)), "3 turns · -$1.50");
        // A sub-cent credit rounds to zero: no "-$0.00",
        // and -0.0 is not "$-0.00" either.
        assert_eq!(usage_row_caption(&row(1, -0.001, false)), "1 turn · $0.00");
        assert_eq!(usage_row_caption(&row(1, -0.0, false)), "1 turn · $0.00");
        // Non-finite costs are unmeasured, never "$NaN"/"$inf".
        assert_eq!(usage_row_caption(&row(1, f64::NAN, false)), "1 turn");
        assert_eq!(
            usage_row_caption(&row(1, f64::INFINITY, true)),
            "1 turn · some usage unpriced"
        );
    }

    #[test]
    fn rail_usage_clamps_percents_and_sorts_unknown_last() {
        // Over-full and infinite usage read as exhausted,
        // negative usage as untouched; an entry with no
        // windows is unknown, not zero, and sorts last.
        let mut no_windows = limits("pi", 0.0);
        no_windows.limits.clear();
        let result = UsageLimitsResult {
            providers: vec![
                no_windows,
                limits("codex", -20.0),
                limits("acp", 130.0),
                limits("claude-code", f64::INFINITY),
            ],
            ..Default::default()
        };
        let entries = rail_usage(&result, &BTreeSet::new());
        let providers: Vec<&str> = entries.iter().map(|e| e.provider.as_str()).collect();
        assert_eq!(providers, ["acp", "claude-code", "codex", "pi"]);
        assert_eq!(entries[0].tightest_remaining, Some(0.0));
        assert!(entries[0].windows[0].exhausted);
        assert_eq!(entries[1].tightest_remaining, Some(0.0));
        assert_eq!(entries[2].tightest_remaining, Some(100.0));
        assert!(!entries[2].windows[0].exhausted);
        assert_eq!(entries[3].tightest_remaining, None);
        // A NaN used percent is unmeasured: its window drops
        // and the entry reads unknown, never NaN remaining.
        let result = UsageLimitsResult {
            providers: vec![limits("pi", f64::NAN), limits("codex", 50.0)],
            ..Default::default()
        };
        let entries = rail_usage(&result, &BTreeSet::new());
        assert_eq!(entries[0].provider, "codex");
        assert_eq!(entries[1].provider, "pi");
        assert_eq!(entries[1].tightest_remaining, None);
        assert_eq!(entries[1].windows.len(), 0);
        // Per-account entries win over per-provider ones, and
        // a blank plan adds no label suffix.
        let mut account = limits("codex", 50.0);
        account.plan = Some(String::new());
        let result = UsageLimitsResult {
            providers: vec![limits("pi", 10.0)],
            accounts: vec![account],
            ..Default::default()
        };
        let entries = rail_usage(&result, &BTreeSet::new());
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].provider, "codex");
        assert_eq!(entries[0].label, "Codex");
    }

    #[test]
    fn padded_cased_provider_words_label_and_filter() {
        // The settings label normalizes like the composer's:
        // padded/cased kinds get their display name, unknown
        // kinds show trimmed.
        assert_eq!(provider_label(" Claude-Code "), "Claude Code");
        assert_eq!(provider_label("OMP"), "OMP");
        assert_eq!(provider_label(" acp"), "ACP agent");
        assert_eq!(provider_label(" some-harness "), "some-harness");
        assert_eq!(provider_label("  "), "");
        // A padded wire provider still matches its untracked
        // and refreshing entries, and a blank/padded plan
        // leaves no dangling separator in the label.
        let mut padded = limits(" Codex ", 50.0);
        padded.plan = Some("  ".to_string());
        let mut planned = limits("claude-code", 25.0);
        planned.plan = Some(" Max ".to_string());
        let result = UsageLimitsResult {
            providers: vec![padded, planned, limits("pi", 10.0)],
            refreshing: vec![" CODEX".to_string()],
            ..Default::default()
        };
        let entries = rail_usage(&result, &BTreeSet::from([" Pi ".to_string()]));
        assert_eq!(entries.len(), 2, "padded untracked kind excluded");
        let codex = entries.iter().find(|e| e.label == "Codex").unwrap();
        assert!(codex.refreshing, "padded refreshing kind matches");
        assert!(
            entries.iter().any(|e| e.label == "Claude Code · Max"),
            "plan shows trimmed: {entries:?}"
        );
    }
}
