//! Markdown, code-fence, image-and diff-run splitting.
//! Split from `transcript.rs` verbatim; public paths are
//! re-exported by the parent module.

// ---------------------------------------------------------------------------
// Markdown splitting
// ---------------------------------------------------------------------------

/// One part of an assistant Markdown text.
#[derive(Debug, Clone, PartialEq)]
pub enum MarkdownPart {
    /// Prose (rendered by the native Markdown reader).
    Prose(String),
    /// A fenced code block.
    Code {
        /// Language (first word of the info string; `text` fallback).
        lang: String,
        /// Exact fence source.
        code: String,
    },
    /// A Markdown image line.
    Image {
        /// Alt text.
        alt: String,
        /// Source as written.
        src: String,
    },
}

/// Splits Markdown into prose / code / image parts. Fences are
/// triple-backtick or triple-tilde; image lines split out of prose.
#[must_use]
pub fn split_markdown(text: &str) -> Vec<MarkdownPart> {
    let mut parts = Vec::new();
    let mut prose = String::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim_start();
        if let Some(fence) = fence_open(trimmed) {
            if prose.trim().is_empty() {
                prose.clear();
            } else {
                push_prose(&mut parts, &std::mem::take(&mut prose));
            }
            let mut code = String::new();
            for inner in lines.by_ref() {
                if inner.trim_start().starts_with(fence) {
                    break;
                }
                code.push_str(inner);
                code.push('\n');
            }
            let lang = trimmed[fence.len()..]
                .split_whitespace()
                .next()
                .unwrap_or("text")
                .to_string();
            parts.push(MarkdownPart::Code { lang, code });
        } else {
            prose.push_str(line);
            prose.push('\n');
        }
    }
    if !prose.trim().is_empty() {
        push_prose(&mut parts, &prose);
    }
    parts
}

fn fence_open(trimmed: &str) -> Option<&'static str> {
    if trimmed.starts_with("```") {
        Some("```")
    } else if trimmed.starts_with("~~~") {
        Some("~~~")
    } else {
        None
    }
}

fn push_prose(parts: &mut Vec<MarkdownPart>, prose: &str) {
    // Split image lines out of prose.
    let mut buf = String::new();
    for line in prose.lines() {
        if let Some((alt, src)) = image_line(line.trim()) {
            if buf.trim().is_empty() {
                buf.clear();
            } else {
                parts.push(MarkdownPart::Prose(std::mem::take(&mut buf)));
            }
            parts.push(MarkdownPart::Image { alt, src });
        } else {
            buf.push_str(line);
            buf.push('\n');
        }
    }
    if !buf.trim().is_empty() {
        parts.push(MarkdownPart::Prose(buf));
    }
}

fn image_line(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix("![")?;
    let (alt, rest) = rest.split_once("](")?;
    let src = rest.strip_suffix(')')?;
    Some((alt.to_string(), src.trim().to_string()))
}

/// One run of a diff fence.
#[derive(Debug, Clone, PartialEq)]
pub struct DiffRun {
    /// `added` / `removed` / `hunk` / `context`.
    pub kind: &'static str,
    /// Exact source text of the run.
    pub text: String,
}

/// Splits diff/patch text into runs of neighbouring lines of one
/// kind (the fence's exact source, `+`/`-` included).
#[must_use]
pub fn split_diff_runs(code: &str) -> Vec<DiffRun> {
    let mut runs: Vec<DiffRun> = Vec::new();
    for line in code.lines() {
        let kind = if line.starts_with("@@") {
            "hunk"
        } else if line.starts_with('+') && !line.starts_with("+++") {
            "added"
        } else if line.starts_with('-') && !line.starts_with("---") {
            "removed"
        } else {
            "context"
        };
        match runs.last_mut() {
            Some(run) if run.kind == kind => {
                run.text.push('\n');
                run.text.push_str(line);
            }
            _ => runs.push(DiffRun {
                kind,
                text: line.to_string(),
            }),
        }
    }
    runs
}

/// Whether tool output looks like a patch (unified diff).
#[must_use]
pub fn looks_like_patch(text: &str) -> bool {
    text.lines().take(40).any(|line| line.starts_with("@@"))
        && text
            .lines()
            .take(40)
            .any(|line| line.starts_with("+++") || line.starts_with("---"))
}
