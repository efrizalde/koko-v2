//! Shell surface unit tests, split from `shell_ui.rs` verbatim.

use super::attention::approval_toast_body;
use super::dock_values::format_tokens;
use super::*;

fn toast(kind: ToastKind, created_ms: f64, ttl_ms: Option<f64>) -> Toast {
    Toast {
        id: 1,
        kind,
        title: "Thread".to_string(),
        body: "Finished working".to_string(),
        thread_id: Some("t1".to_string()),
        action: ToastAction::OpenThread,
        created_ms,
        ttl_ms,
        os_post: false,
    }
}

#[test]
fn toast_expiry_keeps_sticky() {
    let mut toasts = vec![
        toast(ToastKind::Done, 0.0, Some(TOAST_TTL_MS)),
        toast(ToastKind::Approval, 0.0, None),
    ];
    toasts.retain(|toast| {
        toast
            .ttl_ms
            .is_none_or(|ttl| 6_001.0 - toast.created_ms < ttl)
    });
    assert_eq!(toasts.len(), 1);
    assert_eq!(toasts[0].kind, ToastKind::Approval);
}

#[test]
fn toast_kinds_gate_and_label() {
    assert!(ToastKind::Done.is_agent());
    assert!(!ToastKind::Archived.is_agent());
    assert!(ToastKind::Question.is_sticky());
    assert_eq!(
        toast(ToastKind::Done, 0.0, None).action_label(),
        "Open thread"
    );
    let undo = Toast {
        action: ToastAction::UndoArchive {
            thread_id: "t1".to_string(),
        },
        ..toast(ToastKind::Archived, 0.0, Some(ARCHIVE_TOAST_TTL_MS))
    };
    assert_eq!(undo.action_label(), "Undo");
}

#[test]
fn approval_bodies_are_verbatim() {
    let (kind, body) = approval_toast_body(
        &json!({ "approval": { "tool_name": "Bash", "summary": "Run rm -rf build" } }),
        "Claude Code",
        "Fix login",
    );
    assert_eq!(kind, ToastKind::Approval);
    assert_eq!(body, "Needs approval: Run rm -rf build");
    let (kind, body) = approval_toast_body(
        &json!({ "approval": { "tool_name": "AskUserQuestion", "questions": [{ "question": "Which file?" }] } }),
        "Claude Code",
        "Fix login",
    );
    assert_eq!(kind, ToastKind::Question);
    assert_eq!(body, "Claude Code is waiting for your answer: Which file?");
    let (_, body) = approval_toast_body(
        &json!({ "approval": { "tool_name": "koko_request_pick", "input": { "title": "the banner" } } }),
        "Codex",
        "Fix login",
    );
    assert_eq!(
        body,
        "Codex is waiting for your choice in \u{201c}the banner\u{201d}"
    );
}

#[test]
fn menu_flatten_and_find() {
    let model = bell_menu(&BellMenuInput {
        attention_filter: false,
        attention_count: 2,
    });
    let rows = menu_rows_flatten(&model);
    assert!(rows.iter().any(|row| row.test_id == "bell-toggle"));
    let item = menu_item_find(&model, "toggle").expect("toggle item");
    assert_eq!(item.action, MenuAction::ToggleAttentionFilter);
    let dismiss = menu_item_find(&model, "dismiss").expect("dismiss item");
    assert!(!dismiss.disabled);
}

#[test]
fn palette_rows_groups_and_archived_chip() {
    let projects = vec![ProjectSummary {
        id: "p1".to_string(),
        name: "Alpha".to_string(),
        path: "/alpha".to_string(),
        is_git: true,
        space_id: None,
    }];
    let full = PaletteContext {
        has_selected_thread: true,
        has_prev_thread: true,
        has_space: true,
    };
    let rows = palette_rows_build(&[], &projects, &[], &[], "", full);
    assert!(rows.iter().any(|row| row.id == "cmd:resume-session"));
    assert!(rows.iter().any(|row| row.id == "cmd:mark-unread"));
    assert!(rows.iter().any(|row| row.id == "cmd:go-back"));
    let rows = palette_rows_build(&[], &projects, &[], &[], "alp", PaletteContext::default());
    assert!(rows.iter().any(|row| row.id == "project:p1"));
    assert!(!rows.iter().any(|row| row.id == "cmd:mark-unread"));
}

#[test]
fn palette_project_rows_carry_pack_folder_glyph() {
    let projects = vec![ProjectSummary {
        id: "p1".to_string(),
        name: "Alpha".to_string(),
        path: "/alpha".to_string(),
        is_git: true,
        space_id: None,
    }];
    let rows = palette_rows_build(&[], &projects, &[], &[], "alp", PaletteContext::default());
    let project = rows.iter().find(|row| row.id == "project:p1").unwrap();
    assert_eq!(
        palette_row_icon("anime", project),
        koko_core::icons::icon_data_url("anime", koko_core::icons::IconKind::Folder)
    );
    assert_ne!(
        palette_row_icon("anime", project),
        palette_row_icon("kawaii", project)
    );
    // Commands depict no file: symbol role unchanged.
    let rows = palette_rows_build(&[], &projects, &[], &[], "", PaletteContext::default());
    let command = rows.iter().find(|row| row.id.starts_with("cmd:")).unwrap();
    assert_eq!(palette_row_icon("anime", command), command.icon);
    assert!(command.icon.starts_with("symbol:"));
}

#[test]
fn archived_date_filter_windows() {
    let rows = vec![
        ArchivedRow {
            id: "a".to_string(),
            title: "Old".to_string(),
            detail: String::new(),
            project_name: String::new(),
            updated_at: "2026-11-01T00:00:00Z".to_string(),
        },
        ArchivedRow {
            id: "b".to_string(),
            title: "New".to_string(),
            detail: String::new(),
            project_name: String::new(),
            updated_at: "2026-12-09T00:00:00Z".to_string(),
        },
    ];
    let now = days_from_civil(2026, 12, 10);
    let kept = archived_date_filter(rows.clone(), "7", now);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].id, "b");
    assert_eq!(archived_date_filter(rows, "all", now).len(), 2);
}

#[test]
fn dock_tabs_focus_and_preview_replaces() {
    let mut tabs: Vec<DockTab> = Vec::new();
    let key = dock_tab_open(
        &mut tabs,
        DockTab::new(
            TabKind::File,
            "a.rs".to_string(),
            "t".to_string(),
            "a.rs".to_string(),
        ),
    );
    assert_eq!(key, "file:a.rs");
    dock_tab_open(
        &mut tabs,
        DockTab::new(
            TabKind::File,
            "a.rs".to_string(),
            "t".to_string(),
            "a.rs".to_string(),
        ),
    );
    assert_eq!(tabs.len(), 1);
    dock_tab_open(
        &mut tabs,
        DockTab::new(
            TabKind::Preview,
            "one".to_string(),
            "t".to_string(),
            "1".to_string(),
        ),
    );
    dock_tab_open(
        &mut tabs,
        DockTab::new(
            TabKind::Preview,
            "two".to_string(),
            "t".to_string(),
            "2".to_string(),
        ),
    );
    assert_eq!(
        tabs.iter()
            .filter(|tab| tab.kind == TabKind::Preview)
            .count(),
        1
    );
    assert!(
        !DockTab::new(
            TabKind::Chat,
            "Chat".to_string(),
            "t".to_string(),
            "t".to_string()
        )
        .closable()
    );
}

#[test]
fn terminal_append_splits_lines() {
    let mut lines: Vec<String> = Vec::new();
    let mut partial = String::new();
    terminal_append(&mut lines, &mut partial, "one\ntwo\r\nthr");
    assert_eq!(lines, vec!["one".to_string(), "two".to_string()]);
    assert_eq!(partial, "thr");
    terminal_append(&mut lines, &mut partial, "ee\n");
    assert_eq!(lines[2], "three");
    assert!(partial.is_empty());
}

#[test]
fn find_jump_key_prefers_block_id() {
    let hit = koko_protocol::surfaces::ThreadFindHit {
        seq: 42,
        part: "output".to_string(),
        item_id: "call-9".to_string(),
        offset: 3,
    };
    assert_eq!(find_jump_key(&hit, &[]), "tool:call-9");
    let hit = koko_protocol::surfaces::ThreadFindHit {
        part: "message".to_string(),
        item_id: "m-1".to_string(),
        ..hit
    };
    assert_eq!(find_jump_key(&hit, &[]), "user:m-1");
}

#[test]
fn find_jump_row_key_picks_the_row_holding_the_offset() {
    let mk = |key: &str, kind: &'static str, text: &str| koko_core::transcript::TranscriptRow {
        kind,
        key: key.to_string(),
        text: text.to_string(),
        detail: String::new(),
        meta: String::new(),
        toggle: String::new(),
        expanded: false,
        live: false,
        error: false,
        icon: "",
        extra: String::new(),
        tone: "",
        indent: false,
        action_id: String::new(),
        action_params: String::new(),
        secondary_id: String::new(),
        detail_text: String::new(),
        hover_only: false,
        can_copy: false,
        can_save: false,
        clamped: false,
        depth: 0,
    };
    let rows = vec![
        mk("answer:b1:p0s0", "prose", "hello "),
        mk("answer:b1:p0s1", "prose", "world"),
        mk("user:b2", "user", "other"),
    ];
    let blocks = vec![
        Block::Assistant {
            id: "b1".to_string(),
            segment: 0,
            turn_id: "t1".to_string(),
            seq: 10,
            at: String::new(),
            text: "hello world".to_string(),
            thinking: None,
            thinking_complete: true,
            complete: true,
        },
        Block::User {
            id: "b2".to_string(),
            turn_id: "t2".to_string(),
            seq: 20,
            at: String::new(),
            message: koko_protocol::transcript::UserMessage::default(),
        },
    ];
    let hit = |seq: i64, offset: u32| koko_protocol::surfaces::ThreadFindHit {
        seq,
        part: "message".to_string(),
        item_id: "b1".to_string(),
        offset,
    };
    assert_eq!(
        find_jump_row_key(&rows, &hit(10, 2), &blocks),
        "answer:b1:p0s0"
    );
    assert_eq!(
        find_jump_row_key(&rows, &hit(10, 8), &blocks),
        "answer:b1:p0s1"
    );
    assert_eq!(
        find_jump_row_key(&rows, &hit(10, 99), &blocks),
        "answer:b1:p0s0"
    );
    assert_eq!(find_jump_row_key(&rows, &hit(20, 0), &blocks), "user:b2");
    assert_eq!(find_jump_row_key(&rows, &hit(99, 0), &blocks), "user:b1");
}

#[test]
fn seeded_turn_rows_sum_to_reference_pitch() {
    // Reference rich-bottom turn pitch is 135px: one-line bubble
    // (51) + two-line prose at 23px pitch (50) + turn footer
    // (34). The hover footer overlays the bubble gap and adds
    // no row, so nothing else enters the sum.
    let mk = |kind: &'static str, text: &str| koko_core::transcript::TranscriptRow {
        kind,
        key: String::new(),
        text: text.to_string(),
        detail: String::new(),
        meta: String::new(),
        toggle: String::new(),
        expanded: false,
        live: false,
        error: false,
        icon: "",
        extra: String::new(),
        tone: "",
        indent: false,
        action_id: String::new(),
        action_params: String::new(),
        secondary_id: String::new(),
        detail_text: String::new(),
        hover_only: false,
        can_copy: false,
        can_save: false,
        clamped: false,
        depth: 0,
    };
    let prose = "x".repeat(150);
    let pitch = find_row_height(&mk("user", "How long does the backfill take?"))
        + find_row_height(&mk("prose", &prose))
        + find_row_height(&mk("footer", ""));
    assert_eq!(pitch, 135.0);
}

#[test]
fn sessions_finish_merges_and_filters() {
    let mut partial: HashMap<String, Vec<SavedSession>> = HashMap::new();
    partial.insert(
        "codex".to_string(),
        vec![SavedSession {
            provider: "codex".to_string(),
            id: "s1".to_string(),
            title: "Fix login".to_string(),
            cwd: "/alpha".to_string(),
            updated_at: "2026-12-09T00:00:00Z".to_string(),
            model: None,
            thread_id: None,
        }],
    );
    partial.insert(
        "claude-code".to_string(),
        vec![
            SavedSession {
                provider: "claude-code".to_string(),
                id: "s1".to_string(),
                title: "Fix login".to_string(),
                cwd: "/alpha".to_string(),
                updated_at: "2026-12-09T00:00:00Z".to_string(),
                model: None,
                thread_id: None,
            },
            SavedSession {
                provider: "claude-code".to_string(),
                id: "s2".to_string(),
                title: "Elsewhere".to_string(),
                cwd: "/other".to_string(),
                updated_at: "2026-12-10T00:00:00Z".to_string(),
                model: None,
                thread_id: None,
            },
        ],
    );
    let merged = sessions_finish_fetch(&partial, &["/alpha".to_string()], "login");
    assert_eq!(merged.len(), 2);
    let mut ui = SessionsUi {
        all: merged,
        ..SessionsUi::default()
    };
    ui.page_to(0);
    assert_eq!(ui.dialog.rows.len(), 2);
    assert!(ui.dialog.next_cursor.is_none());
}

#[test]
fn worktree_remove_gating() {
    let inspection = WorktreeInspection {
        exists: true,
        clean: false,
        merged: true,
        ..WorktreeInspection::default()
    };
    assert!(inspection.unsafe_to_remove());
    assert!(!worktree_remove_enabled(
        Some(&inspection),
        RemovalForce::Guarded,
        WorktreeBusy::Idle
    ));
    assert!(worktree_remove_enabled(
        Some(&inspection),
        RemovalForce::Force,
        WorktreeBusy::Idle
    ));
    let blocked = WorktreeInspection {
        blockers: vec!["in use".to_string()],
        ..inspection
    };
    assert!(!worktree_remove_enabled(
        Some(&blocked),
        RemovalForce::Force,
        WorktreeBusy::Idle
    ));
    assert!(!worktree_remove_enabled(
        None,
        RemovalForce::Force,
        WorktreeBusy::Idle
    ));
}

#[test]
fn usage_totals_and_limits_rows() {
    let buckets = vec![
        UsageBucket {
            key: "claude-code".to_string(),
            turns: 2,
            input_tokens: 100,
            output_tokens: 50,
            cache_tokens: 10,
            cost_usd: 1.5,
        },
        UsageBucket {
            key: "codex".to_string(),
            turns: 1,
            input_tokens: 20,
            output_tokens: 5,
            cache_tokens: 0,
            cost_usd: 0.25,
        },
    ];
    assert_eq!(usage_totals(&buckets), (3, 120, 55, 10, 1.75));
    let rows = limits_rows(&json!({ "claude": { "weekly": "42%" }, "plan": "Pro" }));
    assert!(rows.iter().any(|(label, _)| label == "plan"));
    assert_eq!(format_tokens(1500), "1.5k");
}

#[test]
fn machines_decode_tolerantly() {
    let machines = machines_from_json(
        &json!({ "machines": [
            { "id": "m1", "name": "Mac", "local": true, "status": "online" },
            { "id": "m2", "name": "Box", "status": "offline" },
        ] }),
        "This computer",
    );
    assert_eq!(machines.len(), 2);
    assert_eq!(machines[1].status_detail, "Offline");
    assert!(machines_from_json(&json!({}), "x").is_empty());
}

#[test]
fn changes_captions_and_empty_texts() {
    let checkpoints = vec![
        Checkpoint {
            turn_id: "t1".to_string(),
            ..Checkpoint::default()
        },
        Checkpoint {
            turn_id: "t2".to_string(),
            ..Checkpoint::default()
        },
    ];
    let commits = vec![GitLogEntry {
        hash: "0123456789abcdef".to_string(),
        subject: "Fix the thing".to_string(),
        ..GitLogEntry::default()
    }];
    assert_eq!(
        changes_caption(ChangesScope::Thread, &[], "", "", &[], ""),
        "Thread changes \u{2014} everything since this thread started"
    );
    assert_eq!(
        changes_caption(ChangesScope::Turn, &checkpoints, "t2", "", &[], ""),
        "Turn 2 \u{2014} only what that turn changed"
    );
    assert_eq!(
        changes_caption(ChangesScope::Turn, &checkpoints, "missing", "", &[], ""),
        "One turn \u{2014} only what that turn changed"
    );
    assert_eq!(
        changes_caption(ChangesScope::Uncommitted, &[], "", "", &[], ""),
        "Uncommitted \u{2014} working tree against HEAD, untracked files included"
    );
    assert_eq!(
        changes_caption(ChangesScope::Branch, &[], "", "main", &[], ""),
        "Branch against main \u{2014} merge-base to working tree"
    );
    assert_eq!(
        changes_caption(ChangesScope::Branch, &[], "", "", &[], ""),
        "Branch against the base branch \u{2014} merge-base to working tree"
    );
    assert_eq!(
        changes_caption(
            ChangesScope::Commit,
            &[],
            "",
            "",
            &commits,
            "0123456789abcdef"
        ),
        "0123456 Fix the thing \u{2014} that commit against its parent"
    );
    assert_eq!(
        changes_caption(ChangesScope::Commit, &[], "", "", &[], ""),
        "One commit against its parent"
    );
    assert_eq!(
        changes_empty_text(ChangesScope::Thread, "ignored"),
        "No changes yet. Files the agent edits in this thread show up here with their diff."
    );
    assert_eq!(
        changes_empty_text(ChangesScope::Uncommitted, "Uncommitted \u{2014} x"),
        "No changes in this source. Uncommitted \u{2014} x."
    );
}

#[test]
fn changes_sources_and_params() {
    assert_eq!(
        ChangesScope::Thread.source("", ""),
        Some(DiffSource::Thread)
    );
    assert_eq!(ChangesScope::Turn.source("", ""), None);
    assert_eq!(
        ChangesScope::Turn.source("t9", ""),
        Some(DiffSource::Turn {
            turn_id: "t9".to_string()
        })
    );
    assert_eq!(ChangesScope::Commit.source("", ""), None);
    let params = changes_diff_params(
        "thread-1",
        DiffSource::Commit {
            commit: "abc123".to_string(),
        },
        PatchInclusion::Include,
        Some("src/lib.rs"),
    );
    assert_eq!(
        params,
        json!({
            "thread_id": "thread-1",
            "source": {"kind": "commit", "commit": "abc123"},
            "include_patch": true,
            "path": "src/lib.rs",
        })
    );
    let list_params = changes_diff_params(
        "thread-1",
        DiffSource::Uncommitted,
        PatchInclusion::Omit,
        None,
    );
    assert_eq!(list_params["source"], json!({"kind": "uncommitted"}));
    assert!(list_params.get("path").is_none());
    assert!(list_params.get("turn_id").is_none());
}

#[test]
fn commit_message_and_branch_detail_parse_tolerantly() {
    assert_eq!(
        commit_message_from_json(&json!({"message": "Ship it"})),
        "Ship it"
    );
    assert_eq!(
        commit_message_from_json(&json!({"commit": {"message": "Nested"}})),
        "Nested"
    );
    assert_eq!(
        commit_message_from_json(&json!({"notice": "Committed \u{b7} From notice"})),
        "From notice"
    );
    assert_eq!(commit_message_from_json(&json!({})), "");
    let status = GitStatus {
        ahead: 2,
        behind: 1,
        ..GitStatus::default()
    };
    assert_eq!(changes_branch_detail(&status), "\u{2191}2 \u{2193}1");
    assert_eq!(changes_branch_detail(&GitStatus::default()), "");
    assert_eq!(
        pr_number_from_json(&json!({"pull_request": {"number": 42}})),
        Some(42)
    );
}

#[test]
fn relative_labels() {
    let now = days_from_civil(2026, 12, 10) * 86_400_000;
    assert_eq!(relative_time_label("2026-12-10T01:00:00Z", now, 0), "Today");
    assert_eq!(
        relative_time_label("2026-12-09T01:00:00Z", now, 0),
        "Yesterday"
    );
    assert_eq!(
        relative_time_label("2026-12-01T01:00:00Z", now, 0),
        "1 week ago"
    );
}

#[test]
fn rfc3339_days_rejects_impossible_dates() {
    assert_eq!(
        rfc3339_days("2026-12-10T01:00:00Z"),
        Some(days_from_civil(2026, 12, 10))
    );
    // Leap day only in leap years (incl. the century rules).
    assert!(rfc3339_days("2024-02-29").is_some());
    assert!(rfc3339_days("2000-02-29").is_some());
    assert_eq!(rfc3339_days("2026-02-29"), None);
    assert_eq!(rfc3339_days("1900-02-29"), None);
    // Out-of-range fields must not roll into a neighbouring
    // month: archived-date filtering treats a future day count
    // as inside every window.
    for stamp in [
        "2026-13-01",
        "2026-00-10",
        "2026-12-00",
        "2026-12-32",
        "2026-04-31",
        "2026-02-30",
        // Signs are not digits, however `parse` feels about them.
        "+026-12-10",
        "2026-+1-10",
        "2026-12-+1",
        "2026/12/10",
        "2026-12",
        "",
        "not-a-date",
    ] {
        assert_eq!(rfc3339_days(stamp), None, "{stamp}");
    }
}

#[test]
fn relative_time_label_boundaries_and_offset() {
    let now = days_from_civil(2026, 12, 10) * 86_400_000;
    for (stamp, label) in [
        ("2026-12-11", "Today"), // future stamps read as today
        ("2026-12-08", "2 days ago"),
        ("2026-12-04", "6 days ago"),
        ("2026-12-03", "1 week ago"),
        ("2026-11-27", "1 week ago"),
        ("2026-11-26", "2 weeks ago"),
        ("2026-11-11", "4 weeks ago"),
        ("2026-11-10", "1 month ago"),
        ("2026-10-12", "1 month ago"),
        ("2026-10-11", "2 months ago"),
        ("2025-12-10", "12 months ago"),
        ("2026-13-40", ""), // impossible date: no label
        ("garbage", ""),
    ] {
        assert_eq!(relative_time_label(stamp, now, 0), label, "{stamp}");
    }
    // The UTC offset decides which local day "now" is on.
    let early = now + 30 * 60_000; // 00:30 UTC on the 10th
    assert_eq!(
        relative_time_label("2026-12-09", early, -60),
        "Today",
        "still the 9th locally"
    );
    let late = now - 30 * 60_000; // 23:30 UTC on the 9th
    assert_eq!(
        relative_time_label("2026-12-09", late, 60),
        "Yesterday",
        "already the 10th locally"
    );
}

#[test]
fn sessions_scope_covers_filter_combinations() {
    let mut ui = SessionsUi::default();
    assert_eq!(ui.scope(), SessionScope::AllAgents);
    ui.agent = Some("codex".to_string());
    assert_eq!(ui.scope(), SessionScope::Provider("codex".to_string()));
    ui.project = Some("p1".to_string());
    assert_eq!(
        ui.scope(),
        SessionScope::ProviderInProject {
            provider: "codex".to_string(),
            project_id: "p1".to_string(),
        }
    );
    ui.agent = None;
    assert_eq!(
        ui.scope(),
        SessionScope::Project {
            project_id: "p1".to_string()
        }
    );
}

#[test]
fn sessions_page_to_slices_and_clamps_offset() {
    let session = |i: usize| SavedSession {
        provider: "codex".to_string(),
        id: format!("s{i}"),
        title: format!("Session {i}"),
        cwd: "/alpha".to_string(),
        updated_at: "2026-12-09T00:00:00Z".to_string(),
        model: None,
        thread_id: None,
    };
    let total = SESSIONS_PAGE_SIZE * 2 + 1;
    let mut ui = SessionsUi {
        all: (0..total).map(session).collect(),
        ..SessionsUi::default()
    };
    ui.page_to(0);
    assert_eq!(ui.dialog.rows.len(), SESSIONS_PAGE_SIZE);
    assert_eq!(ui.dialog.rows[0].id, "s0");
    assert_eq!(
        ui.dialog.next_cursor.as_deref(),
        Some(SESSIONS_PAGE_SIZE.to_string().as_str())
    );
    ui.page_to(SESSIONS_PAGE_SIZE * 2);
    assert_eq!(ui.dialog.rows.len(), 1);
    assert_eq!(ui.dialog.rows[0].id, format!("s{}", total - 1));
    assert!(ui.dialog.next_cursor.is_none());
    // An offset past the end clamps to an empty last page
    // instead of panicking or wrapping to the first page.
    ui.page_to(total + 500);
    assert_eq!(ui.page_offset, total);
    assert!(ui.dialog.rows.is_empty());
    assert!(ui.dialog.next_cursor.is_none());
    // Exactly one full page has no next cursor.
    ui.all.truncate(SESSIONS_PAGE_SIZE);
    ui.page_to(0);
    assert_eq!(ui.dialog.rows.len(), SESSIONS_PAGE_SIZE);
    assert!(ui.dialog.next_cursor.is_none());
}

#[test]
fn thread_title_and_project_name_fallbacks() {
    let thread = |title: &str| -> ThreadSummary {
        serde_json::from_value(json!({ "id": "t1", "title": title })).expect("thread")
    };
    assert_eq!(thread_title(&thread("  Fix login  ")), "Fix login");
    assert_eq!(thread_title(&thread("")), "Thread");
    assert_eq!(thread_title(&thread("   ")), "Thread");

    let projects: Vec<ProjectSummary> = serde_json::from_value(json!([
        { "id": "p1", "name": "Alpha" },
        { "id": "p2", "name": "Beta" },
    ]))
    .expect("projects");
    assert_eq!(project_name_of(&projects, "p2"), "Beta");
    assert_eq!(project_name_of(&projects, "missing"), "");
    assert_eq!(project_name_of(&[], "p1"), "");
    // Free chats name themselves even with no project row.
    assert_eq!(
        project_name_of(&projects, "00000000-0000-0000-0000-000000000001"),
        "Free chat"
    );
}

fn archived_row(id: &str) -> ArchivedRow {
    ArchivedRow {
        id: id.to_string(),
        title: id.to_string(),
        detail: String::new(),
        project_name: String::new(),
        updated_at: String::new(),
    }
}

#[test]
fn archived_result_line_counts_and_loading_states() {
    let mut ui = ArchivedUi {
        date_range: "all".to_string(),
        ..ArchivedUi::default()
    };
    assert_eq!(ui.result_line(), "0 results");
    ui.loading = true;
    assert_eq!(ui.result_line(), "Searching…");
    ui.rows = vec![archived_row("a")];
    assert_eq!(ui.result_line(), "1 result · Searching…");
    ui.loading = false;
    ui.has_more = true;
    assert_eq!(ui.result_line(), "1 result · more available");
    ui.rows.push(archived_row("b"));
    assert_eq!(ui.result_line(), "2 results · more available");
    ui.has_more = false;
    assert_eq!(ui.result_line(), "2 results");
}

#[test]
fn archived_empty_title_distinguishes_filters_from_empty() {
    let mut ui = ArchivedUi {
        date_range: "all".to_string(),
        ..ArchivedUi::default()
    };
    assert_eq!(ui.empty_title(), Some("No archived threads"));
    // Whitespace-only search is still no filter.
    ui.query = "  ".to_string();
    assert_eq!(ui.empty_title(), Some("No archived threads"));
    for filtered in [
        ArchivedUi {
            query: "parser".to_string(),
            ..ui.clone()
        },
        ArchivedUi {
            date_range: "7".to_string(),
            ..ui.clone()
        },
        ArchivedUi {
            has_changes: true,
            ..ui.clone()
        },
    ] {
        assert_eq!(
            filtered.empty_title(),
            Some("No archived threads match these filters")
        );
    }
    // Loading or holding rows: no empty title at all.
    ui.loading = true;
    assert_eq!(ui.empty_title(), None);
    ui.loading = false;
    ui.rows = vec![archived_row("a")];
    assert_eq!(ui.empty_title(), None);
}

#[test]
fn menu_anchor_and_confirm_copy_name_each_variant() {
    assert_eq!(
        OpenMenu::Thread {
            thread_id: "t1".to_string()
        }
        .anchor_id(),
        "thread-t1"
    );
    assert_eq!(
        OpenMenu::Titlebar {
            thread_id: "t1".to_string()
        }
        .anchor_id(),
        "titlebar-t1"
    );
    assert_eq!(
        OpenMenu::Project {
            project_id: "p1".to_string()
        }
        .anchor_id(),
        "project-p1"
    );
    assert_eq!(
        OpenMenu::Child {
            child_id: "c1".to_string()
        }
        .anchor_id(),
        "child-c1"
    );
    assert_eq!(OpenMenu::Bell.anchor_id(), "sidebar-bell");
    assert_eq!(OpenMenu::Machine.anchor_id(), "machine-row");
    assert_eq!(OpenMenu::App.anchor_id(), "app-menu-button");
    assert_eq!(
        OpenMenu::Handoff {
            thread_id: "t1".to_string()
        }
        .anchor_id(),
        "handoff-t1"
    );

    let confirms = [
        (
            Confirm::RemoveChildWorktree {
                child_id: "c1".to_string(),
                title: "Parser fix".to_string(),
            },
            "Remove this worktree?",
            "Remove worktree",
            "dock-remove-worktree",
        ),
        (
            Confirm::ResetCoordinator {
                project_id: "p1".to_string(),
            },
            "Reset Coordinator settings?",
            "Reset settings",
            "coordinator-reset-confirm",
        ),
        (
            Confirm::RedoSetup {
                project_id: "p1".to_string(),
            },
            "Redo Coordinator setup?",
            "Redo setup",
            "coordinator-redo-confirm",
        ),
        (
            Confirm::MergePr {
                project_id: "p1".to_string(),
                number: 12,
            },
            "Merge pull request?",
            "Merge",
            "pr-merge-confirm",
        ),
    ];
    for (confirm, title, label, test_id) in &confirms {
        assert_eq!(confirm.title(), *title);
        assert_eq!(confirm.confirm_label(), *label);
        assert_eq!(confirm.test_id(), *test_id);
        assert!(!confirm.detail().is_empty());
    }
    assert!(
        confirms[0].0.detail().contains("Parser fix"),
        "worktree detail names the child"
    );
    assert!(confirms[3].0.detail().contains("#12"));
}

#[test]
fn json_opt_str_and_hash7_edge_cases() {
    let value = json!({"name": "alpha", "blank": "", "count": 3, "none": null});
    assert_eq!(json_opt_str(&value, "name").as_deref(), Some("alpha"));
    // Blank, wrong-typed, null, and missing all read as absent.
    assert_eq!(json_opt_str(&value, "blank"), None);
    assert_eq!(json_opt_str(&value, "count"), None);
    assert_eq!(json_opt_str(&value, "none"), None);
    assert_eq!(json_opt_str(&value, "missing"), None);

    assert_eq!(hash7("abcdef1234567890"), "abcdef1");
    assert_eq!(hash7("abc"), "abc");
    assert_eq!(hash7(""), "");
    // Char-safe: a multibyte hash truncates on char boundaries.
    assert_eq!(hash7("éééééééé"), "ééééééé");
}

#[test]
fn numeric_casts_saturate_on_malformed_contract_numbers() {
    // Contract numbers arrive as f64: NaN, infinities, and
    // negatives must clamp, never wrap or panic.
    assert_eq!(f64_i64(f64::NAN), 0);
    assert_eq!(f64_i64(f64::NEG_INFINITY), i64::MIN);
    assert_eq!(f64_i64(-3.9), -3);
    assert_eq!(usize_f64(0), 0.0);
    assert_eq!(u64_f64(42), 42.0);
    assert_eq!(usize_i64(7), 7);
}

fn palette_thread(id: &str, title: &str, updated_at: &str) -> ThreadSummary {
    serde_json::from_value(json!({
        "id": id,
        "title": title,
        "project_id": "p1",
        "updated_at": updated_at,
    }))
    .expect("thread")
}

#[test]
fn palette_recent_threads_sort_cap_and_skip_children() {
    let mut threads: Vec<ThreadSummary> = (0..45)
        .map(|i| {
            palette_thread(
                &format!("t{i:02}"),
                &format!("Thread {i}"),
                &format!("2026-12-{:02}T00:00:00Z", (i % 28) + 1),
            )
        })
        .collect();
    // Same timestamp ties break by id; children and archived
    // threads never take a recent slot.
    let mut child = palette_thread("child", "Child", "2027-01-01T00:00:00Z");
    child.delegation = Some(json!({}));
    threads.push(child);
    let mut archived = palette_thread("arch", "Archived", "2027-01-01T00:00:00Z");
    archived.status = ThreadStatus::Archived;
    threads.push(archived);

    let rows = palette_rows_build(&threads, &[], &[], &[], "  ", PaletteContext::default());
    let thread_rows: Vec<&PaletteRow> = rows.iter().filter(|row| row.group == "Threads").collect();
    assert_eq!(thread_rows.len(), 40, "recent list caps at 40");
    assert!(!thread_rows.iter().any(|row| row.id == "thread:child"));
    assert!(!thread_rows.iter().any(|row| row.id == "thread:arch"));
    // Newest day first (28th), lowest id among that day first.
    assert_eq!(thread_rows[0].id, "thread:t27");
}

#[test]
fn palette_search_dedupes_hits_caps_and_matches_unicode() {
    let hit = |id: &str, title: &str, archived: bool| {
        let mut thread = palette_thread(id, title, "2026-12-10T00:00:00Z");
        if archived {
            thread.status = ThreadStatus::Archived;
        }
        koko_protocol::model::ThreadSearchHit {
            thread,
            snippet: None,
            matched_at: None,
        }
    };
    let mut hits: Vec<_> = (0..45)
        .map(|i| hit(&format!("h{i:02}"), "Caf\u{e9} fix", i == 0))
        .collect();
    // A duplicate hit for an already-listed thread is dropped,
    // and does not consume one of the 40 slots past the cap
    // check order: take(40) runs before dedupe, so 39 unique
    // rows survive a duplicate inside the first 40.
    hits.insert(1, hit("h00", "Caf\u{e9} fix", true));

    let rows = palette_rows_build(&[], &[], &hits, &[], "CAF\u{c9}", PaletteContext::default());
    let thread_rows: Vec<&PaletteRow> = rows.iter().filter(|row| row.group == "Threads").collect();
    assert_eq!(thread_rows.len(), 39);
    assert_eq!(thread_rows[0].id, "thread:h00");
    assert!(thread_rows[0].archived, "archived chip on search hit");
    assert_eq!(
        thread_rows
            .iter()
            .filter(|row| row.id == "thread:h00")
            .count(),
        1
    );
    // No snippet: detail falls back to the project name (empty
    // here, the project list is empty).
    assert_eq!(thread_rows[0].detail, "");
}

#[test]
fn sessions_finish_fetch_ignores_unknown_providers() {
    let session = |provider: &str, id: &str, updated_at: &str| SavedSession {
        provider: provider.to_string(),
        id: id.to_string(),
        title: format!("Session {id}"),
        cwd: "/alpha".to_string(),
        updated_at: updated_at.to_string(),
        model: None,
        thread_id: None,
    };
    let mut partial: HashMap<String, Vec<SavedSession>> = HashMap::new();
    partial.insert(
        "codex".to_string(),
        vec![
            session("codex", "s1", "2026-12-09T00:00:00Z"),
            session("codex", "s1", "2026-12-09T00:00:00Z"),
        ],
    );
    partial.insert(
        "claude-code".to_string(),
        vec![session("claude-code", "s2", "2026-12-10T00:00:00Z")],
    );
    // A provider kind outside the known list (stale partial
    // from a removed harness) never reaches the dialog.
    partial.insert(
        "removed-harness".to_string(),
        vec![session("removed-harness", "s3", "2026-12-11T00:00:00Z")],
    );

    let rows = sessions_finish_fetch(&partial, &[], "");
    let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, ["s2", "s1"], "newest first, deduped, unknown dropped");

    // Query and visible-project filters still apply on top.
    assert!(sessions_finish_fetch(&partial, &["/beta".to_string()], "").is_empty());
    assert_eq!(sessions_finish_fetch(&partial, &[], "s1").len(), 1);
    assert!(sessions_finish_fetch(&HashMap::new(), &[], "").is_empty());
}

#[test]
fn rail_new_space_opens_name_entry() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.shell_answer(&mut store, "newSpaceOpen", &[]);
    let entry = koko.shell.new_space.as_ref().expect("entry opens");
    assert_eq!(entry.project_id, "", "rail create moves no project");
    assert_eq!(entry.name, "");
    assert!(!entry.sending);
    assert_eq!(entry.rename_space_id, None);
    koko.shell_answer(&mut store, "newSpaceCancel", &[]);
    assert!(koko.shell.new_space.is_none());
}
