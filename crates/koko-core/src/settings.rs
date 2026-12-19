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
        (Value::Number(a), Value::Number(b)) => a.as_f64() != b.as_f64(),
        _ => value != fallback,
    }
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

// ---- privacy masking (#1130) ----

/// What a masked detail reads as, whatever its real length was.
pub const MASK: &str = "••••••••";

/// Per-device privacy-mask switch: default off; when saved preferences
/// cannot be read, masking stays on rather than flashing secrets
/// (main's `privacy/setting.ts`). Display-only, always.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PrivacyMask {
    enabled: bool,
}

impl PrivacyMask {
    /// From the persisted preference (`None` = unreadable/absent file
    /// distinction is the caller's: absent reads off, unreadable on).
    #[must_use]
    pub fn from_saved(saved: Option<bool>, readable: bool) -> Self {
        Self {
            enabled: if readable {
                saved.unwrap_or(false)
            } else {
                true
            },
        }
    }

    /// Whether masking is on.
    #[must_use]
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Flip the switch; returns whether it changed (persist only then).
    pub fn set(&mut self, next: bool) -> bool {
        let changed = next != self.enabled;
        self.enabled = next;
        changed
    }

    /// Mask `text` for display when enabled; unchanged otherwise.
    #[must_use]
    pub fn display(&self, text: &str) -> String {
        if self.enabled {
            mask_sensitive_text(text)
        } else {
            text.to_string()
        }
    }

    /// Mask a whole value that is itself a secret (a pairing or
    /// device sign-in code): shape detection cannot judge a bare
    /// code, so the caller names it secret. Empty stays empty, so
    /// "no code yet" never reads as a masked one. Display-only:
    /// the stored code still copies and submits verbatim.
    #[must_use]
    pub fn display_secret(&self, text: &str) -> String {
        if self.enabled && !text.is_empty() {
            MASK.to_string()
        } else {
            text.to_string()
        }
    }
}

/// A sensitive byte range in a string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SensitiveRange {
    /// Start byte offset.
    pub start: usize,
    /// End byte offset (exclusive).
    pub end: usize,
}

const KEY_PREFIXES: &[&str] = &[
    "sk-ant-",
    "sk-proj-",
    "sk-svcacct-",
    "sk-admin-",
    "sk-",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "sk_live_",
    "rk_live_",
    "xoxb-",
    "xoxa-",
    "xoxp-",
    "xoxr-",
    "xoxs-",
    "AKIA",
    "ASIA",
    "AIza",
];

fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '+' | '=')
}

/// Every sensitive range in `text`, in order, overlaps merged. Best
/// effort by design: a secret with no known shape can be missed, which
/// the setting's own description must say out loud.
#[must_use]
pub fn sensitive_ranges(text: &str) -> Vec<SensitiveRange> {
    let mut ranges = Vec::new();
    if text.len() < 6 {
        return ranges;
    }
    key_prefix_ranges(text, &mut ranges);
    email_ranges(text, &mut ranges);
    assignment_ranges(text, &mut ranges);
    pairing_code_ranges(text, &mut ranges);
    link_param_ranges(text, &mut ranges);
    ranges.sort_by_key(|r| (r.start, std::cmp::Reverse(r.end)));
    let mut merged: Vec<SensitiveRange> = Vec::new();
    for range in ranges {
        match merged.last_mut() {
            Some(last) if range.start < last.end => last.end = last.end.max(range.end),
            _ => merged.push(range),
        }
    }
    merged
}

/// Known key prefixes with a plausible body.
fn key_prefix_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    for prefix in KEY_PREFIXES {
        let mut from = 0;
        while let Some(at) = text[from..].find(prefix) {
            let start = from + at;
            let body_start = start + prefix.len();
            let mut end = body_start;
            for (i, c) in text[body_start..].char_indices() {
                if is_token_char(c) {
                    end = body_start + i + c.len_utf8();
                } else {
                    break;
                }
            }
            if end - body_start >= 8 {
                ranges.push(SensitiveRange { start, end });
            }
            from = start + prefix.len();
        }
    }
}

/// Email addresses.
fn email_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    for (at, _) in text.match_indices('@') {
        let start = text[..at]
            .char_indices()
            .rev()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || "._%+-".contains(*c)))
            .map_or(0, |(i, c)| i + c.len_utf8());
        let mut end = at + 1;
        for (i, c) in text[at + 1..].char_indices() {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-') {
                end = at + 1 + i + c.len_utf8();
            } else {
                break;
            }
        }
        let domain = &text[at + 1..end];
        if start < at && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.')
        {
            ranges.push(SensitiveRange { start, end });
        }
    }
}

/// `NAME=value` / `NAME: value` assignments with a secret-y name.
fn assignment_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    for name in ["KEY", "TOKEN", "SECRET", "PASSWORD", "PASSWD", "CREDENTIAL"] {
        let upper = text.to_ascii_uppercase();
        let mut from = 0;
        while let Some(at) = upper[from..].find(name) {
            let name_start = from + at;
            let after = name_start + name.len();
            let rest = &text[after..];
            let trimmed = rest.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
            let sep_at = after + (rest.len() - trimmed.len());
            let rest = trimmed.trim_start();
            if rest.starts_with('=') || rest.starts_with(':') {
                let value = rest[1..].trim_start();
                let value_start = text.len() - value.len();
                let mut end = value_start;
                for (i, c) in value.char_indices() {
                    if is_token_char(c) {
                        end = value_start + i + c.len_utf8();
                    } else {
                        break;
                    }
                }
                if end > value_start && end - value_start >= 4 {
                    ranges.push(SensitiveRange {
                        start: value_start,
                        end,
                    });
                }
            }
            from = sep_at.max(name_start + name.len());
        }
    }
}

/// Named pairing codes: six digits only count when called a code.
fn pairing_code_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let lower = text.to_ascii_lowercase();
    for label in [
        "pairing code",
        "invitation code",
        "guest code",
        "access code",
    ] {
        let mut from = 0;
        while let Some(at) = lower[from..].find(label) {
            let after = from + at + label.len();
            let mut window_end = (after + 32).min(text.len());
            while !text.is_char_boundary(window_end) {
                window_end -= 1;
            }
            let window = &text[after..window_end];
            let digits: Vec<(usize, char)> = window
                .char_indices()
                .filter(|(_, c)| c.is_ascii_digit())
                .collect();
            if digits.len() >= 6 {
                let start = after + digits[0].0;
                let end = after + digits[5].0 + 1;
                // Only when nothing but separators sit between label and code.
                if text[after..start]
                    .chars()
                    .all(|c| !c.is_ascii_alphanumeric())
                {
                    ranges.push(SensitiveRange { start, end });
                }
            }
            from = after;
        }
    }
}

/// Credentialed link parameters: `?code=…`, `&token=…` and friends.
fn link_param_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let lower = text.to_ascii_lowercase();
    for param in [
        "code",
        "token",
        "invite",
        "invitation",
        "guest",
        "key",
        "secret",
        "password",
    ] {
        for sep in ['?', '&'] {
            let needle = format!("{sep}{param}=");
            let mut from = 0;
            while let Some(at) = lower[from..].find(&needle) {
                let value_start = from + at + needle.len();
                let mut end = value_start;
                for (i, c) in text[value_start..].char_indices() {
                    if is_token_char(c) {
                        end = value_start + i + c.len_utf8();
                    } else {
                        break;
                    }
                }
                if end > value_start {
                    ranges.push(SensitiveRange {
                        start: value_start,
                        end,
                    });
                }
                from = value_start;
            }
        }
    }
}

/// `text` with every sensitive detail replaced by [`MASK`].
#[must_use]
pub fn mask_sensitive_text(text: &str) -> String {
    let ranges = sensitive_ranges(text);
    if ranges.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for range in ranges {
        out.push_str(&text[at..range.start]);
        out.push_str(MASK);
        at = range.end;
    }
    out.push_str(&text[at..]);
    out
}

// ---- icon sets / packs (#1087/#1100) ----

/// One icon pack in the catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IconPack {
    /// Pack id (persisted selection value).
    pub id: &'static str,
    /// Picker label.
    pub name: &'static str,
    /// Picker subtitle.
    pub subtitle: &'static str,
    /// Ships in the app and works offline with no download.
    pub predownloaded: bool,
    /// `currentColor` ink: the caller's tint colours the glyph.
    pub tintable: bool,
}

/// Whether a pack's glyphs follow the caller's tint
/// (`currentColor` ink) or carry fixed colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PackTint {
    Tintable,
    Fixed,
}

/// One predownloaded catalogue entry (ships in the app).
const fn predownloaded_pack(
    id: &'static str,
    name: &'static str,
    subtitle: &'static str,
    tint: PackTint,
) -> IconPack {
    IconPack {
        id,
        name,
        subtitle,
        predownloaded: true,
        tintable: matches!(tint, PackTint::Tintable),
    }
}

/// The six predownloaded sets, in picker order (main's catalogue head).
pub const PREDOWNLOADED_PACKS: &[IconPack] = &[
    predownloaded_pack(
        "anime",
        "Anime",
        "Cel colour, ink outlines",
        PackTint::Fixed,
    ),
    predownloaded_pack(
        "kawaii",
        "Kawaii",
        "Pastel shapes, tiny faces",
        PackTint::Fixed,
    ),
    predownloaded_pack(
        "kubai",
        "Kubai",
        "Layered blue, soft depth",
        PackTint::Fixed,
    ),
    predownloaded_pack(
        "current",
        "Current",
        "Duotone silhouettes",
        PackTint::Tintable,
    ),
    predownloaded_pack("line", "Line", "Tint-following outline", PackTint::Tintable),
    predownloaded_pack("clay", "Clay", "Soft faux-3D clay", PackTint::Fixed),
];

/// Default icon set id.
pub const DEFAULT_ICON_SET: &str = "anime";

/// Icon-pack selection state: the chosen set plus which downloadable
/// packs are installed. Download/install/delete (fetch, sanitize,
/// SHA-256 verify, atomic install in main) is a platform concern; this
/// state only decides what can draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconSelection {
    selected: String,
    installed: BTreeSet<String>,
}

impl Default for IconSelection {
    fn default() -> Self {
        Self {
            selected: DEFAULT_ICON_SET.to_string(),
            installed: BTreeSet::new(),
        }
    }
}

impl IconSelection {
    /// Resolve a persisted value: itself only when that set can draw
    /// (predownloaded, or downloaded and installed); anything else —
    /// unknown, deleted, corrupt — reads as the default.
    #[must_use]
    pub fn resolve(saved: Option<&str>, installed: BTreeSet<String>) -> Self {
        let mut selection = Self {
            selected: DEFAULT_ICON_SET.to_string(),
            installed,
        };
        if let Some(id) = saved {
            selection.select(id);
        }
        selection
    }

    /// Whether `id` can draw right now.
    #[must_use]
    pub fn can_draw(&self, id: &str) -> bool {
        PREDOWNLOADED_PACKS.iter().any(|p| p.id == id) || self.installed.contains(id)
    }

    /// Select a set. A set that cannot draw resolves to the default
    /// rather than blank glyphs; returns the effective selection.
    pub fn select(&mut self, id: &str) -> &str {
        self.selected = if self.can_draw(id) {
            id.to_string()
        } else {
            DEFAULT_ICON_SET.to_string()
        };
        &self.selected
    }

    /// Effective selection.
    #[must_use]
    pub fn selected(&self) -> &str {
        &self.selected
    }

    /// Mark a downloadable pack installed (after verified install).
    pub fn mark_installed(&mut self, id: &str) {
        self.installed.insert(id.to_string());
    }

    /// Mark a pack deleted; deleting the active set falls back to the
    /// default immediately.
    pub fn mark_deleted(&mut self, id: &str) {
        self.installed.remove(id);
        if self.selected == id {
            self.selected = DEFAULT_ICON_SET.to_string();
        }
    }

    /// Installed downloadable pack ids.
    #[must_use]
    pub fn installed(&self) -> &BTreeSet<String> {
        &self.installed
    }
}

// ---- usage projection: rail card around what is left (#1126) ----

/// Provider display name for a kind; unknown kinds show as-is.
#[must_use]
pub fn provider_label(kind: &str) -> &str {
    match kind {
        "claude-code" => "Claude Code",
        "codex" => "Codex",
        "opencode" => "OpenCode",
        "pi" => "Pi",
        "omp" => "OMP",
        "cursor" => "Cursor",
        "antigravity" => "Antigravity",
        "grok-build" => "Grok Build",
        "acp" => "ACP agent",
        other => other,
    }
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
    windows.sort_by(|a, b| a.remaining_percent.total_cmp(&b.remaining_percent));
    let label = match &entry.plan {
        Some(plan) if !plan.is_empty() => format!("{} · {plan}", provider_label(&entry.provider)),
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
    let source = if result.accounts.is_empty() {
        &result.providers
    } else {
        &result.accounts
    };
    let mut entries: Vec<RailUsageEntry> = source
        .iter()
        .filter(|entry| !untracked.contains(&entry.provider))
        .map(|entry| {
            rail_entry(
                entry,
                if result.refreshing.contains(&entry.provider) {
                    RefreshState::Refreshing
                } else {
                    RefreshState::Idle
                },
            )
        })
        .collect();
    entries.sort_by(|a, b| match (a.tightest_remaining, b.tightest_remaining) {
        (Some(x), Some(y)) => x.total_cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.label.cmp(&b.label),
    });
    entries
}

/// Honest one-line summary of a usage row: unmeasured turns and
/// unpriced/estimated cost are named, never folded into zero.
#[must_use]
pub fn usage_row_caption(row: &UsageRow) -> String {
    let mut parts = vec![format!("{} turns", row.turns)];
    if row.unmeasured_turns > 0 {
        parts.push(format!("{} unmeasured", row.unmeasured_turns));
    }
    if row.cost_usd > 0.0 || !row.unpriced {
        let mut cost = format!("${:.2}", row.cost_usd);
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
    result
        .machines
        .iter()
        .filter(|m| m.stale || !m.reachable)
        .map(|m| m.name.as_str())
        .collect()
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
            let detail = identity
                .and_then(|i| i.email.clone())
                .filter(|email| email != &account.name)
                .or_else(|| identity.and_then(|i| i.plan.clone()))
                .unwrap_or_default();
            AccountRow {
                kind: account.provider.kind.clone(),
                instance: account.provider.instance.clone(),
                name: mask.display(&account.name),
                detail: mask.display(&detail),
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
        assert!(PrivacyMask::from_saved(None, false).enabled());
        assert!(!PrivacyMask::from_saved(None, true).enabled());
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
        mask.set(true);
        let rows = account_rows(&accounts, mask);
        assert!(rows[0].is_default, "default first within kind");
        assert_eq!(rows[1].detail, MASK);
        assert!(rows.iter().all(|row| !row.name.contains('@')), "{rows:?}");
        assert_eq!(mask.display_secret("123 456"), MASK);
        assert_eq!(mask.display_secret(""), "");
        assert_eq!(PrivacyMask::default().display_secret("123 456"), "123 456");
    }
}
