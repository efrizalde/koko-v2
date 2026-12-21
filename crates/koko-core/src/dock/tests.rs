use super::*;
use koko_protocol::dock::{GitFileStatus, PrMergeQueue, TerminalActivityKind};

fn status() -> GitStatus {
    GitStatus {
        is_git: true,
        branch: Some("feat/x".into()),
        dirty_files: 2,
        files: vec![
            GitFileStatus {
                path: "b.rs".into(),
                unstaged: true,
                ..Default::default()
            },
            GitFileStatus {
                path: "a.rs".into(),
                staged: true,
                ..Default::default()
            },
        ],
        ..Default::default()
    }
}

#[test]
fn per_file_and_bulk_stage_and_discard_confirm() {
    let mut s = DockState::default();
    reduce(&mut s, DockIntent::GitStatusLoaded(Box::new(status())));
    assert_eq!(
        reduce(&mut s, DockIntent::Stage(Some("b.rs".into()))),
        vec![DockEffect::Stage(vec!["b.rs".into()])]
    );
    reduce(&mut s, DockIntent::ToggleChecked("a.rs".into()));
    reduce(&mut s, DockIntent::ToggleChecked("b.rs".into()));
    assert_eq!(
        reduce(&mut s, DockIntent::Unstage(None)),
        vec![DockEffect::Unstage(vec!["a.rs".into(), "b.rs".into()])]
    );
    // Discard never fires without confirmation naming the files.
    assert_eq!(
        reduce(&mut s, DockIntent::RequestDiscard(None)),
        Vec::<DockEffect>::new()
    );
    assert_eq!(
        s.discard_confirm.as_deref(),
        Some(&["a.rs".to_string(), "b.rs".into()][..])
    );
    assert_eq!(
        reduce(&mut s, DockIntent::ConfirmDiscard),
        vec![DockEffect::Discard(vec!["a.rs".into(), "b.rs".into()])]
    );
}

#[test]
fn writes_pause_during_operation() {
    let mut s = DockState::default();
    let mut st = status();
    st.operation = Some("rebase".into());
    reduce(&mut s, DockIntent::GitStatusLoaded(Box::new(st)));
    assert_eq!(
        reduce(&mut s, DockIntent::Stage(Some("b.rs".into()))),
        Vec::<DockEffect>::new()
    );
    assert_eq!(
        reduce(
            &mut s,
            DockIntent::Commit {
                include_unstaged: true
            }
        ),
        Vec::<DockEffect>::new()
    );
}

#[test]
fn autosave_debounce_and_conflict() {
    let mut s = DockState::default();
    reduce(
        &mut s,
        DockIntent::EditorOpened(EditorTab {
            path: "a.rs".into(),
            content: "x".into(),
            version: Some("v1".into()),
            encoding: Some("Shift_JIS".into()),
            ..Default::default()
        }),
    );
    reduce(&mut s, DockIntent::EditorEdited("y".into()));
    assert_eq!(
        reduce(&mut s, DockIntent::EditorTick),
        Vec::<DockEffect>::new()
    );
    assert_eq!(
        reduce(&mut s, DockIntent::EditorTick),
        vec![DockEffect::SaveEditor {
            path: "a.rs".into()
        }]
    );
    reduce(
        &mut s,
        DockIntent::EditorConflict {
            path: "a.rs".into(),
        },
    );
    assert_eq!(s.editor_tabs[0].save, SaveState::Conflict);
    assert_eq!(s.editor_tabs[0].encoding.as_deref(), Some("Shift_JIS"));
}

#[test]
fn terminal_badge_only_when_unfocused_and_history_mask() {
    let mut s = DockState::default();
    reduce(
        &mut s,
        DockIntent::TerminalsLoaded(vec![TerminalInfo {
            id: "t1".into(),
            alive: true,
            ..Default::default()
        }]),
    );
    let note = TerminalActivityNotification {
        terminal_id: "t1".into(),
        title: "zsh".into(),
        kind: TerminalActivityKind::CommandFinished,
        exit_code: Some(1),
        ..Default::default()
    };
    assert_eq!(
        reduce(&mut s, DockIntent::TerminalActivity(note.clone())),
        vec![DockEffect::NotifyTerminal {
            terminal_id: "t1".into(),
            badge: TerminalBadge::Failed
        }]
    );
    s.open = true;
    s.tab = DockTab::Terminal;
    assert_eq!(
        reduce(&mut s, DockIntent::TerminalActivity(note)),
        Vec::<DockEffect>::new()
    );
    s.history = vec![CommandHistoryEntry {
        command: "export K=secret".into(),
        display_command: "export K=***".into(),
        secret_like: true,
        exit_code: Some(1),
        ..Default::default()
    }];
    s.history_query = "secret".into();
    assert!(
        s.history_rows().is_empty(),
        "masked rows must not match the secret"
    );
    s.history_query = "export".into();
    s.history_failures_only = true;
    assert_eq!(s.history_rows().len(), 1);
}

#[test]
fn pulls_sort_queue_and_merge_method() {
    let mut s = DockState::default();
    let pr = |n, draft, mss: &str| PullRequest {
        number: n,
        is_draft: draft,
        merge_state_status: Some(mss.into()),
        ..Default::default()
    };
    let mut queued = pr(3, false, "BLOCKED");
    queued.merge_queue = Some(PrMergeQueue {
        position: 2,
        state: "QUEUED".into(),
        ..Default::default()
    });
    reduce(
        &mut s,
        DockIntent::PullsLoaded(vec![pr(1, true, "DRAFT"), pr(2, false, "CLEAN"), queued]),
    );
    let order: Vec<u64> = s.pull_rows().iter().map(|p| p.number).collect();
    assert_eq!(order, vec![3, 2, 1]);
    assert_eq!(
        DockState::queue_label(&s.pulls[2]).as_deref(),
        Some("Queued #2 (queued)")
    );
    reduce(&mut s, DockIntent::SetMergeMethod("rebase".into()));
    reduce(&mut s, DockIntent::SetMergeMethod("bogus".into()));
    assert_eq!(
        reduce(
            &mut s,
            DockIntent::PullAction {
                number: 2,
                action: PrActionKind::Merge
            }
        ),
        vec![DockEffect::PullAction {
            number: 2,
            action: PrActionKind::Merge,
            merge_method: Some("rebase".into())
        }]
    );
}

#[test]
fn preview_zoom_and_find_wrap() {
    let mut s = DockState::default();
    reduce(&mut s, DockIntent::PreviewZoom(true));
    assert_eq!(s.preview.zoom_percent, 125);
    reduce(
        &mut s,
        DockIntent::PreviewFind {
            query: "x".into(),
            total: 2,
        },
    );
    reduce(&mut s, DockIntent::PreviewFindStep(false));
    assert_eq!(s.preview.find_index, 1);
}

#[test]
fn patch_lines_carry_real_line_numbers() {
    let patch = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -10,3 +20,3 @@ fn x\n ctx\n-old\n+new\n tail\n@@ -30 +40 @@\n+added";
    let lines = parse_patch_lines(patch);
    let coords: Vec<(u32, &str, &str)> = lines
        .iter()
        .map(|l| (l.line, l.side.as_str(), l.kind.as_str()))
        .collect();
    assert_eq!(
        coords,
        vec![
            (0, "", "header"),
            (0, "", "header"),
            (0, "", "header"),
            (0, "", "hunk"),
            (20, "RIGHT", "context"),
            (11, "LEFT", "removed"),
            (21, "RIGHT", "added"),
            (22, "RIGHT", "context"),
            (0, "", "hunk"),
            (40, "RIGHT", "added"),
        ]
    );
}

#[test]
fn diff_comments_queue_to_composer() {
    let mut s = DockState::default();
    reduce(
        &mut s,
        DockIntent::QueueDiffComment(DiffComment {
            path: "a.rs".into(),
            line: 4,
            side: "RIGHT".into(),
            body: "why?".into(),
        }),
    );
    assert_eq!(s.diff_comments[0].composer_text(), "a.rs:4 (RIGHT)\nwhy?");
    let file_level = DiffComment {
        path: "b.rs".into(),
        line: 0,
        side: "RIGHT".into(),
        body: "split?".into(),
    };
    assert_eq!(file_level.composer_text(), "b.rs\nsplit?");
    assert!(take_diff_comments(&mut s).is_some());
    assert_eq!(s.diff_comments.len(), 0);
}

fn comment(path: &str, line: u32, side: &str, body: &str) -> DiffComment {
    DiffComment {
        path: path.into(),
        line,
        side: side.into(),
        body: body.into(),
    }
}

#[test]
fn diff_comment_queue_rejects_blank_and_removes_by_index() {
    let mut s = DockState::default();
    // Blank bodies never queue (host submit with empty editor).
    reduce(
        &mut s,
        DockIntent::QueueDiffComment(comment("a.rs", 1, "RIGHT", "  \n")),
    );
    assert_eq!(s.diff_comments.len(), 0);
    for (path, line) in [("a.rs", 1), ("b.rs", 2), ("c.rs", 3)] {
        reduce(
            &mut s,
            DockIntent::QueueDiffComment(comment(path, line, "RIGHT", "note")),
        );
    }
    // Out-of-range removal is a no-op, not a panic.
    reduce(&mut s, DockIntent::RemoveDiffComment(9));
    assert_eq!(s.diff_comments.len(), 3);
    // Removing the middle keeps the rest in queue order.
    reduce(&mut s, DockIntent::RemoveDiffComment(1));
    let paths: Vec<&str> = s.diff_comments.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(paths, ["a.rs", "c.rs"]);
}

#[test]
fn diff_comments_drain_exactly_once_in_order() {
    let mut s = DockState::default();
    assert!(take_diff_comments(&mut s).is_none());
    for (path, line) in [("a.rs", 1), ("b.rs", 2)] {
        reduce(
            &mut s,
            DockIntent::QueueDiffComment(comment(path, line, "LEFT", "note")),
        );
    }
    let Some(DockEffect::SendDiffCommentsToComposer(comments)) = take_diff_comments(&mut s) else {
        panic!("expected composer payload");
    };
    assert_eq!(comments.len(), 2);
    assert_eq!(comments[0].path, "a.rs");
    assert_eq!(comments[1].path, "b.rs");
    // Single handling: a second drain finds nothing, so the
    // same comments cannot append to the composer twice.
    assert!(take_diff_comments(&mut s).is_none());
}

#[test]
fn diff_comments_append_below_draft_text() {
    let comments = [
        comment("src/lib.rs", 42, "RIGHT", "why?"),
        comment("src/main.rs", 0, "RIGHT", "split this file"),
    ];
    // Empty draft: no leading blank line.
    assert_eq!(
        append_diff_comments_text("", &comments),
        "src/lib.rs:42 (RIGHT)\nwhy?\n\nsrc/main.rs\nsplit this file\n"
    );
    // Existing text gets a blank-line separator.
    assert_eq!(
        append_diff_comments_text("look at this", &comments),
        "look at this\n\nsrc/lib.rs:42 (RIGHT)\nwhy?\n\nsrc/main.rs\nsplit this file\n"
    );
    // Existing trailing newline: still exactly one blank line.
    assert_eq!(
        append_diff_comments_text("look at this\n", &comments[..1]),
        "look at this\n\nsrc/lib.rs:42 (RIGHT)\nwhy?\n"
    );
    // Empty queue leaves the draft byte-identical.
    assert_eq!(append_diff_comments_text("keep\n", &[]), "keep\n");
    assert_eq!(append_diff_comments_text("", &[]), "");
}

#[test]
fn preview_zoom_steps_to_nearest_rung_and_clamps() {
    let mut c = PreviewControls::default();
    c.zoom_step(ZoomDirection::In);
    assert_eq!(c.zoom_percent, 125);
    c.zoom_step(ZoomDirection::Out);
    assert_eq!(c.zoom_percent, 100);
    // Off-ladder values land on the next rung in that direction.
    c.zoom_percent = 90;
    c.zoom_step(ZoomDirection::In);
    assert_eq!(c.zoom_percent, 100);
    c.zoom_percent = 90;
    c.zoom_step(ZoomDirection::Out);
    assert_eq!(c.zoom_percent, 75);
    // Past either end clamps instead of resetting to 100.
    c.zoom_percent = 900;
    c.zoom_step(ZoomDirection::In);
    assert_eq!(c.zoom_percent, 400);
    c.zoom_percent = 900;
    c.zoom_step(ZoomDirection::Out);
    assert_eq!(c.zoom_percent, 400);
    c.zoom_percent = 10;
    c.zoom_step(ZoomDirection::Out);
    assert_eq!(c.zoom_percent, 25);
    c.zoom_percent = 10;
    c.zoom_step(ZoomDirection::In);
    assert_eq!(c.zoom_percent, 25);
}

#[test]
fn preview_find_wraps_and_survives_stale_index() {
    let mut c = PreviewControls {
        find_index: 2,
        find_total: 3,
        ..PreviewControls::default()
    };
    c.find_next(FindDirection::Forward);
    assert_eq!(c.find_index, 0);
    c.find_next(FindDirection::Backward);
    assert_eq!(c.find_index, 2);
    // Stale index past the total normalizes instead of overflowing.
    c.find_index = u32::MAX;
    c.find_next(FindDirection::Forward);
    assert!(c.find_index < 3);
    c.find_index = u32::MAX;
    c.find_next(FindDirection::Backward);
    assert!(c.find_index < 3);
    c.find_total = 0;
    c.find_index = 7;
    c.find_next(FindDirection::Forward);
    assert_eq!(c.find_index, 0);
}

#[test]
fn change_rows_conflicted_first_then_path_and_checked_paths_filter() {
    let mut s = DockState::default();
    assert_eq!(
        s.change_rows(),
        [] as [&koko_protocol::dock::GitFileStatus; 0]
    );
    assert!(!s.git_writes_allowed(), "no status yet");
    assert_eq!(s.checked_paths(), [] as [std::string::String; 0]);
    let mut st = status();
    st.files.push(GitFileStatus {
        path: "0-conflict.rs".into(),
        conflicted: true,
        ..Default::default()
    });
    st.files.push(GitFileStatus {
        path: "a-conflict.rs".into(),
        conflicted: true,
        ..Default::default()
    });
    reduce(&mut s, DockIntent::GitStatusLoaded(Box::new(st)));
    let paths: Vec<&str> = s.change_rows().iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["0-conflict.rs", "a-conflict.rs", "a.rs", "b.rs"]);
    assert!(s.git_writes_allowed());
    s.checked = ["b.rs".into(), "gone.rs".into(), "a.rs".into()]
        .into_iter()
        .collect();
    assert_eq!(s.checked_paths(), ["a.rs", "b.rs"]);
    // Conflicts pause writes even with no operation running.
    let mut conflicted = status();
    conflicted.conflicted_files = 1;
    reduce(&mut s, DockIntent::GitStatusLoaded(Box::new(conflicted)));
    assert!(!s.git_writes_allowed());
    let mut not_git = status();
    not_git.is_git = false;
    reduce(&mut s, DockIntent::GitStatusLoaded(Box::new(not_git)));
    assert!(!s.git_writes_allowed());
}

#[test]
fn patch_lines_hunk_counts_bound_content() {
    // Removed/added content that itself starts with `-- `/`++ `
    // is content, not a file header; the `\ No newline` marker
    // consumes no line on either side; once the hunk's counts
    // are spent, the next file's headers are headers again.
    let patch = "diff --git a/a.md b/a.md\n--- a/a.md\n+++ b/a.md\n@@ -1,2 +1,2 @@\n--- old rule\n+++ new rule\n ctx\n\\ No newline at end of file\ndiff --git a/b.rs b/b.rs\nnew file mode 100644\n--- /dev/null\n+++ b/b.rs\n@@ -0,0 +1 @@\n+fn main() {}";
    let lines = parse_patch_lines(patch);
    let coords: Vec<(u32, &str, &str, &str)> = lines
        .iter()
        .map(|l| (l.line, l.side.as_str(), l.kind.as_str(), l.text.as_str()))
        .collect();
    assert_eq!(
        coords,
        vec![
            (0, "", "header", "diff --git a/a.md b/a.md"),
            (0, "", "header", "--- a/a.md"),
            (0, "", "header", "+++ b/a.md"),
            (0, "", "hunk", "@@ -1,2 +1,2 @@"),
            (1, "LEFT", "removed", "-- old rule"),
            (1, "RIGHT", "added", "++ new rule"),
            (2, "RIGHT", "context", "ctx"),
            (0, "", "header", "\\ No newline at end of file"),
            (0, "", "header", "diff --git a/b.rs b/b.rs"),
            (0, "", "header", "new file mode 100644"),
            (0, "", "header", "--- /dev/null"),
            (0, "", "header", "+++ b/b.rs"),
            (0, "", "hunk", "@@ -0,0 +1 @@"),
            (1, "RIGHT", "added", "fn main() {}"),
        ]
    );
}

#[test]
fn editor_close_keeps_active_tab_identity() {
    let tab = |path: &str| EditorTab {
        path: path.to_string(),
        content: String::new(),
        version: None,
        encoding: None,
        read_only: false,
        save: SaveState::Clean,
        idle_ticks: 0,
    };
    let mut s = DockState::default();
    for path in ["a.rs", "b.rs", "c.rs", "d.rs"] {
        reduce(&mut s, DockIntent::EditorOpened(tab(path)));
    }
    s.active_editor = 2; // c.rs
    // Closing a tab before the active one follows c.rs left.
    reduce(&mut s, DockIntent::EditorClosed("a.rs".into()));
    assert_eq!(s.editor_tabs[s.active_editor].path, "c.rs");
    // Closing after the active tab leaves it alone.
    reduce(&mut s, DockIntent::EditorClosed("d.rs".into()));
    assert_eq!(s.editor_tabs[s.active_editor].path, "c.rs");
    // Closing the active tab lands on the neighbour that
    // slid into its place (clamped at the end).
    reduce(&mut s, DockIntent::EditorClosed("c.rs".into()));
    assert_eq!(s.editor_tabs[s.active_editor].path, "b.rs");
    // Closing an unknown path changes nothing.
    reduce(&mut s, DockIntent::EditorClosed("ghost.rs".into()));
    assert_eq!(s.editor_tabs.len(), 1);
    assert_eq!(s.active_editor, 0);
}

#[test]
fn patch_lines_huge_hunk_start_saturates() {
    // A hostile/corrupt hunk header near u32::MAX must not
    // overflow-panic the counter advance.
    let patch = "@@ -4294967295,2 +4294967295,2 @@\n ctx\n+more";
    let lines = parse_patch_lines(patch);
    assert_eq!(lines[1].line, u32::MAX);
    assert_eq!(lines[2].line, u32::MAX);
}

#[test]
fn patch_lines_malformed_hunk_never_numbers_lines_zero() {
    // A hunk header whose ranges do not parse must not turn the
    // following lines into commentable line-0 rows (line 0 means
    // file-level to the composer); they render as headers until
    // a well-formed hunk resets the counters.
    for header in [
        "@@ -x,2 +y,2 @@",
        "@@ -1,abc +1,2 @@",
        "@@ -1,2 @@",
        "@@ +1,2 -1,2 @@",
        "@@ -1,-2 +1,2 @@",
        "@@ -99999999999999999999,1 +1,1 @@",
        // Signed numbers and a missing closing `@@` are not
        // hunk ranges either.
        "@@ -+1,2 ++2,2 @@",
        "@@ -1,+2 +1,2 @@",
        "@@ -1,2 +1,2",
        "@@ -1,2 +1,2 garbage",
    ] {
        let patch = format!("{header}\n-old\n+new\n ctx");
        let lines = parse_patch_lines(&patch);
        assert!(
            lines.iter().all(|l| l.line == 0 && l.side.is_empty()),
            "{header}: {lines:?}"
        );
        assert_eq!(lines[0].kind, "hunk", "{header}");
        assert!(
            lines[1..].iter().all(|l| l.kind == "header"),
            "{header}: {lines:?}"
        );
    }
    // Recovery: a later well-formed hunk numbers lines again.
    let lines = parse_patch_lines("@@ -x +y @@\n+junk\n@@ -5 +7 @@\n+real");
    assert_eq!(lines[1].kind, "header");
    assert_eq!(
        (
            lines[3].line,
            lines[3].side.as_str(),
            lines[3].kind.as_str()
        ),
        (7, "RIGHT", "added")
    );
}

#[test]
fn patch_lines_empty_crlf_and_bare_context() {
    assert_eq!(parse_patch_lines("").len(), 0);
    // CRLF patches: the carriage return is not line content.
    let lines = parse_patch_lines("@@ -1,2 +1,2 @@\r\n ctx\r\n+new\r\n");
    assert_eq!(lines[1].text, "ctx");
    assert_eq!(lines[2].text, "new");
    // A bare empty line inside a hunk is an empty context line
    // (some producers strip the leading space), advancing both
    // counters; unicode content survives verbatim.
    let lines = parse_patch_lines("@@ -3,3 +3,3 @@\n\n+héllo 🌍\n tail");
    let coords: Vec<(u32, &str, &str)> = lines
        .iter()
        .map(|l| (l.line, l.side.as_str(), l.text.as_str()))
        .collect();
    assert_eq!(
        coords,
        vec![
            (0, "", "@@ -3,3 +3,3 @@"),
            (3, "RIGHT", ""),
            (4, "RIGHT", "héllo 🌍"),
            (5, "RIGHT", "tail"),
        ]
    );
}

#[test]
fn history_rows_query_trim_case_and_failure_filter() {
    let entry = |cmd: &str, cwd: &str, exit: Option<i32>| CommandHistoryEntry {
        display_command: cmd.into(),
        cwd: cwd.into(),
        exit_code: exit,
        ..Default::default()
    };
    let mut s = DockState {
        history: vec![
            entry("cargo test", "/work/Äpfel", Some(0)),
            entry("cargo build", "/work/other", Some(101)),
            entry("ls", "/work/other", None),
        ],
        ..DockState::default()
    };
    // Surrounding whitespace in the query is not significant,
    // and matching folds unicode case on command and cwd.
    s.history_query = "  CARGO ".into();
    assert_eq!(s.history_rows().len(), 2);
    s.history_query = "äpfel".into();
    assert_eq!(s.history_rows().len(), 1);
    s.history_query = "   ".into();
    assert_eq!(s.history_rows().len(), 3);
    // Failures-only keeps known non-zero exits: success and
    // unknown (still running / unreported) both drop out.
    s.history_query = String::new();
    s.history_failures_only = true;
    let rows = s.history_rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].display_command, "cargo build");
}

#[test]
fn pull_rows_sort_modes_and_readiness_order() {
    let pr = |n: u64, draft: bool, mss: Option<&str>, updated: &str| PullRequest {
        number: n,
        is_draft: draft,
        merge_state_status: mss.map(str::to_string),
        updated_at: updated.into(),
        ..Default::default()
    };
    let mut s = DockState {
        pulls: vec![
            pr(5, true, Some("CLEAN"), "2026-12-01"),
            pr(2, false, Some("DIRTY"), "2026-12-03"),
            pr(9, false, None, "2026-12-03"),
            pr(1, false, Some("CLEAN"), "2026-12-02"),
        ],
        ..DockState::default()
    };
    // Readiness: clean, unknown, dirty, draft (draft sinks even
    // when its merge state reads clean).
    let order: Vec<u64> = s.pull_rows().iter().map(|p| p.number).collect();
    assert_eq!(order, vec![1, 9, 2, 5]);
    // Updated: newest first, ties keep daemon order.
    s.pull_sort = PullSort::Updated;
    let order: Vec<u64> = s.pull_rows().iter().map(|p| p.number).collect();
    assert_eq!(order, vec![2, 9, 1, 5]);
    // Full stamps sort by instant: .500Z beats the plain
    // second, and a +07:00 stamp reads seven hours earlier
    // than its spelling.
    let mut stamped = DockState {
        pulls: vec![
            pr(1, false, None, "2026-12-03T15:00:00+07:00"),
            pr(2, false, None, "2026-12-03T09:00:00Z"),
            pr(3, false, None, "2026-12-03T09:00:00.500Z"),
        ],
        ..DockState::default()
    };
    stamped.pull_sort = PullSort::Updated;
    let order: Vec<u64> = stamped.pull_rows().iter().map(|p| p.number).collect();
    assert_eq!(order, vec![3, 2, 1]);
    s.pull_sort = PullSort::Number;
    let order: Vec<u64> = s.pull_rows().iter().map(|p| p.number).collect();
    assert_eq!(order, vec![1, 2, 5, 9]);
    // No merge queue, no label; state folds to lowercase.
    assert_eq!(DockState::queue_label(&s.pulls[0]), None);
    let mut queued = pr(3, false, None, "");
    queued.merge_queue = Some(PrMergeQueue {
        position: 12,
        state: "AwaitingChecks".into(),
        ..Default::default()
    });
    assert_eq!(
        DockState::queue_label(&queued).as_deref(),
        Some("Queued #12 (awaitingchecks)")
    );
    // A blank/padded queue state leaves no empty parens,
    // and a padded/cased merge state still ranks by it.
    queued.merge_queue = Some(PrMergeQueue {
        position: 2,
        state: "  ".into(),
        ..Default::default()
    });
    assert_eq!(
        DockState::queue_label(&queued).as_deref(),
        Some("Queued #2")
    );
    let mut ranked = DockState {
        pulls: vec![
            pr(2, false, Some(" dirty "), "2026-12-03"),
            pr(1, false, Some("clean"), "2026-12-02"),
        ],
        ..DockState::default()
    };
    ranked.pull_sort = PullSort::Readiness;
    let order: Vec<u64> = ranked.pull_rows().iter().map(|p| p.number).collect();
    assert_eq!(order, vec![1, 2]);
    // Blocked/behind pulls cannot merge: they sink with
    // dirty, behind an unknown state, instead of ranking
    // as unknown themselves.
    let mut blocked = DockState {
        pulls: vec![
            pr(4, false, Some("BLOCKED"), "2026-12-03"),
            pr(3, false, Some("behind"), "2026-12-03"),
            pr(2, false, None, "2026-12-03"),
            pr(1, false, Some("CLEAN"), "2026-12-03"),
        ],
        ..DockState::default()
    };
    blocked.pull_sort = PullSort::Readiness;
    let order: Vec<u64> = blocked.pull_rows().iter().map(|p| p.number).collect();
    // Blocked/behind tie on rank and order by number.
    assert_eq!(order, vec![1, 2, 3, 4]);
}

#[test]
fn push_pauses_with_other_git_writes() {
    let mut s = DockState::default();
    // No status loaded: nothing to push.
    assert_eq!(
        reduce(&mut s, DockIntent::Push { force: true }),
        Vec::<DockEffect>::new()
    );
    reduce(&mut s, DockIntent::GitStatusLoaded(Box::new(status())));
    assert_eq!(
        reduce(&mut s, DockIntent::Push { force: false }),
        vec![DockEffect::Push { force: false }]
    );
    // Mid-rebase (or conflicted) a force-push must not slip
    // past the write pause that stops stage/commit.
    let mut st = status();
    st.operation = Some("rebase".into());
    reduce(&mut s, DockIntent::GitStatusLoaded(Box::new(st)));
    assert_eq!(
        reduce(&mut s, DockIntent::Push { force: true }),
        Vec::<DockEffect>::new()
    );
    let mut st = status();
    st.conflicted_files = 1;
    reduce(&mut s, DockIntent::GitStatusLoaded(Box::new(st)));
    assert_eq!(
        reduce(&mut s, DockIntent::Push { force: false }),
        Vec::<DockEffect>::new()
    );
}

#[test]
fn terminals_loaded_active_falls_back_when_removed() {
    let info = |id: &str| TerminalInfo {
        id: id.into(),
        alive: true,
        ..Default::default()
    };
    let mut s = DockState::default();
    reduce(
        &mut s,
        DockIntent::TerminalsLoaded(vec![info("t1"), info("t2")]),
    );
    assert_eq!(s.active_terminal.as_deref(), Some("t1"));
    reduce(&mut s, DockIntent::SelectTerminal("t2".into()));
    // The active terminal exits and leaves the list: fall back
    // to the first remaining tab instead of dangling.
    reduce(&mut s, DockIntent::TerminalsLoaded(vec![info("t1")]));
    assert_eq!(s.active_terminal.as_deref(), Some("t1"));
    // Still present: the selection survives a reload.
    reduce(
        &mut s,
        DockIntent::TerminalsLoaded(vec![info("t3"), info("t1")]),
    );
    assert_eq!(s.active_terminal.as_deref(), Some("t1"));
    // None left: no active terminal.
    reduce(&mut s, DockIntent::TerminalsLoaded(vec![]));
    assert_eq!(s.active_terminal, None);
}

#[test]
fn autosave_tick_at_max_idle_ticks_saturates_and_saves() {
    // A restored/corrupt tick count must not overflow-panic
    // the tick; the tab is long past the debounce, so it saves.
    let mut s = DockState::default();
    reduce(
        &mut s,
        DockIntent::EditorOpened(EditorTab {
            path: "a.rs".into(),
            content: "x".into(),
            save: SaveState::Dirty,
            idle_ticks: u32::MAX,
            ..Default::default()
        }),
    );
    assert_eq!(
        reduce(&mut s, DockIntent::EditorTick),
        vec![DockEffect::SaveEditor {
            path: "a.rs".into()
        }]
    );
    assert_eq!(s.editor_tabs[0].idle_ticks, u32::MAX);
    assert_eq!(s.editor_tabs[0].save, SaveState::Saving);
    // A clean tab never ticks or saves, however stale its count.
    s.editor_tabs[0].save = SaveState::Clean;
    assert_eq!(
        reduce(&mut s, DockIntent::EditorTick),
        Vec::<DockEffect>::new()
    );
}

#[test]
fn patch_lines_zero_start_with_count_is_malformed() {
    // `-0,2`/`+0,2` would number content lines 0 (the
    // file-level coordinate); only `-0,0`/`+0,0` (new/deleted
    // file) are real zero starts.
    for header in ["@@ -0,2 +1,2 @@", "@@ -1,2 +0,2 @@", "@@ -0 +1 @@"] {
        let lines = parse_patch_lines(&format!("{header}\n-old\n+new"));
        assert!(
            lines[1..].iter().all(|l| l.kind == "header" && l.line == 0),
            "{header}: {lines:?}"
        );
    }
    // New file: empty old side, added lines numbered from 1.
    let lines = parse_patch_lines("@@ -0,0 +1,2 @@\n+one\n+two");
    assert_eq!(
        lines[1..].iter().map(|l| l.line).collect::<Vec<_>>(),
        vec![1, 2]
    );
    // Deleted file: removed lines numbered from 1.
    let lines = parse_patch_lines("@@ -1,2 +0,0 @@\n-one\n-two");
    assert_eq!(
        lines[1..]
            .iter()
            .map(|l| (l.line, l.side.as_str()))
            .collect::<Vec<_>>(),
        vec![(1, "LEFT"), (2, "LEFT")]
    );
}

#[test]
fn merge_method_is_canonicalized_before_the_wire() {
    let mut s = DockState::default();
    reduce(&mut s, DockIntent::SetMergeMethod(" Rebase ".into()));
    assert_eq!(s.merge_method, "rebase");
    // A restored bogus/padded method never reaches the wire:
    // padded canonicalizes, unknown falls back to squash.
    s.merge_method = " MERGE ".into();
    let effects = reduce(
        &mut s,
        DockIntent::PullAction {
            number: 1,
            action: PrActionKind::Merge,
        },
    );
    assert_eq!(
        effects,
        vec![DockEffect::PullAction {
            number: 1,
            action: PrActionKind::Merge,
            merge_method: Some("merge".into())
        }]
    );
    s.merge_method = "fast-forward".into();
    let effects = reduce(
        &mut s,
        DockIntent::PullAction {
            number: 1,
            action: PrActionKind::EnableAutoMerge,
        },
    );
    assert_eq!(
        effects,
        vec![DockEffect::PullAction {
            number: 1,
            action: PrActionKind::EnableAutoMerge,
            merge_method: Some("squash".into())
        }]
    );
}

#[test]
fn patch_lines_per_side_counts_bound_content() {
    // Once one side's declared count is spent, further lines
    // for that side are the next file's headers, never
    // commentable content numbered past the hunk.
    let lines = parse_patch_lines("@@ -1,1 +1,1 @@\n-old\n--- a/next.rs\n+new\n+++ b/next.rs");
    let kinds: Vec<&str> = lines.iter().map(|l| l.kind.as_str()).collect();
    assert_eq!(kinds, vec!["hunk", "removed", "header", "added", "header"]);
    assert_eq!(lines[3].line, 1);
    // Context past either side's count is a header too.
    let lines = parse_patch_lines("@@ -1,1 +1,2 @@\n ctx\n tail\n+new");
    let kinds: Vec<&str> = lines.iter().map(|l| l.kind.as_str()).collect();
    assert_eq!(kinds, vec!["hunk", "context", "header", "added"]);
    assert_eq!(lines[3].line, 2);
}

#[test]
fn dock_blank_identities_and_zero_pr_number_do_nothing() {
    let mut s = DockState::default();
    reduce(&mut s, DockIntent::GitStatusLoaded(Box::new(status())));
    // A blank explicit path stages nothing and does not
    // fall back to the checked set; blank checks stick not.
    reduce(&mut s, DockIntent::ToggleChecked("a.rs".into()));
    reduce(&mut s, DockIntent::ToggleChecked("  ".into()));
    assert_eq!(s.checked_paths(), ["a.rs".to_string()]);
    assert_eq!(reduce(&mut s, DockIntent::Stage(Some("  ".into()))), []);
    assert_eq!(
        reduce(&mut s, DockIntent::RequestDiscard(Some(String::new()))),
        []
    );
    assert!(s.discard_confirm.is_none());
    // PR numbers start at 1.
    assert_eq!(
        reduce(
            &mut s,
            DockIntent::PullAction {
                number: 0,
                action: PrActionKind::Merge
            }
        ),
        []
    );
    // Selecting an unlisted or blank terminal must not
    // dangle the active tab.
    s.active_terminal = Some("term-1".to_string());
    reduce(&mut s, DockIntent::SelectTerminal("nope".into()));
    assert_eq!(s.active_terminal.as_deref(), Some("term-1"));
    reduce(&mut s, DockIntent::SelectTerminal("  ".into()));
    assert_eq!(s.active_terminal.as_deref(), Some("term-1"));
}

#[test]
fn terminals_loaded_dedupes_padded_and_drops_blank_ids() {
    let info = |id: &str| TerminalInfo {
        id: id.into(),
        alive: true,
        ..Default::default()
    };
    let mut s = DockState::default();
    reduce(
        &mut s,
        DockIntent::TerminalsLoaded(vec![info("t1"), info(" t1 "), info("  "), info("t2")]),
    );
    let ids: Vec<&str> = s.terminals.iter().map(|t| t.info.id.as_str()).collect();
    assert_eq!(ids, ["t1", "t2"], "one tab per terminal, no blank tab");
    assert_eq!(s.active_terminal.as_deref(), Some("t1"));
    // Badge survives a reload that spells the id with padding,
    // and the active selection does not dangle.
    s.terminals[0].badge = Some(TerminalBadge::Failed);
    reduce(
        &mut s,
        DockIntent::TerminalsLoaded(vec![info(" t1"), info("t2 ")]),
    );
    assert_eq!(s.terminals[0].badge, Some(TerminalBadge::Failed));
    assert_eq!(s.active_terminal.as_deref(), Some("t1"));
}

#[test]
fn terminal_activity_padded_id_badges_and_blank_id_is_silent() {
    let mut s = DockState::default();
    reduce(
        &mut s,
        DockIntent::TerminalsLoaded(vec![TerminalInfo {
            id: "t1".into(),
            alive: true,
            ..Default::default()
        }]),
    );
    let note = |id: &str| TerminalActivityNotification {
        terminal_id: id.into(),
        title: "zsh".into(),
        kind: TerminalActivityKind::CommandFinished,
        exit_code: Some(1),
        ..Default::default()
    };
    // Padded spelling still badges the tab it names.
    assert_eq!(
        reduce(&mut s, DockIntent::TerminalActivity(note(" t1 "))).len(),
        1
    );
    assert_eq!(s.terminals[0].badge, Some(TerminalBadge::Failed));
    // Focused under a padded spelling: no badge, no notify.
    s.terminals[0].badge = None;
    s.open = true;
    s.tab = DockTab::Terminal;
    assert_eq!(
        reduce(&mut s, DockIntent::TerminalActivity(note("t1 "))),
        Vec::<DockEffect>::new()
    );
    assert_eq!(s.terminals[0].badge, None);
    // A blank id names no terminal: never notify for it.
    s.open = false;
    assert_eq!(
        reduce(&mut s, DockIntent::TerminalActivity(note("  "))),
        Vec::<DockEffect>::new()
    );
    // An unlisted terminal has no tab to badge or open:
    // no toast for it either, and a listed one's notify
    // carries the canonical id, not the padded spelling.
    assert_eq!(
        reduce(&mut s, DockIntent::TerminalActivity(note("ghost"))),
        Vec::<DockEffect>::new()
    );
    assert_eq!(
        reduce(&mut s, DockIntent::TerminalActivity(note(" t1 "))),
        vec![DockEffect::NotifyTerminal {
            terminal_id: "t1".into(),
            badge: TerminalBadge::Failed
        }]
    );
}

#[test]
fn dock_padded_paths_fold_and_blank_targets_do_nothing() {
    let mut s = DockState::default();
    let mut st = status();
    st.files.push(GitFileStatus {
        path: " a.rs ".into(),
        unstaged: true,
        ..Default::default()
    });
    st.files.push(GitFileStatus {
        path: "  ".into(),
        unstaged: true,
        ..Default::default()
    });
    reduce(&mut s, DockIntent::GitStatusLoaded(Box::new(st)));
    // One change row per file, blank path dropped.
    let rows: Vec<&str> = s.change_rows().iter().map(|f| f.path.trim()).collect();
    assert_eq!(rows, ["a.rs", "b.rs"]);
    // Either spelling toggles the one canonical check, and
    // an explicit padded stage sends the canonical path.
    reduce(&mut s, DockIntent::ToggleChecked(" a.rs ".into()));
    assert_eq!(s.checked_paths(), ["a.rs".to_string()]);
    reduce(&mut s, DockIntent::ToggleChecked("a.rs".into()));
    assert_eq!(s.checked_paths().len(), 0);
    assert_eq!(
        reduce(&mut s, DockIntent::Stage(Some(" b.rs ".into()))),
        vec![DockEffect::Stage(vec!["b.rs".into()])]
    );
    // Editor tabs: padded copy focuses, blank opens/closes
    // nothing, padded save/close still land.
    let tab = |path: &str| EditorTab {
        path: path.into(),
        ..Default::default()
    };
    reduce(&mut s, DockIntent::EditorOpened(tab(" a.rs ")));
    reduce(&mut s, DockIntent::EditorOpened(tab("a.rs")));
    reduce(&mut s, DockIntent::EditorOpened(tab("  ")));
    assert_eq!(s.editor_tabs.len(), 1);
    assert_eq!(s.editor_tabs[0].path, "a.rs");
    assert_eq!(reduce(&mut s, DockIntent::OpenFile(" a.rs ".into())), []);
    assert_eq!(reduce(&mut s, DockIntent::OpenFile("  ".into())), []);
    assert_eq!(
        reduce(&mut s, DockIntent::OpenFile(" c.rs ".into())),
        vec![DockEffect::ReadFile("c.rs".into())]
    );
    reduce(
        &mut s,
        DockIntent::EditorSaved {
            path: " a.rs ".into(),
            version: "v2".into(),
        },
    );
    assert_eq!(s.editor_tabs[0].version.as_deref(), Some("v2"));
    reduce(&mut s, DockIntent::EditorClosed("  ".into()));
    assert_eq!(s.editor_tabs.len(), 1);
    reduce(&mut s, DockIntent::EditorClosed(" a.rs ".into()));
    assert_eq!(s.editor_tabs.len(), 0);
    // Blank preview target / error switch and render nothing.
    reduce(&mut s, DockIntent::PreviewOpened("  ".into()));
    assert!(s.preview_target.is_none() && !s.open);
    reduce(&mut s, DockIntent::Failed("  ".into()));
    assert!(s.error.is_none());
    // Diff comments canonicalize; blank path queues nothing.
    reduce(
        &mut s,
        DockIntent::QueueDiffComment(comment(" a.rs ", 3, " RIGHT ", " fix ")),
    );
    reduce(
        &mut s,
        DockIntent::QueueDiffComment(comment("  ", 3, "RIGHT", "fix")),
    );
    assert_eq!(s.diff_comments.len(), 1);
    assert_eq!(s.diff_comments[0].composer_text(), "a.rs:3 (RIGHT)\nfix");
    assert_eq!(
        comment("a.rs", 3, "  ", "fix").composer_text(),
        "a.rs:3\nfix"
    );
}

#[test]
fn dock_loaded_lists_dedupe_by_identity() {
    let mut s = DockState::default();
    let pr = |number: u64, updated: &str| PullRequest {
        number,
        updated_at: updated.into(),
        ..Default::default()
    };
    let mut zero_queued = pr(4, "2026-12-19T00:00:00Z");
    zero_queued.merge_queue = Some(PrMergeQueue {
        position: 0,
        state: "QUEUED".into(),
        ..Default::default()
    });
    reduce(
        &mut s,
        DockIntent::PullsLoaded(vec![
            pr(0, "2026-12-21T00:00:00Z"),
            pr(2, " 2026-12-20T00:00:00Z"),
            pr(2, "2026-12-21T00:00:00Z"),
            pr(3, "2026-12-19T00:00:00Z"),
            zero_queued,
        ]),
    );
    assert_eq!(s.pulls.len(), 3);
    assert_eq!(DockState::queue_label(&s.pulls[2]), None);
    reduce(&mut s, DockIntent::SetPullSort(PullSort::Updated));
    let order: Vec<u64> = s.pull_rows().iter().map(|p| p.number).collect();
    assert_eq!(order, [2, 3, 4], "padded stamp sorts by its instant");
    // Entries, stashes, servers, and history each list once.
    reduce(
        &mut s,
        DockIntent::EntriesLoaded {
            folder: " src ".into(),
            entries: vec![
                koko_protocol::dock::FileEntry {
                    name: " a.rs ".into(),
                    path: " src/a.rs ".into(),
                    ..Default::default()
                },
                koko_protocol::dock::FileEntry {
                    name: "a.rs".into(),
                    path: "src/a.rs".into(),
                    ..Default::default()
                },
                koko_protocol::dock::FileEntry::default(),
            ],
        },
    );
    assert_eq!(s.folder, "src");
    assert_eq!(s.entries.len(), 1);
    assert_eq!(s.entries[0].path, "src/a.rs");
    let stash = |index: u32| koko_protocol::dock::GitStash {
        index,
        ..Default::default()
    };
    reduce(
        &mut s,
        DockIntent::StashesLoaded(vec![stash(0), stash(0), stash(1)]),
    );
    assert_eq!(s.stashes.len(), 2);
    let server = |url: &str| koko_protocol::dock::PreviewServer {
        url: url.into(),
        ..Default::default()
    };
    reduce(
        &mut s,
        DockIntent::PreviewServersLoaded(vec![
            server(" http://localhost:3000 "),
            server("http://localhost:3000"),
            server("  "),
        ]),
    );
    assert_eq!(s.preview_servers.len(), 1);
    let entry = |id: i64| koko_protocol::dock::CommandHistoryEntry {
        id,
        ..Default::default()
    };
    reduce(
        &mut s,
        DockIntent::HistoryLoaded(vec![entry(1), entry(1), entry(0), entry(0)]),
    );
    assert_eq!(s.history.len(), 3, "id-less rows never collapse");
}

#[test]
fn pull_rows_readiness_orders_queue_position_then_number() {
    let queued = |n: u64, position: u32| PullRequest {
        number: n,
        merge_queue: Some(PrMergeQueue {
            position,
            ..Default::default()
        }),
        ..Default::default()
    };
    let clean = |n: u64| PullRequest {
        number: n,
        merge_state_status: Some("CLEAN".into()),
        ..Default::default()
    };
    // Queue position is the merge order: a later queue entry
    // must not list ahead of an earlier one just because the
    // daemon listed it first, and readiness ties break by
    // number so tied rows cannot flip between reads.
    for pulls in [
        vec![queued(9, 3), clean(8), queued(7, 1), clean(6)],
        vec![clean(6), queued(7, 1), clean(8), queued(9, 3)],
    ] {
        let mut s = DockState {
            pulls,
            ..DockState::default()
        };
        s.pull_sort = PullSort::Readiness;
        let order: Vec<u64> = s.pull_rows().iter().map(|p| p.number).collect();
        assert_eq!(order, vec![7, 9, 6, 8]);
    }
}
