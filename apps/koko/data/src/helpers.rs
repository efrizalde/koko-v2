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
                // The jump key is built from this id verbatim
                // (`tool:<id>`): a padded spelling keys a row
                // that does not exist. Blank hits stay (the
                // raw count drives find paging offsets).
                item_id: hit.item_id.trim().to_string(),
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
        if in_code_span(&chars, start) {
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

/// Whether char offset `start` sits inside a backtick code
/// span. A run of N backticks opens a span that only a run of
/// exactly N closes (so `` ``code`` `` and fenced blocks count,
/// where a parity count of backticks reads them as plain);
/// a backslash-escaped run is literal text, not a delimiter.
fn in_code_span(chars: &[char], start: usize) -> bool {
    let mut open: Option<usize> = None;
    let mut i = 0;
    while i < start {
        if chars[i] != '`' {
            i += 1;
            continue;
        }
        let run_start = i;
        while i < chars.len() && chars[i] == '`' {
            i += 1;
        }
        let escaped = chars[..run_start]
            .iter()
            .rev()
            .take_while(|c| **c == '\\')
            .count()
            % 2
            == 1;
        if escaped {
            continue;
        }
        let run = i - run_start;
        match open {
            None => open = Some(run),
            Some(open_run) if open_run == run => open = None,
            Some(_) => {}
        }
    }
    open.is_some()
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

/// The `b/` path of a `diff --git` header tail. Git leaves
/// spaces unquoted (`a/my file b/my file`), so the split is
/// the ` b/` where both sides name the same path when one
/// exists, else the last one (a rename whose paths both hold
/// spaces or a ` b/` segment). Paths with special bytes come
/// C-quoted (`"b/caf\303\251.txt"`); those unquote.
fn patch_b_path(rest: &str) -> String {
    let rest = rest.trim();
    if let Some(quoted) = rest.strip_prefix('"') {
        // Skip the quoted a/ path, then read the b/ one.
        let mut chars = quoted.char_indices();
        let mut a_end = None;
        while let Some((i, c)) = chars.next() {
            match c {
                '\\' => {
                    chars.next();
                }
                '"' => {
                    a_end = Some(i + 1);
                    break;
                }
                _ => {}
            }
        }
        // Git quotes each side independently, so a rename
        // between a special-byte name and a plain one quotes
        // only one of them; the b side may be either form.
        if let Some(a_end) = a_end {
            let b = quoted[a_end..].trim_start();
            if let Some(quoted_b) = b.strip_prefix('"') {
                return unquote_c_path(quoted_b);
            }
            if let Some(plain_b) = b.strip_prefix("b/") {
                return plain_b.trim().to_string();
            }
        }
        return String::new();
    }
    let Some(after_a) = rest.strip_prefix("a/") else {
        return String::new();
    };
    // Unquoted a side, quoted b side: the a path holds no
    // special bytes (a quote would have quoted it), so the
    // first ` "` opens the b path.
    if let Some((_, quoted_b)) = after_a.split_once(" \"") {
        return unquote_c_path(quoted_b);
    }
    let mut last = None;
    for (i, _) in after_a.match_indices(" b/") {
        let (a_path, b_path) = (&after_a[..i], &after_a[i + 3..]);
        if a_path == b_path {
            return b_path.trim().to_string();
        }
        last = Some(b_path);
    }
    last.map_or_else(String::new, |b| b.trim().to_string())
}

/// Unquotes a git C-quoted path body (the text after the
/// opening quote): the C escapes git emits (`\a`, `\b`, `\t`,
/// `\n`, `\v`, `\f`, `\r`, `\"`, `\\`) and `\NNN` octal bytes
/// (UTF-8 sequences) decode; anything else stays literal.
fn unquote_c_path(body: &str) -> String {
    let bytes = body.as_bytes();
    let mut out: Vec<u8> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => break,
            b'\\' if i + 1 < bytes.len() => {
                let next = bytes[i + 1];
                if (b'0'..=b'7').contains(&next)
                    && i + 3 < bytes.len()
                    && (b'0'..=b'7').contains(&bytes[i + 2])
                    && (b'0'..=b'7').contains(&bytes[i + 3])
                {
                    let value = u32::from(next - b'0') * 64
                        + u32::from(bytes[i + 2] - b'0') * 8
                        + u32::from(bytes[i + 3] - b'0');
                    out.push(u8::try_from(value).unwrap_or(b'?'));
                    i += 4;
                } else {
                    out.push(match next {
                        b'a' => 0x07,
                        b'b' => 0x08,
                        b't' => b'\t',
                        b'n' => b'\n',
                        b'v' => 0x0b,
                        b'f' => 0x0c,
                        b'r' => b'\r',
                        other => other,
                    });
                    i += 2;
                }
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    let path = String::from_utf8_lossy(&out).into_owned();
    path.strip_prefix("b/").unwrap_or(&path).to_string()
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
            current = Some((patch_b_path(rest), String::new()));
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

/// A text arg, or `None` when it names no text: missing or
/// non-string. `arg_str` reads both as "", which would wipe
/// a query/draft/filter the user never cleared; an explicit
/// "" still reads as `Some("")` and clears for real.
pub(crate) fn arg_str_opt(args: &[Value], index: usize) -> Option<String> {
    args.get(index).and_then(|v| v.as_str()).map(str::to_string)
}

/// A row/index arg, or `None` when it names no row: missing,
/// non-number, negative, fractional, or non-finite. A plain
/// `as usize` cast saturates -1/NaN to 0, which would choose
/// (or remove, or drop) the first row for a bogus arg.
/// Whether a text arg names an identity exactly: non-empty
/// with no surrounding whitespace. A padded id (`" p1 "`)
/// passes a trim-emptiness guard yet matches no row, so
/// storing or sending it persists/sends a junk identity
/// distinct from the real one.
pub(crate) fn is_canonical_id(value: &str) -> bool {
    !value.is_empty() && value.trim() == value
}

/// Whether a `kind:instance` account id names an account
/// exactly: both halves canonical. The whole string can pass
/// `is_canonical_id` while a half is padded (`"claude: default"`),
/// which then rides to the daemon as a junk instance.
pub(crate) fn is_canonical_account_id(value: &str) -> bool {
    value
        .split_once(':')
        .is_some_and(|(kind, instance)| is_canonical_id(kind) && is_canonical_id(instance))
}

/// Whether a dotted settings path names a setting exactly:
/// every segment canonical. A padded segment
/// (`"background. session_idle_minutes"`, `" orchestration.max_depth"`)
/// matches no validator and no known field, so the edit
/// would land in the document's preserved extras and ride
/// the next write as a junk twin of the real setting.
pub(crate) fn is_canonical_settings_path(value: &str) -> bool {
    !value.is_empty() && value.split('.').all(is_canonical_id)
}

/// The identity a wire id names, or `None` when it names
/// nothing: padding is not part of an identity, and a blank
/// id matches no row. Action args refuse padded ids
/// (`is_canonical_id`); daemon payloads fold by this instead,
/// so a padded spelling updates the canonical row rather
/// than keying a junk twin beside it.
pub(crate) fn canonical_id(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// Whether two wire ids name the same identity. A blank id
/// names nothing, so it matches nothing — not even itself.
pub(crate) fn same_id(a: &str, b: &str) -> bool {
    !a.trim().is_empty() && a.trim() == b.trim()
}

/// Canonicalizes a wire list in place by identity: ids trim,
/// blank-id rows drop, and a repeated identity keeps its
/// first mention (the restore folds' rule).
pub(crate) fn dedupe_by_id<T>(items: Vec<T>, id: impl Fn(&mut T) -> &mut String) -> Vec<T> {
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(items.len());
    for mut item in items {
        let Some(canonical) = canonical_id(id(&mut item)) else {
            continue;
        };
        if seen.insert(canonical.clone()) {
            *id(&mut item) = canonical;
            out.push(item);
        }
    }
    out
}

/// A thread row with every nested identity canonical, or
/// `None` when its id names no thread. Nested identities
/// compare/send verbatim (provider kind/instance pick
/// accounts and ride sends, model/effort select rows,
/// parent and coordinator ids match other rows): padding
/// twins or matches nothing, blank names none. Every fold
/// that stores a thread row goes through here — the full
/// list and search hits stored them raw while upserts
/// folded, so the same thread carried junk nested ids
/// until an event happened to replace it.
pub(crate) fn canonical_thread(mut thread: ThreadSummary) -> Option<ThreadSummary> {
    thread.id = canonical_id(&thread.id)?;
    thread.project_id = thread.project_id.trim().to_string();
    thread.provider.kind = thread.provider.kind.trim().to_string();
    thread.provider.instance = thread.provider.instance.trim().to_string();
    thread.model = thread.model.and_then(|model| canonical_id(&model));
    thread.effort = thread.effort.and_then(|effort| canonical_id(&effort));
    thread.cwd = thread.cwd.trim().to_string();
    thread.provider_session_id = thread
        .provider_session_id
        .and_then(|session| canonical_id(&session));
    thread.parent_thread_id = thread
        .parent_thread_id
        .and_then(|parent| canonical_id(&parent));
    thread.coordinator_project_id = thread
        .coordinator_project_id
        .and_then(|project| canonical_id(&project));
    if let Some(worktree) = &mut thread.worktree {
        trim_json_field(worktree, "path");
        trim_json_field(worktree, "branch");
    }
    // The raw child overlays carry the same identities/words
    // one level down: status selects the phase/stop route,
    // parent names the owning thread, and the timestamps
    // order/hold the row. Padding stored verbatim reads
    // back through every consumer that compares verbatim,
    // and a blank parent names no thread. Presence itself
    // is the child marker, so the object stays even when
    // every known field was blank.
    for overlay in [&mut thread.subagent, &mut thread.delegation]
        .into_iter()
        .flatten()
    {
        for field in [
            "status",
            "kind",
            "parent",
            "parent_thread_id",
            "started_at",
            "completed_at",
        ] {
            trim_or_drop_json_field(overlay, field);
        }
    }
    Some(thread)
}

/// A schedule with its nested identities canonical: the
/// owning project groups rows and rides editor saves,
/// provider/model/effort select rows and ride sends, and
/// the time zone compares verbatim — padded spellings
/// group/select/match nothing.
pub(crate) fn canonical_schedule(
    mut schedule: koko_protocol::projects::Schedule,
) -> koko_protocol::projects::Schedule {
    schedule.project_id = schedule.project_id.trim().to_string();
    schedule.provider.kind = schedule.provider.kind.trim().to_string();
    schedule.provider.instance = schedule.provider.instance.trim().to_string();
    schedule.model = schedule.model.and_then(|model| canonical_id(&model));
    schedule.effort = schedule.effort.and_then(|effort| canonical_id(&effort));
    schedule.time_zone = schedule.time_zone.trim().to_string();
    schedule
}

/// A note summary with its nested identities canonical:
/// project/thread scope groups rows (a padded project id
/// scopes the note away from its project), and the
/// creating thread matches thread rows verbatim.
pub(crate) fn canonical_note(
    mut note: koko_protocol::projects::NoteSummary,
) -> koko_protocol::projects::NoteSummary {
    note.project_id = note.project_id.and_then(|id| canonical_id(&id));
    note.thread_id = note.thread_id.and_then(|id| canonical_id(&id));
    note.created_by_thread = note.created_by_thread.and_then(|id| canonical_id(&id));
    note
}

/// A task with its nested identities canonical: the key
/// is addressed verbatim, project scope groups rows,
/// linked/source notes match note rows, and run thread/
/// provider/model/note identities match their rows — a
/// padded spelling links nothing, a blank or repeated
/// note link is junk.
pub(crate) fn canonical_task(
    mut task: koko_protocol::projects::TaskItem,
) -> koko_protocol::projects::TaskItem {
    task.key = task.key.trim().to_string();
    task.project_id = task.project_id.and_then(|id| canonical_id(&id));
    task.note_ids = dedupe_by_id(task.note_ids, |id| id);
    task.source_note_id = task.source_note_id.and_then(|id| canonical_id(&id));
    for run in &mut task.runs {
        run.thread_id = run.thread_id.trim().to_string();
        run.provider.kind = run.provider.kind.trim().to_string();
        run.provider.instance = run.provider.instance.trim().to_string();
        run.model = run.model.take().and_then(|model| canonical_id(&model));
        run.notes = dedupe_by_id(std::mem::take(&mut run.notes), |note| &mut note.note_id);
    }
    task
}

/// A project detail with its nested identities canonical:
/// the path is opened/compared verbatim, the space groups
/// the project, the task prefix mints keys, and members
/// are addressed by relative path (a padded twin is
/// unreachable, a repeat applies twice). Roots seed the
/// folders editor draft, worktree-copy entries ride the
/// picker, repo identities match across machines, and the
/// raw coordinator overrides select role harnesses — the
/// same padding/blank/repeat junk twins or matches
/// nothing on each of those paths too.
pub(crate) fn canonical_project_detail(
    mut project: koko_protocol::projects::ProjectDetail,
) -> koko_protocol::projects::ProjectDetail {
    project.path = canonical_folder_path(&project.path);
    project.space_id = project.space_id.and_then(|id| canonical_id(&id));
    project.task_prefix = project.task_prefix.and_then(|prefix| canonical_id(&prefix));
    project.members = dedupe_by_id(
        project
            .members
            .into_iter()
            .map(|mut member| {
                member.name = member.name.trim().to_string();
                member.path = canonical_member_path(&member.path).unwrap_or_default();
                member
            })
            .collect(),
        |member| &mut member.path,
    );
    project.roots = dedupe_by_id(
        project
            .roots
            .into_iter()
            .map(|mut root| {
                root.id = root.id.trim().to_string();
                root.alias = root.alias.trim().to_string();
                root.path = canonical_folder_path(&root.path);
                root.git_top_level = root
                    .git_top_level
                    .and_then(|path| canonical_id(&path))
                    .map(|path| canonical_folder_path(&path));
                root
            })
            .collect(),
        |root| &mut root.path,
    );
    project.worktree_copy = dedupe_by_id(project.worktree_copy, |entry| entry);
    project.repo = project.repo.map(canonical_repo_identity);
    project.repos = project
        .repos
        .into_iter()
        .map(canonical_repo_identity)
        .collect();
    if let Some(coordinator) = &mut project.coordinator {
        canonical_coordinator_value(coordinator);
    }
    project
}

/// A repo identity with its hashes/remote canonical: they
/// match the same repository across machines verbatim, so
/// padding matches nothing and a blank/repeated root
/// commit is junk.
fn canonical_repo_identity(
    mut repo: koko_protocol::projects::RepoIdentity,
) -> koko_protocol::projects::RepoIdentity {
    repo.root_commit = repo.root_commit.and_then(|hash| canonical_id(&hash));
    repo.root_commits = dedupe_by_id(repo.root_commits, |hash| hash);
    repo.remote = repo.remote.and_then(|remote| canonical_id(&remote));
    repo
}

/// The raw coordinator-overrides object with its known
/// identity/word fields canonical: autonomy/workspace
/// words compare verbatim, role keys address the role
/// rows, and a role's provider kind/instance and
/// model/effort select harness rows. Unknown fields are
/// the daemon's to keep and stay untouched.
fn canonical_coordinator_value(coordinator: &mut serde_json::Value) {
    trim_or_drop_json_field(coordinator, "lead_autonomy");
    trim_or_drop_json_field(coordinator, "lead_workspace");
    let Some(roles) = coordinator
        .get_mut("role_defaults")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return;
    };
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut canonical = serde_json::Map::new();
    for (role, mut value) in std::mem::take(roles) {
        let Some(role) = canonical_id(&role) else {
            continue;
        };
        if !seen.insert(role.clone()) {
            continue;
        }
        if let Some(provider) = value.get_mut("provider") {
            trim_or_drop_json_field(provider, "kind");
            trim_or_drop_json_field(provider, "instance");
        }
        trim_or_drop_json_field(&mut value, "model");
        trim_or_drop_json_field(&mut value, "effort");
        canonical.insert(role, value);
    }
    *roles = canonical;
}

/// An absolute folder path canonical: padding and a
/// trailing slash are not part of the folder (`/` itself
/// stays). A blank path stays blank and names nothing.
pub(crate) fn canonical_folder_path(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.len() > 1 {
        trimmed.trim_end_matches('/').to_string()
    } else {
        trimmed.to_string()
    }
}

/// A group-member relative path canonical, or `None` when
/// it names no member: `./api`, `api/`, and ` api ` are
/// the one member `api` (the scan/member selection
/// compares verbatim), and `.` is the group folder itself.
pub(crate) fn canonical_member_path(value: &str) -> Option<String> {
    let mut member = value.trim();
    if member.starts_with('/') {
        let folder = canonical_folder_path(member);
        return (!folder.is_empty()).then_some(folder);
    }
    while let Some(rest) = member.strip_prefix("./") {
        member = rest.trim_start_matches('/');
    }
    loop {
        let stripped = member.trim_end_matches('/');
        if let Some(rest) = stripped.strip_suffix("/.") {
            member = rest;
        } else {
            member = stripped;
            break;
        }
    }
    (!member.is_empty()).then(|| member.to_string())
}

/// Dedupes rows by a composite identity key, first mention
/// wins; a row whose key names nothing (`None`) drops.
fn dedupe_by_key<T>(items: Vec<T>, key: impl Fn(&T) -> Option<String>) -> Vec<T> {
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    items
        .into_iter()
        .filter(|item| key(item).is_some_and(|key| seen.insert(key)))
        .collect()
}

/// A `projects.browse` answer canonical: the listed path
/// and parent ride the next browse verbatim, and directory
/// rows are picked by path — a padded/blank/repeated path
/// picks a folder nobody listed or twins the real row.
pub(crate) fn canonical_browse(
    mut browse: koko_protocol::projects::ProjectsBrowseResult,
) -> koko_protocol::projects::ProjectsBrowseResult {
    browse.path = canonical_folder_path(&browse.path);
    browse.parent = browse
        .parent
        .and_then(|parent| canonical_id(&parent))
        .map(|parent| canonical_folder_path(&parent));
    browse.directories = dedupe_by_id(
        browse
            .directories
            .into_iter()
            .map(|mut directory| {
                directory.name = directory.name.trim().to_string();
                directory.path = canonical_folder_path(&directory.path);
                directory
            })
            .collect(),
        |directory| &mut directory.path,
    );
    browse
}

/// A `projects.scan_repos` answer canonical: candidate
/// paths are the member selection keys (preselected
/// members, toggles, and picks all compare verbatim), a
/// blank `submodule_of`/`project_id`/`existing_project_id`
/// names no parent/project yet read as one (unpickable
/// row, "already a project" badge, group creation
/// refused), and rejected rows twin by path.
pub(crate) fn canonical_scan(
    mut scan: koko_protocol::projects::ProjectsScanReposResult,
) -> koko_protocol::projects::ProjectsScanReposResult {
    scan.path = canonical_folder_path(&scan.path);
    scan.name = scan.name.trim().to_string();
    scan.existing_project_id = scan.existing_project_id.and_then(|id| canonical_id(&id));
    scan.candidates = dedupe_by_id(
        scan.candidates
            .into_iter()
            .map(|mut candidate| {
                candidate.path = canonical_member_path(&candidate.path).unwrap_or_default();
                candidate.name = candidate.name.trim().to_string();
                candidate.branch = candidate.branch.and_then(|branch| canonical_id(&branch));
                candidate.submodule_of = candidate
                    .submodule_of
                    .and_then(|parent| canonical_member_path(&parent));
                candidate.project_id = candidate.project_id.and_then(|id| canonical_id(&id));
                candidate
            })
            .collect(),
        |candidate| &mut candidate.path,
    );
    scan.rejected = dedupe_by_id(
        scan.rejected
            .into_iter()
            .map(|mut rejected| {
                rejected.path = canonical_member_path(&rejected.path).unwrap_or_default();
                rejected.reason = rejected.reason.trim().to_string();
                rejected
            })
            .collect(),
        |rejected| &mut rejected.path,
    );
    scan
}

/// A `projects.members.status` answer canonical: member
/// and pending rows are addressed by relative path, copy
/// candidates by entry name, and the pending problem is a
/// raw object whose message renders verbatim. Blank
/// branch/remote/instructions name nothing yet rendered
/// as empty detail parts.
pub(crate) fn canonical_members(
    mut status: koko_protocol::projects::ProjectsMembersStatusResult,
) -> koko_protocol::projects::ProjectsMembersStatusResult {
    status.members = dedupe_by_id(
        status
            .members
            .into_iter()
            .map(|mut member| {
                member.path = canonical_member_path(&member.path).unwrap_or_default();
                member.name = member.name.trim().to_string();
                member.branch = member.branch.and_then(|branch| canonical_id(&branch));
                member.remote_url = member.remote_url.and_then(|url| canonical_id(&url));
                member.instructions = member.instructions.and_then(|path| canonical_id(&path));
                member
            })
            .collect(),
        |member| &mut member.path,
    );
    status.copy_candidates = dedupe_by_id(
        status
            .copy_candidates
            .into_iter()
            .map(|mut candidate| {
                candidate.name = candidate.name.trim().to_string();
                candidate
            })
            .collect(),
        |candidate| &mut candidate.name,
    );
    status.pending = dedupe_by_id(
        status
            .pending
            .into_iter()
            .map(|mut pending| {
                pending.path = canonical_member_path(&pending.path).unwrap_or_default();
                pending.name = pending.name.trim().to_string();
                pending.remote_url = pending.remote_url.and_then(|url| canonical_id(&url));
                if let Some(problem) = &mut pending.problem {
                    trim_or_drop_json_field(problem, "code");
                    trim_or_drop_json_field(problem, "message");
                }
                pending
            })
            .collect(),
        |pending| &mut pending.path,
    );
    status
}

/// A `projects.map` answer canonical: the project id is
/// matched verbatim against the open detail (a padded
/// spelling never mounts and the panel loads forever),
/// and each section's rows twin by their repo/path (or
/// repo/source/name) identity. Blank identities name no
/// row.
pub(crate) fn canonical_map(
    mut result: koko_protocol::projects::ProjectsMapResult,
) -> koko_protocol::projects::ProjectsMapResult {
    result.project_id = result.project_id.trim().to_string();
    let map = &mut result.map;
    map.built_at = map.built_at.trim().to_string();
    map.repos = dedupe_by_id(
        std::mem::take(&mut map.repos)
            .into_iter()
            .map(|mut repo| {
                repo.path = canonical_member_path(&repo.path).unwrap_or_default();
                repo.name = repo.name.trim().to_string();
                repo.default_branch = repo.default_branch.and_then(|branch| canonical_id(&branch));
                repo.branch = repo.branch.and_then(|branch| canonical_id(&branch));
                repo.head = repo.head.trim().to_string();
                repo
            })
            .collect(),
        |repo| &mut repo.path,
    );
    map.layout = dedupe_by_key(
        std::mem::take(&mut map.layout)
            .into_iter()
            .map(|mut area| {
                area.repo = canonical_member_path(&area.repo).unwrap_or_default();
                area.path = canonical_member_path(&area.path).unwrap_or_default();
                area.name = area.name.and_then(|name| canonical_id(&name));
                area.manifest = area.manifest.and_then(|kind| canonical_id(&kind));
                area
            })
            .collect(),
        |area| {
            (!area.repo.is_empty() && !area.path.is_empty())
                .then(|| format!("{}\0{}", area.repo, area.path))
        },
    );
    map.commands = dedupe_by_key(
        std::mem::take(&mut map.commands)
            .into_iter()
            .map(|mut command| {
                command.repo = canonical_member_path(&command.repo).unwrap_or_default();
                command.source = command.source.trim().to_string();
                command.name = command.name.trim().to_string();
                command.run = command.run.trim().to_string();
                command
            })
            .collect(),
        |command| {
            (!command.repo.is_empty() && !command.source.is_empty() && !command.name.is_empty())
                .then(|| format!("{}\0{}\0{}", command.repo, command.source, command.name))
        },
    );
    map.busy = dedupe_by_key(
        std::mem::take(&mut map.busy)
            .into_iter()
            .map(|mut busy| {
                busy.repo = canonical_member_path(&busy.repo).unwrap_or_default();
                busy.path = canonical_member_path(&busy.path).unwrap_or_default();
                busy
            })
            .collect(),
        |busy| {
            (!busy.repo.is_empty() && !busy.path.is_empty())
                .then(|| format!("{}\0{}", busy.repo, busy.path))
        },
    );
    map.removed = dedupe_by_key(
        std::mem::take(&mut map.removed)
            .into_iter()
            .map(|mut change| {
                change.repo = canonical_member_path(&change.repo).unwrap_or_default();
                change.kind = change.kind.trim().to_string();
                change.path = canonical_member_path(&change.path).unwrap_or_default();
                change.from = change.from.and_then(|path| canonical_member_path(&path));
                change.commit = change.commit.trim().to_string();
                change.date = change.date.trim().to_string();
                change.subject = change.subject.trim().to_string();
                change
            })
            .collect(),
        |change| {
            (!change.repo.is_empty() && !change.path.is_empty() && !change.commit.is_empty())
                .then(|| format!("{}\0{}\0{}", change.repo, change.path, change.commit))
        },
    );
    result
}

/// A notes tidy offer canonical: the stale ids are counted
/// for the banner, so blank/repeated ids inflate it, and
/// a blank snooze time renders as a deadline naming
/// nothing.
pub(crate) fn canonical_tidy(
    mut offer: koko_protocol::projects::TidyOffer,
) -> koko_protocol::projects::TidyOffer {
    offer.stale = dedupe_by_id(offer.stale, |id| id);
    offer.snoozed_until = offer.snoozed_until.and_then(|until| canonical_id(&until));
    offer
}

/// A pull-request detail canonical for the PR it was asked
/// about, or `None` when it names a different one: the row's
/// merge/open actions fire on the payload's number, so a
/// mismatched answer stored under the requested number would
/// merge a PR nobody opened. A missing number (0) is the
/// requested one spelled by omission. Word/url fields trim;
/// a padded url opens nothing.
pub(crate) fn canonical_pr_detail(
    mut detail: koko_protocol::surfaces::PullRequestDetail,
    requested: u64,
) -> Option<koko_protocol::surfaces::PullRequestDetail> {
    if requested == 0 || (detail.number != 0 && detail.number != requested) {
        return None;
    }
    detail.number = requested;
    detail.title = detail.title.trim().to_string();
    detail.state = detail.state.trim().to_string();
    detail.head = detail.head.trim().to_string();
    detail.base = detail.base.trim().to_string();
    detail.head_sha = detail.head_sha.trim().to_string();
    detail.merge_state_status = detail.merge_state_status.trim().to_string();
    detail.review_decision = detail.review_decision.trim().to_string();
    detail.url = detail.url.trim().to_string();
    if let serde_json::Value::String(checks) = &mut detail.checks {
        *checks = checks.trim().to_string();
    }
    Some(detail)
}

/// Diff file rows canonical: paths are picked/patched by
/// exact spelling (a padded twin expands nothing, a repeat
/// lists twice, a blank names no file), and the rename
/// source, status word, and owning repo compare verbatim.
pub(crate) fn canonical_diff_files(
    files: Vec<koko_protocol::transcript::DiffFile>,
) -> Vec<koko_protocol::transcript::DiffFile> {
    dedupe_by_id(
        files
            .into_iter()
            .map(|mut file| {
                file.old_path = file.old_path.and_then(|path| canonical_id(&path));
                file.status = file.status.trim().to_string();
                file.repo = file.repo.and_then(|repo| canonical_id(&repo));
                file
            })
            .collect(),
        |file| &mut file.path,
    )
}

/// A dock `git.status` answer canonical: branch/upstream/
/// remote/issue words render and compare verbatim (a blank
/// branch shadowed the composer's current-branch fallback,
/// a blank issue read as a named problem), and a nested PR
/// with no number names no PR to open.
pub(crate) fn canonical_git_status(
    mut status: koko_protocol::surfaces::GitStatus,
) -> koko_protocol::surfaces::GitStatus {
    status.branch = status.branch.and_then(|branch| canonical_id(&branch));
    status.upstream = status.upstream.and_then(|upstream| canonical_id(&upstream));
    status.remote_url = status.remote_url.and_then(|url| canonical_id(&url));
    status.issue = status.issue.and_then(|issue| canonical_id(&issue));
    status.pull_request = status
        .pull_request
        .and_then(|pr| canonical_pr_detail(pr.clone(), pr.number));
    status
}

/// A thread's org overlay canonical: blank deadline/settled
/// stamps still read as set (`is_some` snoozes/settles the
/// row forever), tags seed the editor draft verbatim (padded/
/// blank/repeated tags ride the next save back), and member/
/// root/fork identities match other rows by exact spelling.
pub(crate) fn canonical_org(
    mut org: koko_protocol::projects::ThreadOrg,
) -> koko_protocol::projects::ThreadOrg {
    org.id = org.id.trim().to_string();
    org.older_at = org.older_at.and_then(|at| canonical_id(&at));
    org.snoozed_until = org.snoozed_until.and_then(|until| canonical_id(&until));
    org.snooze_woke_at = org.snooze_woke_at.and_then(|at| canonical_id(&at));
    org.tags = dedupe_by_id(org.tags, |tag| tag);
    org.archived_with = org.archived_with.and_then(|id| canonical_id(&id));
    org.comparison_group_id = org.comparison_group_id.and_then(|id| canonical_id(&id));
    org.members = dedupe_by_id(
        org.members
            .into_iter()
            .map(|mut member| {
                member.path = canonical_member_path(&member.path).unwrap_or_default();
                member.name = member.name.trim().to_string();
                member.source_path = canonical_folder_path(&member.source_path);
                member.base_branch = member.base_branch.and_then(|b| canonical_id(&b));
                member
            })
            .collect(),
        |member| &mut member.path,
    );
    org.roots = dedupe_by_id(
        org.roots
            .into_iter()
            .map(|mut root| {
                root.alias = root.alias.trim().to_string();
                root.source_path = canonical_folder_path(&root.source_path);
                root.effective_path = canonical_folder_path(&root.effective_path);
                root.base_branch = root.base_branch.and_then(|b| canonical_id(&b));
                root
            })
            .collect(),
        |root| &mut root.root_id,
    );
    if let Some(fork) = &mut org.forked_from {
        fork.thread_id = fork.thread_id.trim().to_string();
        fork.turn_id = fork.turn_id.trim().to_string();
        fork.title = fork.title.trim().to_string();
        fork.conversation = fork.conversation.trim().to_string();
        fork.environment = fork.environment.trim().to_string();
    }
    org
}

/// Canonicalizes raw-JSON rows by identity field: the field
/// trims, blank/missing/non-string identities drop, and a
/// repeated identity keeps its first mention. Raw rows render
/// and fire actions by that field verbatim, so a padded
/// spelling twins the canonical row and matches no busy/edit
/// key, while a blank one fires actions naming nothing.
pub(crate) fn canonical_json_rows(
    rows: Vec<serde_json::Value>,
    field: &str,
) -> Vec<serde_json::Value> {
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    rows.into_iter()
        .filter_map(|mut row| {
            let id = row
                .get(field)
                .and_then(serde_json::Value::as_str)
                .and_then(canonical_id)?;
            if !seen.insert(id.clone()) {
                return None;
            }
            if let Some(object) = row.as_object_mut() {
                object.insert(field.to_string(), serde_json::Value::String(id));
            }
            Some(row)
        })
        .collect()
}

/// `canonical_json_rows` for a nested list inside a raw
/// payload object (`skills.machines`, `network.members`, …).
/// A missing/non-array list is left as-is.
pub(crate) fn canonical_json_list(payload: &mut serde_json::Value, list: &str, field: &str) {
    let Some(rows) = payload
        .get_mut(list)
        .and_then(serde_json::Value::as_array_mut)
    else {
        return;
    };
    *rows = canonical_json_rows(std::mem::take(rows), field);
}

/// Trims a raw payload's string field in place when present:
/// state/mode/driver words compare verbatim, so their padding
/// is not part of the word.
pub(crate) fn trim_json_field(payload: &mut serde_json::Value, field: &str) {
    if let Some(object) = payload.as_object_mut()
        && let Some(serde_json::Value::String(text)) = object.get_mut(field)
    {
        *text = text.trim().to_string();
    }
}

/// Trims a raw payload's string field, dropping it when it
/// names nothing: a blank identity/word field present in
/// the object still reads as set (`is_some` checks, empty
/// detail parts), so blank means absent.
pub(crate) fn trim_or_drop_json_field(payload: &mut serde_json::Value, field: &str) {
    let Some(object) = payload.as_object_mut() else {
        return;
    };
    if let Some(serde_json::Value::String(text)) = object.get(field) {
        match canonical_id(text) {
            Some(canonical) => {
                object.insert(field.to_string(), serde_json::Value::String(canonical));
            }
            None => {
                object.remove(field);
            }
        }
    }
}

/// Trims a raw payload's string-list field, dropping blank
/// and repeated entries (feature/driver word lists compare
/// and render verbatim).
pub(crate) fn canonical_json_words(payload: &mut serde_json::Value, list: &str) {
    let Some(words) = payload
        .get_mut(list)
        .and_then(serde_json::Value::as_array_mut)
    else {
        return;
    };
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    *words = std::mem::take(words)
        .into_iter()
        .filter_map(|word| {
            let word = word.as_str().and_then(canonical_id)?;
            seen.insert(word.clone())
                .then_some(serde_json::Value::String(word))
        })
        .collect();
}

pub(crate) fn arg_index(args: &[Value], index: usize) -> Option<usize> {
    match args.get(index) {
        Some(Value::Number(n)) if n.is_finite() && *n >= 0.0 && n.fract() == 0.0 => (*n
            < 18_446_744_073_709_551_616.0)
            .then(|| usize::try_from(*n as u64).ok())
            .flatten(),
        _ => None,
    }
}

/// A count/size arg, or `None` when it names no count:
/// missing, non-number, negative, fractional, or non-finite.
/// A plain `as u64` cast saturates -1/NaN to 0 and infinity
/// to `u64::MAX`, which would persist or send a size/expiry
/// nobody chose.
pub(crate) fn arg_u64(args: &[Value], index: usize) -> Option<u64> {
    match args.get(index) {
        Some(Value::Number(n)) if n.is_finite() && *n >= 0.0 && n.fract() == 0.0 => {
            (*n < 18_446_744_073_709_551_616.0).then_some(*n as u64)
        }
        _ => None,
    }
}

/// The daemon's HTTP base from its WebSocket URL: scheme
/// swapped and exactly one trailing `/ws` segment dropped
/// (a daemon mounted under a `/ws` path prefix keeps it;
/// `trim_end_matches` would strip both segments).
pub(crate) fn daemon_http_base(ws_url: &str) -> String {
    let swapped = ws_url
        .replacen("ws://", "http://", 1)
        .replacen("wss://", "https://", 1);
    swapped.strip_suffix("/ws").unwrap_or(&swapped).to_string()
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
    // Padding is only a 1-2 char suffix completing a 4-char
    // group; anything else (`====`, `Z===`, mid-stream `=`)
    // is garbage, not NUL bytes.
    let pad = bytes.iter().rev().take_while(|b| **b == b'=').count();
    if pad > 2
        || (pad > 0 && !bytes.len().is_multiple_of(4))
        || bytes[..bytes.len() - pad].contains(&b'=')
    {
        return Err(());
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn pieces(segments: Vec<SegRow>) -> Vec<(String, String)> {
        segments.into_iter().map(|s| (s.text, s.mark)).collect()
    }

    #[test]
    fn find_segments_marks_current_hit_and_breaks_after_spaces() {
        let got = pieces(find_segments(
            "todo fix todo now",
            "todo",
            CaseSensitivity::Insensitive,
            Some(9),
            0,
        ));
        assert_eq!(
            got,
            [
                ("todo".into(), "1".into()),
                (" ".into(), "0".into()),
                ("fix ".into(), "0".into()),
                ("todo".into(), "2".into()),
                (" ".into(), "0".into()),
                ("now".into(), "0".into()),
            ]
        );
        // Reassembling the pieces reproduces the segment verbatim.
        let joined: String = got.iter().map(|(text, _)| text.as_str()).collect();
        assert_eq!(joined, "todo fix todo now");
    }

    #[test]
    fn find_segments_current_hit_uses_base_offset() {
        let current = pieces(find_segments(
            "x todo",
            "todo",
            CaseSensitivity::Sensitive,
            Some(102),
            100,
        ));
        assert_eq!(current.last().map(|p| p.1.as_str()), Some("2"));
        // The same hit addressed without the base is not current.
        let other = pieces(find_segments(
            "x todo",
            "todo",
            CaseSensitivity::Sensitive,
            Some(2),
            100,
        ));
        assert_eq!(other.last().map(|p| p.1.as_str()), Some("1"));
    }

    #[test]
    fn find_segments_leaves_code_span_matches_plain() {
        let got = pieces(find_segments(
            "`todo` todo",
            "todo",
            CaseSensitivity::Sensitive,
            None,
            0,
        ));
        assert_eq!(
            got,
            [("`todo` ".into(), "0".into()), ("todo".into(), "1".into())]
        );
        // A match only inside code yields plain pieces, no marks.
        let only_code = pieces(find_segments(
            "run `todo` now",
            "todo",
            CaseSensitivity::Sensitive,
            None,
            0,
        ));
        assert!(only_code.iter().all(|(_, mark)| mark == "0"));
        let joined: String = only_code.iter().map(|(text, _)| text.as_str()).collect();
        assert_eq!(joined, "run `todo` now");
    }

    #[test]
    fn find_segments_empty_without_a_match() {
        for (text, query, case) in [
            ("nothing here", "todo", CaseSensitivity::Insensitive),
            ("todo", "", CaseSensitivity::Insensitive),
            ("Todo", "todo", CaseSensitivity::Sensitive),
            ("", "todo", CaseSensitivity::Insensitive),
        ] {
            assert!(
                find_segments(text, query, case, None, 0).is_empty(),
                "{text:?} / {query:?}"
            );
        }
        // Unicode text keeps char offsets: the hit after `héllo `
        // is still found and marked, not split mid-char.
        let got = pieces(find_segments(
            "héllo todo",
            "todo",
            CaseSensitivity::Sensitive,
            None,
            0,
        ));
        assert_eq!(got.last().map(|p| p.0.as_str()), Some("todo"));
        assert_eq!(got.last().map(|p| p.1.as_str()), Some("1"));
    }

    #[test]
    fn find_result_surfaces_maps_every_part_spelling() {
        use koko_protocol::projects::{ThreadFindHit, ThreadFindPart, ThreadsFindResult};
        let hit = |part, seq| ThreadFindHit {
            seq,
            turn_id: None,
            part,
            item_id: format!("item-{seq}"),
            offset: 3,
            length: 4,
            snippet: String::new(),
            role: None,
            at: None,
        };
        let result = ThreadsFindResult {
            hits: vec![
                hit(ThreadFindPart::Message, 1),
                hit(ThreadFindPart::Reasoning, 2),
                hit(ThreadFindPart::ToolInput, 3),
                hit(ThreadFindPart::ToolOutput, 4),
                hit(ThreadFindPart::Unknown, 5),
            ],
            truncated: true,
            total: Some(9),
            through_seq: 42,
        };
        let mapped = find_result_surfaces(&result);
        let parts: Vec<&str> = mapped.hits.iter().map(|h| h.part.as_str()).collect();
        assert_eq!(
            parts,
            ["message", "reasoning", "input", "output", "unknown"]
        );
        assert_eq!(mapped.hits[2].seq, 3);
        assert_eq!(mapped.hits[2].item_id, "item-3");
        assert_eq!(mapped.hits[2].offset, 3);
        assert!(mapped.truncated);
        assert_eq!(mapped.through_seq, 42);
    }

    #[test]
    fn split_patch_files_keys_sections_by_b_path() {
        let patch = "preamble dropped\n\
            diff --git a/src/main.rs b/src/main.rs\n\
            --- a/src/main.rs\n\
            +++ b/src/main.rs\n\
            @@ -1 +1 @@\n\
            -old\n\
            +new\n\
            diff --git a/my file.txt b/my file.txt\n\
            +added\n";
        let files = split_patch_files(patch);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].0, "src/main.rs");
        assert!(files[0].1.starts_with("diff --git a/src/main.rs"));
        assert!(files[0].1.contains("+new\n"));
        assert!(!files[0].1.contains("preamble"));
        // Paths with spaces survive whole.
        assert_eq!(files[1].0, "my file.txt");
        assert!(files[1].1.ends_with("+added\n"));
    }

    #[test]
    fn split_patch_files_tolerates_no_diff_and_missing_b_path() {
        assert!(split_patch_files("").is_empty());
        assert!(split_patch_files("just text\nmore text\n").is_empty());
        let files = split_patch_files("diff --git a/only.rs\n+line\n");
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].0, "");
        assert!(files[0].1.contains("+line\n"));
        // A deletion's b side is /dev/null, keyed without the slash.
        let deleted = split_patch_files("diff --git a/gone.rs b/dev/null\n-old\n");
        assert_eq!(deleted[0].0, "dev/null");
    }

    #[test]
    fn url_encode_keeps_slashes_and_encodes_reserved_bytes() {
        assert_eq!(url_encode("src/main.rs"), "src/main.rs");
        assert_eq!(url_encode("a-b_c.d~e09AZ"), "a-b_c.d~e09AZ");
        assert_eq!(
            url_encode("a b?c#d&e=f+g%h"),
            "a%20b%3Fc%23d%26e%3Df%2Bg%25h"
        );
        // Non-ASCII encodes as UTF-8 bytes, uppercase hex.
        assert_eq!(url_encode("café"), "caf%C3%A9");
        assert_eq!(url_encode("line\nbreak"), "line%0Abreak");
        assert_eq!(url_encode(""), "");
    }

    #[test]
    fn image_media_type_sniffs_magic_bytes_and_falls_back_to_png() {
        assert_eq!(
            image_media_type(&[0x89, b'P', b'N', b'G', 0x0d]),
            "image/png"
        );
        assert_eq!(image_media_type(&[0xFF, 0xD8, 0xFF, 0xE0]), "image/jpeg");
        assert_eq!(image_media_type(b"GIF89a"), "image/gif");
        assert_eq!(image_media_type(b"GIF87a"), "image/gif");
        let mut webp = b"RIFF\0\0\0\0WEBP".to_vec();
        webp.push(0);
        assert_eq!(image_media_type(&webp), "image/webp");
        // Unknown, empty, truncated, and RIFF-but-not-WEBP inputs
        // all take the png default rather than guessing further.
        assert_eq!(image_media_type(b""), "image/png");
        assert_eq!(image_media_type(b"plain text"), "image/png");
        assert_eq!(image_media_type(&[0x89, b'P']), "image/png");
        assert_eq!(image_media_type(b"RIFF\0\0\0\0WEBP"), "image/png");
        assert_eq!(image_media_type(b"RIFF\0\0\0\0WAVE...."), "image/png");
        assert_eq!(image_media_type(b"GIF7"), "image/png");
    }

    #[test]
    fn base64_encode_known_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64_encode(&[0xFB, 0xFF]), "+/8=");
        assert_eq!(base64_encode(&[0xFF, 0xFF, 0xFF]), "////");
        assert_eq!(base64_encode(&[0, 0, 0]), "AAAA");
    }

    #[test]
    fn base64_decode_padded_unpadded_and_whitespace() {
        assert_eq!(base64_decode(""), Ok(vec![]));
        assert_eq!(base64_decode("Zg=="), Ok(b"f".to_vec()));
        assert_eq!(base64_decode("Zm8="), Ok(b"fo".to_vec()));
        assert_eq!(base64_decode("Zm9vYmFy"), Ok(b"foobar".to_vec()));
        // Unpadded tails of 2-3 chars still decode.
        assert_eq!(base64_decode("Zg"), Ok(b"f".to_vec()));
        assert_eq!(base64_decode("Zm8"), Ok(b"fo".to_vec()));
        // Wrapped payloads (newlines/spaces) decode whole.
        assert_eq!(base64_decode("Zm9v\n YmFy\r\n"), Ok(b"foobar".to_vec()));
        assert_eq!(base64_decode("+/8="), Ok(vec![0xFB, 0xFF]));
    }

    #[test]
    fn base64_decode_rejects_garbage() {
        // A lone char carries no whole byte.
        assert_eq!(base64_decode("Z"), Err(()));
        assert_eq!(base64_decode("Zm9vY"), Err(()));
        // Characters outside the alphabet.
        assert_eq!(base64_decode("Zm9!"), Err(()));
        assert_eq!(base64_decode("Zm9v*"), Err(()));
        // Padding with no payload, or padding mid-stream, is not
        // a byte string: it must not decode to NUL bytes.
        assert_eq!(base64_decode("===="), Err(()));
        assert_eq!(base64_decode("Z==="), Err(()));
        assert_eq!(base64_decode("Zg==Zg=="), Err(()));
        assert_eq!(base64_decode("=Zg="), Err(()));
    }

    #[test]
    fn base64_round_trips_every_byte_and_length() {
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(base64_decode(&base64_encode(&all)), Ok(all));
        for len in 0..40usize {
            let bytes: Vec<u8> = (0..len).map(|i| (i * 37 + 11) as u8).collect();
            assert_eq!(
                base64_decode(&base64_encode(&bytes)),
                Ok(bytes),
                "len {len}"
            );
        }
    }

    #[test]
    fn glyph_name_covers_every_state() {
        assert_eq!(glyph_name(GlyphState::Pending), "pending");
        assert_eq!(glyph_name(GlyphState::Working), "working");
        assert_eq!(glyph_name(GlyphState::Failed), "failed");
        assert_eq!(glyph_name(GlyphState::Monitoring), "monitoring");
        assert_eq!(glyph_name(GlyphState::Unread), "unread");
        assert_eq!(glyph_name(GlyphState::Pinned), "pinned");
        assert_eq!(glyph_name(GlyphState::None), "none");
    }

    #[test]
    fn arg_accessors_default_on_missing_or_wrong_type() {
        let args = [Value::str("hello"), Value::Number(2.5), Value::Bool(true)];
        assert_eq!(arg_str(&args, 0), "hello");
        assert_eq!(arg_str(&args, 3), "");
        assert_eq!(arg_str(&[], 0), "");
    }

    #[test]
    fn row_shape_default_is_blank_with_no_glyph() {
        let shape = row_shape_default();
        assert_eq!(shape.kind, "");
        assert_eq!(shape.key, "");
        assert_eq!(shape.title, "");
        assert_eq!(shape.glyph, "none");
        assert_eq!(shape.count, 0.0);
        assert_eq!(shape.depth, 0.0);
        assert!(!shape.selected && !shape.pinned && !shape.open && !shape.draft);
    }

    #[test]
    fn find_segments_escaped_backtick_does_not_open_code_span() {
        // `\`` is literal text, so the hit after it still marks;
        // a doubled backslash leaves the backtick a delimiter.
        let got = pieces(find_segments(
            "\\`todo` todo",
            "todo",
            CaseSensitivity::Sensitive,
            None,
            0,
        ));
        assert!(
            got.iter().any(|(text, mark)| text == "todo" && mark == "1"),
            "{got:?}"
        );
        let joined: String = got.iter().map(|(text, _)| text.as_str()).collect();
        assert_eq!(joined, "\\`todo` todo");

        let got = pieces(find_segments(
            "\\\\`todo` todo",
            "todo",
            CaseSensitivity::Sensitive,
            None,
            0,
        ));
        let marks: Vec<&str> = got.iter().map(|(_, mark)| mark.as_str()).collect();
        assert_eq!(marks.iter().filter(|mark| **mark == "1").count(), 1);
        let joined: String = got.iter().map(|(text, _)| text.as_str()).collect();
        assert_eq!(joined, "\\\\`todo` todo");
    }

    #[test]
    fn find_segments_adjacent_hits_and_newline_breaks() {
        // Back-to-back hits stay separate pieces; reassembly is
        // verbatim either way.
        let got = pieces(find_segments(
            "todotodo",
            "todo",
            CaseSensitivity::Sensitive,
            Some(4),
            0,
        ));
        assert_eq!(
            got,
            [("todo".into(), "1".into()), ("todo".into(), "2".into())]
        );
        // Pieces break after newlines like after spaces, so a
        // wrapping row keeps the paragraph's line structure.
        let got = pieces(find_segments(
            "one\ntodo two",
            "todo",
            CaseSensitivity::Sensitive,
            None,
            0,
        ));
        assert_eq!(
            got,
            [
                ("one\n".into(), "0".into()),
                ("todo".into(), "1".into()),
                (" ".into(), "0".into()),
                ("two".into(), "0".into()),
            ]
        );
        // A hit spanning the whole text is one marked piece.
        let got = pieces(find_segments(
            "todo",
            "todo",
            CaseSensitivity::Sensitive,
            None,
            0,
        ));
        assert_eq!(got, [("todo".into(), "1".into())]);
    }
}
