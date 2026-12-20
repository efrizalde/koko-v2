//! The secret catch flow: scanning inserts, holding a caught
//! secret for the user's choice, and storing it privately.

use std::collections::BTreeSet;

use super::secret::{
    SECRET_MIN_INSERT, SecretMatch, assignment_before, assignment_candidate, jwt_candidate,
    pem_candidate, prefix_candidates, url_candidate,
};
use super::{byte_to_utf16, utf16_len};

/// The first secret in `text` whose value overlaps the UTF-16
/// range `[from, to)`, or None. Prefix rules decide; entropy
/// is only a second signal right after a key-like assignment.
#[must_use]
pub fn find_secret_in_range(text: &str, from: usize, to: usize) -> Option<SecretMatch> {
    secret_matches_in_range(text, from, to).into_iter().next()
}

/// Every secret in `text` overlapping `[from, to)`, earliest
/// first. Callers that skip a value (kept, or not the caught
/// one) must see past the first match: a kept secret early in
/// a paste must not mask an unkept one after it.
fn secret_matches_in_range(text: &str, from: usize, to: usize) -> Vec<SecretMatch> {
    let mut candidates = prefix_candidates(text);
    if let Some(candidate) = pem_candidate(text) {
        candidates.push(candidate);
    }
    if let Some(candidate) = jwt_candidate(text) {
        candidates.push(candidate);
    }
    if let Some(candidate) = url_candidate(text) {
        candidates.push(candidate);
    }
    if let Some(candidate) = assignment_candidate(text) {
        candidates.push(candidate);
    }
    let mut matches: Vec<SecretMatch> = Vec::new();
    for candidate in candidates {
        let value_start16 = byte_to_utf16(text, candidate.value_start);
        let value_end16 = byte_to_utf16(text, candidate.value_end);
        if value_end16 <= from || value_start16 >= to {
            continue;
        }
        let (assignment_name, assignment_start) = match candidate.assignment_start {
            Some(start) => (candidate.assignment_name.clone(), Some(start)),
            None => match assignment_before(text, candidate.value_start) {
                Some((name, start)) => (name, Some(start)),
                None => (None, None),
            },
        };
        let start_byte = assignment_start.unwrap_or(candidate.value_start);
        let mut end_byte = candidate.value_end;
        if assignment_start.is_some()
            && let Some(quote) = text[..candidate.value_start]
                .chars()
                .next_back()
                .filter(|c| *c == '"' || *c == '\'')
            && text[end_byte..].starts_with(quote)
        {
            end_byte += quote.len_utf8();
        }
        matches.push(SecretMatch {
            start: byte_to_utf16(text, start_byte),
            end: byte_to_utf16(text, end_byte),
            value_start: value_start16,
            value_end: value_end16,
            value: text[candidate.value_start..candidate.value_end].to_string(),
            provider: candidate.provider,
            name: assignment_name.unwrap_or(candidate.name),
        });
    }
    matches.sort_by(|a, b| a.start.cmp(&b.start).then(b.end.cmp(&a.end)));
    matches
}

/// The first secret anywhere in `text`.
#[must_use]
pub fn find_secret(text: &str) -> Option<SecretMatch> {
    find_secret_in_range(text, 0, utf16_len(text))
}

/// What `next` inserted compared to `previous`, as a UTF-16
/// range; None for deletions and no-ops.
#[must_use]
pub fn inserted_range(previous: &str, next: &str) -> Option<(usize, usize)> {
    let previous_chars: Vec<char> = previous.chars().collect();
    let next_chars: Vec<char> = next.chars().collect();
    let max = previous_chars.len().min(next_chars.len());
    let mut start = 0;
    while start < max && previous_chars[start] == next_chars[start] {
        start += 1;
    }
    let mut tail = 0;
    while tail < max - start
        && previous_chars[previous_chars.len() - 1 - tail]
            == next_chars[next_chars.len() - 1 - tail]
    {
        tail += 1;
    }
    let end = next_chars.len() - tail;
    if end <= start {
        return None;
    }
    let start16: usize = next_chars[..start].iter().map(|c| c.len_utf16()).sum();
    let end16: usize = next_chars[..end].iter().map(|c| c.len_utf16()).sum();
    Some((start16, end16))
}

/// A secret inserted by the edit from `previous` to `next`.
/// Small edits (typing, short pastes) are never scanned.
#[must_use]
pub fn scan_insert(previous: &str, next: &str) -> Option<SecretMatch> {
    let (start, end) = inserted_range(previous, next)?;
    if end - start < SECRET_MIN_INSERT {
        return None;
    }
    find_secret_in_range(next, start, end)
}

/// Which phase the secret strip is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretCatchPhase {
    /// "Looks like an API key." with Keep / Store.
    Detected,
    /// The name-and-file form.
    Name,
}

/// The caught-secret state above the composer. While it is
/// pending, sends and draft persistence are blocked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretCatch {
    /// The caught match.
    pub secret: SecretMatch,
    /// Strip phase.
    pub phase: SecretCatchPhase,
    /// Values the user already chose to keep as text.
    pub kept_values: BTreeSet<String>,
}

impl SecretCatch {
    /// Catches an inserted secret, unless its value was kept
    /// before. A kept value earlier in the same paste does
    /// not clear a different secret after it.
    #[must_use]
    pub fn scan(previous: &str, next: &str, kept_values: &BTreeSet<String>) -> Option<Self> {
        let (start, end) = inserted_range(previous, next)?;
        if end - start < SECRET_MIN_INSERT {
            return None;
        }
        let secret = secret_matches_in_range(next, start, end)
            .into_iter()
            .find(|m| !kept_values.contains(&m.value))?;
        Some(Self {
            secret,
            phase: SecretCatchPhase::Detected,
            kept_values: kept_values.clone(),
        })
    }

    /// Re-locates the secret after an edit; None when it left.
    /// Another secret appearing before it does not clear the
    /// strip while the caught value is still present.
    #[must_use]
    pub fn relocate(&self, text: &str) -> Option<Self> {
        let again = secret_matches_in_range(text, 0, utf16_len(text))
            .into_iter()
            .find(|m| m.value == self.secret.value)?;
        Some(Self {
            secret: again,
            phase: self.phase,
            kept_values: self.kept_values.clone(),
        })
    }

    /// "Keep as text": remember the value, clear the strip.
    #[must_use]
    pub fn keep_as_text(self) -> BTreeSet<String> {
        let mut kept = self.kept_values;
        kept.insert(self.secret.value);
        kept
    }

    /// "Store privately": open the name form.
    pub fn open_name_form(&mut self) {
        self.phase = SecretCatchPhase::Name;
    }

    /// Back from the name form to the detection line.
    pub fn cancel_name_form(&mut self) {
        self.phase = SecretCatchPhase::Detected;
    }

    /// Whether sends/persistence are blocked.
    #[must_use]
    pub fn blocks_send(&self) -> bool {
        true
    }
}

/// Env-file target check outcome (from `secrets.target`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct SecretTargetCheck {
    /// The file exists.
    pub exists: bool,
    /// Git ignores the file.
    pub ignored: bool,
    /// Git tracks the file (cannot hold a key).
    pub tracked: bool,
    /// The variable already exists there.
    pub replaces: bool,
}

impl SecretTargetCheck {
    /// Whether storing is blocked.
    #[must_use]
    pub fn blocked(&self) -> bool {
        self.tracked
    }

    /// Confirm button label.
    #[must_use]
    pub fn confirm_label(&self) -> &'static str {
        if self.replaces { "Replace" } else { "Store" }
    }

    /// Message line for the form.
    #[must_use]
    pub fn message(&self, file: &str, name: &str) -> String {
        if self.tracked {
            format!("Git tracks `{file}`, so it can't hold a key. Choose another file.")
        } else if self.replaces {
            format!("`{file}` already has {name}. Storing replaces it.")
        } else if !self.ignored {
            format!("Git doesn't ignore `{file}` yet; Koko adds it to `.gitignore`.")
        } else {
            format!("Saved to `{file}`, which Git ignores.")
        }
    }
}

/// Whether storing a secret also updated `.gitignore`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitignoreUpdate {
    /// The file was added to `.gitignore`.
    Updated,
    /// `.gitignore` already covered the file.
    Unchanged,
}

/// Feedback line after a secret is stored.
#[must_use]
pub fn secret_stored_feedback(name: &str, file: &str, gitignore: GitignoreUpdate) -> String {
    if gitignore == GitignoreUpdate::Updated {
        format!("Stored {name} in {file} and added it to .gitignore")
    } else {
        format!("Stored {name} in {file}")
    }
}
