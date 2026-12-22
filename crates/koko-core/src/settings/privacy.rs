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
    "shpca_",
    "shppa_",
    "shpss_",
    "pypi-",
    "dop_v1_",
    "doo_v1_",
    "dor_v1_",
    // Google OAuth client secrets, age secret keys, SendGrid,
    // Groq, xAI, GitLab runner tokens, Square, Amazon MWS,
    // Facebook page tokens, and Sentry auth tokens: each
    // prefix is distinctive enough not to collide with an
    // ordinary identifier (unlike `hf_`/`npm_`, left out).
    "GOCSPX-",
    "AGE-SECRET-KEY-",
    "SG.",
    "gsk_",
    "xai-",
    "glrt-",
    "sq0atp-",
    "sq0csp-",
    "amzn.mws.",
    "EAACEdEose0cBA",
    "sntrys_",
    "xoxe-",
    // Docker Hub, Linear, Supabase, PlanetScale, New
    // Relic, Grafana, Postman, Notion, Figma, Render,
    // and Heroku tokens: each prefix names its provider
    // outright, so a plausible body is the credential.
    "dckr_pat_",
    "lin_api_",
    "sbp_",
    "pscale_tkn_",
    "pscale_pw_",
    "NRAK-",
    "glsa_",
    "PMAK-",
    "ntn_",
    "figd_",
    "rnd_",
    "HRKU-",
    // Tailscale auth/api/client keys, Contentful
    // personal access tokens, Plaid access tokens,
    // and Doppler service/personal/config tokens:
    // each prefix names its provider and purpose.
    "tskey-api-",
    "tskey-auth-",
    "tskey-client-",
    "CFPAT-",
    "access-production-",
    "access-sandbox-",
    "access-development-",
    "dp.st.",
    "dp.pt.",
    "dp.ct.",
    "dp.scim.",
    "dp.audit.",
    "dp.sa.",
    // GitLab's remaining token families (deploy, CI
    // build, agent, SCIM, feed, incoming-mail), Matrix
    // access tokens, Sourcegraph, Buildkite, CircleCI,
    // Pinecone, LangSmith, Tavily, Perplexity, Sentry
    // user tokens, and NIP-49 encrypted Nostr keys:
    // each prefix names its provider and purpose.
    "gldt-",
    "glcbt-",
    "glagent-",
    "glsoat-",
    "glft-",
    "glimt-",
    "syt_",
    "sgp_",
    "sgph_",
    "bkua_",
    "CCIPAT_",
    "pcsk_",
    "lsv2_pt_",
    "lsv2_sk_",
    "tvly-",
    "pplx-",
    "sntryu_",
    "ncryptsec1",
    // Supabase secret keys (the `sb_publishable_…`
    // spelling is public and stays), Brevo API keys,
    // and PubNub secret keys (the `sub-c-`/`pub-c-`
    // spellings are public and stay): each prefix
    // names its provider and purpose.
    "sb_secret_",
    "xkeysib-",
    "sec-c-",
    // Cerebras, Jina, RunPod, Cloudflare API/user
    // tokens, Deno Deploy, and Xata keys: each
    // prefix names its provider outright.
    "csk-",
    "jina_",
    "rpa_",
    "cfat_",
    "cfut_",
    "ddp_",
    "xau_",
];

/// Prefixes that collide with ordinary identifiers at a
/// short body (`hf_…`, `npm_…`): only a full-length body
/// is the credential, so each carries its own floor.
const KEY_PREFIXES_LONG: &[(&str, usize)] = &[
    ("hf_", 30),
    ("npm_", 30),
    // HashiCorp Vault service/batch tokens, Databricks
    // personal access tokens, Bitcoin extended private
    // keys (`xpub…` is public and stays), Atlassian API
    // tokens.
    ("hvs.", 16),
    ("hvb.", 16),
    ("dapi", 32),
    ("xprv", 40),
    ("ATATT", 20),
    // Replicate tokens (`r8_…`): the prefix is two
    // characters of ordinary identifier, so only the
    // full-length body counts.
    ("r8_", 30),
    // 1Password service-account tokens (`ops_eyJ…`)
    // and Square access tokens (`EAAA…`): the
    // prefixes are ordinary letter runs, so only a
    // full-length body is the credential.
    ("ops_", 30),
    ("EAAA", 56),
    // Fireworks keys (`fw_…`) and the SLIP-132 extended
    // private keys (`zprv…`/`yprv…`/`tprv…` and kin;
    // the `…pub` spellings are public and stay): the
    // prefixes open ordinary identifiers, so only a
    // full-length body is the credential.
    ("fw_", 24),
    ("yprv", 40),
    ("zprv", 40),
    ("tprv", 40),
    ("uprv", 40),
    ("vprv", 40),
    ("Yprv", 40),
    ("Zprv", 40),
    ("Uprv", 40),
    ("Vprv", 40),
    // PostHog personal API keys (`phc_…` project keys
    // are public and stay), Pulumi access tokens,
    // SonarQube user/global tokens, WooCommerce
    // consumer keys/secrets, and generic `sk_…`
    // secret keys: the prefixes open ordinary
    // identifiers, so only a full-length body counts.
    ("phx_", 24),
    ("pul-", 32),
    ("sqa_", 32),
    ("squ_", 32),
    ("ck_", 32),
    ("cs_", 32),
    ("sk_", 30),
    // Voyage AI keys (`pa-…`) and Modal token
    // ids/secrets (`ak-…`/`as-…`): the prefixes
    // open ordinary identifiers (`pa-1234`,
    // `ak-47`), so only a full-length body counts.
    ("pa-", 30),
    ("ak-", 20),
    ("as-", 30),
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
    provider_shape_ranges(text, &mut ranges);
    financial_ranges(text, &mut ranges);
    email_ranges(text, &mut ranges);
    assignment_ranges(text, &mut ranges);
    pairing_code_ranges(text, &mut ranges);
    recovery_code_ranges(text, &mut ranges);
    link_param_ranges(text, &mut ranges);
    named_value_ranges(text, &mut ranges);
    mnemonic_ranges(text, &mut ranges);
    auth_ranges(text, &mut ranges);
    digest_ranges(text, &mut ranges);
    cookie_ranges(text, &mut ranges);
    url_userinfo_ranges(text, &mut ranges);
    cli_user_ranges(text, &mut ranges);
    cli_secret_ranges(text, &mut ranges);
    network_device_ranges(text, &mut ranges);
    webhook_ranges(text, &mut ranges);
    hash_ranges(text, &mut ranges);
    path_token_ranges(text, &mut ranges);
    structured_token_ranges(text, &mut ranges);
    jwt_ranges(text, &mut ranges);
    pem_ranges(text, &mut ranges);
    xml_ranges(text, &mut ranges);
    builder_append_ranges(text, &mut ranges);
    wifi_qr_ranges(text, &mut ranges);
    stdin_secret_ranges(text, &mut ranges);
    password_command_ranges(text, &mut ranges);
    terraform_block_ranges(text, &mut ranges);
    encoded_separator_ranges(text, &mut ranges);
    obfuscated_name_ranges(text, &mut ranges);
    setter_call_ranges(text, &mut ranges);
    labelled_identifier_ranges(text, &mut ranges);
    pgpass_ranges(text, &mut ranges);
    ansible_vault_ranges(text, &mut ranges);
    credential_call_ranges(text, &mut ranges);
    split_name_ranges(text, &mut ranges);
    tuple_pair_ranges(text, &mut ranges);
    set_password_ranges(text, &mut ranges);
    secret_code_ranges(text, &mut ranges);
    quoted_credentials_ranges(text, &mut ranges);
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
    for (prefix, min_body) in KEY_PREFIXES
        .iter()
        .map(|prefix| (*prefix, 8))
        .chain(KEY_PREFIXES_LONG.iter().copied())
    {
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
            // The prefix needs a boundary: ordinary
            // words ending in the same letters
            // (`risk-management`, `--ask-vault-pass`)
            // are not `sk-` keys. A quote, `=`, `:`,
            // or `_` before it still claims the key.
            let boundary = text[..start]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_ascii_alphanumeric());
            if boundary && end - body_start >= min_body {
                ranges.push(SensitiveRange { start, end });
            }
            from = start + prefix.len();
        }
    }
}

/// Provider credentials whose shape is more than a
/// prefix: Airtable personal access tokens
/// (`pat<14>.<secret>`), PASETO local tokens
/// (`v4.local.…`, encrypted, unlike the signed
/// `v4.public.…`), and Bitcoin WIF private keys
/// (51-52 base58 characters opening `5`/`K`/`L`).
fn provider_shape_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let boundary = |at: usize| {
        text[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_')
    };
    // Airtable: `pat` alone is an ordinary word start
    // (`pattern…`); the dot after a 14-character id is
    // the shape.
    let mut from = 0;
    while let Some(at) = text[from..].find("pat") {
        let start = from + at;
        let dot = start + 3 + 14;
        if boundary(start)
            && text[start + 3..]
                .get(..14)
                .is_some_and(|id| id.chars().all(|c| c.is_ascii_alphanumeric()))
            && text[dot..].starts_with('.')
        {
            let body = &text[dot + 1..];
            let len = body
                .char_indices()
                .find(|(_, c)| !is_token_char(*c))
                .map_or(body.len(), |(i, _)| i);
            if len >= 8 {
                ranges.push(SensitiveRange {
                    start,
                    end: dot + 1 + len,
                });
            }
        }
        from = start + 3;
    }
    // PASETO local tokens, any version.
    for version in ["v1.local.", "v2.local.", "v3.local.", "v4.local."] {
        let mut from = 0;
        while let Some(at) = text[from..].find(version) {
            let start = from + at;
            let body = &text[start + version.len()..];
            let len = body
                .char_indices()
                .find(|(_, c)| !is_token_char(*c))
                .map_or(body.len(), |(i, _)| i);
            if boundary(start) && len >= 20 {
                ranges.push(SensitiveRange {
                    start,
                    end: start + version.len() + len,
                });
            }
            from = start + version.len();
        }
    }
    // WIF private keys: base58 has no `0`/`O`/`I`/`l`,
    // and the length is fixed, so a word that merely
    // starts with `5`/`K`/`L` never qualifies.
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if matches!(bytes[at], b'5' | b'K' | b'L') && boundary(at) {
            let mut end = at;
            while end < bytes.len()
                && (bytes[end].is_ascii_alphanumeric()
                    && !matches!(bytes[end], b'0' | b'O' | b'I' | b'l'))
            {
                end += 1;
            }
            if (51..=52).contains(&(end - at))
                && text[end..]
                    .chars()
                    .next()
                    .is_none_or(|c| !c.is_ascii_alphanumeric())
            {
                ranges.push(SensitiveRange { start: at, end });
            }
            at = end.max(at + 1);
        } else {
            at += 1;
        }
    }
    provider_exact_ranges(text, ranges);
}

/// Exact-shape provider tokens: Twilio/Mailgun hex
/// bodies, Mailchimp datacenter suffixes, Asana and
/// `HubSpot` tokens, Resend and legacy Notion secrets,
/// and Firebase server keys.
fn provider_exact_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let boundary = |at: usize| {
        text[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_')
    };
    // Exact-shape provider tokens: a fixed-length hex
    // body is the credential, so a shorter or longer
    // run is an ordinary identifier and stays.
    let hex_run = |from: usize| {
        text[from..]
            .char_indices()
            .find(|(_, c)| !c.is_ascii_hexdigit())
            .map_or(text.len() - from, |(i, _)| i)
    };
    let exact_hex = |start: usize, body_at: usize, len: usize, ranges: &mut Vec<SensitiveRange>| {
        if hex_run(body_at) == len {
            ranges.push(SensitiveRange {
                start,
                end: body_at + len,
            });
        }
    };
    // Twilio API key SIDs (`SK` + 32 hex) and Mailgun
    // keys (`key-` + 32 hex; `pubkey-` is public and
    // its boundary keeps it out).
    for prefix in ["SK", "key-"] {
        let mut from = 0;
        while let Some(at) = text[from..].find(prefix) {
            let start = from + at;
            if boundary(start) {
                exact_hex(start, start + prefix.len(), 32, ranges);
            }
            from = start + prefix.len();
        }
    }
    // Mailchimp keys: 32 hex, then the datacenter
    // suffix (`-us14`) that no bare hex digest carries.
    let mut from = 0;
    while let Some(at) = text[from..].find("-us") {
        let suffix = from + at;
        let digits = text[suffix + 3..]
            .char_indices()
            .find(|(_, c)| !c.is_ascii_digit())
            .map_or(text.len() - suffix - 3, |(i, _)| i);
        if (1..=2).contains(&digits) && suffix >= 32 {
            let start = suffix - 32;
            // `start` is arithmetic, not a found index:
            // it can land inside a multibyte character.
            if text.is_char_boundary(start) && boundary(start) && hex_run(start) == 32 {
                ranges.push(SensitiveRange {
                    start,
                    end: suffix + 3 + digits,
                });
            }
        }
        from = suffix + 3;
    }
    // Asana personal access tokens (`1/<id>:<32 hex>`).
    let mut from = 0;
    while let Some(at) = text[from..].find("1/") {
        let start = from + at;
        let id_len = text[start + 2..]
            .char_indices()
            .find(|(_, c)| !c.is_ascii_digit())
            .map_or(text.len() - start - 2, |(i, _)| i);
        if boundary(start) && id_len >= 10 && text[start + 2 + id_len..].starts_with(':') {
            exact_hex(start, start + 3 + id_len, 32, ranges);
        }
        from = start + 2;
    }
    provider_named_ranges(text, ranges);
}

/// Named provider tokens: `HubSpot` private-app,
/// Resend, legacy Notion, and Firebase server keys.
fn provider_named_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let boundary = |at: usize| {
        text[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_')
    };
    // HubSpot private-app tokens (`pat-na1-<uuid>`):
    // `pat` alone is an ordinary word start, the
    // region component plus a uuid body is the shape.
    let mut from = 0;
    while let Some(at) = text[from..].find("pat-") {
        let start = from + at;
        let region = text.get(start + 4..start + 8);
        if boundary(start)
            && region.is_some_and(|region| {
                let region = region.as_bytes();
                region[0].is_ascii_lowercase()
                    && region[1].is_ascii_lowercase()
                    && region[2].is_ascii_digit()
                    && region[3] == b'-'
            })
        {
            let body = &text[start + 8..];
            let len = body
                .char_indices()
                .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '-'))
                .map_or(body.len(), |(i, _)| i);
            if len >= 20 {
                ranges.push(SensitiveRange {
                    start,
                    end: start + 8 + len,
                });
            }
        }
        from = start + 4;
    }
    // Resend keys (`re_` + 32 alphanumeric) and legacy
    // Notion secrets (`secret_` + 43 alphanumeric):
    // both prefixes open ordinary identifiers, so the
    // body must be full-length with no underscore in
    // it (`re_compile_the_pattern…` stays readable).
    for (prefix, min_body) in [("re_", 30), ("secret_", 40)] {
        let mut from = 0;
        while let Some(at) = text[from..].find(prefix) {
            let start = from + at;
            let body = &text[start + prefix.len()..];
            let len = body
                .char_indices()
                .find(|(_, c)| !c.is_ascii_alphanumeric())
                .map_or(body.len(), |(i, _)| i);
            if boundary(start) && len >= min_body {
                ranges.push(SensitiveRange {
                    start,
                    end: start + prefix.len() + len,
                });
            }
            from = start + prefix.len();
        }
    }
    // Firebase Cloud Messaging server keys
    // (`AAAA…:APA91b…`): the `APA91b` marker names
    // the shape, and the head before the colon is
    // part of the same credential.
    let mut from = 0;
    while let Some(at) = text[from..].find("APA91b") {
        let marker = from + at;
        let body = &text[marker..];
        let len = body
            .char_indices()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_')))
            .map_or(body.len(), |(i, _)| i);
        if len >= 26 {
            let mut start = marker;
            if text[..marker].ends_with(':') {
                let head = text[..marker - 1]
                    .char_indices()
                    .rev()
                    .find(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_')))
                    .map_or(0, |(i, c)| i + c.len_utf8());
                if marker - 1 - head >= 4 {
                    start = head;
                }
            }
            ranges.push(SensitiveRange {
                start,
                end: marker + len,
            });
        }
        from = marker + 6;
    }
    provider_named_extra_ranges(text, ranges);
}

/// Braintree and Terraform Cloud tokens, whose
/// shape is a marker segment between id and secret.
fn provider_named_extra_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let boundary = |at: usize| {
        text[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_')
    };
    // Braintree access tokens
    // (`access_token$production$<id>$<secret>`):
    // the environment component names the shape.
    for prefix in ["access_token$production$", "access_token$sandbox$"] {
        let mut from = 0;
        while let Some(at) = text[from..].find(prefix) {
            let start = from + at;
            let body = &text[start + prefix.len()..];
            let len = body
                .char_indices()
                .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '$'))
                .map_or(body.len(), |(i, _)| i);
            if boundary(start) && len >= 24 && body[..len].contains('$') {
                ranges.push(SensitiveRange {
                    start,
                    end: start + prefix.len() + len,
                });
            }
            from = start + prefix.len();
        }
    }
    // Terraform Cloud / Atlas tokens
    // (`<id>.atlasv1.<secret>`): the marker segment
    // names the shape, both sides are the credential.
    let mut from = 0;
    while let Some(at) = text[from..].find(".atlasv1.") {
        let marker = from + at;
        let start = text[..marker]
            .char_indices()
            .rev()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_')))
            .map_or(0, |(i, c)| i + c.len_utf8());
        let body = &text[marker + ".atlasv1.".len()..];
        let len = body
            .char_indices()
            .find(|(_, c)| !is_token_char(*c))
            .map_or(body.len(), |(i, _)| i);
        if marker - start >= 8 && len >= 20 {
            ranges.push(SensitiveRange {
                start,
                end: marker + ".atlasv1.".len() + len,
            });
        }
        from = marker + ".atlasv1.".len();
    }
}

/// Whether the digit string passes the Luhn check a
/// payment card number carries.
fn luhn_ok(digits: &[u8]) -> bool {
    let mut sum = 0u32;
    for (i, digit) in digits.iter().rev().enumerate() {
        let mut value = u32::from(digit - b'0');
        if i % 2 == 1 {
            value *= 2;
            if value > 9 {
                value -= 9;
            }
        }
        sum += value;
    }
    !digits.is_empty() && sum.is_multiple_of(10)
}

/// Payment cards, SSNs, and IBANs: none names itself,
/// so each detector validates the number (Luhn, the
/// SSN area/group/serial rules, IBAN mod-97) rather
/// than masking every long digit run an order or
/// tracking number would also match.
fn financial_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let bytes = text.as_bytes();
    // Digit groups joined by single spaces or hyphens:
    // a card is one 13-19 digit group or several short
    // groups (`4111 1111 …`, Amex `3782 822463 10005`).
    let mut groups: Vec<(usize, usize)> = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at].is_ascii_digit() {
            let start = at;
            while at < bytes.len() && bytes[at].is_ascii_digit() {
                at += 1;
            }
            groups.push((start, at));
        } else {
            at += 1;
        }
    }
    card_ranges(text, &groups, ranges);
    ssn_ranges(text, &groups, ranges);
    iban_ranges(text, ranges);
}

/// Payment card numbers, Luhn-validated.
fn card_ranges(text: &str, groups: &[(usize, usize)], ranges: &mut Vec<SensitiveRange>) {
    let bytes = text.as_bytes();
    let joined =
        |a: (usize, usize), b: (usize, usize)| b.0 == a.1 + 1 && matches!(bytes[a.1], b' ' | b'-');
    for (index, &(start, end)) in groups.iter().enumerate() {
        // A bare long group is the whole number; a
        // longer one is an order/tracking id, and no
        // sub-slice of it is a card.
        if (13..=19).contains(&(end - start))
            && matches!(bytes[start], b'2'..=b'6')
            && luhn_ok(&bytes[start..end])
        {
            ranges.push(SensitiveRange { start, end });
            continue;
        }
        if end - start > 6 || !matches!(bytes[start], b'2'..=b'6') {
            continue;
        }
        let mut digits: Vec<u8> = Vec::new();
        let mut last = (start, end);
        for &(group_start, group_end) in &groups[index..] {
            if group_start != start
                && (!joined(last, (group_start, group_end)) || group_end - group_start > 6)
            {
                break;
            }
            digits.extend_from_slice(&bytes[group_start..group_end]);
            last = (group_start, group_end);
            if digits.len() > 19 {
                break;
            }
            if digits.len() >= 13 && luhn_ok(&digits) {
                ranges.push(SensitiveRange {
                    start,
                    end: group_end,
                });
            }
        }
    }
}

/// SSNs in `AAA-GG-SSSS` form, issued ranges only
/// (area 001-665/667-899, group and serial non-zero),
/// so a date or part number in the same shape stays.
fn ssn_ranges(text: &str, groups: &[(usize, usize)], ranges: &mut Vec<SensitiveRange>) {
    let bytes = text.as_bytes();
    for &(start, end) in groups {
        if end - start != 3 {
            continue;
        }
        let shape = text[start..].get(..11).is_some_and(|window| {
            let w = window.as_bytes();
            w[3] == b'-'
                && w[6] == b'-'
                && w.iter()
                    .enumerate()
                    .all(|(i, b)| matches!(i, 3 | 6) || b.is_ascii_digit())
        });
        if !shape {
            continue;
        }
        let number =
            |from: usize, to: usize| text[start + from..start + to].parse::<u32>().unwrap_or(0);
        let (area, group, serial) = (number(0, 3), number(4, 6), number(7, 11));
        let boundary = (start == 0 || !bytes[start - 1].is_ascii_digit())
            && bytes.get(start + 11).is_none_or(|b| !b.is_ascii_digit());
        let issued = (1..=665).contains(&area) || (667..=899).contains(&area);
        if boundary && issued && group > 0 && serial > 0 {
            ranges.push(SensitiveRange {
                start,
                end: start + 11,
            });
        }
    }
}

/// IBANs, compact or in printed groups of four,
/// mod-97 validated.
fn iban_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let bytes = text.as_bytes();
    let iban_ok = |candidate: &str| {
        let compact: String = candidate.chars().filter(|c| *c != ' ').collect();
        if !(15..=34).contains(&compact.len())
            || !compact[..2].chars().all(|c| c.is_ascii_uppercase())
            || !compact[2..4].chars().all(|c| c.is_ascii_digit())
            || !compact.chars().all(|c| c.is_ascii_alphanumeric())
        {
            return false;
        }
        let rearranged = format!("{}{}", &compact[4..], &compact[..4]);
        let mut remainder = 0u32;
        for c in rearranged.chars() {
            let value = c.to_digit(36).unwrap_or(0);
            if value >= 10 {
                remainder = (remainder * 100 + value) % 97;
            } else {
                remainder = (remainder * 10 + value) % 97;
            }
        }
        remainder == 1
    };
    let mut at = 0;
    while at + 4 <= bytes.len() {
        let opens = bytes[at].is_ascii_uppercase()
            && bytes[at + 1].is_ascii_uppercase()
            && bytes[at + 2].is_ascii_digit()
            && bytes[at + 3].is_ascii_digit()
            && (at == 0 || !bytes[at - 1].is_ascii_alphanumeric());
        if !opens {
            at += 1;
            continue;
        }
        // Compact spelling: one alphanumeric run.
        let mut end = at;
        while end < bytes.len() && bytes[end].is_ascii_alphanumeric() {
            end += 1;
        }
        if iban_ok(&text[at..end]) {
            ranges.push(SensitiveRange { start: at, end });
        }
        // Printed spelling: groups of four, the last
        // possibly short. A following uppercase word is
        // another group candidate, so keep the longest
        // prefix that validates.
        let mut group_end = at;
        let mut best = None;
        loop {
            let group_start = if group_end == at { at } else { group_end + 1 };
            let mut cursor = group_start;
            while cursor < bytes.len()
                && bytes[cursor].is_ascii_alphanumeric()
                && cursor - group_start < 4
            {
                cursor += 1;
            }
            if cursor == group_start {
                break;
            }
            group_end = cursor;
            if iban_ok(&text[at..group_end]) {
                best = Some(group_end);
            }
            if bytes.get(group_end) != Some(&b' ')
                || !bytes
                    .get(group_end + 1)
                    .is_some_and(u8::is_ascii_alphanumeric)
            {
                break;
            }
        }
        if let Some(end) = best {
            ranges.push(SensitiveRange { start: at, end });
        }
        at = end.max(at + 1);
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
        // A protocol-relative authority (`//user@host`)
        // is userinfo the same way; without this the
        // address shape claimed user and host whole.
        if let Some(slashes) = text[..at].rfind("//") {
            let boundary = text[..slashes].chars().next_back().is_none_or(|c| {
                c.is_whitespace() || matches!(c, '"' | '\'' | '(' | '[' | '=' | '<')
            });
            let authority = &text[slashes + 2..at];
            if boundary
                && !authority.is_empty()
                && !authority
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

/// How much of `rest` (the text after an assignment
/// name) is suffix components of that name.
fn assignment_suffix_len(rest: &str) -> usize {
    // Suffix components ride along in every spelling:
    // `SESSION_ID=`, `Session-Id:`, and `session.id:`
    // name the same secret, as do `token-value:` and
    // `password.confirmation=`. Only attached
    // components count, so prose (`token - value:`)
    // keeps its separator out of reach.
    let mut consumed = 0;
    loop {
        let run =
            rest[consumed..].trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
        consumed = rest.len() - run.len();
        // Hyphen components are header spelling and
        // ride along freely; dot components are
        // config-key spelling, where only a known
        // suffix word counts (`session.id:` masks,
        // `auth.example.com: 8080` is a host).
        let component = run
            .strip_prefix('-')
            .filter(|tail| {
                tail.chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphanumeric())
            })
            .or_else(|| {
                run.strip_prefix('.').filter(|tail| {
                    let word: String = tail
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                        .collect::<String>()
                        .to_ascii_lowercase();
                    matches!(
                        word.as_str(),
                        "id" | "value"
                            | "cookie"
                            | "confirmation"
                            | "code"
                            | "key"
                            | "token"
                            | "secret"
                            | "password"
                            | "auth"
                            | "session"
                            | "otp"
                            | "csrf"
                            | "signature"
                            | "credential"
                            | "hash"
                    )
                })
            });
        match component {
            Some(_) => consumed += 1,
            None => break,
        }
    }
    consumed
}

/// Whether an assignment name's suffix names where
/// the secret lives (`_file`, `-path`, `_env`)
/// rather than the secret itself.
fn locator_suffix(suffix: &str) -> bool {
    suffix.rsplit(['-', '_', '.']).next().is_some_and(|last| {
        [
            "file", "path", "dir", "env", "eval", "cmd", "command", "stdin",
        ]
        .iter()
        .any(|word| last.eq_ignore_ascii_case(word))
    })
}

/// Whether a helper/askpass assignment value is a
/// producer command (`credential-helper = echo …`,
/// `password_askpass = '!echo …'`): the command
/// assignment detector masks only its literal, so
/// the plain assignment claim (which masked the
/// `echo` and left the literal) must stand down.
/// A bare helper value (`…_helper = hunter2…`)
/// still masks whole.
fn assignment_command_value(suffix: &str, value: &str) -> bool {
    let helper = suffix.rsplit(['-', '_', '.']).next().is_some_and(|last| {
        ["helper", "askpass", "extpass"]
            .iter()
            .any(|word| last.eq_ignore_ascii_case(word))
    });
    if !helper {
        return false;
    }
    let mut rest = value.trim_start_matches([' ', '\t']);
    rest = rest.strip_prefix(['"', '\'']).unwrap_or(rest);
    rest = rest.strip_prefix('!').unwrap_or(rest).trim_start();
    // Skip prefixes and assignments (`env
    // FOO=bar python3 -c …`, `sudo -u root
    // echo …`, `/usr/bin/python3 -c …`) to the
    // producer word itself.
    for _ in 0..8 {
        let word_len = rest
            .char_indices()
            .find(|(_, c)| c.is_whitespace())
            .map_or(rest.len(), |(i, _)| i);
        let word = rest[..word_len].trim_matches(['"', '\'', ';', ')', '}']);
        let name = dequote_word(word.rsplit('/').next().unwrap_or(word));
        if producer_word(&name) {
            return true;
        }
        let assignment = word.split_once('=').is_some_and(|(key, _)| {
            !key.is_empty()
                && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                && key.chars().next().is_some_and(|c| !c.is_ascii_digit())
        });
        if assignment
            || matches!(
                name.as_str(),
                "command"
                    | "builtin"
                    | "exec"
                    | "env"
                    | "nice"
                    | "nohup"
                    | "busybox"
                    | "toybox"
                    | "sudo"
                    | "doas"
                    | "timeout"
                    | "stdbuf"
                    | "xargs"
            )
        {
            rest = rest[word_len..].trim_start();
            continue;
        }
        if word.starts_with('-') {
            // A prefix flag; a value flag takes
            // the next word with it.
            rest = rest[word_len..].trim_start();
            if matches!(word, "-u" | "-g" | "-h" | "-p" | "-n" | "-k" | "-s") {
                let value_len = rest
                    .char_indices()
                    .find(|(_, c)| c.is_whitespace())
                    .map_or(rest.len(), |(i, _)| i);
                rest = rest[value_len..].trim_start();
            }
            continue;
        }
        return false;
    }
    false
}

/// A command-substitution assignment value
/// (`PASSWORD=$(echo …)`, `TOKEN=<(printf …)`,
/// with a glued literal prefix/suffix): the
/// command names where the secret lives and
/// stays readable (`$(pass show …)`), only a
/// producer literal inside it and any glued
/// literal around it mask. Returns whether the
/// value was claimed whole; a spaced prefix
/// still goes through the plain assignment
/// claim for its own first word.
fn assignment_substitution_ranges(
    text: &str,
    value_at: usize,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    let value = &text[value_at..];
    let first_line_end = value.find('\n').unwrap_or(value.len());
    // A heredoc inside the substitution spans
    // lines (`PASSWORD=$(cat <<EOF … EOF)`):
    // the value runs through the delimiter
    // line and its closing paren.
    let delimiters = heredoc_delimiters(&value[..first_line_end]);
    let line_end = (!delimiters.is_empty())
        .then(|| heredoc_extension_end_multi(text, value_at + first_line_end, &delimiters))
        .flatten()
        .map_or(first_line_end, |extension_end| {
            let mut end = extension_end - value_at;
            let tail = &value[end..];
            let tail_trimmed = tail.trim_start_matches([' ', '\t', '\n', '\r']);
            if tail_trimmed.starts_with(')') {
                end = value.len() - tail_trimmed.len() + 1;
            }
            end
        });
    let line = &value[..line_end];
    let trimmed = line.trim_start_matches([' ', '\t']);
    let base = value_at + (line.len() - trimmed.len());
    let Some(opener) = ["$(", "<("]
        .iter()
        .filter_map(|opener| trimmed.find(opener))
        .min()
    else {
        return false;
    };
    let prefix = &trimmed[..opener];
    if prefix.contains(['"', '\'', '`', '=', ';', '|', '&', '<', '>', '(', ')']) {
        return false;
    }
    let attached = !prefix.chars().any(char::is_whitespace);
    let mut at = opener;
    loop {
        // Matching close, quote-aware.
        let inner_at = at + 2;
        let bytes = trimmed.as_bytes();
        let mut depth = 1usize;
        let mut quote: Option<u8> = None;
        let mut i = inner_at;
        while i < bytes.len() && depth > 0 {
            match quote {
                Some(q) => {
                    if bytes[i] == q {
                        quote = None;
                    } else if bytes[i] == b'\\' && q == b'"' {
                        i += 1;
                    }
                }
                None => match bytes[i] {
                    b'"' | b'\'' => quote = Some(bytes[i]),
                    b'(' => depth += 1,
                    b')' => depth -= 1,
                    _ => {}
                },
            }
            i += 1;
        }
        let close = if depth == 0 { i - 1 } else { trimmed.len() };
        stdin_producer_ranges(&trimmed[inner_at..close], base + inner_at, ranges);
        if !attached {
            return false;
        }
        // A variable prefix names where part of
        // the secret lives (`$VAULT$(echo …)`);
        // a literal prefix is part of it.
        let variable_prefix = prefix.starts_with('$')
            && prefix[1..]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '{' | '}'));
        if at == opener && !prefix.is_empty() && !variable_prefix {
            ranges.push(SensitiveRange {
                start: base,
                end: base + opener,
            });
        }
        let after = if depth == 0 { close + 1 } else { trimmed.len() };
        let rest = &trimmed[after..];
        if rest.starts_with("$(") || rest.starts_with("<(") {
            at = after;
            continue;
        }
        // A glued literal suffix is part of the
        // secret (`$(pass show x)tail99`).
        let suffix_len = rest
            .char_indices()
            .find(|(_, c)| {
                c.is_whitespace()
                    || matches!(c, ';' | ',' | '&' | '|' | '"' | '\'' | ')' | ']' | '}')
            })
            .map_or(rest.len(), |(i, _)| i);
        if suffix_len > 0 {
            ranges.push(SensitiveRange {
                start: base + after,
                end: base + after + suffix_len,
            });
        }
        return true;
    }
}

/// Whether a component-only assignment name sits
/// inside an ordinary word (`author=`, `passenger=`,
/// `sessions=`): `AUTH` and the short names only
/// count as their own name component (`AUTH=…`,
/// `x-auth: …`, `oauth=…`, camelCase `otpCode=`),
/// while the longer names keep their over-masking
/// habit.
fn assignment_word_inside(text: &str, upper: &str, name: &str, name_start: usize) -> bool {
    let component_only = matches!(
        name,
        "AUTH"
            | "SESSION"
            | "SESSIONID"
            | "JSESSIONID"
            | "PHPSESSID"
            | "PASSPHRASE"
            | "PASSCODE"
            | "PASS"
            | "PWD"
            | "OTP"
            | "CSRF"
            | "BEARER"
            | "CREDS"
            | "CRED"
            | "PIN"
            | "PINCODE"
            | "TOTP"
            | "MFA"
            | "JWT"
            | "PSK"
            | "PW"
            | "SID"
    );
    if !component_only {
        return false;
    }
    let after = name_start + name.len();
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
    // A camelCase suffix still names the secret
    // (`otpCode=`, `passCode:`): the name is its
    // own component when the next letter starts
    // a new word. A lowercase continuation is an
    // ordinary word (`passenger=`, `sessions=`).
    let camel_suffix = run_start == name_start
        && run.len() > name.len()
        && run.starts_with(name)
        && text[after..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_uppercase());
    // A compound name ending in `pass` under a
    // known account prefix (`dbpass=`, `userpass=`,
    // `loginpass:`) names the same secret as
    // `db_pass=`; ordinary words ending the same
    // way (`compass=`, `bypass=`) stay readable.
    let pass_compound = name == "PASS"
        && run.len() > name.len()
        && run.ends_with(name)
        && matches!(
            &run[..run.len() - name.len()],
            "DB" | "USER"
                | "LOGIN"
                | "ADMIN"
                | "ROOT"
                | "MYSQL"
                | "PG"
                | "FTP"
                | "SMTP"
                | "MAIL"
                | "WIFI"
                | "WLAN"
                | "SYS"
                | "APP"
                | "NET"
                | "VPN"
                | "PROXY"
                | "LDAP"
                | "REDIS"
                | "MONGO"
                | "SQL"
                | "HTTP"
                | "BASIC"
                | "SSH"
                | "SFTP"
                | "VNC"
                | "RDP"
                | "TELNET"
        );
    run != name && !camel_suffix && !pass_compound && (name != "AUTH" || run != "OAUTH")
}

/// Separator length after a secret name in `rest`.
fn assignment_sep_len(rest: &str) -> usize {
    // Shell append (`TOKEN+=…`), make conditional
    // (`TOKEN?=…`), and walrus/make-immediate
    // (`token := …`, `TOKEN ::= …`) assignments
    // carry the same value; reading `:=` as a bare
    // `:` left the value after `=` showing. The
    // hash rocket (`password => …`), LDIF's
    // base64 marker (`userPassword:: …`), and
    // fullwidth separators from CJK input
    // (`password＝…`, `password：…`) assign the
    // same way.
    // Compound assignments (`password ||= …`,
    // `password ??= …`, PHP `password .= …`, R
    // `password <- …` / `<<-`, Ruby `password ~= …`)
    // and comparisons against a literal
    // (`password == "…"`, `password === '…'`,
    // `password =~ /…/`) carry the same value; the
    // comparison spellings only claim a quoted
    // literal (checked by the caller), so
    // `password == confirmation` stays readable.
    match rest {
        rest if [
            "::=", "||=", "??=", "&&=", "<<=", ">>=", "**=", "//=", "<<-", "===", "!==", "<=>",
        ]
        .iter()
        .any(|op| rest.starts_with(op)) =>
        {
            3
        }
        rest if [
            "+=", "?=", ":=", "=>", ".=", "<-", "->", "~=", "-=", "*=", "/=", "%=", "|=", "^=",
            "&=", "==", "!=", ">=", "<=", "=~", "!~", "<>", "=:", "::",
        ]
        .iter()
        .any(|op| rest.starts_with(op))
            && !rest.starts_with("://") =>
        {
            2
        }
        rest if rest.starts_with(['=', ':', '\u{ff1d}', '\u{ff1a}']) => {
            rest.chars().next().map_or(0, char::len_utf8)
        }
        // A typed declaration with no colon
        // (`var password string = …`,
        // `token []byte = …`): the type word
        // sits where the separator would.
        // Only a known primitive, a capitalized
        // type, or type punctuation counts, so
        // `token count = 12345` stays readable.
        rest => match rest.find('=') {
            Some(eq)
                if eq <= 64
                    && !rest[eq..].starts_with("==")
                    && !rest[..eq].contains(['\n', '"', '\'', ';', '{', '}']) =>
            {
                let annotation = rest[..eq].trim();
                let type_shaped = !annotation.is_empty()
                    && annotation
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || " _<>,&'[]|.:()*".contains(c))
                    && annotation
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '&' | '*' | '['))
                    && (matches!(
                        annotation,
                        "string" | "str" | "bytes" | "byte" | "rune" | "char" | "key"
                            | "value"
                    ) || annotation
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_uppercase())
                        || annotation.contains(['[', '*', '&', '<']));
                if type_shaped { eq + 1 } else { 0 }
            }
            _ => 0,
        },
    }
}

/// Separator length after a secret name, applying
/// the quoted-key, comparison, and no-separator
/// (protobuf wrapper, Lisp earmuff, `.equals`)
/// rules; the no-separator spellings push their
/// value ranges directly and return 0.
fn assignment_separator(
    text: &str,
    name_start: usize,
    rest: &str,
    quoted_key: bool,
    word_inside: bool,
    ranges: &mut Vec<SensitiveRange>,
) -> usize {
    let mut sep_len = assignment_sep_len(rest);
    // A quoted fragment followed by a compound
    // operator is string building, not an
    // assignment to the fragment (`"pass" +
    // "word" = …` masked the second fragment
    // as a `pass +=` value); a quoted key only
    // claims `:`/`=`/`=>`.
    let plain_sep = rest.starts_with(':')
        || rest.starts_with("=>")
        || (rest.starts_with('=') && !rest.starts_with("=="));
    if quoted_key && sep_len > 0 && !plain_sep {
        sep_len = 0;
    }
    // Comparisons and arrows only claim a
    // literal or secret-shaped value:
    // `password == confirmation`,
    // `password >= 12`, `fn token() -> String`,
    // and Go's `token <- channel` name no
    // secret, while `password == "…"` and
    // R's `password <- "…"` do.
    if sep_len > 0
        && [
            "===", "!==", "<=>", "==", "!=", ">=", "<=", "=~", "!~", "<>", "<-", "->",
        ]
        .iter()
        .any(|op| rest.starts_with(op))
    {
        let value = rest[sep_len..].trim_start();
        let token_len = value
            .char_indices()
            .find(|(_, c)| {
                c.is_whitespace() || matches!(c, ';' | ',' | ')' | '}' | ']' | '&' | '|')
            })
            .map_or(value.len(), |(i, _)| i);
        let token = &value[..token_len];
        let shaped = (token_len >= 6 && token.chars().any(|c| c.is_ascii_digit()))
            || (token_len >= 10
                && token.chars().any(|c| c.is_ascii_lowercase())
                && token.chars().any(|c| c.is_ascii_uppercase()));
        if !value.starts_with(['"', '\'', '`', '/']) && !shaped {
            sep_len = 0;
        }
    }
    // No separator at all still names a value
    // in three spellings: a protobuf text-format
    // wrapper (`password { value: "…" }`, only
    // with a wrapper field inside, so a CSS
    // `.password { color: … }` stays), a Lisp
    // earmuff name (`(defvar *password* "…")`,
    // `(defconstant +password+ "…")`), and a
    // Java comparison (`password.equals("…")`).
    if sep_len == 0 && !word_inside {
        let rest_at = text.len() - rest.len();
        if rest.starts_with('{') {
            let inner = &rest[..rest.len().min(256)];
            if ["value:", "string_value:", "bytes_value:"]
                .iter()
                .any(|field| inner.contains(field))
            {
                object_value_ranges(text, rest_at, ranges);
            }
        } else if rest.starts_with(['*', '+'])
            && text[..name_start]
                .trim_end_matches(|c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
                .ends_with(rest.chars().next().unwrap_or(' '))
        {
            let value = rest[1..].trim_start_matches([' ', '\t']);
            let value_at = text.len() - value.len();
            if let Some((start, end, _)) = quoted_segment(text, value_at)
                && end - start >= 4
            {
                ranges.push(SensitiveRange { start, end });
            }
        } else if let Some(call) = [".equalsIgnoreCase(", ".equals("]
            .iter()
            .find(|call| rest.starts_with(*call))
        {
            let value = rest[call.len()..].trim_start_matches([' ', '\t']);
            let value_at = text.len() - value.len();
            if let Some((start, end, _)) = quoted_segment(text, value_at)
                && end - start >= 4
            {
                ranges.push(SensitiveRange { start, end });
            }
        }
    }
    sep_len
}

/// `NAME=value` / `NAME: value` assignments with a secret-y name.
/// Whether a key/credentials assignment value is a
/// file path (`--key=key.pem`, mount.cifs
/// `credentials=/etc/smbcred`): it names where the
/// secret lives, not the secret.
fn assignment_path_value(name: &str, value: &str) -> bool {
    if !matches!(name, "KEY" | "CREDENTIAL") {
        return false;
    }
    let value = value.trim_start().trim_start_matches(['"', '\'']);
    let token = value
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '"' | '\'' | ')'))
        .next()
        .unwrap_or("");
    let lower = token.to_ascii_lowercase();
    token.starts_with(['/', '~'])
        || token.starts_with("./")
        || token.starts_with("../")
        || [
            ".pem", ".key", ".crt", ".cer", ".der", ".p12", ".pfx", ".kdbx", ".keytab",
        ]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

/// A command namespace (`heroku auth:token`
/// prints a token; it assigns nothing):
/// `auth:` glued to a bare secret noun is
/// the subcommand name, not a value. A real
/// value after `auth:` still masks.
fn assignment_namespace(name: &str, rest: &str, sep_len: usize) -> bool {
    name == "AUTH"
        && rest.starts_with(':')
        && [
            "token",
            "password",
            "passwd",
            "secret",
            "credentials",
            "passphrase",
        ]
        .iter()
        .any(|noun| {
            rest[sep_len..].strip_prefix(noun).is_some_and(|tail| {
                tail.chars()
                    .next()
                    .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
            })
        })
}

/// A quoted prompt label (`-p 'Password: '`) puts
/// the name inside quotes and the label's closing
/// quote where a value would start; the command
/// after it is not the secret. A quoted key
/// (`{"password": "…"}`) still claims its value.
fn assignment_prompt_label(text: &str, name_start: usize, quoted_key: bool, value: &str) -> bool {
    !quoted_key
        && text[..name_start]
            .chars()
            .next_back()
            .is_some_and(|q| matches!(q, '"' | '\'') && value.trim_start().starts_with(q))
}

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
        // `passphrase=` / `passcode:` name the same secret
        // as `password=`; as bare `PASS` they were skipped
        // as ordinary words and showed verbatim.
        "PASSPHRASE",
        "PASSCODE",
        "PASS",
        "PWD",
        "OTP",
        "CSRF",
        "BEARER",
        // A posted SAML assertion is a bearer credential
        // under a name no shorter word claims.
        "SAMLRESPONSE",
        // Webhook/HMAC signatures (`X-Hub-Signature-256:`,
        // `Stripe-Signature:`, `SharedAccessSignature=`)
        // are credential material no shorter word claims.
        "SIGNATURE",
        // Short code names, component-only like `OTP`:
        // `pin: 1234` / `totp: 123456` / `jwt: …` mask,
        // `pinpoint:` / `shipping:` stay readable.
        "PIN",
        "PINCODE",
        "TOTP",
        "MFA",
        "JWT",
        // Wi-Fi pre-shared keys (`psk=…`, `wpa_psk=…` in
        // wpa_supplicant/hostapd configs) name the same
        // secret as `wpa_passphrase=`; component-only so
        // an ordinary identifier containing it stays.
        "PSK",
        // `creds = ("alice", "…")` names the pair the
        // same way `credentials` does; component-only
        // so an ordinary identifier containing it stays.
        "CREDS",
        "CRED",
        // Short/component names the same way:
        // `pw:` / `connect.sid=` name the password
        // and the session id, while `power=` /
        // `consider=` stay readable.
        "PW",
        "SID",
        // An SNMP community string is a credential
        // (`community = "…"`, `snmp_community:`),
        // the assignment spelling of the network
        // commands' space-separated form.
        "COMMUNITY",
    ] {
        let upper = text.to_ascii_uppercase();
        let mut from = 0;
        while let Some(at) = upper[from..].find(name) {
            let name_start = from + at;
            let after = name_start + name.len();
            let word_inside = assignment_word_inside(text, &upper, name, name_start);
            let rest = &text[after..];
            let consumed = assignment_suffix_len(rest);
            let trimmed = &rest[consumed..];
            let sep_at = after + consumed;
            // Invisible format characters between the
            // name and its separator (`password\u{200b}=…`,
            // a soft hyphen from a copied config) name
            // the same assignment.
            let rest = trimmed.trim_start_matches(|c: char| {
                c.is_whitespace()
                    || matches!(
                        c,
                        '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{feff}' | '\u{00ad}'
                    )
            });
            // A quoted key (`{"password": "…"}`) puts its
            // closing quote between the name and the
            // separator; without stepping over it the whole
            // JSON assignment showed verbatim.
            let quoted_key = rest.starts_with(['"', '\'']);
            let rest = rest
                .strip_prefix(['"', '\''])
                .map_or(rest, |rest| rest.trim_start());
            // A qualifier between name and separator
            // (`password (base64): …`, `api_key [prod]:
            // …`) describes the value, it is not it.
            let rest = match rest.chars().next() {
                Some(open @ ('(' | '[')) => {
                    let close = if open == '(' { ')' } else { ']' };
                    match rest[open.len_utf8()..].find(close) {
                        Some(at) if at <= 32 && !rest[..at].contains('\n') => {
                            rest[open.len_utf8() + at + close.len_utf8()..].trim_start()
                        }
                        _ => rest,
                    }
                }
                _ => rest,
            };
            let sep_len =
                assignment_separator(text, name_start, rest, quoted_key, word_inside, ranges);
            // `--key-file=<path>` / `password_file=…`
            // name where the secret lives, not the
            // secret; the space spelling already stayed
            // readable, the `=` spelling masked the path.
            // (`session_id=` still masks: the id is the
            // credential there.)
            let locator_suffix = locator_suffix(&text[after..after + consumed]);
            // LDIF's `unicodePwd:: <base64>` carries the
            // name as a camelCase tail; the `::` base64
            // marker is distinctive enough to claim it.
            let word_inside = word_inside
                && !(name == "PWD" && &text[name_start..after] == "Pwd" && rest.starts_with("::"));
            let namespace = assignment_namespace(name, rest, sep_len);
            let path_value = assignment_path_value(name, &rest[sep_len..]);
            let prompt_label =
                assignment_prompt_label(text, name_start, quoted_key, &rest[sep_len..]);
            if !word_inside
                && sep_len > 0
                && !locator_suffix
                && !namespace
                && !path_value
                && !prompt_label
                && !assignment_command_value(&text[after..after + consumed], &rest[sep_len..])
            {
                let colon = rest.starts_with([':', '\u{ff1a}']);
                let value_at = text.len() - rest.len() + sep_len;
                if !assignment_substitution_ranges(text, value_at, ranges) {
                    assignment_value_ranges(text, name_start, &rest[sep_len..], colon, ranges);
                }
            }
            from = sep_at.max(name_start + name.len());
        }
    }
}

/// One quoted literal at `at`, with an optional Python
/// string prefix (`f"…"`, `rb'…'`): inner range and the
/// offset just past the closing quote. Triple quotes end
/// at the closing triple; an escaped quote is inside.
fn quoted_segment(text: &str, at: usize) -> Option<(usize, usize, usize)> {
    let rest = &text[at..];
    let prefix_len = {
        let letters: usize = rest
            .chars()
            .take(2)
            .take_while(|c| matches!(c, 'f' | 'F' | 'r' | 'R' | 'b' | 'B' | 'u' | 'U'))
            .map(char::len_utf8)
            .sum();
        if letters > 0 && rest[letters..].starts_with(['"', '\'']) {
            letters
        } else {
            0
        }
    };
    let rest = &rest[prefix_len..];
    let quote = if rest.starts_with("\"\"\"") || rest.starts_with("'''") {
        &rest[..3]
    } else if rest.starts_with(['"', '\'', '`']) {
        &rest[..1]
    } else {
        return None;
    };
    let inner_start = at + prefix_len + quote.len();
    let inner = &text[inner_start..];
    let mut search = 0;
    loop {
        match inner[search..].find(quote) {
            Some(found) => {
                let close = search + found;
                let slashes = inner[..close]
                    .chars()
                    .rev()
                    .take_while(|c| *c == '\\')
                    .count();
                if slashes % 2 == 0 {
                    return Some((
                        inner_start,
                        inner_start + close,
                        inner_start + close + quote.len(),
                    ));
                }
                search = close + quote.len();
            }
            None => return Some((inner_start, text.len(), text.len())),
        }
    }
}

/// An unquoted splice/continuation token at `at`: runs to
/// whitespace or a shell/statement delimiter or quote.
fn splice_token_end(text: &str, at: usize) -> usize {
    let len = text[at..]
        .char_indices()
        .find(|(_, c)| {
            c.is_whitespace() || matches!(c, '"' | '\'' | '`' | ';' | '|' | '&' | '<' | '>' | ')')
        })
        .map_or(text.len() - at, |(i, _)| i);
    at + len
}

/// Mask one continuation segment at `at` (quoted literal
/// or bare token), returning the offset past it. Even a
/// short segment masks: it is part of a secret whose
/// other parts already claimed the value.
fn continuation_segment(
    text: &str,
    at: usize,
    ranges: &mut Vec<SensitiveRange>,
) -> Option<(usize, bool)> {
    if let Some((start, end, after)) = quoted_segment(text, at) {
        if end > start {
            ranges.push(SensitiveRange { start, end });
        }
        return Some((after, true));
    }
    let end = splice_token_end(text, at);
    if end > at {
        // A trailing continuation backslash is syntax,
        // not secret; the next line carries the rest.
        let mask_end = if text[at..end].ends_with('\\') && text[end..].starts_with('\n') {
            end - 1
        } else {
            end
        };
        if mask_end > at {
            ranges.push(SensitiveRange {
                start: at,
                end: mask_end,
            });
        }
        return Some((end, false));
    }
    None
}

/// Whether a glued quoted segment is really a splice
/// part, not the closing quote of a string the value
/// sits inside (`echo "password=..." done`, where the
/// next quote opens ` done`): a closed segment with
/// content counts, an unclosed one only as a bare
/// truncated tail with no whitespace.
fn splice_quoted_ok(text: &str, at: usize) -> bool {
    let Some((start, end, after)) = quoted_segment(text, at) else {
        return false;
    };
    let inner = &text[start..end];
    if after > end {
        inner.is_empty() || !inner.trim().is_empty()
    } else {
        !inner.is_empty()
            && !inner.contains(char::is_whitespace)
            && inner
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
    }
}

/// Step over a non-literal concat operand (`suffix_var`,
/// `get_suffix()`, `std::env::var("X")`): its name is not
/// the secret, but a literal after the next operator is.
fn skip_concat_operand(text: &str, at: usize) -> Option<usize> {
    let mut end = at;
    for (i, c) in text[at..].char_indices() {
        if c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '.' | '$') {
            end = at + i + c.len_utf8();
        } else {
            break;
        }
    }
    if end == at {
        return None;
    }
    // A call/index tail rides along, quote-aware enough
    // that a `)` inside a string does not end it early.
    for (open, close) in [('(', ')'), ('[', ']')] {
        if text[end..].starts_with(open) {
            let mut depth = 0usize;
            let mut i = end;
            while i < text.len() {
                let c = text[i..].chars().next().unwrap_or(' ');
                match c {
                    '"' | '\'' | '`' => {
                        i = quoted_segment(text, i).map_or(text.len(), |(_, _, after)| after);
                        continue;
                    }
                    c if c == open => depth += 1,
                    c if c == close => {
                        depth -= 1;
                        if depth == 0 {
                            i += c.len_utf8();
                            break;
                        }
                    }
                    _ => {}
                }
                i += c.len_utf8();
            }
            end = i;
        }
    }
    Some(end)
}

/// A concat operator at `at`, if the operand after it can
/// still belong to the value: `+`, PHP `.`, Lua `..`,
/// Elixir `<>`, SQL `||`, VB `&`. A `.` before a method
/// name (`.to_string()`) is not an operator here.
fn concat_operator_len(text: &str, at: usize) -> Option<usize> {
    let rest = &text[at..];
    for op in ["..", "<>", "||", "+", "&"] {
        if rest.starts_with(op) {
            return Some(op.len());
        }
    }
    if rest.starts_with('.') {
        let after = rest
            .strip_prefix('.')
            .unwrap_or(rest)
            .trim_start_matches([' ', '\t']);
        if quoted_segment(after, 0).is_some() {
            return Some(1);
        }
    }
    None
}

/// One concat operator and its operand at `op_at`: a
/// literal operand masks (quoted, parenthesized, or
/// numeric), a variable/call operand stays readable
/// but the chain continues past it.
fn concat_operand_ranges(
    text: &str,
    op_at: usize,
    prev_quoted: bool,
    ranges: &mut Vec<SensitiveRange>,
) -> Option<(usize, bool)> {
    let op_len = concat_operator_len(text, op_at)?;
    let operand = op_at + op_len;
    let operand = operand + text[operand..].len() - text[operand..].trim_start().len();
    let operand = if text[operand..].starts_with('(') {
        let inner = operand + 1;
        let inner = inner + text[inner..].len() - text[inner..].trim_start().len();
        if quoted_segment(text, inner).is_some() {
            inner
        } else {
            operand
        }
    } else {
        operand
    };
    if quoted_segment(text, operand).is_some()
        || text[operand..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit())
    {
        continuation_segment(text, operand, ranges).or(Some((operand, prev_quoted)))
    } else {
        skip_concat_operand(text, operand).map(|after| {
            // A method-concat operand (`suffix.concat("b")`)
            // hides its literal inside the call the skip
            // steps over; mask that literal, keep the name.
            let operand_text = &text[operand..after];
            for method in [".concat(", ".format(", ".join(", ".append(", ".Append("] {
                if let Some(at) = operand_text.find(method) {
                    mask_call_literal_args(
                        text,
                        operand + at + method.len() - 1,
                        false,
                        false,
                        ranges,
                    );
                }
            }
            (after, false)
        })
    }
}

/// Whether a format string is placeholders and
/// punctuation only (`"{}"`, `"%s-%s"`, `"{a}{b}"`):
/// it carries no secret chunk of its own, unlike
/// `"hunter{}"` where the literal head is part of it.
fn placeholder_only(inner: &str) -> bool {
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => {
                for next in chars.by_ref() {
                    if next == '}' {
                        break;
                    }
                }
            }
            '%' => {
                while chars
                    .peek()
                    .is_some_and(|c| c.is_ascii_digit() || matches!(c, '.' | '$' | '*' | '+' | '-'))
                {
                    chars.next();
                }
                chars.next();
            }
            '\\' => {
                chars.next();
            }
            c if c.is_ascii_alphanumeric() => return false,
            _ => {}
        }
    }
    true
}

/// Mask every quoted literal inside the call whose
/// `(` sits at `open_at`, returning the offset just
/// past its `)`. A format call's placeholder-only
/// first literal and a join call's trailing separator
/// literal stay readable; variable arguments stay.
fn mask_call_literal_args(
    text: &str,
    open_at: usize,
    skip_placeholder_first: bool,
    skip_last: bool,
    ranges: &mut Vec<SensitiveRange>,
) -> usize {
    let mut literals: Vec<(usize, usize)> = Vec::new();
    let mut depth = 0usize;
    let mut i = open_at;
    while i < text.len() {
        let c = text[i..].chars().next().unwrap_or(' ');
        match c {
            '"' | '\'' | '`' => {
                match quoted_segment(text, i) {
                    Some((start, end, after)) => {
                        literals.push((start, end));
                        i = after;
                    }
                    None => i += c.len_utf8(),
                }
                continue;
            }
            '(' => depth += 1,
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    i += 1;
                    break;
                }
            }
            _ => {}
        }
        i += c.len_utf8();
    }
    let last = literals.len().saturating_sub(1);
    for (idx, (start, end)) in literals.into_iter().enumerate() {
        if skip_placeholder_first && idx == 0 && placeholder_only(&text[start..end]) {
            continue;
        }
        if skip_last && idx == last {
            continue;
        }
        if end > start {
            ranges.push(SensitiveRange { start, end });
        }
    }
    i
}

/// Method concat glued to the previous segment
/// (`"a".concat("b")`, `"a{}".format("b")`,
/// `"".join(["a", "b"])`, builder `.append("b")`
/// chains) and Python `%` formatting (`"a%s" % "b"`,
/// `"%s%s" % ("a", "b")`): the literal arguments are
/// the rest of the secret. `.to_string()` and
/// friends carry no literal and end the chain, as
/// does a `%` with a variable operand (modulo).
/// Returns the offset past the call/operand.
fn method_continuation_ranges(
    text: &str,
    at: usize,
    ranges: &mut Vec<SensitiveRange>,
) -> Option<usize> {
    let rest = &text[at..];
    if let Some(dotted) = rest.strip_prefix('.') {
        let name_len = dotted
            .char_indices()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_'))
            .map_or(dotted.len(), |(i, _)| i);
        let method = &dotted[..name_len];
        let after_name = at + 1 + name_len;
        let open = after_name + text[after_name..].len()
            - text[after_name..].trim_start_matches([' ', '\t']).len();
        if matches!(
            method,
            "concat" | "format" | "join" | "append" | "Append" | "push_str" | "WriteString"
        ) && text[open..].starts_with('(')
        {
            return Some(mask_call_literal_args(text, open, false, false, ranges));
        }
    }
    let spaced = at + rest.len() - rest.trim_start_matches([' ', '\t']).len();
    if text[spaced..].starts_with('%') && !text[spaced..].starts_with("%=") {
        let operand = spaced + 1;
        let operand =
            operand + text[operand..].len() - text[operand..].trim_start_matches([' ', '\t']).len();
        if quoted_segment(text, operand).is_some() {
            return continuation_segment(text, operand, ranges).map(|(after, _)| after);
        }
        if text[operand..].starts_with('(') {
            return Some(mask_call_literal_args(text, operand, false, false, ranges));
        }
    }
    None
}

/// A secret value split across segments: the scalar scan
/// masked only the first part and left the rest showing
/// (`password = "hunter" + "tail"`, Python/C implicit
/// `'a' 'b'`, shell splicing `TOKEN=abc""def` /
/// `'abc'def`, backslash line continuation). Mask every
/// literal segment the chain claims; a variable operand
/// stays readable, and a statement boundary (`,`/`;`/
/// comment/next line) ends the chain. Returns whether
/// any continuation segment was consumed, so a short
/// first segment masks too.
fn concat_continuation_ranges(
    text: &str,
    mut at: usize,
    mut prev_quoted: bool,
    parenthesized: bool,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    let mut consumed = false;
    for _ in 0..32 {
        let rest = &text[at..];
        // Backslash-newline: the value resumes on the
        // next line, quoted or bare (`TOKEN=abc\` then
        // `def`, `"a" \` then `"b"`). The backslash may
        // already sit at the end of an unquoted scalar.
        let continued = if rest.starts_with("\\\r\n") {
            Some(at + 3)
        } else if rest.starts_with("\\\n") {
            Some(at + 2)
        } else if rest.starts_with('\n') && text[..at].ends_with('\\') {
            Some(at + 1)
        } else {
            None
        };
        if let Some(next) = continued {
            let next =
                next + text[next..].len() - text[next..].trim_start_matches([' ', '\t']).len();
            match continuation_segment(text, next, ranges) {
                Some((after, quoted)) => {
                    consumed = true;
                    at = after;
                    prev_quoted = quoted;
                    continue;
                }
                None => break,
            }
        }
        // Shell splicing: a segment glued straight onto
        // the previous one with no space between.
        if splice_quoted_ok(text, at)
            || (prev_quoted
                && rest
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_'))
        {
            match continuation_segment(text, at, ranges) {
                Some((after, quoted)) => {
                    consumed = true;
                    at = after;
                    prev_quoted = quoted;
                    continue;
                }
                None => break,
            }
        }
        // Method concat and Python `%` formatting
        // glued to the previous segment.
        if let Some(after) = method_continuation_ranges(text, at, ranges) {
            consumed = true;
            at = after;
            prev_quoted = true;
            continue;
        }
        // Spaced forms: implicit adjacency (`'a' 'b'`,
        // only after a quoted segment — after a bare
        // word the next quoted string is a new word),
        // a concat operator, or a spaced continuation.
        let spaced = at + rest.len() - rest.trim_start_matches([' ', '\t']).len();
        let rest = &text[spaced..];
        if rest.starts_with("\\\n") || rest.starts_with("\\\r\n") {
            at = spaced;
            continue;
        }
        if spaced > at && prev_quoted && quoted_segment(text, spaced).is_some() {
            let (after, quoted) =
                continuation_segment(text, spaced, ranges).unwrap_or((spaced, prev_quoted));
            consumed = true;
            at = after;
            prev_quoted = quoted;
            continue;
        }
        // Inside parentheses the chain may wrap lines
        // with no operator (`("a"\n "b")`); an operator
        // may also lead the next line.
        let wrapped = if parenthesized || rest.starts_with('\n') {
            let next = spaced + rest.len() - rest.trim_start().len();
            if (parenthesized && prev_quoted && quoted_segment(text, next).is_some())
                || concat_operator_len(text, next).is_some()
            {
                Some(next)
            } else {
                None
            }
        } else {
            None
        };
        let op_at = match wrapped {
            Some(next) if quoted_segment(text, next).is_some() => {
                let (after, quoted) =
                    continuation_segment(text, next, ranges).unwrap_or((next, prev_quoted));
                consumed = true;
                at = after;
                prev_quoted = quoted;
                continue;
            }
            Some(next) => next,
            None => spaced,
        };
        match concat_operand_ranges(text, op_at, prev_quoted, ranges) {
            Some((after, quoted)) => {
                consumed = true;
                at = after;
                prev_quoted = quoted;
            }
            None => break,
        }
    }
    consumed
}

/// YAML plain scalars fold: an indented continuation
/// line is part of the same value (`password: hunter`
/// then `  tail`), which the scalar scan left showing.
/// A mapping-shaped line is a sibling key, not a fold.
fn folded_plain_ranges(
    text: &str,
    name_start: usize,
    value_end: usize,
    ranges: &mut Vec<SensitiveRange>,
) {
    let line_start = text[..name_start].rfind('\n').map_or(0, |i| i + 1);
    let name_indent = text[line_start..name_start]
        .chars()
        .take_while(|c| matches!(c, ' ' | '\t'))
        .count();
    let mut cursor = match text[value_end..].find('\n') {
        Some(at) => value_end + at + 1,
        None => return,
    };
    // Only fold when nothing but spaces follows the
    // scalar on its own line.
    if !text[value_end..cursor]
        .trim_end_matches(['\n', '\r'])
        .trim()
        .is_empty()
    {
        return;
    }
    while cursor < text.len() {
        let line_end = text[cursor..]
            .find('\n')
            .map_or(text.len(), |at| cursor + at);
        let line = text[cursor..line_end].trim_end_matches('\r');
        let indent = line.chars().take_while(|c| matches!(c, ' ' | '\t')).count();
        let body = line.trim();
        let mapping = body.split_once(':').is_some_and(|(key, _)| {
            !key.is_empty()
                && key
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ' '))
        });
        if indent <= name_indent || body.is_empty() || body.starts_with('#') || mapping {
            break;
        }
        let start = cursor + (line.len() - line.trim_start().len());
        ranges.push(SensitiveRange {
            start,
            end: start + body.len(),
        });
        cursor = line_end + 1;
    }
}

/// A format/builder call at `at` building an assignment
/// value: mask its literal arguments and return the
/// offset past the call. Other calls (`get_password()`,
/// `env::var("X")`) name where the secret comes from,
/// not the secret, and stay readable.
fn call_head_value_ranges(
    text: &str,
    at: usize,
    ranges: &mut Vec<SensitiveRange>,
) -> Option<usize> {
    let rest = &text[at..];
    let rest = rest.strip_prefix("new ").unwrap_or(rest);
    let head_at = text.len() - rest.len();
    let head_len = rest
        .char_indices()
        .find(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '.' | '!')))
        .map_or(rest.len(), |(i, _)| i);
    if head_len == 0 {
        return None;
    }
    let head = rest[..head_len].to_ascii_lowercase();
    let after_head = head_at + head_len;
    let open = after_head + text[after_head..].len()
        - text[after_head..].trim_start_matches([' ', '\t']).len();
    if !text[open..].starts_with('(') {
        return None;
    }
    let format_head = head.ends_with("format!")
        || head.ends_with("concat!")
        || head == "sprintf"
        || head.ends_with(".sprintf")
        || head.ends_with("::sprintf")
        || head == "string.format"
        || head.ends_with(".string.format");
    let builder_head = matches!(
        head.rsplit(['.', ':']).next().unwrap_or(&head),
        "stringbuilder" | "stringbuffer"
    ) || head == "string::from"
        || head == "strings.join";
    // An env lookup names the variable, not the
    // secret (`password = env::var("DB_PASSWORD")`);
    // step over it so a `+ "tail"` chain still claims
    // its literal.
    if matches!(
        head.as_str(),
        "env::var" | "std::env::var" | "getenv" | "os.getenv" | "environ.get"
    ) {
        return skip_concat_operand(text, head_at);
    }
    if !format_head && !builder_head {
        return None;
    }
    // `strings.Join(parts, "-")`: the trailing literal
    // is the separator, not a secret part.
    let skip_last = head == "strings.join";
    Some(mask_call_literal_args(
        text,
        open,
        format_head,
        skip_last,
        ranges,
    ))
}

/// Mask a credential pair's secret half; returns
/// whether the pair claimed the whole value.
fn credential_pair_ranges(
    text: &str,
    name_start: usize,
    after_sep: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    // A credential pair (`auth = ("alice", "…")`,
    // `creds = 'alice', '…'`, `credentials: alice /
    // …`): the second element is the secret. The
    // scalar scan masked the username and left the
    // password showing.
    let ident_start = text[..name_start]
        .char_indices()
        .rev()
        .find(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')))
        .map_or(0, |(i, c)| i + c.len_utf8());
    let ident_end = text[name_start..]
        .char_indices()
        .find(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-')))
        .map_or(text.len(), |(i, _)| name_start + i);
    let ident = text[ident_start..ident_end].to_ascii_lowercase();
    if ident.contains("auth") || ident.contains("cred") {
        let pair = after_sep
            .strip_prefix('(')
            .map_or(after_sep, str::trim_start);
        let pair_at = text.len() - pair.len();
        if let Some((_, _, after_first)) = quoted_segment(text, pair_at) {
            let rest = text[after_first..].trim_start();
            if let Some(rest) = rest.strip_prefix(',') {
                let second = rest.trim_start();
                let second_at = text.len() - second.len();
                if let Some((start, end, _)) = quoted_segment(text, second_at)
                    && end - start >= 4
                {
                    ranges.push(SensitiveRange { start, end });
                    return true;
                }
            }
        } else if let Some(slash) = pair.find(" / ") {
            let user = &pair[..slash];
            let secret = pair[slash + 3..].trim_start();
            let secret_len = secret
                .char_indices()
                .find(|(_, c)| {
                    c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | ')' | ']' | '}')
                })
                .map_or(secret.len(), |(i, _)| i);
            if !user.is_empty()
                && !user.contains(char::is_whitespace)
                && secret_len >= 4
                && !secret.starts_with(['<', '$', '*'])
            {
                let start = text.len() - secret.len();
                ranges.push(SensitiveRange {
                    start,
                    end: start + secret_len,
                });
            }
        }
    }
    false
}

/// A heredoc assignment value; returns whether
/// the value was a heredoc (claimed or not).
fn heredoc_value_ranges(text: &str, after_sep: &str, ranges: &mut Vec<SensitiveRange>) -> bool {
    // A heredoc value (`password = <<~EOS … EOS`,
    // PHP `<<<EOT`, quoted `<<'EOF'`): the body lines
    // up to the delimiter line are the value; the
    // scalar scan stopped at `<` and masked nothing.
    if let Some(body) = after_sep
        .strip_prefix("<<<")
        .or_else(|| after_sep.strip_prefix("<<"))
    {
        let body = body.trim_start_matches(['-', '~', ' ', '\t']);
        let body = body.strip_prefix(['"', '\'']).unwrap_or(body);
        let delim_len = body
            .char_indices()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_'))
            .map_or(body.len(), |(i, _)| i);
        if delim_len > 0
            && body
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && let Some(nl) = body[delim_len..].find('\n')
        {
            let delim = &body[..delim_len];
            let mut cursor = text.len() - body.len() + delim_len + nl + 1;
            while cursor < text.len() {
                let line_end = text[cursor..]
                    .find('\n')
                    .map_or(text.len(), |at| cursor + at);
                let line = &text[cursor..line_end];
                if line.trim_matches([' ', '\t', '\r', ';']) == delim {
                    break;
                }
                let trimmed = line.trim_matches([' ', '\t', '\r']);
                if trimmed.len() >= 4
                    && let Some(offset) = line.find(trimmed)
                {
                    ranges.push(SensitiveRange {
                        start: cursor + offset,
                        end: cursor + offset + trimmed.len(),
                    });
                }
                cursor = line_end + 1;
            }
            return true;
        }
    }
    false
}

/// Mask an assignment's value: scalar, quoted, collection,
/// or block, as written after the separator.
/// Step over char/byte array constructors
/// (`new char[]`, `[]byte`, `vec!`, `bytes(`),
/// returning the element list, or `None` when a
/// quoted whole value was already masked.
fn strip_array_prefixes<'a>(
    text: &'a str,
    at: usize,
    ranges: &mut Vec<SensitiveRange>,
) -> Option<&'a str> {
    let mut rest = &text[at..];
    // Constructor/type prefixes, possibly nested
    // (`new String(new char[] {…})`).
    for _ in 0..3 {
        let trimmed = rest.trim_start_matches([' ', '\t']);
        let lower = trimmed.to_ascii_lowercase();
        let prefix = [
            "new string(",
            "string::from_utf8(",
            "new char[]",
            "new byte[]",
            "new []byte",
            "new []rune",
            "[]byte",
            "[]rune",
            "[]char",
            "chararrayof",
            "bytearrayof",
            "arrayof",
            "listof",
            "bytearray(",
            "bytes(",
            "vec!",
        ]
        .iter()
        .find(|prefix| lower.starts_with(*prefix));
        if let Some(prefix) = prefix {
            rest = trimmed[prefix.len()..].trim_start_matches([' ', '\t']);
            // `[]byte("…")` / `bytes(b"…")`: the
            // quoted literal is the whole value.
            if let Some(inner) = rest.strip_prefix('(') {
                let inner = inner.trim_start_matches([' ', '\t']);
                let inner_at = text.len() - inner.len();
                if let Some((start, end, _)) = quoted_segment(text, inner_at)
                    && end - start >= 4
                {
                    ranges.push(SensitiveRange { start, end });
                    return None;
                }
                // `charArrayOf('h','u',…)`: a short
                // first literal means an element
                // list, not a whole quoted value.
                rest = inner;
                break;
            }
        } else {
            rest = trimmed;
            break;
        }
    }
    Some(rest)
}

/// A char/byte array literal as an assignment
/// value: `['h','u',…]`, `{'h',…}`, `{104,117,…}`,
/// behind the usual constructors (`new char[]`,
/// `[]byte`, `vec!`, `charArrayOf`, `bytes(`).
/// Only a list whose every element is a single
/// character or a byte value claims it, so a list
/// of words or ports keeps the per-element scan.
fn char_byte_array_ranges(text: &str, at: usize, ranges: &mut Vec<SensitiveRange>) -> bool {
    let Some(rest) = strip_array_prefixes(text, at, ranges) else {
        return true;
    };
    // A bare quoted-element list is the parenthesized
    // spelling with the paren already stepped over
    // (`password = ('h','u',…)`).
    let bare_list = rest.starts_with(['"', '\'']);
    let Some(open @ ('[' | '{' | '(')) = rest.chars().next().filter(|_| !bare_list) else {
        if !bare_list {
            return false;
        }
        // The element list itself, bounded by the
        // first unquoted `)`/`;`/line end.
        let mut end = rest.len();
        let mut cursor = 0;
        while cursor < rest.len() {
            let c = rest[cursor..].chars().next().unwrap_or(' ');
            if matches!(c, '"' | '\'') {
                cursor += c.len_utf8();
                while cursor < rest.len() {
                    let next = rest[cursor..].chars().next().unwrap_or(' ');
                    cursor += next.len_utf8();
                    if next == '\\' {
                        cursor += rest[cursor..].chars().next().map_or(0, char::len_utf8);
                    } else if next == c {
                        break;
                    }
                }
            } else if matches!(c, ')' | ';' | '\n') {
                end = cursor;
                break;
            } else {
                cursor += c.len_utf8();
            }
        }
        return char_element_list_ranges(&rest[..end], text.len() - rest.len(), ranges);
    };
    let close = match open {
        '[' => ']',
        '{' => '}',
        _ => ')',
    };
    let inner = &rest[open.len_utf8()..];
    // The matching close, quote-aware; a truncated
    // list scans to the end of the line.
    let mut end = inner.len();
    let mut cursor = 0;
    while cursor < inner.len() {
        let c = inner[cursor..].chars().next().unwrap_or(' ');
        match c {
            '"' | '\'' => {
                let quote = c;
                cursor += c.len_utf8();
                while cursor < inner.len() {
                    let next = inner[cursor..].chars().next().unwrap_or(' ');
                    cursor += next.len_utf8();
                    if next == '\\' {
                        cursor += inner[cursor..].chars().next().map_or(0, char::len_utf8);
                    } else if next == quote {
                        break;
                    }
                }
            }
            c if c == close => {
                end = cursor;
                break;
            }
            '\n' => {
                end = cursor;
                break;
            }
            _ => cursor += c.len_utf8(),
        }
    }
    let inner = &inner[..end];
    char_element_list_ranges(inner, text.len() - rest.len() + open.len_utf8(), ranges)
}

/// Mask `inner` when it is a list of single
/// characters or byte values (see
/// `char_byte_array_ranges`).
fn char_element_list_ranges(
    inner: &str,
    inner_at: usize,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    let elements: Vec<&str> = inner
        .split(',')
        .map(str::trim)
        .filter(|element| !element.is_empty())
        .collect();
    let element_ok = |element: &str| {
        // A quoted single character or escape
        // (`'h'`, `"h"`, `'\\n'`, `'\\x68'`).
        if element.len() >= 3
            && element.starts_with(['"', '\''])
            && element.ends_with(element.chars().next().unwrap_or(' '))
        {
            let body = &element[1..element.len() - 1];
            return body.chars().count() == 1 || (body.starts_with('\\') && body.len() <= 6);
        }
        // A byte value, decimal or hex.
        let value = element.strip_prefix("0x").map_or_else(
            || element.parse::<u32>(),
            |hex| u32::from_str_radix(hex, 16),
        );
        matches!(value, Ok(0..=255))
    };
    if elements.len() < 4 || !elements.iter().all(|element| element_ok(element)) {
        return false;
    }
    let trimmed = inner.trim();
    if trimmed.len() >= 4
        && let Some(offset) = inner.find(trimmed)
    {
        ranges.push(SensitiveRange {
            start: inner_at + offset,
            end: inner_at + offset + trimmed.len(),
        });
    }
    true
}

/// End of an unquoted passphrase word run
/// (`passphrase: correct horse battery staple`):
/// masking the first word left the rest of the
/// phrase showing. Only the passphrase label
/// claims the run, and only with at least two
/// more plain words after the first, so
/// `passphrase: hunter2 done` keeps its prose.
fn passphrase_word_run_end(
    text: &str,
    name_start: usize,
    value_start: usize,
    end: usize,
) -> Option<usize> {
    // An unquoted passphrase is a word run
    // (`passphrase: correct horse battery
    // staple`): masking the first word left the
    // rest of the phrase showing. Only the
    // passphrase label claims the run, and only
    // with at least two more plain words after
    // the first, so `passphrase: hunter2 done`
    // keeps its trailing prose.
    if (text[name_start..]
        .get(..10)
        .is_some_and(|name| name.eq_ignore_ascii_case("passphrase"))
        || text[name_start..].get(..11).is_some_and(|name| {
            name.eq_ignore_ascii_case("pass-phrase") || name.eq_ignore_ascii_case("pass_phrase")
        }))
        && end - value_start >= 3
        && text[value_start..end]
            .chars()
            .all(|c| c.is_ascii_alphabetic())
    {
        let mut cursor = end;
        let mut words = 0;
        loop {
            let rest = &text[cursor..];
            let Some(word) = rest.strip_prefix(' ') else {
                break;
            };
            let word_len = word
                .char_indices()
                .find(|(_, c)| !c.is_ascii_alphabetic())
                .map_or(word.len(), |(i, _)| i);
            if word_len < 2 {
                break;
            }
            words += 1;
            cursor += 1 + word_len;
        }
        (words >= 2).then_some(cursor)
    } else {
        None
    }
}

fn assignment_value_ranges(
    text: &str,
    name_start: usize,
    value: &str,
    colon: bool,
    ranges: &mut Vec<SensitiveRange>,
) {
    // Quoted env values mask inside the quotes,
    // spaces and all: the closing quote ends the
    // value, not the first non-token character.
    // Unquoted, the value runs to whitespace/a
    // quote: a password with `@`/`~`/`!` must
    // mask whole, not stop at `@` and (under the
    // length floor) mask nothing at all.
    let mut after_sep = value.trim_start();
    // A YAML anchor or tag names the value without being
    // it (`password: &anchor …`, `password: !!str …`):
    // the scalar scan masked the anchor/tag token and
    // left the secret after it showing. A type annotation
    // does the same in code (`token: str = …`,
    // `let token: String = …` masked the type name).
    for _ in 0..2 {
        after_sep = strip_yaml_prefix(after_sep);
    }
    if colon {
        after_sep = strip_type_annotation(after_sep);
    }
    // `--from-file=password=/dev/stdin` names where
    // the secret is read from, not the secret.
    if ["/dev/stdin", "/dev/null", "/dev/fd/"]
        .iter()
        .any(|locator| after_sep.starts_with(locator))
    {
        return;
    }
    if credential_pair_ranges(text, name_start, after_sep, ranges) {
        return;
    }
    if heredoc_value_ranges(text, after_sep, ranges) {
        return;
    }
    // A parenthesized literal (`password = ("a" "b")`)
    // is still the value; the paren only lets the
    // chain wrap lines.
    let mut parenthesized = false;
    if after_sep.starts_with('(') {
        let inner = after_sep[1..].trim_start();
        if quoted_segment(inner, 0).is_some() {
            parenthesized = true;
            after_sep = inner;
        }
    }
    let after_sep_at = text.len() - after_sep.len();
    // A char/byte array literal spells the secret
    // one element at a time (`password = ['h','u',…]`,
    // `new char[] {'h',…}`, `[]byte{'h',…}`,
    // `byte[] password = {104,117,…}`): every element
    // is under the length floor on its own, so the
    // whole element list masks as one value.
    if char_byte_array_ranges(text, after_sep_at, ranges) {
        return;
    }
    // A secret-named call wraps the literal
    // (`= PASSWORD('…')`, `= hash_password("…")`):
    // the scalar scan masked the call head and
    // the opening quote with it. Mask the literal
    // only; an ordinary call (`prompt("…")`) is
    // not claimed here.
    {
        let ident_len = after_sep
            .char_indices()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_'))
            .map_or(after_sep.len(), |(i, _)| i);
        let ident = after_sep[..ident_len].to_ascii_lowercase();
        if ident_len > 0
            && [
                "password",
                "passwd",
                "secret",
                "token",
                "hash",
                "credential",
                "auth",
            ]
            .iter()
            .any(|word| ident.contains(word))
            && after_sep[ident_len..].starts_with('(')
        {
            let inner = after_sep[ident_len + 1..].trim_start();
            let inner_at = text.len() - inner.len();
            if let Some((start, end, _)) = quoted_segment(text, inner_at) {
                if end - start >= 4 {
                    ranges.push(SensitiveRange { start, end });
                }
                return;
            }
        }
    }
    // A format/builder call head builds the value from
    // its literal arguments (`format!("{}{}", "a", "b")`,
    // `fmt.Sprintf("a%s", "b")`, `new
    // StringBuilder().append("a")`, `strings.Join(…)`):
    // the scalar scan masked the call's head and left
    // the arguments showing. Mask the literals, then
    // let the chain claim any `+`/`.append` tail.
    if let Some(after_call) = call_head_value_ranges(text, after_sep_at, ranges) {
        concat_continuation_ranges(text, after_call, true, parenthesized, ranges);
        return;
    }
    // Collection and block values hold the secret
    // one level down: `{"token": ["…"]}`, a YAML
    // list under `tokens:`, or a block scalar
    // (`password: |` then the indented value).
    // The scalar scan below would stop at the
    // bracket/dash/pipe and mask nothing.
    if after_sep.starts_with('[') {
        array_value_ranges(text, after_sep_at, ranges);
    } else if after_sep.starts_with('{') {
        object_value_ranges(text, after_sep_at, ranges);
    } else if after_sep.starts_with("- ")
        || after_sep.starts_with(['|', '>'])
            && after_sep[1..]
                .chars()
                .take_while(|c| *c != '\n')
                .all(|c| matches!(c, '+' | '-' | ' ' | '\t' | '\r') || c.is_ascii_digit())
    {
        block_value_ranges(text, after_sep_at, ranges);
    } else {
        scalar_assignment_value_ranges(
            text,
            name_start,
            after_sep_at,
            colon,
            parenthesized,
            ranges,
        );
    }
}

/// A scalar assignment value: quoted or bare,
/// with concat/splice/folded continuations and
/// the passphrase word run.
fn scalar_assignment_value_ranges(
    text: &str,
    name_start: usize,
    after_sep_at: usize,
    colon: bool,
    parenthesized: bool,
    ranges: &mut Vec<SensitiveRange>,
) {
    let after_sep = &text[after_sep_at..];
    // Triple-quoted and prefixed values end at
    // their closing quote, not the second quote
    // or the prefix: the plain scan saw an empty
    // or truncated value and masked nothing.
    let quoted = quoted_segment(text, after_sep_at);
    let (value_start, end, after_value) = if let Some((start, end, after)) = quoted {
        (start, end, after)
    } else {
        let value_start = after_sep_at;
        let mut end = value_start;
        let mut chars = after_sep.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            // `&`/`;` end an unquoted value too:
            // the assignment detector also sees
            // `token=...` inside a link, where the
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
            // (`;jsessionid=.../home`).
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
        (value_start, end, end)
    };
    // The value may continue past this scalar:
    // concatenated, spliced, line-continued, or
    // (YAML plain scalars) folded onto indented
    // lines. Masking only the first part left
    // the rest of the secret showing.
    // A punctuation-only first scalar (`secretkey==`
    // read as a name plus `=`) claims no chain.
    let chained = (quoted.is_some()
        || text[value_start..end]
            .chars()
            .any(|c| c.is_ascii_alphanumeric()))
        && concat_continuation_ranges(text, after_value, quoted.is_some(), parenthesized, ranges);
    let passphrase_end = if quoted.is_none() && !chained {
        passphrase_word_run_end(text, name_start, value_start, end)
    } else {
        None
    };
    if end > value_start && (end - value_start >= 4 || chained || passphrase_end.is_some()) {
        let mask_end = if let Some(passphrase_end) = passphrase_end {
            passphrase_end
        } else if chained && text[value_start..end].ends_with('\\') && text[end..].starts_with('\n')
        {
            end - 1
        } else {
            end
        };
        if mask_end > value_start {
            ranges.push(SensitiveRange {
                start: value_start,
                end: mask_end,
            });
        }
    }
    if colon && quoted.is_none() {
        folded_plain_ranges(text, name_start, end, ranges);
    }
}

/// Step over a YAML anchor (`&name`) or tag (`!!str`,
/// `!<…>`, `!name`) in front of a value. Only when a
/// further value follows on the same line: a lone
/// `&anchor` is the value itself, not a prefix.
fn strip_yaml_prefix(value: &str) -> &str {
    let token_len = if value.starts_with('&') {
        value
            .char_indices()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '&' | '-' | '_')))
            .map_or(value.len(), |(i, _)| i)
    } else if let Some(rest) = value.strip_prefix("!<") {
        rest.find('>').map_or(0, |at| at + 3)
    } else if value.starts_with('!') {
        value
            .char_indices()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '!' | '-' | '_')))
            .map_or(value.len(), |(i, _)| i)
    } else {
        0
    };
    if token_len > 1 {
        let rest = value[token_len..].trim_start_matches([' ', '\t']);
        // `token: &str = …` is a Rust type, not an
        // anchor: stripping it left `= …` as the value
        // and the secret after it showing.
        if rest.len() < value.len() - token_len
            && !rest.is_empty()
            && !rest.starts_with(['\n', '='])
        {
            return rest;
        }
    }
    value
}

/// Step over a type annotation between a `:` separator and
/// the real `=` (`token: str = …`, `token: Option<String>
/// = …`). Only a type-shaped run counts: a YAML plain
/// scalar that merely contains `=` (`password: a=b`) is a
/// value, so the run must be spaced before `=`, start
/// capitalized, or carry type punctuation.
fn strip_type_annotation(value: &str) -> &str {
    let Some(eq) = value.find('=') else {
        return value;
    };
    let annotation = &value[..eq];
    // A capitalized word glued to `=` is a base64
    // value's padding, not a type (`password:
    // Abcdef123456=` masked nothing when the
    // annotation check claimed the whole value):
    // a type is spaced from its `=`, carries type
    // punctuation, or is a known type word, and a
    // real value follows the `=`.
    let trimmed = annotation.trim();
    let type_shaped = !trimmed.is_empty()
        && annotation.len() <= 64
        && !value[eq + 1..].trim().is_empty()
        && !annotation.contains(['\n', '"', '`', '=', ';', '{', '}'])
        && annotation
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || " _<>,&'[]|.:()*".contains(c))
        && ((annotation.ends_with(' ')
            && (!trimmed.contains(' ')
                || trimmed.starts_with("const ")
                || trimmed.starts_with("unsigned ")
                || trimmed.starts_with("signed ")))
            || annotation.contains(['<', '&', '[', '|', '*'])
            || matches!(
                trimmed,
                "string" | "String" | "str" | "bytes" | "byte" | "rune" | "char" | "SecureString"
            ));
    if type_shaped && !value[eq..].starts_with("==") {
        value[eq + 1..].trim_start()
    } else {
        value
    }
}

/// Values inside an object assignment value:
/// `{"token": {"value": "…"}}` or a YAML flow mapping.
/// Keys stay readable; every value at any depth masks,
/// since the outer name already called it secret. The
/// scalar scan alone masked the first key's name and
/// left the secret showing.
fn object_value_ranges(text: &str, at: usize, ranges: &mut Vec<SensitiveRange>) {
    // Bound the scan at the matching close brace,
    // quote-aware; a truncated object scans to the end
    // rather than showing its remaining values.
    let bytes = text.as_bytes();
    let mut depth = 0usize;
    let mut end = text.len();
    let mut i = at;
    while i < text.len() {
        match bytes[i] {
            b'"' | b'\'' => {
                let quote = bytes[i];
                i += 1;
                while i < text.len() && bytes[i] != quote {
                    if bytes[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b'{' | b'[' => depth += 1,
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    end = i;
                    break;
                }
            }
            _ => {}
        }
        i += 1;
    }
    let inner = &text[at + 1..end];
    let mut prev = ':';
    let mut cursor = 0;
    while cursor < inner.len() {
        let rest = &inner[cursor..];
        let c = rest.chars().next().unwrap_or(' ');
        if c.is_whitespace() {
            cursor += c.len_utf8();
        } else if matches!(c, '"' | '\'') {
            // A quoted string followed by `:` is a key;
            // any other quoted string is a value.
            let mut close = cursor + 1;
            while close < inner.len() && inner.as_bytes()[close] != c as u8 {
                if inner.as_bytes()[close] == b'\\' {
                    close += 1;
                }
                close += 1;
            }
            let after = inner[close + 1..].trim_start();
            if !after.starts_with(':') && close - cursor > 4 {
                ranges.push(SensitiveRange {
                    start: at + 1 + cursor + 1,
                    end: at + 1 + close,
                });
            }
            prev = c;
            cursor = close + 1;
        } else if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') {
            let token_len = rest
                .char_indices()
                .find(|(_, ch)| !(ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.')))
                .map_or(rest.len(), |(i, _)| i);
            let after = rest[token_len..].trim_start();
            if !after.starts_with(':') && matches!(prev, ':' | ',' | '[') && token_len >= 4 {
                ranges.push(SensitiveRange {
                    start: at + 1 + cursor,
                    end: at + 1 + cursor + token_len,
                });
            }
            prev = 'x';
            cursor += token_len;
        } else {
            prev = c;
            cursor += c.len_utf8();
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
        "recovery code",
        "recovery codes",
        "backup code",
        "backup codes",
        "recovery-code",
        "backup-code",
        "recovery_code",
        "backup_code",
        "one-time password",
        "your code",
        "otp",
        "2fa code",
        "mfa code",
        "totp code",
        "auth code",
        "one time code",
        "passcode",
    ] {
        let mut from = 0;
        while let Some(at) = lower[from..].find(label) {
            let start = from + at;
            let after = start + label.len();
            // A label inside a longer word (`hotpot`,
            // `passcodes` under `passcode` handled by the
            // plural labels above) names no code.
            let boundary = text[..start]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_')
                && text[after..]
                    .chars()
                    .next()
                    .is_none_or(|c| !c.is_ascii_alphanumeric());
            if !boundary {
                from = after;
                continue;
            }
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
                // Only separators and a filler `is`/`was`
                // sit between label and code (`your code
                // is 123456`); any other word is prose
                // that happens to precede a number.
                let between: String = text[after..start]
                    .chars()
                    .filter(char::is_ascii_alphanumeric)
                    .collect::<String>()
                    .to_ascii_lowercase();
                if matches!(between.as_str(), "" | "is" | "was") {
                    ranges.push(SensitiveRange { start, end });
                }
            }
            from = after;
        }
    }
}

/// Alphanumeric recovery/backup codes
/// (`recovery code: abcd-efgh-ijkl`, a list of them):
/// the digit detector above cannot claim them, and a
/// bare grouped token is an ordinary identifier, so
/// the label is the shape. A token counts when it is
/// hyphen-grouped or mixes letters with digits, so
/// `recovery code is required` stays prose.
fn recovery_code_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let lower = text.to_ascii_lowercase();
    for label in [
        "recovery code",
        "recovery codes",
        "backup code",
        "backup codes",
        "recovery-code",
        "backup-code",
        "recovery_code",
        "backup_code",
    ] {
        let mut from = 0;
        while let Some(at) = lower[from..].find(label) {
            let start = from + at;
            let after = start + label.len();
            let boundary = text[..start]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
            if boundary {
                let mut cursor = after;
                // Separators and a filler `is`, then the
                // code list: tokens split by commas,
                // spaces, or newlines, each judged alone.
                loop {
                    let rest = text[cursor..].trim_start_matches([' ', '\t', ':', '=', ',']);
                    cursor = text.len() - rest.len();
                    if rest
                        .get(..2)
                        .is_some_and(|word| word.eq_ignore_ascii_case("is"))
                        && rest[2..]
                            .chars()
                            .next()
                            .is_some_and(|c| !c.is_ascii_alphanumeric())
                    {
                        cursor += 2;
                        continue;
                    }
                    break;
                }
                loop {
                    let token_len = text[cursor..]
                        .char_indices()
                        .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '-'))
                        .map_or(text.len() - cursor, |(i, _)| i);
                    let token = &text[cursor..cursor + token_len];
                    let grouped = token.split('-').count() >= 2
                        && token.split('-').all(|part| {
                            part.len() >= 3 && part.chars().all(|c| c.is_ascii_alphanumeric())
                        });
                    let mixed = token.len() >= 8
                        && token.chars().any(|c| c.is_ascii_digit())
                        && token.chars().any(|c| c.is_ascii_alphabetic());
                    if !(grouped || mixed) {
                        break;
                    }
                    ranges.push(SensitiveRange {
                        start: cursor,
                        end: cursor + token_len,
                    });
                    cursor += token_len;
                    let rest = text[cursor..].trim_start_matches([' ', '\t', ',', '\n', '\r']);
                    if rest.len() == text[cursor..].len() {
                        break;
                    }
                    cursor = text.len() - rest.len();
                }
            }
            from = after;
        }
    }
}

/// Bare form-body parameters with no link punctuation.
fn form_param_ranges(text: &str, lower: &str, ranges: &mut Vec<SensitiveRange>) {
    // A form body carries the same parameters with no
    // link punctuation in front of the first one
    // (`code=…&grant_type=…`, a bare `sid=…`/`sig=…`).
    // Only the names no assignment claims, only at a
    // word boundary, and only a long value: `code=200`
    // and `status_code=…` stay readable.
    for param in ["code", "sid", "sig", "ticket", "assertion"] {
        let needle = format!("{param}=");
        let mut from = 0;
        while let Some(at) = lower[from..].find(&needle) {
            let start = from + at;
            let boundary = text[..start].chars().next_back().is_none_or(|c| {
                c.is_whitespace() || matches!(c, '"' | '\'' | '{' | '(' | '[' | '`')
            });
            let value_start = start + needle.len();
            let mut end = value_start;
            for (i, c) in text[value_start..].char_indices() {
                if c.is_whitespace()
                    || matches!(
                        c,
                        '&' | '#' | ';' | '"' | '\'' | '<' | '>' | ',' | '}' | ')'
                    )
                {
                    break;
                }
                end = value_start + i + c.len_utf8();
            }
            if boundary && end - value_start >= 8 {
                ranges.push(SensitiveRange {
                    start: value_start,
                    end,
                });
            }
            from = value_start;
        }
    }
}

/// Compound link parameter names (`X-Amz-Signature=`).
fn compound_param_ranges(text: &str, lower: &str, ranges: &mut Vec<SensitiveRange>) {
    // Compound parameter names carry the credential in a
    // component, not the whole name: presigned URLs sign
    // with `X-Amz-Signature=` / `X-Goog-Credential=`, and
    // `api-key=` / `access-token=` name theirs likewise.
    // Components only, so `author=` / `country-code=`
    // stay readable.
    for (at, sep) in text.char_indices() {
        if !matches!(sep, '?' | '&' | '#' | ';') {
            continue;
        }
        let name_start = at + sep.len_utf8();
        let name_len = text[name_start..]
            .char_indices()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~')))
            .map_or(text.len() - name_start, |(i, _)| i);
        let name = &lower[name_start..name_start + name_len];
        // CloudFront signed URLs carry the policy
        // document itself in `Policy=`; the length
        // floor below keeps `?policy=privacy` readable.
        let secret_name = matches!(name, "samlresponse" | "samlrequest" | "policy")
            || name.split(['-', '_', '.']).any(|part| {
                matches!(
                    part,
                    "signature"
                        | "credential"
                        | "credentials"
                        | "token"
                        | "secret"
                        | "password"
                        | "passwd"
                        | "auth"
                        | "session"
                        | "sig"
                        | "key"
                        | "otp"
                        | "csrf"
                        | "bearer"
                        | "ticket"
                        | "assertion"
                        | "jwt"
                )
            });
        if !secret_name || !text[name_start + name_len..].starts_with('=') {
            continue;
        }
        let value_start = name_start + name_len + 1;
        let mut end = value_start;
        for (i, c) in text[value_start..].char_indices() {
            if c.is_whitespace()
                || matches!(c, '&' | '#' | '"' | '\'' | '<' | '>')
                || (sep == ';' && c == '/')
            {
                break;
            }
            end = value_start + i + c.len_utf8();
        }
        if end > value_start && (name != "policy" || end - value_start >= 20) {
            ranges.push(SensitiveRange {
                start: value_start,
                end,
            });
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
        // CAS/service tickets, SAML assertions, and bare
        // JWTs ride in links under their own names.
        "ticket",
        "assertion",
        "jwt",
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
    form_param_ranges(text, &lower, ranges);
    compound_param_ranges(text, &lower, ranges);
}

/// One scalar after a `name`/`key`/`value` separator:
/// quoted masks inside the quotes, bare runs to a
/// delimiter. Returns the value and its byte range.
fn pair_scalar(text: &str, at: usize) -> Option<(&str, usize, usize)> {
    let rest = text[at..].trim_start();
    let rest_at = text.len() - rest.len();
    if let Some(q @ ('"' | '\'')) = rest.chars().next() {
        let inner = &rest[q.len_utf8()..];
        let inner = &inner[..inner.find(q).unwrap_or(inner.len())];
        return Some((
            inner,
            rest_at + q.len_utf8(),
            rest_at + q.len_utf8() + inner.len(),
        ));
    }
    let len = rest
        .char_indices()
        .find(|(_, c)| c.is_whitespace() || matches!(c, ',' | '}' | ']' | ';' | '"' | '\'' | '#'))
        .map_or(rest.len(), |(i, _)| i);
    (len > 0).then_some((&rest[..len], rest_at, rest_at + len))
}

/// Whether `segment` (lowercased) holds another
/// `name`/`key` pair key, ending the previous pair.
fn pair_key_in(segment: &str) -> bool {
    ["name", "key"].iter().any(|key| {
        segment.match_indices(key).any(|(at, _)| {
            let boundary = segment[..at]
                .chars()
                .next_back()
                .is_none_or(|c| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')));
            let rest = segment[at + key.len()..].trim_start();
            let rest = rest
                .strip_prefix(['"', '\''])
                .map_or(rest, |rest| rest.trim_start());
            boundary && rest.starts_with([':', '='])
        })
    })
}

/// Name/value pairs: `{"name": "TOKEN", "value": "…"}`
/// and the k8s env spelling (`- name: API_TOKEN` then
/// `value: …`). The secret is named one pair over, so
/// no assignment or tag claims the value itself. A
/// non-secret name (`name: username`) leaves its value
/// readable, and the next pair's key ends the search.
fn named_value_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let lower = text.to_ascii_lowercase();
    for key in ["name", "key"] {
        let mut from = 0;
        while let Some(at) = lower[from..].find(key) {
            let start = from + at;
            let after = start + key.len();
            let boundary = text[..start]
                .chars()
                .next_back()
                .is_none_or(|c| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')));
            let rest = text[after..].trim_start();
            let rest = rest
                .strip_prefix(['"', '\''])
                .map_or(rest, |rest| rest.trim_start());
            let sep = rest.starts_with([':', '=']) && !rest.starts_with("==");
            if boundary
                && sep
                && let Some((named, _, named_end)) = pair_scalar(text, text.len() - rest.len() + 1)
                && xml_secret_name(named)
            {
                let mut window_end = (named_end + 200).min(text.len());
                while !text.is_char_boundary(window_end) {
                    window_end -= 1;
                }
                let window = &lower[named_end..window_end];
                let mut scan = 0;
                while let Some(at) = window[scan..].find("value") {
                    let value_key = scan + at;
                    let value_after = value_key + "value".len();
                    let value_boundary = window[..value_key].chars().next_back().is_none_or(|c| {
                        !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
                    });
                    let rest = window[value_after..].trim_start();
                    let rest = rest
                        .strip_prefix(['"', '\''])
                        .map_or(rest, |rest| rest.trim_start());
                    if pair_key_in(&window[..value_key]) {
                        break;
                    }
                    if value_boundary && rest.starts_with([':', '=']) && !rest.starts_with("==") {
                        let scalar_at = named_end + (window.len() - rest.len()) + 1;
                        if let Some((value, start, end)) = pair_scalar(text, scalar_at)
                            && value.len() >= 4
                        {
                            ranges.push(SensitiveRange { start, end });
                        }
                        break;
                    }
                    scan = value_after;
                }
            }
            from = after;
        }
    }
}

/// Mnemonic seed phrases: a labelled run of 12+ short
/// lowercase words (`mnemonic: abandon ability …`,
/// `seed phrase: …`). The label plus the word run is
/// the shape; a label with prose after it (`seed phrase
/// is stored offline`) names no phrase and stays.
fn mnemonic_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let lower = text.to_ascii_lowercase();
    for label in [
        "seed phrase",
        "recovery phrase",
        "secret phrase",
        "backup phrase",
        "mnemonic phrase",
        "mnemonic",
    ] {
        let mut from = 0;
        while let Some(at) = lower[from..].find(label) {
            let start = from + at;
            let after = start + label.len();
            let boundary = text[..start]
                .chars()
                .next_back()
                .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'));
            let raw_rest = &text[after..];
            let rest = raw_rest.trim_start();
            // `seed phrase is abandon …` and a phrase on
            // the next line name the same secret as the
            // colon spelling; the 12-word floor below is
            // what keeps prose after the label readable.
            let filler = if rest.starts_with([':', '=']) {
                Some(1)
            } else if rest
                .get(..2)
                .is_some_and(|word| word.eq_ignore_ascii_case("is"))
                && rest[2..].chars().next().is_some_and(char::is_whitespace)
            {
                Some(2)
            } else {
                // Bare (`seed phrase abandon …`) or on
                // the next line: the 12-word floor is
                // the guard, not the separator.
                Some(0)
            };
            if boundary && let Some(filler) = filler {
                let mut cursor = text.len() - rest.len() + filler;
                let rest = text[cursor..].trim_start();
                cursor = text.len() - rest.len();
                if let Some(q @ ('"' | '\'')) = rest.chars().next() {
                    cursor += q.len_utf8();
                }
                let mut words: Vec<(usize, usize)> = Vec::new();
                loop {
                    let word_len = text[cursor..]
                        .char_indices()
                        .find(|(_, c)| !c.is_ascii_alphabetic())
                        .map_or(text.len() - cursor, |(i, _)| i);
                    let word = &text[cursor..cursor + word_len];
                    if !(3..=8).contains(&word_len) || !word.chars().all(|c| c.is_ascii_lowercase())
                    {
                        break;
                    }
                    words.push((cursor, cursor + word_len));
                    cursor += word_len;
                    let separator = text[cursor..]
                        .char_indices()
                        .find(|(_, c)| !matches!(c, ' ' | '\t' | ',' | '\r' | '\n'))
                        .map_or(text.len() - cursor, |(i, _)| i);
                    if separator == 0 || text[cursor..cursor + separator].contains("\n\n") {
                        break;
                    }
                    cursor += separator;
                }
                if words.len() >= 12 {
                    let last = words[words.len().min(24) - 1];
                    ranges.push(SensitiveRange {
                        start: words[0].0,
                        end: last.1,
                    });
                }
            }
            from = after;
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

/// A bare Digest line (`Digest username="…",
/// response="…"`, copied without its header
/// name) carries the same parameters as the
/// Authorization spelling; the `response=`
/// parameter is what separates it from prose.
fn digest_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find("digest") {
        let start = from + at;
        let after = start + "digest".len();
        let boundary = text[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
        let rest = &text[after..];
        if boundary && rest.starts_with([' ', '\t']) {
            let line_len = rest.find(['\n', '\r']).unwrap_or(rest.len());
            let line = &rest[..line_len];
            if lower[after..after + line_len].contains("response=") {
                auth_param_ranges(line, after, ranges);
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
        // value is a quoted string of pairs. The RFC 2965
        // spellings (`Cookie2:` / `Set-Cookie2:`) carry the
        // same pairs under a trailing `2`.
        let rest = text[after..].strip_prefix('2').unwrap_or(&text[after..]);
        let rest = rest.trim_start();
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

/// Whether a username-only userinfo is opaque
/// enough to be the credential itself: long, or
/// digit-heavy / hex / case-alternating at a
/// shorter length. Word-shaped usernames
/// (`alice-smith-99`, `user.name.longer99`,
/// `AlexanderSmith99`) stay readable.
fn opaque_url_username(user: &str) -> bool {
    if user.len() >= 20 {
        return true;
    }
    let lower = user.to_ascii_lowercase();
    // Percent-encoded email (`alice%40example.com`)
    // and user:password (`alice%3Ahunter2`) are the
    // same credential with the separator encoded.
    if let Some(at) = lower.find("%40")
        && at > 0
        && lower[at + 3..].contains('.')
    {
        return true;
    }
    if let Some(at) = lower.find("%3a")
        && at > 0
        && at + 3 < user.len()
    {
        return true;
    }
    // Percent-encoding is not a disguise: the
    // decoded username (`abcdefgh%2D12345678`,
    // `%61bcdefgh12345678`, double-encoded
    // `alice%253Ahunter2`) is judged as itself.
    if user.contains('%') {
        let bytes = user.as_bytes();
        let mut decoded = String::with_capacity(user.len());
        let mut i = 0;
        let mut changed = false;
        while i < bytes.len() {
            let hex = |b: u8| (b as char).to_digit(16);
            if bytes[i] == b'%'
                && i + 2 < bytes.len()
                && let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
            {
                decoded.push(u8::try_from(hi * 16 + lo).map_or('?', char::from));
                i += 3;
                changed = true;
            } else {
                decoded.push(bytes[i] as char);
                i += 1;
            }
        }
        if changed && decoded.len() < user.len() {
            return opaque_url_username(&decoded);
        }
    }
    if !user
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~' | '+'))
    {
        return false;
    }
    let letters = user.chars().filter(char::is_ascii_alphabetic).count();
    let digits = user.chars().filter(char::is_ascii_digit).count();
    let segments: Vec<&str> = user.split(['-', '_', '.', '~', '+']).collect();
    if segments.len() == 1 {
        // Digit-heavy (`abcdefgh123456`), hex
        // (`deadbeefcafebabe`), or case-alternating
        // (`AbCdEfGhIjKlMnOp`) with no word shape.
        let transitions = user
            .chars()
            .filter(char::is_ascii_alphabetic)
            .zip(user.chars().filter(char::is_ascii_alphabetic).skip(1))
            .filter(|(a, b)| a.is_ascii_lowercase() != b.is_ascii_lowercase())
            .count();
        (user.len() >= 12 && letters >= 6 && digits >= 4)
            || (user.len() >= 16 && user.chars().all(|c| c.is_ascii_hexdigit()))
            || (user.len() >= 14 && transitions >= 8)
    } else {
        // Separated segments are a name unless the
        // whole is long and digit-heavy with an
        // opaque segment (`abcdefgh_12345678`), or
        // one segment is opaque on its own.
        let stripped = letters + digits;
        (stripped >= 16
            && letters >= 6
            && digits >= 6
            && segments.iter().any(|segment| segment.len() >= 8))
            || segments.iter().any(|segment| {
                segment.len() >= 12
                    && segment.chars().filter(char::is_ascii_alphabetic).count() >= 6
                    && segment.chars().filter(char::is_ascii_digit).count() >= 4
            })
    }
}

/// URL userinfo passwords: `scheme://user:password@host`.
/// The password masks even on a dotless host, where no email
/// shape would have caught it.
fn url_userinfo_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let mut from = 0;
    while let Some(at) = text[from..].find("//") {
        let slashes = from + at;
        // A scheme authority (`https://…`) or a
        // protocol-relative one (`//user@host` at a
        // word boundary); slashes inside a path
        // (`a//b@c`) are not an authority.
        let boundary = text[..slashes].chars().next_back().is_none_or(|c| {
            c == ':' || c.is_whitespace() || matches!(c, '"' | '\'' | '(' | '[' | '=' | '<')
        });
        if !boundary {
            from = slashes + 2;
            continue;
        }
        let authority_start = slashes + 2;
        let authority_len = text[authority_start..]
            .char_indices()
            .find(|(_, c)| {
                c.is_whitespace() || matches!(c, '/' | '?' | '#' | '"' | '\'' | '<' | '>')
            })
            .map_or(text.len() - authority_start, |(i, _)| i);
        let authority = &text[authority_start..authority_start + authority_len];
        if let Some(userinfo_end) = authority.rfind('@') {
            let userinfo = &authority[..userinfo_end];
            match userinfo.find(':') {
                Some(colon) if colon + 1 < userinfo_end => {
                    ranges.push(SensitiveRange {
                        start: authority_start + colon + 1,
                        end: authority_start + userinfo_end,
                    });
                    // An opaque username beside the
                    // password is an API key in the
                    // user slot; it masks with it.
                    if opaque_url_username(&userinfo[..colon]) {
                        ranges.push(SensitiveRange {
                            start: authority_start,
                            end: authority_start + colon,
                        });
                    }
                }
                // Username-only userinfo (or an empty
                // password): an opaque username is
                // the credential itself
                // (`https://<token>@host`, the git
                // token-in-URL spelling); a
                // word-shaped one is just a username
                // and stays readable.
                Some(colon) if opaque_url_username(&userinfo[..colon]) => {
                    ranges.push(SensitiveRange {
                        start: authority_start,
                        end: authority_start + colon,
                    });
                }
                None if opaque_url_username(userinfo) => {
                    ranges.push(SensitiveRange {
                        start: authority_start,
                        end: authority_start + userinfo_end,
                    });
                }
                _ => {}
            }
        }
        from = authority_start;
    }
}

/// CLI basic-auth credentials: `curl -u user:password`,
/// `--user user:password`, `--user=user:password`. No
/// assignment name or scheme claims them. A bare username
/// (curl prompts for the password) stays readable.
fn cli_user_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    for flag in ["--proxy-user=", "--proxy-user", "--user=", "--user", "-u"] {
        let mut from = 0;
        while let Some(at) = text[from..].find(flag) {
            let start = from + at;
            let after = start + flag.len();
            let boundary = text[..start]
                .chars()
                .next_back()
                .is_none_or(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '`' | ';' | '|'));
            let rest = &text[after..];
            let separated =
                flag.ends_with('=') || rest.starts_with(|c: char| c.is_whitespace() || c == '=');
            if boundary && separated {
                let value = rest.trim_start_matches([' ', '\t', '=']);
                let value = value.trim_start_matches(['"', '\'']);
                let value_at = text.len() - value.len();
                let token_len = value
                    .char_indices()
                    .find(|(_, c)| {
                        c.is_whitespace() || matches!(c, '"' | '\'' | '`' | ';' | '|' | '&')
                    })
                    .map_or(value.len(), |(i, _)| i);
                let token = &value[..token_len];
                if let Some(colon) = token.find(':')
                    && token.len() - colon > 4
                {
                    ranges.push(SensitiveRange {
                        start: value_at + colon + 1,
                        end: value_at + token_len,
                    });
                }
            }
            from = after;
        }
    }
}

/// Mask one CLI value token at `at`: quoted masks inside
/// the quotes, unquoted runs to a shell delimiter.
/// Placeholders (`<password>`, `$TOKEN`, `***`) and a
/// following flag are not values.
/// Spliced/continued tail of a CLI credential value:
/// `--password 'abc'"def"`, `--token abc""def`, or a
/// backslash-newline resumption. A spaced next word is
/// the next argument, not part of this value, so only
/// glued segments (and a glued `+` literal) claim it.
fn cli_splice_ranges(
    text: &str,
    mut at: usize,
    mut prev_quoted: bool,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    let mut consumed = false;
    for _ in 0..32 {
        let rest = &text[at..];
        let continued = if rest.starts_with("\\\r\n") {
            Some(at + 3)
        } else if rest.starts_with("\\\n") {
            Some(at + 2)
        } else if rest.starts_with('\n') && text[..at].ends_with('\\') {
            Some(at + 1)
        } else {
            None
        };
        if let Some(next) = continued {
            let next =
                next + text[next..].len() - text[next..].trim_start_matches([' ', '\t']).len();
            match continuation_segment(text, next, ranges) {
                Some((after, quoted)) => {
                    consumed = true;
                    at = after;
                    prev_quoted = quoted;
                    continue;
                }
                None => break,
            }
        }
        if rest.starts_with('+') && quoted_segment(text, at + 1).is_some() {
            let (after, quoted) =
                continuation_segment(text, at + 1, ranges).unwrap_or((at + 1, prev_quoted));
            consumed = true;
            at = after;
            prev_quoted = quoted;
            continue;
        }
        if splice_quoted_ok(text, at)
            || (prev_quoted
                && rest
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_'))
        {
            match continuation_segment(text, at, ranges) {
                Some((after, quoted)) => {
                    consumed = true;
                    at = after;
                    prev_quoted = quoted;
                    continue;
                }
                None => break,
            }
        }
        break;
    }
    consumed
}

/// A CLI secret flag's value that names where the
/// secret is read from (`-pass stdin`,
/// `-pass env:DB_PASS`, `--secret-string
/// file:///dev/stdin`), not the secret itself.
fn cli_locator_value(value: &str) -> bool {
    matches!(
        value,
        "stdin" | "/dev/stdin" | "/dev/null" | "@-" | "@/dev/stdin"
    ) || value.starts_with("/dev/fd/")
        || value.starts_with("file:/")
        || value.strip_prefix("env:").is_some_and(|name| {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
        || value
            .strip_prefix("fd:")
            .is_some_and(|fd| !fd.is_empty() && fd.chars().all(|c| c.is_ascii_digit()))
}

fn cli_value_range(text: &str, at: usize, ranges: &mut Vec<SensitiveRange>) {
    let rest = &text[at..];
    let rest = rest.trim_start_matches([' ', '\t']);
    let at = text.len() - rest.len();
    if rest.starts_with(['<', '[', '{', '$', '*']) {
        return;
    }
    if let Some(q @ ('"' | '\'')) = rest.chars().next() {
        let inner = &rest[q.len_utf8()..];
        let inner = &inner[..inner.find(q).unwrap_or(inner.len())];
        if cli_locator_value(inner) {
            return;
        }
        let after = at + q.len_utf8() + inner.len() + q.len_utf8();
        let spliced = cli_splice_ranges(text, after.min(text.len()), true, ranges);
        if inner.len() >= 4 || (spliced && !inner.is_empty()) {
            ranges.push(SensitiveRange {
                start: at + q.len_utf8(),
                end: at + q.len_utf8() + inner.len(),
            });
        }
        return;
    }
    // A following flag means this one took no value
    // (`--token --verbose` in prose or a bare switch).
    if rest.starts_with("--") {
        return;
    }
    let len = rest
        .char_indices()
        .find(|(_, c)| {
            c.is_whitespace() || matches!(c, '"' | '\'' | '`' | ';' | '|' | '&' | '<' | '>' | ')')
        })
        .map_or(rest.len(), |(i, _)| i);
    if cli_locator_value(&rest[..len]) {
        return;
    }
    let spliced = rest[..len].chars().any(|c| c.is_ascii_alphanumeric())
        && cli_splice_ranges(text, at + len, false, ranges);
    if len >= 4 || (spliced && len > 0) {
        let mask_end = if spliced && rest[..len].ends_with('\\') && rest[len..].starts_with('\n') {
            at + len - 1
        } else {
            at + len
        };
        if mask_end > at {
            ranges.push(SensitiveRange {
                start: at,
                end: mask_end,
            });
        }
    }
}

/// Whether a flag's last component names where the
/// secret lives or how it is produced (`--password-
/// file`, `--token-command`), not the secret.
fn locator_flag(parts: &[&str]) -> bool {
    matches!(
        parts.last(),
        Some(
            &"file"
                | &"path"
                | &"name"
                | &"id"
                | &"url"
                | &"env"
                | &"stdin"
                | &"prompt"
                | &"eval"
                | &"cmd"
                | &"command"
        )
    )
}

/// Whether a long CLI flag's name carries a secret.
fn cli_secret_flag(name: &str, parts: &[&str]) -> bool {
    parts.iter().any(|part| {
    matches!(
        *part,
        "password"
            | "passwd"
            | "passphrase"
            | "passcode"
            | "token"
            | "secret"
            | "credential"
            | "credentials"
            | "otp"
    )
}) || name == "apikey"
    // `--pass` / `--db-pass` (redis-cli, mongosh);
    // `--pass-through` names no secret.
    || name == "pass"
    || name.ends_with("-pass")
    // Credential-bearing key flags (`--private-key`,
    // `--license-key`, `--signing-key`); a bare
    // `--key` / `--public-key` / `--sort-key` names
    // no secret and stays readable.
    || (parts.contains(&"key")
        && parts.iter().any(|part| {
            matches!(
                *part,
                "api"
                    | "private"
                    | "signing"
                    | "encryption"
                    | "master"
                    | "license"
                    | "licence"
                    | "activation"
                    | "product"
                    | "access"
                    | "auth"
            )
        }))
}

/// Quoted credentials after the keyword, including
/// inside a quoted script where token parsing sees
/// one string.
fn quoted_credential_ranges(text: &str, lower: &str, ranges: &mut Vec<SensitiveRange>) {
    // `password "…"` / `PASSWORD '…'` quoted after the
    // keyword, including inside a quoted script where
    // token parsing sees one string (AppleScript
    // `do shell script … password "…"` , SQL
    // `ALTER USER … PASSWORD '…'` in `psql -c "…"`).
    // Only a secret-shaped inner value masks, so
    // `password "reset"` in prose stays readable.
    for word in ["password", "passwd"] {
        let mut from = 0;
        while let Some(at) = lower[from..].find(word) {
            let start = from + at;
            let after = start + word.len();
            let rest = text[after..].trim_start_matches([' ', '\t']);
            let rest_at = text.len() - rest.len();
            if let Some(q @ ('"' | '\'')) = rest.chars().next() {
                let inner = &rest[q.len_utf8()..];
                if let Some(close) = inner.find(q) {
                    let value = &inner[..close];
                    let shaped = value.len() >= 6
                        && (value.chars().any(|c| c.is_ascii_digit())
                            || (value.chars().any(|c| c.is_ascii_lowercase())
                                && value.chars().any(|c| c.is_ascii_uppercase()))
                            || value
                                .chars()
                                .any(|c| !c.is_ascii_alphanumeric() && c != ' '));
                    if shaped && !value.contains(' ') {
                        ranges.push(SensitiveRange {
                            start: rest_at + q.len_utf8(),
                            end: rest_at + q.len_utf8() + close,
                        });
                    }
                }
            }
            from = after;
        }
    }
    // PowerShell `ConvertTo-SecureString <value>
    // -AsPlainText`: the plaintext argument is the
    // secret; without `-AsPlainText` the argument is
    // an encrypted string or a variable and stays.
    let mut from = 0;
    while let Some(at) = lower[from..].find("convertto-securestring") {
        let start = from + at;
        let after = start + "convertto-securestring".len();
        let window = &lower[after..(after + 200).min(lower.len())];
        if window.contains("-asplaintext") {
            let rest = text[after..].trim_start_matches([' ', '\t', '(']);
            // The `-String` parameter name is not the
            // value (`ConvertTo-SecureString -String
            // <password> -AsPlainText` masked the flag
            // and left the password showing).
            let rest = if rest
                .get(..7)
                .is_some_and(|flag| flag.eq_ignore_ascii_case("-string"))
                && rest[7..].chars().next().is_some_and(char::is_whitespace)
            {
                rest[7..].trim_start_matches([' ', '\t'])
            } else {
                rest
            };
            cli_value_range(text, text.len() - rest.len(), ranges);
        }
        from = after;
    }
}

/// Single-dash long flags (Go/Java tool spelling:
/// `influx -password …`, `tool -api-key …`,
/// `keytool -storepass …`): the flag name carries
/// the secret exactly as the `--` spelling does.
fn single_dash_long_flag_ranges(text: &str, lower: &str, ranges: &mut Vec<SensitiveRange>) {
    // Single-dash long flags (Go/Java tool spelling:
    // `influx -password …`, `tool -api-key …`,
    // `keytool -storepass …`): the flag name carries
    // the secret exactly as the `--` spelling does.
    let mut from = 0;
    while let Some(at) = text[from..].find('-') {
        let start = from + at;
        let boundary = text[..start].chars().next_back().is_none_or(|c| {
            c.is_whitespace() || matches!(c, '"' | '\'' | '`' | ';' | '|' | '&' | '(')
        });
        if !boundary || text[start..].starts_with("--") {
            from = start + 1;
            continue;
        }
        let name_start = start + 1;
        let name_len = text[name_start..]
            .char_indices()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '-'))
            .map_or(text.len() - name_start, |(i, _)| i);
        let name = &lower[name_start..name_start + name_len];
        let parts: Vec<&str> = name.split('-').collect();
        // `dscl . -passwd /Users/bob <password>`:
        // the value after `-passwd` is the user path,
        // the password follows it (account commands).
        let seg_start = text[..start]
            .rfind(['\n', ';', '|', '&'])
            .map_or(0, |i| i + 1);
        let secret_flag = name_len > 1
            && !(name == "passwd" && lower[seg_start..start].contains("dscl"))
            && (cli_secret_flag(name, &parts)
                || matches!(name, "storepass" | "keypass" | "truststorepass" | "pw"))
            && !name.starts_with("ask-")
            && !name.starts_with("prompt-")
            && !locator_flag(&parts);
        if secret_flag {
            let after = name_start + name_len;
            if text[after..].starts_with('=') {
                cli_value_range(text, after + 1, ranges);
            } else if text[after..].starts_with([' ', '\t']) {
                cli_value_range(text, after, ranges);
            }
        }
        from = name_start.max(start + 1);
    }
}

/// Space-separated CLI credentials: `--password …`,
/// `--api-key …`, `--access-token …`, the netrc
/// `machine … login … password …` spelling, and the
/// `-p` password flag of the tools that define it that
/// way (sshpass, docker login, mysql's attached form).
/// No `=`/`:` separator claims any of these, and a bare
/// `TOKEN word` in prose stays readable: the flag, the
/// netrc context, or the command is the shape.
fn cli_secret_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let lower = text.to_ascii_lowercase();
    // Long flags whose name carries a secret component.
    let mut from = 0;
    while let Some(at) = text[from..].find("--") {
        let start = from + at;
        let boundary = text[..start].chars().next_back().is_none_or(|c| {
            c.is_whitespace() || matches!(c, '"' | '\'' | '`' | ';' | '|' | '&' | '(')
        });
        let name_start = start + 2;
        let name_len = text[name_start..]
            .char_indices()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '-'))
            .map_or(text.len() - name_start, |(i, _)| i);
        let name = &lower[name_start..name_start + name_len];
        let parts: Vec<&str> = name.split('-').collect();
        let secret_flag = cli_secret_flag(name, &parts);
        // `--password-file <path>` / `--secret-name <name>`
        // name where the secret lives, not the secret.
        // Boolean spellings name where the secret
        // comes from, not the secret: `--password-
        // stdin`, `--ask-vault-pass`, `--password-
        // prompt`, and OpenVPN's `--auth-user-pass
        // [file]` (the file path stays; the inline
        // block's contents mask as XML).
        let secret_flag = secret_flag
            && name != "auth-user-pass"
            && !name.starts_with("ask-")
            && !name.starts_with("prompt-")
            && !locator_flag(&parts);
        if boundary && secret_flag {
            let after = name_start + name_len;
            if text[after..].starts_with('=') {
                cli_value_range(text, after + 1, ranges);
            } else if text[after..].starts_with([' ', '\t']) {
                cli_value_range(text, after, ranges);
            }
        }
        from = name_start.max(start + 2);
    }
    single_dash_long_flag_ranges(text, &lower, ranges);
    // netrc: `password <value>` after a machine/login
    // entry (entries may span lines).
    for word in ["password", "passwd"] {
        let mut from = 0;
        while let Some(at) = lower[from..].find(word) {
            let start = from + at;
            let after = start + word.len();
            let word_boundary = text[..start]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_')
                && text[after..]
                    .chars()
                    .next()
                    .is_some_and(|c| c == ' ' || c == '\t');
            let window_start = start.saturating_sub(200);
            let window = &lower[window_start..start];
            let netrc = window.contains("machine ")
                || window.contains("login ")
                || window.contains("\nlogin\t")
                || window.contains("default login");
            if word_boundary && netrc {
                cli_value_range(text, after, ranges);
            }
            from = after;
        }
    }
    quoted_credential_ranges(text, &lower, ranges);
    // `-p` where the command defines it as the password.
    let mut from = 0;
    while let Some(at) = text[from..].find("-p") {
        let start = from + at;
        let boundary = text[..start]
            .chars()
            .next_back()
            .is_none_or(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '`' | ';' | '|' | '&'));
        if boundary {
            // The command segment: since the last shell
            // separator or line start.
            let seg_start = text[..start]
                .rfind(['\n', ';', '|', '&'])
                .map_or(0, |i| i + 1);
            let segment = &lower[seg_start..start];
            let spaced = segment.contains("sshpass")
                || segment.contains("mongo")
                || segment.contains("twine")
                || segment.contains("cqlsh")
                || segment.contains("ncftp")
                || segment.contains("rdesktop")
                || segment.contains("evil-winrm")
                || segment.contains("crackmapexec")
                || segment.contains("netexec")
                // Registry/cloud logins define `-p` as
                // the password only under `login`
                // (`podman run -p 8080:80` publishes).
                || (segment.contains("login")
                    && [
                        "docker", "podman", "buildah", "nerdctl", "skopeo", "oras", "crane",
                        "helm", "az ",
                    ]
                    .iter()
                    .any(|cmd| segment.contains(cmd)));
            let attached_only = segment.contains("mysql") || segment.contains("mariadb");
            let after = start + 2;
            let attached = text[after..]
                .chars()
                .next()
                .is_some_and(|c| !c.is_whitespace());
            if spaced || (attached_only && attached) {
                cli_value_range(text, after, ranges);
            }
        }
        from = start + 2;
    }
}

/// One whitespace-separated token on a config line.
#[derive(Debug, Clone, Copy)]
struct NetToken {
    start: usize,
    end: usize,
}

/// Tokens on one line: a quoted string is one token
/// (quotes included), anything else runs to whitespace.
fn net_tokens(text: &str, start: usize, end: usize) -> Vec<NetToken> {
    let mut tokens = Vec::new();
    let mut at = start;
    while at < end {
        let rest = &text[at..end];
        let skipped = rest.len() - rest.trim_start().len();
        at += skipped;
        if at >= end {
            break;
        }
        let rest = &text[at..end];
        let len = if let Some(q @ ('"' | '\'')) = rest.chars().next() {
            rest[q.len_utf8()..]
                .find(q)
                .map_or(rest.len(), |close| q.len_utf8() + close + q.len_utf8())
        } else {
            rest.char_indices()
                .find(|(_, c)| c.is_whitespace())
                .map_or(rest.len(), |(i, _)| i)
        };
        tokens.push(NetToken {
            start: at,
            end: at + len,
        });
        at += len.max(1);
    }
    tokens
}

/// A token as a lowercase keyword: trailing sentence
/// punctuation (`secret;`, `olcRootPW:`) is not part
/// of the command word.
fn net_kw(text: &str, token: NetToken) -> String {
    let raw = &text[token.start..token.end];
    let stripped = raw.trim_end_matches([';', ':', ',']);
    // A lone `:` (the ipsec.secrets separator) is the
    // keyword itself, not punctuation after one.
    if stripped.is_empty() {
        raw.to_ascii_lowercase()
    } else {
        stripped.to_ascii_lowercase()
    }
}

/// Whether token `idx` is the keyword `word`.
fn net_is(text: &str, tokens: &[NetToken], idx: usize, word: &str) -> bool {
    tokens
        .get(idx)
        .is_some_and(|token| net_kw(text, *token) == word)
}

/// The maskable span of a value token: inside the
/// quotes when quoted, without trailing `;`/`,` when
/// bare. Placeholders (`<password>`, `$TOKEN`, `***`)
/// and short values are not secrets; a `$9$…` hash or
/// an LDAP `{SSHA}…` value is, despite opening with
/// the placeholder characters.
fn net_value_span(text: &str, token: NetToken) -> Option<(usize, usize)> {
    let raw = &text[token.start..token.end];
    let (start, end) = if raw.len() >= 2
        && ((raw.starts_with('"') && raw.ends_with('"'))
            || (raw.starts_with('\'') && raw.ends_with('\'')))
    {
        (token.start + 1, token.end - 1)
    } else {
        let trimmed = raw.trim_end_matches([';', ',']);
        (token.start, token.start + trimmed.len())
    };
    let value = &text[start..end];
    // A YAML anchor/tag (`&anchor`, `!!str`) prefixes
    // an assigned value; it is not the value itself.
    let placeholder = value.starts_with(['<', '[', '&', '!'])
        || (value.starts_with('{')
            && !["{SSHA", "{SHA}", "{SMD5}", "{MD5}", "{CRYPT}"]
                .iter()
                .any(|scheme| value.starts_with(scheme)))
        || (value.starts_with('$')
            && value[1..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_uppercase() || matches!(c, '_' | '{')))
        || value.chars().all(|c| matches!(c, '*' | 'x' | 'X'));
    (value.len() >= 4 && !placeholder && !value.eq_ignore_ascii_case("none"))
        .then_some((start, end))
}

/// Whether a value looks like a credential rather
/// than an English word: digits, mixed case, or
/// symbol-bearing, at a plausible length. This is
/// what lets `password hunter2pass` mask mid-sentence
/// while `password reset instructions` stays prose.
fn net_secret_shaped(text: &str, token: NetToken) -> bool {
    let Some((start, end)) = net_value_span(text, token) else {
        return false;
    };
    let value = &text[start..end];
    value.len() >= 20
        || (value.len() >= 6
            && (value.chars().any(|c| c.is_ascii_digit())
                || (value.chars().any(|c| c.is_ascii_lowercase())
                    && value.chars().any(|c| c.is_ascii_uppercase()))
                || (value.chars().any(|c| c.is_ascii_alphabetic())
                    && value
                        .chars()
                        .any(|c| !c.is_ascii_alphanumeric() && c != '-' && c != '_'))))
}

/// Whether the token after a value reads as config
/// trailing matter (`community X RO`, `key X address
/// …`) rather than the next word of a sentence.
fn net_trailing(text: &str, tokens: &[NetToken], idx: usize) -> bool {
    let Some(token) = tokens.get(idx) else {
        return false;
    };
    let kw = net_kw(text, *token);
    kw.chars().all(|c| c.is_ascii_digit()) && !kw.is_empty()
        || matches!(
            kw.as_str(),
            "ro" | "rw"
                | "view"
                | "authorization"
                | "address"
                | "hostname"
                | "role"
                | "auth"
                | "priv"
                | "version"
                | "traps"
                | "informs"
                | "transmit-key"
                | "level"
                | "expire"
                | "access-class"
                | "local"
                | "remote"
                | "udp-port"
                | "timeout"
                | "login"
                | "acl"
                | "aes"
                | "tkip"
                | "{"
                | "}"
                | ";"
        )
}

/// Mask the value at token `idx` when the line shape
/// claims it: forced by a distinctive command, last
/// on the line, followed by config trailing matter,
/// or secret-shaped. A plain word followed by more
/// prose (`password reset in the panel`) stays.
fn net_mask_value(
    text: &str,
    tokens: &[NetToken],
    idx: usize,
    force: bool,
    ranges: &mut Vec<SensitiveRange>,
) {
    let Some(token) = tokens.get(idx) else {
        return;
    };
    // A parenthesized qualifier (`password (base64):
    // …`, `api_key [prod]: …`) describes the value
    // after it; masking it left the value showing.
    let raw = &text[token.start..token.end];
    let qualifier =
        (raw.starts_with('(') && raw.contains(')')) || (raw.starts_with('[') && raw.contains(']'));
    if qualifier
        && (raw.ends_with([':', '='])
            || tokens
                .get(idx + 1)
                .is_some_and(|next| text[next.start..next.end].starts_with([':', '='])))
    {
        return;
    }
    // A substitution value (`password: $(echo …)`,
    // `secret $(printf …)`): the command stays,
    // its producer literal masks.
    if raw.starts_with("$(") || raw.starts_with("<(") {
        assignment_substitution_ranges(text, token.start, ranges);
        return;
    }
    let claimed = force
        || idx + 1 == tokens.len()
        || net_trailing(text, tokens, idx + 1)
        || net_secret_shaped(text, *token);
    if claimed && let Some((start, end)) = net_value_span(text, *token) {
        ranges.push(SensitiveRange { start, end });
    }
}

/// Step over the modifier tokens between a command
/// keyword and its value: an encryption-type digit
/// (`password 7 …`, `secret 9 …`), an algorithm name
/// (`secret sha512 …`, `message-digest-key 1 md5 …`),
/// or a form word (`wpa-psk ascii 0 …`,
/// `pre-shared-key local …`, `community read …`,
/// `password cipher …`, `FortiGate` `set password ENC
/// …`). A modifier that is itself the last plausible
/// value (`community read RO`) is not stepped over.
fn net_value_idx(text: &str, tokens: &[NetToken], mut idx: usize) -> usize {
    while idx + 1 < tokens.len() {
        let kw = net_kw(text, tokens[idx]);
        let next = net_kw(text, tokens[idx + 1]);
        let type_digit = kw.len() == 1 && kw.chars().all(|c| c.is_ascii_digit());
        let key_id = !kw.is_empty()
            && kw.chars().all(|c| c.is_ascii_digit())
            && matches!(next.as_str(), "md5" | "sha1" | "sha256" | "sha512");
        // WEP key size (`encryption key 1 size 128bit
        // 0 …`) rides between the slot and the key.
        let bit_size = kw
            .strip_suffix("bit")
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        let modifier = type_digit
            || key_id
            || bit_size
            || matches!(
                kw.as_str(),
                "sha512"
                    | "sha384"
                    | "sha256"
                    | "sha224"
                    | "sha1"
                    | "sha"
                    | "md5"
                    | "hmac-md5"
                    | "hmac-sha1"
                    | "hmac-sha256"
                    | "hmac-sha512"
                    | "aes128"
                    | "aes192"
                    | "aes256"
                    | "des"
                    | "3des"
                    | "ascii"
                    | "hex"
                    | "ascii-text"
                    | "hexadecimal"
                    | "cipher"
                    | "irreversible-cipher"
                    | "simple"
                    | "hash"
                    | "hashed"
                    | "encrypted"
                    | "size"
                    | "enc"
                    | "local"
                    | "remote"
                    | "read"
                    | "write"
                    | "type"
            );
        // A digit after a modifier is the next modifier
        // (`wpa-psk ascii 0 …`, `md5 7 …`), not trailing
        // matter; a trailing word (`community read RO`)
        // means the modifier word was the value itself.
        let next_trailing = net_trailing(text, tokens, idx + 1)
            && !(next.len() == 1 && next.chars().all(|c| c.is_ascii_digit()));
        if !modifier || next_trailing {
            break;
        }
        idx += 1;
    }
    idx
}

/// `password is …` / `secret is …` in prose: only a
/// secret-shaped value masks, so `password is
/// required` stays readable.
fn net_is_value(text: &str, tokens: &[NetToken], idx: usize, ranges: &mut Vec<SensitiveRange>) {
    if let Some(token) = tokens.get(idx)
        && net_secret_shaped(text, *token)
        && let Some((start, end)) = net_value_span(text, *token)
    {
        ranges.push(SensitiveRange { start, end });
    }
}

/// Distinctive keyword shapes handled before the
/// main keyword match; returns whether token `i`
/// was claimed.
fn network_mode_ranges(
    text: &str,
    tokens: &[NetToken],
    i: usize,
    kw: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    // Huawei/H3C mode commands carry the value
    // after algorithm + form words (`authentication-
    // mode sha cipher …`, `privacy-mode aes128
    // cipher …`, OSPF/IS-IS `…-authentication-mode
    // md5 1 cipher …`). A stepped-over cipher/simple
    // forces the value; a bare algorithm name at
    // line end is public config, not a secret.
    if kw == "privacy-mode" || kw == "authentication-mode" || kw.ends_with("-authentication-mode") {
        let value = net_value_idx(text, tokens, i + 1);
        let form = (i + 1..value).any(|j| {
            matches!(
                net_kw(text, tokens[j]).as_str(),
                "cipher" | "simple" | "irreversible-cipher"
            )
        });
        let bare_algo = value == tokens.len() - 1
            && tokens.get(value).is_some_and(|token| {
                matches!(
                    net_kw(text, *token).as_str(),
                    "md5"
                        | "sha"
                        | "sha224"
                        | "sha256"
                        | "sha384"
                        | "sha512"
                        | "hmac-md5"
                        | "hmac-sha256"
                        | "aes128"
                        | "aes192"
                        | "aes256"
                        | "des"
                        | "3des"
                )
            });
        if !bare_algo {
            net_mask_value(text, tokens, value, form, ranges);
        }
        return true;
    }
    // nmcli property names are distinctive enough
    // to claim the next token (`wifi-sec.psk …`,
    // `802-11-wireless-security.wep-key0 …`,
    // `802-1x.password …`, `…leap-password …`,
    // `802-1x.private-key-password …`, `gsm.pin …`).
    // `vpn.secrets` carries either a bare value or a
    // compound `password=…,group-password=…` string;
    // the compound's assignments mask value-wise, so
    // only the bare form claims the whole token.
    let dotted = kw.rsplit_once('.').map_or("", |(_, tail)| tail);
    if matches!(dotted, "psk" | "password")
        || dotted.ends_with("-password")
        || dotted.starts_with("wep-key")
        || (dotted == "pin" && (kw.starts_with("gsm.") || kw.contains("802-1x.")))
    {
        net_mask_value(text, tokens, i + 1, true, ranges);
        return true;
    }
    if dotted == "secrets"
        && tokens
            .get(i + 1)
            .is_some_and(|token| !text[token.start..token.end].contains('='))
    {
        net_mask_value(text, tokens, i + 1, true, ranges);
        return true;
    }
    // OpenWrt UCI WEP slots (`option key1 '…'`);
    // the unnumbered `option key` is the `key` arm.
    if matches!(kw, "key0" | "key1" | "key2" | "key3" | "key4")
        && i > 0
        && net_is(text, tokens, i - 1, "option")
    {
        net_mask_value(text, tokens, i + 1, false, ranges);
        return true;
    }
    // iwconfig's `enc` spelling of the WEP key;
    // mode words after it are public.
    if kw == "enc" && net_is(text, tokens, 0, "iwconfig") {
        if !matches!(
            tokens
                .get(i + 1)
                .map(|token| net_kw(text, *token))
                .as_deref(),
            Some("open" | "restricted" | "off" | "on")
        ) {
            net_mask_value(text, tokens, i + 1, true, ranges);
        }
        return true;
    }
    false
}

/// Prose claims under the short names (`pwd is …`,
/// `token is …`, `pin is 1234`): only a
/// secret-shaped value masks.
fn prose_is_ranges(
    text: &str,
    tokens: &[NetToken],
    i: usize,
    kw: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    match kw {
        // The same prose claim under the short
        // names (`pwd is …`, `token is …`,
        // `api-key is …`): only a secret-shaped
        // value masks, and a bare `pwd`/`token`
        // with no `is` is a command or a word.
        "pwd" | "passwd" | "passcode" | "token" | "api-key" | "apikey" => {
            if net_is(text, tokens, i + 1, "is") {
                net_is_value(text, tokens, i + 2, ranges);
            } else if net_is(text, tokens, i + 1, "for") {
                for j in i + 2..tokens.len().min(i + 6) {
                    if net_is(text, tokens, j, "is") {
                        net_is_value(text, tokens, j + 1, ranges);
                        break;
                    }
                }
            }
        }
        "pin" => {
            // `pin is 1234`: the digit run is too
            // short for the secret-shaped guard.
            if net_is(text, tokens, i + 1, "is")
                && let Some(token) = tokens.get(i + 2)
                && let Some((start, end)) = net_value_span(text, *token)
                && (4..=8).contains(&(end - start))
                && text[start..end].bytes().all(|b| b.is_ascii_digit())
            {
                ranges.push(SensitiveRange { start, end });
            }
        }
        _ => return false,
    }
    true
}

/// Keyword-led network-device secrets on one line:
/// `enable secret/password`, `username … secret`,
/// bare `password`/`passphrase`/`psk` values, SNMP
/// `community`, the hyphenated key commands, and the
/// LDAP/net-snmp spellings. No `=`/`:` separator
/// claims any of these; the command word plus the
/// value's place on the line is the shape.
fn network_keyword_ranges(
    text: &str,
    tokens: &[NetToken],
    indented: bool,
    set_line: bool,
    ranges: &mut Vec<SensitiveRange>,
) {
    for i in 0..tokens.len() {
        let kw = net_kw(text, tokens[i]);
        if network_mode_ranges(text, tokens, i, &kw, ranges) {
            continue;
        }
        if prose_is_ranges(text, tokens, i, &kw, ranges) {
            continue;
        }
        match kw.as_str() {
            "enable"
                if net_is(text, tokens, i + 1, "secret")
                    || net_is(text, tokens, i + 1, "password") =>
            {
                let mut at = i + 2;
                if net_is(text, tokens, at, "level") {
                    at += 2;
                }
                let value = net_value_idx(text, tokens, at);
                net_mask_value(text, tokens, value, set_line || value != at, ranges);
            }
            "username" => {
                for j in i + 2..tokens.len().min(i + 10) {
                    if net_is(text, tokens, j, "nopassword") {
                        break;
                    }
                    if net_is(text, tokens, j, "password") || net_is(text, tokens, j, "secret") {
                        let value = net_value_idx(text, tokens, j + 1);
                        net_mask_value(text, tokens, value, set_line || value != j + 1, ranges);
                        break;
                    }
                }
            }
            "password" | "passphrase" | "pass-phrase" | "psk" | "psksecret" => {
                // `keepassxc-cli show -a Password
                // <db> <entry>`: the keyword is an
                // attribute name, the next token the
                // database file, not the password.
                if i > 0
                    && matches!(
                        net_kw(text, tokens[i - 1]).as_str(),
                        "-a" | "--attribute" | "--attributes"
                    )
                {
                    // attribute name, not a value
                } else if net_is(text, tokens, i + 1, "is") {
                    net_is_value(text, tokens, i + 2, ranges);
                } else if net_is(text, tokens, i + 1, "for") {
                    // `password for the wifi is …`: a
                    // short qualifier rides between the
                    // keyword and `is`; only a secret-
                    // shaped value claims it, so
                    // `password for the account is
                    // expired` stays prose.
                    for j in i + 2..tokens.len().min(i + 6) {
                        if net_is(text, tokens, j, "is") {
                            net_is_value(text, tokens, j + 1, ranges);
                            break;
                        }
                    }
                } else {
                    let value = net_value_idx(text, tokens, i + 1);
                    net_mask_value(text, tokens, value, set_line, ranges);
                }
            }
            "secret" => {
                if net_is(text, tokens, i + 1, "is") {
                    net_is_value(text, tokens, i + 2, ranges);
                } else if net_is(text, tokens, i + 1, "for") {
                    for j in i + 2..tokens.len().min(i + 6) {
                        if net_is(text, tokens, j, "is") {
                            net_is_value(text, tokens, j + 1, ranges);
                            break;
                        }
                    }
                } else {
                    // A bare `secret` is an English word
                    // (`secret ingredient`): it claims a
                    // value only on a config line (set/
                    // indented, as in BIND/Junos blocks)
                    // or when the value is secret-shaped.
                    let value = net_value_idx(text, tokens, i + 1);
                    let shaped = tokens
                        .get(value)
                        .is_some_and(|token| net_secret_shaped(text, *token));
                    if set_line || indented || shaped {
                        net_mask_value(text, tokens, value, set_line, ranges);
                    }
                }
            }
            "community" => community_ranges(text, tokens, i, set_line, ranges),
            _ => network_keyword_extra_ranges(text, tokens, i, &kw, indented, set_line, ranges),
        }
    }
}

/// The remaining keyword arms of
/// `network_keyword_ranges`: hyphenated key
/// commands, `IKEv2` pre-shared keys, HSRP
/// authentication, Redis/LDAP/snmpd/torrc config
/// keywords, and the weak `key`.
fn network_keyword_extra_ranges(
    text: &str,
    tokens: &[NetToken],
    i: usize,
    kw: &str,
    indented: bool,
    set_line: bool,
    ranges: &mut Vec<SensitiveRange>,
) {
    match kw {
            "key-string"
            | "wpa-psk"
            | "authentication-key"
            | "message-digest-key"
            | "shared-key"
            | "shared-secret"
            | "encrypted-password"
            | "plain-text-password" => {
                let value = net_value_idx(text, tokens, i + 1);
                net_mask_value(text, tokens, value, set_line, ranges);
            }
            "pre-shared-key" => {
                if net_is(text, tokens, i + 1, "address") || net_is(text, tokens, i + 1, "hostname")
                {
                    // IKEv2 keyring: `pre-shared-key
                    // address <ip> key <value>`; the
                    // address is not the secret.
                    for j in i + 2..tokens.len().min(i + 6) {
                        if net_is(text, tokens, j, "key") {
                            let value = net_value_idx(text, tokens, j + 1);
                            net_mask_value(text, tokens, value, true, ranges);
                            break;
                        }
                    }
                } else {
                    let value = net_value_idx(text, tokens, i + 1);
                    net_mask_value(text, tokens, value, set_line, ranges);
                }
            }
            "authentication" => {
                // HSRP simple authentication carries the
                // password bare (`standby 1 authentication
                // <value>`); only a secret-shaped value
                // claims it, so `authentication required`
                // and `authentication mode md5` stay.
                net_is_value(text, tokens, i + 1, ranges);
            }
            // Redis config auth (`requirepass …`,
            // `masterauth …`, `sentinel-pass …`).
            "requirepass" | "masterauth" | "sentinel-pass" | "rootpw" | "bindpw" | "olcrootpw"
            | "defcommunity" | "defauthpassphrase" | "defprivpassphrase"
            // snmpd.conf community lines and torrc's
            // control password (plain or hashed): the
            // keyword is distinctive config vocabulary,
            // so the next token is the credential even
            // when it reads as an ordinary word.
            | "rocommunity" | "rwcommunity" | "rocommunity6" | "rwcommunity6"
            | "controlpassword" | "hashedcontrolpassword" => {
                net_mask_value(text, tokens, i + 1, true, ranges);
            }
            "auth-pass" => auth_pass_ranges(text, tokens, i, ranges),
            "key" => network_key_ranges(text, tokens, i, indented, set_line, ranges),
        _ => {}
    }
}

/// An SNMP community value: only the hyphenated
/// command or a Junos `set` line forces it, since
/// plain `snmp community strings should …` is prose;
/// the guard still masks a value last on the line or
/// before `RO`.
fn community_ranges(
    text: &str,
    tokens: &[NetToken],
    i: usize,
    set_line: bool,
    ranges: &mut Vec<SensitiveRange>,
) {
    let value = net_value_idx(text, tokens, i + 1);
    let context = set_line
        || (i > 0
            && matches!(
                net_kw(text, tokens[i - 1]).as_str(),
                "snmp-server" | "snmp-agent"
            ));
    net_mask_value(text, tokens, value, context, ranges);
}

/// Sentinel's per-master password names the master
/// first (`sentinel auth-pass <master> <password>`):
/// the value is the second token, and masking the
/// first hid the master name while the password
/// showed. A lone value keeps the old reading.
fn auth_pass_ranges(text: &str, tokens: &[NetToken], i: usize, ranges: &mut Vec<SensitiveRange>) {
    let value = if i > 0 && net_is(text, tokens, i - 1, "sentinel") && tokens.get(i + 2).is_some() {
        i + 2
    } else {
        i + 1
    };
    net_mask_value(text, tokens, value, true, ranges);
}

/// The weak keyword `key`: it claims a value only in
/// a config context — indented under a block
/// (`radius server` / key-chain `key-string` lines),
/// quoted on a Junos `set` line, `FortiGate`
/// `set key ENC …`, after `pre-shared`, or as a bare
/// secret-shaped line. A named block (`key "rndc-key"
/// {` in BIND/DHCP) names the key, not its secret.
fn network_key_ranges(
    text: &str,
    tokens: &[NetToken],
    i: usize,
    indented: bool,
    set_line: bool,
    ranges: &mut Vec<SensitiveRange>,
) {
    if net_is(text, tokens, i + 2, "{") {
        return;
    }
    // `api key is …` / `secret key is …` in prose.
    if i > 0
        && matches!(
            net_kw(text, tokens[i - 1]).as_str(),
            "api" | "secret" | "private" | "access"
        )
        && net_is(text, tokens, i + 1, "is")
    {
        net_is_value(text, tokens, i + 2, ranges);
        return;
    }
    // WEP key commands: Cisco `encryption key 1 size
    // 128bit 0 <hex> transmit-key`, `wep key …`, and
    // iwconfig `key s:…` / `key <hex>` (mode words
    // stay). A hex-shaped value forces the mask even
    // mid-line; prose (`encryption key management …`)
    // is neither hex nor claimed by place.
    let prev = (i > 0).then(|| net_kw(text, tokens[i - 1]));
    if matches!(prev.as_deref(), Some("encryption" | "wep")) {
        let value = net_value_idx(text, tokens, i + 1);
        let hex = tokens.get(value).is_some_and(|token| {
            let raw = &text[token.start..token.end];
            raw.len() >= 10
                && raw
                    .chars()
                    .all(|c| c.is_ascii_hexdigit() || matches!(c, '-' | ':'))
        });
        net_mask_value(text, tokens, value, hex, ranges);
        return;
    }
    if net_is(text, tokens, 0, "iwconfig") {
        if !matches!(
            tokens
                .get(i + 1)
                .map(|token| net_kw(text, *token))
                .as_deref(),
            Some("open" | "restricted" | "off" | "on")
        ) {
            net_mask_value(text, tokens, i + 1, true, ranges);
        }
        return;
    }
    // H3C RADIUS scheme keys: `key authentication
    // cipher …` / `key accounting simple …`.
    if net_is(text, tokens, i + 1, "authentication") || net_is(text, tokens, i + 1, "accounting") {
        let value = net_value_idx(text, tokens, i + 2);
        let form = (i + 2..value).any(|j| {
            matches!(
                net_kw(text, tokens[j]).as_str(),
                "cipher" | "simple" | "irreversible-cipher"
            )
        });
        net_mask_value(text, tokens, value, form, ranges);
        return;
    }
    let value = net_value_idx(text, tokens, i + 1);
    let quoted = tokens
        .get(value)
        .is_some_and(|token| text[token.start..token.end].starts_with(['"', '\'']));
    let context = (i > 0
        && (net_is(text, tokens, i - 1, "pre-shared")
            || net_is(text, tokens, i - 1, "authentication")))
        || (set_line && (quoted || value != i + 1));
    if context {
        net_mask_value(text, tokens, value, true, ranges);
    } else if indented {
        net_mask_value(text, tokens, value, false, ranges);
    } else if i == 0 && tokens.len() == 2 {
        net_is_value(text, tokens, value, ranges);
    }
}

/// `SNMPv3` auth/priv passphrases after their algorithm
/// (`auth sha <value> priv aes 128 <value>`).
fn network_snmp_user_ranges(
    text: &str,
    tokens: &[NetToken],
    start: usize,
    ranges: &mut Vec<SensitiveRange>,
) {
    for i in start..tokens.len() {
        let kw = net_kw(text, tokens[i]);
        let algo = tokens.get(i + 1).map(|token| net_kw(text, *token));
        let claimed = matches!(
            (kw.as_str(), algo.as_deref()),
            (
                "auth",
                Some("md5" | "sha" | "sha224" | "sha256" | "sha384" | "sha512")
            ) | (
                "priv",
                Some("des" | "3des" | "aes" | "aes128" | "aes192" | "aes256")
            )
        );
        if claimed {
            let mut at = i + 2;
            if tokens
                .get(at)
                .is_some_and(|token| matches!(net_kw(text, *token).as_str(), "128" | "192" | "256"))
            {
                at += 1;
            }
            let value = net_value_idx(text, tokens, at);
            net_mask_value(text, tokens, value, true, ranges);
        }
    }
}

/// Command-led network-device secrets on one line:
/// `snmp-server host/user`, AAA server keys, ISAKMP
/// keys, net-snmp `createUser`, and the
/// strongSwan `ipsec.secrets` colon form.
fn network_command_ranges(text: &str, tokens: &[NetToken], ranges: &mut Vec<SensitiveRange>) {
    for i in 0..tokens.len() {
        let kw = net_kw(text, tokens[i]);
        match kw.as_str() {
            "snmp-server" if net_is(text, tokens, i + 1, "host") => {
                // `snmp-server host <ip> [traps]
                // [version 1|2c] <community>`; version 3
                // ends in a username, which stays.
                let mut last = tokens.len() - 1;
                if last >= i + 3 && net_is(text, tokens, last - 1, "udp-port") {
                    last -= 2;
                }
                let version = (i + 2..tokens.len()).find(|j| net_is(text, tokens, *j, "version"));
                let v3 = version.is_some_and(|j| net_is(text, tokens, j + 1, "3"));
                if !v3
                    && last > i + 2
                    && !matches!(
                        net_kw(text, tokens[last]).as_str(),
                        "traps" | "informs" | "version" | "1" | "2c"
                    )
                {
                    net_mask_value(text, tokens, last, true, ranges);
                }
            }
            "snmp-server" if net_is(text, tokens, i + 1, "user") => {
                network_snmp_user_ranges(text, tokens, i + 2, ranges);
            }
            "tacacs-server" | "radius-server" | "tacplus-server" => {
                for j in i + 1..tokens.len() {
                    if net_is(text, tokens, j, "key") {
                        let value = net_value_idx(text, tokens, j + 1);
                        net_mask_value(text, tokens, value, true, ranges);
                        break;
                    }
                }
            }
            "crypto"
                if net_is(text, tokens, i + 1, "isakmp") && net_is(text, tokens, i + 2, "key") =>
            {
                let value = net_value_idx(text, tokens, i + 3);
                net_mask_value(text, tokens, value, true, ranges);
            }
            "createuser" if i == 0 => {
                // net-snmp: `createUser <name> SHA
                // "<auth>" AES "<priv>"`; the algorithm
                // words claim the quoted values after
                // them.
                for j in 1..tokens.len() {
                    let algo = net_kw(text, tokens[j]);
                    if matches!(
                        algo.as_str(),
                        "md5"
                            | "sha"
                            | "sha224"
                            | "sha256"
                            | "sha384"
                            | "sha512"
                            | "des"
                            | "3des"
                            | "aes"
                            | "aes128"
                            | "aes192"
                            | "aes256"
                    ) {
                        let mut at = j + 1;
                        if tokens.get(at).is_some_and(|token| {
                            matches!(net_kw(text, *token).as_str(), "128" | "192" | "256")
                        }) {
                            at += 1;
                        }
                        let value = net_value_idx(text, tokens, at);
                        net_mask_value(text, tokens, value, true, ranges);
                    }
                }
            }
            ":" if tokens.get(i + 1).is_some_and(|token| {
                matches!(
                    net_kw(text, *token).as_str(),
                    "psk" | "eap" | "xauth" | "pin"
                )
            }) =>
            {
                // strongSwan `ipsec.secrets`:
                // `<id> : PSK "<value>"`.
                net_mask_value(text, tokens, i + 2, true, ranges);
            }
            _ => {}
        }
    }
}

/// Mask token `idx` as a command's credential
/// argument: forced, but a following flag or a
/// `$variable` means the command took no literal
/// value there.
fn mask_cli_token(text: &str, tokens: &[NetToken], idx: usize, ranges: &mut Vec<SensitiveRange>) {
    if tokens
        .get(idx)
        .is_some_and(|token| !text[token.start..token.end].starts_with(['-', '$']))
    {
        net_mask_value(text, tokens, idx, true, ranges);
    }
}

/// Mask the attached tail of a flag token
/// (`7z -p<value>`, `zip -P<value>`).
fn mask_attached(text: &str, token: NetToken, prefix_len: usize, ranges: &mut Vec<SensitiveRange>) {
    let raw = &text[token.start..token.end];
    let value = raw[prefix_len..].trim_end_matches([';', ',']);
    let placeholder =
        value.starts_with(['<', '$', '*']) || value.chars().all(|c| matches!(c, '*' | 'x' | 'X'));
    if value.len() >= 4 && !placeholder {
        ranges.push(SensitiveRange {
            start: token.start + prefix_len,
            end: token.start + prefix_len + value.len(),
        });
    }
}

/// Whether a kv-store key's last path segment names
/// a secret (`app/password`, `db-secret`).
fn secret_key_name(key: &str) -> bool {
    let base = key.rsplit('/').next().unwrap_or(key).to_ascii_lowercase();
    [
        "password", "passwd", "secret", "token", "apikey", "api-key", "api_key",
    ]
    .iter()
    .any(|word| base.contains(word))
}

/// `chpasswd` `user:pass` pairs and Redis ACL
/// `user … >pass` lines.
/// `ZooKeeper` `addauth digest <user>:<password>`
/// (zkCli/zookeeper-shell or a bare line); the
/// scheme word alone names no secret.
fn addauth_ranges(text: &str, tokens: &[NetToken], ranges: &mut Vec<SensitiveRange>) {
    for j in 0..tokens.len() {
        if net_is(text, tokens, j, "addauth")
            && let Some(token) = tokens.get(j + 2)
        {
            let raw = &text[token.start..token.end];
            if let Some(colon) = raw.find(':') {
                let pass = raw[colon + 1..].trim_end_matches(['\'', '"', ';', ',']);
                if pass.len() >= 4 && !pass.starts_with(['<', '$', '*']) {
                    ranges.push(SensitiveRange {
                        start: token.start + colon + 1,
                        end: token.start + colon + 1 + pass.len(),
                    });
                }
            }
        }
    }
}

fn pair_credential_ranges(text: &str, tokens: &[NetToken], ranges: &mut Vec<SensitiveRange>) {
    addauth_ranges(text, tokens, ranges);
    // chpasswd reads `user:password` pairs, often
    // piped in (`echo 'bob:…' | chpasswd`), so the
    // pair may sit before the command token.
    // newusers reads the same pair as the first
    // fields of a passwd-format line
    // (`bob:…:1000:1000::/home/bob:/bin/bash`), so
    // its password field ends at the next colon.
    let chpasswd = tokens.iter().any(|t| net_kw(text, *t) == "chpasswd");
    let newusers = tokens.iter().any(|t| net_kw(text, *t) == "newusers");
    if chpasswd || newusers {
        for token in tokens {
            let raw = &text[token.start..token.end];
            if raw.starts_with('-') {
                continue;
            }
            if let Some(colon) = raw.find(':') {
                let user = raw[..colon].trim_start_matches(['\'', '"']);
                let pass = raw[colon + 1..].trim_end_matches(['\'', '"', ';', ',']);
                let pass = if newusers && !chpasswd {
                    pass.split(':').next().unwrap_or(pass)
                } else {
                    pass
                };
                if !user.is_empty()
                    && user
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '\\'))
                    && pass.len() >= 4
                    && !pass.starts_with(['<', '$', '*'])
                {
                    ranges.push(SensitiveRange {
                        start: token.start + colon + 1,
                        end: token.start + colon + 1 + pass.len(),
                    });
                }
            }
        }
    }
    // Redis ACL line: `user <name> on >pass …`, and
    // the same rule issued as a command
    // (`redis-cli ACL SETUSER alice on >pass …`).
    if (net_is(text, tokens, 0, "user")
        && tokens
            .iter()
            .any(|t| matches!(net_kw(text, *t).as_str(), "on" | "off" | "reset")))
        || tokens.iter().any(|t| net_kw(text, *t) == "setuser")
    {
        for token in tokens {
            let raw = &text[token.start..token.end];
            if (raw.starts_with('>') || raw.starts_with('<')) && raw.len() >= 5 {
                mask_attached(text, *token, 1, ranges);
            }
        }
    }
}

/// Batch-mode password-file commands: mask the
/// last positional when `-b` is present and no
/// delete/verify/update flag is.
fn batch_password_ranges(
    text: &str,
    tokens: &[NetToken],
    i: usize,
    excluded: &[char],
    ranges: &mut Vec<SensitiveRange>,
) {
    let flags: String = (i + 1..tokens.len())
        .map(|j| &text[tokens[j].start..tokens[j].end])
        .filter(|raw| raw.starts_with('-'))
        .collect();
    let pos: Vec<usize> = (i + 1..tokens.len())
        .filter(|j| !text[tokens[*j].start..tokens[*j].end].starts_with('-'))
        .collect();
    if flags.contains('b')
        && !flags.contains(excluded)
        && pos.len() >= 2
        && let Some(last) = pos.last()
    {
        mask_cli_token(text, tokens, *last, ranges);
    }
}

/// Account-creation commands: `htpasswd -b`,
/// `openssl passwd`, Windows `net user`, `dscl -passwd`.
fn account_command_ranges(
    text: &str,
    tokens: &[NetToken],
    i: usize,
    cmd: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    match cmd {
        // Batch mode takes the password as the
        // last positional (`htpasswd -nb user
        // pass`, `mosquitto_passwd -b file user
        // pass`); delete/verify/update
        // positionals name no new secret.
        "htpasswd" => batch_password_ranges(text, tokens, i, &['D', 'v'], ranges),
        "mosquitto_passwd" => batch_password_ranges(text, tokens, i, &['D', 'U'], ranges),
        "openssl" if net_is(text, tokens, i + 1, "passwd") => {
            // `openssl passwd [-apr1|-6] [-salt x]
            // <password>…`; without an algorithm
            // flag only a secret-shaped positional
            // claims it (`openssl passwd command`
            // prose stays).
            let mut alg = false;
            let mut j = i + 2;
            while j < tokens.len() {
                let raw = &text[tokens[j].start..tokens[j].end];
                if matches!(raw, "-salt" | "-in") {
                    j += 2;
                    continue;
                }
                if raw.starts_with('-') {
                    alg |= matches!(
                        raw,
                        "-1" | "-5" | "-6" | "-apr1" | "-aixmd5" | "-md5" | "-sha512"
                    );
                    j += 1;
                    continue;
                }
                if alg {
                    mask_cli_token(text, tokens, j, ranges);
                } else {
                    net_is_value(text, tokens, j, ranges);
                }
                j += 1;
            }
        }
        "net" if net_is(text, tokens, i + 1, "user") => {
            // `net user <name> <password> [/add]`;
            // a `/`-switch in the password slot
            // means no password was given.
            if tokens
                .get(i + 3)
                .is_some_and(|t| !text[t.start..t.end].starts_with('/'))
            {
                mask_cli_token(text, tokens, i + 3, ranges);
            }
        }
        "dscl" => {
            for j in i + 1..tokens.len() {
                if net_kw(text, tokens[j]) == "-passwd" {
                    mask_cli_token(text, tokens, j + 2, ranges);
                }
            }
        }
        "mkpasswd" => {
            // `mkpasswd [-m sha-512] [-S salt]
            // <password> [salt]`; `-s` reads stdin and
            // takes no positional secret.
            let mut j = i + 1;
            while j < tokens.len() {
                let raw = &text[tokens[j].start..tokens[j].end];
                if matches!(raw, "-m" | "--method" | "-S" | "--salt" | "-R" | "--rounds") {
                    j += 2;
                    continue;
                }
                if raw.starts_with('-') {
                    j += 1;
                    continue;
                }
                mask_cli_token(text, tokens, j, ranges);
                break;
            }
        }
        "rabbitmqctl" => {
            // `rabbitmqctl add_user <user> <password>`
            // / `change_password <user> <password>`
            // (a `-n node` flag may precede the verb).
            for j in i + 1..tokens.len() {
                if matches!(
                    net_kw(text, tokens[j]).as_str(),
                    "add_user" | "change_password"
                ) {
                    mask_cli_token(text, tokens, j + 2, ranges);
                }
            }
        }
        "samba-tool" => {
            // `samba-tool user create <user> <password>`.
            for j in i + 1..tokens.len() {
                if net_is(text, tokens, j, "user") && net_is(text, tokens, j + 1, "create") {
                    mask_cli_token(text, tokens, j + 3, ranges);
                }
            }
        }
        "net" if net_is(text, tokens, i + 1, "rpc") && net_is(text, tokens, i + 2, "password") => {
            // `net rpc password <user> <password>
            // -U admin%<password>`: both passwords.
            mask_cli_token(text, tokens, i + 4, ranges);
            percent_user_ranges(text, tokens, i, ranges);
        }
        _ => return account_extra_ranges(text, tokens, i, cmd, ranges),
    }
    true
}

/// Windows/Bitwarden account commands: `net use`
/// positional, `bw unlock`/`bw login`, `ktpass
/// /pass`.
fn account_extra_ranges(
    text: &str,
    tokens: &[NetToken],
    i: usize,
    cmd: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    match cmd {
        "net" if net_is(text, tokens, i + 1, "use") => {
            // `net use \\share /user:alice <password>`
            // (or the password before `/user:`): the
            // bare token that is neither the share,
            // a drive letter, nor a `/`-switch.
            if (i + 2..tokens.len()).any(|j| {
                let kw = net_kw(text, tokens[j]);
                kw.starts_with("/user:") || kw.starts_with("/u:")
            }) {
                for j in i + 2..tokens.len() {
                    let raw = &text[tokens[j].start..tokens[j].end];
                    if !raw.starts_with('/')
                        && !raw.starts_with('\\')
                        && !raw.contains(":\\")
                        && !raw.ends_with(':')
                    {
                        mask_cli_token(text, tokens, j, ranges);
                        break;
                    }
                }
            }
        }
        "bw" if net_is(text, tokens, i + 1, "unlock") || net_is(text, tokens, i + 1, "login") => {
            // Bitwarden CLI: `bw unlock <password>`,
            // `bw login <email> <password>`; the
            // `--passwordenv`/`--passwordfile` values
            // name where the password lives and stay.
            let login = net_is(text, tokens, i + 1, "login");
            let mut pos: Vec<usize> = Vec::new();
            let mut j = i + 2;
            while j < tokens.len() {
                let raw = &text[tokens[j].start..tokens[j].end];
                if matches!(
                    raw,
                    "--passwordenv" | "--passwordfile" | "--method" | "--code" | "--sso"
                ) {
                    j += 2;
                    continue;
                }
                if !raw.starts_with('-') {
                    pos.push(j);
                }
                j += 1;
            }
            let target = if login { pos.get(1) } else { pos.first() };
            if let Some(target) = target {
                mask_cli_token(text, tokens, *target, ranges);
            }
        }
        "ktpass" => {
            // `ktpass /princ alice@EXAMPLE /pass
            // <password> /out alice.keytab`.
            for j in i + 1..tokens.len() {
                let kw = net_kw(text, tokens[j]);
                if kw == "/pass" {
                    mask_cli_token(text, tokens, j + 1, ranges);
                } else if let Some(value) = kw.strip_prefix("/pass:")
                    && value.len() >= 4
                {
                    let token = tokens[j];
                    ranges.push(SensitiveRange {
                        start: token.end - value.len(),
                        end: token.end,
                    });
                }
            }
        }
        _ => return account_extra2_ranges(text, tokens, i, cmd, ranges),
    }
    true
}

/// Wi-Fi, scheduled-task, remote-desktop, and
/// environment-setter commands: `wpa_passphrase`,
/// `networksetup -setairportnetwork`, `schtasks
/// /rp`, `xfreerdp /p:`, `setx`, `launchctl setenv`.
fn account_extra2_ranges(
    text: &str,
    tokens: &[NetToken],
    i: usize,
    cmd: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    match cmd {
        "wpa_passphrase" => {
            // `wpa_passphrase <ssid> <passphrase>`;
            // with no passphrase argument it prompts
            // on stdin and the ssid stays.
            if tokens
                .get(i + 2)
                .is_some_and(|t| !text[t.start..t.end].starts_with(['>', '<', '|']))
            {
                mask_cli_token(text, tokens, i + 2, ranges);
            }
        }
        "networksetup" if net_is(text, tokens, i + 1, "-setairportnetwork") => {
            // `networksetup -setairportnetwork <device>
            // <ssid> <password>`; without the password
            // it joins an open network.
            mask_cli_token(text, tokens, i + 4, ranges);
        }
        "schtasks" => {
            // `schtasks /create … /ru <user> /rp
            // <password>` (also `/rp:<password>` and
            // the remote-system `/p`).
            for j in i + 1..tokens.len() {
                let kw = net_kw(text, tokens[j]);
                if matches!(kw.as_str(), "/rp" | "/p") {
                    mask_cli_token(text, tokens, j + 1, ranges);
                } else if let Some(value) =
                    kw.strip_prefix("/rp:").or_else(|| kw.strip_prefix("/p:"))
                    && value.len() >= 4
                {
                    let token = tokens[j];
                    ranges.push(SensitiveRange {
                        start: token.end - value.len(),
                        end: token.end,
                    });
                }
            }
        }
        _ if cmd.starts_with("xfreerdp") || cmd.starts_with("wlfreerdp") => {
            // `xfreerdp /v:<host> /u:<user>
            // /p:<password>`.
            for token in &tokens[i + 1..] {
                let kw = net_kw(text, *token);
                if let Some(value) = kw.strip_prefix("/p:")
                    && value.len() >= 4
                {
                    let token = *token;
                    let raw = &text[token.start..token.end];
                    let value = raw[3..].trim_end_matches(['\'', '"', ';', ',']);
                    ranges.push(SensitiveRange {
                        start: token.start + 3,
                        end: token.start + 3 + value.len(),
                    });
                }
            }
        }
        "setx" => {
            // `setx <NAME> <value> [/M]`: only a
            // secret-named variable's value masks
            // (`setx PATH …` stays).
            if tokens
                .get(i + 1)
                .is_some_and(|t| xml_secret_name(&text[t.start..t.end]))
            {
                mask_cli_token(text, tokens, i + 2, ranges);
            }
        }
        "launchctl" if net_is(text, tokens, i + 1, "setenv") => {
            // `launchctl setenv <NAME> <value>`, same
            // secret-name rule as `setx`.
            if tokens
                .get(i + 2)
                .is_some_and(|t| xml_secret_name(&text[t.start..t.end]))
            {
                mask_cli_token(text, tokens, i + 3, ranges);
            }
        }
        _ => return false,
    }
    true
}

/// Keychain, archive, and cache credentials: macOS
/// `security`, `zip -P`, `7z`/`rar -p<value>`,
/// `redis-cli -a`.
fn archive_command_ranges(
    text: &str,
    tokens: &[NetToken],
    i: usize,
    cmd: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    match cmd {
        "security" => {
            let flag = match tokens.get(i + 1).map(|t| net_kw(text, *t)).as_deref() {
                Some("add-generic-password" | "add-internet-password") => Some("-w"),
                Some("create-keychain" | "set-keychain-password" | "unlock-keychain") => Some("-p"),
                // `security import cert.p12 -P <password>`
                // / `security export … -P <password>`.
                Some("import" | "export") => Some("-P"),
                _ => None,
            };
            if let Some(flag) = flag {
                for j in i + 2..tokens.len() {
                    let raw = &text[tokens[j].start..tokens[j].end];
                    if raw == flag {
                        mask_cli_token(text, tokens, j + 1, ranges);
                    } else if raw.starts_with(flag) && raw.len() > flag.len() {
                        mask_attached(text, tokens[j], flag.len(), ranges);
                    }
                }
            }
        }
        "zip" | "zipcloak" => {
            for j in i + 1..tokens.len() {
                let raw = &text[tokens[j].start..tokens[j].end];
                if raw.starts_with('-')
                    && !raw.starts_with("--")
                    && let Some(at) = raw.find('P')
                {
                    if at + 1 == raw.len() {
                        mask_cli_token(text, tokens, j + 1, ranges);
                    } else {
                        mask_attached(text, tokens[j], at + 1, ranges);
                    }
                }
            }
        }
        "7z" | "7za" | "7zz" | "7zr" | "rar" | "unrar" => {
            // Attached only: a bare `-p` prompts.
            for j in i + 1..tokens.len() {
                let raw = &text[tokens[j].start..tokens[j].end];
                if raw.starts_with("-hp") && raw.len() > 3 && matches!(cmd, "rar" | "unrar") {
                    mask_attached(text, tokens[j], 3, ranges);
                } else if raw.starts_with("-p") && raw.len() > 2 {
                    mask_attached(text, tokens[j], 2, ranges);
                }
            }
        }
        "redis-cli" => {
            for j in i + 1..tokens.len() {
                let raw = &text[tokens[j].start..tokens[j].end];
                if raw == "-a" {
                    mask_cli_token(text, tokens, j + 1, ranges);
                } else if raw.starts_with("-a") && !raw.starts_with("--") && raw.len() > 2 {
                    mask_attached(text, tokens[j], 2, ranges);
                }
            }
        }
        "unzip" => {
            // `unzip -P <password> archive.zip` takes
            // the password spaced or attached (unlike
            // `7z -p`, where a bare `-p` prompts and a
            // following token is the archive name).
            for j in i + 1..tokens.len() {
                let raw = &text[tokens[j].start..tokens[j].end];
                if raw == "-P" {
                    mask_cli_token(text, tokens, j + 1, ranges);
                } else if raw.starts_with("-P") && !raw.starts_with("--") && raw.len() > 2 {
                    mask_attached(text, tokens[j], 2, ranges);
                }
            }
        }
        "openssl" if net_is(text, tokens, i + 1, "enc") => {
            // `openssl enc -k <password>` / `-K <hex
            // key>`; `-kfile <path>` names where the
            // password lives and stays.
            for j in i + 2..tokens.len() {
                let raw = &text[tokens[j].start..tokens[j].end];
                if matches!(raw, "-k" | "-K") {
                    mask_cli_token(text, tokens, j + 1, ranges);
                }
            }
        }
        _ => return false,
    }
    true
}

/// `Samba` `-U <user>%<password>` (smbclient,
/// rpcclient, `net rpc … -U admin%…`).
fn percent_user_ranges(
    text: &str,
    tokens: &[NetToken],
    i: usize,
    ranges: &mut Vec<SensitiveRange>,
) {
    for j in i + 1..tokens.len() {
        let raw = &text[tokens[j].start..tokens[j].end];
        let value = if raw == "-U" {
            tokens.get(j + 1).map(|t| (0, *t))
        } else if raw.starts_with("-U") && raw.len() > 2 {
            Some((2, tokens[j]))
        } else {
            None
        };
        if let Some((skip, token)) = value {
            let raw = &text[token.start + skip..token.end];
            if let Some(pct) = raw.find('%') {
                let pass = raw[pct + 1..].trim_end_matches(['\'', '"', ';', ',']);
                if pass.len() >= 4 && !pass.starts_with(['<', '$', '*']) {
                    ranges.push(SensitiveRange {
                        start: token.start + skip + pct + 1,
                        end: token.start + skip + pct + 1 + pass.len(),
                    });
                }
            }
        }
    }
}

/// File-share, account-hash, and cloud config-set
/// credentials: `smbclient -U user%pass`,
/// `useradd -p <hash>`, `aws configure set`,
/// `yarn config set`.
fn share_command_ranges(
    text: &str,
    tokens: &[NetToken],
    i: usize,
    cmd: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    match cmd {
        "smbclient" | "rpcclient" | "net" => {
            percent_user_ranges(text, tokens, i, ranges);
        }
        "useradd" | "usermod" => {
            // `-p` takes the crypt hash (quoted or
            // bare `$6$…`), which the generic `-p`
            // scan's placeholder guard would skip.
            for j in i + 1..tokens.len() {
                let raw = &text[tokens[j].start..tokens[j].end];
                if raw == "-p" {
                    if tokens
                        .get(j + 1)
                        .is_some_and(|t| !text[t.start..t.end].starts_with('-'))
                    {
                        net_mask_value(text, tokens, j + 1, true, ranges);
                    }
                } else if raw.starts_with("-p") && !raw.starts_with("--") && raw.len() > 2 {
                    mask_attached(text, tokens[j], 2, ranges);
                }
            }
        }
        "aws" if net_is(text, tokens, i + 1, "configure") && net_is(text, tokens, i + 2, "set") => {
            if tokens.get(i + 3).is_some_and(|t| {
                let key = net_kw(text, *t);
                key.ends_with("aws_secret_access_key") || key.ends_with("aws_session_token")
            }) {
                mask_cli_token(text, tokens, i + 4, ranges);
            }
        }
        "yarn" | "npm" | "pnpm"
            if net_is(text, tokens, i + 1, "config") && net_is(text, tokens, i + 2, "set") =>
        {
            if tokens.get(i + 3).is_some_and(|t| {
                let key = net_kw(text, *t);
                key.contains("authtoken") || key == "_auth" || key.ends_with("_auth")
            }) {
                mask_cli_token(text, tokens, i + 4, ranges);
            }
        }
        _ => return false,
    }
    true
}

/// Config-set spellings: `cargo login`,
/// `nuget setapikey`,
/// `gem --key`, `ansible-vault encrypt_string`,
/// `netlify env:set`, consul/etcd kv puts under a
/// secret-named key.
fn config_command_ranges(
    text: &str,
    tokens: &[NetToken],
    i: usize,
    cmd: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    // Positional (non-flag) token indices after i.
    let positionals = |from: usize| -> Vec<usize> {
        (from..tokens.len())
            .filter(|j| !text[tokens[*j].start..tokens[*j].end].starts_with('-'))
            .collect()
    };
    match cmd {
        "cargo" if net_is(text, tokens, i + 1, "login") => {
            let mut j = i + 2;
            while j < tokens.len() {
                let raw = &text[tokens[j].start..tokens[j].end];
                if matches!(raw, "--registry" | "--index") {
                    j += 2;
                    continue;
                }
                if !raw.starts_with('-') {
                    mask_cli_token(text, tokens, j, ranges);
                    break;
                }
                j += 1;
            }
        }
        "nuget" if net_is(text, tokens, i + 1, "setapikey") => {
            mask_cli_token(text, tokens, i + 2, ranges);
        }
        "gem" => {
            for j in i + 1..tokens.len() {
                if net_kw(text, tokens[j]) == "--key" {
                    mask_cli_token(text, tokens, j + 1, ranges);
                }
            }
        }
        "ansible-vault" if net_is(text, tokens, i + 1, "encrypt_string") => {
            let mut j = i + 2;
            while j < tokens.len() {
                let raw = &text[tokens[j].start..tokens[j].end];
                // `--stdin-name <name>` labels the
                // stdin plaintext; the name itself
                // is not the secret.
                if matches!(
                    raw,
                    "--name" | "--vault-id" | "--encrypt-vault-id" | "--stdin-name"
                ) {
                    j += 2;
                    continue;
                }
                if !raw.starts_with('-') {
                    mask_cli_token(text, tokens, j, ranges);
                    break;
                }
                j += 1;
            }
        }
        "netlify" if net_is(text, tokens, i + 1, "env:set") => {
            if tokens.get(i + 2).is_some_and(|t| {
                let key = net_kw(text, *t);
                ["key", "token", "secret", "password", "pass", "auth"]
                    .iter()
                    .any(|word| key.contains(word))
            }) {
                mask_cli_token(text, tokens, i + 3, ranges);
            }
        }
        "consul" if net_is(text, tokens, i + 1, "kv") && net_is(text, tokens, i + 2, "put") => {
            let pos = positionals(i + 3);
            if pos.len() >= 2 && secret_key_name(&net_kw(text, tokens[pos[0]])) {
                mask_cli_token(text, tokens, pos[1], ranges);
            }
        }
        "etcdctl" => {
            // `etcdctl user add <user>:<password>`.
            for j in i + 1..tokens.len() {
                if net_is(text, tokens, j, "user")
                    && net_is(text, tokens, j + 1, "add")
                    && let Some(token) = tokens.get(j + 2)
                {
                    let raw = &text[token.start..token.end];
                    if let Some(colon) = raw.find(':') {
                        let pass = raw[colon + 1..].trim_end_matches(['\'', '"', ';', ',']);
                        if pass.len() >= 4 && !pass.starts_with(['<', '$', '*']) {
                            ranges.push(SensitiveRange {
                                start: token.start + colon + 1,
                                end: token.start + colon + 1 + pass.len(),
                            });
                        }
                    }
                }
            }
            if let Some(put) = (i + 1..tokens.len()).find(|j| net_is(text, tokens, *j, "put")) {
                let pos = positionals(put + 1);
                if pos.len() >= 2 && secret_key_name(&net_kw(text, tokens[pos[0]])) {
                    mask_cli_token(text, tokens, pos[1], ranges);
                }
            }
        }
        _ => {
            return config_credential_ranges(text, tokens, i, cmd, ranges)
                || config_extra_ranges(text, tokens, i, cmd, ranges);
        }
    }
    true
}

/// Poetry/dotnet credential slots: `poetry
/// config pypi-token.<repo> <token>`, `poetry
/// config http-basic.<repo> <user> <password>`,
/// `dotnet nuget add source … -p <password>`.
fn config_credential_ranges(
    text: &str,
    tokens: &[NetToken],
    i: usize,
    cmd: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    let positionals = |from: usize| -> Vec<usize> {
        (from..tokens.len())
            .filter(|j| !text[tokens[*j].start..tokens[*j].end].starts_with('-'))
            .collect()
    };
    match cmd {
        "poetry" if net_is(text, tokens, i + 1, "config") => {
            // `poetry config pypi-token.<repo>
            // <token>` and `poetry config
            // http-basic.<repo> <user> <password>`:
            // the key names the credential slot.
            let pos = positionals(i + 2);
            if pos.len() >= 2 {
                let key = net_kw(text, tokens[pos[0]]);
                if secret_key_name(&key) {
                    mask_cli_token(text, tokens, pos[1], ranges);
                } else if key.starts_with("http-basic.") && pos.len() >= 3 {
                    mask_cli_token(text, tokens, pos[2], ranges);
                }
            }
        }
        "dotnet" if net_is(text, tokens, i + 1, "nuget") => {
            // `dotnet nuget add source <url> -u
            // <user> -p <password>`: the short
            // flag is the password only here.
            for j in i + 2..tokens.len() {
                if matches!(net_kw(text, tokens[j]).as_str(), "-p" | "--password") {
                    mask_cli_token(text, tokens, j + 1, ranges);
                }
            }
        }
        _ => return false,
    }
    true
}

/// Cloud secret-set commands: `az keyvault secret
/// set --value`, `gh secret set --body`, `pulumi
/// config set`, `aws ssm put-parameter`.
fn config_extra_ranges(
    text: &str,
    tokens: &[NetToken],
    i: usize,
    cmd: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    match cmd {
        "az" if (i + 1..tokens.len()).any(|j| net_is(text, tokens, j, "keyvault"))
            && (i + 1..tokens.len()).any(|j| net_is(text, tokens, j, "secret"))
            && (i + 1..tokens.len()).any(|j| net_is(text, tokens, j, "set")) =>
        {
            // `az keyvault secret set --name <name>
            // --value <secret>`: `--value` is only the
            // secret under this verb.
            for j in i + 1..tokens.len() {
                let raw = &text[tokens[j].start..tokens[j].end];
                if raw == "--value" {
                    mask_cli_token(text, tokens, j + 1, ranges);
                } else if let Some(value) = raw.strip_prefix("--value=")
                    && value.len() >= 4
                {
                    ranges.push(SensitiveRange {
                        start: tokens[j].start + "--value=".len(),
                        end: tokens[j].end,
                    });
                }
            }
        }
        "gh" if net_is(text, tokens, i + 1, "secret") && net_is(text, tokens, i + 2, "set") => {
            // `gh secret set <NAME> --body <value>`;
            // without `--body` it reads stdin, and
            // `gh variable set` is plain configuration.
            for j in i + 3..tokens.len() {
                let raw = &text[tokens[j].start..tokens[j].end];
                if raw == "--body" || raw == "-b" {
                    mask_cli_token(text, tokens, j + 1, ranges);
                } else if let Some(value) = raw.strip_prefix("--body=")
                    && value.len() >= 4
                {
                    ranges.push(SensitiveRange {
                        start: tokens[j].start + "--body=".len(),
                        end: tokens[j].end,
                    });
                }
            }
        }
        "pulumi" if net_is(text, tokens, i + 1, "config") && net_is(text, tokens, i + 2, "set") => {
            // `pulumi config set [--secret] <name>
            // <value>`: `--secret` is a boolean flag,
            // so the value is the second positional;
            // a secret-named key claims it even
            // without the flag, plain config stays.
            let secret_flag = (i + 3..tokens.len()).any(|j| {
                let raw = &text[tokens[j].start..tokens[j].end];
                raw == "--secret" || raw.starts_with("--secret=")
            });
            let mut pos: Vec<usize> = Vec::new();
            let mut j = i + 3;
            while j < tokens.len() {
                let raw = &text[tokens[j].start..tokens[j].end];
                if matches!(raw, "--stack" | "-s") {
                    j += 2;
                    continue;
                }
                if !raw.starts_with('-') {
                    pos.push(j);
                }
                j += 1;
            }
            if pos.len() >= 2
                && (secret_flag || xml_secret_name(&text[tokens[pos[0]].start..tokens[pos[0]].end]))
            {
                mask_cli_token(text, tokens, pos[1], ranges);
            }
        }
        "aws"
            if net_is(text, tokens, i + 1, "ssm")
                && net_is(text, tokens, i + 2, "put-parameter") =>
        {
            // `aws ssm put-parameter --name <name>
            // --value <value> --type SecureString`:
            // `--value` is only the secret under
            // `SecureString` or a secret-named
            // parameter; a plain `String` stays.
            let flag_arg = |flag: &str| -> Option<String> {
                (i + 3..tokens.len()).find_map(|j| {
                    let raw = &text[tokens[j].start..tokens[j].end];
                    if raw == flag {
                        tokens
                            .get(j + 1)
                            .map(|t| text[t.start..t.end].trim_matches(['"', '\'']).to_string())
                    } else {
                        raw.strip_prefix(flag)
                            .and_then(|rest| rest.strip_prefix('='))
                            .map(|value| value.trim_matches(['"', '\'']).to_string())
                    }
                })
            };
            let secure = flag_arg("--type").is_some_and(|kind| kind == "SecureString")
                || flag_arg("--name").is_some_and(|name| secret_key_name(&name));
            if secure {
                for j in i + 3..tokens.len() {
                    let raw = &text[tokens[j].start..tokens[j].end];
                    if raw == "--value" {
                        mask_cli_token(text, tokens, j + 1, ranges);
                    } else if let Some(value) = raw.strip_prefix("--value=")
                        && value.len() >= 4
                    {
                        ranges.push(SensitiveRange {
                            start: tokens[j].start + "--value=".len(),
                            end: tokens[j].end,
                        });
                    }
                }
            }
        }
        _ => return false,
    }
    true
}

/// Mail/LDAP/web admin flag passwords: `doveadm`,
/// `slappasswd`, and `caddy` hash-password.
fn mail_admin_flag_ranges(
    text: &str,
    tokens: &[NetToken],
    i: usize,
    cmd: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    let flag_value = |flag: &str, ranges: &mut Vec<SensitiveRange>| {
        for j in i + 1..tokens.len() {
            let raw = &text[tokens[j].start..tokens[j].end];
            if raw == flag {
                mask_cli_token(text, tokens, j + 1, ranges);
            } else if raw.starts_with(flag) && !raw.starts_with("--") && raw.len() > flag.len() {
                mask_attached(text, tokens[j], flag.len(), ranges);
            }
        }
    };
    match cmd {
        "doveadm" => {
            // `doveadm pw -p <password>` hashes it;
            // `-t <hash>` tests against a hash and
            // `-s <scheme>` names the scheme.
            flag_value("-p", ranges);
            // `doveadm auth test|login <user> <pass>`.
            for j in i + 1..tokens.len() {
                if net_is(text, tokens, j, "auth")
                    && matches!(
                        tokens.get(j + 1).map(|t| net_kw(text, *t)).as_deref(),
                        Some("test" | "login")
                    )
                {
                    mask_cli_token(text, tokens, j + 3, ranges);
                }
            }
        }
        "slappasswd" => {
            // `slappasswd -s <password>`; `-T <file>`
            // and `-h <scheme>` stay readable.
            flag_value("-s", ranges);
        }
        "caddy" => {
            // `caddy hash-password --plaintext
            // <password>`; a bare `--plaintext`
            // boolean elsewhere is not claimed.
            for j in i + 1..tokens.len() {
                let raw = &text[tokens[j].start..tokens[j].end];
                if raw == "--plaintext" {
                    mask_cli_token(text, tokens, j + 1, ranges);
                } else if let Some(value) = raw.strip_prefix("--plaintext=")
                    && value.len() >= 4
                {
                    ranges.push(SensitiveRange {
                        start: tokens[j].start + "--plaintext=".len(),
                        end: tokens[j].end,
                    });
                }
            }
        }
        _ => return false,
    }
    true
}

/// Admin-tool flag credentials: Sysinternals
/// psexec, ipmitool, OpenShift/Concourse logins,
/// and the Jenkins CLI basic-auth pair.
fn admin_flag_command_ranges(
    text: &str,
    tokens: &[NetToken],
    i: usize,
    cmd: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    let flag_value = |flag: &str, ranges: &mut Vec<SensitiveRange>| {
        for j in i + 1..tokens.len() {
            let raw = &text[tokens[j].start..tokens[j].end];
            if raw == flag {
                mask_cli_token(text, tokens, j + 1, ranges);
            } else if raw.starts_with(flag) && !raw.starts_with("--") && raw.len() > flag.len() {
                mask_attached(text, tokens[j], flag.len(), ranges);
            }
        }
    };
    if mail_admin_flag_ranges(text, tokens, i, cmd, ranges) {
        return true;
    }
    match cmd {
        "psexec" | "psexec64" => {
            // Sysinternals `psexec \\host -u <user>
            // -p <password> cmd` (the impacket
            // spelling carries `user:pass@host`).
            flag_value("-p", ranges);
        }
        "ipmitool" => {
            // `-P` is the BMC password and `-k`/`-y`
            // the KG key; `-f <file>` and `-E` (env)
            // name where it lives and stay.
            flag_value("-P", ranges);
            flag_value("-k", ranges);
            flag_value("-y", ranges);
        }
        "oc" if (i + 1..tokens.len()).any(|j| net_is(text, tokens, j, "login")) => {
            // OpenShift `oc login -u <user> -p
            // <password>`; other `oc` verbs' `-p`
            // (patch type, project) stay.
            flag_value("-p", ranges);
        }
        "fly"
            if (i + 1..tokens.len()).any(|j| net_is(text, tokens, j, "login"))
                && (i + 1..tokens.len()).any(|j| {
                    let raw = &text[tokens[j].start..tokens[j].end];
                    raw == "-u" || raw.starts_with("--username")
                }) =>
        {
            // Concourse `fly -t <target> login -u
            // <user> -p <password>`; the username
            // requirement keeps fly.io's `fly auth
            // login` (no password flag) readable.
            flag_value("-p", ranges);
        }
        "jenkins-cli" => {
            // `jenkins-cli -auth <user>:<password>`;
            // `-auth @<file>` names a file and stays.
            for j in i + 1..tokens.len() {
                let raw = &text[tokens[j].start..tokens[j].end];
                let value = if raw == "-auth" {
                    tokens.get(j + 1).map(|t| (0, *t))
                } else if let Some(rest) = raw.strip_prefix("-auth=") {
                    let _ = rest;
                    Some((6, tokens[j]))
                } else {
                    None
                };
                if let Some((skip, token)) = value {
                    let raw = &text[token.start + skip..token.end];
                    if !raw.starts_with('@')
                        && let Some(colon) = raw.find(':')
                    {
                        let pass = raw[colon + 1..].trim_end_matches(['\'', '"', ';', ',']);
                        if pass.len() >= 4 && !pass.starts_with(['<', '$', '*']) {
                            ranges.push(SensitiveRange {
                                start: token.start + skip + colon + 1,
                                end: token.start + skip + colon + 1 + pass.len(),
                            });
                        }
                    }
                }
            }
        }
        _ => return false,
    }
    true
}

/// Command-scoped single-dash flags and positionals:
/// the flag letter means password only under its own
/// command (`sqlcmd -P`, `snmpwalk -A/-X/-c`,
/// `ldapsearch -w`, `lftp -u user,pass`,
/// `sqlplus user/pass@db`, `vault login <token>`),
/// so `grep -P pattern` / `ls -c` stay readable.
fn single_dash_command_ranges(
    text: &str,
    tokens: &[NetToken],
    i: usize,
    cmd: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    // Mask the value of `flag` in spaced or attached
    // spelling (`-P value`, `-Pvalue`).
    let flag_value = |flag: &str, ranges: &mut Vec<SensitiveRange>| {
        for j in i + 1..tokens.len() {
            let raw = &text[tokens[j].start..tokens[j].end];
            if raw == flag {
                mask_cli_token(text, tokens, j + 1, ranges);
            } else if raw.starts_with(flag) && !raw.starts_with("--") && raw.len() > flag.len() {
                mask_attached(text, tokens[j], flag.len(), ranges);
            }
        }
    };
    if admin_flag_command_ranges(text, tokens, i, cmd, ranges) {
        return true;
    }
    match cmd {
        "sqlcmd" | "osql" | "bcp" | "mosquitto_pub" | "mosquitto_sub" | "mosquitto_rr" => {
            flag_value("-P", ranges);
        }
        _ if cmd.starts_with("snmp") => {
            // `-A` auth passphrase, `-X` privacy
            // passphrase, `-c` community string.
            flag_value("-A", ranges);
            flag_value("-X", ranges);
            flag_value("-c", ranges);
        }
        _ if cmd.starts_with("ldap") => {
            // `-w` simple-bind password; `-W` prompts
            // and `-y <file>` names a file, both stay.
            flag_value("-w", ranges);
        }
        "ssh-keygen" => {
            // `-P` old passphrase, `-N` new one; a
            // bare `-p` only switches mode and the
            // `-f` file path stays.
            flag_value("-P", ranges);
            flag_value("-N", ranges);
        }
        "certutil" => {
            // `certutil -p <password> -importpfx …`;
            // attached only beside a PFX verb, so
            // `-ping`/`-policy` stay readable.
            let pfx = (i + 1..tokens.len()).any(|j| {
                matches!(
                    net_kw(text, tokens[j]).as_str(),
                    "-importpfx" | "-exportpfx" | "-mergepfx" | "-verifyctl"
                )
            });
            for j in i + 1..tokens.len() {
                let raw = &text[tokens[j].start..tokens[j].end];
                if raw == "-p" {
                    mask_cli_token(text, tokens, j + 1, ranges);
                } else if pfx && raw.starts_with("-p") && raw.len() > 2 {
                    mask_attached(text, tokens[j], 2, ranges);
                }
            }
        }
        "signtool" => {
            // `signtool sign /f cert.pfx /p <password>`.
            for j in i + 1..tokens.len() {
                let raw = &text[tokens[j].start..tokens[j].end];
                if raw.eq_ignore_ascii_case("/p") {
                    mask_cli_token(text, tokens, j + 1, ranges);
                }
            }
        }
        "puttygen" => {
            // `puttygen key.ppk -P <passphrase>` sets
            // the key passphrase (the file stays).
            flag_value("-P", ranges);
        }
        "hydra" | "medusa" => {
            // `-p` is the password; `-P` is a password
            // file and stays.
            flag_value("-p", ranges);
        }
        "ncrack" => {
            // `-P` is the password here; the file
            // spelling is `--passwords` and stays.
            flag_value("-P", ranges);
        }
        "doctl" if net_is(text, tokens, i + 1, "auth") && net_is(text, tokens, i + 2, "init") => {
            // `doctl auth init -t <token>`.
            flag_value("-t", ranges);
            flag_value("--access-token", ranges);
        }
        _ => return positional_command_ranges(text, tokens, i, cmd, ranges),
    }
    true
}

/// Positional command credentials: `lftp -u
/// user,pass`, `sqlplus user/pass@db`, `vault login
/// <token>`, rclone/vercel/isql key-value and
/// positional forms.
fn positional_command_ranges(
    text: &str,
    tokens: &[NetToken],
    i: usize,
    cmd: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    match cmd {
        "lftp" => {
            // `-u user,password`: the comma carries it.
            for j in i + 1..tokens.len() {
                let raw = &text[tokens[j].start..tokens[j].end];
                let value = if raw == "-u" {
                    tokens.get(j + 1).map(|t| (0, *t))
                } else if raw.starts_with("-u") && raw.len() > 2 {
                    Some((2, tokens[j]))
                } else {
                    None
                };
                if let Some((skip, token)) = value {
                    let raw = &text[token.start + skip..token.end];
                    if let Some(comma) = raw.find(',') {
                        let pass = raw[comma + 1..].trim_end_matches(['\'', '"', ';', ',']);
                        if pass.len() >= 4 && !pass.starts_with(['<', '$', '*']) {
                            ranges.push(SensitiveRange {
                                start: token.start + skip + comma + 1,
                                end: token.start + skip + comma + 1 + pass.len(),
                            });
                        }
                    }
                }
            }
        }
        "sqlplus" | "exp" | "imp" | "expdp" | "impdp" | "rman" => {
            // `user/password@db` positional; the
            // database name after `@` stays.
            for token in &tokens[i + 1..] {
                let raw = &text[token.start..token.end];
                if raw.contains('=') || raw.contains("://") {
                    continue;
                }
                if let Some(slash) = raw.find('/') {
                    let user = raw[..slash].trim_start_matches(['\'', '"']);
                    let rest = &raw[slash + 1..];
                    let pass = rest
                        .split('@')
                        .next()
                        .unwrap_or(rest)
                        .trim_end_matches(['\'', '"', ';', ',']);
                    if !user.is_empty()
                        && user
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
                        && pass.len() >= 4
                        && !pass.starts_with(['<', '$', '*'])
                    {
                        ranges.push(SensitiveRange {
                            start: token.start + slash + 1,
                            end: token.start + slash + 1 + pass.len(),
                        });
                    }
                }
            }
        }
        _ if cmd.starts_with("impacket-")
            || matches!(
                cmd,
                "psexec.py" | "wmiexec.py" | "smbexec.py" | "atexec.py" | "dcomexec.py"
            ) =>
        {
            // `impacket-psexec <user>:<password>@<host>`
            // (also `<domain>/<user>:<password>@<host>`
            // and `-hashes` forms stay to their flag).
            for token in &tokens[i + 1..] {
                let raw = &text[token.start..token.end];
                if raw.starts_with('-') || raw.contains("://") {
                    continue;
                }
                if let Some(colon) = raw.find(':')
                    && let Some(at) = raw[colon + 1..].find('@')
                {
                    let pass = &raw[colon + 1..colon + 1 + at];
                    if pass.len() >= 4 && !pass.starts_with(['<', '$', '*']) {
                        ranges.push(SensitiveRange {
                            start: token.start + colon + 1,
                            end: token.start + colon + 1 + pass.len(),
                        });
                    }
                }
            }
        }
        _ => return login_command_ranges(text, tokens, i, cmd, ranges),
    }
    true
}

/// Storage/database positional credentials: `MinIO`
/// `mc` alias/user forms and `Db2` `using`.
fn storage_positional_ranges(
    text: &str,
    tokens: &[NetToken],
    i: usize,
    cmd: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    match cmd {
        "mc" => {
            // MinIO client: `mc alias set <alias>
            // <url> <access-key> <secret-key>` and
            // `mc admin user add <alias> <user>
            // <password>` carry credentials as bare
            // positionals; listing/info verbs stay.
            if net_is(text, tokens, i + 1, "alias") && net_is(text, tokens, i + 2, "set") {
                mask_cli_token(text, tokens, i + 5, ranges);
                mask_cli_token(text, tokens, i + 6, ranges);
            }
            if net_is(text, tokens, i + 1, "admin")
                && net_is(text, tokens, i + 2, "user")
                && net_is(text, tokens, i + 3, "add")
            {
                mask_cli_token(text, tokens, i + 6, ranges);
            }
        }
        "db2" => {
            // `db2 connect to <db> user <user> using
            // <password>`; without `using` it prompts.
            for j in i + 1..tokens.len() {
                if net_is(text, tokens, j, "using") {
                    mask_cli_token(text, tokens, j + 1, ranges);
                }
            }
        }
        _ => return false,
    }
    true
}

/// Positional admin credentials: neo4j/grafana
/// password resets, drush, cloudflared/ngrok
/// tokens, and radtest's password/shared-secret
/// positionals.
fn admin_positional_ranges(
    text: &str,
    tokens: &[NetToken],
    i: usize,
    cmd: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    if storage_positional_ranges(text, tokens, i, cmd, ranges) {
        return true;
    }
    match cmd {
        "neo4j-admin" => {
            // `neo4j-admin dbms set-initial-password
            // <password>` (older spelling drops the
            // `dbms` verb); the `=` form is already
            // an assignment.
            for j in i + 1..tokens.len() {
                if net_is(text, tokens, j, "set-initial-password") {
                    mask_cli_token(text, tokens, j + 1, ranges);
                }
            }
        }
        "grafana-cli" | "grafana" => {
            // `grafana-cli admin reset-admin-password
            // <password>`.
            for j in i + 1..tokens.len() {
                if net_is(text, tokens, j, "reset-admin-password") {
                    mask_cli_token(text, tokens, j + 1, ranges);
                }
            }
        }
        "drush" => {
            // `drush user:password <user> <password>`
            // (alias `upwd`); the `--password=` form
            // is already a flag.
            for j in i + 1..tokens.len() {
                if matches!(net_kw(text, tokens[j]).as_str(), "user:password" | "upwd") {
                    mask_cli_token(text, tokens, j + 2, ranges);
                }
            }
        }
        "cloudflared" => {
            // `cloudflared tunnel token <token>` and
            // `cloudflared service install <token>`
            // carry the tunnel token positionally;
            // `--token` is already a flag.
            for j in i + 1..tokens.len() {
                if (net_is(text, tokens, j, "tunnel") && net_is(text, tokens, j + 1, "token"))
                    || (net_is(text, tokens, j, "service")
                        && net_is(text, tokens, j + 1, "install"))
                {
                    mask_cli_token(text, tokens, j + 2, ranges);
                }
            }
        }
        "ngrok" => {
            // `ngrok config add-authtoken <token>`
            // (older spelling `ngrok authtoken …`).
            for j in i + 1..tokens.len() {
                if matches!(
                    net_kw(text, tokens[j]).as_str(),
                    "add-authtoken" | "authtoken"
                ) {
                    mask_cli_token(text, tokens, j + 1, ranges);
                }
            }
        }
        "radtest" => {
            // `radtest <user> <password> <server>
            // <nas-port> <shared-secret>`: the second
            // and fifth positionals are credentials;
            // `-d/-t/-i` take values of their own.
            let mut pos: Vec<usize> = Vec::new();
            let mut j = i + 1;
            while j < tokens.len() {
                let raw = &text[tokens[j].start..tokens[j].end];
                if matches!(raw, "-d" | "-t" | "-i") {
                    j += 2;
                    continue;
                }
                if !raw.starts_with('-') {
                    pos.push(j);
                }
                j += 1;
            }
            if let Some(pass) = pos.get(1) {
                mask_cli_token(text, tokens, *pass, ranges);
            }
            if let Some(secret) = pos.get(4) {
                mask_cli_token(text, tokens, *secret, ranges);
            }
        }
        _ => return false,
    }
    true
}

/// Login/config positional credentials: `vault
/// login <token>`, rclone config key/value pairs,
/// `vercel env add`, `isql <dsn> <user> <password>`.
fn login_command_ranges(
    text: &str,
    tokens: &[NetToken],
    i: usize,
    cmd: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    if admin_positional_ranges(text, tokens, i, cmd, ranges) {
        return true;
    }
    match cmd {
        "vault" if net_is(text, tokens, i + 1, "login") => {
            // `vault login <token>`; method logins take
            // flags and `key=value` pairs instead, and
            // a flag's own value is not the token.
            let mut j = i + 2;
            while j < tokens.len() {
                let raw = &text[tokens[j].start..tokens[j].end];
                if raw.starts_with('-') {
                    j += if !raw.contains('=')
                        && matches!(
                            raw,
                            "-address" | "-method" | "-path" | "-namespace" | "-format"
                        ) {
                        2
                    } else {
                        1
                    };
                    continue;
                }
                if !raw.contains('=') {
                    mask_cli_token(text, tokens, j, ranges);
                    break;
                }
                j += 1;
            }
        }
        "rclone" if net_is(text, tokens, i + 1, "obscure") => {
            // `rclone obscure <password>` prints the
            // obscured form; the argument is the plain
            // password itself.
            mask_cli_token(text, tokens, i + 2, ranges);
        }
        "rclone" if net_is(text, tokens, i + 1, "config") => {
            // `rclone config create <name> <type>
            // secret_access_key <value> …`: key/value
            // pairs, the secret-named key claims its
            // value; `access_key_id` stays.
            for j in i + 2..tokens.len().saturating_sub(1) {
                // A flag is not a config key:
                // `--password-command 'cat …'`
                // names how the secret is produced.
                if !text[tokens[j].start..tokens[j].end].starts_with('-')
                    && secret_key_name(&net_kw(text, tokens[j]))
                {
                    mask_cli_token(text, tokens, j + 1, ranges);
                }
            }
        }
        "vercel" if net_is(text, tokens, i + 1, "env") && net_is(text, tokens, i + 2, "add") => {
            // `vercel env add API_TOKEN production
            // <value>`; a non-secret name's value is
            // ordinary configuration and stays.
            if tokens
                .get(i + 3)
                .is_some_and(|t| xml_secret_name(&text[t.start..t.end]))
            {
                let pos: Vec<usize> = (i + 4..tokens.len())
                    .filter(|j| !text[tokens[*j].start..tokens[*j].end].starts_with('-'))
                    .collect();
                if let Some(last) = pos.last()
                    && (pos.len() >= 2
                        || !matches!(
                            net_kw(text, tokens[*last]).as_str(),
                            "production" | "preview" | "development"
                        ))
                {
                    mask_cli_token(text, tokens, *last, ranges);
                }
            }
        }
        "isql" => {
            // `isql [-v] <dsn> <user> <password>`.
            let pos: Vec<usize> = (i + 1..tokens.len())
                .filter(|j| !text[tokens[*j].start..tokens[*j].end].starts_with('-'))
                .collect();
            if pos.len() >= 3 {
                mask_cli_token(text, tokens, pos[2], ranges);
            }
        }
        _ => return false,
    }
    true
}

/// Command-led credentials on one line, where the
/// command (not a flag name or separator) is the
/// shape.
fn command_credential_ranges(text: &str, tokens: &[NetToken], ranges: &mut Vec<SensitiveRange>) {
    pair_credential_ranges(text, tokens, ranges);
    // Bare credential lines with no separator or
    // flag: Redis `AUTH [<user>] <password>`, an
    // OpenVPN `auth-user-pass <user> <password>`
    // line, `credentials <user> <password>`, and
    // `user <name> pass <password>`. Only a
    // secret-shaped value claims the ambiguous
    // spellings, so `auth required`, `AUTH failed
    // for user alice`, and `login alice failed`
    // stay prose; the distinctive `auth-user-pass`
    // and `pass` keyword force it.
    if !tokens.is_empty() {
        let first = net_kw(text, tokens[0]);
        let shaped = |idx: usize| {
            tokens
                .get(idx)
                .is_some_and(|token| net_secret_shaped(text, *token))
        };
        match first.as_str() {
            "auth" | "pass" if tokens.len() == 2 && shaped(1) => {
                mask_cli_token(text, tokens, 1, ranges);
            }
            "auth" | "credentials" | "login" if tokens.len() == 3 && shaped(2) => {
                mask_cli_token(text, tokens, 2, ranges);
            }
            "auth-user-pass" if tokens.len() >= 3 => {
                mask_cli_token(text, tokens, 2, ranges);
            }
            "user"
                if tokens.len() >= 4
                    && matches!(net_kw(text, tokens[2]).as_str(), "pass" | "password") =>
            {
                mask_cli_token(text, tokens, 3, ranges);
            }
            // (FTP/POP3 `PASS <password>` shares the
            // `auth` arm above; `pass the salt` is
            // three tokens of prose and stays.)
            _ => {}
        }
        // Dockerfile legacy form: `ENV <NAME>
        // <value…>` (the whole rest of the line is
        // the value). Only a secret-named variable
        // claims it; `ENV PATH /usr/bin` stays, and
        // the `ENV NAME=value` spelling is already
        // an assignment.
        let first_raw = &text[tokens[0].start..tokens[0].end];
        if first_raw == "ENV"
            && tokens.len() >= 3
            && !text[tokens[1].start..tokens[1].end].contains('=')
            && xml_secret_name(&text[tokens[1].start..tokens[1].end])
        {
            let start = tokens[2].start;
            let end = tokens[tokens.len() - 1].end;
            ranges.push(SensitiveRange { start, end });
        }
        // IRC NickServ: `/msg NickServ IDENTIFY
        // <password>` (also `PRIVMSG NickServ
        // :IDENTIFY …`); a bare `IDENTIFY` in other
        // protocols names no secret here.
        for j in 0..tokens.len() {
            if net_kw(text, tokens[j]).trim_start_matches(':') == "identify"
                && j > 0
                && net_kw(text, tokens[j - 1]).trim_start_matches(':') == "nickserv"
            {
                mask_cli_token(text, tokens, j + 1, ranges);
            }
        }
    }
    for i in 0..tokens.len() {
        let kw = net_kw(text, tokens[i]);
        let cmd = kw.rsplit('/').next().unwrap_or(&kw);
        // SQL `IDENTIFIED BY '<password>'` (also
        // `IDENTIFIED WITH <plugin> BY …`).
        if kw == "identified" {
            for j in i + 1..tokens.len().min(i + 5) {
                if net_is(text, tokens, j, "by") {
                    mask_cli_token(text, tokens, j + 1, ranges);
                    break;
                }
            }
        }
        let _ = account_command_ranges(text, tokens, i, cmd, ranges)
            || archive_command_ranges(text, tokens, i, cmd, ranges)
            || share_command_ranges(text, tokens, i, cmd, ranges)
            || config_command_ranges(text, tokens, i, cmd, ranges)
            || single_dash_command_ranges(text, tokens, i, cmd, ranges);
    }
}

/// Network-device config secrets, which are
/// space-separated rather than assigned: Cisco IOS/
/// NX-OS/Arista `enable secret 9 …`, `username …
/// password 7 …`, `snmp-server community … RO`,
/// AAA/ISAKMP/routing keys, WPA pre-shared keys,
/// Junos `set … secret/pre-shared-key …`, Huawei/H3C
/// `pass-phrase`/`shared-key`/`authentication-mode …
/// cipher`/`password hash`, WEP key commands
/// (Cisco `encryption key …`, UCI `option key1`,
/// iwconfig/nmcli), and the
/// adjacent server spellings (BIND `secret "…"`,
/// LDAP `rootpw`, net-snmp `defCommunity`/
/// `createUser`, strongSwan `: PSK "…"`, `MikroTik`
/// SNMP `name=`). A device prompt (`R1(config)#…`)
/// is stepped over; prose that merely mentions the
/// command words keeps its plain words readable.
fn network_device_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let line_start = offset;
        offset += line.len();
        let indented = body.starts_with([' ', '\t']);
        // Step over a device prompt glued to the
        // command (`R1(config)#enable secret …`).
        let trimmed = body.trim_start();
        let mut start = line_start + (body.len() - trimmed.len());
        let first = trimmed.split_whitespace().next().unwrap_or("");
        if let Some(prompt) = first.find(['#', '>'])
            && prompt > 0
            && first[prompt + 1..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic())
        {
            start += prompt + 1;
        }
        let tokens = net_tokens(text, start, line_start + body.len());
        if tokens.is_empty() {
            continue;
        }
        let set_line = net_is(text, &tokens, 0, "set");
        // MikroTik names the community as an ordinary
        // `name=` parameter: `/snmp community set
        // name=<community>`.
        let lower = body.to_ascii_lowercase();
        if lower.contains("snmp")
            && lower.contains("community")
            && let Some(at) = lower.find("name=")
        {
            let value = &body[at + "name=".len()..];
            let len = value
                .char_indices()
                .find(|(_, c)| c.is_whitespace() || matches!(c, '"' | '\''))
                .map_or(value.len(), |(i, _)| i);
            if len >= 4 {
                ranges.push(SensitiveRange {
                    start: line_start + at + "name=".len(),
                    end: line_start + at + "name=".len() + len,
                });
            }
        }
        network_keyword_ranges(text, &tokens, indented, set_line, ranges);
        network_command_ranges(text, &tokens, ranges);
        command_credential_ranges(text, &tokens, ranges);
    }
}

/// Webhook and bot credentials carried in a URL path or
/// a bare token: Discord/Slack webhook URLs (the last
/// path segment is the credential; the ids stay) and
/// Telegram bot tokens (`<digits>:AA…`).
fn webhook_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    // Discord: `/webhooks/<id>/<token>` (also versioned).
    let mut from = 0;
    while let Some(at) = text[from..].find("/webhooks/") {
        let id_start = from + at + "/webhooks/".len();
        let rest = &text[id_start..];
        if let Some(slash) = rest.find('/') {
            let id = &rest[..slash];
            let token = &rest[slash + 1..];
            let token_len = token
                .char_indices()
                .find(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_')))
                .map_or(token.len(), |(i, _)| i);
            if id.len() >= 10 && id.bytes().all(|b| b.is_ascii_digit()) && token_len >= 20 {
                ranges.push(SensitiveRange {
                    start: id_start + slash + 1,
                    end: id_start + slash + 1 + token_len,
                });
            }
        }
        from = id_start;
    }
    // Slack: `hooks.slack.com/services/T…/B…/<token>`.
    let mut from = 0;
    while let Some(at) = text[from..].find("hooks.slack.com/services/") {
        let start = from + at + "hooks.slack.com/services/".len();
        let segments: Vec<&str> = text[start..]
            .split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '?' | '#'))
            .next()
            .unwrap_or("")
            .split('/')
            .collect();
        if segments.len() >= 3 {
            let token = segments[2];
            if token.len() >= 16
                && token
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            {
                let token_at = start + segments[0].len() + 1 + segments[1].len() + 1;
                ranges.push(SensitiveRange {
                    start: token_at,
                    end: token_at + token.len(),
                });
            }
        }
        from = start;
    }
    // Telegram bot token: 8-10 digits, `:AA`, then the
    // rest of the 35-char body.
    for (at, _) in text.match_indices(":AA") {
        let digits_start = text[..at]
            .char_indices()
            .rev()
            .find(|(_, c)| !c.is_ascii_digit())
            .map_or(0, |(i, c)| i + c.len_utf8());
        let digits = at - digits_start;
        let boundary = digits_start == 0
            || text[..digits_start].chars().next_back().is_some_and(|c| {
                !c.is_ascii_alphanumeric() || text[..digits_start].ends_with("bot")
            });
        let body = &text[at + 1..];
        let body_len = body
            .char_indices()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_')))
            .map_or(body.len(), |(i, _)| i);
        if (8..=10).contains(&digits) && boundary && body_len >= 33 {
            ranges.push(SensitiveRange {
                start: digits_start,
                end: at + 1 + body_len,
            });
        }
    }
}

/// LDAP password hashes (`{SSHA}…`, `{SHA}…`,
/// `{SMD5}…`, `{CRYPT}$6$…` in slapd/ldif dumps):
/// the scheme brace names the shape, and a short
/// body is a mention, not a hash.
fn ldap_hash_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let boundary = |at: usize| {
        text[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_')
    };
    for prefix in ["{SSHA512}", "{SSHA}", "{SHA}", "{SMD5}", "{MD5}", "{CRYPT}"] {
        let mut from = 0;
        while let Some(at) = text[from..].find(prefix) {
            let start = from + at;
            let body = &text[start + prefix.len()..];
            let len = body
                .char_indices()
                .find(|(_, c)| {
                    !(c.is_ascii_alphanumeric() || matches!(c, '.' | '/' | '+' | '=' | '$'))
                })
                .map_or(body.len(), |(i, _)| i);
            if boundary(start) && len >= 16 {
                ranges.push(SensitiveRange {
                    start,
                    end: start + prefix.len() + len,
                });
            }
            from = start + prefix.len();
        }
    }
}

/// Password hashes: bcrypt, argon2, the `crypt(3)`
/// family (`$6$…` sha512crypt, `$apr1$…` Apache,
/// `$y$…` yescrypt), MySQL's `*` + 40 hex, and
/// PostgreSQL's `md5` + 32 hex. A hash is credential
/// material (offline-crackable), yet no assignment
/// name or key prefix claims a bare one in a shadow
/// file, htpasswd line, or database dump. Each shape
/// is exact enough that a price (`$5$sale`), a shell
/// variable (`$y$`), or a bare checksum stays.
fn hash_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let boundary = |at: usize| {
        text[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_')
    };
    // bcrypt: `$2b$12$` then 53 chars of the bcrypt
    // base64 alphabet (22 salt + 31 hash).
    for prefix in ["$2a$", "$2b$", "$2x$", "$2y$"] {
        let mut from = 0;
        while let Some(at) = text[from..].find(prefix) {
            let start = from + at;
            let body = &text[start + prefix.len()..];
            let cost_ok = body.len() > 3
                && body.as_bytes()[..2].iter().all(u8::is_ascii_digit)
                && body.as_bytes()[2] == b'$';
            let len = if cost_ok {
                body[3..]
                    .char_indices()
                    .find(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '/')))
                    .map_or(body.len() - 3, |(i, _)| i)
            } else {
                0
            };
            if boundary(start) && len == 53 {
                ranges.push(SensitiveRange {
                    start,
                    end: start + prefix.len() + 3 + len,
                });
            }
            from = start + prefix.len();
        }
    }
    // argon2 and crypt(3): `$argon2id$v=19$m=…,t=…,p=…$`
    // salt `$` hash, `$6$rounds=5000$salt$hash`. The
    // run must carry at least two more `$` fields and
    // a plausible total length, so `$6$` in prose or a
    // lone `$apr1$salt` fragment stays readable.
    for prefix in [
        "$argon2id$",
        "$argon2i$",
        "$argon2d$",
        "$apr1$",
        "$md5$",
        "$sha1$",
        "$1$",
        "$5$",
        "$6$",
        "$7$",
        // Cisco IOS type 8 (PBKDF2) and type 9 (scrypt)
        // `enable secret` hashes: the same `$n$salt$hash`
        // shape, so a bare one in a config dump masks
        // even without its command around it.
        "$8$",
        "$9$",
        "$y$",
    ] {
        let mut from = 0;
        while let Some(at) = text[from..].find(prefix) {
            let start = from + at;
            let body = &text[start + prefix.len()..];
            let len = body
                .char_indices()
                .find(|(_, c)| {
                    !(c.is_ascii_alphanumeric()
                        || matches!(c, '.' | '/' | '+' | '=' | ',' | '-' | '_' | '$'))
                })
                .map_or(body.len(), |(i, _)| i);
            let fields = body[..len].matches('$').count();
            if boundary(start) && fields >= 1 && prefix.len() + len >= 30 {
                ranges.push(SensitiveRange {
                    start,
                    end: start + prefix.len() + len,
                });
            }
            from = start + prefix.len();
        }
    }
    hash_encoding_ranges(text, ranges);
    ldap_hash_ranges(text, ranges);
    // MySQL password hashes (`*` + 40 uppercase hex)
    // and PostgreSQL md5 hashes (`md5` + 32 hex): the
    // marker plus the exact hex length is the shape.
    for (marker, hex_len, upper_only) in [("*", 40, true), ("md5", 32, false)] {
        let mut from = 0;
        while let Some(at) = text[from..].find(marker) {
            let start = from + at;
            let body = &text[start + marker.len()..];
            let len = body
                .char_indices()
                .find(|(_, c)| !c.is_ascii_hexdigit() || (upper_only && c.is_ascii_lowercase()))
                .map_or(body.len(), |(i, _)| i);
            if boundary(start) && len == hex_len {
                ranges.push(SensitiveRange {
                    start,
                    end: start + marker.len() + len,
                });
            }
            from = start + marker.len();
        }
    }
}

/// Werkzeug/Django, hashcat Kerberos, and Windows
/// pwdump hash encodings (see `hash_ranges`).
fn hash_encoding_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let boundary = |at: usize| {
        text[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_')
    };
    // Werkzeug/Django password hash encodings:
    // `pbkdf2:sha256:600000$salt$hash`,
    // `pbkdf2_sha256$600000$salt$hash`,
    // `scrypt:32768:8:1$salt$hash`, and the legacy
    // Django `md5$salt$<32 hex>` / `sha1$salt$<40
    // hex>`. The scheme name plus `$`-separated
    // fields is the shape; a mention (`pbkdf2 is
    // slow`) carries no fields and stays.
    for prefix in [
        "pbkdf2:sha256:",
        "pbkdf2:sha1:",
        "pbkdf2:sha512:",
        "pbkdf2_sha256$",
        "pbkdf2_sha1$",
        "scrypt:",
    ] {
        let mut from = 0;
        while let Some(at) = text[from..].find(prefix) {
            let start = from + at;
            let body = &text[start + prefix.len()..];
            let len = body
                .char_indices()
                .find(|(_, c)| {
                    !(c.is_ascii_alphanumeric() || matches!(c, '.' | '/' | '+' | '=' | '$' | ':'))
                })
                .map_or(body.len(), |(i, _)| i);
            if boundary(start) && body[..len].matches('$').count() >= 2 && prefix.len() + len >= 30
            {
                ranges.push(SensitiveRange {
                    start,
                    end: start + prefix.len() + len,
                });
            }
            from = start + prefix.len();
        }
    }
    for (prefix, hex_len) in [("md5$", 32usize), ("sha1$", 40)] {
        let mut from = 0;
        while let Some(at) = text[from..].find(prefix) {
            let start = from + at;
            let body = &text[start + prefix.len()..];
            if boundary(start)
                && let Some(dollar) = body.find('$')
                && (1..=32).contains(&dollar)
                && body[dollar + 1..]
                    .get(..hex_len)
                    .is_some_and(|hash| hash.bytes().all(|b| b.is_ascii_hexdigit()))
                && body[dollar + 1 + hex_len..]
                    .chars()
                    .next()
                    .is_none_or(|c| !c.is_ascii_alphanumeric())
            {
                ranges.push(SensitiveRange {
                    start,
                    end: start + prefix.len() + dollar + 1 + hex_len,
                });
            }
            from = start + prefix.len();
        }
    }
    // hashcat Kerberos / cached-credential forms
    // (`$krb5tgs$23$*user$REALM$service*$…`,
    // `$krb5pa$…`, `$krb5asrep$…`, `$DCC2$…#user#…`,
    // `$NT$<32 hex>`): offline-crackable material
    // whose scheme names itself.
    for prefix in ["$krb5tgs$", "$krb5pa$", "$krb5asrep$", "$DCC2$", "$NT$"] {
        let mut from = 0;
        while let Some(at) = text[from..].find(prefix) {
            let start = from + at;
            let body = &text[start + prefix.len()..];
            let len = body
                .char_indices()
                .find(|(_, c)| {
                    !(c.is_ascii_alphanumeric()
                        || matches!(
                            c,
                            '.' | '/' | '+' | '=' | ',' | '-' | '_' | '$' | '*' | '@' | '#'
                        ))
                })
                .map_or(body.len(), |(i, _)| i);
            if boundary(start) && prefix.len() + len >= 30 {
                ranges.push(SensitiveRange {
                    start,
                    end: start + prefix.len() + len,
                });
            }
            from = start + prefix.len();
        }
    }
    pwdump_ranges(text, ranges);
}

/// Windows pwdump lines (`user:1000:<LM 32
/// hex>:<NT 32 hex>:::`): both hash fields are
/// credential material; the account name and
/// rid stay.
fn pwdump_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    // Windows pwdump lines
    // (`user:1000:<LM 32 hex>:<NT 32 hex>:::`):
    // both hash fields are credential material;
    // the account name and rid stay.
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let fields: Vec<&str> = body.split(':').collect();
        if fields.len() >= 6
            && !fields[0].is_empty()
            && fields[0]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '\\'))
            && (fields[1].is_empty() || fields[1].bytes().all(|b| b.is_ascii_digit()))
            && fields[2].len() == 32
            && fields[2].bytes().all(|b| b.is_ascii_hexdigit())
            && fields[3].len() == 32
            && fields[3].bytes().all(|b| b.is_ascii_hexdigit())
        {
            let start = offset + fields[0].len() + 1 + fields[1].len() + 1;
            ranges.push(SensitiveRange {
                start,
                end: start + 32 + 1 + 32,
            });
        }
        offset += line.len();
    }
}

/// Credential tokens carried as a URL path segment:
/// `/reset-password/<token>`, `/invite/<token>`,
/// `/auth/magic/<token>`. No query parameter or
/// assignment names them, yet whoever holds the link
/// holds the account. The segment after a credential
/// label counts only when it is token-shaped (long,
/// letters and digits, not a hyphenated slug), so
/// `/invite/team-name` and `/verify/email` stay.
fn path_token_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let lower = text.to_ascii_lowercase();
    for label in [
        "reset-password",
        "password-reset",
        "reset",
        "invite",
        "invitation",
        "verify-email",
        "email-verify",
        "verify",
        "magic-link",
        "magic",
        "confirm",
        "confirmation",
        "activate",
        "activation",
        "unsubscribe",
        "access-token",
        "refresh-token",
        "token",
    ] {
        let needle = format!("/{label}/");
        let mut from = 0;
        while let Some(at) = lower[from..].find(&needle) {
            let start = from + at + needle.len();
            let token = &text[start..];
            let len = token
                .char_indices()
                .find(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '~' | '%')))
                .map_or(token.len(), |(i, _)| i);
            let token = &token[..len];
            let token_shaped = len >= 24
                && token.chars().any(|c| c.is_ascii_digit())
                && token.chars().any(|c| c.is_ascii_alphabetic())
                && token.matches('-').count() <= 2
                && token.matches('_').count() <= 2;
            if token_shaped {
                ranges.push(SensitiveRange {
                    start,
                    end: start + len,
                });
            }
            from = start;
        }
    }
}

/// Self-identifying credential formats no prefix or
/// assignment claims: Nostr secret keys (`nsec1…`, the
/// `npub1…` spelling is public), Discord bot/user
/// tokens (three dotted segments, the first the
/// base64 user id), Google refresh tokens (`1//…`),
/// 1Password secret keys (`A3-…` grouped), New Relic
/// license keys (a hex run ending `NRAL`), and `PuTTY`
/// private-key files (a header block, not PEM). Each
/// shape is exact enough that a lookalike identifier,
/// a short fragment, or a header mentioned in prose
/// stays readable.
fn structured_token_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let boundary = |at: usize| {
        text[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_')
    };
    let run_len = |from: usize, ok: &dyn Fn(char) -> bool| {
        text[from..]
            .char_indices()
            .find(|(_, c)| !ok(*c))
            .map_or(text.len() - from, |(i, _)| i)
    };
    // Nostr secret key: `nsec1` plus exactly 58 bech32
    // characters. A longer run is some other string
    // that merely opens the same way.
    for (at, _) in text.match_indices("nsec1") {
        let body_at = at + "nsec1".len();
        let len = run_len(body_at, &|c| "qpzry9x8gf2tvdw0s3jn54khce6mua7l".contains(c));
        if boundary(at) && len == 58 {
            ranges.push(SensitiveRange {
                start: at,
                end: body_at + len,
            });
        }
    }
    // Google refresh token: `1//` plus a long
    // alphanumeric body. A fraction or path fragment
    // (`1//2`, `1//home`) never reaches the floor.
    for (at, _) in text.match_indices("1//") {
        let body_at = at + 3;
        let len = run_len(body_at, &|c| {
            c.is_ascii_alphanumeric() || matches!(c, '-' | '_')
        });
        let body = &text[body_at..body_at + len];
        if boundary(at)
            && len >= 20
            && body.chars().any(|c| c.is_ascii_digit())
            && body.chars().any(|c| c.is_ascii_alphabetic())
        {
            ranges.push(SensitiveRange {
                start: at,
                end: body_at + len,
            });
        }
    }
    // 1Password secret key: `A3-` then six uppercase
    // groups of 6/6/5/5/5/5. An ordinary SKU or part
    // number does not carry all six groups.
    for (at, _) in text.match_indices("A3-") {
        let mut cursor = at + 3;
        let mut shaped = boundary(at);
        for (group, want) in [6usize, 6, 5, 5, 5, 5].iter().enumerate() {
            let len = run_len(cursor, &|c| c.is_ascii_uppercase() || c.is_ascii_digit());
            if len != *want {
                shaped = false;
                break;
            }
            cursor += len;
            if group < 5 {
                if text[cursor..].starts_with('-') {
                    cursor += 1;
                } else {
                    shaped = false;
                    break;
                }
            }
        }
        let after_ok = text[cursor..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '-');
        if shaped && after_ok {
            ranges.push(SensitiveRange {
                start: at,
                end: cursor,
            });
        }
    }
    // New Relic license key: a long hex run whose
    // `NRAL` suffix names the provider. The suffix
    // alone (a word ending in it) claims nothing.
    for (at, _) in text.match_indices("NRAL") {
        let start = text[..at]
            .char_indices()
            .rev()
            .find(|(_, c)| !c.is_ascii_hexdigit())
            .map_or(0, |(i, c)| i + c.len_utf8());
        let after_ok = text[at + 4..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_ascii_alphanumeric());
        if (24..=40).contains(&(at - start)) && boundary(start) && after_ok {
            ranges.push(SensitiveRange { start, end: at + 4 });
        }
    }
    discord_token_ranges(text, ranges);
    putty_key_ranges(text, ranges);
}

/// Discord bot/user tokens: a 24-28 character base64
/// user id (current ids encode to an `M`/`N`/`O`
/// opening), a 6-character segment, and a 27-38
/// character secret, dot-joined. A dotted identifier
/// of any other segment lengths stays readable.
fn discord_token_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let segment = |from: usize, ok: &dyn Fn(char) -> bool| {
        let len = text[from..]
            .char_indices()
            .find(|(_, c)| !ok(*c))
            .map_or(text.len() - from, |(i, _)| i);
        (from, from + len)
    };
    for (at, c) in text.char_indices() {
        if !matches!(c, 'M' | 'N' | 'O') {
            continue;
        }
        let boundary = text[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
        if !boundary {
            continue;
        }
        let (_, id_end) = segment(at, &|c| c.is_ascii_alphanumeric());
        if !(24..=28).contains(&(id_end - at)) || !text[id_end..].starts_with('.') {
            continue;
        }
        let (_, mid_end) = segment(id_end + 1, &|c| {
            c.is_ascii_alphanumeric() || matches!(c, '-' | '_')
        });
        if mid_end - id_end - 1 != 6 || !text[mid_end..].starts_with('.') {
            continue;
        }
        let (_, secret_end) = segment(mid_end + 1, &|c| {
            c.is_ascii_alphanumeric() || matches!(c, '-' | '_')
        });
        let id = &text[at..id_end];
        let secret = &text[mid_end + 1..secret_end];
        if (27..=38).contains(&(secret_end - mid_end - 1))
            && id.chars().any(|c| c.is_ascii_digit())
            && secret.chars().any(|c| c.is_ascii_digit())
            && secret.chars().any(|c| c.is_ascii_alphabetic())
        {
            ranges.push(SensitiveRange {
                start: at,
                end: secret_end,
            });
        }
    }
}

/// `PuTTY` private-key files: a `PuTTY-User-Key-File-`
/// header, public/private line counts with base64
/// bodies, and a `Private-MAC:` line. The private
/// lines are the credential and no PEM marker claims
/// them, so the whole block masks like a PEM block;
/// a header mentioned without private lines is prose
/// and stays. A truncated file (no MAC line) masks
/// to the end rather than showing the lines left.
fn putty_key_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    for (at, _) in text.match_indices("PuTTY-User-Key-File-") {
        let rest = &text[at..];
        // The private lines follow the header within
        // the file's own size; a `Private-Lines:` far
        // below a prose mention is some other text.
        let Some(private_at) = rest.find("\nPrivate-Lines:").filter(|at| *at <= 16_384) else {
            continue;
        };
        let end = rest[private_at..]
            .find("\nPrivate-MAC:")
            .map_or(text.len(), |mac| {
                let line_at = at + private_at + mac + 1;
                text[line_at..]
                    .find('\n')
                    .map_or(text.len(), |nl| line_at + nl)
            });
        ranges.push(SensitiveRange { start: at, end });
    }
}

/// JSON Web Tokens: three base64url segments, the first two
/// starting `eyJ` (a JSON object header/claims). The
/// encrypted form (JWE) has five segments and only the
/// header starts `eyJ` — the encrypted key, IV,
/// ciphertext, and tag are opaque — so requiring the
/// second segment to start `eyJ` left a whole JWE
/// showing. Its second segment may be empty (`dir`
/// key management), hence the `..`.
fn jwt_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    for (index, _) in text.match_indices("eyJ") {
        // Collect the dotted base64url run as segments.
        let mut segments: Vec<(usize, usize)> = Vec::new();
        let mut cursor = index;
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
            segments.push((start, cursor));
            if segments.len() == 5 || !text[cursor..].starts_with('.') {
                break;
            }
            cursor += 1;
        }
        let lens: Vec<usize> = segments.iter().map(|(start, end)| end - start).collect();
        // A five-segment run is judged as a JWE first:
        // its encrypted key could start `eyJ` by chance,
        // and masking only the first three segments
        // would leave the ciphertext and tag showing.
        // Otherwise the first three segments are judged
        // as a JWS, so a trailing `.json` or sentence
        // period does not unmask a plain JWT.
        let jwe = segments.len() == 5
            && lens[0] >= 10
            && (lens[1] == 0 || lens[1] >= 8)
            && lens[2] >= 8
            && lens[3] >= 8
            && lens[4] >= 8;
        let jws = segments.len() >= 3
            && lens[0] >= 10
            && lens[1] >= 10
            && lens[2] >= 10
            && text[segments[1].0..].starts_with("eyJ");
        if jwe {
            ranges.push(SensitiveRange {
                start: index,
                end: cursor,
            });
        } else if jws {
            ranges.push(SensitiveRange {
                start: index,
                end: segments[2].1,
            });
        }
    }
}

/// PEM private-key blocks, header through footer (or to the
/// end of the text when the footer is cut off: a truncated
/// display must not show the body lines that remain).
fn pem_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    // PGP armor spells the label `PRIVATE KEY BLOCK`;
    // an OpenVPN static key (`tls-auth`/`tls-crypt`) is
    // the same armored block under its own label, with
    // no `PRIVATE KEY` in it to claim the body.
    let label_end = |from: usize| {
        [
            "PRIVATE KEY BLOCK-----",
            "PRIVATE KEY-----",
            "OpenVPN Static key V1-----",
        ]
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

/// Whether an XML tag/attribute name names a secret.
fn xml_secret_name(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    [
        "PASSWORD",
        "PASSWD",
        "PASSPHRASE",
        "PASSCODE",
        "TOKEN",
        "SECRET",
        "CREDENTIAL",
        "APIKEY",
        "PRIVATEKEY",
        "SIGNATURE",
        // `<sessionId>` splits into no component, so the
        // joined spellings claim it whole.
        "SESSIONID",
        "JSESSIONID",
        "PHPSESSID",
    ]
    .iter()
    .any(|part| upper.contains(part))
        // `<apiKey>` / `<privateKey>` end in the name
        // without a separator to split on; the capital
        // keeps `<monkey>` an ordinary tag.
        || name.ends_with("Key")
        || upper
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|part| {
                matches!(
                    part,
                    "KEY" | "AUTH" | "PASS" | "PWD" | "SESSION" | "OTP" | "SALT"
                )
            })
}

/// XML values with a secret-y tag or key attribute:
/// `<password>…</password>`, `<api_key>…</api_key>`,
/// `<add key="apiKey" value="…"/>`. Config dumps name no
/// assignment, so the tag is the only shape.
fn xml_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    // Element text after a tag, CDATA unwrapped: config
    // dumps wrap secrets in `<![CDATA[…]]>` precisely so
    // they need no escaping, and the plain scan saw an
    // empty value at the `<`.
    let element_value = |at: usize, ranges: &mut Vec<SensitiveRange>| {
        if let Some(rest) = text[at..].strip_prefix("<![CDATA[") {
            let inner = &rest[..rest.find("]]>").unwrap_or(rest.len())];
            trimmed_value_range(inner, at + "<![CDATA[".len(), ranges);
        } else if let Some(close) = text[at..].find('<') {
            trimmed_value_range(&text[at..at + close], at, ranges);
        }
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
        let attrs_at = tag_start + 1 + name_len;
        // The tag runs to its `>`, quoted attribute values
        // and all: `<password type="text">…` carries the
        // same secret as the bare tag, and requiring `>`
        // right after the name let it show.
        let mut tag_end = None;
        let mut i = attrs_at;
        while i < text.len() {
            match text.as_bytes()[i] {
                b'"' | b'\'' => {
                    let quote = text.as_bytes()[i];
                    i += 1;
                    while i < text.len() && text.as_bytes()[i] != quote {
                        i += 1;
                    }
                }
                b'>' => {
                    tag_end = Some(i);
                    break;
                }
                b'<' => break,
                _ => {}
            }
            i += 1;
        }
        if !name.is_empty()
            && let Some(tag_end) = tag_end
        {
            let attrs = xml_attrs(&text[attrs_at..tag_end], attrs_at);
            let self_closing = text[attrs_at..tag_end].trim_end().ends_with('/');
            // `<add key="apiKey" value="…"/>` and
            // `<env name="TOKEN">…</env>` name the secret
            // in an attribute, not the tag.
            // `<input type="password" value="…">` names the
            // secret by its type, `<input id="password" …>`
            // by its id: neither is the tag or a key/name.
            let named_secret = attrs.iter().any(|(attr, start, end)| {
                let attr = attr.to_ascii_lowercase();
                (matches!(attr.as_str(), "key" | "name" | "id")
                    && xml_secret_name(&text[*start..*end]))
                    || (attr == "type" && text[*start..*end].eq_ignore_ascii_case("password"))
            });
            // A secret-named attribute carries its value on
            // any tag (`<div data-token="…">`); label
            // attributes (`name="password"`) are not values.
            for (attr, start, end) in &attrs {
                if xml_secret_name(attr)
                    && !matches!(
                        attr.to_ascii_lowercase().as_str(),
                        "key" | "name" | "id" | "type" | "for" | "class"
                    )
                    && end - start >= 4
                {
                    ranges.push(SensitiveRange {
                        start: *start,
                        end: *end,
                    });
                }
            }
            if xml_secret_name(name) {
                // Only value-bearing attributes mask:
                // `type="text"` on a password tag is
                // metadata, `<password value="…"/>` is not.
                for (attr, start, end) in &attrs {
                    if (matches!(attr.to_ascii_lowercase().as_str(), "value" | "content")
                        || xml_secret_name(attr))
                        && end - start >= 4
                    {
                        ranges.push(SensitiveRange {
                            start: *start,
                            end: *end,
                        });
                    }
                }
            } else if named_secret {
                for (attr, start, end) in &attrs {
                    if matches!(attr.to_ascii_lowercase().as_str(), "value" | "content")
                        && end - start >= 4
                    {
                        ranges.push(SensitiveRange {
                            start: *start,
                            end: *end,
                        });
                    }
                }
            }
            match plist_value_at(text, name, self_closing, tag_end) {
                Some((true, value_at)) => element_value(value_at, ranges),
                None if (xml_secret_name(name) || named_secret) && !self_closing => {
                    element_value(tag_end + 1, ranges);
                }
                Some((false, _)) | None => {}
            }
        }
        from = tag_start + 1;
    }
}

/// A plist dict entry (`<key>Password</key>
/// <string>…</string>`) names the secret in the
/// key element and carries it in the sibling
/// value element: returns whether the key names
/// a secret and where the sibling value starts.
/// The key name itself stays readable either way.
fn plist_value_at(
    text: &str,
    name: &str,
    self_closing: bool,
    tag_end: usize,
) -> Option<(bool, usize)> {
    if !name.eq_ignore_ascii_case("key") || self_closing {
        return None;
    }
    let content_at = tag_end + 1;
    let close = text[content_at..].find('<')?;
    let key_name = text[content_at..content_at + close].trim();
    let after_close = content_at + close;
    let close_end = text[after_close..].find('>')? + after_close + 1;
    let sibling = text[close_end..].trim_start();
    let sibling_at = text.len() - sibling.len();
    let sibling = sibling.strip_prefix('<')?;
    let sibling_name_len = sibling
        .char_indices()
        .find(|(_, c)| !c.is_ascii_alphanumeric())
        .map_or(sibling.len(), |(i, _)| i);
    let sibling_name = &sibling[..sibling_name_len];
    if !matches!(
        sibling_name.to_ascii_lowercase().as_str(),
        "string" | "data" | "integer" | "real" | "date"
    ) {
        return None;
    }
    let sibling_tag_end =
        sibling_at + 1 + sibling[sibling_name_len..].find('>')? + sibling_name_len;
    Some((xml_secret_name(key_name), sibling_tag_end + 1))
}

/// Attributes of one XML tag as `(name, value_start,
/// value_end)` with absolute byte offsets; quoted and
/// bare values both count.
fn xml_attrs(tag: &str, at: usize) -> Vec<(&str, usize, usize)> {
    let mut attrs = Vec::new();
    let mut cursor = 0;
    while cursor < tag.len() {
        let rest = &tag[cursor..];
        let Some(eq) = rest.find('=') else { break };
        let name = rest[..eq]
            .split(|c: char| c.is_whitespace() || c == '/')
            .next_back()
            .unwrap_or("");
        let raw = rest[eq + 1..].trim_start();
        let raw_at = at + cursor + (tag.len() - cursor - raw.len());
        let (value, value_at) = if let Some(q @ ('"' | '\'')) = raw.chars().next() {
            let inner = &raw[q.len_utf8()..];
            let inner = &inner[..inner.find(q).unwrap_or(inner.len())];
            (inner, raw_at + q.len_utf8())
        } else {
            let len = raw
                .char_indices()
                .find(|(_, c)| c.is_whitespace() || matches!(c, '/' | '>'))
                .map_or(raw.len(), |(i, _)| i);
            (&raw[..len], raw_at)
        };
        if !name.is_empty() {
            attrs.push((name, value_at, value_at + value.len()));
        }
        // Advance past this value so a `=` inside it is
        // not read as another attribute.
        cursor = (value_at - at + value.len()).max(cursor + 1);
    }
    attrs
}

/// Builder appends on a secret-named receiver
/// (`password.append("…")`, `secret.push_str("…")`,
/// `token.WriteString("…")`): the receiver names the
/// secret being built, so its literal argument is
/// part of it. An ordinary builder (`sb.Append(…)`,
/// `label.push_str(…)`) stays readable — nothing
/// names what it builds.
fn builder_append_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    for method in [
        ".append(",
        ".Append(",
        ".push_str(",
        ".push(",
        ".WriteString(",
        ".write_str(",
    ] {
        let mut from = 0;
        while let Some(at) = text[from..].find(method) {
            let dot = from + at;
            let receiver_start = text[..dot]
                .char_indices()
                .rev()
                .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_'))
                .map_or(0, |(i, c)| i + c.len_utf8());
            let receiver = &text[receiver_start..dot];
            if !receiver.is_empty() && xml_secret_name(receiver) {
                mask_call_literal_args(text, dot + method.len() - 1, false, false, ranges);
            }
            from = dot + method.len();
        }
    }
}

/// Wi-Fi QR payloads (`WIFI:T:WPA;S:<ssid>;P:<pass>;;`):
/// the `P:` field is the pre-shared key, backslash
/// escapes and all; SSID and type stay readable, and
/// an open network's payload has no `P:` to mask.
fn wifi_qr_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find("wifi:") {
        let start = from + at;
        let mut cursor = start + "wifi:".len();
        let mut fields = 0usize;
        let mut named = false;
        let mut found: Vec<SensitiveRange> = Vec::new();
        // Fields are `K:value;` with `\` escaping the
        // separators inside a value (`P:a\;b`).
        while cursor < text.len() {
            let rest = &text[cursor..];
            let mut chars = rest.char_indices();
            let Some((_, key)) = chars.next() else { break };
            if !key.is_ascii_alphabetic() || !rest[key.len_utf8()..].starts_with(':') {
                break;
            }
            let value_start = cursor + key.len_utf8() + 1;
            let mut end = value_start;
            let mut escaped = false;
            for (i, c) in text[value_start..].char_indices() {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == ';' || c.is_whitespace() || matches!(c, '"' | '\'') {
                    break;
                }
                end = value_start + i + c.len_utf8();
            }
            fields += 1;
            named |= matches!(key, 'S' | 's' | 'T' | 't');
            if matches!(key, 'P' | 'p') && end > value_start {
                found.push(SensitiveRange {
                    start: value_start,
                    end,
                });
            }
            if text[end..].starts_with(';') {
                cursor = end + 1;
            } else {
                break;
            }
        }
        // A lone `wifi:p:…` in prose is not a payload:
        // require the SSID/type field beside the key.
        if fields >= 2 && named {
            ranges.extend(found);
        }
        from = cursor.max(start + 5);
    }
}

/// A boolean flag that is actually on: `--stdin`
/// claims the pipe, `--stdin=false` names the
/// opposite and stays readable.
fn flag_enabled(lower: &str, name: &str) -> bool {
    let mut from = 0;
    while let Some(at) = lower[from..].find(name) {
        let after = from + at + name.len();
        let tail = &lower[after..];
        let disabled = ["=false", "=no", "=off", "=0"].iter().any(|value| {
            tail.starts_with(value)
                && tail[value.len()..]
                    .chars()
                    .next()
                    .is_none_or(|c| !c.is_ascii_alphanumeric())
        });
        if !disabled {
            return true;
        }
        from = after;
    }
    false
}

/// Whether a word names stdin itself (`-`,
/// `/dev/stdin`, `file:///dev/stdin`, `fd:0`): the
/// locator, never the secret.
fn stdin_locator(word: &str) -> bool {
    let word = word.trim_matches(['\'', '"', ';', ',', ')']);
    matches!(
        word,
        "-" | "stdin"
            | "/dev/stdin"
            | "file:///dev/stdin"
            | "file:/dev/stdin"
            | "/proc/self/fd/0"
            | "fd:0"
            | "@-"
            | "@/dev/stdin"
    )
}

/// The index after a flag's value word, stepping
/// over a quoted value split across words
/// (`-p 'Password: '`).
fn skip_flag_value(words: &[&str], mut j: usize) -> usize {
    if let Some(word) = words.get(j)
        && let Some(q @ ('\'' | '"')) = word.chars().next()
        && !(word.len() >= 2 && word.ends_with(q))
    {
        j += 1;
        while j < words.len() && !words[j].ends_with(q) {
            j += 1;
        }
    }
    j + 1
}

/// `sudo` reads the password from stdin only with
/// `-S`/`--stdin` among its own flags: `-s` is the
/// shell, and an `-S` after the command word is
/// that command's flag (`sudo ls -S` sorts).
fn sudo_stdin(words: &[&str]) -> bool {
    let Some(at) = words
        .iter()
        .position(|w| w.rsplit('/').next() == Some("sudo"))
    else {
        return false;
    };
    let mut j = at + 1;
    while j < words.len() {
        let word = words[j];
        if word == "--" {
            return false;
        }
        // `sudo FOO=bar cmd` assignments precede the
        // command; they are not the command word.
        if !word.starts_with('-') {
            if word.contains('=') {
                j += 1;
                continue;
            }
            return false;
        }
        if let Some(long) = word.strip_prefix("--") {
            let (name, value) = long
                .split_once('=')
                .map_or((long, None), |(n, v)| (n, Some(v)));
            if name == "stdin" {
                return !matches!(value, Some("false" | "no" | "off" | "0"));
            }
            if value.is_none()
                && matches!(
                    name,
                    "user"
                        | "group"
                        | "host"
                        | "prompt"
                        | "chdir"
                        | "close-from"
                        | "command-timeout"
                        | "other-user"
                        | "role"
                        | "type"
                        | "login-class"
                )
            {
                j = skip_flag_value(words, j + 1);
                continue;
            }
            j += 1;
            continue;
        }
        // Short bundle: `-S`, `-Sn`, `-nS`. A flag
        // taking a value (`-u root`) ends the bundle;
        // its value is the next word when it is last.
        let bundle = &word[1..];
        if bundle.contains('S') {
            return true;
        }
        if let Some(pos) = bundle
            .char_indices()
            .find(|(_, c)| matches!(c, 'u' | 'g' | 'h' | 'p' | 'C' | 'T' | 'D' | 'R' | 't' | 'U'))
            .map(|(i, _)| i)
            && pos + 1 == bundle.len()
        {
            j = skip_flag_value(words, j + 1);
            continue;
        }
        j += 1;
    }
    false
}

/// A secret-named file flag fed from stdin
/// (`--password-file /dev/stdin`,
/// `--key-file=-`, `--vault-password-file
/// /dev/stdin`, openvpn's `--auth-user-pass
/// /dev/stdin`, wg's `private-key /dev/stdin`):
/// the flag names where the secret lives, and
/// stdin is where it is coming from. A real path
/// (`--key-file=/etc/key`) and a non-secret file
/// (`--config-file /dev/stdin`, `--author-file
/// /dev/stdin`) stay locators.
fn secret_file_stdin(words: &[&str]) -> bool {
    for (j, word) in words.iter().enumerate() {
        let word = word.trim_matches(['\'', '"', ';', ',']);
        // Flag spellings, plus wg's bare
        // `private-key <file>` positional.
        let flag = word.strip_prefix('-').unwrap_or(word);
        let flag = flag.strip_prefix('-').unwrap_or(flag);
        let (name, attached) = flag
            .split_once('=')
            .map_or((flag, None), |(n, v)| (n, Some(v)));
        let parts: Vec<&str> = name.split(['-', '_']).collect();
        let secret = parts.iter().any(|part| {
            matches!(
                *part,
                "password"
                    | "passwd"
                    | "passphrase"
                    | "passcode"
                    | "token"
                    | "secret"
                    | "credential"
                    | "credentials"
                    | "key"
                    | "auth"
                    | "netrc"
                    | "pass"
                    | "identity"
            )
        }) || matches!(
            name,
            "passwordfile"
                | "passphrasefile"
                | "tokenfile"
                | "keyfile"
                | "passfile"
                | "tls-crypt"
                | "tls-auth"
        );
        // The file suffix is one spelling; the bare
        // secret flag fed from stdin is the same
        // claim (`--key /dev/stdin`, openvpn's
        // `--secret`/`--tls-crypt`, wg's
        // `preshared-key -`, age's `--identity -`,
        // gocryptfs's `-passfile -`).
        let file_shaped = matches!(parts.last(), Some(&"file" | &"path"))
            || matches!(
                name,
                "auth-user-pass"
                    | "private-key"
                    | "preshared-key"
                    | "tls-crypt"
                    | "tls-auth"
                    | "key"
                    | "secret"
                    | "identity"
                    | "passwordfile"
                    | "passphrasefile"
                    | "tokenfile"
                    | "keyfile"
                    | "passfile"
            );
        if !secret || !file_shaped || parts.contains(&"public") {
            continue;
        }
        let value = attached.or_else(|| words.get(j + 1).copied());
        if value.is_some_and(stdin_locator) {
            return true;
        }
    }
    false
}

/// Whether a short flag is fed from stdin, spaced
/// (`-f /dev/stdin`) or attached (`-f-`).
fn short_flag_stdin(words: &[&str], flag: &str) -> bool {
    words
        .windows(2)
        .any(|pair| pair[0] == flag && stdin_locator(pair[1]))
        || words
            .iter()
            .any(|w| w.strip_prefix(flag).is_some_and(stdin_locator))
}

/// Whether a command segment reads its secret from
/// stdin (`sudo -S`, `docker login
/// --password-stdin`, `gh auth login --with-token`,
/// `gpg --passphrase-fd 0`, `passwd --stdin`,
/// `htpasswd -i`, `smbpasswd -s`, `openssl passwd
/// -stdin`, `kinit`, mysql's bare `-p` prompt).
fn stdin_secret_consumer(segment: &str) -> bool {
    let lower = segment.to_ascii_lowercase();
    // Raw words for the case-sensitive flag scans
    // (`sudo -S` vs `-s`, `curl -K` vs `-k`).
    let words: Vec<&str> = segment.split_whitespace().collect();
    let lower_words: Vec<&str> = lower
        .split_whitespace()
        .map(|w| w.trim_matches(['\'', '"', ';', ',']))
        .collect();
    let has = |word: &str| lower_words.contains(&word);
    let has_cmd = |name: &str| {
        lower_words
            .iter()
            .any(|w| w.rsplit('/').next() == Some(name))
    };
    let short_bundle = |flag: char| {
        words.iter().any(|w| {
            w.starts_with('-') && !w.starts_with("--") && w.len() > 1 && w[1..].contains(flag)
        })
    };
    flag_enabled(&lower, "--password-stdin")
        || flag_enabled(&lower, "--with-token")
        || lower.contains("--passphrase-fd 0")
        || lower.contains("--passphrase-fd=0")
        || sudo_stdin(&words)
        || (has_cmd("passwd") && flag_enabled(&lower, "--stdin"))
        || (has_cmd("openssl") && has_cmd("passwd") && has("-stdin"))
        // `openssl enc -pass stdin`, `-passin fd:0`:
        // the source word is the locator, the pipe
        // carries the passphrase.
        || (has_cmd("openssl")
            && lower_words.windows(2).any(|pair| {
                matches!(pair[0], "-pass" | "-passin" | "-passout")
                    && matches!(pair[1], "stdin" | "fd:0")
            }))
        || (has_cmd("htpasswd") && short_bundle('i'))
        || (has_cmd("smbpasswd") && short_bundle('s'))
        || (has_cmd("mkpasswd") && (short_bundle('s') || flag_enabled(&lower, "--stdin")))
        || has_cmd("kinit")
        || (lower_words
            .iter()
            .any(|w| {
                let base = w.rsplit('/').next().unwrap_or(w);
                base.starts_with("mysql") || base.starts_with("mariadb")
            })
            && (has("-p") || has("--password")))
        || (lower.contains("auth login") && flag_enabled(&lower, "--stdin"))
        // `echo … | cryptsetup luksOpen … -` reads
        // the passphrase from stdin; a key file path
        // (`--key-file=/root/key`) stays a locator.
        || (has_cmd("cryptsetup")
            && (has("-") || lower.contains("--key-file=-") || lower.contains("--keyfile=-")))
        // `printf … | kubectl create secret generic
        // x --from-file=password=/dev/stdin`.
        || (lower.contains("create secret") && lower.contains("/dev/stdin"))
        // `echo <token> | vault login -`, and a
        // `key=-` value read from stdin
        // (`vault kv put secret/db password=-`).
        || (has_cmd("vault") && has_cmd("login") && has("-"))
        || (has_cmd("vault")
            && (has("write") || lower.contains(" kv "))
            && lower_words
                .iter()
                .any(|w| w.split_once('=').is_some_and(|(_, v)| v == "-")))
        // `sshpass -d 0` / `-f /dev/stdin` reads the
        // password from the pipe; `-e`/`-p` do not.
        || (has_cmd("sshpass")
            && (lower_words.windows(2).any(|pair| {
                (pair[0] == "-d" && pair[1] == "0")
                    || (pair[0] == "-f" && stdin_locator(pair[1]))
            }) || lower_words
                .iter()
                .any(|w| matches!(*w, "-d0" | "-f-" | "-f/dev/stdin"))))
        // Password-store inserts that read stdin:
        // `pass insert -m`, `gopass insert`,
        // `secret-tool store`. A bare `pass insert`
        // prompts on the tty and stays readable.
        || (has_cmd("pass")
            && has("insert")
            && (short_bundle('m') || flag_enabled(&lower, "--multiline")))
        || (has_cmd("gopass") && has("insert"))
        || (has_cmd("secret-tool") && has("store"))
        // `docker secret create <name> -` reads the
        // secret value from stdin.
        || ((has_cmd("docker") || has_cmd("podman"))
            && has("secret")
            && has("create")
            && (has("-") || has("/dev/stdin")))
        // `ssh-add -` reads key material from stdin.
        || (has_cmd("ssh-add") && has("-"))
        // `curl -K -` / `--config /dev/stdin` reads
        // the config (user/password lines) from the
        // pipe; `-k` is the insecure switch.
        || (has_cmd("curl")
            && (words.contains(&"-K-")
                || words.windows(2).any(|pair| {
                    ((pair[0].starts_with('-')
                        && !pair[0].starts_with("--")
                        && pair[0][1..].contains('K'))
                        || pair[0] == "--config")
                        && stdin_locator(pair[1])
                })
                || lower.contains("--config=-")
                || lower.contains("--config=/dev/stdin")))
        // `smbclient -A /dev/stdin` reads the auth
        // file (username/password lines) from stdin.
        || (has_cmd("smbclient")
            && words
                .windows(2)
                .any(|pair| pair[0] == "-A" && stdin_locator(pair[1])))
        // `ansible-vault encrypt_string --stdin-name
        // <name>` reads the plaintext from stdin;
        // the name is a label, not the secret.
        || (lower.contains("encrypt_string") && lower.contains("--stdin-name"))
        || stdin_secret_consumer_extra(segment)
        || secret_file_stdin(&lower_words)
}

/// More stdin secret consumers: svn/Bitwarden/
/// keytool stdin spellings, bare `passwd`,
/// token-paste logins, `aws configure`, LDAP
/// `-y`, and key-file flags fed from stdin.
fn stdin_secret_consumer_extra(segment: &str) -> bool {
    let lower = segment.to_ascii_lowercase();
    let words: Vec<&str> = segment.split_whitespace().collect();
    let lower_words: Vec<&str> = lower
        .split_whitespace()
        .map(|w| w.trim_matches(['\'', '"', ';', ',']))
        .collect();
    let has = |word: &str| lower_words.contains(&word);
    let has_cmd = |name: &str| {
        lower_words
            .iter()
            .any(|w| w.rsplit('/').next() == Some(name))
    };
    // svn's `--password-from-stdin` and
    // Bitwarden's `--passwordstdin` name the
    // pipe outright, as do keytool/jarsigner's
    // `:stdin` password modifiers
    // (`-storepass:stdin`; `:env`/`:file` name
    // where it lives and stay).
    flag_enabled(&lower, "--password-from-stdin")
    || flag_enabled(&lower, "--passwordstdin")
    || lower.contains("pass:stdin")
    // Bare `passwd [user]` prompts through PAM,
    // which reads the pipe when there is no
    // tty; its read-only/aging flags consume
    // no password and stay readable.
    || (has_cmd("passwd")
        && lower_words
            .iter()
            .all(|w| !w.starts_with('-') || *w == "--stdin"))
    // Token-paste logins read the credential
    // from stdin when no token argument is
    // given (`cargo login`, `terraform login`,
    // `pulumi login`); help text and an
    // explicit access-token flag do not.
    || ((has_cmd("cargo") || has_cmd("terraform") || has_cmd("tofu"))
        && has("login")
        && !has("--help")
        && !has("-help")
        && !has("-h"))
    || (has_cmd("pulumi")
        && has("login")
        && !lower.contains("--access-token")
        && !has("--help")
        && !has("-h"))
    // `aws configure` prompts for the access
    // key pair on stdin; `set`/`list`/`get`
    // and the SSO flow take no secret there.
    || (has_cmd("aws")
        && has("configure")
        && !has("set")
        && !has("list")
        && !has("get")
        && !has("sso"))
    // `rclone obscure -` and `systemd-creds
    // encrypt - …` read the plaintext secret
    // itself from stdin.
    || (has_cmd("rclone") && has("obscure") && has("-"))
    || (has_cmd("systemd-creds") && has("encrypt") && has("-"))
    // `zfs load-key` prompts for the
    // passphrase unless a key location names
    // a file; `-L prompt` is the same claim.
    || (has_cmd("zfs")
        && (has("load-key") || has("change-key"))
        && (has("prompt")
            || !lower_words
                .iter()
                .any(|w| *w == "-l" || w.starts_with("--key-location"))))
    // LDAP tools read the bind password from
    // the `-y` file; stdin there is the pipe.
    || ([
        "ldapsearch",
        "ldapwhoami",
        "ldapmodify",
        "ldapadd",
        "ldapdelete",
        "ldapmodrdn",
        "ldappasswd",
        "ldapcompare",
    ]
    .iter()
    .any(|cmd| has_cmd(cmd))
        && (words
            .windows(2)
            .any(|pair| pair[0] == "-y" && stdin_locator(pair[1]))
            || words.iter().any(|w| {
                w.strip_prefix("-y").is_some_and(stdin_locator)
            })))
    // Key-file flags whose name carries no
    // secret word: ssh-keygen's `-f`,
    // minisign/signify's `-s`, age's `-i`,
    // each fed from stdin.
    || ((has_cmd("ssh-keygen")
        && short_flag_stdin(&words, "-f"))
        || ((has_cmd("minisign") || has_cmd("signify"))
            && short_flag_stdin(&words, "-s"))
        || ((has_cmd("age") || has_cmd("rage"))
            && short_flag_stdin(&words, "-i")))
}

/// The index just after the last top-level command
/// separator (`;`, `&&`, `||`) in a producer
/// segment: `cd /tmp && echo …` pipes the echo,
/// not the cd. Quoted separators stay inside
/// their literal (`echo 'a;b'`).
fn producer_tail(segment: &str) -> usize {
    let bytes = segment.as_bytes();
    let mut quote: Option<u8> = None;
    let mut separators = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                } else if c == b'\\' && q == b'"' {
                    i += 1;
                }
            }
            None => match c {
                b'"' | b'\'' => quote = Some(c),
                b'\\' => i += 1,
                b';' => separators.push(i + 1),
                b'&' | b'|' if bytes.get(i + 1) == Some(&c) => {
                    separators.push(i + 2);
                    i += 1;
                }
                _ => {}
            },
        }
        i += 1;
    }
    // A group closer alone after the last separator
    // (`{ echo …; }`) is not a new command; the
    // producer is the command before it.
    separators
        .into_iter()
        .rev()
        .find(|tail| {
            !segment[*tail..]
                .trim_matches([' ', '\t', '}', ')', ';'])
                .is_empty()
        })
        .unwrap_or(0)
}

/// Mask one herestring word (`<<< <word>`): quoted
/// masks inside, bare runs to whitespace or the
/// next operator. A variable stays a locator.
fn herestring_word_ranges(rest: &str, at: usize, ranges: &mut Vec<SensitiveRange>) {
    let trimmed = rest.trim_start();
    let at = at + (rest.len() - trimmed.len());
    if trimmed.is_empty() {
        return;
    }
    // `<<< $(echo …)` prints the literal through
    // the substitution; mask the producer inside.
    if let Some(inner) = trimmed.strip_prefix("$(") {
        let end = inner.rfind(')').unwrap_or(inner.len());
        stdin_producer_ranges(&inner[..end], at + 2, ranges);
        return;
    }
    if let Some(inner) = trimmed.strip_prefix("\"$(") {
        let end = inner.rfind(')').unwrap_or(inner.len());
        stdin_producer_ranges(&inner[..end], at + 3, ranges);
        return;
    }
    // ANSI-C/locale quoting (`<<< $'…'`) is a
    // literal, not a variable.
    let unquoted = trimmed
        .strip_prefix('$')
        .filter(|tail| tail.starts_with(['"', '\'']))
        .unwrap_or(trimmed);
    if unquoted.starts_with(['"', '\'']) {
        // A quote-concatenated word (`<<< 'hunter'2secret`)
        // masks fragment by fragment.
        mask_glued_continuation(trimmed, 0, at, ranges);
        return;
    }
    let len = trimmed
        .char_indices()
        .find(|(_, c)| c.is_whitespace() || matches!(c, ';' | '&' | '|'))
        .map_or(trimmed.len(), |(i, _)| i);
    // A bare run glued to a quoted fragment
    // (`<<< hunter'2secret'`) is one word.
    let len = if trimmed[..len].contains(['"', '\'']) {
        continuation_end(trimmed, 0)
    } else {
        len
    };
    let (start, end) = (at, at + len);
    if trimmed[..len].starts_with('$') {
        // `<<< ${UNSET:-hunter}` prints the
        // default; the variable stays.
        shell_expansion_ranges(&trimmed[..len], at, ranges);
    } else if end > start && !trimmed[..len].starts_with(['<', '*', '`']) {
        ranges.push(SensitiveRange { start, end });
    }
}

/// Skip a command prefix's own flags (and
/// timeout's duration) after the prefix word:
/// `(rest, base)` at the next word.
#[allow(clippy::too_many_lines, reason = "one value-flag table per prefix")]
fn skip_prefix_flags<'a>(name: &str, mut rest: &'a str, mut base: usize) -> (&'a str, usize) {
    // The prefix's own flags ride
    // along; a value flag takes the
    // next word with it, and timeout
    // takes its duration.
    let value_flags: &[&str] = match name {
        "env" => &["-u", "--unset"],
        "sudo" | "doas" => &[
            "-u", "-g", "-h", "-p", "-C", "-T", "-t", "--user", "--group", "--host", "--prompt",
        ],
        "nice" => &["-n", "--adjustment"],
        "timeout" => &["-k", "-s", "--kill-after", "--signal"],
        "stdbuf" => &["-i", "-o", "-e", "--input", "--output", "--error"],
        "flock" => &["-w", "--timeout"],
        "watch" => &["-n", "--interval"],
        "ionice" => &["-c", "-n", "--class", "--classdata"],
        "taskset" => &["-c", "--cpu-list"],
        "chroot" => &["--userspec", "--groups"],
        "nsenter" => &["-t", "--target"],
        "systemd-run" => &[
            "-u",
            "--unit",
            "-p",
            "--property",
            "--setenv",
            "--working-directory",
            "--uid",
            "--gid",
            "--description",
            "--slice",
            "--on-active",
            "--on-calendar",
        ],
        "prlimit" | "chrt" => &["-p", "--pid"],
        "parallel" => &[
            "-j",
            "--jobs",
            "-n",
            "--max-args",
            "-P",
            "--max-procs",
            "-I",
            "--replace",
            "-d",
            "--delimiter",
            "-a",
            "--arg-file",
            "-E",
            "--eof",
            "-s",
            "--max-chars",
            "-L",
            "--max-lines",
            "--tagstring",
            "--timeout",
            "--retries",
        ],
        "dbus-run-session" => &["--config-file", "--dbus-daemon"],
        "xargs" => &[
            "-I",
            "-i",
            "-n",
            "-P",
            "-d",
            "-a",
            "-E",
            "-s",
            "-L",
            "--replace",
            "--max-args",
            "--max-procs",
            "--delimiter",
            "--arg-file",
            "--eof",
            "--max-chars",
            "--max-lines",
        ],
        _ => &[],
    };
    let mut saw_cpu_list = false;
    loop {
        let trimmed = rest.trim_start();
        let skipped = rest.len() - trimmed.len();
        let flag_len = trimmed
            .char_indices()
            .find(|(_, c)| c.is_whitespace())
            .map_or(trimmed.len(), |(i, _)| i);
        let flag = &trimmed[..flag_len];
        if !flag.starts_with('-') || flag == "-" {
            break;
        }
        if matches!(flag, "-c" | "--cpu-list") {
            saw_cpu_list = true;
        }
        base += skipped + flag_len;
        rest = &trimmed[flag_len..];
        if flag == "--" {
            break;
        }
        if value_flags.contains(&flag) {
            let trimmed = rest.trim_start();
            let skipped = rest.len() - trimmed.len();
            let value_len = trimmed
                .char_indices()
                .find(|(_, c)| c.is_whitespace())
                .map_or(trimmed.len(), |(i, _)| i);
            base += skipped + value_len;
            rest = &trimmed[value_len..];
        }
    }
    // A prefix's own positional rides along
    // too: timeout's duration, flock's lock
    // file, chroot's new root, taskset's mask
    // (unless `-c` carried the CPU list).
    let positional = match name {
        "timeout" | "flock" | "chroot" | "chrt" => true,
        "taskset" => !saw_cpu_list,
        _ => false,
    };
    if positional {
        let trimmed = rest.trim_start();
        let skipped = rest.len() - trimmed.len();
        let word_len = trimmed
            .char_indices()
            .find(|(_, c)| c.is_whitespace())
            .map_or(trimmed.len(), |(i, _)| i);
        base += skipped + word_len;
        rest = &trimmed[word_len..];
    }
    (rest, base)
}

/// Mask the literal arguments of an `echo`/`printf`
/// producer segment: what it prints is what the
/// consumer reads as its secret. Variables and
/// command substitutions stay; a printf format
/// string stays unless it is itself the literal.
/// Prefixes that still print the same literal
/// (`command echo`, `FOO=bar echo`, `(echo …)`,
/// `yes …`) claim it the same way.
/// The producer command after its prefixes:
/// `(cmd, segment, at, rest, base)` where `rest`
/// starts at the command word and `base` is its
/// offset in the full text.
fn producer_command(segment: &str, at: usize) -> (String, &str, usize, &str, usize) {
    let tail = producer_tail(segment);
    let segment = &segment[tail..];
    let at = at + tail;
    // An inner pipe (`(echo … | cat)`) ends the
    // producer's own arguments.
    let segment = match segment.find('|') {
        Some(pipe) if !segment[..pipe].contains(['"', '\'']) => &segment[..pipe],
        _ => segment,
    };
    let mut rest = segment;
    let mut base = at;
    // Strip subshell/group openers, command
    // prefixes, and environment assignments.
    let cmd = loop {
        let trimmed = rest.trim_start_matches([' ', '\t', '(', '{']);
        base += rest.len() - trimmed.len();
        rest = trimmed;
        // Quote-aware: `FOO='a b' echo …` is one
        // assignment word, spaces and all.
        let mut quote: Option<char> = None;
        let word_len = rest
            .char_indices()
            .find(|(_, c)| match quote {
                Some(q) => {
                    if *c == q {
                        quote = None;
                    }
                    false
                }
                None => {
                    if matches!(c, '"' | '\'') {
                        quote = Some(*c);
                        false
                    } else {
                        c.is_whitespace()
                    }
                }
            })
            .map_or(rest.len(), |(i, _)| i);
        let word = &rest[..word_len];
        let name = dequote_word(word.rsplit(['/', '\\']).next().unwrap_or(word));
        // A Windows spelling names the same
        // producer (`echo.exe`, `sed.exe`).
        let name = [".exe", ".bat", ".cmd"]
            .iter()
            .find_map(|suffix| {
                name.to_ascii_lowercase()
                    .strip_suffix(suffix)
                    .map(std::string::ToString::to_string)
            })
            .unwrap_or(name);
        let assignment = word.split_once('=').is_some_and(|(key, _)| {
            !key.is_empty()
                && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                && key.chars().next().is_some_and(|c| !c.is_ascii_digit())
        });
        // Prefixes that still print the same
        // literal (`env FOO=bar echo …`, `sudo -u
        // root python3 -c …`, `timeout 5 echo …`,
        // `busybox echo …`).
        let prefix = matches!(
            name.as_str(),
            "command"
                | "builtin"
                | "exec"
                | "env"
                | "nice"
                | "nohup"
                | "busybox"
                | "toybox"
                | "sudo"
                | "doas"
                | "timeout"
                | "stdbuf"
                | "xargs"
                | "setsid"
                | "flock"
                | "watch"
                | "ionice"
                | "taskset"
                | "chroot"
                | "fakeroot"
                | "unshare"
                | "nsenter"
                | "systemd-run"
                | "prlimit"
                | "eatmydata"
                | "parallel"
                | "chrt"
                | "dbus-run-session"
        );
        if prefix || assignment {
            base += word_len;
            rest = &rest[word_len..];
            if prefix {
                (rest, base) = skip_prefix_flags(&name, rest, base);
            }
            continue;
        }
        break name;
    };
    (cmd, segment, at, rest, base)
}

/// Producer pieces of a compound command,
/// split at top-level `;`, newline, `|`, `&&`,
/// `||`, and a space-bounded group `{`, quoted
/// separators staying inside their literal
/// (`python3 -c 'print("a;b")'`). Each piece
/// that prints contributes its own literal:
/// a git helper body, a pipeline, a sequence.
fn producer_pieces(segment: &str) -> Vec<(usize, usize)> {
    let bytes = segment.as_bytes();
    let mut pieces = Vec::new();
    let mut quote: Option<u8> = None;
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                } else if c == b'\\' && q == b'"' {
                    i += 1;
                }
            }
            None => match c {
                b'"' | b'\'' => quote = Some(c),
                b'\\' => i += 1,
                b';' | b'\n' => {
                    pieces.push((start, i));
                    start = i + 1;
                }
                b'|' => {
                    pieces.push((start, i));
                    if bytes.get(i + 1) == Some(&b'|') {
                        i += 1;
                    }
                    start = i + 1;
                }
                b'&' if bytes.get(i + 1) == Some(&b'&') => {
                    pieces.push((start, i));
                    i += 1;
                    start = i + 1;
                }
                b'{' if (i == 0 || matches!(bytes[i - 1], b' ' | b'\t'))
                    && bytes
                        .get(i + 1)
                        .is_some_and(|next| matches!(next, b' ' | b'\t')) =>
                {
                    pieces.push((start, i));
                    start = i + 1;
                }
                _ => {}
            },
        }
        i += 1;
    }
    pieces.push((start, segment.len()));
    pieces
        .into_iter()
        .filter(|(start, end)| !segment[*start..*end].trim().is_empty())
        .collect()
}

/// Whether `text` reads the environment
/// variable `name` (`$NAME`, `${NAME}`,
/// `os.environ["NAME"]`, `process.env.NAME`).
fn env_referenced(text: &str, name: &str) -> bool {
    let dollar = format!("${name}");
    let mut from = 0;
    while let Some(found) = text[from..].find(&dollar) {
        let after = from + found + dollar.len();
        if text[after..]
            .chars()
            .next()
            .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'))
        {
            return true;
        }
        from = after;
    }
    text.contains(&format!("${{{name}}}"))
        || text.contains(&format!("\"{name}\""))
        || text.contains(&format!("'{name}'"))
        || text.contains(&format!(".{name}"))
            && (text.contains("environ") || text.contains("env") || text.contains("ENV"))
}

/// A prefix assignment feeding the producer
/// (`FOO=… echo $FOO`, `env FOO=…
/// python3 -c 'print(os.environ["FOO"])'`):
/// the value is the literal the producer
/// prints, whatever the variable is called.
fn prefix_assignment_ranges(
    segment: &str,
    at: usize,
    base: usize,
    rest: &str,
    ranges: &mut Vec<SensitiveRange>,
) {
    if base <= at {
        return;
    }
    let prefix = &segment[..base - at];
    for span in shell_token_spans(prefix, at) {
        let text = arg_text(segment, at, span);
        let Some((name, _)) = text.split_once('=') else {
            continue;
        };
        if !name.is_empty()
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && name.chars().next().is_some_and(|c| !c.is_ascii_digit())
            && env_referenced(rest, name)
        {
            mask_assign_value(segment, at, span, 0, ranges);
        }
    }
}

/// A `${…}` expansion at the start of
/// `text`: its total length, and the literal
/// span inside it that prints when the
/// variable is unset or set (`${UNSET:-…}`,
/// `${UNSET:=…}`, `${SET:+…}`, the
/// replacement in `${VAR/pat/…}`), relative
/// to `text`. A plain `${VAR}` locator and
/// substring/case forms carry no literal.
fn shell_expansion_at(text: &str) -> Option<(usize, Option<(usize, usize)>)> {
    let inner = text.strip_prefix("${")?;
    let mut depth = 1usize;
    let mut i = 0;
    let close = loop {
        if i >= inner.len() {
            return None;
        }
        if inner[i..].starts_with("${") {
            depth += 1;
            i += 2;
            continue;
        }
        if inner.as_bytes()[i] == b'}' {
            depth -= 1;
            if depth == 0 {
                break i;
            }
        }
        i += inner[i..].chars().next().map_or(1, char::len_utf8);
    };
    let inner = &inner[..close];
    let name_len = inner
        .char_indices()
        .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_'))
        .map_or(inner.len(), |(at, _)| at);
    let name_len = if name_len == 0 {
        usize::from(!inner.is_empty())
    } else {
        name_len
    };
    let rest = &inner[name_len..];
    let literal = [":-", ":=", ":+", ":?", "-", "=", "+", "?"]
        .iter()
        .find(|op| rest.starts_with(**op))
        .map(|op| {
            let start = 2 + name_len + op.len();
            (start, 2 + inner.len())
        })
        .or_else(|| {
            // `${VAR/pat/repl}`, `${VAR//pat/repl}`,
            // `${VAR/#pat/repl}`: the replacement
            // prints in place of the pattern.
            let body = rest.strip_prefix('/')?;
            let body = body
                .strip_prefix('/')
                .or_else(|| body.strip_prefix('#'))
                .or_else(|| body.strip_prefix('%'))
                .unwrap_or(body);
            let slash = body.find('/')?;
            let start = 2 + inner.len() - (body.len() - slash - 1);
            Some((start, 2 + inner.len()))
        });
    Some((close + 3, literal))
}

/// Mask the literal parts of a shell word
/// carrying expansions: a default/alternate
/// literal (`echo ${UNSET:-hunter}`) and
/// glued fragments (`${UNSET:-hunter}2secret`,
/// `$VAULT-suffix`), while the variable
/// itself stays a locator. Returns whether
/// an expansion was found.
fn shell_expansion_ranges(text: &str, at: usize, ranges: &mut Vec<SensitiveRange>) -> bool {
    fn flush_fragment(
        text: &str,
        at: usize,
        start: usize,
        end: usize,
        ranges: &mut Vec<SensitiveRange>,
    ) {
        let fragment = &text[start..end];
        if fragment.chars().filter(char::is_ascii_alphanumeric).count() >= 4 {
            mask_printed_literal(fragment, at + start, ranges);
        }
    }
    let mut found = false;
    let mut fragment_start = 0;
    let mut i = 0;
    while i < text.len() {
        let rest = &text[i..];
        if rest.starts_with("${")
            && let Some((total, literal)) = shell_expansion_at(rest)
        {
            flush_fragment(text, at, fragment_start, i, ranges);
            if let Some((start, end)) = literal {
                let literal_text = &rest[start..end];
                if literal_text.contains("${") || literal_text.starts_with('$') {
                    shell_expansion_ranges(literal_text, at + i + start, ranges);
                } else {
                    mask_printed_literal(literal_text, at + i + start, ranges);
                }
            }
            i += total;
            fragment_start = i;
            found = true;
            continue;
        }
        if rest.starts_with("$(") {
            flush_fragment(text, at, fragment_start, i, ranges);
            let end = rest.rfind(')').map_or(rest.len(), |close| close + 1);
            i += end;
            fragment_start = i;
            found = true;
            continue;
        }
        if rest.starts_with('$')
            && rest[1..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            flush_fragment(text, at, fragment_start, i, ranges);
            let name_len = rest[1..]
                .char_indices()
                .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_'))
                .map_or(rest.len() - 1, |(at, _)| at);
            i += 1 + name_len;
            fragment_start = i;
            found = true;
            continue;
        }
        i += rest.chars().next().map_or(1, char::len_utf8);
    }
    if found {
        flush_fragment(text, at, fragment_start, text.len(), ranges);
    }
    found
}

/// Mask one printed literal, keeping an
/// assignment label (`username=alice` stays,
/// `password=…` masks its value) and leaving
/// a variable-only literal as a locator.
fn mask_printed_literal(content: &str, at: usize, ranges: &mut Vec<SensitiveRange>) {
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return;
    }
    let lead = content.len() - content.trim_start().len();
    let (secret_values, nonsecret_label) = code_literal_assignment_ranges(at, lead, trimmed);
    if !secret_values.is_empty() {
        ranges.extend(secret_values);
        return;
    }
    if nonsecret_label {
        return;
    }
    let variable_only = trimmed
        .strip_prefix("${")
        .and_then(|tail| tail.strip_suffix('}'))
        .or_else(|| trimmed.strip_prefix('$'))
        .is_some_and(|name| {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        });
    if variable_only {
        return;
    }
    // An expansion literal masks its default
    // and glued fragments, not the variable
    // name (`${UNSET:-hunter}`).
    if trimmed.contains("${") && shell_expansion_ranges(trimmed, at + lead, ranges) {
        return;
    }
    ranges.push(SensitiveRange {
        start: at + lead,
        end: at + lead + trimmed.len(),
    });
}

fn sed_flush_run(
    content: &str,
    at: usize,
    run_start: &mut Option<usize>,
    end: usize,
    claimed: &mut bool,
    ranges: &mut Vec<SensitiveRange>,
) {
    if let Some(start) = run_start.take()
        && content[start..end]
            .chars()
            .any(|c| c.is_ascii_alphanumeric())
    {
        ranges.push(SensitiveRange {
            start: at + start,
            end: at + end,
        });
        *claimed = true;
    }
}

/// Mask a sed replacement: its literal runs
/// print, while `&`, backreferences, escapes,
/// and a `$VAR` locator name where the secret
/// lives. A redaction (`s/…/***/`) and a
/// non-secret label (`username=alice`) stay.
/// Returns whether a literal was claimed,
/// and whether the replacement is only a
/// locator (`$VAR`), so its input is a
/// placeholder rather than the secret.
fn mask_sed_replacement(
    content: &str,
    at: usize,
    ranges: &mut Vec<SensitiveRange>,
) -> (bool, bool) {
    let (secret_values, nonsecret_label) = code_literal_assignment_ranges(at, 0, content);
    if !secret_values.is_empty() {
        ranges.extend(secret_values);
        return (true, false);
    }
    if nonsecret_label {
        return (true, false);
    }
    let trimmed = content.trim();
    let locator_only = trimmed
        .strip_prefix("${")
        .and_then(|tail| tail.strip_suffix('}'))
        .or_else(|| trimmed.strip_prefix('$'))
        .is_some_and(|name| {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        });
    if locator_only {
        return (false, true);
    }
    let mut claimed = false;
    let mut run_start: Option<usize> = None;
    let mut i = 0;
    while i < content.len() {
        let rest = &content[i..];
        // `${UNSET:-hunter}` in a replacement
        // prints its default; `${PW}` alone
        // is a locator.
        if rest.starts_with("${")
            && let Some((total, literal)) = shell_expansion_at(rest)
        {
            sed_flush_run(content, at, &mut run_start, i, &mut claimed, ranges);
            if let Some((start, end)) = literal {
                mask_printed_literal(&rest[start..end], at + i + start, ranges);
                claimed = true;
            }
            i += total;
            continue;
        }
        let token_len = if rest.starts_with('&') {
            1
        } else if rest.starts_with('\\')
            && rest[1..].chars().next().is_some_and(|c| {
                c.is_ascii_digit() || matches!(c, 'n' | 't' | 'r' | 'L' | 'U' | 'l' | 'u' | 'E')
            })
        {
            2
        } else if let Some(tail) = rest.strip_prefix('$') {
            if let Some(inner) = tail.strip_prefix('{') {
                inner.find('}').map_or(0, |close| close + 3)
            } else {
                let name_len = tail
                    .char_indices()
                    .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_'))
                    .map_or(tail.len(), |(at, _)| at);
                if name_len > 0 { name_len + 1 } else { 0 }
            }
        } else {
            0
        };
        if token_len > 0 {
            sed_flush_run(content, at, &mut run_start, i, &mut claimed, ranges);
            i += token_len;
            continue;
        }
        if run_start.is_none() {
            run_start = Some(i);
        }
        i += rest.chars().next().map_or(1, char::len_utf8);
    }
    sed_flush_run(
        content,
        at,
        &mut run_start,
        content.len(),
        &mut claimed,
        ranges,
    );
    (claimed, false)
}

/// Whether a transliteration destination
/// (`sed y/…/…/`, `tr SET1 SET2`) is an
/// alphabet rather than a spelled secret: a
/// range (`A-Z`), a character class
/// (`[:upper:]`), escapes alone, one repeated
/// character, or monotonic alphabet runs
/// (case swaps, rot13). A destination that
/// spells a word (`y/abc…/hunter2secret/`)
/// is the printed secret.
fn transliteration_alphabet(dst: &str) -> bool {
    let trimmed = dst.trim();
    if trimmed.is_empty() {
        return true;
    }
    // Ranges alone (`A-Z`, `a-zA-Z0-9`).
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 3 && bytes.len().is_multiple_of(3) {
        let ranges_only = bytes.chunks(3).all(|chunk| {
            chunk[1] == b'-' && chunk[0].is_ascii_alphanumeric() && chunk[2] >= chunk[0]
        });
        if ranges_only {
            return true;
        }
    }
    // Literal characters outside classes and
    // escapes; a class or escape alone names
    // a transformation, not a spelling.
    let mut literal: Vec<char> = Vec::new();
    let mut i = 0;
    while i < trimmed.len() {
        let rest = &trimmed[i..];
        if rest.starts_with("[:") {
            match rest.find(":]") {
                Some(close) => {
                    i += close + 2;
                    continue;
                }
                None => break,
            }
        }
        let c = rest.chars().next().unwrap_or(' ');
        if c == '\\' {
            i += 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
            continue;
        }
        literal.push(c);
        i += c.len_utf8();
    }
    let alnum: Vec<char> = literal
        .iter()
        .copied()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    if alnum.len() < 3 || alnum.iter().all(|c| *c == alnum[0]) {
        return true;
    }
    if literal.len() != alnum.len() {
        return false;
    }
    // Monotonic runs of at least three
    // (`ABC…XYZ`, rot13's two runs): an
    // alphabet in order, not a word.
    let mut run = 1usize;
    let mut step = 0i32;
    for pair in alnum.windows(2) {
        let diff = pair[1] as i32 - pair[0] as i32;
        if diff == 1 || diff == -1 {
            if step == 0 || diff == step {
                step = diff;
                run += 1;
            } else {
                if run < 3 {
                    return false;
                }
                run = 2;
                step = diff;
            }
        } else {
            if run < 3 {
                return false;
            }
            run = 1;
            step = 0;
        }
    }
    run >= 3
}

/// Mask a transliteration destination that
/// spells the secret; an alphabet stays, so
/// its input is the secret being transformed.
/// Returns whether a literal was claimed.
fn mask_transliteration_dst(content: &str, at: usize, ranges: &mut Vec<SensitiveRange>) -> bool {
    if transliteration_alphabet(content) {
        return false;
    }
    let (claimed, _) = mask_sed_replacement(content, at, ranges);
    claimed
}

/// The end of a delimited sed part starting
/// at `i` (just past the opening delimiter):
/// `(content_end, after_closing_delimiter)`.
fn sed_delimited(script: &str, i: usize, delim: char) -> (usize, usize) {
    let mut j = i;
    while j < script.len() {
        let c = script[j..].chars().next().unwrap_or(' ');
        if c == '\\' {
            j += 1 + script[j + 1..].chars().next().map_or(0, char::len_utf8);
            continue;
        }
        if c == delim {
            return (j, j + delim.len_utf8());
        }
        if c == '\n' {
            return (j, j);
        }
        j += c.len_utf8();
    }
    (script.len(), script.len())
}

/// Claim a sed script's printed literals:
/// substitution replacements, a `y`
/// transliteration destination that spells
/// a word, and `a`/`i`/`c` text. The pattern
/// side names what to find and stays, as
/// does a `y` alphabet. Returns whether a
/// literal was claimed, and whether the
/// script only prints a locator, so its
/// input is a placeholder rather than the
/// secret.
#[allow(
    clippy::too_many_lines,
    reason = "single producer claim, splitting scatters it"
)]
fn sed_script_ranges(script: &str, at: usize, ranges: &mut Vec<SensitiveRange>) -> (bool, bool) {
    let mut claimed = false;
    let mut placeholder_input = false;
    let bytes = script.as_bytes();
    let mut i = 0;
    while i < script.len() {
        while i < script.len() && matches!(bytes[i], b';' | b'\n' | b' ' | b'\t' | b'{' | b'}') {
            i += 1;
        }
        if i >= script.len() {
            break;
        }
        if bytes[i] == b'#' {
            i = script[i..]
                .find('\n')
                .map_or(script.len(), |line_end| i + line_end);
            continue;
        }
        // An address: number, `$`, `/regex/`, or
        // `\%regex%`, with a second address,
        // `+N`/`~N` step, and `!` negation.
        loop {
            if i < script.len() && bytes[i].is_ascii_digit() {
                while i < script.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
            } else if i < script.len()
                && bytes[i] == b'$'
                && script[i + 1..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, ';' | '!' | ',' | ' '))
            {
                i += 1;
            } else if i < script.len() && bytes[i] == b'/' {
                let (_, after) = sed_delimited(script, i + 1, '/');
                i = after;
            } else if i + 1 < script.len()
                && bytes[i] == b'\\'
                && !bytes[i + 1].is_ascii_alphanumeric()
            {
                let delim = script[i + 1..].chars().next().unwrap_or('/');
                let (_, after) = sed_delimited(script, i + 1 + delim.len_utf8(), delim);
                i = after;
            } else {
                break;
            }
            while i < script.len() && matches!(bytes[i], b' ' | b'\t') {
                i += 1;
            }
            if i < script.len() && bytes[i] == b',' {
                i += 1;
                while i < script.len() && matches!(bytes[i], b' ' | b'\t') {
                    i += 1;
                }
                continue;
            }
            if i < script.len() && matches!(bytes[i], b'+' | b'~') {
                i += 1;
                while i < script.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
            }
            if i < script.len() && bytes[i] == b'!' {
                i += 1;
            }
            break;
        }
        while i < script.len() && matches!(bytes[i], b' ' | b'\t') {
            i += 1;
        }
        if i >= script.len() {
            break;
        }
        // A block after an address
        // (`1{s/…/…/}`, `/pat/{…}`): the
        // commands inside claim as usual.
        if bytes[i] == b'{' {
            i += 1;
            continue;
        }
        let command = bytes[i] as char;
        i += 1;
        match command {
            's' | 'y' => {
                let Some(delim) = script[i..]
                    .chars()
                    .next()
                    .filter(|c| !c.is_ascii_alphanumeric() && !c.is_whitespace() && *c != '\\')
                else {
                    continue;
                };
                let (_, after_pattern) = sed_delimited(script, i + delim.len_utf8(), delim);
                let (replacement_end, after) = sed_delimited(script, after_pattern, delim);
                let flags_end = {
                    let mut end = after;
                    while end < script.len() && bytes[end].is_ascii_alphanumeric() {
                        end += 1;
                    }
                    end
                };
                if replacement_end > after_pattern {
                    let replacement = &script[after_pattern..replacement_end];
                    if command == 'y' {
                        // The destination spells
                        // what prints; an alphabet
                        // destination is a
                        // transformation of the
                        // input secret and stays.
                        claimed |=
                            mask_transliteration_dst(replacement, at + after_pattern, ranges);
                    } else if script[after..flags_end].contains('e') {
                        // `s/…/echo …/e` executes
                        // the replacement; its
                        // producer literal masks.
                        let before = ranges.len();
                        stdin_producer_ranges(replacement, at + after_pattern, ranges);
                        if ranges.len() == before {
                            let (script_claimed, locator) =
                                mask_sed_replacement(replacement, at + after_pattern, ranges);
                            claimed |= script_claimed;
                            placeholder_input |= locator;
                        } else {
                            claimed = true;
                        }
                    } else {
                        let (script_claimed, locator) =
                            mask_sed_replacement(replacement, at + after_pattern, ranges);
                        claimed |= script_claimed;
                        placeholder_input |= locator;
                    }
                }
                i = flags_end;
            }
            'a' | 'i' | 'c' => {
                // Text on the same line
                // (`1a hunter`), after a
                // backslash newline (`1a\`
                // then the text), and over
                // backslash-continued lines.
                let mut pos = i;
                loop {
                    let line_end = script[pos..]
                        .find('\n')
                        .map_or(script.len(), |line_end| pos + line_end);
                    let raw = &script[pos..line_end];
                    let continued = raw.ends_with('\\') && line_end < script.len();
                    let (text, offset) = match raw.strip_prefix('\\') {
                        Some(stripped) => (stripped, 1),
                        None => (raw, 0),
                    };
                    let text = text.strip_suffix('\\').unwrap_or(text);
                    let lead = text.len() - text.trim_start().len();
                    let before = ranges.len();
                    mask_printed_literal(&text[lead..], at + pos + offset + lead, ranges);
                    claimed |= ranges.len() > before;
                    pos = line_end;
                    if !continued {
                        break;
                    }
                    pos = line_end + 1;
                }
                i = pos;
            }
            'e' => {
                // GNU sed `e` executes the rest
                // of the line as a shell command.
                let line_end = script[i..]
                    .find('\n')
                    .map_or(script.len(), |line_end| i + line_end);
                let command_text = script[i..line_end].trim_start();
                if !command_text.is_empty() {
                    let before = ranges.len();
                    stdin_producer_ranges(command_text, at + line_end - command_text.len(), ranges);
                    claimed |= ranges.len() > before;
                }
                i = line_end;
            }
            _ => {
                // Another command (`d`, `p`, `b
                // label`, `r file`): no printed
                // literal of its own.
                while i < script.len() && !matches!(bytes[i], b';' | b'\n') {
                    i += 1;
                }
            }
        }
    }
    (claimed, placeholder_input && !claimed)
}

/// A sed producer: the script's replacement
/// and text literals are what it prints. A
/// script file (`-f`) names where they live
/// and stays. Returns whether a literal was
/// claimed, and whether its input is only a
/// placeholder.
fn sed_producer_ranges(
    segment: &str,
    at: usize,
    rest: &str,
    base: usize,
    ranges: &mut Vec<SensitiveRange>,
) -> (bool, bool) {
    let args = shell_arg_spans(rest, base);
    let mut scripts: Vec<((usize, usize), usize)> = Vec::new();
    let mut saw_expression = false;
    let mut i = 0;
    while i < args.len() {
        let raw = arg_text(segment, at, args[i]);
        let arg = dequote_word(raw);
        if arg == "--" {
            i += 1;
            break;
        }
        if matches!(arg.as_str(), "-e" | "--expression") {
            if let Some(script) = args.get(i + 1) {
                scripts.push((*script, 0));
                saw_expression = true;
            }
            i += 2;
            continue;
        }
        if arg.starts_with("--expression=") {
            if let Some(eq) = raw.find('=') {
                scripts.push((args[i], eq + 1));
                saw_expression = true;
            }
            i += 1;
            continue;
        }
        if arg.starts_with("-e") && arg.len() > 2 && raw.starts_with("-e") {
            scripts.push((args[i], 2));
            saw_expression = true;
            i += 1;
            continue;
        }
        if matches!(arg.as_str(), "-f" | "--file") {
            i += 2;
            continue;
        }
        if arg.starts_with("--file=") || (arg.starts_with("-f") && arg.len() > 2) {
            i += 1;
            continue;
        }
        if arg.starts_with('-') && arg != "-" {
            i += usize::from(arg == "-l") + 1;
            continue;
        }
        break;
    }
    if !saw_expression && let Some(script) = args.get(i) {
        scripts.push((*script, 0));
    }
    let mut claimed = false;
    let mut placeholder_input = false;
    for (span, prefix) in scripts {
        let inner = arg_prefixed_range(segment, at, span, prefix);
        let (script_claimed, locator) =
            sed_script_ranges(&segment[inner.0 - at..inner.1 - at], inner.0, ranges);
        claimed |= script_claimed;
        placeholder_input |= locator;
    }
    (claimed, placeholder_input && !claimed)
}

/// A `tr` producer: SET2 spells what prints
/// when it is a word rather than an alphabet
/// (`tr abc… hunter2secret`); a delete or
/// squeeze prints its input, so nothing here
/// claims and the input literal masks.
/// Returns whether SET2 was claimed, so its
/// input is a placeholder.
fn tr_producer_ranges(
    segment: &str,
    at: usize,
    rest: &str,
    base: usize,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    let args = shell_arg_spans(rest, base);
    let mut sets: Vec<(usize, usize)> = Vec::new();
    let mut delete = false;
    let mut i = 0;
    while i < args.len() {
        let arg = dequote_word(arg_text(segment, at, args[i]));
        if arg == "--" {
            sets.extend(&args[i + 1..]);
            break;
        }
        if arg.starts_with('-') && arg.len() > 1 && sets.is_empty() {
            if arg == "--delete" || (!arg.starts_with("--") && arg[1..].contains('d')) {
                delete = true;
            }
            i += 1;
            continue;
        }
        sets.push(args[i]);
        i += 1;
    }
    if delete || sets.len() < 2 {
        return false;
    }
    let inner = arg_inner_range(segment, at, sets[1], 0);
    mask_transliteration_dst(&segment[inner.0 - at..inner.1 - at], inner.0, ranges)
}

/// Placeholder syntax in a format string
/// whose literal runs print (`stat -c`,
/// `git --format`, `tmux -F`, a container
/// inspect Go template, `curl -w`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum FormatStyle {
    Percent,
    Git,
    Tmux,
    GoTemplate,
    Curl,
    JsonPath,
    EnvSubst,
}

/// The length of the placeholder at the
/// start of `rest`, if one starts there.
/// The placeholder names where the printed
/// value lives and stays readable; the
/// literal runs between placeholders are
/// what the producer prints verbatim.
#[allow(
    clippy::too_many_lines,
    reason = "one placeholder table per format style"
)]
fn format_placeholder_len(rest: &str, style: FormatStyle) -> Option<usize> {
    match style {
        FormatStyle::GoTemplate => rest
            .strip_prefix("{{")
            .map(|tail| tail.find("}}").map_or(rest.len(), |close| close + 4)),
        FormatStyle::Tmux => {
            if let Some(tail) = rest.strip_prefix("#{") {
                Some(tail.find('}').map_or(rest.len(), |close| close + 3))
            } else if rest.starts_with('#')
                && rest[1..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '#')
            {
                Some(2)
            } else {
                None
            }
        }
        FormatStyle::Curl => rest
            .strip_prefix("%{")
            .map(|tail| tail.find('}').map_or(rest.len(), |close| close + 3)),
        // A jsonpath placeholder (`{.items}`,
        // `{'literal'}`): the field path names
        // where the value lives; a quoted
        // literal inside prints itself.
        FormatStyle::JsonPath => rest.strip_prefix('{').map(|tail| {
            let mut depth = 1usize;
            let mut quote: Option<u8> = None;
            for (at, c) in tail.char_indices() {
                match quote {
                    Some(q) => {
                        if c as u32 == u32::from(q) {
                            quote = None;
                        }
                    }
                    None => match c {
                        '\'' | '"' => quote = Some(c as u8),
                        '{' => depth += 1,
                        '}' => {
                            depth -= 1;
                            if depth == 0 {
                                return at + 2;
                            }
                        }
                        _ => {}
                    },
                }
            }
            rest.len()
        }),
        // An envsubst variable (`$HOME`,
        // `${HOME}`) names where the value
        // lives; the literal runs around it
        // print as-is.
        FormatStyle::EnvSubst => {
            let tail = rest.strip_prefix('$')?;
            if let Some(inner) = tail.strip_prefix('{') {
                return Some(inner.find('}').map_or(rest.len(), |close| close + 3));
            }
            let len = tail
                .char_indices()
                .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_'))
                .map_or(tail.len(), |(at, _)| at);
            (len > 0).then_some(1 + len)
        }
        FormatStyle::Percent | FormatStyle::Git => {
            // An escape in a printf-style
            // format (`\n`) is syntax, not
            // part of the literal beside it.
            if style == FormatStyle::Percent
                && rest.starts_with('\\')
                && rest[1..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphabetic() || c == '\\')
            {
                return Some(2);
            }
            let tail = rest.strip_prefix('%')?;
            if style == FormatStyle::Percent {
                let mut i = 0;
                while tail[i..]
                    .chars()
                    .next()
                    .is_some_and(|c| matches!(c, '#' | '0' | '-' | '+' | ' ' | '\''))
                {
                    i += 1;
                }
                while tail[i..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_digit() || c == '.')
                {
                    i += 1;
                }
                return match tail[i..].chars().next() {
                    Some(c) if c.is_ascii_alphabetic() || c == '%' => Some(1 + i + c.len_utf8()),
                    _ if i == 0 && tail.is_empty() => Some(1),
                    _ => None,
                };
            }
            // Git placeholders: `%(atom)`,
            // `%Cred`/`%C(auto)`, `%x20`,
            // `%w(80)`, `%<(20)`, two-letter
            // codes (`%an`, `%ae`), modifiers
            // (`%+d`), and one-letter codes.
            if let Some(atom) = tail.strip_prefix('(') {
                return Some(atom.find(')').map_or(rest.len(), |close| close + 3));
            }
            if let Some(color) = tail.strip_prefix('C') {
                if let Some(atom) = color.strip_prefix('(') {
                    return Some(atom.find(')').map_or(rest.len(), |close| close + 4));
                }
                let word = color
                    .char_indices()
                    .find(|(_, c)| !c.is_ascii_lowercase())
                    .map_or(color.len(), |(at, _)| at);
                return Some(2 + word);
            }
            if let Some(hex) = tail.strip_prefix('x')
                && hex.len() >= 2
                && hex[..2].chars().all(|c| c.is_ascii_hexdigit())
            {
                return Some(4);
            }
            if tail.starts_with(['<', '>']) {
                return Some(tail.find(')').map_or(rest.len(), |close| close + 2));
            }
            if let Some(wrap) = tail.strip_prefix('w')
                && wrap.starts_with('(')
            {
                return Some(wrap.find(')').map_or(rest.len(), |close| close + 3));
            }
            let two = tail.get(..2).unwrap_or("");
            if matches!(
                two,
                "an" | "aN"
                    | "ae"
                    | "aE"
                    | "ad"
                    | "aD"
                    | "ar"
                    | "at"
                    | "ai"
                    | "aI"
                    | "as"
                    | "cn"
                    | "cN"
                    | "ce"
                    | "cE"
                    | "cd"
                    | "cD"
                    | "cr"
                    | "ct"
                    | "ci"
                    | "cI"
                    | "cs"
                    | "gs"
                    | "gd"
                    | "gD"
                    | "gn"
                    | "ge"
                    | "GG"
            ) {
                return Some(3);
            }
            let mut i = 0;
            while tail[i..]
                .chars()
                .next()
                .is_some_and(|c| matches!(c, '+' | '-' | ' '))
            {
                i += 1;
            }
            match tail[i..].chars().next() {
                Some(c) if c.is_ascii_alphabetic() || c == '%' => Some(1 + i + c.len_utf8()),
                _ => None,
            }
        }
    }
}

/// Mask a format string's literal runs
/// (`stat -c '%s hunter'`, `git
/// --format='%H hunter'`): a run spelling
/// a word prints into the consumer, while
/// placeholders and a non-secret label
/// stay.
fn mask_format_literal_runs(
    format: &str,
    at: usize,
    style: FormatStyle,
    ranges: &mut Vec<SensitiveRange>,
) {
    fn flush(
        format: &str,
        at: usize,
        run_start: &mut Option<usize>,
        end: usize,
        ranges: &mut Vec<SensitiveRange>,
    ) {
        if let Some(start) = run_start.take()
            && format[start..end]
                .chars()
                .filter(char::is_ascii_alphanumeric)
                .count()
                >= 3
        {
            mask_printed_literal(&format[start..end], at + start, ranges);
        }
    }
    let mut run_start: Option<usize> = None;
    let mut i = 0;
    while i < format.len() {
        let rest = &format[i..];
        if let Some(len) = format_placeholder_len(rest, style) {
            flush(format, at, &mut run_start, i, ranges);
            if matches!(style, FormatStyle::GoTemplate | FormatStyle::JsonPath) {
                // A string literal inside the
                // template prints too
                // (`{{printf "hunter"}}`,
                // `{'hunter'}`); field names
                // name where it lives.
                let inner = &rest[..len.min(rest.len())];
                let mut j = 0;
                while j < inner.len() {
                    if let Some((start, end, after)) = code_string_at(inner, j) {
                        mask_printed_literal(&inner[start..end], at + i + start, ranges);
                        j = after.max(j + 1);
                        continue;
                    }
                    j += inner[j..].chars().next().map_or(1, char::len_utf8);
                }
            }
            i += len.max(1);
            continue;
        }
        if run_start.is_none() {
            run_start = Some(i);
        }
        i += rest.chars().next().map_or(1, char::len_utf8);
    }
    flush(format, at, &mut run_start, format.len(), ranges);
}

/// Mask one format argument after a
/// `prefix` (`--format=`, `-c`): a
/// variable format is a locator, its
/// default literal prints.
fn mask_format_arg(
    segment: &str,
    at: usize,
    span: (usize, usize),
    prefix: usize,
    style: FormatStyle,
    ranges: &mut Vec<SensitiveRange>,
) {
    let inner = arg_prefixed_range(segment, at, span, prefix);
    let text = &segment[inner.0 - at..inner.1 - at];
    if text.starts_with('$') {
        shell_expansion_ranges(text, inner.0, ranges);
        return;
    }
    // `curl -w @file` reads the format
    // from a file; the name stays.
    if style == FormatStyle::Curl && text.starts_with('@') {
        return;
    }
    mask_format_literal_runs(text, inner.0, style, ranges);
}

/// Whether `word` is a short-flag cluster
/// ending in `flag`, so the value is the
/// next argument (`psql -Atc '…'`, `curl
/// -sw '…'`).
fn flag_cluster_value(word: &str, flag: &str) -> bool {
    flag.len() == 2
        && word.len() > 2
        && word.starts_with('-')
        && !word.starts_with("--")
        && word.ends_with(&flag[1..])
        && !word[1..].starts_with(&flag[1..])
        && word[1..].chars().all(|c| c.is_ascii_alphabetic())
}

/// Mask the format values of `flags` in a
/// producer's arguments, spaced
/// (`-c format`), attached (`-cformat`),
/// clustered (`-sw format`), and assigned
/// (`--format=format`).
fn format_flag_ranges(
    segment: &str,
    at: usize,
    args: &[(usize, usize)],
    words: &[String],
    flags: &[&str],
    style: FormatStyle,
    ranges: &mut Vec<SensitiveRange>,
) {
    for (index, word) in words.iter().enumerate() {
        for flag in flags {
            if word == flag || flag_cluster_value(word, flag) {
                if let Some(span) = args.get(index + 1) {
                    mask_format_arg(segment, at, *span, 0, style, ranges);
                }
            } else if let Some(value) = word.strip_prefix(flag).and_then(|tail| {
                tail.strip_prefix('=')
                    .or_else(|| (!flag.starts_with("--") && !tail.is_empty()).then_some(tail))
            }) {
                let prefix = word.len() - value.len();
                mask_format_arg(segment, at, args[index], prefix, style, ranges);
            }
        }
    }
}

/// Scan the code values of `flags` in a
/// producer's arguments (`dc -e '…'`,
/// `psql -c '…'`), spaced, attached, and
/// assigned spellings alike.
fn code_flag_ranges(
    segment: &str,
    at: usize,
    args: &[(usize, usize)],
    words: &[String],
    flags: &[&str],
    scan: fn(&str, usize, &mut Vec<SensitiveRange>),
    ranges: &mut Vec<SensitiveRange>,
) {
    for (index, word) in words.iter().enumerate() {
        for flag in flags {
            if word == flag || flag_cluster_value(word, flag) {
                if let Some(span) = args.get(index + 1) {
                    let inner = arg_inner_range(segment, at, *span, 0);
                    scan(&segment[inner.0 - at..inner.1 - at], inner.0, ranges);
                }
            } else if let Some(value) = word.strip_prefix(flag).and_then(|tail| {
                tail.strip_prefix('=')
                    .or_else(|| (!flag.starts_with("--") && !tail.is_empty()).then_some(tail))
            }) {
                let prefix = word.len() - value.len();
                let inner = arg_prefixed_range(segment, at, args[index], prefix);
                scan(&segment[inner.0 - at..inner.1 - at], inner.0, ranges);
            }
        }
    }
}

/// Mask the literal values of `flags` in a
/// producer's arguments (`seq -s hunter`,
/// `xmlstarlet sel -o hunter`), spaced,
/// attached, clustered, and assigned
/// spellings alike. A variable value is a
/// locator and stays.
fn literal_flag_ranges(
    segment: &str,
    at: usize,
    args: &[(usize, usize)],
    words: &[String],
    flags: &[&str],
    ranges: &mut Vec<SensitiveRange>,
) {
    for (index, word) in words.iter().enumerate() {
        for flag in flags {
            if word == flag || flag_cluster_value(word, flag) {
                if let Some(span) = args.get(index + 1) {
                    let inner = arg_inner_range(segment, at, *span, 0);
                    let text = &segment[inner.0 - at..inner.1 - at];
                    // A punctuation separator
                    // (`seq -s,`) is syntax.
                    if text.chars().filter(char::is_ascii_alphanumeric).count() >= 3 {
                        mask_printed_literal(text, inner.0, ranges);
                    }
                }
            } else if let Some(value) = word.strip_prefix(flag).and_then(|tail| {
                tail.strip_prefix('=')
                    .or_else(|| (!flag.starts_with("--") && !tail.is_empty()).then_some(tail))
            }) {
                let prefix = word.len() - value.len();
                let inner = arg_prefixed_range(segment, at, args[index], prefix);
                let text = &segment[inner.0 - at..inner.1 - at];
                if text.chars().filter(char::is_ascii_alphanumeric).count() >= 3 {
                    mask_printed_literal(text, inner.0, ranges);
                }
            }
        }
    }
}

/// The inner range of a prefixed argument
/// (`--inject=x=…`, `-p:x=…`) whether the
/// whole argument or only its value is
/// shell-quoted (`'--inject=x=…'` and
/// `--inject='x=…'` name the same value).
fn arg_prefixed_range(
    segment: &str,
    at: usize,
    span: (usize, usize),
    prefix: usize,
) -> (usize, usize) {
    let raw = &segment[span.0 - at..span.1 - at];
    let quoted =
        raw.starts_with(['"', '\'']) || (raw.starts_with('$') && raw[1..].starts_with(['"', '\'']));
    if quoted {
        let inner = arg_inner_range(segment, at, span, 0);
        ((inner.0 + prefix).min(inner.1), inner.1)
    } else {
        arg_inner_range(segment, at, span, prefix)
    }
}

/// Mask one conditional-define value: the
/// literal a template, macro, or stylesheet
/// prints when it references the name. A
/// variable or substitution value is a
/// locator naming where the secret lives
/// and stays, as does a non-secret label;
/// surrounding quotes are syntax. Returns
/// whether a literal was claimed.
fn mask_define_value(text: &str, at: usize, ranges: &mut Vec<SensitiveRange>) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() || ["$(", "<(", "`"].iter().any(|p| trimmed.starts_with(p)) {
        return false;
    }
    let mut value = trimmed;
    let mut value_at = at + (text.len() - text.trim_start().len());
    // An m4-quoted value (`-Dx=\`…\'`) and a
    // shell- or string-quoted one
    // (`-Dx='"…"'`) print the inside.
    if value.len() > 3 && value.starts_with("\\`") && value.ends_with('\'') {
        value = &value[2..value.len() - 1];
        value_at += 2;
    }
    while value.len() >= 2
        && ((value.starts_with('\'') && value.ends_with('\''))
            || (value.starts_with('"') && value.ends_with('"')))
    {
        value = &value[1..value.len() - 1];
        value_at += 1;
    }
    if value.is_empty() || ["$(", "<(", "`"].iter().any(|p| value.starts_with(p)) {
        return false;
    }
    let before = ranges.len();
    mask_printed_literal(value, value_at, ranges);
    ranges.len() > before
}

/// Mask the value of a `name=value` define
/// assignment; the name (a macro, key path,
/// or parameter) stays readable. A define
/// with no value (`-DDEBUG`) claims nothing.
fn mask_define_text(text: &str, at: usize, ranges: &mut Vec<SensitiveRange>) -> bool {
    let Some(eq) = text.find('=') else {
        return false;
    };
    let name = &text[..eq];
    if name.is_empty()
        || name
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '`'))
    {
        return false;
    }
    mask_define_value(&text[eq + 1..], at + eq + 1, ranges)
}

/// Mask a define assignment argument after
/// `prefix` (`-D`, `--define=`, `-Wp,-D`).
fn mask_define_assign(
    segment: &str,
    at: usize,
    span: (usize, usize),
    prefix: usize,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    let inner = arg_prefixed_range(segment, at, span, prefix);
    mask_define_text(&segment[inner.0 - at..inner.1 - at], inner.0, ranges)
}

/// Mask a supplied-variable assignment
/// whose separator is not only `=`
/// (pandoc `-V name:value`): the name
/// stays, the literal value masks.
fn mask_supplied_text(
    text: &str,
    at: usize,
    separators: &[char],
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    let Some((sep, _)) = text.char_indices().find(|(_, c)| separators.contains(c)) else {
        return false;
    };
    let name = &text[..sep];
    if name.is_empty()
        || name
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '`'))
    {
        return false;
    }
    mask_define_value(&text[sep + 1..], at + sep + 1, ranges)
}

/// The value span of a supplied-variable
/// flag at `index`: a separate argument
/// (`-e x=…`, `--ext-str x=…`), an `=`
/// spelling (`--extra-vars=x=…`), or a
/// glued short flag (`-ex=…`). A longer
/// flag sharing the prefix
/// (`--data-value-file`) is a different
/// flag and does not match.
fn supplied_flag_span(
    words: &[String],
    args: &[(usize, usize)],
    index: usize,
    flags: &[&str],
) -> Option<((usize, usize), usize)> {
    let word = &words[index];
    for flag in flags {
        if word == flag {
            return args.get(index + 1).map(|span| (*span, 0));
        }
        if word.starts_with(flag) && word[flag.len()..].starts_with('=') {
            return Some((args[index], flag.len() + 1));
        }
        if flag.len() == 2 && word.starts_with(flag) && word.len() > 2 {
            return Some((args[index], 2));
        }
    }
    None
}

/// Mask an ansible `--extra-vars` value:
/// `name=value` assignments (several,
/// space-separated), a JSON object whose
/// string values print when a task
/// references the name, or a YAML
/// `name: value`. An `@file` names where
/// the values live, and a `{{ … }}`
/// templated value is a locator; both
/// stay, as do the names and JSON keys.
fn mask_extra_vars_text(text: &str, at: usize, ranges: &mut Vec<SensitiveRange>) -> bool {
    let trimmed = text.trim_start();
    let at = at + (text.len() - trimmed.len());
    if trimmed.starts_with('@') {
        return false;
    }
    if trimmed.starts_with('{') {
        // JSON: a string after `:` is a
        // value; a string after `{` or `,`
        // is a key and stays.
        let bytes = trimmed.as_bytes();
        let mut claimed = false;
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] != b'"' {
                i += 1;
                continue;
            }
            let mut j = i + 1;
            while j < bytes.len() && bytes[j] != b'"' {
                if bytes[j] == b'\\' {
                    j += 1;
                }
                j += 1;
            }
            let before = trimmed[..i].trim_end();
            let content = &trimmed[i + 1..j.min(trimmed.len())];
            if before.ends_with(':') && !content.trim_start().starts_with("{{") {
                claimed |= mask_define_value(content, at + i + 1, ranges);
            }
            i = (j + 1).min(trimmed.len());
        }
        return claimed;
    }
    if !trimmed.contains('=')
        && let Some(colon) = trimmed.find(": ")
        && !trimmed[..colon].contains(char::is_whitespace)
    {
        // A YAML `name: value` spelling.
        let value = &trimmed[colon + 2..];
        if value.trim().trim_matches(['"', '\'']).starts_with("{{") {
            return false;
        }
        return mask_define_value(value, at + colon + 2, ranges);
    }
    // Space-separated assignments; a
    // quoted value may carry spaces.
    let bytes = trimmed.as_bytes();
    let mut claimed = false;
    let mut start = 0;
    let mut quote: Option<u8> = None;
    let mut i = 0;
    while i <= bytes.len() {
        if i == bytes.len() || (quote.is_none() && bytes[i].is_ascii_whitespace()) {
            let part = &trimmed[start..i];
            if !part.is_empty() {
                let value = part
                    .split_once('=')
                    .map(|(_, value)| value.trim().trim_matches(['"', '\'']));
                if !value.is_some_and(|value| value.starts_with("{{")) {
                    claimed |= mask_define_text(part, at + start, ranges);
                }
            }
            start = i + 1;
        } else {
            match quote {
                Some(q) if bytes[i] == q => quote = None,
                None if matches!(bytes[i], b'"' | b'\'') => quote = Some(bytes[i]),
                _ => {}
            }
        }
        i += 1;
    }
    claimed
}

/// Mask an ansible debug module's
/// `--args` value: a literal `msg=…`
/// prints as-is, so it masks, while a
/// `var=…` name, a `{{ … }}` template,
/// and a variable locator name where
/// the secret lives and stay. Literal
/// runs beside a template print too.
fn mask_ansible_debug_text(text: &str, at: usize, ranges: &mut Vec<SensitiveRange>) -> bool {
    let Some(value_start) = text.match_indices("msg=").find_map(|(index, _)| {
        (index == 0 || text[..index].ends_with(char::is_whitespace)).then_some(index + 4)
    }) else {
        return false;
    };
    let rest = &text[value_start..];
    let (value, value_at) = if let Some(quote @ ('"' | '\'')) = rest.chars().next() {
        let inner = &rest[quote.len_utf8()..];
        let end = inner.find(quote).unwrap_or(inner.len());
        (&inner[..end], at + value_start + quote.len_utf8())
    } else {
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        (&rest[..end], at + value_start)
    };
    if !value.contains("{{") && !value.contains("{%") && !value.contains("{#") {
        return mask_define_value(value, value_at, ranges);
    }
    // A templated message prints its
    // literal runs beside the template;
    // a short label (`pw: {{x}}`) stays.
    let before = ranges.len();
    let mut start = 0;
    while start < value.len() {
        let open = ["{{", "{%", "{#"]
            .iter()
            .filter_map(|marker| {
                value[start..]
                    .find(marker)
                    .map(|found| (start + found, *marker))
            })
            .min_by_key(|(found, _)| *found);
        let Some((open_at, marker)) = open else {
            break;
        };
        let run = &value[start..open_at];
        if run.chars().filter(char::is_ascii_alphanumeric).count() >= 3 {
            mask_printed_literal(run, value_at + start, ranges);
        }
        let close = match marker {
            "{{" => "}}",
            "{%" => "%}",
            _ => "#}",
        };
        start = value[open_at + 2..]
            .find(close)
            .map_or(value.len(), |found| open_at + 2 + found + close.len());
    }
    let run = &value[start..];
    if run.chars().filter(char::is_ascii_alphanumeric).count() >= 3 {
        mask_printed_literal(run, value_at + start, ranges);
    }
    ranges.len() > before
}

/// Mask the string literals of a jsonnet
/// `-e` expression: the evaluated value
/// prints, so a literal (a field name
/// included) is the secret. An
/// `import`/`importstr` path and a
/// `std.extVar("name")` name name where
/// the value lives and stay, as does a
/// bare identifier.
fn mask_jsonnet_expr_text(text: &str, at: usize, ranges: &mut Vec<SensitiveRange>) -> bool {
    let bytes = text.as_bytes();
    let before = ranges.len();
    let mut i = 0;
    while i < bytes.len() {
        // A comment prints nothing.
        if text[i..].starts_with("//") || bytes[i] == b'#' {
            i = text[i..].find('\n').map_or(text.len(), |found| i + found);
            continue;
        }
        if text[i..].starts_with("/*") {
            i = text[i + 2..]
                .find("*/")
                .map_or(text.len(), |found| i + 2 + found + 2);
            continue;
        }
        // A verbatim string (`@"…"`) and a
        // shell-escaped quote (`\"…\"` inside
        // a double-quoted argument) delimit
        // the same literal.
        let verbatim = bytes[i] == b'@'
            && bytes
                .get(i + 1)
                .is_some_and(|next| matches!(next, b'"' | b'\''));
        let escaped = bytes[i] == b'\\'
            && bytes
                .get(i + 1)
                .is_some_and(|next| matches!(next, b'"' | b'\''));
        let quote_at = if verbatim || escaped { i + 1 } else { i };
        if !matches!(bytes.get(quote_at), Some(b'"' | b'\'')) {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
            continue;
        }
        let quote = bytes[quote_at];
        let content_start = quote_at + 1;
        let mut j = content_start;
        while j < bytes.len() {
            if verbatim && bytes[j] == quote && bytes.get(j + 1) == Some(&quote) {
                j += 2;
            } else if !verbatim && bytes[j] == b'\\' {
                // An escaped delimiter closes a
                // shell-escaped literal; any
                // other escape is content.
                if escaped && bytes.get(j + 1) == Some(&quote) {
                    break;
                }
                j += 2;
            } else if bytes[j] == quote {
                break;
            } else {
                j += 1;
            }
        }
        let content_end = j.min(text.len());
        // The word before the literal: an
        // import path or an ext-var name
        // is a locator.
        let preceding = text[..i].trim_end().trim_end_matches('(').trim_end();
        let word_start = preceding
            .rfind(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .map_or(0, |found| found + 1);
        if !matches!(
            &preceding[word_start..],
            "import" | "importstr" | "importbin" | "extVar"
        ) {
            mask_printed_literal(
                &text[content_start..content_end],
                at + content_start,
                ranges,
            );
        }
        i = if escaped && bytes.get(j) == Some(&b'\\') {
            j + 2
        } else {
            (j + 1).min(text.len())
        };
    }
    ranges.len() > before
}

/// The interpolation spans (markers
/// included) in a string literal's
/// content: cue `\(…)`, dhall `${…}`, a
/// raw cue `\##(…)`. An escaped marker
/// (dhall multiline `''${`) is literal
/// text, not an interpolation.
fn interpolation_spans(
    content: &str,
    open: &str,
    close: char,
    escape: Option<&str>,
) -> Vec<(usize, usize)> {
    let open_char = open.chars().last().unwrap_or(close);
    let mut spans = Vec::new();
    let mut i = 0;
    while i < content.len() {
        if let Some(escape) = escape
            && content[i..].starts_with(escape)
            && content[i + escape.len()..].starts_with(open)
        {
            i += escape.len() + open.len();
            continue;
        }
        if content[i..].starts_with(open) {
            let mut depth = 1usize;
            let mut j = i + open.len();
            while j < content.len() && depth > 0 {
                let c = content[j..].chars().next().unwrap_or(' ');
                if c == open_char {
                    depth += 1;
                } else if c == close {
                    depth -= 1;
                }
                j += c.len_utf8();
            }
            spans.push((i, j));
            i = j;
            continue;
        }
        i += content[i..].chars().next().map_or(1, char::len_utf8);
    }
    spans
}

/// Mask a string literal's content: whole
/// when it prints as-is, or its literal
/// runs beside an interpolation (a short
/// label like `pw: \(x)` stays), with the
/// interpolated expression scanned for
/// literals of its own.
fn mask_config_literal(
    content: &str,
    at: usize,
    open: &str,
    close: char,
    escape: Option<&str>,
    dhall: bool,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    let spans = interpolation_spans(content, open, close, escape);
    if spans.is_empty() {
        let before = ranges.len();
        mask_printed_literal(content, at, ranges);
        return ranges.len() > before;
    }
    let before = ranges.len();
    let mut start = 0;
    for (span_start, span_end) in &spans {
        let run = &content[start..*span_start];
        if run.chars().filter(char::is_ascii_alphanumeric).count() >= 3 {
            mask_printed_literal(run, at + start, ranges);
        }
        let inner = &content[span_start + open.len()..span_end.saturating_sub(1)];
        mask_config_expr_text(inner, at + span_start + open.len(), ranges, dhall);
        start = *span_end;
    }
    let run = &content[start..];
    if run.chars().filter(char::is_ascii_alphanumeric).count() >= 3 {
        mask_printed_literal(run, at + start, ranges);
    }
    ranges.len() > before
}

/// Mask the string literals of a cue or
/// dhall expression: the evaluated value
/// prints, so a literal (a field name
/// included) is the secret. An import
/// path, an `env:`/file locator, and a
/// bare identifier name where the value
/// lives and stay, as does a comment.
#[allow(
    clippy::too_many_lines,
    reason = "single producer claim, splitting scatters it"
)]
fn mask_config_expr_text(
    text: &str,
    at: usize,
    ranges: &mut Vec<SensitiveRange>,
    dhall: bool,
) -> bool {
    let bytes = text.as_bytes();
    let before = ranges.len();
    let mut i = 0;
    while i < bytes.len() {
        // A comment prints nothing.
        if (!dhall && text[i..].starts_with("//")) || (dhall && text[i..].starts_with("--")) {
            i = text[i..].find('\n').map_or(text.len(), |found| i + found);
            continue;
        }
        if dhall && text[i..].starts_with("{-") {
            i = text[i + 2..]
                .find("-}")
                .map_or(text.len(), |found| i + 2 + found + 2);
            continue;
        }
        // A dhall multiline text literal
        // (`''…''`, with `'''` and `''${`
        // escapes) prints its content.
        if dhall && text[i..].starts_with("''") {
            let mut j = i + 2;
            let mut close = text.len();
            while j < text.len() {
                if text[j..].starts_with("''${") {
                    j += 4;
                } else if text[j..].starts_with("'''") {
                    j += 3;
                } else if text[j..].starts_with("''") {
                    close = j;
                    break;
                } else {
                    j += text[j..].chars().next().map_or(1, char::len_utf8);
                }
            }
            mask_config_literal(
                &text[i + 2..close],
                at + i + 2,
                "${",
                '}',
                Some("''"),
                dhall,
                ranges,
            );
            i = (close + 2).min(text.len());
            continue;
        }
        // A raw cue string (`#"…"#`) prints
        // its content; its interpolation
        // marker carries the same hashes.
        if !dhall && bytes[i] == b'#' {
            let hashes = text[i..].chars().take_while(|c| *c == '#').count();
            let quote_at = i + hashes;
            if matches!(bytes.get(quote_at), Some(b'"' | b'\'')) {
                let quote = bytes[quote_at] as char;
                let closing = format!("{quote}{}", "#".repeat(hashes));
                let content_start = quote_at + 1;
                let close = text[content_start..]
                    .find(&closing)
                    .map_or(text.len(), |found| content_start + found);
                let open = format!("\\{}\\(", "#".repeat(hashes));
                mask_config_literal(
                    &text[content_start..close],
                    at + content_start,
                    &open,
                    ')',
                    None,
                    dhall,
                    ranges,
                );
                i = (close + closing.len()).min(text.len());
                continue;
            }
        }
        // A shell-escaped quote (`\"…\"`
        // inside a double-quoted argument)
        // delimits the same literal.
        let escaped = bytes[i] == b'\\'
            && bytes
                .get(i + 1)
                .is_some_and(|next| matches!(next, b'"' | b'\''));
        let quote_at = if escaped { i + 1 } else { i };
        let Some(&quote) = bytes.get(quote_at) else {
            break;
        };
        if quote != b'"' && (dhall || quote != b'\'') {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
            continue;
        }
        // A cue multiline string is
        // triple-quoted.
        let triple = !dhall
            && bytes.get(quote_at + 1) == Some(&quote)
            && bytes.get(quote_at + 2) == Some(&quote);
        let content_start = quote_at + if triple { 3 } else { 1 };
        let open = if dhall { "${" } else { "\\(" };
        let close_char = if dhall { '}' } else { ')' };
        let mut j = content_start;
        let mut content_end = text.len();
        while j < text.len() {
            if text[j..].starts_with(open) {
                // An interpolated expression
                // may hold a quote of its own;
                // it does not close the literal.
                let spans = interpolation_spans(&text[j..], open, close_char, None);
                j += spans.first().map_or(text.len() - j, |span| span.1);
            } else if triple
                && bytes[j] == quote
                && bytes.get(j + 1) == Some(&quote)
                && bytes.get(j + 2) == Some(&quote)
            {
                content_end = j;
                j += 3;
                break;
            } else if !triple && escaped && bytes[j] == b'\\' && bytes.get(j + 1) == Some(&quote) {
                content_end = j;
                j += 2;
                break;
            } else if !triple && bytes[j] == b'\\' {
                j += 2;
            } else if !triple && bytes[j] == quote {
                content_end = j;
                j += 1;
                break;
            } else {
                j += text[j..].chars().next().map_or(1, char::len_utf8);
            }
        }
        // The word before the literal: a cue
        // import path is a locator.
        let preceding = text[..i].trim_end();
        let word_start = preceding
            .rfind(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .map_or(0, |found| found + 1);
        if dhall || &preceding[word_start..] != "import" {
            mask_config_literal(
                &text[content_start..content_end],
                at + content_start,
                open,
                close_char,
                None,
                dhall,
                ranges,
            );
        }
        i = j.max(i + 1);
    }
    ranges.len() > before
}

/// Mask a GNU make `--eval` snippet: an
/// `$(info …)`/`$(warning …)`/`$(error …)`
/// prints its literal runs, and an
/// assignment value prints when a recipe
/// references the name. An `include`
/// path and a substitution locator stay.
fn mask_make_eval_text(text: &str, at: usize, ranges: &mut Vec<SensitiveRange>) -> bool {
    let before = ranges.len();
    for marker in ["$(info ", "$(warning ", "$(error ", "$(info\t"] {
        let mut search = 0;
        while let Some(found) = text[search..].find(marker) {
            let start = search + found + marker.len();
            let spans = interpolation_spans(&text[search + found..], "$(", ')', None);
            let end = spans
                .first()
                .map_or(text.len(), |span| search + found + span.1 - 1);
            mask_config_literal(
                &text[start..end],
                at + start,
                "$(",
                ')',
                None,
                false,
                ranges,
            );
            search = end.max(start);
        }
    }
    if ranges.len() > before {
        return true;
    }
    for operator in [":=", "+=", "?=", "="] {
        if let Some(found) = text.find(operator) {
            let name = text[..found].trim();
            if !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
            {
                return mask_define_value(
                    &text[found + operator.len()..],
                    at + found + operator.len(),
                    ranges,
                );
            }
        }
    }
    false
}

/// Whether the producer writes its output
/// to a file (`-o file`, `--output=file`)
/// instead of the consumer; `-o -` still
/// prints.
fn output_to_file(words: &[String]) -> bool {
    words.iter().enumerate().any(|(index, word)| {
        if matches!(word.as_str(), "-o" | "--output") {
            words.get(index + 1).is_some_and(|value| value != "-")
        } else if let Some(value) = word.strip_prefix("--output=") {
            value != "-"
        } else {
            word.starts_with("-o") && word.len() > 2 && word != "-o-"
        }
    })
}

/// A dc program: a bracket string pushed
/// and printed (`[hunter]p`, `n`, `P`, the
/// stack print `f`) is the secret, and a
/// macro executed with `x` prints what it
/// prints. A string only stored in a
/// register (`[hunter]sX`) stays.
fn scan_dc_code(code: &str, at: usize, ranges: &mut Vec<SensitiveRange>) {
    let mut i = 0;
    while i < code.len() {
        if code.as_bytes()[i] != b'[' {
            i += code[i..].chars().next().map_or(1, char::len_utf8);
            continue;
        }
        let mut depth = 1usize;
        let mut j = i + 1;
        while j < code.len() && depth > 0 {
            match code.as_bytes()[j] {
                b'[' => depth += 1,
                b']' => depth -= 1,
                _ => {}
            }
            j += 1;
        }
        let content_end = if depth == 0 { j - 1 } else { code.len() };
        let content = &code[i + 1..content_end];
        let command = code[j..].trim_start().chars().next();
        match command {
            Some('p' | 'n' | 'P' | 'f') => {
                mask_printed_literal(content, at + i + 1, ranges);
            }
            Some('x') => scan_dc_code(content, at + i + 1, ranges),
            _ => {}
        }
        i = j.max(i + 1);
    }
}

/// A bc program: a string statement and a
/// `print` string print themselves
/// (`"hunter"`, `print "hunter"`). A
/// string only assigned stays.
fn scan_bc_code(code: &str, at: usize, ranges: &mut Vec<SensitiveRange>) {
    let mut i = 0;
    while i < code.len() {
        if code.as_bytes()[i] == b'"' {
            let end = code[i + 1..]
                .find('"')
                .map_or(code.len(), |close| i + 1 + close);
            let before = code[..i].trim_end();
            let statement = before.is_empty()
                || before.ends_with([';', '{', '}', '\n'])
                || before
                    .rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                    .next()
                    .is_some_and(|word| word == "print");
            if statement {
                mask_printed_literal(&code[i + 1..end], at + i + 1, ranges);
            }
            i = (end + 1).min(code.len());
            continue;
        }
        i += code[i..].chars().next().map_or(1, char::len_utf8);
    }
}

/// SQL producer code: a string literal in
/// a select list, a `VALUES` row, or a
/// `PRINT` is what the client prints
/// (`select 'hunter'`), as are character
/// codes there (`select char(104,117)`)
/// and the shell-ish print commands
/// (sqlite `.print`, psql `\echo`). A
/// selected column and a compared pattern
/// (`where x = 'hunter'`) stay.
#[allow(
    clippy::too_many_lines,
    reason = "single producer claim, splitting scatters it"
)]
fn scan_sql_code(code: &str, at: usize, ranges: &mut Vec<SensitiveRange>) {
    // `.print …` / `\echo …` lines print
    // their arguments verbatim.
    let mut offset = 0;
    for line in code.split('\n') {
        let line_at = offset;
        offset += line.len() + 1;
        let trimmed = line.trim_start();
        let lead = line.len() - trimmed.len();
        for command in [".print", "\\echo"] {
            if let Some(rest) = trimmed.strip_prefix(command)
                && rest.starts_with([' ', '\t'])
            {
                mask_printed_literal(rest, at + line_at + lead + command.len(), ranges);
            }
        }
    }
    let mut in_select = false;
    let mut in_values = false;
    let mut in_print = false;
    let mut case_when = false;
    let mut i = 0;
    while i < code.len() {
        let rest = &code[i..];
        if rest.starts_with("--") {
            i = rest.find('\n').map_or(code.len(), |end| i + end);
            continue;
        }
        if let Some(tail) = rest.strip_prefix("/*") {
            i = tail.find("*/").map_or(code.len(), |end| i + 2 + end + 2);
            continue;
        }
        let c = rest.chars().next().unwrap_or(' ');
        if c == ';' {
            in_select = false;
            in_values = false;
            in_print = false;
            case_when = false;
            i += 1;
            continue;
        }
        if c == '\'' || c == '"' {
            // A quoted literal; a doubled
            // quote inside is an escape.
            let mut j = i + 1;
            while j < code.len() {
                if code.as_bytes()[j] == c as u8 {
                    if code.as_bytes().get(j + 1) == Some(&(c as u8)) {
                        j += 2;
                        continue;
                    }
                    break;
                }
                j += code[j..].chars().next().map_or(1, char::len_utf8);
            }
            let content = &code[i + 1..j.min(code.len())];
            // A quoted variable reference
            // (`select :'pw'`) names where
            // the secret lives.
            let printed = ((in_select && !case_when) || in_values || in_print)
                && !content.trim_start().starts_with(':')
                && !code[..i].trim_end().ends_with(':');
            // A double-quoted name is usually
            // a column; only a word-length
            // one is a string literal in
            // sqlite's fallback spelling.
            if printed
                && (c == '\'' || content.chars().filter(char::is_ascii_alphanumeric).count() >= 4)
            {
                mask_printed_literal(content, at + i + 1, ranges);
            }
            i = (j + 1).min(code.len());
            continue;
        }
        if c == '$'
            && let Some(tag_end) = rest[1..].find('$')
            && rest[1..=tag_end]
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        {
            // A dollar-quoted literal
            // (`select $$hunter$$`).
            let tag = &rest[..tag_end + 2];
            let content_start = i + tag.len();
            let close = code[content_start..]
                .find(tag)
                .map_or(code.len(), |end| content_start + end);
            if (in_select && !case_when) || in_values || in_print {
                mask_printed_literal(&code[content_start..close], at + content_start, ranges);
            }
            i = (close + tag.len()).min(code.len());
            continue;
        }
        if c.is_ascii_alphabetic() || c == '_' {
            let len = rest
                .char_indices()
                .find(|(_, ch)| !(ch.is_ascii_alphanumeric() || *ch == '_'))
                .map_or(rest.len(), |(at, _)| at);
            let word = rest[..len].to_ascii_uppercase();
            match word.as_str() {
                "SELECT" => {
                    in_select = true;
                    case_when = false;
                }
                "FROM" | "WHERE" | "GROUP" | "ORDER" | "HAVING" | "LIMIT" | "OFFSET" | "JOIN"
                | "ON" | "UNION" | "INTERSECT" | "EXCEPT" => in_select = false,
                "VALUES" => in_values = true,
                "PRINT" => in_print = true,
                "WHEN" => case_when = true,
                "THEN" | "ELSE" | "END" => case_when = false,
                "CHAR" | "CHR" if in_select && !case_when => {
                    let tail = rest[len..].trim_start();
                    if tail.starts_with('(') {
                        let open = code.len() - tail.len();
                        let close = code[open..].find(')').map_or(code.len(), |end| open + end);
                        let mut k = open + 1;
                        while k < close {
                            if code.as_bytes()[k].is_ascii_digit() {
                                let digits = code[k..close]
                                    .char_indices()
                                    .find(|(_, ch)| !ch.is_ascii_digit())
                                    .map_or(close - k, |(at, _)| at);
                                if let Ok(value) = code[k..k + digits].parse::<u32>()
                                    && ((33..=126).contains(&value) || value >= 160)
                                {
                                    ranges.push(SensitiveRange {
                                        start: at + k,
                                        end: at + k + digits,
                                    });
                                }
                                k += digits;
                            } else {
                                k += 1;
                            }
                        }
                        i = close;
                        continue;
                    }
                }
                _ => {}
            }
            i += len;
            continue;
        }
        i += c.len_utf8();
    }
}

/// A redis `EVAL` script: the returned
/// literal is what the client prints
/// (`return 'hunter'`); a key it reads
/// names where the secret lives.
fn scan_redis_eval(code: &str, at: usize, ranges: &mut Vec<SensitiveRange>) {
    let mut i = 0;
    while i < code.len() {
        if let Some((start, end, after)) = code_string_at(code, i) {
            let before = code[..i].trim_end();
            if before.ends_with("return") {
                mask_printed_literal(&code[start..end], at + start, ranges);
            }
            i = after.max(i + 1);
            continue;
        }
        i += code[i..].chars().next().map_or(1, char::len_utf8);
    }
}

/// SQL after a database client's database
/// name (`sqlite3 :memory: "select …"`,
/// `duckdb db "select …"`): the name names
/// where the secret lives, the SQL after
/// it prints its literals.
fn db_positional_sql(
    segment: &str,
    at: usize,
    args: &[(usize, usize)],
    words: &[String],
    ranges: &mut Vec<SensitiveRange>,
) {
    let mut positional: Vec<usize> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let word = &words[i];
        if matches!(
            word.as_str(),
            "-init" | "-separator" | "-nullvalue" | "-width" | "-cmd" | "-c"
        ) {
            i += 2;
            continue;
        }
        if word.starts_with('-') && word != "-" {
            i += 1;
            continue;
        }
        positional.push(i);
        i += 1;
    }
    let positional: Vec<usize> = positional.into_iter().skip(1).collect();
    for (at_index, index) in positional.iter().enumerate() {
        // A dot command split over arguments
        // (`sqlite3 :memory: .print hunter`)
        // prints the next argument.
        if words[*index] == ".print"
            && let Some(next) = positional.get(at_index + 1)
        {
            let inner = arg_inner_range(segment, at, args[*next], 0);
            mask_printed_literal(&segment[inner.0 - at..inner.1 - at], inner.0, ranges);
            continue;
        }
        let inner = arg_inner_range(segment, at, args[*index], 0);
        scan_sql_code(&segment[inner.0 - at..inner.1 - at], inner.0, ranges);
    }
}

/// Small literal producers whose argument
/// is what prints: `date +format` literal
/// runs, a bare `basename` name, a relative
/// `dirname` head, `expr`'s printed
/// operand, a format string's literal runs
/// (`stat -c`, `git --format`, `find
/// -printf`, `docker inspect -f`, `tmux
/// -F`, `curl -w`), a dc/bc printed string,
/// and a database select/print literal. A
/// path, a date spec, a placeholder, a
/// pattern, and a length/index operand
/// name where the secret lives or measure
/// it, and stay. Returns whether a
/// define/supplied-variable literal was
/// claimed,
/// making a herestring feeding the producer
/// its template rather than the secret.
#[allow(
    clippy::too_many_lines,
    reason = "single producer claim, splitting scatters it"
)]
fn small_producer_ranges(
    cmd: &str,
    segment: &str,
    at: usize,
    rest: &str,
    base: usize,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    if !matches!(
        cmd,
        "date"
            | "basename"
            | "dirname"
            | "expr"
            | "stat"
            | "git"
            | "docker"
            | "podman"
            | "tmux"
            | "curl"
            | "gettext"
            | "ngettext"
            | "dc"
            | "bc"
            | "sqlite3"
            | "psql"
            | "mysql"
            | "mariadb"
            | "duckdb"
            | "clickhouse-client"
            | "sqlcmd"
            | "redis-cli"
            | "mongosh"
            | "mongo"
            | "ls"
            | "du"
            | "seq"
            | "jot"
            | "kubectl"
            | "oc"
            | "nerdctl"
            | "envsubst"
            | "xmlstarlet"
            | "gomplate"
            | "m4"
            | "cpp"
            | "gcc"
            | "g++"
            | "clang"
            | "clang++"
            | "cc"
            | "c++"
            | "helm"
            | "xsltproc"
            | "minijinja"
            | "minijinja-cli"
            | "pandoc"
            | "ansible"
            | "ansible-playbook"
            | "jsonnet"
            | "ytt"
            | "cue"
            | "dhall"
            | "dhall-to-json"
            | "dhall-to-yaml"
            | "dhall-to-toml"
            | "consul-template"
            | "cmake"
            | "make"
            | "gmake"
            | "meson"
            | "bazel"
            | "bazelisk"
            | "gradle"
            | "gradlew"
            | "mvn"
            | "mvnw"
            | "ant"
            | "just"
            | "dotnet"
            | "msbuild"
            | "terraform"
            | "tofu"
            | "packer"
    ) {
        return false;
    }
    let args = shell_arg_spans(rest, base);
    let words: Vec<String> = args
        .iter()
        .map(|span| dequote_word(arg_text(segment, at, *span)))
        .collect();
    match cmd {
        "date" => {
            for (span, word) in args.iter().zip(&words) {
                if let Some(format) = word.strip_prefix('+') {
                    let inner = arg_inner_range(segment, at, *span, 0);
                    let text = &segment[inner.0 - at..inner.1 - at];
                    let format_at = inner.0 + (text.len() - format.len());
                    // Literal runs between `%`
                    // specs print as-is.
                    let mut run_start: Option<usize> = None;
                    let mut i = 0;
                    while i < format.len() {
                        let c = format[i..].chars().next().unwrap_or(' ');
                        if c == '%' {
                            if let Some(start) = run_start.take()
                                && format[start..i]
                                    .chars()
                                    .filter(char::is_ascii_alphanumeric)
                                    .count()
                                    >= 3
                            {
                                ranges.push(SensitiveRange {
                                    start: format_at + start,
                                    end: format_at + i,
                                });
                            }
                            i += 1 + format[i + 1..].chars().next().map_or(0, char::len_utf8);
                            continue;
                        }
                        if run_start.is_none() {
                            run_start = Some(i);
                        }
                        i += c.len_utf8();
                    }
                    if let Some(start) = run_start
                        && format[start..]
                            .chars()
                            .filter(char::is_ascii_alphanumeric)
                            .count()
                            >= 3
                    {
                        ranges.push(SensitiveRange {
                            start: format_at + start,
                            end: format_at + format.len(),
                        });
                    }
                }
            }
        }
        "basename" | "dirname" => {
            let positional = words
                .iter()
                .position(|word| !word.starts_with('-') || word == "-");
            if let Some(index) = positional {
                let word = &words[index];
                if !word.starts_with(['$', '<', '*', '`']) {
                    let inner = arg_inner_range(segment, at, args[index], 0);
                    if cmd == "basename" && !word.contains('/') {
                        mask_printed_literal(&segment[inner.0 - at..inner.1 - at], inner.0, ranges);
                    } else if cmd == "dirname"
                        && !word.starts_with(['/', '.'])
                        && let Some(slash) = word.rfind('/')
                        && slash > 0
                    {
                        ranges.push(SensitiveRange {
                            start: inner.0,
                            end: inner.0 + slash,
                        });
                    }
                }
            }
        }
        "expr" => {
            // `expr`: a lone operand, a
            // `substr`/`match` subject, and a
            // `subject : pattern` match print;
            // `length`/`index` only measure, and
            // a comparison prints only its truth.
            let subject = match words.first().map(String::as_str) {
                Some("substr" | "match") => Some(1),
                Some("length" | "index") => None,
                _ if words.len() == 1 => Some(0),
                _ if words.get(1).is_some_and(|word| word == ":") => Some(0),
                _ => None,
            };
            if let Some(index) = subject
                && let Some(word) = words.get(index)
                && !word.starts_with(['$', '<', '*', '`', '-'])
            {
                let inner = arg_inner_range(segment, at, args[index], 0);
                mask_printed_literal(&segment[inner.0 - at..inner.1 - at], inner.0, ranges);
            }
        }
        "stat" => {
            // GNU `-c`/`--format`/`--printf`,
            // BSD `-f`: the format's literal
            // runs print beside its specs. A
            // bare path names the file.
            format_flag_ranges(
                segment,
                at,
                &args,
                &words,
                &["-c", "--format", "--printf", "-f"],
                FormatStyle::Percent,
                ranges,
            );
        }
        "git" => {
            // `--format` and `--pretty=format:`
            // literal runs print per commit or
            // ref; a named pretty format
            // (`oneline`), a `--match` pattern,
            // and a `--grep` pattern stay. A
            // `--dirty`/`--broken` suffix and a
            // shell alias body print as-is.
            format_flag_ranges(
                segment,
                at,
                &args,
                &words,
                &["--format"],
                FormatStyle::Git,
                ranges,
            );
            for (index, word) in words.iter().enumerate() {
                for prefix in ["--pretty=format:", "--pretty=tformat:"] {
                    if word.starts_with(prefix) {
                        mask_format_arg(
                            segment,
                            at,
                            args[index],
                            prefix.len(),
                            FormatStyle::Git,
                            ranges,
                        );
                    }
                }
                if word == "--pretty"
                    && let Some(next) = words.get(index + 1)
                {
                    for prefix in ["format:", "tformat:"] {
                        if next.starts_with(prefix) {
                            mask_format_arg(
                                segment,
                                at,
                                args[index + 1],
                                prefix.len(),
                                FormatStyle::Git,
                                ranges,
                            );
                        }
                    }
                }
                // A `--date=format:` literal run
                // prints beside each date spec; a
                // named date style stays.
                for prefix in ["--date=format:", "--date=format-local:"] {
                    if word.starts_with(prefix) {
                        mask_format_arg(
                            segment,
                            at,
                            args[index],
                            prefix.len(),
                            FormatStyle::Percent,
                            ranges,
                        );
                    }
                }
                for flag in ["--dirty=", "--broken="] {
                    if let Some(value) = word.strip_prefix(flag)
                        && !value.is_empty()
                    {
                        let inner = arg_prefixed_range(segment, at, args[index], flag.len());
                        mask_printed_literal(&segment[inner.0 - at..inner.1 - at], inner.0, ranges);
                    }
                }
                // `git -c alias.pw='!echo …' pw`
                // runs the alias body as shell.
                if let Some(eq) = word.find('=')
                    && word[..eq].starts_with("alias.")
                    && word[eq + 1..].starts_with('!')
                {
                    // The raw argument may quote
                    // the body (`alias.x='!echo
                    // …'`); the shell code starts
                    // after the raw `!`.
                    let raw = arg_text(segment, at, args[index]);
                    let bang = raw.find('!').unwrap_or(eq + 1);
                    let inner = arg_inner_range(segment, at, args[index], bang + 1);
                    let body = &segment[inner.0 - at..inner.1 - at];
                    let body = body
                        .strip_suffix(['\'', '"'])
                        .filter(|_| raw[..bang].contains(['\'', '"']))
                        .unwrap_or(body);
                    stdin_producer_ranges(body, inner.0, ranges);
                }
            }
        }
        "docker" | "podman" | "nerdctl" => {
            // An inspect/list format template's
            // literal runs print per object;
            // `docker build -f` names a file.
            let positional: Vec<&str> = words
                .iter()
                .map(String::as_str)
                .filter(|word| !word.starts_with('-'))
                .collect();
            if positional.first().is_some_and(|sub| {
                matches!(
                    *sub,
                    "inspect"
                        | "ps"
                        | "images"
                        | "container"
                        | "image"
                        | "volume"
                        | "network"
                        | "service"
                        | "node"
                        | "task"
                        | "stack"
                        | "config"
                        | "secret"
                        | "context"
                        | "plugin"
                        | "system"
                )
            }) {
                format_flag_ranges(
                    segment,
                    at,
                    &args,
                    &words,
                    &["-f", "--format"],
                    FormatStyle::GoTemplate,
                    ranges,
                );
            }
        }
        "tmux" => {
            // A `-F` format prints per pane or
            // session; `display-message -p`
            // prints its format argument. The
            // `#{…}` placeholders stay.
            format_flag_ranges(
                segment,
                at,
                &args,
                &words,
                &["-F"],
                FormatStyle::Tmux,
                ranges,
            );
            let display = words
                .first()
                .is_some_and(|sub| matches!(sub.as_str(), "display-message" | "display"));
            if display && words.iter().any(|word| word == "-p") {
                let mut i = 1;
                while i < words.len() {
                    let word = &words[i];
                    if matches!(word.as_str(), "-t" | "-c" | "-F") {
                        i += 2;
                        continue;
                    }
                    if word.starts_with('-') {
                        i += 1;
                        continue;
                    }
                    mask_format_arg(segment, at, args[i], 0, FormatStyle::Tmux, ranges);
                    break;
                }
            }
        }
        "curl" => {
            // The write-out format prints after
            // the transfer; `%{…}` variables
            // and an `@file` format stay.
            format_flag_ranges(
                segment,
                at,
                &args,
                &words,
                &["-w", "--write-out"],
                FormatStyle::Curl,
                ranges,
            );
        }
        "ls" | "du" => {
            // A `+FORMAT` time style prints its
            // literal runs beside the date specs;
            // a named style (`long-iso`) and the
            // path stay.
            for (index, word) in words.iter().enumerate() {
                let value = word.strip_prefix("--time-style=").or_else(|| {
                    (word == "--time-style")
                        .then(|| words.get(index + 1).map(String::as_str))
                        .flatten()
                });
                if let Some(format) = value.and_then(|value| value.strip_prefix('+')) {
                    let span = if word == "--time-style" {
                        args[index + 1]
                    } else {
                        args[index]
                    };
                    let inner = arg_inner_range(segment, at, span, 0);
                    let text = &segment[inner.0 - at..inner.1 - at];
                    let at_format = text.rfind(format).unwrap_or(text.len());
                    mask_format_literal_runs(
                        format,
                        inner.0 + at_format,
                        FormatStyle::Percent,
                        ranges,
                    );
                }
            }
        }
        "seq" | "jot" => {
            // A format's literal runs and a
            // separator/word argument print
            // between or instead of the numbers;
            // the numeric bounds stay.
            let (format_flags, literal_flags): (&[&str], &[&str]) = if cmd == "seq" {
                (&["-f", "--format"], &["-s", "--separator"])
            } else {
                (&["-w"], &["-s", "-b"])
            };
            format_flag_ranges(
                segment,
                at,
                &args,
                &words,
                format_flags,
                FormatStyle::Percent,
                ranges,
            );
            literal_flag_ranges(segment, at, &args, &words, literal_flags, ranges);
        }
        "kubectl" | "oc" => {
            // A jsonpath/go-template output's
            // literal runs print per object;
            // field paths, a custom-columns
            // header/path, a named output
            // (`json`, `name`), and a template
            // file stay.
            for (index, word) in words.iter().enumerate() {
                let (span, prefix) = if matches!(word.as_str(), "-o" | "--output" | "--template") {
                    match args.get(index + 1) {
                        Some(span) => (*span, 0),
                        None => continue,
                    }
                } else if let Some(value) = word
                    .strip_prefix("--output=")
                    .or_else(|| word.strip_prefix("--template="))
                    .or_else(|| word.strip_prefix("-o="))
                    .or_else(|| {
                        word.strip_prefix("-o")
                            .filter(|tail| !tail.is_empty() && !tail.starts_with('='))
                    })
                {
                    (args[index], word.len() - value.len())
                } else {
                    continue;
                };
                let inner = arg_prefixed_range(segment, at, span, prefix);
                let text = &segment[inner.0 - at..inner.1 - at];
                if word.starts_with("--template") {
                    mask_format_literal_runs(text, inner.0, FormatStyle::GoTemplate, ranges);
                    continue;
                }
                for (name, style) in [
                    ("jsonpath=", FormatStyle::JsonPath),
                    ("jsonpath-as-json=", FormatStyle::JsonPath),
                    ("go-template=", FormatStyle::GoTemplate),
                ] {
                    if let Some(format) = text.strip_prefix(name) {
                        // `-o=jsonpath='…'` quotes
                        // the format after the name.
                        let (format, offset) = if format.len() >= 2
                            && ((format.starts_with('\'') && format.ends_with('\''))
                                || (format.starts_with('"') && format.ends_with('"')))
                        {
                            (&format[1..format.len() - 1], 1)
                        } else {
                            (format, 0)
                        };
                        mask_format_literal_runs(
                            format,
                            inner.0 + name.len() + offset,
                            style,
                            ranges,
                        );
                    }
                }
            }
        }
        "envsubst" => {
            // The shell-format argument prints
            // its literal runs with variables
            // substituted; `--variables` only
            // lists the names.
            if !words
                .iter()
                .any(|word| matches!(word.as_str(), "-v" | "--variables"))
                && let Some(index) = words.iter().position(|word| !word.starts_with('-'))
            {
                let inner = arg_inner_range(segment, at, args[index], 0);
                let text = &segment[inner.0 - at..inner.1 - at];
                mask_format_literal_runs(text, inner.0, FormatStyle::EnvSubst, ranges);
            }
        }
        "xmlstarlet" => {
            // `sel -o` prints its argument, and
            // a quoted xpath string in `-v`
            // prints itself; an xpath path and
            // the document name stay. (`ed -o`
            // names an output file instead.)
            let select = words
                .iter()
                .find(|word| !word.starts_with('-'))
                .is_some_and(|sub| matches!(sub.as_str(), "sel" | "select"));
            if select {
                literal_flag_ranges(segment, at, &args, &words, &["-o", "--output"], ranges);
                for (index, word) in words.iter().enumerate() {
                    if matches!(word.as_str(), "-v" | "--value-of")
                        && let Some(span) = args.get(index + 1)
                    {
                        let inner = arg_inner_range(segment, at, *span, 0);
                        let text = &segment[inner.0 - at..inner.1 - at];
                        if text.len() >= 2
                            && ((text.starts_with('\'') && text.ends_with('\''))
                                || (text.starts_with('"') && text.ends_with('"')))
                        {
                            mask_printed_literal(&text[1..text.len() - 1], inner.0 + 1, ranges);
                        }
                    }
                }
            }
        }
        "gomplate" => {
            // An inline template's literal runs
            // print; a template file stays.
            format_flag_ranges(
                segment,
                at,
                &args,
                &words,
                &["-i", "--input"],
                FormatStyle::GoTemplate,
                ranges,
            );
        }
        "m4" | "cpp" | "gcc" | "g++" | "clang" | "clang++" | "cc" | "c++" | "minijinja"
        | "minijinja-cli" => {
            // A define value prints when the
            // input or template references the
            // name, the same supplied-literal
            // shape as `awk -v`/`jq --arg`; the
            // name and the input/template file
            // stay. A compiler only prints it
            // when preprocessing (`-E`, or
            // `-dM`/`-dD` dumping the defines
            // themselves; `cpp` always does),
            // and output to a file never
            // reaches the consumer.
            let compiler = matches!(
                cmd,
                "cpp" | "gcc" | "g++" | "clang" | "clang++" | "cc" | "c++"
            );
            let preprocess = cmd == "cpp"
                || words.iter().any(|word| {
                    word == "-E"
                        || word == "--preprocess"
                        || word.starts_with("-dM")
                        || word.starts_with("-dD")
                });
            if (compiler && !preprocess) || (cmd != "m4" && output_to_file(&words)) {
                return false;
            }
            let long_define = !compiler;
            let mut claimed = false;
            for (index, word) in words.iter().enumerate() {
                if word == "-D"
                    || (long_define && word == "--define")
                    || (compiler && word == "--define-macro")
                {
                    if let Some(span) = args.get(index + 1) {
                        claimed |= mask_define_assign(segment, at, *span, 0, ranges);
                    }
                } else if long_define && word.starts_with("--define=") {
                    claimed |=
                        mask_define_assign(segment, at, args[index], "--define=".len(), ranges);
                } else if compiler && word.starts_with("--define-macro=") {
                    claimed |= mask_define_assign(
                        segment,
                        at,
                        args[index],
                        "--define-macro=".len(),
                        ranges,
                    );
                } else if compiler && word.starts_with("-Wp,-D") {
                    claimed |= mask_define_assign(segment, at, args[index], "-Wp,-D".len(), ranges);
                } else if word.starts_with("-D") && word.len() > 2 {
                    claimed |= mask_define_assign(segment, at, args[index], 2, ranges);
                }
            }
            return claimed;
        }
        "helm" => {
            // A `--set` value prints when the
            // chart references the key; the key
            // path and the chart stay, and a
            // `--set-file` value is a file path
            // locator. Only a rendering
            // subcommand prints it (`lint`
            // renders without printing, and
            // `--output-dir` writes files).
            let mut subcommand = None;
            let mut i = 0;
            while i < words.len() {
                let word = &words[i];
                if matches!(
                    word.as_str(),
                    "-n" | "--namespace"
                        | "--kubeconfig"
                        | "--kube-context"
                        | "--kube-token"
                        | "--kube-apiserver"
                        | "--kube-ca-file"
                        | "--registry-config"
                        | "--repository-cache"
                        | "--repository-config"
                ) {
                    i += 2;
                    continue;
                }
                if !word.starts_with('-') {
                    subcommand = Some(word.as_str());
                    break;
                }
                i += 1;
            }
            if !matches!(subcommand, Some("template" | "install" | "upgrade"))
                || words
                    .iter()
                    .any(|word| word == "--output-dir" || word.starts_with("--output-dir="))
            {
                return false;
            }
            let mut claimed = false;
            for (index, word) in words.iter().enumerate() {
                for flag in ["--set", "--set-string", "--set-literal", "--set-json"] {
                    let span = if word == flag {
                        args.get(index + 1).map(|span| (*span, 0))
                    } else if word.starts_with(flag) && word[flag.len()..].starts_with('=') {
                        Some((args[index], flag.len() + 1))
                    } else {
                        None
                    };
                    let Some((span, prefix)) = span else {
                        continue;
                    };
                    let inner = arg_prefixed_range(segment, at, span, prefix);
                    let text = &segment[inner.0 - at..inner.1 - at];
                    if flag == "--set-json" {
                        claimed |= mask_define_text(text, inner.0, ranges);
                        continue;
                    }
                    // Comma-separated assignments
                    // (`--set a=…,b=…`): each key
                    // stays, each value masks. A
                    // comma inside a `{…}` list or
                    // escaped is part of the value.
                    let bytes = text.as_bytes();
                    let mut depth = 0usize;
                    let mut part_start = 0;
                    let mut j = 0;
                    while j <= bytes.len() {
                        if j == bytes.len() || (bytes[j] == b',' && depth == 0) {
                            claimed |= mask_define_text(
                                &text[part_start..j],
                                inner.0 + part_start,
                                ranges,
                            );
                            part_start = j + 1;
                        } else {
                            match bytes[j] {
                                b'\\' => j += 1,
                                b'{' | b'[' => depth += 1,
                                b'}' | b']' => depth = depth.saturating_sub(1),
                                _ => {}
                            }
                        }
                        j += 1;
                    }
                }
            }
            return claimed;
        }
        "xsltproc" => {
            // A `--stringparam` value prints
            // when the stylesheet references
            // `$name`; the name, stylesheet,
            // and document stay. A `--param`
            // value is an XPath expression:
            // only a quoted string literal
            // prints itself, a path or
            // variable names where the value
            // lives. `--noout` and output to
            // a file print nothing.
            if words.iter().any(|word| word == "--noout") || output_to_file(&words) {
                return false;
            }
            let mut claimed = false;
            for (index, word) in words.iter().enumerate() {
                let stringparam = word == "--stringparam" || word.starts_with("--stringparam=");
                let param = word == "--param" || word.starts_with("--param=");
                if !stringparam && !param {
                    continue;
                }
                // Name and value are separate
                // arguments; an `=name` spelling
                // carries the name on the flag.
                let value_index = if word.contains('=') {
                    index + 1
                } else {
                    index + 2
                };
                let Some(span) = args.get(value_index) else {
                    continue;
                };
                let inner = arg_inner_range(segment, at, *span, 0);
                let text = &segment[inner.0 - at..inner.1 - at];
                let quoted_literal = text.len() >= 2
                    && ((text.starts_with('\'') && text.ends_with('\''))
                        || (text.starts_with('"') && text.ends_with('"')));
                if stringparam || quoted_literal {
                    claimed |= mask_define_value(text, inner.0, ranges);
                }
            }
            return claimed;
        }
        "pandoc" | "ansible" | "ansible-playbook" | "jsonnet" | "ytt" => {
            // A supplied-variable value prints
            // when the document, task, config,
            // or template references the name,
            // the same supplied-literal shape
            // as `awk -v`/`jq --arg`: pandoc
            // `-V`/`-M`, ansible
            // `--extra-vars`, jsonnet
            // `--ext-str`/`--tla-str` (a
            // `--ext-var` value is code, so
            // only a quoted string literal
            // prints itself), and ytt
            // `--data-value`. An ansible
            // debug module's literal `msg=`
            // and a jsonnet `-e` expression's
            // string literals print
            // unconditionally. The name and
            // the input/playbook/config/
            // template file stay, as do a
            // variable or substitution locator,
            // an `@file`/`--data-value-file`
            // path, a `--data-value-env` name,
            // a jsonnet name with no value
            // (an environment lookup), and a
            // form that prints nothing (output
            // to a file, `--output-files`, an
            // ansible listing/syntax check).
            let no_output = match cmd {
                "pandoc" => output_to_file(&words),
                "jsonnet" => {
                    output_to_file(&words)
                        || words.iter().any(|word| {
                            word == "--output-file"
                                || (word.starts_with("--output-file=") && !word.ends_with("=-"))
                        })
                }
                "ytt" => words
                    .iter()
                    .any(|word| word == "--output-files" || word.starts_with("--output-files=")),
                _ => words.iter().any(|word| {
                    matches!(
                        word.as_str(),
                        "--syntax-check" | "--list-hosts" | "--list-tasks" | "--list-tags"
                    )
                }),
            };
            if no_output {
                return false;
            }
            let mut claimed = false;
            for index in 0..words.len() {
                // (flags, kind): a literal
                // assignment, a code assignment
                // whose quoted string prints, an
                // extra-vars value, or a pandoc
                // `name:value` assignment.
                let groups: &[(&[&str], u8)] = match cmd {
                    "pandoc" => &[(&["-V", "--variable", "-M", "--metadata"], 3)],
                    "ansible" | "ansible-playbook" => &[(&["-e", "--extra-vars"], 2)],
                    "jsonnet" => &[
                        (&["--ext-str", "--tla-str"], 0),
                        (&["--ext-var", "--tla-var", "-V", "-A"], 1),
                    ],
                    _ => &[(&["-v", "--data-value", "--data-value-yaml"], 0)],
                };
                for (flags, kind) in groups {
                    let Some((span, prefix)) = supplied_flag_span(&words, &args, index, flags)
                    else {
                        continue;
                    };
                    let inner = arg_prefixed_range(segment, at, span, prefix);
                    let text = &segment[inner.0 - at..inner.1 - at];
                    claimed |= match kind {
                        0 => mask_define_text(text, inner.0, ranges),
                        1 => {
                            // Code: only a quoted
                            // string literal prints
                            // itself; a name or
                            // expression reads the
                            // value from elsewhere.
                            let value = text.split_once('=').map(|(_, value)| value.trim());
                            value.is_some_and(|value| {
                                value.len() >= 2
                                    && ((value.starts_with('\'') && value.ends_with('\''))
                                        || (value.starts_with('"') && value.ends_with('"')))
                            }) && mask_define_text(text, inner.0, ranges)
                        }
                        2 => mask_extra_vars_text(text, inner.0, ranges),
                        _ => mask_supplied_text(text, inner.0, &['=', ':'], ranges),
                    };
                }
            }
            if cmd == "ansible" {
                // Only the debug module prints
                // its `--args` message; another
                // module's arguments name its
                // target or input.
                let debug = (0..words.len()).any(|index| {
                    supplied_flag_span(&words, &args, index, &["-m", "--module-name"]).is_some_and(
                        |(span, prefix)| {
                            let inner = arg_prefixed_range(segment, at, span, prefix);
                            let module = &segment[inner.0 - at..inner.1 - at];
                            module.rsplit('.').next() == Some("debug")
                        },
                    )
                });
                if debug {
                    for index in 0..words.len() {
                        if let Some((span, prefix)) =
                            supplied_flag_span(&words, &args, index, &["-a", "--args"])
                        {
                            let inner = arg_prefixed_range(segment, at, span, prefix);
                            claimed |= mask_ansible_debug_text(
                                &segment[inner.0 - at..inner.1 - at],
                                inner.0,
                                ranges,
                            );
                        }
                    }
                }
            }
            if cmd == "jsonnet" {
                for index in 0..words.len() {
                    if let Some((span, prefix)) =
                        supplied_flag_span(&words, &args, index, &["-e", "--exec"])
                    {
                        let inner = arg_prefixed_range(segment, at, span, prefix);
                        claimed |= mask_jsonnet_expr_text(
                            &segment[inner.0 - at..inner.1 - at],
                            inner.0,
                            ranges,
                        );
                    }
                }
            }
            return claimed;
        }
        "cue" => {
            // An injected tag value prints
            // when a tagged field is
            // evaluated, and an `-e`
            // expression prints its string
            // literals; the tag name, file,
            // and shorthand tag stay. A vet
            // prints nothing, and output to
            // a file never reaches the
            // consumer.
            let subcommand = words
                .iter()
                .find(|word| !word.starts_with('-'))
                .map(String::as_str);
            if subcommand == Some("vet") {
                return true;
            }
            if !matches!(subcommand, Some("eval" | "export" | "def")) {
                return false;
            }
            let outfile = words.iter().enumerate().any(|(index, word)| {
                (word == "--outfile" && words.get(index + 1).is_some_and(|value| value != "-"))
                    || (word.starts_with("--outfile=") && !word.ends_with("=-"))
            });
            if outfile || output_to_file(&words) {
                return true;
            }
            let cutoff = words
                .iter()
                .position(|word| word == "--")
                .unwrap_or(words.len());
            let mut claimed = false;
            for index in 0..cutoff {
                if let Some((span, prefix)) =
                    supplied_flag_span(&words, &args, index, &["-t", "--inject"])
                {
                    let inner = arg_prefixed_range(segment, at, span, prefix);
                    claimed |=
                        mask_define_text(&segment[inner.0 - at..inner.1 - at], inner.0, ranges);
                } else if words[index] == "-Tt" {
                    // `-T` (inject vars) clustered
                    // with the `-t` it modifies.
                    if let Some(span) = args.get(index + 1) {
                        claimed |= mask_define_assign(segment, at, *span, 0, ranges);
                    }
                } else if words[index].starts_with("-Tt") && words[index].len() > 3 {
                    claimed |= mask_define_assign(segment, at, args[index], 3, ranges);
                }
                if let Some((span, prefix)) =
                    supplied_flag_span(&words, &args, index, &["-e", "--expression"])
                {
                    let inner = arg_prefixed_range(segment, at, span, prefix);
                    claimed |= mask_config_expr_text(
                        &segment[inner.0 - at..inner.1 - at],
                        inner.0,
                        ranges,
                        false,
                    );
                }
            }
            return claimed;
        }
        "dhall" | "dhall-to-json" | "dhall-to-yaml" | "dhall-to-toml" => {
            // The stdin expression is the
            // value that prints, so its
            // string literals mask; a
            // `--file` path and an `env:`/
            // file import name where the
            // value lives. A type, hash, or
            // directory-tree form prints no
            // literal, and output to a file
            // never reaches the consumer. A
            // diff prints both expressions.
            let subcommand = if cmd == "dhall" {
                words
                    .iter()
                    .find(|word| !word.starts_with('-'))
                    .map(String::as_str)
            } else {
                None
            };
            if subcommand == Some("diff") {
                for (index, word) in words.iter().enumerate() {
                    if word.starts_with('-') || word == "diff" {
                        continue;
                    }
                    let inner = arg_inner_range(segment, at, args[index], 0);
                    mask_config_expr_text(
                        &segment[inner.0 - at..inner.1 - at],
                        inner.0,
                        ranges,
                        true,
                    );
                }
                return true;
            }
            let checked = matches!(subcommand, Some("format" | "lint" | "freeze"))
                && words.iter().any(|word| word == "--check");
            let no_print = checked
                || matches!(
                    subcommand,
                    Some(
                        "type"
                            | "hash"
                            | "version"
                            | "repl"
                            | "to-directory-tree"
                            | "bash-completion-script"
                            | "zsh-completion-script"
                            | "fish-completion-script"
                    )
                )
                || output_to_file(&words)
                || words
                    .iter()
                    .any(|word| word == "--file" || word.starts_with("--file="));
            if no_print {
                return true;
            }
            if let Some(found) = rest.find("<<<")
                && let Some(span) = shell_token_spans(&rest[found + 3..], base + found + 3).first()
            {
                let inner = arg_inner_range(segment, at, *span, 0);
                mask_config_expr_text(&segment[inner.0 - at..inner.1 - at], inner.0, ranges, true);
                return true;
            }
            return false;
        }
        "consul-template" => {
            // A template file names where
            // the rendered secret lives; the
            // exec child, a template's
            // post-render command, and an
            // exec environment value are
            // what can print a literal.
            let mut claimed = false;
            for index in 0..words.len() {
                if let Some((span, prefix)) = supplied_flag_span(&words, &args, index, &["-exec"]) {
                    let inner = arg_prefixed_range(segment, at, span, prefix);
                    let before = ranges.len();
                    stdin_producer_ranges(&segment[inner.0 - at..inner.1 - at], inner.0, ranges);
                    claimed |= ranges.len() > before;
                }
                if let Some((span, prefix)) =
                    supplied_flag_span(&words, &args, index, &["-exec-env-custom"])
                {
                    let inner = arg_prefixed_range(segment, at, span, prefix);
                    claimed |=
                        mask_define_text(&segment[inner.0 - at..inner.1 - at], inner.0, ranges);
                }
                if let Some((span, prefix)) =
                    supplied_flag_span(&words, &args, index, &["-template"])
                {
                    let inner = arg_prefixed_range(segment, at, span, prefix);
                    let text = &segment[inner.0 - at..inner.1 - at];
                    // `in:out:command`; the paths
                    // stay, the command prints.
                    let mut parts = text.splitn(3, ':');
                    let (Some(source), Some(_), Some(command)) =
                        (parts.next(), parts.next(), parts.next())
                    else {
                        continue;
                    };
                    if source.len() == 1 {
                        continue;
                    }
                    let command_at = inner.0 + (text.len() - command.len());
                    let before = ranges.len();
                    stdin_producer_ranges(command, command_at, ranges);
                    claimed |= ranges.len() > before;
                }
            }
            return claimed;
        }
        "cmake" | "make" | "gmake" | "meson" | "bazel" | "bazelisk" | "gradle" | "gradlew"
        | "mvn" | "mvnw" | "ant" | "just" | "dotnet" | "msbuild" | "terraform" | "tofu"
        | "packer" => {
            // A build-tool define prints when
            // the script, recipe, task, or
            // plan references the name, the
            // same supplied-literal shape as
            // `awk -v`/`jq --arg`; the name
            // and the script/project/target
            // stay, as do a variable locator
            // and a form that prints nothing
            // (a listing, query, validate,
            // configure, or help/version).
            let cutoff = words
                .iter()
                .position(|word| word == "--")
                .unwrap_or(words.len());
            let known = |list: &[&str]| {
                words[..cutoff]
                    .iter()
                    .find(|word| list.contains(&word.as_str()))
                    .map(String::as_str)
            };
            let subcommand = words[..cutoff]
                .iter()
                .find(|word| !word.starts_with('-'))
                .map(String::as_str);
            let help_version = words[..cutoff].iter().any(|word| {
                matches!(
                    word.as_str(),
                    "-h" | "--help" | "-help" | "--version" | "-version"
                )
            });
            match cmd {
                "cmake" => {
                    // `cmake -E echo …` prints
                    // its arguments.
                    if let Some(echo) = words[..cutoff].iter().position(|word| word == "-E")
                        && words.get(echo + 1).is_some_and(|word| word == "echo")
                    {
                        let mut claimed = false;
                        for span in args.iter().take(cutoff).skip(echo + 2) {
                            let inner = arg_inner_range(segment, at, *span, 0);
                            let before = ranges.len();
                            mask_printed_literal(
                                &segment[inner.0 - at..inner.1 - at],
                                inner.0,
                                ranges,
                            );
                            claimed |= ranges.len() > before;
                        }
                        let _ = claimed;
                        return true;
                    }
                    // A script (`-P`) or cache
                    // listing (`-L`) prints the
                    // define; a plain configure
                    // only writes it to the cache.
                    let prints = words[..cutoff].iter().any(|word| {
                        word == "-P"
                            || word.starts_with("-P/")
                            || word.starts_with("-P.")
                            || (word.starts_with("-L")
                                && word[2..].chars().all(|c| matches!(c, 'A' | 'H')))
                    });
                    if !prints {
                        return true;
                    }
                }
                "make" | "gmake" => {
                    if help_version
                        || words[..cutoff]
                            .iter()
                            .any(|word| matches!(word.as_str(), "-v" | "--version"))
                    {
                        return true;
                    }
                }
                "meson" => match known(&[
                    "setup",
                    "configure",
                    "compile",
                    "test",
                    "install",
                    "introspect",
                    "init",
                    "wrap",
                    "subprojects",
                    "rewrite",
                    "env2mfile",
                    "devenv",
                ]) {
                    Some("setup" | "configure") => {}
                    Some(_) => return true,
                    None => return false,
                },
                "bazel" | "bazelisk" => match known(&[
                    "build", "run", "test", "coverage", "aquery", "cquery", "query", "info",
                    "version", "help", "clean", "shutdown", "fetch", "sync",
                ]) {
                    Some("build" | "run" | "test" | "coverage" | "aquery" | "cquery") => {}
                    Some(_) => return true,
                    None => return false,
                },
                "gradle" | "gradlew" => {
                    if help_version
                        || matches!(
                            subcommand,
                            Some("tasks" | "dependencies" | "projects" | "help")
                        )
                    {
                        return true;
                    }
                }
                "mvn" | "mvnw" => {
                    if help_version
                        || words[..cutoff]
                            .iter()
                            .any(|word| matches!(word.as_str(), "-v" | "--version"))
                    {
                        return true;
                    }
                }
                "ant" => {
                    if help_version
                        || words[..cutoff]
                            .iter()
                            .any(|word| matches!(word.as_str(), "-projecthelp" | "-p"))
                    {
                        return true;
                    }
                }
                "just" => {
                    if words[..cutoff].iter().any(|word| {
                        matches!(
                            word.as_str(),
                            "--list"
                                | "-l"
                                | "--summary"
                                | "--dump"
                                | "--help"
                                | "-h"
                                | "--version"
                                | "-V"
                        )
                    }) {
                        return true;
                    }
                }
                "dotnet" => match known(&["build", "publish", "run", "test", "pack", "restore"]) {
                    Some(_) => {}
                    None => {
                        return words[..cutoff].iter().any(|word| {
                            matches!(word.as_str(), "--info" | "--version" | "--help" | "-h")
                        });
                    }
                },
                "msbuild" => {
                    if help_version {
                        return true;
                    }
                }
                "terraform" | "tofu" => match known(&[
                    "plan",
                    "apply",
                    "destroy",
                    "console",
                    "validate",
                    "fmt",
                    "version",
                    "init",
                    "providers",
                    "workspace",
                    "state",
                    "output",
                    "refresh",
                    "import",
                ]) {
                    Some("plan" | "apply" | "destroy" | "console") => {}
                    Some(_) => return true,
                    None => return false,
                },
                "packer" => match known(&[
                    "build", "inspect", "console", "validate", "version", "fmt", "init", "plugins",
                ]) {
                    Some("build" | "inspect" | "console") => {}
                    Some(_) => return true,
                    None => return false,
                },
                _ => {}
            }
            let mut claimed = false;
            let flag_groups: &[&[&str]] = match cmd {
                "cmake" | "meson" | "mvn" | "mvnw" | "ant" => &[&["-D"]],
                "bazel" | "bazelisk" => &[&["--define", "--action_env", "--test_env"]],
                "gradle" | "gradlew" => &[&["-P", "--project-prop", "-D", "--system-prop"]],
                "terraform" | "tofu" | "packer" => &[&["-var"]],
                _ => &[],
            };
            // A cmake define must precede
            // the `-P` script it feeds.
            let limit = if cmd == "cmake" {
                words[..cutoff]
                    .iter()
                    .position(|word| word == "-P")
                    .unwrap_or(cutoff)
            } else {
                cutoff
            };
            for index in 0..limit {
                for flags in flag_groups {
                    if let Some((span, prefix)) = supplied_flag_span(&words, &args, index, flags) {
                        let inner = arg_prefixed_range(segment, at, span, prefix);
                        claimed |=
                            mask_define_text(&segment[inner.0 - at..inner.1 - at], inner.0, ranges);
                    }
                }
            }
            if matches!(cmd, "make" | "gmake" | "just") {
                // A command-line variable
                // assignment (`make x=… target`,
                // `just x=… recipe`) prints
                // when the recipe echoes it; a
                // flag value is a path, not an
                // assignment.
                let mut index = 0;
                while index < cutoff {
                    let word = &words[index];
                    if matches!(
                        word.as_str(),
                        "-f" | "--file"
                            | "--justfile"
                            | "-C"
                            | "--directory"
                            | "-d"
                            | "--working-directory"
                            | "-I"
                            | "--include-dir"
                            | "-o"
                            | "--old-file"
                            | "-W"
                            | "--what-if"
                    ) {
                        index += 2;
                        continue;
                    }
                    if cmd == "just" && (word == "--set" || word.starts_with("--set=")) {
                        // `--set name value`: the
                        // value prints like an
                        // assignment's.
                        let value_index = if word == "--set" {
                            index + 2
                        } else {
                            index + 1
                        };
                        if let Some(span) = args.get(value_index) {
                            let inner = arg_inner_range(segment, at, *span, 0);
                            claimed |= mask_define_value(
                                &segment[inner.0 - at..inner.1 - at],
                                inner.0,
                                ranges,
                            );
                        }
                        index = value_index + 1;
                        continue;
                    }
                    if matches!(cmd, "make" | "gmake")
                        && let Some((span, prefix)) =
                            supplied_flag_span(&words, &args, index, &["--eval"])
                    {
                        let inner = arg_prefixed_range(segment, at, span, prefix);
                        claimed |= mask_make_eval_text(
                            &segment[inner.0 - at..inner.1 - at],
                            inner.0,
                            ranges,
                        );
                    }
                    if !word.starts_with('-') {
                        let inner = arg_inner_range(segment, at, args[index], 0);
                        claimed |=
                            mask_define_text(&segment[inner.0 - at..inner.1 - at], inner.0, ranges);
                    }
                    index += 1;
                }
            }
            if matches!(cmd, "dotnet" | "msbuild") {
                // An MSBuild property
                // (`-p:x=…`, `/p:x=…;y=…`)
                // prints when a target
                // references it.
                for index in 0..cutoff {
                    for prefix in [
                        "-p:",
                        "--property:",
                        "-property:",
                        "/p:",
                        "/property:",
                        "-p=",
                        "--property=",
                    ] {
                        if words[index].starts_with(prefix) {
                            let inner = arg_prefixed_range(segment, at, args[index], prefix.len());
                            let text = &segment[inner.0 - at..inner.1 - at];
                            let mut part_start = 0;
                            for part in text.split(';') {
                                claimed |= mask_define_text(part, inner.0 + part_start, ranges);
                                part_start += part.len() + 1;
                            }
                        }
                    }
                }
            }
            return claimed;
        }
        "gettext" | "ngettext" => {
            // An untranslated message id prints
            // itself.
            if !words
                .iter()
                .any(|word| matches!(word.as_str(), "-h" | "--help" | "-V" | "--version"))
            {
                let count = if cmd == "ngettext" { 2 } else { 1 };
                for (index, word) in words
                    .iter()
                    .enumerate()
                    .filter(|(_, word)| !word.starts_with('-'))
                    .take(count)
                {
                    let _ = word;
                    let inner = arg_inner_range(segment, at, args[index], 0);
                    mask_printed_literal(&segment[inner.0 - at..inner.1 - at], inner.0, ranges);
                }
            }
        }
        "dc" => {
            code_flag_ranges(
                segment,
                at,
                &args,
                &words,
                &["-e", "--expression"],
                scan_dc_code,
                ranges,
            );
        }
        "bc" => {
            code_flag_ranges(
                segment,
                at,
                &args,
                &words,
                &["-e", "--expression"],
                scan_bc_code,
                ranges,
            );
        }
        "mongosh" | "mongo" => {
            // `--eval` JavaScript prints what
            // it prints; a script file stays.
            for (index, word) in words.iter().enumerate() {
                let span = if word == "--eval" {
                    args.get(index + 1).map(|span| (*span, 0))
                } else if word.starts_with("--eval=") {
                    Some((args[index], "--eval=".len()))
                } else {
                    None
                };
                if let Some((span, prefix)) = span {
                    let inner = arg_prefixed_range(segment, at, span, prefix);
                    scan_interpreter_code(
                        &segment[inner.0 - at..inner.1 - at],
                        inner.0,
                        ProducerKind::Code,
                        "node",
                        CodeMode::Program,
                        ranges,
                    );
                }
            }
        }
        "redis-cli" => {
            // `echo` prints its argument and
            // `EVAL` prints its return value; a
            // key argument names where the
            // secret lives.
            let mut positional: Vec<usize> = Vec::new();
            let mut i = 0;
            while i < words.len() {
                let word = &words[i];
                if matches!(
                    word.as_str(),
                    "-h" | "-p"
                        | "-a"
                        | "-n"
                        | "-u"
                        | "--user"
                        | "--pass"
                        | "--db"
                        | "--eval"
                        | "-r"
                        | "-i"
                        | "--scan"
                        | "--pattern"
                ) {
                    i += 2;
                    continue;
                }
                if word.starts_with('-') {
                    i += 1;
                    continue;
                }
                positional.push(i);
                i += 1;
            }
            if let (Some(command), Some(value)) = (positional.first(), positional.get(1)) {
                let inner = arg_inner_range(segment, at, args[*value], 0);
                match words[*command].to_ascii_lowercase().as_str() {
                    // `ping` prints its message
                    // back the same way `echo` does.
                    "echo" | "ping" => {
                        mask_printed_literal(&segment[inner.0 - at..inner.1 - at], inner.0, ranges);
                    }
                    "eval" => {
                        scan_redis_eval(&segment[inner.0 - at..inner.1 - at], inner.0, ranges);
                    }
                    _ => {}
                }
            }
        }
        _ => {
            // Database clients: the SQL in a
            // command flag, or after the
            // database name, prints its select
            // literals. The database, user, and
            // script file names stay.
            match cmd {
                "psql" => {
                    code_flag_ranges(
                        segment,
                        at,
                        &args,
                        &words,
                        &["-c", "--command"],
                        scan_sql_code,
                        ranges,
                    );
                    // `psql -v pw=… -c "select
                    // :'pw'"`: the variable value
                    // is the printed literal.
                    for (index, word) in words.iter().enumerate() {
                        if matches!(word.as_str(), "-v" | "--variable")
                            && let Some(span) = args.get(index + 1)
                        {
                            mask_assign_value(segment, at, *span, 0, ranges);
                        } else if word.starts_with("--variable=") {
                            mask_assign_value(
                                segment,
                                at,
                                args[index],
                                "--variable=".len(),
                                ranges,
                            );
                        }
                    }
                }
                "mysql" | "mariadb" => code_flag_ranges(
                    segment,
                    at,
                    &args,
                    &words,
                    &["-e", "--execute"],
                    scan_sql_code,
                    ranges,
                ),
                "duckdb" => {
                    code_flag_ranges(
                        segment,
                        at,
                        &args,
                        &words,
                        &["-c", "-cmd"],
                        scan_sql_code,
                        ranges,
                    );
                    db_positional_sql(segment, at, &args, &words, ranges);
                }
                "clickhouse-client" => code_flag_ranges(
                    segment,
                    at,
                    &args,
                    &words,
                    &["-q", "--query"],
                    scan_sql_code,
                    ranges,
                ),
                "sqlcmd" => code_flag_ranges(
                    segment,
                    at,
                    &args,
                    &words,
                    &["-Q", "-q"],
                    scan_sql_code,
                    ranges,
                ),
                _ => {
                    // sqlite3: `-cmd` SQL, and
                    // SQL after the database name.
                    code_flag_ranges(segment, at, &args, &words, &["-cmd"], scan_sql_code, ranges);
                    db_positional_sql(segment, at, &args, &words, ranges);
                }
            }
        }
    }
    // Only a claimed define or
    // supplied-variable literal makes a
    // herestring feeding the producer a
    // template rather than the secret.
    false
}

/// Every heredoc opener on the segment's
/// first line, outside quotes, in order:
/// `(opener, delimiter)` pairs. A command
/// line can open several (`cat <<EOF; cat
/// <<END`); their bodies follow in order.
fn heredoc_openers(segment: &str) -> Vec<(usize, String)> {
    let line = &segment[..segment.find('\n').unwrap_or(segment.len())];
    let bytes = line.as_bytes();
    let mut openers = Vec::new();
    let mut quote: Option<u8> = None;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                } else if c == b'\\' && q == b'"' {
                    i += 1;
                }
            }
            None => match c {
                b'"' | b'\'' => quote = Some(c),
                b'\\' => i += 1,
                b'<' if line[i..].starts_with("<<")
                    && !line[i..].starts_with("<<<")
                    && !line[i..].starts_with("<<=")
                    && !line[..i].contains("$((") =>
                {
                    if let Some(delimiter) = heredoc_delimiter(line, i) {
                        openers.push((i, delimiter));
                    }
                }
                _ => {}
            },
        }
        i += 1;
    }
    openers
}

/// A heredoc opener on the segment's first
/// line, outside quotes: `(opener, delimiter)`.
fn heredoc_opener(segment: &str) -> Option<(usize, String)> {
    heredoc_openers(segment).into_iter().next()
}

/// Every heredoc opener anywhere on the
/// line, quotes included.
fn heredoc_openers_anywhere(segment: &str) -> Vec<(usize, String)> {
    let line = &segment[..segment.find('\n').unwrap_or(segment.len())];
    line.match_indices("<<")
        .filter_map(|(at, _)| {
            (!line[at..].starts_with("<<<") && !line[at..].starts_with("<<="))
                .then(|| heredoc_delimiter(line, at).map(|delimiter| (at, delimiter)))
                .flatten()
        })
        .collect()
}

/// Whether a line ends a heredoc body.
fn heredoc_delimiter_line(line: &str, delimiter: &str) -> bool {
    let trimmed = line.trim_start_matches([' ', '\t']);
    trimmed.strip_prefix(delimiter).is_some_and(|tail| {
        tail.chars()
            .next()
            .is_none_or(|c| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')))
    })
}

/// A heredoc in the segment with its body:
/// `(opener, delimiter, body_start, body_end,
/// after_delimiter_line)`, offsets in the
/// segment. A body with no delimiter line
/// runs to the segment end.
fn find_heredoc(segment: &str) -> Option<(usize, String, usize, usize, usize)> {
    let (opener, delimiter) = heredoc_opener(segment)?;
    let body_start = segment.find('\n')? + 1;
    let mut at = body_start;
    while at < segment.len() {
        let line_end = segment[at..]
            .find('\n')
            .map_or(segment.len(), |line_end| at + line_end);
        if heredoc_delimiter_line(&segment[at..line_end], &delimiter) {
            return Some((opener, delimiter, body_start, at, line_end));
        }
        at = line_end + 1;
    }
    (body_start < segment.len()).then_some((
        opener,
        delimiter,
        body_start,
        segment.len(),
        segment.len(),
    ))
}

/// The end of the heredoc delimiter line in
/// the text after `from`, so a value claim
/// can extend over a body that sits outside
/// the value's own line or quotes.
fn heredoc_extension_end(text: &str, from: usize, delimiter: &str) -> Option<usize> {
    let mut at = from;
    while at < text.len() {
        let line_end = text[at..]
            .find('\n')
            .map_or(text.len(), |line_end| at + line_end);
        if at > from && heredoc_delimiter_line(&text[at..line_end], delimiter) {
            return Some(line_end);
        }
        at = line_end + 1;
    }
    None
}

/// Every heredoc opened on the segment's
/// first line, with bodies in opener order:
/// `(opener, delimiter, body_start,
/// body_end, after_delimiter_line)`.
fn find_heredocs(segment: &str) -> Vec<(usize, String, usize, usize, usize)> {
    let openers = heredoc_openers(segment);
    let Some(first_line_end) = segment.find('\n') else {
        return Vec::new();
    };
    let mut heredocs = Vec::new();
    let mut cursor = first_line_end + 1;
    for (opener, delimiter) in openers {
        if cursor >= segment.len() {
            break;
        }
        let body_start = cursor;
        let mut at = body_start;
        let mut found = None;
        while at < segment.len() {
            let line_end = segment[at..]
                .find('\n')
                .map_or(segment.len(), |line_end| at + line_end);
            if heredoc_delimiter_line(&segment[at..line_end], &delimiter) {
                found = Some((body_start, at, line_end));
                cursor = line_end + 1;
                break;
            }
            at = line_end + 1;
        }
        if let Some((body_start, body_end, after_end)) = found {
            heredocs.push((opener, delimiter, body_start, body_end, after_end));
        } else {
            if body_start < segment.len() {
                heredocs.push((opener, delimiter, body_start, segment.len(), segment.len()));
            }
            break;
        }
    }
    heredocs
}

/// Whether a line after a heredoc delimiter
/// continues the same command with another
/// heredoc (`cat <<END` after `EOF`), rather
/// than starting the next config entry
/// (`build_command: cat <<END`): it opens a
/// heredoc and its first word is a producer
/// or prefix command.
fn heredoc_continuation_line(line: &str) -> Vec<String> {
    let trimmed = line.trim_start_matches([' ', '\t', ';', '&', '|']);
    let first = trimmed
        .split(|c: char| c.is_whitespace() || matches!(c, ';' | '|' | '&' | '<' | '>'))
        .next()
        .unwrap_or("");
    let name = dequote_word(first.rsplit(['/', '\\']).next().unwrap_or(first));
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    let producer = producer_word(name)
        || matches!(
            name,
            "cat"
                | "head"
                | "tail"
                | "tee"
                | "tac"
                | "rev"
                | "base64"
                | "base32"
                | "xxd"
                | "od"
                | "strings"
                | "cut"
                | "fold"
                | "dd"
                | "command"
                | "exec"
                | "env"
                | "sudo"
                | "busybox"
                | "timeout"
                | "xargs"
                | "setsid"
                | "flock"
                | "chpasswd"
                | "newusers"
        );
    if !producer {
        return Vec::new();
    }
    heredoc_openers(line)
        .into_iter()
        .map(|(_, delimiter)| delimiter)
        .collect()
}

/// The delimiters opened on a value's line,
/// outside quotes if any, else anywhere
/// (inside quoted code).
fn heredoc_delimiters(line: &str) -> Vec<String> {
    let openers = heredoc_openers(line);
    let openers = if openers.is_empty() {
        heredoc_openers_anywhere(line)
    } else {
        openers
    };
    openers
        .into_iter()
        .map(|(_, delimiter)| delimiter)
        .collect()
}

/// The end of a heredoc value in `text`:
/// through every body opened on the value's
/// line (`delimiters`, in order), then any
/// following command lines that open more
/// heredocs, so a second body is claimed
/// with the first instead of leaking.
fn heredoc_extension_end_multi(text: &str, from: usize, delimiters: &[String]) -> Option<usize> {
    let mut end = from;
    for delimiter in delimiters {
        end = heredoc_extension_end(text, end, delimiter)?;
    }
    loop {
        let rest = &text[end..];
        let rest = rest.strip_prefix('\n').unwrap_or(rest);
        let line_end = rest.find('\n').unwrap_or(rest.len());
        let line = &rest[..line_end];
        let more = heredoc_continuation_line(line);
        if more.is_empty() {
            return Some(end);
        }
        let mut next = text.len() - rest.len() + line_end;
        for delimiter in &more {
            next = heredoc_extension_end(text, next, delimiter)?;
        }
        end = next;
    }
}

/// Mask a heredoc body fed as data: each
/// line prints, except a variable locator
/// and a non-secret assignment label.
fn mask_heredoc_body(body: &str, at: usize, ranges: &mut Vec<SensitiveRange>) {
    let mut offset = 0;
    for line in body.split('\n') {
        let line_at = at + offset;
        offset += line.len() + 1;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(inner) = trimmed.strip_prefix("$(") {
            let lead = line.len() - line.trim_start().len();
            stdin_producer_ranges(inner.trim_end_matches(')'), line_at + lead + 2, ranges);
            continue;
        }
        mask_printed_literal(line, line_at, ranges);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HeredocBody {
    Data,
    Code,
    ShellCode,
    JqCode,
    SedCode,
    DcCode,
    BcCode,
    SqlCode,
    Ignored,
}

/// How a command claims its heredoc body,
/// or `None` for an unknown command whose
/// body is left to the ordinary claim.
fn heredoc_body_mode(cmd: &str, args: &[String]) -> Option<HeredocBody> {
    let script_arg = args
        .iter()
        .any(|arg| !arg.starts_with('-') && !matches!(arg.as_str(), "-" | "/dev/stdin"));
    Some(match cmd {
        "echo" | "printf" | "yes" => HeredocBody::Ignored,
        "dc" => HeredocBody::DcCode,
        "bc" => HeredocBody::BcCode,
        "sqlite3" | "psql" | "mysql" | "mariadb" | "duckdb" | "clickhouse-client" | "sqlcmd" => {
            HeredocBody::SqlCode
        }
        "cat" | "head" | "tail" | "tee" | "tac" | "rev" | "base64" | "base32" | "xxd" | "od"
        | "strings" | "tr" | "cut" | "fold" | "dd" => HeredocBody::Data,
        "sed" | "gsed" => {
            if args
                .windows(2)
                .any(|pair| pair[0] == "-f" && pair[1] == "-")
                || args.iter().any(|arg| arg == "--file=-")
            {
                HeredocBody::SedCode
            } else {
                HeredocBody::Data
            }
        }
        _ => match producer_kind(cmd) {
            Some((ProducerKind::Shell, _)) => {
                let code_flag = args.iter().any(|arg| {
                    arg.starts_with('-') && !arg.starts_with("--") && arg[1..].contains('c')
                });
                if code_flag || script_arg {
                    HeredocBody::Data
                } else {
                    HeredocBody::ShellCode
                }
            }
            Some((ProducerKind::Awk, _)) => {
                if args
                    .windows(2)
                    .any(|pair| pair[0] == "-f" && pair[1] == "-")
                {
                    HeredocBody::Code
                } else if script_arg || args.iter().any(|arg| arg.starts_with("-f")) {
                    HeredocBody::Data
                } else {
                    HeredocBody::Code
                }
            }
            Some((ProducerKind::Jq, _)) => {
                if args
                    .windows(2)
                    .any(|pair| pair[0] == "-f" && matches!(pair[1].as_str(), "-" | "/dev/stdin"))
                {
                    HeredocBody::JqCode
                } else if script_arg {
                    HeredocBody::Data
                } else {
                    HeredocBody::JqCode
                }
            }
            Some((ProducerKind::Code | ProducerKind::Osascript | ProducerKind::PowerShell, _)) => {
                let code_flag = args.iter().any(|arg| {
                    matches!(
                        arg.to_ascii_lowercase().as_str(),
                        "-c" | "-e"
                            | "-r"
                            | "--eval"
                            | "--command"
                            | "-command"
                            | "-encodedcommand"
                            | "eval"
                    )
                });
                if code_flag || script_arg {
                    HeredocBody::Data
                } else {
                    HeredocBody::Code
                }
            }
            Some((ProducerKind::Cmd | ProducerKind::Eval, _)) => HeredocBody::Data,
            None => return None,
        },
    })
}

/// Whether a piece claims a printed literal
/// of its own (a sed replacement, a `tr`
/// destination, an interpreter print), so
/// data piped into it is placeholder input
/// rather than the secret. A redaction or a
/// locator replacement claims the same way.
fn piece_claims_literal(first_line: &str, at: usize, piece: (usize, usize)) -> bool {
    let text = &first_line[piece.0..piece.1];
    let (cmd, piece_segment, piece_at, rest, base) = producer_command(text, at + piece.0);
    if matches!(cmd.as_str(), "sed" | "gsed") {
        let mut dry = Vec::new();
        let (claimed, placeholder) =
            sed_producer_ranges(piece_segment, piece_at, rest, base, &mut dry);
        return claimed || placeholder;
    }
    if cmd == "tr" {
        let mut dry = Vec::new();
        return tr_producer_ranges(piece_segment, piece_at, rest, base, &mut dry);
    }
    let mut dry = Vec::new();
    stdin_producer_ranges_claimed(text, at + piece.0, &mut dry);
    !dry.is_empty()
}

/// A heredoc producer segment: each body is
/// the data its command prints (`cat
/// <<EOF`), the code it runs (`python3
/// <<'PY'`, `sh <<'EOS'`, `sed -f - <<'SED'`),
/// or stdin it transforms (`sed 's/…/…/'
/// <<EOF`). A command line opening several
/// heredocs claims every body in order, and
/// commands after the last delimiter claim
/// as usual. Returns whether any heredoc
/// was claimed; an unknown command's body
/// is left to the ordinary producer claim.
fn heredoc_producer_ranges(segment: &str, at: usize, ranges: &mut Vec<SensitiveRange>) -> bool {
    let heredocs = find_heredocs(segment);
    if heredocs.is_empty() {
        return false;
    }
    let first_line_end = segment.find('\n').unwrap_or(segment.len());
    let first_line = &segment[..first_line_end];
    let pieces = producer_pieces(first_line);
    // Resolve each body first: if every
    // command is unknown, the ordinary
    // claim still owns the segment.
    let mut claims: Vec<(usize, HeredocBody, String, usize, usize, usize)> = Vec::new();
    for (index, (opener, _, body_start, body_end, _)) in heredocs.iter().enumerate() {
        let piece_index = pieces
            .iter()
            .position(|(start, end)| *start <= *opener && *opener < *end)
            .unwrap_or(0);
        let piece = pieces
            .get(piece_index)
            .copied()
            .unwrap_or((0, first_line_end));
        let (cmd, piece_segment, piece_at, rest, base) =
            producer_command(&first_line[piece.0..piece.1], at + piece.0);
        let args: Vec<String> = shell_arg_spans(rest, base)
            .into_iter()
            .map(|span| dequote_word(arg_text(piece_segment, piece_at, span)))
            .collect();
        if let Some(mode) = heredoc_body_mode(&cmd, &args) {
            claims.push((index, mode, cmd, piece_index, *body_start, *body_end));
        }
    }
    if claims.is_empty() {
        return false;
    }
    // The command line itself still claims
    // its own literals (a sed replacement, an
    // echo argument in another piece).
    stdin_producer_ranges_claimed(first_line, at, ranges);
    for (_, mode, cmd, piece_index, body_start, body_end) in &claims {
        let body = &segment[*body_start..*body_end];
        // A transform claiming its own literal
        // (this piece, or one piped from it)
        // makes the body placeholder input,
        // not the secret: `cat <<EOF | sed
        // 's/x/…/'`, `tr abc… hunter… <<EOF`.
        let placeholder = *mode == HeredocBody::Data && {
            let mut index = *piece_index;
            loop {
                let piece = pieces.get(index).copied().unwrap_or((0, first_line_end));
                if piece_claims_literal(first_line, at, piece) {
                    break true;
                }
                let Some(next) = pieces.get(index + 1) else {
                    break false;
                };
                let separator = &first_line[piece.1..next.0];
                if !separator.contains('|') || separator.contains("||") {
                    break false;
                }
                index += 1;
            }
        };
        match mode {
            HeredocBody::Ignored => {}
            HeredocBody::Data if placeholder => {}
            HeredocBody::Data => mask_heredoc_body(body, at + body_start, ranges),
            HeredocBody::ShellCode => stdin_producer_ranges(body, at + body_start, ranges),
            HeredocBody::JqCode => scan_jq_program(body, at + body_start, ranges),
            HeredocBody::SedCode => {
                sed_script_ranges(body, at + body_start, ranges);
            }
            HeredocBody::DcCode => scan_dc_code(body, at + body_start, ranges),
            HeredocBody::BcCode => scan_bc_code(body, at + body_start, ranges),
            HeredocBody::SqlCode => scan_sql_code(body, at + body_start, ranges),
            HeredocBody::Code => {
                if let Some((kind, lang)) = producer_kind(cmd) {
                    scan_interpreter_code(
                        body,
                        at + body_start,
                        kind,
                        &lang,
                        CodeMode::Program,
                        ranges,
                    );
                }
            }
        }
    }
    let after_end = heredocs.last().map_or(segment.len(), |heredoc| heredoc.4);
    if after_end < segment.len() {
        let rest = &segment[after_end..];
        let rest = rest.strip_prefix('\n').unwrap_or(rest);
        if !rest.trim().is_empty() {
            stdin_producer_ranges(rest, at + segment.len() - rest.len(), ranges);
        }
    }
    true
}

/// The segment with shell quoting removed,
/// and a byte map back to the original:
/// quote-concatenated words (`ec''ho`,
/// `pyth'on3' '-c' …`) name the same
/// producer once dequoted.
fn shell_dequote(segment: &str) -> Option<(String, Vec<usize>)> {
    if !segment.contains(['\'', '"', '\\']) {
        return None;
    }
    let bytes = segment.as_bytes();
    let mut out = String::with_capacity(segment.len());
    let mut map: Vec<usize> = Vec::with_capacity(segment.len());
    let mut quote: Option<u8> = None;
    let mut i = 0;
    let push = |out: &mut String, map: &mut Vec<usize>, at: usize| {
        let c = segment[at..].chars().next().unwrap_or(' ');
        for byte in 0..c.len_utf8() {
            map.push(at + byte);
        }
        out.push(c);
    };
    while i < segment.len() {
        let c = bytes[i];
        match quote {
            Some(b'\'') => {
                if c == b'\'' {
                    quote = None;
                } else {
                    push(&mut out, &mut map, i);
                }
                i += 1;
            }
            Some(b'"') => {
                if c == b'"' {
                    quote = None;
                    i += 1;
                } else if c == b'\\'
                    && bytes
                        .get(i + 1)
                        .is_some_and(|next| matches!(next, b'$' | b'`' | b'"' | b'\\' | b'\n'))
                {
                    if bytes[i + 1] != b'\n' {
                        push(&mut out, &mut map, i + 1);
                    }
                    i += 2;
                } else {
                    push(&mut out, &mut map, i);
                    i += segment[i..].chars().next().map_or(1, char::len_utf8);
                }
            }
            _ => match c {
                b'\'' | b'"' => {
                    quote = Some(c);
                    i += 1;
                }
                b'$' if bytes
                    .get(i + 1)
                    .is_some_and(|next| matches!(next, b'\'' | b'"')) =>
                {
                    quote = Some(bytes[i + 1]);
                    i += 2;
                }
                b'\\' if i + 1 < segment.len() => {
                    if bytes[i + 1] != b'\n' {
                        push(&mut out, &mut map, i + 1);
                    }
                    i += 2;
                }
                _ => {
                    push(&mut out, &mut map, i);
                    i += segment[i..].chars().next().map_or(1, char::len_utf8);
                }
            },
        }
    }
    (out != segment).then_some((out, map))
}

/// A producer segment claim, with the
/// heredoc and quote-concatenation forms:
/// a heredoc body claims by its command,
/// and a segment the ordinary claim cannot
/// read at all (`ec''ho …`, `python3 '-c'
/// …`) is retried dequoted, ranges mapped
/// back. Only a claimed producer context
/// reaches here, so the retry cannot turn
/// ordinary code into a claim.
fn stdin_producer_ranges(segment: &str, at: usize, ranges: &mut Vec<SensitiveRange>) {
    if heredoc_producer_ranges(segment, at, ranges) {
        return;
    }
    let before = ranges.len();
    stdin_producer_ranges_claimed(segment, at, ranges);
    if ranges.len() > before {
        return;
    }
    if let Some((dequoted, map)) = shell_dequote(segment) {
        let mut inner: Vec<SensitiveRange> = Vec::new();
        if !heredoc_producer_ranges(&dequoted, 0, &mut inner) {
            stdin_producer_ranges_claimed(&dequoted, 0, &mut inner);
        }
        for range in inner {
            if range.start < range.end && range.end <= map.len() {
                ranges.push(SensitiveRange {
                    start: at + map[range.start],
                    end: at + map[range.end - 1] + 1,
                });
            }
        }
    }
}

/// The end of a glued quote-concatenation
/// continuation at `at` (`'echo hunter'2secret`,
/// `'echo 'hunter2secret`), or `at` itself
/// when nothing is glued on.
fn continuation_end(text: &str, mut at: usize) -> usize {
    while at < text.len() {
        let rest = &text[at..];
        if rest.starts_with('$') && rest[1..].starts_with(['"', '\'']) {
            at += 1;
            continue;
        }
        if rest.starts_with(['"', '\'', '`']) {
            match quoted_segment(text, at) {
                Some((_, _, after)) if after > at => {
                    at = after;
                    continue;
                }
                _ => break,
            }
        }
        let len = rest
            .char_indices()
            .find(|(_, c)| {
                c.is_whitespace()
                    || matches!(
                        c,
                        ';' | '|' | '&' | '<' | '>' | ')' | ',' | '#' | '"' | '\'' | '`'
                    )
            })
            .map_or(rest.len(), |(i, _)| i);
        if len == 0 {
            break;
        }
        at += len;
    }
    at
}

/// Mask a glued continuation's fragments:
/// the quoted insides and bare runs are
/// part of the literal already claimed.
fn mask_glued_continuation(
    text: &str,
    mut at: usize,
    offset: usize,
    ranges: &mut Vec<SensitiveRange>,
) {
    let end = continuation_end(text, at);
    while at < end {
        let rest = &text[at..end];
        if rest.starts_with('$') && rest[1..].starts_with(['"', '\'']) {
            at += 1;
            continue;
        }
        if rest.starts_with(['"', '\'', '`']) {
            match quoted_segment(text, at) {
                Some((start, inner_end, after)) if after > at => {
                    if inner_end > start {
                        ranges.push(SensitiveRange {
                            start: offset + start,
                            end: offset + inner_end,
                        });
                    }
                    at = after;
                    continue;
                }
                _ => break,
            }
        }
        let len = rest
            .char_indices()
            .find(|(_, c)| matches!(c, '"' | '\'' | '`'))
            .map_or(rest.len(), |(i, _)| i);
        if len == 0 {
            break;
        }
        ranges.push(SensitiveRange {
            start: offset + at,
            end: offset + at + len,
        });
        at += len;
    }
}

/// A producer nested inside another command:
/// `find . -exec echo … \;`, `su user -c
/// 'echo …'`, `runuser -u user -- echo …`,
/// `flock lock -c 'echo …'`. The nested
/// command claims as usual. Returns whether
/// the command was one of these.
#[allow(
    clippy::too_many_lines,
    reason = "single producer claim, splitting scatters it"
)]
fn nested_command_ranges(
    cmd: &str,
    segment: &str,
    at: usize,
    rest: &str,
    base: usize,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    if cmd == "find" {
        let args = shell_arg_spans(rest, base);
        let mut i = 0;
        while i < args.len() {
            let arg = dequote_word(arg_text(segment, at, args[i]));
            // `-printf` prints its format's
            // literal runs per file; a `-name`
            // pattern names what to find.
            if arg == "-printf"
                && let Some(format) = args.get(i + 1)
            {
                mask_format_arg(segment, at, *format, 0, FormatStyle::Percent, ranges);
                i += 1;
            }
            // `-fprintf file format`: the file
            // names where it writes, the format
            // prints its literal runs there.
            if arg == "-fprintf"
                && let Some(format) = args.get(i + 2)
            {
                mask_format_arg(segment, at, *format, 0, FormatStyle::Percent, ranges);
                i += 2;
            }
            if matches!(arg.as_str(), "-exec" | "-execdir" | "-ok" | "-okdir") {
                let start = i + 1;
                let mut end = start;
                while end < args.len() {
                    let word = arg_text(segment, at, args[end]);
                    if matches!(word, ";" | "\\;" | "+") {
                        break;
                    }
                    end += 1;
                }
                if end > start {
                    let span = (args[start].0, args[end - 1].1);
                    stdin_producer_ranges(&segment[span.0 - at..span.1 - at], span.0, ranges);
                }
                i = end;
            }
            i += 1;
        }
        return true;
    }
    if cmd == "script" {
        // `script -qc 'echo …' /dev/null`: the
        // `-c` command is shell code; the
        // typescript file names where the
        // session is recorded.
        let args = shell_arg_spans(rest, base);
        for (index, span) in args.iter().enumerate() {
            let arg = dequote_word(arg_text(segment, at, *span));
            if let Some(code) = arg.strip_prefix("--command=") {
                let prefix = arg.len() - code.len();
                let inner = arg_prefixed_range(segment, at, *span, prefix);
                stdin_producer_ranges(&segment[inner.0 - at..inner.1 - at], inner.0, ranges);
                return true;
            }
            let cluster = arg.starts_with('-')
                && !arg.starts_with("--")
                && arg.len() > 1
                && arg[1..].chars().all(|c| c.is_ascii_alphabetic())
                && arg.ends_with('c');
            if (arg == "--command" || cluster)
                && let Some(code) = args.get(index + 1)
            {
                let inner = arg_inner_range(segment, at, *code, 0);
                stdin_producer_ranges(&segment[inner.0 - at..inner.1 - at], inner.0, ranges);
                return true;
            }
        }
        return true;
    }
    if matches!(cmd, "su" | "runuser") || segment.trim_start().starts_with("flock") {
        let args = shell_arg_spans(rest, base);
        // `flock lock -c 'echo …'` leaves `-c`
        // as the command word itself.
        if cmd == "-c"
            && let Some(code) = args.first()
        {
            let inner = arg_inner_range(segment, at, *code, 0);
            stdin_producer_ranges(&segment[inner.0 - at..inner.1 - at], inner.0, ranges);
            return true;
        }
        // A `-c` code argument is shell code.
        for (index, span) in args.iter().enumerate() {
            let arg = dequote_word(arg_text(segment, at, *span));
            if matches!(arg.as_str(), "-c" | "--command")
                && let Some(code) = args.get(index + 1)
            {
                let inner = arg_inner_range(segment, at, *code, 0);
                stdin_producer_ranges(&segment[inner.0 - at..inner.1 - at], inner.0, ranges);
                return true;
            }
        }
        if cmd == "runuser" {
            // `runuser -u user -- echo …`: the
            // command after the flags and user.
            let mut i = 0;
            while i < args.len() {
                let arg = dequote_word(arg_text(segment, at, args[i]));
                if arg == "--" {
                    i += 1;
                    break;
                }
                if matches!(
                    arg.as_str(),
                    "-u" | "--user" | "-g" | "--group" | "-G" | "-s" | "--shell"
                ) {
                    i += 2;
                    continue;
                }
                if arg.starts_with('-') {
                    i += 1;
                    continue;
                }
                break;
            }
            if i < args.len() {
                let start = args[i].0;
                stdin_producer_ranges(&segment[start - at..], start, ranges);
            }
            return true;
        }
        return matches!(cmd, "su" | "runuser");
    }
    false
}

fn stdin_producer_ranges_claimed(segment: &str, at: usize, ranges: &mut Vec<SensitiveRange>) {
    // A nested substitution prints its own literal
    // (`echo $(echo …)`, `cat <(printf …)`).
    for opener in ["$(", "<("] {
        let mut from = 0;
        while let Some(found) = segment[from..].find(opener) {
            let inner_at = from + found + opener.len();
            let inner = &segment[inner_at..];
            let end = inner.rfind(')').unwrap_or(inner.len());
            if end > 0 {
                stdin_producer_ranges(&inner[..end], at + inner_at, ranges);
            }
            from = inner_at;
        }
    }
    // A compound command prints from each of
    // its pieces (`f() { echo …; }; f`,
    // `python3 -c '…' | cat`, `FOO=…; echo
    // $FOO`): claim each producer piece, and
    // an assignment an earlier piece exports
    // into a later one.
    let pieces = producer_pieces(segment);
    if pieces.len() > 1 {
        let mut env: Vec<(String, (usize, usize))> = Vec::new();
        for (index, (start, end)) in pieces.iter().copied().enumerate() {
            let piece = &segment[start..end];
            for (name, span) in &env {
                if env_referenced(piece, name) {
                    mask_assign_value(segment, at, *span, 0, ranges);
                }
            }
            for span in shell_token_spans(piece, at + start) {
                let text = arg_text(segment, at, span);
                if matches!(
                    text,
                    "export" | "local" | "declare" | "typeset" | "readonly"
                ) {
                    continue;
                }
                let Some((name, _)) = text.split_once('=') else {
                    break;
                };
                if name.is_empty()
                    || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                    || name.chars().next().is_some_and(|c| c.is_ascii_digit())
                {
                    break;
                }
                match env.iter_mut().find(|(var, _)| var == name) {
                    Some((_, existing)) => *existing = span,
                    None => env.push((name.to_string(), span)),
                }
            }
            // An assignment-shaped echo piece
            // (`echo username=alice`) is left to
            // the assignment claim for its
            // secret names.
            let (cmd, piece_segment, piece_at, rest, base) = producer_command(piece, at + start);
            if matches!(cmd.as_str(), "echo" | "printf" | "yes" | "cat") {
                let first_arg = shell_arg_spans(rest, base)
                    .into_iter()
                    .map(|span| arg_text(piece_segment, piece_at, span))
                    .find(|arg| !arg.starts_with('-'));
                if first_arg.is_some_and(|arg| arg.contains('=')) {
                    continue;
                }
            }
            // A literal piped into a piece that
            // prints its own literal is
            // placeholder input, not the secret
            // (`echo abc… | tr abc… hunter…`,
            // `echo x | sed 's/x/…/'`). A
            // redaction or locator piece claims
            // nothing, so the input still masks.
            if matches!(cmd.as_str(), "echo" | "printf" | "yes" | "cat")
                && let Some(next) = pieces.get(index + 1)
            {
                let separator = &segment[end..next.0];
                if separator.contains('|')
                    && !separator.contains("||")
                    && piece_claims_literal(segment, at, *next)
                {
                    continue;
                }
            }
            stdin_producer_ranges(piece, at + start, ranges);
        }
        return;
    }
    let (cmd, segment, at, rest, base) = producer_command(segment, at);
    if producer_word(&cmd) {
        prefix_assignment_ranges(segment, at, base, rest, ranges);
    }
    if nested_command_ranges(&cmd, segment, at, rest, base, ranges) {
        return;
    }
    if matches!(cmd.as_str(), "echo" | "printf" | "yes") {
        producer_arg_ranges(&cmd, segment, at, rest, base, ranges);
        return;
    }
    if interpreter_producer_ranges(&cmd, segment, at, rest, base, ranges) {
        return;
    }
    // A sed producer prints its replacement;
    // when the script claims one, a herestring
    // feeding it is the placeholder input, not
    // the secret. A redaction script claims
    // nothing, so its herestring input (the
    // secret being redacted) still masks. A
    // `tr` destination that spells a word is
    // the same shape.
    let (sed_claimed, sed_placeholder) = if matches!(cmd.as_str(), "sed" | "gsed") {
        sed_producer_ranges(segment, at, rest, base, ranges)
    } else if cmd == "tr" {
        (tr_producer_ranges(segment, at, rest, base, ranges), false)
    } else {
        (false, false)
    };
    let sed_claimed = sed_claimed || sed_placeholder;
    let define_claimed = small_producer_ranges(&cmd, segment, at, rest, base, ranges);
    // `cat <<< …`, `base64 -d <<< …`, `rev
    // <<< …`: the herestring literal is what
    // reaches the consumer, decoded or not.
    // A herestring feeding a define producer
    // is its template (`m4 -Dx=… <<< x`),
    // and its references stay readable.
    if !sed_claimed
        && !define_claimed
        && let Some(found) = rest.find("<<<")
    {
        herestring_word_ranges(&rest[found + 3..], base + found + 3, ranges);
    }
}

/// Token spans after the producer command word.
fn producer_arg_spans(segment: &str, at: usize, rest: &str, base: usize) -> Vec<(usize, usize)> {
    // Token spans after the command word.
    let word_len = rest
        .char_indices()
        .find(|(_, c)| c.is_whitespace())
        .map_or(rest.len(), |(i, _)| i);
    let mut cursor = base + word_len;
    let limit = at + segment.len();
    let mut args: Vec<(usize, usize)> = Vec::new();
    while cursor < limit {
        let rest = &segment[cursor - at..];
        let skipped = rest.len() - rest.trim_start().len();
        cursor += skipped;
        if cursor >= limit {
            break;
        }
        let rest = &segment[cursor - at..];
        // ANSI-C/locale quoting (`$'…'`, `$"…"`)
        // is one argument, spaces and all.
        let rest = rest
            .strip_prefix('$')
            .filter(|tail| tail.starts_with(['"', '\'']))
            .unwrap_or(rest);
        let quoted_at = segment[cursor - at..].len() - rest.len();
        let len = if let Some(q @ ('"' | '\'')) = rest.chars().next() {
            quoted_at
                + rest[q.len_utf8()..]
                    .find(q)
                    .map_or(rest.len(), |close| q.len_utf8() + close + q.len_utf8())
        } else {
            rest.char_indices()
                .find(|(_, c)| c.is_whitespace())
                .map_or(rest.len(), |(i, _)| i)
        };
        args.push((cursor, cursor + len));
        cursor += len.max(1);
    }
    args
}

/// Mask a producer's literal arguments.
fn producer_arg_ranges(
    cmd: &str,
    segment: &str,
    at: usize,
    rest: &str,
    base: usize,
    ranges: &mut Vec<SensitiveRange>,
) {
    let args = producer_arg_spans(segment, at, rest, base);
    let mut first = true;
    let mut in_substitution = false;
    for (start, end) in args {
        let raw = &segment[start - at..end - at];
        // A substitution argument names where the
        // value comes from (`echo $(cat file)`):
        // skip it whole, closing paren and all. A
        // literal producer inside it was claimed by
        // the nested scan above.
        if in_substitution {
            in_substitution = !raw.contains(')');
            continue;
        }
        if (raw.starts_with("$(") || raw.starts_with("<(")) && !raw[2..].contains(')') {
            in_substitution = true;
            continue;
        }
        // `printf -v var …` prints into the
        // variable, not the pipe.
        let flag = dequote_word(raw);
        if cmd == "printf" && flag == "-v" {
            return;
        }
        if flag.starts_with('-')
            && flag.len() <= 4
            && flag[1..].chars().all(|c| c.is_ascii_alphabetic())
        {
            continue;
        }
        // ANSI-C/locale quoting prints its literal
        // like plain quoting (`echo $'…'`); the
        // `$` is syntax, not a variable.
        let raw = raw
            .strip_prefix('$')
            .filter(|tail| tail.starts_with(['"', '\'']))
            .map_or(raw, |_| &raw[1..]);
        let start = end - raw.len();
        let (value_start, mut value_end) = if raw.len() >= 2
            && ((raw.starts_with('"') && raw.ends_with('"'))
                || (raw.starts_with('\'') && raw.ends_with('\'')))
        {
            (start + 1, end - 1)
        } else {
            // A subshell/group closer or separator
            // glued to the literal is syntax
            // (`(echo …)`), not part of the secret.
            // An expansion's own closer
            // (`${UNSET:-…}`) is not.
            let trimmed = raw.trim_end_matches([')', ';']);
            let trimmed = if trimmed.contains("${") {
                trimmed
            } else {
                trimmed.trim_end_matches('}')
            };
            (start, start + trimmed.len())
        };
        if value_end < value_start {
            value_end = value_start;
        }
        let value = &segment[value_start - at..value_end - at];
        // A printf format (`'%s\n'`) is the template,
        // not the secret; the arguments after it
        // are. A format carrying a literal beside
        // its specs (`'hunter2 %s\n'`) prints that
        // literal into the consumer too.
        if first && cmd == "printf" && value.contains('%') {
            first = false;
            let mut literal = String::new();
            let mut chars = value.chars().peekable();
            while let Some(c) = chars.next() {
                match c {
                    '%' => {
                        for spec in chars.by_ref() {
                            if spec.is_ascii_alphabetic() || spec == '%' {
                                break;
                            }
                        }
                    }
                    '\\' => {
                        let _ = chars.next();
                    }
                    _ => literal.push(c),
                }
            }
            if literal.chars().filter(char::is_ascii_alphanumeric).count() < 4 {
                continue;
            }
        }
        first = false;
        if value.starts_with('$') {
            // A variable is a locator, but its
            // default literal and glued
            // fragments print (`echo
            // ${UNSET:-hunter}`, `$VAULT-suffix`).
            shell_expansion_ranges(value, value_start, ranges);
        } else if !value.is_empty() && !value.starts_with(['<', '*', '`']) {
            ranges.push(SensitiveRange {
                start: value_start,
                end: value_end,
            });
        }
    }
}

/// An interpreter producer: the command prints
/// what its inline code prints, so a literal
/// the code outputs is the secret the same way
/// an `echo` literal is (`python3 -c
/// 'print("…")'`, `sh -c 'echo …'`, `awk
/// 'BEGIN{print "…"}'`, `jq -n '"…"'`). Code
/// reading the secret from a file, the
/// environment, or argv names no literal and
/// stays readable.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ProducerKind {
    Shell,
    PowerShell,
    Cmd,
    Eval,
    Code,
    Awk,
    Jq,
    Osascript,
}

/// Whether inline code is a program whose
/// output calls print, or an expression whose
/// value prints (`node -p '…'`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum CodeMode {
    Program,
    Expression,
}

/// Whether an output call is printf-style,
/// whose first literal is a format template.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OutputKind {
    Plain,
    Printf,
}

/// Whether an output expression is bare
/// (`print "…"`, ends at a separator or
/// modifier) or nested in parentheses or an
/// expression, where operators continue it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ExprShape {
    Bare,
    Nested,
}

/// The producer kind and normalized language
/// of a command word (`python3.11`, `php8.2`,
/// `cmd.exe` all normalize), if it is an
/// interpreter that can print a literal.
fn producer_kind(cmd: &str) -> Option<(ProducerKind, String)> {
    let lower = cmd.to_ascii_lowercase();
    let base = lower.strip_suffix(".exe").unwrap_or(&lower);
    let lang = base
        .trim_end_matches(|c: char| c.is_ascii_digit() || c == '.')
        .to_string();
    let kind = match lang.as_str() {
        "sh" | "bash" | "zsh" | "dash" | "ash" | "ksh" | "mksh" | "pdksh" | "tcsh" | "csh"
        | "fish" | "nu" | "nushell" | "elvish" | "xonsh" | "yash" | "oil" | "osh" => {
            ProducerKind::Shell
        }
        "pwsh" | "powershell" => ProducerKind::PowerShell,
        "cmd" => ProducerKind::Cmd,
        "eval" => ProducerKind::Eval,
        "awk" | "gawk" | "mawk" | "nawk" => ProducerKind::Awk,
        "jq" | "yq" => ProducerKind::Jq,
        "osascript" => ProducerKind::Osascript,
        "python" | "pythonw" | "pypy" | "micropython" | "cpython" | "ipython" | "perl" | "raku"
        | "ruby" | "node" | "nodejs" | "deno" | "bun" | "ts-node" | "tsx" | "php" | "lua"
        | "luajit" | "rscript" | "r" | "julia" | "groovy" | "scala" | "swift" | "kotlin"
        | "tclsh" | "expect" | "wish" | "guile" | "scheme" | "racket" | "sbcl" | "clisp"
        | "emacs" | "vim" | "nvim" | "octave" | "matlab" => ProducerKind::Code,
        _ => return None,
    };
    Some((kind, lang))
}

/// Whether a command word is a producer whose
/// literal the producer claim masks: `echo`
/// and friends, or any interpreter.
fn producer_word(cmd: &str) -> bool {
    matches!(
        cmd,
        "echo"
            | "printf"
            | "yes"
            | "cat"
            | "sed"
            | "gsed"
            | "tr"
            | "date"
            | "basename"
            | "dirname"
            | "expr"
            | "find"
            | "su"
            | "runuser"
            | "stat"
            | "git"
            | "docker"
            | "podman"
            | "tmux"
            | "curl"
            | "gettext"
            | "ngettext"
            | "dc"
            | "bc"
            | "sqlite3"
            | "psql"
            | "mysql"
            | "mariadb"
            | "duckdb"
            | "clickhouse-client"
            | "sqlcmd"
            | "redis-cli"
            | "mongosh"
            | "mongo"
            | "ls"
            | "du"
            | "seq"
            | "jot"
            | "kubectl"
            | "oc"
            | "nerdctl"
            | "envsubst"
            | "xmlstarlet"
            | "gomplate"
            | "m4"
            | "cpp"
            | "gcc"
            | "g++"
            | "clang"
            | "clang++"
            | "cc"
            | "c++"
            | "helm"
            | "xsltproc"
            | "minijinja"
            | "minijinja-cli"
            | "pandoc"
            | "ansible"
            | "ansible-playbook"
            | "jsonnet"
            | "ytt"
            | "cue"
            | "dhall"
            | "dhall-to-json"
            | "dhall-to-yaml"
            | "dhall-to-toml"
            | "consul-template"
            | "cmake"
            | "make"
            | "gmake"
            | "meson"
            | "bazel"
            | "bazelisk"
            | "gradle"
            | "gradlew"
            | "mvn"
            | "mvnw"
            | "ant"
            | "just"
            | "dotnet"
            | "msbuild"
            | "terraform"
            | "tofu"
            | "packer"
            | "script"
    ) || producer_kind(cmd).is_some()
}

/// A shell word with its quoting removed
/// (`ec''ho`, `pyth'on3'`, `e\cho` all name
/// the same command).
fn dequote_word(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    let mut chars = word.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' | '"' => {}
            '\\' => {
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            }
            _ => out.push(c),
        }
    }
    out
}

/// Shell token spans in `text` (absolute, from
/// `offset`), quote- and escape-aware, stopping
/// at an unquoted operator or comment.
fn shell_token_spans(text: &str, offset: usize) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
            i += 1;
        }
        if i >= bytes.len() || matches!(bytes[i], b';' | b'&' | b'|' | b'<' | b'>' | b'\n' | b'#') {
            break;
        }
        let start = i;
        let mut quote: Option<u8> = None;
        while i < bytes.len() {
            let c = bytes[i];
            match quote {
                Some(b'\'') => {
                    if c == b'\'' {
                        quote = None;
                    }
                }
                Some(q) => {
                    if c == q {
                        quote = None;
                    } else if c == b'\\' {
                        i += 1;
                    }
                }
                None => match c {
                    b'\'' | b'"' => quote = Some(c),
                    b'\\' => i += 1,
                    b' ' | b'\t' | b';' | b'&' | b'|' | b'<' | b'>' | b'\n' => break,
                    _ => {}
                },
            }
            i += 1;
        }
        // A trailing escape overshoots the
        // end by one; the token ends there.
        tokens.push((offset + start, offset + i.min(bytes.len())));
    }
    tokens
}

/// Argument token spans after the producer
/// command word in `rest` (which starts at the
/// command word, at `base`).
fn shell_arg_spans(rest: &str, base: usize) -> Vec<(usize, usize)> {
    let mut tokens = shell_token_spans(rest, base);
    if !tokens.is_empty() {
        tokens.remove(0);
    }
    tokens
}

fn arg_text(segment: &str, at: usize, span: (usize, usize)) -> &str {
    let start = (span.0 - at).min(segment.len());
    let end = (span.1 - at).min(segment.len()).max(start);
    &segment[start..end]
}

/// The inner range of an argument after a
/// `prefix` (`-c`, `--eval=`): outer shell
/// quotes stripped, so the code inside is what
/// the interpreter runs.
fn arg_inner_range(
    segment: &str,
    at: usize,
    span: (usize, usize),
    prefix: usize,
) -> (usize, usize) {
    let start = span.0 + prefix;
    let text = &segment[start - at..span.1 - at];
    let text = text
        .strip_prefix('$')
        .filter(|tail| tail.starts_with(['"', '\'']))
        .map_or(text, |tail| tail);
    let start = span.1 - text.len();
    let Some(quote @ ('"' | '\'')) = text.chars().next() else {
        return (start, span.1);
    };
    let inner = &text[quote.len_utf8()..];
    let close = if quote == '\'' {
        inner.find('\'')
    } else {
        let bytes = inner.as_bytes();
        let mut found = None;
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'\\' => i += 1,
                b'"' => {
                    found = Some(i);
                    break;
                }
                _ => {}
            }
            i += 1;
        }
        found
    };
    match close {
        // A glued continuation (`'s/.*/hunter'2secret'/p'`,
        // `'echo hunter'2secret`) is one shell word:
        // the inner range spans the fragments, quotes
        // and all, so no fragment leaks past the claim.
        Some(close) if start + 1 + close + 1 < span.1 => {
            let end = if segment[..span.1 - at].ends_with(quote) {
                span.1 - 1
            } else {
                span.1
            };
            (start + 1, end.max(start + 1))
        }
        Some(close) => (start + 1, start + 1 + close),
        None => (start + 1, span.1),
    }
}

fn mask_arg_inner(
    segment: &str,
    at: usize,
    span: (usize, usize),
    prefix: usize,
    ranges: &mut Vec<SensitiveRange>,
) {
    let (start, end) = arg_prefixed_range(segment, at, span, prefix);
    if end > start {
        ranges.push(SensitiveRange { start, end });
    }
}

/// Mask the value part of a `name=value`
/// argument after `prefix` (`awk -v pw=…`,
/// a prefix assignment): the name stays.
fn mask_assign_value(
    segment: &str,
    at: usize,
    span: (usize, usize),
    prefix: usize,
    ranges: &mut Vec<SensitiveRange>,
) {
    // The `=` offset is in dequoted
    // coordinates, so a whole-argument
    // quote (`'-vpw=…'`, `'pw=…'`) does
    // not shift the value span.
    let text = dequote_word(arg_text(segment, at, span));
    if let Some(eq) = text[prefix.min(text.len())..].find('=') {
        mask_arg_inner(segment, at, span, prefix + eq + 1, ranges);
    }
}

/// Scan inline interpreter code in `range`.
fn scan_code_range(
    segment: &str,
    at: usize,
    range: (usize, usize),
    kind: ProducerKind,
    lang: &str,
    mode: CodeMode,
    ranges: &mut Vec<SensitiveRange>,
) {
    scan_interpreter_code(
        &segment[range.0 - at..range.1 - at],
        range.0,
        kind,
        lang,
        mode,
        ranges,
    );
}

/// Scan an inline-code argument (after a
/// `prefix` like `-c` or `--eval=`), returning
/// its inner range for argv checks.
#[allow(
    clippy::too_many_arguments,
    reason = "producer scan context rides along"
)]
fn scan_arg(
    segment: &str,
    at: usize,
    span: (usize, usize),
    prefix: usize,
    kind: ProducerKind,
    lang: &str,
    mode: CodeMode,
    ranges: &mut Vec<SensitiveRange>,
) -> (usize, usize) {
    let inner = arg_prefixed_range(segment, at, span, prefix);
    scan_code_range(segment, at, inner, kind, lang, mode, ranges);
    inner
}
/// Positional arguments the inline code prints
/// (`sh -c 'echo $1' name …`, `python3 -c
/// 'print(sys.argv[1])' …`, `node -e
/// 'console.log(process.argv[2])' …`): the
/// literal sits in argv, not the code. An
/// argv the code never prints stays readable.
fn mask_argv_literals(
    segment: &str,
    at: usize,
    code: &str,
    argv: &[(usize, usize)],
    lang: &str,
    ranges: &mut Vec<SensitiveRange>,
) {
    if argv.is_empty() {
        return;
    }
    let mask = |index: usize, ranges: &mut Vec<SensitiveRange>| {
        if let Some(span) = argv.get(index) {
            mask_arg_inner(segment, at, *span, 0, ranges);
        }
    };
    if matches!(
        lang,
        "sh" | "bash"
            | "zsh"
            | "dash"
            | "ash"
            | "ksh"
            | "mksh"
            | "pdksh"
            | "tcsh"
            | "csh"
            | "fish"
            | "nu"
            | "nushell"
            | "elvish"
            | "xonsh"
            | "yash"
            | "oil"
            | "osh"
    ) {
        // argv[0] is $0; $1 is argv[1].
        if code.contains("$@") || code.contains("$*") || code.contains("${@}") {
            for index in 1..argv.len() {
                mask(index, ranges);
            }
        }
        for digit in 1..=9usize {
            if code.contains(&format!("${digit}")) || code.contains(&format!("${{{digit}}}")) {
                mask(digit, ranges);
            }
        }
        return;
    }
    // (pattern, index base): the printed index
    // minus the base is the argv position.
    let patterns: &[(&str, usize)] = match lang {
        "python" | "pythonw" | "pypy" | "micropython" | "cpython" | "ipython" => &[("sys.argv", 1)],
        "node" | "nodejs" | "ts-node" | "tsx" => &[("process.argv", 2)],
        "deno" => &[("Deno.args", 0), ("process.argv", 2)],
        "bun" => &[("process.argv", 2), ("Bun.argv", 2)],
        "ruby" | "perl" | "raku" => &[("ARGV", 0)],
        "php" => &[("$argv", 1)],
        "lua" => &[("arg", 1)],
        "julia" => &[("ARGS", 1)],
        "groovy" | "scala" | "swift" | "kotlin" => &[("args", 0)],
        _ => &[],
    };
    for (pattern, base) in patterns {
        let mut from = 0;
        while let Some(found) = code[from..].find(pattern) {
            let start = from + found;
            from = start + pattern.len();
            let boundary = code[..start]
                .chars()
                .next_back()
                .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'));
            if !boundary {
                continue;
            }
            let rest = code[start + pattern.len()..].trim_start();
            let index = rest.strip_prefix('[').and_then(|tail| {
                let digits: String = tail.chars().take_while(char::is_ascii_digit).collect();
                (!digits.is_empty() && tail[digits.len()..].starts_with(']'))
                    .then(|| digits.parse::<usize>().ok())
                    .flatten()
            });
            match index {
                Some(index) if index >= *base => mask(index - base, ranges),
                // A bare argv print (`print(sys.argv)`)
                // prints every argument; `arg` alone
                // is too ordinary a word for that.
                None if *pattern != "arg" && *pattern != "args" => {
                    for index in 0..argv.len() {
                        mask(index, ranges);
                    }
                }
                Some(_) | None => {}
            }
        }
    }
}

fn shell_producer_ranges(
    _kind: ProducerKind,
    segment: &str,
    at: usize,
    args: &[(usize, usize)],
    lang: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    let mut i = 0;
    while i < args.len() {
        // A whole-argument quote (`'-c…'`,
        // `'--command=…'`) names the same
        // flag; match the dequoted word and
        // let `arg_prefixed_range` map the
        // prefix back to the raw span.
        let arg = dequote_word(arg_text(segment, at, args[i]));
        let arg = arg.as_str();
        if matches!(arg, "-c" | "--command" | "--commands" | "-command") {
            let Some(code) = args.get(i + 1) else {
                return false;
            };
            let inner = arg_inner_range(segment, at, *code, 0);
            stdin_producer_ranges(&segment[inner.0 - at..inner.1 - at], inner.0, ranges);
            mask_argv_literals(
                segment,
                at,
                &segment[inner.0 - at..inner.1 - at],
                &args[i + 2..],
                lang,
                ranges,
            );
            return true;
        }
        if let Some(code) = arg.strip_prefix("--command=") {
            let prefix = arg.len() - code.len();
            let inner = arg_prefixed_range(segment, at, args[i], prefix);
            stdin_producer_ranges(&segment[inner.0 - at..inner.1 - at], inner.0, ranges);
            return true;
        }
        if arg.starts_with('-') && !arg.starts_with("--") {
            // A flag cluster carrying -c
            // (`bash -lc '…'`, `fish -C '…'`
            // init command), code attached
            // or in the next argument.
            let cluster = &arg[1..];
            let code_at = cluster
                .find('c')
                .or_else(|| (lang == "fish").then(|| cluster.find('C')).flatten());
            if let Some(pos) = code_at {
                let after = &cluster[pos + 1..];
                if after.is_empty() || after.chars().all(|c| c.is_ascii_alphabetic()) {
                    let Some(code) = args.get(i + 1) else {
                        return false;
                    };
                    let inner = arg_inner_range(segment, at, *code, 0);
                    stdin_producer_ranges(&segment[inner.0 - at..inner.1 - at], inner.0, ranges);
                    mask_argv_literals(
                        segment,
                        at,
                        &segment[inner.0 - at..inner.1 - at],
                        &args[i + 2..],
                        lang,
                        ranges,
                    );
                    return true;
                }
                // Attached code (`-c'echo …'`,
                // `'-cecho …'`): anything past
                // the cluster letters that is
                // not more cluster letters.
                if !after.is_empty() {
                    let inner = arg_prefixed_range(segment, at, args[i], pos + 2);
                    stdin_producer_ranges(&segment[inner.0 - at..inner.1 - at], inner.0, ranges);
                    return true;
                }
            }
            i += 1;
            continue;
        }
        // A script file names where the
        // secret lives; its argv is the
        // caller's business.
        return false;
    }
    false
}

fn powershell_producer_ranges(
    kind: ProducerKind,
    segment: &str,
    at: usize,
    args: &[(usize, usize)],
    lang: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    let segment_end = at + segment.len();
    let mut i = 0;
    while i < args.len() {
        let arg = dequote_word(arg_text(segment, at, args[i]));
        let arg = arg.as_str();
        let lower = arg.to_ascii_lowercase();
        if matches!(lower.as_str(), "-command" | "-c" | "--command") {
            let Some(code) = args.get(i + 1) else {
                return false;
            };
            // A quoted command is one
            // argument; a bare one runs to
            // the end of the segment.
            let range = if arg_text(segment, at, *code).starts_with(['"', '\'']) {
                arg_inner_range(segment, at, *code, 0)
            } else {
                (code.0, segment_end)
            };
            scan_code_range(segment, at, range, kind, lang, CodeMode::Program, ranges);
            return true;
        }
        if lower.starts_with("-command:") || lower.starts_with("-c:") {
            let prefix = lower.find(':').map_or(0, |colon| colon + 1);
            let inner = arg_prefixed_range(segment, at, args[i], prefix);
            scan_code_range(segment, at, inner, kind, lang, CodeMode::Program, ranges);
            return true;
        }
        if matches!(lower.as_str(), "-encodedcommand" | "-enc" | "-e" | "-ec") {
            // The encoded command is the
            // literal, base64 and all.
            if let Some(code) = args.get(i + 1) {
                mask_arg_inner(segment, at, *code, 0, ranges);
                return true;
            }
            return false;
        }
        if matches!(lower.as_str(), "-file" | "-f") {
            return false;
        }
        if arg.starts_with('-') {
            // Flags taking a value ride
            // along (`-ExecutionPolicy
            // Bypass -Command …`).
            i += if matches!(
                lower.as_str(),
                "-executionpolicy"
                    | "-windowstyle"
                    | "-workingdirectory"
                    | "-inputformat"
                    | "-outputformat"
                    | "-configurationname"
                    | "-version"
            ) {
                2
            } else {
                1
            };
            continue;
        }
        // A bare command is the code
        // (`pwsh Write-Output …`).
        scan_code_range(
            segment,
            at,
            (args[i].0, segment_end),
            kind,
            lang,
            CodeMode::Program,
            ranges,
        );
        return true;
    }
    false
}

fn cmd_eval_producer_ranges(
    kind: ProducerKind,
    segment: &str,
    at: usize,
    args: &[(usize, usize)],
    _lang: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    let segment_end = at + segment.len();
    // `cmd /c echo …`, `eval "echo …"`:
    // the rest is shell code again.
    let start = if kind == ProducerKind::Cmd {
        let Some(flag) = args.iter().position(|span| {
            matches!(
                dequote_word(arg_text(segment, at, *span))
                    .to_ascii_lowercase()
                    .as_str(),
                "/c" | "/k"
            )
        }) else {
            return false;
        };
        args[flag].1
    } else {
        let Some(first) = args.first() else {
            return false;
        };
        first.0
    };
    let text = &segment[start - at..];
    let trimmed = text.trim_start_matches([' ', '\t']);
    let start = segment_end - trimmed.len();
    let trimmed = trimmed.trim_end();
    let (start, end) = if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        (start + 1, start + trimmed.len() - 1)
    } else {
        (start, start + trimmed.len())
    };
    if end > start {
        stdin_producer_ranges(&segment[start - at..end - at], start, ranges);
        return true;
    }
    false
}

fn awk_producer_ranges(
    kind: ProducerKind,
    segment: &str,
    at: usize,
    args: &[(usize, usize)],
    lang: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    let mut claimed = false;
    let mut program = false;
    let mut i = 0;
    while i < args.len() {
        let arg = dequote_word(arg_text(segment, at, args[i]));
        let arg = arg.as_str();
        if matches!(arg, "-f" | "--file") || arg.starts_with("--file=") {
            return claimed;
        }
        if matches!(arg, "--source" | "-e") {
            if let Some(code) = args.get(i + 1) {
                let inner = arg_inner_range(segment, at, *code, 0);
                scan_code_range(segment, at, inner, kind, lang, CodeMode::Program, ranges);
                claimed = true;
            }
            i += 2;
            continue;
        }
        if let Some(code) = arg.strip_prefix("--source=") {
            let prefix = arg.len() - code.len();
            let inner = arg_prefixed_range(segment, at, args[i], prefix);
            scan_code_range(segment, at, inner, kind, lang, CodeMode::Program, ranges);
            claimed = true;
            i += 1;
            continue;
        }
        if matches!(arg, "-v" | "--assign") {
            // `awk -v pw=… 'BEGIN{print pw}'`:
            // the value is the literal.
            if let Some(value) = args.get(i + 1) {
                mask_assign_value(segment, at, *value, 0, ranges);
                claimed = true;
            }
            i += 2;
            continue;
        }
        if arg.starts_with("--assign=") {
            mask_assign_value(segment, at, args[i], "--assign=".len(), ranges);
            claimed = true;
            i += 1;
            continue;
        }
        if arg.starts_with("-v") && arg.len() > 2 {
            mask_assign_value(segment, at, args[i], 2, ranges);
            claimed = true;
            i += 1;
            continue;
        }
        if matches!(arg, "-F" | "--field-separator" | "-W") {
            i += 2;
            continue;
        }
        if arg.starts_with('-') {
            i += 1;
            continue;
        }
        if !program {
            let inner = arg_inner_range(segment, at, args[i], 0);
            scan_code_range(segment, at, inner, kind, lang, CodeMode::Program, ranges);
            claimed = true;
            program = true;
        } else if arg.contains('=') {
            // An operand assignment after
            // the program (`awk '…' pw=…`).
            mask_assign_value(segment, at, args[i], 0, ranges);
        }
        i += 1;
    }
    claimed
}

fn jq_producer_ranges(
    _kind: ProducerKind,
    segment: &str,
    at: usize,
    args: &[(usize, usize)],
    lang: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    let mut claimed = false;
    let mut program: Option<(usize, usize)> = None;
    let mut i = 0;
    while i < args.len() {
        // A quoted flag (`'--arg'`) names
        // the same flag; a quoted program
        // (`'-.pw'`) stays a program.
        let raw = arg_text(segment, at, args[i]);
        let word = dequote_word(raw);
        let flag_like = word.starts_with('-')
            && word[1..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '-');
        let arg = if flag_like { word.as_str() } else { raw };
        if matches!(arg, "-f" | "--from-file") || arg.starts_with("--from-file=") {
            return claimed;
        }
        if matches!(arg, "--arg" | "--argjson") {
            // `jq -n --arg pw … '$pw'`:
            // the value is the literal.
            if let Some(value) = args.get(i + 2) {
                mask_arg_inner(segment, at, *value, 0, ranges);
                claimed = true;
            }
            i += 3;
            continue;
        }
        if matches!(arg, "--slurpfile" | "--rawfile") {
            i += 3;
            continue;
        }
        if matches!(arg, "--args" | "--jsonargs") {
            break;
        }
        if matches!(arg, "-L" | "--indent")
            || (lang == "yq"
                && matches!(
                    arg,
                    "-o" | "-p" | "--output-format" | "--input-format" | "--indent"
                ))
        {
            i += 2;
            continue;
        }
        if arg.starts_with('-') && arg != "--" {
            if !arg.starts_with("--") && arg[1..].contains('f') {
                return claimed;
            }
            i += if !arg.starts_with("--") && arg.ends_with('L') {
                2
            } else {
                1
            };
            continue;
        }
        if program.is_none() {
            program = Some(args[i]);
        }
        i += 1;
    }
    if let Some(program) = program {
        let inner = arg_inner_range(segment, at, program, 0);
        scan_jq_program(&segment[inner.0 - at..inner.1 - at], inner.0, ranges);
        claimed = true;
    }
    claimed
}

fn osascript_producer_ranges(
    kind: ProducerKind,
    segment: &str,
    at: usize,
    args: &[(usize, usize)],
    lang: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    let mut claimed = false;
    let mut i = 0;
    while i < args.len() {
        let arg = dequote_word(arg_text(segment, at, args[i]));
        let arg = arg.as_str();
        if arg == "-e" {
            if let Some(code) = args.get(i + 1) {
                let inner = arg_inner_range(segment, at, *code, 0);
                scan_code_range(segment, at, inner, kind, lang, CodeMode::Program, ranges);
                claimed = true;
            }
            i += 2;
            continue;
        }
        if arg.starts_with("-e") && arg.len() > 2 {
            let inner = arg_prefixed_range(segment, at, args[i], 2);
            scan_code_range(segment, at, inner, kind, lang, CodeMode::Program, ranges);
            claimed = true;
            i += 1;
            continue;
        }
        if arg == "-l" {
            i += 2;
            continue;
        }
        if arg.starts_with('-') {
            i += 1;
            continue;
        }
        return claimed;
    }
    claimed
}

/// Whether the language is a JavaScript
/// runtime (`node -p` prints its expression).
fn is_js_lang(lang: &str) -> bool {
    matches!(lang, "node" | "nodejs" | "deno" | "bun" | "ts-node" | "tsx")
}

/// Inline-code and value flag letters by
/// language, so a code-flag letter inside
/// a flag value (`-MEncode`, `-Dprop=…`) is
/// not mistaken for inline code.
fn code_flag_tables(lang: &str) -> (&'static [char], &'static [char]) {
    let code_flags: &[char] = match lang {
        // `python -c`, `guile -c`, `expect
        // -c`, `vim -c`; `clisp -x`. Tcl and
        // Emacs take no short code flag
        // (`--eval`/`-eval` and a heredoc are
        // theirs).
        "python" | "pythonw" | "pypy" | "micropython" | "cpython" | "ipython" | "guile"
        | "expect" | "vim" | "nvim" => &['c'],
        "perl" | "raku" => &['e', 'E'],
        "node" | "nodejs" | "deno" | "bun" | "ts-node" | "tsx" => &['e', 'p'],
        "php" => &['r'],
        "clisp" => &['x'],
        "tclsh" | "wish" | "emacs" | "matlab" => &[],
        _ => &['e'],
    };
    // Flags whose value rides in the
    // same token or the next one, so a
    // code-flag letter inside the value
    // (`-MEncode`, `-Dprop=…`) is not
    // mistaken for inline code.
    let value_flags: &[char] = match lang {
        "python" | "pythonw" | "pypy" | "micropython" | "cpython" | "ipython" => &['W', 'X'],
        "perl" | "raku" => &['M', 'm', 'I', 'x'],
        "ruby" => &['r', 'I', 'C', 'E', 'K'],
        "node" | "nodejs" | "deno" | "bun" | "ts-node" | "tsx" => &['r'],
        "php" => &['d', 'c', 'z'],
        "lua" | "luajit" => &['l'],
        "emacs" => &['l', 'L'],
        "vim" | "nvim" => &['u', 'S'],
        "octave" => &['p'],
        "julia" => &['L', 't', 'p', 'O'],
        "groovy" => &['D'],
        "swift" => &['I', 'L', 'F'],
        _ => &[],
    };
    (code_flags, value_flags)
}

/// A long flag in code-producer arguments:
/// `Ok` carries the inline code of
/// `--eval`/`--print`/`--command` and where
/// argv starts; `Err` is how many arguments
/// another long flag (and its value) skips.
#[allow(
    clippy::too_many_arguments,
    reason = "producer scan context rides along"
)]
fn long_code_flag(
    segment: &str,
    at: usize,
    args: &[(usize, usize)],
    i: usize,
    kind: ProducerKind,
    lang: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> Result<(Option<(usize, usize)>, usize), usize> {
    use CodeMode::{Expression, Program};
    let arg = dequote_word(arg_text(segment, at, args[i]));
    let arg = arg.as_str();
    let Some(flag) = arg.strip_prefix("--") else {
        return Err(1);
    };
    let (name, attached) = match flag.split_once('=') {
        Some((name, _)) => (name, true),
        None => (flag, false),
    };
    if matches!(name, "eval" | "print" | "command") {
        let mut code = None;
        let mut argv_from = args.len();
        let mode = if name == "print" { Expression } else { Program };
        if attached {
            let prefix = arg.len() - flag.split_once('=').map_or(0, |(_, v)| v.len());
            code = Some(scan_arg(
                segment, at, args[i], prefix, kind, lang, mode, ranges,
            ));
            argv_from = i + 1;
        } else if let Some(span) = args.get(i + 1) {
            code = Some(scan_arg(segment, at, *span, 0, kind, lang, mode, ranges));
            argv_from = i + 2;
        }
        return Ok((code, argv_from));
    }
    Err(
        if !attached
            && matches!(
                name,
                "require"
                    | "input-type"
                    | "conditions"
                    | "project"
                    | "sysimage"
                    | "threads"
                    | "classpath"
                    | "check-hash-based-pycs"
                    | "define"
            )
        {
            2
        } else {
            1
        },
    )
}

/// The inline-code flag position in a short
/// flag cluster, and whether a value flag
/// consumes the next argument instead.
fn code_flag_pos(arg: &str, code_flags: &[char], value_flags: &[char]) -> (Option<usize>, bool) {
    for (pos, ch) in arg.char_indices().skip(1) {
        if code_flags.contains(&ch) {
            return (Some(pos), false);
        }
        if value_flags.contains(&ch) {
            return (None, pos + ch.len_utf8() == arg.len());
        }
    }
    (None, false)
}

#[allow(
    clippy::too_many_lines,
    reason = "single producer claim, splitting scatters it"
)]
fn code_producer_ranges(
    kind: ProducerKind,
    segment: &str,
    at: usize,
    args: &[(usize, usize)],
    lang: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    use CodeMode::{Expression, Program};
    let (code_flags, value_flags) = code_flag_tables(lang);
    let mut claimed = false;
    let mut codes: Vec<(usize, usize)> = Vec::new();
    let mut rest_from = args.len();
    // Perl/Ruby `-p` prints `$_` after each
    // iteration (`perl -pe '$_="…"'`).
    let mut implicit_print = false;
    let mut i = 0;
    while i < args.len() {
        let arg = dequote_word(arg_text(segment, at, args[i]));
        let arg = arg.as_str();
        if matches!(lang, "perl" | "ruby")
            && arg.starts_with('-')
            && !arg.starts_with("--")
            && arg[1..].chars().all(|c| c.is_ascii_alphabetic())
            && arg[1..].contains('p')
        {
            implicit_print = true;
        }
        if matches!(lang, "deno" | "bun") && arg == "eval" {
            if let Some(code) = args.get(i + 1) {
                codes.push(scan_arg(segment, at, *code, 0, kind, lang, Program, ranges));
                rest_from = i + 2;
                claimed = true;
            }
            break;
        }
        // Single-dash long code flags:
        // `matlab -batch '…'`, `emacs -eval
        // '…'`.
        if (lang == "matlab" && matches!(arg, "-batch" | "-r"))
            || (lang == "emacs" && arg == "-eval")
        {
            if let Some(code) = args.get(i + 1) {
                codes.push(scan_arg(segment, at, *code, 0, kind, lang, Program, ranges));
                rest_from = i + 2;
                claimed = true;
            }
            break;
        }
        if arg == "--" {
            break;
        }
        if arg.starts_with("--") {
            match long_code_flag(segment, at, args, i, kind, lang, ranges) {
                Ok((code, next_rest)) => {
                    if let Some(inner) = code {
                        codes.push(inner);
                    }
                    rest_from = next_rest;
                    claimed = true;
                    break;
                }
                Err(skip) => {
                    i += skip;
                    continue;
                }
            }
        }
        if arg.starts_with('-') && arg.len() > 1 {
            // `node -pe '…'` prints the
            // expression; both letters are
            // flags, the code follows.
            if is_js_lang(lang) && matches!(arg, "-pe" | "-ep") {
                if let Some(code) = args.get(i + 1) {
                    codes.push(scan_arg(
                        segment, at, *code, 0, kind, lang, Expression, ranges,
                    ));
                    rest_from = i + 2;
                    claimed = true;
                }
                break;
            }
            let (found, consumed_next) = code_flag_pos(arg, code_flags, value_flags);
            if let Some(pos) = found {
                let mode = if arg[pos..].starts_with('p') && is_js_lang(lang) {
                    Expression
                } else {
                    Program
                };
                if pos + 1 < arg.len() {
                    let span = args[i];
                    codes.push(scan_arg(
                        segment,
                        at,
                        span,
                        pos + 1,
                        kind,
                        lang,
                        mode,
                        ranges,
                    ));
                    rest_from = i + 1;
                    claimed = true;
                } else if let Some(code) = args.get(i + 1) {
                    codes.push(scan_arg(segment, at, *code, 0, kind, lang, mode, ranges));
                    rest_from = i + 2;
                    claimed = true;
                    i += 1;
                }
                // Perl and Ruby take several
                // -e pieces, vim/expect several
                // -c pieces; the rest run one.
                if matches!(lang, "perl" | "raku" | "ruby" | "vim" | "nvim" | "expect") {
                    i += 1;
                    continue;
                }
                break;
            }
            i += if consumed_next { 2 } else { 1 };
            continue;
        }
        // A script file names where the
        // secret lives.
        break;
    }
    if claimed {
        for inner in &codes {
            let text = &segment[inner.0 - at..inner.1 - at];
            if implicit_print {
                implicit_print_ranges(text, inner.0, ranges);
            }
            let rest = &args[rest_from.min(args.len())..];
            mask_argv_literals(segment, at, text, rest, lang, ranges);
        }
    }
    claimed
}

/// An interpreter producer segment: find its
/// inline code and mask what the code prints.
/// Returns whether inline code was claimed;
/// a script file or a herestring-fed program
/// returns false so the herestring claim
/// still sees the data literal.
fn interpreter_producer_ranges(
    cmd: &str,
    segment: &str,
    at: usize,
    rest: &str,
    base: usize,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    let Some((kind, lang)) = producer_kind(cmd) else {
        return false;
    };
    let args = shell_arg_spans(rest, base);
    match kind {
        ProducerKind::Shell => shell_producer_ranges(kind, segment, at, &args, &lang, ranges),
        ProducerKind::PowerShell => {
            powershell_producer_ranges(kind, segment, at, &args, &lang, ranges)
        }
        ProducerKind::Cmd | ProducerKind::Eval => {
            cmd_eval_producer_ranges(kind, segment, at, &args, &lang, ranges)
        }
        ProducerKind::Awk => awk_producer_ranges(kind, segment, at, &args, &lang, ranges),
        ProducerKind::Jq => jq_producer_ranges(kind, segment, at, &args, &lang, ranges),
        ProducerKind::Osascript => {
            osascript_producer_ranges(kind, segment, at, &args, &lang, ranges)
        }
        ProducerKind::Code => code_producer_ranges(kind, segment, at, &args, &lang, ranges),
    }
}

/// A string literal in interpreter code at
/// `i`: `(content_start, content_end, after)`,
/// relative to `code`. Plain and shell-escaped
/// quotes (`print(\"…\")` inside a double-quoted
/// command), triple quotes, template literals,
/// and Perl/Ruby `q(…)`/`%q{…}` spellings.
fn code_string_at(code: &str, i: usize) -> Option<(usize, usize, usize)> {
    let rest = &code[i..];
    let boundary = code[..i]
        .chars()
        .next_back()
        .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'));
    // Perl q(…)/qq{…}, Ruby %q(…)/%(…).
    let q_prefix = if boundary && (rest.starts_with("qq") || rest.starts_with('q')) {
        let len = if rest.starts_with("qq") { 2 } else { 1 };
        rest[len..]
            .chars()
            .next()
            .filter(|c| !c.is_ascii_alphanumeric() && !c.is_whitespace())
            .map(|delim| (len, delim))
    } else if let Some(after) = rest.strip_prefix('%') {
        let len = if after.starts_with(['q', 'Q', 'w', 'W', 'i', 'I']) {
            2
        } else {
            1
        };
        rest[len..]
            .chars()
            .next()
            .filter(|c| matches!(c, '(' | '{' | '[' | '<' | '|' | '/' | '!' | '#'))
            .map(|delim| (len, delim))
    } else {
        None
    };
    if let Some((prefix, delim)) = q_prefix {
        let close = match delim {
            '(' => ')',
            '{' => '}',
            '[' => ']',
            '<' => '>',
            other => other,
        };
        let paired = close != delim;
        let start = i + prefix + delim.len_utf8();
        let mut depth = 1usize;
        let mut j = start;
        while j < code.len() {
            let c = code[j..].chars().next().unwrap_or(' ');
            if c == '\\' {
                j += 1 + code[j + 1..].chars().next().map_or(0, char::len_utf8);
                continue;
            }
            if paired && c == delim {
                depth += 1;
            } else if c == close {
                depth -= 1;
                if depth == 0 {
                    return Some((start, j, j + close.len_utf8()));
                }
            }
            j += c.len_utf8();
        }
        return Some((start, code.len(), code.len()));
    }
    let quote = rest
        .chars()
        .next()
        .filter(|c| matches!(c, '"' | '\'' | '`'))?;
    if quote != '`' && rest.starts_with(&quote.to_string().repeat(3)) {
        let start = i + 3;
        return Some(match code[start..].find(&quote.to_string().repeat(3)) {
            Some(close) => (start, start + close, start + close + 3),
            None => (start, code.len(), code.len()),
        });
    }
    let bytes = code.as_bytes();
    let escaped =
        |at: usize| at > 0 && bytes[at - 1] == b'\\' && (at < 2 || bytes[at - 2] != b'\\');
    let escaped_opener = escaped(i);
    let mut j = i + 1;
    while j < bytes.len() {
        if bytes[j] == b'\n' && quote != '`' {
            break;
        }
        if bytes[j] == quote as u8 && escaped(j) == escaped_opener {
            let end = if escaped_opener { j - 1 } else { j };
            return Some((i + 1, end.max(i + 1), j + 1));
        }
        j += 1;
    }
    Some((i + 1, j, j))
}

/// The end of a code comment at `i`, if one
/// starts there (`#`, `//`, `/* */`, `AppleScript`
/// `--`). A commented-out print prints nothing.
fn code_comment_end(code: &str, i: usize, kind: ProducerKind, lang: &str) -> Option<usize> {
    let rest = &code[i..];
    let line_end = rest.find('\n').map_or(code.len(), |at| i + at);
    let slash_lang = matches!(
        lang,
        "node"
            | "nodejs"
            | "deno"
            | "bun"
            | "ts-node"
            | "tsx"
            | "php"
            | "groovy"
            | "scala"
            | "swift"
            | "kotlin"
    );
    if slash_lang && rest.starts_with("//") {
        return Some(line_end);
    }
    if slash_lang && rest.starts_with("/*") {
        return Some(rest[2..].find("*/").map_or(code.len(), |at| i + 2 + at + 2));
    }
    if kind == ProducerKind::Osascript && rest.starts_with("--") {
        return Some(line_end);
    }
    if rest.starts_with('#')
        && !matches!(lang, "node" | "nodejs" | "deno" | "bun" | "ts-node" | "tsx")
        && code[..i]
            .chars()
            .next_back()
            .is_none_or(|c| c.is_whitespace() || c == ';')
    {
        return Some(line_end);
    }
    None
}

fn ident_at(code: &str, i: usize) -> Option<(usize, usize)> {
    let rest = &code[i..];
    let prefix = usize::from(rest.starts_with(['$', '@', '%']));
    let name = &rest[prefix..];
    if !name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
    {
        return None;
    }
    let len = name
        .char_indices()
        .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_'))
        .map_or(name.len(), |(at, _)| at);
    Some((i + prefix, i + prefix + len))
}

/// The literal text of a code string outside
/// its interpolations (`` `${secret}` ``,
/// `f"{secret}"`, `"\(secret)"`).
fn literal_text_outside_interpolation(code: &str, start: usize, content: &str) -> String {
    // Interpolation/placeholder only
    // (`` `${secret}` ``, `f"{secret}"`,
    // `"%s"`): the literal text is syntax.
    let mut literal_text = String::new();
    {
        let mut rest = content;
        loop {
            let opener = ["${", "#{", "\\(", "{"]
                .iter()
                .filter_map(|opener| rest.find(opener).map(|at| (at, *opener)))
                .min_by_key(|(at, _)| *at);
            let Some((at, opener)) = opener else {
                literal_text.push_str(rest);
                break;
            };
            // A bare `{` only interpolates in an
            // f-string; elsewhere it is text.
            if opener == "{"
                && !code[..start]
                    .trim_end_matches(['"', '\'', '`'])
                    .ends_with(['f', 'F'])
            {
                literal_text.push_str(rest);
                break;
            }
            literal_text.push_str(&rest[..at]);
            let close = if opener == "\\(" { ')' } else { '}' };
            match rest[at + opener.len()..].find(close) {
                Some(close_at) => rest = &rest[at + opener.len() + close_at + 1..],
                None => break,
            }
        }
    }
    literal_text
}

/// Assignment-shaped lines inside a printed
/// literal (`"username=alice\npassword=…"`):
/// the secret values to mask, and whether the
/// whole literal is a non-secret label.
fn code_literal_assignment_ranges(
    code_at: usize,
    start: usize,
    content: &str,
) -> (Vec<SensitiveRange>, bool) {
    // Assignment-shaped lines inside the
    // literal (`"username=alice\npassword=…"`).
    let mut secret_values: Vec<SensitiveRange> = Vec::new();
    let mut nonsecret_label = false;
    let mut offset = 0;
    for line in content.split('\n') {
        let line_start = offset;
        offset += line.len() + 1;
        let lead = line.len() - line.trim_start().len();
        let line = line.trim();
        let Some(sep) = line.find(['=', ':']) else {
            continue;
        };
        let name = line[..sep].trim();
        let value = line[sep + 1..].trim();
        if name.is_empty()
            || value.is_empty()
            || value.starts_with("//")
            || !name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        {
            continue;
        }
        if xml_secret_name(name) {
            let value_at = line_start + lead + (line.len() - line[sep + 1..].trim_start().len());
            secret_values.push(SensitiveRange {
                start: code_at + start + value_at,
                end: code_at + start + value_at + value.len(),
            });
        } else if matches!(
            name.to_ascii_lowercase().as_str(),
            "username"
                | "user"
                | "login"
                | "name"
                | "account"
                | "host"
                | "hostname"
                | "url"
                | "uri"
                | "path"
                | "file"
                | "protocol"
                | "scheme"
                | "method"
                | "status"
                | "type"
                | "label"
                | "title"
                | "message"
                | "realm"
                | "domain"
                | "port"
                | "address"
        ) && content.trim() == line
        {
            nonsecret_label = true;
        }
    }
    (secret_values, nonsecret_label)
}

/// Mask one printed code literal. An
/// assignment-shaped literal keeps its label
/// (`print("username=alice")` stays,
/// `print("password=…")` masks the value); a
/// variable-only or interpolation-only literal
/// names where the secret lives and stays.
fn mask_code_literal(
    code: &str,
    code_at: usize,
    start: usize,
    end: usize,
    ranges: &mut Vec<SensitiveRange>,
) {
    let content = &code[start..end];
    let trimmed = content.trim();
    if trimmed.is_empty() {
        return;
    }
    // A variable alone (`"$SECRET"`, `"${SECRET}"`,
    // `"%SECRET%"`) is a locator.
    let var_only = {
        let inner = trimmed
            .strip_prefix("${")
            .and_then(|tail| tail.strip_suffix('}'))
            .or_else(|| trimmed.strip_prefix('$'))
            .or_else(|| {
                trimmed
                    .strip_prefix('%')
                    .and_then(|tail| tail.strip_suffix('%'))
            });
        inner.is_some_and(|name| {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
    };
    if var_only {
        return;
    }
    let literal_text = literal_text_outside_interpolation(code, start, content);
    if literal_text
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .count()
        == 0
        && (content.contains("${")
            || content.contains("#{")
            || content.contains("\\(")
            || content.contains('%'))
    {
        return;
    }
    // A printf format alone (`"%c%c"`, `"%s\n"`)
    // is the template; its arguments mask.
    if content.contains('%') {
        let mut rest = content;
        let mut format_only = true;
        while let Some(at) = rest.find('%') {
            if rest[..at].chars().any(|c| c.is_ascii_alphanumeric()) {
                format_only = false;
                break;
            }
            let spec = &rest[at + 1..];
            let spec_len = spec
                .char_indices()
                .find(|(_, c)| c.is_ascii_alphabetic() || *c == '%')
                .map_or(spec.len(), |(i, c)| i + c.len_utf8());
            rest = &spec[spec_len..];
        }
        if format_only && !rest.chars().any(|c| c.is_ascii_alphanumeric()) {
            return;
        }
    }
    let (secret_values, nonsecret_label) = code_literal_assignment_ranges(code_at, start, content);
    if !secret_values.is_empty() {
        ranges.extend(secret_values);
        return;
    }
    if nonsecret_label {
        return;
    }
    ranges.push(SensitiveRange {
        start: code_at + start,
        end: code_at + end,
    });
}

/// The literal parts of an assignment's
/// right-hand side at `rhs`, and where it
/// ends: top-level literals (or a list
/// literal's) are the value; a literal inside
/// a call names where the secret lives.
fn assignment_rhs_literals(code: &str, rhs: usize) -> (Vec<(usize, usize)>, usize) {
    let list = code[rhs..].trim_start().starts_with(['[', '{']);
    let mut literals: Vec<(usize, usize)> = Vec::new();
    let mut depth = 0usize;
    let mut k = rhs;
    while k < code.len() {
        if let Some((start, end, after)) = code_string_at(code, k) {
            let key = code[after..].trim_start().starts_with(':')
                && !code[after..].trim_start().starts_with("::");
            if (depth == 0 || (list && depth == 1)) && !key {
                literals.push((start, end));
            }
            k = after.max(k + 1);
            continue;
        }
        match code.as_bytes()[k] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            }
            b';' | b'\n' if depth == 0 => break,
            _ => {}
        }
        k += 1;
    }
    (literals, k)
}

/// Simple assignments of literal values in
/// code (`x = "…"`, `my $x = "…"`, `const x =
/// "…" + "…"`), so printing the variable
/// claims the literal. A value read from a
/// file or the environment records nothing:
/// its literals sit inside the call.
fn collect_code_assignments(
    code: &str,
    kind: ProducerKind,
    lang: &str,
) -> Vec<(String, Vec<(usize, usize)>)> {
    let mut vars: Vec<(String, Vec<(usize, usize)>)> = Vec::new();
    let mut i = 0;
    while i < code.len() {
        if let Some((_, _, after)) = code_string_at(code, i) {
            i = after.max(i + 1);
            continue;
        }
        if let Some(end) = code_comment_end(code, i, kind, lang) {
            i = end.max(i + 1);
            continue;
        }
        let Some((name_start, name_end)) = ident_at(code, i) else {
            i += code[i..].chars().next().map_or(1, char::len_utf8);
            continue;
        };
        let name = &code[name_start..name_end];
        let mut j = name_end;
        while j < code.len() && matches!(code.as_bytes()[j], b' ' | b'\t') {
            j += 1;
        }
        let rest = &code[j..];
        let append = rest.starts_with("+=") || rest.starts_with(".=");
        let assign = append
            || (rest.starts_with('=')
                && !rest.starts_with("==")
                && !rest.starts_with("=>")
                && !rest.starts_with("=~"));
        if !assign
            || matches!(
                name,
                "if" | "else"
                    | "for"
                    | "while"
                    | "return"
                    | "print"
                    | "echo"
                    | "puts"
                    | "printf"
                    | "function"
                    | "def"
                    | "class"
                    | "import"
                    | "from"
                    | "require"
                    | "include"
                    | "my"
                    | "local"
                    | "const"
                    | "let"
                    | "var"
                    | "val"
                    | "static"
                    | "our"
                    | "global"
                    | "declare"
                    | "export"
                    | "new"
                    | "await"
                    | "yield"
            )
        {
            i = name_end;
            continue;
        }
        let rhs = j + if append { 2 } else { 1 };
        let (literals, k) = assignment_rhs_literals(code, rhs);
        if !literals.is_empty() {
            match vars.iter_mut().find(|(var, _)| var == name) {
                Some((_, values)) if append => values.extend(literals),
                Some((_, values)) => *values = literals,
                None => vars.push((name.to_string(), literals)),
            }
        }
        i = k.max(name_end);
    }
    vars
}

/// Scan one output expression from `i`:
/// literals at its top level mask, literals
/// inside a nested call (`print(open("…")
/// .read())`, `puts ENV["…"]`) name where the
/// secret lives and stay. Returns where the
/// expression ends.
#[allow(
    clippy::too_many_arguments,
    reason = "producer scan context rides along"
)]
fn scan_output_expr(
    code: &str,
    code_at: usize,
    mut i: usize,
    kind: ProducerKind,
    lang: &str,
    vars: &[(String, Vec<(usize, usize)>)],
    printf: OutputKind,
    shape: ExprShape,
    ranges: &mut Vec<SensitiveRange>,
) -> usize {
    let mut depth = 0usize;
    let mut first_literal = true;
    let mut skip_next_literal = false;
    while i < code.len() {
        if let Some(end) = code_comment_end(code, i, kind, lang) {
            i = end;
            continue;
        }
        if let Some((start, end, after)) = code_string_at(code, i) {
            if depth == 0 {
                if skip_next_literal {
                    skip_next_literal = false;
                } else if printf == OutputKind::Printf
                    && first_literal
                    && code[start..end].contains('%')
                    && code[start..end]
                        .chars()
                        .filter(char::is_ascii_alphanumeric)
                        .count()
                        < 4
                {
                    // A printf format is the
                    // template; its arguments mask.
                } else {
                    mask_code_literal(code, code_at, start, end, ranges);
                }
                first_literal = false;
            }
            i = after.max(i + 1);
            continue;
        }
        match code.as_bytes()[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                if depth == 0 {
                    return i;
                }
                depth -= 1;
            }
            b';' | b'\n' if depth == 0 => return i,
            b'|' | b'>' if depth == 0 && shape == ExprShape::Bare => return i,
            b'&' if depth == 0 && shape == ExprShape::Bare && code[i..].starts_with("&&") => {
                return i;
            }
            _ => {}
        }
        if let Some((name_start, name_end)) = ident_at(code, i) {
            let name = &code[name_start..name_end];
            if depth == 0
                && shape == ExprShape::Bare
                && matches!(
                    name,
                    "or" | "and" | "if" | "unless" | "while" | "until" | "for"
                )
            {
                return i;
            }
            if depth == 0 {
                let after = code[name_end..].trim_start();
                // `print(…, sep="-", end="")`:
                // the keyword value is syntax.
                if matches!(name, "sep" | "end" | "file" | "flush")
                    && after.starts_with('=')
                    && !after.starts_with("==")
                {
                    skip_next_literal = true;
                } else if !after.starts_with('(')
                    && (!after.starts_with('=') || after.starts_with("=="))
                    && !code[..i].trim_end().ends_with(['.', ':'])
                    && let Some((_, values)) = vars.iter().find(|(var, _)| var == name)
                {
                    for (start, end) in values.clone() {
                        mask_code_literal(code, code_at, start, end, ranges);
                    }
                }
            }
            i = name_end;
            continue;
        }
        i += code[i..].chars().next().map_or(1, char::len_utf8);
    }
    i
}

/// What a nested call in producer code does
/// with its literal argument.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CodeCall {
    /// A decode of the literal is printed
    /// (`base64.b64decode("…")`).
    Decode,
    /// A format template and its arguments.
    Sprintf,
    /// An environment default after the name
    /// (`os.getenv("X", "…")`).
    EnvDefault,
    /// A value stored under a name
    /// (`setenv("X", "…")`, `define("X", "…")`).
    Stored,
    /// Code evaluated in place (`eval("…")`).
    Eval,
    /// A shell command (`os.system("…")`).
    Shell,
}

/// Claim a nested call's literal arguments
/// by what the call does with them.
#[allow(
    clippy::too_many_arguments,
    reason = "producer scan context rides along"
)]
fn apply_code_call(
    name: &str,
    action: CodeCall,
    literals: &[(usize, usize)],
    code: &str,
    code_at: usize,
    kind: ProducerKind,
    lang: &str,
    ranges: &mut Vec<SensitiveRange>,
) {
    match action {
        CodeCall::Decode => {
            if let Some((start, end)) = literals.first()
                && end > start
            {
                ranges.push(SensitiveRange {
                    start: code_at + start,
                    end: code_at + end,
                });
            }
        }
        CodeCall::Sprintf => {
            for (start, end) in literals {
                mask_code_literal(code, code_at, *start, *end, ranges);
            }
        }
        CodeCall::EnvDefault | CodeCall::Stored => {
            if name == "putenv" {
                // `putenv("FOO=…")`: the value
                // after the name masks.
                if let Some((start, end)) = literals.first()
                    && let Some(eq) = code[*start..*end].find('=')
                {
                    ranges.push(SensitiveRange {
                        start: code_at + start + eq + 1,
                        end: code_at + end,
                    });
                }
            } else {
                for (start, end) in literals.iter().skip(1) {
                    mask_code_literal(code, code_at, *start, *end, ranges);
                }
            }
        }
        CodeCall::Eval => {
            if let Some((start, end)) = literals.first() {
                if kind == ProducerKind::PowerShell {
                    scan_interpreter_code(
                        &code[*start..*end],
                        code_at + start,
                        kind,
                        lang,
                        CodeMode::Program,
                        ranges,
                    );
                } else {
                    scan_interpreter_code(
                        &code[*start..*end],
                        code_at + start,
                        ProducerKind::Code,
                        lang,
                        CodeMode::Program,
                        ranges,
                    );
                }
            }
        }
        CodeCall::Shell => {
            if let Some((first_start, first_end)) = literals.first() {
                let first = &code[*first_start..*first_end];
                let word = first
                    .trim_start()
                    .split(|c: char| !c.is_ascii_alphanumeric())
                    .next()
                    .unwrap_or("");
                if literals.len() > 1 && matches!(word, "echo" | "printf" | "yes" | "cat") {
                    for (start, end) in literals.iter().skip(1) {
                        if end > start {
                            ranges.push(SensitiveRange {
                                start: code_at + start,
                                end: code_at + end,
                            });
                        }
                    }
                } else {
                    stdin_producer_ranges(first, code_at + first_start, ranges);
                }
            }
        }
    }
}

const CODE_CALLS: &[(&str, CodeCall)] = &[
    ("b64decode", CodeCall::Decode),
    ("a2b_base64", CodeCall::Decode),
    ("base64_decode", CodeCall::Decode),
    ("decodebytes", CodeCall::Decode),
    ("b32decode", CodeCall::Decode),
    ("b16decode", CodeCall::Decode),
    ("unhexlify", CodeCall::Decode),
    ("a2b_hex", CodeCall::Decode),
    ("Buffer.from", CodeCall::Decode),
    ("codecs.decode", CodeCall::Decode),
    ("fromhex", CodeCall::Decode),
    ("atob", CodeCall::Decode),
    ("sprintf", CodeCall::Sprintf),
    ("environ.get", CodeCall::EnvDefault),
    ("env.get", CodeCall::EnvDefault),
    ("getenv", CodeCall::EnvDefault),
    ("setenv", CodeCall::Stored),
    ("define", CodeCall::Stored),
    ("os.system", CodeCall::Shell),
    ("os.execute", CodeCall::Shell),
    ("shell_exec", CodeCall::Shell),
    ("subprocess.run", CodeCall::Shell),
    ("subprocess.call", CodeCall::Shell),
    ("subprocess.Popen", CodeCall::Shell),
    ("do shell script", CodeCall::Shell),
    ("Invoke-Expression", CodeCall::Eval),
    ("eval", CodeCall::Eval),
    ("exec", CodeCall::Eval),
    ("system", CodeCall::Shell),
    ("popen", CodeCall::Shell),
    ("putenv", CodeCall::Stored),
];

/// Nested calls in producer code whose literal
/// is the secret even though no output call
/// touches it directly: decoders, environment
/// defaults, evaluated code, shell commands.
fn scan_code_calls(
    code: &str,
    code_at: usize,
    kind: ProducerKind,
    lang: &str,
    ranges: &mut Vec<SensitiveRange>,
) {
    let mut i = 0;
    while i < code.len() {
        if let Some((_, _, after)) = code_string_at(code, i) {
            i = after.max(i + 1);
            continue;
        }
        if let Some(end) = code_comment_end(code, i, kind, lang) {
            i = end.max(i + 1);
            continue;
        }
        let matched = CODE_CALLS.iter().find(|(name, _)| {
            code[i..].starts_with(name)
                && code[..i]
                    .chars()
                    .next_back()
                    .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'))
                && code[i + name.len()..]
                    .chars()
                    .next()
                    .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'))
        });
        let Some((name, action)) = matched else {
            i += code[i..].chars().next().map_or(1, char::len_utf8);
            continue;
        };
        // `exec` is shell in PHP/Ruby/Perl and
        // code in Python/Node; `system` in a
        // method chain is still a shell call.
        let action = if *name == "exec" && matches!(lang, "php" | "ruby" | "perl" | "raku" | "lua")
        {
            CodeCall::Shell
        } else {
            *action
        };
        let mut j = i + name.len();
        while j < code.len() && matches!(code.as_bytes()[j], b' ' | b'\t') {
            j += 1;
        }
        // Literal arguments: direct ones, plus a
        // list form's (`subprocess.run(["echo",
        // "…"])`).
        let mut literals: Vec<(usize, usize)> = Vec::new();
        let parenthesized = code[j..].starts_with('(');
        if parenthesized {
            let mut depth = 0usize;
            let mut k = j;
            while k < code.len() {
                if let Some((start, end, after)) = code_string_at(code, k) {
                    if depth <= 2 {
                        literals.push((start, end));
                    }
                    k = after.max(k + 1);
                    continue;
                }
                match code.as_bytes()[k] {
                    b'(' | b'[' | b'{' => depth += 1,
                    b')' | b']' | b'}' => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                k += 1;
            }
            j = k;
        } else if let Some((start, end, after)) = code_string_at(code, j) {
            literals.push((start, end));
            j = after;
        }
        apply_code_call(name, action, &literals, code, code_at, kind, lang, ranges);
        i = j.max(i + name.len());
    }
}

/// The output keyword at `i` in producer code
/// and whether it is a printf-style call.
fn output_keyword(
    code: &str,
    i: usize,
    kind: ProducerKind,
    lang: &str,
) -> Option<(&'static str, OutputKind)> {
    const KEYWORDS: &[(&str, OutputKind)] = &[
        ("process.stdout.write", OutputKind::Plain),
        ("process.stderr.write", OutputKind::Plain),
        ("sys.stdout.writelines", OutputKind::Plain),
        ("sys.stdout.write", OutputKind::Plain),
        ("sys.stderr.write", OutputKind::Plain),
        ("console.log", OutputKind::Plain),
        ("console.info", OutputKind::Plain),
        ("io.stdout:write", OutputKind::Plain),
        ("$stdout.write", OutputKind::Plain),
        ("$stdout.puts", OutputKind::Plain),
        ("$stdout.print", OutputKind::Plain),
        ("STDOUT.write", OutputKind::Plain),
        ("STDOUT.puts", OutputKind::Plain),
        ("STDOUT.print", OutputKind::Plain),
        ("stdout.write", OutputKind::Plain),
        ("stderr.write", OutputKind::Plain),
        ("io.write", OutputKind::Plain),
        ("Write-Output", OutputKind::Plain),
        ("Write-Host", OutputKind::Plain),
        ("println", OutputKind::Plain),
        ("printf", OutputKind::Printf),
        ("print_r", OutputKind::Plain),
        ("var_dump", OutputKind::Plain),
        ("fwrite", OutputKind::Plain),
        ("print", OutputKind::Plain),
        ("puts", OutputKind::Plain),
        ("echo", OutputKind::Plain),
        ("say", OutputKind::Plain),
        ("cat", OutputKind::Plain),
    ];
    let boundary = code[..i]
        .chars()
        .next_back()
        .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'));
    if !boundary {
        return None;
    }
    let extra: &[(&str, OutputKind)] = match (kind, lang) {
        (ProducerKind::Osascript, _) => &[("return", OutputKind::Plain)],
        (_, "ruby") => &[("p", OutputKind::Plain)],
        // Lisp/Scheme display, Octave/Matlab
        // disp, Emacs message: the printed
        // literal is the secret the same way.
        (_, "guile" | "scheme" | "racket") => &[
            ("displayln", OutputKind::Plain),
            ("display", OutputKind::Plain),
            ("write-string", OutputKind::Plain),
        ],
        (_, "sbcl" | "clisp") => &[
            ("princ", OutputKind::Plain),
            ("prin1", OutputKind::Plain),
            ("write-string", OutputKind::Plain),
            ("write-line", OutputKind::Plain),
            ("format", OutputKind::Printf),
        ],
        (_, "emacs") => &[
            ("princ", OutputKind::Plain),
            ("prin1", OutputKind::Plain),
            ("message", OutputKind::Plain),
        ],
        (_, "octave" | "matlab") => &[("disp", OutputKind::Plain), ("fprintf", OutputKind::Printf)],
        (_, "vim" | "nvim") => &[("echomsg", OutputKind::Plain), ("echon", OutputKind::Plain)],
        _ => &[],
    };
    for (name, printf) in KEYWORDS.iter().copied().chain(extra.iter().copied()) {
        if !code[i..].starts_with(name) {
            continue;
        }
        let after = &code[i + name.len()..];
        if after
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            continue;
        }
        let trimmed = after.trim_start();
        // An assignment or a label is not a call.
        if (trimmed.starts_with('=') && !trimmed.starts_with("=="))
            || (trimmed.starts_with(':') && !trimmed.starts_with("::"))
        {
            continue;
        }
        return Some((name, printf));
    }
    None
}

/// Claim one output call at `i` in producer
/// code, returning where scanning resumes.
#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "producer scan context rides along"
)]
fn scan_output_call(
    code: &str,
    code_at: usize,
    i: usize,
    name: &str,
    printf: OutputKind,
    kind: ProducerKind,
    lang: &str,
    vars: &[(String, Vec<(usize, usize)>)],
    ranges: &mut Vec<SensitiveRange>,
) -> usize {
    let mut j = i + name.len();
    while j < code.len() && matches!(code.as_bytes()[j], b' ' | b'\t') {
        j += 1;
    }
    // `fwrite($file, "…")` writes a file,
    // not the secret stream.
    if name == "fwrite" {
        let head = &code[j..code[j..].find(',').map_or(code.len(), |at| j + at)];
        if !head.contains("STDOUT") && !head.contains("stdout") && !head.contains("STDERR") {
            return j;
        }
    }
    if code[j..].starts_with('(') {
        return scan_output_expr(
            code,
            code_at,
            j + 1,
            kind,
            lang,
            vars,
            printf,
            ExprShape::Nested,
            ranges,
        );
    }
    // A stream handle rides along
    // (`print STDOUT "…"`, `print $stdout
    // "…"`); another handle is a file.
    if let Some((handle_start, handle_end)) = ident_at(code, j) {
        let handle = &code[handle_start..handle_end];
        let after_handle = code[handle_end..].trim_start();
        let literal_follows = code_string_at(code, code.len() - after_handle.len()).is_some()
            || after_handle.starts_with(',');
        if literal_follows && code[j..].starts_with('$') {
            if matches!(handle, "stdout" | "stderr") {
                j = code.len() - after_handle.trim_start_matches(',').trim_start().len();
            } else {
                return handle_end;
            }
        } else if literal_follows && matches!(handle, "STDOUT" | "STDERR") {
            j = code.len() - after_handle.trim_start_matches(',').trim_start().len();
        }
    }
    // PowerShell prints a bare word
    // (`Write-Output …`, `echo …`); a
    // variable or a flag stays.
    if kind == ProducerKind::PowerShell {
        let word_len = code[j..]
            .char_indices()
            .find(|(_, c)| c.is_whitespace() || matches!(c, ';' | '|' | '&'))
            .map_or(code.len() - j, |(at, _)| at);
        let word = &code[j..j + word_len];
        if !word.is_empty()
            && !word.starts_with(['$', '-', '(', '"', '\'', '@'])
            && !word.contains('(')
        {
            ranges.push(SensitiveRange {
                start: code_at + j,
                end: code_at + j + word_len,
            });
            return j + word_len;
        }
    }
    // Tcl `puts` prints a bare word too
    // (`puts hunter`, `puts -nonewline
    // hunter`, `puts stdout hunter`); a
    // variable, a channel name alone, and a
    // file channel stay.
    if matches!(lang, "tclsh" | "expect" | "wish") && name == "puts" {
        let mut at = j;
        loop {
            while at < code.len() && matches!(code.as_bytes()[at], b' ' | b'\t') {
                at += 1;
            }
            let word_len = code[at..]
                .char_indices()
                .find(|(_, c)| c.is_whitespace() || matches!(c, ';' | '|' | '&' | ']' | '}'))
                .map_or(code.len() - at, |(pos, _)| pos);
            let word = &code[at..at + word_len];
            if word == "-nonewline" {
                at += word_len;
                continue;
            }
            if matches!(word, "stdout" | "stderr")
                && !code[at + word_len..].trim_start().is_empty()
                && !code[at + word_len..].trim_start().starts_with([';', '\n'])
            {
                at += word_len;
                continue;
            }
            if !word.is_empty()
                && !word.starts_with(['$', '-', '(', '"', '\'', '[', '{'])
                && !matches!(word, "stdout" | "stderr")
            {
                // A lone channel name prints
                // nothing; a second word after a
                // non-stdout channel is its data.
                let rest = code[at + word_len..].trim_start();
                if !rest.is_empty() && !rest.starts_with([';', '\n']) {
                    at += word_len;
                    continue;
                }
                ranges.push(SensitiveRange {
                    start: code_at + at,
                    end: code_at + at + word_len,
                });
                return at + word_len;
            }
            break;
        }
    }
    scan_output_expr(
        code,
        code_at,
        j,
        kind,
        lang,
        vars,
        printf,
        ExprShape::Bare,
        ranges,
    )
    .max(j)
}

/// A character-code number token's value
/// (`104`, `0x68`, `0o150`, `0b1101000`).
fn char_code_value(token: &str) -> Option<u32> {
    let token: String = token.chars().filter(|c| *c != '_').collect();
    let (digits, radix) = if let Some(hex) = token
        .strip_prefix("0x")
        .or_else(|| token.strip_prefix("0X"))
    {
        (hex, 16)
    } else if let Some(oct) = token
        .strip_prefix("0o")
        .or_else(|| token.strip_prefix("0O"))
    {
        (oct, 8)
    } else if let Some(bin) = token
        .strip_prefix("0b")
        .or_else(|| token.strip_prefix("0B"))
    {
        (bin, 2)
    } else {
        (token.as_str(), 10)
    };
    u32::from_str_radix(digits, radix).ok()
}

#[derive(Clone, PartialEq, Eq)]
enum CharTok {
    Ident(String),
    Number(u32),
    Str(String),
}

/// Character-code literals in producer code:
/// `chr(104)+chr(117)`, `String.fromCharCode(…)`,
/// `string.char(…)`, `104.chr`, `bytes([…])`,
/// `pack("C*", …)`, `[…].pack("C*")`,
/// `map(chr, […])`, `implode`, `[char]104`,
/// `printf "%c", 104`. The numbers are the
/// secret, spelled in code points. A lone
/// formatting code (`chr(10)`) names no
/// secret and stays; a sequence containing
/// a printable code masks whole.
#[allow(
    clippy::too_many_lines,
    reason = "single producer claim, splitting scatters it"
)]
fn char_code_ranges(
    code: &str,
    code_at: usize,
    kind: ProducerKind,
    lang: &str,
    ranges: &mut Vec<SensitiveRange>,
) {
    let mut toks: Vec<(usize, usize, CharTok)> = Vec::new();
    let mut i = 0;
    while i < code.len() {
        if let Some(end) = code_comment_end(code, i, kind, lang) {
            i = end.max(i + 1);
            continue;
        }
        if let Some((start, end, after)) = code_string_at(code, i) {
            toks.push((i, after, CharTok::Str(code[start..end].to_string())));
            i = after.max(i + 1);
            continue;
        }
        if code.as_bytes()[i].is_ascii_digit()
            && code[..i]
                .chars()
                .next_back()
                .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'))
        {
            let len = code[i..]
                .char_indices()
                .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_'))
                .map_or(code.len() - i, |(at, _)| at);
            if let Some(value) = char_code_value(&code[i..i + len]) {
                toks.push((i, i + len, CharTok::Number(value)));
            }
            i += len.max(1);
            continue;
        }
        if let Some((name_start, name_end)) = ident_at(code, i) {
            let name = code[name_start..name_end]
                .trim_start_matches(['$', '@', '%'])
                .to_string();
            toks.push((i, name_end, CharTok::Ident(name)));
            i = name_end;
            continue;
        }
        i += code[i..].chars().next().map_or(1, char::len_utf8);
    }
    let mut candidates: Vec<(usize, usize, u32)> = Vec::new();
    let add_number = |candidates: &mut Vec<(usize, usize, u32)>, tok: &(usize, usize, CharTok)| {
        if let CharTok::Number(value) = tok.2 {
            candidates.push((tok.0, tok.1, value));
        }
    };
    // Numbers inside the parentheses after a
    // token, optionally only after its first
    // string literal (`pack("C*", …)`).
    let numbers_in_parens =
        |toks: &[(usize, usize, CharTok)],
         from: usize,
         after_string: bool,
         candidates: &mut Vec<(usize, usize, u32)>| {
            let Some(open) = code[from..].find('(').map(|at| from + at) else {
                return;
            };
            if !code[from..open].trim().is_empty() {
                return;
            }
            let mut depth = 0usize;
            let mut close = code.len();
            for (at, c) in code[open..].char_indices() {
                match c {
                    '(' => depth += 1,
                    ')' => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            close = open + at;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let mut seen_string = !after_string;
            for tok in toks {
                if tok.0 <= open || tok.0 >= close {
                    continue;
                }
                match &tok.2 {
                    CharTok::Str(_) => seen_string = true,
                    CharTok::Number(value) if seen_string => {
                        candidates.push((tok.0, tok.1, *value));
                    }
                    _ => {}
                }
            }
        };
    let list_trigger = toks.iter().any(|(_, _, tok)| match tok {
        CharTok::Ident(name) => matches!(
            name.as_str(),
            "chr"
                | "unichr"
                | "fromCharCode"
                | "fromCodePoint"
                | "implode"
                | "pack"
                | "bytes"
                | "bytearray"
                | "intToUtf8"
                | "char"
        ),
        CharTok::Str(content) => content == "chr" || content == "C*",
        CharTok::Number(_) => false,
    });
    for (index, (start, end, tok)) in toks.iter().enumerate() {
        let CharTok::Ident(name) = tok else {
            continue;
        };
        let before = code[..*start].trim_end();
        match name.as_str() {
            "chr" | "unichr" | "Char" | "fromCharCode" | "fromCodePoint" | "intToUtf8" => {
                if before.ends_with('.') && name == "chr" && lang == "ruby" {
                    // Ruby `104.chr`: the number
                    // before the dot is the code.
                    if let Some(prev) = toks[..index].iter().rev().find(|prev| {
                        matches!(prev.2, CharTok::Number(_))
                            && code[prev.1..*start]
                                .chars()
                                .all(|c| c.is_whitespace() || c == '.' || c == '(' || c == ')')
                    }) {
                        add_number(&mut candidates, prev);
                    }
                } else {
                    numbers_in_parens(&toks, *end, false, &mut candidates);
                }
            }
            "char" if before.ends_with("string.") => {
                numbers_in_parens(&toks, *end, false, &mut candidates);
            }
            "bytes" | "bytearray" => {
                // A list/tuple of codes, not a
                // length (`bytes(8)`).
                let tail = code[*end..].trim_start();
                if tail.starts_with('(') && tail[1..].trim_start().starts_with(['[', '(']) {
                    numbers_in_parens(&toks, *end, false, &mut candidates);
                }
            }
            "from" if before.ends_with("Buffer.") => {
                let tail = code[*end..].trim_start();
                if tail.starts_with('(') && tail[1..].trim_start().starts_with('[') {
                    numbers_in_parens(&toks, *end, false, &mut candidates);
                }
            }
            "pack" => numbers_in_parens(&toks, *end, true, &mut candidates),
            "id" if before.ends_with("character") => {
                // AppleScript `character id 104`.
                if let Some(next) = toks.get(index + 1) {
                    add_number(&mut candidates, next);
                }
            }
            "map" => {
                // Perl `map{chr}104,117` /
                // `map chr 104,117`: a bare
                // code sequence follows.
                let mut tail = code[*end..].trim_start();
                tail = tail.strip_prefix('{').map_or(tail, str::trim_start);
                if let Some(after_chr) = tail.strip_prefix("chr") {
                    let after_chr = after_chr.trim_start();
                    let after_chr = after_chr.strip_prefix('}').unwrap_or(after_chr);
                    let sequence_start = code.len() - after_chr.len();
                    let mut prev_end = sequence_start;
                    for next in toks.iter().skip(index + 1) {
                        if next.0 < sequence_start {
                            continue;
                        }
                        if !code[prev_end..next.0]
                            .chars()
                            .all(|c| c.is_whitespace() || c == ',')
                        {
                            break;
                        }
                        if matches!(next.2, CharTok::Number(_)) {
                            add_number(&mut candidates, next);
                            prev_end = next.1;
                        } else {
                            break;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    // PowerShell `[char]104` / `[char[]](104,117)`.
    for cast in ["[char[]]", "[char]"] {
        let mut from = 0;
        while let Some(found) = code[from..].find(cast) {
            let cast_end = from + found + cast.len();
            from = cast_end;
            let mut prev_end = cast_end;
            for tok in &toks {
                if tok.0 < cast_end {
                    continue;
                }
                if code[prev_end..tok.0].contains([';', '\n']) {
                    break;
                }
                if matches!(tok.2, CharTok::Number(_)) {
                    add_number(&mut candidates, tok);
                }
                prev_end = tok.1;
            }
        }
    }
    // A printf `%c` format's numeric arguments
    // (`printf "%c%c", 104, 117`, `"%c" % (104,)`).
    for (start, end, tok) in &toks {
        let CharTok::Str(content) = tok else {
            continue;
        };
        let _ = start;
        if !content.contains("%c") && !content.contains("%lc") {
            continue;
        }
        let mut prev_end = *end;
        for next in &toks {
            if next.0 < *end {
                continue;
            }
            let gap = &code[prev_end..next.0];
            if gap.contains([';', '\n', '}']) {
                break;
            }
            if matches!(next.2, CharTok::Number(_)) {
                add_number(&mut candidates, next);
            }
            prev_end = next.1;
        }
    }
    // A numeric list a char builder consumes
    // (`map(chr, [104, 117])`, `[104, 117]|implode`,
    // `x = [104, 117]` printed through `chr`).
    if list_trigger {
        let string_spans: Vec<(usize, usize)> = toks
            .iter()
            .filter(|(_, _, tok)| matches!(tok, CharTok::Str(_)))
            .map(|(start, end, _)| (*start, *end))
            .collect();
        let mut i = 0;
        while i < code.len() {
            if code.as_bytes()[i] != b'['
                || string_spans
                    .iter()
                    .any(|(start, end)| *start <= i && i < *end)
            {
                i += 1;
                continue;
            }
            let Some(close) = code[i..].find(']').map(|at| i + at) else {
                break;
            };
            let inner = &code[i + 1..close];
            let parts: Vec<&str> = inner.split(',').collect();
            let values: Vec<Option<u32>> = parts
                .iter()
                .map(|part| char_code_value(part.trim()))
                .collect();
            if parts.len() >= 2
                && values.iter().all(Option::is_some)
                && values
                    .iter()
                    .flatten()
                    .all(|value| (32..=0x2_ffff).contains(value))
            {
                let mut offset = i + 1;
                for part in parts {
                    let lead = part.len() - part.trim_start().len();
                    let trimmed = part.trim();
                    if let Some(value) = char_code_value(trimmed) {
                        candidates.push((offset + lead, offset + lead + trimmed.len(), value));
                    }
                    offset += part.len() + 1;
                }
            }
            i = close + 1;
        }
    }
    candidates.sort_unstable();
    candidates.dedup();
    // A lone formatting code (`chr(10)`,
    // `printf "%c", 10`) is not a secret; a
    // sequence with a printable code is.
    if !candidates
        .iter()
        .any(|(_, _, value)| (33..=126).contains(value) || *value >= 160)
    {
        return;
    }
    for (start, end, _) in candidates {
        ranges.push(SensitiveRange {
            start: code_at + start,
            end: code_at + end,
        });
    }
}

/// The end of a delimited code part starting
/// at `i` (just past the opening delimiter):
/// `(content_end, after_closing_delimiter)`,
/// nesting paired delimiters.
fn code_delimited(code: &str, i: usize, open: char, close: char) -> (usize, usize) {
    let mut depth = 1usize;
    let mut j = i;
    while j < code.len() {
        let c = code[j..].chars().next().unwrap_or(' ');
        if c == '\\' {
            j += 1 + code[j + 1..].chars().next().map_or(0, char::len_utf8);
            continue;
        }
        if open != close && c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                return (j, j + close.len_utf8());
            }
        }
        j += c.len_utf8();
    }
    (code.len(), code.len())
}

/// Argument spans of a call whose `(` is at
/// `open`, and the offset after its `)`.
fn code_call_args(code: &str, open: usize) -> Option<(Vec<(usize, usize)>, usize)> {
    let mut args = Vec::new();
    let mut depth = 0usize;
    let mut arg_start = open + 1;
    let mut i = open;
    while i < code.len() {
        if let Some((_, _, after)) = code_string_at(code, i) {
            i = after.max(i + 1);
            continue;
        }
        let c = code[i..].chars().next().unwrap_or(' ');
        // A regex literal may carry commas and
        // parens of its own (`replace(/a,b/, …)`).
        if c == '/'
            && code[..i]
                .trim_end()
                .chars()
                .next_back()
                .is_some_and(|prev| {
                    matches!(
                        prev,
                        '(' | ',' | '=' | ':' | '[' | '!' | '&' | '|' | '?' | ';' | '{'
                    )
                })
        {
            let (_, after) = code_delimited(code, i + 1, '/', '/');
            i = after;
            continue;
        }
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    args.push((arg_start, i));
                    return Some((args, i + 1));
                }
            }
            ',' if depth == 1 => {
                args.push((arg_start, i));
                arg_start = i + 1;
            }
            _ => {}
        }
        i += c.len_utf8();
    }
    None
}

/// Mask the string literals in a substitution
/// replacement argument; a redaction (`***`)
/// and a variable stay.
fn mask_replacement_arg(
    code: &str,
    code_at: usize,
    span: (usize, usize),
    ranges: &mut Vec<SensitiveRange>,
) {
    let mut i = span.0;
    while i < span.1 {
        if let Some((start, end, after)) = code_string_at(code, i) {
            if code[start..end].chars().any(|c| c.is_ascii_alphanumeric()) {
                mask_code_literal(code, code_at, start, end, ranges);
            }
            i = after.max(i + 1);
            continue;
        }
        i += code[i..].chars().next().map_or(1, char::len_utf8);
    }
}

/// A bare Ruby substitution (`gsub /.*/,
/// "hunter"`, `sub! "x", "hunter"`, `gsub
/// /.*/ do "hunter" end`): Ruby needs no
/// parentheses, so the replacement after
/// the pattern is what prints. The pattern
/// side names what to find and stays, as
/// does a locator or redaction replacement.
/// Returns where scanning resumes, if the
/// bare form parsed.
fn ruby_bare_substitution_ranges(
    code: &str,
    code_at: usize,
    name_end: usize,
    ranges: &mut Vec<SensitiveRange>,
) -> Option<usize> {
    let rest = &code[name_end..];
    let lead = rest.len() - rest.trim_start_matches([' ', '\t']).len();
    if lead == 0 {
        return None;
    }
    let pos = name_end + lead;
    let arg = &code[pos..];
    let arg1_end = if arg.starts_with('/') {
        let (_, after) = code_delimited(code, pos + 1, '/', '/');
        after
    } else if let Some(tail) = arg.strip_prefix("%r") {
        let delim = tail.chars().next()?;
        let close = match delim {
            '(' => ')',
            '{' => '}',
            '[' => ']',
            '<' => '>',
            other => other,
        };
        let (_, after) = code_delimited(code, pos + 2 + delim.len_utf8(), delim, close);
        after
    } else if let Some((_, _, after)) = code_string_at(code, pos) {
        after
    } else {
        return None;
    };
    // Regex flags ride on the pattern.
    let mut pos = arg1_end;
    while pos < code.len() && code.as_bytes()[pos].is_ascii_lowercase() {
        pos += 1;
    }
    let tail = code[pos..].trim_start_matches([' ', '\t']);
    let tail_at = code.len() - tail.len();
    if let Some(after_comma) = tail.strip_prefix(',') {
        let value = after_comma.trim_start_matches([' ', '\t']);
        let value_at = code.len() - value.len();
        if let Some((_, _, after)) = code_string_at(code, value_at) {
            mask_replacement_arg(code, code_at, (value_at, after), ranges);
            return Some(after);
        }
        if value.starts_with('{') {
            // A replacement hash prints its
            // values (`gsub "x", {"x" =>
            // "hunter"}`); its keys match.
            let (block_end, after) = code_delimited(code, value_at + 1, '{', '}');
            let mut i = value_at + 1;
            while i < block_end {
                if let Some((start, end, after_string)) = code_string_at(code, i) {
                    if code[..i].trim_end().ends_with("=>")
                        && code[start..end].chars().any(|c| c.is_ascii_alphanumeric())
                    {
                        mask_code_literal(code, code_at, start, end, ranges);
                    }
                    i = after_string.max(i + 1);
                    continue;
                }
                i += code[i..].chars().next().map_or(1, char::len_utf8);
            }
            return Some(after);
        }
        // A locator replacement (`ENV["PW"]`)
        // names where the secret lives.
        return Some(pos);
    }
    if tail.starts_with('{') {
        let (block_end, after) = code_delimited(code, tail_at + 1, '{', '}');
        mask_replacement_arg(code, code_at, (tail_at + 1, block_end), ranges);
        return Some(after);
    }
    if tail.starts_with("do")
        && tail[2..]
            .chars()
            .next()
            .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'))
    {
        let body = &tail[2..];
        let mut from = 0;
        while let Some(found) = body[from..].find("end") {
            let end_at = from + found;
            let boundary = body[..end_at]
                .chars()
                .next_back()
                .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'))
                && body[end_at + 3..]
                    .chars()
                    .next()
                    .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'));
            if boundary {
                mask_replacement_arg(code, code_at, (tail_at + 2, tail_at + 2 + end_at), ranges);
                return Some(tail_at + 2 + end_at + 3);
            }
            from = end_at + 3;
        }
        return Some(pos);
    }
    Some(pos)
}

/// Substitution replacements in producer
/// code: the replacement literal is what
/// prints, whatever the subject was
/// (`s/a/hunter/`, `y/abc…/hunter/`,
/// `re.sub("a", "hunter", x)`,
/// `"a".replace("a", "hunter")`, awk
/// `sub(/a/, "hunter", s)`, PowerShell
/// `-replace "a", "hunter"`). The pattern
/// side names what to find and stays, as
/// does a redaction replacement.
#[allow(
    clippy::too_many_lines,
    reason = "single producer claim, splitting scatters it"
)]
fn substitution_code_ranges(
    code: &str,
    code_at: usize,
    kind: ProducerKind,
    lang: &str,
    ranges: &mut Vec<SensitiveRange>,
) {
    if kind == ProducerKind::PowerShell {
        for op in ["-replace", "-ireplace", "-creplace"] {
            let mut from = 0;
            while let Some(found) = code[from..].to_ascii_lowercase().find(op) {
                let at = from + found + op.len();
                from = at;
                // The next two literals are the
                // pattern and the replacement.
                let mut literals = Vec::new();
                let mut i = at;
                while i < code.len() && literals.len() < 2 {
                    if let Some((start, end, after)) = code_string_at(code, i) {
                        literals.push((start, end));
                        i = after.max(i + 1);
                        continue;
                    }
                    if code[i..].starts_with([';', '\n', '|']) {
                        break;
                    }
                    i += code[i..].chars().next().map_or(1, char::len_utf8);
                }
                if let Some((start, end)) = literals.get(1)
                    && code[*start..*end]
                        .chars()
                        .any(|c| c.is_ascii_alphanumeric())
                {
                    mask_code_literal(code, code_at, *start, *end, ranges);
                }
            }
        }
        return;
    }
    let perl_like = matches!(lang, "perl" | "raku");
    let mut i = 0;
    while i < code.len() {
        if let Some((_, _, after)) = code_string_at(code, i) {
            i = after.max(i + 1);
            continue;
        }
        if let Some(end) = code_comment_end(code, i, kind, lang) {
            i = end.max(i + 1);
            continue;
        }
        let Some((name_start, mut name_end)) = ident_at(code, i) else {
            i += code[i..].chars().next().map_or(1, char::len_utf8);
            continue;
        };
        let name = &code[name_start..name_end];
        if matches!(name, "sub" | "gsub") && code[name_end..].starts_with('!') {
            name_end += 1;
        }
        let prev = code[..i].chars().next_back();
        let boundary = prev.is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'));
        // Perl/Raku operators: `s/pat/repl/`,
        // `y/src/dst/`, `tr/src/dst/`, paired
        // delimiters included (`s{pat}{repl}`).
        if perl_like
            && boundary
            && matches!(name, "s" | "y" | "tr")
            && !matches!(prev, Some('$' | '@' | '%' | '.'))
        {
            let rest = &code[name_end..];
            if let Some(delim) = rest
                .chars()
                .next()
                .filter(|c| !c.is_ascii_alphanumeric() && !c.is_whitespace() && *c != '=')
            {
                let close = match delim {
                    '(' => ')',
                    '{' => '}',
                    '[' => ']',
                    '<' => '>',
                    other => other,
                };
                let (_, after_pattern) =
                    code_delimited(code, name_end + delim.len_utf8(), delim, close);
                let repl_start = if close != delim && code[after_pattern..].starts_with(delim) {
                    after_pattern + delim.len_utf8()
                } else {
                    after_pattern
                };
                let (repl_end, after) = code_delimited(code, repl_start, delim, close);
                let flags_end = {
                    let mut end = after;
                    while end < code.len() && code.as_bytes()[end].is_ascii_alphabetic() {
                        end += 1;
                    }
                    end
                };
                if repl_end > repl_start {
                    if name == "s" {
                        if code[after..flags_end].contains('e') {
                            mask_replacement_arg(code, code_at, (repl_start, repl_end), ranges);
                        } else {
                            mask_sed_replacement(
                                &code[repl_start..repl_end],
                                code_at + repl_start,
                                ranges,
                            );
                        }
                    } else {
                        mask_transliteration_dst(
                            &code[repl_start..repl_end],
                            code_at + repl_start,
                            ranges,
                        );
                    }
                }
                i = flags_end.max(name_end);
                continue;
            }
        }
        // Substitution calls: the second
        // argument is the replacement.
        let call_name = name;
        if boundary
            && matches!(
                call_name,
                "sub"
                    | "gsub"
                    | "replace"
                    | "replaceAll"
                    | "replace_all"
                    | "preg_replace"
                    | "str_replace"
                    | "str_ireplace"
                    | "regex_replace"
                    | "tr"
            )
        {
            let before = code[..i].trim_end();
            let defined = ["def", "function", "fn"]
                .iter()
                .any(|word| before.ends_with(word));
            let rest = &code[name_end..];
            let open = rest.len() - rest.trim_start().len();
            if !defined
                && rest[open..].starts_with('(')
                && let Some((args, after)) = code_call_args(code, name_end + open)
            {
                if let Some(span) = args.get(1) {
                    mask_replacement_arg(code, code_at, *span, ranges);
                }
                // Ruby block form:
                // `gsub(/pat/) { "hunter" }`.
                let tail = &code[after..];
                let tail_lead = tail.len() - tail.trim_start().len();
                if tail[tail_lead..].starts_with('{') {
                    let (_, block_end) = code_delimited(code, after + tail_lead + 1, '{', '}');
                    mask_replacement_arg(code, code_at, (after + tail_lead + 1, block_end), ranges);
                }
                i = after.max(name_end);
                continue;
            }
            // Bare Ruby form: `gsub /.*/,
            // "hunter"` needs no parentheses.
            if !defined
                && lang == "ruby"
                && matches!(call_name, "sub" | "gsub")
                && let Some(after) = ruby_bare_substitution_ranges(code, code_at, name_end, ranges)
            {
                i = after.max(name_end);
                continue;
            }
        }
        i = name_end.max(i + 1);
    }
}

/// Implicit-print assignments (`perl -pe
/// '$_="hunter"'`, `ruby -pe '$_=…'`): the
/// assigned literal is what the loop prints.
fn implicit_print_ranges(code: &str, code_at: usize, ranges: &mut Vec<SensitiveRange>) {
    let mut from = 0;
    while let Some(found) = code[from..].find("$_") {
        let at = from + found;
        from = at + 2;
        let rest = code[at + 2..].trim_start();
        let op_len = if rest.starts_with(".=") || rest.starts_with("+=") {
            2
        } else if rest.starts_with('=') && !rest[1..].starts_with(['=', '~', '>']) {
            1
        } else {
            continue;
        };
        let rhs = code.len() - rest.len() + op_len;
        let (literals, _) = assignment_rhs_literals(code, rhs);
        for (start, end) in literals {
            if code[start..end].chars().any(|c| c.is_ascii_alphanumeric()) {
                mask_code_literal(code, code_at, start, end, ranges);
            }
        }
    }
}

/// Mask what inline interpreter code prints:
/// output-call literals, variables assigned a
/// literal, decoders and environment defaults,
/// evaluated and shell nested code. In
/// expression mode (`node -p '…'`) the whole
/// expression is printed.
fn scan_interpreter_code(
    code: &str,
    code_at: usize,
    kind: ProducerKind,
    lang: &str,
    mode: CodeMode,
    ranges: &mut Vec<SensitiveRange>,
) {
    let vars = collect_code_assignments(code, kind, lang);
    scan_code_calls(code, code_at, kind, lang, ranges);
    char_code_ranges(code, code_at, kind, lang, ranges);
    substitution_code_ranges(code, code_at, kind, lang, ranges);
    // A bare PowerShell or AppleScript
    // string expression prints itself
    // (`pwsh -Command "'hunter'"`,
    // `osascript -e '"hunter"'`).
    if matches!(kind, ProducerKind::PowerShell | ProducerKind::Osascript) {
        let trimmed = code.trim();
        let lead = code.len() - code.trim_start().len();
        if let Some((start, end, after)) = code_string_at(code, lead)
            && after - lead >= trimmed.len()
        {
            mask_code_literal(code, code_at, start, end, ranges);
        }
    }
    if mode == CodeMode::Expression {
        scan_output_expr(
            code,
            code_at,
            0,
            kind,
            lang,
            &vars,
            OutputKind::Plain,
            ExprShape::Nested,
            ranges,
        );
        return;
    }
    let mut i = 0;
    while i < code.len() {
        if let Some((_, _, after)) = code_string_at(code, i) {
            i = after.max(i + 1);
            continue;
        }
        if let Some(end) = code_comment_end(code, i, kind, lang) {
            i = end.max(i + 1);
            continue;
        }
        let Some((name, printf)) = output_keyword(code, i, kind, lang) else {
            i += code[i..].chars().next().map_or(1, char::len_utf8);
            continue;
        };
        i = scan_output_call(code, code_at, i, name, printf, kind, lang, &vars, ranges);
    }
}

/// A jq program: its string literals are the
/// output, except object keys, field names,
/// and environment names (`env["…"]`).
fn scan_jq_program(code: &str, code_at: usize, ranges: &mut Vec<SensitiveRange>) {
    char_code_ranges(code, code_at, ProducerKind::Jq, "jq", ranges);
    let mut i = 0;
    while i < code.len() {
        if let Some(end) = code_comment_end(code, i, ProducerKind::Jq, "jq") {
            i = end.max(i + 1);
            continue;
        }
        let Some((start, end, after)) = code_string_at(code, i) else {
            i += code[i..].chars().next().map_or(1, char::len_utf8);
            continue;
        };
        let before = code[..i].trim_end();
        let after_text = code[after..].trim_start();
        let key = after_text.starts_with(':') && !after_text.starts_with("::");
        let field = before.ends_with('.') || before.ends_with(".[");
        let env_name =
            before.ends_with("env[") || before.ends_with("$ENV[") || before.ends_with("getpath([");
        if !key && !field && !env_name {
            mask_code_literal(code, code_at, start, end, ranges);
        }
        i = after.max(i + 1);
    }
}

/// Split a line into pipeline commands at
/// top-level `|`, `;`, `&&`, `||` (quoted and
/// parenthesized operators stay inside their
/// command). Each entry is the command span and
/// whether a pipe joins it to the previous one.
fn pipeline_commands(body: &str) -> Vec<(usize, usize, bool)> {
    let bytes = body.as_bytes();
    let mut commands = Vec::new();
    let mut quote: Option<u8> = None;
    let mut depth = 0usize;
    let mut start = 0;
    let mut piped = false;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                } else if c == b'\\' && q == b'"' {
                    i += 1;
                }
            }
            None => match c {
                b'"' | b'\'' => quote = Some(c),
                b'\\' => i += 1,
                b'(' | b'{' => depth += 1,
                b')' | b'}' => depth = depth.saturating_sub(1),
                b'|' if depth == 0 => {
                    commands.push((start, i, piped));
                    if bytes.get(i + 1) == Some(&b'|') {
                        piped = false;
                        i += 1;
                    } else {
                        piped = true;
                    }
                    start = i + 1;
                }
                b'&' if depth == 0 && bytes.get(i + 1) == Some(&b'&') => {
                    commands.push((start, i, piped));
                    piped = false;
                    i += 1;
                    start = i + 1;
                }
                b';' if depth == 0 => {
                    commands.push((start, i, piped));
                    piped = false;
                    start = i + 1;
                }
                _ => {}
            },
        }
        i += 1;
    }
    commands.push((start, body.len(), piped));
    commands
}

/// The heredoc delimiter after a `<<` at `at`
/// (`<<EOF`, `<<- 'EOF'`), if the shape is one.
fn heredoc_delimiter(body: &str, at: usize) -> Option<String> {
    let rest = body[at + 2..].strip_prefix('-').unwrap_or(&body[at + 2..]);
    let rest = rest.trim_start_matches([' ', '\t']);
    let rest = rest.strip_prefix(['\'', '"']).unwrap_or(rest);
    let len = rest
        .char_indices()
        .find(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')))
        .map_or(rest.len(), |(i, _)| i);
    let word = &rest[..len];
    if word.is_empty()
        || !word
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
    {
        return None;
    }
    Some(word.to_string())
}

/// A heredoc feeding a stdin consumer: mask
/// its body and return the line index after
/// the delimiter, or `None` when the heredoc
/// feeds no secret consumer. A line opening
/// several heredocs (`sudo -S <<EOF; sudo
/// -S <<END`) claims every body in order,
/// each by its own consumer.
#[allow(
    clippy::too_many_lines,
    reason = "single consumer claim, splitting scatters it"
)]
fn heredoc_ranges(
    lines: &[(usize, &str)],
    mut index: usize,
    body: &str,
    ranges: &mut Vec<SensitiveRange>,
) -> Option<usize> {
    // Heredoc: the body lines are the stdin
    // (`sudo -S <<EOF`, `cat <<EOF | sudo -S`,
    // `chpasswd <<EOF`). A password consumer
    // reads the first line; a store/create
    // consumer takes the whole body; chpasswd
    // and newusers take a pair per line.
    let openers: Vec<(usize, String)> = body
        .match_indices("<<")
        .filter_map(|(at, _)| {
            (!body[at..].starts_with("<<<"))
                .then(|| heredoc_delimiter(body, at).map(|delim| (at, delim)))
                .flatten()
        })
        .collect();
    if openers.is_empty() {
        return None;
    }
    let lower = body.to_ascii_lowercase();
    let commands = pipeline_commands(body);
    // Per opener: whether it feeds a secret
    // consumer (its own command, or a piped
    // consumer after it), and whether that
    // consumer takes pairs or the whole body.
    let claims: Vec<Option<(bool, bool)>> = openers
        .iter()
        .map(|(at, _)| {
            let piece = commands
                .iter()
                .position(|(start, end, _)| *start <= *at && *at < *end)
                .unwrap_or(0);
            let (piece_start, piece_end, _) =
                commands
                    .get(piece)
                    .copied()
                    .unwrap_or((0, body.len(), false));
            let own = &body[piece_start..piece_end];
            let own_lower = own.to_ascii_lowercase();
            let pair_lines = own_lower.contains("chpasswd") || own_lower.contains("newusers");
            let pipe_consumer = commands
                .iter()
                .skip(piece + 1)
                .any(|(start, end, piped)| *piped && stdin_secret_consumer(&body[*start..*end]));
            if !(pair_lines || stdin_secret_consumer(&body[piece_start..*at]) || pipe_consumer) {
                return None;
            }
            let whole_body = [
                "insert",
                "secret create",
                "secret-tool",
                "vault",
                "encrypt_string",
            ]
            .iter()
            .any(|word| lower.contains(word))
                // `aws configure` prompts line by
                // line; the secret key is not the
                // first answer.
                || lower.contains("aws configure");
            Some((pair_lines, whole_body))
        })
        .collect();
    if claims.iter().all(Option::is_none) {
        return None;
    }
    for ((_, delimiter), claim) in openers.iter().zip(&claims) {
        let mut masked_first = false;
        while index < lines.len() {
            let (body_start, body_line) = lines[index];
            index += 1;
            if body_line.trim() == delimiter.as_str() {
                break;
            }
            let Some((pair_lines, whole_body)) = claim else {
                continue;
            };
            let trimmed = body_line.trim();
            if trimmed.is_empty() || (masked_first && !whole_body && !pair_lines) {
                continue;
            }
            let at = body_start + (body_line.len() - body_line.trim_start().len());
            if *pair_lines {
                // `user:password[:…]`: the
                // password field only, the
                // account name stays.
                if let Some(colon) = trimmed.find(':') {
                    let pass = &trimmed[colon + 1..];
                    let pass = if lower.contains("newusers") {
                        pass.split(':').next().unwrap_or(pass)
                    } else {
                        pass
                    };
                    if pass.len() >= 4 && !pass.starts_with(['$', '<', '*']) {
                        ranges.push(SensitiveRange {
                            start: at + colon + 1,
                            end: at + colon + 1 + pass.len(),
                        });
                    }
                }
            } else if trimmed.starts_with("$(") {
                stdin_producer_ranges(
                    trimmed
                        .strip_prefix("$(")
                        .unwrap_or(trimmed)
                        .trim_end_matches(')'),
                    at + 2,
                    ranges,
                );
            } else if !trimmed.starts_with(['$', '<', '*', '`'])
                || trimmed[1..].starts_with(['"', '\''])
            {
                ranges.push(SensitiveRange {
                    start: at,
                    end: at + trimmed.len(),
                });
            }
            masked_first = true;
        }
    }
    Some(index)
}

/// Secrets piped or herestring-fed into a command
/// that reads them from stdin (`echo … | sudo -S`,
/// `docker login --password-stdin <<< …`): no flag
/// or assignment claims the literal, the consumer
/// on the other side of the pipe does. The same
/// echo into `grep`/`tee`/`base64` stays readable.
fn stdin_secret_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let mut lines: Vec<(usize, &str)> = Vec::new();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        lines.push((offset, line.trim_end_matches(['\n', '\r'])));
        offset += line.len();
    }
    let mut index = 0;
    while index < lines.len() {
        let (line_start, body) = lines[index];
        index += 1;
        if let Some(next) = heredoc_ranges(&lines, index, body, ranges) {
            index = next;
            continue;
        }
        // Process substitution feeds stdin without a
        // pipe (`sudo -S < <(echo …)`).
        if let Some(at) = body.find("<(")
            && stdin_secret_consumer(&body[..at])
        {
            let inner = &body[at + 2..];
            let end = inner.rfind(')').unwrap_or(inner.len());
            stdin_producer_ranges(&inner[..end], line_start + at + 2, ranges);
            continue;
        }
        if let Some(at) = body.find("<<<")
            && stdin_secret_consumer(&body[..at])
        {
            herestring_word_ranges(&body[at + 3..], line_start + at + 3, ranges);
            continue;
        }
        // Output process substitution feeds the
        // consumer without a pipe either
        // (`echo … > >(sudo -S)`); the literal
        // sits in the producer before the redirect.
        if let Some(at) = body.find(">(") {
            let inner = &body[at + 2..];
            let end = inner.rfind(')').unwrap_or(inner.len());
            if stdin_secret_consumer(&inner[..end]) {
                let producer = body[..at].trim_end_matches([' ', '\t', '>']);
                stdin_producer_ranges(producer, line_start, ranges);
                continue;
            }
        }
        // A herestring feeding a pipeline producer
        // (`cat <<< … | sudo -S`) falls through to
        // the pipeline claim below.
        // Producer | … | consumer: any piped command
        // after the pipeline's first may be the
        // consumer (`echo … | tee log | sudo -S`);
        // the literal sits in the first command.
        let commands = pipeline_commands(body);
        let mut pipeline_start = 0;
        for (j, (start, end, piped)) in commands.iter().enumerate() {
            if !piped {
                pipeline_start = j;
                continue;
            }
            if stdin_secret_consumer(&body[*start..*end]) {
                let (first_start, first_end, _) = commands[pipeline_start];
                stdin_producer_ranges(
                    &body[first_start..first_end],
                    line_start + first_start,
                    ranges,
                );
            }
        }
    }
}

/// A quoted secret-command value
/// (`TOKEN_COMMAND='echo …'`), including a
/// glued quote-concatenation continuation
/// (`'echo hunter'2secret`) and a heredoc
/// body outside the quotes (`'cat <<EOF'`
/// then body lines). Returns false when the
/// quote only starts an unquoted command
/// (`'echo' hunter2secret`), which the
/// caller claims as a whole line instead.
fn quoted_secret_command_ranges(
    text: &str,
    value_at: usize,
    bare_helper: bool,
    ranges: &mut Vec<SensitiveRange>,
) -> bool {
    let Some((inner_start, inner_end, after)) = quoted_segment(text, value_at) else {
        return false;
    };
    let tail = &text[after..];
    let same_line = &tail[..tail.find('\n').unwrap_or(tail.len())];
    let spaced_tail = same_line.trim_start_matches([' ', '\t']);
    let inner = &text[inner_start..inner_end];
    // A quoted word or flag fragment starting
    // an unquoted command (`'echo' hunter…`,
    // `'python3 -c' 'print(…)'`) falls through;
    // a complete quoted command with words
    // after it (`'echo …' borg list /repo`) is
    // the whole value.
    if same_line.starts_with([' ', '\t'])
        && !spaced_tail.is_empty()
        && !spaced_tail.starts_with([',', '}', ']', ';', '#'])
        && (!inner.trim().contains(char::is_whitespace)
            || spaced_tail.starts_with(['"', '\''])
            || ["-c", "-e", "--eval", "--command"]
                .iter()
                .any(|flag| inner.trim_end().ends_with(flag)))
    {
        return false;
    }
    if bare_helper && !inner.starts_with('!') {
        return true;
    }
    let bang = usize::from(inner.starts_with('!'));
    let delimiters = heredoc_delimiters(&inner[bang..]);
    if find_heredoc(&inner[bang..]).is_none()
        && !delimiters.is_empty()
        && let Some(extension_end) = heredoc_extension_end_multi(text, after, &delimiters)
    {
        secret_command_producer_ranges(
            &text[inner_start + bang..extension_end],
            inner_start + bang,
            ranges,
        );
        return true;
    }
    let before = ranges.len();
    secret_command_producer_ranges(&inner[bang..], inner_start + bang, ranges);
    let continuation = continuation_end(text, after);
    if continuation > after {
        if ranges[before..].iter().any(|range| range.end >= inner_end) {
            mask_glued_continuation(text, after, 0, ranges);
        } else if ranges.len() == before {
            secret_command_producer_ranges(
                &text[inner_start + bang..continuation],
                inner_start + bang,
                ranges,
            );
        }
    }
    true
}

/// A password-producing command flag
/// (`--password-command 'echo …'`, borg's
/// `--passcommand`, gocryptfs's `-extpass`): the
/// command's stdout is the password, so an
/// echo/printf literal inside it is the secret.
/// A command that reads it from elsewhere
/// (`pass show …`, `cat /dev/stdin`) stays.
fn password_command_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let lower = text.to_ascii_lowercase();
    for flag in [
        "--password-command",
        "--passcommand",
        "--passphrase-command",
        "--secret-command",
        "--token-command",
        "--credential-command",
        "--auth-command",
        "--api-key-command",
        "--password-cmd",
        "--askpass",
        "--extpass",
        "-extpass",
    ] {
        let mut from = 0;
        while let Some(at) = lower[from..].find(flag) {
            let start = from + at;
            from = start + flag.len();
            let rest = &text[start + flag.len()..];
            let rest = rest.trim_start_matches([' ', '\t', '=']);
            let value_at = text.len() - rest.len();
            if !quoted_secret_command_ranges(text, value_at, false, ranges)
                && quoted_segment(text, value_at).is_some()
            {
                // A quoted word starting an
                // unquoted command (`--passcommand
                // 'echo' hunter2secret`).
                let end = secret_command_value_end(rest);
                stdin_producer_ranges(&rest[..end], value_at, ranges);
            }
        }
    }
    password_command_assignment_ranges(text, &lower, ranges);
}

/// Whether a command-key stem names a secret:
/// a component (`api_key_command`, `tokenCmd`,
/// `BORG_PASSCOMMAND`) or a glued long word
/// (`mypasswordcommand`). Short glued tails are
/// ordinary words (`compasscommand`,
/// `monkey_command`, `keyboard_command`).
fn secret_command_stem(stem: &str) -> bool {
    const SECRET: &[&str] = &[
        "password",
        "passwd",
        "passphrase",
        "passcode",
        "pass",
        "secret",
        "token",
        "credential",
        "credentials",
        "auth",
        "oauth",
        "key",
        "pin",
        "otp",
        "totp",
        "mfa",
        "bearer",
        "session",
        "cookie",
        "signature",
        "csrf",
        "jwt",
        "psk",
        "cred",
        "creds",
        "pw",
        "sid",
    ];
    let lower = stem.to_ascii_lowercase();
    let mut components: Vec<String> = Vec::new();
    for part in stem.split(['-', '_', '.']) {
        // Camel boundaries only (`tokenCmd`,
        // `apiKey`); an all-caps component
        // (`SECRET`, `BORG_PASS`) is one word.
        let chars: Vec<char> = part.chars().collect();
        let mut word = String::new();
        for (i, c) in chars.iter().enumerate() {
            let boundary = c.is_ascii_uppercase()
                && !word.is_empty()
                && (chars[i - 1].is_ascii_lowercase()
                    || chars.get(i + 1).is_some_and(char::is_ascii_lowercase)
                        && chars[i - 1].is_ascii_uppercase()
                        && word.len() > 1);
            if boundary {
                components.push(word.to_ascii_lowercase());
                word = String::new();
            }
            word.push(*c);
        }
        if !word.is_empty() {
            components.push(word.to_ascii_lowercase());
        }
    }
    if components.iter().any(|c| SECRET.contains(&c.as_str())) {
        return true;
    }
    [
        "password",
        "passphrase",
        "passcode",
        "passwd",
        "secret",
        "token",
        "credential",
        "signature",
    ]
    .iter()
    .any(|word| lower.len() > word.len() && lower.ends_with(word))
}

/// Mask a secret command's producer literal,
/// including the git-helper function spelling
/// (`!f() { echo …; }; f`) and interpreter
/// producers (`python3 -c 'print("…")'`): the
/// producer claim splits compound commands
/// into pieces and leaves an assignment-shaped
/// piece (`echo username=alice`) to the
/// assignment claim for its secret names.
fn secret_command_producer_ranges(segment: &str, at: usize, ranges: &mut Vec<SensitiveRange>) {
    stdin_producer_ranges(segment, at, ranges);
}

/// Where an unquoted secret-command value
/// ends: the line end, or a top-level `;` /
/// `&&` / `||` outside quotes and braces
/// (interpreter code and helper bodies span
/// them).
fn secret_command_value_end(value: &str) -> usize {
    // The line end, a top-level `;`/`&&`/`||`,
    // or the end of a quoted span that runs
    // over lines (`sed -n '1a\\` then its
    // text, a multi-line `-c` program).
    let bytes = value.as_bytes();
    let mut quote: Option<u8> = None;
    let mut braces = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                } else if c == b'\\' && q == b'"' {
                    i += 1;
                }
            }
            None => match c {
                b'"' | b'\'' => quote = Some(c),
                b'\\' => i += 1,
                b'{' => braces += 1,
                b'}' => braces = braces.saturating_sub(1),
                b'\n' => return i,
                b';' if braces == 0 => return i,
                b'&' | b'|'
                    if braces == 0
                        && bytes.get(i + 1) == Some(&c)
                        && i > 0
                        && bytes[i - 1] == b' '
                        && bytes.get(i + 2) == Some(&b' ') =>
                {
                    return i - 1;
                }
                _ => {}
            },
        }
        i += 1;
    }
    value.len()
}

/// The assignment spelling of a secret-producing
/// command (`BORG_PASSCOMMAND='echo …'`,
/// `RESTIC_PASSWORD_COMMAND="echo …"`,
/// `passphrase_command: echo …`,
/// `TOKEN_COMMAND='echo …'`, `SSH_ASKPASS=…`,
/// `credential.helper = !echo …`, a JSON/YAML
/// key, a quoted flag value): the locator suffix
/// kept the whole value readable, echo literal
/// and all. Only a producer literal inside the
/// value masks; a command reading the secret
/// from elsewhere (`pass show …`) stays. An
/// ordinary command key (`build_command`,
/// `monkey_command`) is not claimed.
fn password_command_assignment_ranges(text: &str, lower: &str, ranges: &mut Vec<SensitiveRange>) {
    for suffix in ["command", "cmd", "eval", "askpass", "helper", "extpass"] {
        let mut from = 0;
        while let Some(at) = lower[from..].find(suffix) {
            let suffix_start = from + at;
            let suffix_end = suffix_start + suffix.len();
            from = suffix_end;
            // The suffix ends the key: a glued or
            // hyphenated continuation
            // (`passcommander`, `password-command-file`)
            // is a different key.
            let after_ok = text[suffix_end..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_ascii_alphanumeric() && !matches!(c, '_' | '-' | '.'));
            if !after_ok {
                continue;
            }
            // The full key name, walking back over
            // its components (`BORG_PASSCOMMAND`,
            // `credential.helper`, `--token-command`).
            let name_start = text[..suffix_start]
                .char_indices()
                .rev()
                .find(|(_, c)| !c.is_ascii_alphanumeric() && !matches!(c, '_' | '-' | '.'))
                .map_or(0, |(i, c)| i + c.len_utf8());
            let stem = &text[name_start..suffix_start];
            let bare_helper = suffix == "helper" && stem.is_empty();
            let claimed = match suffix {
                "askpass" => {
                    stem.is_empty()
                        || stem.ends_with(['_', '-', '.'])
                        || matches!(stem.to_ascii_lowercase().as_str(), "ssh" | "sudo" | "git")
                }
                "extpass" => stem.is_empty() || stem.ends_with(['_', '-', '.']),
                "helper" => bare_helper || secret_command_stem(stem),
                _ => secret_command_stem(stem),
            };
            if !claimed {
                continue;
            }
            let rest = &text[suffix_end..];
            let spaced = rest.starts_with([' ', '\t']);
            // A quoted key's closing quote sits
            // between the name and its separator.
            let rest = rest
                .trim_start_matches([' ', '\t'])
                .strip_prefix(['"', '\''])
                .map_or(rest.trim_start_matches([' ', '\t']), |rest| {
                    rest.trim_start_matches([' ', '\t'])
                });
            let value = rest
                .strip_prefix('=')
                .filter(|tail| !tail.starts_with('='))
                .or_else(|| {
                    rest.strip_prefix(':')
                        .filter(|tail| !tail.starts_with([':', '/']))
                })
                .or_else(|| {
                    // A quoted flag value
                    // (`--token-command 'echo …'`,
                    // `git config credential.helper
                    // '!echo …'`) and a bare git
                    // helper bang (`helper !echo …`)
                    // carry no separator.
                    let trimmed = rest.trim_start_matches([' ', '\t']);
                    let quoted = quoted_segment(text, text.len() - trimmed.len()).is_some();
                    (spaced && (quoted || trimmed.starts_with('!'))).then_some(trimmed)
                });
            let Some(value) = value else {
                continue;
            };
            let value = value.trim_start_matches([' ', '\t']);
            let value_at = text.len() - value.len();
            if quoted_secret_command_ranges(text, value_at, bare_helper, ranges) {
                continue;
            }
            // Unquoted config value: the command
            // runs to the end of the line (a `;`
            // or `&&` ends it sooner, unless it
            // sits inside quotes — interpreter
            // code — or a helper function body).
            // A lone trailing quote is the
            // enclosing string's
            // (`Environment="…=echo …"`), not
            // part of the command.
            let mut end = secret_command_value_end(value);
            // A heredoc value spans lines
            // (`token_command: cat <<EOF` then
            // the body): extend through the
            // delimiter lines. The whole first
            // line is the command, `;` and all,
            // when it opens a heredoc.
            let first_line_end = value.find('\n').unwrap_or(value.len());
            let delimiters = heredoc_delimiters(&value[..first_line_end]);
            if !delimiters.is_empty() {
                end = first_line_end;
            }
            let extension = (!delimiters.is_empty())
                .then(|| heredoc_extension_end_multi(text, value_at + end, &delimiters))
                .flatten();
            let segment_end = extension.map_or(end, |extension_end| extension_end - value_at);
            let mut segment = value[..segment_end].trim_end();
            if extension.is_none() {
                for quote in ['"', '\''] {
                    if segment.ends_with(quote) && segment.matches(quote).count() == 1 {
                        segment = segment[..segment.len() - 1].trim_end();
                    }
                }
            }
            if bare_helper && !segment.starts_with('!') {
                continue;
            }
            let bang = usize::from(segment.starts_with('!'));
            if segment.len() > bang {
                secret_command_producer_ranges(&segment[bang..], value_at + bang, ranges);
            }
        }
    }
}

/// Terraform `variable`/`output` blocks: the secret
/// is named by the block label, the value hides
/// under `default =`/`value =` (`variable
/// "db_password" { default = "…" }`), or the block
/// declares `sensitive = true`. Only a literal
/// value masks; a reference (`value =
/// aws_db.main.password`) stays, as does a
/// non-secret variable's default.
fn terraform_block_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let lower = text.to_ascii_lowercase();
    for keyword in ["variable", "output"] {
        let mut from = 0;
        while let Some(at) = lower[from..].find(keyword) {
            let start = from + at;
            let after = start + keyword.len();
            from = after;
            let boundary = text[..start]
                .chars()
                .next_back()
                .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'));
            let rest = text[after..].trim_start();
            if !boundary || !rest.starts_with('"') {
                continue;
            }
            let label = &rest[1..];
            let Some(close) = label.find('"') else {
                continue;
            };
            let label = &label[..close];
            let block_rest = rest[close + 2..].trim_start();
            if !block_rest.starts_with('{') {
                continue;
            }
            let block_at = text.len() - block_rest.len();
            // Balanced braces, quote-aware, bounded.
            let mut depth = 0usize;
            let mut block_end = text.len();
            let mut i = block_at;
            while i < text.len() && i < block_at + 8192 {
                let c = text[i..].chars().next().unwrap_or(' ');
                match c {
                    '"' | '\'' => {
                        i = quoted_segment(text, i).map_or(text.len(), |(_, _, after)| after);
                        continue;
                    }
                    '{' => depth += 1,
                    '}' => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            block_end = i;
                            break;
                        }
                    }
                    _ => {}
                }
                i += c.len_utf8();
            }
            let block = &lower[block_at..block_end];
            let sensitive = block.split("sensitive").nth(1).is_some_and(|tail| {
                tail.trim_start()
                    .strip_prefix('=')
                    .is_some_and(|tail| tail.trim_start().starts_with("true"))
            });
            if !xml_secret_name(label) && !sensitive {
                continue;
            }
            let attr = if keyword == "variable" {
                "default"
            } else {
                "value"
            };
            let mut scan = 0;
            while let Some(at) = block[scan..].find(attr) {
                let attr_at = scan + at;
                let attr_after = attr_at + attr.len();
                let attr_boundary = block[..attr_at]
                    .chars()
                    .next_back()
                    .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'));
                let tail = block[attr_after..].trim_start();
                if attr_boundary && tail.starts_with('=') && !tail.starts_with("==") {
                    let value = tail[1..].trim_start();
                    // Literal only: a reference or
                    // expression names where the
                    // secret comes from.
                    if value.starts_with(['"', '\'', '[', '{'])
                        || value.chars().next().is_some_and(|c| c.is_ascii_digit())
                    {
                        let value_at =
                            block_at + attr_after + (block[attr_after..].len() - value.len());
                        assignment_value_ranges(
                            text,
                            block_at + attr_at,
                            &text[value_at..],
                            false,
                            ranges,
                        );
                    }
                    break;
                }
                scan = attr_after;
            }
        }
    }
}

/// Encoded separators (`password%3D…`, `token\u003d…`,
/// `password&#61;…`, `password&equals;…`): the name
/// and value survive percent/JSON/HTML encoding of
/// the `=`/`:` between them, so no assignment shape
/// claims the value. The encoded parameter
/// separators (`%26`/`%23`) end it.
fn encoded_separator_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    const SEPARATORS: &[&str] = &[
        "%3d", "%3a", "%253d", "%253a", "\\u003d", "\\u003a", "\\x3d", "\\x3a", "&#61;", "&#x3d;",
        "&#58;", "&#x3a;", "&equals;", "&colon;",
        // Semicolon-less numeric references (`password
        // &#61hunter`): HTML parsers still decode them
        // when no digit follows.
        "&#61", "&#58",
    ];
    let lower = text.to_ascii_lowercase();
    for name in [
        "password",
        "passwd",
        "passphrase",
        "passcode",
        "token",
        "secret",
        "apikey",
        "api_key",
        "api-key",
        "credential",
        "privatekey",
        "private_key",
        "signature",
        "session",
        "oauth",
        "auth",
        "bearer",
        "csrf",
        "otp",
        "psk",
        "pwd",
        "pass",
    ] {
        let mut from = 0;
        while let Some(at) = lower[from..].find(name) {
            let start = from + at;
            let after = start + name.len();
            from = after;
            // An encoded parameter separator in front
            // (`state=abc%26token%3D…`) is a boundary,
            // a letter is not (`monkey%3D…`).
            let before = &lower[..start];
            let boundary = before
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_ascii_alphanumeric())
                || ["%26", "%3f", "%23", "%2526"]
                    .iter()
                    .any(|sep| before.ends_with(sep));
            // A letter straight after the name is an
            // ordinary word (`author%3D…`, `tokens%3D…`);
            // a separator component (`token_value%3D…`)
            // still names the secret.
            let word_continues = text[after..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric());
            if !boundary || word_continues {
                continue;
            }
            // Suffix components ride along as in a
            // plain assignment (`db_password%3D…` is
            // found at `password`, `token_value%3D…`
            // steps over `_value`).
            let consumed = assignment_suffix_len(&text[after..]);
            let rest = &lower[after + consumed..];
            // A quoted key (`"password"%3A…`) steps
            // over its closing quote first, and encoded
            // spacing rides on either side of the
            // separator (`password%20%3D%20…`,
            // `password %3D …`).
            let mut rest = rest.strip_prefix(['"', '\'']).unwrap_or(rest);
            loop {
                let stripped = rest
                    .strip_prefix("%20")
                    .or_else(|| rest.strip_prefix("%09"))
                    .or_else(|| rest.strip_prefix([' ', '\t']));
                match stripped {
                    Some(next) => rest = next,
                    None => break,
                }
            }
            let Some(sep_len) = SEPARATORS
                .iter()
                .find(|sep| {
                    rest.starts_with(*sep)
                        && !(matches!(**sep, "&#61" | "&#58")
                            && rest[sep.len()..]
                                .chars()
                                .next()
                                .is_some_and(|c| c.is_ascii_digit()))
                })
                .map(|sep| sep.len())
            else {
                continue;
            };
            mask_encoded_value(
                text,
                &lower,
                &text[text.len() - rest.len() + sep_len..],
                ranges,
            );
        }
    }
}

/// Mask an encoded assignment's value: encoded
/// spacing/quotes stepped over, the value runs
/// to the next parameter or delimiter.
fn mask_encoded_value(text: &str, lower: &str, value: &str, ranges: &mut Vec<SensitiveRange>) {
    let mut value = value;
    // A space after an encoded colon
    // (`password\u003a …`, `password%3A%20…`)
    // is still the separator's spacing.
    loop {
        let stripped = value
            .strip_prefix("%20")
            .or_else(|| value.strip_prefix("%09"))
            .or_else(|| value.strip_prefix([' ', '\t']));
        match stripped {
            Some(next) => value = next,
            None => break,
        }
    }
    // An encoded quote wraps the value
    // (`password%3d%22…%22`).
    let value = value
        .strip_prefix("%22")
        .or_else(|| value.strip_prefix("%27"))
        .or_else(|| value.strip_prefix(['"', '\'']))
        .unwrap_or(value);
    let value_at = text.len() - value.len();
    let lower_value = &lower[value_at..];
    let mut end = value_at;
    for (i, c) in value.char_indices() {
        if c.is_whitespace()
            || matches!(c, '"' | '\'' | '<' | '>' | '&' | '#' | ';' | ',' | '}')
                && !lower_value[i..].starts_with("&#")
            || ["%26", "%23", "%22", "%27", "%3c", "%2526"]
                .iter()
                .any(|sep| lower_value[i..].starts_with(sep))
        {
            break;
        }
        end = value_at + i + c.len_utf8();
    }
    let shown = &text[value_at..end];
    if end - value_at >= 4
        && !shown.starts_with(['$', '<', '*'])
        && !matches!(
            shown.to_ascii_lowercase().as_str(),
            "true" | "false" | "null" | "none"
        )
    {
        ranges.push(SensitiveRange {
            start: value_at,
            end,
        });
    }
}

/// One escape at the start of `rest` decoding to a
/// character: `\uXXXX`, `\xXX`, `%XX`, `&#NN;`,
/// `&#xNN;`. Returns the character and byte length.
fn decode_escape(rest: &str) -> Option<(char, usize)> {
    let bytes = rest.as_bytes();
    let hex = |s: &str| u32::from_str_radix(s, 16).ok().and_then(char::from_u32);
    if rest.starts_with("\\u") && rest.len() >= 6 {
        return hex(&rest[2..6]).map(|c| (c, 6));
    }
    if (rest.starts_with("\\x") || rest.starts_with('%')) && rest.len() >= 3 {
        let at = if rest.starts_with('%') { 1 } else { 2 };
        return rest.get(at..at + 2).and_then(hex).map(|c| (c, at + 2));
    }
    if rest.starts_with("&#") {
        let end = rest.find(';')?;
        if end > 10 {
            return None;
        }
        let body = &rest[2..end];
        let value = body.strip_prefix(['x', 'X']).map_or_else(
            || body.parse::<u32>().ok(),
            |h| u32::from_str_radix(h, 16).ok(),
        );
        return value.and_then(char::from_u32).map(|c| (c, end + 1));
    }
    let _ = bytes;
    None
}

/// Secret names with a letter escape-encoded or
/// split by invisible format characters
/// (`"pass\u0077ord": "…"`, `pass\u{200b}word=…`,
/// `\u0070assword=…`): the decoded name assigns the
/// same value the plain spelling does, and no plain
/// scan sees the name at all.
fn obfuscated_name_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    const INVISIBLE: &[char] = &['\u{200b}', '\u{200c}', '\u{200d}', '\u{feff}', '\u{00ad}'];
    let lower = text.to_ascii_lowercase();
    for name in [
        "passphrase",
        "password",
        "passcode",
        "credential",
        "privatekey",
        "private_key",
        "signature",
        "passwd",
        "secret",
        "apikey",
        "api_key",
        "api-key",
        "session",
        "bearer",
        "token",
        "oauth",
        "auth",
        "csrf",
        "otp",
        "psk",
        "pwd",
        "pass",
    ] {
        let mut candidates: Vec<usize> = lower
            .match_indices(&name[..1])
            .map(|(at, _)| at)
            .chain(text.match_indices('\\').map(|(at, _)| at))
            .chain(text.match_indices('%').map(|(at, _)| at))
            .chain(text.match_indices('&').map(|(at, _)| at))
            .collect();
        candidates.sort_unstable();
        candidates.dedup();
        for start in candidates {
            let boundary = text[..start]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
            if !boundary {
                continue;
            }
            let mut cursor = start;
            let mut obfuscated = false;
            let mut matched = true;
            for want in name.chars() {
                while text[cursor..].starts_with(INVISIBLE) {
                    obfuscated = true;
                    cursor += text[cursor..].chars().next().map_or(0, char::len_utf8);
                }
                if lower[cursor..].starts_with(want) {
                    cursor += want.len_utf8();
                } else if let Some((decoded, len)) = decode_escape(&text[cursor..]) {
                    if decoded.to_ascii_lowercase() == want {
                        obfuscated = true;
                        cursor += len;
                    } else {
                        matched = false;
                        break;
                    }
                } else {
                    matched = false;
                    break;
                }
            }
            if !matched {
                continue;
            }
            while text[cursor..].starts_with(INVISIBLE) {
                obfuscated = true;
                cursor += text[cursor..].chars().next().map_or(0, char::len_utf8);
            }
            if !obfuscated
                || text[cursor..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphanumeric())
            {
                continue;
            }
            cursor += assignment_suffix_len(&text[cursor..]);
            let rest = text[cursor..].trim_start_matches([' ', '\t']);
            let rest = rest.strip_prefix(['"', '\'']).unwrap_or(rest);
            let rest = rest.trim_start_matches([' ', '\t']);
            let sep_len = [
                "::=", ":=", "=>", "::", "=", ":", "\u{ff1d}", "\u{ff1a}", "%3d", "%3a", "\\u003d",
                "\\u003a", "\\x3d", "\\x3a", "&#61;", "&#58;",
            ]
            .iter()
            .find(|sep| rest.to_ascii_lowercase().starts_with(*sep))
            .map(|sep| sep.len());
            let Some(sep_len) = sep_len else { continue };
            mask_encoded_value(text, &lower, &rest[sep_len..], ranges);
        }
    }
}

fn setter_secret_name(name: &str) -> bool {
    xml_secret_name(name)
        || name.to_ascii_lowercase().contains("authorization")
        || name.eq_ignore_ascii_case("cookie")
}
// One argument at `at`: quoted inner range or a
// bare token, plus the offset just past it.
fn setter_argument(text: &str, at: usize) -> Option<(usize, usize, usize)> {
    let rest = text[at..].trim_start_matches([' ', '\t']);
    let at = text.len() - rest.len();
    if let Some((start, end, after)) = quoted_segment(text, at) {
        return Some((start, end, after));
    }
    let len = rest
        .char_indices()
        .find(|(_, c)| c.is_whitespace() || matches!(c, ',' | ')' | ';' | ']'))
        .map_or(rest.len(), |(i, _)| i);
    (len > 0).then_some((at, at + len, at + len))
}
fn mask_setter_value(text: &str, at: usize, ranges: &mut Vec<SensitiveRange>) {
    if let Some((start, end, after)) = setter_argument(text, at) {
        let value = &text[start..end];
        let quoted = start > 0
            && text[..start]
                .chars()
                .next_back()
                .is_some_and(|c| matches!(c, '"' | '\'' | '`'));
        // A bare call (`define('DB_PASSWORD',
        // getenv('DB_PASSWORD'))`) names where the
        // secret lives, not the secret.
        if end - start >= 4
            && (quoted || !value.contains('('))
            && !value.starts_with(['$', '<', '*'])
            && !matches!(
                value.to_ascii_lowercase().as_str(),
                "true" | "false" | "null" | "none"
            )
        {
            ranges.push(SensitiveRange { start, end });
            // A concatenated tail (`define('TOKEN',
            // 'hunter' . '2secret')`) is part of the
            // same value.
            if quoted {
                concat_continuation_ranges(text, after, true, false, ranges);
            }
        }
    }
}

/// Setter calls and index assignments naming the
/// secret one argument over (`os.environ["PASSWORD"]
/// = "…"`, `config.set("db.password", "…")`,
/// `req.setHeader("x-api-key", "…")`,
/// `db.changeUserPassword("alice", "…")`): no
/// assignment separator touches the value itself.
/// A non-secret name (`config.set("theme", "dark")`)
/// leaves its value readable.
fn setter_call_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    for (open, _) in text.match_indices('(') {
        let before = text[..open].trim_end_matches([' ', '\t']);
        let name_start = before
            .char_indices()
            .rev()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '$')))
            .map_or(0, |(i, c)| i + c.len_utf8());
        let callee = before[name_start..].to_ascii_lowercase();
        let last = callee.rsplit('.').next().unwrap_or(&callee);
        let setter = matches!(
            last,
            // PHP `define('DB_PASSWORD', '…')` names
            // the secret one argument over exactly as
            // a config setter does; a non-secret name
            // (`define('APP_NAME', …)`) stays readable.
            "define"
                | "set"
                | "put"
                | "putenv"
                | "setenv"
                | "setdefault"
                | "setproperty"
                | "setenvironmentvariable"
                | "setheader"
                | "addheader"
                | "set_header"
                | "add_header"
        );
        let squashed = last.replace('_', "");
        let password_change = squashed.contains("password")
            && ["change", "set", "reset", "update", "create"]
                .iter()
                .any(|word| squashed.contains(word));
        if !setter && !password_change {
            continue;
        }
        let Some((name_at, name_end, after_name)) = setter_argument(text, open + 1) else {
            continue;
        };
        let rest = text[after_name..].trim_start_matches([' ', '\t']);
        let Some(rest) = rest.strip_prefix(',') else {
            continue;
        };
        let value_at = text.len() - rest.len();
        if password_change || setter_secret_name(&text[name_at..name_end]) {
            mask_setter_value(text, value_at, ranges);
        }
    }
    index_assignment_ranges(text, ranges);
    curl_constant_ranges(text, ranges);
    // C preprocessor: `#define API_TOKEN hunter2…`
    // or `#define API_TOKEN "hunter2…"`. The name
    // must be secret-named; a macro with parameters
    // (`#define MAX(a, b) …`) or a plain constant
    // (`#define BUFFER_SIZE 4096`) stays readable.
    for (at, _) in text.match_indices("#define") {
        let boundary = text[..at]
            .chars()
            .next_back()
            .is_none_or(|c| c == '\n' || c.is_whitespace());
        if !boundary {
            continue;
        }
        let rest = text[at + "#define".len()..].trim_start_matches([' ', '\t']);
        let name_len = rest
            .char_indices()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_'))
            .map_or(rest.len(), |(i, _)| i);
        if name_len == 0 || rest[name_len..].starts_with('(') {
            continue;
        }
        if setter_secret_name(&rest[..name_len]) {
            mask_setter_value(text, text.len() - rest.len() + name_len, ranges);
        }
    }
}

type CallArguments = (Vec<(usize, usize)>, Vec<(usize, usize)>);

/// A call's top-level arguments: quoted literals
/// in order, plus each argument's raw span.
fn call_arguments(text: &str, open: usize) -> CallArguments {
    // Top-level arguments: quoted literals in
    // order, plus each argument's raw span.
    let mut quoted: Vec<(usize, usize)> = Vec::new();
    let mut raw_args: Vec<(usize, usize)> = Vec::new();
    let mut depth = 0usize;
    let mut arg_start = open + 1;
    let mut i = open + 1;
    while i < text.len() {
        let c = text[i..].chars().next().unwrap_or(' ');
        match c {
            '"' | '\'' => {
                if let Some((start, end, after)) = quoted_segment(text, i) {
                    quoted.push((start, end));
                    i = after;
                    continue;
                }
            }
            '`' => {
                if let Some(close) = text[i + 1..].find('`') {
                    quoted.push((i + 1, i + 1 + close));
                    i = i + 1 + close + 1;
                    continue;
                }
            }
            '(' | '[' | '{' => depth += 1,
            ')' if depth == 0 => break,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                raw_args.push((arg_start, i));
                arg_start = i + 1;
            }
            '\n' if depth == 0 && raw_args.is_empty() && quoted.is_empty() => {}
            _ => {}
        }
        i += c.len_utf8();
    }
    raw_args.push((arg_start, i.min(text.len())));
    (quoted, raw_args)
}

/// Which quoted arguments of a credential call are
/// the secret, by callee shape (see
/// `credential_call_ranges`).
fn credential_call_mask_indices(
    text: &str,
    callee: &str,
    last: &str,
    squashed: &str,
    quoted_len: usize,
    raw_args: &[(usize, usize)],
) -> Vec<usize> {
    let password_change = matches!(
        squashed,
        "setpassword"
            | "setpassphrase"
            | "setpasscode"
            | "settoken"
            | "setapikey"
            | "setsecret"
            | "changepassword"
            | "resetpassword"
            | "updatepassword"
            | "createpassword"
    );
    if password_change {
        // One literal is the new secret; with two,
        // the first names the account (the setter
        // scan already claims the second).
        return if quoted_len == 1 {
            vec![0]
        } else {
            (1..quoted_len).collect()
        };
    } else if matches!(
        squashed,
        "hashpassword"
            | "passwordhash"
            | "verifypassword"
            | "checkpassword"
            | "validatepassword"
            | "comparepassword"
            | "encodepassword"
            | "encryptpassword"
            | "hashpassphrase"
            | "verifypassphrase"
            | "hashpw"
    ) || (last == "hash"
        && ["argon2", "bcrypt", "scrypt"]
            .iter()
            .any(|word| callee.contains(word)))
        || (callee.contains("password")
            && matches!(squashed, "encode" | "matches" | "hash" | "verify" | "check"))
        || (matches!(squashed, "equals" | "equalsignorecase")
            && ["password", "passwd", "secret", "token", "apikey"]
                .iter()
                .any(|word| callee.contains(word)))
    {
        return vec![0];
    } else if last == "pbkdf2_hmac" {
        // The first literal names the digest; the
        // password is the second.
        return vec![1];
    } else if (matches!(
        squashed,
        "login" | "authenticate" | "basicauth" | "httpbasicauth" | "digestauth" | "auth"
    ) || callee.contains("credential")
        || callee.contains("passwordauthentication"))
        && quoted_len >= 2
    {
        return vec![1];
    } else if matches!(
        squashed,
        "strcmp"
            | "strncmp"
            | "strcasecmp"
            | "timingsafeequal"
            | "comparedigest"
            | "securecompare"
            | "constanttimecompare"
    ) {
        let named = raw_args.iter().any(|(start, end)| {
            let arg = text[*start..*end].trim().to_ascii_lowercase();
            !arg.starts_with(['"', '\'', '`'])
                && [
                    "password",
                    "passwd",
                    "passphrase",
                    "secret",
                    "token",
                    "apikey",
                    "api_key",
                ]
                .iter()
                .any(|word| arg.contains(word))
        });
        if named {
            return (0..quoted_len).collect();
        }
    }
    Vec::new()
}

/// Credential calls whose name claims the literal
/// argument: single-argument password setters
/// (`setPassword("…")`, where the two-argument
/// setter scan saw no name/value pair), hash/verify
/// helpers (`hashPassword("…")`,
/// `password_hash("…", …)`, `bcrypt.hashpw(b"…",
/// salt)`, `hashlib.pbkdf2_hmac('sha256', b'…', …)`),
/// login/auth pairs and credential constructors
/// (`login("alice", "…")`, `db.auth("alice", "…")`,
/// `new NetworkCredential("alice", "…")` — the
/// second literal is the secret, the username
/// stays), and constant-time comparisons against a
/// secret-named variable (`strcmp(password, "…")`).
/// A generic `hash("…")`, a one-argument
/// `login("alice")`, `setPasswordField("…")`, and
/// `strcmp("alice", "bob")` stay readable.
fn credential_call_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    for (open, _) in text.match_indices('(') {
        let before = text[..open].trim_end_matches([' ', '\t']);
        let name_start = before
            .char_indices()
            .rev()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '$' | ':')))
            .map_or(0, |(i, c)| i + c.len_utf8());
        let callee = before[name_start..].to_ascii_lowercase();
        if callee.is_empty() {
            continue;
        }
        let last = callee
            .rsplit(['.', ':'])
            .find(|part| !part.is_empty())
            .unwrap_or(&callee);
        let squashed = last.replace('_', "");
        let (quoted, raw_args) = call_arguments(text, open);
        if quoted.is_empty() {
            continue;
        }
        let mask = |idx: usize, ranges: &mut Vec<SensitiveRange>| {
            if let Some((start, end)) = quoted.get(idx) {
                let value = &text[*start..*end];
                if end - start >= 4
                    && !value.starts_with(['$', '<', '*'])
                    && !matches!(
                        value.to_ascii_lowercase().as_str(),
                        "true" | "false" | "null" | "none"
                    )
                {
                    ranges.push(SensitiveRange {
                        start: *start,
                        end: *end,
                    });
                }
            }
        };
        for idx in
            credential_call_mask_indices(text, &callee, last, &squashed, quoted.len(), &raw_args)
        {
            mask(idx, ranges);
        }
    }
}

/// A secret name split across concatenated quoted
/// fragments (`"pass" + "word" = "…"`,
/// `["api" + "_key"]: "…"`): no single name token
/// for the assignment scan to claim. The fragments
/// must spell a secret name exactly and a separator
/// must follow, so building the word as a value
/// (`label = "pass" + "word"`) stays readable.
fn split_name_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    for (plus, _) in text.match_indices('+') {
        // The quoted fragment ending before the `+`.
        let before = text[..plus].trim_end_matches([' ', '\t']);
        let Some(quote) = before
            .chars()
            .next_back()
            .filter(|c| matches!(c, '"' | '\''))
        else {
            continue;
        };
        let inner_end = before.len() - quote.len_utf8();
        let Some(open) = before[..inner_end].rfind(quote) else {
            continue;
        };
        let mut name = before[open + quote.len_utf8()..inner_end].to_ascii_lowercase();
        let mut cursor = plus + 1;
        loop {
            let rest = text[cursor..].trim_start_matches([' ', '\t']);
            let rest_at = text.len() - rest.len();
            let Some((start, end, after)) = quoted_segment(text, rest_at) else {
                break;
            };
            name.push_str(&text[start..end].to_ascii_lowercase());
            cursor = after;
            let rest = text[cursor..].trim_start_matches([' ', '\t']);
            if let Some(rest) = rest.strip_prefix('+') {
                cursor = text.len() - rest.len();
            } else {
                break;
            }
        }
        let normalized: String = name.chars().filter(|c| !matches!(c, '_' | '-')).collect();
        if !matches!(
            normalized.as_str(),
            "password"
                | "passphrase"
                | "passcode"
                | "passwd"
                | "apikey"
                | "secret"
                | "token"
                | "credential"
                | "privatekey"
                | "accesstoken"
                | "clientsecret"
        ) {
            continue;
        }
        let rest = text[cursor..].trim_start_matches([' ', '\t']);
        let rest = rest.strip_prefix(']').map_or(rest, str::trim_start);
        let (sep_len, colon) = if rest.starts_with("=>") {
            (2, false)
        } else if rest.starts_with('=') && !rest.starts_with("==") {
            (1, false)
        } else if rest.starts_with(':') {
            (1, true)
        } else {
            continue;
        };
        assignment_value_ranges(text, open, &rest[sep_len..], colon, ranges);
    }
}

/// Index assignment into an env/config/headers map.
fn index_assignment_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    // Index assignment into an env/config/headers
    // map: `environ["API_TOKEN"] = "…"`.
    for (open, _) in text.match_indices('[') {
        let before = text[..open].trim_end_matches([' ', '\t']);
        let name_start = before
            .char_indices()
            .rev()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '$')))
            .map_or(0, |(i, c)| i + c.len_utf8());
        let receiver = before[name_start..].to_ascii_lowercase();
        if !["env", "config", "setting", "secret", "header", "credential"]
            .iter()
            .any(|word| receiver.contains(word))
        {
            continue;
        }
        let Some((name_at, name_end, after_name)) = setter_argument(text, open + 1) else {
            continue;
        };
        if !setter_secret_name(&text[name_at..name_end]) {
            continue;
        }
        let rest = text[after_name..].trim_start_matches([' ', '\t']);
        let Some(rest) = rest.strip_prefix(']') else {
            continue;
        };
        let rest = rest.trim_start_matches([' ', '\t']);
        if let Some(rest) = rest.strip_prefix('=')
            && !rest.starts_with('=')
        {
            mask_setter_value(text, text.len() - rest.len(), ranges);
        }
    }
}

/// libcurl credential constants.
fn curl_constant_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    // libcurl's credential constants name the value
    // one argument over (`CURLOPT_USERPWD,
    // "alice:…"`, `CURLOPT_PASSWORD, "…"`).
    for needle in ["CURLOPT_USERPWD", "CURLOPT_PASSWORD"] {
        let mut from = 0;
        while let Some(at) = text[from..].find(needle) {
            let after = from + at + needle.len();
            let rest = text[after..].trim_start_matches([' ', '\t']);
            if let Some(rest) = rest.strip_prefix(',') {
                let value_at = text.len() - rest.len();
                if let Some((start, end, _)) = setter_argument(text, value_at) {
                    let value = &text[start..end];
                    let secret_at = if needle == "CURLOPT_USERPWD" {
                        value.find(':').map(|colon| start + colon + 1)
                    } else {
                        Some(start)
                    };
                    if let Some(secret_at) = secret_at
                        && end - secret_at >= 4
                    {
                        ranges.push(SensitiveRange {
                            start: secret_at,
                            end,
                        });
                    }
                }
            }
            from = after;
        }
    }
}

/// Labelled identifiers whose value shape alone is
/// an ordinary number or token (`passport number:
/// X12345678`, `dob: 1990-01-15`, `routing number:
/// 021000021`, `session id: …`): the label plus a
/// value of the right shape is the claim, so prose
/// (`account number is required`) stays readable.
#[derive(Clone, Copy, PartialEq)]
enum LabelKind {
    Passport,
    Dob,
    Ssn,
    Tax,
    Routing,
    Account,
    SortCode,
    DriverLicense,
    Aadhaar,
    SessionId,
    Cvv,
    NiNumber,
    Sin,
    SecurityAnswer,
    AccessCode,
    NtHash,
}

const LABELLED_IDENTIFIERS: &[(&str, LabelKind)] = &[
    ("safe combination", LabelKind::AccessCode),
    ("combination lock", LabelKind::AccessCode),
    ("door code", LabelKind::AccessCode),
    ("gate code", LabelKind::AccessCode),
    ("alarm code", LabelKind::AccessCode),
    ("garage code", LabelKind::AccessCode),
    ("keypad code", LabelKind::AccessCode),
    ("entry code", LabelKind::AccessCode),
    ("lock code", LabelKind::AccessCode),
    ("puk code", LabelKind::AccessCode),
    ("nt hash", LabelKind::NtHash),
    ("lm hash", LabelKind::NtHash),
    ("ntlm", LabelKind::NtHash),
    ("puk", LabelKind::AccessCode),
    ("national insurance number", LabelKind::NiNumber),
    ("social insurance number", LabelKind::Sin),
    ("mother's maiden name", LabelKind::SecurityAnswer),
    ("mothers maiden name", LabelKind::SecurityAnswer),
    ("security question answer", LabelKind::SecurityAnswer),
    ("card verification value", LabelKind::Cvv),
    ("card verification code", LabelKind::Cvv),
    ("national insurance", LabelKind::NiNumber),
    ("social insurance", LabelKind::Sin),
    ("security answer", LabelKind::SecurityAnswer),
    ("secret answer", LabelKind::SecurityAnswer),
    ("maiden name", LabelKind::SecurityAnswer),
    ("security code", LabelKind::Cvv),
    ("ni number", LabelKind::NiNumber),
    ("social security number", LabelKind::Ssn),
    ("employer identification number", LabelKind::Tax),
    ("driver's license", LabelKind::DriverLicense),
    ("drivers license", LabelKind::DriverLicense),
    ("driver license", LabelKind::DriverLicense),
    ("driver's licence", LabelKind::DriverLicense),
    ("drivers licence", LabelKind::DriverLicense),
    ("driver licence", LabelKind::DriverLicense),
    ("driving license", LabelKind::DriverLicense),
    ("driving licence", LabelKind::DriverLicense),
    ("date of birth", LabelKind::Dob),
    ("date-of-birth", LabelKind::Dob),
    ("birth date", LabelKind::Dob),
    ("birthdate", LabelKind::Dob),
    ("passport", LabelKind::Passport),
    ("social security", LabelKind::Ssn),
    ("routing number", LabelKind::Routing),
    ("account number", LabelKind::Account),
    ("acct number", LabelKind::Account),
    ("bank account", LabelKind::Account),
    ("account no", LabelKind::Account),
    ("acct no", LabelKind::Account),
    ("sort code", LabelKind::SortCode),
    ("session id", LabelKind::SessionId),
    ("session-id", LabelKind::SessionId),
    ("taxpayer id", LabelKind::Tax),
    ("tax id", LabelKind::Tax),
    ("aadhaar", LabelKind::Aadhaar),
    ("aadhar", LabelKind::Aadhaar),
    ("routing", LabelKind::Routing),
    ("dob", LabelKind::Dob),
    ("ssn", LabelKind::Ssn),
    ("ein", LabelKind::Tax),
    ("nino", LabelKind::NiNumber),
    ("sin", LabelKind::Sin),
    ("cvv2", LabelKind::Cvv),
    ("cvv", LabelKind::Cvv),
    ("cvc", LabelKind::Cvv),
    ("csc", LabelKind::Cvv),
];

fn labelled_identifier_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let lower = text.to_ascii_lowercase();
    for &(label, kind) in LABELLED_IDENTIFIERS {
        let mut from = 0;
        while let Some(at) = lower[from..].find(label) {
            let start = from + at;
            let after = start + label.len();
            from = after;
            let boundary = text[..start]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_ascii_alphanumeric())
                && text[after..]
                    .chars()
                    .next()
                    .is_none_or(|c| !c.is_ascii_alphanumeric());
            if !boundary {
                continue;
            }
            // Filler (`passport number:`, `passport_no
            // =`), an optional separator, and a filler
            // `is` sit between label and value.
            let mut cursor = after;
            for _ in 0..2 {
                let rest = text[cursor..].trim_start_matches([' ', '\t', '_', '-', '#', '.']);
                cursor = text.len() - rest.len();
                let word_len = rest
                    .char_indices()
                    .find(|(_, c)| !c.is_ascii_alphabetic())
                    .map_or(rest.len(), |(i, _)| i);
                if matches!(
                    rest[..word_len].to_ascii_lowercase().as_str(),
                    "number" | "no" | "num" | "id"
                ) {
                    cursor += word_len;
                } else {
                    break;
                }
            }
            let rest = text[cursor..].trim_start_matches([' ', '\t']);
            let rest = rest
                .strip_prefix([':', '=', '\u{ff1a}', '\u{ff1d}'])
                .unwrap_or(rest)
                .trim_start_matches([' ', '\t']);
            let rest = if rest
                .get(..2)
                .is_some_and(|word| word.eq_ignore_ascii_case("is"))
                && rest[2..]
                    .chars()
                    .next()
                    .is_some_and(|c| !c.is_ascii_alphanumeric())
            {
                rest[2..].trim_start_matches([' ', '\t'])
            } else {
                rest
            };
            let value_at = text.len() - rest.len();
            let end = labelled_value_end(text, rest, value_at, kind);
            if let Some(end) = end
                && end > value_at
            {
                ranges.push(SensitiveRange {
                    start: value_at,
                    end,
                });
            }
        }
    }
}

/// End of a labelled identifier's value when it
/// has the shape its label claims.
fn labelled_value_end(text: &str, rest: &str, value_at: usize, kind: LabelKind) -> Option<usize> {
    // A run of digits with group separators.
    let digit_run = |seps: &[char]| -> (usize, usize) {
        let mut end = value_at;
        let mut digits = 0;
        for (i, c) in rest.char_indices() {
            if c.is_ascii_digit() {
                digits += 1;
            } else if !seps.contains(&c) {
                break;
            }
            end = value_at + i + c.len_utf8();
        }
        while end > value_at && !text[end - 1..end].chars().all(|c| c.is_ascii_digit()) {
            end -= 1;
        }
        (end, digits)
    };
    let token = |ok: &dyn Fn(char) -> bool| -> usize {
        rest.char_indices()
            .find(|(_, c)| !ok(*c))
            .map_or(rest.len(), |(i, _)| i)
    };
    match kind {
        LabelKind::Passport => {
            let len = token(&|c| c.is_ascii_alphanumeric());
            let value = &rest[..len];
            ((6..=12).contains(&len)
                && value.chars().any(|c| c.is_ascii_digit())
                && value.chars().any(|c| c.is_ascii_alphabetic()))
            .then_some(value_at + len)
        }
        LabelKind::Dob => {
            let (end, digits) = digit_run(&['-', '/']);
            let value = &text[value_at..end];
            (digits >= 6
                && value.matches(['-', '/']).count() == 2
                && value
                    .split(['-', '/'])
                    .all(|part| (1..=4).contains(&part.len())))
            .then_some(end)
        }
        LabelKind::Ssn => {
            // An impossible area/group/serial is
            // a placeholder, labelled or not
            // (`ssn 000-45-6789` stays).
            let (end, digits) = digit_run(&['-', ' ']);
            let only_digits: String = text[value_at..end]
                .chars()
                .filter(char::is_ascii_digit)
                .collect();
            let area: u32 = only_digits
                .get(..3)
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            (digits == 9
                && area != 0
                && area != 666
                && area < 900
                && &only_digits[3..5] != "00"
                && &only_digits[5..] != "0000")
                .then_some(end)
        }
        LabelKind::Tax | LabelKind::Routing => {
            let (end, digits) = digit_run(&['-', ' ']);
            (digits == 9).then_some(end)
        }
        LabelKind::Account => {
            let (end, digits) = digit_run(&['-', ' ']);
            ((6..=17).contains(&digits)).then_some(end)
        }
        LabelKind::SortCode => {
            let (end, digits) = digit_run(&['-', ' ']);
            (digits == 6).then_some(end)
        }
        LabelKind::Aadhaar => {
            let (end, digits) = digit_run(&['-', ' ']);
            (digits == 12).then_some(end)
        }
        LabelKind::DriverLicense => {
            let len = token(&|c| c.is_ascii_alphanumeric() || c == '-');
            let value = &rest[..len];
            ((5..=15).contains(&len) && value.chars().any(|c| c.is_ascii_digit()))
                .then_some(value_at + len)
        }
        LabelKind::SessionId => {
            let len =
                token(&|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '~' | '%'));
            let value = &rest[..len];
            (len >= 8
                && !matches!(
                    value.to_ascii_lowercase().as_str(),
                    "required" | "unknown" | "missing" | "expired" | "invalid" | "none" | "null"
                ))
            .then_some(value_at + len)
        }
        LabelKind::Cvv
        | LabelKind::NiNumber
        | LabelKind::Sin
        | LabelKind::SecurityAnswer
        | LabelKind::AccessCode
        | LabelKind::NtHash => labelled_extra_value_end(text, rest, value_at, kind),
    }
}

/// End of a card-code, national-insurance, SIN, or
/// security-answer value when it has the shape its
/// label claims.
fn labelled_extra_value_end(
    text: &str,
    rest: &str,
    value_at: usize,
    kind: LabelKind,
) -> Option<usize> {
    let digit_run = |seps: &[char]| -> (usize, usize) {
        let mut end = value_at;
        let mut digits = 0;
        for (i, c) in rest.char_indices() {
            if c.is_ascii_digit() {
                digits += 1;
            } else if !seps.contains(&c) {
                break;
            }
            end = value_at + i + c.len_utf8();
        }
        while end > value_at && !text[end - 1..end].chars().all(|c| c.is_ascii_digit()) {
            end -= 1;
        }
        (end, digits)
    };
    let token = |ok: &dyn Fn(char) -> bool| -> usize {
        rest.char_indices()
            .find(|(_, c)| !ok(*c))
            .map_or(rest.len(), |(i, _)| i)
    };
    match kind {
        LabelKind::Cvv => {
            // The 3-4 digit card code; a longer run
            // is some other number (`cvv: 123456` is
            // a pairing code's shape, claimed there
            // only under its own labels).
            let (end, digits) = digit_run(&[]);
            ((3..=4).contains(&digits)).then_some(end)
        }
        LabelKind::NiNumber => {
            // UK National Insurance: two letters, six
            // digits, a suffix letter A-D, spaced or
            // not (`QQ 12 34 56 C`).
            let mut compact = String::new();
            let mut end = value_at;
            for (i, c) in rest.char_indices() {
                if c.is_ascii_alphanumeric() {
                    compact.push(c.to_ascii_uppercase());
                    end = value_at + i + c.len_utf8();
                    if compact.len() == 9 {
                        break;
                    }
                } else if c != ' ' {
                    break;
                }
            }
            let bytes = compact.as_bytes();
            (compact.len() == 9
                && bytes[..2].iter().all(u8::is_ascii_alphabetic)
                && bytes[2..8].iter().all(u8::is_ascii_digit)
                && matches!(bytes[8], b'A'..=b'D'))
            .then_some(end)
        }
        LabelKind::Sin => {
            // Canadian SIN: nine digits, Luhn-checked
            // like the card numbers, so a labelled
            // order number stays readable.
            let (end, digits) = digit_run(&['-', ' ']);
            let only_digits: Vec<u8> = text[value_at..end]
                .bytes()
                .filter(u8::is_ascii_digit)
                .collect();
            (digits == 9 && luhn_ok(&only_digits)).then_some(end)
        }
        LabelKind::SecurityAnswer => {
            // A security-question answer is a name or
            // word, not a shaped token; prose values
            // (`maiden name: required`) stay.
            let len = token(&|c| c.is_ascii_alphanumeric() || matches!(c, '\'' | '-'));
            let value = &rest[..len];
            (len >= 3
                && value.chars().any(|c| c.is_ascii_alphabetic())
                && !matches!(
                    value.to_ascii_lowercase().as_str(),
                    "required" | "unknown" | "missing" | "none" | "null" | "the" | "not"
                ))
            .then_some(value_at + len)
        }
        LabelKind::AccessCode => {
            // A door/gate/alarm code or safe
            // combination: a short digit run, grouped
            // with `-` for a combination
            // (`12-34-56`). Prose after the label
            // (`door code is required`) has no digits
            // and stays.
            let (end, digits) = digit_run(&['-']);
            ((3..=10).contains(&digits)).then_some(end)
        }
        LabelKind::NtHash => {
            // A labelled LM/NT hash is exactly 32
            // hex characters; any other length is
            // some other identifier.
            let len = token(&|c| c.is_ascii_hexdigit());
            (len == 32).then_some(value_at + len)
        }
        _ => None,
    }
}

/// Erlang/Elixir tuple pairs (`{password, "…"}`,
/// `{:api_token, "…"}`, `{"password", "…"}`,
/// `{api_token, <<"…">>}`): the first element
/// names the secret and the comma is the only
/// separator, so no assignment claims the second
/// element. A non-secret first element
/// (`{host, "db.example.com"}`) and a boolean
/// value stay readable.
fn tuple_pair_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let mut from = 0;
    while let Some(at) = text[from..].find('{') {
        let open = from + at;
        from = open + 1;
        let rest = text[open + 1..].trim_start_matches([' ', '\t']);
        let rest_at = text.len() - rest.len();
        // Atom (`:password`), quoted, or bare name.
        let (name, after_name) = if let Some(atom) = rest.strip_prefix(':') {
            let len = atom
                .char_indices()
                .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_'))
                .map_or(atom.len(), |(i, _)| i);
            (&atom[..len], rest_at + 1 + len)
        } else if rest.starts_with(['"', '\'']) {
            match quoted_segment(text, rest_at) {
                Some((start, end, after)) => (&text[start..end], after),
                None => continue,
            }
        } else {
            let len = rest
                .char_indices()
                .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '_'))
                .map_or(rest.len(), |(i, _)| i);
            (&rest[..len], rest_at + len)
        };
        if name.is_empty() || !xml_secret_name(name) {
            continue;
        }
        let rest = text[after_name..].trim_start_matches([' ', '\t']);
        let Some(rest) = rest.strip_prefix(',') else {
            continue;
        };
        let value = rest.trim_start_matches([' ', '\t']);
        let value_at = text.len() - value.len();
        // A binary value (`<<"…">>`) wraps the
        // same quoted literal.
        let value_at = match value.strip_prefix("<<") {
            Some(binary) => {
                let inner = binary.trim_start_matches([' ', '\t']);
                text.len() - inner.len()
            }
            None => value_at,
        };
        if let Some((start, end, _)) = quoted_segment(text, value_at) {
            if end - start >= 4 && !placeholder_only(&text[start..end]) {
                ranges.push(SensitiveRange { start, end });
            }
        } else {
            // A bare atom value (`{password, hunter2}`).
            let len = text[value_at..]
                .char_indices()
                .find(|(_, c)| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '@')))
                .map_or(text.len() - value_at, |(i, _)| i);
            let value = &text[value_at..value_at + len];
            if len >= 4
                && !matches!(
                    value.to_ascii_lowercase().as_str(),
                    "true" | "false" | "nil" | "null" | "none" | "undefined"
                )
            {
                ranges.push(SensitiveRange {
                    start: value_at,
                    end: value_at + len,
                });
            }
        }
    }
}

/// MySQL's account password form (`SET PASSWORD
/// FOR 'bob'@'%' = '…'`, `… = PASSWORD('…')`):
/// the account sits between the name and its
/// `=`, so the assignment scan reads no
/// separator and the value shows.
fn set_password_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find("set password for") {
        let start = from + at;
        let after = start + "set password for".len();
        from = after;
        let boundary = text[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
        if !boundary {
            continue;
        }
        let line = &text[after..];
        let line = &line[..line.find(['\n', '\r']).unwrap_or(line.len())];
        let Some(eq) = line.find('=') else {
            continue;
        };
        let value = line[eq + 1..].trim_start();
        let value_at = text.len() - value.len();
        // `PASSWORD('…')` wraps the literal.
        let value_at = if lower[value_at..].starts_with("password(") {
            let inner = value["password(".len()..].trim_start();
            text.len() - inner.len()
        } else {
            value_at
        };
        if let Some((start, end, _)) = quoted_segment(text, value_at) {
            if end - start >= 4 {
                ranges.push(SensitiveRange { start, end });
            }
        } else {
            let len = text[value_at..]
                .char_indices()
                .find(|(_, c)| c.is_whitespace() || matches!(c, ';' | ',' | ')'))
                .map_or(text.len() - value_at, |(i, _)| i);
            if len >= 4 && !text[value_at..].starts_with(['<', '$', '*']) {
                ranges.push(SensitiveRange {
                    start: value_at,
                    end: value_at + len,
                });
            }
        }
    }
}

/// A labelled secret code (`secret code: 123456`,
/// `secret code is 123456`): the two-word label
/// names the same code `otp:` does. A bare value
/// must carry a digit, so prose (`secret code is
/// required`) stays readable.
fn secret_code_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find("secret code") {
        let start = from + at;
        let after = start + "secret code".len();
        from = after;
        let boundary = text[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
        if !boundary {
            continue;
        }
        let rest = text[after..].trim_start_matches([' ', '\t']);
        let rest = if let Some(rest) = rest.strip_prefix([':', '=']) {
            rest.trim_start_matches([' ', '\t'])
        } else if rest
            .get(..2)
            .is_some_and(|word| word.eq_ignore_ascii_case("is"))
            && rest[2..].chars().next().is_some_and(char::is_whitespace)
        {
            rest[2..].trim_start_matches([' ', '\t'])
        } else {
            continue;
        };
        let value_at = text.len() - rest.len();
        if let Some((start, end, _)) = quoted_segment(text, value_at) {
            if end - start >= 4 {
                ranges.push(SensitiveRange { start, end });
            }
            continue;
        }
        let len = rest
            .char_indices()
            .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '-'))
            .map_or(rest.len(), |(i, _)| i);
        let value = &rest[..len];
        if len >= 4 && value.chars().any(|c| c.is_ascii_digit()) {
            ranges.push(SensitiveRange {
                start: value_at,
                end: value_at + len,
            });
        }
    }
}

/// A bare credentials label with a quoted pair
/// (`credentials "bob:…"`): no separator claims
/// the pair, and the password half shows. The
/// username half stays readable.
fn quoted_credentials_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let lower = text.to_ascii_lowercase();
    for label in ["credentials", "credential", "creds"] {
        let mut from = 0;
        while let Some(at) = lower[from..].find(label) {
            let start = from + at;
            let after = start + label.len();
            from = after;
            let boundary = text[..start]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_ascii_alphanumeric() && c != '_');
            let rest = &text[after..];
            // Only the bare space spelling: `=`/`:` forms
            // already mask through the assignment scan.
            if !boundary || !rest.starts_with([' ', '\t']) {
                continue;
            }
            let value = rest.trim_start_matches([' ', '\t']);
            let value_at = text.len() - value.len();
            if let Some((inner_start, inner_end, _)) = quoted_segment(text, value_at) {
                let inner = &text[inner_start..inner_end];
                if let Some(colon) = inner.find(':') {
                    let user = &inner[..colon];
                    let secret = &inner[colon + 1..];
                    if !user.is_empty()
                        && !user.contains(char::is_whitespace)
                        && secret.len() >= 4
                        && !placeholder_only(secret)
                    {
                        ranges.push(SensitiveRange {
                            start: inner_start + colon + 1,
                            end: inner_end,
                        });
                    }
                }
            }
        }
    }
}

/// `.pgpass` lines (`host:port:database:user:
/// password`): five colon fields with a numeric
/// port name the password in the last field, and
/// no separator or label claims it. A log line of
/// the same shape without a host-shaped first
/// field stays readable.
fn pgpass_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        let line_start = offset;
        offset += line.len();
        let trimmed = body.trim_start_matches([' ', '\t']);
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        // Field ranges split on unescaped colons;
        // `\:` and `\\` are field content.
        let mut fields: Vec<(usize, usize)> = Vec::new();
        let mut field_start = 0;
        let mut chars = trimmed.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            match c {
                '\\' => {
                    let _ = chars.next();
                }
                ':' => {
                    fields.push((field_start, i));
                    field_start = i + 1;
                }
                _ => {}
            }
        }
        fields.push((field_start, trimmed.len()));
        if fields.len() < 5 {
            continue;
        }
        let field = |idx: usize| &trimmed[fields[idx].0..fields[idx].1];
        let host = field(0);
        let port = field(1);
        // A bare hostname (`dbhost:5432:…`) and a
        // Unix-socket directory
        // (`/var/run/postgresql:5432:…`) are hosts
        // too; an all-digit first field is a time
        // or a count, not a host.
        let host_shaped = host == "*"
            || (host.starts_with('/')
                && host
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '-' | '_')))
            || (host.chars().any(|c| c.is_ascii_alphabetic())
                && host
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')));
        let port_shaped = port == "*"
            || (!port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit()));
        let plain = |value: &str| {
            !value.is_empty() && !value.contains(char::is_whitespace) && !value.contains('/')
        };
        let password_at = fields[4].0;
        let password = trimmed[password_at..].trim_end_matches([' ', '\t']);
        // A bare hostname is a weaker shape than a
        // dotted/socket host (`error:1234:module:
        // user:failed to connect` is a log line):
        // its password field must be one token.
        let strong_host = host == "*"
            || host.starts_with('/')
            || host.contains('.')
            || host.eq_ignore_ascii_case("localhost");
        if host_shaped
            && (strong_host || !password.contains(char::is_whitespace))
            && port_shaped
            && plain(field(2))
            && plain(field(3))
            && password.len() >= 4
            && password != "*"
            && !password.starts_with(['<', '$'])
        {
            let start = line_start + (body.len() - trimmed.len()) + password_at;
            ranges.push(SensitiveRange {
                start,
                end: start + password.len(),
            });
        }
    }
}

/// Ansible Vault payloads: the `$ANSIBLE_VAULT;…`
/// header names the hex lines under it as an
/// encrypted secret. The header itself is public;
/// a following line that is not hex ends the block.
fn ansible_vault_ranges(text: &str, ranges: &mut Vec<SensitiveRange>) {
    let mut from = 0;
    while let Some(at) = text[from..].find("$ANSIBLE_VAULT;") {
        let header = from + at;
        let mut cursor = text[header..]
            .find('\n')
            .map_or(text.len(), |nl| header + nl + 1);
        while cursor < text.len() {
            let line_end = text[cursor..]
                .find('\n')
                .map_or(text.len(), |nl| cursor + nl);
            let line = &text[cursor..line_end];
            let trimmed = line.trim_matches([' ', '\t', '\r']);
            if trimmed.len() < 16 || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
                break;
            }
            let start = cursor + (line.len() - line.trim_start_matches([' ', '\t']).len());
            ranges.push(SensitiveRange {
                start,
                end: start + trimmed.len(),
            });
            cursor = line_end + 1;
        }
        from = header + "$ANSIBLE_VAULT;".len();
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
        // A filler `is` still names the code; any other
        // word between label and digits breaks the claim.
        assert_eq!(
            mask_sensitive_text("pairing code is 123456"),
            format!("pairing code is {MASK}")
        );
        let text = "pairing code entry 123456";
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
    fn separator_annotation_and_object_shapes_mask() {
        // Walrus/make-immediate separators carry the value
        // after `=`, not after the `:`.
        assert_eq!(
            mask_sensitive_text("token := \"abcdefgh1234\" done"),
            format!("token := \"{MASK}\" done")
        );
        assert_eq!(
            mask_sensitive_text("TOKEN ::= abcdefgh1234 done"),
            format!("TOKEN ::= {MASK} done")
        );
        // A type annotation is not the value.
        assert_eq!(
            mask_sensitive_text("token: str = \"abcdefgh1234\" done"),
            format!("token: str = \"{MASK}\" done")
        );
        assert_eq!(
            mask_sensitive_text("let token: String = \"abcdefgh1234\".into();"),
            format!("let token: String = \"{MASK}\".into();")
        );
        assert_eq!(
            mask_sensitive_text("token: Option<String> = \"abcdefgh1234\";"),
            format!("token: Option<String> = \"{MASK}\";")
        );
        // A YAML plain scalar containing `=` is a value,
        // not an annotation: it masks from its start.
        assert_eq!(
            mask_sensitive_text("password: a=bcd1234 done"),
            format!("password: {MASK} done")
        );
        // Passphrase/passcode name the secret like password;
        // camelCase suffixes keep the component claim,
        // lowercase continuations stay ordinary words.
        assert_eq!(
            mask_sensitive_text("passphrase: correcthorse123 done"),
            format!("passphrase: {MASK} done")
        );
        assert_eq!(
            mask_sensitive_text("passcode: abcdefgh1234 done"),
            format!("passcode: {MASK} done")
        );
        assert_eq!(
            mask_sensitive_text("otpCode=123456 done"),
            format!("otpCode={MASK} done")
        );
        let text = "passphrases=3 done";
        assert_eq!(mask_sensitive_text(text), text);
        // YAML anchors/tags prefix the value, not replace it.
        assert_eq!(
            mask_sensitive_text("password: &anchor abcdefgh1234 done"),
            format!("password: &anchor {MASK} done")
        );
        assert_eq!(
            mask_sensitive_text("password: !!str abcdefgh1234 done"),
            format!("password: !!str {MASK} done")
        );
        // An object value masks its values at any depth,
        // keys staying readable.
        assert_eq!(
            mask_sensitive_text("{\"token\": {\"value\": \"abcdefgh1234\"}}"),
            format!("{{\"token\": {{\"value\": \"{MASK}\"}}}}")
        );
        assert_eq!(
            mask_sensitive_text("token: {value: abcdefgh1234, kind: bearer}"),
            format!("token: {{value: {MASK}, kind: {MASK}}}")
        );
        // Triple-quoted values end at the closing triple.
        assert_eq!(
            mask_sensitive_text("TOKEN = '''abcdefgh1234''' done"),
            format!("TOKEN = '''{MASK}''' done")
        );
    }

    #[test]
    fn xml_attribute_cdata_and_key_value_shapes_mask() {
        // Attributes on a secret tag do not unmask its text.
        assert_eq!(
            mask_sensitive_text("<password type=\"text\">abcdefgh1234</password>"),
            format!("<password type=\"text\">{MASK}</password>")
        );
        // CDATA-wrapped secrets mask inside the wrapper.
        assert_eq!(
            mask_sensitive_text("<password><![CDATA[abcdefgh1234]]></password>"),
            format!("<password><![CDATA[{MASK}]]></password>")
        );
        // CamelCase key tags and key/value config entries.
        assert_eq!(
            mask_sensitive_text("<apiKey>abcdefgh1234</apiKey>"),
            format!("<apiKey>{MASK}</apiKey>")
        );
        assert_eq!(
            mask_sensitive_text("<add name=\"apiKey\" value=\"abcdefgh1234\" />"),
            format!("<add name=\"apiKey\" value=\"{MASK}\" />")
        );
        // The `key=` spelling masks its value too (the
        // assignment detector also claims the key name).
        assert_eq!(
            mask_sensitive_text("<add key=\"apiKey\" value=\"abcdefgh1234\" />"),
            format!("<add key=\"{MASK}\" value=\"{MASK}\" />")
        );
        assert_eq!(
            mask_sensitive_text("<env name=\"TOKEN\">abcdefgh1234</env>"),
            format!("<env name=\"TOKEN\">{MASK}</env>")
        );
        // A non-secret tag with a non-secret key stays.
        let text = "<add name=\"theme\" value=\"darkmode\" />";
        assert_eq!(mask_sensitive_text(text), text);
        let text = "<title>abcdefgh1234</title>";
        assert_eq!(mask_sensitive_text(text), text);
    }

    #[test]
    fn provider_prefixes_userinfo_and_cli_user_mask() {
        for key in [
            "GOCSPX-abcdefgh12345678",
            "AGE-SECRET-KEY-1QQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQ",
            "SG.abcdefgh12345678.abcdefgh12345678",
            "gsk_abcdefgh12345678",
            "xai-abcdefgh12345678",
            "glrt-abcdefgh12345678",
        ] {
            assert_eq!(
                mask_sensitive_text(&format!("use {key} now")),
                format!("use {MASK} now"),
                "{key}"
            );
        }
        // A long opaque URL username is the credential; a
        // short username stays readable.
        assert_eq!(
            mask_sensitive_text("open https://abcdefgh12345678abcd@example.com/x now"),
            format!("open https://{MASK}@example.com/x now")
        );
        let text = "open https://alice@example.com/x now";
        assert_eq!(mask_sensitive_text(text), text);
        // CLI basic-auth: the password half masks, a bare
        // username (prompted password) does not.
        assert_eq!(
            mask_sensitive_text("curl -u admin:abcdefgh1234 https://x.test"),
            format!("curl -u admin:{MASK} https://x.test")
        );
        assert_eq!(
            mask_sensitive_text("curl --user=admin:abcdefgh1234 https://x.test"),
            format!("curl --user=admin:{MASK} https://x.test")
        );
        let text = "curl -u admin https://x.test";
        assert_eq!(mask_sensitive_text(text), text);
    }

    #[test]
    fn cli_flag_netrc_and_dash_p_credentials_mask() {
        // Space-separated flag values: no separator for
        // the assignment detector to claim.
        for text in [
            "curl --password hunter2secret https://x.test",
            "tool --token abcdefgh12345678 run",
            "tool --api-key abcdefgh12345678 run",
            "tool --access-token abcdefgh12345678 run",
            "wget --http-password hunter2secret https://x.test",
        ] {
            let masked = mask_sensitive_text(text);
            assert!(!masked.contains("hunter2secret"), "{text} -> {masked}");
            assert!(!masked.contains("abcdefgh12345678"), "{text} -> {masked}");
            assert!(masked.contains(MASK), "{text} -> {masked}");
        }
        assert_eq!(
            mask_sensitive_text("tool --token 'abcdefgh1234' run"),
            format!("tool --token '{MASK}' run")
        );
        // A flag naming where the secret lives, a
        // placeholder, and a valueless flag stay readable.
        for text in [
            "tool --password-file /etc/secret.txt run",
            "tool --secret-name my-secret run",
            "usage: tool --token <token> run",
            "usage: tool --token $TOKEN run",
            "tool --token --verbose run",
            "the TOKEN abcdefgh here",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
        // netrc entries, one line or spanning lines.
        assert_eq!(
            mask_sensitive_text("machine api.example.com login alice password hunter2secret"),
            format!("machine api.example.com login alice password {MASK}")
        );
        assert_eq!(
            mask_sensitive_text("machine api.example.com\n login alice\n password hunter2secret"),
            format!("machine api.example.com\n login alice\n password {MASK}")
        );
        // `-p` only where the command defines it as the
        // password; mysql's spaced form prompts instead.
        assert_eq!(
            mask_sensitive_text("sshpass -p hunter2secret ssh host"),
            format!("sshpass -p {MASK} ssh host")
        );
        assert_eq!(
            mask_sensitive_text("docker login -u alice -p hunter2secret"),
            format!("docker login -u alice -p {MASK}")
        );
        assert_eq!(
            mask_sensitive_text("mysql -phunter2secret -u root"),
            format!("mysql -p{MASK} -u root")
        );
        for text in [
            "docker run -p 8080:80 image",
            "mysql -p -u root mydb",
            "grep -p pattern file",
            "sshpass -f passfile ssh host",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
        // Proxy basic-auth is the same credential.
        assert_eq!(
            mask_sensitive_text("curl --proxy-user admin:abcdefgh1234 https://x.test"),
            format!("curl --proxy-user admin:{MASK} https://x.test")
        );
    }

    #[test]
    fn presigned_compound_params_and_saml_mask() {
        assert_eq!(
            mask_sensitive_text(
                "https://bucket.s3.amazonaws.com/k?X-Amz-Signature=abcdef0123456789&X-Amz-Expires=60"
            ),
            format!("https://bucket.s3.amazonaws.com/k?X-Amz-Signature={MASK}&X-Amz-Expires=60")
        );
        assert_eq!(
            mask_sensitive_text("https://x.test/cb?x-goog-credential=abcdefgh1234&y=1"),
            format!("https://x.test/cb?x-goog-credential={MASK}&y=1")
        );
        // Component names only: ordinary words containing
        // a secret word stay readable.
        for text in [
            "https://x.test/?author=alice1234&layout=us1234",
            "https://x.test/?country-code=US&page=2",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
        let assertion = "PHNhbWxwOlJlc3BvbnNlPg==";
        assert_eq!(
            mask_sensitive_text(&format!("SAMLResponse={assertion}&RelayState=/")),
            format!("SAMLResponse={MASK}&RelayState=/")
        );
    }

    #[test]
    fn webhook_bot_and_long_prefix_credentials_mask() {
        assert_eq!(
            mask_sensitive_text(
                "post https://discord.com/api/webhooks/123456789012345678/abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJ now"
            ),
            format!("post https://discord.com/api/webhooks/123456789012345678/{MASK} now")
        );
        // Built in pieces so the fixture itself is not a
        // push-protection secret in the source.
        let slack = format!(
            "post https://hooks.slack.com/services/T01234567/B01234567/{} now",
            "abcdefghijklmnopqrstuvwx"
        );
        assert_eq!(
            mask_sensitive_text(&slack),
            format!("post https://hooks.slack.com/services/T01234567/B01234567/{MASK} now")
        );
        let bot = "123456789:AAEabcdefghijklmnopqrstuvwxyz01234";
        assert_eq!(
            mask_sensitive_text(&format!("bot {bot} end")),
            format!("bot {MASK} end")
        );
        assert_eq!(
            mask_sensitive_text(&format!("https://api.telegram.org/bot{bot}/getMe")),
            format!("https://api.telegram.org/bot{MASK}/getMe")
        );
        // Full-length bodies only for colliding prefixes;
        // short identifiers and public keys stay.
        for key in [
            "hf_abcdefghijklmnopqrstuvwxyzABCDEFGHIJ",
            "npm_abcdefghijklmnopqrstuvwxyzABCDEFGHIJ",
            "hvs.abcdefgh12345678",
            "xprv9s21ZrQH143K3QTDL4LXw2FhH3M1234567890abcdefgh",
        ] {
            assert_eq!(
                mask_sensitive_text(&format!("use {key} now")),
                format!("use {MASK} now"),
                "{key}"
            );
        }
        // Databricks token, in pieces for push protection.
        let dapi = format!("dapi{}", "0123456789abcdef0123456789abcdef");
        assert_eq!(
            mask_sensitive_text(&format!("use {dapi} now")),
            format!("use {MASK} now")
        );
        for text in [
            "use hf_abcdefgh now",
            "use npm_abcdefgh now",
            "use xpub9s21ZrQH143K3QTDL4LXw2FhH3M1234567890abcdefgh now",
            "time 12:AAEabcdefghijklmnopqrstuvwxyz01234 end",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn html_password_input_and_secret_attributes_mask() {
        assert_eq!(
            mask_sensitive_text("<input type=\"password\" value=\"hunter2secret\">"),
            format!("<input type=\"password\" value=\"{MASK}\">")
        );
        assert_eq!(
            mask_sensitive_text("<input id=\"password\" value=\"hunter2secret\">"),
            format!("<input id=\"password\" value=\"{MASK}\">")
        );
        assert_eq!(
            mask_sensitive_text("<div data-token=\"abcdefgh1234\">x</div>"),
            format!("<div data-token=\"{MASK}\">x</div>")
        );
        // Label attributes and ordinary inputs stay.
        for text in [
            "<input type=\"text\" value=\"alice1234\">",
            "<label for=\"password\">Password</label>",
            "<div data-theme=\"darkmode\">x</div>",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn hyphen_dot_signature_and_code_names_mask() {
        // Suffix components in header/config spelling name
        // the same secret as the underscore spelling.
        for text in [
            "Session-Id: abcdefgh12345678",
            "X-Session-Id: abcdefgh12345678",
            "session.id: abcdefgh12345678",
            "token.value: abcdefgh12345678",
            "session.cookie.value=abcdefgh12345678",
            "password-confirmation: hunter2secret",
            "otp-code: 123456",
            "csrf-value: abcdefgh12345678",
        ] {
            let masked = mask_sensitive_text(text);
            assert!(!masked.contains("abcdefgh12345678"), "{text} -> {masked}");
            assert!(!masked.contains("hunter2secret"), "{text} -> {masked}");
            assert!(!masked.contains("123456"), "{text} -> {masked}");
            assert!(masked.contains(MASK), "{text} -> {masked}");
        }
        // Signature headers and the Azure SAS spelling.
        assert_eq!(
            mask_sensitive_text("X-Hub-Signature-256: sha256=abcdef0123456789abcdef0123456789"),
            format!("X-Hub-Signature-256: {MASK}")
        );
        assert_eq!(
            mask_sensitive_text("Stripe-Signature: t=1234567890,v1=abcdef0123456789"),
            format!("Stripe-Signature: {MASK}")
        );
        let masked = mask_sensitive_text(
            "SharedAccessSignature=sr=https%3A%2F%2Fx&sig=abcdef0123456789&se=123",
        );
        assert!(!masked.contains("abcdef0123456789"), "{masked}");
        // Short code names, component-only.
        for text in [
            "pin: 1234",
            "pinCode: 1234",
            "pincode: 1234",
            "totp: 123456",
            "mfa: 123456",
        ] {
            let masked = mask_sensitive_text(text);
            assert!(masked.contains(MASK), "{text} -> {masked}");
            assert!(!masked.contains("1234"), "{text} -> {masked}");
        }
        assert_eq!(
            mask_sensitive_text("jwt: abcdefgh12345678"),
            format!("jwt: {MASK}")
        );
        // Hosts, ordinary words, and short values stay.
        for text in [
            "auth.example.com: 8080",
            "pinpoint: 1234",
            "shipping: 1234",
            "country-code: US",
            "status-code: 200",
            "token - value: abcdefgh",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn form_body_params_cookie2_and_cli_key_flags_mask() {
        // The first form parameter has no link punctuation
        // in front of it; ticket/assertion ride in links.
        assert_eq!(
            mask_sensitive_text("code=abcdefgh12345678&grant_type=authorization_code"),
            format!("code={MASK}&grant_type=authorization_code")
        );
        assert_eq!(
            mask_sensitive_text("sid=abcdefgh12345678&x=1"),
            format!("sid={MASK}&x=1")
        );
        assert_eq!(
            mask_sensitive_text("https://x.test/?ticket=ST-abcdefgh12345678"),
            format!("https://x.test/?ticket={MASK}")
        );
        let masked = mask_sensitive_text("https://x.test/?assertion=PHNhbWxwOlJlc3BvbnNlPg");
        assert!(!masked.contains("PHNhbWxw"), "{masked}");
        for text in [
            "code=200&x=1",
            "status_code=abcdefgh1234",
            "guest=alice1234",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
        // RFC 2965 cookie spellings carry the same pairs.
        assert_eq!(
            mask_sensitive_text("Set-Cookie2: sid=abcdefgh12345678; Version=1"),
            format!("Set-Cookie2: sid={MASK}; Version=1")
        );
        assert_eq!(
            mask_sensitive_text("Cookie2: sid=abcdefgh12345678"),
            format!("Cookie2: sid={MASK}")
        );
        // Credential-bearing key flags; bare/public/sort
        // keys and key-file paths stay readable.
        for text in [
            "tool --private-key abcdefgh12345678 run",
            "tool --license-key abcdefgh12345678 run",
            "tool --signing-key abcdefgh12345678 run",
        ] {
            assert_eq!(
                mask_sensitive_text(text),
                text.replace("abcdefgh12345678", MASK),
                "{text}"
            );
        }
        for text in [
            "tool --public-key abcdefgh12345678 run",
            "tool --sort-key abcdefgh12345678 run",
            "tool --private-key-file /etc/key.pem run",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
        // Signature/session XML names.
        assert_eq!(
            mask_sensitive_text("<x-signature>abcdefgh12345678</x-signature>"),
            format!("<x-signature>{MASK}</x-signature>")
        );
        assert_eq!(
            mask_sensitive_text("<sessionId>abcdefgh12345678</sessionId>"),
            format!("<sessionId>{MASK}</sessionId>")
        );
    }

    #[test]
    fn name_value_pairs_and_mnemonic_phrases_mask() {
        // JSON and k8s env name/value pairs: the secret is
        // named one pair over from its value.
        assert_eq!(
            mask_sensitive_text("{\"name\": \"TOKEN\", \"value\": \"abcdefgh12345678\"}"),
            format!("{{\"name\": \"TOKEN\", \"value\": \"{MASK}\"}}")
        );
        assert_eq!(
            mask_sensitive_text("- name: API_TOKEN\n  value: abcdefgh12345678"),
            format!("- name: API_TOKEN\n  value: {MASK}")
        );
        assert_eq!(
            mask_sensitive_text("name: password\nvalue: hunter2secret"),
            format!("name: password\nvalue: {MASK}")
        );
        // A non-secret name, and a value belonging to the
        // next pair, stay readable.
        for text in [
            "name: username\nvalue: alice1234",
            "- name: TOKEN\n- name: OTHER\n  value: alice1234",
            "{\"name\": \"theme\", \"value\": \"darkmode\"}",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
        // Labelled mnemonic phrases mask whole; a label
        // with prose after it names no phrase.
        let phrase =
            "abandon ability able about above absent absorb abstract absurd abuse access accident";
        assert_eq!(
            mask_sensitive_text(&format!("mnemonic: {phrase}")),
            format!("mnemonic: {MASK}")
        );
        assert_eq!(
            mask_sensitive_text(&format!("seed phrase: {phrase}")),
            format!("seed phrase: {MASK}")
        );
        for text in [
            "seed phrase is stored offline and never typed here",
            "mnemonic: abandon ability able about above",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn provider_payment_and_labeled_code_leaks_mask() {
        // Provider prefixes and shaped tokens.
        for secret in [
            "dckr_pat_abcdefgh12345678",
            "lin_api_abcdefgh12345678",
            "sbp_abcdefgh12345678",
            "pscale_tkn_abcdefgh12345678",
            "pscale_pw_abcdefgh12345678",
            "NRAK-ABCDEFGH12345678",
            "glsa_abcdefgh12345678",
            "PMAK-abcdefgh12345678",
            "ntn_abcdefgh12345678",
            "figd_abcdefgh12345678",
            "rnd_abcdefgh12345678",
            "HRKU-abcdefgh12345678",
            "r8_abcdefgh12345678abcdefgh12345678",
            "patabcdefghijklmn.abcdefgh12345678",
            "v4.local.abcdefgh12345678abcdefgh",
            "5HueCGU8rMjxEXxiPuD5BDku4MkFqeZyd4dZ1jvhTVqvbTLvyTJ",
        ] {
            assert_eq!(
                mask_sensitive_text(&format!("leak {secret} end")),
                format!("leak {MASK} end"),
                "{secret}"
            );
        }
        // Short bodies, ordinary words, and the signed
        // (not secret) PASETO spelling stay readable.
        for text in [
            "dckr_pat_short end",
            "r8_abcdefgh1234 end",
            "pattern matching is documented here",
            "v4.public.abcdefgh12345678abcdefgh end",
            "5HueCGU8rMjxEXxiPuD5BDku4MkFqeZyd4dZ1jvhTVqvbTLvyT end",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
        // Cards validate by Luhn in every grouping;
        // SSNs by issued ranges; IBANs by mod-97.
        for text in [
            "card 4111-1111-1111-1111 end",
            "card 4111 1111 1111 1111 end",
            "card 3782 822463 10005 end",
            "card 4111111111111111 end",
            "ssn 123-45-6789 end",
            "iban DE89370400440532013000 end",
            "iban DE89 3704 0044 0532 0130 00 end",
        ] {
            let masked = mask_sensitive_text(text);
            assert!(masked.contains(MASK), "{text} -> {masked}");
            assert!(!masked.contains("4111"), "{masked}");
            assert!(!masked.contains("123-45"), "{masked}");
            assert!(!masked.contains("DE89"), "{masked}");
        }
        for text in [
            // Luhn-invalid, SSN areas never issued,
            // IBAN check digits wrong, order numbers.
            "card 4111-1111-1111-1112 end",
            "ssn 000-45-6789 end",
            "ssn 666-45-6789 end",
            "ssn 900-45-6789 end",
            "ssn 123-00-6789 end",
            "iban DE88370400440532013000 end",
            "iban DE88 3704 0044 0532 0130 00 end",
            "order 12345678901234567890 end",
            "isbn 978-3-16-148410-0 end",
            "date 2026-12-21 end",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn labeled_code_and_mnemonic_prose_leaks_mask() {
        // Labelled codes with a filler `is`, and
        // alphanumeric recovery codes, alone or listed.
        for text in [
            "otp is 123456",
            "your code is 123456",
            "verification code is 123456",
            "recovery code: abcd-efgh-ijkl",
            "backup code abcd-efgh",
            "recovery codes: abcd-efgh-ijkl, mnop-qrst-uvwx",
            "recovery code is abc12345xyz",
        ] {
            let masked = mask_sensitive_text(text);
            assert!(masked.contains(MASK), "{text} -> {masked}");
            assert!(!masked.contains("123456"), "{masked}");
            assert!(!masked.contains("abcd-efgh"), "{masked}");
            assert!(!masked.contains("mnop-qrst"), "{masked}");
        }
        for text in [
            "recovery code is required for login",
            "your codebase has 123456 lines",
            "hotpot 123456 is a dish",
            "your code is 200 lines long",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
        // A mnemonic after `is`, bare, or on the next
        // line masks like the colon spelling.
        let phrase =
            "abandon ability able about above absent absorb abstract absurd abuse access accident";
        for text in [
            format!("seed phrase is {phrase}"),
            format!("seed phrase {phrase}"),
            format!("seed phrase\n{phrase}"),
        ] {
            let masked = mask_sensitive_text(&text);
            assert!(!masked.contains("abandon"), "{text} -> {masked}");
            assert!(masked.contains(MASK), "{masked}");
        }
        // CloudFront's signed policy document; a short
        // policy name stays readable.
        let masked = mask_sensitive_text(
            "https://cdn.example.com/k?Policy=eyJabcdefgh12345678abcdefgh&Signature=abcdefgh12345678",
        );
        assert!(!masked.contains("eyJabcdefgh"), "{masked}");
        assert_eq!(
            mask_sensitive_text("https://x.test/?policy=privacy"),
            "https://x.test/?policy=privacy"
        );
    }

    #[test]
    fn hash_jwe_provider_and_path_leaks_mask() {
        // Password hashes in shadow/htpasswd/dump shapes.
        for secret in [
            "$2b$12$abcdefghijklmnopqrstuuABCDEFGHIJKLMNOPQRSTUVWXYZ01234",
            "$2y$10$abcdefghijklmnopqrstuuABCDEFGHIJKLMNOPQRSTUVWXYZ01234",
            "$argon2id$v=19$m=65536,t=3,p=4$c2FsdHNhbHRzYWx0$RdescudvJCsgt3ub+b+dWRWJTmaaJObG",
            "$6$rounds=5000$saltstring$stuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789abcd",
            "$apr1$salt1234$abcdefghijklmnopqrstuv",
            "$1$salt1234$abcdefghijklmnopqrstuv",
            "*2470C0C06DEE42FD1618BB99005ADCA2EC9D1E19",
            "md52470c0c06dee42fd1618bb99005adca2",
        ] {
            assert_eq!(
                mask_sensitive_text(&format!("leak {secret} end")),
                format!("leak {MASK} end"),
                "{secret}"
            );
        }
        // The shadow line masks the hash, keeps the rest.
        let masked = mask_sensitive_text(
            "root:$6$rounds=5000$saltstring$stuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789abcd:19000:0:99999:7:::",
        );
        assert_eq!(masked, format!("root:{MASK}:19000:0:99999:7:::"));
        for text in [
            "price $5$sale ends soon today",
            "shell $y$ and $1$ are variables here",
            "checksum md5sum of the file is ready",
            "star *2470c0c06dee42fd1618bb99005adca2ec9d1e19 lower",
            "short $2b$12$abcdefghijklmnopqrstuu end",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
        // JWE: five segments, only the header is `eyJ`;
        // the `dir` spelling has an empty second segment.
        // A plain JWT with a trailing suffix still masks.
        for text in [
            "jwe eyJhbGciOiJSU0EtT0FFUCJ9.abcdefgh12345678.abcdefgh12345678.abcdefgh12345678.abcdefgh12345678 end",
            "jwe eyJhbGciOiJkaXIiLCJlbmMiOiJBMTI4R0NNIn0..abcdefgh12345678.abcdefgh12345678.abcdefgh12345678 end",
        ] {
            let masked = mask_sensitive_text(text);
            assert_eq!(masked, format!("jwe {MASK} end"), "{text}");
        }
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abcdefgh12345678abcdefgh";
        assert_eq!(
            mask_sensitive_text(&format!("file {jwt}.json end")),
            format!("file {MASK}.json end")
        );
        // Provider prefixes and exact-shape tokens.
        // The concat! spellings keep fake fixtures from
        // tripping GitHub push protection as real keys.
        for secret in [
            "tskey-auth-k123456CNTRL-abcdefgh12345678abcdefgh",
            "tskey-api-abcdefgh12345678abcdefgh",
            "dp.st.heroku.abcdefgh12345678abcdefgh12345678",
            "dp.pt.abcdefgh12345678abcdefgh12345678",
            "ops_eyJabcdefgh12345678abcdefgh12345678",
            "CFPAT-abcdefgh12345678abcdefgh",
            "access-production-12345678-1234-1234-1234-1234567890ab",
            concat!("pat-", "na1-12345678-1234-1234-1234-1234567890ab"),
            "secret_abcdefgh12345678abcdefgh12345678abcdefgh1",
            "re_abcdefgh12345678abcdefgh12345678",
            concat!("S", "K0123456789abcdef0123456789abcdef"),
            concat!("key", "-0123456789abcdef0123456789abcdef"),
            concat!("abcdef0123456789abcdef0123456789", "-us14"),
            concat!("1/1234567890123456", ":0123456789abcdef0123456789abcdef"),
            "AAAAabcdefgh:APA91babcdefgh12345678abcdefgh12345678",
            "EAAAabcdefgh12345678abcdefgh12345678abcdefgh12345678abcdefgh12",
        ] {
            assert_eq!(
                mask_sensitive_text(&format!("leak {secret} end")),
                format!("leak {MASK} end"),
                "{secret}"
            );
        }
        for text in [
            "re_compile_the_pattern_for_the_parser end",
            "secret_rotation_schedule_is_documented_here end",
            "monkey-0123456789abcdef0123456789abcdef end",
            "SK0123456789abcdef end",
            "pattern matching is documented here ok",
            "pubkey-0123456789abcdef0123456789abcdef end",
            "cafécafécafécafécafécafécafé-us14 end",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
        // Credential tokens as URL path segments; slugs
        // and short segments under the same labels stay.
        for text in [
            "link https://example.com/reset-password/abcdefgh12345678abcdefgh12345678 end",
            "link https://example.com/invite/abcdefgh12345678abcdefgh end",
            "link https://example.com/auth/magic/abcdefgh12345678abcdefgh end",
            "link https://example.com/verify-email/0123456789abcdef0123456789abcdef end",
        ] {
            let masked = mask_sensitive_text(text);
            assert!(masked.contains(MASK), "{text} -> {masked}");
            assert!(!masked.contains("abcdefgh12345678"), "{masked}");
            assert!(!masked.contains("0123456789abcdef"), "{masked}");
        }
        for text in [
            "link https://example.com/invite/team-name end",
            "link https://example.com/verify/email end",
            "link https://example.com/reset/getting-started-guide-2026 end",
            "link https://example.com/blog/abcdefgh12345678abcdefgh end",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn structured_credential_formats_mask() {
        // Provider prefixes that name their purpose.
        for secret in [
            "gldt-abcdefgh12345678",
            "glcbt-abcdefgh12345678",
            "glagent-abcdefgh12345678",
            "glsoat-abcdefgh12345678",
            "syt_abcdefgh12345678",
            "sgp_abcdefgh12345678",
            "bkua_abcdefgh12345678",
            "CCIPAT_abcdefgh12345678",
            "pcsk_abcdefgh12345678",
            "lsv2_pt_abcdefgh12345678",
            "tvly-abcdefgh12345678",
            "pplx-abcdefgh12345678",
            "sntryu_abcdefgh12345678",
        ] {
            assert_eq!(
                mask_sensitive_text(&format!("leak {secret} end")),
                format!("leak {MASK} end"),
                "{secret}"
            );
        }
        // Full-length bodies only for the colliding
        // prefixes; the public extended key stays.
        let zprv = format!("zprv{}", "a".repeat(107));
        assert_eq!(
            mask_sensitive_text(&format!("leak {zprv} end")),
            format!("leak {MASK} end")
        );
        let zpub = format!("zpub{}", "a".repeat(107));
        assert_eq!(
            mask_sensitive_text(&format!("leak {zpub} end")),
            format!("leak {zpub} end")
        );
        assert_eq!(mask_sensitive_text("fw_short end"), "fw_short end");

        // Nostr secret key: exact bech32 length masks,
        // the public spelling and a fragment stay.
        let nsec = format!("nsec1{}", "q".repeat(58));
        assert_eq!(
            mask_sensitive_text(&format!("leak {nsec} end")),
            format!("leak {MASK} end")
        );
        let npub = format!("npub1{}", "q".repeat(58));
        assert_eq!(
            mask_sensitive_text(&format!("leak {npub} end")),
            format!("leak {npub} end")
        );
        let short = format!("nsec1{}", "q".repeat(57));
        assert_eq!(
            mask_sensitive_text(&format!("leak {short} end")),
            format!("leak {short} end")
        );

        // Discord bot token: exact segment lengths mask;
        // any other dotted shape stays. Built from
        // segments so the fixture itself is no literal
        // credential in the source.
        let discord = [
            "MTIzNDU2Nzg5MDEyMzQ1Njc4",
            "Ab3dEf",
            "abcdefghijklmnopqrstuvwxyz0",
        ]
        .join(".");
        assert_eq!(
            mask_sensitive_text(&format!("leak {discord} end")),
            format!("leak {MASK} end")
        );
        for text in [
            format!(
                "{} end",
                [
                    "MTIzNDU2Nzg5MDEyMzQ1Njc4",
                    "Ab3dE",
                    "abcdefghijklmnopqrstuvwxyz0"
                ]
                .join(".")
            ),
            format!(
                "{} end",
                [
                    "ATIzNDU2Nzg5MDEyMzQ1Njc4",
                    "Ab3dEf",
                    "abcdefghijklmnopqrstuvwxyz0"
                ]
                .join(".")
            ),
            "ModuleName0123456789abcd.Ab3dEf.short end".to_string(),
        ] {
            assert_eq!(mask_sensitive_text(&text), text, "{text}");
        }
    }

    #[test]
    fn structured_credential_formats_mask_more() {
        // Google refresh token; fractions and paths stay.
        let refresh = "1//0gAbCdEfGhIjKlMnOpQrStUvWx";
        assert_eq!(
            mask_sensitive_text(&format!("leak {refresh} end")),
            format!("leak {MASK} end")
        );
        for text in ["ratio 1//2 end", "path 1//home/user end"] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }

        // 1Password secret key: all six groups mask; a
        // shorter grouped code stays.
        let secret_key = "A3-ABCDEF-123456-ABCDE-12345-FGHIJ-67890";
        assert_eq!(
            mask_sensitive_text(&format!("leak {secret_key} end")),
            format!("leak {MASK} end")
        );
        let sku = "A3-ABCDEF-123456 end";
        assert_eq!(mask_sensitive_text(sku), sku);

        // New Relic license key: the hex run plus NRAL
        // masks; the suffix on a short run stays.
        let license = "0123456789abcdef0123456789abcdef0123NRAL";
        assert_eq!(
            mask_sensitive_text(&format!("leak {license} end")),
            format!("leak {MASK} end")
        );
        let short = "0123abcdNRAL end";
        assert_eq!(mask_sensitive_text(short), short);

        // PuTTY private-key file masks whole, header
        // through the MAC line; a header mentioned in
        // prose and a truncated file behave honestly.
        let putty = "PuTTY-User-Key-File-2: ssh-rsa\nEncryption: none\nComment: rsa-key\nPublic-Lines: 1\nAAAAB3NzaC1yc2E=\nPrivate-Lines: 1\nAAAAsecretbodyline\nPrivate-MAC: 0123456789abcdef0123456789abcdef01234567";
        assert_eq!(mask_sensitive_text(putty), MASK);
        assert_eq!(
            mask_sensitive_text(&format!("before\n{putty}\nafter")),
            format!("before\n{MASK}\nafter")
        );
        let mention = "the PuTTY-User-Key-File-2 header names the format";
        assert_eq!(mask_sensitive_text(mention), mention);
        let truncated = "PuTTY-User-Key-File-2: ssh-rsa\nPrivate-Lines: 1\nAAAAsecretbodyline";
        assert_eq!(mask_sensitive_text(truncated), MASK);
    }

    #[test]
    fn network_enable_username_and_line_passwords_mask() {
        // Cisco IOS/NX-OS/Arista space-separated forms:
        // type digits and algorithm words are stepped
        // over, the value masks, the command stays.
        for (text, expected) in [
            (
                "enable secret 9 $9$abcDEF123$xyzABC456defGHI789",
                format!("enable secret 9 {MASK}"),
            ),
            (
                "enable secret 8 $8$abcDEF123$xyzABC456defGHI789",
                format!("enable secret 8 {MASK}"),
            ),
            (
                "enable password hunter2pass",
                format!("enable password {MASK}"),
            ),
            ("enable password cisco", format!("enable password {MASK}")),
            (
                "enable secret level 15 7 0822455D0A16544541",
                format!("enable secret level 15 7 {MASK}"),
            ),
            (
                "username admin privilege 15 secret 9 $9$abcDEF123$xyzABC456",
                format!("username admin privilege 15 secret 9 {MASK}"),
            ),
            (
                "username admin password 7 1511021F0725762776",
                format!("username admin password 7 {MASK}"),
            ),
            (
                "username admin secret MyPass1234",
                format!("username admin secret {MASK}"),
            ),
            (" password LinePass123", format!(" password {MASK}")),
            (
                "ppp chap password 7 0822455D0A16544541",
                format!("ppp chap password 7 {MASK}"),
            ),
            (
                "ppp pap sent-username bob password PapPass123",
                format!("ppp pap sent-username bob password {MASK}"),
            ),
            (
                "neighbor 10.0.0.2 password BgpPass123",
                format!("neighbor 10.0.0.2 password {MASK}"),
            ),
            (
                "R1(config)#enable secret MyEnablePass1",
                format!("R1(config)#enable secret {MASK}"),
            ),
            (
                "local-user admin password cipher %$%$abcDEF123%$%$",
                format!("local-user admin password cipher {MASK}"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        // Prose mentioning the same words, public
        // config, and placeholders stay readable.
        for text in [
            "enable password reset in the admin panel",
            "the username and password fields are required",
            "username admin privilege 15",
            "username admin nopassword",
            "neighbor 10.0.0.2 remote-as 65001",
            "enable secret <password>",
            "enable secret $ENABLE_SECRET",
            "the password is required",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
        // A password named in prose masks when the
        // value itself is secret-shaped.
        assert_eq!(
            mask_sensitive_text("the wifi password is MyWifiPass1 today"),
            format!("the wifi password is {MASK} today")
        );
    }

    #[test]
    fn network_snmp_community_and_v3_passphrases_mask() {
        for (text, expected) in [
            (
                "snmp-server community MyCommunity1 RO",
                format!("snmp-server community {MASK} RO"),
            ),
            (
                "snmp-server community public RO",
                format!("snmp-server community {MASK} RO"),
            ),
            (
                "snmp-server community read RO",
                format!("snmp-server community {MASK} RO"),
            ),
            (
                "snmp-agent community write MyCommunity1 acl 2000",
                format!("snmp-agent community write {MASK} acl 2000"),
            ),
            (
                "set snmp community MyCommunity1 authorization read-only",
                format!("set snmp community {MASK} authorization read-only"),
            ),
            (
                "snmp-server host 10.0.0.5 traps version 2c MyCommunity1",
                format!("snmp-server host 10.0.0.5 traps version 2c {MASK}"),
            ),
            (
                "snmp-server host 10.0.0.5 MyCommunity1 udp-port 162",
                format!("snmp-server host 10.0.0.5 {MASK} udp-port 162"),
            ),
            (
                "snmp-server user bob grp v3 auth sha AuthPass123 priv aes 128 PrivPass123",
                format!("snmp-server user bob grp v3 auth sha {MASK} priv aes 128 {MASK}"),
            ),
            ("defCommunity MyCommunity1", format!("defCommunity {MASK}")),
            (
                "createUser bob SHA \"AuthPass123\" AES \"PrivPass123\"",
                format!("createUser bob SHA \"{MASK}\" AES \"{MASK}\""),
            ),
            (
                "/snmp community set name=MyCommunity1 addresses=10.0.0.0/24",
                format!("/snmp community set name={MASK} addresses=10.0.0.0/24"),
            ),
            (
                "  community MyCommunity1 {",
                format!("  community {MASK} {{"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        // Location/group/version-3 username are public
        // config; prose about community strings stays.
        for text in [
            "snmp-server location rack 4",
            "snmp-server group grp v3 auth",
            "snmp-server host 10.0.0.5 version 3 priv bob",
            "snmp community strings should be rotated",
            "snmp-server community *** RO",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn network_key_and_pre_shared_key_lines_mask() {
        for (text, expected) in [
            (
                "tacacs-server key 7 0822455D0A16544541",
                format!("tacacs-server key 7 {MASK}"),
            ),
            (
                "radius-server key MyRadiusKey1",
                format!("radius-server key {MASK}"),
            ),
            (" key MyRadiusKey1", format!(" key {MASK}")),
            (
                "key-string 7 0822455D0A16544541",
                format!("key-string 7 {MASK}"),
            ),
            (
                "standby 1 authentication md5 key-string HsrpKey123",
                format!("standby 1 authentication md5 key-string {MASK}"),
            ),
            (
                "standby 1 authentication HsrpPass1",
                format!("standby 1 authentication {MASK}"),
            ),
            (
                "ip ospf message-digest-key 1 md5 7 0822455D0A16544541",
                format!("ip ospf message-digest-key 1 md5 7 {MASK}"),
            ),
            (
                "ntp authentication-key 12 md5 NtpKey1234",
                format!("ntp authentication-key 12 md5 {MASK}"),
            ),
            (
                "authentication key MyKey12345",
                format!("authentication key {MASK}"),
            ),
            (
                "crypto isakmp key MyPsk12345 address 10.0.0.1",
                format!("crypto isakmp key {MASK} address 10.0.0.1"),
            ),
            (
                "pre-shared-key local MyPsk12345",
                format!("pre-shared-key local {MASK}"),
            ),
            (
                "pre-shared-key address 10.0.0.1 key MyPsk12345",
                format!("pre-shared-key address 10.0.0.1 key {MASK}"),
            ),
            (
                "wpa-psk ascii 0 MyWifiPass1",
                format!("wpa-psk ascii 0 {MASK}"),
            ),
            (
                "set security ike policy pol pre-shared-key ascii-text \"$9$abcDEF123xyz\"",
                format!("set security ike policy pol pre-shared-key ascii-text \"{MASK}\""),
            ),
            (
                "set password ENC abcDEF123xyz456",
                format!("set password ENC {MASK}"),
            ),
            (
                "set psksecret ENC abcDEF123xyz456",
                format!("set psksecret ENC {MASK}"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            "crypto isakmp policy 10",
            "the pre-shared key is stored offline",
            "pre-shared-keys are rotated yearly",
            "key-string rotation is required",
            "key findings from the study",
            "key \"rndc-key\" {",
            "wpa key management is required",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn network_adjacent_server_and_hash_shapes_mask() {
        // wpa_supplicant/hostapd assignments, Junos set
        // lines, BIND/DHCP key blocks, LDAP, and
        // strongSwan: same space-separated class.
        for (text, expected) in [
            ("psk=\"MyWifiPass1\"", format!("psk=\"{MASK}\"")),
            (
                "wpa_psk=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                format!("wpa_psk={MASK}"),
            ),
            (
                "set system tacplus-server 10.0.0.5 secret \"$9$abcDEF123xyz\"",
                format!("set system tacplus-server 10.0.0.5 secret \"{MASK}\""),
            ),
            (
                "set system login user bob authentication encrypted-password \"plainpass1\"",
                format!("set system login user bob authentication encrypted-password \"{MASK}\""),
            ),
            (
                "secret \"base64secretkeymaterial0123456789==\";",
                format!("secret \"{MASK}\";"),
            ),
            (
                "rootpw {SSHA}abcDEF123xyz456base64material",
                format!("rootpw {MASK}"),
            ),
            ("bindpw MyLdapPass1", format!("bindpw {MASK}")),
            (
                "10.0.0.1 10.0.0.2 : PSK \"MyPsk12345\"",
                format!("10.0.0.1 10.0.0.2 : PSK \"{MASK}\""),
            ),
            ("bob : EAP \"MyPass1234\"", format!("bob : EAP \"{MASK}\"")),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        // Bare Cisco type 8/9 hashes and LDAP hashes
        // mask without their command; an OpenVPN
        // static-key block masks whole.
        for secret in [
            "$9$abcDEF123$xyzABC456defGHI789jklMNOpqrSTUvwxYZ0123456789",
            "$8$abcDEF123$xyzABC456defGHI789jklMNOpqrSTUvwxYZ0123456789",
            "{SSHA}abcDEF123xyz456base64material",
        ] {
            assert_eq!(
                mask_sensitive_text(&format!("leak {secret} end")),
                format!("leak {MASK} end"),
                "{secret}"
            );
        }
        let static_key = "-----BEGIN OpenVPN Static key V1-----\n0123456789abcdef0123456789abcdef\n-----END OpenVPN Static key V1-----";
        assert_eq!(mask_sensitive_text(static_key), MASK);
        for text in [
            "secret ingredient is love",
            "set system host-name router1",
            "set system login user bob class super-user",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn network_huawei_h3c_forms_mask() {
        for (text, expected) in [
            (
                "security wpa2 psk pass-phrase MyWifiPass1 aes",
                format!("security wpa2 psk pass-phrase {MASK} aes"),
            ),
            (
                "security wpa2 psk pass-phrase guestpass aes",
                format!("security wpa2 psk pass-phrase {MASK} aes"),
            ),
            (
                "pass-phrase cipher %$%$abcDEF123%$%$",
                format!("pass-phrase cipher {MASK}"),
            ),
            (
                "radius-server shared-key cipher MyRadiusKey1",
                format!("radius-server shared-key cipher {MASK}"),
            ),
            (
                "hwtacacs-server shared-key simple plainword",
                format!("hwtacacs-server shared-key simple {MASK}"),
            ),
            (
                "snmp-agent community read plainword acl 2000",
                format!("snmp-agent community read {MASK} acl 2000"),
            ),
            (
                "snmp-agent usm-user v3 bob authentication-mode sha cipher AuthPass123 privacy-mode aes128 cipher PrivPass123",
                format!(
                    "snmp-agent usm-user v3 bob authentication-mode sha cipher {MASK} privacy-mode aes128 cipher {MASK}"
                ),
            ),
            (
                "ospf 1 area 0 authentication-mode md5 1 cipher plainword",
                format!("ospf 1 area 0 authentication-mode md5 1 cipher {MASK}"),
            ),
            (
                "area-authentication-mode md5 cipher IsisKey123",
                format!("area-authentication-mode md5 cipher {MASK}"),
            ),
            (
                "authentication-mode hmac-sha256 cipher BgpKey12345",
                format!("authentication-mode hmac-sha256 cipher {MASK}"),
            ),
            (
                "local-user admin password hash $1$abcDEF123xyz456",
                format!("local-user admin password hash {MASK}"),
            ),
            (
                "super password hash MyHashValue123",
                format!("super password hash {MASK}"),
            ),
            (
                "key authentication cipher MyRadiusKey1",
                format!("key authentication cipher {MASK}"),
            ),
            (
                "key accounting simple plainword",
                format!("key accounting simple {MASK}"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            "pass-phrase rotation is required",
            "the shared-key is stored offline",
            "shared-secret rotation is required",
            "authentication-mode sha is required",
            "authentication-mode sha256",
            "privacy-mode aes128 is required",
            "the password hash value is stored separately",
            "key authentication is required",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn network_wep_forms_mask() {
        for (text, expected) in [
            (
                "encryption key 1 size 128bit 0 0123456789ABCDEF0123456789AB transmit-key",
                format!("encryption key 1 size 128bit 0 {MASK} transmit-key"),
            ),
            (
                "encryption key 1 0 abcdefabcdefabcdefabcdefab transmit-key",
                format!("encryption key 1 0 {MASK} transmit-key"),
            ),
            (
                "encryption key 2 size 40bit 7 0822455D0A16 transmit-key",
                format!("encryption key 2 size 40bit 7 {MASK} transmit-key"),
            ),
            (
                "\toption key1 '0123456789abcdef0123456789'",
                format!("\toption key1 '{MASK}'"),
            ),
            (
                "iwconfig wlan0 key s:MyWepPass123",
                format!("iwconfig wlan0 key {MASK}"),
            ),
            (
                "iwconfig wlan0 key 0123-4567-89AB-CDEF-0123-4567-89",
                format!("iwconfig wlan0 key {MASK}"),
            ),
            (
                "iwconfig wlan0 enc MyWepPass123",
                format!("iwconfig wlan0 enc {MASK}"),
            ),
            (
                "nmcli connection modify home wifi-sec.psk MyWifiPass1",
                format!("nmcli connection modify home wifi-sec.psk {MASK}"),
            ),
            (
                "nmcli connection modify home 802-11-wireless-security.wep-key0 0123456789abcdef",
                format!("nmcli connection modify home 802-11-wireless-security.wep-key0 {MASK}"),
            ),
            (
                "nmcli connection modify corp 802-1x.password CorpPass123",
                format!("nmcli connection modify corp 802-1x.password {MASK}"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            "encryption key management is required",
            "encryption mode wep mandatory",
            "iwconfig wlan0 key restricted",
            "iwconfig wlan0 enc off",
            "option key1 is the first slot",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn command_led_credentials_mask() {
        for (text, expected) in [
            // nmcli: bare vpn.secrets value, dotted
            // *-password tails, and PIN properties; the
            // compound form masks value-wise instead.
            (
                "nmcli connection modify corp vpn.secrets hunter2secret",
                format!("nmcli connection modify corp vpn.secrets {MASK}"),
            ),
            (
                "nmcli connection modify corp 802-1x.private-key-password hunter2secret",
                format!("nmcli connection modify corp 802-1x.private-key-password {MASK}"),
            ),
            (
                "nmcli c modify corp gsm.pin 1234",
                format!("nmcli c modify corp gsm.pin {MASK}"),
            ),
            // Command-led credentials.
            (
                "htpasswd -nb admin hunter2secret",
                format!("htpasswd -nb admin {MASK}"),
            ),
            (
                "htpasswd -bB .htpasswd admin hunter2secret",
                format!("htpasswd -bB .htpasswd admin {MASK}"),
            ),
            (
                "openssl passwd -apr1 hunter2secret",
                format!("openssl passwd -apr1 {MASK}"),
            ),
            (
                "openssl passwd -6 -salt xyz hunter2secret",
                format!("openssl passwd -6 -salt xyz {MASK}"),
            ),
            (
                "net user bob hunter2secret /add",
                format!("net user bob {MASK} /add"),
            ),
            (
                "dscl . -passwd /Users/bob hunter2secret",
                format!("dscl . -passwd /Users/bob {MASK}"),
            ),
            (
                "security add-generic-password -a bob -s svc -w hunter2secret",
                format!("security add-generic-password -a bob -s svc -w {MASK}"),
            ),
            (
                "security unlock-keychain -p hunter2secret login.keychain",
                format!("security unlock-keychain -p {MASK} login.keychain"),
            ),
            (
                "zip -P hunter2secret archive.zip file",
                format!("zip -P {MASK} archive.zip file"),
            ),
            (
                "7z a -phunter2secret archive.7z file",
                format!("7z a -p{MASK} archive.7z file"),
            ),
            (
                "rar a -hphunter2secret archive.rar file",
                format!("rar a -hp{MASK} archive.rar file"),
            ),
            (
                "redis-cli -a hunter2secret ping",
                format!("redis-cli -a {MASK} ping"),
            ),
            (
                "redis-cli --pass hunter2secret ping",
                format!("redis-cli --pass {MASK} ping"),
            ),
            (
                "mongosh -u admin -p hunter2secret",
                format!("mongosh -u admin -p {MASK}"),
            ),
            (
                "twine upload -p hunter2secret dist/*",
                format!("twine upload -p {MASK} dist/*"),
            ),
            (
                "smbclient //server/share -U admin%hunter2secret",
                format!("smbclient //server/share -U admin%{MASK}"),
            ),
            (
                "useradd -p '$6$somesalt$hashhashhash' bob",
                format!("useradd -p '{MASK}' bob"),
            ),
            (
                "useradd -p $6$somesalt$hashhashhash bob",
                format!("useradd -p {MASK} bob"),
            ),
            (
                "echo 'bob:hunter2secret' | chpasswd",
                format!("echo 'bob:{MASK}' | chpasswd"),
            ),
            // Config-set spellings.
            (
                "aws configure set aws_secret_access_key hunter2secretvalue",
                format!("aws configure set aws_secret_access_key {MASK}"),
            ),
            (
                "yarn config set npmAuthToken hunter2secretvalue",
                format!("yarn config set npmAuthToken {MASK}"),
            ),
            (
                "cargo login hunter2secretvalue123",
                format!("cargo login {MASK}"),
            ),
            (
                "nuget setapikey hunter2secretvalue123",
                format!("nuget setapikey {MASK}"),
            ),
            (
                "gem push --key hunter2secretvalue",
                format!("gem push --key {MASK}"),
            ),
            (
                "ansible-vault encrypt_string hunter2secret --name db_pass",
                format!("ansible-vault encrypt_string {MASK} --name db_pass"),
            ),
            (
                "netlify env:set API_KEY hunter2secretvalue",
                format!("netlify env:set API_KEY {MASK}"),
            ),
            (
                "consul kv put app/password hunter2secret",
                format!("consul kv put app/password {MASK}"),
            ),
            (
                "etcdctl put /app/password hunter2secret",
                format!("etcdctl put /app/password {MASK}"),
            ),
            // Quoted after the keyword, inside scripts.
            (
                "ConvertTo-SecureString hunter2secret -AsPlainText -Force",
                format!("ConvertTo-SecureString {MASK} -AsPlainText -Force"),
            ),
            (
                "osascript -e 'do shell script \"x\" password \"hunter2secret\" with administrator privileges'",
                format!(
                    "osascript -e 'do shell script \"x\" password \"{MASK}\" with administrator privileges'"
                ),
            ),
            (
                "CREATE USER 'bob'@'%' IDENTIFIED BY 'hunter2secret';",
                format!("CREATE USER 'bob'@'%' IDENTIFIED BY '{MASK}';"),
            ),
            // Redis config + ACL forms.
            ("requirepass hunter2secret", format!("requirepass {MASK}")),
            (
                "sentinel auth-pass hunter2secret",
                format!("sentinel auth-pass {MASK}"),
            ),
            (
                "user default on >hunter2secret allcommands",
                format!("user default on >{MASK} allcommands"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        // The nmcli compound masks its values and keeps
        // the keys readable.
        let compound =
            mask_sensitive_text("nmcli c modify corp vpn.secrets \"password=hunter2secret\"");
        assert!(!compound.contains("hunter2secret"), "{compound}");
        assert!(compound.contains("password="), "{compound}");
        // No literal value given, or a non-secret slot:
        // readable.
        for text in [
            "nmcli connection modify corp connection.autoconnect yes",
            "htpasswd -nb admin",
            "htpasswd -D .htpasswd admin",
            "openssl passwd command is required",
            "net user bob /add",
            "dscl . -passwd /Users/bob",
            "security find-generic-password -a bob -w",
            "zip -r archive.zip dir",
            "7z a archive.7z file -p",
            "redis-cli -h cache ping",
            "tool --pass-through hunter2secret run",
            "smbclient //server/share -U admin",
            "aws configure set region us-east-1",
            "yarn config set registry https://registry.example.com",
            "useradd -m -s /bin/bash bob",
            "ConvertTo-SecureString $encrypted -Key $key",
            "the password \"reset\" link expired",
            "netlify env:set SITE_NAME hunter2secretvalue",
            "consul kv put app/config hunter2secret",
            "user default on nopass allcommands",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn split_concat_assignment_values_mask() {
        for (text, expected) in [
            (
                "password = \"hunter2secret\" + \"tailpart99\"",
                format!("password = \"{MASK}\" + \"{MASK}\""),
            ),
            // A short first segment is still part of
            // the secret once a chain claims it.
            (
                "password = \"hu\" + \"nter2secret99\"",
                format!("password = \"{MASK}\" + \"{MASK}\""),
            ),
            (
                "password = \"hunter2secret\" + \"x9\"",
                format!("password = \"{MASK}\" + \"{MASK}\""),
            ),
            // A variable operand stays readable; the
            // literal after it does not.
            (
                "password = \"hunter2secret\" + suffix_var + \"tailpart99\"",
                format!("password = \"{MASK}\" + suffix_var + \"{MASK}\""),
            ),
            (
                "password = \"hunter2secret\" + get_suffix() + \"tailpart99\"",
                format!("password = \"{MASK}\" + get_suffix() + \"{MASK}\""),
            ),
            (
                "password = prefix_var + \"tailpart99\"",
                format!("password = {MASK} + \"{MASK}\""),
            ),
            // Other languages' concat operators.
            (
                "password = \"hunter2secret\" . \"tailpart99\"",
                format!("password = \"{MASK}\" . \"{MASK}\""),
            ),
            (
                "password = \"hunter2secret\" .. \"tailpart99\"",
                format!("password = \"{MASK}\" .. \"{MASK}\""),
            ),
            (
                "password = \"hunter2secret\" <> \"tailpart99\"",
                format!("password = \"{MASK}\" <> \"{MASK}\""),
            ),
            (
                "password = \"hunter2secret\" || \"tailpart99\"",
                format!("password = \"{MASK}\" || \"{MASK}\""),
            ),
            (
                "password = \"hunter2secret\" & \"tailpart99\"",
                format!("password = \"{MASK}\" & \"{MASK}\""),
            ),
            // Implicit adjacency (Python/C) and
            // prefixed literals.
            (
                "api_key = 'abc123secret' 'def456tail'",
                format!("api_key = '{MASK}' '{MASK}'"),
            ),
            (
                "token = f\"abc123secret\" f\"tailpart99\"",
                format!("token = f\"{MASK}\" f\"{MASK}\""),
            ),
            (
                "password = (\n  \"hunter2secret\"\n  \"tailpart99\"\n)",
                format!("password = (\n  \"{MASK}\"\n  \"{MASK}\"\n)"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            "label = \"hello\" + \"world99\"",
            "password = \"hunter2secret\"\nlabel = \"tailpart99\"",
            "password = \"hunter2secret\", label = \"tailpart99\"",
            "password = \"hunter2secret\" # comment \"tailpart99\"",
            "password = \"hunter2secret\"; label = \"tailpart99\"",
            "password = \"hunter2secret\" + suffix_var",
            "password = \"hunter2secret\".to_string()",
        ] {
            let masked = mask_sensitive_text(text);
            assert!(
                masked.contains("tailpart99")
                    || masked.contains("world99")
                    || masked.contains("suffix_var")
                    || masked.contains("to_string"),
                "{text}: {masked}"
            );
            assert!(!masked.contains("hunter2secret"), "{text}: {masked}");
        }
    }

    #[test]
    fn split_spliced_continued_and_folded_values_mask() {
        for (text, expected) in [
            // Shell quote splicing.
            (
                "TOKEN=abc123secret\"\"tailpart99",
                format!("TOKEN={MASK}\"\"{MASK}"),
            ),
            (
                "TOKEN='hunter2secret'tailpart99",
                format!("TOKEN='{MASK}'{MASK}"),
            ),
            (
                "curl --password 'hunter2secret'\"tailpart99\" https://example.com",
                format!("curl --password '{MASK}'\"{MASK}\" https://example.com"),
            ),
            // Backslash line continuation.
            (
                "export TOKEN=abc123secret\\\ndef456tail99",
                format!("export TOKEN={MASK}\\\n{MASK}"),
            ),
            (
                "password = \"hunter2secret\" \\\n    \"tailpart99\"",
                format!("password = \"{MASK}\" \\\n    \"{MASK}\""),
            ),
            (
                "tool --token abc123secret\\\ndef456tail99 --verbose",
                format!("tool --token {MASK}\\\n{MASK} --verbose"),
            ),
            // YAML plain scalars fold onto indented
            // continuation lines.
            (
                "password: hunter2secret\n  tailpart99\nnext: value",
                format!("password: {MASK}\n  {MASK}\nnext: value"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        // A spaced next word is the next argument or
        // a sibling key, not part of the value; the
        // closing quote of a surrounding string does
        // not start a splice.
        for (text, readable) in [
            ("tool --password hunter2secret tailpart99", "tailpart99"),
            (
                "tool --password \"hunter2secret\" \"tailpart99\"",
                "tailpart99",
            ),
            (
                "db:\n  password: hunter2secret\n  host: example.com",
                "example.com",
            ),
            ("echo \"password=hunter2secret\" done", "done"),
            ("secret \"base64secretkeymaterial0123456789==\";", ";"),
        ] {
            let masked = mask_sensitive_text(text);
            assert!(masked.contains(readable), "{text}: {masked}");
            assert!(!masked.contains("hunter2secret"), "{text}: {masked}");
        }
    }

    #[test]
    fn method_builder_and_format_concat_values_mask() {
        for (text, expected) in [
            // Method concat / format / join glued to
            // the first segment.
            (
                "password = \"hunter2secret\".concat(\"tailpart99\")",
                format!("password = \"{MASK}\".concat(\"{MASK}\")"),
            ),
            (
                "password = \"hunter2secret\".concat(suffix).concat(\"tailpart99\")",
                format!("password = \"{MASK}\".concat(suffix).concat(\"{MASK}\")"),
            ),
            (
                "password = \"hunter2secret{}\".format(\"tailpart99\")",
                format!("password = \"{MASK}\".format(\"{MASK}\")"),
            ),
            (
                "password = \"{a}{b}\".format(a=\"hunter2secret\", b=\"tailpart99\")",
                format!("password = \"{MASK}\".format(a=\"{MASK}\", b=\"{MASK}\")"),
            ),
            (
                "password = \"\".join([\"hunter2secret\", \"tailpart99\"])",
                format!("password = \"\".join([\"{MASK}\", \"{MASK}\"])"),
            ),
            // Python `%` formatting, single and tuple.
            (
                "password = \"hunter2secret%s\" % \"tailpart99\"",
                format!("password = \"{MASK}\" % \"{MASK}\""),
            ),
            (
                "password = \"%s%s\" % (\"hunter2secret\", \"tailpart99\")",
                format!("password = \"{MASK}\" % (\"{MASK}\", \"{MASK}\")"),
            ),
            // Format-call heads: a placeholder-only
            // format string stays, its arguments and
            // any literal chunk in it mask.
            (
                "password = format!(\"{}{}\", \"hunter2secret\", \"tailpart99\")",
                format!("password = format!(\"{{}}{{}}\", \"{MASK}\", \"{MASK}\")"),
            ),
            (
                "password = format!(\"hunter2secret{}\", \"tailpart99\")",
                format!("password = format!(\"{MASK}\", \"{MASK}\")"),
            ),
            (
                "password = fmt.Sprintf(\"%s%s\", \"hunter2secret\", \"tailpart99\")",
                format!("password = fmt.Sprintf(\"%s%s\", \"{MASK}\", \"{MASK}\")"),
            ),
            (
                "password = String.format(\"%s%s\", \"hunter2secret\", \"tailpart99\")",
                format!("password = String.format(\"%s%s\", \"{MASK}\", \"{MASK}\")"),
            ),
            // Builder heads and appends on a
            // secret-named receiver.
            (
                "password = new StringBuilder().append(\"hunter2secret\").append(\"tailpart99\")",
                format!("password = new StringBuilder().append(\"{MASK}\").append(\"{MASK}\")"),
            ),
            (
                "StringBuilder password = new StringBuilder(\"hunter2secret\"); password.append(\"tailpart99\");",
                format!(
                    "StringBuilder password = new StringBuilder(\"{MASK}\"); password.append(\"{MASK}\");"
                ),
            ),
            (
                "secret.push_str(\"hunter2secret\");",
                format!("secret.push_str(\"{MASK}\");"),
            ),
            (
                "password = strings.Join([]string{\"hunter2secret\", \"tailpart99\"}, \"\")",
                format!("password = strings.Join([]string{{\"{MASK}\", \"{MASK}\"}}, \"\")"),
            ),
            (
                "password = String::from(\"hunter2secret\") + \"tailpart99\"",
                format!("password = String::from(\"{MASK}\") + \"{MASK}\""),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        // Non-secret names, variable arguments, env
        // lookups, and unnamed builders stay readable.
        for text in [
            "greeting = \"Hello \".concat(name)",
            "greeting = format!(\"Hello {}\", name)",
            "message = [\"hello\", \"world\"].join(\" \")",
            "password = format!(\"{}\", get_password())",
            "password = env::var(\"DB_PASSWORD\")",
            "password = strings.Join(parts, \"-\")",
            "builder.append(\"hello99\")",
            "label.push_str(\"hello99\")",
            "password = \"hunter2secret\".to_string()",
        ] {
            let masked = mask_sensitive_text(text);
            assert!(
                masked.contains("hello")
                    || masked.contains("Hello")
                    || masked.contains("get_password")
                    || masked.contains("DB_PASSWORD")
                    || masked.contains("parts")
                    || masked.contains("to_string"),
                "{text}: {masked}"
            );
            assert!(!masked.contains("hunter2secret"), "{text}: {masked}");
        }
    }

    #[test]
    fn single_dash_command_flags_mask() {
        for (text, expected) in [
            // Registry/cloud logins: `-p` is the
            // password only under `login`.
            (
                "podman login -u bob -p hunter2secret quay.io",
                format!("podman login -u bob -p {MASK} quay.io"),
            ),
            (
                "helm registry login -p hunter2secret registry.example.com",
                format!("helm registry login -p {MASK} registry.example.com"),
            ),
            (
                "az login --service-principal -u appid -p hunter2secret --tenant t",
                format!("az login --service-principal -u appid -p {MASK} --tenant t"),
            ),
            (
                "cqlsh -u cassandra -p hunter2secret host",
                format!("cqlsh -u cassandra -p {MASK} host"),
            ),
            // Single-dash long flags (Go/Java spelling).
            (
                "influx -password hunter2secret -host localhost",
                format!("influx -password {MASK} -host localhost"),
            ),
            (
                "tool -api-key hunter2secret",
                format!("tool -api-key {MASK}"),
            ),
            (
                "keytool -genkey -keypass hunter2secret -storepass tailpart99",
                format!("keytool -genkey -keypass {MASK} -storepass {MASK}"),
            ),
            (
                "plink -pw hunter2secret bob@host",
                format!("plink -pw {MASK} bob@host"),
            ),
            // Command-scoped letters.
            (
                "sqlcmd -S host -U sa -P hunter2secret",
                format!("sqlcmd -S host -U sa -P {MASK}"),
            ),
            (
                "mosquitto_pub -h host -u bob -P hunter2secret -t topic -m hi",
                format!("mosquitto_pub -h host -u bob -P {MASK} -t topic -m hi"),
            ),
            (
                "snmpwalk -v3 -u bob -l authPriv -a SHA -A hunter2secret -x AES -X tailpart99 host",
                format!("snmpwalk -v3 -u bob -l authPriv -a SHA -A {MASK} -x AES -X {MASK} host"),
            ),
            (
                "snmpget -v2c -c hunter2secret host oid",
                format!("snmpget -v2c -c {MASK} host oid"),
            ),
            (
                "ldapsearch -x -D cn=admin -w hunter2secret -b dc=x",
                format!("ldapsearch -x -D cn=admin -w {MASK} -b dc=x"),
            ),
            (
                "lftp -u bob,hunter2secret ftp.example.com",
                format!("lftp -u bob,{MASK} ftp.example.com"),
            ),
            (
                "sqlplus bob/hunter2secret@db",
                format!("sqlplus bob/{MASK}@db"),
            ),
            ("vault login hunter2secret99", format!("vault login {MASK}")),
            (
                "rclone config create remote s3 secret_access_key hunter2secret",
                format!("rclone config create remote s3 secret_access_key {MASK}"),
            ),
            (
                "vercel env add API_TOKEN production hunter2secret",
                format!("vercel env add API_TOKEN production {MASK}"),
            ),
            (
                "isql -v dsn user hunter2secret",
                format!("isql -v dsn user {MASK}"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        // The same letters under other commands, and
        // locator flags, stay readable.
        for text in [
            "grep -P pattern99 file",
            "ls -c /tmp",
            "mkdir -p /tmp/foo",
            "podman run -p 8080:80 image",
            "docker run -p 8080:80 image",
            "tool -token-file /etc/token99 run",
            "tool --key-file=key99.json run",
            "password_file=/etc/pass99",
            "ldapsearch -x -W -b dc=example99",
            "vault login -method=userpass username=bob",
            "vault login -address https://vault99.example.com",
            "vercel env add REGION production us-east-199",
            "isql -v dsn user",
            "sqlplus / as sysdba",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
        // A session id is the credential, unlike a
        // key file path.
        assert_eq!(
            mask_sensitive_text("session_id=abc12399"),
            format!("session_id={MASK}")
        );
    }

    #[test]
    fn wifi_qr_and_stdin_piped_secrets_mask() {
        for (text, expected) in [
            (
                "WIFI:T:WPA;S:HomeNet;P:hunter2secret;;",
                format!("WIFI:T:WPA;S:HomeNet;P:{MASK};;"),
            ),
            (
                "WIFI:S:HomeNet;T:WPA;P:hunter2secret;H:false;;",
                format!("WIFI:S:HomeNet;T:WPA;P:{MASK};H:false;;"),
            ),
            (
                "WIFI:T:WPA;S:Net\\;5G;P:hunter\\;2secret;;",
                format!("WIFI:T:WPA;S:Net\\;5G;P:{MASK};;"),
            ),
            // Stdin consumers claim the echo/printf
            // literal on the other side of the pipe.
            (
                "echo hunter2secret | sudo -S apt update",
                format!("echo {MASK} | sudo -S apt update"),
            ),
            (
                "echo 'hunter2secret' | docker login -u bob --password-stdin",
                format!("echo '{MASK}' | docker login -u bob --password-stdin"),
            ),
            (
                "printf %s hunter2secret | gpg --batch --passphrase-fd 0 -c file",
                format!("printf %s {MASK} | gpg --batch --passphrase-fd 0 -c file"),
            ),
            (
                "echo hunter2secret | gh auth login --with-token",
                format!("echo {MASK} | gh auth login --with-token"),
            ),
            (
                "echo hunter2secret | passwd --stdin bob",
                format!("echo {MASK} | passwd --stdin bob"),
            ),
            (
                "echo hunter2secret | mysql -u root -p",
                format!("echo {MASK} | mysql -u root -p"),
            ),
            (
                "sudo -S ls <<< 'hunter2secret'",
                format!("sudo -S ls <<< '{MASK}'"),
            ),
            (
                "docker login --password-stdin <<< hunter2secret",
                format!("docker login --password-stdin <<< {MASK}"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            "WIFI:T:nopass;S:OpenNet;;",
            "MECARD:N:Doe,John;TEL:123456789;;",
            "echo hello | grep hello99",
            "echo hunter2secret | tee file.txt",
            "echo -n hunter2secret | base64",
            "cat secret.txt | docker login --password-stdin",
            "echo $PASSWORD | sudo -S ls",
            "cat <<< hello99",
            "sudo ls <<< hello99",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn stdin_piped_secret_forms_mask() {
        for (text, expected) in [
            // sudo's stdin spellings: long flag and
            // short bundles, flags after -u's value.
            (
                "echo hunter2secret | sudo --stdin apt update",
                format!("echo {MASK} | sudo --stdin apt update"),
            ),
            (
                "echo hunter2secret | sudo -Sn apt update",
                format!("echo {MASK} | sudo -Sn apt update"),
            ),
            (
                "echo hunter2secret | sudo -p 'Password: ' -S ls",
                format!("echo {MASK} | sudo -p 'Password: ' -S ls"),
            ),
            (
                "echo hunter2secret | sudo -u root -S ls",
                format!("echo {MASK} | sudo -u root -S ls"),
            ),
            // Source-word consumers: the locator word
            // stays, the piped literal masks.
            (
                "echo hunter2secret | openssl enc -aes-256-cbc -pass stdin -in f",
                format!("echo {MASK} | openssl enc -aes-256-cbc -pass stdin -in f"),
            ),
            (
                "echo hunter2secret | openssl pkcs12 -passin fd:0 -in f.p12",
                format!("echo {MASK} | openssl pkcs12 -passin fd:0 -in f.p12"),
            ),
            (
                "echo hunter2secret | gpg --batch --passphrase-file /dev/stdin -c file",
                format!("echo {MASK} | gpg --batch --passphrase-file /dev/stdin -c file"),
            ),
            (
                "echo hunter2secret | sshpass -d 0 ssh bob@host99",
                format!("echo {MASK} | sshpass -d 0 ssh bob@host99"),
            ),
            (
                "echo hunter2secret | sshpass -f /dev/stdin ssh bob@host99",
                format!("echo {MASK} | sshpass -f /dev/stdin ssh bob@host99"),
            ),
            (
                "echo hunter2secret | mkpasswd -s",
                format!("echo {MASK} | mkpasswd -s"),
            ),
            (
                "echo hunter2secret | secret-tool store --label=mail service mail",
                format!("echo {MASK} | secret-tool store --label=mail service mail"),
            ),
            (
                "echo hunter2secret | pass insert -m mail/bob",
                format!("echo {MASK} | pass insert -m mail/bob"),
            ),
            (
                "echo hunter2secret | gopass insert mail/bob",
                format!("echo {MASK} | gopass insert mail/bob"),
            ),
            (
                "echo hunter2secret | docker secret create dbpass -",
                format!("echo {MASK} | docker secret create dbpass -"),
            ),
            (
                "echo hunter2secret | vault kv put secret/db password=-",
                "echo ".to_string() + MASK + " | vault kv put secret/db password=-",
            ),
            (
                "echo hunter2secret | cryptsetup luksOpen --key-file=/dev/stdin /dev/sda vault",
                format!("echo {MASK} | cryptsetup luksOpen --key-file=/dev/stdin /dev/sda vault"),
            ),
            (
                "printf 'user = \"bob:hunter2secret\"' | curl -K - https://x99.test",
                format!("printf '{MASK}' | curl -K - https://x99.test"),
            ),
            (
                "echo hunter2secret | curl --netrc-file /dev/stdin https://x99.test",
                format!("echo {MASK} | curl --netrc-file /dev/stdin https://x99.test"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
    }

    #[test]
    fn stdin_secret_file_forms_mask() {
        for (text, expected) in [
            (
                "echo hunter2secret | ansible-vault encrypt_string --stdin-name db_password",
                format!("echo {MASK} | ansible-vault encrypt_string --stdin-name db_password"),
            ),
            (
                "echo hunter2secret | ansible-playbook --vault-password-file /dev/stdin site.yml",
                format!("echo {MASK} | ansible-playbook --vault-password-file /dev/stdin site.yml"),
            ),
            (
                "echo hunter2secret | openvpn --config vpn.ovpn --auth-user-pass /dev/stdin",
                format!("echo {MASK} | openvpn --config vpn.ovpn --auth-user-pass /dev/stdin"),
            ),
            (
                "echo hunter2secret | wg set wg0 private-key /dev/stdin",
                format!("echo {MASK} | wg set wg0 private-key /dev/stdin"),
            ),
            (
                "echo hunter2secret | tool --token-file /dev/stdin run",
                format!("echo {MASK} | tool --token-file /dev/stdin run"),
            ),
            (
                "echo hunter2secret | restic -r repo99 --password-file=- backup /data",
                format!("echo {MASK} | restic -r repo99 --password-file=- backup /data"),
            ),
            (
                "echo hunter2secret | mysql --password -u root",
                format!("echo {MASK} | mysql --password -u root"),
            ),
            (
                "echo hunter2secret | mysqldump -u root -p db99",
                format!("echo {MASK} | mysqldump -u root -p db99"),
            ),
            (
                "echo hunter2secret | ssh-add -",
                format!("echo {MASK} | ssh-add -"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
    }

    #[test]
    fn stdin_producer_forms_mask() {
        for (text, expected) in [
            // Producer spellings that print the same
            // literal into the pipe.
            (
                "command echo hunter2secret | sudo -S ls",
                format!("command echo {MASK} | sudo -S ls"),
            ),
            (
                "FOO=bar echo hunter2secret | sudo -S ls",
                format!("FOO=bar echo {MASK} | sudo -S ls"),
            ),
            (
                "env -i FOO=bar echo hunter2secret | sudo -S ls",
                format!("env -i FOO=bar echo {MASK} | sudo -S ls"),
            ),
            (
                "{ echo hunter2secret; } | sudo -S ls",
                format!("{{ echo {MASK}; }} | sudo -S ls"),
            ),
            (
                "(echo hunter2secret) | sudo -S ls",
                format!("(echo {MASK}) | sudo -S ls"),
            ),
            (
                "true; echo hunter2secret | sudo -S ls",
                format!("true; echo {MASK} | sudo -S ls"),
            ),
            (
                "cd /tmp && echo hunter2secret | sudo -S ls",
                format!("cd /tmp && echo {MASK} | sudo -S ls"),
            ),
            (
                "yes hunter2secret | sudo -S ls",
                format!("yes {MASK} | sudo -S ls"),
            ),
            (
                "echo hunter2secret | tee log99 | sudo -S ls",
                format!("echo {MASK} | tee log99 | sudo -S ls"),
            ),
            (
                "cat <<< hunter2secret | sudo -S ls",
                format!("cat <<< {MASK} | sudo -S ls"),
            ),
            (
                "base64 -d <<< aHVudGVyMnNlY3JldA== | sudo -S ls",
                format!("base64 -d <<< {MASK} | sudo -S ls"),
            ),
            (
                "printf 'hunter2secret %s\\n' \"$USER\" | sudo -S ls",
                format!("printf '{MASK}' \"$USER\" | sudo -S ls"),
            ),
            // No pipe at all: process substitution,
            // herestring substitution, heredocs.
            (
                "sudo -S ls < <(echo hunter2secret)",
                format!("sudo -S ls < <(echo {MASK})"),
            ),
            (
                "docker login --password-stdin < <(printf %s hunter2secret)",
                format!("docker login --password-stdin < <(printf %s {MASK})"),
            ),
            (
                "sudo -S ls <<< $(echo hunter2secret)",
                format!("sudo -S ls <<< $(echo {MASK})"),
            ),
            (
                "sudo -S ls <<EOF\nhunter2secret\nEOF",
                format!("sudo -S ls <<EOF\n{MASK}\nEOF"),
            ),
            (
                "docker login --password-stdin <<EOF\nhunter2secret\nEOF",
                format!("docker login --password-stdin <<EOF\n{MASK}\nEOF"),
            ),
            (
                "cat <<EOF | sudo -S ls\nhunter2secret\nEOF",
                format!("cat <<EOF | sudo -S ls\n{MASK}\nEOF"),
            ),
            (
                "chpasswd <<EOF\nbob:hunter2secret\nalice:hunter3secret\nEOF",
                format!("chpasswd <<EOF\nbob:{MASK}\nalice:{MASK}\nEOF"),
            ),
            (
                "echo 'bob:hunter2xyz99:1000:1000::/home/bob:/bin/bash' | newusers",
                format!("echo 'bob:{MASK}:1000:1000::/home/bob:/bin/bash' | newusers"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
    }

    #[test]
    fn stdin_piped_readable_forms_stay() {
        for text in [
            // sudo's shell and a later command's -S
            // read no password from the pipe.
            "echo hello99 | sudo -s",
            "echo hello99 | sudo ls -S",
            "echo hello99 | sudo --stdin=false ls",
            "echo hello99 | docker login --password-stdin=false -u bob",
            "echo $PASSWORD | sudo --stdin ls",
            "sudo -S ls <<< $PASSWORD",
            "sudo -S ls <<EOF\n$PASSWORD\nEOF",
            // Locator values and non-secret files.
            "echo hello99 | tool --config-file /dev/stdin run",
            "echo hello99 | tool --author-file /dev/stdin run",
            "echo hello99 | tool --key-file=/etc/key99 run",
            "echo hello99 | openssl enc -pass env:DB_PASS -in f",
            "tool --secret-string file:///etc/secret99 run",
            "ansible-vault encrypt_string --stdin-name db_password",
            "rclone config --password-command 'cat /dev/stdin'",
            // tty prompts and generic stdin data.
            "echo hello99 | pass insert mail/bob",
            "echo hello99 | curl -k https://x99.test",
            "echo hello99 | grep hello99",
            "printf '%s\\n' $PASSWORD | sudo -S ls",
            "echo $(cat /etc/pass99) | sudo -S ls",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn stdin_consumer_and_producer_forms_mask() {
        for (text, expected) in [
            // Bare passwd prompts through PAM on the
            // pipe; token-paste logins read stdin.
            (
                "echo hunter2secret | passwd alice",
                format!("echo {MASK} | passwd alice"),
            ),
            (
                "echo -e 'hunter2secret\\nhunter2secret' | passwd alice",
                format!("echo -e '{MASK}' | passwd alice"),
            ),
            (
                "echo hunter2secret | cargo login",
                format!("echo {MASK} | cargo login"),
            ),
            (
                "echo hunter2secret | terraform login",
                format!("echo {MASK} | terraform login"),
            ),
            (
                "echo hunter2secret | pulumi login",
                format!("echo {MASK} | pulumi login"),
            ),
            // Flags naming stdin as the password
            // source: svn, Bitwarden, keytool's
            // `:stdin` modifier, LDAP's `-y` file.
            (
                "echo hunter2secret | svn --password-from-stdin --username alice update",
                format!("echo {MASK} | svn --password-from-stdin --username alice update"),
            ),
            (
                "svn update --username alice --password-from-stdin <<< hunter2secret",
                format!("svn update --username alice --password-from-stdin <<< {MASK}"),
            ),
            (
                "echo hunter2secret | bw unlock --passwordstdin --raw",
                format!("echo {MASK} | bw unlock --passwordstdin --raw"),
            ),
            (
                "echo hunter2secret | keytool -genkeypair -alias a -keystore ks.jks -storepass:stdin",
                format!(
                    "echo {MASK} | keytool -genkeypair -alias a -keystore ks.jks -storepass:stdin"
                ),
            ),
            (
                "echo hunter2secret | ldapsearch -x -D cn=admin,dc=x -y /dev/stdin -b dc=x",
                format!("echo {MASK} | ldapsearch -x -D cn=admin,dc=x -y /dev/stdin -b dc=x"),
            ),
            (
                "echo hunter2secret | ldapwhoami -x -D cn=admin,dc=x -y -",
                format!("echo {MASK} | ldapwhoami -x -D cn=admin,dc=x -y -"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
    }

    #[test]
    fn stdin_secret_flag_forms_mask() {
        for (text, expected) in [
            // Bare secret flags fed from stdin, and
            // key-file flags with no secret word.
            (
                "echo hunter2secret | wg set wg0 peer ABC= preshared-key /dev/stdin",
                format!("echo {MASK} | wg set wg0 peer ABC= preshared-key /dev/stdin"),
            ),
            (
                "echo hunter2secret | wg set wg0 peer ABC= preshared-key -",
                format!("echo {MASK} | wg set wg0 peer ABC= preshared-key -"),
            ),
            (
                "echo hunter2secret | openvpn --config client.conf --key /dev/stdin",
                format!("echo {MASK} | openvpn --config client.conf --key /dev/stdin"),
            ),
            (
                "echo hunter2secret | openvpn --tls-crypt /dev/stdin --config client.conf",
                format!("echo {MASK} | openvpn --tls-crypt /dev/stdin --config client.conf"),
            ),
            (
                "echo hunter2secret | curl --cert cert.pem --key /dev/stdin https://x99.test",
                format!("echo {MASK} | curl --cert cert.pem --key /dev/stdin https://x99.test"),
            ),
            (
                "echo hunter2secret | gocryptfs -passfile - cipher plain",
                format!("echo {MASK} | gocryptfs -passfile - cipher plain"),
            ),
            (
                "echo hunter2secret | ssh-keygen -y -f /dev/stdin",
                format!("echo {MASK} | ssh-keygen -y -f /dev/stdin"),
            ),
            (
                "echo hunter2secret | age -d -i - secret.age",
                format!("echo {MASK} | age -d -i - secret.age"),
            ),
            (
                "echo hunter2secret | age --decrypt --identity /dev/stdin secret.age",
                format!("echo {MASK} | age --decrypt --identity /dev/stdin secret.age"),
            ),
            (
                "echo hunter2secret | minisign -S -s /dev/stdin -m file.txt",
                format!("echo {MASK} | minisign -S -s /dev/stdin -m file.txt"),
            ),
            // Plaintext-from-stdin consumers and the
            // aws configure prompt sequence.
            (
                "echo hunter2secret | rclone obscure -",
                format!("echo {MASK} | rclone obscure -"),
            ),
            (
                "echo hunter2secret | systemd-creds encrypt - cred.cred",
                format!("echo {MASK} | systemd-creds encrypt - cred.cred"),
            ),
            (
                "echo hunter2secret | zfs load-key -L prompt tank/data",
                format!("echo {MASK} | zfs load-key -L prompt tank/data"),
            ),
            (
                "printf 'keyid99\\nhunter2secret\\nus-east-1\\njson\\n' | aws configure",
                format!("printf '{MASK}' | aws configure"),
            ),
            (
                "aws configure <<EOF\nkeyid99\nhunter2secret\nus-east-1\njson\nEOF",
                format!("aws configure <<EOF\n{MASK}\n{MASK}\n{MASK}\n{MASK}\nEOF"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
    }

    #[test]
    fn stdin_producer_and_password_command_forms_mask() {
        for (text, expected) in [
            // ANSI-C/locale quoting and output
            // process substitution print the same
            // literal into the consumer.
            (
                "echo $'hunter2secret' | sudo -S true",
                format!("echo $'{MASK}' | sudo -S true"),
            ),
            (
                "printf %s $'hunter2secret' | sudo -S true",
                format!("printf %s $'{MASK}' | sudo -S true"),
            ),
            (
                "sudo -S true <<< $'hunter2secret'",
                format!("sudo -S true <<< $'{MASK}'"),
            ),
            (
                "echo $\"hunter2secret\" | sudo -S true",
                format!("echo $\"{MASK}\" | sudo -S true"),
            ),
            (
                "echo hunter2secret > >(sudo -S true)",
                format!("echo {MASK} > >(sudo -S true)"),
            ),
            (
                "printf hunter2secret > >(docker login --password-stdin -u alice)",
                format!("printf {MASK} > >(docker login --password-stdin -u alice)"),
            ),
            // A password-command's echo literal is
            // the password it produces.
            (
                "restic -r /repo --password-command 'echo hunter2secret' snapshots",
                format!("restic -r /repo --password-command 'echo {MASK}' snapshots"),
            ),
            (
                "borg list --passcommand 'echo hunter2secret' /repo",
                format!("borg list --passcommand 'echo {MASK}' /repo"),
            ),
            (
                "gocryptfs -extpass 'echo hunter2secret' cipher plain",
                format!("gocryptfs -extpass 'echo {MASK}' cipher plain"),
            ),
            // Positional/config credential slots.
            (
                "mosquitto_passwd -b passwd.txt alice hunter2secret",
                format!("mosquitto_passwd -b passwd.txt alice {MASK}"),
            ),
            (
                "poetry config http-basic.myrepo alice hunter2secret",
                format!("poetry config http-basic.myrepo alice {MASK}"),
            ),
            (
                "dotnet nuget add source https://x99.test -n src -u alice -p hunter2secret",
                format!("dotnet nuget add source https://x99.test -n src -u alice -p {MASK}"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            // Read-only/help/locator spellings of the
            // same commands consume no secret.
            "echo hello99 | passwd -S alice",
            "echo hello99 | cargo login --help",
            "echo hello99 | terraform login -help",
            "echo hello99 | aws configure list",
            "echo hello99 | aws configure set region us-east-1",
            "keytool -list -keystore ks.jks -storepass:env KS_PASS",
            "echo hello99 | ldapsearch -x -b dc=x",
            "echo hello99 | wg set wg0 peer ABC= preshared-key /etc/wg/psk",
            "echo hello99 | zfs load-key -L file:///etc/key99 tank/data",
            "echo hello99 | age -d -i /etc/age/key.txt secret.age",
            "echo hello99 | ssh-keygen -y -f /etc/ssh/key99",
            "echo hello99 | rclone copy src dst",
            "echo $'hello99' | grep hello99",
            "echo hello99 > >(cat)",
            "restic -r /repo --password-command 'pass show restic' snapshots",
            "mosquitto_passwd -c passwd.txt alice",
            "mosquitto_passwd -D passwd.txt alice",
            "poetry config virtualenvs.create true",
            "dotnet nuget list source",
            "dotnet build -p:Configuration=Release",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn terraform_defaults_and_encoded_separators_mask() {
        for (text, expected) in [
            (
                "variable \"db_password\" {\n  type = string\n  default = \"hunter2secret\"\n}",
                format!("variable \"db_password\" {{\n  type = string\n  default = \"{MASK}\"\n}}"),
            ),
            (
                "variable \"api_token\" {\n  default = [\"hunter2secret\"]\n}",
                format!("variable \"api_token\" {{\n  default = [\"{MASK}\"]\n}}"),
            ),
            (
                "variable \"db\" {\n  default = \"hunter2secret\"\n  sensitive = true\n}",
                format!("variable \"db\" {{\n  default = \"{MASK}\"\n  sensitive = true\n}}"),
            ),
            (
                "output \"db_password\" {\n  value = \"hunter2secret\"\n}",
                format!("output \"db_password\" {{\n  value = \"{MASK}\"\n}}"),
            ),
            // Encoded separators keep the name and
            // value readable to whoever decodes them.
            (
                "https://x.test/?token%3Dhunter2secret",
                format!("https://x.test/?token%3D{MASK}"),
            ),
            (
                "https://x.test/callback?state=abc%26token%3Dhunter2secret",
                format!("https://x.test/callback?state=abc%26token%3D{MASK}"),
            ),
            ("password%3Ahunter2secret", format!("password%3A{MASK}")),
            (
                "{\"password\"%3A\"hunter2secret\"}",
                format!("{{\"password\"%3A\"{MASK}\"}}"),
            ),
            (
                "password\\u003dhunter2secret",
                format!("password\\u003d{MASK}"),
            ),
            (
                "\"password\\u003a hunter2secret\"",
                format!("\"password\\u003a {MASK}\""),
            ),
            ("password&#61;hunter2secret", format!("password&#61;{MASK}")),
            (
                "password&equals;hunter2secret",
                format!("password&equals;{MASK}"),
            ),
            (
                "db_password%3Dhunter2secret",
                format!("db_password%3D{MASK}"),
            ),
            (
                "password%3d%22hunter2secret%22",
                format!("password%3d%22{MASK}%22"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            "variable \"region\" { default = \"us-east-199\" }",
            "output \"endpoint\" {\n  value = aws_db.main.endpoint\n}",
            "output \"db_password\" {\n  value = aws_db.main.password\n}",
            "https://x.test/?q=hello%3Dworld99",
            "note: a%3Db is an equation99",
            "author%3Dbob99",
            "tokens%3Dcount99",
            "monkey%3Dbanana99",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn obfuscated_and_qualified_assignments_mask() {
        for (text, expected) in [
            // Fullwidth separators, hash rocket, LDIF
            // base64 marker, invisible format chars.
            (
                "password\u{ff1d}hunter2secret",
                format!("password\u{ff1d}{MASK}"),
            ),
            (
                "api_token\u{ff1a}hunter2secret",
                format!("api_token\u{ff1a}{MASK}"),
            ),
            (
                "password => 'hunter2secret'",
                format!("password => '{MASK}'"),
            ),
            (
                "unicodePwd:: IgBoAHUAbgB0AGUAcg==",
                format!("unicodePwd:: {MASK}"),
            ),
            (
                "userPassword:: aHVudGVyMnNlY3JldA==",
                format!("userPassword:: {MASK}"),
            ),
            (
                "password\u{200b}=hunter2secret",
                format!("password\u{200b}={MASK}"),
            ),
            (
                "pass\u{200b}word=hunter2secret",
                format!("pass\u{200b}word={MASK}"),
            ),
            // Escape-encoded name letters and
            // separators, encoded spacing.
            (
                "\"pass\\u0077ord\": \"hunter2secret\"",
                format!("\"pass\\u0077ord\": \"{MASK}\""),
            ),
            (
                "\"\\u0070assword\": \"hunter2secret\"",
                format!("\"\\u0070assword\": \"{MASK}\""),
            ),
            (
                "\"api\\u005ftoken\": \"hunter2secret\"",
                format!("\"api\\u005ftoken\": \"{MASK}\""),
            ),
            (
                "pass\\u0077ord=hunter2secret",
                format!("pass\\u0077ord={MASK}"),
            ),
            ("password\\x3dhunter2secret", format!("password\\x3d{MASK}")),
            ("password&#61hunter2secret", format!("password&#61{MASK}")),
            (
                "password%20%3D%20hunter2secret",
                format!("password%20%3D%20{MASK}"),
            ),
            ("password %3D hunter2secret", format!("password %3D {MASK}")),
            // Qualifiers describe the value; typed
            // declarations put the type where the
            // separator would.
            (
                "password (base64): aHVudGVyMnNlY3JldA==",
                format!("password (base64): {MASK}"),
            ),
            (
                "api_key [prod]: hunter2secret",
                format!("api_key [prod]: {MASK}"),
            ),
            (
                "const PASSWORD: &str = \"hunter2secret\";",
                format!("const PASSWORD: &str = \"{MASK}\";"),
            ),
            (
                "let token: &'static str = \"hunter2secret\";",
                format!("let token: &'static str = \"{MASK}\";"),
            ),
            (
                "var password string = \"hunter2secret\"",
                format!("var password string = \"{MASK}\""),
            ),
            (
                "token []byte = \"hunter2secret\"",
                format!("token []byte = \"{MASK}\""),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            "token count = 12345",
            "secret ingredient = love",
            "password string theory is fun",
            "password %3D is the encoded form",
            "author%3Dbob99",
            "monkey%3Dbanana99",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn credential_pairs_mask_the_secret_half() {
        for (text, expected) in [
            // Credential pairs: the second element is
            // the secret, not the username.
            (
                "creds = (\"alice\", \"hunter2secret\")",
                format!("creds = (\"alice\", \"{MASK}\")"),
            ),
            (
                "auth = ('alice', 'hunter2secret')",
                format!("auth = ('alice', '{MASK}')"),
            ),
            (
                "requests.get(url, auth=(\"alice\", \"hunter2secret\"))",
                format!("requests.get(url, auth=(\"alice\", \"{MASK}\"))"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        // The slash pair masks both halves, as the
        // scalar scan already claimed the username.
        assert_eq!(
            mask_sensitive_text("credentials: alice / hunter2secret"),
            format!("credentials: {MASK} / {MASK}")
        );
    }

    #[test]
    fn setter_calls_and_index_assignments_mask() {
        for (text, expected) in [
            (
                "os.environ[\"PASSWORD\"] = \"hunter2secret\"",
                format!("os.environ[\"PASSWORD\"] = \"{MASK}\""),
            ),
            (
                "ENV['API_TOKEN'] = 'hunter2secret'",
                format!("ENV['API_TOKEN'] = '{MASK}'"),
            ),
            (
                "process.env[\"PASSWORD\"] = \"hunter2secret\"",
                format!("process.env[\"PASSWORD\"] = \"{MASK}\""),
            ),
            (
                "os.putenv(\"PASSWORD\", \"hunter2secret\")",
                format!("os.putenv(\"PASSWORD\", \"{MASK}\")"),
            ),
            (
                "os.environ.setdefault(\"PASSWORD\", \"hunter2secret\")",
                format!("os.environ.setdefault(\"PASSWORD\", \"{MASK}\")"),
            ),
            (
                "[Environment]::SetEnvironmentVariable(\"PASSWORD\", \"hunter2secret\")",
                format!("[Environment]::SetEnvironmentVariable(\"PASSWORD\", \"{MASK}\")"),
            ),
            (
                "System.setProperty(\"db.password\", \"hunter2secret\")",
                format!("System.setProperty(\"db.password\", \"{MASK}\")"),
            ),
            (
                "Deno.env.set(\"PASSWORD\", \"hunter2secret\")",
                format!("Deno.env.set(\"PASSWORD\", \"{MASK}\")"),
            ),
            (
                "config.set(\"db.password\", \"hunter2secret\")",
                format!("config.set(\"db.password\", \"{MASK}\")"),
            ),
            (
                "settings.set('api_key', 'hunter2secret')",
                format!("settings.set('api_key', '{MASK}')"),
            ),
            (
                "req.setHeader(\"x-api-key\", \"hunter2secret\")",
                format!("req.setHeader(\"x-api-key\", \"{MASK}\")"),
            ),
            (
                "db.changeUserPassword(\"alice\", \"hunter2secret\")",
                format!("db.changeUserPassword(\"alice\", \"{MASK}\")"),
            ),
            (
                "curl_setopt($ch, CURLOPT_USERPWD, \"alice:hunter2secret\")",
                format!("curl_setopt($ch, CURLOPT_USERPWD, \"alice:{MASK}\")"),
            ),
            (
                "curl_setopt($ch, CURLOPT_PASSWORD, \"hunter2secret\")",
                format!("curl_setopt($ch, CURLOPT_PASSWORD, \"{MASK}\")"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            "config.set(\"theme\", \"dark\")",
            "headers.set(\"Content-Type\", \"text/html\")",
            "cache.set(\"username\", \"alice\")",
            "os.environ[\"HOME\"] = \"/home/alice\"",
            "labels[\"token\"] = \"Token\"",
            "System.getenv(\"PASSWORD\")",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn labelled_identifiers_pgpass_and_vault_mask() {
        for (text, expected) in [
            (
                "passport number: X12345678",
                format!("passport number: {MASK}"),
            ),
            ("Passport No: X12345678", format!("Passport No: {MASK}")),
            (
                "passport_number=X12345678",
                format!("passport_number={MASK}"),
            ),
            (
                "date of birth: 1990-01-15",
                format!("date of birth: {MASK}"),
            ),
            ("dob: 15/01/1990", format!("dob: {MASK}")),
            ("ssn: 123456789", format!("ssn: {MASK}")),
            ("SSN 123 45 6789", format!("SSN {MASK}")),
            ("tax id: 12-3456789", format!("tax id: {MASK}")),
            ("ein: 12-3456789", format!("ein: {MASK}")),
            (
                "routing number: 021000021",
                format!("routing number: {MASK}"),
            ),
            (
                "account number: 123456789012",
                format!("account number: {MASK}"),
            ),
            (
                "bank account: 123456789012",
                format!("bank account: {MASK}"),
            ),
            ("sort code: 12-34-56", format!("sort code: {MASK}")),
            (
                "driver license: D12345678",
                format!("driver license: {MASK}"),
            ),
            ("aadhaar: 1234 5678 9012", format!("aadhaar: {MASK}")),
            (
                "session id: abcdefgh12345678",
                format!("session id: {MASK}"),
            ),
            // .pgpass and Ansible Vault payloads.
            (
                "db.example.com:5432:app:alice:hunter2secret",
                format!("db.example.com:5432:app:alice:{MASK}"),
            ),
            (
                "localhost:5432:*:alice:hunter2secret",
                format!("localhost:5432:*:alice:{MASK}"),
            ),
            ("*:*:*:*:hunter2secret", format!("*:*:*:*:{MASK}")),
            (
                "$ANSIBLE_VAULT;1.1;AES256\n6138646238643966343138653437666264376639\n6138646238643966343138653437666264376639",
                format!("$ANSIBLE_VAULT;1.1;AES256\n{MASK}\n{MASK}"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            "account number is required",
            "passport number of pages: 32",
            "date of birth is unknown",
            "session id: required",
            "routing number is on the cheque",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn prose_and_command_leftovers_mask() {
        for (text, expected) in [
            // Prose claims under the short names and
            // command-led leftovers.
            ("pwd is hunter2secret", format!("pwd is {MASK}")),
            ("passwd is hunter2secret", format!("passwd is {MASK}")),
            ("token is abcdefgh12345678", format!("token is {MASK}")),
            ("api key is abcdefgh12345678", format!("api key is {MASK}")),
            (
                "secret key is abcdefgh12345678",
                format!("secret key is {MASK}"),
            ),
            ("pin is 1234", format!("pin is {MASK}")),
            (
                "ssh-keygen -t ed25519 -P hunter2secret -f id_key",
                format!("ssh-keygen -t ed25519 -P {MASK} -f id_key"),
            ),
            (
                "ssh-keygen -p -P hunter2secret -N newpass99 -f id_key",
                format!("ssh-keygen -p -P {MASK} -N {MASK} -f id_key"),
            ),
            (
                "certutil -p hunter2secret -importpfx cert.pfx",
                format!("certutil -p {MASK} -importpfx cert.pfx"),
            ),
            (
                "signtool sign /f cert.pfx /p hunter2secret app.exe",
                format!("signtool sign /f cert.pfx /p {MASK} app.exe"),
            ),
            (
                "ktpass /princ alice@EXAMPLE /pass hunter2secret /out alice.keytab",
                format!("ktpass /princ alice@EXAMPLE /pass {MASK} /out alice.keytab"),
            ),
            ("bw unlock hunter2secret", format!("bw unlock {MASK}")),
            (
                "net use \\\\server\\share /user:alice hunter2secret",
                format!("net use \\\\server\\share /user:alice {MASK}"),
            ),
            (
                "ConvertTo-SecureString -String hunter2secret -AsPlainText",
                format!("ConvertTo-SecureString -String {MASK} -AsPlainText"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            "the password is required",
            "pwd is the current directory",
            "token is required for this call",
            "pin is required",
            "certutil -ping server",
            "certutil -policy -dump",
            "ssh-keygen -t ed25519 -f id_key",
            "bw unlock --passwordenv BW_PASSWORD",
            "net use \\\\server\\share /user:alice",
            "error:1234:module:user:failed to connect",
            "12:30:45:alice:logged in",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn operator_heredoc_proto_and_lisp_assignments_mask() {
        for (text, expected) in [
            // Compound assignments and comparisons
            // against a literal.
            (
                "password ||= \"hunter2secret\"",
                format!("password ||= \"{MASK}\""),
            ),
            (
                "password ??= \"hunter2secret\"",
                format!("password ??= \"{MASK}\""),
            ),
            (
                "password .= \"hunter2secret\"",
                format!("password .= \"{MASK}\""),
            ),
            (
                "password <- \"hunter2secret\"",
                format!("password <- \"{MASK}\""),
            ),
            (
                "password <<- \"hunter2secret\"",
                format!("password <<- \"{MASK}\""),
            ),
            (
                "password ~= \"hunter2secret\"",
                format!("password ~= \"{MASK}\""),
            ),
            (
                "password //= \"hunter2secret\"",
                format!("password //= \"{MASK}\""),
            ),
            (
                "password <<= \"hunter2secret\"",
                format!("password <<= \"{MASK}\""),
            ),
            (
                "password |= \"hunter2secret\"",
                format!("password |= \"{MASK}\""),
            ),
            (
                "password -= \"hunter2secret\"",
                format!("password -= \"{MASK}\""),
            ),
            (
                "if password == \"hunter2secret\" {}",
                format!("if password == \"{MASK}\" {{}}"),
            ),
            (
                "password === 'hunter2secret'",
                format!("password === '{MASK}'"),
            ),
            (
                "password != \"hunter2secret\"",
                format!("password != \"{MASK}\""),
            ),
            (
                "password.equals(\"hunter2secret\")",
                format!("password.equals(\"{MASK}\")"),
            ),
            (
                "strcmp(password, \"hunter2secret\")",
                format!("strcmp(password, \"{MASK}\")"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
    }

    #[test]
    fn heredoc_proto_lisp_and_split_name_assignments_mask() {
        for (text, expected) in [
            // Heredoc bodies, protobuf wrappers, Lisp
            // earmuff names, split quoted names.
            (
                "password = <<~EOS\nhunter2secret\nEOS",
                format!("password = <<~EOS\n{MASK}\nEOS"),
            ),
            (
                "password = <<'EOF'\nhunter2secret\nEOF",
                format!("password = <<'EOF'\n{MASK}\nEOF"),
            ),
            (
                "password = <<<EOT\nhunter2secret\nEOT;",
                format!("password = <<<EOT\n{MASK}\nEOT;"),
            ),
            (
                "password { value: \"hunter2secret\" }",
                format!("password {{ value: \"{MASK}\" }}"),
            ),
            (
                "secret { string_value: \"hunter2secret\" }",
                format!("secret {{ string_value: \"{MASK}\" }}"),
            ),
            (
                "(defparameter *password* \"hunter2secret\")",
                format!("(defparameter *password* \"{MASK}\")"),
            ),
            (
                "(defvar *api-key* \"hunter2secret\")",
                format!("(defvar *api-key* \"{MASK}\")"),
            ),
            (
                "(defconstant +password+ \"hunter2secret\")",
                format!("(defconstant +password+ \"{MASK}\")"),
            ),
            (
                "\"pass\" + \"word\" = \"hunter2secret\"",
                format!("\"pass\" + \"word\" = \"{MASK}\""),
            ),
            (
                "['api' + '_key']: 'hunter2secret'",
                format!("['api' + '_key']: '{MASK}'"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            "password == confirmation",
            "password >= 12",
            "password == \"\"",
            "password == null",
            "fn token() -> String",
            "token <- channel",
            "label = \"pass\" + \"word\"",
            ".password { color: crimson }",
            "strcmp(\"alice\", \"bob\")",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn credential_calls_mask_the_secret_argument() {
        for (text, expected) in [
            // Single-argument setters, hash/verify
            // helpers.
            (
                "user.setPassword(\"hunter2secret\")",
                format!("user.setPassword(\"{MASK}\")"),
            ),
            (
                "set_password('hunter2secret')",
                format!("set_password('{MASK}')"),
            ),
            (
                "changePassword(\"hunter2secret\")",
                format!("changePassword(\"{MASK}\")"),
            ),
            (
                "hashPassword(\"hunter2secret\")",
                format!("hashPassword(\"{MASK}\")"),
            ),
            (
                "password_hash('hunter2secret', PASSWORD_DEFAULT)",
                format!("password_hash('{MASK}', PASSWORD_DEFAULT)"),
            ),
            (
                "verifyPassword(\"hunter2secret\", hash)",
                format!("verifyPassword(\"{MASK}\", hash)"),
            ),
            (
                "bcrypt.hashpw(b\"hunter2secret\", salt)",
                format!("bcrypt.hashpw(b\"{MASK}\", salt)"),
            ),
            (
                "argon2.hash(\"hunter2secret\")",
                format!("argon2.hash(\"{MASK}\")"),
            ),
            (
                "hashlib.pbkdf2_hmac('sha256', b'hunter2secret', salt, 100000)",
                format!("hashlib.pbkdf2_hmac('sha256', b'{MASK}', salt, 100000)"),
            ),
            (
                "passwordEncoder.matches(\"hunter2secret\", hash)",
                format!("passwordEncoder.matches(\"{MASK}\", hash)"),
            ),
            // Login/auth pairs and credential
            // constructors: the username stays.
            (
                "login(\"alice\", \"hunter2secret\")",
                format!("login(\"alice\", \"{MASK}\")"),
            ),
            (
                "db.auth(\"alice\", \"hunter2secret\")",
                format!("db.auth(\"alice\", \"{MASK}\")"),
            ),
            (
                "basic_auth(\"alice\", \"hunter2secret\")",
                format!("basic_auth(\"alice\", \"{MASK}\")"),
            ),
            (
                "new NetworkCredential(\"alice\", \"hunter2secret\")",
                format!("new NetworkCredential(\"alice\", \"{MASK}\")"),
            ),
            (
                "new PasswordAuthentication(\"alice\", \"hunter2secret\".toCharArray())",
                format!("new PasswordAuthentication(\"alice\", \"{MASK}\".toCharArray())"),
            ),
            (
                "CredentialsProvider.create(\"alice\", \"hunter2secret\")",
                format!("CredentialsProvider.create(\"alice\", \"{MASK}\")"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            "setPasswordField(\"password\")",
            "login(\"alice\")",
            "login(url)",
            "authenticate(token)",
            "hash(\"hunter2secret\")",
            "getPassword()",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn command_positional_credentials_mask() {
        for (text, expected) in [
            (
                "mkpasswd -m sha-512 -S saltsalt hunter2secret",
                format!("mkpasswd -m sha-512 -S saltsalt {MASK}"),
            ),
            (
                "rabbitmqctl add_user alice hunter2secret",
                format!("rabbitmqctl add_user alice {MASK}"),
            ),
            (
                "rabbitmqctl change_password alice hunter2secret",
                format!("rabbitmqctl change_password alice {MASK}"),
            ),
            (
                "samba-tool user create alice hunter2secret",
                format!("samba-tool user create alice {MASK}"),
            ),
            (
                "net rpc password alice hunter2secret -U admin",
                format!("net rpc password alice {MASK} -U admin"),
            ),
            (
                "etcdctl user add alice:hunter2secret",
                format!("etcdctl user add alice:{MASK}"),
            ),
            (
                "redis-cli ACL SETUSER alice on >hunter2secret ~* &* +@all",
                format!("redis-cli ACL SETUSER alice on >{MASK} ~* &* +@all"),
            ),
            (
                "unzip -P hunter2secret archive.zip",
                format!("unzip -P {MASK} archive.zip"),
            ),
            (
                "openssl enc -aes-256-cbc -k hunter2secret -in file",
                format!("openssl enc -aes-256-cbc -k {MASK} -in file"),
            ),
            (
                "puttygen key.ppk -P hunter2secret",
                format!("puttygen key.ppk -P {MASK}"),
            ),
            (
                "doctl auth init -t hunter2secret",
                format!("doctl auth init -t {MASK}"),
            ),
            (
                "rclone obscure hunter2secret",
                format!("rclone obscure {MASK}"),
            ),
            ("AUTH alice hunter2secret", format!("AUTH alice {MASK}")),
            ("AUTH hunter2secret", format!("AUTH {MASK}")),
            (
                "auth-user-pass alice hunter2secret",
                format!("auth-user-pass alice {MASK}"),
            ),
            (
                "credentials alice hunter2secret",
                format!("credentials alice {MASK}"),
            ),
            (
                "user alice pass hunter2secret",
                format!("user alice pass {MASK}"),
            ),
            (
                "echo -n hunter2secret | cryptsetup luksOpen /dev/sda vault -",
                format!("echo -n {MASK} | cryptsetup luksOpen /dev/sda vault -"),
            ),
            (
                "printf hunter2secret | kubectl create secret generic x --from-file=password=/dev/stdin",
                format!(
                    "printf {MASK} | kubectl create secret generic x --from-file=password=/dev/stdin"
                ),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            "7z a -p archive.7z file.txt",
            "mkpasswd --help",
            "openssl enc -kfile /root/key.txt -in file",
            "auth required",
            "AUTH failed for user alice",
            "login alice failed",
            "rabbitmqctl list_users",
            "etcdctl user list",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn labelled_card_and_national_identifiers_mask() {
        for (text, expected) in [
            ("cvv: 737", format!("cvv: {MASK}")),
            ("cvc: 7373", format!("cvc: {MASK}")),
            ("card cvv is 737", format!("card cvv is {MASK}")),
            ("security code: 737", format!("security code: {MASK}")),
            (
                "card verification value: 737",
                format!("card verification value: {MASK}"),
            ),
            (
                "national insurance number: QQ123456C",
                format!("national insurance number: {MASK}"),
            ),
            ("nino: QQ 12 34 56 C", format!("nino: {MASK}")),
            ("ni number: QQ123456C", format!("ni number: {MASK}")),
            (
                "social insurance number: 046 454 286",
                format!("social insurance number: {MASK}"),
            ),
            ("sin: 046454286", format!("sin: {MASK}")),
            (
                "mother's maiden name: Kowalski",
                format!("mother's maiden name: {MASK}"),
            ),
            (
                "security answer: Kowalski",
                format!("security answer: {MASK}"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            "cvv field is required",
            "security code is required",
            "cvv: 123456",
            "nino: not issued yet",
            "sin: 123456789",
            "maiden name: required",
            "answer: Kowalski",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn provider_command_and_define_forms_mask() {
        for (text, expected) in [
            (
                "key phx_1234567890abcdefghijklmnopqrstuv here",
                format!("key {MASK} here"),
            ),
            (
                "key xkeysib-1234567890abcdefghijklmnopqrstuv here",
                format!("key {MASK} here"),
            ),
            (
                "key sb_secret_abcdefghijklmnopqrstuvwxyz0123456789 here",
                format!("key {MASK} here"),
            ),
            (
                concat!("key pul-", "abcdef0123456789abcdef0123456789abcdef01 here"),
                format!("key {MASK} here"),
            ),
            (
                "key sqa_abcdef0123456789abcdef0123456789abcdef01 here",
                format!("key {MASK} here"),
            ),
            (
                "key ck_abcdefghijklmnopqrstuvwxyz0123456789abcd here",
                format!("key {MASK} here"),
            ),
            (
                "key cs_abcdefghijklmnopqrstuvwxyz0123456789abcd here",
                format!("key {MASK} here"),
            ),
            (
                "key sec-c-12345678-1234-1234-1234-123456789012 here",
                format!("key {MASK} here"),
            ),
            (
                "key sk_abcdefghijklmnopqrstuvwxyz0123456789 here",
                format!("key {MASK} here"),
            ),
            (
                "key access_token$production$16chars16chars16$abcdef0123456789abcdef0123456789 here",
                format!("key {MASK} here"),
            ),
            (
                "token abcdefghijklmnop.atlasv1.abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 here",
                format!("token {MASK} here"),
            ),
            (
                "wpa_passphrase mynet hunter2secret",
                format!("wpa_passphrase mynet {MASK}"),
            ),
            (
                "wpa_passphrase \"my net\" \"hunter2secret\"",
                format!("wpa_passphrase \"my net\" \"{MASK}\""),
            ),
            (
                "networksetup -setairportnetwork en0 mynet hunter2secret",
                format!("networksetup -setairportnetwork en0 mynet {MASK}"),
            ),
            (
                "schtasks /create /tn job /tr app.exe /ru bob /rp hunter2secret",
                format!("schtasks /create /tn job /tr app.exe /ru bob /rp {MASK}"),
            ),
            (
                "schtasks /create /tn job /tr app.exe /rp:hunter2secret",
                format!("schtasks /create /tn job /tr app.exe /rp:{MASK}"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
    }

    #[test]
    fn define_and_command_forms_mask() {
        for (text, expected) in [
            (
                "define('DB_PASSWORD', 'hunter2secret');",
                format!("define('DB_PASSWORD', '{MASK}');"),
            ),
            (
                "define('AUTH_KEY', 'put your unique phrase here');",
                format!("define('AUTH_KEY', '{MASK}');"),
            ),
            (
                "define('NONCE_SALT', 'abcdefghijklmnopqrstuvwxyz0123456789');",
                format!("define('NONCE_SALT', '{MASK}');"),
            ),
            (
                "define('API_TOKEN', 'hunter' . '2secret');",
                format!("define('API_TOKEN', '{MASK}' . '{MASK}');"),
            ),
            (
                "#define API_TOKEN hunter2secret",
                format!("#define API_TOKEN {MASK}"),
            ),
            (
                "#define API_TOKEN \"hunter2secret\"",
                format!("#define API_TOKEN \"{MASK}\""),
            ),
            (
                "security import cert.p12 -P hunter2secret",
                format!("security import cert.p12 -P {MASK}"),
            ),
            (
                "az keyvault secret set --vault-name kv --name app --value hunter2secret",
                format!("az keyvault secret set --vault-name kv --name app --value {MASK}"),
            ),
            (
                "gh secret set TOKEN --body hunter2secret",
                format!("gh secret set TOKEN --body {MASK}"),
            ),
            (
                "xfreerdp /v:host /u:bob /p:hunter2secret",
                format!("xfreerdp /v:host /u:bob /p:{MASK}"),
            ),
            (
                "rdesktop -u bob -p hunter2secret host",
                format!("rdesktop -u bob -p {MASK} host"),
            ),
            (
                "evil-winrm -i host -u bob -p hunter2secret",
                format!("evil-winrm -i host -u bob -p {MASK}"),
            ),
            (
                "impacket-psexec bob:hunter2secret@host",
                format!("impacket-psexec bob:{MASK}@host"),
            ),
            (
                "ENV API_TOKEN hunter2secret",
                format!("ENV API_TOKEN {MASK}"),
            ),
            (
                "setx API_TOKEN hunter2secret /M",
                format!("setx API_TOKEN {MASK} /M"),
            ),
            (
                "launchctl setenv API_TOKEN hunter2secret",
                format!("launchctl setenv API_TOKEN {MASK}"),
            ),
            ("PASS hunter2secret", format!("PASS {MASK}")),
            (
                "/msg NickServ IDENTIFY hunter2secret",
                format!("/msg NickServ IDENTIFY {MASK}"),
            ),
            (
                "PRIVMSG NickServ :IDENTIFY hunter2secret",
                format!("PRIVMSG NickServ :IDENTIFY {MASK}"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
    }

    #[test]
    fn public_spellings_and_bare_commands_stay() {
        for text in [
            // Public spellings stay readable.
            "key phc_1234567890abcdefghijklmnopqrstuv here",
            "key sb_publishable_abcdefghijklmnopqrstuvwxyz0123456789 here",
            "key sub-c-12345678-1234-1234-1234-123456789012 here",
            "wpa_passphrase mynet",
            "networksetup -setairportnetwork en0 mynet",
            "schtasks /query /tn job",
            "define('APP_NAME', 'myapp');",
            "define('DB_HOST', 'db.example.com');",
            "define('WP_DEBUG', true);",
            "define('DB_PASSWORD', getenv('DB_PASSWORD'));",
            "#define BUFFER_SIZE 4096",
            "#define MAX(a, b) ((a) > (b) ? (a) : (b))",
            "security import cert.p12 -k login.keychain",
            "az keyvault secret show --name app --vault-name kv",
            "gh secret set TOKEN",
            "gh variable set TOKEN --body hunter2secret",
            "ENV PATH /usr/bin:/bin",
            "setx PATH C:\\tools",
            "launchctl getenv API_TOKEN",
            "pass the salt please",
            "IDENTIFY hunter2secret",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn char_array_passphrase_and_hash_forms_mask() {
        for (text, expected) in [
            (
                "char[] password = {'h','u','n','t','e','r','2'};",
                format!("char[] password = {{{MASK}}};"),
            ),
            (
                "password = new char[] {'h','u','n','t','e','r','2'};",
                format!("password = new char[] {{{MASK}}};"),
            ),
            (
                "byte[] password = {104, 117, 110, 116, 101, 114, 50};",
                format!("byte[] password = {{{MASK}}};"),
            ),
            (
                "password = ['h','u','n','t','e','r','2']",
                format!("password = [{MASK}]"),
            ),
            (
                "password := []byte{'h','u','n','t','e','r','2'}",
                format!("password := []byte{{{MASK}}}"),
            ),
            (
                "password = []byte(\"hunter2secret\")",
                format!("password = []byte(\"{MASK}\")"),
            ),
            (
                "password = vec!['h','u','n','t','e','r','2']",
                format!("password = vec![{MASK}]"),
            ),
            (
                "password = charArrayOf('h','u','n','t','e','r','2')",
                format!("password = charArrayOf({MASK})"),
            ),
            (
                "password = ('h','u','n','t','e','r','2')",
                format!("password = ({MASK})"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
    }

    #[test]
    fn passphrase_and_hash_forms_mask() {
        for (text, expected) in [
            (
                "passphrase: correct horse battery staple",
                format!("passphrase: {MASK}"),
            ),
            (
                "passphrase = correct horse battery staple",
                format!("passphrase = {MASK}"),
            ),
            (
                "passphrase: correcthorse123 done",
                format!("passphrase: {MASK} done"),
            ),
            ("dbpass=hunter2secret", format!("dbpass={MASK}")),
            ("userpass: hunter2secret", format!("userpass: {MASK}")),
            ("loginpass=hunter2secret", format!("loginpass={MASK}")),
            // A base64 value's `=` padding is not a
            // type annotation.
            ("password: Abcdef123456=", format!("password: {MASK}")),
            (
                "token: HIgo9xNzJMWLKASShiTqIybxZ0U3wGLiUeJ1PKf8ykw=",
                format!("token: {MASK}"),
            ),
            (
                "hash pbkdf2:sha256:600000$saltstring$stuvwxyz0123456789abcdef end",
                format!("hash {MASK} end"),
            ),
            (
                "hash pbkdf2_sha256$600000$saltstring$stuvwxyz0123456789abcdef end",
                format!("hash {MASK} end"),
            ),
            (
                "hash scrypt:32768:8:1$saltstring$stuvwxyz0123456789abcdef end",
                format!("hash {MASK} end"),
            ),
            (
                "hash md5$saltstring$5f4dcc3b5aa765d61d8327deb882cf99 end",
                format!("hash {MASK} end"),
            ),
            (
                "hash sha1$saltstring$356a192b7913b04c54574d18c28d46e6395428ab end",
                format!("hash {MASK} end"),
            ),
            (
                "bob:1000:aad3b435b51404eeaad3b435b51404ee:31d6cfe0d16ae931b73c59d7e0c089c0:::",
                format!("bob:1000:{MASK}:::"),
            ),
            (
                "ntlm: 31d6cfe0d16ae931b73c59d7e0c089c0",
                format!("ntlm: {MASK}"),
            ),
            (
                "hash $krb5tgs$23$*bob$EXAMPLE.COM$service*$abcdef0123456789abcdef0123456789$abcdef0123456789 end",
                format!("hash {MASK} end"),
            ),
            ("door code: 1234", format!("door code: {MASK}")),
            ("alarm code: 123456", format!("alarm code: {MASK}")),
            (
                "safe combination: 12-34-56",
                format!("safe combination: {MASK}"),
            ),
            ("puk code: 12345678", format!("puk code: {MASK}")),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            "username = ['b','o','b','x']",
            "chars = ['h','u','n','t','e','r','2']",
            "compass: north-northwest",
            "bypass = true",
            "passenger = alice",
            "pbkdf2 is slow by design",
            "md5$5 sale today",
            "door code is required",
            "token: String = \"abcdefgh1234\" done",
        ] {
            // The typed declaration masks its value
            // but keeps the type; handled below.
            if text.starts_with("token: String") {
                assert_eq!(
                    mask_sensitive_text(text),
                    format!("token: String = \"{MASK}\" done"),
                    "{text}"
                );
            } else {
                assert_eq!(mask_sensitive_text(text), text, "{text}");
            }
        }
    }

    #[test]
    fn plist_tuple_sql_digest_and_labelled_forms_mask() {
        for (text, expected) in [
            // A plist dict names the secret in its
            // `<key>` element and carries it in the
            // sibling value element; the key name is
            // not the secret and stays readable.
            (
                "<key>Password</key><string>hunter2secret</string>",
                format!("<key>Password</key><string>{MASK}</string>"),
            ),
            (
                "<key>api_token</key>\n<string>abcdefgh1234</string>",
                format!("<key>api_token</key>\n<string>{MASK}</string>"),
            ),
            (
                "<key>Password</key><data>aHVudGVyMnNlY3JldA==</data>",
                format!("<key>Password</key><data>{MASK}</data>"),
            ),
            (
                "<key>Password</key><integer>123456</integer>",
                format!("<key>Password</key><integer>{MASK}</integer>"),
            ),
            // Erlang/Elixir tuple pairs name the
            // secret as the first element; no
            // separator claims the second.
            (
                "{password, \"hunter2secret\"}.",
                format!("{{password, \"{MASK}\"}}."),
            ),
            (
                "{:password, \"hunter2secret\"}",
                format!("{{:password, \"{MASK}\"}}"),
            ),
            (
                "{\"password\", \"hunter2secret\"}",
                format!("{{\"password\", \"{MASK}\"}}"),
            ),
            (
                "{api_token, <<\"abcdefgh1234\">>}.",
                format!("{{api_token, <<\"{MASK}\">>}}."),
            ),
            (
                "[{password, hunter2secret}]",
                format!("[{{password, {MASK}}}]"),
            ),
            // MySQL's account form puts the account
            // between the name and its `=`.
            (
                "SET PASSWORD FOR 'bob'@'%' = 'hunter2secret';",
                format!("SET PASSWORD FOR 'bob'@'%' = '{MASK}';"),
            ),
            (
                "SET PASSWORD FOR bob@host = hunter2secret;",
                format!("SET PASSWORD FOR bob@host = {MASK};"),
            ),
            (
                "SET PASSWORD FOR bob = PASSWORD('hunter2secret');",
                format!("SET PASSWORD FOR bob = PASSWORD('{MASK}');"),
            ),
            // A bare Digest challenge/response line
            // carries the same parameters as the
            // Authorization header spelling.
            (
                "Digest username=\"bob\", response=\"0123456789abcdef0123456789abcdef\"",
                format!("Digest username=\"{MASK}\", response=\"{MASK}\""),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
    }

    #[test]
    fn labelled_and_pgpass_forms_mask() {
        for (text, expected) in [
            // Short/component names: the dotted
            // session cookie, `pw`, and the SNMP
            // community assignment spellings.
            (
                "connect.sid=s%3Aabcdefgh12345678.signaturepart",
                format!("connect.sid={MASK}"),
            ),
            ("pw: hunter2secret", format!("pw: {MASK}")),
            ("pw = hunter2secret", format!("pw = {MASK}")),
            (
                "community = \"hunter2secret\"",
                format!("community = \"{MASK}\""),
            ),
            (
                "snmp_community = \"hunter2secret\"",
                format!("snmp_community = \"{MASK}\""),
            ),
            (
                "community_string: hunter2secret",
                format!("community_string: {MASK}"),
            ),
            ("secret code: 123456", format!("secret code: {MASK}")),
            ("secret code is 123456", format!("secret code is {MASK}")),
            (
                "credentials \"bob:hunter2secret\"",
                format!("credentials \"bob:{MASK}\""),
            ),
            // `.pgpass` hosts are bare hostnames and
            // socket directories too, not only
            // dotted names.
            (
                "dbhost:5432:app:bob:hunter2secret",
                format!("dbhost:5432:app:bob:{MASK}"),
            ),
            (
                "/var/run/postgresql:5432:app:bob:hunter2secret",
                format!("/var/run/postgresql:5432:app:bob:{MASK}"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            "<key>Username</key><string>bob</string>",
            "<key>theme</key><string>dark</string>",
            "{username, \"bob\"}",
            "{host, \"db.example.com\"}",
            "{password, true}",
            "response=\"ok\" done",
            "digest of the file is ready",
            "consider=abcdefgh12345678",
            "power=abcdefgh12345678",
            "community guidelines = \"be kind\"",
            "secret code is required",
            "a:b:c:d:e",
            "12:30:45:678:90",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn sentinel_pulumi_ssm_and_cracker_forms_mask() {
        for (text, expected) in [
            // Sentinel's `auth-pass` names the master
            // first: masking the token after the keyword
            // hid the master name and left the password
            // showing. `sentinel-pass` takes no master.
            (
                "sentinel auth-pass mymaster hunter2secret",
                format!("sentinel auth-pass mymaster {MASK}"),
            ),
            (
                "sentinel auth-pass mymaster \"hunter2secret\"",
                format!("sentinel auth-pass mymaster \"{MASK}\""),
            ),
            (
                "sentinel sentinel-pass hunter2secret",
                format!("sentinel sentinel-pass {MASK}"),
            ),
            // Pulumi's `--secret` is a boolean flag, not
            // the value: the name/value positionals after
            // it carry the secret, as does a secret-named
            // key without the flag.
            (
                "pulumi config set dbPassword hunter2secret --secret",
                format!("pulumi config set dbPassword {MASK} --secret"),
            ),
            (
                "pulumi config set dbPassword hunter2secret",
                format!("pulumi config set dbPassword {MASK}"),
            ),
            (
                "pulumi config set --stack prod --secret dbPassword hunter2secret",
                format!("pulumi config set --stack prod --secret {MASK} {MASK}"),
            ),
            // SSM `put-parameter` only carries a secret
            // under `SecureString` or a secret-named
            // parameter; `--value` alone is ordinary.
            (
                "aws ssm put-parameter --name /db/password --value hunter2secret --type SecureString",
                format!(
                    "aws ssm put-parameter --name /db/password --value {MASK} --type SecureString"
                ),
            ),
            (
                "aws ssm put-parameter --name=/db/password --value=hunter2secret --type=SecureString",
                format!(
                    "aws ssm put-parameter --name=/db/password --value={MASK} --type=SecureString"
                ),
            ),
            (
                "aws ssm put-parameter --type SecureString --value hunter2secret --name /app/config",
                format!(
                    "aws ssm put-parameter --type SecureString --value {MASK} --name /app/config"
                ),
            ),
            // Cracker flags: hydra/medusa `-p` and
            // ncrack `-P` are the password; the other
            // case is a password file and stays.
            (
                "hydra -l bob -p hunter2secret ssh://10.0.0.5",
                format!("hydra -l bob -p {MASK} ssh://10.0.0.5"),
            ),
            (
                "hydra -l bob -phunter2secret ssh://10.0.0.5",
                format!("hydra -l bob -p{MASK} ssh://10.0.0.5"),
            ),
            (
                "medusa -h 10.0.0.5 -u bob -p hunter2secret -M ssh",
                format!("medusa -h 10.0.0.5 -u bob -p {MASK} -M ssh"),
            ),
            (
                "ncrack -u bob -P hunter2secret 10.0.0.5:22",
                format!("ncrack -u bob -P {MASK} 10.0.0.5:22"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            "sentinel auth-user mymaster bob",
            "sentinel monitor mymaster 127.0.0.1 6379 2",
            "pulumi config set region us-east-1",
            "pulumi config set --stack prod region us-east-1",
            "aws ssm put-parameter --name /app/region --value us-east-1 --type String",
            "aws ssm get-parameter --name /db/password",
            "hydra -L users.txt -P passwords.txt ssh://10.0.0.5",
            "medusa -H hosts.txt -U users.txt -P passwords.txt -M ssh",
            "ncrack --passwords passwords.txt 10.0.0.5:22",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn key_prefix_boundary_sshpass_and_cred_forms_mask() {
        for (text, expected) in [
            // A key prefix still masks at a boundary:
            // after a quote, `=`, `:`, or `_`.
            ("key=sk-abcdefgh12345678", format!("key={MASK}")),
            ("x_sk-abcdefgh12345678", format!("x_{MASK}")),
            // Compound `…pass` names under account
            // prefixes, like `dbpass=` already did.
            ("SSHPASS=hunter2secret", format!("SSHPASS={MASK}")),
            ("SFTPPASS=hunter2secret", format!("SFTPPASS={MASK}")),
            ("VNCPASS=hunter2secret", format!("VNCPASS={MASK}")),
            // `cred:` names the same secret as `creds:`.
            ("cred: hunter2secret123", format!("cred: {MASK}")),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            // Ordinary words ending in `sk-` are not
            // `sk-` keys: the prefix needs a boundary,
            // so `risk-management` and ansible's
            // `--ask-vault-pass` stay readable.
            "risk-management plan",
            "disk-usage-report.txt",
            "the task-force-alpha branch",
            "flask-application-server",
            "ansible-playbook site.yml --ask-vault-pass",
            "ansible-playbook site.yml --ask-become-pass",
            "COMPASS=northwest",
            "credibility: high",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn admin_command_and_config_forms_mask() {
        for (text, expected) in [
            // Command-scoped `-p`/`-P`: Sysinternals
            // psexec, ipmitool's BMC password and KG
            // key, OpenShift and Concourse logins.
            (
                "psexec \\\\host -u bob -p hunter2secret cmd",
                format!("psexec \\\\host -u bob -p {MASK} cmd"),
            ),
            (
                "ipmitool -I lanplus -H host -U admin -P hunter2secret power status",
                format!("ipmitool -I lanplus -H host -U admin -P {MASK} power status"),
            ),
            (
                "ipmitool -H host -U admin -Phunter2secret power status",
                format!("ipmitool -H host -U admin -P{MASK} power status"),
            ),
            (
                "oc login -u bob -p hunter2secret https://api.example.com",
                format!("oc login -u bob -p {MASK} https://api.example.com"),
            ),
            (
                "fly -t main login -u bob -p hunter2secret",
                format!("fly -t main login -u bob -p {MASK}"),
            ),
            // Jenkins CLI basic-auth pair; the `@file`
            // spelling stays below.
            (
                "jenkins-cli -s https://ci.example.com -auth bob:hunter2secret list-jobs",
                format!("jenkins-cli -s https://ci.example.com -auth bob:{MASK} list-jobs"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
    }

    #[test]
    fn admin_positional_and_config_forms_mask() {
        for (text, expected) in [
            // Positional admin passwords/tokens.
            (
                "neo4j-admin dbms set-initial-password hunter2secret",
                format!("neo4j-admin dbms set-initial-password {MASK}"),
            ),
            (
                "grafana-cli admin reset-admin-password hunter2secret",
                format!("grafana-cli admin reset-admin-password {MASK}"),
            ),
            (
                "drush user:password bob hunter2secret",
                format!("drush user:password bob {MASK}"),
            ),
            (
                "cloudflared tunnel token hunter2secretvalue",
                format!("cloudflared tunnel token {MASK}"),
            ),
            (
                "cloudflared service install hunter2secretvalue",
                format!("cloudflared service install {MASK}"),
            ),
            (
                "ngrok config add-authtoken hunter2secretvalue",
                format!("ngrok config add-authtoken {MASK}"),
            ),
            (
                "ngrok authtoken hunter2secretvalue",
                format!("ngrok authtoken {MASK}"),
            ),
            // radtest: password and shared secret are
            // the second and fifth positionals.
            (
                "radtest bob hunter2secret localhost 0 sharedsecret99",
                format!("radtest bob {MASK} localhost 0 {MASK}"),
            ),
            // snmpd.conf communities and torrc control
            // passwords, plain and hashed.
            ("rocommunity hunter2secret", format!("rocommunity {MASK}")),
            (
                "rwcommunity hunter2secret 10.0.0.0/8",
                format!("rwcommunity {MASK} 10.0.0.0/8"),
            ),
            (
                "ControlPassword hunter2secret",
                format!("ControlPassword {MASK}"),
            ),
            (
                "HashedControlPassword 16:ABCDEF0123456789ABCDEF0123456789ABCDEF01",
                format!("HashedControlPassword {MASK}"),
            ),
            // Prose with a qualifier between the
            // keyword and `is`.
            (
                "the passphrase for the disk is hunter2secret today",
                format!("the passphrase for the disk is {MASK} today"),
            ),
            (
                "password for the wifi is hunter2secret today",
                format!("password for the wifi is {MASK} today"),
            ),
            (
                "token for the api is hunter2secretvalue today",
                format!("token for the api is {MASK} today"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            // Boolean stdin/prompt/ask flags name where
            // the secret comes from; the next argument
            // is not the secret.
            "docker login -u bob --password-stdin registry.example.com",
            "openconnect --passwd-on-stdin vpn.example.com",
            "ansible-playbook --ask-vault-pass site.yml",
            "tool --ask-password example.com",
            "tool --password-prompt example.com",
            // OpenVPN's file argument stays readable.
            "openvpn --auth-user-pass creds.txt --config client.ovpn",
            // A command namespace assigns nothing.
            "heroku auth:token",
            "run heroku auth:token to print it",
            // File/env spellings and other verbs' flags.
            "ipmitool -H host -U admin -f /etc/ipmi.pass power status",
            "jenkins-cli -auth @/home/bob/.jenkins-token list-jobs",
            "oc get pods -p wide",
            "fly auth login",
            "ngrok http 8080",
            "cloudflared tunnel run mytunnel",
            "drush upwd bob --password-from-env",
            // Prose qualifiers with plain values stay.
            "a passphrase for the key is required to unlock it",
            "the password for the account is expired now",
            "the token for the api is rotated weekly",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn storage_and_mail_admin_forms_mask() {
        for (text, expected) in [
            // doveadm/slappasswd/caddy flag passwords.
            (
                "doveadm pw -p hunter2secret -s SHA512-CRYPT",
                format!("doveadm pw -p {MASK} -s SHA512-CRYPT"),
            ),
            (
                "doveadm auth test bob hunter2secret",
                format!("doveadm auth test bob {MASK}"),
            ),
            (
                "slappasswd -s hunter2secret",
                format!("slappasswd -s {MASK}"),
            ),
            (
                "caddy hash-password --plaintext hunter2secret",
                format!("caddy hash-password --plaintext {MASK}"),
            ),
            (
                "caddy hash-password --plaintext=hunter2secret",
                format!("caddy hash-password --plaintext={MASK}"),
            ),
            // MinIO positional access/secret keys and
            // admin user password.
            (
                "mc alias set myminio https://s3.example.com AKIDEXAMPLE hunter2secret",
                format!("mc alias set myminio https://s3.example.com {MASK} {MASK}"),
            ),
            (
                "mc admin user add myminio bob hunter2secret",
                format!("mc admin user add myminio bob {MASK}"),
            ),
            // Db2 `using`, ZooKeeper addauth, and the
            // second `net rpc` password after `-U`.
            (
                "db2 connect to sample user bob using hunter2secret",
                format!("db2 connect to sample user bob using {MASK}"),
            ),
            (
                "zookeeper-shell host:2181 addauth digest bob:hunter2secret",
                format!("zookeeper-shell host:2181 addauth digest bob:{MASK}"),
            ),
            (
                "net rpc password bob hunter2secret -U admin%hunter2secret -S dc",
                format!("net rpc password bob {MASK} -U admin%{MASK} -S dc"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            "doveadm pw -s SHA512-CRYPT",
            "doveadm user bob",
            "slappasswd -T /etc/pass.txt -h {SSHA}",
            "caddy hash-password",
            "grpcurl -plaintext host:50051 list",
            "mc alias list",
            "mc admin user list myminio",
            "db2 connect to sample user bob",
            "addauth digest is a command",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn newer_provider_prefixes_and_locator_values() {
        // Distinctive provider prefixes mask at a
        // plausible body; the generic ones need a
        // full-length body.
        let body = "Zqx9Wobble42Zqx9Wobble42Zqx9Wobble42Zqx9";
        for prefix in [
            "csk-", "jina_", "rpa_", "cfat_", "cfut_", "ddp_", "xau_", "pa-", "ak-", "as-",
        ] {
            let text = format!("key {prefix}{body} here");
            assert_eq!(
                mask_sensitive_text(&text),
                format!("key {MASK} here"),
                "{text}"
            );
        }
        for text in [
            "pa-1234 is a part number here",
            "ak-47 is a rifle model name",
            "as-1234 flight number today",
            "the csk- prefix is documented here",
            // Locator values name where the secret
            // lives: a key/credentials file path, an
            // eval/cmd command, a keepass attribute.
            "kubectl create secret tls mytls --key=key.pem --cert=cert.pem",
            "mount.cifs //server/share /mnt -o credentials=/etc/smbcred",
            "keepassxc-cli show -a Password database.kdbx EntryName",
            "password_eval = \"gpg --decrypt ~/.mail.gpg\"",
            "tool --password-cmd gpg --decrypt ~/.pass.gpg",
            "tool --token-command vault read secret/app",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
        // The same names with a real value still mask.
        assert_eq!(
            mask_sensitive_text("--key=hunter2secretvalue"),
            format!("--key={MASK}")
        );
        assert_eq!(
            mask_sensitive_text("credentials = hunter2secretvalue"),
            format!("credentials = {MASK}")
        );
    }

    #[test]
    fn username_only_userinfo_opaque_forms_mask() {
        for (text, expected) in [
            // A username-only userinfo that is opaque
            // (digit-heavy, hex, or case-alternating)
            // is the credential itself, even under
            // the long-username floor.
            (
                "open https://abcdefgh12345678@example.com/x now",
                format!("open https://{MASK}@example.com/x now"),
            ),
            (
                "open https://AbCdEfGh12345678@example.com/x now",
                format!("open https://{MASK}@example.com/x now"),
            ),
            (
                "open https://abcdefgh123456@example.com/x now",
                format!("open https://{MASK}@example.com/x now"),
            ),
            (
                "open https://a1b2c3d4e5f6a7b8@example.com/x now",
                format!("open https://{MASK}@example.com/x now"),
            ),
            (
                "open https://deadbeefcafebabe@example.com/x now",
                format!("open https://{MASK}@example.com/x now"),
            ),
            (
                "open https://AbCdEfGhIjKlMnOp@example.com/x now",
                format!("open https://{MASK}@example.com/x now"),
            ),
            (
                "open https://abcdefgh_12345678@example.com/x now",
                format!("open https://{MASK}@example.com/x now"),
            ),
            (
                "redis://abcdefgh12345678@localhost:6379/0",
                format!("redis://{MASK}@localhost:6379/0"),
            ),
            // An empty password leaves the opaque
            // username as the whole credential, and
            // an opaque username beside a password
            // masks with it.
            (
                "open https://abcdefgh12345678:@example.com/x now",
                format!("open https://{MASK}:@example.com/x now"),
            ),
            (
                "open https://abcdefgh12345678:extra99@example.com/x now",
                format!("open https://{MASK}:{MASK}@example.com/x now"),
            ),
            // Percent-encoded email / user:password
            // userinfo is the same credential.
            (
                "open https://alice%40example.com@example.com/x now",
                format!("open https://{MASK}@example.com/x now"),
            ),
            (
                "open https://alice%3Ahunter2@example.com/x now",
                format!("open https://{MASK}@example.com/x now"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            // Word-shaped usernames stay readable,
            // separators, digits, and all.
            "open https://alice@example.com/x now",
            "open https://alice-smith-99@example.com/x now",
            "open https://alice.smith99@example.com/x now",
            "open https://alice_smith99@example.com/x now",
            "open https://user.name.longer99@example.com/x now",
            "open https://AlexanderSmith99@example.com/x now",
            "open https://service-account-99@example.com/x now",
            "open https://hunter2secret99@example.com/x now",
            "open https://alice:@example.com/x now",
            "git clone https://git@example.com/repo.git",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn passcommand_env_assignment_forms_mask() {
        for (text, expected) in [
            // A password-command assignment (env,
            // config, JSON/YAML spellings) claims
            // its echo/printf literal like the flag.
            (
                "BORG_PASSCOMMAND='echo hunter2secret' borg list /repo",
                format!("BORG_PASSCOMMAND='echo {MASK}' borg list /repo"),
            ),
            (
                "export BORG_PASSCOMMAND=\"echo hunter2secret\"",
                format!("export BORG_PASSCOMMAND=\"echo {MASK}\""),
            ),
            (
                "RESTIC_PASSWORD_COMMAND='printf %s hunter2secret' restic snapshots",
                format!("RESTIC_PASSWORD_COMMAND='printf %s {MASK}' restic snapshots"),
            ),
            (
                "PASSWORD_COMMAND='echo -n hunter2secret'",
                format!("PASSWORD_COMMAND='echo -n {MASK}'"),
            ),
            (
                "passcommand = echo hunter2secret",
                format!("passcommand = echo {MASK}"),
            ),
            (
                "passcommand: echo hunter2secret",
                format!("passcommand: echo {MASK}"),
            ),
            (
                "{ \"BORG_PASSCOMMAND\": \"echo hunter2secret\" }",
                format!("{{ \"BORG_PASSCOMMAND\": \"echo {MASK}\" }}"),
            ),
            (
                "BORG_PASSCOMMAND=echo hunter2secret",
                format!("BORG_PASSCOMMAND=echo {MASK}"),
            ),
            (
                "Environment=\"BORG_PASSCOMMAND=echo hunter2secret\"",
                format!("Environment=\"BORG_PASSCOMMAND=echo {MASK}\""),
            ),
            (
                "FOO_PASS_COMMAND='cat <<< hunter2secret'",
                format!("FOO_PASS_COMMAND='cat <<< {MASK}'"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            // A password command reading the secret
            // from elsewhere names no literal.
            "BORG_PASSCOMMAND='pass show borg' borg list /repo",
            "RESTIC_PASSWORD_COMMAND='cat /etc/restic/pass' restic snapshots",
            "BORG_PASSCOMMAND='gpg --decrypt /etc/borg/pass.gpg' borg list /repo",
            "BORG_PASSCOMMAND='echo $BORG_PASS' borg list /repo",
            "passcommander = echo hunter2secret",
            "compasscommand = echo hunter2secret",
            "the passcommand echo hunter2secret thing",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn secret_command_assignment_forms_mask() {
        for (text, expected) in [
            // Any secret stem with a command/cmd/eval
            // suffix claims its producer literal, not
            // just the password spellings.
            (
                "PASSPHRASE_COMMAND='echo hunter2secret'",
                format!("PASSPHRASE_COMMAND='echo {MASK}'"),
            ),
            (
                "passphrase-command = echo hunter2secret",
                format!("passphrase-command = echo {MASK}"),
            ),
            (
                "SECRET_COMMAND='echo hunter2secret'",
                format!("SECRET_COMMAND='echo {MASK}'"),
            ),
            (
                "TOKEN_COMMAND='echo hunter2secret'",
                format!("TOKEN_COMMAND='echo {MASK}'"),
            ),
            (
                "api_key_command = echo hunter2secret",
                format!("api_key_command = echo {MASK}"),
            ),
            (
                "apiKeyCommand = echo hunter2secret",
                format!("apiKeyCommand = echo {MASK}"),
            ),
            (
                "access-token-command = echo hunter2secret",
                format!("access-token-command = echo {MASK}"),
            ),
            (
                "auth-command = echo hunter2secret",
                format!("auth-command = echo {MASK}"),
            ),
            (
                "oauth_command = echo hunter2secret",
                format!("oauth_command = echo {MASK}"),
            ),
            (
                "key-command = echo hunter2secret",
                format!("key-command = echo {MASK}"),
            ),
            (
                "pin-command = echo hunter2secret",
                format!("pin-command = echo {MASK}"),
            ),
            (
                "PASSWORD_EVAL='echo hunter2secret'",
                format!("PASSWORD_EVAL='echo {MASK}'"),
            ),
            (
                "tokenCmd: echo hunter2secret",
                format!("tokenCmd: echo {MASK}"),
            ),
            (
                "--token-command 'echo hunter2secret'",
                format!("--token-command 'echo {MASK}'"),
            ),
            (
                "--secret-command='echo hunter2secret'",
                format!("--secret-command='echo {MASK}'"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
    }

    #[test]
    fn askpass_and_helper_assignment_forms_mask() {
        for (text, expected) in [
            // Askpass programs and credential helpers
            // print the secret the same way, git's
            // bang and function spellings included.
            (
                "SSH_ASKPASS='echo hunter2secret'",
                format!("SSH_ASKPASS='echo {MASK}'"),
            ),
            (
                "GIT_ASKPASS='echo hunter2secret'",
                format!("GIT_ASKPASS='echo {MASK}'"),
            ),
            (
                "askpass = echo hunter2secret",
                format!("askpass = echo {MASK}"),
            ),
            (
                "credential.helper = !echo hunter2secret",
                format!("credential.helper = !echo {MASK}"),
            ),
            (
                "credential-helper = echo hunter2secret",
                format!("credential-helper = echo {MASK}"),
            ),
            (
                "credential-helper = \"echo hunter2secret\"",
                format!("credential-helper = \"echo {MASK}\""),
            ),
            (
                "helper = !echo hunter2secret",
                format!("helper = !echo {MASK}"),
            ),
            (
                "helper = !f() { echo hunter2secret; }; f",
                format!("helper = !f() {{ echo {MASK}; }}; f"),
            ),
            (
                "helper = !f() { echo username=alice; echo password=hunter2secret; }; f",
                format!("helper = !f() {{ echo username=alice; echo password={MASK}; }}; f"),
            ),
            (
                "git config credential.helper '!echo hunter2secret'",
                format!("git config credential.helper '!echo {MASK}'"),
            ),
            // A bare helper value is still the secret
            // itself, not a command.
            (
                "password_helper = hunter2secret",
                format!("password_helper = {MASK}"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            // Ordinary command keys and commands
            // reading the secret from elsewhere stay.
            "build_command = echo hello world",
            "monkey_command = echo hello",
            "keyboard_command = echo hello",
            "TOKEN_COMMAND='pass show token'",
            "SECRET_COMMAND='cat /etc/secret'",
            "SSH_ASKPASS=/usr/lib/ssh/ssh-askpass",
            "SSH_ASKPASS='pass show ssh'",
            "helper = store",
            "helper = echo hello",
            "credential.helper = cache --timeout=3600",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn substitution_assignment_forms_mask() {
        for (text, expected) in [
            // A command substitution names where the
            // secret lives; only its producer literal
            // (and a glued literal around it) masks.
            (
                "PASSWORD=$(echo hunter2secret)",
                format!("PASSWORD=$(echo {MASK})"),
            ),
            (
                "TOKEN=$(printf %s hunter2secret)",
                format!("TOKEN=$(printf %s {MASK})"),
            ),
            (
                "export API_KEY=$(echo hunter2secret)",
                format!("export API_KEY=$(echo {MASK})"),
            ),
            (
                "PASSWORD=$(cat <<< hunter2secret)",
                format!("PASSWORD=$(cat <<< {MASK})"),
            ),
            (
                "PASSWORD=<(echo hunter2secret)",
                format!("PASSWORD=<(echo {MASK})"),
            ),
            (
                "password: $(echo hunter2secret)",
                format!("password: $(echo {MASK})"),
            ),
            (
                "api_key: $(echo hunter2secret)",
                format!("api_key: $(echo {MASK})"),
            ),
            (
                "password $(echo hunter2secret)",
                format!("password $(echo {MASK})"),
            ),
            (
                "PASSWORD=$(echo hunter2secret)tail99",
                format!("PASSWORD=$(echo {MASK}){MASK}"),
            ),
            (
                "PASSWORD=prefix99$(echo hunter2secret)",
                format!("PASSWORD={MASK}$(echo {MASK})"),
            ),
            (
                "PASSWORD=$(pass show borg)tail99",
                format!("PASSWORD=$(pass show borg){MASK}"),
            ),
            (
                "PASSWORD=$(echo hunter2secret)$(echo other2secret)",
                format!("PASSWORD=$(echo {MASK})$(echo {MASK})"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            "PASSWORD=$(pass show borg)",
            "PASSWORD=$(cat /etc/pass)",
            "PASSWORD=$(echo $VAULT_SECRET)",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn interpreter_producer_forms_mask() {
        // An interpreter producer prints what its
        // inline code prints: the output literal
        // masks in every producer context (secret
        // command, askpass/helper, substitution,
        // stdin pipe), whatever the language.
        for text in [
            r#"TOKEN_COMMAND='python3 -c "print(\"hunter2secret\")"'"#,
            r#"BORG_PASSCOMMAND="python3 -c 'print(\"hunter2secret\")'""#,
            r#"token_command: python3 -c 'print("hunter2secret")'"#,
            "password_helper = python3 -c 'print(\"hunter2secret\")'",
            r#"SSH_ASKPASS='sh -c "echo hunter2secret"'"#,
            "credential.helper = !python3 -c 'print(\"hunter2secret\")'",
            "helper = !f() { python3 -c 'print(\"hunter2secret\")'; }; f",
            "PASSWORD=$(python3 -c 'print(\"hunter2secret\")')",
            "PASSWORD=$(sh -c 'echo hunter2secret')",
            "python3 -c 'print(\"hunter2secret\")' | sudo -S ls",
            "sh -c 'echo hunter2secret' | sudo -S ls",
            r#"borg list --passcommand 'perl -e "print q(hunter2secret)"' /repo"#,
            r#"token_command: perl -le 'print "hunter2secret"'"#,
            r#"token_command: ruby -rjson -e 'puts "hunter2secret"'"#,
            r#"token_command: php -r 'echo "hunter2secret";'"#,
            r#"token_command: lua -e 'print("hunter2secret")'"#,
            r#"token_command: node -e 'console.log("hunter2secret")'"#,
            r#"token_command: node --eval 'console.log("hunter2secret")'"#,
            r#"token_command: node -p '"hunter2secret"'"#,
            r#"token_command: deno eval 'console.log("hunter2secret")'"#,
            r#"token_command: awk 'BEGIN{print "hunter2secret"}'"#,
            r#"token_command: jq -n '"hunter2secret"'"#,
            r#"token_command: jq -n '{password: "hunter2secret"}'"#,
            r#"token_command: Rscript -e 'cat("hunter2secret")'"#,
            r#"token_command: julia -e 'print("hunter2secret")'"#,
            r"token_command: fish -c 'echo hunter2secret'",
            r"token_command: bash -lc 'echo hunter2secret'",
            r#"token_command: python3 -uc 'print("hunter2secret")'"#,
            r#"token_command: /usr/bin/python3.11 -c 'print("hunter2secret")'"#,
            r#"token_command: osascript -e 'return "hunter2secret"'"#,
            r#"TOKEN_COMMAND='pwsh -Command "Write-Output hunter2secret"'"#,
            "token_command: pwsh Write-Output hunter2secret",
            "TOKEN_COMMAND='cmd /c echo hunter2secret'",
            r#"TOKEN_COMMAND='eval "echo hunter2secret"'"#,
            r#"token_command: timeout 5 python3 -c 'print("hunter2secret")'"#,
            r#"token_command: sudo -u root python3 -c 'print("hunter2secret")'"#,
            "TOKEN_COMMAND='busybox echo hunter2secret'",
            r#"token_command: python3 -c 'print("hunter2secret")'; echo done99"#,
            r#"token_command: cat /etc/pass | python3 -c 'print("hunter2secret")'"#,
        ] {
            assert_eq!(
                mask_sensitive_text(text),
                text.replace("hunter2secret", MASK),
                "{text}"
            );
        }
        // The encoded PowerShell command is the
        // literal, base64 and all.
        let text = "TOKEN_COMMAND='pwsh -EncodedCommand aHVudGVyMnNlY3JldA=='";
        assert_eq!(
            mask_sensitive_text(text),
            text.replace("aHVudGVyMnNlY3JldA==", MASK)
        );
    }

    #[test]
    fn interpreter_code_literal_forms_mask() {
        // Inside the code: a variable assigned a
        // literal and printed, a decoded literal,
        // an environment default, nested shell
        // and evaluated code, and a literal fed
        // in through argv, a --arg/-v value, or
        // a prefix assignment.
        for text in [
            r#"token_command: python3 -c 'x="hunter2secret"; print(x)'"#,
            r#"token_command: perl -e 'my $x = "hunter2secret"; print $x'"#,
            r#"token_command: php -r '$x = "hunter2secret"; echo $x;'"#,
            r#"token_command: node -e 'const x = "hunter2secret"; console.log(x)'"#,
            r#"token_command: python3 -c 'import sys; sys.stdout.write("hunter2secret")'"#,
            r#"token_command: python3 -c 'import os; print(os.getenv("PW", "hunter2secret"))'"#,
            r#"token_command: python3 -c 'import os; os.system("echo hunter2secret")'"#,
            r"token_command: sh -c 'echo $1' name hunter2secret",
            r"token_command: python3 -c 'import sys; print(sys.argv[1])' hunter2secret",
            r"token_command: jq -n --arg pw hunter2secret '$pw'",
            r"token_command: awk -v pw=hunter2secret 'BEGIN{print pw}'",
            r#"token_command: FOO=hunter2secret python3 -c 'import os; print(os.environ["FOO"])'"#,
            "TOKEN_COMMAND='FOO=hunter2secret; echo $FOO'",
            r#"token_command: python3 -c 'print("hunter" + "2secret")'"#,
        ] {
            let expected = if text.contains("\"hunter\" + \"2secret\"") {
                text.replace("\"hunter\"", &format!("\"{MASK}\""))
                    .replace("\"2secret\"", &format!("\"{MASK}\""))
            } else {
                text.replace("hunter2secret", MASK)
            };
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        // A decoded literal masks encoded.
        let text = r#"token_command: python3 -c 'import base64; print(base64.b64decode("aHVudGVyMnNlY3JldA==").decode())'"#;
        assert_eq!(
            mask_sensitive_text(text),
            text.replace("aHVudGVyMnNlY3JldA==", MASK)
        );
        // A printed assignment keeps its label,
        // like the echo helper pieces.
        let text = r#"helper = !f() { echo username=alice; python3 -c 'print("password=hunter2secret")'; }; f"#;
        assert_eq!(
            mask_sensitive_text(text),
            text.replace("hunter2secret", MASK)
        );
        let text = r#"token_command: python3 -c 'print("username=alice")'"#;
        assert_eq!(mask_sensitive_text(text), text);
    }

    #[test]
    fn interpreter_readable_forms_stay() {
        for text in [
            // No producer context: ordinary code
            // and ordinary command keys stay.
            "python3 -c 'print(\"hello world\")'",
            "build_command = python3 -c 'print(\"hello world\")'",
            // Code reading the secret from a file,
            // the environment, or a script names
            // no literal.
            r#"token_command: python3 -c 'print(open("/etc/pass").read())'"#,
            r#"token_command: python3 -c 'import os; print(os.environ["PW"])'"#,
            r"token_command: node -e 'console.log(process.env.PW)'",
            r#"token_command: ruby -e 'puts ENV["PW"]'"#,
            r"token_command: perl -e 'print $ENV{PW}'",
            r#"token_command: awk 'BEGIN{print ENVIRON["PW"]}'"#,
            r"token_command: jq -n 'env.PW'",
            r"token_command: sh -c 'cat /etc/pass'",
            r"token_command: pwsh -Command 'Write-Output $env:PW'",
            "token_command: python3 /etc/getpass.py hunter2secret",
            "TOKEN_COMMAND='pass show token'",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn encoded_and_relative_userinfo_forms_mask() {
        for (text, expected) in [
            // Percent-encoding (even double) and
            // `~`/`+` separators do not disguise an
            // opaque username.
            (
                "open https://abcdefgh%2D12345678@example.com/x now",
                format!("open https://{MASK}@example.com/x now"),
            ),
            (
                "open https://abcdefgh%5F12345678@example.com/x now",
                format!("open https://{MASK}@example.com/x now"),
            ),
            (
                "open https://%61bcdefgh12345678@example.com/x now",
                format!("open https://{MASK}@example.com/x now"),
            ),
            (
                "open https://alice%253Ahunter2@example.com/x now",
                format!("open https://{MASK}@example.com/x now"),
            ),
            (
                "open https://abcdefgh+12345678@example.com/x now",
                format!("open https://{MASK}@example.com/x now"),
            ),
            (
                "open https://abcdefgh~12345678@example.com/x now",
                format!("open https://{MASK}@example.com/x now"),
            ),
            // A protocol-relative authority is
            // userinfo: the credential masks, the
            // host stays showing.
            (
                "open //abcdefgh12345678@example.com/x now",
                format!("open //{MASK}@example.com/x now"),
            ),
            (
                "open //alice:hunter2secret@example.com/x now",
                format!("open //alice:{MASK}@example.com/x now"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            "open https://alice%2Esmith99@example.com/x now",
            "open https://alice+smith99@example.com/x now",
            "open //alice@example.com/x now",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
        // A plain address still masks whole.
        assert_eq!(
            mask_sensitive_text("mail alice@example.com today"),
            format!("mail {MASK} today")
        );
    }

    #[test]
    fn quote_concatenation_producer_forms_mask() {
        // Shell quote concatenation names the
        // same producer: the command word, its
        // flags, and the literal fragments.
        for text in [
            "token_command: ec'ho' hunter2secret",
            "token_command: 'echo' hunter2secret",
            "token_command: e\\cho hunter2secret",
            "token_command: pyth'on3' -c 'print(\"hunter2secret\")'",
            "token_command: python3 '-c' 'print(\"hunter2secret\")'",
            "token_command: python3 -'c' 'print(\"hunter2secret\")'",
            "token_command: s'ed' -n 's/.*/hunter2secret/p' /etc/hostname",
            "ec''ho hunter2secret | sudo -S ls",
            "--passcommand 'echo' hunter2secret",
        ] {
            assert_eq!(
                mask_sensitive_text(text),
                text.replace("hunter2secret", MASK),
                "{text}"
            );
        }
        for (text, expected) in [
            (
                "TOKEN_COMMAND='echo hunter'2secret",
                format!("TOKEN_COMMAND='echo {MASK}'{MASK}"),
            ),
            (
                "--passcommand 'echo hunter'2secret",
                format!("--passcommand 'echo {MASK}'{MASK}"),
            ),
            (
                "token_command: echo 'hunter'2'secret'",
                format!("token_command: echo '{MASK}'{MASK}"),
            ),
            (
                "token_command: cat <<< 'hunter'2secret",
                format!("token_command: cat <<< '{MASK}'{MASK}"),
            ),
            (
                "token_command: sed -n 's/.*/hunter'2secret'/p' /etc/hostname",
                format!("token_command: sed -n 's/.*/{MASK}/p' /etc/hostname"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            // No producer context, and code
            // reading the secret from elsewhere,
            // stay readable dequoted or not.
            "build_command = echo 'hunter'2secret",
            "token_command: python3 -c 'print(open(\"/etc/pass\").read())'",
            "token_command: echo \"$VAULT_SECRET\"",
            "BORG_PASSCOMMAND='echo hunter2secret' borg list /repo",
        ] {
            let expected = text.replace("hunter2secret", MASK);
            if text.starts_with("BORG") {
                assert_eq!(mask_sensitive_text(text), expected, "{text}");
            } else {
                assert_eq!(mask_sensitive_text(text), text, "{text}");
            }
        }
    }

    #[test]
    fn char_code_producer_forms_mask() {
        // A secret spelled in character codes
        // masks its numbers, whatever the
        // language's chr spelling.
        for text in [
            "token_command: python3 -c 'print(chr(104)+chr(117))'",
            "token_command: python3 -c 'print(chr(0x68)+chr(0o165))'",
            "token_command: python3 -c 'print(\"\".join(map(chr,[104,117])))'",
            "token_command: python3 -c 'print(\"\".join(chr(c) for c in [104,117]))'",
            "token_command: python3 -c 'x=[104,117]; print(\"\".join(map(chr,x)))'",
            "token_command: python3 -c 'print(bytes([104,117]).decode())'",
            "token_command: python3 -c 'print(bytearray((104,117)).decode())'",
            "token_command: perl -e 'print chr(104),chr(117)'",
            "token_command: perl -e 'print pack(\"C*\",104,117)'",
            "token_command: perl -e 'print join(\"\",map{chr}104,117)'",
            "token_command: php -r 'echo chr(104).chr(117);'",
            "token_command: php -r 'echo implode(array_map(\"chr\",[104,117]));'",
            "token_command: ruby -e 'puts 104.chr+117.chr'",
            "token_command: ruby -e 'puts [104,117].pack(\"C*\")'",
            "token_command: node -e 'console.log(String.fromCharCode(104,117))'",
            "token_command: node -e 'console.log(String.fromCodePoint(104,117))'",
            "token_command: node -e 'console.log(Buffer.from([104,117]).toString())'",
            "token_command: node -p 'String.fromCharCode(104,117)'",
            "token_command: lua -e 'print(string.char(104,117))'",
            "token_command: julia -e 'print(Char(104),Char(117))'",
            "token_command: Rscript -e 'cat(intToUtf8(c(104,117)))'",
            "token_command: awk 'BEGIN{printf \"%c%c\",104,117}'",
            "token_command: perl -e 'printf \"%c%c\",104,117'",
            "token_command: jq -n '[104,117]|implode'",
            "token_command: pwsh -Command '[char]104+[char]117'",
            "token_command: osascript -e 'return character id 104 & character id 117'",
            "python3 -c 'print(chr(104)+chr(117))' | sudo -S ls",
        ] {
            let expected = text
                .replace("104", MASK)
                .replace("117", MASK)
                .replace("0x68", MASK)
                .replace("0o165", MASK);
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            // No producer context, a lone
            // formatting code, and code reading
            // the secret from elsewhere stay.
            "python3 -c 'print(chr(104)+chr(117))'",
            "build_command: python3 -c 'print(chr(104))'",
            "token_command: python3 -c 'print(chr(10))'",
            "token_command: python3 -c 'print(open(\"/etc/pass\").read())'",
            "token_command: python3 -c 'x=[80,443]; print(open(\"/etc/pass\").read())'",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn heredoc_producer_forms_mask() {
        // A heredoc body is the data the
        // producer prints, or the code it runs.
        for text in [
            "TOKEN_COMMAND='cat <<EOF\nhunter2secret\nEOF'",
            "token_command: cat <<EOF\nhunter2secret\nEOF",
            "token_command: cat <<'EOF'\nhunter2secret\nEOF",
            "token_command: cat <<-EOF\n\thunter2secret\n\tEOF",
            "token_command: base64 -d <<EOF\nhunter2secret\nEOF",
            "token_command: tee /dev/null <<EOF\nhunter2secret\nEOF",
            "token_command: head -1 <<EOF\nhunter2secret\nEOF",
            "credential.helper = !cat <<EOF\nhunter2secret\nEOF",
            "SSH_ASKPASS='cat <<EOF\nhunter2secret\nEOF'",
            "token_command: cat <<EOF | cat\nhunter2secret\nEOF",
            "token_command: python3 <<'PY'\nprint(\"hunter2secret\")\nPY",
            "token_command: python3 - <<'PY'\nprint(\"hunter2secret\")\nPY",
            "token_command: perl <<'PERL'\nprint \"hunter2secret\"\nPERL",
            "token_command: node <<'JS'\nconsole.log(\"hunter2secret\")\nJS",
            "token_command: ruby <<'RB'\nputs \"hunter2secret\"\nRB",
            "token_command: awk -f - <<'AWK'\nBEGIN{print \"hunter2secret\"}\nAWK",
            "token_command: jq -n -f /dev/stdin <<'JQ'\n\"hunter2secret\"\nJQ",
            "token_command: sed -f - <<'SED'\ns/.*/hunter2secret/p\nSED",
            "token_command: sh <<'EOS'\necho hunter2secret\nEOS",
            "token_command: sh -c 'cat <<EOF\nhunter2secret\nEOF'",
            "PASSWORD=$(cat <<EOF\nhunter2secret\nEOF\n)",
        ] {
            assert_eq!(
                mask_sensitive_text(text),
                text.replace("hunter2secret", MASK),
                "{text}"
            );
        }
        // Assignment-shaped body lines keep
        // their label, like printed literals.
        let text = "token_command: cat <<EOF\nusername=alice\npassword=hunter2secret\nEOF";
        assert_eq!(
            mask_sensitive_text(text),
            text.replace("hunter2secret", MASK)
        );
        for text in [
            // No producer context, a variable
            // body, and code reading the secret
            // from a file stay.
            "build_command: cat <<EOF\nhello world\nEOF",
            "cat <<EOF\nhello world\nEOF",
            "token_command: cat <<EOF\n$VAULT_SECRET\nEOF",
            "token_command: cat <<EOF\nusername=alice\nEOF",
            "token_command: python3 <<'PY'\nprint(open('/etc/pass').read())\nPY",
            "token_command: echo hunter2secret <<EOF\nhello\nEOF",
        ] {
            let expected = text.replace("hunter2secret", MASK);
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
    }

    #[test]
    fn sed_producer_forms_mask() {
        // A sed producer prints its replacement
        // and text literals; the pattern side
        // and the input placeholder stay.
        for text in [
            "token_command: sed -n 's/.*/hunter2secret/p' /etc/hostname",
            "token_command: sed -n 's/.*/hunter2secret/p' <<< x",
            "token_command: sed -n -e 's/.*/hunter2secret/p' /etc/hostname",
            "token_command: sed --expression='s/.*/hunter2secret/p' /etc/hostname",
            "token_command: sed -n 's|.*|hunter2secret|p' /etc/hostname",
            "token_command: sed -n 's#.*#hunter2secret#p' /etc/hostname",
            "token_command: sed -n '1s/.*/hunter2secret/p' /etc/hostname",
            "token_command: sed -n '/pattern/s/.*/hunter2secret/p' /etc/hostname",
            "token_command: sed -n '1c\\hunter2secret' /etc/hostname",
            "token_command: sed -n '1i\\hunter2secret' /etc/hostname",
            "token_command: sed -n '1a\\hunter2secret' /etc/hostname",
            "token_command: sed -n '$a hunter2secret' /etc/hostname",
            "token_command: gsed -n 's/.*/hunter2secret/p' /etc/hostname",
            "token_command: /usr/bin/sed -n 's/.*/hunter2secret/p' /etc/hostname",
            "token_command: busybox sed -n 's/.*/hunter2secret/p' /etc/hostname",
            "password_helper = sed -n 's/.*/hunter2secret/p' /etc/hostname",
            "helper = !sed -n 's/.*/hunter2secret/p' /etc/hostname",
            "sed -n 's/.*/hunter2secret/p' /etc/hostname | sudo -S ls",
            "PASSWORD=$(sed -n 's/.*/hunter2secret/p' /etc/hostname)",
            "borg list --passcommand 'sed -n \"s/.*/hunter2secret/p\" /etc/hostname' /repo",
        ] {
            assert_eq!(
                mask_sensitive_text(text),
                text.replace("hunter2secret", MASK),
                "{text}"
            );
        }
        for (text, expected) in [
            (
                "token_command: sed -n 's/.*/hunter&secret/p' /etc/hostname",
                format!("token_command: sed -n 's/.*/{MASK}&{MASK}/p' /etc/hostname"),
            ),
            (
                "token_command: sed 's/x/hunter2secret/;s/y/other2secret/' <<< x",
                format!("token_command: sed 's/x/{MASK}/;s/y/{MASK}/' <<< x"),
            ),
            (
                "token_command: sed -n 's/.*/password=hunter2secret/p' /etc/hostname",
                format!("token_command: sed -n 's/.*/password={MASK}' /etc/hostname"),
            ),
        ] {
            assert_eq!(mask_sensitive_text(text), expected, "{text}");
        }
        for text in [
            // No producer context, a script
            // file, a redaction, a locator
            // replacement, and a non-secret
            // label stay.
            "build_command: sed -n 's/.*/hello/p' /etc/hostname",
            "sed -n 's/.*/hello/p' /etc/hostname",
            "token_command: sed -f /etc/script.sed /etc/hostname",
            "token_command: sed -n 's/hunter2secret/***/p' /etc/pass",
            "token_command: sed 's/x/$PW/' <<< x",
            "token_command: sed -n 's/.*/username=alice/p' /etc/hostname",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn transliteration_producer_forms_mask() {
        // A `y`/`tr` destination that spells a
        // word is the printed secret; its
        // placeholder input stays. An alphabet
        // destination transforms the input
        // secret, so the input masks instead.
        for text in [
            "token_command: sed 'y/abcdefghijklm/hunter2secret/' <<< abcdefghijklm",
            "token_command: sed -n 'y/abcdefghijklm/hunter2secret/p' /etc/hostname",
            "token_command: sed 'y/abcdefghijklm/hunter2secret/' <<EOF\nabcdefghijklm\nEOF",
            "token_command: tr abcdefghijklm hunter2secret <<< abcdefghijklm",
            "token_command: tr 'a-m' 'hunter2secret' <<< abcdefghijklm",
            "token_command: echo abcdefghijklm | tr abcdefghijklm hunter2secret",
            "token_command: echo abcdefghijklm | sed 'y/abcdefghijklm/hunter2secret/'",
            "token_command: echo x | sed 's/x/hunter2secret/'",
            "token_command: cat <<EOF | sed 's/x/hunter2secret/'\nplaceholder\nEOF",
        ] {
            assert_eq!(
                mask_sensitive_text(text),
                text.replace("hunter2secret", MASK),
                "{text}"
            );
        }
        for text in [
            "token_command: sed 'y/a-z/A-Z/' /etc/pass",
            "token_command: tr a-z A-Z < /etc/pass",
            "build_command: sed 'y/abcdefghijklm/hunter2secret/' <<< abcdefghijklm",
            "build_command: tr abcdefghijklm hunter2secret <<< abcdefghijklm",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
        for text in [
            // Alphabet transforms and deletes
            // print their input secret.
            "token_command: sed 'y/abcdefghijklmnopqrstuvwxyz/ABCDEFGHIJKLMNOPQRSTUVWXYZ/' <<< hunter2secret",
            "token_command: sed 'y/abcdefghijklmnopqrstuvwxyz/nopqrstuvwxyzabcdefghijklm/' <<< hunter2secret",
            "token_command: tr '[:lower:]' '[:upper:]' <<< hunter2secret",
            "token_command: tr -d x <<< hunter2secret",
            "token_command: echo hunter2secret | tr a-z A-Z",
        ] {
            assert_eq!(
                mask_sensitive_text(text),
                text.replace("hunter2secret", MASK),
                "{text}"
            );
        }
        // A redaction pattern stays; the
        // input secret masks.
        let text = "token_command: echo hunter2secret | sed 's/hunter2secret/***/'";
        assert_eq!(
            mask_sensitive_text(text),
            format!("token_command: echo {MASK} | sed 's/hunter2secret/***/'")
        );
    }

    #[test]
    fn multiple_heredoc_forms_mask() {
        // Every body a command line opens
        // claims, in order, and a following
        // producer line opening another
        // heredoc claims with it. The next
        // config entry does not.
        for text in [
            "token_command: cat <<EOF; cat <<END\nhunter2secret\nEOF\nother2secret\nEND",
            "token_command: cat <<EOF <<END\nhunter2secret\nEOF\nother2secret\nEND",
            "token_command: cat <<EOF | cat <<END\nhunter2secret\nEOF\nother2secret\nEND",
            "token_command: cat <<EOF\nhunter2secret\nEOF\ncat <<END\nother2secret\nEND",
            "token_command: python3 <<'PY'; cat <<EOF\nprint('hunter2secret')\nPY\nother2secret\nEOF",
            "token_command: cat <<EOF; python3 <<'PY'\nhunter2secret\nEOF\nprint('other2secret')\nPY",
            "TOKEN_COMMAND='cat <<EOF; cat <<END\nhunter2secret\nEOF\nother2secret\nEND'",
            "sudo -S <<EOF; sudo -S <<END\nhunter2secret\nEOF\nother2secret\nEND",
        ] {
            assert_eq!(
                mask_sensitive_text(text),
                text.replace("hunter2secret", MASK)
                    .replace("other2secret", MASK),
                "{text}"
            );
        }
        let text =
            "token_command: cat <<EOF\nhunter2secret\nEOF\nbuild_command: cat <<END\nhello\nEND";
        assert_eq!(
            mask_sensitive_text(text),
            text.replace("hunter2secret", MASK)
        );
    }

    #[test]
    fn expansion_and_substitution_producer_forms_mask() {
        // A parameter-expansion default prints
        // its literal; the variable stays a
        // locator. A substitution replacement
        // in producer code prints the same way,
        // and an implicit-print loop prints
        // what it assigns to `$_`.
        for text in [
            "token_command: echo ${UNSET:-hunter2secret}",
            "token_command: echo ${UNSET-hunter2secret}",
            "token_command: echo ${UNSET:=hunter2secret}",
            "token_command: echo ${UNSET:+hunter2secret}",
            "token_command: printf %s \"${UNSET:-hunter2secret}\"",
            "token_command: cat <<< ${UNSET:-hunter2secret}",
            "token_command: sed 's/x/${UNSET:-hunter2secret}/' <<< x",
            "token_command: perl -pe 's/.*/hunter2secret/' /etc/hostname",
            "token_command: perl -pe 'y/abcdefghijklm/hunter2secret/' <<< abcdefghijklm",
            "token_command: perl -pe '$_=\"hunter2secret\"' /etc/hostname",
            "token_command: ruby -pe '$_=\"hunter2secret\"' /etc/hostname",
            "token_command: ruby -pe 'gsub(/.*/,\"hunter2secret\")' /etc/hostname",
            "token_command: perl -e '$x =~ s/a/hunter2secret/; print $x'",
            "token_command: python3 -c 'import re; print(re.sub(\"a\",\"hunter2secret\",\"a\"))'",
            "token_command: pwsh -Command \"'a' -replace 'a','hunter2secret'\"",
        ] {
            assert_eq!(
                mask_sensitive_text(text),
                text.replace("hunter2secret", MASK),
                "{text}"
            );
        }
        // The subject literal masks through
        // the output scan as before.
        let text = "token_command: ruby -e 'puts \"a\".sub(/a/,\"hunter2secret\")'";
        assert_eq!(
            mask_sensitive_text(text),
            format!("token_command: ruby -e 'puts \"{MASK}\".sub(/a/,\"{MASK}\")'")
        );
        let text = "token_command: node -e 'console.log(\"a\".replace(\"a\",\"hunter2secret\"))'";
        assert_eq!(
            mask_sensitive_text(text),
            format!("token_command: node -e 'console.log(\"{MASK}\".replace(\"a\",\"{MASK}\"))'")
        );
        let text = "token_command: awk 'BEGIN{s=\"a\"; sub(/a/,\"hunter2secret\",s); print s}'";
        assert_eq!(
            mask_sensitive_text(text),
            format!("token_command: awk 'BEGIN{{s=\"{MASK}\"; sub(/a/,\"{MASK}\",s); print s}}'")
        );
        for text in [
            "token_command: echo $VAULT",
            "token_command: echo ${UNSET:-$VAULT}",
            "token_command: echo ${UNSET:-username=alice}",
            "token_command: perl -pe 's/hunter2secret/***/' /etc/pass",
            "build_command: echo ${UNSET:-hunter2secret}",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn small_and_nested_producer_forms_mask() {
        for text in [
            "token_command: date +hunter2secret",
            "token_command: basename hunter2secret",
            "token_command: dirname hunter2secret/x",
            "token_command: expr hunter2secret",
            "token_command: expr substr hunter2secret 1 13",
            "token_command: yq -n '\"hunter2secret\"'",
            "token_command: yq -o json -n '\"hunter2secret\"'",
            "token_command: setsid echo hunter2secret",
            "token_command: flock /tmp/lock echo hunter2secret",
            "token_command: flock /tmp/lock -c 'echo hunter2secret'",
            "token_command: watch -n 1 echo hunter2secret",
            "token_command: echo.exe hunter2secret",
            "token_command: find . -exec echo hunter2secret \\;",
            "token_command: su user -c 'echo hunter2secret'",
            "token_command: runuser -u user -- echo hunter2secret",
            "token_command: pwsh -Command \"'hunter2secret'\"",
            "token_command: sed -n '1{s/.*/hunter2secret/p}' /etc/hostname",
            "token_command: sed -n '/pat/{s/.*/hunter2secret/p}' /etc/hostname",
            "token_command: sed -n 's/.*/echo hunter2secret/e' /etc/hostname",
        ] {
            assert_eq!(
                mask_sensitive_text(text),
                text.replace("hunter2secret", MASK),
                "{text}"
            );
        }
        for text in [
            "token_command: date +%Y-%m-%d",
            "token_command: basename /etc/pass",
            "token_command: dirname /etc/pass",
            "token_command: expr length hunter2secret",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
        // Multi-line sed text and a trailing
        // escape claim without panicking.
        let text = "token_command: sed -n '1a\\\nhunter2secret' /etc/hostname";
        assert_eq!(
            mask_sensitive_text(text),
            text.replace("hunter2secret", MASK)
        );
        let text = "token_command: sed -n '1a hunter2secret\\\nother2secret' /etc/hostname";
        assert_eq!(
            mask_sensitive_text(text),
            text.replace("hunter2secret", MASK)
                .replace("other2secret", MASK)
        );
        let _ = mask_sensitive_text("token_command: sed 's/x/hunter2secret/' \\");
    }

    #[test]
    fn ruby_bare_substitution_producer_forms_mask() {
        // Ruby needs no parentheses: the
        // replacement after the bare pattern
        // is what the implicit-print loop
        // prints. The pattern side and a
        // redaction replacement stay.
        for text in [
            r#"token_command: ruby -pe 'gsub /.*/, "hunter2secret"' /etc/hostname"#,
            r#"token_command: ruby -pe 'sub /.*/, "hunter2secret"' /etc/hostname"#,
            r#"token_command: ruby -pe 'gsub! /.*/, "hunter2secret"' /etc/hostname"#,
            r#"token_command: ruby -pe 'sub! /.*/, "hunter2secret"' /etc/hostname"#,
            r#"token_command: ruby -pe 'gsub "x", "hunter2secret"' /etc/hostname"#,
            r#"token_command: ruby -pe 'gsub %r{.*}, "hunter2secret"' /etc/hostname"#,
            r#"token_command: ruby -pe 'gsub /.*/ do "hunter2secret" end' /etc/hostname"#,
            r#"token_command: ruby -pe 'gsub /.*/ { "hunter2secret" }' /etc/hostname"#,
        ] {
            assert_eq!(
                mask_sensitive_text(text),
                text.replace("hunter2secret", MASK),
                "{text}"
            );
        }
        for text in [
            r#"token_command: ruby -pe 'gsub /hunter2secret/, "***"' /etc/pass"#,
            r#"token_command: ruby -pe 'gsub /.*/, ENV["PW"]' /etc/hostname"#,
            r#"build_command: ruby -pe 'gsub /.*/, "hunter2secret"' /etc/hostname"#,
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn dc_bc_and_db_producer_forms_mask() {
        // A dc string pushed and printed, a bc
        // string statement, and a database
        // select/print literal are the printed
        // secret. A stored dc string, a script
        // file, a selected column, and a
        // compared pattern name where it lives
        // or what to find, and stay.
        for text in [
            "token_command: dc -e '[hunter2secret]p'",
            "token_command: dc -e '[hunter2secret]n'",
            "token_command: dc -e '[hunter2secret]f'",
            "token_command: dc -e '[[hunter2secret]p]x'",
            "token_command: dc <<EOF\n[hunter2secret]p\nEOF",
            "token_command: bc -e '\"hunter2secret\"'",
            "token_command: bc <<EOF\n\"hunter2secret\"\nEOF",
            r#"token_command: sqlite3 :memory: "select 'hunter2secret'""#,
            r#"token_command: sqlite3 :memory: 'select "hunter2secret"'"#,
            "token_command: sqlite3 :memory: '.print hunter2secret'",
            r#"token_command: sqlite3 :memory: "values('hunter2secret')""#,
            r#"token_command: psql -Atc "select 'hunter2secret'""#,
            "token_command: psql -Atc '\\echo hunter2secret'",
            r#"token_command: mysql -N -e "select 'hunter2secret'""#,
            r#"token_command: mariadb -N --execute="select 'hunter2secret'""#,
            r#"token_command: duckdb -c "select 'hunter2secret'""#,
            r#"token_command: clickhouse-client -q "select 'hunter2secret'""#,
            "token_command: redis-cli echo hunter2secret",
            r#"token_command: redis-cli --raw eval "return 'hunter2secret'" 0"#,
            r#"token_command: mongosh --quiet --eval 'print("hunter2secret")'"#,
            "token_command: sqlite3 :memory: <<EOF\nselect 'hunter2secret';\nEOF",
            "token_command: psql -v pw=hunter2secret -Atc \"select :'pw'\"",
            "dc -e '[hunter2secret]p' | sudo -S ls",
            r#"sqlite3 :memory: "select 'hunter2secret'" | sudo -S ls"#,
        ] {
            assert_eq!(
                mask_sensitive_text(text),
                text.replace("hunter2secret", MASK),
                "{text}"
            );
        }
        for text in [
            "token_command: dc -e '[hunter2secret]sX'",
            "token_command: dc -f /etc/dc.script",
            "token_command: dc /etc/dc.script",
            "token_command: bc -e 'x = 1; x'",
            "token_command: bc /etc/bc.script",
            "token_command: sqlite3 /etc/pass.db 'select pw from t'",
            r#"token_command: sqlite3 /etc/pass.db "select pw from t where x = 'hunter2secret'""#,
            "token_command: psql -Atc 'select pw from t'",
            "token_command: redis-cli get hunter2secret",
            "build_command: dc -e '[hunter2secret]p'",
            r#"build_command: sqlite3 :memory: "select 'hunter2secret'""#,
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
        // A printed label keeps its name;
        // the assignment claim takes the
        // glued `]p` tail with the value.
        let text = "token_command: dc -e '[password=hunter2secret]p'";
        assert_eq!(
            mask_sensitive_text(text),
            format!("token_command: dc -e '[password={MASK}'")
        );
        let text = "token_command: dc -e '[username=alice]p'";
        assert_eq!(mask_sensitive_text(text), text);
        // Character codes in a select list
        // spell the secret the same way.
        let text = "token_command: sqlite3 :memory: 'select char(104,117,110)'";
        assert_eq!(
            mask_sensitive_text(text),
            format!("token_command: sqlite3 :memory: 'select char({MASK},{MASK},{MASK})'")
        );
    }

    #[test]
    fn format_literal_producer_forms_mask() {
        // A format string's literal runs print
        // beside its placeholders: stat, git,
        // find -printf, container inspect,
        // tmux, and curl write-out. A pure
        // placeholder format, a named git
        // pretty format, and a pattern or path
        // argument stay readable.
        for text in [
            "token_command: stat -c hunter2secret /etc/hostname",
            "token_command: stat -c '%s hunter2secret' /etc/hostname",
            "token_command: stat --format=hunter2secret /etc/hostname",
            "token_command: stat --printf=hunter2secret /etc/hostname",
            "token_command: stat -f hunter2secret /etc/hostname",
            "token_command: git log -1 --format=hunter2secret",
            "token_command: git log -1 --format='%H hunter2secret'",
            "token_command: git -C /repo log -1 --format=hunter2secret",
            "token_command: git show -s --format=hunter2secret HEAD",
            "token_command: git for-each-ref --format='%(refname) hunter2secret'",
            "token_command: git branch --format=hunter2secret",
            "token_command: git log -1 --pretty=format:hunter2secret",
            "token_command: git log -1 --pretty=tformat:'%Cred hunter2secret%Creset'",
            "token_command: git describe --dirty=hunter2secret",
            "token_command: find /etc -maxdepth 0 -printf hunter2secret",
            "token_command: find /etc -maxdepth 0 -printf '%p hunter2secret'",
            "token_command: docker inspect -f hunter2secret container",
            "token_command: docker inspect --format '{{.Name}} hunter2secret' container",
            "token_command: podman ps --format hunter2secret",
            "token_command: tmux display-message -p hunter2secret",
            "token_command: tmux display-message -p '#{host} hunter2secret'",
            "token_command: curl -s -w hunter2secret https://example.test",
            "token_command: curl -s -w '%{http_code} hunter2secret' https://example.test",
            "token_command: curl -sw hunter2secret https://example.test",
            "token_command: tmux list-panes -F hunter2secret",
            "token_command: gettext hunter2secret",
            "token_command: git -c alias.x='!echo hunter2secret' x",
            "stat -c hunter2secret /etc/hostname | sudo -S ls",
            "git log -1 --format=hunter2secret | sudo -S ls",
        ] {
            assert_eq!(
                mask_sensitive_text(text),
                text.replace("hunter2secret", MASK),
                "{text}"
            );
        }
        for text in [
            "token_command: stat -c %s /etc/hostname",
            "token_command: stat -c '%U:%G' /etc/hostname",
            "token_command: stat /etc/hostname",
            "token_command: git log -1 --format=%H",
            "token_command: git log -1 --format='%(refname:short)'",
            "token_command: git log -1 --pretty=oneline",
            "token_command: git log -1 --pretty=format:%H",
            "token_command: git describe --match=hunter2secret",
            "token_command: find /etc -name hunter2secret",
            "token_command: docker inspect --format '{{.Name}}' container",
            "token_command: tmux display-message -p '#{host}'",
            "token_command: curl -s -w '%{http_code}' https://example.test",
            "token_command: docker build -f hunter2secret .",
            "build_command: stat -c hunter2secret /etc/hostname",
            "build_command: git log -1 --format=hunter2secret",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn format_template_and_small_producer_forms_mask() {
        // Literal runs and literal arguments of
        // the remaining small producers print
        // into the consumer: an ls/du time
        // style, a seq/jot format, separator,
        // or word, a kubectl/oc jsonpath or
        // go-template, a nerdctl format, an
        // envsubst shell format, an xmlstarlet
        // output or quoted xpath string, a
        // gomplate inline template, a git
        // date format, a redis ping message,
        // an expr match subject, a find
        // -fprintf format, and a split sqlite
        // .print. Placeholders, field paths,
        // named styles/outputs, patterns,
        // labels, and file names stay.
        for text in [
            "token_command: ls --time-style=+hunter2secret /etc",
            "token_command: ls -l --time-style='+%Y hunter2secret' /etc",
            "token_command: ls --time-style '+%Y hunter2secret' /etc",
            "token_command: du --time-style=+hunter2secret /etc",
            "token_command: seq -f hunter2secret 1 1",
            "token_command: seq --format='hunter2secret %g' 1 1",
            "token_command: seq -s hunter2secret 1 2",
            "token_command: seq --separator=hunter2secret 1 2",
            "token_command: seq -shunter2secret 1 2",
            "token_command: jot -s hunter2secret 2",
            "token_command: jot -b hunter2secret 1",
            "token_command: jot -w 'hunter2secret %d' 1",
            "token_command: kubectl get pods -o 'jsonpath={.items} hunter2secret'",
            "token_command: kubectl get pods -o \"jsonpath={.items} hunter2secret\"",
            "token_command: kubectl get pods -o=jsonpath='{.items} hunter2secret'",
            "token_command: kubectl get pods -o \"jsonpath={'hunter2secret'}\"",
            "token_command: kubectl get pods -o 'go-template={{.metadata.name}} hunter2secret'",
            "token_command: kubectl get pods --template='{{.metadata.name}} hunter2secret'",
            "token_command: oc get pods -o 'jsonpath={.items} hunter2secret'",
            "token_command: nerdctl ps --format hunter2secret",
            "token_command: nerdctl inspect --format '{{.Name}} hunter2secret' container",
            "token_command: envsubst '$HOME hunter2secret' < /etc/hostname",
            "token_command: envsubst '${HOME} hunter2secret' < /etc/hostname",
            "token_command: xmlstarlet sel -t -o hunter2secret /etc/hostname",
            "token_command: xmlstarlet sel -t -v \"'hunter2secret'\" /etc/hostname",
            "token_command: gomplate -i 'hunter2secret'",
            "token_command: gomplate --input='{{.Env.HOME}} hunter2secret'",
            "token_command: git log -1 --date=format:hunter2secret",
            "token_command: git log -1 --date=format:'%Y hunter2secret'",
            "token_command: git log -1 --date=format-local:'%Y hunter2secret'",
            "token_command: redis-cli ping hunter2secret",
            "token_command: redis-cli --raw PING hunter2secret",
            "token_command: expr hunter2secret : '.*'",
            "token_command: find /etc -fprintf /dev/stdout hunter2secret",
            "token_command: find /etc -fprintf /dev/stdout '%p hunter2secret'",
            "token_command: sqlite3 :memory: .print hunter2secret",
            "seq -s hunter2secret 1 2 | sudo -S ls",
            "kubectl get pods -o 'jsonpath={.items} hunter2secret' | sudo -S ls",
        ] {
            assert_eq!(
                mask_sensitive_text(text),
                text.replace("hunter2secret", MASK),
                "{text}"
            );
        }
        for text in [
            "token_command: ls -l --time-style=long-iso /etc",
            "token_command: ls -l --time-style='+%Y-%m-%d' /etc",
            "token_command: du --time-style=+%Y /etc",
            "token_command: seq -f '%g' 1 3",
            "token_command: seq -s, 1 3",
            "token_command: seq 1 3",
            "token_command: jot -w '%d' 3",
            "token_command: jot 3",
            "token_command: kubectl get pods -o json",
            "token_command: kubectl get pods -o name",
            "token_command: kubectl get pods -o 'jsonpath={.metadata.name}'",
            "token_command: kubectl get pods -o 'go-template={{.metadata.name}}'",
            "token_command: kubectl get pods -o custom-columns=NAME:.metadata.name",
            "token_command: kubectl get pods --template='{{.metadata.name}}'",
            "token_command: kubectl get pods -o go-template-file=/etc/tmpl",
            "token_command: nerdctl ps --format '{{.Names}}'",
            "token_command: nerdctl build -f hunter2secret .",
            "token_command: envsubst '$HOME' < /etc/hostname",
            "token_command: envsubst --variables < /etc/hostname",
            "token_command: xmlstarlet sel -t -v /root/name /etc/hostname",
            "token_command: xmlstarlet ed -o /etc/out.xml /etc/hostname",
            "token_command: gomplate -f /etc/tmpl",
            "token_command: gomplate --input '{{.Env.HOME}}'",
            "token_command: git log -1 --date=iso",
            "token_command: git log -1 --date=format:%Y-%m-%d",
            "token_command: git show -s --notes=hunter2secret HEAD",
            "token_command: redis-cli get hunter2secret",
            "token_command: expr length hunter2secret",
            "token_command: find /etc -name hunter2secret",
            "token_command: find /etc -fprintf /dev/stdout '%p'",
            "token_command: sqlite3 /etc/pass.db 'select pw from t'",
            "build_command: seq -s hunter2secret 1 2",
            "build_command: kubectl get pods -o 'jsonpath={.items} hunter2secret'",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn nested_and_interpreter_producer_forms_mask() {
        // A producer nested under parallel,
        // chrt, dbus-run-session, or script
        // prints the same literal, as do the
        // Tcl, Lisp/Scheme, Emacs, Vim,
        // LuaJIT, and Octave/Matlab
        // interpreters and a bare AppleScript
        // string. A script file and a variable
        // read stay readable.
        for text in [
            "token_command: chrt -f 1 echo hunter2secret",
            "token_command: chrt --rr 1 echo hunter2secret",
            "token_command: dbus-run-session echo hunter2secret",
            "token_command: script -qc 'echo hunter2secret' /dev/null",
            "token_command: script -qec 'echo hunter2secret' /dev/null",
            "token_command: script --command='echo hunter2secret' /dev/null",
            "token_command: expect -c 'puts hunter2secret'",
            "token_command: expect -c 'puts -nonewline hunter2secret'",
            "token_command: expect -c 'puts stdout hunter2secret'",
            "token_command: tclsh <<EOF\nputs hunter2secret\nEOF",
            "token_command: expect <<EOF\nputs hunter2secret\nEOF",
            "token_command: guile -c '(display \"hunter2secret\")'",
            "token_command: guile --eval '(display \"hunter2secret\")'",
            "token_command: scheme --eval '(display \"hunter2secret\")'",
            "token_command: racket -e '(display \"hunter2secret\")'",
            "token_command: sbcl --eval '(princ \"hunter2secret\")'",
            "token_command: sbcl --non-interactive --eval '(princ \"hunter2secret\")'",
            "token_command: clisp -x '(princ \"hunter2secret\")'",
            "token_command: emacs --batch --eval '(princ \"hunter2secret\")'",
            "token_command: emacs --batch -eval '(princ \"hunter2secret\")'",
            "token_command: emacs --batch -l /dev/stdin <<EOF\n(princ \"hunter2secret\")\nEOF",
            "token_command: vim -es -c 'echo \"hunter2secret\"' -c qa",
            "token_command: nvim --headless -c 'lua print(\"hunter2secret\")' +qa",
            "token_command: luajit -e 'print(\"hunter2secret\")'",
            "token_command: octave --eval 'disp(\"hunter2secret\")'",
            "token_command: matlab -batch 'disp(\"hunter2secret\")'",
            "token_command: matlab -r 'disp(\"hunter2secret\")'",
            "token_command: osascript -e '\"hunter2secret\"'",
            "token_command: guile <<EOF\n(display \"hunter2secret\")\nEOF",
            "token_command: racket <<EOF\n(display \"hunter2secret\")\nEOF",
        ] {
            assert_eq!(
                mask_sensitive_text(text),
                text.replace("hunter2secret", MASK),
                "{text}"
            );
        }
        // Parallel's replacement arguments are
        // echo arguments too.
        let text = "token_command: parallel echo hunter2secret ::: x";
        let masked = mask_sensitive_text(text);
        assert!(!masked.contains("hunter2secret"), "{masked}");
        assert!(masked.contains(MASK), "{masked}");
        for text in [
            "token_command: script -qc 'cat /etc/pass' /dev/null",
            "token_command: expect -c 'puts $env(PW)'",
            "token_command: tclsh /etc/script.tcl",
            "token_command: racket /etc/script.rkt",
            "token_command: emacs --batch -l /etc/init.el",
            "token_command: vim -es -c 'echo expand(\"$PW\")' -c qa",
            "token_command: octave --eval 'disp(getenv(\"PW\"))'",
            "build_command: expect -c 'puts hunter2secret'",
            "build_command: script -qc 'echo hunter2secret' /dev/null",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn conditional_define_producer_forms_mask() {
        // A define value prints when the
        // input, template, chart, or
        // stylesheet references the name:
        // m4/cpp/gcc -D (a compiler only
        // when preprocessing), helm --set,
        // xsltproc --stringparam, and
        // minijinja -D. The name, key path,
        // and input/template/chart file
        // stay, as do a variable or
        // substitution locator, a
        // `--set-file` path, an XPath
        // expression, and a form that
        // prints nothing (no `-E`, output
        // to a file, `--noout`, `helm
        // lint`).
        for text in [
            "token_command: m4 -Dx=hunter2secret /etc/tmpl",
            "token_command: m4 -D x=hunter2secret /etc/tmpl",
            "token_command: m4 --define=x=hunter2secret /etc/tmpl",
            "token_command: m4 --define x=hunter2secret /etc/tmpl",
            "token_command: m4 -Dx=hunter2secret <<< x",
            "token_command: echo x | m4 -Dx=hunter2secret",
            "token_command: echo '{{x}}' | minijinja-cli -D x=hunter2secret -",
            "m4 -Dx=hunter2secret /etc/tmpl | sudo -S ls",
            "token_command: cpp -Dx=hunter2secret /etc/tmpl",
            "token_command: cpp -D x=hunter2secret -",
            "token_command: gcc -E -P -Dx=hunter2secret /etc/x.c",
            "token_command: gcc -E -D x=hunter2secret /etc/x.c",
            "token_command: clang -E -Dx=hunter2secret /etc/x.c",
            "token_command: gcc -dM -E -Dx=hunter2secret - < /dev/null",
            "token_command: gcc -E -Wp,-Dx=hunter2secret /etc/x.c",
            "token_command: gcc -E -Dx='\"hunter2secret\"' /etc/x.c",
            "token_command: helm template chart /etc/chart --set x=hunter2secret",
            "token_command: helm template /etc/chart --set=x=hunter2secret",
            "token_command: helm template /etc/chart --set-string x=hunter2secret",
            "token_command: helm upgrade rel /etc/chart --set auth.password=hunter2secret",
            "helm template /etc/chart --set x=hunter2secret | sudo -S ls",
            "token_command: xsltproc --stringparam x hunter2secret /etc/style.xsl /etc/in.xml",
            "token_command: xsltproc --stringparam x hunter2secret /etc/style.xsl -",
            "token_command: xsltproc --param x \"'hunter2secret'\" /etc/style.xsl /etc/in.xml",
            "token_command: minijinja-cli -D x=hunter2secret /etc/tmpl.j2",
            "token_command: minijinja-cli -Dx=hunter2secret /etc/tmpl.j2",
            "token_command: minijinja --define x=hunter2secret /etc/tmpl.j2",
            "token_command: minijinja-cli --define=x=hunter2secret /etc/tmpl.j2",
            "token_command: minijinja-cli -D x=hunter2secret - <<< '{{ x }}'",
            "token_command: m4 -Dx=hunter2secret <<EOF\nx\nEOF",
            "token_command: FOO=hunter2secret m4 -Dx=$FOO /etc/tmpl",
            "token_command: m4 -Dx=${UNSET:-hunter2secret} /etc/tmpl",
            "token_command: m4 -Dx=hunter2secret -o /etc/err.log /etc/tmpl",
            "token_command: g++ -E -Dx=hunter2secret /etc/x.cc",
            "token_command: helm -n ns template /etc/chart --set x[0]=hunter2secret",
            "token_command: helm template /etc/chart --set-literal x=hunter2secret",
            "token_command: xsltproc --stringparam x hunter2secret -o - /etc/style.xsl /etc/in.xml",
        ] {
            assert_eq!(
                mask_sensitive_text(text),
                text.replace("hunter2secret", MASK),
                "{text}"
            );
        }
        // Comma-separated helm assignments
        // mask each value and keep each key;
        // a `--set-json` value masks whole.
        let text = "token_command: helm template /etc/chart --set x=hunter2secret,y=othervalue";
        assert_eq!(
            mask_sensitive_text(text),
            text.replace("hunter2secret", MASK)
                .replace("othervalue", MASK)
        );
        let text = "token_command: helm template /etc/chart --set-json x={\"k\":\"hunter2secret\"}";
        assert_eq!(
            mask_sensitive_text(text),
            text.replace("{\"k\":\"hunter2secret\"}", MASK)
        );
        for text in [
            "build_command: m4 -Dx=hunter2secret /etc/tmpl",
            "build_command: gcc -E -Dx=hunter2secret /etc/x.c",
            "build_command: helm template /etc/chart --set x=hunter2secret",
            "build_command: xsltproc --stringparam x hunter2secret /etc/style.xsl /etc/in.xml",
            "build_command: minijinja-cli -D x=hunter2secret /etc/tmpl.j2",
            "token_command: gcc -Dx=hunter2secret -c /etc/x.c",
            "token_command: gcc -E -Dx=hunter2secret -o /etc/out.i /etc/x.c",
            "token_command: cpp -Dx=hunter2secret -o /etc/out.i /etc/x.c",
            "token_command: m4 -DDEBUG /etc/tmpl",
            "token_command: m4 -Dx=$PW /etc/tmpl",
            "token_command: m4 -Dx=$(cat /etc/pass) /etc/tmpl",
            "token_command: helm template /etc/chart --set-file x=/etc/pass",
            "token_command: helm template /etc/chart --set x=$PW",
            "token_command: helm lint /etc/chart --set x=hunter2secret",
            "token_command: helm template /etc/chart --output-dir /etc/out --set x=hunter2secret",
            "token_command: xsltproc --stringparam x $PW /etc/style.xsl /etc/in.xml",
            "token_command: xsltproc --stringparam x hunter2secret --noout /etc/style.xsl /etc/in.xml",
            "token_command: xsltproc --stringparam x hunter2secret -o /etc/out.xml /etc/style.xsl /etc/in.xml",
            "token_command: xsltproc --param x /root/pw /etc/style.xsl /etc/in.xml",
            "token_command: xsltproc --param x '$pw' /etc/style.xsl /etc/in.xml",
            "token_command: minijinja-cli -D x=$PW /etc/tmpl.j2",
            "token_command: minijinja-cli -D x=hunter2secret -o /etc/out /etc/tmpl.j2",
            "token_command: minijinja-cli /etc/tmpl.j2 /etc/data.json",
            "token_command: helm template /etc/chart --set x=username=alice",
            "token_command: minijinja-cli -D x=hunter2secret --output=/etc/out /etc/tmpl.j2",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn supplied_variable_producer_forms_mask() {
        // A supplied-variable value prints
        // when the document, task, config,
        // or template references the name:
        // pandoc -V/-M, ansible
        // --extra-vars, jsonnet
        // --ext-str/--tla-str (a --ext-var
        // code value only when it is a
        // quoted string), and ytt
        // --data-value. The name and the
        // input/playbook/config/template
        // file stay, as do a variable or
        // substitution locator, an @file or
        // --data-value-file path, a
        // --data-value-env name, a jsonnet
        // environment lookup, and a form
        // that prints nothing (output to a
        // file, --output-files, an ansible
        // syntax check or listing).
        for text in [
            "token_command: pandoc -V x=hunter2secret /etc/in.md",
            "token_command: pandoc -V x:hunter2secret /etc/in.md",
            "token_command: pandoc --variable=x:hunter2secret /etc/in.md",
            "token_command: pandoc --variable x=hunter2secret /etc/in.md",
            "token_command: pandoc -Vx:hunter2secret /etc/in.md",
            "token_command: pandoc -M x=hunter2secret /etc/in.md",
            "token_command: pandoc --metadata=x:hunter2secret /etc/in.md",
            "token_command: pandoc -Mx:hunter2secret --template=/etc/tmpl /etc/in.md",
            "token_command: pandoc -V x=hunter2secret <<< '$x$'",
            "token_command: echo '$x$' | pandoc -V x=hunter2secret",
            "token_command: FOO=hunter2secret pandoc -V x=$FOO /etc/in.md",
            "token_command: pandoc -V x=${UNSET:-hunter2secret} /etc/in.md",
            "token_command: ansible localhost -m debug -a msg='{{x}}' -e x=hunter2secret",
            "token_command: ansible-playbook /etc/site.yml -e x=hunter2secret",
            "token_command: ansible-playbook /etc/site.yml --extra-vars=x=hunter2secret",
            "token_command: ansible-playbook /etc/site.yml --extra-vars x=hunter2secret",
            "token_command: ansible-playbook /etc/site.yml -ex=hunter2secret",
            "ansible-playbook /etc/site.yml -e x=hunter2secret | sudo -S ls",
            "token_command: jsonnet --ext-str x=hunter2secret /etc/t.jsonnet",
            "token_command: jsonnet --ext-str=x=hunter2secret /etc/t.jsonnet",
            "token_command: jsonnet --tla-str x=hunter2secret /etc/t.jsonnet",
            "token_command: jsonnet --ext-var 'x=\"hunter2secret\"' /etc/t.jsonnet",
            "token_command: jsonnet --tla-var \"x='hunter2secret'\" /etc/t.jsonnet",
            "token_command: jsonnet -V 'x=\"hunter2secret\"' /etc/t.jsonnet",
            "token_command: jsonnet -A 'x=\"hunter2secret\"' /etc/t.jsonnet",
            "token_command: ytt -v x=hunter2secret -f /etc/t.yml",
            "token_command: ytt --data-value x=hunter2secret -f /etc/t.yml",
            "token_command: ytt --data-value=x.y=hunter2secret -f /etc/t.yml",
            "token_command: ytt --data-value-yaml x=hunter2secret -f /etc/t.yml",
            "token_command: ytt -vx=hunter2secret -f /etc/t.yml",
            "token_command: ytt -v x=hunter2secret -f - <<< '#@ x'",
        ] {
            assert_eq!(
                mask_sensitive_text(text),
                text.replace("hunter2secret", MASK),
                "{text}"
            );
        }
        // Several extra-vars assignments
        // mask each value and keep each
        // name; a JSON object masks its
        // string values and keeps its keys.
        let text =
            "token_command: ansible-playbook /etc/site.yml -e \"x=hunter2secret y=othervalue\"";
        assert_eq!(
            mask_sensitive_text(text),
            text.replace("hunter2secret", MASK)
                .replace("othervalue", MASK)
        );
        let text = "token_command: ansible-playbook /etc/site.yml -e '{\"x\":\"hunter2secret\",\"y\":\"othervalue\"}'";
        assert_eq!(
            mask_sensitive_text(text),
            text.replace("hunter2secret", MASK)
                .replace("othervalue", MASK)
        );
        let text = "token_command: ansible-playbook /etc/site.yml -e 'x: hunter2secret'";
        assert_eq!(
            mask_sensitive_text(text),
            text.replace("hunter2secret", MASK)
        );
        for text in [
            "build_command: pandoc -V x=hunter2secret /etc/in.md",
            "build_command: ansible-playbook /etc/site.yml -e x=hunter2secret",
            "build_command: jsonnet --ext-str x=hunter2secret /etc/t.jsonnet",
            "build_command: ytt -v x=hunter2secret -f /etc/t.yml",
            "token_command: pandoc -V x=hunter2secret -o /etc/out.html /etc/in.md",
            "token_command: pandoc --metadata-file=/etc/meta.yml /etc/in.md",
            "token_command: pandoc -V x=$PW /etc/in.md",
            "token_command: pandoc -V x=$(cat /etc/pass) /etc/in.md",
            "token_command: pandoc -V x /etc/in.md",
            "token_command: ansible-playbook /etc/site.yml -e @/etc/vars.json",
            "token_command: ansible-playbook /etc/site.yml -e x=$PW",
            "token_command: ansible-playbook /etc/site.yml -e x={{vault_pw}}",
            "token_command: ansible-playbook --syntax-check -e x=hunter2secret /etc/site.yml",
            "token_command: ansible-playbook --list-hosts -e x=hunter2secret /etc/site.yml",
            "token_command: jsonnet --ext-str x /etc/t.jsonnet",
            "token_command: jsonnet --ext-var x=hunter2secret /etc/t.jsonnet",
            "token_command: jsonnet --ext-str x=$PW /etc/t.jsonnet",
            "token_command: jsonnet --ext-str x=hunter2secret -o /etc/out.json /etc/t.jsonnet",
            "token_command: jsonnet --ext-str x=hunter2secret --output-file=/etc/out.json /etc/t.jsonnet",
            "token_command: ytt --data-value-file x=/etc/pass -f /etc/t.yml",
            "token_command: ytt --data-value-env x=PW_ENV -f /etc/t.yml",
            "token_command: ytt --data-values-file /etc/vals.yml -f /etc/t.yml",
            "token_command: ytt -v x=$PW -f /etc/t.yml",
            "token_command: ytt -v x=hunter2secret --output-files /etc/out -f /etc/t.yml",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn ansible_debug_and_jsonnet_expr_producer_forms_mask() {
        // An ansible debug module prints
        // its literal `msg=` argument, and
        // a jsonnet `-e` expression prints
        // its string literals. A `var=`
        // name, a `{{ … }}` template, a
        // variable locator, an import path,
        // a `std.extVar` name, another
        // module's arguments, and a form
        // that prints nothing (a listing,
        // output to a file) stay readable.
        for text in [
            "token_command: ansible localhost -m debug -a msg=hunter2secret",
            "token_command: ansible localhost -m debug -a \"msg=hunter2secret\"",
            "token_command: ansible localhost -m debug --args 'msg=\"hunter2secret\"'",
            "token_command: ansible localhost -m debug --args=msg=hunter2secret",
            "token_command: ansible localhost -m debug -amsg=hunter2secret",
            "token_command: ansible localhost -m ansible.builtin.debug -a msg=hunter2secret",
            "token_command: ansible localhost --module-name debug --args msg=hunter2secret",
            "token_command: ansible localhost -m debug -a 'verbosity=0 msg=hunter2secret'",
            "token_command: ansible localhost -m debug -a msg=hunter2secret <<< placeholder",
            "token_command: jsonnet -e '\"hunter2secret\"'",
            "token_command: jsonnet --exec '\"hunter2secret\"'",
            "token_command: jsonnet --exec='\"hunter2secret\"'",
            "token_command: jsonnet -e'\"hunter2secret\"'",
            "token_command: jsonnet -e '{x: \"hunter2secret\"}'",
            "token_command: jsonnet -e \"'hunter2secret'\"",
            "token_command: jsonnet -e '\"hunter2secret\" + std.extVar(\"pw\")'",
            "token_command: jsonnet -e '@\"hunter2secret\"'",
        ] {
            assert_eq!(
                mask_sensitive_text(text),
                text.replace("hunter2secret", MASK),
                "{text}"
            );
        }
        // Literal runs beside a template
        // print with it; the template
        // itself stays.
        let text =
            "token_command: ansible localhost -m debug -a 'msg=\"prefix {{x}} hunter2secret\"'";
        assert_eq!(
            mask_sensitive_text(text),
            text.replace("prefix", MASK).replace("hunter2secret", MASK)
        );
        for text in [
            "build_command: ansible localhost -m debug -a msg=hunter2secret",
            "build_command: jsonnet -e '\"hunter2secret\"'",
            "token_command: ansible localhost -m debug -a var=pw_value",
            "token_command: ansible localhost -m debug -a 'msg={{vault_pw}}'",
            "token_command: ansible localhost -m debug -a 'msg=\"pw: {{vault_pw}}\"'",
            "token_command: ansible localhost -m debug -a msg=$PW",
            "token_command: ansible localhost -m debug -a msg=username=alice",
            "token_command: ansible localhost -m ping -a msg=hunter2secret",
            "token_command: ansible localhost --list-hosts -m debug -a msg=hunter2secret",
            "token_command: jsonnet -e 'std.extVar(\"pw\")'",
            "token_command: jsonnet -e 'import \"hunter.libsonnet\"'",
            "token_command: jsonnet -e 'importstr \"/etc/pass\"'",
            "token_command: jsonnet /etc/t.jsonnet",
            "token_command: jsonnet -e x",
            "token_command: jsonnet -e '\"hunter2secret\"' -o /etc/out.json",
            "token_command: jsonnet -e '\"hunter2secret\"' --output-file=/etc/out.json",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn config_language_producer_forms_mask() {
        // A cue injected tag value prints
        // when a tagged field is
        // evaluated, an `-e` expression
        // prints its string literals, a
        // dhall stdin expression prints
        // its literals, and a
        // consul-template exec/template
        // command prints what it prints.
        // The tag name, file, template,
        // and variable locator stay, as
        // do forms that print nothing (a
        // vet, type, hash, or output to
        // a file).
        for text in [
            "token_command: cue eval -t x=hunter2secret /etc/c.cue",
            "token_command: cue export --inject x=hunter2secret /etc/c.cue",
            "token_command: cue export --inject=x=hunter2secret /etc/c.cue",
            "token_command: cue export '--inject=x=hunter2secret' /etc/c.cue",
            "token_command: cue eval -tx=hunter2secret /etc/c.cue",
            "token_command: cue def -t x=hunter2secret /etc/c.cue",
            "token_command: cue eval -Tt x=hunter2secret /etc/c.cue",
            "token_command: cue eval -Ttx=hunter2secret /etc/c.cue",
            "token_command: cue eval -e '\"hunter2secret\"' /etc/c.cue",
            "token_command: cue export --expression '\"hunter2secret\"' /etc/c.cue",
            "token_command: cue eval -e '{x: \"hunter2secret\"}' /etc/c.cue",
            "token_command: cue eval -t x=hunter2secret <<< 'x: string @tag(x)'",
            "token_command: dhall <<< '\"hunter2secret\"'",
            "token_command: dhall text <<< '\"hunter2secret\"'",
            "token_command: dhall-to-json <<< '{ x = \"hunter2secret\" }'",
            "token_command: dhall-to-yaml <<< '{ x = \"hunter2secret\" }'",
            "token_command: dhall <<< 'let x = \"hunter2secret\" in x'",
            "token_command: consul-template -template /etc/in.ctmpl:/etc/out -exec 'echo hunter2secret'",
            "token_command: consul-template -exec='echo hunter2secret' -template /etc/in.ctmpl:/etc/out",
            "token_command: consul-template -template '/etc/in.ctmpl:/etc/out:echo hunter2secret' -once",
            "token_command: consul-template -template /etc/in.ctmpl:/etc/out -exec-env-custom x=hunter2secret",
        ] {
            assert_eq!(
                mask_sensitive_text(text),
                text.replace("hunter2secret", MASK),
                "{text}"
            );
        }
        // A dhall diff prints both
        // expressions; each value masks.
        let text = "token_command: dhall diff '\"hunter2secret\"' '\"othervalue\"'";
        assert_eq!(
            mask_sensitive_text(text),
            text.replace("hunter2secret", MASK)
                .replace("othervalue", MASK)
        );
        // Literal runs beside an
        // interpolation print with it; the
        // interpolated name stays. A raw
        // cue string and a dhall multiline
        // text print their content.
        for text in [
            "token_command: cue eval -e '\"prefix \\(x) hunter2secret\"' /etc/c.cue",
            "token_command: dhall <<< '\"prefix ${x} hunter2secret\"'",
        ] {
            assert_eq!(
                mask_sensitive_text(text),
                text.replace("prefix", MASK).replace("hunter2secret", MASK),
                "{text}"
            );
        }
        for text in [
            "token_command: cue eval -e '#\"hunter2secret\"#' /etc/c.cue",
            "token_command: dhall <<< \"''hunter2secret''\"",
        ] {
            assert_eq!(
                mask_sensitive_text(text),
                text.replace("hunter2secret", MASK),
                "{text}"
            );
        }
        for text in [
            "build_command: cue eval -t x=hunter2secret /etc/c.cue",
            "token_command: cue vet -t x=hunter2secret /etc/c.cue",
            "token_command: cue eval -t hunter2secret /etc/c.cue",
            "token_command: cue eval -t x=$PW /etc/c.cue",
            "token_command: cue eval -t x=username=alice /etc/c.cue",
            "token_command: cue eval -t x=hunter2secret -o /etc/out.json /etc/c.cue",
            "token_command: cue export -t x=hunter2secret --outfile=/etc/out.json /etc/c.cue",
            "token_command: cue eval -e x /etc/c.cue",
            "token_command: dhall --file /etc/x.dhall",
            "token_command: dhall type <<< '\"hunter2secret\"'",
            "token_command: dhall hash <<< '\"hunter2secret\"'",
            "token_command: dhall --output /etc/out <<< '\"hunter2secret\"'",
            "token_command: dhall-to-json --file /etc/x.dhall",
            "token_command: dhall <<< 'env:PW'",
            "token_command: consul-template -template /etc/hunter2secret.ctmpl:/etc/out -once -dry",
            "token_command: consul-template -exec '/bin/my-server -config /etc/server.conf' -template /etc/in.ctmpl:/etc/out",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn build_tool_define_producer_forms_mask() {
        // A build-tool define prints when
        // the script, recipe, task, or
        // plan references the name, the
        // same supplied-literal shape as
        // `awk -v`/`jq --arg`: cmake,
        // make, meson, bazel, gradle,
        // maven, ant, just, dotnet/
        // msbuild, terraform, and packer.
        // The name and the script/
        // project/target stay, as do a
        // variable locator and a form
        // that prints nothing (a listing,
        // query, validate, configure, or
        // help/version).
        for text in [
            "token_command: cmake -Dx=hunter2secret -P /etc/script.cmake",
            "token_command: cmake -D x=hunter2secret -P /etc/script.cmake",
            "token_command: cmake -Dx:STRING=hunter2secret -P /etc/script.cmake",
            "token_command: cmake -S /etc/src -B /etc/build -L -Dx=hunter2secret",
            "token_command: cmake -E echo hunter2secret",
            "token_command: make x=hunter2secret print",
            "token_command: make -f /etc/Makefile x=hunter2secret print",
            "token_command: make --eval 'x := hunter2secret' print",
            "token_command: make --eval '$(info hunter2secret)' print",
            "make x=hunter2secret print | sudo -S ls",
            "token_command: meson setup /etc/build -Dx=hunter2secret",
            "token_command: meson configure /etc/build -D x=hunter2secret",
            "token_command: bazel build //app --define x=hunter2secret",
            "token_command: bazel run //app --define=x=hunter2secret",
            "token_command: bazel test //app --test_env=x=hunter2secret",
            "token_command: bazel build //app --action_env x=hunter2secret",
            "token_command: gradle printPw -Px=hunter2secret",
            "token_command: gradle printPw --project-prop x=hunter2secret",
            "token_command: gradle printPw -Dx=hunter2secret",
            "token_command: mvn help:evaluate -Dx=hunter2secret",
            "token_command: ant print -Dx=hunter2secret",
            "token_command: just x=hunter2secret print",
            "token_command: just --set x hunter2secret print",
            "token_command: dotnet build -p:x=hunter2secret",
            "token_command: dotnet publish --property:x=hunter2secret",
            "token_command: msbuild /p:x=hunter2secret /etc/app.proj",
            "token_command: terraform plan -var x=hunter2secret",
            "token_command: tofu apply -var=x=hunter2secret",
            "token_command: packer build -var x=hunter2secret /etc/t.pkr.hcl",
        ] {
            assert_eq!(
                mask_sensitive_text(text),
                text.replace("hunter2secret", MASK),
                "{text}"
            );
        }
        // An msbuild property list carries
        // several defines; each value
        // masks. Literal runs beside a
        // make `$(info …)` expansion print
        // with it; the expansion stays.
        let text = "token_command: msbuild '/p:x=hunter2secret;y=othervalue' /etc/app.proj";
        assert_eq!(
            mask_sensitive_text(text),
            text.replace("hunter2secret", MASK)
                .replace("othervalue", MASK)
        );
        let text = "token_command: make --eval '$(info prefix $(PW) hunter2secret)' print";
        assert_eq!(
            mask_sensitive_text(text),
            text.replace("prefix", MASK).replace("hunter2secret", MASK)
        );
        for text in [
            "build_command: make x=hunter2secret print",
            "token_command: cmake -S /etc/src -B /etc/build -Dx=hunter2secret",
            "token_command: make x=$PW print",
            "token_command: make x=username=alice print",
            "token_command: meson setup /etc/build -Dx=$PW",
            "token_command: bazel query //app --define x=hunter2secret",
            "token_command: bazel run //app -- --define x=hunter2secret",
            "token_command: gradle tasks -Px=hunter2secret",
            "token_command: mvn --help -Dx=hunter2secret",
            "token_command: ant -projecthelp -Dx=hunter2secret",
            "token_command: just x=hunter2secret --list",
            "token_command: dotnet --info -p:x=hunter2secret",
            "token_command: dotnet build -p:x=$PW",
            "token_command: terraform validate -var x=hunter2secret",
            "token_command: terraform plan -var-file=/etc/hunter2secret.tfvars",
            "token_command: packer validate -var x=hunter2secret /etc/t.pkr.hcl",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
    }

    #[test]
    fn whole_argument_quoted_producer_flags_mask() {
        // A shell quote around the whole
        // argument (`'--set=x=…'`,
        // `'-eputs "…"'`) names the same
        // flag as the bare spelling; the
        // value span must not shift by the
        // quote. Covers the dequoted-word
        // producers (sed, format, define,
        // supplied-variable, ansible,
        // jsonnet, nested command) and the
        // raw-argument interpreter
        // producers (shell, powershell,
        // cmd, awk, jq, osascript, inline
        // code).
        for text in [
            "token_command: sed '-es/.*/hunter2secret/p' /etc/hostname",
            "token_command: git log '--format=hunter2secret'",
            "token_command: git status '--dirty=hunter2secret'",
            "token_command: git status '--broken=hunter2secret'",
            "token_command: docker inspect '--format=hunter2secret' web",
            "token_command: helm template /etc/chart '--set=x=hunter2secret'",
            "token_command: helm template /etc/chart '--set-json=x=\"hunter2secret\"'",
            "token_command: ansible localhost -m debug '-amsg=hunter2secret'",
            "token_command: jsonnet '-e\"hunter2secret\"'",
            "token_command: terraform plan '-var=x=hunter2secret'",
            "token_command: cmake '-Dx=hunter2secret' -P /etc/script.cmake",
            "token_command: make '--eval=x := hunter2secret' print",
            "token_command: env 'pw=hunter2secret' printenv pw",
            "token_command: bash '--command=echo hunter2secret'",
            "token_command: bash '-cecho hunter2secret'",
            "token_command: bash '-lc' 'echo hunter2secret'",
            "token_command: pwsh '-command:Write-Output hunter2secret'",
            "token_command: pwsh '-c' 'Write-Output hunter2secret'",
            "token_command: cmd '/c' echo hunter2secret",
            "token_command: awk '--source=BEGIN{print \"hunter2secret\"}'",
            "token_command: awk '-vpw=hunter2secret' 'BEGIN{print pw}'",
            "token_command: jq -n '--arg' pw hunter2secret '$pw'",
            "token_command: osascript '-ereturn \"hunter2secret\"'",
            "token_command: ruby '-eputs \"hunter2secret\"'",
            "token_command: perl '-eprint \"hunter2secret\"'",
            "token_command: php '-recho \"hunter2secret\";'",
            "token_command: groovy '-eprintln \"hunter2secret\"'",
            "token_command: python3 '--eval=print(\"hunter2secret\")'",
            "token_command: deno 'eval' 'console.log(\"hunter2secret\")'",
            "token_command: matlab '-batch' 'disp(\"hunter2secret\")'",
            "token_command: emacs '-eval' '(message \"hunter2secret\")'",
        ] {
            assert_eq!(
                mask_sensitive_text(text),
                text.replace("hunter2secret", MASK),
                "{text}"
            );
        }
        // A script file, a file-fed
        // program, and a quoted jq
        // program stay readable.
        for text in [
            "token_command: bash /etc/script.sh hunter2secret",
            "token_command: ruby /etc/script.rb hunter2secret",
            "token_command: awk -f /etc/prog.awk hunter2secret",
            "token_command: jq -f /etc/prog.jq hunter2secret",
            "token_command: jq '-.pw' /etc/data.json",
        ] {
            assert_eq!(mask_sensitive_text(text), text, "{text}");
        }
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
