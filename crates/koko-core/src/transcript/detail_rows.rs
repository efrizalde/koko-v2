//! Tool, prose, Markdown, files, and marker detail rows.
//! Split from `transcript.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::markdown::{MarkdownPart, looks_like_patch, split_diff_runs, split_markdown};
use super::rows::{TranscriptRow, row};
use super::summary::failed_tool_label;
use super::tool_line::{
    ToolCompletion, ToolResultFlags, tool_line, tool_output_text, tool_result_language,
};
use super::turns::TurnGroup;
use super::{
    Block, DisclosureDefault, MarkerKind, MediaRef, PatchState, PullRequestLink, ToolCall,
    TranscriptState, Value,
};

pub(super) fn tool_rows(state: &TranscriptState, block: &Block, rows: &mut Vec<TranscriptRow>) {
    let Block::Tool {
        call,
        output,
        stream,
        output_omitted,
        stream_omitted,
        is_error,
        complete,
        ..
    } = block
    else {
        return;
    };
    let tl = tool_line(
        call,
        if *complete {
            ToolCompletion::Complete
        } else {
            ToolCompletion::Running
        },
    );
    let key = format!("tool:{}", call.id.trim());
    let has_result = output.is_some() || !stream.is_empty() || *output_omitted;
    let expanded = state.disclosure(&key, DisclosureDefault::Closed);
    let mut r = row("tool", key.clone());
    if *is_error {
        r.text = failed_tool_label(&tl);
        r.detail = String::new();
    } else {
        r.text.clone_from(&tl.verb);
        r.detail.clone_from(&tl.detail);
    }
    r.icon = if *is_error && tl.kind != "fetch" {
        "alert"
    } else {
        tl.kind
    };
    r.live = !complete;
    r.error = *is_error;
    if has_result {
        r.toggle = key;
        r.expanded = expanded;
    }
    rows.push(r);
    if expanded && has_result {
        tool_result_rows(
            call,
            output.as_ref(),
            stream,
            ToolResultFlags {
                omitted: *output_omitted || *stream_omitted,
                is_error: *is_error,
            },
            rows,
        );
    }
}

pub(super) fn tool_result_rows(
    call: &ToolCall,
    output: Option<&Value>,
    stream: &str,
    flags: ToolResultFlags,
    rows: &mut Vec<TranscriptRow>,
) {
    let mut r = row("result", format!("result:{}", call.id.trim()));
    r.error = flags.is_error;
    if flags.omitted && output.is_none() && stream.is_empty() {
        r.text = "Loading the saved result.".to_string();
        r.live = true;
        rows.push(r);
        return;
    }
    let text = match output {
        Some(value) => tool_output_text(value),
        None => stream.to_string(),
    };
    if looks_like_patch(&text) {
        r.kind = "diff";
        r.text.clone_from(&text);
        rows.push(r);
        for (j, run) in split_diff_runs(&text).into_iter().enumerate() {
            let mut rr = row("diffrun", format!("result:{}r{j}", call.id.trim()));
            rr.extra = run.kind.to_string();
            rr.text = run.text;
            rows.push(rr);
        }
        return;
    }
    r.kind = "code";
    r.extra = tool_result_language(call);
    r.text = text;
    rows.push(r);
}

pub(super) fn image_row(block: &Block, source: &str, media: Option<&MediaRef>) -> TranscriptRow {
    let mut r = row("image", block.id());
    r.extra = media.map_or_else(|| source.to_string(), |m| format!("asset:{}", m.hash));
    r.text = "Loading image…".to_string();
    r
}

/// Emits prose rows, splitting GitHub-style tables into `tablerow`
/// rows (the native Markdown reader has no table support). A table is
/// a run of `|` lines whose second line is a `| --- |` separator;
/// cells are joined with `\t` in `text`, the header row carries
/// `extra = "header"`.
fn prose_rows(prose: &str, key_prefix: &str, rows: &mut Vec<TranscriptRow>) {
    let lines: Vec<&str> = prose.lines().collect();
    let mut start = 0;
    let mut seg = 0;
    let mut i = 0;
    while i < lines.len() {
        if is_table_start(&lines, i) {
            if i > start {
                push_prose_row(&lines[start..i], &format!("{key_prefix}s{seg}"), rows);
                seg += 1;
            }
            let mut j = i;
            while j < lines.len() && lines[j].trim_start().starts_with('|') {
                j += 1;
            }
            for (k, line) in lines[i..j].iter().enumerate() {
                if k == 1 {
                    continue; // separator line
                }
                let mut r = row("tablerow", format!("{key_prefix}t{seg}r{k}"));
                if k == 0 {
                    r.extra = "header".to_string();
                }
                r.text = table_cells(line).join("\t");
                rows.push(r);
            }
            seg += 1;
            start = j;
            i = j;
        } else {
            i += 1;
        }
    }
    if start < lines.len() {
        push_prose_row(&lines[start..], &format!("{key_prefix}s{seg}"), rows);
    }
}

fn push_prose_row(lines: &[&str], key: &str, rows: &mut Vec<TranscriptRow>) {
    let text = lines.join("\n");
    if text.trim().is_empty() {
        return;
    }
    let mut r = row("prose", key.to_string());
    r.text = text;
    rows.push(r);
}

fn is_table_start(lines: &[&str], i: usize) -> bool {
    if i + 1 >= lines.len() || !lines[i].trim_start().starts_with('|') {
        return false;
    }
    let sep = lines[i + 1].trim();
    sep.starts_with('|')
        && sep
            .chars()
            .all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'))
        && sep.contains('-')
}

fn table_cells(line: &str) -> Vec<String> {
    // Split on unescaped pipes only: `\|` is a literal pipe inside
    // a cell (union types in prose tables), and empty cells keep
    // their place, including a trailing one. An escaped backslash
    // (`\\|`) leaves the pipe a separator: the pair is one literal
    // backslash, not an escape for what follows.
    let trimmed = line.trim();
    let mut cells: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut chars = trimmed.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if matches!(chars.peek(), Some('|' | '\\')) => {
                cell.push(chars.next().unwrap_or('\\'));
            }
            '|' => cells.push(std::mem::take(&mut cell)),
            _ => cell.push(c),
        }
    }
    cells.push(cell);
    // The outer pipes produce empty edge cells; drop exactly those.
    if trimmed.starts_with('|') && cells.first().is_some_and(String::is_empty) {
        cells.remove(0);
    }
    // The trailing pipe is an outer separator unless an odd
    // run of backslashes escapes it (`\|` ends the last cell,
    // `\\|` is a backslash cell plus the outer pipe).
    let trailing_escapes = trimmed.strip_suffix('|').map_or(0, |head| {
        head.chars().rev().take_while(|c| *c == '\\').count()
    });
    if trimmed.ends_with('|')
        && trailing_escapes.is_multiple_of(2)
        && cells.last().is_some_and(String::is_empty)
    {
        cells.pop();
    }
    cells.iter().map(|c| c.trim().to_string()).collect()
}

pub(super) fn markdown_rows(text: &str, key_prefix: &str, rows: &mut Vec<TranscriptRow>) {
    for (i, part) in split_markdown(text).into_iter().enumerate() {
        match part {
            MarkdownPart::Prose(prose) => {
                prose_rows(&prose, &format!("{key_prefix}:p{i}"), rows);
            }
            MarkdownPart::Code { lang, code } => {
                // Fence info strings are case-insensitive in
                // practice (```Diff, ```MERMAID); the special
                // renderings must not depend on the casing.
                let lang_word = lang.trim().to_lowercase();
                if lang_word == "diff" || lang_word == "patch" {
                    let mut r = row("diff", format!("{key_prefix}:c{i}"));
                    r.extra = lang_word;
                    r.text.clone_from(&code);
                    rows.push(r);
                    for (j, run) in split_diff_runs(&code).into_iter().enumerate() {
                        let mut rr = row("diffrun", format!("{key_prefix}:c{i}r{j}"));
                        rr.extra = run.kind.to_string();
                        rr.text = run.text;
                        rows.push(rr);
                    }
                } else {
                    let mermaid = lang_word == "mermaid";
                    let mut r = row("code", format!("{key_prefix}:c{i}"));
                    r.extra = if mermaid {
                        "Mermaid diagram".to_string()
                    } else {
                        lang
                    };
                    r.text = code;
                    rows.push(r);
                    if mermaid {
                        let mut c = row("caption", format!("{key_prefix}:c{i}cap"));
                        c.text = "Diagrams can't be drawn on this platform yet. Copy the source to view it elsewhere."
                            .to_string();
                        rows.push(c);
                    }
                }
            }
            MarkdownPart::Image { alt, src } => {
                let mut r = row("image", format!("{key_prefix}:i{i}"));
                r.text = alt;
                r.extra = src;
                rows.push(r);
            }
        }
    }
}

pub(super) fn files_row(
    state: &TranscriptState,
    group: &TurnGroup,
    diff: &koko_protocol::transcript::ThreadsDiffResult,
    rows: &mut Vec<TranscriptRow>,
) {
    // Either spelling: groups carry the canonical turn id,
    // but a restored set may hold the padded one.
    if state
        .reverted_turns
        .iter()
        .any(|turn_id| turn_id.trim() == group.turn_id.trim())
    {
        return;
    }
    let key = format!("files:{}", group.turn_id);
    let expanded = state.disclosure(&key, DisclosureDefault::Open);
    let show_all = state.disclosure(
        &format!("files-all:{}", group.turn_id),
        DisclosureDefault::Closed,
    );
    let mut r = row("files", key.clone());
    r.text = format!(
        "Edited {} file{}",
        diff.files.len(),
        if diff.files.len() == 1 { "" } else { "s" }
    );
    r.meta = format!("+{} -{}", diff.total_additions(), diff.total_deletions());
    r.toggle = key;
    r.expanded = expanded;
    let is_last = state
        .blocks
        .iter()
        .rev()
        .find_map(|b| match b {
            Block::TurnEnd { turn_id, .. } => Some(turn_id.as_str()),
            _ => None,
        })
        .is_some_and(|turn_id| turn_id.trim() == group.turn_id.trim());
    if is_last {
        r.action_id = "undo".to_string();
    }
    if diff.files.len() > 5 && expanded {
        r.extra = if show_all {
            "Show less".to_string()
        } else {
            format!(
                "Show {} more file{}",
                diff.files.len() - 5,
                if diff.files.len() - 5 == 1 { "" } else { "s" }
            )
        };
    }
    rows.push(r);
    if expanded {
        let take = if show_all { diff.files.len() } else { 5 };
        for (i, f) in diff.files.iter().take(take).enumerate() {
            let mut fr = row("file", format!("file:{}:{i}", group.turn_id));
            fr.text.clone_from(&f.path);
            fr.meta = format!("+{} -{}", f.additions, f.deletions);
            fr.detail = format!("+{}", f.additions);
            fr.extra = format!("-{}", f.deletions);
            fr.toggle = format!("patch:{}:{}", group.turn_id, f.path);
            fr.expanded = state.disclosure(&fr.toggle, DisclosureDefault::Closed);
            if fr.expanded {
                fr.detail_text = patch_text(state, &group.turn_id, &f.path);
            }
            rows.push(fr);
        }
    }
}

/// Inline patch text for one edited file (lazy per-file diff).
fn patch_text(state: &TranscriptState, turn_id: &str, path: &str) -> String {
    // The patch may be keyed under either turn spelling;
    // the path itself stays exact.
    let found = state
        .patches
        .get(&format!("{}:{path}", turn_id.trim()))
        .or_else(|| {
            state.patches.iter().find_map(|(key, found)| {
                let (key_turn, key_path) = key.split_once(':')?;
                (key_turn.trim() == turn_id.trim() && key_path == path).then_some(found)
            })
        });
    match found {
        Some(PatchState::Loaded(text)) => text.clone(),
        Some(PatchState::Failed) => "Unable to load this file's changes.".to_string(),
        _ => "Loading changes…".to_string(),
    }
}

pub(super) fn marker_row(block: &Block, kind: &MarkerKind) -> TranscriptRow {
    let mut r = row("marker", block.id());
    match kind {
        MarkerKind::SessionCleared => {
            r.text = "New session".to_string();
            r.kind = "divider";
        }
        MarkerKind::SettingsChanged {
            provider,
            model,
            effort,
        } => {
            // Blank parts name nothing: a divider of bare
            // separators (or padding around a word) says less
            // than naming the change itself.
            let parts: Vec<&str> = [Some(provider.as_str()), model.as_deref(), effort.as_deref()]
                .into_iter()
                .flatten()
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .collect();
            r.text = if parts.is_empty() {
                "Settings changed".to_string()
            } else {
                parts.join(" · ")
            };
            r.kind = "divider";
        }
        MarkerKind::Reverted { .. } => {
            r.text = "Reverted to before this turn".to_string();
            r.icon = "undo";
        }
        MarkerKind::Rotation {
            pending,
            used_tokens,
            window_tokens,
            ..
        } => {
            r.text = if *pending {
                "Refreshing context…".to_string()
            } else {
                match window_tokens {
                    // A zero window is no window, and a used
                    // count past it is malformed: never print
                    // "5 of 0 tokens" or more used than exist.
                    Some(window) if *window > 0 => format!(
                        "Context refreshed ({} of {window} token{})",
                        used_tokens.min(window),
                        if *window == 1 { "" } else { "s" }
                    ),
                    _ => "Context refreshed".to_string(),
                }
            };
            r.live = *pending;
        }
        MarkerKind::History {
            from_machine_name,
            items,
            omitted,
            ..
        } => {
            let machine = from_machine_name.trim();
            r.text = if machine.is_empty() {
                "Earlier messages".to_string()
            } else {
                format!("Earlier on {machine}")
            };
            let count = u64::try_from(items.len())
                .unwrap_or(u64::MAX)
                .saturating_add(u64::from(*omitted));
            r.meta = format!("{count} message{}", if count == 1 { "" } else { "s" });
        }
        MarkerKind::BrowserOpen { host, resolved } => {
            // A blank host names no page; padding is not part
            // of the host either.
            let host = host.trim();
            r.text = match (*resolved, host.is_empty()) {
                (true, true) => "Opened a page".to_string(),
                (true, false) => format!("Opened {host}"),
                (false, true) => "Open a page?".to_string(),
                (false, false) => format!("Open {host}?"),
            };
            r.icon = "browser";
        }
        MarkerKind::OutsideRepoChanged { names } => {
            // Blank names name no repo, and the same repo
            // listed twice changed once.
            let mut cleaned: Vec<&str> = Vec::new();
            for name in names.iter().map(|name| name.trim()) {
                if !name.is_empty() && !cleaned.contains(&name) {
                    cleaned.push(name);
                }
            }
            r.text = if cleaned.is_empty() {
                "Changed outside this repo".to_string()
            } else {
                format!("Changed outside this repo: {}", cleaned.join(", "))
            };
            r.icon = "warning";
        }
        MarkerKind::PullRequest { link } => fill_pr_marker(&mut r, link),
    }
    r
}

/// Fills a pull-request marker row from its link.
fn fill_pr_marker(r: &mut TranscriptRow, link: &PullRequestLink) {
    r.kind = "pr";
    // Blank owner/repo name no repository, and PR
    // number 0 names no PR: neither may render as
    // "/ #0" nor carry open/detail actions.
    let owner = link.owner.trim();
    let repo = link.repo.trim();
    let named = !owner.is_empty() && !repo.is_empty();
    r.text = match (named, link.number) {
        (true, 0) => format!("{owner}/{repo}"),
        (true, number) => format!("{owner}/{repo} #{number}"),
        (false, 0) => "Pull request".to_string(),
        (false, number) => format!("Pull request #{number}"),
    };
    r.detail = if named {
        format!("{owner}/{repo}")
    } else {
        String::new()
    };
    r.extra = link.url.trim().to_string();
    r.meta = match link.reason.trim().to_lowercase().as_str() {
        "created" => "Opened".to_string(),
        "pushed" => "Pushed".to_string(),
        // An unknown reason shows trimmed, never as
        // blank padding around a word.
        _ => link.reason.trim().to_string(),
    };
    if link.number > 0 {
        r.action_id = "open-pr".to_string();
        r.secondary_id = "pr-detail".to_string();
        r.action_params = link.number.to_string();
    }
    r.icon = "pr";
}
