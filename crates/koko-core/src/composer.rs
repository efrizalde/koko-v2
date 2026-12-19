//! Composer domain logic (M4): drafts, the token engine,
//! completion ranking, pending sends, the follow-up queue,
//! target/usage models, and send-enable rules.
//!
//! The composer edits plain text; recognised tokens (`@path`,
//! `@"Title"`, `$skill`, `@image1`) become wire parts only when
//! picker-backed (or catalog-backed for skills/plugins). The
//! same token scan drives editor decorations and send-time
//! assembly, so what paints as a chip is what sends as a part.

use std::collections::{BTreeMap, BTreeSet};

use koko_protocol::composer::{
    ContextUsage, PermissionMode, PromptCache, ProviderCommand, ProviderModel, ProviderStatus,
    ProviderUsage, QueuedMessage, SessionTarget, SkillInfo, SkillScope, ThreadTargetState,
    UsageLimit,
};
use koko_protocol::model::ProviderInstance;
use koko_protocol::transcript::{ContentPart, UserMessage};

use crate::find::CaseSensitivity;

/// Formats a UUID v7 (time-ordered) from a millisecond timestamp
/// and 10 random bytes. Client thread ids are v7 so the daemon
/// can order them like its own.
#[must_use]
pub fn uuid_v7(now_ms: u64, rand: [u8; 10]) -> String {
    let mut b = [0u8; 16];
    b[0..6].copy_from_slice(&now_ms.to_be_bytes()[2..8]);
    b[6] = 0x70 | (rand[0] & 0x0f);
    b[7] = rand[1];
    b[8] = 0x80 | (rand[2] & 0x3f);
    b[9..16].copy_from_slice(&rand[3..10]);
    format_uuid(&b)
}

/// Formats a UUID v4 from 16 random bytes (client message ids).
#[must_use]
pub fn uuid_v4(mut rand: [u8; 16]) -> String {
    rand[6] = 0x40 | (rand[6] & 0x0f);
    rand[8] = 0x80 | (rand[8] & 0x3f);
    format_uuid(&rand)
}

fn format_uuid(b: &[u8; 16]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(36);
    for (i, byte) in b.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Whether an id is the nil UUID (queued sends report it).
#[must_use]
pub fn is_nil_uuid(id: &str) -> bool {
    id.is_empty() || id == "00000000-0000-0000-0000-000000000000"
}

/// Length of `s` in UTF-16 code units (editor offsets).
#[must_use]
pub fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// Byte offset for a UTF-16 offset (clamped to a char boundary).
#[must_use]
pub fn utf16_to_byte(s: &str, utf16: usize) -> usize {
    let mut units = 0;
    for (byte, ch) in s.char_indices() {
        if units >= utf16 {
            return byte;
        }
        units += ch.len_utf16();
    }
    s.len()
}

/// UTF-16 offset for a byte offset (clamped to a char boundary).
#[must_use]
pub fn byte_to_utf16(s: &str, byte: usize) -> usize {
    let mut units = 0;
    for (b, ch) in s.char_indices() {
        if b >= byte {
            return units;
        }
        units += ch.len_utf16();
    }
    units
}

/// Longest quote selection a chip keeps (chars).
pub const MAX_QUOTE_CHARS: usize = 4000;
/// Quote chips one draft may hold.
pub const MAX_QUOTES: usize = 8;
/// Attachment budget per message (client-enforced).
pub const MAX_ATTACHMENTS: usize = 20;
/// Attachment byte budget per message (client-enforced).
pub const MAX_ATTACHMENT_BYTES: u64 = 100 * 1024 * 1024;
/// Single-upload cap the daemon enforces.
pub const MAX_UPLOAD_BYTES: u64 = 50 * 1024 * 1024;
/// Text pastes at or above this size become attachments.
pub const LARGE_PASTE_BYTES: usize = 32 * 1024;
/// Accepted pending sends drop after this long without their event.
pub const ACCEPTED_TTL_MS: i64 = 60_000;

/// A citation chip: text quoted from an assistant reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuoteChip {
    /// Chip id.
    pub id: String,
    /// Quoted text (capped).
    pub text: String,
    /// The selection ran past the cap and was cut.
    pub truncated: bool,
    /// Thread the quote came from.
    pub source_thread_id: String,
    /// Source message seq (jump-back target).
    pub source_seq: i64,
    /// The user's own words about the quote.
    pub comment: String,
}

impl QuoteChip {
    /// Builds a chip from a selection (None when empty).
    #[must_use]
    pub fn new(
        id: String,
        selected: &str,
        source_thread_id: String,
        source_seq: i64,
    ) -> Option<Self> {
        let trimmed = selected.trim();
        if trimmed.is_empty() {
            return None;
        }
        let (text, truncated) = if trimmed.chars().count() > MAX_QUOTE_CHARS {
            let cut: String = trimmed.chars().take(MAX_QUOTE_CHARS).collect();
            (cut.trim_end().to_string(), true)
        } else {
            (trimmed.to_string(), false)
        };
        Some(Self {
            id,
            text,
            truncated,
            source_thread_id,
            source_seq,
            comment: String::new(),
        })
    }

    /// The chip's one-line face: first line, clipped.
    #[must_use]
    pub fn preview(&self) -> String {
        let line = self
            .text
            .lines()
            .find(|l| !l.trim().is_empty())
            .map_or_default(str::trim);
        if line.chars().count() > 64 {
            let cut: String = line.chars().take(63).collect();
            format!("{cut}…")
        } else {
            line.to_string()
        }
    }

    /// The quote as sent: attribution + blockquote + comment.
    #[must_use]
    pub fn serialize(&self) -> String {
        let head = if self.truncated {
            "Quoting part of the assistant's earlier reply (selection truncated):"
        } else {
            "Quoting the assistant's earlier reply:"
        };
        let mut out = String::from(head);
        for line in self.text.lines() {
            out.push_str("\n> ");
            out.push_str(line);
        }
        let comment = self.comment.trim();
        if !comment.is_empty() {
            out.push_str("\n\n");
            out.push_str(comment);
        }
        out
    }
}

/// Upload lifecycle of one draft attachment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttachmentState {
    /// Bytes are uploading; send waits.
    Uploading,
    /// Uploaded and sendable.
    Ready,
    /// The daemon no longer has the upload; re-attach or remove.
    Stale,
    /// The upload failed; `message` says why.
    Failed(String),
}

/// One file attached to a draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftAttachment {
    /// Stable inline label (`image1`, `file2`, ...).
    pub label: String,
    /// Daemon asset id once uploaded.
    pub asset_id: Option<String>,
    /// File name.
    pub name: String,
    /// MIME type.
    pub media_type: String,
    /// Size in bytes.
    pub size: u64,
    /// Upload state.
    pub state: AttachmentState,
    /// App-local copy kept for preview/re-attach.
    pub local_path: Option<String>,
    /// Content hash for duplicate detection.
    pub content_hash: String,
}

/// How an attachment presents as an inline composer chip (#1019).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachmentKind {
    /// A picked or dropped image file.
    Image,
    /// An image pasted from the clipboard (`pasted-image.png`).
    PastedImage,
    /// A large text paste carried as a file (`pasted-text.txt`).
    PastedText,
    /// Any other picked or dropped file.
    File,
}

impl DraftAttachment {
    /// Whether this attachment renders as an image tile.
    #[must_use]
    pub fn is_image(&self) -> bool {
        self.media_type.starts_with("image/")
    }

    /// Chip kind: pasted content is named for how it arrived, not
    /// for the synthetic file name it is stored under.
    #[must_use]
    pub fn kind(&self) -> AttachmentKind {
        if self.name == "pasted-text.txt" && self.media_type.starts_with("text/") {
            AttachmentKind::PastedText
        } else if self.name == "pasted-image.png" && self.is_image() {
            AttachmentKind::PastedImage
        } else if self.is_image() {
            AttachmentKind::Image
        } else {
            AttachmentKind::File
        }
    }

    /// The chip's title: `Pasted text` / `Pasted image` for pasted
    /// content, else the file name.
    #[must_use]
    pub fn chip_title(&self) -> &str {
        match self.kind() {
            AttachmentKind::PastedText => "Pasted text",
            AttachmentKind::PastedImage => "Pasted image",
            AttachmentKind::Image | AttachmentKind::File => &self.name,
        }
    }

    /// The wire part (only meaningful when Ready).
    #[must_use]
    pub fn part(&self) -> ContentPart {
        ContentPart::Attachment {
            asset_id: self.asset_id.clone().unwrap_or_default(),
            name: self.name.clone(),
            media_type: self.media_type.clone(),
            size: self.size,
        }
    }
}

/// The next free inline label (`image1`/`file1`...). Labels stay
/// fixed while an attachment is in the draft.
#[must_use]
pub fn next_attachment_label(media_type: &str, taken: &BTreeSet<String>) -> String {
    let prefix = if media_type.starts_with("image/") {
        "image"
    } else {
        "file"
    };
    let mut index = 1;
    while taken.contains(&format!("{prefix}{index}")) {
        index += 1;
    }
    format!("{prefix}{index}")
}

/// A picked thread reference: token text + wire identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadRef {
    /// Token as it appears in the text (`@"Title"`).
    pub token: String,
    /// Referenced thread id.
    pub thread_id: String,
    /// Referenced thread title.
    pub title: String,
    /// Referenced thread's project.
    pub project_id: Option<String>,
}

/// A picked generic mention (plugin; notes/tasks later).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MentionRef {
    /// Token as it appears in the text.
    pub token: String,
    /// Mention name.
    pub name: String,
    /// Mention path (identity).
    pub path: String,
    /// Display name override.
    pub display_name: Option<String>,
}

/// Picker-backed token references for one draft. In-memory only:
/// after a restart, tokens without references stay plain text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DraftRefs {
    /// File paths picked with `@`.
    pub file_paths: BTreeSet<String>,
    /// Thread picks.
    pub thread_refs: Vec<ThreadRef>,
    /// Generic mention picks.
    pub mention_refs: Vec<MentionRef>,
}

/// One composer's draft: the persisted content (text,
/// attachments, quotes). References live in [`DraftRefs`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ComposerDraft {
    /// Editor text (raw source with tokens).
    pub text: String,
    /// Attached files.
    pub attachments: Vec<DraftAttachment>,
    /// Quote chips.
    pub quotes: Vec<QuoteChip>,
}

impl ComposerDraft {
    /// Whether the draft carries nothing (its key deletes).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.attachments.is_empty() && self.quotes.is_empty()
    }

    /// Labels currently taken by attachments.
    #[must_use]
    pub fn taken_labels(&self) -> BTreeSet<String> {
        self.attachments.iter().map(|a| a.label.clone()).collect()
    }

    /// Total attachment bytes (budget accounting).
    #[must_use]
    pub fn attachment_bytes(&self) -> u64 {
        self.attachments.iter().map(|a| a.size).sum()
    }

    /// Why adding `size` more bytes would break the budget.
    #[must_use]
    pub fn budget_refusal(&self, size: u64) -> Option<String> {
        if size > MAX_UPLOAD_BYTES {
            return Some(format!(
                "That file is over the {} MB upload limit.",
                MAX_UPLOAD_BYTES / (1024 * 1024)
            ));
        }
        if self.attachments.len() >= MAX_ATTACHMENTS {
            return Some(format!(
                "At most {MAX_ATTACHMENTS} attachments per message."
            ));
        }
        if self.attachment_bytes() + size > MAX_ATTACHMENT_BYTES {
            return Some(format!(
                "Attachments would pass the {} MB limit for one message.",
                MAX_ATTACHMENT_BYTES / (1024 * 1024)
            ));
        }
        None
    }
}

/// The token text for a thread reference (`@"Title"`, or
/// `@"Title · Project"` to disambiguate, then ` (2)` suffixes).
#[must_use]
pub fn thread_token(title: &str, project_name: Option<&str>, taken: &BTreeSet<String>) -> String {
    let label = collapse_ws(title);
    let label = if label.is_empty() {
        "Untitled".to_string()
    } else {
        label
    };
    let plain = format!("@{}", json_quote(&label));
    if !taken.contains(&plain) {
        return plain;
    }
    let project = project_name.map_or_default(collapse_ws);
    if !project.is_empty() {
        let with_project = format!("@{}", json_quote(&format!("{label} · {project}")));
        if !taken.contains(&with_project) {
            return with_project;
        }
    }
    let mut index = 2;
    loop {
        let candidate = if project.is_empty() {
            format!("@{}", json_quote(&format!("{label} ({index})")))
        } else {
            format!("@{}", json_quote(&format!("{label} ({index}) · {project}")))
        };
        if !taken.contains(&candidate) {
            return candidate;
        }
        index += 1;
    }
}

/// The token text for a mention reference (`@"Title"`).
#[must_use]
pub fn mention_token(label: &str, taken: &BTreeSet<String>) -> String {
    let label = collapse_ws(label);
    let label = if label.is_empty() {
        "Untitled".to_string()
    } else {
        label
    };
    let plain = format!("@{}", json_quote(&label));
    if !taken.contains(&plain) {
        return plain;
    }
    let mut index = 2;
    loop {
        let candidate = format!("@{}", json_quote(&format!("{label} ({index})")));
        if !taken.contains(&candidate) {
            return candidate;
        }
        index += 1;
    }
}

fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn json_quote(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| format!("\"{s}\""))
}

/// What kind of token a scan found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    /// `@image1` / `@file1` attachment label.
    Attachment,
    /// `@path` file mention.
    File,
    /// `@"Title"` thread reference.
    Thread,
    /// `@"Title"` generic mention.
    Mention,
    /// `@Name` plugin mention (catalog-backed).
    Plugin,
    /// `$name` skill (catalog-backed).
    Skill,
}

/// One recognised token in composer text (byte offsets).
#[derive(Debug, Clone)]
pub struct StructuredToken {
    /// Byte start.
    pub start: usize,
    /// Byte end (exclusive).
    pub end: usize,
    /// Token kind.
    pub kind: TokenKind,
    /// Wire part the token sends as.
    pub part: ContentPart,
}

/// Token boundary: preceded by start/whitespace, followed by
/// whitespace, sentence punctuation, or end.
fn boundary_before(text: &str, start: usize) -> bool {
    start == 0 || text[..start].ends_with(char::is_whitespace)
}

fn boundary_after(text: &str, end: usize) -> bool {
    end >= text.len()
        || text[end..].starts_with(|c: char| c.is_whitespace() || ",.;:!?".contains(c))
}

/// Finds every boundary-valid occurrence of `needle` (exact or
/// case-insensitive) in `text`.
fn find_token(text: &str, needle: &str, case: CaseSensitivity) -> Vec<(usize, usize)> {
    let case_insensitive = case == CaseSensitivity::Insensitive;
    let mut out = Vec::new();
    if needle.is_empty() || needle.len() > text.len() {
        return out;
    }
    let hay = if case_insensitive {
        text.to_lowercase()
    } else {
        text.to_string()
    };
    let needle_owned = if case_insensitive {
        needle.to_lowercase()
    } else {
        needle.to_string()
    };
    let mut from = 0;
    while let Some(pos) = hay[from..].find(&needle_owned) {
        let start = from + pos;
        let end = start + needle_owned.len();
        // Lowercasing can shift byte offsets for exotic chars;
        // only accept matches that still align on char bounds.
        if text.is_char_boundary(start)
            && text.is_char_boundary(end.min(text.len()))
            && boundary_before(text, start)
            && boundary_after(text, end)
        {
            out.push((start, end));
        }
        from = start + 1;
    }
    out
}

fn add_reference(
    references: &mut BTreeMap<String, Option<(String, TokenKind, ContentPart)>>,
    token: &str,
    identity: String,
    kind: TokenKind,
    part: ContentPart,
) {
    if token.is_empty() || identity.is_empty() {
        return;
    }
    match references.get(token) {
        None => {
            references.insert(token.to_string(), Some((identity, kind, part)));
        }
        Some(Some((existing, _, _))) if *existing == identity => {}
        Some(_) => {
            references.insert(token.to_string(), None);
        }
    }
}

/// Every recognised token in `text`, sorted by position (longest
/// first at a shared start). A token text shared by two
/// different picks is ambiguous and stays plain text.
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "single surface builder, splitting scatters it"
)]
pub fn structured_tokens(
    text: &str,
    draft: &ComposerDraft,
    refs: &DraftRefs,
    skills: &[SkillInfo],
) -> Vec<StructuredToken> {
    let mut tokens: Vec<StructuredToken> = Vec::new();
    for attachment in &draft.attachments {
        if attachment.asset_id.is_none() {
            continue;
        }
        for (start, end) in find_token(
            text,
            &format!("@{}", attachment.label),
            CaseSensitivity::Sensitive,
        ) {
            tokens.push(StructuredToken {
                start,
                end,
                kind: TokenKind::Attachment,
                part: attachment.part(),
            });
        }
    }
    // Thread + mention references, with ambiguity suppression.
    let mut references: BTreeMap<String, Option<(String, TokenKind, ContentPart)>> =
        BTreeMap::new();
    for r in &refs.thread_refs {
        add_reference(
            &mut references,
            &r.token,
            format!("thread:{}", r.thread_id),
            TokenKind::Thread,
            ContentPart::ThreadReference {
                thread_id: r.thread_id.clone(),
                title: r.title.clone(),
                project_id: r.project_id.clone(),
            },
        );
    }
    for r in &refs.mention_refs {
        add_reference(
            &mut references,
            &r.token,
            format!("mention:{}", r.path),
            TokenKind::Mention,
            ContentPart::Mention {
                name: r.name.clone(),
                path: r.path.clone(),
                display_name: r.display_name.clone(),
            },
        );
    }
    for (token, reference) in &references {
        let Some((_, kind, part)) = reference else {
            continue;
        };
        for (start, end) in find_token(text, token, CaseSensitivity::Sensitive) {
            tokens.push(StructuredToken {
                start,
                end,
                kind: *kind,
                part: part.clone(),
            });
        }
    }
    // Picked files, longest path first.
    let mut paths: Vec<&String> = refs.file_paths.iter().collect();
    paths.sort_by_key(|p| std::cmp::Reverse(p.len()));
    for path in paths {
        for (start, end) in find_token(text, &format!("@{path}"), CaseSensitivity::Sensitive) {
            tokens.push(StructuredToken {
                start,
                end,
                kind: TokenKind::File,
                part: ContentPart::FileMention { path: path.clone() },
            });
        }
    }
    // Catalog skills + plugins.
    let mut skill_map: BTreeMap<String, &SkillInfo> = BTreeMap::new();
    let mut plugin_map: BTreeMap<String, &SkillInfo> = BTreeMap::new();
    for item in skills {
        if !item.enabled || item.name.trim().is_empty() {
            continue;
        }
        if item.scope == SkillScope::Plugin {
            plugin_map.insert(item.path.clone(), item);
        } else {
            skill_map.insert(item.name.to_lowercase(), item);
        }
    }
    let mut plugin_names: Vec<(String, &SkillInfo)> = Vec::new();
    for item in plugin_map.values() {
        for alias in plugin_aliases(item) {
            plugin_names.push((alias, item));
        }
    }
    plugin_names.sort_by_key(|(alias, _)| std::cmp::Reverse(alias.len()));
    for (alias, item) in plugin_names {
        for (start, end) in find_token(text, &format!("@{alias}"), CaseSensitivity::Insensitive) {
            tokens.push(StructuredToken {
                start,
                end,
                kind: TokenKind::Plugin,
                part: ContentPart::Mention {
                    name: item.name.clone(),
                    path: item.path.clone(),
                    display_name: item.display_name.clone(),
                },
            });
        }
    }
    let mut ordered_skills: Vec<&SkillInfo> = skill_map.values().copied().collect();
    ordered_skills.sort_by_key(|s| std::cmp::Reverse(s.name.len()));
    for item in ordered_skills {
        for (start, end) in find_token(
            text,
            &format!("${}", item.name),
            CaseSensitivity::Insensitive,
        ) {
            tokens.push(StructuredToken {
                start,
                end,
                kind: TokenKind::Skill,
                part: ContentPart::Skill {
                    name: item.name.clone(),
                    path: item.path.clone(),
                },
            });
        }
    }
    tokens.sort_by(|a, b| a.start.cmp(&b.start).then(b.end.cmp(&a.end)));
    // Drop overlaps: the first (longest at a start) wins.
    let mut out: Vec<StructuredToken> = Vec::new();
    let mut covered = 0;
    for token in tokens {
        if token.start < covered {
            continue;
        }
        covered = token.end;
        out.push(token);
    }
    out
}

/// Display-name + slug aliases a plugin answers to.
#[must_use]
pub fn plugin_aliases(item: &SkillInfo) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Some(display) = &item.display_name {
        let display = display.trim();
        if !display.is_empty() {
            out.push(display.to_string());
        }
    }
    let name = item.name.trim();
    if !name.is_empty() && !out.iter().any(|a| a == name) {
        out.push(name.to_string());
    }
    out
}

/// Token ranges in UTF-16 offsets, for editor decorations.
#[must_use]
pub fn token_ranges_utf16(
    text: &str,
    draft: &ComposerDraft,
    refs: &DraftRefs,
    skills: &[SkillInfo],
) -> Vec<(usize, usize, TokenKind)> {
    structured_tokens(text, draft, refs, skills)
        .iter()
        .map(|t| {
            (
                byte_to_utf16(text, t.start),
                byte_to_utf16(text, t.end),
                t.kind,
            )
        })
        .collect()
}

/// Whether `text` holds a standalone `/name` that could be a
/// typed skill (paths like `/src/app.ts` do not count).
#[must_use]
pub fn has_typed_slash_candidate(text: &str) -> bool {
    for (i, ch) in text.char_indices() {
        if ch != '/' || !boundary_before(text, i) {
            continue;
        }
        let rest = &text[i + 1..];
        let mut chars = rest.chars();
        let Some(first) = chars.next() else { continue };
        if !first.is_ascii_alphanumeric() {
            continue;
        }
        let token_len: usize = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || ".:-".contains(*c))
            .map(char::len_utf8)
            .sum();
        if boundary_after(text, i + 1 + token_len) {
            return true;
        }
    }
    false
}

/// Converts word-bounded `/name` typed skills inside text parts
/// into skill parts (plugins never convert).
#[must_use]
pub fn convert_typed_slash_skills(
    parts: Vec<ContentPart>,
    skills: &[SkillInfo],
) -> Vec<ContentPart> {
    let mut map: BTreeMap<String, &SkillInfo> = BTreeMap::new();
    for item in skills {
        if item.enabled
            && item.scope != SkillScope::Plugin
            && !item.name.trim().is_empty()
            && !item.name.contains(char::is_whitespace)
        {
            map.insert(item.name.to_lowercase(), item);
        }
    }
    if map.is_empty() {
        return parts;
    }
    let mut out: Vec<ContentPart> = Vec::new();
    let push_text = |out: &mut Vec<ContentPart>, text: &str| {
        if text.is_empty() {
            return;
        }
        if let Some(ContentPart::Text { text: prev }) = out.last_mut() {
            prev.push_str(text);
        } else {
            out.push(ContentPart::Text {
                text: text.to_string(),
            });
        }
    };
    for part in parts {
        let ContentPart::Text { text } = part else {
            out.push(part);
            continue;
        };
        let mut last = 0;
        let mut i = 0;
        while i < text.len() {
            let ch = text[i..].chars().next().unwrap_or(' ');
            if ch == '/' && boundary_before(&text, i) {
                let rest = &text[i + 1..];
                let token_len: usize = rest
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || ".:-".contains(*c))
                    .map(char::len_utf8)
                    .sum();
                let end = i + 1 + token_len;
                if token_len > 0
                    && boundary_after(&text, end)
                    && let Some(skill) = map.get(&text[i + 1..end].to_lowercase())
                {
                    push_text(&mut out, &text[last..i]);
                    out.push(ContentPart::Skill {
                        name: skill.name.clone(),
                        path: skill.path.clone(),
                    });
                    last = end;
                    i = end;
                    continue;
                }
            }
            i += ch.len_utf8();
        }
        push_text(&mut out, &text[last..]);
    }
    out
}

/// Assembles the wire parts for a draft: quote parts lead, then
/// structured text (tokens become parts; an attachment part
/// rides directly after its first `@label`, the label text
/// staying), unmentioned attachments append, typed `/skill`
/// conversions apply last.
#[must_use]
pub fn assemble_parts(
    draft: &ComposerDraft,
    refs: &DraftRefs,
    skills: &[SkillInfo],
) -> Vec<ContentPart> {
    let mut parts: Vec<ContentPart> = Vec::new();
    if !draft.quotes.is_empty() {
        parts.push(ContentPart::Text {
            text: draft
                .quotes
                .iter()
                .map(QuoteChip::serialize)
                .collect::<Vec<_>>()
                .join("\n\n"),
        });
    }
    let value = draft.text.trim();
    let mut placed: BTreeSet<String> = BTreeSet::new();
    if !value.is_empty() {
        let tokens = structured_tokens(value, draft, refs, skills);
        let mut last = 0;
        let push_text = |parts: &mut Vec<ContentPart>, text: &str| {
            if text.is_empty() {
                return;
            }
            if let Some(ContentPart::Text { text: prev }) = parts.last_mut() {
                prev.push_str(text);
            } else {
                parts.push(ContentPart::Text {
                    text: text.to_string(),
                });
            }
        };
        for token in &tokens {
            if token.start < last {
                continue;
            }
            push_text(&mut parts, &value[last..token.start]);
            if token.kind == TokenKind::Attachment {
                push_text(&mut parts, &value[token.start..token.end]);
                if let ContentPart::Attachment { asset_id, .. } = &token.part
                    && placed.insert(asset_id.clone())
                {
                    parts.push(token.part.clone());
                }
            } else {
                parts.push(token.part.clone());
            }
            last = token.end;
        }
        push_text(&mut parts, &value[last..]);
        if parts.is_empty() {
            parts.push(ContentPart::Text {
                text: value.to_string(),
            });
        }
    }
    for attachment in &draft.attachments {
        let Some(asset_id) = &attachment.asset_id else {
            continue;
        };
        if placed.insert(asset_id.clone()) {
            parts.push(attachment.part());
        }
    }
    convert_typed_slash_skills(parts, skills)
}

/// The literal text a structured part occupies in a message
/// (edit-restore rebuilding).
#[must_use]
pub fn part_token(part: &ContentPart, project_name: Option<&str>) -> Option<String> {
    match part {
        ContentPart::ThreadReference { title, .. } => {
            Some(thread_token(title, project_name, &BTreeSet::new()))
        }
        ContentPart::Skill { name, .. } => Some(format!("${name}")),
        ContentPart::Mention {
            name, display_name, ..
        } => Some(format!("@{}", display_name.as_deref().unwrap_or(name))),
        ContentPart::FileMention { path } => Some(format!("@{path}")),
        _ => None,
    }
}

/// Rebuilds a draft + refs from sent parts (Edit on a failed
/// send, prompt recall). Attachments re-label in order; text
/// tokens already in the text keep matching by label.
#[must_use]
pub fn draft_from_parts(parts: &[ContentPart]) -> (ComposerDraft, DraftRefs) {
    let mut draft = ComposerDraft::default();
    let mut refs = DraftRefs::default();
    let mut text = String::new();
    let mut taken_tokens: BTreeSet<String> = BTreeSet::new();
    for part in parts {
        match part {
            ContentPart::Text { text: t } => text.push_str(t),
            ContentPart::FileMention { path } => {
                refs.file_paths.insert(path.clone());
                text.push('@');
                text.push_str(path);
            }
            ContentPart::ThreadReference {
                thread_id,
                title,
                project_id,
            } => {
                let token = thread_token(title, None, &taken_tokens);
                taken_tokens.insert(token.clone());
                refs.thread_refs.push(ThreadRef {
                    token: token.clone(),
                    thread_id: thread_id.clone(),
                    title: title.clone(),
                    project_id: project_id.clone(),
                });
                text.push_str(&token);
            }
            ContentPart::Skill { name, .. } => {
                text.push('$');
                text.push_str(name);
            }
            ContentPart::Mention {
                name,
                path,
                display_name,
            } => {
                let token = format!("@{}", display_name.as_deref().unwrap_or(name));
                refs.mention_refs.push(MentionRef {
                    token: token.clone(),
                    name: name.clone(),
                    path: path.clone(),
                    display_name: display_name.clone(),
                });
                text.push_str(&token);
            }
            ContentPart::Attachment {
                asset_id,
                name,
                media_type,
                size,
            } => {
                let label = next_attachment_label(media_type, &draft.taken_labels());
                draft.attachments.push(DraftAttachment {
                    label,
                    asset_id: Some(asset_id.clone()),
                    name: name.clone(),
                    media_type: media_type.clone(),
                    size: *size,
                    state: AttachmentState::Ready,
                    local_path: None,
                    content_hash: String::new(),
                });
            }
            ContentPart::Image { media_type, data } => {
                let label = next_attachment_label(media_type, &draft.taken_labels());
                draft.attachments.push(DraftAttachment {
                    label,
                    asset_id: None,
                    name: "pasted-image.png".to_string(),
                    media_type: media_type.clone(),
                    size: (data.len() * 3 / 4) as u64,
                    state: AttachmentState::Failed("Inline image needs re-attach.".to_string()),
                    local_path: None,
                    content_hash: String::new(),
                });
            }
            _ => {}
        }
    }
    draft.text = text;
    (draft, refs)
}

/// Which completion a trigger opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerKind {
    /// `@` mentions (files, threads, plugins, attachments).
    Mention,
    /// `$` skills.
    Skill,
    /// `/` commands + skills.
    Command,
}

/// `@` filter chips (notes/tasks land with their surfaces).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AtFilter {
    /// Every kind, capped per kind.
    All,
    /// Threads only.
    Threads,
    /// Files only.
    Files,
    /// Plugins only.
    Plugins,
}

/// A live completion trigger at the caret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trigger {
    /// Which completion opens.
    pub kind: TriggerKind,
    /// UTF-16 offset of the trigger character.
    pub start_utf16: usize,
    /// Query typed after the trigger character.
    pub query: String,
    /// Typed `@file:`-style filter, when present.
    pub at_filter: Option<AtFilter>,
    /// `/skill:` prefix restricts to skills.
    pub skills_only: bool,
}

/// Detects the completion trigger ending at `caret_utf16`, if
/// any. The trigger character must start a token (text start or
/// after whitespace) and the query may not contain whitespace.
#[must_use]
pub fn detect_trigger(text: &str, caret_utf16: usize) -> Option<Trigger> {
    let caret = utf16_to_byte(text, caret_utf16);
    let before = &text[..caret];
    // Token start: after the last whitespace before the caret.
    let token_start = before.rfind(char::is_whitespace).map_or(0, |i| {
        i + before[i..].chars().next().map_or(1, char::len_utf8)
    });
    let token = &before[token_start..];
    let mut chars = token.chars();
    let first = chars.next()?;
    let query = chars.as_str();
    match first {
        '@' => {
            let (at_filter, query) = parse_at_prefix(query);
            Some(Trigger {
                kind: TriggerKind::Mention,
                start_utf16: byte_to_utf16(text, token_start),
                query: query.to_string(),
                at_filter,
                skills_only: false,
            })
        }
        '$' => {
            if query.is_empty() || skill_query_valid(query) {
                Some(Trigger {
                    kind: TriggerKind::Skill,
                    start_utf16: byte_to_utf16(text, token_start),
                    query: query.to_string(),
                    at_filter: None,
                    skills_only: false,
                })
            } else {
                None
            }
        }
        '/' => {
            let (skills_only, query) = match query.strip_prefix("skill:") {
                Some(rest) => (true, rest),
                None => (false, query),
            };
            Some(Trigger {
                kind: TriggerKind::Command,
                start_utf16: byte_to_utf16(text, token_start),
                query: query.to_string(),
                at_filter: None,
                skills_only,
            })
        }
        _ => None,
    }
}

fn skill_query_valid(query: &str) -> bool {
    let mut chars = query.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || ":_-".contains(c))
}

fn parse_at_prefix(query: &str) -> (Option<AtFilter>, &str) {
    for (prefix, filter) in [
        ("file:", AtFilter::Files),
        ("files:", AtFilter::Files),
        ("thread:", AtFilter::Threads),
        ("threads:", AtFilter::Threads),
        ("plugin:", AtFilter::Plugins),
        ("plugins:", AtFilter::Plugins),
    ] {
        if let Some(rest) = query.strip_prefix(prefix) {
            return (Some(filter), rest);
        }
    }
    (None, query)
}

/// Replaces the trigger range with `token` + a trailing space,
/// returning the new text and caret (UTF-16).
#[must_use]
pub fn insert_token(
    text: &str,
    trigger: &Trigger,
    caret_utf16: usize,
    token: &str,
) -> (String, usize) {
    let start = utf16_to_byte(text, trigger.start_utf16);
    let end = utf16_to_byte(text, caret_utf16);
    let mut out = String::with_capacity(text.len() + token.len() + 1);
    out.push_str(&text[..start]);
    out.push_str(token);
    out.push(' ');
    out.push_str(&text[end..]);
    let caret = trigger.start_utf16 + utf16_len(token) + 1;
    (out, caret)
}

/// Removes one token occurrence (attached-group toggle).
#[must_use]
pub fn remove_token(text: &str, token: &str) -> String {
    if let Some((start, end)) = find_token(text, token, CaseSensitivity::Sensitive)
        .into_iter()
        .next()
    {
        let mut out = String::with_capacity(text.len());
        out.push_str(&text[..start]);
        let rest = &text[end..];
        out.push_str(rest.strip_prefix(' ').unwrap_or(rest));
        return out;
    }
    text.to_string()
}

/// Local slash commands (client-handled).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalCommand {
    /// Continue a saved session.
    Resume,
    /// Browse saved sessions.
    Sessions,
    /// Compact context.
    Compact,
    /// Start a fresh agent session.
    Clear,
    /// Start a new thread.
    New,
    /// Release the idle agent.
    Reconnect,
    /// Interrupt the running turn.
    Stop,
    /// Show agents and background processes.
    Activity,
    /// Start and coordinate helper agents.
    Agents,
    /// Attach files or images.
    Attach,
    /// Open a terminal in this thread.
    Terminal,
    /// Show the changes panel.
    Changes,
    /// Browse the project files.
    Files,
    /// Branch/commit/PR controls.
    Environment,
    /// Create a pull request.
    PullRequest,
    /// Archive this thread.
    Archive,
    /// Open settings.
    Settings,
    /// Review token usage and cost.
    Usage,
}

impl LocalCommand {
    /// Wire/display name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Resume => "resume",
            Self::Sessions => "sessions",
            Self::Compact => "compact",
            Self::Clear => "clear",
            Self::New => "new",
            Self::Reconnect => "reconnect",
            Self::Stop => "stop",
            Self::Activity => "activity",
            Self::Agents => "agents",
            Self::Attach => "attach",
            Self::Terminal => "terminal",
            Self::Changes => "changes",
            Self::Files => "files",
            Self::Environment => "environment",
            Self::PullRequest => "pr",
            Self::Archive => "archive",
            Self::Settings => "settings",
            Self::Usage => "usage",
        }
    }

    /// One-line hint shown beside the name.
    #[must_use]
    pub fn hint(self, scope: ChatScope) -> &'static str {
        match self {
            Self::Resume => "Continue a saved session",
            Self::Sessions => "Browse saved sessions",
            Self::Compact => "Compact context and keep conversation history",
            Self::Clear => "Start a fresh agent session; the transcript stays",
            Self::New => {
                if scope == ChatScope::Free {
                    "Start a new free chat"
                } else {
                    "Start a new thread in this project"
                }
            }
            Self::Reconnect => "Release the idle agent; resume history on your next message",
            Self::Stop => "Interrupt the running turn",
            Self::Activity => "Show agents and background processes",
            Self::Agents => "Start and coordinate helper agents",
            Self::Attach => "Attach files or images",
            Self::Terminal => "Open a terminal in this thread",
            Self::Changes => "Show the changes panel",
            Self::Files => "Browse the project files",
            Self::Environment => "Show branch, commit and pull request controls",
            Self::PullRequest => "Create a pull request from this thread",
            Self::Archive => "Archive this thread",
            Self::Settings => "Open settings",
            Self::Usage => "Review token usage and cost",
        }
    }

    /// Row label (capitalised name).
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Resume => "Resume",
            Self::Sessions => "Sessions",
            Self::Compact => "Compact",
            Self::Clear => "Clear",
            Self::New => "New",
            Self::Reconnect => "Reconnect",
            Self::Stop => "Stop",
            Self::Activity => "Activity",
            Self::Agents => "Agents",
            Self::Attach => "Attach",
            Self::Terminal => "Terminal",
            Self::Changes => "Changes",
            Self::Files => "Files",
            Self::Environment => "Environment",
            Self::PullRequest => "PR",
            Self::Archive => "Archive",
            Self::Settings => "Settings",
            Self::Usage => "Usage",
        }
    }
}

/// A dock panel a local command can open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockPanel {
    /// Agents and background processes.
    Activity,
    /// Helper agents.
    Agents,
    /// Changed files / diff.
    Changes,
    /// Project file explorer.
    Explorer,
}

/// What running a local command does (M5 surface routing).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalCommandAction {
    /// Open the Resume session dialog.
    OpenSessionsDialog,
    /// Compact the thread's context (`threads.compact`).
    CompactContext,
    /// Start a fresh agent session (`threads.session.clear`).
    ClearSession,
    /// Start a new draft.
    NewDraft,
    /// Release the idle agent (`threads.release`) and toast.
    ReleaseAgent,
    /// Interrupt the running turn (`threads.interrupt`).
    StopTurn,
    /// Open a dock panel.
    OpenDock(DockPanel),
    /// Open the file picker.
    AttachFiles,
    /// Create a terminal (`terminals.create`, 100×24).
    CreateTerminal,
    /// Create a pull request (`github.pr.create`).
    CreatePullRequest,
    /// Archive the thread (with the Undo toast).
    ArchiveThread,
    /// Open Settings.
    OpenSettings,
    /// Open the Usage page.
    OpenUsage,
}

impl LocalCommand {
    /// The surface action this command routes to.
    #[must_use]
    pub fn surface_action(self) -> LocalCommandAction {
        match self {
            Self::Resume | Self::Sessions => LocalCommandAction::OpenSessionsDialog,
            Self::Compact => LocalCommandAction::CompactContext,
            Self::Clear => LocalCommandAction::ClearSession,
            Self::New => LocalCommandAction::NewDraft,
            Self::Reconnect => LocalCommandAction::ReleaseAgent,
            Self::Stop => LocalCommandAction::StopTurn,
            Self::Activity => LocalCommandAction::OpenDock(DockPanel::Activity),
            Self::Agents => LocalCommandAction::OpenDock(DockPanel::Agents),
            Self::Attach => LocalCommandAction::AttachFiles,
            Self::Terminal => LocalCommandAction::CreateTerminal,
            Self::Changes | Self::Environment => LocalCommandAction::OpenDock(DockPanel::Changes),
            Self::Files => LocalCommandAction::OpenDock(DockPanel::Explorer),
            Self::PullRequest => LocalCommandAction::CreatePullRequest,
            Self::Archive => LocalCommandAction::ArchiveThread,
            Self::Settings => LocalCommandAction::OpenSettings,
            Self::Usage => LocalCommandAction::OpenUsage,
        }
    }

    /// Toast shown after the command lands, when one applies.
    #[must_use]
    pub fn completion_toast(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Reconnect => Some((
                "Agent released",
                "Your next message resumes the saved conversation.",
            )),
            Self::PullRequest => Some(("Pull request opened", "It is linked in the transcript.")),
            _ => None,
        }
    }
}

/// Terminal size `/terminal` creates.
pub const TERMINAL_COLS: u32 = 100;
/// Terminal rows `/terminal` creates.
pub const TERMINAL_ROWS: u32 = 24;

/// Names a harness may also define; its own short name prefixes
/// collisions so both stay reachable.
pub const LOCAL_COMMAND_NAMES: [&str; 17] = [
    "resume",
    "sessions",
    "clear",
    "new",
    "stop",
    "activity",
    "agents",
    "reconnect",
    "attach",
    "changes",
    "terminal",
    "files",
    "environment",
    "pr",
    "archive",
    "settings",
    "usage",
];

const CONTROL_COMMANDS: [&str; 9] = [
    "model",
    "effort",
    "fast",
    "switch",
    "new",
    "resume",
    "fork",
    "clear",
    "approvals",
];
const OMP_TERMINAL_COMMANDS: [&str; 10] = [
    "stats",
    "trace",
    "browser",
    "ssh",
    "marketplace",
    "share",
    "computer",
    "move",
    "wt",
    "fullscreen",
];

fn provider_short_name(kind: &str) -> &str {
    match kind {
        "claude-code" => "claude",
        "antigravity" => "agy",
        "grok-build" => "grok",
        other => other,
    }
}

/// Provider display label (`Claude Code`, `Codex`, ...).
#[must_use]
pub fn provider_label(kind: &str) -> String {
    match kind {
        "claude-code" => "Claude Code".to_string(),
        "codex" => "Codex".to_string(),
        "opencode" => "OpenCode".to_string(),
        "pi" => "pi".to_string(),
        "omp" => "Oh My Pi".to_string(),
        "cursor" => "Cursor".to_string(),
        "antigravity" => "Antigravity".to_string(),
        "grok-build" => "Grok Build".to_string(),
        "acp" => "ACP".to_string(),
        other => other.to_string(),
    }
}

/// Whether the provider can steer a running turn (UI gating;
/// the daemon is authoritative and may fall back to queueing).
#[must_use]
pub fn can_steer(kind: &str) -> bool {
    matches!(kind, "claude-code" | "codex" | "cursor" | "pi" | "omp")
}

/// Whether `/compact` applies to this provider.
#[must_use]
pub fn can_compact(kind: &str, has_session: bool) -> bool {
    has_session
        && matches!(
            kind,
            "codex" | "pi" | "omp" | "opencode" | "cursor" | "claude-code"
        )
}

/// ACP `$name` commands as synthetic skills (`acp://skill/...`).
#[must_use]
pub fn agent_command_skills(commands: &[ProviderCommand], provider_kind: &str) -> Vec<SkillInfo> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut out = Vec::new();
    for command in commands {
        if provider_kind != "acp" || !command.name.starts_with('$') {
            continue;
        }
        let name = command.name[1..].trim();
        if name.is_empty() || !seen.insert(name.to_lowercase()) {
            continue;
        }
        out.push(SkillInfo {
            name: name.to_string(),
            display_name: None,
            description: if command.description.is_empty() {
                None
            } else {
                Some(command.description.clone())
            },
            path: format!("acp://skill/{}", percent_encode(name)),
            scope: SkillScope::Other,
            enabled: true,
            home: None,
            plugin: None,
        });
    }
    out
}

fn percent_encode(s: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    for byte in s.bytes() {
        if byte.is_ascii_alphanumeric() || "-_.~".contains(byte as char) {
            out.push(byte as char);
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// A native command prepared for listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeCommandSpec {
    /// Display name (short-prefixed on collision).
    pub name: String,
    /// Row label.
    pub label: String,
    /// Raw invocation inserted as text.
    pub invocation: String,
    /// Description.
    pub description: String,
}

/// Filters + renames harness commands for the `/` list.
#[must_use]
pub fn native_command_specs(
    commands: &[ProviderCommand],
    provider_kind: &str,
) -> Vec<NativeCommandSpec> {
    commands
        .iter()
        .filter(|c| {
            if c.source.as_deref() == Some("skill") || CONTROL_COMMANDS.contains(&c.name.as_str()) {
                return false;
            }
            if provider_kind == "acp" && c.name.starts_with('$') {
                return false;
            }
            if provider_kind == "omp" && OMP_TERMINAL_COMMANDS.contains(&c.name.as_str()) {
                return false;
            }
            if provider_kind == "antigravity" && ["browser", "schedule"].contains(&c.name.as_str())
            {
                return false;
            }
            c.name != "compact" || (provider_kind == "omp" && !c.subcommands.is_empty())
        })
        .map(|c| {
            let name = if c.name == "compact" || LOCAL_COMMAND_NAMES.contains(&c.name.as_str()) {
                format!("{}:{}", provider_short_name(provider_kind), c.name)
            } else {
                c.name.clone()
            };
            NativeCommandSpec {
                label: command_label(&name),
                name,
                invocation: c.name.clone(),
                description: c.description.clone(),
            }
        })
        .collect()
}

fn command_label(name: &str) -> String {
    let words = name.replace(['-', '_'], " ");
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// Subsequence fuzzy score; None when `query` does not match.
/// Prefix and word-boundary hits score highest, gaps cost.
#[must_use]
pub fn fuzzy_score(query: &str, candidate: &str) -> Option<i64> {
    if query.is_empty() {
        return Some(0);
    }
    let q: Vec<char> = query.to_lowercase().chars().collect();
    let c: Vec<char> = candidate.chars().collect();
    let cl: Vec<char> = candidate.to_lowercase().chars().collect();
    let mut qi = 0;
    let mut score: i64 = 0;
    let mut prev_match: Option<usize> = None;
    for (ci, ch) in cl.iter().enumerate() {
        if qi >= q.len() {
            break;
        }
        if *ch == q[qi] {
            let mut add = 10;
            if ci == 0 {
                add += 30;
            } else if !c[ci - 1].is_alphanumeric() {
                add += 20;
            }
            if prev_match == Some(ci.wrapping_sub(1)) {
                add += 15;
            }
            if c[ci] == q[qi] {
                add += 2;
            }
            score += add;
            prev_match = Some(ci);
            qi += 1;
        } else if prev_match.is_some() {
            score -= 1;
        }
    }
    if qi == q.len() {
        Some(score - i64::try_from(c.len()).unwrap_or(i64::MAX) / 8)
    } else {
        None
    }
}

/// What picking a completion row does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompletionAction {
    /// Insert `@path` + register the file.
    File {
        /// Project-relative path.
        path: String,
    },
    /// Insert a thread token + register the reference.
    Thread {
        /// Referenced thread id.
        thread_id: String,
        /// Referenced title.
        title: String,
        /// Referenced project id.
        project_id: Option<String>,
        /// Referenced project name (token disambiguation).
        project_name: String,
    },
    /// Insert `$name` (catalog-backed).
    Skill {
        /// Skill name.
        name: String,
        /// Skill path.
        path: String,
    },
    /// Insert `@Name` (catalog-backed plugin).
    Plugin {
        /// Plugin name.
        name: String,
        /// Plugin path.
        path: String,
        /// Display name.
        display_name: Option<String>,
    },
    /// Insert `@label` for a draft attachment.
    Attachment {
        /// Attachment label.
        label: String,
    },
    /// Insert `/invocation ` as literal text.
    NativeCommand {
        /// Raw invocation name.
        invocation: String,
    },
    /// Delete the trigger text and run the local handler.
    LocalCommand(LocalCommand),
    /// Remove an already-attached token (toggle off).
    RemoveToken {
        /// Token text to remove.
        token: String,
    },
}

/// One completion row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletionItem {
    /// Section label (`Files`, `Threads`, `Skills`, ...).
    pub section: String,
    /// Row title.
    pub title: String,
    /// Muted one-line detail.
    pub detail: String,
    /// Trailing column (project / scope / `/name`).
    pub trailing: String,
    /// Icon role for the shell.
    pub icon: &'static str,
    /// Pick behavior.
    pub action: CompletionAction,
    /// Already in the draft (check + tint; pick toggles off).
    pub attached: bool,
}

/// One thread candidate for `@` mentions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadCandidate {
    /// Thread id.
    pub thread_id: String,
    /// Title.
    pub title: String,
    /// Latest-reply snippet, when known.
    pub snippet: String,
    /// Owning project id.
    pub project_id: Option<String>,
    /// Owning project name (trailing column).
    pub project_name: String,
}

const AT_KIND_CAP: usize = 3;
const COMMAND_CAP: usize = 16;

fn skill_rank(query: &str, item: &SkillInfo) -> Option<i64> {
    let by_name = fuzzy_score(query, &item.name);
    let by_display = item
        .display_name
        .as_deref()
        .and_then(|d| fuzzy_score(query, d));
    let best = match (by_name, by_display) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    };
    if best.is_some() {
        return best;
    }
    item.description
        .as_deref()
        .and_then(|d| fuzzy_score(query, d))
        .map(|s| s - 40)
}

fn skill_scope_label(item: &SkillInfo) -> &'static str {
    match item.scope {
        SkillScope::Project => "Project",
        SkillScope::Repo => "Repo",
        SkillScope::User => "User",
        SkillScope::System => "System",
        SkillScope::Admin => "Admin",
        SkillScope::App => "App",
        SkillScope::Plugin => "Plugin",
        SkillScope::Other => "Skill",
    }
}

fn skill_item(item: &SkillInfo, section: &str) -> CompletionItem {
    CompletionItem {
        section: section.to_string(),
        title: item
            .display_name
            .clone()
            .unwrap_or_else(|| item.name.clone()),
        detail: item.description.clone().unwrap_or_default(),
        trailing: if item.plugin.is_some() {
            "Plugin".to_string()
        } else {
            skill_scope_label(item).to_string()
        },
        icon: "skill",
        action: CompletionAction::Skill {
            name: item.name.clone(),
            path: item.path.clone(),
        },
        attached: false,
    }
}

/// `$` completion: enabled skills ranked by fuzzy match, the
/// agent's own first, other agents' in their own group. ACP
/// synthetic skills merge ahead of the catalog.
#[must_use]
pub fn skill_items(
    query: &str,
    skills: &[SkillInfo],
    synthetic: &[SkillInfo],
) -> Vec<CompletionItem> {
    let mut own: Vec<(i64, &SkillInfo)> = Vec::new();
    let mut other: Vec<(i64, &SkillInfo)> = Vec::new();
    for item in synthetic.iter().chain(skills.iter()) {
        if !item.enabled || item.scope == SkillScope::Plugin {
            continue;
        }
        let Some(score) = skill_rank(query, item) else {
            continue;
        };
        if item.home.is_some() {
            other.push((score, item));
        } else {
            own.push((score, item));
        }
    }
    own.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.name.cmp(&b.1.name)));
    other.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.name.cmp(&b.1.name)));
    let mut out: Vec<CompletionItem> = own.iter().map(|(_, i)| skill_item(i, "Skills")).collect();
    out.extend(other.iter().map(|(_, i)| skill_item(i, "Other agents")));
    out
}

/// Scored skill rows (own group then other-agents), for the `/`
/// list's group ranking.
fn skill_items_scored(
    query: &str,
    skills: &[SkillInfo],
    synthetic: &[SkillInfo],
) -> Vec<(i64, CompletionItem)> {
    let mut own: Vec<(i64, &SkillInfo)> = Vec::new();
    let mut other: Vec<(i64, &SkillInfo)> = Vec::new();
    for item in synthetic.iter().chain(skills.iter()) {
        if !item.enabled || item.scope == SkillScope::Plugin {
            continue;
        }
        let Some(score) = skill_rank(query, item) else {
            continue;
        };
        if item.home.is_some() {
            other.push((score, item));
        } else {
            own.push((score, item));
        }
    }
    own.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.name.cmp(&b.1.name)));
    other.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.name.cmp(&b.1.name)));
    let mut out: Vec<(i64, CompletionItem)> = own
        .iter()
        .map(|(s, i)| (*s, skill_item(i, "Skills")))
        .collect();
    out.extend(
        other
            .iter()
            .map(|(s, i)| (*s, skill_item(i, "Other agents"))),
    );
    out
}

/// Context the `/` list depends on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct CommandContext {
    /// Draft surface (no thread yet).
    pub draft: bool,
    /// Free chat (no project).
    pub free_chat: bool,
    /// `/compact` applies.
    pub can_compact: bool,
    /// `/clear` applies (daemon feature + not a subagent).
    pub can_clear: bool,
}

/// Whether completion runs in a free chat or a project thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatScope {
    /// No project: a free chat.
    Free,
    /// Inside a project thread.
    Project,
}

fn local_row(query: &str, scope: ChatScope, cmd: LocalCommand) -> Option<(i64, CompletionItem)> {
    fuzzy_score(query, cmd.name()).map(|score| {
        (
            score,
            CompletionItem {
                section: "Commands".to_string(),
                title: cmd.label().to_string(),
                detail: cmd.hint(scope).to_string(),
                trailing: format!("/{}", cmd.name()),
                icon: local_command_icon(cmd),
                action: CompletionAction::LocalCommand(cmd),
                attached: false,
            },
        )
    })
}

/// `/` completion: local commands in fixed order, native
/// commands filtered/renamed, skills merged; with a query,
/// commands and skills rank together (cap 16), the
/// better-matching group first.
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "single surface builder, splitting scatters it"
)]
pub fn command_items(
    query: &str,
    ctx: CommandContext,
    native: &[ProviderCommand],
    provider_kind: &str,
    skills: &[SkillInfo],
    synthetic: &[SkillInfo],
    skills_only: bool,
) -> Vec<CompletionItem> {
    let mut command_rows: Vec<(i64, CompletionItem)> = Vec::new();
    if !skills_only {
        let locals: Vec<LocalCommand> = if ctx.draft {
            vec![
                LocalCommand::Resume,
                LocalCommand::Sessions,
                LocalCommand::Attach,
                LocalCommand::Settings,
                LocalCommand::Usage,
            ]
        } else {
            let mut v = vec![LocalCommand::Resume, LocalCommand::Sessions];
            if ctx.can_compact {
                v.push(LocalCommand::Compact);
            }
            if ctx.can_clear {
                v.push(LocalCommand::Clear);
            }
            v
        };
        for cmd in locals {
            if let Some(row) = local_row(
                query,
                if ctx.free_chat {
                    ChatScope::Free
                } else {
                    ChatScope::Project
                },
                cmd,
            ) {
                command_rows.push(row);
            }
        }
        if !ctx.draft {
            for spec in native_command_specs(native, provider_kind) {
                if let Some(score) = fuzzy_score(query, &spec.name) {
                    command_rows.push((
                        score,
                        CompletionItem {
                            section: "Commands".to_string(),
                            title: spec.label.clone(),
                            detail: format!(
                                "{} · {}",
                                provider_label(provider_kind),
                                spec.description
                            ),
                            trailing: format!("/{}", spec.name),
                            icon: "command",
                            action: CompletionAction::NativeCommand {
                                invocation: spec.invocation.clone(),
                            },
                            attached: false,
                        },
                    ));
                }
            }
            for cmd in [
                LocalCommand::New,
                LocalCommand::Reconnect,
                LocalCommand::Stop,
                LocalCommand::Activity,
                LocalCommand::Agents,
                LocalCommand::Attach,
                LocalCommand::Terminal,
            ] {
                if let Some(row) = local_row(
                    query,
                    if ctx.free_chat {
                        ChatScope::Free
                    } else {
                        ChatScope::Project
                    },
                    cmd,
                ) {
                    command_rows.push(row);
                }
            }
            if !ctx.free_chat {
                for cmd in [
                    LocalCommand::Changes,
                    LocalCommand::Files,
                    LocalCommand::Environment,
                    LocalCommand::PullRequest,
                ] {
                    if let Some(row) = local_row(
                        query,
                        if ctx.free_chat {
                            ChatScope::Free
                        } else {
                            ChatScope::Project
                        },
                        cmd,
                    ) {
                        command_rows.push(row);
                    }
                }
            }
            for cmd in [
                LocalCommand::Archive,
                LocalCommand::Settings,
                LocalCommand::Usage,
            ] {
                if let Some(row) = local_row(
                    query,
                    if ctx.free_chat {
                        ChatScope::Free
                    } else {
                        ChatScope::Project
                    },
                    cmd,
                ) {
                    command_rows.push(row);
                }
            }
        }
    }
    let skill_rows = skill_items_scored(query, skills, synthetic);
    if query.is_empty() && !skills_only {
        // Fixed order: local commands (with natives interleaved),
        // then skills. The popover scrolls; no rank cap applies.
        let mut out: Vec<CompletionItem> = command_rows.into_iter().map(|(_, item)| item).collect();
        out.extend(skill_rows.into_iter().map(|(_, item)| item));
        return out;
    }
    let best_command = command_rows
        .iter()
        .map(|(s, _)| *s)
        .max()
        .unwrap_or(i64::MIN);
    let best_skill = skill_rows.iter().map(|(s, _)| *s).max().unwrap_or(i64::MIN);
    let mut commands: Vec<CompletionItem> = {
        let mut rows = command_rows;
        rows.sort_by_key(|r| std::cmp::Reverse(r.0));
        rows.into_iter().map(|(_, item)| item).collect()
    };
    let mut skills_sorted: Vec<CompletionItem> =
        skill_rows.into_iter().map(|(_, item)| item).collect();
    let skills_first = skills_only || best_skill > best_command;
    let mut out = if skills_first {
        skills_sorted.append(&mut commands);
        skills_sorted
    } else {
        commands.extend(skills_sorted);
        commands
    };
    out.truncate(COMMAND_CAP);
    out
}

fn local_command_icon(cmd: LocalCommand) -> &'static str {
    match cmd {
        LocalCommand::Resume | LocalCommand::Sessions => "history",
        LocalCommand::Attach => "attach",
        LocalCommand::Settings => "settings",
        LocalCommand::Usage => "chart",
        LocalCommand::Stop => "stop",
        LocalCommand::New => "compose",
        LocalCommand::Archive => "archive",
        LocalCommand::Terminal => "terminal",
        LocalCommand::Files => "folder",
        LocalCommand::PullRequest => "branch",
        _ => "command",
    }
}

/// `@` completion: attached group first (toggle off on pick),
/// then Threads / Files / Plugins sections. Under All each
/// kind caps at 3 rows; a filter shows its kind in full.
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "single surface builder, splitting scatters it"
)]
pub fn mention_items(
    query: &str,
    filter: AtFilter,
    files: &[String],
    threads: &[ThreadCandidate],
    skills: &[SkillInfo],
    draft: &ComposerDraft,
    refs: &DraftRefs,
) -> Vec<CompletionItem> {
    let mut out: Vec<CompletionItem> = Vec::new();
    // Attached group: items already in the draft lead.
    for attachment in &draft.attachments {
        let token = format!("@{}", attachment.label);
        let in_text = !find_token(&draft.text, &token, CaseSensitivity::Sensitive).is_empty();
        if in_text {
            out.push(CompletionItem {
                section: "Attached".to_string(),
                title: attachment.name.clone(),
                detail: token.clone(),
                trailing: attachment.label.clone(),
                icon: if attachment.is_image() {
                    "image"
                } else {
                    "file"
                },
                action: CompletionAction::RemoveToken { token },
                attached: true,
            });
        }
    }
    for r in &refs.thread_refs {
        if !find_token(&draft.text, &r.token, CaseSensitivity::Sensitive).is_empty() {
            out.push(CompletionItem {
                section: "Attached".to_string(),
                title: r.title.clone(),
                detail: String::new(),
                trailing: String::new(),
                icon: "thread",
                action: CompletionAction::RemoveToken {
                    token: r.token.clone(),
                },
                attached: true,
            });
        }
    }
    for path in &refs.file_paths {
        let token = format!("@{path}");
        if !find_token(&draft.text, &token, CaseSensitivity::Sensitive).is_empty() {
            out.push(CompletionItem {
                section: "Attached".to_string(),
                title: path.clone(),
                detail: String::new(),
                trailing: String::new(),
                icon: "file",
                action: CompletionAction::RemoveToken { token },
                attached: true,
            });
        }
    }
    let cap = |n: usize| {
        if filter == AtFilter::All {
            n.min(AT_KIND_CAP)
        } else {
            n
        }
    };
    if matches!(filter, AtFilter::All | AtFilter::Threads) {
        for candidate in threads.iter().take(cap(threads.len())) {
            out.push(CompletionItem {
                section: "Threads".to_string(),
                title: candidate.title.clone(),
                detail: candidate.snippet.clone(),
                trailing: candidate.project_name.clone(),
                icon: "thread",
                action: CompletionAction::Thread {
                    thread_id: candidate.thread_id.clone(),
                    title: candidate.title.clone(),
                    project_id: candidate.project_id.clone(),
                    project_name: candidate.project_name.clone(),
                },
                attached: false,
            });
        }
    }
    if matches!(filter, AtFilter::All | AtFilter::Files) {
        for path in files.iter().take(cap(files.len())) {
            out.push(CompletionItem {
                section: "Files".to_string(),
                title: path.clone(),
                detail: String::new(),
                trailing: String::new(),
                icon: "file",
                action: CompletionAction::File { path: path.clone() },
                attached: false,
            });
        }
        // Draft attachments are @-addressable too.
        for attachment in &draft.attachments {
            let token = format!("@{}", attachment.label);
            if find_token(&draft.text, &token, CaseSensitivity::Sensitive).is_empty()
                && fuzzy_score(query, &attachment.label).is_some()
            {
                out.push(CompletionItem {
                    section: "Files".to_string(),
                    title: attachment.name.clone(),
                    detail: token,
                    trailing: attachment.label.clone(),
                    icon: if attachment.is_image() {
                        "image"
                    } else {
                        "file"
                    },
                    action: CompletionAction::Attachment {
                        label: attachment.label.clone(),
                    },
                    attached: false,
                });
            }
        }
    }
    if matches!(filter, AtFilter::All | AtFilter::Plugins) {
        let mut plugins: Vec<(i64, &SkillInfo)> = skills
            .iter()
            .filter(|s| s.enabled && s.scope == SkillScope::Plugin)
            .filter_map(|s| skill_rank(query, s).map(|score| (score, s)))
            .collect();
        plugins.sort_by_key(|r| std::cmp::Reverse(r.0));
        for (_, item) in plugins.iter().take(cap(plugins.len())) {
            out.push(CompletionItem {
                section: "Plugins".to_string(),
                title: item
                    .display_name
                    .clone()
                    .unwrap_or_else(|| item.name.clone()),
                detail: item.description.clone().unwrap_or_default(),
                trailing: "Plugin".to_string(),
                icon: "plugin",
                action: CompletionAction::Plugin {
                    name: item.name.clone(),
                    path: item.path.clone(),
                    display_name: item.display_name.clone(),
                },
                attached: false,
            });
        }
    }
    out
}

/// Delivery route for one submit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// `threads.send` on an idle thread.
    Send,
    /// `threads.steer` into the running turn.
    Steer,
    /// `queue.add` for after the turn settles.
    Queue,
}

/// Picks the delivery route: idle → send; running → steer when
/// the user asked and the provider can, else queue.
#[must_use]
pub fn delivery_for(running: bool, steer_requested: bool, provider_kind: &str) -> Delivery {
    if !running {
        Delivery::Send
    } else if steer_requested && can_steer(provider_kind) {
        Delivery::Steer
    } else {
        Delivery::Queue
    }
}

/// Lifecycle of one optimistic send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingState {
    /// The RPC is in flight.
    Sending,
    /// The daemon accepted; waiting for the real event.
    Accepted {
        /// When acceptance landed (monotonic ms).
        at_ms: i64,
    },
    /// Waiting for a machine (outbox; single-machine M4 keeps
    /// the rendering state only).
    Waiting {
        /// Machine display name.
        machine: String,
    },
    /// Delivery failed; Retry/Edit are offered.
    Failed {
        /// Failure line (problem text).
        message: String,
    },
}

/// One optimistic send awaiting its real event.
#[derive(Debug, Clone)]
pub struct PendingSend {
    /// Client message id (the daemon echoes it).
    pub message_id: String,
    /// Owning thread (client id for optimistic creates).
    pub thread_id: String,
    /// Parts as sent (Edit restores from these).
    pub parts: Vec<ContentPart>,
    /// Lifecycle state.
    pub state: PendingState,
    /// Route taken.
    pub delivery: Delivery,
    /// Created at (monotonic ms).
    pub created_ms: i64,
}

impl PendingSend {
    /// The failure line shown under the bubble.
    #[must_use]
    pub fn failure_line(&self) -> Option<String> {
        match &self.state {
            PendingState::Failed { message } => Some(format!("{message} Your message is saved.")),
            _ => None,
        }
    }

    /// Plain text of the pending message (recall + rendering).
    #[must_use]
    pub fn text(&self) -> String {
        self.parts
            .iter()
            .filter_map(|p| match p {
                ContentPart::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("")
    }
}

/// Pending sends for all threads, folded by client message id.
#[derive(Debug, Clone, Default)]
pub struct PendingSends {
    /// Sends in creation order.
    pub sends: Vec<PendingSend>,
}

impl PendingSends {
    /// Adds a send (replacing a same-id retry).
    pub fn add(&mut self, send: PendingSend) {
        self.sends.retain(|s| s.message_id != send.message_id);
        self.sends.push(send);
    }

    /// Marks a send accepted.
    pub fn accept(&mut self, message_id: &str, at_ms: i64) {
        if let Some(send) = self.sends.iter_mut().find(|s| s.message_id == message_id) {
            send.state = PendingState::Accepted { at_ms };
        }
    }

    /// Marks a send failed.
    pub fn fail(&mut self, message_id: &str, message: String) {
        if let Some(send) = self.sends.iter_mut().find(|s| s.message_id == message_id) {
            send.state = PendingState::Failed { message };
        }
    }

    /// Drops a send (its real event arrived, or Edit consumed it).
    pub fn remove(&mut self, message_id: &str) {
        self.sends.retain(|s| s.message_id != message_id);
    }

    /// Drops accepted sends whose event never arrived (60s TTL).
    pub fn expire(&mut self, now_ms: i64) {
        self.sends.retain(|s| match s.state {
            PendingState::Accepted { at_ms } => now_ms - at_ms < ACCEPTED_TTL_MS,
            _ => true,
        });
    }

    /// Sends belonging to one thread, in order.
    #[must_use]
    pub fn for_thread<'a>(&'a self, thread_id: &'a str) -> Vec<&'a PendingSend> {
        self.sends
            .iter()
            .filter(|s| s.thread_id == thread_id)
            .collect()
    }

    /// The send with this id, when present.
    #[must_use]
    pub fn get(&self, message_id: &str) -> Option<&PendingSend> {
        self.sends.iter().find(|s| s.message_id == message_id)
    }
}

/// The follow-up queue for the open thread.
#[derive(Debug, Clone, Default)]
pub struct QueueState {
    /// Queued messages in delivery order.
    pub items: Vec<QueuedMessage>,
    /// Message being edited in the composer, when any.
    pub editing: Option<String>,
}

impl QueueState {
    /// Replaces from `queue.list`.
    pub fn replace(&mut self, messages: Vec<QueuedMessage>) {
        self.items = messages;
    }

    /// Folds `message_queued` / `message_queue_updated`.
    pub fn upsert(&mut self, message: QueuedMessage) {
        if let Some(existing) = self.items.iter_mut().find(|m| m.id == message.id) {
            *existing = message;
        } else {
            self.items.push(message);
        }
    }

    /// Folds `message_removed`.
    pub fn remove(&mut self, message_id: &str) {
        self.items.retain(|m| m.id != message_id);
        if self.editing.as_deref() == Some(message_id) {
            self.editing = None;
        }
    }

    /// Plain text of one queued message (tray rows).
    #[must_use]
    pub fn item_text(message: &QueuedMessage) -> String {
        message
            .message
            .parts
            .iter()
            .filter_map(|p| match p {
                ContentPart::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("")
    }
}

/// Merged provider-usage projection for the context ring.
#[derive(Debug, Clone, Default)]
pub struct UsageProjection {
    /// Context occupancy.
    pub context: Option<ContextUsage>,
    /// Rate-limit windows.
    pub limits: Vec<UsageLimit>,
    /// Prompt-cache warmth.
    pub prompt_cache: Option<PromptCache>,
}

/// Ring tone by pressure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RingTone {
    /// Comfortable.
    Normal,
    /// ≥80% somewhere.
    Warning,
    /// ≥95% somewhere.
    Critical,
}

impl UsageProjection {
    /// Seeds from a snapshot usage value.
    pub fn seed(&mut self, usage: &ProviderUsage) {
        self.context = usage.context;
        self.limits = usage.limits.clone().unwrap_or_default();
        self.prompt_cache.clone_from(&usage.prompt_cache);
    }

    /// Merges a live update: context/cache replace when present;
    /// limits merge per window (by `window_minutes`, else name).
    pub fn merge(&mut self, usage: &ProviderUsage) {
        if usage.context.is_some() {
            self.context = usage.context;
        }
        if usage.prompt_cache.is_some() {
            self.prompt_cache.clone_from(&usage.prompt_cache);
        }
        if let Some(limits) = &usage.limits {
            for limit in limits {
                let slot = self.limits.iter_mut().find(|existing| {
                    match (existing.window_minutes, limit.window_minutes) {
                        (Some(a), Some(b)) => a == b,
                        _ => existing.name == limit.name,
                    }
                });
                match slot {
                    Some(existing) => *existing = limit.clone(),
                    None => self.limits.push(limit.clone()),
                }
            }
        }
    }

    /// Session transition: nothing carries over.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Session cleared / context rotated: context + cache go.
    pub fn clear_context(&mut self) {
        self.context = None;
        self.prompt_cache = None;
    }

    /// Context percent (None without a usable window).
    #[must_use]
    pub fn context_percent(&self) -> Option<f64> {
        let context = self.context?;
        if context.window_tokens == 0 {
            return None;
        }
        #[allow(clippy::cast_precision_loss, reason = "display-only magnitude")]
        Some(context.used_tokens as f64 / context.window_tokens as f64 * 100.0)
    }

    /// Whether the ring renders at all.
    #[must_use]
    pub fn has_data(&self) -> bool {
        self.context.is_some() || self.prompt_cache.is_some() || !self.limits.is_empty()
    }

    /// Tone from the worst pressure (context or any limit).
    #[must_use]
    pub fn tone(&self) -> RingTone {
        let mut worst = self.context_percent().unwrap_or(0.0);
        for limit in &self.limits {
            worst = worst.max(limit.used_percent);
        }
        if worst >= 95.0 {
            RingTone::Critical
        } else if worst >= 80.0 {
            RingTone::Warning
        } else {
            RingTone::Normal
        }
    }
}

/// The composer's resolved target for one surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComposerTarget {
    /// Harness + account.
    pub provider: ProviderInstance,
    /// Model selector (None = agent default).
    pub model: Option<String>,
    /// Effort value (None = default).
    pub effort: Option<String>,
    /// Effective permission mode.
    pub mode: PermissionMode,
    /// Mode change waiting for settle.
    pub pending_mode: Option<PermissionMode>,
    /// The thread pins an explicit account.
    pub account_override: bool,
    /// Latest turn was cut by an account limit.
    pub quota_limited: bool,
    /// Resolved account cannot run here.
    pub account_unavailable: bool,
    /// One-tap alternative account while limited.
    pub suggested_account: Option<String>,
}

impl Default for ComposerTarget {
    fn default() -> Self {
        Self {
            provider: ProviderInstance {
                kind: "claude-code".to_string(),
                instance: "default".to_string(),
            },
            model: None,
            effort: None,
            mode: PermissionMode::Supervised,
            pending_mode: None,
            account_override: false,
            quota_limited: false,
            account_unavailable: false,
            suggested_account: None,
        }
    }
}

impl ComposerTarget {
    /// Builds from a `threads.target.get` state.
    #[must_use]
    pub fn from_state(state: &ThreadTargetState) -> Self {
        Self {
            provider: state.target.provider.clone(),
            model: state.target.model.clone(),
            effort: state.target.effort.clone(),
            mode: state.effective_permission_mode,
            pending_mode: state.pending_permission_mode,
            account_override: state.account_override,
            quota_limited: state.quota_limited,
            account_unavailable: state.account_unavailable,
            suggested_account: state.suggested_account.clone(),
        }
    }

    /// The wire target for `threads.target.set` / create.
    #[must_use]
    pub fn session_target(&self) -> SessionTarget {
        SessionTarget {
            provider: self.provider.clone(),
            model: self.model.clone(),
            effort: self.effort.clone(),
        }
    }
}

/// Finds the catalog model a selector names (by id or alias).
#[must_use]
pub fn find_model<'a>(
    status: &'a ProviderStatus,
    selector: Option<&str>,
) -> Option<&'a ProviderModel> {
    let selector = selector?;
    status
        .models
        .iter()
        .find(|m| m.id == selector || m.resolved_id.as_deref() == Some(selector))
        .or_else(|| {
            status
                .models
                .iter()
                .find(|m| m.variants.iter().any(|v| v.id == selector))
        })
}

/// The catalog default model, when the catalog marks one.
#[must_use]
pub fn default_model(status: &ProviderStatus) -> Option<&ProviderModel> {
    status
        .models
        .iter()
        .find(|m| m.is_default)
        .or_else(|| status.models.first())
}

/// The model the chip resolves to: the explicit pick, else the
/// catalog-marked default. No first-model fallback — an unmarked
/// catalog leaves the chip on the provider name.
#[must_use]
pub fn resolved_model<'a>(
    status: &'a ProviderStatus,
    selector: Option<&str>,
) -> Option<&'a ProviderModel> {
    find_model(status, selector).or_else(|| status.models.iter().find(|m| m.is_default))
}

/// Efforts the target can pick: variant → model → status.
#[must_use]
pub fn effort_options(
    status: &ProviderStatus,
    model: Option<&ProviderModel>,
    selector: Option<&str>,
) -> Vec<String> {
    if let (Some(model), Some(selector)) = (model, selector)
        && let Some(variant) = model.variants.iter().find(|v| v.id == selector)
        && !variant.efforts.is_empty()
    {
        return variant.efforts.clone();
    }
    if let Some(model) = model
        && !model.efforts.is_empty()
    {
        return model.efforts.clone();
    }
    status.supported_efforts.clone()
}

/// Default effort for a model pick: keep the current effort
/// when the new model offers it, else the model's default.
#[must_use]
pub fn preserved_effort(
    current: Option<&str>,
    status: &ProviderStatus,
    model: &ProviderModel,
) -> Option<String> {
    let options = effort_options(status, Some(model), Some(&model.id));
    if let Some(current) = current
        && options.iter().any(|o| o == current)
    {
        return Some(current.to_string());
    }
    model
        .default_effort
        .clone()
        .or_else(|| options.first().cloned())
}

/// Effort display label (`xhigh` → `X-High`).
#[must_use]
pub fn effort_label(effort: &str) -> String {
    if effort == "xhigh" {
        return "X-High".to_string();
    }
    let mut chars = effort.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// Permission-mode picker row copy.
#[must_use]
pub fn permission_mode_label(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::Supervised | PermissionMode::Unknown => "Ask for approval",
        PermissionMode::AcceptEdits => "Approve edits",
        PermissionMode::Auto => "Approve for me",
        PermissionMode::FullAccess => "Full access",
    }
}

/// Clamps a mode to what a provider supports (draft default).
#[must_use]
pub fn clamp_permission_mode(
    mode: PermissionMode,
    status: Option<&ProviderStatus>,
) -> PermissionMode {
    let Some(status) = status else {
        return mode;
    };
    if status.supported_permission_modes.is_empty()
        || status.supported_permission_modes.contains(&mode)
    {
        mode
    } else {
        status.supported_permission_modes[0]
    }
}

/// Outcome of picking a permission mode for a thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PermissionPick {
    /// The mode in force after the pick, as far as the client knows:
    /// a change made mid-turn stays pending on the daemon, so the
    /// effective mode does not move until the daemon applies it.
    pub effective: PermissionMode,
    /// The mode waiting to apply at the next turn boundary, if any.
    pub pending: Option<PermissionMode>,
    /// The mode to send in `threads.update`, if the pick changes
    /// anything. Re-picking the effective mode while a change is
    /// pending sends it again: that is how the daemon cancels the
    /// pending change. Re-picking with nothing pending sends nothing.
    pub send: Option<PermissionMode>,
    /// This pick cancels a pending change.
    pub cancels_pending: bool,
}

/// Resolves a permission-mode pick against the effective and pending
/// modes. The daemon applies a mid-turn change at the next turn
/// boundary and cancels it when the current mode is restored before
/// then; the client mirrors that instead of optimistically showing
/// the picked mode as already in force.
#[must_use]
pub fn permission_pick(
    effective: PermissionMode,
    pending: Option<PermissionMode>,
    picked: PermissionMode,
) -> PermissionPick {
    if picked == effective {
        PermissionPick {
            effective,
            pending: None,
            send: pending.map(|_| picked),
            cancels_pending: pending.is_some(),
        }
    } else if pending == Some(picked) {
        PermissionPick {
            effective,
            pending,
            send: None,
            cancels_pending: false,
        }
    } else {
        PermissionPick {
            effective,
            pending: Some(picked),
            send: Some(picked),
            cancels_pending: false,
        }
    }
}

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

impl SecretMatch {
    /// Detection strip second line.
    #[must_use]
    pub fn detected_line(&self, has_workspace: bool) -> String {
        if has_workspace {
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
        let end_byte = utf16_to_byte(text, self.end);
        let token = self.stored_token(name);
        let lead = if start_byte > 0 && !text[..start_byte].ends_with(|c: char| c.is_whitespace()) {
            " "
        } else {
            ""
        };
        let trail = if text[end_byte..].starts_with(|c: char| c.is_whitespace()) {
            ""
        } else {
            " "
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
    if lower.contains("://") || value.starts_with(['~', '.', '\\']) {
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
    let mut previous: Option<char> = None;
    for ch in raw.chars() {
        if ch.is_ascii_uppercase()
            && previous.is_some_and(|prev| prev.is_ascii_lowercase() || prev.is_ascii_digit())
        {
            spaced.push('_');
        }
        spaced.push(ch);
        previous = Some(ch);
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
        Some(format!("_{name}"))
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

struct SecretCandidate {
    value_start: usize,
    value_end: usize,
    provider: &'static str,
    name: String,
    assignment_start: Option<usize>,
    assignment_name: Option<String>,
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
fn assignment_before(text: &str, at: usize) -> Option<(Option<String>, usize)> {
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
    {
        start = window_start + export_at;
    }
    let name = to_env_name(raw).filter(|name| !generic_env_name(name));
    Some((name, start))
}

fn prefix_candidates(text: &str) -> Vec<SecretCandidate> {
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
            && rest[3..].starts_with('_')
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
        && rest[4..].starts_with('-')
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
            && text[index + 4..end].chars().all(is_token_char)
            && text[end..].chars().next().is_none_or(|c| !is_token_char(c))
        {
            push(index, end, "Google", "GOOGLE_API_KEY");
        }
    }
}

fn pem_candidate(text: &str) -> Option<SecretCandidate> {
    let begin = text.find("-----BEGIN ")?;
    let header_end = text[begin..].find("PRIVATE KEY-----")? + begin + "PRIVATE KEY-----".len();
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

fn jwt_candidate(text: &str) -> Option<SecretCandidate> {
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
        if segments.len() == 3
            && segments[0].len() >= 13
            && segments[1].starts_with("eyJ")
            && segments[1].len() >= 13
            && segments[2].len() >= 10
            && cursor - index >= 100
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
    let decoded = percent_decode(password);
    let lower = decoded.to_lowercase();
    matches!(
        lower.as_str(),
        "password"
            | "passwd"
            | "pass"
            | "secret"
            | "changeme"
            | "change-me"
            | "example"
            | "redacted"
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

fn url_candidate(text: &str) -> Option<SecretCandidate> {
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
        let url_len = rest
            .char_indices()
            .find(|(_, c)| c.is_whitespace())
            .map_or(rest.len(), |(index, _)| index);
        let url = &rest[..url_len];
        let Some(at) = url.rfind('@') else { continue };
        let Some(colon) = url[..at].find(':') else {
            continue;
        };
        let password = &url[colon + 1..at];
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

fn assignment_candidate(text: &str) -> Option<SecretCandidate> {
    const SUFFIXES: [&str; 7] = [
        "KEY",
        "TOKEN",
        "SECRET",
        "PASSWORD",
        "PASSWD",
        "CREDENTIAL",
        "CREDENTIALS",
    ];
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
        let upper = raw_name.to_uppercase();
        if !SUFFIXES.iter().any(|suffix| upper.ends_with(suffix)) {
            continue;
        }
        let mut cursor = index + name_len;
        cursor += text[cursor..]
            .char_indices()
            .find(|(_, c)| !c.is_whitespace())
            .map_or(text.len() - cursor, |(offset, _)| offset);
        let Some(separator) = text[cursor..].chars().next() else {
            continue;
        };
        if separator != '=' && separator != ':' {
            continue;
        }
        cursor += separator.len_utf8();
        cursor += text[cursor..]
            .char_indices()
            .find(|(_, c)| !c.is_whitespace())
            .map_or(text.len() - cursor, |(offset, _)| offset);
        let quote = text[cursor..]
            .chars()
            .next()
            .filter(|c| *c == '"' || *c == '\'');
        let value_start = cursor + quote.map_or(0, char::len_utf8);
        let value_end = consume_token(text, value_start, |c| {
            !c.is_whitespace() && c != '"' && c != '\''
        });
        let value = &text[value_start..value_end];
        if value.len() < 32 || !secret_looks_random(value) {
            continue;
        }
        let name = to_env_name(raw_name).unwrap_or_else(|| "API_KEY".to_string());
        return Some(SecretCandidate {
            value_start,
            value_end,
            provider: "a key",
            name: name.clone(),
            assignment_start: Some(index),
            assignment_name: Some(name),
        });
    }
    None
}

/// The first secret in `text` whose value overlaps the UTF-16
/// range `[from, to)`, or None. Prefix rules decide; entropy
/// is only a second signal right after a key-like assignment.
#[must_use]
pub fn find_secret_in_range(text: &str, from: usize, to: usize) -> Option<SecretMatch> {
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
    matches.into_iter().next()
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
    /// Catches an inserted secret, unless its value was kept before.
    #[must_use]
    pub fn scan(previous: &str, next: &str, kept_values: &BTreeSet<String>) -> Option<Self> {
        let secret = scan_insert(previous, next)?;
        if kept_values.contains(&secret.value) {
            return None;
        }
        Some(Self {
            secret,
            phase: SecretCatchPhase::Detected,
            kept_values: kept_values.clone(),
        })
    }

    /// Re-locates the secret after an edit; None when it left.
    #[must_use]
    pub fn relocate(&self, text: &str) -> Option<Self> {
        let again = find_secret(text)?;
        if again.value != self.secret.value {
            return None;
        }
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

/// Feedback line after a secret is stored.
#[must_use]
pub fn secret_stored_feedback(name: &str, file: &str, gitignore_updated: bool) -> String {
    if gitignore_updated {
        format!("Stored {name} in {file} and added it to .gitignore")
    } else {
        format!("Stored {name} in {file}")
    }
}

/// Stash capacity.
pub const STASH_LIMIT: usize = 100;
/// Full-stash error line.
pub const STASH_FULL_ERROR: &str =
    "The stash is full (100 prompts). Restore or delete one, then stash again.";
/// Feedback after stashing.
pub const STASHED_FEEDBACK: &str = "Prompt stashed";
/// Feedback after restoring.
pub const STASH_RESTORED_FEEDBACK: &str = "Stashed prompt restored";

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
        let collapsed = self.text.split_whitespace().collect::<Vec<_>>().join(" ");
        if !collapsed.is_empty() {
            let chars: Vec<char> = collapsed.chars().collect();
            if chars.len() > 80 {
                let head: String = chars[..79].iter().collect();
                return format!("{head}\u{2026}");
            }
            return collapsed;
        }
        if !self.attachments.is_empty() {
            return self
                .attachments
                .iter()
                .map(|attachment| attachment.name.clone())
                .collect::<Vec<_>>()
                .join(", ");
        }
        if let Some(quote) = self.quotes.first() {
            let collapsed = quote.text.split_whitespace().collect::<Vec<_>>().join(" ");
            if !collapsed.is_empty() {
                return collapsed;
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
    format!("No stashed prompts yet \u{2014} {shortcut} stashes the current draft")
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
        self.entries.iter().find(|entry| entry.id == id)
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
        self.entries.retain(|entry| entry.id != id);
        self.entries.len() != before
    }

    /// Stashes the current draft. On success the composer
    /// clears: returns the cleared draft/refs to install.
    ///
    /// # Errors
    ///
    /// Returns [`STASH_FULL_ERROR`] when the stash is full.
    pub fn stash_draft(
        &mut self,
        id: String,
        at: String,
        draft: &ComposerDraft,
        refs: &DraftRefs,
        thread_id: Option<String>,
        machine: String,
    ) -> Result<(ComposerDraft, DraftRefs), &'static str> {
        let entry = StashEntry {
            id,
            at,
            text: draft.text.clone(),
            attachments: draft.attachments.clone(),
            quotes: draft.quotes.clone(),
            refs: refs.clone(),
            thread_id,
            machine,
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
        let entry = self.get(id)?.clone();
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
            Some(context.auto_id)
        } else {
            None
        };
        Some((entry.draft(), entry.refs.clone(), auto_stashed))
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

/// Why send is disabled, in the reference's words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendGate {
    /// Whether submit may proceed.
    pub enabled: bool,
    /// Tooltip reason when disabled.
    pub reason: Option<String>,
}

/// Inputs to the send gate.
#[derive(Debug, Clone, Copy, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)]
pub struct SendGateInputs {
    /// A caught secret awaits the user's choice.
    pub secret_pending: bool,
    /// The link is live.
    pub connected: bool,
    /// The surface is read-only (subagent mirror etc.).
    pub read_only: bool,
    /// A send is already in flight.
    pub sending: bool,
    /// Uploads in flight.
    pub uploading: usize,
    /// A stale attachment is present.
    pub stale: bool,
    /// Draft is empty (text + attachments + quotes).
    pub empty: bool,
    /// Empty sends allowed (attached task).
    pub allow_empty: bool,
    /// Current mode is unsupported by the provider.
    pub permission_unsupported: bool,
    /// External disable reason (waiting-for-machine etc.).
    pub external_reason: Option<&'static str>,
}

/// The send gate, reasons in the reference's priority order.
#[must_use]
pub fn send_gate(inputs: SendGateInputs) -> SendGate {
    let reason = if inputs.secret_pending {
        Some(SECRET_GATE_REASON.to_string())
    } else if !inputs.connected {
        Some("Reconnect to send a message.".to_string())
    } else if inputs.read_only {
        Some("This conversation is read-only.".to_string())
    } else if let Some(external) = inputs.external_reason {
        Some(external.to_string())
    } else if inputs.permission_unsupported {
        Some("Choose a permission mode supported by this agent.".to_string())
    } else if inputs.sending {
        Some("Sending…".to_string())
    } else if inputs.uploading > 0 {
        Some("Wait for attachments to finish uploading.".to_string())
    } else if inputs.stale {
        Some("Re-attach or remove the highlighted file first.".to_string())
    } else if inputs.empty && !inputs.allow_empty {
        Some("Write a message or attach a file.".to_string())
    } else {
        None
    };
    SendGate {
        enabled: reason.is_none(),
        reason,
    }
}

/// Sent prompts for ↑/↓ recall: transcript user messages plus
/// non-failed pending sends, oldest first.
#[must_use]
pub fn recall_history(sent: &[UserMessage], pending: &[&PendingSend]) -> Vec<UserMessage> {
    let mut out: Vec<UserMessage> = sent.to_vec();
    for send in pending {
        if !matches!(send.state, PendingState::Failed { .. }) {
            out.push(UserMessage {
                parts: send.parts.clone(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skill(name: &str, path: &str) -> SkillInfo {
        SkillInfo {
            name: name.to_string(),
            display_name: None,
            description: Some(format!("{name} description")),
            path: path.to_string(),
            scope: SkillScope::User,
            enabled: true,
            home: None,
            plugin: None,
        }
    }

    fn attachment(label: &str, asset: &str) -> DraftAttachment {
        DraftAttachment {
            label: label.to_string(),
            asset_id: Some(asset.to_string()),
            name: format!("{label}.png"),
            media_type: "image/png".to_string(),
            size: 10,
            state: AttachmentState::Ready,
            local_path: None,
            content_hash: String::new(),
        }
    }

    #[test]
    fn uuid_shapes() {
        let v7 = uuid_v7(0x018f_0000_0000, [0xab; 10]);
        assert_eq!(v7.len(), 36);
        assert_eq!(&v7[14..15], "7");
        assert!(v7.starts_with("018f0000-0000-7"));
        let v4 = uuid_v4([0xcd; 16]);
        assert_eq!(&v4[14..15], "4");
        assert!(is_nil_uuid("00000000-0000-0000-0000-000000000000"));
        assert!(!is_nil_uuid(&v4));
    }

    #[test]
    fn attachment_chip_kinds() {
        let mut pasted_text = attachment("file1", "asset-1");
        pasted_text.name = "pasted-text.txt".to_string();
        pasted_text.media_type = "text/plain".to_string();
        assert_eq!(pasted_text.kind(), AttachmentKind::PastedText);
        assert_eq!(pasted_text.chip_title(), "Pasted text");

        let mut pasted_image = attachment("image1", "asset-2");
        pasted_image.name = "pasted-image.png".to_string();
        assert_eq!(pasted_image.kind(), AttachmentKind::PastedImage);
        assert_eq!(pasted_image.chip_title(), "Pasted image");

        let image = attachment("image2", "asset-3");
        assert_eq!(image.kind(), AttachmentKind::Image);
        assert_eq!(image.chip_title(), "image2.png");

        // A real file that happens to share the synthetic name but
        // not the media type stays a file chip under its own name.
        let mut impostor = attachment("file2", "asset-4");
        impostor.name = "pasted-text.txt".to_string();
        impostor.media_type = "application/octet-stream".to_string();
        assert_eq!(impostor.kind(), AttachmentKind::File);
        assert_eq!(impostor.chip_title(), "pasted-text.txt");
    }

    #[test]
    fn assembly_places_parts() {
        let mut draft = ComposerDraft {
            text: "Fix @src/checkout.rs with $review and @image1 please".to_string(),
            attachments: vec![attachment("image1", "asset-1")],
            quotes: vec![],
        };
        let mut refs = DraftRefs::default();
        refs.file_paths.insert("src/checkout.rs".to_string());
        let skills = vec![skill("review", "/skills/review/SKILL.md")];
        let parts = assemble_parts(&draft, &refs, &skills);
        assert_eq!(parts.len(), 7);
        assert!(matches!(&parts[0], ContentPart::Text { text } if text == "Fix "));
        assert!(
            matches!(&parts[1], ContentPart::FileMention { path } if path == "src/checkout.rs")
        );
        assert!(matches!(&parts[2], ContentPart::Text { text } if text == " with "));
        assert!(matches!(&parts[3], ContentPart::Skill { name, .. } if name == "review"));
        assert!(matches!(&parts[4], ContentPart::Text { text } if text == " and @image1"));
        assert!(
            matches!(&parts[5], ContentPart::Attachment { asset_id, .. } if asset_id == "asset-1")
        );
        assert!(matches!(&parts[6], ContentPart::Text { text } if text == " please"));
        // Unpicked @path stays text; unmentioned attachment appends.
        draft.text = "see @other.rs".to_string();
        let parts = assemble_parts(&draft, &DraftRefs::default(), &[]);
        assert!(matches!(&parts[0], ContentPart::Text { text } if text == "see @other.rs"));
        assert!(matches!(&parts[1], ContentPart::Attachment { .. }));
    }

    #[test]
    fn ambiguous_tokens_stay_text() {
        let draft = ComposerDraft {
            text: "see @\"Same\" now".to_string(),
            ..Default::default()
        };
        let mut refs = DraftRefs::default();
        refs.thread_refs.push(ThreadRef {
            token: "@\"Same\"".to_string(),
            thread_id: "t1".to_string(),
            title: "Same".to_string(),
            project_id: None,
        });
        refs.thread_refs.push(ThreadRef {
            token: "@\"Same\"".to_string(),
            thread_id: "t2".to_string(),
            title: "Same".to_string(),
            project_id: None,
        });
        let parts = assemble_parts(&draft, &refs, &[]);
        assert_eq!(parts.len(), 1);
        assert!(matches!(&parts[0], ContentPart::Text { .. }));
    }

    #[test]
    fn slash_skills_convert_but_paths_do_not() {
        let skills = vec![skill("review", "/skills/review/SKILL.md")];
        let parts = convert_typed_slash_skills(
            vec![ContentPart::Text {
                text: "run /review on /src/app.ts".to_string(),
            }],
            &skills,
        );
        assert_eq!(parts.len(), 3);
        assert!(matches!(&parts[1], ContentPart::Skill { name, .. } if name == "review"));
        assert!(matches!(&parts[2], ContentPart::Text { text } if text == " on /src/app.ts"));
        assert!(has_typed_slash_candidate("run /review"));
        assert!(!has_typed_slash_candidate("open /src/app.ts"));
    }

    #[test]
    fn triggers_detect() {
        let t = detect_trigger("look at @src/che", 16).unwrap();
        assert_eq!(t.kind, TriggerKind::Mention);
        assert_eq!(t.query, "src/che");
        assert_eq!(t.start_utf16, 8);
        assert!(detect_trigger("mail a@b.com", 12).is_none());
        let t = detect_trigger("/skill:rev", 10).unwrap();
        assert!(t.skills_only);
        assert_eq!(t.query, "rev");
        let t = detect_trigger("use $re", 7).unwrap();
        assert_eq!(t.kind, TriggerKind::Skill);
        assert!(detect_trigger("price $5", 8).is_none());
        let t = detect_trigger("@file:src", 9).unwrap();
        assert_eq!(t.at_filter, Some(AtFilter::Files));
        assert_eq!(t.query, "src");
    }

    #[test]
    fn insert_and_remove_tokens() {
        let trigger = detect_trigger("fix @che", 8).unwrap();
        let (text, caret) = insert_token("fix @che", &trigger, 8, "@src/checkout.rs");
        assert_eq!(text, "fix @src/checkout.rs ");
        assert_eq!(caret, 21);
        assert_eq!(remove_token(&text, "@src/checkout.rs"), "fix ");
    }

    #[test]
    fn delivery_routes() {
        assert_eq!(delivery_for(false, false, "codex"), Delivery::Send);
        assert_eq!(delivery_for(true, false, "codex"), Delivery::Queue);
        assert_eq!(delivery_for(true, true, "codex"), Delivery::Steer);
        assert_eq!(delivery_for(true, true, "acp"), Delivery::Queue);
    }

    #[test]
    fn usage_merges_per_window() {
        let mut projection = UsageProjection::default();
        projection.seed(&ProviderUsage {
            context: Some(ContextUsage {
                used_tokens: 50,
                window_tokens: 100,
            }),
            limits: Some(vec![UsageLimit {
                name: "5h".to_string(),
                used_percent: 10.0,
                window_minutes: Some(300),
                resets_at: None,
            }]),
            prompt_cache: None,
        });
        projection.merge(&ProviderUsage {
            context: None,
            limits: Some(vec![
                UsageLimit {
                    name: "5h".to_string(),
                    used_percent: 96.0,
                    window_minutes: Some(300),
                    resets_at: None,
                },
                UsageLimit {
                    name: "weekly".to_string(),
                    used_percent: 5.0,
                    window_minutes: Some(10_080),
                    resets_at: None,
                },
            ]),
            prompt_cache: Some(PromptCache {
                ttl_seconds: Some(300),
                expires_at: None,
                estimated: false,
            }),
        });
        assert_eq!(projection.context_percent(), Some(50.0));
        assert_eq!(projection.limits.len(), 2);
        assert_eq!(projection.tone(), RingTone::Critical);
        projection.clear_context();
        assert!(projection.context.is_none());
        assert_eq!(projection.limits.len(), 2);
    }

    #[test]
    fn send_gate_reasons() {
        let base = SendGateInputs {
            connected: true,
            ..Default::default()
        };
        assert!(send_gate(base).enabled);
        let empty = SendGateInputs {
            empty: true,
            ..base
        };
        assert_eq!(
            send_gate(empty).reason.as_deref(),
            Some("Write a message or attach a file.")
        );
        let offline = SendGateInputs {
            connected: false,
            ..base
        };
        assert_eq!(
            send_gate(offline).reason.as_deref(),
            Some("Reconnect to send a message.")
        );
    }

    #[test]
    fn draft_roundtrip_restores_refs() {
        let parts = vec![
            ContentPart::Text {
                text: "fix ".to_string(),
            },
            ContentPart::FileMention {
                path: "src/a.rs".to_string(),
            },
            ContentPart::Text {
                text: " with ".to_string(),
            },
            ContentPart::Skill {
                name: "review".to_string(),
                path: "/s/review".to_string(),
            },
            ContentPart::Attachment {
                asset_id: "a1".to_string(),
                name: "shot.png".to_string(),
                media_type: "image/png".to_string(),
                size: 5,
            },
        ];
        let (draft, refs) = draft_from_parts(&parts);
        assert_eq!(draft.text, "fix @src/a.rs with $review");
        assert!(refs.file_paths.contains("src/a.rs"));
        assert_eq!(draft.attachments[0].label, "image1");
        let skills = vec![skill("review", "/s/review")];
        let reassembled = assemble_parts(&draft, &refs, &skills);
        assert!(matches!(&reassembled[1], ContentPart::FileMention { .. }));
        assert!(matches!(&reassembled[3], ContentPart::Skill { .. }));
    }

    #[test]
    fn fuzzy_ranks_prefix_first() {
        let prefix = fuzzy_score("che", "checkout.rs").unwrap();
        let scattered = fuzzy_score("che", "src/cache.rs").unwrap();
        assert!(prefix > scattered);
        assert!(fuzzy_score("xyz", "checkout.rs").is_none());
    }

    #[test]
    fn command_list_filters_natives() {
        let native = vec![
            ProviderCommand {
                name: "model".to_string(),
                description: "switch".to_string(),
                ..Default::default()
            },
            ProviderCommand {
                name: "archive".to_string(),
                description: "archive it".to_string(),
                ..Default::default()
            },
            ProviderCommand {
                name: "review".to_string(),
                description: "review code".to_string(),
                ..Default::default()
            },
        ];
        let items = command_items(
            "",
            CommandContext {
                draft: false,
                free_chat: false,
                can_compact: true,
                can_clear: false,
            },
            &native,
            "claude-code",
            &[],
            &[],
            false,
        );
        let names: Vec<&str> = items.iter().map(|i| i.title.as_str()).collect();
        assert!(!names.contains(&"Model"));
        assert!(names.contains(&"Claude:archive"));
        assert!(names.contains(&"Review"));
        assert!(names.contains(&"Compact"));
    }

    fn fake_key(length: usize, seed: u32) -> String {
        let alphabet = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
        let mut x = seed;
        let mut out = String::new();
        for _ in 0..length {
            x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345) & 0x7fff_ffff;
            out.push(alphabet[(x >> 8) as usize % alphabet.len()] as char);
        }
        out
    }

    #[test]
    fn secret_prefix_rules_and_assignments() {
        let anthropic = format!("sk-ant-api03-{}", fake_key(88, 7));
        let text = format!("here it is: {anthropic} thanks");
        let found = find_secret(&text).expect("anthropic");
        assert_eq!(found.provider, "Anthropic");
        assert_eq!(found.name, "ANTHROPIC_API_KEY");
        assert_eq!(found.value, anthropic);
        assert_eq!(
            &text[utf16_to_byte(&text, found.start)..utf16_to_byte(&text, found.end)],
            anthropic
        );

        let assigned = format!("MY_SERVICE_KEY={anthropic}");
        let found = find_secret(&assigned).expect("assigned");
        assert_eq!(found.name, "MY_SERVICE_KEY");
        assert_eq!(found.start, 0);
        assert_eq!(found.end, utf16_len(&assigned));

        let github = format!("ghp_{}", fake_key(36, 5));
        let found = find_secret(&format!("key: {github}")).expect("github");
        assert_eq!(found.name, "GITHUB_TOKEN");

        let entropy_value = fake_key(40, 21);
        let found = find_secret(&format!("ACME_API_TOKEN={entropy_value}")).expect("entropy");
        assert_eq!(found.provider, "a key");
        assert_eq!(found.name, "ACME_API_TOKEN");
        assert!(find_secret(&format!("some random text {entropy_value}")).is_none());
    }

    #[test]
    fn secret_non_secrets_and_insert_scanning() {
        for text in [
            "4b825dc642cb6eb9a060e54bf8d69288fbee4904",
            "REQUEST_KEY=123e4567-e89b-12d3-a456-426614174000",
            "https://github.com/efrizalde/ade/pull/123/files?diff=split&w=1",
            "postgres://user:password@localhost:5432/main",
            "sk-learn is a library",
        ] {
            assert!(find_secret(text).is_none(), "{text}");
        }
        let stripe_test = format!("sk_test_{}", fake_key(30, 8));
        assert!(find_secret(&stripe_test).is_none());
        let anthropic = format!("sk-ant-api03-{}", fake_key(88, 7));
        assert!(scan_insert("", "sk-").is_none());
        assert!(
            scan_insert(
                "please use this: ",
                &format!("please use this: {anthropic}")
            )
            .is_some()
        );
        assert!(scan_insert(&format!("{anthropic} extra"), &anthropic).is_none());
        assert_eq!(inserted_range("ab cd", "ab XYZ cd"), Some((3, 7)));
        assert_eq!(to_env_name("apiKey").as_deref(), Some("API_KEY"));
        assert_eq!(to_env_name("9lives").as_deref(), Some("_9LIVES"));
        assert!(valid_env_name("ANTHROPIC_API_KEY"));
        assert!(!valid_env_name("anthropic"));
        // Debug never leaks the value.
        let found = find_secret(&anthropic).expect("match");
        assert!(!format!("{found:?}").contains(&anthropic));
        let in_text = find_secret(&format!("use {anthropic} now")).expect("in text");
        let replaced =
            in_text.replace_with_stored(&format!("use {anthropic} now"), "ANTHROPIC_API_KEY");
        assert_eq!(replaced, "use $ANTHROPIC_API_KEY now");
    }

    #[test]
    fn secret_gate_wins() {
        let gate = send_gate(SendGateInputs {
            secret_pending: true,
            connected: false,
            empty: true,
            ..SendGateInputs::default()
        });
        assert!(!gate.enabled);
        assert_eq!(gate.reason.as_deref(), Some(SECRET_GATE_REASON));
    }

    #[test]
    fn stash_round_trip_and_cap() {
        let mut stash = PromptStash::default();
        let draft = ComposerDraft {
            text: "  fix   the\nlogin  ".to_string(),
            ..ComposerDraft::default()
        };
        let (cleared, _) = stash
            .stash_draft(
                "a".to_string(),
                "2026-01-01T00:00:00Z".to_string(),
                &draft,
                &DraftRefs::default(),
                None,
                String::new(),
            )
            .expect("stash");
        assert!(cleared.is_empty());
        assert_eq!(stash.list()[0].preview(), "fix the login");
        let current = ComposerDraft {
            text: "other work".to_string(),
            ..ComposerDraft::default()
        };
        let (restored, _, auto) = stash
            .restore(
                "a",
                &current,
                &DraftRefs::default(),
                StashRestoreContext {
                    thread_id: None,
                    machine: String::new(),
                    auto_id: "auto".to_string(),
                    at: "2026-01-01T00:01:00Z".to_string(),
                },
            )
            .expect("restore");
        assert_eq!(restored.text, draft.text);
        assert_eq!(auto.as_deref(), Some("auto"));
        assert_eq!(stash.list()[0].id, "auto");
        assert_eq!(stash_list_label(1), "Stashed prompts (1)");
        for index in 0..STASH_LIMIT {
            assert!(
                stash.add(StashEntry {
                    id: format!("e{index}"),
                    at: String::new(),
                    text: String::new(),
                    attachments: Vec::new(),
                    quotes: Vec::new(),
                    refs: DraftRefs::default(),
                    thread_id: None,
                    machine: String::new(),
                }) || index >= STASH_LIMIT - 1
            );
        }
        assert_eq!(stash.len(), STASH_LIMIT);
        assert!(!stash.add(StashEntry {
            id: "overflow".to_string(),
            at: String::new(),
            text: String::new(),
            attachments: Vec::new(),
            quotes: Vec::new(),
            refs: DraftRefs::default(),
            thread_id: None,
            machine: String::new(),
        }));
    }

    #[test]
    fn local_command_surface_routing() {
        assert_eq!(
            LocalCommand::Resume.surface_action(),
            LocalCommandAction::OpenSessionsDialog
        );
        assert_eq!(
            LocalCommand::Environment.surface_action(),
            LocalCommandAction::OpenDock(DockPanel::Changes)
        );
        assert_eq!(
            LocalCommand::Terminal.surface_action(),
            LocalCommandAction::CreateTerminal
        );
        assert_eq!(
            LocalCommand::Reconnect
                .completion_toast()
                .map(|toast| toast.0),
            Some("Agent released")
        );
        assert_eq!(
            LocalCommand::Settings.surface_action(),
            LocalCommandAction::OpenSettings
        );
    }

    #[test]
    fn permission_pick_cancels_pending_by_restoring_current_mode() {
        use PermissionMode::{Auto, FullAccess, Supervised};
        // Mid-turn change: effective stays, picked mode is pending.
        let pick = permission_pick(FullAccess, None, Auto);
        assert_eq!(pick.effective, FullAccess);
        assert_eq!(pick.pending, Some(Auto));
        assert_eq!(pick.send, Some(Auto));
        assert!(!pick.cancels_pending);
        // Restoring the current mode cancels the pending change and
        // must reach the daemon, or it would apply at turn end.
        let cancel = permission_pick(FullAccess, Some(Auto), FullAccess);
        assert_eq!(cancel.effective, FullAccess);
        assert_eq!(cancel.pending, None);
        assert_eq!(cancel.send, Some(FullAccess));
        assert!(cancel.cancels_pending);
        // No-ops send nothing.
        assert_eq!(permission_pick(Supervised, None, Supervised).send, None);
        assert_eq!(
            permission_pick(FullAccess, Some(Auto), Auto).send,
            None,
            "re-picking the pending mode changes nothing"
        );
        // Picking a third mode replaces the pending change.
        let replace = permission_pick(FullAccess, Some(Auto), Supervised);
        assert_eq!(replace.pending, Some(Supervised));
        assert_eq!(replace.send, Some(Supervised));
    }

    // Host-construct equivalents (paste / drop / file picker):
    // the host delivers bytes and names; these cover the pure
    // intake decisions core makes from them.

    fn picked(label: &str, name: &str, media_type: &str, size: u64) -> DraftAttachment {
        DraftAttachment {
            label: label.to_string(),
            asset_id: None,
            name: name.to_string(),
            media_type: media_type.to_string(),
            size,
            state: AttachmentState::Uploading,
            local_path: Some(format!("app:/data/attachments/{name}")),
            content_hash: String::new(),
        }
    }

    #[test]
    fn attachment_budget_refusal_boundaries() {
        let empty = ComposerDraft::default();
        // Exactly at the single-upload cap passes; one byte over refuses.
        assert!(empty.budget_refusal(MAX_UPLOAD_BYTES).is_none());
        assert_eq!(
            empty.budget_refusal(MAX_UPLOAD_BYTES + 1).as_deref(),
            Some("That file is over the 50 MB upload limit.")
        );
        // Count cap: the 21st attachment refuses whatever its size.
        let mut full = ComposerDraft::default();
        for i in 0..MAX_ATTACHMENTS {
            full.attachments
                .push(picked(&format!("file{}", i + 1), "a.txt", "text/plain", 1));
        }
        assert_eq!(
            full.budget_refusal(1).as_deref(),
            Some("At most 20 attachments per message.")
        );
        // Oversize outranks the count cap (checked first).
        assert_eq!(
            full.budget_refusal(MAX_UPLOAD_BYTES + 1).as_deref(),
            Some("That file is over the 50 MB upload limit.")
        );
        // Cumulative byte cap: landing exactly on it passes.
        let mut heavy = ComposerDraft::default();
        heavy.attachments.push(picked(
            "file1",
            "big.bin",
            "application/octet-stream",
            MAX_ATTACHMENT_BYTES - 10,
        ));
        assert!(heavy.budget_refusal(10).is_none());
        assert_eq!(
            heavy.budget_refusal(11).as_deref(),
            Some("Attachments would pass the 100 MB limit for one message.")
        );
    }

    #[test]
    fn attachment_labels_reuse_gaps_per_kind() {
        let mut draft = ComposerDraft::default();
        // Mixed picked/dropped set: image and file counters are
        // independent, allocated in arrival order.
        for (name, media) in [
            ("shot.png", "image/png"),
            ("notes.pdf", "application/pdf"),
            ("photo.jpg", "image/jpeg"),
        ] {
            let label = next_attachment_label(media, &draft.taken_labels());
            draft.attachments.push(picked(&label, name, media, 10));
        }
        let labels: Vec<&str> = draft.attachments.iter().map(|a| a.label.as_str()).collect();
        assert_eq!(labels, ["image1", "file1", "image2"]);
        // Removing image1 frees its label for the next image;
        // surviving labels never renumber.
        draft.attachments.retain(|a| a.label != "image1");
        assert_eq!(
            next_attachment_label("image/png", &draft.taken_labels()),
            "image1"
        );
        assert_eq!(
            next_attachment_label("text/plain", &draft.taken_labels()),
            "file2"
        );
    }

    #[test]
    fn picked_and_pasted_files_become_chip_rows() {
        let mut draft = ComposerDraft::default();
        for (name, media, size) in [
            ("diagram.png", "image/png", 2048),
            ("pasted-image.png", "image/png", 4096),
            ("pasted-text.txt", "text/plain", LARGE_PASTE_BYTES as u64),
            ("report.pdf", "application/pdf", 8192),
        ] {
            assert!(draft.budget_refusal(size).is_none());
            let label = next_attachment_label(media, &draft.taken_labels());
            draft.attachments.push(picked(&label, name, media, size));
        }
        let rows: Vec<(AttachmentKind, &str)> = draft
            .attachments
            .iter()
            .map(|a| (a.kind(), a.chip_title()))
            .collect();
        assert_eq!(
            rows,
            [
                (AttachmentKind::Image, "diagram.png"),
                (AttachmentKind::PastedImage, "Pasted image"),
                (AttachmentKind::PastedText, "Pasted text"),
                (AttachmentKind::File, "report.pdf"),
            ]
        );
        assert!(!draft.is_empty());
        assert_eq!(
            draft.attachment_bytes(),
            2048 + 4096 + LARGE_PASTE_BYTES as u64 + 8192
        );
        // A picked file merely named like a paste, wrong media
        // type, stays a plain file chip under its own name.
        let impostor = picked("file9", "pasted-image.png", "application/pdf", 1);
        assert_eq!(impostor.kind(), AttachmentKind::File);
        assert_eq!(impostor.chip_title(), "pasted-image.png");
    }

    #[test]
    fn assemble_orders_mentioned_then_unmentioned_attachments() {
        let mut mentioned = attachment("image1", "asset-1");
        mentioned.name = "shot.png".to_string();
        let mut unmentioned = attachment("file1", "asset-2");
        unmentioned.name = "notes.pdf".to_string();
        unmentioned.media_type = "application/pdf".to_string();
        // Still uploading (no asset yet): never reaches the wire.
        let uploading = picked("file2", "later.txt", "text/plain", 3);
        let draft = ComposerDraft {
            // @image1 mentioned twice: its part rides once, at
            // the first mention; label text stays both times.
            text: "see @image1 and again @image1 please".to_string(),
            attachments: vec![unmentioned, mentioned, uploading],
            quotes: Vec::new(),
        };
        let parts = assemble_parts(&draft, &DraftRefs::default(), &[]);
        let asset_ids: Vec<&str> = parts
            .iter()
            .filter_map(|p| match p {
                ContentPart::Attachment { asset_id, .. } => Some(asset_id.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(asset_ids, ["asset-1", "asset-2"]);
        // Mentioned part sits directly after its first label.
        assert!(matches!(&parts[0], ContentPart::Text { text } if text == "see @image1"));
        assert!(
            matches!(&parts[1], ContentPart::Attachment { asset_id, .. } if asset_id == "asset-1")
        );
        assert!(
            matches!(&parts[2], ContentPart::Text { text } if text == " and again @image1 please")
        );
    }

    #[test]
    fn draft_from_parts_restores_pasted_and_picked_attachments() {
        let parts = vec![
            ContentPart::Text {
                text: "look".to_string(),
            },
            // Inline pasted image: no asset, needs re-attach,
            // but still presents as a pasted-image chip.
            ContentPart::Image {
                media_type: "image/png".to_string(),
                data: "aGVsbG8=".to_string(),
            },
            ContentPart::Attachment {
                asset_id: "a1".to_string(),
                name: "pasted-text.txt".to_string(),
                media_type: "text/plain".to_string(),
                size: 40_000,
            },
            ContentPart::Attachment {
                asset_id: "a2".to_string(),
                name: "photo.jpg".to_string(),
                media_type: "image/jpeg".to_string(),
                size: 5000,
            },
        ];
        let (draft, _refs) = draft_from_parts(&parts);
        let rows: Vec<(&str, AttachmentKind)> = draft
            .attachments
            .iter()
            .map(|a| (a.label.as_str(), a.kind()))
            .collect();
        assert_eq!(
            rows,
            [
                ("image1", AttachmentKind::PastedImage),
                ("file1", AttachmentKind::PastedText),
                ("image2", AttachmentKind::Image),
            ]
        );
        assert!(matches!(
            draft.attachments[0].state,
            AttachmentState::Failed(_)
        ));
        assert_eq!(draft.attachments[1].state, AttachmentState::Ready);
        // Re-assembling drops the un-uploaded pasted image and
        // keeps the ready attachments in draft order.
        let reassembled = assemble_parts(&draft, &DraftRefs::default(), &[]);
        let asset_ids: Vec<&str> = reassembled
            .iter()
            .filter_map(|p| match p {
                ContentPart::Attachment { asset_id, .. } => Some(asset_id.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(asset_ids, ["a1", "a2"]);
    }

    #[test]
    fn send_gate_waits_for_uploads_then_stale() {
        let base = SendGateInputs {
            connected: true,
            ..Default::default()
        };
        let uploading = SendGateInputs {
            uploading: 2,
            ..base
        };
        assert_eq!(
            send_gate(uploading).reason.as_deref(),
            Some("Wait for attachments to finish uploading.")
        );
        // Uploading outranks stale; stale alone asks for re-attach.
        let both = SendGateInputs {
            stale: true,
            ..uploading
        };
        assert_eq!(
            send_gate(both).reason.as_deref(),
            Some("Wait for attachments to finish uploading.")
        );
        let stale = SendGateInputs {
            stale: true,
            ..base
        };
        assert_eq!(
            send_gate(stale).reason.as_deref(),
            Some("Re-attach or remove the highlighted file first.")
        );
    }
}
