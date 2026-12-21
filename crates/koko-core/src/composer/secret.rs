//! Pasted-secret detection: provider prefix rules, entropy
//! checks, and the candidate scanners the catch flow runs.

use std::collections::BTreeMap;

use super::utf16_to_byte;

/// Fewer inserted characters than this are never a pasted secret.
pub const SECRET_MIN_INSERT: usize = 16;
/// Send-gate reason while a caught secret awaits a choice.
pub const SECRET_GATE_REASON: &str = "Choose what to do with the key first.";
/// Detection strip title.
pub const SECRET_DETECTED_TITLE: &str = "Looks like an API key.";
/// Detection strip line when no workspace can store the key.
pub const SECRET_NO_WORKSPACE_LINE: &str = "Open a project to store it privately";
/// Keep-as-text button label.
pub const SECRET_KEEP_LABEL: &str = "Keep as text";
/// Store-privately button label.
pub const SECRET_STORE_LABEL: &str = "Store privately";
/// Name-form title.
pub const SECRET_FORM_TITLE: &str = "Store the key privately";
/// Name-form reassurance line.
pub const SECRET_FORM_LINE: &str = "The agent gets the name, never the value";
/// Invalid variable-name line.
pub const SECRET_NAME_INVALID: &str =
    "Use letters, digits and underscores, and start with a letter.";
/// Env files the store form offers.
pub const SECRET_FILES: [&str; 2] = [".env.local", ".env"];

/// A caught secret. Ranges are UTF-16 offsets (editor offsets);
/// `start..end` covers an assignment prefix and quotes when
/// present, `value_start..value_end` is the secret itself. The
/// value lives only in memory until the user chooses; `Debug`
/// redacts it and no error or gate reason ever carries it.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretMatch {
    /// Replacement range start (UTF-16).
    pub start: usize,
    /// Replacement range end (UTF-16).
    pub end: usize,
    /// Secret value start (UTF-16).
    pub value_start: usize,
    /// Secret value end (UTF-16).
    pub value_end: usize,
    /// The secret itself.
    pub value: String,
    /// Provider label (`Anthropic`, `a key`, ...).
    pub provider: &'static str,
    /// Variable name to store under.
    pub name: String,
}

impl std::fmt::Debug for SecretMatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SecretMatch")
            .field("start", &self.start)
            .field("end", &self.end)
            .field("value_start", &self.value_start)
            .field("value_end", &self.value_end)
            .field("value", &"<redacted>")
            .field("provider", &self.provider)
            .field("name", &self.name)
            .finish()
    }
}

/// Whether a workspace project can store a caught secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspacePresence {
    /// A project workspace is open.
    Present,
    /// No project workspace is open.
    Absent,
}

impl SecretMatch {
    /// Detection strip second line.
    #[must_use]
    pub fn detected_line(&self, workspace: WorkspacePresence) -> String {
        if workspace == WorkspacePresence::Present {
            let mut provider = self.provider.to_string();
            if let Some(first) = provider.get_mut(0..1) {
                first.make_ascii_uppercase();
            }
            format!("{provider}, pasted just now")
        } else {
            SECRET_NO_WORKSPACE_LINE.to_string()
        }
    }

    /// The `$NAME` token the stored secret becomes.
    #[must_use]
    pub fn stored_token(&self, name: &str) -> String {
        format!("${name}")
    }

    /// Replaces the caught range in `text` with the stored
    /// `$NAME` token, padding with spaces where neighbours are
    /// not whitespace.
    #[must_use]
    pub fn replace_with_stored(&self, text: &str, name: &str) -> String {
        let start_byte = utf16_to_byte(text, self.start);
        // An inverted range must not duplicate the text
        // between end and start (the secret included) into
        // the stored draft; it replaces nothing, like the
        // completion trigger's clamped range.
        let end_byte = utf16_to_byte(text, self.end).max(start_byte);
        let token = self.stored_token(name);
        let lead = if start_byte > 0 && !text[..start_byte].ends_with(|c: char| c.is_whitespace()) {
            " "
        } else {
            ""
        };
        let trail = if end_byte < text.len()
            && !text[end_byte..].starts_with(|c: char| c.is_whitespace())
        {
            " "
        } else {
            ""
        };
        format!(
            "{}{lead}{token}{trail}{}",
            &text[..start_byte],
            &text[end_byte..]
        )
    }
}

/// Shannon entropy in bits per character.
#[must_use]
pub fn secret_entropy(text: &str) -> f64 {
    if text.is_empty() {
        return 0.0;
    }
    let mut counts: BTreeMap<char, u32> = BTreeMap::new();
    let mut total = 0u32;
    for ch in text.chars() {
        *counts.entry(ch).or_default() += 1;
        total += 1;
    }
    counts.values().fold(0.0, |bits, count| {
        let p = f64::from(*count) / f64::from(total);
        bits - p * p.log2()
    })
}

fn is_sha(value: &str) -> bool {
    matches!(value.len(), 40 | 64) && value.chars().all(|c| c.is_ascii_hexdigit())
}

fn is_uuid(value: &str) -> bool {
    let parts: Vec<&str> = value.split('-').collect();
    parts.len() == 5
        && [8, 4, 4, 4, 12]
            .iter()
            .zip(&parts)
            .all(|(len, part)| part.len() == *len && part.chars().all(|c| c.is_ascii_hexdigit()))
}

fn is_test_key(value: &str) -> bool {
    let lower = value.to_lowercase();
    lower.starts_with("sk_test_")
        || lower.starts_with("pk_test_")
        || lower.starts_with("pk_live_")
        || lower.starts_with("rk_test_")
        || lower.starts_with("sk-test")
}

/// A long value that looks random: hex above 3 bits/char,
/// anything else above 4. Paths, URLs, SHAs and UUIDs never are.
#[must_use]
pub fn secret_looks_random(value: &str) -> bool {
    if is_sha(value) || is_uuid(value) || is_test_key(value) {
        return false;
    }
    let lower = value.to_lowercase();
    // A backslash anywhere reads as a Windows path, not a
    // key: `C:\Users\…\random-looking-folder` assigned to a
    // key-ish name is still a path.
    if lower.contains("://") || value.starts_with(['~', '.', '\\']) || value.contains('\\') {
        return false;
    }
    let base64ish = !value.is_empty()
        && value
            .trim_end_matches('=')
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '/')
        && value.len() - value.trim_end_matches('=').len() <= 2;
    if value.contains('/') && !base64ish {
        return false;
    }
    let hex = value.chars().all(|c| c.is_ascii_hexdigit());
    secret_entropy(value) >= if hex { 3.0 } else { 4.0 }
}

/// A valid variable name from anything name-like (`apiKey` →
/// `API_KEY`). None when nothing usable remains.
#[must_use]
pub fn to_env_name(raw: &str) -> Option<String> {
    let mut spaced = String::new();
    let chars: Vec<char> = raw.chars().collect();
    for (index, ch) in chars.iter().enumerate() {
        let previous = index.checked_sub(1).map(|at| chars[at]);
        // `apiKey` splits at the rise; `APIKey` splits
        // before the last acronym letter, where the next
        // letter drops back to lowercase.
        let acronym_edge = ch.is_ascii_uppercase()
            && previous.is_some_and(|prev| prev.is_ascii_uppercase())
            && chars.get(index + 1).is_some_and(char::is_ascii_lowercase);
        if ch.is_ascii_uppercase()
            && (acronym_edge
                || previous.is_some_and(|prev| prev.is_ascii_lowercase() || prev.is_ascii_digit()))
        {
            spaced.push('_');
        }
        spaced.push(*ch);
    }
    let mut name = String::new();
    let mut last_underscore = true;
    for ch in spaced.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            name.push(ch.to_ascii_uppercase());
            last_underscore = ch == '_';
        } else if !last_underscore {
            name.push('_');
            last_underscore = true;
        }
    }
    let name = name.trim_matches('_').to_string();
    if name.is_empty() || name.len() > 128 {
        return None;
    }
    if name.starts_with(|c: char| c.is_ascii_digit()) {
        // The `_` prefix counts toward the 128-char limit
        // `valid_env_name` enforces; never hand back a name
        // that validation would reject.
        (name.len() < 128).then(|| format!("_{name}"))
    } else {
        Some(name)
    }
}

/// Whether `name` is a valid stored variable name.
#[must_use]
pub fn valid_env_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name.starts_with(|c: char| c.is_ascii_uppercase() || c == '_')
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

pub(super) struct SecretCandidate {
    pub(super) value_start: usize,
    pub(super) value_end: usize,
    pub(super) provider: &'static str,
    pub(super) name: String,
    pub(super) assignment_start: Option<usize>,
    pub(super) assignment_name: Option<String>,
}

fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

fn boundary_ok(text: &str, at: usize) -> bool {
    text[..at]
        .chars()
        .next_back()
        .is_none_or(|c| !is_token_char(c))
}

fn consume_token(text: &str, from: usize, extra: impl Fn(char) -> bool) -> usize {
    let mut end = from;
    for (offset, ch) in text[from..].char_indices() {
        if extra(ch) {
            end = from + offset + ch.len_utf8();
        } else {
            break;
        }
    }
    end
}

fn generic_env_name(name: &str) -> bool {
    let stripped = name.strip_prefix("API_").unwrap_or(name);
    matches!(
        stripped,
        "KEY" | "TOKEN" | "SECRET" | "PASSWORD" | "PASSWD" | "CREDENTIAL" | "CREDENTIALS"
    )
}

/// The `NAME=` (or `export NAME: "`) right before `at`, with
/// where it starts; None when the value stands alone.
pub(super) fn assignment_before(text: &str, at: usize) -> Option<(Option<String>, usize)> {
    let window_start = text[..at]
        .char_indices()
        .rev()
        .nth(199)
        .map_or(0, |(index, _)| index);
    let lead = &text[window_start..at];
    let trimmed = lead.trim_end_matches(['"', '\'']);
    let separator_at = trimmed.rfind(['=', ':'])?;
    let separator = trimmed[separator_at..].chars().next()?;
    let after_separator = &trimmed[separator_at + separator.len_utf8()..];
    if !after_separator.trim().is_empty() {
        return None;
    }
    let before = &trimmed[..separator_at];
    let name_end = before
        .char_indices()
        .rev()
        .find(|(_, c)| !c.is_whitespace())
        .map(|(index, c)| index + c.len_utf8())?;
    let name_start = before[..name_end]
        .char_indices()
        .rev()
        .find(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')))
        .map_or(0, |(index, c)| index + c.len_utf8());
    let raw = &before[name_start..name_end];
    if raw.is_empty() || !raw.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    let lower = raw.to_lowercase();
    let looks_like_variable = raw.contains(['_', '.', '-'])
        || [
            "key",
            "token",
            "secret",
            "passw",
            "credential",
            "auth",
            "api",
        ]
        .iter()
        .any(|word| lower.contains(word))
        || (separator == '='
            && raw.len() >= 3
            && raw
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()));
    if !looks_like_variable {
        return None;
    }
    let mut start = window_start + name_start;
    let export_prefix = &before[..name_start];
    if export_prefix.trim_end().ends_with("export")
        && let Some(export_at) = export_prefix.rfind("export")
        // `export` must be its own word: in `notexport
        // NAME=…` the replacement range starting inside
        // `notexport` would leave a stray `not` behind.
        && export_prefix[..export_at]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_')
    {
        start = window_start + export_at;
    }
    let name = to_env_name(raw).filter(|name| !generic_env_name(name));
    Some((name, start))
}

pub(super) fn prefix_candidates(text: &str) -> Vec<SecretCandidate> {
    let mut out: Vec<SecretCandidate> = Vec::new();
    let mut push = |start: usize, end: usize, provider: &'static str, name: &str| {
        if end > start && boundary_ok(text, start) && !is_test_key(&text[start..end]) {
            out.push(SecretCandidate {
                value_start: start,
                value_end: end,
                provider,
                name: name.to_string(),
                assignment_start: None,
                assignment_name: None,
            });
        }
    };
    for (index, _) in text.char_indices() {
        let rest = &text[index..];
        if let Some(after) = rest.strip_prefix("sk-ant-") {
            let end = consume_token(text, index + "sk-ant-".len(), is_token_char);
            if after.len() >= 80 && end - index >= "sk-ant-".len() + 80 {
                push(index, end, "Anthropic", "ANTHROPIC_API_KEY");
            }
        } else if rest.starts_with("sk-") && !rest.starts_with("sk-test") {
            let mut body_at = index + 3;
            for prefix in ["proj-", "svcacct-", "admin-"] {
                if rest[3..].starts_with(prefix) {
                    body_at += prefix.len();
                    break;
                }
            }
            let end = consume_token(text, body_at, is_token_char);
            if end - body_at >= 40 {
                push(index, end, "OpenAI", "OPENAI_API_KEY");
            }
        }
        if rest.len() >= 4
            && rest.starts_with("gh")
            // Byte check, not `rest[3..]`: a multibyte char at
            // byte 2 (`ghé…`) makes 3 a non-boundary slice.
            && rest.as_bytes().get(3) == Some(&b'_')
            && matches!(rest.as_bytes()[2], b'p' | b'o' | b'u' | b's' | b'r')
        {
            let end = consume_token(text, index + 4, |c| c.is_ascii_alphanumeric());
            if end - (index + 4) >= 36 {
                push(index, end, "GitHub", "GITHUB_TOKEN");
            }
        }
        if rest.starts_with("github_pat_") {
            let end = consume_token(text, index + 11, |c| c.is_ascii_alphanumeric() || c == '_');
            if end - (index + 11) >= 60 {
                push(index, end, "GitHub", "GITHUB_TOKEN");
            }
        }
        if rest.starts_with("AKIA") || rest.starts_with("ASIA") {
            let end = index + 20;
            if end <= text.len()
                // Fixed-width slice: `end` can land inside a
                // multibyte char, which is not a key body.
                && text.is_char_boundary(end)
                && text[index + 4..end]
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
                && text[end..]
                    .chars()
                    .next()
                    .is_none_or(|c| !c.is_ascii_alphanumeric())
            {
                push(index, end, "AWS", "AWS_ACCESS_KEY_ID");
            }
        }
        more_prefix_candidates(text, index, rest, &mut push);
    }
    out
}

fn more_prefix_candidates(
    text: &str,
    index: usize,
    rest: &str,
    push: &mut impl FnMut(usize, usize, &'static str, &str),
) {
    if rest.starts_with("xox")
        && rest.len() >= 5
        // Byte check, not `rest[4..]`: `xoxé…` slices inside é.
        && rest.as_bytes().get(4) == Some(&b'-')
        && matches!(rest.as_bytes()[3], b'a' | b'b' | b'p' | b'o' | b's' | b'r')
    {
        let end = consume_token(text, index + 5, |c| c.is_ascii_alphanumeric() || c == '-');
        if end - (index + 5) >= 10 {
            push(index, end, "Slack", "SLACK_BOT_TOKEN");
        }
    }
    if rest.starts_with("glpat-") {
        let end = consume_token(text, index + 6, is_token_char);
        if end - (index + 6) >= 20 {
            push(index, end, "GitLab", "GITLAB_TOKEN");
        }
    }
    if rest.starts_with("sk_live_") {
        let end = consume_token(text, index + 8, |c| c.is_ascii_alphanumeric());
        if end - (index + 8) >= 24 {
            push(index, end, "Stripe", "STRIPE_SECRET_KEY");
        }
    }
    if rest.starts_with("rk_live_") {
        let end = consume_token(text, index + 8, |c| c.is_ascii_alphanumeric());
        if end - (index + 8) >= 24 {
            push(index, end, "Stripe", "STRIPE_RESTRICTED_KEY");
        }
    }
    if rest.starts_with("AIza") {
        let end = index + 39;
        if end <= text.len()
            && text.is_char_boundary(end)
            && text[index + 4..end].chars().all(is_token_char)
            && text[end..].chars().next().is_none_or(|c| !is_token_char(c))
        {
            push(index, end, "Google", "GOOGLE_API_KEY");
        }
    }
}

pub(super) fn pem_candidate(text: &str) -> Option<SecretCandidate> {
    // The header must name a private key directly: a
    // certificate block in front of a key must not be
    // swallowed into the secret value, so a `BEGIN` whose
    // label runs into another block is skipped, not matched
    // against a later `PRIVATE KEY-----`.
    let mut from = 0;
    let (begin, header_end) = loop {
        let begin = from + text[from..].find("-----BEGIN ")?;
        let header = text[begin..].find("PRIVATE KEY-----")?;
        let label = &text[begin + "-----BEGIN ".len()..begin + header];
        if !label.contains('-') && !label.contains('\n') {
            break (begin, begin + header + "PRIVATE KEY-----".len());
        }
        from = begin + "-----BEGIN ".len();
    };
    let end = text[header_end..]
        .find("-----END ")
        .and_then(|offset| {
            let end_start = header_end + offset;
            text[end_start..]
                .find("PRIVATE KEY-----")
                .map(|inner| end_start + inner + "PRIVATE KEY-----".len())
        })
        .unwrap_or(text.len());
    let value = text[begin..end].trim_end();
    Some(SecretCandidate {
        value_start: begin,
        value_end: begin + value.len(),
        provider: "a private key",
        name: "PRIVATE_KEY".to_string(),
        assignment_start: None,
        assignment_name: None,
    })
}

pub(super) fn jwt_candidate(text: &str) -> Option<SecretCandidate> {
    for (index, _) in text.match_indices("eyJ") {
        if !boundary_ok(text, index) {
            continue;
        }
        let mut segments = Vec::new();
        let mut cursor = index;
        for _ in 0..3 {
            let end = consume_token(text, cursor, is_token_char);
            segments.push(&text[cursor..end]);
            cursor = end;
            if segments.len() < 3 {
                if text[cursor..].starts_with('.') {
                    cursor += 1;
                } else {
                    break;
                }
            }
        }
        // An empty signature (`alg: none`) still carries
        // the claims; only a short non-empty third segment
        // reads as something else.
        if segments.len() == 3
            && segments[0].len() >= 13
            && segments[1].starts_with("eyJ")
            && segments[1].len() >= 13
            && (segments[2].is_empty() || segments[2].len() >= 10)
            && (cursor - index >= 100 || (segments[2].is_empty() && cursor - index >= 60))
        {
            return Some(SecretCandidate {
                value_start: index,
                value_end: cursor,
                provider: "a JWT",
                name: "JWT".to_string(),
                assignment_start: None,
                assignment_name: None,
            });
        }
    }
    None
}

fn placeholder_password(password: &str) -> bool {
    // Variable references check the raw spelling: percent
    // decoding would eat `%DB` in `%DB_PASSWORD%` as an
    // escape before the placeholder shape could match.
    if (password.starts_with('%') && password.ends_with('%') && password.len() > 2)
        || (password.starts_with('$')
            && password[1..]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_'))
    {
        return true;
    }
    let decoded = percent_decode(password);
    let lower = decoded.to_lowercase();
    matches!(
        lower.as_str(),
        "password"
            | "password123"
            | "passwd"
            | "pass"
            | "letmein"
            | "admin"
            | "default"
            | "secret"
            | "changeme"
            | "change-me"
            | "example"
            | "redacted"
            | "placeholder"
            | "user"
            | "test"
    ) || (lower.len() >= 3 && lower.chars().all(|c| c == 'x'))
        || (!lower.is_empty() && lower.chars().all(|c| c == '*'))
        || (lower.starts_with('<') && lower.ends_with('>'))
        || (lower.starts_with("${") && lower.ends_with('}'))
        || (lower.starts_with("{{") && lower.ends_with("}}"))
        || lower.starts_with("your")
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[index + 1..index + 3])
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            out.push(byte);
            index += 3;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(super) fn url_candidate(text: &str) -> Option<SecretCandidate> {
    for (scheme_end, _) in text.match_indices("://") {
        let scheme_start = text[..scheme_end]
            .char_indices()
            .rev()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-')))
            .map_or(0, |(index, c)| index + c.len_utf8());
        let scheme = &text[scheme_start..scheme_end];
        if scheme.is_empty()
            || !scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            || !boundary_ok(text, scheme_start)
        {
            continue;
        }
        let rest = &text[scheme_end + 3..];
        let mut url_len = rest
            .char_indices()
            .find(|(_, c)| c.is_whitespace())
            .map_or(rest.len(), |(index, _)| index);
        // Sentence punctuation around a pasted URL is not
        // part of the stored value: `(see https://…/x).`
        // stores the URL, not `…/x).`. A closing bracket
        // with its opener inside the URL stays.
        while url_len > 0 {
            let tail = rest[..url_len].chars().next_back().unwrap_or_default();
            let opener = match tail {
                ')' => Some('('),
                ']' => Some('['),
                '}' => Some('{'),
                _ => None,
            };
            let trim = matches!(tail, '.' | ',' | ';' | '!' | '?' | '"' | '\'')
                || opener.is_some_and(|open| !rest[..url_len].contains(open));
            if !trim {
                break;
            }
            url_len -= tail.len_utf8();
        }
        let url = &rest[..url_len];
        // Credentials live in the authority only: an `@` in
        // the path/query (`host:8080/@user`) is not userinfo,
        // and the port colon is not a password separator.
        let authority = url.split(['/', '?', '#']).next().unwrap_or_default();
        let Some(at) = authority.rfind('@') else {
            continue;
        };
        let Some(colon) = authority[..at].find(':') else {
            continue;
        };
        let password = &authority[colon + 1..at];
        if password.is_empty() || placeholder_password(password) {
            continue;
        }
        let name = if matches!(
            scheme.to_lowercase().as_str(),
            "postgres" | "postgresql" | "mysql" | "mongodb" | "redis" | "amqp"
        ) {
            "DATABASE_URL"
        } else {
            "SERVICE_URL"
        };
        return Some(SecretCandidate {
            value_start: scheme_start,
            value_end: scheme_end + 3 + url_len,
            provider: "a service URL",
            name: name.to_string(),
            assignment_start: None,
            assignment_name: None,
        });
    }
    None
}

/// Whether `raw_name` ends in a secret suffix as a name
/// component (`API_KEY`, `apiKey`) or a known compound
/// (`APIKEY`, `AUTHTOKEN`): `KEY` buried in `MONKEY`/
/// `TURKEY` is an ordinary word, however random its value.
fn secret_name_component(raw_name: &str) -> bool {
    const SUFFIXES: [&str; 7] = [
        "KEY",
        "TOKEN",
        "SECRET",
        "PASSWORD",
        "PASSWD",
        "CREDENTIAL",
        "CREDENTIALS",
    ];
    const COMPOUNDS: [&str; 11] = [
        "APIKEY",
        "SECRETKEY",
        "ACCESSKEY",
        "PRIVATEKEY",
        "AUTHKEY",
        "PASSKEY",
        "AUTHTOKEN",
        "ACCESSTOKEN",
        "REFRESHTOKEN",
        "CLIENTSECRET",
        "USERPASSWORD",
    ];
    let upper = raw_name.to_uppercase();
    SUFFIXES.iter().any(|suffix| {
        if !upper.ends_with(suffix) {
            return false;
        }
        let before = &raw_name[..raw_name.len() - suffix.len()];
        match before.chars().next_back() {
            None | Some('_') => true,
            Some(prev) => {
                let suffix_first = raw_name[before.len()..].chars().next().unwrap_or_default();
                (prev.is_ascii_lowercase() && suffix_first.is_ascii_uppercase())
                    || COMPOUNDS.iter().any(|compound| upper.ends_with(compound))
            }
        }
    })
}

pub(super) fn assignment_candidate(text: &str) -> Option<SecretCandidate> {
    for (index, _) in text.char_indices() {
        if !boundary_ok(text, index) {
            continue;
        }
        let rest = &text[index..];
        let name_len = rest
            .char_indices()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_'))
            .map_or(rest.len(), |(offset, _)| offset);
        if name_len == 0 {
            continue;
        }
        let raw_name = &rest[..name_len];
        // A digit-led name is not an environment variable.
        if raw_name.starts_with(|c: char| c.is_ascii_digit()) {
            continue;
        }
        if !secret_name_component(raw_name) {
            continue;
        }
        let skip_ws = |from: usize| {
            from + text[from..]
                .char_indices()
                .find(|(_, c)| !c.is_whitespace())
                .map_or(text.len() - from, |(offset, _)| offset)
        };
        let mut cursor = skip_ws(index + name_len);
        // A quoted key (`{"api_key": "…"}`) puts its closing
        // quote between the name and the separator; a pasted
        // JSON config slipped past the catch entirely.
        let key_quote = text[cursor..]
            .chars()
            .next()
            .filter(|c| *c == '"' || *c == '\'');
        if let Some(quote) = key_quote {
            cursor = skip_ws(cursor + quote.len_utf8());
        }
        let Some(separator) = text[cursor..].chars().next() else {
            continue;
        };
        if separator != '=' && separator != ':' {
            continue;
        }
        cursor = skip_ws(cursor + separator.len_utf8());
        let quote = text[cursor..]
            .chars()
            .next()
            .filter(|c| *c == '"' || *c == '\'');
        let value_start = cursor + quote.map_or(0, char::len_utf8);
        let mut value_end = consume_token(text, value_start, |c| {
            !c.is_whitespace() && c != '"' && c != '\''
        });
        // Unquoted, trailing code/sentence punctuation
        // (`TOKEN=…;`, `…,)`) is not part of the value.
        if quote.is_none() {
            while value_end > value_start
                && matches!(
                    text[..value_end].chars().next_back(),
                    Some(';' | ',' | ')' | ']' | '}' | '>')
                )
            {
                value_end -= 1;
            }
        }
        let value = &text[value_start..value_end];
        if value.len() < 32 || !secret_looks_random(value) {
            continue;
        }
        let name = to_env_name(raw_name).unwrap_or_else(|| "API_KEY".to_string());
        // Replacing a quoted-key assignment must take its
        // opening quote too, or a stray `"` is left behind.
        let assignment_start = match key_quote {
            Some(quote) if text[..index].ends_with(quote) => index - quote.len_utf8(),
            _ => index,
        };
        return Some(SecretCandidate {
            value_start,
            value_end,
            provider: "a key",
            name: name.clone(),
            assignment_start: Some(assignment_start),
            assignment_name: Some(name),
        });
    }
    None
}
