//! Tests for link-state folding (`link_state.rs`) and sidebar
//! row-shape mapping (`helpers::row_shape`): thread list
//! replace/merge, upsert unread/preview rules, removal cleanup,
//! draft-target defaulting, and every `SidebarRow` variant's
//! Contract shape.

use super::*;
use crate::shapes::ContractValue;

fn thread(id: &str, project_id: &str, status: &str) -> ThreadSummary {
    serde_json::from_value(json!({
        "id": id,
        "project_id": project_id,
        "title": format!("Thread {id}"),
        "status": status,
    }))
    .unwrap()
}

fn thread_with_preview(id: &str, status: &str, preview: Option<&str>) -> ThreadSummary {
    let mut value = json!({
        "id": id,
        "project_id": "p1",
        "title": format!("Thread {id}"),
        "status": status,
    });
    if let Some(preview) = preview {
        value["latest_reply_preview"] = json!(preview);
    }
    serde_json::from_value(value).unwrap()
}

fn project(id: &str) -> ProjectSummary {
    serde_json::from_value(json!({"id": id, "name": format!("Project {id}")})).unwrap()
}

fn activity(thread_id: &str, agents: u32) -> ThreadActivitySummary {
    serde_json::from_value(json!({
        "thread_id": thread_id,
        "state": "working",
        "active_agents": agents,
    }))
    .unwrap()
}

fn list(value: serde_json::Value) -> ThreadsListResult {
    serde_json::from_value(value).unwrap()
}

fn org(id: &str) -> koko_protocol::projects::ThreadOrg {
    serde_json::from_value(json!({"id": id, "tags": ["kept"]})).unwrap()
}

#[test]
fn link_value_names_every_connection_state() {
    let cases = [
        (ConnectionState::Ready, "ready"),
        (ConnectionState::NeedsPairing, "needs-pairing"),
        (ConnectionState::Backoff { delay_ms: 500 }, "backoff"),
        (ConnectionState::Connecting, "connecting"),
        (ConnectionState::Authenticating, "connecting"),
        (ConnectionState::Disconnected, "connecting"),
    ];
    for (state, expected) in cases {
        let koko = Koko {
            connection: state.clone(),
            ..Koko::default()
        };
        let value = LinkState::from_value(&koko.link_value()).unwrap();
        assert_eq!(value.connection, expected, "{state:?}");
    }
}

#[test]
fn upsert_new_thread_appends_without_unread_or_frames_offline() {
    let mut koko = Koko::default();
    // Unknown project would ask for a project refresh, but the
    // link is not live so no frame is emitted (or queued).
    let frames = koko.upsert_thread(thread("t1", "unknown", "idle"), ThreadSource::Event);
    assert!(frames.is_empty());
    assert_eq!(koko.threads.len(), 1);
    assert_eq!(koko.threads[0].id, "t1");
    // A thread first seen already settled is not unread: only a
    // busy-to-settled transition the reader missed counts.
    assert!(koko.unread.is_empty());
}

#[test]
fn upsert_existing_thread_replaces_in_place() {
    let mut koko = Koko::default();
    koko.upsert_thread(thread("t1", "p1", "idle"), ThreadSource::Snapshot);
    koko.upsert_thread(thread("t2", "p1", "idle"), ThreadSource::Snapshot);
    let mut renamed = thread("t1", "p1", "running");
    renamed.title = "Renamed".to_string();
    koko.upsert_thread(renamed, ThreadSource::Event);
    let ids: Vec<&str> = koko.threads.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["t1", "t2"], "order is list order, not update order");
    assert_eq!(koko.threads[0].title, "Renamed");
    assert_eq!(koko.threads[0].status, ThreadStatus::Running);
}

#[test]
fn upsert_keeps_listed_preview_when_event_copy_lacks_it() {
    let mut koko = Koko::default();
    koko.upsert_thread(
        thread_with_preview("t1", "running", Some("last reply")),
        ThreadSource::Snapshot,
    );
    // Event payloads never carry the preview; it must survive.
    koko.upsert_thread(thread_with_preview("t1", "idle", None), ThreadSource::Event);
    assert_eq!(
        koko.threads[0].latest_reply_preview.as_deref(),
        Some("last reply")
    );
    // A fresh listed preview replaces the kept one.
    koko.upsert_thread(
        thread_with_preview("t1", "idle", Some("newer reply")),
        ThreadSource::Snapshot,
    );
    assert_eq!(
        koko.threads[0].latest_reply_preview.as_deref(),
        Some("newer reply")
    );
}

#[test]
fn upsert_busy_to_settled_event_marks_unread() {
    for (busy, settled) in [
        ("running", "idle"),
        ("running", "failed"),
        ("awaiting-approval", "idle"),
        ("awaiting-approval", "failed"),
    ] {
        let mut koko = Koko::default();
        koko.upsert_thread(thread("t1", "p1", busy), ThreadSource::Snapshot);
        koko.upsert_thread(thread("t1", "p1", settled), ThreadSource::Event);
        assert!(koko.unread.contains("t1"), "{busy} -> {settled}");
    }
}

#[test]
fn upsert_no_unread_for_snapshot_selected_or_unsettled() {
    // Snapshot refresh settling a thread is not a missed finish.
    let mut koko = Koko::default();
    koko.upsert_thread(thread("t1", "p1", "running"), ThreadSource::Snapshot);
    koko.upsert_thread(thread("t1", "p1", "idle"), ThreadSource::Snapshot);
    assert!(koko.unread.is_empty());

    // The open thread settling in front of the reader is read.
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.upsert_thread(thread("t1", "p1", "running"), ThreadSource::Snapshot);
    koko.upsert_thread(thread("t1", "p1", "idle"), ThreadSource::Event);
    assert!(koko.unread.is_empty());

    // Transitions that never settle (or never were busy) stay read.
    for (from, to) in [
        ("idle", "idle"),
        ("idle", "failed"),
        ("running", "running"),
        ("running", "awaiting-approval"),
        ("failed", "idle"),
    ] {
        let mut koko = Koko::default();
        koko.upsert_thread(thread("t1", "p1", from), ThreadSource::Snapshot);
        koko.upsert_thread(thread("t1", "p1", to), ThreadSource::Event);
        assert!(koko.unread.is_empty(), "{from} -> {to}");
    }
}

#[test]
fn upsert_archived_removes_thread_and_its_side_state() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.upsert_thread(thread("t1", "p1", "idle"), ThreadSource::Snapshot);
    koko.upsert_thread(thread("t2", "p1", "idle"), ThreadSource::Snapshot);
    koko.activity.insert("t1".to_string(), activity("t1", 1));
    koko.unread.insert("t1".to_string());
    koko.m8.org.insert("t1".to_string(), org("t1"));

    let frames = koko.upsert_thread(thread("t1", "p1", "archived"), ThreadSource::Event);
    assert!(frames.is_empty());
    let ids: Vec<&str> = koko.threads.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["t2"]);
    assert_eq!(
        koko.selected_id, None,
        "archiving the open thread closes it"
    );
    assert!(!koko.activity.contains_key("t1"));
    assert!(!koko.unread.contains("t1"));
    assert!(!koko.m8.org.contains_key("t1"));
}

#[test]
fn upsert_archived_unknown_thread_inserts_nothing() {
    let mut koko = Koko::default();
    koko.upsert_thread(thread("ghost", "p1", "archived"), ThreadSource::Event);
    assert!(koko.threads.is_empty());
}

#[test]
fn remove_thread_keeps_other_selection_and_ignores_unknown() {
    let mut koko = Koko {
        selected_id: Some("t2".to_string()),
        ..Koko::default()
    };
    koko.upsert_thread(thread("t1", "p1", "idle"), ThreadSource::Snapshot);
    koko.upsert_thread(thread("t2", "p1", "idle"), ThreadSource::Snapshot);
    koko.remove_thread("t1");
    assert_eq!(koko.selected_id.as_deref(), Some("t2"));
    koko.remove_thread("ghost");
    assert_eq!(koko.threads.len(), 1);
    assert_eq!(koko.selected_id.as_deref(), Some("t2"));
}

#[test]
fn apply_list_full_replaces_threads_activity_and_counts() {
    let mut koko = Koko::default();
    koko.upsert_thread(thread("old", "p1", "idle"), ThreadSource::Snapshot);
    koko.activity.insert("old".to_string(), activity("old", 3));
    koko.m8.org.insert("old".to_string(), org("old"));
    koko.m8.org.insert("t1".to_string(), org("t1"));
    koko.archived_counts.insert("p9".to_string(), 7);

    koko.apply_list(
        &list(json!({
            "threads": [
                {"id": "t1", "project_id": "p1", "title": "One", "status": "running"},
                {"id": "t2", "project_id": "p2", "title": "Two", "status": "idle"}
            ],
            "activity": [{"thread_id": "t1", "state": "working", "active_agents": 2}],
            "head_seq": 42,
            "archived": [{"project_id": "p1", "count": 3}],
            "omitted": [{"project_id": "p2", "count": 5}]
        })),
        ListUpdate::Full,
    );

    let ids: Vec<&str> = koko.threads.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["t1", "t2"], "full list drops threads it omits");
    assert_eq!(koko.activity.len(), 1);
    assert_eq!(koko.activity["t1"].active_agents, 2);
    // Org overlay survives only for threads still listed.
    assert!(koko.m8.org.contains_key("t1"));
    assert!(!koko.m8.org.contains_key("old"));
    assert_eq!(koko.archived_counts.get("p1"), Some(&3));
    assert!(!koko.archived_counts.contains_key("p9"));
    assert_eq!(koko.omitted.get("p2"), Some(&5));
    assert_eq!(koko.list_head, 42);
    assert!(koko.lists_loaded);
}

#[test]
fn apply_list_without_head_seq_keeps_cursor() {
    let mut koko = Koko {
        list_head: 99,
        ..Koko::default()
    };
    koko.apply_list(&list(json!({"threads": []})), ListUpdate::Full);
    assert_eq!(koko.list_head, 99, "absent head never rewinds the cursor");
    koko.apply_list(
        &list(json!({"threads": [], "head_seq": 100})),
        ListUpdate::Incremental,
    );
    assert_eq!(koko.list_head, 100);
}

#[test]
fn apply_list_incremental_merges_and_scopes_activity() {
    let mut koko = Koko::default();
    koko.apply_list(
        &list(json!({
            "threads": [
                {"id": "t1", "project_id": "p1", "title": "One", "status": "running"},
                {"id": "t2", "project_id": "p1", "title": "Two", "status": "running"},
                {"id": "t3", "project_id": "p1", "title": "Three", "status": "running"}
            ],
            "activity": [
                {"thread_id": "t1", "active_agents": 1},
                {"thread_id": "t2", "active_agents": 1},
                {"thread_id": "t3", "active_agents": 1}
            ],
            "head_seq": 10
        })),
        ListUpdate::Full,
    );

    // Refresh returns t1 (now idle, no activity) and t2 (new
    // activity); t3 is untouched by the incremental page.
    koko.apply_list(
        &list(json!({
            "threads": [
                {"id": "t1", "project_id": "p1", "title": "One", "status": "idle"},
                {"id": "t2", "project_id": "p1", "title": "Two", "status": "running"},
                {"id": "t4", "project_id": "p1", "title": "Four", "status": "idle"}
            ],
            "activity": [{"thread_id": "t2", "active_agents": 4}],
            "head_seq": 12
        })),
        ListUpdate::Incremental,
    );

    let ids: Vec<&str> = koko.threads.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["t1", "t2", "t3", "t4"]);
    assert_eq!(koko.threads[0].status, ThreadStatus::Idle);
    assert!(
        !koko.activity.contains_key("t1"),
        "returned without activity clears"
    );
    assert_eq!(
        koko.activity["t2"].active_agents, 4,
        "returned activity replaces"
    );
    assert_eq!(
        koko.activity["t3"].active_agents, 1,
        "unreturned activity kept"
    );
    assert_eq!(koko.list_head, 12);
    // Incremental settling is a snapshot: no unread badge.
    assert!(koko.unread.is_empty());
}

#[test]
fn apply_list_incremental_archived_thread_is_removed() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.upsert_thread(thread("t1", "p1", "idle"), ThreadSource::Snapshot);
    koko.apply_list(
        &list(json!({
            "threads": [
                {"id": "t1", "project_id": "p1", "title": "One", "status": "archived"}
            ],
            "activity": [{"thread_id": "t1", "active_agents": 1}]
        })),
        ListUpdate::Incremental,
    );
    assert!(koko.threads.is_empty());
    assert_eq!(koko.selected_id, None);
    // Activity for a thread the same page archived must not
    // resurrect a glyph for a thread that is gone.
    assert!(!koko.activity.contains_key("t1"));
}

#[test]
fn apply_list_counts_shrink_to_the_latest_page() {
    let mut koko = Koko::default();
    koko.apply_list(
        &list(json!({
            "threads": [],
            "archived": [{"project_id": "p1", "count": 3},
                         {"project_id": "p2", "count": 1}],
            "omitted": [{"project_id": "p1", "count": 9}]
        })),
        ListUpdate::Incremental,
    );
    koko.apply_list(
        &list(json!({"threads": [], "archived": [], "omitted": []})),
        ListUpdate::Incremental,
    );
    assert!(koko.archived_counts.is_empty());
    assert!(koko.omitted.is_empty());
}

#[test]
fn default_draft_target_picks_first_ordered_real_project() {
    let free = koko_protocol::model::FREE_CHAT_PROJECT_ID;
    let mut koko = Koko {
        projects: vec![project(free), project("p1"), project("p2")],
        project_order: vec!["p2".to_string(), free.to_string(), "p1".to_string()],
        ..Koko::default()
    };
    koko.default_draft_target();
    assert_eq!(koko.draft_project_id.as_deref(), Some("p2"));

    // Without a saved order the listed order wins, free chat
    // still skipped even when listed first.
    let mut koko = Koko {
        projects: vec![project(free), project("p1"), project("p2")],
        ..Koko::default()
    };
    koko.default_draft_target();
    assert_eq!(koko.draft_project_id.as_deref(), Some("p1"));
}

#[test]
fn default_draft_target_free_chat_without_real_projects() {
    let free = koko_protocol::model::FREE_CHAT_PROJECT_ID;
    for projects in [vec![], vec![project(free)]] {
        let mut koko = Koko {
            projects,
            draft_project_id: Some("stale".to_string()),
            ..Koko::default()
        };
        koko.default_draft_target();
        assert_eq!(koko.draft_project_id, None);
    }
}

#[test]
fn default_draft_target_never_overrides_a_choice() {
    // Reader picked a target: defaulting stops entirely.
    let mut koko = Koko {
        projects: vec![project("p1")],
        draft_chosen: true,
        draft_project_id: Some("chosen".to_string()),
        ..Koko::default()
    };
    koko.default_draft_target();
    assert_eq!(koko.draft_project_id.as_deref(), Some("chosen"));

    // A thread is open: the draft target is left as-is too.
    let mut koko = Koko {
        projects: vec![project("p1")],
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.default_draft_target();
    assert_eq!(koko.draft_project_id, None);
}

#[test]
fn request_refresh_is_a_noop_offline_or_in_flight() {
    let mut koko = Koko::default();
    assert!(koko.request_refresh().is_empty());
    assert!(!koko.refresh_in_flight, "offline attempt must not latch");

    koko.refresh_in_flight = true;
    assert!(koko.request_refresh().is_empty());
    assert!(koko.refresh_in_flight, "in-flight refresh stays latched");
}

#[test]
fn task_detail_fold_upserts_and_ignores_missing_task() {
    let mut koko = Koko {
        m8_error: "stale".to_string(),
        ..Koko::default()
    };
    let detail = |title: &str| {
        let result: koko_protocol::projects::TaskItemsGetResult =
            serde_json::from_value(json!({"task": {
                "id": "k1", "key": "ADE-1", "scope": "global",
                "title": title, "status": "todo"
            }}))
            .unwrap();
        LinkEvent::TaskDetail(Box::new(result))
    };
    assert!(koko.fold_m8_detail(&detail("First")));
    assert_eq!(koko.m8.tasks.len(), 1);
    assert_eq!(koko.m8.tasks[0].title, "First");
    assert!(koko.m8_error.is_empty(), "a folded answer clears the error");

    // Re-answering the same id replaces, never duplicates.
    assert!(koko.fold_m8_detail(&detail("Renamed")));
    assert_eq!(koko.m8.tasks.len(), 1);
    assert_eq!(koko.m8.tasks[0].title, "Renamed");

    // A deleted task answers null: handled, state untouched.
    let missing: koko_protocol::projects::TaskItemsGetResult =
        serde_json::from_value(json!({"task": null})).unwrap();
    assert!(koko.fold_m8_detail(&LinkEvent::TaskDetail(Box::new(missing))));
    assert_eq!(koko.m8.tasks.len(), 1);
}

#[test]
fn schedule_detail_fold_replaces_existing_schedule() {
    let mut koko = Koko::default();
    let detail = |name: &str| {
        let result: koko_protocol::projects::ScheduleDetail =
            serde_json::from_value(json!({"schedule": {
                "id": "s1", "name": name, "prompt": "p",
                "project_id": "p1",
                "provider": {"kind": "codex", "instance": "default"},
                "machine": {"kind": "home"},
                "timing": {"kind": "daily", "time": "09:00"},
                "enabled": true
            }, "runs": []}))
            .unwrap();
        LinkEvent::ScheduleDetail(Box::new(result))
    };
    assert!(koko.fold_m8_detail(&detail("Daily")));
    assert!(koko.fold_m8_detail(&detail("Nightly")));
    assert_eq!(koko.m8.schedules.len(), 1);
    assert_eq!(koko.m8.schedules[0].name, "Nightly");
    assert_eq!(koko.m8_schedule_runs_for, "s1");
}

fn shape(row: &SidebarRow) -> RowShape {
    RowShape::from_value(&row_shape(row)).unwrap()
}

#[test]
fn row_shape_label_and_message() {
    let label = shape(&SidebarRow::Label { space_name: None });
    assert_eq!(label.kind, "label");
    assert_eq!(label.key, "__projects");
    assert_eq!(label.title, "Projects");

    let label = shape(&SidebarRow::Label {
        space_name: Some("Home".to_string()),
    });
    assert_eq!(label.title, "Home");

    let message = shape(&SidebarRow::Message {
        text: "No matches".to_string(),
        clear_filter: true,
    });
    assert_eq!(message.kind, "message");
    assert_eq!(message.key, "__message");
    assert_eq!(message.title, "No matches");
    assert!(message.clear_filter);
}

#[test]
fn row_shape_project_carries_flags_and_glyph() {
    let row = shape(&SidebarRow::Project {
        id: "p1".to_string(),
        name: "Alpha".to_string(),
        first: true,
        open: false,
        active: true,
        glyph: GlyphState::Working,
        has_draft: true,
        can_move_up: false,
        can_move_down: true,
        status: None,
        activity_state: None,
    });
    assert_eq!(row.kind, "project");
    assert_eq!(row.key, "p1");
    assert_eq!(row.id, "p1");
    assert_eq!(row.project_id, "p1");
    assert_eq!(row.title, "Alpha");
    assert!(row.first && row.active && row.draft);
    assert!(!row.open);
    assert_eq!(row.glyph, "working");
}

#[test]
fn row_shape_thread_joins_tags_and_maps_attention() {
    use koko_core::sidebar::AttentionKind;
    let make = |attention| SidebarRow::Thread {
        id: "t1".to_string(),
        project_id: "p1".to_string(),
        title: "Fix it".to_string(),
        provider_kind: "codex".to_string(),
        glyph: GlyphState::Unread,
        badge: Some("2"),
        selected: true,
        pinned: true,
        tags: vec!["urgent".to_string(), "backend".to_string()],
        side_chat: true,
        snoozed: true,
        unread: true,
        attention,
        coordinator: false,
        older: true,
        keep_out_of_older: false,
        worktree_branch: None,
        depth: 1,
        indent_depth: 2,
        child_count: 3,
        children_open: true,
        nested: true,
        last: false,
        rails: 0,
    };
    let row = shape(&make(Some(AttentionKind::Blocked)));
    assert_eq!(row.kind, "thread");
    assert_eq!(row.key, "t1");
    assert_eq!(row.project_id, "p1");
    assert_eq!(row.provider_kind, "codex");
    assert_eq!(row.glyph, "unread");
    assert_eq!(row.badge, "2");
    assert_eq!(row.tags, "urgent, backend");
    assert!(row.selected && row.pinned && row.side_chat && row.snoozed && row.older);
    assert_eq!(row.count, 3.0);
    assert!(row.expanded);
    assert_eq!(row.depth, 2.0, "shape depth is the capped indent depth");
    assert_eq!(row.attention, "blocked");

    for (attention, expected) in [
        (Some(AttentionKind::Failed), "failed"),
        (Some(AttentionKind::Done), "done"),
        (None, ""),
    ] {
        assert_eq!(shape(&make(attention)).attention, expected);
    }

    // No badge and no tags render as empty strings, not holes.
    let mut bare = make(None);
    if let SidebarRow::Thread { badge, tags, .. } = &mut bare {
        *badge = None;
        tags.clear();
    }
    let row = shape(&bare);
    assert_eq!(row.badge, "");
    assert_eq!(row.tags, "");
}

#[test]
fn row_shape_child_carries_phase_and_leaving() {
    let row = shape(&SidebarRow::Child {
        id: "c1".to_string(),
        project_id: "p1".to_string(),
        parent_id: Some("t1".to_string()),
        title: "Helper".to_string(),
        provider_kind: "codex".to_string(),
        glyph: GlyphState::Failed,
        badge: None,
        selected: false,
        delegated: true,
        phase: koko_core::sidebar::ChildPhase::Failed,
        phase_word: "Failed",
        stop_route: None,
        leaving: true,
        depth: 1,
        indent_depth: 1,
        child_count: 0,
        children_open: false,
        last: true,
        rails: 0,
    });
    assert_eq!(row.kind, "child");
    assert_eq!(row.key, "c1");
    assert_eq!(row.title, "Helper");
    assert_eq!(row.glyph, "failed");
    assert_eq!(row.phase, "Failed");
    assert!(row.leaving);
    assert_eq!(row.depth, 1.0);
    assert_eq!(row.count, 0.0);
}

#[test]
fn row_shape_disclosure_rows_have_stable_keys() {
    let more = shape(&SidebarRow::More {
        project_id: "p1".to_string(),
        count: 12,
        expanded: false,
        older: false,
    });
    assert_eq!(more.kind, "more");
    assert_eq!(more.key, "p1:more");
    assert_eq!(more.count, 12.0);
    assert!(!more.older);

    let older_more = shape(&SidebarRow::More {
        project_id: "p1".to_string(),
        count: 0,
        expanded: true,
        older: true,
    });
    assert_eq!(older_more.key, "p1:older-more");
    assert!(older_more.expanded && older_more.older);

    let older = shape(&SidebarRow::Older {
        project_id: "p1".to_string(),
        open: true,
    });
    assert_eq!(
        (older.kind.as_str(), older.key.as_str()),
        ("older", "p1:older")
    );
    assert!(older.open);

    let archived = shape(&SidebarRow::Archived {
        project_id: "p1".to_string(),
    });
    assert_eq!(
        (archived.kind.as_str(), archived.key.as_str()),
        ("archived", "p1:archived")
    );

    let empty = shape(&SidebarRow::NoThreads {
        project_id: "p1".to_string(),
    });
    assert_eq!(
        (empty.kind.as_str(), empty.key.as_str()),
        ("nothreads", "p1:empty")
    );

    let coordinator = shape(&SidebarRow::CreateCoordinator {
        project_id: "p1".to_string(),
    });
    assert_eq!(coordinator.kind, "coordinator");
    assert_eq!(coordinator.key, "p1:coordinator");
    assert_eq!(coordinator.title, "Create coordinator");

    let recents = shape(&SidebarRow::Recents { open: false });
    assert_eq!(
        (recents.kind.as_str(), recents.key.as_str()),
        ("recents", "__recents")
    );
    assert!(!recents.open);
}
