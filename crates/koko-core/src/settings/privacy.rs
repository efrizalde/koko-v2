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
    "sk_test_",
    "rk_live_",
    "rk_test_",
    "xoxb-",
    "xoxa-",
    "xoxp-",
    "xoxr-",
    "xoxs-",
    "AKIA",
    "ASIA",
    "AIza",
    "whsec_",
    "xapp-",
    "ya29.",
    "shpat_",
    "pypi-",
    "dop_v1_",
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
    auth_ranges(text, &mut ranges);
    cookie_ranges(text, &mut ranges);
    url_userinfo_ranges(text, &mut ranges);
    jwt_ranges(text, &mut ranges);
    pem_ranges(text, &mut ranges);
    xml_ranges(text, &mut ranges);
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
        // An `@` inside a URL authority is userinfo, not an
        // address: the userinfo detector masks the password
        // and the host stays showing.
        if let Some(scheme) = text[..at].rfind("://") {
            let authority = &text[scheme + 3..at];
            if !authority
                .chars()
                .any(|c| c.is_whitespace() || matches!(c, '/' | '?' | '#' | '"' | '\''))
            {
                continue;
            }
        }
        // RFC atext: `first!last@…` is one local part;
        // stopping at `!` would mask only its tail and
        // leave the head of the address showing. Unicode
        // letters count too: stopping at `é` in
        // `josé@…` left the whole address unmasked. An
        // apostrophe between letters (`o'brien@…`) is part
        // of the local part; a quoting apostrophe is not.
        let mut start = at;
        for (i, c) in text[..at].char_indices().rev() {
            let apostrophe = c == '\''
                && text[..i]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_alphanumeric);
            if c.is_alphanumeric() || apostrophe || "._%+-!#$&*+/=?^`{|}~".contains(c) {
                start = i;
            } else {
                break;
            }
        }
        let mut end = at + 1;
        for (i, c) in text[at + 1..].char_indices() {
            // Underscores appear in internal hostnames
            // (`a@my_host.example.com`); stopping at one
            // left a dotless fragment and masked nothing.
            if c.is_alphanumeric() || matches!(c, '.' | '-' | '_') {
                end = at + 1 + i + c.len_utf8();
            } else {
                break;
            }
        }
        // Sentence punctuation after the address (`…@example.com.`)
        // is not part of the domain; without trimming it the
        // whole address would slip past the mask.
        while end > at + 1 && matches!(text.as_bytes()[end - 1], b'.' | b'-' | b'_') {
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
    for name in [
        "KEY",
        "TOKEN",
        "SECRET",
        "PASSWORD",
        "PASSWD",
        "CREDENTIAL",
        "AUTH",
        // Short names only count as their own name component
        // (below): `DB_PASS=` / `SESSION_ID=` mask, while
        // `passenger=` / `sessions=` stay readable.
        "SESSION",
        "SESSIONID",
        "JSESSIONID",
        "PHPSESSID",
        "PASS",
        "PWD",
        "OTP",
        "CSRF",
        "BEARER",
    ] {
        let upper = text.to_ascii_uppercase();
        let mut from = 0;
        while let Some(at) = upper[from..].find(name) {
            let name_start = from + at;
            let after = name_start + name.len();
            // `AUTH` only counts as its own name component
            // (`AUTH=…`, `x-auth: …`, `oauth=…`): inside
            // `author=` / `authority:` it is an ordinary
            // word. The short names above get the same
            // treatment; the longer names keep their
            // over-masking habit.
            let component_only = matches!(
                name,
                "AUTH"
                    | "SESSION"
                    | "SESSIONID"
                    | "JSESSIONID"
                    | "PHPSESSID"
                    | "PASS"
                    | "PWD"
                    | "OTP"
                    | "CSRF"
                    | "BEARER"
            );
            let word_inside = component_only && {
                let run_start = text[..name_start]
                    .char_indices()
                    .rev()
                    .find(|(_, c)| !c.is_ascii_alphabetic())
                    .map_or(0, |(i, c)| i + c.len_utf8());
                let run_end = text[after..]
                    .char_indices()
                    .find(|(_, c)| !c.is_ascii_alphabetic())
                    .map_or(text.len(), |(i, _)| after + i);
                let run = &upper[run_start..run_end];
                run != name && !(name == "AUTH" && run == "OAUTH")
            };
            let rest = &text[after..];
            let trimmed = rest.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
            let sep_at = after + (rest.len() - trimmed.len());
            let rest = trimmed.trim_start();
            // A quoted key (`{"password": "…"}`) puts its
            // closing quote between the name and the
            // separator; without stepping over it the whole
            // JSON assignment showed verbatim.
            let rest = rest
                .strip_prefix(['"', '\''])
                .map_or(rest, |rest| rest.trim_start());
            // Shell append (`TOKEN+=…`) and make conditional
            // (`TOKEN?=…`) assignments carry the same value.
            let sep_len = match rest {
                rest if rest.starts_with("+=") || rest.starts_with("?=") => 2,
                rest if rest.starts_with('=') || rest.starts_with(':') => 1,
                _ => 0,
            };
            if !word_inside && sep_len > 0 {
                assignment_value_ranges(text, name_start, &rest[sep_len..], ranges);
            }
            from = sep_at.max(name_start + name.len());
        }
    }
}

/// Mask an assignment's value: scalar, quoted, collection,
/// or block, as written after the separator.
fn assignment_value_ranges(
    text: &str,
    name_start: usize,
    value: &str,
    ranges: &mut Vec<SensitiveRange>,
) {
    // Quoted env values mask inside the quotes,
    // spaces and all: the closing quote ends the
    // value, not the first non-token character.
    // Unquoted, the value runs to whitespace/a
    // quote: a password with `@`/`~`/`!` must
    // mask whole, not stop at `@` and (under the
    // length floor) mask nothing at all.
    let after_sep = value.trim_start();
    let after_sep_at = text.len() - after_sep.len();
    // Collection and block values hold the secret
    // one level down: `{"token": ["…"]}`, a YAML
    // list under `tokens:`, or a block scalar
    // (`password: |` then the indented value).
    // The scalar scan below would stop at the
    // bracket/dash/pipe and mask nothing.
    if after_sep.starts_with('[') {
        array_value_ranges(text, after_sep_at, ranges);
    } else if after_sep.starts_with("- ")
        || after_sep.starts_with(['|', '>'])
            && after_sep[1..]
                .chars()
                .take_while(|c| *c != '\n')
                .all(|c| matches!(c, '+' | '-' | ' ' | '\t' | '\r') || c.is_ascii_digit())
    {
        block_value_ranges(text, after_sep_at, ranges);
    } else {
        let (value, quote) = match after_sep.chars().next() {
            Some(q @ ('"' | '\'' | '`')) => (&after_sep[q.len_utf8()..], Some(q)),
            _ => (after_sep, None),
        };
        let value_start = text.len() - value.len();
        let end = if let Some(q) = quote {
            // An escaped quote (`\"`) is inside the
            // value, not its end: stopping there
            // left the tail of the secret showing.
            let mut search = 0;
            loop {
                match value[search..].find(q) {
                    Some(at) => {
                        let at = search + at;
                        let slashes = value[..at].chars().rev().take_while(|c| *c == '\\').count();
                        if slashes % 2 == 0 {
                            break value_start + at;
                        }
                        search = at + q.len_utf8();
                    }
                    None => break text.len(),
                }
            }
        } else {
            let mut end = value_start;
            let mut chars = value.char_indices().peekable();
            while let Some((i, c)) = chars.next() {
                // `&`/`;` end an unquoted value too:
                // the assignment detector also sees
                // `token=` inside a link, where the
                // next parameter is not part of it.
                // A quote with more value after it
                // (`abc'defgh`) is part of the
                // password; stopping there dropped
                // the head under the length floor
                // and masked nothing at all.
                let quote_inside = matches!(c, '"' | '\'' | '`')
                    && chars
                        .peek()
                        .is_some_and(|(_, next)| next.is_ascii_alphanumeric());
                // A matrix parameter's value ends
                // where the path resumes
                // (`;jsessionid=…/home`).
                let matrix = name_start > 0 && text.as_bytes()[name_start - 1] == b';';
                if !quote_inside
                    && (c.is_whitespace()
                        || matches!(c, '"' | '\'' | '<' | '`' | '&' | ';')
                        || (matrix && c == '/'))
                {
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
}

/// Mask the trimmed core of `segment` (at byte `at` in the
/// text) when it clears the assignment length floor.
fn trimmed_value_range(segment: &str, at: usize, ranges: &mut Vec<SensitiveRange>) {
    let core = segment.trim_matches(|c: char| {
        c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '[' | ']' | ',')
    });
    if core.len() >= 4
        && let Some(offset) = segment.find(core)
    {
        ranges.push(SensitiveRange {
            start: at + offset,
            end: at + offset + core.len(),
        });
    }
}

/// Elements of an array assignment value: `{"token": ["…"]}`
/// or a YAML flow list. Each element masks on its own so
/// the brackets and quotes stay readable.
fn array_value_ranges(text: &str, at: usize, ranges: &mut Vec<SensitiveRange>) {
    let inner = &text[at + 1..];
    let inner = &inner[..inner.find(']').unwrap_or(inner.len())];
    let mut cursor = at + 1;
    for element in inner.split(',') {
        trimmed_value_range(element, cursor, ranges);
        cursor += element.len() + 1;
    }
}

/// Lines under a YAML list or block scalar assignment:
/// `tokens:` then `- …` items, or `password: |` then the
/// indented value lines. Items mask until a line that is
/// neither indented nor a list item ends the block.
fn block_value_ranges(text: &str, at: usize, ranges: &mut Vec<SensitiveRange>) {
    let mut cursor = at;
    for line in text[at..].split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let indented = body.starts_with([' ', '\t']);
        let item = body.trim_start().strip_prefix("- ");
        if cursor > at && !indented && item.is_none() {
            break;
        }
        match item {
            Some(item) => {
                trimmed_value_range(item, cursor + (body.len() - item.len()), ranges);
            }
            // The `|`/`>` header line itself holds no value;
            // the indented lines after it do.
            None if cursor > at || !body.trim_start().starts_with(['|', '>']) => {
                trimmed_value_range(body, cursor, ranges);
            }
            None => {}
        }
        cursor += line.len();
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
        "verification code",
        "security code",
        "login code",
        "confirmation code",
        "one-time code",
        // Hyphenated spellings name the same code.
        "pairing-code",
        "invitation-code",
        "guest-code",
        "access-code",
        "verification-code",
        "security-code",
        "login-code",
        "confirmation-code",
        "one-time-code",
        // Underscore spellings name the same code in env
        // dumps and JSON (`{"pairing_code": "123456"}`).
        "pairing_code",
        "invitation_code",
        "guest_code",
        "access_code",
        "verification_code",
        "security_code",
        "login_code",
        "confirmation_code",
        "one_time_code",
        "otp code",
        "2fa code",
        "mfa code",
        "totp code",
        "auth code",
        "one time code",
        "passcode",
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
        "auth",
        "bearer",
        "sig",
        "signature",
        "session",
        "sid",
        "otp",
        "pwd",
        "pass",
        "csrf",
        "jsessionid",
        "sessionid",
        "phpsessid",
    ] {
        // `#code=…` is the OAuth fragment spelling and
        // `;jsessionid=…` the matrix-parameter one; both
        // carry the same credential as `?code=…`.
        for sep in ['?', '&', '#', ';'] {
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
                    // A matrix parameter's value ends where
                    // the path resumes (`;jsessionid=…/home`).
                    if c.is_whitespace()
                        || matches!(c, '&' | '#' | '"' | '\'' | '<' | '>')
                        || (sep == ';' && c == '/')
                    {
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

/// The token after an auth scheme or a bare `Authorization`
/// value: `Bearer …` / `Basic …` name no assignment and carry
/// no known key prefix, so the scheme is the only shape.
fn auth_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let lower = text.to_ascii_lowercase();
    let token_at = |from: usize| -> Option<SensitiveRange> {
        let rest = &text[from..];
        let start = from + (rest.len() - rest.trim_start().len());
        let mut end = start;
        for (i, c) in text[start..].char_indices() {
            // Opaque credentials carry punctuation the key
            // shapes do not (`Bearer abcdefgh!ijklmnop`,
            // `user:pass`-style values, pipe-joined tokens);
            // stopping at it masked the head and left the
            // tail showing. Only delimiters end the token.
            if !c.is_whitespace()
                && !matches!(c, '"' | '\'' | '<' | '>' | ',' | ';' | ')' | ']' | '}')
            {
                end = start + i + c.len_utf8();
            } else {
                break;
            }
        }
        // A short word after the scheme is prose (`bearer of
        // news`), not a credential.
        (end - start >= 8).then_some(SensitiveRange { start, end })
    };
    for scheme in ["bearer", "basic"] {
        let mut from = 0;
        while let Some(at) = lower[from..].find(scheme) {
            let start = from + at;
            let after = start + scheme.len();
            let boundary = text[..start]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
            // `Bearer …`, and the header/env spellings
            // `Bearer: …` / `Bearer=…` name the same token.
            let rest = text[after..].trim_start();
            let separated = rest.len() < text.len() - after || rest.starts_with([':', '=']);
            let value = rest.strip_prefix([':', '=']).unwrap_or(rest);
            if boundary
                && separated
                && let Some(range) = token_at(text.len() - value.len())
            {
                ranges.push(range);
            }
            from = after;
        }
    }
    // `Authorization: <value>` with any scheme or none.
    let mut from = 0;
    while let Some(at) = lower[from..].find("authorization") {
        let start = from + at;
        let after = start + "authorization".len();
        let boundary = text[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
        if boundary {
            // A quoted JSON key (`{"authorization": "…"}`)
            // puts its closing quote before the separator.
            let rest = text[after..].trim_start();
            let rest = rest
                .strip_prefix(['"', '\''])
                .map_or(rest, |rest| rest.trim_start());
            if let Some(value) = rest.strip_prefix([':', '=']) {
                let value = value.trim_start().trim_start_matches(['"', '\'']);
                let value_at = text.len() - value.len();
                let line_len = value.find(['\n', '\r']).unwrap_or(value.len());
                let line = &value[..line_len];
                // Parameter values (`Digest …, response="…"`,
                // `AWS4-HMAC-SHA256 …, Signature=…`) are
                // credential material wherever they sit in
                // the header value.
                let params = auth_param_ranges(line, value_at, ranges);
                // A scheme word (`Token …`, `ApiKey …`,
                // `Negotiate …`) names the token after it;
                // without one the value itself is the token.
                // Parameter values already masked above are
                // the whole credential, so no token follows.
                let word_len = line
                    .char_indices()
                    .find(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_')))
                    .map_or(line.len(), |(i, _)| i);
                let after_word = line[word_len..].trim_start();
                // A long first word is the credential itself
                // (`Authorization: abcdefgh done`); a short or
                // known scheme word names the token after it.
                let scheme_word = word_len < 8
                    || matches!(
                        &lower[value_at..value_at + word_len],
                        "bearer"
                            | "basic"
                            | "digest"
                            | "token"
                            | "apikey"
                            | "api-key"
                            | "negotiate"
                            | "ntlm"
                            | "hawk"
                            | "oauth"
                            | "signature"
                    );
                if params == 0 {
                    if scheme_word
                        && word_len > 0
                        && after_word.len() < line.len() - word_len
                        && !after_word.is_empty()
                    {
                        if let Some(range) = token_at(text.len() - after_word.len()) {
                            ranges.push(range);
                        }
                    } else if let Some(range) = token_at(value_at) {
                        ranges.push(range);
                    }
                }
            }
        }
        from = after;
    }
}

/// Mask `name=value` parameter values in an Authorization
/// header line; returns how many were masked.
fn auth_param_ranges(line: &str, value_at: usize, ranges: &mut Vec<SensitiveRange>) -> usize {
    let mut params = 0;
    let mut scan = 0;
    while let Some(eq) = line[scan..].find('=') {
        let eq = scan + eq;
        let name_start = line[..eq]
            .char_indices()
            .rev()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_')))
            .map_or(0, |(i, c)| i + c.len_utf8());
        let raw = line[eq + 1..].trim_start();
        let raw_at = value_at + (line.len() - raw.len());
        let (inner, quote) = match raw.chars().next() {
            Some(q @ ('"' | '\'')) => (&raw[q.len_utf8()..], Some(q)),
            _ => (raw, None),
        };
        let inner_at = raw_at + (raw.len() - inner.len());
        let inner_len = match quote {
            Some(q) => inner.find(q).unwrap_or(inner.len()),
            None => inner
                .char_indices()
                .find(|(_, c)| {
                    c.is_whitespace() || matches!(c, ',' | ';' | '"' | '\'' | '<' | '>' | '}' | ']')
                })
                .map_or(inner.len(), |(i, _)| i),
        };
        // The name must start the value or follow
        // a separator, so base64 padding on a bare
        // token is not read as a parameter.
        let named = name_start < eq
            && line[name_start..eq]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic())
            && (name_start == 0
                || line[..name_start]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_whitespace() || matches!(c, ',' | ';')));
        if named && inner_len > 0 {
            params += 1;
            ranges.push(SensitiveRange {
                start: inner_at,
                end: inner_at + inner_len,
            });
        }
        scan = eq + 1;
    }
    params
}

/// Cookie header values: `Cookie: session=…; theme=…` and
/// `Set-Cookie: sid=…; Path=/`. No assignment name or link
/// parameter claims them, yet the values are session
/// credentials. A `Cookie` header masks every pair's value;
/// `Set-Cookie` only its first pair, the rest being
/// attributes (`Path`, `Expires`, …) that stay readable.
fn cookie_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find("cookie") {
        let start = from + at;
        let after = start + "cookie".len();
        let set_cookie = lower[..start].ends_with("set-");
        let boundary = text[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
        // A quoted JSON key (`{"cookie": "session=…"}`) puts
        // its closing quote before the separator, and the
        // value is a quoted string of pairs.
        let rest = text[after..].trim_start();
        let rest = rest
            .strip_prefix(['"', '\''])
            .map_or(rest, |rest| rest.trim_start());
        if boundary && let Some(pairs) = rest.strip_prefix([':', '=']) {
            let pairs = pairs.trim_start();
            let (pairs, quote) = match pairs.chars().next() {
                Some(q @ ('"' | '\'')) => (&pairs[q.len_utf8()..], Some(q)),
                _ => (pairs, None),
            };
            let pairs_at = text.len() - pairs.len();
            let mut line_len = pairs.find(['\n', '\r']).unwrap_or(pairs.len());
            if let Some(q) = quote
                && let Some(close) = pairs[..line_len].find(q)
            {
                line_len = close;
            }
            let line = &pairs[..line_len];
            let mut cursor = pairs_at;
            for (index, pair) in line.split(';').enumerate() {
                if set_cookie && index > 0 {
                    break;
                }
                if let Some(eq) = pair.find('=') {
                    let raw = &pair[eq + 1..];
                    let value = raw.trim();
                    // A quoted value masks inside its quotes.
                    let value = value
                        .strip_prefix('"')
                        .and_then(|v| v.strip_suffix('"'))
                        .unwrap_or(value);
                    if !value.is_empty() {
                        // Offset of the trimmed/unquoted value
                        // within the raw pair value.
                        let offset = pair[eq + 1..].find(value).unwrap_or(0);
                        ranges.push(SensitiveRange {
                            start: cursor + eq + 1 + offset,
                            end: cursor + eq + 1 + offset + value.len(),
                        });
                    }
                } else {
                    // A bare value (`Cookie: abcdefgh…`) is
                    // the credential itself; a short word is
                    // prose about a cookie, not a session.
                    let value = pair.trim().trim_matches(['"', '\'']);
                    if value.len() >= 8
                        && let Some(offset) = pair.find(value)
                    {
                        ranges.push(SensitiveRange {
                            start: cursor + offset,
                            end: cursor + offset + value.len(),
                        });
                    }
                }
                cursor += pair.len() + 1;
            }
        }
        from = after;
    }
}

/// URL userinfo passwords: `scheme://user:password@host`.
/// The password masks even on a dotless host, where no email
/// shape would have caught it.
fn url_userinfo_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let mut from = 0;
    while let Some(at) = text[from..].find("://") {
        let authority_start = from + at + 3;
        let authority_len = text[authority_start..]
            .char_indices()
            .find(|(_, c)| {
                c.is_whitespace() || matches!(c, '/' | '?' | '#' | '"' | '\'' | '<' | '>')
            })
            .map_or(text.len() - authority_start, |(i, _)| i);
        let authority = &text[authority_start..authority_start + authority_len];
        if let Some(userinfo_end) = authority.rfind('@')
            && let Some(colon) = authority[..userinfo_end].find(':')
            && colon + 1 < userinfo_end
        {
            ranges.push(SensitiveRange {
                start: authority_start + colon + 1,
                end: authority_start + userinfo_end,
            });
        }
        from = authority_start;
    }
}

/// JSON Web Tokens: three base64url segments, the first two
/// starting `eyJ` (a JSON object header/claims).
fn jwt_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    for (index, _) in text.match_indices("eyJ") {
        let mut cursor = index;
        let mut segments = 0;
        loop {
            let start = cursor;
            while cursor < text.len()
                && text[cursor..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            {
                cursor += 1;
            }
            if cursor - start < 10 || (segments < 2 && !text[start..].starts_with("eyJ")) {
                break;
            }
            segments += 1;
            if segments == 3 || !text[cursor..].starts_with('.') {
                break;
            }
            cursor += 1;
        }
        if segments == 3 {
            ranges.push(SensitiveRange {
                start: index,
                end: cursor,
            });
        }
    }
}

/// PEM private-key blocks, header through footer (or to the
/// end of the text when the footer is cut off: a truncated
/// display must not show the body lines that remain).
fn pem_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    // PGP armor spells the label `PRIVATE KEY BLOCK`.
    let label_end = |from: usize| {
        ["PRIVATE KEY BLOCK-----", "PRIVATE KEY-----"]
            .iter()
            .filter_map(|label| text[from..].find(label).map(|at| (at, label.len())))
            .min_by_key(|(at, _)| *at)
    };
    let mut from = 0;
    while let Some(at) = text[from..].find("-----BEGIN ") {
        let begin = from + at;
        let Some((header, header_len)) = label_end(begin) else {
            break;
        };
        let header_end = begin + header + header_len;
        // The header must name a private key directly:
        // `BEGIN CERTIFICATE----- … PRIVATE KEY-----` is a
        // certificate in front of something else.
        let label = &text[begin + "-----BEGIN ".len()..begin + header];
        if label.contains('-') || label.contains('\n') {
            from = begin + "-----BEGIN ".len();
            continue;
        }
        let end = text[header_end..]
            .find("-----END ")
            .and_then(|offset| {
                let end_start = header_end + offset;
                label_end(end_start).map(|(inner, inner_len)| end_start + inner + inner_len)
            })
            .unwrap_or(text.len());
        ranges.push(SensitiveRange { start: begin, end });
        from = end;
    }
}

/// XML element values with a secret-y tag name:
/// `<password>…</password>`, `<api_key>…</api_key>`. Config
/// dumps name no assignment, so the tag is the only shape.
fn xml_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let secret_tag = |name: &str| {
        let upper = name.to_ascii_uppercase();
        ["PASSWORD", "PASSWD", "TOKEN", "SECRET", "CREDENTIAL"]
            .iter()
            .any(|part| upper.contains(part))
            || upper
                .split(|c: char| !c.is_ascii_alphanumeric())
                .any(|part| matches!(part, "KEY" | "AUTH" | "PASS" | "PWD" | "SESSION" | "OTP"))
    };
    let mut from = 0;
    while let Some(at) = text[from..].find('<') {
        let tag_start = from + at;
        let name = &text[tag_start + 1..];
        let name_len = name
            .char_indices()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':')))
            .map_or(name.len(), |(i, _)| i);
        let name = &name[..name_len];
        let value_at = tag_start + 1 + name_len;
        if !name.is_empty()
            && secret_tag(name)
            && text[value_at..].starts_with('>')
            && let Some(close) = text[value_at + 1..].find('<')
        {
            let value = &text[value_at + 1..value_at + 1 + close];
            trimmed_value_range(value, value_at + 1, ranges);
        }
        from = tag_start + 1;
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
    fn auth_headers_and_url_passwords_mask() {
        // Bearer/Basic credentials name no assignment and
        // carry no known key prefix; the scheme is the shape.
        assert_eq!(
            mask_sensitive_text("Authorization: Bearer abcdefgh12345678 done"),
            format!("Authorization: Bearer {MASK} done")
        );
        assert_eq!(
            mask_sensitive_text("authorization: basic dXNlcjpwYXNz done"),
            format!("authorization: basic {MASK} done")
        );
        // A bare Authorization value is a credential too.
        assert_eq!(
            mask_sensitive_text("Authorization: abcdefgh12345678 done"),
            format!("Authorization: {MASK} done")
        );
        // Prose about a bearer is not a credential.
        let text = "the bearer of news arrived";
        assert_eq!(mask_sensitive_text(text), text);
        // URL userinfo password on a dotless host: no email
        // shape saves it, and the host itself stays showing.
        assert_eq!(
            mask_sensitive_text("postgres://user:s3cretpw@localhost:5432/db"),
            format!("postgres://user:{MASK}@localhost:5432/db")
        );
        assert_eq!(
            mask_sensitive_text("open https://user:s3cretpw@example.com/x now"),
            format!("open https://user:{MASK}@example.com/x now")
        );
        // A port colon plus `@` in the path is not userinfo.
        let text = "https://example.com:8080/@user";
        assert_eq!(mask_sensitive_text(text), text);
    }

    #[test]
    fn jwt_pem_and_more_key_shapes_mask() {
        let jwt = format!(
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.{}",
            "SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c"
        );
        assert_eq!(
            mask_sensitive_text(&format!("token {jwt} end")),
            format!("token {MASK} end")
        );
        // A private-key block masks whole, body lines and all.
        let pem = "-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEAsecretbody\n-----END RSA PRIVATE KEY-----";
        assert_eq!(
            mask_sensitive_text(&format!("key:\n{pem}\ndone")),
            format!("key:\n{MASK}\ndone")
        );
        // Distinctive provider prefixes beyond the first list.
        for key in [
            "whsec_abcdefgh12345678",
            "xapp-1-abcdefgh12345678",
            "ya29.abcdefgh12345678",
            "shpat_abcdefgh12345678",
            "pypi-abcdefgh12345678",
            "dop_v1_abcdefgh12345678",
        ] {
            assert_eq!(
                mask_sensitive_text(&format!("use {key} now")),
                format!("use {MASK} now"),
                "{key}"
            );
        }
    }

    #[test]
    fn escaped_quotes_unicode_email_and_named_codes_mask() {
        // An escaped quote inside a quoted value does not
        // end it: the tail past `\"` is still secret.
        assert_eq!(
            mask_sensitive_text("TOKEN=\"abc\\\"defghij\" done"),
            format!("TOKEN=\"{MASK}\" done")
        );
        // Unicode letters are part of an address, not a
        // boundary that lets the whole address through.
        assert_eq!(
            mask_sensitive_text("mail josé@exämple.com today"),
            format!("mail {MASK} today")
        );
        // Other named six-digit codes count like pairing codes.
        for label in ["verification code", "security code", "login code"] {
            assert_eq!(
                mask_sensitive_text(&format!("{label}: 123456")),
                format!("{label}: {MASK}"),
                "{label}"
            );
        }
        // Signed/session link parameters mask like token ones.
        assert_eq!(
            mask_sensitive_text("https://x.test/?sig=abc123&session=def456&x=1"),
            format!("https://x.test/?sig={MASK}&session={MASK}&x=1")
        );
    }

    #[test]
    fn json_cookie_and_component_shapes_mask() {
        // Quoted JSON keys: the closing quote between name
        // and separator used to let the whole assignment
        // through verbatim.
        assert_eq!(
            mask_sensitive_text(r#"{"password": "hunter2xyz", "token": "abcdefgh1234"}"#),
            format!(r#"{{"password": "{MASK}", "token": "{MASK}"}}"#)
        );
        assert_eq!(
            mask_sensitive_text("{'api_key': 'abcdefgh1234'}"),
            format!("{{'api_key': '{MASK}'}}")
        );
        // `AUTH` as its own component masks; inside an
        // ordinary word it does not.
        assert_eq!(
            mask_sensitive_text("AUTH=abcdefgh1234 done"),
            format!("AUTH={MASK} done")
        );
        assert_eq!(
            mask_sensitive_text("oauth=abcdefgh1234 done"),
            format!("oauth={MASK} done")
        );
        for text in ["author=alice1234 done", "authority: alice1234 done"] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
        // Cookie values are session credentials; Set-Cookie
        // attributes after the first pair stay readable.
        assert_eq!(
            mask_sensitive_text("Cookie: session=abcdefgh1234; theme=dark"),
            format!("Cookie: session={MASK}; theme={MASK}")
        );
        assert_eq!(
            mask_sensitive_text("Set-Cookie: sid=abcdefgh1234; Path=/; HttpOnly"),
            format!("Set-Cookie: sid={MASK}; Path=/; HttpOnly")
        );
        assert_eq!(
            mask_sensitive_text("cookie: session=\"abcdefgh1234\""),
            format!("cookie: session=\"{MASK}\"")
        );
        // An apostrophe inside a local part and an
        // underscore in an internal hostname are part of
        // the address, not boundaries that unmask it.
        assert_eq!(
            mask_sensitive_text("mail o'brien@example.com today"),
            format!("mail {MASK} today")
        );
        assert_eq!(
            mask_sensitive_text("mail a@my_host.example.com today"),
            format!("mail {MASK} today")
        );
        // A quoting apostrophe stays outside the mask.
        assert_eq!(
            mask_sensitive_text("mail 'a@example.com' today"),
            format!("mail '{MASK}' today")
        );
        // Hyphenated code labels and punctuated bearer
        // tokens mask like their plain spellings.
        assert_eq!(
            mask_sensitive_text("pairing-code: 123456"),
            format!("pairing-code: {MASK}")
        );
        assert_eq!(
            mask_sensitive_text("Authorization: Bearer abcdefgh!ijklmnop done"),
            format!("Authorization: Bearer {MASK} done")
        );
    }

    #[test]
    fn header_json_xml_and_block_shapes_mask() {
        // Quoted JSON header keys: the closing quote before
        // the separator used to let auth/cookie values
        // through verbatim, unlike assignment keys.
        assert_eq!(
            mask_sensitive_text(r#"{"authorization": "abcdefgh12345678"}"#),
            format!(r#"{{"authorization": "{MASK}"}}"#)
        );
        assert_eq!(
            mask_sensitive_text(r#"{"cookie": "session=abcdefgh1234; theme=dark"}"#),
            format!(r#"{{"cookie": "session={MASK}; theme={MASK}"}}"#)
        );
        assert_eq!(
            mask_sensitive_text(r#"{"set-cookie": "sid=abcdefgh1234; Path=/"}"#),
            format!(r#"{{"set-cookie": "sid={MASK}; Path=/"}}"#)
        );
        // A bare cookie value is the credential itself; a
        // short word after the label is prose.
        assert_eq!(
            mask_sensitive_text("Cookie: abcdefgh12345678"),
            format!("Cookie: {MASK}")
        );
        assert_eq!(mask_sensitive_text("cookie: chip"), "cookie: chip");
        // XML element values name no assignment.
        assert_eq!(
            mask_sensitive_text("<password>hunter2xyz</password>"),
            format!("<password>{MASK}</password>")
        );
        assert_eq!(
            mask_sensitive_text("<api_key>abcdefgh1234</api_key>"),
            format!("<api_key>{MASK}</api_key>")
        );
        for text in [
            "<monkey>abcdefgh1234</monkey>",
            "<keyboard>abcdefgh</keyboard>",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
        // Collection and block values hold the secret one
        // level down.
        assert_eq!(
            mask_sensitive_text(r#"{"token": ["abcdefgh1234", "ijklmnop5678"]}"#),
            format!(r#"{{"token": ["{MASK}", "{MASK}"]}}"#)
        );
        assert_eq!(
            mask_sensitive_text("tokens:\n  - abcdefgh1234\n  - ijklmnop5678\nnext: 1"),
            format!("tokens:\n  - {MASK}\n  - {MASK}\nnext: 1")
        );
        assert_eq!(
            mask_sensitive_text("password: |\n  hunter2xyz\nnext: 1"),
            format!("password: |\n  {MASK}\nnext: 1")
        );
        // Shell append, backtick-quoted, and apostrophe
        // carrying values mask whole.
        assert_eq!(
            mask_sensitive_text("TOKEN+=abcdefgh1234 done"),
            format!("TOKEN+={MASK} done")
        );
        assert_eq!(
            mask_sensitive_text("TOKEN=`abcdefgh1234` done"),
            format!("TOKEN=`{MASK}` done")
        );
        assert_eq!(
            mask_sensitive_text("PASSWORD=abc'defghij done"),
            format!("PASSWORD={MASK} done")
        );
    }

    #[test]
    fn scheme_component_and_link_shapes_mask() {
        // Schemes beyond Bearer/Basic name the token after
        // them; Digest/AWS parameter values are credential
        // material wherever they sit in the header.
        assert_eq!(
            mask_sensitive_text("Authorization: Token abcdefgh12345678 done"),
            format!("Authorization: Token {MASK} done")
        );
        assert_eq!(
            mask_sensitive_text("Authorization: ApiKey abcdefgh12345678 done"),
            format!("Authorization: ApiKey {MASK} done")
        );
        assert_eq!(
            mask_sensitive_text(
                "Authorization: Digest username=\"alice\", response=\"0123456789abcdef\""
            ),
            format!("Authorization: Digest username=\"{MASK}\", response=\"{MASK}\"")
        );
        assert_eq!(
            mask_sensitive_text("Bearer: abcdefgh12345678 done"),
            format!("Bearer: {MASK} done")
        );
        assert_eq!(
            mask_sensitive_text("Authorization: Bearer abcdefgh|ijklmnop done"),
            format!("Authorization: Bearer {MASK} done")
        );
        // Short secret names count as their own component
        // only: ordinary words containing them stay.
        for text in [
            "DB_PASS=abcdefgh1234 done",
            "SESSION=abcdefgh1234 done",
            "SESSION_ID=abcdefgh1234 done",
            "BEARER=abcdefgh1234 done",
        ] {
            let (name, _) = text.split_once('=').unwrap();
            assert_eq!(
                mask_sensitive_text(text),
                format!("{name}={MASK} done"),
                "{text}"
            );
        }
        for text in ["passenger=alice1234 done", "sessions=3 done"] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
        // Matrix/fragment link spellings and session/otp
        // parameters carry the same credential as `?token=`.
        assert_eq!(
            mask_sensitive_text("https://x.test/app;jsessionid=abcdefgh1234/home"),
            format!("https://x.test/app;jsessionid={MASK}/home")
        );
        assert_eq!(
            mask_sensitive_text("https://x.test/cb#code=abcdefgh1234&state=xyz"),
            format!("https://x.test/cb#code={MASK}&state=xyz")
        );
        assert_eq!(
            mask_sensitive_text("https://x.test/?otp=123456&pwd=abcdefgh"),
            format!("https://x.test/?otp={MASK}&pwd={MASK}")
        );
        // Underscore code labels and passcode name the code.
        for label in ["pairing_code", "otp code", "auth code", "passcode"] {
            assert_eq!(
                mask_sensitive_text(&format!("{label}: 123456")),
                format!("{label}: {MASK}"),
                "{label}"
            );
        }
        // PGP armor and Stripe test keys are the same shapes
        // as their plainer spellings.
        let pgp = "-----BEGIN PGP PRIVATE KEY BLOCK-----\nsecretbodyline\n-----END PGP PRIVATE KEY BLOCK-----";
        assert_eq!(mask_sensitive_text(pgp), MASK);
        assert_eq!(
            mask_sensitive_text("use sk_test_abcdefgh12345678 now"),
            format!("use {MASK} now")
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
