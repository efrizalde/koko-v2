//! Icon-pack glyphs (M6): the six predownloaded sets, drawn as
//! hand-authored SVG and handed to the contract as `data:` image
//! URLs (the same channel transcript/attachment images use; the
//! contract has no custom-path primitive, only `symbol:` roles and
//! image sources). Each pack is a real style — palette, ink, and
//! decoration differ — so picking a set visibly re-skins every file,
//! folder, change, editor-tab, and project row that carries an
//! `icon` field. Anime/Kawaii/Kubai/Current are the animated sets
//! (#1087): their glyphs carry a small self-contained SMIL motion,
//! which runs inside an image context; Line/Clay stay static.
//! The tintable sets (Current/Line) cannot actually follow the
//! caller's tint through this channel — an SVG loaded as an image
//! inherits nothing, so `currentColor` would resolve to black —
//! so they ship fixed mid-tone ink that reads on light and dark
//! surfaces instead of claiming a tint they cannot receive.
//! Downloadable packs still need the fetch/sanitize/verify install
//! path, and no pack catalogue, artwork, or install protocol
//! exists in this repo or in `koko-protocol`; until one lands,
//! selection resolves to a predownloaded set (see
//! `settings::IconSelection`) and the picker does not offer
//! downloadable packs rather than offering them broken.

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
    /// Video glyph.
    Video,
    /// File glyph.
    File,
}

impl IconKind {
    /// Classify a file name (or path; only the last component
    /// counts) by well-known name, then extension, case-insensitive.
    /// Dotfiles classify by their full name (`.gitignore` is config,
    /// not an extension), and a trailing dot is no extension.
    #[must_use]
    pub fn for_file_name(name: &str) -> Self {
        // Padding around a wire-reported name is not part of
        // it: " main.rs " classifies like "main.rs".
        let base = name
            .trim()
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        match base.as_str() {
            "dockerfile" | "containerfile" | "makefile" | "cmakelists.txt" | "justfile"
            | "rakefile" | "gemfile" | "vagrantfile" | "brewfile" => return Self::Code,
            "license" | "licence" | "copying" | "notice" | "authors" | "changelog" | "readme"
            | "contributing" => return Self::Doc,
            ".gitignore" | ".gitattributes" | ".gitmodules" | ".dockerignore" | ".editorconfig"
            | ".npmrc" | ".nvmrc" | ".tool-versions" | ".envrc" | "go.mod" | "go.sum"
            | "pipfile" => {
                return Self::Config;
            }
            // Suffixed variants keep the family: Dockerfile.dev,
            // LICENSE-MIT.
            _ if base.starts_with("dockerfile.") || base.starts_with("containerfile.") => {
                return Self::Code;
            }
            _ if base.starts_with("license-")
                || base.starts_with("licence-")
                || base.starts_with("license.")
                || base.starts_with("licence.") =>
            {
                return Self::Doc;
            }
            _ if base == ".env" || base.starts_with(".env.") => return Self::Config,
            _ => {}
        }
        let ext = match base.rsplit_once('.') {
            Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => ext,
            _ => return Self::File,
        };
        match ext {
            "rs" | "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" | "py" | "pyi"
            | "go" | "c" | "h" | "cpp" | "cc" | "cxx" | "hpp" | "hh" | "java" | "kt" | "kts"
            | "swift" | "rb" | "sh" | "bash" | "zsh" | "fish" | "html" | "htm" | "css" | "scss"
            | "sass" | "less" | "sql" | "vue" | "svelte" | "php" | "cs" | "fs" | "ex" | "exs"
            | "erl" | "clj" | "cljs" | "scala" | "pl" | "pm" | "lua" | "r" | "dart" | "groovy"
            | "ps1" | "bat" | "cmd" | "hs" | "ml" | "zig" | "nim" | "sol" | "nix" => Self::Code,
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "ico" | "bmp" | "avif" | "tif"
            | "tiff" | "heic" | "heif" => Self::Image,
            "md" | "markdown" | "txt" | "pdf" | "doc" | "docx" | "rtf" | "odt" | "epub"
            | "mobi" | "tex" | "csv" | "tsv" | "xls" | "xlsx" | "ods" | "ppt" | "pptx" | "odp" => {
                Self::Doc
            }
            "toml" | "json" | "jsonc" | "yaml" | "yml" | "ini" | "cfg" | "conf" | "env"
            | "lock" | "properties" | "gradle" | "plist" | "xml" => Self::Config,
            "zip" | "tar" | "gz" | "tgz" | "xz" | "bz2" | "zst" | "7z" | "rar" | "deb" | "rpm"
            | "dmg" | "iso" | "jar" | "war" => Self::Archive,
            "mp3" | "wav" | "flac" | "ogg" | "oga" | "m4a" | "aac" | "opus" | "mid" | "midi"
            | "aiff" => Self::Audio,
            "mp4" | "m4v" | "mov" | "webm" | "mkv" | "avi" | "wmv" | "mpg" | "mpeg" => Self::Video,
            _ => Self::File,
        }
    }
}

/// A pack's idle motion. The animated sets (#1087) move a little;
/// the rest are static. Motion is SMIL inside the SVG, so it runs
/// in an image context with no host support.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Motion {
    /// No motion (Line, Clay).
    Still,
    /// Gentle vertical bob (Anime, Kawaii).
    Bob,
    /// The offset shadow layer breathes (Kubai).
    LayerPulse,
    /// The duotone accent breathes (Current).
    AccentPulse,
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
    /// Idle motion for the animated sets.
    motion: Motion,
}

fn style(pack: &str) -> Style {
    // Padding is not part of a pack id (selection
    // resolution trims too); case stays significant.
    match pack.trim() {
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
            motion: Motion::Bob,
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
            motion: Motion::LayerPulse,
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
            motion: Motion::AccentPulse,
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
            motion: Motion::Still,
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
            motion: Motion::Still,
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
            motion: Motion::Bob,
        },
    }
}

fn fill_for(style: &Style, kind: IconKind) -> &'static str {
    match kind {
        IconKind::Folder => style.fills[0],
        IconKind::Code => style.fills[1],
        IconKind::Image => style.fills[2],
        IconKind::Doc => style.fills[3],
        IconKind::Config
        | IconKind::Archive
        | IconKind::Audio
        | IconKind::Video
        | IconKind::File => style.fills[4],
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
        IconKind::Video => format!("<path d='M9.5 8.5v8l7-4z' fill='{colour}'/>"),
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
        // Kubai's shadow layer breathes behind the body.
        let pulse = if s.motion == Motion::LayerPulse {
            "<animate attributeName='opacity' values='0.45;0.18;0.45' dur='3.6s' repeatCount='indefinite'/>"
        } else {
            ""
        };
        let _ = write!(
            body,
            "<rect x='5.5' y='5.5' width='14' height='14' rx='{}' fill='{}' opacity='0.45'>{pulse}</rect>",
            s.radius, s.accent
        );
    }
    // Current's duotone accent breathes; other packs keep it flat.
    let accent_pulse = |base: &str| -> String {
        if s.motion == Motion::AccentPulse {
            format!(
                "<animate attributeName='opacity' values='{base};0.55;{base}' dur='3.2s' repeatCount='indefinite'/>"
            )
        } else {
            String::new()
        }
    };
    if kind == IconKind::Folder {
        let _ = write!(
            body,
            "<path d='M3 6.5A1.5 1.5 0 0 1 4.5 5h4l2 2.5h9A1.5 1.5 0 0 1 21 9v8.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z' fill='{fill}'{stroke} stroke-linejoin='round'/>"
        );
        if !s.outline {
            let _ = write!(
                body,
                "<path d='M3 10h18v7.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z' fill='{}' opacity='0.35'>{}</path>",
                s.accent,
                accent_pulse("0.35")
            );
        }
    } else {
        let _ = write!(
            body,
            "<path d='M6 3.5A1.5 1.5 0 0 1 7.5 2h6L19 7.5v13A1.5 1.5 0 0 1 17.5 22h-10A1.5 1.5 0 0 1 6 20.5z' fill='{fill}'{stroke} stroke-linejoin='round'/>"
        );
        let _ = write!(
            body,
            "<path d='M13.5 2v5.5H19z' fill='{}'{stroke} stroke-linejoin='round'>{}</path>",
            s.accent,
            accent_pulse("1")
        );
        body.push_str(&mark(kind, mark_colour));
    }
    if s.highlight {
        body.push_str("<ellipse cx='9' cy='7' rx='4.5' ry='2' fill='#ffffff' opacity='0.45'/>");
    }
    if s.face {
        // Kawaii blinks: the eyes squash briefly once per cycle.
        let blink = "<animate attributeName='r' values='1;1;0.15;1;1' keyTimes='0;0.86;0.9;0.94;1' dur='3.4s' repeatCount='indefinite'/>";
        let _ = write!(
            body,
            "<circle cx='9.5' cy='13' r='1' fill='{0}'>{blink}</circle><circle cx='14.5' cy='13' r='1' fill='{0}'>{blink}</circle><path d='M10.8 15.4q1.2 1 2.4 0' fill='none' stroke='{0}' stroke-width='1.1' stroke-linecap='round'/>",
            s.ink
        );
    }
    if s.motion == Motion::Bob {
        // Anime/Kawaii idle bob, under a pixel at row size.
        body = format!(
            "<g><animateTransform attributeName='transform' type='translate' values='0 0;0 -0.7;0 0' dur='2.8s' repeatCount='indefinite'/>{body}</g>"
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
            // SMIL value lists; a raw ';' invites mediatype parsing.
            b';' => out.push_str("%3B"),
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
    fn animated_sets_move_and_static_sets_do_not() {
        for pack in ["anime", "kawaii", "kubai", "current"] {
            for kind in [IconKind::Folder, IconKind::Code] {
                let url = icon_data_url(pack, kind);
                assert!(url.contains("animate"), "{pack} {kind:?} must move: {url}");
                assert!(!url.contains(';'), "raw ; in data URL: {url}");
            }
        }
        for pack in ["line", "clay"] {
            assert!(
                !icon_data_url(pack, IconKind::Folder).contains("animate"),
                "{pack} is a static set"
            );
        }
    }

    #[test]
    fn kinds_and_extensions_classify() {
        assert_eq!(IconKind::for_file_name("main.rs"), IconKind::Code);
        assert_eq!(IconKind::for_file_name("PHOTO.PNG"), IconKind::Image);
        assert_eq!(IconKind::for_file_name("Cargo.toml"), IconKind::Config);
        assert_eq!(IconKind::for_file_name("README"), IconKind::Doc);
        assert_eq!(IconKind::for_file_name("clip.mp4"), IconKind::Video);
        assert_eq!(IconKind::for_file_name("song.opus"), IconKind::Audio);
        assert_eq!(IconKind::for_file_name("backup.tar.gz"), IconKind::Archive);
        assert_eq!(IconKind::for_file_name("sheet.xlsx"), IconKind::Doc);
        // Well-known names and dotfiles, not extensions.
        assert_eq!(IconKind::for_file_name("Dockerfile"), IconKind::Code);
        assert_eq!(IconKind::for_file_name("LICENSE"), IconKind::Doc);
        assert_eq!(IconKind::for_file_name(".gitignore"), IconKind::Config);
        assert_eq!(IconKind::for_file_name(".env.local"), IconKind::Config);
        // Paths classify by last component; a dot in a directory or
        // a trailing dot is not an extension.
        assert_eq!(IconKind::for_file_name("src/main.rs"), IconKind::Code);
        assert_eq!(IconKind::for_file_name("my.dir/Makefile"), IconKind::Code);
        assert_eq!(IconKind::for_file_name("my.dir/plain"), IconKind::File);
        assert_eq!(IconKind::for_file_name("notes."), IconKind::File);
        assert_eq!(IconKind::for_file_name("mystery.xyz"), IconKind::File);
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

    #[test]
    fn variant_well_known_names_classify() {
        // Suffixed variants of the well-known names keep the
        // family glyph instead of falling to a plain file.
        assert_eq!(IconKind::for_file_name("Dockerfile.dev"), IconKind::Code);
        assert_eq!(IconKind::for_file_name("Containerfile"), IconKind::Code);
        assert_eq!(IconKind::for_file_name("LICENSE-MIT"), IconKind::Doc);
        assert_eq!(IconKind::for_file_name("LICENCE.txt"), IconKind::Doc);
        assert_eq!(IconKind::for_file_name(".envrc"), IconKind::Config);
        assert_eq!(IconKind::for_file_name("Cargo.lock"), IconKind::Config);
        // A dotfile with a real extension classifies by it.
        assert_eq!(IconKind::for_file_name(".hidden.rs"), IconKind::Code);
        assert_eq!(IconKind::for_file_name(".hidden"), IconKind::File);
        // Windows separators and mixed case in paths.
        assert_eq!(
            IconKind::for_file_name("C:\\work\\PHOTO.HEIC"),
            IconKind::Image
        );
        assert_eq!(IconKind::for_file_name(""), IconKind::File);
    }

    #[test]
    fn every_pack_and_kind_encodes_a_clean_data_url() {
        // The whole matrix, not just folder/code/file: a raw
        // `#`, `;`, space, quote or angle bracket anywhere in a
        // glyph breaks the data URL it rides in.
        let kinds = [
            IconKind::Folder,
            IconKind::Code,
            IconKind::Image,
            IconKind::Doc,
            IconKind::Config,
            IconKind::Archive,
            IconKind::Audio,
            IconKind::Video,
            IconKind::File,
        ];
        for pack in PREDOWNLOADED_PACKS {
            for kind in kinds {
                let url = icon_data_url(pack.id, kind);
                assert!(url.starts_with("data:image/svg+xml,%3Csvg"), "{url}");
                assert!(url.ends_with("%3E"), "{url}");
                for raw in ['#', ';', ' ', '"', '<', '>', '\n'] {
                    assert!(!url.contains(raw), "{pack:?} {kind:?} raw {raw:?}: {url}");
                }
                assert!(url.is_ascii(), "{url}");
            }
        }
        // Kinds sharing a fill family still draw distinct marks.
        let marks: Vec<String> = kinds
            .iter()
            .map(|kind| icon_data_url("anime", *kind))
            .collect();
        for (i, a) in marks.iter().enumerate() {
            for b in &marks[i + 1..] {
                assert_ne!(a, b);
            }
        }
        // Pack ids are exact: a differently-cased id is unknown
        // and draws the default set, like a deleted pack.
        assert_eq!(
            icon_data_url("Kawaii", IconKind::Folder),
            icon_data_url("anime", IconKind::Folder)
        );
    }

    #[test]
    fn classification_precedence_and_path_edges() {
        // Well-known prefixes beat the extension they carry.
        assert_eq!(IconKind::for_file_name("Dockerfile.txt"), IconKind::Code);
        assert_eq!(IconKind::for_file_name("LICENSE.rs"), IconKind::Doc);
        assert_eq!(IconKind::for_file_name(".env.production"), IconKind::Config);
        // But a merely similar stem classifies by extension.
        assert_eq!(IconKind::for_file_name("Makefile.toml"), IconKind::Config);
        assert_eq!(IconKind::for_file_name("dockerfiles.rs"), IconKind::Code);
        assert_eq!(IconKind::for_file_name("mylicense"), IconKind::File);
        // Extension needs a stem: bare names and dotfiles with no
        // known name stay plain files.
        assert_eq!(IconKind::for_file_name("env"), IconKind::File);
        assert_eq!(IconKind::for_file_name("x.env"), IconKind::Config);
        assert_eq!(IconKind::for_file_name(".rs"), IconKind::File);
        // Trailing separators and bare directories have no name.
        assert_eq!(IconKind::for_file_name("src/"), IconKind::File);
        assert_eq!(IconKind::for_file_name("a/b.rs/"), IconKind::File);
        assert_eq!(IconKind::for_file_name("/"), IconKind::File);
        // Only the last extension counts, and unicode stems are
        // fine while the extension fold is ASCII-only.
        assert_eq!(IconKind::for_file_name("backup.tar"), IconKind::Archive);
        assert_eq!(IconKind::for_file_name("résumé.PDF"), IconKind::Doc);
        assert_eq!(IconKind::for_file_name("photo.HEİC"), IconKind::File);
    }

    #[test]
    fn module_and_lockfile_names_classify_as_config() {
        // Manifests whose extension alone says nothing still
        // read as config, in any case and under a path.
        for name in ["go.mod", "go.sum", "Pipfile", "repo/GO.MOD"] {
            assert_eq!(IconKind::for_file_name(name), IconKind::Config, "{name}");
        }
        // But a merely similar stem keeps its own extension.
        assert_eq!(IconKind::for_file_name("go.mod.rs"), IconKind::Code);
        assert_eq!(IconKind::for_file_name("mygo.mod"), IconKind::File);
        assert_eq!(IconKind::for_file_name("flake.nix"), IconKind::Code);
    }

    #[test]
    fn padded_names_classify_like_their_trimmed_spelling() {
        // Padding from a wire report must not demote a known
        // name or extension to a plain file.
        assert_eq!(IconKind::for_file_name(" main.rs "), IconKind::Code);
        assert_eq!(IconKind::for_file_name("src/ PHOTO.PNG"), IconKind::Image);
        assert_eq!(IconKind::for_file_name(" Dockerfile "), IconKind::Code);
        assert_eq!(IconKind::for_file_name(" .env.local "), IconKind::Config);
        assert_eq!(IconKind::for_file_name("   "), IconKind::File);
    }

    #[test]
    fn padded_pack_id_draws_that_pack() {
        // Padding is not part of a pack id (selection
        // resolution trims too); unknown ids still draw
        // the default set.
        assert_eq!(
            icon_data_url(" kawaii ", IconKind::Folder),
            icon_data_url("kawaii", IconKind::Folder)
        );
        assert_ne!(
            icon_data_url(" kawaii ", IconKind::Folder),
            icon_data_url("anime", IconKind::Folder)
        );
    }
}
