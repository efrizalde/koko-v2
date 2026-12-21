use std::collections::HashSet;

use super::*;
use koko_protocol::model::{ProjectSummary, ProviderInstance, ThreadActivitySummary, ThreadStatus};

fn project(id: &str, name: &str) -> ProjectSummary {
    ProjectSummary {
        id: id.to_string(),
        name: name.to_string(),
        path: format!("/tmp/{id}"),
        is_git: true,
        space_id: None,
    }
}

fn thread(id: &str, project: &str, title: &str, updated: &str) -> ThreadSummary {
    ThreadSummary {
        id: id.to_string(),
        project_id: project.to_string(),
        title: title.to_string(),
        provider: ProviderInstance {
            kind: "claude-code".to_string(),
            instance: "default".to_string(),
        },
        model: None,
        effort: None,
        status: ThreadStatus::Idle,
        pinned: false,
        created_at: updated.to_string(),
        updated_at: updated.to_string(),
        last_seq: 0,
        parent_thread_id: None,
        coordinator_project_id: None,
        subagent: None,
        delegation: None,
        older_at: None,
        keep_out_of_older: false,
        latest_reply_preview: None,
        permission_mode: koko_protocol::composer::PermissionMode::Supervised,
        cwd: String::new(),
        worktree: None,
        provider_session_id: None,
    }
}

#[allow(clippy::too_many_arguments, reason = "mirrors wire params")]
fn input<'a>(
    projects: &'a [ProjectSummary],
    threads: &'a [ThreadSummary],
    activity: &'a HashMap<String, ThreadActivitySummary>,
    collapsed: &'a HashSet<String>,
    show_all: &'a HashSet<String>,
    older_open: &'a HashSet<String>,
    filter: &'a SidebarFilter,
    unread: &'a HashSet<String>,
    archived: &'a HashMap<String, u32>,
    omitted: &'a HashMap<String, u32>,
) -> SidebarInput<'a> {
    SidebarInput {
        projects,
        threads,
        activity,
        selected_id: None,
        draft_project_id: None,
        collapsed,
        show_all,
        older_open,
        project_order: &[],
        filter,
        search: "",
        unread,
        archived_counts: archived,
        omitted,
        space_name: None,
        signals: SidebarSignals::default(),
        org: &EMPTY_ORG,
        now_ms: 0,
    }
}

fn child_thread(id: &str, parent: &str, status: &str, completed: Option<&str>) -> ThreadSummary {
    let mut t = thread(id, "p1", "Helper", "2026-12-09T00:00:00Z");
    t.parent_thread_id = Some(parent.to_string());
    t.subagent = Some(serde_json::json!({
        "status": status,
        "started_at": "2026-12-09T00:00:00Z",
        "completed_at": completed,
        "capabilities": {"stop": true},
    }));
    t
}

static EMPTY_ORG: std::sync::LazyLock<HashMap<String, ThreadOrg>> =
    std::sync::LazyLock::new(HashMap::new);

fn kinds(rows: &[SidebarRow]) -> Vec<&'static str> {
    rows.iter()
        .map(|r| match r {
            SidebarRow::Label { .. } => "label",
            SidebarRow::Message { .. } => "message",
            SidebarRow::Project { .. } => "project",
            SidebarRow::Thread { .. } => "thread",
            SidebarRow::Child { .. } => "child",
            SidebarRow::More { .. } => "more",
            SidebarRow::Older { .. } => "older",
            SidebarRow::Archived { .. } => "archived",
            SidebarRow::NoThreads { .. } => "no-threads",
            SidebarRow::CreateCoordinator { .. } => "coordinator",
            SidebarRow::Recents { .. } => "recents",
        })
        .collect()
}

#[test]
fn groups_projects_recents_and_caps_rows() {
    let projects = vec![project("p1", "Alpha"), project("p2", "Beta")];
    let mut threads: Vec<ThreadSummary> = (0..10)
        .map(|i| {
            thread(
                &format!("t{i}"),
                "p1",
                &format!("Thread {i}"),
                &format!("2026-12-09T00:{i:02}:00Z"),
            )
        })
        .collect();
    threads.push(thread(
        "f1",
        koko_protocol::model::FREE_CHAT_PROJECT_ID,
        "Free one",
        "2026-12-09T01:00:00Z",
    ));
    let (activity, collapsed, show_all, older_open, unread) = (
        HashMap::new(),
        HashSet::new(),
        HashSet::new(),
        HashSet::new(),
        HashSet::new(),
    );
    let (archived, omitted) = (HashMap::new(), HashMap::new());
    let filter = SidebarFilter::default();
    let rows = build_rows(&input(
        &projects,
        &threads,
        &activity,
        &collapsed,
        &show_all,
        &older_open,
        &filter,
        &unread,
        &archived,
        &omitted,
    ));
    assert_eq!(
        kinds(&rows),
        vec![
            "label",
            "project",
            "coordinator",
            "thread",
            "thread",
            "thread",
            "thread",
            "thread",
            "thread",
            "thread",
            "thread",
            "more",
            "project",
            "coordinator",
            "no-threads",
            "recents",
            "thread"
        ]
    );
    // Most recent first within the project.
    match &rows[3] {
        SidebarRow::Thread { title, .. } => assert_eq!(title, "Thread 9"),
        other => panic!("expected thread row, got {other:?}"),
    }
    match &rows[11] {
        SidebarRow::More {
            count, expanded, ..
        } => {
            assert_eq!(*count, 2);
            assert!(!expanded);
        }
        other => panic!("expected more row, got {other:?}"),
    }
}

#[test]
fn pinned_and_coordinator_sort_first_and_older_splits() {
    let projects = vec![project("p1", "Alpha")];
    let mut pinned = thread("tp", "p1", "Pinned old", "2026-12-01T00:00:00Z");
    pinned.pinned = true;
    let mut coord = thread("tc", "p1", "Coordinator", "2026-12-02T00:00:00Z");
    coord.coordinator_project_id = Some("p1".to_string());
    let mut old = thread("to", "p1", "Ancient", "2026-11-01T00:00:00Z");
    old.older_at = Some("2026-12-01T00:00:00Z".to_string());
    let threads = vec![
        thread("t1", "p1", "Recent", "2026-12-09T00:00:00Z"),
        pinned,
        coord,
        old,
    ];
    let (activity, collapsed, show_all, unread) = (
        HashMap::new(),
        HashSet::new(),
        HashSet::new(),
        HashSet::new(),
    );
    let mut older_open = HashSet::new();
    older_open.insert("p1".to_string());
    let (archived, omitted) = (HashMap::new(), HashMap::new());
    let filter = SidebarFilter::default();
    let rows = build_rows(&input(
        &projects,
        &threads,
        &activity,
        &collapsed,
        &show_all,
        &older_open,
        &filter,
        &unread,
        &archived,
        &omitted,
    ));
    let titles: Vec<String> = rows
        .iter()
        .filter_map(|r| match r {
            SidebarRow::Thread { title, .. } => Some(title.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        titles,
        vec!["Open coordinator", "Pinned old", "Recent", "Ancient"]
    );
    assert_eq!(
        kinds(&rows),
        vec![
            "label", "project", "thread", "thread", "thread", "older", "thread"
        ]
    );
}

#[test]
fn glyph_priority_and_filter_matching() {
    let mut t = thread("t1", "p1", "Work", "2026-12-09T00:00:00Z");
    t.status = ThreadStatus::Running;
    t.pinned = true;
    assert_eq!(
        glyph_state(&t, None, ReadState::Unread),
        GlyphState::Working
    );
    t.status = ThreadStatus::AwaitingApproval;
    assert_eq!(
        glyph_state(&t, None, ReadState::Unread),
        GlyphState::Pending
    );
    t.status = ThreadStatus::Failed;
    assert_eq!(glyph_state(&t, None, ReadState::Unread), GlyphState::Failed);
    t.status = ThreadStatus::Idle;
    assert_eq!(glyph_state(&t, None, ReadState::Unread), GlyphState::Unread);
    assert_eq!(glyph_state(&t, None, ReadState::Read), GlyphState::Pinned);

    let working = SidebarFilter {
        threads: ThreadFilterKind::Working,
        agent: None,
        attention: false,
    };
    assert!(!thread_matches_filter(&t, &working, None));
    t.status = ThreadStatus::Running;
    assert!(thread_matches_filter(&t, &working, None));
    assert!(thread_matches_search(&t, "wor"));
    assert!(!thread_matches_search(&t, "zzz"));
}

#[test]
fn relative_labels() {
    let now = parse_rfc3339_ms("2026-12-09T01:30:00Z").unwrap();
    assert_eq!(relative_label("2026-12-09T01:29:30Z", now), "Now");
    assert_eq!(relative_label("2026-12-09T01:00:00Z", now), "30m");
    assert_eq!(relative_label("2026-12-08T23:30:00Z", now), "2h");
    assert_eq!(relative_label("2026-12-06T01:30:00Z", now), "3d");
    assert_eq!(relative_label("2026-11-25T01:30:00Z", now), "2w");
    assert_eq!(relative_label("2026-10-03T01:30:00Z", now), "Oct 3");
    assert_eq!(relative_label("garbage", now), "");
    // Offset timestamps parse to the same instant.
    assert_eq!(
        parse_rfc3339_ms("2026-12-09T08:30:00+07:00"),
        parse_rfc3339_ms("2026-12-09T01:30:00Z")
    );
}

#[test]
fn search_filters_projects_and_reports_empty() {
    let projects = vec![project("p1", "Alpha"), project("p2", "Beta")];
    let threads = vec![
        thread("t1", "p1", "Fix latency", "2026-12-09T00:00:00Z"),
        thread("t2", "p2", "Other work", "2026-12-09T00:00:00Z"),
    ];
    let (activity, collapsed, show_all, older_open, unread) = (
        HashMap::new(),
        HashSet::new(),
        HashSet::new(),
        HashSet::new(),
        HashSet::new(),
    );
    let (archived, omitted) = (HashMap::new(), HashMap::new());
    let filter = SidebarFilter::default();
    let mut inp = input(
        &projects,
        &threads,
        &activity,
        &collapsed,
        &show_all,
        &older_open,
        &filter,
        &unread,
        &archived,
        &omitted,
    );
    inp.search = "latency";
    let rows = build_rows(&inp);
    assert_eq!(kinds(&rows), vec!["label", "project", "thread"]);
    inp.search = "nomatch";
    let rows = build_rows(&inp);
    assert_eq!(kinds(&rows), vec!["label", "message"]);
}

#[test]
fn attention_kinds_badges_and_dismissals() {
    let mut blocked = thread("tb", "p1", "Blocked", "2026-12-09T02:00:00Z");
    blocked.status = ThreadStatus::AwaitingApproval;
    blocked.last_seq = 5;
    let mut activity = HashMap::new();
    activity.insert(
        "tb".to_string(),
        ThreadActivitySummary {
            thread_id: "tb".to_string(),
            state: None,
            active_agents: 0,
            active_processes: 0,
            active_monitors: 0,
            active_children: 0,
            pending_request: Some("question".to_string()),
            pending_child_request: Some("approval".to_string()),
        },
    );
    // Own question outranks the child's approval.
    assert_eq!(
        pending_badge(&blocked, activity.get("tb")),
        Some("Needs input")
    );
    assert_eq!(
        attention_kind(&blocked, activity.get("tb"), ReadState::Read, None),
        Some(AttentionKind::Blocked)
    );
    // A dismissal covering last_seq suppresses blocked; newer events revive it.
    assert_eq!(
        attention_kind(&blocked, activity.get("tb"), ReadState::Read, Some(5)),
        None
    );
    blocked.last_seq = 6;
    assert_eq!(
        attention_kind(&blocked, activity.get("tb"), ReadState::Read, Some(5)),
        Some(AttentionKind::Blocked)
    );

    let mut failed = thread("tf", "p1", "Failed", "2026-12-09T01:00:00Z");
    failed.status = ThreadStatus::Failed;
    let done = thread("td", "p1", "Done", "2026-12-09T03:00:00Z");
    let mut child = thread("tc", "p1", "Child", "2026-12-09T04:00:00Z");
    child.status = ThreadStatus::Failed;
    child.parent_thread_id = Some("tb".to_string());
    let mut unread = HashSet::new();
    unread.insert("td".to_string());
    // Done is never suppressed by a dismissal.
    assert_eq!(
        attention_kind(&done, None, ReadState::Unread, Some(99)),
        Some(AttentionKind::Done)
    );
    assert_eq!(attention_kind(&child, None, ReadState::Unread, None), None);

    let threads = vec![done, failed, blocked, child];
    let items = attention_items(&threads, &activity, &unread, &HashMap::new());
    let ids: Vec<&str> = items.iter().map(|i| i.thread_id.as_str()).collect();
    assert_eq!(ids, vec!["tb", "tf", "td"]);
    assert_eq!(bell_kind(&items), Some(AttentionKind::Blocked));
    assert_eq!(next_attention_thread_id(&items, Some("tf")), Some("td"));
    assert_eq!(next_attention_thread_id(&items, Some("td")), Some("tb"));
    assert_eq!(next_attention_thread_id(&items, None), Some("tb"));

    let (unread2, dismissals2) = mark_unread_signals(&unread, &HashMap::new(), "tf");
    assert!(unread2.contains("tf"));
    assert!(!dismissals2.contains_key("tf"));
    let (unread3, dismissals3) = dismiss_attention_signals(&items, &HashMap::new());
    assert_eq!(unread3.len(), 0);
    assert_eq!(dismissals3.get("tb"), Some(&6));
}

#[test]
fn older_membership_uses_attention_and_pending() {
    let mut t = thread("t1", "p1", "Old", "2026-11-01T00:00:00Z");
    t.older_at = Some("2026-12-01T00:00:00Z".to_string());
    assert!(in_older(&t, None, ReadState::Read, None));
    // Unread done work stays out of Older.
    assert!(!in_older(&t, None, ReadState::Unread, None));
    t.pinned = true;
    assert!(!in_older(&t, None, ReadState::Read, None));
    t.pinned = false;
    t.keep_out_of_older = true;
    assert!(!in_older(&t, None, ReadState::Read, None));
    t.keep_out_of_older = false;
    t.status = ThreadStatus::Failed;
    t.last_seq = 3;
    assert!(!in_older(&t, None, ReadState::Read, None));
    assert!(in_older(&t, None, ReadState::Read, Some(3)));
}

#[test]
fn attention_filter_ands_with_filter_and_reports_caught_up() {
    let projects = vec![project("p1", "Alpha")];
    let mut failed = thread("tf", "p1", "Failed codex", "2026-12-09T01:00:00Z");
    failed.status = ThreadStatus::Failed;
    failed.provider.kind = "codex".to_string();
    let mut blocked = thread("tb", "p1", "Blocked claude", "2026-12-09T02:00:00Z");
    blocked.status = ThreadStatus::AwaitingApproval;
    let threads = vec![failed, blocked];
    let (activity, collapsed, show_all, older_open, unread) = (
        HashMap::new(),
        HashSet::new(),
        HashSet::new(),
        HashSet::new(),
        HashSet::new(),
    );
    let (archived, omitted) = (HashMap::new(), HashMap::new());
    let mut filter = SidebarFilter {
        threads: ThreadFilterKind::All,
        agent: Some("codex".to_string()),
        attention: true,
    };
    let rows = build_rows(&input(
        &projects,
        &threads,
        &activity,
        &collapsed,
        &show_all,
        &older_open,
        &filter,
        &unread,
        &archived,
        &omitted,
    ));
    let titles: Vec<String> = rows
        .iter()
        .filter_map(|r| match r {
            SidebarRow::Thread { title, .. } => Some(title.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(titles, vec!["Failed codex"]);
    assert!(!kinds(&rows).contains(&"coordinator"));

    filter.agent = None;
    let quiet = vec![thread("tq", "p1", "Quiet", "2026-12-09T00:00:00Z")];
    let rows = build_rows(&input(
        &projects,
        &quiet,
        &activity,
        &collapsed,
        &show_all,
        &older_open,
        &filter,
        &unread,
        &archived,
        &omitted,
    ));
    match &rows[1] {
        SidebarRow::Message { text, clear_filter } => {
            assert_eq!(text, "You're all caught up. No threads need attention.");
            assert!(!clear_filter);
        }
        other => panic!("expected caught-up message, got {other:?}"),
    }
}

#[test]
fn children_nest_cap_and_dismiss() {
    let projects = vec![project("p1", "Alpha"), project("p2", "Beta")];
    let mut threads: Vec<ThreadSummary> = (0..9)
        .map(|i| {
            thread(
                &format!("t{i}"),
                "p1",
                &format!("Thread {i}"),
                &format!("2026-12-09T00:{i:02}:00Z"),
            )
        })
        .collect();
    // t8 sorts first and has a working child; t0 is cut by the cap
    // and its working child must hide with it.
    threads.push(child_thread("c8", "t8", "running", None));
    threads.push(child_thread("c0", "t0", "running", None));
    threads.push(child_thread(
        "c8done",
        "t8",
        "completed",
        Some("2026-12-09T00:00:00.500Z"),
    ));
    let (activity, collapsed, show_all, older_open, unread) = (
        HashMap::new(),
        HashSet::new(),
        HashSet::new(),
        HashSet::new(),
        HashSet::new(),
    );
    let (archived, omitted) = (HashMap::new(), HashMap::new());
    let filter = SidebarFilter::default();
    let mut inp = input(
        &projects,
        &threads,
        &activity,
        &collapsed,
        &show_all,
        &older_open,
        &filter,
        &unread,
        &archived,
        &omitted,
    );
    let now = parse_rfc3339_ms("2026-12-09T00:00:01Z").unwrap();
    let dismissals = HashMap::new();
    let expanded = HashMap::new();
    let dismissed = HashSet::new();
    let drafts = HashSet::new();
    inp.signals = SidebarSignals {
        attention_dismissals: &dismissals,
        children_expanded: &expanded,
        dismissed_children: &dismissed,
        draft_projects: &drafts,
        now_ms: now,
    };
    let rows = build_rows(&inp);
    let child_ids: Vec<String> = rows
        .iter()
        .filter_map(|r| match r {
            SidebarRow::Child { id, .. } => Some(id.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(child_ids, vec!["c8", "c8done"]);
    // The cap counts top-level rows only: 8 threads + 2 children.
    assert_eq!(
        rows.iter()
            .filter(|r| matches!(r, SidebarRow::Thread { .. }))
            .count(),
        8
    );
    // Project move facts: p1 first of two.
    match &rows[1] {
        SidebarRow::Project {
            can_move_up,
            can_move_down,
            ..
        } => {
            assert!(!can_move_up);
            assert!(can_move_down);
        }
        other => panic!("expected project row, got {other:?}"),
    }
    // Tree facts: the first child is not last, the settled one is.
    let facts: Vec<(bool, u64)> = rows
        .iter()
        .filter_map(|r| match r {
            SidebarRow::Child { last, rails, .. } => Some((*last, *rails)),
            _ => None,
        })
        .collect();
    assert_eq!(facts, vec![(false, 1), (true, 1)]);

    // Dismissing the settled child hides it; the working one re-wakes.
    let mut dismissed2 = HashSet::new();
    dismissed2.insert("c8done".to_string());
    dismissed2.insert("c8".to_string());
    inp.signals.dismissed_children = &dismissed2;
    let rows = build_rows(&inp);
    let child_ids: Vec<String> = rows
        .iter()
        .filter_map(|r| match r {
            SidebarRow::Child { id, .. } => Some(id.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(child_ids, vec!["c8"]);
}

#[test]
fn thread_with_org_decodes_beside_summary() {
    let pair = ThreadWithOrg::decode(&serde_json::json!({
        "id": "t1", "project_id": "p1", "title": "Work",
        "tags": ["urgent"], "snoozed_indefinitely": true,
        "forked_from": {"thread_id": "t0", "side_chat": true}
    }))
    .unwrap();
    assert_eq!(pair.summary.title, "Work");
    assert_eq!(pair.org.tags, vec!["urgent"]);
    assert!(pair.org.is_side_chat());
    assert!(is_snoozed(Some(&pair.org), 0));
    // Pre-M8 payload: unorganized, id backfilled from summary.
    let plain = ThreadWithOrg::decode(&serde_json::json!({
        "id": "t2", "title": "Old"
    }))
    .unwrap();
    assert_eq!(plain.org.id, "t2");
    assert_eq!(plain.org.tags, Vec::<String>::new());
    // Malformed org never loses the row; bad summary does.
    let bent = ThreadWithOrg::decode(&serde_json::json!({
        "id": "t3", "title": "Bent", "tags": "not-a-list"
    }))
    .unwrap();
    assert_eq!(bent.org.id, "t3");
    assert!(ThreadWithOrg::decode(&serde_json::json!({"id": "t4"})).is_none());
    // List wrapper and bare array both decode, bad rows skip.
    let wrapped = ThreadWithOrg::decode_list(&serde_json::json!({
        "threads": [{"id": "a", "title": "A"}, {"id": "b"}]
    }));
    assert_eq!(wrapped.len(), 1);
    assert_eq!(org_map(&wrapped)["a"].id, "a");
    assert_eq!(
        ThreadWithOrg::decode_list(&serde_json::json!([{"id": "a", "title": "A"}])).len(),
        1
    );
    assert_eq!(ThreadWithOrg::decode_list(&serde_json::json!({})).len(), 0);
}

#[test]
fn org_enriches_rows_and_tag_search() {
    let projects = vec![project("p1", "Alpha")];
    let threads = vec![thread("t1", "p1", "Plain title", "2026-12-09T00:00:00Z")];
    let (activity, collapsed, show_all, older_open, unread) = (
        HashMap::new(),
        HashSet::new(),
        HashSet::new(),
        HashSet::new(),
        HashSet::new(),
    );
    let (archived, omitted) = (HashMap::new(), HashMap::new());
    let filter = SidebarFilter::default();
    let mut org = HashMap::new();
    org.insert(
        "t1".to_string(),
        ThreadOrg {
            id: "t1".to_string(),
            tags: vec!["billing".to_string()],
            snoozed_until: Some("2026-12-10T00:00:00Z".to_string()),
            ..Default::default()
        },
    );
    let mut inp = input(
        &projects,
        &threads,
        &activity,
        &collapsed,
        &show_all,
        &older_open,
        &filter,
        &unread,
        &archived,
        &omitted,
    );
    inp.org = &org;
    inp.now_ms = parse_rfc3339_ms("2026-12-09T00:00:00Z").unwrap();
    inp.search = "bill";
    let rows = build_rows(&inp);
    match rows.iter().find(|r| matches!(r, SidebarRow::Thread { .. })) {
        Some(SidebarRow::Thread { tags, snoozed, .. }) => {
            assert_eq!(tags, &vec!["billing".to_string()]);
            assert!(*snoozed);
        }
        other => panic!("expected thread row via tag search, got {other:?}"),
    }
    // Past the deadline the same row no longer reads snoozed.
    inp.now_ms = parse_rfc3339_ms("2026-12-11T00:00:00Z").unwrap();
    let rows = build_rows(&inp);
    assert!(
        rows.iter()
            .any(|r| matches!(r, SidebarRow::Thread { snoozed: false, .. }))
    );
}

#[test]
fn attention_helpers_tolerate_unsorted_and_unknown_current() {
    let item = |id: &str, kind: AttentionKind, seq: i64| AttentionItem {
        thread_id: id.to_string(),
        project_id: "p1".to_string(),
        kind,
        updated_at: "2026-12-09T00:00:00Z".to_string(),
        last_seq: seq,
    };
    // Bell kind is the most urgent present, whatever the order.
    let items = vec![
        item("done", AttentionKind::Done, 1),
        item("failed", AttentionKind::Failed, 2),
        item("blocked", AttentionKind::Blocked, 3),
    ];
    assert_eq!(bell_kind(&items), Some(AttentionKind::Blocked));
    assert_eq!(bell_kind(&items[..2]), Some(AttentionKind::Failed));
    assert_eq!(bell_kind(&[]), None);
    // An unknown current id (thread dealt with elsewhere)
    // restarts from the first item; empty stays empty.
    assert_eq!(next_attention_thread_id(&items, Some("gone")), Some("done"));
    assert_eq!(next_attention_thread_id(&[], Some("done")), None);
    assert_eq!(
        next_attention_thread_id(&items[..1], Some("done")),
        Some("done"),
        "single item wraps to itself"
    );

    // Dismiss-all records every item and preserves dismissals
    // for threads not in the list; mark-unread lifts only its
    // own dismissal.
    let prior = HashMap::from([("other".to_string(), 7), ("done".to_string(), 0)]);
    let (unread, dismissals) = dismiss_attention_signals(&items, &prior);
    assert!(unread.is_empty());
    assert_eq!(dismissals.get("other"), Some(&7));
    assert_eq!(dismissals.get("done"), Some(&1));
    assert_eq!(dismissals.get("blocked"), Some(&3));
    let (unread, dismissals) = mark_unread_signals(&unread, &dismissals, "done");
    assert!(unread.contains("done"));
    assert!(!dismissals.contains_key("done"));
    assert_eq!(dismissals.get("blocked"), Some(&3));
}

#[test]
fn thread_attention_archived_and_pending_kind_edges() {
    // Archived threads never read unread, even with the mark set.
    let mut t = thread("t1", "p1", "Old", "2026-12-09T00:00:00Z");
    t.status = ThreadStatus::Archived;
    let attention = thread_attention(&t, None, ReadState::Unread, None);
    assert_eq!(attention.kind, None);
    assert!(!attention.unread);
    assert_eq!(attention.badge, None);
    // Pending-kind parsing: only the exact question string is
    // a question; any other reported kind is an approval, and
    // no report is no badge input.
    assert_eq!(
        PendingKind::parse(Some("question")),
        Some(PendingKind::Question)
    );
    assert_eq!(
        PendingKind::parse(Some("approval")),
        Some(PendingKind::Approval)
    );
    assert_eq!(
        PendingKind::parse(Some("future_kind")),
        Some(PendingKind::Approval)
    );
    assert_eq!(PendingKind::parse(None), None);
    // Rank/as_str stay in urgency order and stable.
    assert!(AttentionKind::Blocked.rank() < AttentionKind::Failed.rank());
    assert!(AttentionKind::Failed.rank() < AttentionKind::Done.rank());
    assert_eq!(AttentionKind::Blocked.as_str(), "blocked");
    assert_eq!(AttentionKind::Failed.as_str(), "failed");
    assert_eq!(AttentionKind::Done.as_str(), "done");
}

#[test]
fn org_overlay_id_never_disagrees_with_summary() {
    // ThreadOrg carries no id of its own on the wire object; the
    // summary id is the join key. A payload whose org fields
    // somehow decode an id must not redirect org updates.
    let pair = ThreadWithOrg::decode(&serde_json::json!({
        "id": "t1", "title": "Work", "tags": ["urgent"]
    }))
    .unwrap();
    assert_eq!(pair.org.id, "t1");
    // Duplicate rows: the map keeps the last overlay, matching
    // a later list refresh superseding an earlier row.
    let mut later = pair.clone();
    later.org.tags = vec!["fresh".to_string()];
    let map = org_map(&[pair, later]);
    assert_eq!(map.len(), 1);
    assert_eq!(map["t1"].tags, vec!["fresh"]);
    // Malformed list shapes decode empty, never panic: a
    // non-array `threads`, null rows, and scalar roots.
    assert!(ThreadWithOrg::decode_list(&serde_json::json!({"threads": "nope"})).is_empty());
    assert!(ThreadWithOrg::decode_list(&serde_json::json!([null, 7, "x"])).is_empty());
    assert!(ThreadWithOrg::decode_list(&serde_json::json!(null)).is_empty());
}

#[test]
fn snooze_deadline_equality_and_malformed_deadlines() {
    let now = parse_rfc3339_ms("2026-12-09T12:00:00Z").unwrap();
    let org = |until: Option<&str>, indefinite: bool| ThreadOrg {
        id: "t1".to_string(),
        snoozed_until: until.map(str::to_string),
        snoozed_indefinitely: indefinite,
        ..Default::default()
    };
    assert!(!is_snoozed(None, now));
    // At the deadline the snooze has woken.
    assert!(!is_snoozed(
        Some(&org(Some("2026-12-09T12:00:00Z"), false)),
        now
    ));
    assert!(is_snoozed(
        Some(&org(Some("2026-12-09T12:00:01Z"), false)),
        now
    ));
    // A malformed deadline is not a snooze; indefinite wins
    // over any deadline text beside it.
    assert!(!is_snoozed(Some(&org(Some("tomorrow-ish"), false)), now));
    assert!(is_snoozed(Some(&org(Some("tomorrow-ish"), true)), now));
    assert!(!is_snoozed(Some(&org(None, false)), now));
}

#[test]
fn sidebar_filter_narrowing_distinguishes_attention() {
    let plain = SidebarFilter::default();
    assert!(!plain.is_filtering() && !plain.is_narrowing());
    // Attention alone narrows without being a thread/agent filter.
    let attention = SidebarFilter {
        attention: true,
        ..SidebarFilter::default()
    };
    assert!(!attention.is_filtering());
    assert!(attention.is_narrowing());
    let agent = SidebarFilter {
        agent: Some("codex".to_string()),
        ..SidebarFilter::default()
    };
    assert!(agent.is_filtering() && agent.is_narrowing());
    let pinned = SidebarFilter {
        threads: ThreadFilterKind::Pinned,
        ..SidebarFilter::default()
    };
    assert!(pinned.is_filtering() && pinned.is_narrowing());
}

#[test]
fn pending_kind_spelling_and_dismissal_monotonic_edges() {
    // Kind spellings are not case-normalized; a blank report
    // is no kind, but a present-but-blank child request still
    // badges as pending.
    assert_eq!(
        PendingKind::parse(Some(" Question ")),
        Some(PendingKind::Question)
    );
    assert_eq!(PendingKind::parse(Some("")), None);
    assert_eq!(PendingKind::parse(Some("  ")), None);
    let t = thread("t1", "p1", "Work", "2026-12-09T00:00:00Z");
    let activity: ThreadActivitySummary =
        serde_json::from_value(serde_json::json!({"thread_id": "t1", "pending_child_request": ""}))
            .unwrap();
    assert_eq!(pending_badge(&t, Some(&activity)), Some("Pending"));

    // Dismissals only move forward: a stale duplicate item
    // and an older prior cursor never rewind the recorded
    // seq and resurrect a dismissed thread.
    let item = |seq: i64| AttentionItem {
        thread_id: "t1".to_string(),
        project_id: "p1".to_string(),
        kind: AttentionKind::Failed,
        updated_at: "2026-12-09T00:00:00Z".to_string(),
        last_seq: seq,
    };
    let prior = HashMap::from([("t1".to_string(), 9)]);
    let (_, dismissals) = dismiss_attention_signals(&[item(5), item(3)], &prior);
    assert_eq!(dismissals.get("t1"), Some(&9));
    let (_, dismissals) = dismiss_attention_signals(&[item(5), item(12), item(7)], &HashMap::new());
    assert_eq!(dismissals.get("t1"), Some(&12));
}

#[test]
fn padded_child_status_and_activity_state_still_read_live() {
    // Wire words are not padding/case-normalized by every
    // daemon build; every sidebar surface must agree.
    let mut child = child_thread("c1", "t1", " Running ", None);
    assert_eq!(child_phase(&child, None).0, ChildPhase::Working);
    assert!(is_child_working(&child));
    child.subagent = Some(serde_json::json!({
        "status": "FAILED",
        "capabilities": {"stop": true},
    }));
    assert_eq!(child_phase(&child, None), (ChildPhase::Failed, "Failed"));
    let mut delegated = thread("d1", "p1", "Helper", "2026-12-09T00:00:00Z");
    delegated.delegation = Some(serde_json::json!({"status": " running "}));
    assert_eq!(child_stop_route(&delegated), Some("threads.interrupt"));
    let activity = ThreadActivitySummary {
        thread_id: "t1".into(),
        state: Some(" Working ".into()),
        active_agents: 0,
        active_processes: 0,
        active_monitors: 0,
        active_children: 0,
        pending_request: None,
        pending_child_request: None,
    };
    let plain = thread("t1", "p1", "One", "2026-12-09T00:00:00Z");
    assert_eq!(
        glyph_state(&plain, Some(&activity), ReadState::Read),
        GlyphState::Working
    );
    let filter = SidebarFilter {
        threads: ThreadFilterKind::Working,
        agent: Some(" claude-code ".into()),
        attention: false,
    };
    assert!(thread_matches_filter(&plain, &filter, Some(&activity)));
    let monitoring = ThreadActivitySummary {
        state: Some("MONITORING".into()),
        ..activity.clone()
    };
    assert_eq!(
        glyph_state(&plain, Some(&monitoring), ReadState::Read),
        GlyphState::Monitoring
    );
}

#[test]
fn blank_parent_and_coordinator_ids_name_nothing() {
    let mut failed = thread("t1", "p1", "  ", "2026-12-01T00:00:00Z");
    failed.status = ThreadStatus::Failed;
    failed.parent_thread_id = Some("  ".to_string());
    failed.coordinator_project_id = Some(String::new());
    // A blank parent is a root: the failure still asks.
    assert_eq!(
        attention_kind(&failed, None, ReadState::Read, None),
        Some(AttentionKind::Failed)
    );
    let projects = vec![project("p1", "Alpha")];
    let threads = vec![failed];
    let activity = HashMap::new();
    let collapsed = HashSet::new();
    let show_all = HashSet::new();
    let older_open = HashSet::new();
    let filter = SidebarFilter::default();
    let unread = HashSet::new();
    let archived = HashMap::new();
    let omitted = HashMap::new();
    let rows = build_rows(&input(
        &projects,
        &threads,
        &activity,
        &collapsed,
        &show_all,
        &older_open,
        &filter,
        &unread,
        &archived,
        &omitted,
    ));
    let row = rows
        .iter()
        .find_map(|row| match row {
            SidebarRow::Thread {
                title, coordinator, ..
            } => Some((title.clone(), *coordinator)),
            _ => None,
        })
        .expect("thread row");
    assert_eq!(row, ("Untitled".to_string(), false));
}

#[test]
fn attention_delegated_children_and_duplicate_rows_never_ring() {
    // A delegated child is a child: it never asks for the
    // reader itself (its parent carries the pending kind).
    let mut delegated = thread("kid", "p1", "Kid", "2026-12-19T10:00:00Z");
    delegated.status = ThreadStatus::Failed;
    delegated.delegation = Some(serde_json::json!({"status": "failed"}));
    assert_eq!(
        attention_kind(&delegated, None, ReadState::Unread, None),
        None
    );
    // Duplicate/padded rows ring once; blank ids never ring.
    let mut failed = thread(" t1 ", " p1 ", "One", "2026-12-19T10:00:00Z");
    failed.status = ThreadStatus::Failed;
    let dup = thread("t1", "p1", "Copy", "2026-12-19T11:00:00Z");
    let mut dup = dup;
    dup.status = ThreadStatus::Failed;
    let mut blank = thread("  ", "p1", "Blank", "2026-12-19T12:00:00Z");
    blank.status = ThreadStatus::Failed;
    let items = attention_items(
        &[failed, dup, blank],
        &HashMap::new(),
        &HashSet::new(),
        &HashMap::new(),
    );
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].thread_id, "t1");
    assert_eq!(items[0].project_id, "p1");
    assert_eq!(next_attention_thread_id(&items, Some(" t1 ")), Some("t1"));
    // Marking a blank id unread signals nothing; a padded
    // id marks the trimmed thread and lifts its dismissal.
    let (unread, dismissals) = mark_unread_signals(
        &HashSet::new(),
        &HashMap::from([("t1".to_string(), 5)]),
        "  ",
    );
    assert!(unread.is_empty());
    assert_eq!(dismissals.get("t1"), Some(&5));
    let (unread, dismissals) = mark_unread_signals(&unread, &dismissals, " t1 ");
    assert!(unread.contains("t1"));
    assert!(dismissals.is_empty());
}

#[test]
fn attention_own_pending_blocks_before_status_flips() {
    // The daemon can report a pending request before the
    // thread status becomes awaiting-approval. The glyph
    // already reads that as pending; the bell and badge must
    // agree instead of staying quiet.
    let t = thread("t1", "p1", "Work", "2026-12-20T10:00:00Z");
    let activity: ThreadActivitySummary = serde_json::from_value(serde_json::json!({
        "thread_id": "t1", "pending_request": "question"
    }))
    .unwrap();
    assert_eq!(
        attention_kind(&t, Some(&activity), ReadState::Read, None),
        Some(AttentionKind::Blocked)
    );
    assert_eq!(pending_badge(&t, Some(&activity)), Some("Needs input"));
    assert_eq!(
        glyph_state(&t, Some(&activity), ReadState::Read),
        GlyphState::Pending
    );
    // A present-but-blank own kind still blocks, unnamed.
    let blank: ThreadActivitySummary = serde_json::from_value(serde_json::json!({
        "thread_id": "t1", "pending_request": ""
    }))
    .unwrap();
    assert_eq!(
        attention_kind(&t, Some(&blank), ReadState::Read, None),
        Some(AttentionKind::Blocked)
    );
    assert_eq!(pending_badge(&t, Some(&blank)), Some("Pending"));
}

#[test]
fn attention_duplicate_quiet_copy_does_not_suppress_blocked() {
    // Dedupe after classifying: a stale quiet copy listed
    // first must not hide the blocked copy behind it, and
    // between two asking copies the most urgent wins.
    let quiet = thread("t1", "p1", "Stale", "2026-12-20T12:00:00Z");
    let mut blocked = thread("t1", "p1", "Live", "2026-12-20T10:00:00Z");
    blocked.status = ThreadStatus::AwaitingApproval;
    blocked.last_seq = 7;
    let mut failed = thread("t2", "p1", "Old failure", "2026-12-20T09:00:00Z");
    failed.status = ThreadStatus::Failed;
    let mut now_blocked = thread("t2", "p1", "Now blocked", "2026-12-20T08:00:00Z");
    now_blocked.status = ThreadStatus::AwaitingApproval;
    let items = attention_items(
        &[quiet, blocked, failed, now_blocked],
        &std::collections::HashMap::new(),
        &HashSet::new(),
        &std::collections::HashMap::new(),
    );
    assert_eq!(items.len(), 2);
    assert!(items.iter().all(|i| i.kind == AttentionKind::Blocked));
    let t1 = items.iter().find(|i| i.thread_id == "t1").unwrap();
    assert_eq!(t1.last_seq, 7, "the live copy's seq is recorded");
}

#[test]
fn attention_duplicate_tie_keeps_higher_last_seq() {
    // Same rank, same instant: the copy that has seen more
    // events wins regardless of listing order, so the bell
    // row records the live seq/project, not the stale copy.
    let mut stale = thread("t1", "p-old", "Stale", "2026-12-20T10:00:00Z");
    stale.status = ThreadStatus::Failed;
    stale.last_seq = 3;
    let mut live = thread("t1", "p-new", "Live", "2026-12-20T10:00:00Z");
    live.status = ThreadStatus::Failed;
    live.last_seq = 9;
    for threads in [
        vec![stale.clone(), live.clone()],
        vec![live.clone(), stale.clone()],
    ] {
        let items = attention_items(
            &threads,
            &std::collections::HashMap::new(),
            &HashSet::new(),
            &std::collections::HashMap::new(),
        );
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].last_seq, 9);
        assert_eq!(items[0].project_id, "p-new");
    }
}

#[test]
fn attention_order_is_by_instant_not_stamp_string() {
    // 12:00+09:00 is 03:00Z — earlier than 04:00Z, though
    // the string sorts later. Newest first must use the
    // instant; unparseable stamps sink within their rank.
    let mut tokyo = thread("tokyo", "p1", "Tokyo", "2026-12-20T12:00:00+09:00");
    tokyo.status = ThreadStatus::Failed;
    let mut utc = thread("utc", "p1", "Utc", "2026-12-20T04:00:00Z");
    utc.status = ThreadStatus::Failed;
    let mut broken = thread("broken", "p1", "Broken", "not-a-stamp");
    broken.status = ThreadStatus::Failed;
    let items = attention_items(
        &[tokyo, broken, utc],
        &std::collections::HashMap::new(),
        &HashSet::new(),
        &std::collections::HashMap::new(),
    );
    let ids: Vec<&str> = items.iter().map(|i| i.thread_id.as_str()).collect();
    assert_eq!(ids, vec!["utc", "tokyo", "broken"]);
}

#[test]
fn blank_older_stamp_settles_nothing() {
    let mut t = thread("t1", "p1", "Work", "2026-12-20T10:00:00Z");
    t.older_at = Some("  ".to_string());
    assert!(!in_older(&t, None, ReadState::Read, None));
    t.older_at = Some("2026-12-01T00:00:00Z".to_string());
    assert!(in_older(&t, None, ReadState::Read, None));
}

#[test]
fn padded_identities_match_in_sidebar_rows() {
    // Padded project/thread ids against clean lookup sets:
    // the thread lands under its project, collapse and
    // unread still apply, org tags still chip.
    let projects = vec![project(" p1 ", "Alpha")];
    let threads = vec![
        thread(" t1 ", "p1", "One", "2026-12-09T00:00:00Z"),
        thread(
            "f1",
            &format!(" {} ", koko_protocol::model::FREE_CHAT_PROJECT_ID),
            "Free",
            "2026-12-09T01:00:00Z",
        ),
    ];
    let mut org = HashMap::new();
    org.insert(
        "t1".to_string(),
        ThreadOrg {
            id: "t1".to_string(),
            tags: vec!["urgent".to_string()],
            ..Default::default()
        },
    );
    let (activity, show_all, older_open) = (HashMap::new(), HashSet::new(), HashSet::new());
    let collapsed = HashSet::from(["p1".to_string()]);
    let unread = HashSet::from(["t1".to_string()]);
    let (archived, omitted) = (HashMap::new(), HashMap::new());
    let filter = SidebarFilter::default();
    let mut inp = input(
        &projects,
        &threads,
        &activity,
        &collapsed,
        &show_all,
        &older_open,
        &filter,
        &unread,
        &archived,
        &omitted,
    );
    inp.org = &org;
    let rows = build_rows(&inp);
    assert!(
        rows.iter()
            .any(|r| matches!(r, SidebarRow::Project { open: false, .. })),
        "clean collapsed entry closes padded project: {rows:?}"
    );
    // Padded free-chat id renders under Recents, not Projects.
    assert!(rows.iter().any(|r| matches!(r, SidebarRow::Recents { .. })));

    // Open project: unread + tags resolve for the padded id.
    let collapsed = HashSet::new();
    let mut inp = input(
        &projects,
        &threads,
        &activity,
        &collapsed,
        &show_all,
        &older_open,
        &filter,
        &unread,
        &archived,
        &omitted,
    );
    inp.org = &org;
    let rows = build_rows(&inp);
    assert!(
        rows.iter().any(|r| matches!(
            r,
            SidebarRow::Thread {
                unread: true,
                tags,
                ..
            } if tags == &["urgent".to_string()]
        )),
        "padded thread keeps unread + tags: {rows:?}"
    );
}
