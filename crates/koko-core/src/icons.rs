//! Icon-pack glyphs (M6): the six predownloaded sets, drawn as
//! hand-authored SVG and handed to the contract as `data:` image
//! URLs (the same channel transcript/attachment images use; the
//! contract has no custom-path primitive, only `symbol:` roles and
//! image sources). Each pack is a real style — palette, ink, and
//! decoration differ — so picking a set visibly re-skins every file,
//! folder, change, editor-tab, and project row that carries an
//! `icon` field. Downloadable packs still need the fetch/sanitize/
//! verify install path; until then selection resolves to a
//! predownloaded set (see `settings::IconSelection`).

/// What a glyph depicts. Extension decides for files; directories
/// and projects are always `Folder`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    /// Folder glyph.
    Folder,
    /// Code glyph.
    Code,
    /// Image glyph.
    Image,
    /// Doc glyph.
    Doc,
    /// Config glyph.
    Config,
    /// Archive glyph.
    Archive,
    /// Audio glyph.
    Audio,
    /// File glyph.
    File,
}

impl IconKind {
    /// Classify a file name by extension (case-insensitive).
    #[must_use]
    pub fn for_file_name(name: &str) -> Self {
        let ext = name
            .rsplit('.')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        match ext.as_str() {
            "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go" | "c" | "h" | "cpp" | "hpp"
            | "java" | "kt" | "swift" | "rb" | "sh" | "html" | "css" | "sql" => Self::Code,
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "ico" | "bmp" => Self::Image,
            "md" | "txt" | "pdf" | "doc" | "docx" | "rtf" | "odt" => Self::Doc,
            "toml" | "json" | "yaml" | "yml" | "ini" | "cfg" | "env" | "lock" => Self::Config,
            "zip" | "tar" | "gz" | "xz" | "7z" | "rar" => Self::Archive,
            "mp3" | "wav" | "flac" | "ogg" | "m4a" => Self::Audio,
            _ => Self::File,
        }
    }
}

/// One pack's drawing style.
#[allow(
    clippy::struct_excessive_bools,
    reason = "pack style flags are independent decorations"
)]
struct Style {
    /// Main fill per kind family (folder, code, image, doc, other).
    fills: [&'static str; 5],
    /// Secondary/duotone fill.
    accent: &'static str,
    /// Ink stroke colour; empty for strokeless packs.
    ink: &'static str,
    stroke_width: &'static str,
    /// Corner radius for the file body.
    radius: &'static str,
    /// Tiny face (kawaii).
    face: bool,
    /// Offset shadow layer (kubai).
    layered: bool,
    /// Soft top highlight (clay).
    highlight: bool,
    /// Outline only, no fill (line).
    outline: bool,
}

fn style(pack: &str) -> Style {
    match pack {
        "kawaii" => Style {
            fills: ["#ffd6e8", "#c9e7ff", "#ffe9b8", "#e3d7ff", "#d8f3dc"],
            accent: "#ff9ec4",
            ink: "#c97b9b",
            stroke_width: "1.4",
            radius: "4",
            face: true,
            layered: false,
            highlight: false,
            outline: false,
        },
        "kubai" => Style {
            fills: ["#4a7dd4", "#3b6bc0", "#5b8fe0", "#2f5aa8", "#6ea3e8"],
            accent: "#bcd4f7",
            ink: "#24497f",
            stroke_width: "1.2",
            radius: "3",
            face: false,
            layered: true,
            highlight: false,
            outline: false,
        },
        "current" => Style {
            fills: ["#5b6b7f", "#5b6b7f", "#5b6b7f", "#5b6b7f", "#5b6b7f"],
            accent: "#aeb9c6",
            ink: "",
            stroke_width: "0",
            radius: "3",
            face: false,
            layered: false,
            highlight: false,
            outline: false,
        },
        "line" => Style {
            fills: ["none", "none", "none", "none", "none"],
            accent: "none",
            ink: "#8a8f98",
            stroke_width: "1.6",
            radius: "3",
            face: false,
            layered: false,
            highlight: false,
            outline: true,
        },
        "clay" => Style {
            fills: ["#f2b880", "#9fc5e8", "#f7d774", "#c3a6e0", "#a8d8b9"],
            accent: "#ffffff",
            ink: "#ffffff",
            stroke_width: "2.2",
            radius: "5",
            face: false,
            layered: false,
            highlight: true,
            outline: false,
        },
        // anime (default): cel colour, ink outlines.
        _ => Style {
            fills: ["#ffb340", "#4da3ff", "#ff7eb6", "#7ed957", "#b18cff"],
            accent: "#fff3d6",
            ink: "#26303c",
            stroke_width: "1.5",
            radius: "2.5",
            face: false,
            layered: false,
            highlight: false,
            outline: false,
        },
    }
}

fn fill_for(style: &Style, kind: IconKind) -> &'static str {
    match kind {
        IconKind::Folder => style.fills[0],
        IconKind::Code => style.fills[1],
        IconKind::Image => style.fills[2],
        IconKind::Doc => style.fills[3],
        IconKind::Config | IconKind::Archive | IconKind::Audio | IconKind::File => style.fills[4],
    }
}

/// Small kind mark drawn inside the file body, in accent/ink.
fn mark(kind: IconKind, colour: &str) -> String {
    match kind {
        IconKind::Code => format!(
            "<path d='M9 9.5 6.5 12 9 14.5M15 9.5l2.5 2.5L15 14.5' fill='none' stroke='{colour}' stroke-width='1.6' stroke-linecap='round' stroke-linejoin='round'/>"
        ),
        IconKind::Image => format!(
            "<circle cx='9' cy='9.5' r='1.6' fill='{colour}'/><path d='M6 17l3.5-4 2.5 2.5L15 12l3 5z' fill='{colour}'/>"
        ),
        IconKind::Doc => format!(
            "<path d='M8.5 10h7M8.5 13h7M8.5 16h4.5' stroke='{colour}' stroke-width='1.6' stroke-linecap='round'/>"
        ),
        IconKind::Config => format!(
            "<circle cx='12' cy='12.5' r='2.2' fill='none' stroke='{colour}' stroke-width='1.6'/><path d='M12 7v2M12 16v2M6.5 12.5h2M15.5 12.5h2' stroke='{colour}' stroke-width='1.6' stroke-linecap='round'/>"
        ),
        IconKind::Archive => format!(
            "<path d='M9 5v14M9 8h6M9 11h6M9 14h6' stroke='{colour}' stroke-width='1.6' stroke-linecap='round'/>"
        ),
        IconKind::Audio => format!(
            "<path d='M10 16.5V8l6-1.5v8' fill='none' stroke='{colour}' stroke-width='1.6' stroke-linejoin='round'/><circle cx='8' cy='16.5' r='2' fill='{colour}'/><circle cx='14' cy='14.5' r='2' fill='{colour}'/>"
        ),
        IconKind::Folder | IconKind::File => String::new(),
    }
}

/// Raw SVG for one glyph.
fn svg(pack: &str, kind: IconKind) -> String {
    use std::fmt::Write as _;
    let s = style(pack);
    let fill = fill_for(&s, kind);
    let stroke = if s.ink.is_empty() {
        String::new()
    } else {
        format!(" stroke='{}' stroke-width='{}'", s.ink, s.stroke_width)
    };
    let mark_colour = if s.outline || s.ink.is_empty() {
        if s.outline { s.ink } else { s.accent }
    } else {
        s.ink
    };
    let mut body = String::new();
    if s.layered {
        let _ = write!(
            body,
            "<rect x='5.5' y='5.5' width='14' height='14' rx='{}' fill='{}' opacity='0.45'/>",
            s.radius, s.accent
        );
    }
    if kind == IconKind::Folder {
        let _ = write!(
            body,
            "<path d='M3 6.5A1.5 1.5 0 0 1 4.5 5h4l2 2.5h9A1.5 1.5 0 0 1 21 9v8.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z' fill='{fill}'{stroke} stroke-linejoin='round'/>"
        );
        if !s.outline {
            let _ = write!(
                body,
                "<path d='M3 10h18v7.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z' fill='{}' opacity='0.35'/>",
                s.accent
            );
        }
    } else {
        let _ = write!(
            body,
            "<path d='M6 3.5A1.5 1.5 0 0 1 7.5 2h6L19 7.5v13A1.5 1.5 0 0 1 17.5 22h-10A1.5 1.5 0 0 1 6 20.5z' fill='{fill}'{stroke} stroke-linejoin='round'/>"
        );
        let _ = write!(
            body,
            "<path d='M13.5 2v5.5H19z' fill='{}'{stroke} stroke-linejoin='round'/>",
            s.accent
        );
        body.push_str(&mark(kind, mark_colour));
    }
    if s.highlight {
        body.push_str("<ellipse cx='9' cy='7' rx='4.5' ry='2' fill='#ffffff' opacity='0.45'/>");
    }
    if s.face {
        let _ = write!(
            body,
            "<circle cx='9.5' cy='13' r='1' fill='{0}'/><circle cx='14.5' cy='13' r='1' fill='{0}'/><path d='M10.8 15.4q1.2 1 2.4 0' fill='none' stroke='{0}' stroke-width='1.1' stroke-linecap='round'/>",
            s.ink
        );
    }
    format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'>{body}</svg>")
}

/// Percent-encode the characters a `data:` URL cannot carry raw.
fn encode(svg: &str) -> String {
    let mut out = String::with_capacity(svg.len() * 2);
    for b in svg.bytes() {
        match b {
            b'#' => out.push_str("%23"),
            b'<' => out.push_str("%3C"),
            b'>' => out.push_str("%3E"),
            b'"' => out.push_str("%22"),
            b' ' => out.push_str("%20"),
            _ => out.push(b as char),
        }
    }
    out
}

/// `data:image/svg+xml` URL for `kind` in the selected pack.
/// Unknown/downloadable pack ids draw as the default set, matching
/// `IconSelection` resolution.
#[must_use]
pub fn icon_data_url(pack: &str, kind: IconKind) -> String {
    format!("data:image/svg+xml,{}", encode(&svg(pack, kind)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::PREDOWNLOADED_PACKS;

    #[test]
    fn every_pack_draws_distinctly() {
        for kind in [IconKind::Folder, IconKind::Code, IconKind::File] {
            let urls: Vec<String> = PREDOWNLOADED_PACKS
                .iter()
                .map(|p| icon_data_url(p.id, kind))
                .collect();
            for (i, a) in urls.iter().enumerate() {
                assert!(a.starts_with("data:image/svg+xml,%3Csvg"), "{a}");
                assert!(!a.contains('#'), "raw # breaks data URLs: {a}");
                for b in &urls[i + 1..] {
                    assert_ne!(a, b, "packs must visibly differ for {kind:?}");
                }
            }
        }
    }

    #[test]
    fn kinds_and_extensions_classify() {
        assert_eq!(IconKind::for_file_name("main.rs"), IconKind::Code);
        assert_eq!(IconKind::for_file_name("PHOTO.PNG"), IconKind::Image);
        assert_eq!(IconKind::for_file_name("Cargo.toml"), IconKind::Config);
        assert_eq!(IconKind::for_file_name("README"), IconKind::File);
        assert_ne!(
            icon_data_url("anime", IconKind::Code),
            icon_data_url("anime", IconKind::Doc)
        );
        // Unknown pack falls back to the default drawing.
        assert_eq!(
            icon_data_url("deleted-pack", IconKind::Folder),
            icon_data_url("anime", IconKind::Folder)
        );
    }
}
