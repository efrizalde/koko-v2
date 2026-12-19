//! Privacy masking (#1130): the per-device mask switch and
//! best-effort sensitive-text detection for display.

// ---- privacy masking (#1130) ----

/// What a masked detail reads as, whatever its real length was.
pub const MASK: &str = "••••••••";

/// Whether the saved privacy preference could be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrefsReadability {
    /// The preference file parsed; its saved value applies.
    Readable,
    /// The preference file was present but unreadable.
    Unreadable,
}

/// The privacy mask's switch position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaskState {
    /// Sensitive details are masked for display.
    Masked,
    /// Sensitive details show verbatim.
    Unmasked,
}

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
    pub fn from_saved(saved: Option<bool>, readability: PrefsReadability) -> Self {
        Self {
            enabled: if readability == PrefsReadability::Readable {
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
    pub fn set(&mut self, next: MaskState) -> bool {
        let next = next == MaskState::Masked;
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
