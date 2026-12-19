//! Small formatting/classification helpers.

pub(super) fn str_field(v: &serde_json::Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .unwrap_or_default()
        .to_string()
}

pub(super) fn file_name_of(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}

pub(super) fn sanitize_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub(super) fn media_type_for(name: &str) -> String {
    let lower = name.to_lowercase();
    if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".gif") {
        "image/gif"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".txt") || lower.ends_with(".md") {
        "text/plain"
    } else if lower.ends_with(".pdf") {
        "application/pdf"
    } else {
        "application/octet-stream"
    }
    .to_string()
}

pub(super) fn size_label(size: u64) -> String {
    if size >= 1024 * 1024 {
        format!("{:.1} MB", size as f64 / (1024.0 * 1024.0))
    } else if size >= 1024 {
        format!("{:.0} KB", size as f64 / 1024.0)
    } else {
        format!("{size} B")
    }
}

pub(super) fn compact_tokens(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        format!("{:.1}M", tokens as f64 / 1_000_000.0)
    } else if tokens >= 1000 {
        format!("{}k", tokens / 1000)
    } else {
        tokens.to_string()
    }
}

pub(super) fn epoch_time(epoch_ms: i64) -> String {
    // Epoch milliseconds → `HH:MM` UTC (popover detail).
    let secs = epoch_ms.div_euclid(1000);
    let day = secs.rem_euclid(86_400);
    format!("{:02}:{:02}", day / 3600, (day % 3600) / 60)
}

/// Icon-pack glyph for a completion row (M6), or "" when the row
/// has no file to classify: thread/skill/plugin/command rows keep
/// their `symbol:` role in the contract rather than borrowing a
/// file glyph they do not depict. File and image rows carry the
/// path/name as their title, so classification reuses
/// `IconKind::for_file_name`; the Files command is a folder.
pub(super) fn completion_glyph(pack: &str, icon: &str, title: &str) -> String {
    let kind = match icon {
        "file" | "image" => koko_core::icons::IconKind::for_file_name(title),
        "folder" => koko_core::icons::IconKind::Folder,
        _ => return String::new(),
    };
    koko_core::icons::icon_data_url(pack, kind)
}
