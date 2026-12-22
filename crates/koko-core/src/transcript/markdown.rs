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
        if let Some((fence_char, fence_len)) = fence_open(trimmed) {
            if prose.trim().is_empty() {
                prose.clear();
            } else {
                push_prose(&mut parts, &std::mem::take(&mut prose));
            }
            let mut code = String::new();
            for inner in lines.by_ref() {
                if fence_close(inner.trim_start(), fence_char, fence_len) {
                    break;
                }
                code.push_str(inner);
                code.push('\n');
            }
            let lang = trimmed[fence_len..]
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

/// An opening fence: its character and run length (at least
/// three). A longer fence can quote shorter fence lines.
fn fence_open(trimmed: &str) -> Option<(char, usize)> {
    let fence_char = trimmed.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let run = trimmed.chars().take_while(|c| *c == fence_char).count();
    // A backtick fence's info string cannot contain backticks;
    // that shape is an inline code span, not a block.
    let inline_span = fence_char == '`' && trimmed[run..].contains('`');
    (run >= 3 && !inline_span).then_some((fence_char, run))
}

/// A closing fence is a bare run of the opening character at
/// least as long as the opener — no info string, so a
/// ```` ```rust ```` line inside a block stays code.
fn fence_close(trimmed: &str, fence_char: char, fence_len: usize) -> bool {
    let run = trimmed.chars().take_while(|c| *c == fence_char).count();
    run >= fence_len && trimmed[run..].trim().is_empty()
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
    let inner = rest.strip_suffix(')')?.trim();
    // The destination is a bare source, an angle-bracket source
    // (which may contain spaces), and either may carry a quoted
    // title after it that is not part of the source.
    let (src, title) = if let Some(angle) = inner.strip_prefix('<') {
        let (src, title) = angle.split_once('>')?;
        (src, title.trim())
    } else {
        match inner.split_once(char::is_whitespace) {
            Some((src, title)) => (src, title.trim()),
            None => (inner, ""),
        }
    };
    let title_ok = title.is_empty()
        || (title.len() >= 2
            && ((title.starts_with('"') && title.ends_with('"'))
                || (title.starts_with('\'') && title.ends_with('\''))
                || (title.starts_with('(') && title.ends_with(')'))));
    if src.is_empty() || !title_ok {
        return None;
    }
    Some((alt.to_string(), src.to_string()))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn code_parts(text: &str) -> Vec<(String, String)> {
        split_markdown(text)
            .into_iter()
            .filter_map(|part| match part {
                MarkdownPart::Code { lang, code } => Some((lang, code)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn empty_and_blank_text_yield_no_parts() {
        assert_eq!(split_markdown(""), Vec::new());
        assert_eq!(split_markdown("\n\n  \n"), Vec::new());
    }

    #[test]
    fn tilde_fence_and_default_language() {
        let parts = code_parts("~~~\nplain\n~~~\n");
        assert_eq!(parts, vec![("text".to_string(), "plain\n".to_string())]);
    }

    #[test]
    fn fence_language_is_first_info_word_only() {
        let parts = code_parts("```rust ignore\nfn main() {}\n```\n");
        assert_eq!(parts[0].0, "rust");
        assert_eq!(parts[0].1, "fn main() {}\n");
    }

    #[test]
    fn unclosed_fence_runs_to_end_of_text() {
        let parts = split_markdown("before\n```sh\necho hi\necho bye");
        assert_eq!(parts.len(), 2);
        assert!(matches!(&parts[0], MarkdownPart::Prose(p) if p.contains("before")));
        assert_eq!(
            parts[1],
            MarkdownPart::Code {
                lang: "sh".to_string(),
                code: "echo hi\necho bye\n".to_string(),
            }
        );
    }

    #[test]
    fn mismatched_fence_does_not_close_block() {
        // A tilde line inside a backtick fence is code, not a closer.
        let parts = code_parts("```\n~~~\nstill code\n```\n");
        assert_eq!(
            parts,
            vec![("text".to_string(), "~~~\nstill code\n".to_string())]
        );
    }

    #[test]
    fn indented_fence_opens_and_closes() {
        let parts = code_parts("  ```python\nx = 1\n\t```\n");
        assert_eq!(parts, vec![("python".to_string(), "x = 1\n".to_string())]);
    }

    #[test]
    fn image_lines_split_out_of_prose() {
        let parts = split_markdown("look:\n![a cat](cat.png)\nnice\n![](https://x.test/i.png)\n");
        assert_eq!(parts.len(), 4);
        assert_eq!(
            parts[1],
            MarkdownPart::Image {
                alt: "a cat".to_string(),
                src: "cat.png".to_string(),
            }
        );
        assert_eq!(
            parts[3],
            MarkdownPart::Image {
                alt: String::new(),
                src: "https://x.test/i.png".to_string(),
            }
        );
    }

    #[test]
    fn inline_or_malformed_images_stay_prose() {
        for text in [
            "see ![cat](cat.png) here\n",
            "![cat](cat.png) trailing\n",
            "![cat](cat.png\n",
            "![cat] (cat.png)\n",
            "[cat](cat.png)\n",
        ] {
            let parts = split_markdown(text);
            assert_eq!(parts.len(), 1, "{text:?}");
            assert!(matches!(&parts[0], MarkdownPart::Prose(_)), "{text:?}");
        }
    }

    #[test]
    fn image_inside_fence_stays_code() {
        let parts = split_markdown("```md\n![cat](cat.png)\n```\n");
        assert_eq!(parts.len(), 1);
        assert!(matches!(&parts[0], MarkdownPart::Code { .. }));
    }

    #[test]
    fn diff_runs_group_neighbours_and_keep_headers_context() {
        let runs =
            split_diff_runs("--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@\n-old\n-older\n+new\n ctx\n+tail");
        let kinds: Vec<&str> = runs.iter().map(|run| run.kind).collect();
        assert_eq!(
            kinds,
            ["context", "hunk", "removed", "added", "context", "added"]
        );
        assert_eq!(runs[0].text, "--- a/x\n+++ b/x");
        assert_eq!(runs[2].text, "-old\n-older");
        assert_eq!(split_diff_runs(""), Vec::new());
    }

    #[test]
    fn looks_like_patch_needs_hunk_and_file_header() {
        assert!(looks_like_patch("--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b"));
        assert!(!looks_like_patch("@@ -1 +1 @@\n-a\n+b"));
        assert!(!looks_like_patch("--- a/x\n+++ b/x\njust text"));
        assert!(!looks_like_patch(""));
        // Markers past the 40-line scan window do not count.
        let buried = format!("{}\n--- a/x\n@@ -1 +1 @@", "filler\n".repeat(40));
        assert!(!looks_like_patch(&buried));
    }

    #[test]
    fn longer_fence_contains_shorter_fence_lines() {
        // Quoting Markdown inside a four-backtick fence: the
        // inner triple-backtick lines are code, not closers.
        let parts = code_parts("````md\n```rust\nfn main() {}\n```\n````\nafter");
        assert_eq!(
            parts,
            vec![("md".to_string(), "```rust\nfn main() {}\n```\n".to_string())]
        );
        // A longer run than the opener also closes.
        let parts = code_parts("```\nx\n`````\n");
        assert_eq!(parts, vec![("text".to_string(), "x\n".to_string())]);
    }

    #[test]
    fn backtick_info_string_with_backtick_is_not_a_fence() {
        // An inline code span quoting fences stays prose.
        let parts = split_markdown("use ```x``` inline\n");
        assert_eq!(parts.len(), 1);
        assert!(matches!(&parts[0], MarkdownPart::Prose(_)));
    }

    #[test]
    fn closing_fence_carries_no_info_string() {
        // ```rust inside a block is content; only a bare fence
        // line closes it.
        let parts = code_parts("```\n```rust\nstill code\n```\n");
        assert_eq!(
            parts,
            vec![("text".to_string(), "```rust\nstill code\n".to_string())]
        );
    }

    #[test]
    fn image_title_and_angle_src_resolve_to_the_source() {
        // A Markdown title is not part of the source, and an
        // angle-bracket source may contain spaces.
        let parts = split_markdown("![cat](cat.png \"A cat\")\n![dog](<my dog.png>)\n");
        assert_eq!(
            parts,
            vec![
                MarkdownPart::Image {
                    alt: "cat".to_string(),
                    src: "cat.png".to_string(),
                },
                MarkdownPart::Image {
                    alt: "dog".to_string(),
                    src: "my dog.png".to_string(),
                },
            ]
        );
    }

    #[test]
    fn image_with_empty_source_stays_prose() {
        // `![]()` names no image; rendering an empty source
        // would show a broken-image row.
        let parts = split_markdown("![]()\n![cat](  )\n");
        assert_eq!(parts.len(), 1);
        assert!(matches!(&parts[0], MarkdownPart::Prose(_)));
    }

    #[test]
    fn image_alt_may_contain_brackets_and_src_parentheses() {
        let parts = split_markdown("![a [b] c](x(1).png)\n");
        assert_eq!(
            parts,
            vec![MarkdownPart::Image {
                alt: "a [b] c".to_string(),
                src: "x(1).png".to_string(),
            }]
        );
    }
}
