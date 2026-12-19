//! Free helpers for the data source: find highlighting, sidebar
//! row shapes, arg decoding, and text encodings (split from `lib.rs`).

use koko_core::find::CaseSensitivity;

use crate::*;

/// Wraps find matches in `text` as `find:`/`findcur:` atom links
/// (the Contract paints them as highlight pills). `base_offset`
/// is the char offset of this segment inside its block part; the
/// range whose absolute start equals `current_offset` is the
/// current hit. Ranges inside backtick code spans or holding
/// link syntax are left plain.
/// Word segments for find highlighting: each piece carries its
/// kind digit as `mark` (`0` plain, `1` hit, `2` current hit)
/// so Contract markdown text reads a direct row field. Pieces break after spaces and at
/// hit boundaries so a wrapping row of pieces flows like the
/// paragraph. Matches inside backtick code spans stay plain.
/// Link events carry the projects-module `threads.find`
/// result; the find-bar state folds the surfaces-module
/// shape. Part names map to the surfaces spellings the jump
/// and highlight code match on (`input`/`output`, not the
/// enum variant names).
pub(crate) fn find_result_surfaces(
    result: &koko_protocol::projects::ThreadsFindResult,
) -> koko_protocol::surfaces::ThreadsFindResult {
    use koko_protocol::projects::ThreadFindPart;
    koko_protocol::surfaces::ThreadsFindResult {
        hits: result
            .hits
            .iter()
            .map(|hit| koko_protocol::surfaces::ThreadFindHit {
                seq: hit.seq,
                part: match hit.part {
                    ThreadFindPart::Message => "message",
                    ThreadFindPart::Reasoning => "reasoning",
                    ThreadFindPart::ToolInput => "input",
                    ThreadFindPart::ToolOutput => "output",
                    ThreadFindPart::Unknown => "unknown",
                }
                .to_string(),
                item_id: hit.item_id.clone(),
                offset: hit.offset,
            })
            .collect(),
        truncated: result.truncated,
        through_seq: result.through_seq,
    }
}

pub(crate) fn find_segments(
    text: &str,
    query: &str,
    case: CaseSensitivity,
    current_offset: Option<usize>,
    base_offset: usize,
) -> Vec<SegRow> {
    let ranges = koko_core::find::highlight_ranges(text, query, case);
    if ranges.is_empty() {
        return Vec::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut pieces: Vec<SegRow> = Vec::new();
    let push_run = |pieces: &mut Vec<SegRow>, run: &[char], kind: char| {
        let mut piece = String::new();
        for c in run {
            piece.push(*c);
            if *c == ' ' || *c == '\n' {
                pieces.push(SegRow {
                    text: piece.clone(),
                    mark: kind.to_string(),
                });
                piece = String::new();
            }
        }
        if !piece.is_empty() {
            pieces.push(SegRow {
                text: piece.clone(),
                mark: kind.to_string(),
            });
        }
    };
    let mut cursor = 0usize;
    for (start, end) in ranges {
        let in_code = chars[..start].iter().filter(|c| **c == '`').count() % 2 == 1;
        if in_code {
            continue;
        }
        if start > cursor {
            push_run(&mut pieces, &chars[cursor..start], '0');
        }
        let kind = if current_offset == Some(base_offset + start) {
            '2'
        } else {
            '1'
        };
        push_run(&mut pieces, &chars[start..end], kind);
        cursor = end;
    }
    if cursor < chars.len() {
        push_run(&mut pieces, &chars[cursor..], '0');
    }
    pieces
}

pub(crate) fn glyph_name(g: GlyphState) -> &'static str {
    match g {
        GlyphState::Pending => "pending",
        GlyphState::Working => "working",
        GlyphState::Failed => "failed",
        GlyphState::Monitoring => "monitoring",
        GlyphState::Unread => "unread",
        GlyphState::Pinned => "pinned",
        GlyphState::None => "none",
    }
}

/// Splits a unified diff into per-file sections keyed by the
/// `b/` path of each `diff --git` header.
pub(crate) fn split_patch_files(patch: &str) -> Vec<(String, String)> {
    let mut files: Vec<(String, String)> = Vec::new();
    let mut current: Option<(String, String)> = None;
    for line in patch.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            if let Some(done) = current.take() {
                files.push(done);
            }
            let path = rest
                .split(" b/")
                .nth(1)
                .unwrap_or_default()
                .trim()
                .to_string();
            current = Some((path, String::new()));
        }
        if let Some((_, text)) = &mut current {
            text.push_str(line);
            text.push('\n');
        }
    }
    if let Some(done) = current.take() {
        files.push(done);
    }
    files
}

pub(crate) fn row_shape_default() -> RowShape {
    RowShape {
        kind: String::new(),
        key: String::new(),
        id: String::new(),
        project_id: String::new(),
        project_name: String::new(),
        title: String::new(),
        provider_kind: String::new(),
        glyph: "none".to_string(),
        badge: String::new(),
        tags: String::new(),
        side_chat: false,
        snoozed: false,
        selected: false,
        pinned: false,
        open: false,
        first: false,
        active: false,
        count: 0.0,
        expanded: false,
        older: false,
        clear_filter: false,
        depth: 0.0,
        attention: String::new(),
        draft: false,
        phase: String::new(),
        leaving: false,
    }
}

pub(crate) fn row_shape(row: &SidebarRow) -> Value {
    let mut shape = row_shape_default();
    match row {
        SidebarRow::Label { space_name } => {
            shape.kind = "label".to_string();
            shape.key = "__projects".to_string();
            shape.title = space_name.clone().unwrap_or_else(|| "Projects".to_string());
        }
        SidebarRow::Message { text, clear_filter } => {
            shape.kind = "message".to_string();
            shape.key = "__message".to_string();
            shape.title = text.clone();
            shape.clear_filter = *clear_filter;
        }
        SidebarRow::Project {
            id,
            name,
            first,
            open,
            active,
            glyph,
            has_draft,
            ..
        } => {
            shape.kind = "project".to_string();
            shape.key = id.clone();
            shape.id = id.clone();
            shape.project_id = id.clone();
            shape.title = name.clone();
            shape.first = *first;
            shape.open = *open;
            shape.active = *active;
            shape.glyph = glyph_name(*glyph).to_string();
            shape.draft = *has_draft;
        }
        SidebarRow::Thread {
            id,
            project_id,
            title,
            provider_kind,
            glyph,
            badge,
            selected,
            pinned,
            tags,
            side_chat,
            snoozed,
            attention,
            older,
            indent_depth,
            child_count,
            children_open,
            ..
        } => {
            shape.kind = "thread".to_string();
            shape.key = id.clone();
            shape.id = id.clone();
            shape.project_id = project_id.clone();
            shape.title = title.clone();
            shape.provider_kind = provider_kind.clone();
            shape.glyph = glyph_name(*glyph).to_string();
            shape.badge = badge.unwrap_or_default().to_string();
            shape.selected = *selected;
            shape.pinned = *pinned;
            shape.tags = tags.join(", ");
            shape.side_chat = *side_chat;
            shape.snoozed = *snoozed;
            shape.older = *older;
            shape.count = *child_count as f64;
            shape.expanded = *children_open;
            shape.depth = *indent_depth as f64;
            shape.attention = match attention {
                Some(koko_core::sidebar::AttentionKind::Blocked) => "blocked".to_string(),
                Some(koko_core::sidebar::AttentionKind::Failed) => "failed".to_string(),
                Some(koko_core::sidebar::AttentionKind::Done) => "done".to_string(),
                None => String::new(),
            };
        }
        SidebarRow::Child {
            id,
            project_id,
            title,
            provider_kind,
            glyph,
            badge,
            selected,
            phase_word,
            leaving,
            indent_depth,
            child_count,
            children_open,
            ..
        } => {
            shape.kind = "child".to_string();
            shape.key = id.clone();
            shape.id = id.clone();
            shape.project_id = project_id.clone();
            shape.title = title.clone();
            shape.provider_kind = provider_kind.clone();
            shape.glyph = glyph_name(*glyph).to_string();
            shape.badge = badge.unwrap_or_default().to_string();
            shape.selected = *selected;
            shape.count = *child_count as f64;
            shape.expanded = *children_open;
            shape.depth = *indent_depth as f64;
            shape.phase = phase_word.to_string();
            shape.leaving = *leaving;
        }
        SidebarRow::More {
            project_id,
            count,
            expanded,
            older,
        } => {
            shape.kind = "more".to_string();
            shape.key = format!(
                "{project_id}:{}",
                if *older { "older-more" } else { "more" }
            );
            shape.project_id = project_id.clone();
            shape.count = f64::from(*count);
            shape.expanded = *expanded;
            shape.older = *older;
        }
        SidebarRow::Older { project_id, open } => {
            shape.kind = "older".to_string();
            shape.key = format!("{project_id}:older");
            shape.project_id = project_id.clone();
            shape.open = *open;
        }
        SidebarRow::Archived { project_id } => {
            shape.kind = "archived".to_string();
            shape.key = format!("{project_id}:archived");
            shape.project_id = project_id.clone();
        }
        SidebarRow::NoThreads { project_id } => {
            shape.kind = "nothreads".to_string();
            shape.key = format!("{project_id}:empty");
            shape.project_id = project_id.clone();
        }
        SidebarRow::CreateCoordinator { project_id } => {
            shape.kind = "coordinator".to_string();
            shape.key = format!("{project_id}:coordinator");
            shape.project_id = project_id.clone();
            shape.title = "Create coordinator".to_string();
        }
        SidebarRow::Recents { open } => {
            shape.kind = "recents".to_string();
            shape.key = "__recents".to_string();
            shape.open = *open;
        }
    }
    shape.to_value()
}

pub(crate) fn arg_str(args: &[Value], index: usize) -> String {
    args.get(index)
        .map(|v| v.text().to_string())
        .unwrap_or_default()
}

pub(crate) fn arg_f64(args: &[Value], index: usize) -> f64 {
    match args.get(index) {
        Some(Value::Number(n)) => *n,
        _ => 0.0,
    }
}

/// Percent-encodes a query value (path segments keep `/` readable
/// for the daemon's path handling; only reserved bytes encode).
pub(crate) fn url_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Sniffs an image media type from magic bytes.
pub(crate) fn image_media_type(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        "image/png"
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else if bytes.starts_with(b"GIF8") {
        "image/gif"
    } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else {
        "image/png"
    }
}

/// Standard base64 encoder (image data URLs).
pub(crate) fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        out.push(TABLE[(b[0] >> 2) as usize] as char);
        out.push(TABLE[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(b[2] & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Minimal standard base64 decoder for storage read replies (the
/// payload is our own small JSON file).
pub(crate) fn base64_decode(input: &str) -> Result<Vec<u8>, ()> {
    fn val(c: u8) -> Result<u32, ()> {
        match c {
            b'A'..=b'Z' => Ok(u32::from(c - b'A')),
            b'a'..=b'z' => Ok(u32::from(c - b'a') + 26),
            b'0'..=b'9' => Ok(u32::from(c - b'0') + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err(()),
        }
    }
    let bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        if chunk.len() < 2 {
            return Err(());
        }
        let mut acc: u32 = 0;
        let mut pad = 0;
        for (i, &c) in chunk.iter().enumerate() {
            acc <<= 6;
            if c == b'=' {
                pad += 1;
            } else {
                acc |= val(c)?;
            }
            let _ = i;
        }
        acc <<= 6 * (4 - chunk.len());
        out.push((acc >> 16) as u8);
        if chunk.len() > 2 && pad < 2 {
            out.push((acc >> 8) as u8);
        }
        if chunk.len() > 3 && pad < 1 {
            out.push(acc as u8);
        }
    }
    Ok(out)
}
