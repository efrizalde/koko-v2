//! The token engine: scanning recognised tokens in draft text,
//! assembling wire parts, trigger detection, and token edits.

use std::collections::{BTreeMap, BTreeSet};

use koko_protocol::composer::{SkillInfo, SkillScope};
use koko_protocol::transcript::ContentPart;

use super::draft::{
    AttachmentState, ComposerDraft, DraftAttachment, DraftRefs, MentionRef, QuoteChip, ThreadRef,
    mention_token, next_attachment_label, thread_token,
};
use super::{byte_to_utf16, utf16_len, utf16_to_byte};
use crate::find::CaseSensitivity;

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
pub(super) fn find_token(text: &str, needle: &str, case: CaseSensitivity) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    if needle.is_empty() {
        return out;
    }
    // Match in the original text, never in a lowercased copy:
    // lowercasing can change byte lengths ('İ' expands, the
    // Kelvin sign shrinks), so offsets taken from the copy can
    // land mid-character or past the end of `text`.
    let needle_lower = needle.to_lowercase();
    for (start, _) in text.char_indices() {
        if !boundary_before(text, start) {
            continue;
        }
        let end = match case {
            CaseSensitivity::Sensitive => text[start..]
                .starts_with(needle)
                .then_some(start + needle.len()),
            CaseSensitivity::Insensitive => {
                // Walk whole characters until their lowercase
                // forms cover the needle's lowercase form.
                let mut folded = String::new();
                let mut end = None;
                for (offset, ch) in text[start..].char_indices() {
                    folded.extend(ch.to_lowercase());
                    if folded.len() >= needle_lower.len() {
                        if folded == needle_lower {
                            end = Some(start + offset + ch.len_utf8());
                        }
                        break;
                    }
                }
                end
            }
        };
        if let Some(end) = end
            && boundary_after(text, end)
        {
            out.push((start, end));
        }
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
        // A blank asset id is no upload, and a blank label
        // would tokenize every bare `@` in the draft.
        if attachment
            .asset_id
            .as_deref()
            .is_none_or(|id| id.trim().is_empty())
            || attachment.label.trim().is_empty()
        {
            continue;
        }
        for (start, end) in find_token(
            text,
            &format!("@{}", attachment.label.trim()),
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
        if r.token.trim().is_empty() || r.thread_id.trim().is_empty() {
            continue;
        }
        add_reference(
            &mut references,
            r.token.trim(),
            format!("thread:{}", r.thread_id.trim()),
            TokenKind::Thread,
            ContentPart::ThreadReference {
                thread_id: r.thread_id.trim().to_string(),
                title: r.title.trim().to_string(),
                project_id: r
                    .project_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                    .map(str::to_string),
            },
        );
    }
    for r in &refs.mention_refs {
        if r.token.trim().is_empty() || r.path.trim().is_empty() {
            continue;
        }
        add_reference(
            &mut references,
            r.token.trim(),
            format!("mention:{}", r.path.trim()),
            TokenKind::Mention,
            ContentPart::Mention {
                name: r.name.trim().to_string(),
                path: r.path.trim().to_string(),
                display_name: r
                    .display_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map(str::to_string),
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
    // Picked files, longest path first. Padding is not
    // part of a picked path (the mention menu offers it
    // trimmed): a padded copy tokenizes the trimmed token
    // and carries the trimmed path, and its padding does
    // not inflate its length in the longest-first order.
    let mut paths: Vec<&str> = refs.file_paths.iter().map(|p| p.trim()).collect();
    paths.sort_by_key(|p| std::cmp::Reverse(p.len()));
    for path in paths {
        if path.is_empty() {
            continue; // a blank path would tokenize every `@`
        }
        for (start, end) in find_token(text, &format!("@{path}"), CaseSensitivity::Sensitive) {
            tokens.push(StructuredToken {
                start,
                end,
                kind: TokenKind::File,
                part: ContentPart::FileMention {
                    path: path.to_string(),
                },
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
            // Path is the plugin identity: blank paths would
            // collapse distinct plugins into one map entry.
            if !item.path.trim().is_empty() {
                plugin_map.insert(item.path.trim().to_string(), item);
            }
        } else {
            skill_map.insert(item.name.trim().to_lowercase(), item);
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
                    name: item.name.trim().to_string(),
                    path: item.path.trim().to_string(),
                    display_name: item
                        .display_name
                        .as_deref()
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .map(str::to_string),
                },
            });
        }
    }
    let mut ordered_skills: Vec<&SkillInfo> = skill_map.values().copied().collect();
    ordered_skills.sort_by_key(|s| std::cmp::Reverse(s.name.trim().len()));
    for item in ordered_skills {
        for (start, end) in find_token(
            text,
            &format!("${}", item.name.trim()),
            CaseSensitivity::Insensitive,
        ) {
            tokens.push(StructuredToken {
                start,
                end,
                kind: TokenKind::Skill,
                part: ContentPart::Skill {
                    name: item.name.trim().to_string(),
                    path: item.path.trim().to_string(),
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
        // Padding is not part of the name (a padded name is
        // still one word); inner whitespace still disqualifies.
        if item.enabled
            && item.scope != SkillScope::Plugin
            && !item.name.trim().is_empty()
            && !item.name.trim().contains(char::is_whitespace)
        {
            map.insert(item.name.trim().to_lowercase(), item);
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
                        name: skill.name.trim().to_string(),
                        path: skill.path.trim().to_string(),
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
        // Identity is the trimmed asset id the part carries:
        // a padded spelling must not append a second copy,
        // and a blank id is no upload to append.
        let Some(asset_id) = attachment
            .asset_id
            .as_deref()
            .map(str::trim)
            .filter(|id| !id.is_empty())
        else {
            continue;
        };
        if placed.insert(asset_id.to_string()) {
            parts.push(attachment.part());
        }
    }
    convert_typed_slash_skills(parts, skills)
}

/// Rebuilds a draft + refs from sent parts (Edit on a failed
/// send, prompt recall). Attachments re-label in order; text
/// tokens already in the text keep matching by label.
#[must_use]
#[allow(
    clippy::too_many_lines,
    reason = "single part-folding builder, splitting scatters it"
)]
pub fn draft_from_parts(parts: &[ContentPart]) -> (ComposerDraft, DraftRefs) {
    let mut draft = ComposerDraft::default();
    let mut refs = DraftRefs::default();
    let mut text = String::new();
    let mut taken_tokens: BTreeSet<String> = BTreeSet::new();
    for part in parts {
        match part {
            ContentPart::Text { text: t } => text.push_str(t),
            ContentPart::FileMention { path } => {
                if path.trim().is_empty() {
                    continue;
                }
                refs.file_paths.insert(path.clone());
                text.push('@');
                text.push_str(path);
            }
            ContentPart::ThreadReference {
                thread_id,
                title,
                project_id,
            } => {
                if thread_id.trim().is_empty() {
                    continue;
                }
                let token = thread_token(title, None, &taken_tokens);
                taken_tokens.insert(token.clone());
                refs.thread_refs.push(ThreadRef {
                    token: token.clone(),
                    thread_id: thread_id.trim().to_string(),
                    title: title.trim().to_string(),
                    project_id: project_id
                        .as_deref()
                        .map(str::trim)
                        .filter(|id| !id.is_empty())
                        .map(str::to_string),
                });
                text.push_str(&token);
            }
            ContentPart::Skill { name, .. } => {
                if name.trim().is_empty() {
                    continue;
                }
                text.push('$');
                text.push_str(name.trim());
            }
            ContentPart::Mention {
                name,
                path,
                display_name,
            } => {
                if path.trim().is_empty() {
                    continue;
                }
                // Same quoted, disambiguated token the picker
                // mints: two mentions sharing a display name
                // (or colliding with a thread token) must not
                // share a token, or ambiguity suppression drops
                // both on resend.
                let token = mention_token(
                    display_name
                        .as_deref()
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .unwrap_or_else(|| name.trim()),
                    &taken_tokens,
                );
                taken_tokens.insert(token.clone());
                refs.mention_refs.push(MentionRef {
                    token: token.clone(),
                    name: name.trim().to_string(),
                    path: path.trim().to_string(),
                    display_name: display_name
                        .as_deref()
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .map(str::to_string),
                });
                text.push_str(&token);
            }
            ContentPart::Attachment {
                asset_id,
                name,
                media_type,
                size,
            } => {
                // A duplicated asset restores once (assemble
                // would drop the second copy anyway); a blank
                // asset id is no upload, so the chip needs
                // re-attach instead of reading Ready.
                let asset_id = asset_id.trim();
                if !asset_id.is_empty()
                    && draft
                        .attachments
                        .iter()
                        .any(|a| a.asset_id.as_deref().map(str::trim) == Some(asset_id))
                {
                    continue;
                }
                let label = next_attachment_label(media_type, &draft.taken_labels());
                draft.attachments.push(DraftAttachment {
                    label,
                    asset_id: (!asset_id.is_empty()).then(|| asset_id.to_string()),
                    name: name.trim().to_string(),
                    media_type: media_type.trim().to_string(),
                    size: *size,
                    state: if asset_id.is_empty() {
                        AttachmentState::Failed("Attachment needs re-attach.".to_string())
                    } else {
                        AttachmentState::Ready
                    },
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
                    media_type: media_type.trim().to_string(),
                    // Decoded size: base64 padding and line
                    // breaks are not image bytes.
                    size: {
                        let cleaned: usize = data.chars().filter(|c| !c.is_whitespace()).count();
                        let padding = data
                            .trim_end()
                            .chars()
                            .rev()
                            .take_while(|c| *c == '=')
                            .count();
                        u64::try_from(cleaned.saturating_mul(3) / 4)
                            .unwrap_or(u64::MAX)
                            .saturating_sub(u64::try_from(padding).unwrap_or(u64::MAX))
                    },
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
    // A stale trigger can name a start past the caret (the
    // text shrank since detection): replacing a backwards
    // range would duplicate the text between caret and start,
    // so the range collapses to an insertion at the start.
    let end = utf16_to_byte(text, caret_utf16).max(start);
    let mut out = String::with_capacity(text.len() + token.len() + 1);
    out.push_str(&text[..start]);
    out.push_str(token);
    out.push(' ');
    out.push_str(&text[end..]);
    // Caret from the clamped byte start, not the raw trigger
    // offset: a corrupt start past the text must not overflow
    // or land the caret beyond the edited text.
    let caret = byte_to_utf16(text, start) + utf16_len(token) + 1;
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
