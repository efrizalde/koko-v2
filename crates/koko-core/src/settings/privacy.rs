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
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '+' | '=' | '~' | '%')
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
            // RFC atext: `first!last@…` is one local part;
            // stopping at `!` would mask only its tail and
            // leave the head of the address showing.
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || "._%+-!#$&*+/=?^`{|}~".contains(*c)))
            .map_or(0, |(i, c)| i + c.len_utf8());
        let mut end = at + 1;
        for (i, c) in text[at + 1..].char_indices() {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-') {
                end = at + 1 + i + c.len_utf8();
            } else {
                break;
            }
        }
        // Sentence punctuation after the address (`…@example.com.`)
        // is not part of the domain; without trimming it the
        // whole address would slip past the mask.
        while end > at + 1 && matches!(text.as_bytes()[end - 1], b'.' | b'-') {
            end -= 1;
        }
        let domain = &text[at + 1..end];
        if start < at && domain.contains('.') && !domain.starts_with('.') {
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
                // Quoted env values mask inside the quotes,
                // spaces and all: the closing quote ends the
                // value, not the first non-token character.
                // Unquoted, the value runs to whitespace/a
                // quote: a password with `@`/`~`/`!` must
                // mask whole, not stop at `@` and (under the
                // length floor) mask nothing at all.
                let after_sep = rest[1..].trim_start();
                let (value, quote) = match after_sep.chars().next() {
                    Some(q @ ('"' | '\'')) => (&after_sep[q.len_utf8()..], Some(q)),
                    _ => (after_sep, None),
                };
                let value_start = text.len() - value.len();
                let end = if let Some(q) = quote {
                    value.find(q).map_or(text.len(), |at| value_start + at)
                } else {
                    let mut end = value_start;
                    for (i, c) in value.char_indices() {
                        // `&`/`;` end an unquoted value too:
                        // the assignment detector also sees
                        // `token=` inside a link, where the
                        // next parameter is not part of it.
                        if c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '`' | '&' | ';') {
                            break;
                        }
                        end = value_start + i + c.len_utf8();
                    }
                    end
                };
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
                // The value runs to the next parameter or
                // delimiter, percent-escapes and all:
                // stopping at `%`/`~`/`@` would mask only
                // the head and leave the tail showing.
                let mut end = value_start;
                for (i, c) in text[value_start..].char_indices() {
                    if c.is_whitespace() || matches!(c, '&' | '#' | '"' | '\'' | '<' | '>') {
                        break;
                    }
                    end = value_start + i + c.len_utf8();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_is_never_scanned() {
        assert_eq!(mask_sensitive_text(""), "");
        assert_eq!(mask_sensitive_text("a@b.c"), "a@b.c");
        assert_eq!(sensitive_ranges("sk-12").len(), 0);
    }

    #[test]
    fn key_prefix_needs_a_plausible_body() {
        // Seven body chars: too short to call it a key.
        assert_eq!(mask_sensitive_text("sk-abcdefg"), "sk-abcdefg");
        // Eight: masked whole, surrounding text kept.
        assert_eq!(
            mask_sensitive_text("use sk-abcdefgh please"),
            format!("use {MASK} please")
        );
        // A longer known prefix wins over its own `sk-` prefix and
        // the overlap merges into one mask, not two.
        let masked = mask_sensitive_text("sk-ant-abcdefgh12345678");
        assert_eq!(masked, MASK);
        // Token chars include `.`/`-`/`_`, so a dotted body is one range.
        assert_eq!(mask_sensitive_text("ghp_abc.def-ghi_jkl"), MASK);
    }

    #[test]
    fn email_shapes_that_do_not_count() {
        for text in [
            "mail a@localhost today",
            "mail a@.example.com today",
            "mail @example.com today",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
        assert_eq!(
            mask_sensitive_text("mail a+b@example.co.uk today"),
            format!("mail {MASK} today")
        );
    }

    #[test]
    fn assignment_values_need_length_and_mask_only_the_value() {
        assert_eq!(mask_sensitive_text("TOKEN=abc"), "TOKEN=abc");
        assert_eq!(mask_sensitive_text("TOKEN=abcd"), format!("TOKEN={MASK}"));
        // Lowercase names and spaced separators count.
        assert_eq!(
            mask_sensitive_text("api_key = abcdefgh"),
            format!("api_key = {MASK}")
        );
        assert_eq!(
            mask_sensitive_text("my_secret: hunter2x"),
            format!("my_secret: {MASK}")
        );
        // Quoted values mask inside the quotes, quotes survive.
        assert_eq!(
            mask_sensitive_text("TOKEN=\"abcdefgh\""),
            format!("TOKEN=\"{MASK}\"")
        );
        assert_eq!(
            mask_sensitive_text("TOKEN='abcdefgh'"),
            format!("TOKEN='{MASK}'")
        );
        // A name with no separator is just a word.
        assert_eq!(
            mask_sensitive_text("the TOKEN abcdefgh here"),
            "the TOKEN abcdefgh here"
        );
    }

    #[test]
    fn pairing_codes_need_the_label_and_six_digits() {
        assert_eq!(
            mask_sensitive_text("pairing code: 123456"),
            format!("pairing code: {MASK}")
        );
        // Words between label and digits break the claim.
        let text = "pairing code is 123456";
        assert_eq!(mask_sensitive_text(text), text);
        // Five digits is not a code.
        let text = "access code 12345";
        assert_eq!(mask_sensitive_text(text), text);
        // Seven digits: the first six mask, the seventh is not part
        // of the named code and stays.
        assert_eq!(
            mask_sensitive_text("guest code 1234567"),
            format!("guest code {MASK}7")
        );
        // Bare digits with no label stay (also pinned in settings).
        assert_eq!(
            mask_sensitive_text("order 123456 shipped"),
            "order 123456 shipped"
        );
    }

    #[test]
    fn link_params_mask_values_not_namesakes() {
        assert_eq!(
            mask_sensitive_text("https://x.test/?token=abc123&x=1"),
            format!("https://x.test/?token={MASK}&x=1")
        );
        // Case-insensitive param names.
        assert_eq!(
            mask_sensitive_text("https://x.test/?Token=abc123"),
            format!("https://x.test/?Token={MASK}")
        );
        // Empty value: nothing to hide.
        let text = "https://x.test/?token=&x=1";
        assert_eq!(mask_sensitive_text(text), text);
        // `monkey=` is not the `key` link param, but the assignment
        // detector still sees KEY before `=` and over-masks — the
        // safe direction for a best-effort mask.
        assert_eq!(
            mask_sensitive_text("https://x.test/?monkey=abc123"),
            format!("https://x.test/?monkey={MASK}")
        );
    }

    #[test]
    fn overlapping_detectors_merge_into_one_mask() {
        // Assignment value and key prefix cover the same span.
        assert_eq!(
            mask_sensitive_text("TOKEN=sk-abcdefgh"),
            format!("TOKEN={MASK}")
        );
        // Two separate secrets stay two masks, in order.
        let ranges = sensitive_ranges("a@example.com and b@example.com");
        assert_eq!(ranges.len(), 2);
        assert!(ranges[0].end <= ranges[1].start);
    }

    #[test]
    fn unicode_text_masks_without_panicking() {
        assert_eq!(
            mask_sensitive_text("héllo a@example.com wörld"),
            format!("héllo {MASK} wörld")
        );
        // Multibyte chars inside the pairing-code window.
        let text = "pairing code éééééééééééééééé 123456";
        let _ = mask_sensitive_text(text);
    }

    #[test]
    fn email_at_sentence_end_still_masks() {
        // The full stop ending the sentence is not part of the
        // domain and must not let the address through unmasked.
        assert_eq!(
            mask_sensitive_text("mail a@example.com."),
            format!("mail {MASK}.")
        );
        assert_eq!(
            mask_sensitive_text("mail a@example.com... really"),
            format!("mail {MASK}... really")
        );
        assert_eq!(
            mask_sensitive_text("(a@example.co.uk), thanks"),
            format!("({MASK}), thanks")
        );
        // A domain that is only a trailing dot is no domain.
        let text = "mail a@example. today";
        assert_eq!(mask_sensitive_text(text), text);
        // Hyphenated labels keep their interior hyphens.
        assert_eq!(
            mask_sensitive_text("mail a@my-example.com- today"),
            format!("mail {MASK}- today")
        );
    }

    #[test]
    fn adjacent_secrets_mask_as_separate_ranges() {
        // Two secrets separated by one space stay two masks;
        // the merge only joins true overlaps.
        assert_eq!(
            mask_sensitive_text("sk-abcdefgh ghp_abcdefgh"),
            format!("{MASK} {MASK}")
        );
        let ranges = sensitive_ranges("sk-abcdefgh ghp_abcdefgh");
        assert_eq!(ranges.len(), 2);
        assert_eq!(ranges[0].end + 1, ranges[1].start);
        // Ranges are byte offsets on char boundaries even
        // after multibyte text.
        let text = "héllo sk-abcdefgh";
        let ranges = sensitive_ranges(text);
        assert_eq!(ranges.len(), 1);
        assert_eq!(&text[ranges[0].start..ranges[0].end], "sk-abcdefgh");
    }

    #[test]
    fn assignment_and_link_detectors_share_the_mask() {
        // A credentialed link masks its parameter even when
        // the surrounding text names no assignment.
        assert_eq!(
            mask_sensitive_text("open https://x.test/?token=abc123 now"),
            format!("open https://x.test/?token={MASK} now")
        );
        // Fragment-carried tokens still mask via the
        // assignment detector (`access_token=` names TOKEN).
        assert_eq!(
            mask_sensitive_text("https://x.test/#access_token=abc123&x=1"),
            format!("https://x.test/#access_token={MASK}&x=1")
        );
    }

    #[test]
    fn values_with_punctuation_mask_whole_not_in_part() {
        // `@`/`~`/`!` inside an assigned password: stopping
        // at the first non-token char left the value under
        // the length floor and masked nothing at all.
        assert_eq!(
            mask_sensitive_text("PASSWORD=p@ss~w0rd!xyz done"),
            format!("PASSWORD={MASK} done")
        );
        // A quoted value with spaces masks to its closing
        // quote, quotes surviving.
        assert_eq!(
            mask_sensitive_text("TOKEN=\"abc def ghi\" done"),
            format!("TOKEN=\"{MASK}\" done")
        );
        // Percent-escaped link values mask past the escape,
        // up to the next parameter.
        assert_eq!(
            mask_sensitive_text("open https://x.test/?token=abc%20def~ghi&next=1 now"),
            format!("open https://x.test/?token={MASK}&next=1 now")
        );
        // `!` is part of an email local part, not a boundary.
        assert_eq!(
            mask_sensitive_text("mail first!last@example.com today"),
            format!("mail {MASK} today")
        );
        // A key body continuing past `~` masks whole.
        assert_eq!(
            mask_sensitive_text("use sk-abcdefgh~ijklmnop please"),
            format!("use {MASK} please")
        );
    }

    #[test]
    fn switch_semantics() {
        // Unreadable prefs fail closed even over a saved off.
        assert!(PrivacyMask::from_saved(Some(false), PrefsReadability::Unreadable).enabled());
        assert!(PrivacyMask::from_saved(Some(true), PrefsReadability::Readable).enabled());
        assert!(!PrivacyMask::from_saved(Some(false), PrefsReadability::Readable).enabled());

        let mut mask = PrivacyMask::default();
        assert!(!mask.set(MaskState::Unmasked), "no change, no persist");
        assert!(mask.set(MaskState::Masked));
        assert!(!mask.set(MaskState::Masked));
        assert!(mask.set(MaskState::Unmasked));

        // Disabled: display is verbatim even for secret shapes.
        assert_eq!(mask.display("sk-abcdefgh"), "sk-abcdefgh");
        mask.set(MaskState::Masked);
        assert_eq!(mask.display("sk-abcdefgh"), MASK);
        // A whitespace-only secret is still a secret; empty is not.
        assert_eq!(mask.display_secret(" "), MASK);
        assert_eq!(mask.display_secret(""), "");
    }
}
