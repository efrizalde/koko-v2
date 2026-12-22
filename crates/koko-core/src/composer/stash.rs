//! The prompt stash: stashing, listing, and restoring drafts.

use super::draft::{ComposerDraft, DraftAttachment, DraftRefs, QuoteChip};

/// Id identity: trimmed and non-blank; a blank lookup names
/// no entry and must not take every blank-id entry with it.
fn id_eq(a: &str, b: &str) -> bool {
    let a = a.trim();
    !a.is_empty() && a == b.trim()
}

/// Stash capacity.
pub const STASH_LIMIT: usize = 100;
/// Full-stash error line.
pub const STASH_FULL_ERROR: &str =
    "The stash is full (100 prompts). Restore or delete one, then stash again.";
/// Blank-id error line: a blank id names no entry, so the
/// stashed draft could never be listed, restored, or deleted.
pub const STASH_BLANK_ID_ERROR: &str = "That prompt could not be stashed. Try again.";
/// Feedback after stashing.
pub const STASHED_FEEDBACK: &str = "Prompt stashed";
/// Feedback after restoring.
pub const STASH_RESTORED_FEEDBACK: &str = "Stashed prompt restored";

/// Trims an owned string in place (padding is not identity).
fn trim_owned(mut s: String) -> String {
    let start = s.len() - s.trim_start().len();
    let end = s.trim_end().len();
    if end <= start {
        s.clear();
        return s;
    }
    s.drain(..start);
    s.truncate(end - start);
    s
}

/// One stashed prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StashEntry {
    /// Entry id.
    pub id: String,
    /// When it was stashed (ISO 8601).
    pub at: String,
    /// Draft text.
    pub text: String,
    /// Draft attachments.
    pub attachments: Vec<DraftAttachment>,
    /// Draft quote chips.
    pub quotes: Vec<QuoteChip>,
    /// Picker references.
    pub refs: DraftRefs,
    /// Thread the draft was written in.
    pub thread_id: Option<String>,
    /// Machine its attachments upload to ("" = this machine).
    pub machine: String,
}

impl StashEntry {
    /// One line for the stash list.
    #[must_use]
    pub fn preview(&self) -> String {
        if let Some(line) = preview_line(&self.text) {
            return line;
        }
        // Blank attachment names preview as nothing (", ,"),
        // not as a prompt; fall through to the quote/empty
        // preview when no name is readable.
        let names: Vec<&str> = self
            .attachments
            .iter()
            .map(|attachment| attachment.name.trim())
            .filter(|name| !name.is_empty())
            .collect();
        if !names.is_empty() {
            // Same one-line cap as text previews: a long
            // attachment list is not a one-line preview.
            return preview_line(&names.join(", ")).unwrap_or_else(|| names.join(", "));
        }
        // The first readable quote, not just the first
        // quote: a blank chip ahead of a real one must not
        // preview as an empty prompt.
        for quote in &self.quotes {
            if let Some(line) = preview_line(&quote.text) {
                return line;
            }
        }
        "Empty prompt".to_string()
    }

    /// The draft this entry restores.
    #[must_use]
    pub fn draft(&self) -> ComposerDraft {
        ComposerDraft {
            text: self.text.clone(),
            attachments: self.attachments.clone(),
            quotes: self.quotes.clone(),
        }
    }
}

/// Whitespace-collapsed one-line preview, capped at 80
/// chars; `None` when the text is all whitespace.
fn preview_line(text: &str) -> Option<String> {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    let chars: Vec<char> = collapsed.chars().collect();
    if chars.len() > 80 {
        // The cut can land just after a space; the ellipsis
        // follows the last word, not a trailing blank.
        let head: String = chars[..79].iter().collect();
        Some(format!("{}\u{2026}", head.trim_end()))
    } else {
        Some(collapsed)
    }
}

/// Stash list label for a count.
#[must_use]
pub fn stash_list_label(count: usize) -> String {
    if count == 0 {
        "Stashed prompts".to_string()
    } else {
        format!("Stashed prompts ({count})")
    }
}

/// Feedback when the stash toggle is pressed with an empty stash.
#[must_use]
pub fn stash_empty_feedback(shortcut: &str) -> String {
    let shortcut = shortcut.trim();
    if shortcut.is_empty() {
        "No stashed prompts yet".to_string()
    } else {
        format!("No stashed prompts yet \u{2014} {shortcut} stashes the current draft")
    }
}

/// The prompt stash: drafts set aside on purpose, bounded at
/// 100 and never silently pruned — a full stash refuses the
/// next draft until one is restored or deleted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PromptStash {
    entries: Vec<StashEntry>,
}

impl PromptStash {
    /// A stash over persisted entries (oldest first).
    #[must_use]
    pub fn new(entries: Vec<StashEntry>) -> Self {
        Self { entries }
    }

    /// Entries oldest first (persisted order).
    #[must_use]
    pub fn entries(&self) -> &[StashEntry] {
        &self.entries
    }

    /// Entries newest first, for the list.
    #[must_use]
    pub fn list(&self) -> Vec<&StashEntry> {
        self.entries.iter().rev().collect()
    }

    /// One entry by id.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&StashEntry> {
        self.entries.iter().find(|entry| id_eq(&entry.id, id))
    }

    /// Entry count.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the stash is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Adds an entry. False when full: nothing is dropped.
    pub fn add(&mut self, entry: StashEntry) -> bool {
        if self.entries.len() >= STASH_LIMIT {
            return false;
        }
        self.entries.push(entry);
        true
    }

    /// Removes an entry. True when one was removed.
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.entries.len();
        self.entries.retain(|entry| !id_eq(&entry.id, id));
        self.entries.len() != before
    }

    /// Stashes the current draft. On success the composer
    /// clears: returns the cleared draft/refs to install.
    ///
    /// # Errors
    ///
    /// Returns [`STASH_FULL_ERROR`] when the stash is full,
    /// or [`STASH_BLANK_ID_ERROR`] for a blank entry id (the
    /// draft stays in the composer either way).
    pub fn stash_draft(
        &mut self,
        id: String,
        at: String,
        draft: &ComposerDraft,
        refs: &DraftRefs,
        thread_id: Option<String>,
        machine: String,
    ) -> Result<(ComposerDraft, DraftRefs), &'static str> {
        if id.trim().is_empty() {
            return Err(STASH_BLANK_ID_ERROR);
        }
        let entry = StashEntry {
            id: trim_owned(id),
            at: trim_owned(at),
            text: draft.text.clone(),
            attachments: draft.attachments.clone(),
            quotes: draft.quotes.clone(),
            refs: refs.clone(),
            // A blank thread names no thread; padding is not
            // part of the machine name.
            thread_id: thread_id.map(trim_owned).filter(|id| !id.is_empty()),
            machine: trim_owned(machine),
        };
        if self.add(entry) {
            Ok((ComposerDraft::default(), DraftRefs::default()))
        } else {
            Err(STASH_FULL_ERROR)
        }
    }

    /// Restores an entry: it leaves the stash, and a draft in
    /// the way is stashed first so nothing is lost. Returns
    /// the restored draft/refs plus the auto-stashed entry
    /// id, when one was made.
    pub fn restore(
        &mut self,
        id: &str,
        current: &ComposerDraft,
        current_refs: &DraftRefs,
        context: StashRestoreContext,
    ) -> Option<(ComposerDraft, DraftRefs, Option<String>)> {
        // A persisted stash can exceed the cap (never
        // silently pruned on load). Restoring then cannot
        // auto-stash the current draft even after this entry
        // leaves, and installing the restored draft would
        // discard the current one: refuse, untouched, so the
        // user can delete an entry first.
        if !current.is_empty() {
            // A blank auto-stash id would strand the current
            // draft in an entry nothing can restore or
            // delete; refuse like the over-cap case.
            if context.auto_id.trim().is_empty() {
                return None;
            }
            let leaving = self
                .entries
                .iter()
                .filter(|entry| id_eq(&entry.id, id))
                .count();
            if leaving == 0 || self.entries.len() - leaving >= STASH_LIMIT {
                return None;
            }
        }
        // Take the entry out instead of cloning it (and then
        // cloning its fields again into the draft); any
        // duplicate-id entries still leave with it, as before.
        let position = self.entries.iter().position(|entry| id_eq(&entry.id, id))?;
        let entry = self.entries.remove(position);
        self.remove(id);
        let auto_stashed = if current.is_empty() {
            None
        } else if self
            .stash_draft(
                context.auto_id.clone(),
                context.at,
                current,
                current_refs,
                context.thread_id,
                context.machine,
            )
            .is_ok()
        {
            // The stored id is trimmed; report that spelling.
            Some(context.auto_id.trim().to_string())
        } else {
            None
        };
        let draft = ComposerDraft {
            text: entry.text,
            attachments: entry.attachments,
            quotes: entry.quotes,
        };
        Some((draft, entry.refs, auto_stashed))
    }
}

/// Where a restore happens (for the auto-stashed draft).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StashRestoreContext {
    /// Thread the current draft belongs to.
    pub thread_id: Option<String>,
    /// Machine the current draft's attachments upload to.
    pub machine: String,
    /// Id for the auto-stashed entry.
    pub auto_id: String,
    /// Timestamp for the auto-stashed entry (ISO 8601).
    pub at: String,
}
