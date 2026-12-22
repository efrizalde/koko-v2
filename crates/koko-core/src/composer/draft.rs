//! Draft model: quote chips, attachments, picker-backed
//! references, and the token names a draft renders as.

use std::collections::BTreeSet;

use koko_protocol::transcript::ContentPart;

use super::{MAX_ATTACHMENT_BYTES, MAX_ATTACHMENTS, MAX_QUOTE_CHARS, MAX_UPLOAD_BYTES};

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
            // Padding is not part of an id; a negative seq
            // names no message to jump back to.
            id: trim_owned(id),
            text,
            truncated,
            source_thread_id: trim_owned(source_thread_id),
            source_seq: source_seq.max(0),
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

/// Whether a media type is `prefix` plus a non-empty subtype.
/// Media types are case-insensitive and may carry parameters
/// (`image/PNG`, `text/plain; charset=utf-8`); a bare
/// `image/` names no format and does not count.
fn media_type_has_prefix(media_type: &str, prefix: &str) -> bool {
    let media = media_type.trim();
    media.len() > prefix.len()
        && media
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
        && media[prefix.len()..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
}

impl DraftAttachment {
    fn media_type_is(&self, prefix: &str) -> bool {
        media_type_has_prefix(&self.media_type, prefix)
    }

    /// Whether this attachment renders as an image tile.
    #[must_use]
    pub fn is_image(&self) -> bool {
        self.media_type_is("image/")
    }

    /// Chip kind: pasted content is named for how it arrived, not
    /// for the synthetic file name it is stored under.
    #[must_use]
    pub fn kind(&self) -> AttachmentKind {
        // The synthetic paste names compare trimmed and
        // case-insensitively, like the media type beside them.
        if self.name.trim().eq_ignore_ascii_case("pasted-text.txt") && self.media_type_is("text/") {
            AttachmentKind::PastedText
        } else if self.name.trim().eq_ignore_ascii_case("pasted-image.png") && self.is_image() {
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
            // A blank name titles nothing; padding is not title.
            AttachmentKind::Image | AttachmentKind::File => {
                let name = self.name.trim();
                if name.is_empty() { "Attachment" } else { name }
            }
        }
    }

    /// The wire part (only meaningful when Ready).
    #[must_use]
    pub fn part(&self) -> ContentPart {
        // Padding is not part of the asset id, name, or
        // media type sent on the wire.
        ContentPart::Attachment {
            asset_id: self
                .asset_id
                .as_deref()
                .map_or_default(str::trim)
                .to_string(),
            name: self.name.trim().to_string(),
            media_type: self.media_type.trim().to_string(),
            size: self.size,
        }
    }
}

/// The next free inline label (`image1`/`file1`...). Labels stay
/// fixed while an attachment is in the draft.
#[must_use]
pub fn next_attachment_label(media_type: &str, taken: &BTreeSet<String>) -> String {
    // Same media reading as the chip kind: a padded/cased
    // `IMAGE/PNG` is an image, a bare `image/` is not.
    let prefix = if media_type_has_prefix(media_type, "image/") {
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
        // A padded label still occupies its trimmed name;
        // blank labels occupy nothing.
        self.attachments
            .iter()
            .map(|a| a.label.trim())
            .filter(|label| !label.is_empty())
            .map(str::to_string)
            .collect()
    }

    /// Total attachment bytes (budget accounting).
    #[must_use]
    pub fn attachment_bytes(&self) -> u64 {
        self.attachments
            .iter()
            .fold(0u64, |acc, a| acc.saturating_add(a.size))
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
        if self.attachment_bytes().saturating_add(size) > MAX_ATTACHMENT_BYTES {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn attachment(size: u64) -> DraftAttachment {
        DraftAttachment {
            label: "file1".into(),
            asset_id: None,
            name: "a.bin".into(),
            media_type: "application/octet-stream".into(),
            size,
            state: AttachmentState::Ready,
            local_path: None,
            content_hash: String::new(),
        }
    }

    #[test]
    fn attachment_bytes_saturate_instead_of_overflowing() {
        let draft = ComposerDraft {
            attachments: vec![attachment(u64::MAX), attachment(1)],
            ..ComposerDraft::default()
        };
        assert_eq!(draft.attachment_bytes(), u64::MAX);
        // Budget check must refuse, not panic/wrap to under-limit.
        assert!(draft.budget_refusal(1).is_some());
        assert!(draft.budget_refusal(0).is_some());
    }

    #[test]
    fn quote_chip_preview_and_serialize_edges() {
        assert!(QuoteChip::new("q".into(), "  \n ", "t".into(), 1).is_none());
        let chip = QuoteChip::new("q".into(), "\n  first\nsecond", "t".into(), 1).unwrap();
        assert_eq!(chip.preview(), "first");
        assert!(chip.serialize().contains("\n> first\n> second"));
        // Multibyte text clips on char boundaries.
        let long = "é".repeat(100);
        let chip = QuoteChip::new("q".into(), &long, "t".into(), 1).unwrap();
        assert_eq!(chip.preview().chars().count(), 64);
        assert!(chip.preview().ends_with('…'));
    }

    #[test]
    fn token_labels_disambiguate_and_default() {
        let none = BTreeSet::new();
        assert_eq!(mention_token("  ", &none), "@\"Untitled\"");
        assert_eq!(thread_token("a  b", None, &none), "@\"a b\"");
        let taken: BTreeSet<String> = ["@\"Doc\"", "@\"Doc · Proj\""]
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        assert_eq!(
            thread_token("Doc", Some("Proj"), &taken),
            "@\"Doc (2) · Proj\""
        );
        let taken: BTreeSet<String> = ["@\"Doc\"", "@\"Doc (2)\""]
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        assert_eq!(mention_token("Doc", &taken), "@\"Doc (3)\"");
        // Quotes in titles stay escaped inside the token.
        assert_eq!(mention_token("say \"hi\"", &none), "@\"say \\\"hi\\\"\"");
    }
}
