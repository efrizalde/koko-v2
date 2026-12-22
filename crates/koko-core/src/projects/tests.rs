use std::collections::{HashMap, HashSet};

use super::*;
use crate::sidebar::parse_rfc3339_ms;
use koko_protocol::model::{
    ProviderInstance, ThreadActivitySummary, ThreadSearchHit, ThreadStatus, ThreadSummary,
};
use koko_protocol::projects::{
    ForkLineageSummary, GitLogEntry, GitLogParams, GitLogResult, MemberStatus, MovedThreadTarget,
    NoteSummary, NotesChangedNotification, ProjectDetail, ProjectKind, ProjectMember, ProjectRoot,
    ProjectsScanReposResult, RootAccess, RootDraft, RootProblemKind, Schedule, ScheduleDraft,
    ScheduleMachine, ScheduleMissed, ScheduleProposal, ScheduleRepoSource, ScheduleThreadPolicy,
    ScheduleTiming, SchedulesChangedNotification, TaskItem, TaskItemsChangedNotification,
    TaskStatus, ThreadOrg, ThreadsFindParams, ThreadsFindResult,
};
use serde_json::Value;

fn thread(id: &str, project: &str, updated: &str) -> ThreadSummary {
    ThreadSummary {
        id: id.to_string(),
        project_id: project.to_string(),
        title: format!("Thread {id}"),
        provider: ProviderInstance {
            kind: "codex".to_string(),
            instance: "default".to_string(),
        },
        model: None,
        effort: None,
        permission_mode: koko_protocol::composer::PermissionMode::Supervised,
        cwd: String::new(),
        worktree: None,
        provider_session_id: None,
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
    }
}

fn project(id: &str, name: &str) -> ProjectDetail {
    serde_json::from_value(serde_json::json!({
        "id": id, "name": name, "path": format!("/{id}"), "is_git": true
    }))
    .unwrap()
}

#[test]
fn activity_groups_snooze_settle_and_stable_working() {
    let now = parse_rfc3339_ms("2026-12-19T12:00:00Z").unwrap();
    let projects = vec![project("p1", "Alpha")];
    let mut waiting = thread("t-wait", "p1", "2026-12-19T11:00:00Z");
    waiting.status = ThreadStatus::AwaitingApproval;
    let mut run_a = thread("t-run-a", "p1", "2026-12-19T10:00:00Z");
    run_a.status = ThreadStatus::Running;
    let mut run_b = thread("t-run-b", "p1", "2026-12-19T11:30:00Z");
    run_b.status = ThreadStatus::Running;
    let mut snoozed = thread("t-snooze", "p1", "2026-12-19T11:45:00Z");
    snoozed.status = ThreadStatus::Running;
    let mut settled = thread("t-old", "p1", "2026-12-01T00:00:00Z");
    settled.older_at = Some("2026-12-10T00:00:00Z".to_string());
    let recent = thread("t-recent", "p1", "2026-12-19T09:00:00Z");
    // Daemon order: run_a before run_b despite run_b newer.
    let threads = vec![waiting, run_a, run_b, snoozed, settled, recent];
    let mut org = HashMap::new();
    org.insert(
        "t-snooze".to_string(),
        ThreadOrg {
            id: "t-snooze".to_string(),
            snoozed_until: Some("2026-12-20T09:00:00Z".to_string()),
            ..Default::default()
        },
    );
    let (activity, unread) = (HashMap::new(), HashSet::new());
    let rows = build_activity_rows(&ActivityInput {
        projects: &projects,
        threads: &threads,
        org: &org,
        activity: &activity,
        selected_id: None,
        unread: &unread,
        tag: None,
        now_ms: now,
    });
    let labels: Vec<String> = rows
        .iter()
        .map(|r| match r {
            ActivityRow::Group { group, .. } => group.label().to_string(),
            ActivityRow::Thread { id, .. } => id.clone(),
        })
        .collect();
    assert_eq!(
        labels,
        [
            "Needs attention",
            "t-wait",
            "Working",
            "t-run-a",
            "t-run-b",
            "Recent",
            "t-recent",
            "Snoozed",
            "t-snooze",
            "Settled",
            "t-old",
        ]
    );
    // Past-deadline snooze has woken.
    let mut woke = org["t-snooze"].clone();
    woke.snoozed_until = Some("2026-12-19T11:00:00Z".to_string());
    assert!(!is_snoozed(Some(&woke), now));
}

#[test]
fn settle_refusals_and_org_effects() {
    let mut t = thread("t1", "p1", "2026-12-19T00:00:00Z");
    assert!(settle_refusal(&t, None).is_ok());
    t.status = ThreadStatus::Running;
    assert_eq!(settle_refusal(&t, None), Err(SettleRefusal::Running));
    t.status = ThreadStatus::Idle;
    t.coordinator_project_id = Some("p1".to_string());
    assert_eq!(settle_refusal(&t, None), Err(SettleRefusal::Coordinator));

    let settle = org_effect("t1", OrgAction::Settle, None).unwrap();
    assert_eq!(settle.method, "threads.update");
    assert_eq!(settle.params["settle"], true);
    let wake = org_effect("t1", OrgAction::Wake, None).unwrap();
    assert_eq!(wake.params["snoozed_until"], Value::Null);
    assert_eq!(wake.params["snooze_indefinitely"], false);
    let tags = org_effect(
        "t1",
        OrgAction::SetTags(vec![" Urgent ".to_string(), "urgent".to_string()]),
        None,
    )
    .unwrap();
    assert_eq!(tags.params["tags"], serde_json::json!(["Urgent"]));
    assert!(org_effect("t1", OrgAction::SnoozeUntil, None).is_none());
}

#[test]
fn multi_folder_listing_and_draft_problems() {
    let mut p = project("p1", "Group");
    p.kind = ProjectKind::Group;
    p.members = vec![
        ProjectMember {
            path: ".".to_string(),
            name: "Group".to_string(),
            status: MemberStatus::Ok,
        },
        ProjectMember {
            path: "api".to_string(),
            name: "api".to_string(),
            status: MemberStatus::Ok,
        },
    ];
    p.roots = vec![ProjectRoot {
        id: "r1".to_string(),
        alias: "docs".to_string(),
        path: "/docs".to_string(),
        is_git: false,
        git_top_level: None,
        access: RootAccess::ReadOnly,
        status: MemberStatus::Ok,
    }];
    let folders = project_folders(&p);
    assert_eq!(folders.len(), 3);
    assert_eq!(folders[1].path, "/p1/api");
    assert_eq!(folders[2].kind, FolderKind::Root);
    // Narrowing: project grant caps thread access; removed
    // root falls to read-only.
    assert_eq!(
        effective_root_access(RootAccess::ReadWrite, &p, "r1"),
        RootAccess::ReadOnly
    );
    assert_eq!(
        effective_root_access(RootAccess::ReadWrite, &p, "gone"),
        RootAccess::ReadOnly
    );

    let drafts = vec![
        RootDraft {
            id: None,
            path: "/a".to_string(),
            alias: Some("Docs".to_string()),
            access: RootAccess::ReadOnly,
        },
        RootDraft {
            id: None,
            path: "relative".to_string(),
            alias: Some("docs".to_string()),
            access: RootAccess::ReadOnly,
        },
    ];
    let kinds: Vec<RootProblemKind> = root_draft_problems(&drafts)
        .into_iter()
        .map(|(_, p)| p.kind)
        .collect();
    assert!(kinds.contains(&RootProblemKind::AliasTaken));
    assert!(kinds.contains(&RootProblemKind::NotAbsolute));
}

#[test]
fn group_from_scan_needs_new_folder_and_two_members() {
    let scan: ProjectsScanReposResult = serde_json::from_value(serde_json::json!({
        "path": "/home/u/group", "name": "group", "is_git": false,
        "candidates": [
            {"path": "web", "name": "web"},
            {"path": "api", "name": "api"},
            {"path": "api/vendor", "name": "vendor", "submodule_of": "api"}
        ]
    }))
    .unwrap();
    assert!(scan_can_create_group(&scan));
    // Scan order wins (primary first); submodules and stale
    // selections never become members.
    let selected = vec![
        "api".to_string(),
        "api/vendor".to_string(),
        "gone".to_string(),
        "web".to_string(),
    ];
    let params = group_add_params(&scan, &selected).unwrap();
    assert_eq!(params.path, "/home/u/group");
    assert_eq!(params.kind, Some(ProjectKind::Group));
    assert_eq!(params.members, Some(vec!["web".into(), "api".into()]));
    // Fewer than two members cannot create a group.
    assert!(group_add_params(&scan, &["web".to_string()]).is_none());
    // An existing project folder cannot be converted: the
    // wire has no kind change for it.
    let mut existing = scan;
    existing.existing_project_id = Some("p1".to_string());
    assert!(!scan_can_create_group(&existing));
    assert!(group_add_params(&existing, &selected).is_none());
}

#[test]
fn palette_tabs_and_history_paging_dedupe() {
    assert!(palette_params(PaletteTab::Archived, " x ").archived_only);
    assert!(palette_params(PaletteTab::All, "").include_archived);
    assert!(!palette_params(PaletteTab::Active, "").include_archived);

    let mut state = HistorySearchState::default();
    let first = state.start(palette_params(PaletteTab::All, "bug")).unwrap();
    assert_eq!(first.method, "threads.search");
    let page = |ids: &[&str], cursor: Option<&str>| koko_protocol::projects::HistorySearchResult {
        threads: ids
            .iter()
            .map(|id| koko_protocol::model::ThreadSearchHit {
                thread: thread(id, "p1", "2026-12-19T00:00:00Z"),
                snippet: None,
                matched_at: None,
            })
            .collect(),
        next_cursor: cursor.map(str::to_string),
    };
    assert_eq!(state.fold_page(&page(&["a", "b"], Some("c1"))), ["a", "b"]);
    let next = state.next_page().unwrap();
    assert_eq!(next.params["cursor"], "c1");
    assert!(state.next_page().is_none(), "one page in flight");
    assert_eq!(state.fold_page(&page(&["b", "c"], None)), ["c"]);
    assert!(state.next_page().is_none(), "no cursor, no page");
}

#[test]
fn git_log_paging_appends_dedupes_and_drops_stale() {
    let page = |hashes: &[&str], has_more: bool| GitLogResult {
        commits: hashes
            .iter()
            .map(|h| GitLogEntry {
                hash: (*h).to_string(),
                ..GitLogEntry::default()
            })
            .collect(),
        branch: Some("main".to_string()),
        has_more,
    };
    let mut state = ProjectsState::default();
    // No recorded params: a legacy first page offers no
    // next page rather than fetching the wrong query.
    state.fold_git_log("t1".to_string(), page(&["a", "b"], true));
    assert!(state.git_log_next_page().is_none());

    let first = state
        .begin_git_log(GitLogParams {
            thread_id: "t1".to_string(),
            limit: Some(2),
            offset: None,
            all_branches: true,
            query: Some("fix".to_string()),
        })
        .unwrap();
    assert_eq!(first.method, "git.log");
    assert!(first.params.get("offset").is_none());
    assert!(state.git_log_next_page().is_none(), "page in flight");
    // Legacy first-page fold seeds paging for the same
    // thread; the graph keeps the query for page two.
    state.fold_git_log("t1".to_string(), page(&["a", "b"], true));
    let next = state.git_log_next_page().unwrap();
    assert_eq!(next.params["offset"], 2);
    assert_eq!(next.params["query"], "fix");
    assert!(state.git_log_next_page().is_none(), "one page in flight");
    // A commit landed between pages: offset shifted, the
    // page repeats "b"; dedupe keeps one copy, and the
    // next offset advances by the raw page size.
    assert!(state.fold_git_log_page("t1".to_string(), 2, page(&["b", "c"], true)));
    let hashes: Vec<&str> = state
        .git_log
        .as_ref()
        .unwrap()
        .1
        .commits
        .iter()
        .map(|c| c.hash.as_str())
        .collect();
    assert_eq!(hashes, ["a", "b", "c"]);
    // Stale pages drop: wrong offset, wrong thread.
    assert!(!state.fold_git_log_page("t1".to_string(), 2, page(&["x"], true)));
    assert!(!state.fold_git_log_page("t2".to_string(), 4, page(&["x"], true)));
    // Failure keeps has_more so the same page retries.
    let retry = state.git_log_next_page().unwrap();
    assert_eq!(retry.params["offset"], 4);
    state.git_log_page_failed();
    assert_eq!(state.git_log_next_page().unwrap().params["offset"], 4);
    // Last page: has_more clears, no further page.
    assert!(state.fold_git_log_page("t1".to_string(), 4, page(&["d"], false)));
    assert!(state.git_log_next_page().is_none());
    assert!(!state.git_log.as_ref().unwrap().1.has_more);
    // Empty page claiming more stops paging (no spin).
    let mut graph = GitLogState::default();
    graph
        .start(GitLogParams {
            thread_id: "t1".to_string(),
            limit: None,
            offset: None,
            all_branches: false,
            query: None,
        })
        .unwrap();
    assert!(graph.fold_page(page(&[], true), 0));
    assert!(graph.next_page().is_none());
    // A restarted search clears has_more until its first
    // page folds: failing that page offers no next page at
    // the previous graph's offset under the new query.
    assert!(!graph.fold_page(page(&["a"], true), 0));
    graph
        .start(GitLogParams {
            thread_id: "t1".to_string(),
            limit: None,
            offset: None,
            all_branches: false,
            query: Some("new".to_string()),
        })
        .unwrap();
    assert!(graph.fold_page(page(&["a", "b"], true), 0));
    assert!(graph.has_more);
    graph
        .start(GitLogParams {
            thread_id: "t1".to_string(),
            limit: None,
            offset: None,
            all_branches: false,
            query: Some("other".to_string()),
        })
        .unwrap();
    assert!(!graph.has_more);
    graph.fail();
    assert!(graph.next_page().is_none());
}

#[test]
fn find_paging_appends_dedupes_and_drops_stale() {
    let hit = |seq: i64| {
        serde_json::json!({"seq": seq, "part": "message",
            "item_id": format!("m{seq}"), "offset": 0, "length": 1,
            "snippet": "x"})
    };
    let page = |seqs: &[i64], truncated: bool| -> ThreadsFindResult {
        serde_json::from_value(serde_json::json!({
            "hits": seqs.iter().map(|s| hit(*s)).collect::<Vec<_>>(),
            "truncated": truncated, "total": 5, "through_seq": 9
        }))
        .unwrap()
    };
    let mut find = FindState::default();
    assert!(find.next_page().is_none(), "no search started");
    let first = find
        .start(ThreadsFindParams {
            thread_id: "t1".to_string(),
            query: "x".to_string(),
            case_sensitive: None,
            limit: Some(2),
            offset: None,
            from_at: None,
            to_at: None,
        })
        .unwrap();
    assert_eq!(first.method, "threads.find");
    assert!(first.params.get("offset").is_none());
    assert!(find.fold_page(&page(&[1, 2], true), 0));
    let next = find.next_page().unwrap();
    assert_eq!(next.params["offset"], 2);
    assert_eq!(next.params["query"], "x");
    assert!(find.next_page().is_none(), "one page in flight");
    // Offset shift repeats hit 2; dedupe on append.
    assert!(find.fold_page(&page(&[2, 3], true), 2));
    let seqs: Vec<i64> = find.hits.iter().map(|h| h.seq).collect();
    assert_eq!(seqs, [1, 2, 3]);
    assert_eq!(find.loaded, 4, "raw count drives the offset");
    // Duplicate/stale page at an old offset drops whole.
    assert!(!find.fold_page(&page(&[4, 5], false), 2));
    assert_eq!(find.hits.len(), 3);
    // Failure retries the same offset.
    find.next_page().unwrap();
    find.fail();
    assert_eq!(find.next_page().unwrap().params["offset"], 4);
    assert!(find.fold_page(&page(&[5], false), 4));
    assert!(find.next_page().is_none(), "total reached");
    // A restarted search expects offset 0 again; a late
    // page from the old search drops.
    find.start(ThreadsFindParams {
        thread_id: "t1".to_string(),
        query: "y".to_string(),
        case_sensitive: None,
        limit: Some(2),
        offset: None,
        from_at: None,
        to_at: None,
    })
    .unwrap();
    assert!(!find.fold_page(&page(&[7], false), 4));
    assert!(find.fold_page(&page(&[7], false), 0));
    assert_eq!(find.hits.len(), 1, "first page replaces");
}

#[test]
fn history_paging_ignores_late_page_and_retries_after_failure() {
    let mut state = HistorySearchState::default();
    state.start(palette_params(PaletteTab::All, "bug")).unwrap();
    let page = |ids: &[&str], cursor: Option<&str>| koko_protocol::projects::HistorySearchResult {
        threads: ids
            .iter()
            .map(|id| koko_protocol::model::ThreadSearchHit {
                thread: thread(id, "p1", "2026-12-19T00:00:00Z"),
                snippet: None,
                matched_at: None,
            })
            .collect(),
        next_cursor: cursor.map(str::to_string),
    };
    assert_eq!(state.fold_page(&page(&["a"], Some("c1"))), ["a"]);
    // Duplicate answer with nothing in flight: cursor and
    // hits do not rewind.
    assert_eq!(
        state.fold_page(&page(&["z"], Some("c0"))),
        Vec::<String>::new()
    );
    assert_eq!(state.next_cursor.as_deref(), Some("c1"));
    // Failed page keeps the cursor for retry.
    state.next_page().unwrap();
    state.fail();
    assert_eq!(state.next_page().unwrap().params["cursor"], "c1");
    assert_eq!(state.fold_page(&page(&["a", "b"], None)), ["b"]);
    assert!(state.next_page().is_none());
}

#[test]
fn find_paging_and_graph_clamps() {
    let mut find = FindState::default();
    let hit = |seq: i64| {
        serde_json::json!({"seq": seq, "part": "message",
            "item_id": format!("m{seq}"), "offset": 0, "length": 1,
            "snippet": "x"})
    };
    let result: ThreadsFindResult = serde_json::from_value(serde_json::json!({
        "hits": [hit(1), hit(2)], "truncated": true, "total": 900,
        "through_seq": 1
    }))
    .unwrap();
    find.fold(&result, 498);
    assert_eq!(find.next_offset(), Some(500));
    assert_eq!(find.count_label(), "500 of 900");
    // An empty page cannot advance the offset: paging
    // stops instead of refetching it forever.
    let empty: ThreadsFindResult = serde_json::from_value(serde_json::json!({
        "hits": [], "truncated": true, "total": 900, "through_seq": 1
    }))
    .unwrap();
    find.fold(&empty, 500);
    assert_eq!(find.next_offset(), None);

    let entries: Vec<GitLogEntry> = serde_json::from_value(serde_json::json!([
        {"hash": "abcdef012345", "subject": "merge", "author": "Ada",
         "date": "2026-12-19", "parents": ["a", "b"],
         "lane": 99, "incoming": [0, 99], "lane_count": 2, "is_head": true},
        {"hash": "1234567890ab", "subject": "side", "lane": 1,
         "through": [0], "lane_count": 3}
    ]))
    .unwrap();
    let rows = graph_rows(&entries);
    assert_eq!(rows[0].hash, "abcdef012345");
    assert_eq!(rows[0].short_hash, "abcdef01");
    assert_eq!(rows[0].date, "2026-12-19");
    assert!(rows[0].is_merge && rows[0].is_head);
    assert_eq!(rows[0].lane_count, 2, "malformed lane must not widen");
    assert!(rows[0].lane < rows[0].lane_count);
    assert_eq!(rows[0].incoming, [0]);
    // Lane strip: own lane dotted, crossing lanes ruled,
    // untouched lanes blank (trailing blanks trimmed).
    assert_eq!(graph_lane_glyphs(&rows[0]), "│ ●");
    assert_eq!(graph_lane_glyphs(&rows[1]), "│ ●");
    let solo = graph_rows(&[GitLogEntry {
        hash: "abc".to_string(),
        ..GitLogEntry::default()
    }]);
    assert_eq!(graph_lane_glyphs(&solo[0]), "●");
    // Padded subject/author/date trim like hash/refs do.
    let padded = graph_rows(&[GitLogEntry {
        hash: " abc ".to_string(),
        subject: "  fix thing  ".to_string(),
        author: " Ada ".to_string(),
        date: " 2026-12-19 ".to_string(),
        ..GitLogEntry::default()
    }]);
    assert_eq!(padded[0].subject, "fix thing");
    assert_eq!(padded[0].author, "Ada");
    assert_eq!(padded[0].date, "2026-12-19");
}

fn schedule(id: &str, name: &str) -> Schedule {
    serde_json::from_value(serde_json::json!({
        "id": id, "name": name, "prompt": "p", "project_id": "p1",
        "provider": {"kind": "codex", "instance": "default"},
        "machine": {"kind": "home"},
        "timing": {"kind": "daily", "time": "09:00"},
        "enabled": true, "next_run_at": "2026-12-20T09:00:00Z"
    }))
    .unwrap()
}

#[test]
fn schedule_status_order_labels_and_draft_checks() {
    let active = schedule("s1", "Active");
    let mut paused = schedule("s2", "Paused");
    paused.paused_reason = Some("permission blocks".to_string());
    let mut repo = schedule("s3", "Shared");
    repo.repo = Some(koko_protocol::projects::ScheduleRepoSource {
        key: "k".to_string(),
        content_hash: "h".to_string(),
        approved_hash: None,
        retired_at: None,
        problem: None,
    });
    let mut off = schedule("s4", "Off");
    off.enabled = false;
    assert_eq!(schedule_status(&repo), ScheduleStatus::NeedsApproval);
    let all = [active, paused, repo, off];
    let mut refs: Vec<&Schedule> = all.iter().collect();
    sort_schedules(&mut refs);
    let ids: Vec<&str> = refs.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["s3", "s2", "s1", "s4"]);

    assert_eq!(
        timing_label(&ScheduleTiming::Weekly {
            days: vec![1, 3],
            time: "08:30".to_string()
        }),
        "Mon Wed 08:30"
    );
    let draft = ScheduleDraft {
        name: String::new(),
        prompt: String::new(),
        pre_run_check: None,
        script: None,
        project_id: String::new(),
        provider: ProviderInstance::default(),
        model: None,
        effort: None,
        permission_mode: None,
        machine: ScheduleMachine::Home,
        timing: ScheduleTiming::Weekly {
            days: vec![],
            time: "25:00".to_string(),
        },
        time_zone: String::new(),
        thread_policy: ScheduleThreadPolicy::NewEach,
        delivery: koko_protocol::projects::ScheduleDelivery::Queue,
        missed: ScheduleMissed::RunOnce,
        enabled: true,
    };
    assert_eq!(schedule_draft_problems(&draft).len(), 5);
    assert_eq!(schedule_templates().len(), 3);
}

#[test]
fn notes_tasks_sorting_and_state_folds() {
    let note = |id: &str, pinned: bool, updated: &str| -> NoteSummary {
        serde_json::from_value(serde_json::json!({
            "id": id, "scope": "global", "title": id, "preview": "",
            "pinned": pinned, "updated_at": updated
        }))
        .unwrap()
    };
    let notes = [
        note("n1", false, "2026-12-19T00:00:00Z"),
        note("n2", true, "2026-12-01T00:00:00Z"),
    ];
    let mut refs: Vec<&NoteSummary> = notes.iter().collect();
    sort_notes(&mut refs, DeletedNotes::Exclude);
    assert_eq!(refs[0].id, "n2", "pinned gallery first");

    let mut state = ProjectsState::default();
    state.fold_schedules(vec![schedule("s1", "One")]);
    state.fold_schedule_changed(SchedulesChangedNotification {
        schedule: Some(schedule("s1", "Renamed")),
        deleted_id: None,
        attention: Some("paused".to_string()),
    });
    assert_eq!(state.schedules.len(), 1);
    assert_eq!(state.schedules[0].name, "Renamed");
    state.fold_schedule_changed(SchedulesChangedNotification {
        schedule: None,
        deleted_id: Some("s1".to_string()),
        attention: None,
    });
    assert_eq!(state.schedules.len(), 0);

    let task: TaskItem = serde_json::from_value(serde_json::json!({
        "id": "k1", "key": "ADE-1", "scope": "global", "title": "Do",
        "status": "todo", "rank": 2.0
    }))
    .unwrap();
    state.fold_tasks(vec![task]);
    assert_eq!(tasks_in_column(&state.tasks, TaskStatus::Todo).len(), 1);
    assert!(!task_is_live(&state.tasks[0]));
}

#[test]
fn notes_in_scope_filters_scope_project_and_deleted() {
    use koko_protocol::projects::NoteScope;
    let note = |id: &str, extra: Value| -> NoteSummary {
        let mut value = serde_json::json!({
            "id": id, "scope": "global", "title": id, "preview": ""
        });
        value
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        serde_json::from_value(value).unwrap()
    };
    let notes = vec![
        note("g1", serde_json::json!({})),
        note(
            "p1-note",
            serde_json::json!({ "scope": "project", "project_id": "p1" }),
        ),
        note(
            "p2-note",
            serde_json::json!({ "scope": "project", "project_id": "p2" }),
        ),
        note("orphan", serde_json::json!({ "scope": "project" })),
        note(
            "gone",
            serde_json::json!({ "deleted_at": "2026-12-19T00:00:00Z" }),
        ),
    ];
    let ids = |scope, project| -> Vec<&str> {
        notes_in_scope(&notes, scope, project)
            .iter()
            .map(|n| n.id.as_str())
            .collect()
    };
    assert_eq!(ids(NoteScope::Global, None), ["g1"]);
    assert_eq!(ids(NoteScope::Project, Some("p1")), ["p1-note"]);
    // No project named: only project notes without one match.
    assert_eq!(ids(NoteScope::Project, None), ["orphan"]);
    assert_eq!(ids(NoteScope::Thread, None), [] as [&str; 0]);
}

#[test]
fn snooze_woke_unseen_tracks_the_recorded_wake() {
    let org = ThreadOrg {
        id: "t1".to_string(),
        snooze_woke_at: Some("2026-12-20T00:00:00Z".to_string()),
        ..ThreadOrg::default()
    };
    assert!(snooze_woke_unseen(Some(&org), None));
    assert!(snooze_woke_unseen(Some(&org), Some("2026-12-19T00:00:00Z")));
    assert!(!snooze_woke_unseen(
        Some(&org),
        Some("2026-12-20T00:00:00Z")
    ));
    assert!(!snooze_woke_unseen(None, None));
    assert!(!snooze_woke_unseen(Some(&ThreadOrg::default()), None));
}

#[test]
fn empty_projects_and_tag_counts() {
    let projects = vec![project("p1", "Alpha"), project("p2", "Beta")];
    let threads = vec![thread("t1", "p1", "2026-12-19T00:00:00Z")];
    assert_eq!(
        empty_project_ids(&projects, &threads),
        HashSet::from(["p2".to_string()])
    );

    let mut org = HashMap::new();
    org.insert(
        "t1".to_string(),
        ThreadOrg {
            tags: vec!["Urgent".to_string(), "bug".to_string()],
            ..Default::default()
        },
    );
    org.insert(
        "t2".to_string(),
        ThreadOrg {
            tags: vec!["urgent".to_string()],
            ..Default::default()
        },
    );
    assert_eq!(tag_counts(&org)[0], ("Urgent".to_string(), 2));
}

#[test]
fn mountable_project_schedule_search_rows() {
    let now = parse_rfc3339_ms("2026-12-19T12:00:00Z").unwrap();
    let projects = vec![project("p1", "Alpha"), project("p2", "Beta")];
    let mut waiting = thread("t1", "p1", "2026-12-19T11:00:00Z");
    waiting.status = ThreadStatus::AwaitingApproval;
    let mut archived = thread("t2", "p1", "2026-12-01T00:00:00Z");
    archived.status = ThreadStatus::Archived;
    let threads = vec![waiting.clone(), archived.clone()];
    let mut org = HashMap::new();
    org.insert(
        "t1".to_string(),
        ThreadOrg {
            id: "t1".to_string(),
            tags: vec!["urgent".to_string()],
            ..Default::default()
        },
    );
    let rows = project_rows(
        &projects,
        &threads,
        &org,
        &HashMap::new(),
        &HashSet::new(),
        now,
    );
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].thread_count, rows[0].attention_count), (1, 1));
    assert!(rows[1].empty);

    let mut state = ProjectsState::default();
    state.fold_projects(projects.clone());
    let mut paused = schedule("s2", "Paused");
    paused.paused_reason = Some("permission blocks".to_string());
    state.fold_schedules(vec![schedule("s1", "Active"), paused]);
    let srows = schedule_rows(&state);
    assert_eq!(srows[0].id, "s2", "paused wants a decision first");
    assert_eq!(srows[0].project_name, "Alpha");
    assert_eq!(srows[0].reason.as_deref(), Some("permission blocks"));
    assert!(srows.iter().all(|r| r.actionable));

    let hits = vec![
        ThreadSearchHit {
            thread: waiting,
            snippet: Some("..hit..".to_string()),
            matched_at: Some("2026-12-19T11:00:00Z".to_string()),
        },
        ThreadSearchHit {
            thread: archived,
            snippet: None,
            matched_at: None,
        },
    ];
    let qrows = search_rows(&hits, &projects, &org, 0);
    assert_eq!(qrows[0].project_name, "Alpha");
    assert_eq!(qrows[0].tags, vec!["urgent"]);
    assert!(qrows[0].selected && !qrows[0].archived);
    assert!(qrows[1].archived && !qrows[1].selected);
    assert!(
        search_rows(&hits, &projects, &org, 99)
            .iter()
            .all(|r| !r.selected)
    );
}

#[test]
fn graph_clamps_extreme_lane_geometry() {
    let entry = |lane: u32, lane_count: u32| GitLogEntry {
        hash: "0123456789abcdef".to_string(),
        lane,
        lane_count,
        ..GitLogEntry::default()
    };
    // Declared width beyond the display cap clamps to the
    // cap; the own lane and crossing lanes clamp inside it,
    // deduped and sorted.
    let mut wide = entry(50, 100);
    wide.incoming = vec![31, 3, 3, 32, 0];
    wide.parents = vec!["a".into(), "b".into(), "c".into()];
    let rows = graph_rows(&[wide]);
    assert_eq!(rows[0].lane_count, MAX_GRAPH_LANES);
    assert_eq!(rows[0].lane, MAX_GRAPH_LANES - 1);
    assert_eq!(rows[0].incoming, [0, 3, 31]);
    assert!(rows[0].is_merge, "three parents is a merge");
    // No declared width: just the own lane, however far out
    // the daemon claims it sits — even at the u32 edge,
    // where lane+1 must not overflow.
    assert_eq!(graph_rows(&[entry(5, 0)])[0].lane_count, 6);
    let edge = graph_rows(&[entry(u32::MAX, 0)]);
    assert_eq!(edge[0].lane_count, MAX_GRAPH_LANES);
    assert_eq!(edge[0].lane, MAX_GRAPH_LANES - 1);
    // One parent is not a merge; short hashes stay whole
    // and the short form counts chars, not bytes.
    let mut single = entry(0, 1);
    single.parents = vec!["a".into()];
    single.hash = "éééééééééé".to_string();
    let rows = graph_rows(&[single]);
    assert!(!rows[0].is_merge);
    // The same parent twice (any padding) plus a blank one
    // is still one parent, not a merge.
    let mut dup = entry(0, 1);
    dup.parents = vec!["a".into(), " a ".into(), "  ".into()];
    assert!(!graph_rows(&[dup])[0].is_merge);
    assert_eq!(rows[0].short_hash, "éééééééé");
    // Glyph strip: blank lanes keep their slot (leading
    // blanks included), outgoing-only lanes rule, and the
    // own lane dots even when also listed as through.
    let mut gapped = entry(2, 4);
    gapped.outgoing = vec![0];
    gapped.through = vec![2];
    assert_eq!(graph_lane_glyphs(&graph_rows(&[gapped])[0]), "│   ●");
    let mut left = entry(0, 3);
    left.incoming = vec![2];
    assert_eq!(graph_lane_glyphs(&graph_rows(&[left])[0]), "●   │");
    // Padding is not part of the hash or a ref label; blank
    // refs drop and duplicates collapse.
    let mut padded = entry(0, 1);
    padded.hash = " 0123456789abcdef ".to_string();
    padded.refs = vec![
        " main ".into(),
        String::new(),
        "main".into(),
        "v1".into(),
        "  ".into(),
    ];
    let rows = graph_rows(&[padded]);
    assert_eq!(rows[0].hash, "0123456789abcdef");
    assert_eq!(rows[0].short_hash, "01234567");
    assert_eq!(rows[0].refs, ["main", "v1"]);
}

fn repo_source(content_hash: &str, approved_hash: Option<&str>) -> ScheduleRepoSource {
    ScheduleRepoSource {
        key: "k".to_string(),
        content_hash: content_hash.to_string(),
        approved_hash: approved_hash.map(str::to_string),
        retired_at: None,
        problem: None,
    }
}

#[test]
fn schedule_status_precedence() {
    let mut s = schedule("s1", "S");
    assert_eq!(schedule_status(&s), ScheduleStatus::Active);
    // Waiting loses to off, off loses to paused.
    s.waiting_reason = Some("busy".to_string());
    assert_eq!(schedule_status(&s), ScheduleStatus::Waiting);
    s.enabled = false;
    assert_eq!(schedule_status(&s), ScheduleStatus::Off);
    s.paused_reason = Some("permission".to_string());
    assert_eq!(schedule_status(&s), ScheduleStatus::Paused);
    // An unapproved proposal beats paused; approving the
    // exact hash falls through to paused again.
    s.proposal = Some(ScheduleProposal {
        thread_id: "t1".to_string(),
        proposed_at: "2026-12-19T00:00:00Z".to_string(),
        revision: 1,
        content_hash: "h2".to_string(),
        approved_hash: Some("h1".to_string()),
    });
    assert_eq!(schedule_status(&s), ScheduleStatus::NeedsApproval);
    s.proposal.as_mut().unwrap().approved_hash = Some("h2".to_string());
    assert_eq!(schedule_status(&s), ScheduleStatus::Paused);
    // Repo gates beat everything below them: changed and
    // pending need approval, empty hash is invalid, retired
    // wins even over an approved hash.
    s.repo = Some(repo_source("h2", Some("h1")));
    assert_eq!(schedule_status(&s), ScheduleStatus::NeedsApproval);
    s.repo = Some(repo_source("h2", None));
    assert_eq!(schedule_status(&s), ScheduleStatus::NeedsApproval);
    s.repo = Some(repo_source("", None));
    assert_eq!(schedule_status(&s), ScheduleStatus::Invalid);
    let mut retired = repo_source("h2", Some("h2"));
    retired.retired_at = Some("2026-12-01T00:00:00Z".to_string());
    s.repo = Some(retired);
    assert_eq!(schedule_status(&s), ScheduleStatus::Retired);
    // Approved repo source falls through to the local state.
    s.repo = Some(repo_source("h2", Some("h2")));
    assert_eq!(schedule_status(&s), ScheduleStatus::Paused);
    // A moved kept thread waits even with no waiting reason.
    let mut moved = schedule("s2", "Moved");
    moved.moved_thread = Some(MovedThreadTarget {
        thread_id: "t9".to_string(),
        machine_id: "m2".to_string(),
        machine_name: "laptop".to_string(),
    });
    assert_eq!(schedule_status(&moved), ScheduleStatus::Waiting);
    // Wire labels are stable for every status.
    for (status, label) in [
        (ScheduleStatus::Active, "active"),
        (ScheduleStatus::Waiting, "waiting"),
        (ScheduleStatus::Paused, "paused"),
        (ScheduleStatus::Off, "off"),
        (ScheduleStatus::NeedsApproval, "needs-approval"),
        (ScheduleStatus::Invalid, "invalid"),
        (ScheduleStatus::Retired, "retired"),
    ] {
        assert_eq!(status.as_str(), label);
    }
}

#[test]
fn timing_labels_cover_every_kind() {
    assert_eq!(
        timing_label(&ScheduleTiming::Once {
            at: "2026-12-25T09:00:00Z".to_string()
        }),
        "Once 2026-12-25T09:00:00Z"
    );
    let every = |hours| ScheduleTiming::EveryHours {
        hours,
        from: "2026-12-19T00:00:00Z".to_string(),
    };
    assert_eq!(timing_label(&every(1)), "Every hour");
    assert_eq!(timing_label(&every(6)), "Every 6 hours");
    assert_eq!(
        timing_label(&ScheduleTiming::AfterFinish { minutes: 45 }),
        "45 min after each run finishes"
    );
    assert_eq!(
        timing_label(&ScheduleTiming::Daily {
            time: "23:59".to_string()
        }),
        "Daily 23:59"
    );
    // Sunday is day 0; out-of-range days drop instead of
    // panicking or inventing a name.
    assert_eq!(
        timing_label(&ScheduleTiming::Weekly {
            days: vec![0, 6, 7, 255],
            time: "08:30".to_string()
        }),
        "Sun Sat 08:30"
    );
    // No valid day at all: no leading-space label.
    assert_eq!(
        timing_label(&ScheduleTiming::Weekly {
            days: vec![9],
            time: "08:30".to_string()
        }),
        "Weekly 08:30"
    );
    assert_eq!(
        timing_label(&ScheduleTiming::Cron {
            expr: "0 9 * * 1".to_string()
        }),
        "Cron 0 9 * * 1"
    );
    assert_eq!(timing_label(&ScheduleTiming::Unknown), "Schedule");
}

fn valid_draft() -> ScheduleDraft {
    ScheduleDraft {
        name: "Check".to_string(),
        prompt: "look".to_string(),
        pre_run_check: None,
        script: None,
        project_id: "p1".to_string(),
        provider: ProviderInstance::default(),
        model: None,
        effort: None,
        permission_mode: None,
        machine: ScheduleMachine::Home,
        timing: ScheduleTiming::Daily {
            time: "09:00".to_string(),
        },
        time_zone: String::new(),
        thread_policy: ScheduleThreadPolicy::NewEach,
        delivery: koko_protocol::projects::ScheduleDelivery::Queue,
        missed: ScheduleMissed::RunOnce,
        enabled: true,
    }
}

#[test]
fn schedule_draft_problem_edges() {
    assert_eq!(schedule_draft_problems(&valid_draft()).len(), 0);
    // A script satisfies the prompt requirement; a
    // whitespace-only script does not.
    let mut draft = valid_draft();
    draft.prompt = "  ".to_string();
    draft.script = Some("make check".to_string());
    assert_eq!(schedule_draft_problems(&draft).len(), 0);
    draft.script = Some("   ".to_string());
    assert_eq!(schedule_draft_problems(&draft).len(), 1);
    // Wall-clock times need exactly HH:MM digits in range;
    // a sign or short field is not a time.
    for bad in ["9:00", "24:00", "09:60", "09:0", "+9:00", "09:+5", "0900"] {
        let mut draft = valid_draft();
        draft.timing = ScheduleTiming::Daily {
            time: bad.to_string(),
        };
        assert_eq!(schedule_draft_problems(&draft).len(), 1, "{bad}");
    }
    for good in ["00:00", "23:59", " 09:00 "] {
        let mut draft = valid_draft();
        draft.timing = ScheduleTiming::Daily {
            time: good.to_string(),
        };
        assert!(schedule_draft_problems(&draft).is_empty(), "{good}");
    }
    // Interval floors and cron field count (extra spacing
    // between fields is fine).
    let mut draft = valid_draft();
    draft.timing = ScheduleTiming::EveryHours {
        hours: 0,
        from: String::new(),
    };
    assert_eq!(schedule_draft_problems(&draft).len(), 1);
    draft.timing = ScheduleTiming::AfterFinish { minutes: 0 };
    assert_eq!(schedule_draft_problems(&draft).len(), 1);
    draft.timing = ScheduleTiming::Cron {
        expr: "0  9 * * 1".to_string(),
    };
    assert_eq!(schedule_draft_problems(&draft).len(), 0);
    draft.timing = ScheduleTiming::Cron {
        expr: "0 9 * *".to_string(),
    };
    assert_eq!(schedule_draft_problems(&draft).len(), 1);
    draft.timing = ScheduleTiming::Cron {
        expr: "0 9 * * 1 extra".to_string(),
    };
    assert_eq!(schedule_draft_problems(&draft).len(), 1);
    // Five fields are not enough: each must be in range.
    // Out-of-range, reversed, zero-step, signed, empty-list,
    // and word fields are refused; lists, ranges, steps,
    // names, and `?` day fields pass.
    for bad in [
        "99 99 99 99 99",
        "60 9 * * 1",
        "0 24 * * 1",
        "0 9 0 * 1",
        "0 9 32 * 1",
        "0 9 * 13 1",
        "0 9 * 0 1",
        "0 9 * * 8",
        "0 9 * * FRI-MON",
        "30-10 9 * * 1",
        "*/0 9 * * 1",
        "*/-5 9 * * 1",
        "+5 9 * * 1",
        "0,,30 9 * * 1",
        "0, 9 * * 1",
        "a b c d e",
        "? 9 * * 1",
        "0 9 * ? 1",
        "0 9 * JANUARY 1",
        "0 9 * * 1/99999999999999999999",
    ] {
        draft.timing = ScheduleTiming::Cron {
            expr: bad.to_string(),
        };
        assert_eq!(schedule_draft_problems(&draft).len(), 1, "{bad}");
    }
    for good in [
        "*/15 9-17 * * MON-FRI",
        "0,30 9 1,15 JAN,JUN *",
        "0 9 ? * 7",
        "0 9 * * sun",
        "0 9 29 2 *",
        "5/10 * * * *",
    ] {
        draft.timing = ScheduleTiming::Cron {
            expr: good.to_string(),
        };
        assert!(schedule_draft_problems(&draft).is_empty(), "{good}");
    }
    // Weekly: an out-of-range day is a problem even beside
    // a valid one; unknown timing cannot be edited here.
    draft.timing = ScheduleTiming::Weekly {
        days: vec![1, 7],
        time: "09:00".to_string(),
    };
    assert_eq!(schedule_draft_problems(&draft).len(), 1);
    draft.timing = ScheduleTiming::Unknown;
    assert_eq!(schedule_draft_problems(&draft).len(), 1);
}

#[test]
fn sort_schedules_tie_breaks() {
    let mut late = schedule("s-late", "beta");
    late.next_run_at = Some("2026-12-21T09:00:00Z".to_string());
    let mut early = schedule("s-early", "Alpha");
    early.next_run_at = Some("2026-12-20T09:00:00Z".to_string());
    let mut unscheduled = schedule("s-none", "zzz");
    unscheduled.next_run_at = None;
    // A blank stamp is no next run, not a dated-but-broken
    // one sorting after every real instant.
    let mut blank = schedule("s-blank", "yyy");
    blank.next_run_at = Some("  ".to_string());
    let mut same_a = schedule("s-b", "same");
    same_a.next_run_at = early.next_run_at.clone();
    let mut same_b = schedule("s-a", "Same");
    same_b.next_run_at = early.next_run_at.clone();
    let mut waiting = schedule("s-wait", "aaa");
    waiting.waiting_reason = Some("busy".to_string());
    let mut invalid = schedule("s-inv", "aaa");
    invalid.repo = Some(repo_source("", None));
    let mut retired = schedule("s-ret", "aaa");
    let mut source = repo_source("h", Some("h"));
    source.retired_at = Some("2026-12-01T00:00:00Z".to_string());
    retired.repo = Some(source);
    let all = [
        late,
        waiting,
        retired,
        same_a,
        blank,
        unscheduled,
        invalid,
        same_b,
        early,
    ];
    let mut refs: Vec<&Schedule> = all.iter().collect();
    sort_schedules(&mut refs);
    let ids: Vec<&str> = refs.iter().map(|s| s.id.as_str()).collect();
    // Invalid ranks with needs-approval; actives order by
    // next run (none first), then case-insensitive name,
    // then id; waiting after active, retired last.
    assert_eq!(
        ids,
        [
            "s-inv", "s-none", "s-blank", "s-early", "s-a", "s-b", "s-late", "s-wait", "s-ret"
        ]
    );
}

#[test]
fn settle_refusal_precedence_and_activity() {
    let activity = |state: Option<&str>, pending: Option<&str>| ThreadActivitySummary {
        thread_id: "t1".to_string(),
        state: state.map(str::to_string),
        active_agents: 0,
        active_processes: 0,
        active_monitors: 0,
        active_children: 0,
        pending_request: pending.map(str::to_string),
        pending_child_request: None,
    };
    let mut t = thread("t1", "p1", "2026-12-19T00:00:00Z");
    // Activity alone refuses: working runs, a pending
    // request waits, monitoring alone settles fine.
    assert_eq!(
        settle_refusal(&t, Some(&activity(Some("working"), None))),
        Err(SettleRefusal::Running)
    );
    assert_eq!(
        settle_refusal(&t, Some(&activity(None, Some("approval")))),
        Err(SettleRefusal::Waiting)
    );
    assert!(settle_refusal(&t, Some(&activity(Some("monitoring"), None))).is_ok());
    // Status refusals outrank activity; archived outranks
    // coordinator, coordinator outranks running, and
    // already-settled is the last word.
    t.status = ThreadStatus::AwaitingApproval;
    assert_eq!(
        settle_refusal(&t, Some(&activity(Some("working"), None))),
        Err(SettleRefusal::Running)
    );
    t.coordinator_project_id = Some("p1".to_string());
    assert_eq!(
        settle_refusal(&t, Some(&activity(Some("working"), None))),
        Err(SettleRefusal::Coordinator)
    );
    t.status = ThreadStatus::Archived;
    assert_eq!(settle_refusal(&t, None), Err(SettleRefusal::Archived));
    let mut settled = thread("t2", "p1", "2026-12-19T00:00:00Z");
    settled.older_at = Some("2026-12-10T00:00:00Z".to_string());
    assert_eq!(
        settle_refusal(&settled, None),
        Err(SettleRefusal::AlreadySettled)
    );
    settled.status = ThreadStatus::Running;
    assert_eq!(
        settle_refusal(&settled, None),
        Err(SettleRefusal::Running),
        "a settled thread that runs again reports running"
    );
}

#[test]
fn org_effects_and_side_chat_folds() {
    let reopen = org_effect("t1", OrgAction::Reopen, None).unwrap();
    assert_eq!(reopen.params["move_out_of_older"], true);
    let never = org_effect("t1", OrgAction::NeverAutoSettle(false), None).unwrap();
    assert_eq!(never.params["keep_out_of_older"], false);
    let snooze = org_effect("t1", OrgAction::SnoozeUntil, Some("2026-12-20T09:00:00Z")).unwrap();
    assert_eq!(snooze.params["snoozed_until"], "2026-12-20T09:00:00Z");
    let indefinite = org_effect("t1", OrgAction::SnoozeIndefinitely, None).unwrap();
    assert_eq!(indefinite.params["snooze_indefinitely"], true);
    assert!(indefinite.params.get("snoozed_until").is_none());
    let promote = org_effect("t1", OrgAction::PromoteSideChat, None).unwrap();
    assert_eq!(promote.params["permission_mode"], "accept-edits");

    // Side chats: only forks marked side_chat from this
    // source, oldest first, id breaking created ties.
    let fork = |source: &str, side: Option<bool>| ThreadOrg {
        forked_from: Some(ForkLineageSummary {
            thread_id: source.to_string(),
            side_chat: side,
            ..ForkLineageSummary::default()
        }),
        ..ThreadOrg::default()
    };
    let threads = vec![
        thread("c2", "p1", "2026-12-19T02:00:00Z"),
        thread("c1", "p1", "2026-12-19T01:00:00Z"),
        thread("plain-fork", "p1", "2026-12-19T00:00:00Z"),
        thread("other-source", "p1", "2026-12-19T00:00:00Z"),
        thread("no-org", "p1", "2026-12-19T00:00:00Z"),
    ];
    let mut org = HashMap::new();
    org.insert("c2".to_string(), fork("t1", Some(true)));
    org.insert("c1".to_string(), fork("t1", Some(true)));
    org.insert("plain-fork".to_string(), fork("t1", None));
    org.insert("other-source".to_string(), fork("t9", Some(true)));
    let ids: Vec<&str> = side_chats_of("t1", &threads, &org)
        .iter()
        .map(|t| t.id.as_str())
        .collect();
    assert_eq!(ids, ["c1", "c2"]);
    assert_eq!(side_chats_of("nobody", &threads, &org).len(), 0);

    // Archived-with children come back sorted, exact
    // parent only.
    let mut org = HashMap::new();
    for (id, parent) in [("b", "p"), ("a", "p"), ("c", "q")] {
        org.insert(
            id.to_string(),
            ThreadOrg {
                archived_with: Some(parent.to_string()),
                ..ThreadOrg::default()
            },
        );
    }
    assert_eq!(archived_with_children("p", &org), ["a", "b"]);
    assert_eq!(archived_with_children("zzz", &org).len(), 0);
}

#[test]
fn notes_load_state_settles_on_answer_or_failure() {
    let mut state = ProjectsState::default();
    assert!(!state.notes_loaded, "no list answer yet");
    assert_eq!(state.notes_error, "");

    // A changed notification is not a list answer.
    state.fold_note_changed(NotesChangedNotification {
        note: None,
        purged_id: Some("gone".to_string()),
    });
    assert!(!state.notes_loaded);

    // Failure settles the load and records the line.
    state.notes_list_failed("daemon gone".to_string());
    assert!(state.notes_loaded);
    assert_eq!(state.notes_error, "daemon gone");

    // An empty list is still an answer and clears the failure.
    state.fold_notes(Vec::new());
    assert!(state.notes_loaded);
    assert_eq!(state.notes_error, "");
    assert_eq!(state.notes.len(), 0);
}

#[test]
fn state_folds_upsert_purge_and_attention() {
    let mut state = ProjectsState::default();
    // Org with no id never lands in the overlay.
    state.fold_thread_org(ThreadOrg::default());
    assert_eq!(state.org.len(), 0);
    state.fold_thread_org(ThreadOrg {
        id: "t1".to_string(),
        tags: vec!["x".to_string()],
        ..ThreadOrg::default()
    });
    assert_eq!(state.org["t1"].tags, ["x"]);

    // Schedule change: delete and upsert in one note both
    // apply; attention sticks until a note replaces it.
    state.fold_schedules(vec![schedule("s1", "One"), schedule("s2", "Two")]);
    state.fold_schedule_changed(SchedulesChangedNotification {
        schedule: Some(schedule("s3", "Three")),
        deleted_id: Some("s1".to_string()),
        attention: Some("paused".to_string()),
    });
    let ids: Vec<&str> = state.schedules.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["s2", "s3"]);
    state.fold_schedule_changed(SchedulesChangedNotification {
        schedule: None,
        deleted_id: Some("gone".to_string()),
        attention: None,
    });
    assert_eq!(state.schedules.len(), 2, "unknown delete is a no-op");
    assert_eq!(state.schedule_attention.as_deref(), Some("paused"));

    // Notes and tasks upsert by id and purge/delete by id;
    // a purge of an unknown id changes nothing.
    let note = |id: &str, title: &str| -> NoteSummary {
        serde_json::from_value(serde_json::json!({
            "id": id, "scope": "global", "title": title, "preview": "",
            "pinned": false, "updated_at": "2026-12-19T00:00:00Z"
        }))
        .unwrap()
    };
    state.fold_notes(vec![note("n1", "One")]);
    state.fold_note_changed(NotesChangedNotification {
        note: Some(note("n1", "Renamed")),
        purged_id: None,
    });
    state.fold_note_changed(NotesChangedNotification {
        note: Some(note("n2", "Two")),
        purged_id: Some("gone".to_string()),
    });
    assert_eq!(state.notes.len(), 2);
    assert_eq!(state.notes[0].title, "Renamed");
    state.fold_note_changed(NotesChangedNotification {
        note: None,
        purged_id: Some("n1".to_string()),
    });
    assert_eq!(state.notes.len(), 1);

    let task = |id: &str, title: &str| -> TaskItem {
        serde_json::from_value(serde_json::json!({
            "id": id, "key": id, "scope": "global", "title": title,
            "status": "todo", "rank": 1.0
        }))
        .unwrap()
    };
    state.fold_tasks(vec![task("k1", "One")]);
    state.fold_task_changed(TaskItemsChangedNotification {
        task: Some(task("k1", "Renamed")),
        deleted_id: None,
    });
    state.fold_task_changed(TaskItemsChangedNotification {
        task: None,
        deleted_id: Some("k1".to_string()),
    });
    assert_eq!(state.tasks.len(), 0);
}

#[test]
fn root_draft_absolute_paths_and_duplicate_conflict_target() {
    let draft = |path: &str, alias: &str| RootDraft {
        id: None,
        path: path.to_string(),
        alias: Some(alias.to_string()),
        access: RootAccess::ReadOnly,
    };
    let kinds = |drafts: &[RootDraft]| -> Vec<RootProblemKind> {
        root_draft_problems(drafts)
            .into_iter()
            .map(|(_, p)| p.kind)
            .collect()
    };
    // Windows drive roots (either separator) and UNC shares are
    // absolute; a drive pattern buried mid-path is not.
    assert_eq!(
        kinds(&[draft("C:\\work\\repo", "a")]),
        [] as [koko_protocol::projects::RootProblemKind; 0]
    );
    assert_eq!(
        kinds(&[draft("d:/work/repo", "a")]),
        [] as [koko_protocol::projects::RootProblemKind; 0]
    );
    assert_eq!(
        kinds(&[draft("\\\\server\\share\\repo", "a")]),
        [] as [koko_protocol::projects::RootProblemKind; 0]
    );
    assert_eq!(
        kinds(&[draft("relative/C:\\repo", "a")]),
        [RootProblemKind::NotAbsolute]
    );
    assert_eq!(
        kinds(&[draft("C:repo", "a")]),
        [RootProblemKind::NotAbsolute],
        "drive-relative is not absolute"
    );
    // Third duplicate still conflicts with the first folder.
    let drafts = vec![
        draft("/first", "Docs"),
        draft("/second", "docs"),
        draft("/third", "DOCS"),
    ];
    let problems = root_draft_problems(&drafts);
    assert_eq!(problems.len(), 2);
    assert!(
        problems
            .iter()
            .all(|(_, p)| p.conflict_path.as_deref() == Some("/first"))
    );
    // Trimmed aliases compare equal; invalid aliases are flagged
    // once and never claim the name.
    let drafts = vec![draft("/a", " docs "), draft("/b", "docs")];
    assert_eq!(kinds(&drafts), [RootProblemKind::AliasTaken]);
    let drafts = vec![draft("/a", "a/b"), draft("/b", "a/b")];
    assert_eq!(
        kinds(&drafts),
        [RootProblemKind::AliasInvalid, RootProblemKind::AliasInvalid]
    );
}

#[test]
fn paging_dedupes_duplicates_inside_one_page() {
    // A malformed/overlapping page can repeat an entry within
    // itself, not only against earlier pages; each pager must
    // keep one copy while the raw count still drives offsets.
    let mut history = HistorySearchState::default();
    history
        .start(palette_params(PaletteTab::All, "bug"))
        .unwrap();
    let page = koko_protocol::projects::HistorySearchResult {
        threads: ["a", "a", "b", "a"]
            .iter()
            .map(|id| koko_protocol::model::ThreadSearchHit {
                thread: thread(id, "p1", "2026-12-19T00:00:00Z"),
                snippet: None,
                matched_at: None,
            })
            .collect(),
        next_cursor: None,
    };
    assert_eq!(history.fold_page(&page), ["a", "b"]);
    assert_eq!(history.hit_ids, ["a", "b"]);

    let hit = |seq: i64| {
        serde_json::json!({"seq": seq, "part": "message",
            "item_id": format!("m{seq}"), "offset": 0, "length": 1,
            "snippet": "x"})
    };
    let mut find = FindState::default();
    let result: ThreadsFindResult = serde_json::from_value(serde_json::json!({
        "hits": [hit(1), hit(1), hit(2)], "truncated": true, "total": 9,
        "through_seq": 2
    }))
    .unwrap();
    find.fold(&result, 0);
    assert_eq!(find.hits.len(), 2);
    assert_eq!(find.loaded, 3, "raw count drives the offset");
    assert_eq!(find.next_offset(), Some(3));

    let mut graph = GitLogState::default();
    graph
        .start(GitLogParams {
            thread_id: "t1".to_string(),
            limit: None,
            offset: None,
            all_branches: false,
            query: None,
        })
        .unwrap();
    let page = GitLogResult {
        commits: ["a", "a", "b"]
            .iter()
            .map(|h| GitLogEntry {
                hash: (*h).to_string(),
                ..GitLogEntry::default()
            })
            .collect(),
        branch: None,
        has_more: true,
    };
    assert!(graph.fold_page(page, 0));
    assert_eq!(graph.commits.len(), 2);
    // Next offset is the raw fetched count, duplicates included.
    assert_eq!(graph.next_page().unwrap().params["offset"], 3);
}

#[test]
fn find_restart_failed_first_page_offers_no_next_page() {
    // Restarting clears the previous total as well as the
    // truncated flag: `loaded < total` alone must not offer
    // the old search's offset under the new query when the
    // first page fails.
    let hit = |seq: i64| {
        serde_json::json!({"seq": seq, "part": "message",
            "item_id": format!("m{seq}"), "offset": 0, "length": 1,
            "snippet": "x"})
    };
    let params = |query: &str| ThreadsFindParams {
        thread_id: "t1".to_string(),
        query: query.to_string(),
        case_sensitive: None,
        limit: Some(2),
        offset: None,
        from_at: None,
        to_at: None,
    };
    let mut find = FindState::default();
    find.start(params("x")).unwrap();
    let page: ThreadsFindResult = serde_json::from_value(serde_json::json!({
        "hits": [hit(1), hit(2)], "truncated": false, "total": 900,
        "through_seq": 2
    }))
    .unwrap();
    assert!(find.fold_page(&page, 0));
    assert_eq!(find.next_offset(), Some(2), "total alone offers more");
    find.start(params("y")).unwrap();
    find.fail();
    assert_eq!(find.next_offset(), None);
    assert!(find.next_page().is_none());
    assert_eq!(find.hits.len(), 2, "previous hits stay visible");
}

#[test]
fn palette_params_and_find_count_label_edges() {
    // Whitespace-only queries are no query; inner spacing of a
    // real query survives trimming.
    assert_eq!(palette_params(PaletteTab::Active, "   ").query, None);
    assert_eq!(
        palette_params(PaletteTab::Active, "  two words ")
            .query
            .as_deref(),
        Some("two words")
    );
    let all = palette_params(PaletteTab::All, "");
    assert!(all.include_archived && !all.archived_only && all.all_projects);
    let archived = palette_params(PaletteTab::Archived, "");
    assert!(archived.archived_only && !archived.include_archived);
    let active = palette_params(PaletteTab::Active, "");
    assert!(!active.archived_only && !active.include_archived);

    let mut find = FindState::default();
    assert_eq!(find.count_label(), "0");
    find.loaded = 3;
    assert_eq!(find.count_label(), "3");
    find.truncated = true;
    assert_eq!(find.count_label(), "3+");
    find.total = Some(9);
    assert_eq!(find.count_label(), "3 of 9", "a known total wins");
    // A total below the loaded count clamps instead of
    // printing more hits than exist.
    find.total = Some(2);
    assert_eq!(find.count_label(), "2 of 2");
    find.loaded = u32::MAX;
    find.total = Some(0);
    assert_eq!(find.count_label(), "0 of 0");
}

#[test]
fn checklist_label_clamps_malformed_counts() {
    let note = |done: u32, total: u32| -> NoteSummary {
        serde_json::from_value(serde_json::json!({
            "id": "n1",
            "scope": "project",
            "title": "Note",
            "checklist": {"done": done, "total": total},
        }))
        .unwrap()
    };
    assert_eq!(checklist_label(&note(0, 0)), "");
    assert_eq!(checklist_label(&note(2, 5)), "2/5");
    assert_eq!(checklist_label(&note(5, 5)), "5/5");
    // A malformed daemon count never renders done > total.
    assert_eq!(checklist_label(&note(7, 5)), "5/5");
    assert_eq!(checklist_label(&note(3, 0)), "");
}

#[test]
fn scan_group_members_selection_edges() {
    let scan: ProjectsScanReposResult = serde_json::from_value(serde_json::json!({
        "path": "/home/u/group", "name": "group", "is_git": false,
        "candidates": [
            {"path": "web", "name": "web"},
            {"path": "api", "name": "api"},
            {"path": "api/vendor", "name": "vendor", "submodule_of": "api"}
        ]
    }))
    .unwrap();
    // Nothing selected, only submodules/stale paths selected, and
    // case-mismatched selections all yield no members.
    assert_eq!(scan_group_members(&scan, &[]).len(), 0);
    assert_eq!(
        scan_group_members(&scan, &["api/vendor".to_string(), "gone".to_string()]).len(),
        0
    );
    assert_eq!(scan_group_members(&scan, &["WEB".to_string()]).len(), 0);
    // Duplicate selections do not duplicate members; scan order
    // wins over selection order.
    let selected = vec!["api".to_string(), "api".to_string(), "web".to_string()];
    assert_eq!(scan_group_members(&scan, &selected), vec!["web", "api"]);
    // A scan with no candidates can never form a group.
    let empty: ProjectsScanReposResult = serde_json::from_value(serde_json::json!({
        "path": "/home/u/empty", "name": "empty", "is_git": false, "candidates": []
    }))
    .unwrap();
    assert!(!scan_can_create_group(&empty));
    assert!(group_add_params(&empty, &selected).is_none());
}

#[test]
fn schedule_draft_unknown_machine_is_a_problem() {
    // A future machine kind cannot be re-sent in a draft
    // ({"kind":"unknown"} is refused) and must not be guessed
    // as home, which could move where the run starts.
    let mut draft = valid_draft();
    draft.machine = ScheduleMachine::Unknown;
    let problems = schedule_draft_problems(&draft);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("newer app"), "{problems:?}");
    // Known machine kinds stay editable.
    for machine in [
        ScheduleMachine::Home,
        ScheduleMachine::Any,
        ScheduleMachine::Fixed {
            machine_id: "m1".to_string(),
            name: "box".to_string(),
        },
    ] {
        draft.machine = machine;
        assert_eq!(schedule_draft_problems(&draft).len(), 0);
    }
}

#[test]
fn schedule_templates_are_valid_draft_starters() {
    // Every offered template fills a timing the draft
    // validator accepts, with a non-empty name and prompt.
    let templates = schedule_templates();
    assert_eq!(templates.len(), 3);
    for template in &templates {
        assert_ne!(template.name.trim(), "");
        assert_ne!(template.prompt.trim(), "");
        let mut draft = valid_draft();
        draft.name = template.name.to_string();
        draft.prompt = template.prompt.to_string();
        draft.timing = template.timing.clone();
        assert!(
            schedule_draft_problems(&draft).is_empty(),
            "{}: {:?}",
            template.name,
            schedule_draft_problems(&draft)
        );
    }
    // Template names are distinct picker entries.
    let mut names: Vec<&str> = templates.iter().map(|t| t.name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), templates.len());
}

#[test]
fn scan_duplicate_candidates_are_one_member() {
    // A scan listing one path twice names one member: it must
    // not satisfy the two-member group minimum by itself.
    let scan: ProjectsScanReposResult = serde_json::from_value(serde_json::json!({
        "path": "/home/u/group", "name": "group", "is_git": false,
        "candidates": [
            {"path": "web", "name": "web"},
            {"path": "web", "name": "web again"}
        ]
    }))
    .unwrap();
    assert!(!scan_can_create_group(&scan));
    assert!(group_add_params(&scan, &["web".to_string()]).is_none());
    let scan: ProjectsScanReposResult = serde_json::from_value(serde_json::json!({
        "path": "/home/u/group", "name": "group", "is_git": false,
        "candidates": [
            {"path": "web", "name": "web"},
            {"path": "web", "name": "web again"},
            {"path": "api", "name": "api"}
        ]
    }))
    .unwrap();
    assert!(scan_can_create_group(&scan));
    let params = group_add_params(&scan, &["api".to_string(), "web".to_string()]).unwrap();
    assert_eq!(params.members, Some(vec!["web".into(), "api".into()]));
}

#[test]
fn project_folders_member_path_joining_edges() {
    let mut p = project("p1", "Group");
    p.kind = ProjectKind::Group;
    p.path = "/group/".to_string();
    p.members = vec![
        ProjectMember {
            path: "./api".to_string(),
            name: "api".to_string(),
            status: MemberStatus::Ok,
        },
        ProjectMember {
            path: "/elsewhere/web".to_string(),
            name: "web".to_string(),
            status: MemberStatus::Missing,
        },
    ];
    let folders = project_folders(&p);
    assert_eq!(folders[1].path, "/group/api");
    // An absolute member path is kept, not nested under the group.
    assert_eq!(folders[2].path, "/elsewhere/web");
    // An empty project path invents no root prefix.
    p.path = String::new();
    let folders = project_folders(&p);
    assert_eq!(folders[1].path, "api");
    // Members of a single (or unknown-kind) project are not
    // group folders and never list.
    p.kind = ProjectKind::Single;
    assert_eq!(project_folders(&p).len(), 1);
}

#[test]
fn project_folders_dedupe_spellings_and_drop_blank_roots() {
    let mut p = project("p1", " Group ");
    p.kind = ProjectKind::Group;
    p.path = " /group ".to_string();
    let member = |path: &str, name: &str| ProjectMember {
        path: path.to_string(),
        name: name.to_string(),
        status: MemberStatus::Ok,
    };
    p.members = vec![
        member("api", "api"),
        // Same folder under other spellings: one row.
        member("./api", "api again"),
        member(" .//api ", "api thrice"),
        member(" ./ ", "group itself"),
        member("web", "  "),
    ];
    let root = |id: &str, alias: &str, path: &str| ProjectRoot {
        id: id.to_string(),
        alias: alias.to_string(),
        path: path.to_string(),
        is_git: false,
        git_top_level: None,
        access: RootAccess::ReadOnly,
        status: MemberStatus::Ok,
    };
    p.roots = vec![
        root("r1", "docs", "/docs"),
        // Repeats of listed folders and blank paths drop.
        root("r2", "docs again", " /docs "),
        root("r3", "main again", "/group"),
        root("r4", "blank", "  "),
        root("r5", "  ", "/notes"),
    ];
    let folders = project_folders(&p);
    let paths: Vec<&str> = folders.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        paths,
        ["/group", "/group/api", "/group/web", "/docs", "/notes"]
    );
    assert_eq!(folders[0].alias, "Group");
    // Blank display names fall back to the folder itself.
    assert_eq!(folders[2].alias, "web");
    assert_eq!(folders[4].alias, "/notes");
}

#[test]
fn scan_member_spellings_are_one_member() {
    // "api" listed as "./api" and " api " is one member:
    // it cannot satisfy the two-member minimum alone, and
    // a selection under any spelling picks it once.
    let scan: ProjectsScanReposResult = serde_json::from_value(serde_json::json!({
        "path": " /home/u/group ", "name": "group", "is_git": false,
        "candidates": [
            {"path": "./api", "name": "api"},
            {"path": " api ", "name": "api again"}
        ]
    }))
    .unwrap();
    assert!(!scan_can_create_group(&scan));
    assert_eq!(
        scan_group_members(&scan, &["api".to_string()]),
        vec!["api".to_string()]
    );
    let scan: ProjectsScanReposResult = serde_json::from_value(serde_json::json!({
        "path": " /home/u/group ", "name": "group", "is_git": false,
        "candidates": [
            {"path": "./api", "name": "api"},
            {"path": "web", "name": "web"}
        ]
    }))
    .unwrap();
    assert!(scan_can_create_group(&scan));
    let params = group_add_params(&scan, &["./web".to_string(), " api ".to_string()]).unwrap();
    assert_eq!(params.path, "/home/u/group");
    assert_eq!(params.members, Some(vec!["api".into(), "web".into()]));
}

#[test]
fn effective_root_access_blank_id_grants_nothing() {
    let mut p = project("p1", "Alpha");
    p.roots = vec![ProjectRoot {
        id: "  ".to_string(),
        alias: "docs".to_string(),
        path: "/docs".to_string(),
        is_git: false,
        git_top_level: None,
        access: RootAccess::ReadWrite,
        status: MemberStatus::Ok,
    }];
    // A blank id must not match the blank-id root and
    // inherit its read-write grant.
    for blank in ["", "  "] {
        assert_eq!(
            effective_root_access(RootAccess::ReadWrite, &p, blank),
            RootAccess::ReadOnly
        );
    }
    p.roots[0].id = "r1".to_string();
    assert_eq!(
        effective_root_access(RootAccess::ReadWrite, &p, " r1 "),
        RootAccess::ReadWrite
    );
}

#[test]
fn root_draft_unc_needs_server_and_share() {
    let draft = |path: &str| RootDraft {
        id: None,
        path: path.to_string(),
        alias: Some("docs".to_string()),
        access: RootAccess::ReadOnly,
    };
    let kinds = |path: &str| -> Vec<RootProblemKind> {
        root_draft_problems(&[draft(path)])
            .into_iter()
            .map(|(_, p)| p.kind)
            .collect()
    };
    assert_eq!(kinds("\\\\server"), [RootProblemKind::NotAbsolute]);
    assert_eq!(kinds("\\\\"), [RootProblemKind::NotAbsolute]);
    assert_eq!(kinds("\\\\server\\"), [RootProblemKind::NotAbsolute]);
    assert_eq!(kinds("\\\\server\\share"), [] as [RootProblemKind; 0]);
    assert_eq!(kinds(""), [RootProblemKind::NotAbsolute]);
    assert_eq!(kinds("C:"), [RootProblemKind::NotAbsolute]);
}

#[test]
fn org_snooze_needs_a_real_deadline_and_blank_coordinator_settles() {
    for blank in [None, Some(""), Some("   ")] {
        assert!(org_effect("t1", OrgAction::SnoozeUntil, blank).is_none());
    }
    assert!(org_effect("t1", OrgAction::SnoozeUntil, Some("2026-12-20T09:00:00Z")).is_some());
    // A blank coordinator_project_id does not protect a
    // thread from settling; a real one does.
    let mut ordinary = thread("t1", "p1", "2026-12-19T00:00:00Z");
    ordinary.coordinator_project_id = Some(String::new());
    assert_eq!(settle_refusal(&ordinary, None), Ok(()));
    ordinary.coordinator_project_id = Some("p1".to_string());
    assert_eq!(
        settle_refusal(&ordinary, None),
        Err(SettleRefusal::Coordinator)
    );
}

#[test]
fn notes_and_tasks_ordering_ties_are_deterministic() {
    let note = |id: &str, pinned: bool, updated: &str, deleted: bool| -> NoteSummary {
        let mut value = serde_json::json!({
            "id": id, "scope": "global", "title": id, "preview": "",
            "pinned": pinned, "updated_at": updated
        });
        if deleted {
            value["deleted_at"] = serde_json::json!("2026-12-19T00:00:00Z");
        }
        serde_json::from_value(value).unwrap()
    };
    let notes = [
        note("n-b", false, "2026-12-19T00:00:00Z", false),
        note("n-a", false, "2026-12-19T00:00:00Z", false),
        note("n-pin-old", true, "2026-12-01T00:00:00Z", false),
        note("n-gone", true, "2026-12-20T00:00:00Z", true),
    ];
    let mut refs: Vec<&NoteSummary> = notes.iter().collect();
    sort_notes(&mut refs, DeletedNotes::Exclude);
    let ids: Vec<&str> = refs.iter().map(|n| n.id.as_str()).collect();
    // Pinned first; equal timestamps break by id so the list
    // does not reshuffle between renders.
    assert_eq!(ids, vec!["n-pin-old", "n-a", "n-b"]);
    let mut refs: Vec<&NoteSummary> = notes.iter().collect();
    sort_notes(&mut refs, DeletedNotes::Include);
    assert_eq!(refs[0].id, "n-gone", "deleted pinned note kept on request");

    let task = |key: &str, status: &str, rank: f64| -> TaskItem {
        serde_json::from_value(serde_json::json!({
            "id": key, "key": key, "scope": "global", "title": key,
            "status": status, "rank": rank
        }))
        .unwrap()
    };
    let tasks = vec![
        task("ADE-3", "todo", 1.0),
        task("ADE-1", "todo", -0.0),
        task("ADE-2", "todo", 0.0),
        task("ADE-9", "done", -5.0),
        task("ADE-4", "todo", -1.5),
    ];
    let keys: Vec<&str> = tasks_in_column(&tasks, TaskStatus::Todo)
        .iter()
        .map(|t| t.key.as_str())
        .collect();
    // Rank ascending; -0.0 and 0.0 tie and break by key;
    // other columns never leak in.
    assert_eq!(keys, vec!["ADE-4", "ADE-1", "ADE-2", "ADE-3"]);
    assert_eq!(tasks_in_column(&tasks, TaskStatus::Running).len(), 0);
    // Every board column is a distinct status, in order.
    assert_eq!(TASK_COLUMNS.len(), 6);
    assert_eq!(TASK_COLUMNS[0], TaskStatus::Inbox);
    assert_eq!(TASK_COLUMNS[5], TaskStatus::Canceled);
}

#[test]
fn find_paging_keeps_same_offset_hits_in_different_parts() {
    // One tool call matching in its input and its output at
    // the same offset is two hits; dedupe keyed without the
    // part would drop the second as a repeat.
    let page = |parts: &[&str], truncated: bool| -> ThreadsFindResult {
        serde_json::from_value(serde_json::json!({
            "hits": parts.iter().map(|part| serde_json::json!({
                "seq": 5, "part": part, "item_id": "call-1",
                "offset": 3, "length": 1, "snippet": "x"
            })).collect::<Vec<_>>(),
            "truncated": truncated, "total": 2, "through_seq": 9
        }))
        .unwrap()
    };
    let mut find = FindState::default();
    find.start(ThreadsFindParams {
        thread_id: "t1".to_string(),
        query: "x".to_string(),
        case_sensitive: None,
        limit: Some(1),
        offset: None,
        from_at: None,
        to_at: None,
    })
    .unwrap();
    assert!(find.fold_page(&page(&["tool_input"], true), 0));
    assert!(find.next_page().is_some());
    assert!(find.fold_page(&page(&["tool_input", "tool_output"], false), 1));
    assert_eq!(find.hits.len(), 2);
    assert_eq!(find.loaded, 3, "raw count drives the offset");
}

#[test]
fn paging_blank_identities_do_not_collapse_rows() {
    // History hits keep only the id, so a blank id is
    // unopenable noise and drops; git-log rows still carry
    // subject/author, so hashless commits list instead of
    // collapsing into one.
    let mut history = HistorySearchState::default();
    history
        .start(palette_params(PaletteTab::All, "bug"))
        .unwrap();
    let page = koko_protocol::projects::HistorySearchResult {
        threads: ["", "  ", "a", "a"]
            .iter()
            .map(|id| ThreadSearchHit {
                thread: thread(id, "p1", "2026-12-19T00:00:00Z"),
                snippet: None,
                matched_at: None,
            })
            .collect(),
        next_cursor: None,
    };
    assert_eq!(history.fold_page(&page), ["a"]);
    assert_eq!(history.hit_ids, ["a"]);

    let mut graph = GitLogState::default();
    graph
        .start(GitLogParams {
            thread_id: "t1".to_string(),
            limit: None,
            offset: None,
            all_branches: false,
            query: None,
        })
        .unwrap();
    let commits = |hashes: &[&str], has_more: bool| GitLogResult {
        commits: hashes
            .iter()
            .map(|h| GitLogEntry {
                hash: (*h).to_string(),
                subject: format!("subject {h}"),
                ..GitLogEntry::default()
            })
            .collect(),
        branch: None,
        has_more,
    };
    assert!(graph.fold_page(commits(&["", "a"], true), 0));
    assert!(graph.next_page().is_some());
    // The repeated "a" dedupes; the second hashless commit
    // is a different row and stays.
    assert!(graph.fold_page(commits(&["", "a"], false), 2));
    assert_eq!(graph.commits.len(), 3);
}

#[test]
fn task_column_nan_and_infinite_ranks_sort_last() {
    let task = |key: &str, rank: f64| -> TaskItem {
        let mut item: TaskItem = serde_json::from_value(serde_json::json!({
            "id": key, "key": key, "scope": "global", "title": key,
            "status": "todo"
        }))
        .unwrap();
        item.rank = rank;
        item
    };
    let tasks = vec![
        task("ADE-nan", f64::NAN),
        task("ADE-inf", f64::INFINITY),
        task("ADE-2", 2.0),
        task("ADE-neg-inf", f64::NEG_INFINITY),
        task("ADE-nan2", f64::NAN),
        task("ADE-1", 1.0),
    ];
    let keys: Vec<&str> = tasks_in_column(&tasks, TaskStatus::Todo)
        .iter()
        .map(|t| t.key.as_str())
        .collect();
    // A NaN rank must not compare equal to everything and
    // scramble the column; it sorts after infinity, with
    // NaN ties broken by key.
    assert_eq!(
        keys,
        [
            "ADE-neg-inf",
            "ADE-1",
            "ADE-2",
            "ADE-inf",
            "ADE-nan",
            "ADE-nan2"
        ]
    );
}

#[test]
fn graph_lane_glyphs_caps_a_malformed_row() {
    // A row built outside graph_rows can carry an absurd lane
    // count; the strip is capped at the display maximum and
    // the own-lane dot stays visible instead of looping (or
    // allocating) for billions of lanes.
    let row = GraphRow {
        hash: "abc".to_string(),
        short_hash: "abc".to_string(),
        subject: String::new(),
        author: String::new(),
        date: String::new(),
        refs: Vec::new(),
        lane: u32::MAX,
        incoming: vec![0],
        through: Vec::new(),
        outgoing: Vec::new(),
        lane_count: u32::MAX,
        is_head: false,
        is_merge: false,
    };
    let glyphs = graph_lane_glyphs(&row);
    assert_eq!(glyphs.chars().filter(|c| *c != ' ').count(), 2);
    assert!(glyphs.starts_with('│'));
    assert!(glyphs.ends_with('●'));
    // Zero lanes is an empty strip, not a panic.
    let empty = GraphRow {
        lane_count: 0,
        lane: 0,
        incoming: Vec::new(),
        ..row
    };
    assert_eq!(graph_lane_glyphs(&empty), "");
}

#[test]
fn blank_wire_values_name_nothing() {
    // Timing labels: blank/padded text and duplicate days
    // must not leave dangling separators or repeated weekdays.
    assert_eq!(
        timing_label(&ScheduleTiming::Once { at: "  ".into() }),
        "Once"
    );
    assert_eq!(
        timing_label(&ScheduleTiming::Daily {
            time: " 09:00 ".into()
        }),
        "Daily 09:00"
    );
    assert_eq!(
        timing_label(&ScheduleTiming::Weekly {
            days: vec![1, 1, 3],
            time: String::new()
        }),
        "Mon Wed"
    );
    assert_eq!(
        timing_label(&ScheduleTiming::Cron { expr: " ".into() }),
        "Cron"
    );
    // A blank draft project id is no project.
    let mut draft = valid_draft();
    draft.project_id = "   ".into();
    assert_eq!(schedule_draft_problems(&draft), ["Choose a project."]);
    // A blank paused reason still reads paused, but the row
    // shows the waiting reason instead of an empty line.
    let mut state = ProjectsState::default();
    let mut paused = schedule("s1", "Paused");
    paused.paused_reason = Some("  ".into());
    paused.waiting_reason = Some("busy".into());
    state.fold_schedules(vec![paused]);
    let rows = schedule_rows(&state);
    assert_eq!(rows[0].status, ScheduleStatus::Paused);
    assert_eq!(rows[0].reason.as_deref(), Some("busy"));
    // Blank search titles fall back like empty ones.
    let mut blank = thread("t1", "p1", "2026-12-19T00:00:00Z");
    blank.title = "   ".into();
    let hits = vec![ThreadSearchHit {
        thread: blank,
        snippet: None,
        matched_at: None,
    }];
    assert_eq!(
        search_rows(&hits, &[], &HashMap::new(), 0)[0].title,
        "Untitled"
    );
    // A blank snooze-wake timestamp fires no reminder, and a
    // padded/cased working state still refuses settling.
    let org = ThreadOrg {
        snooze_woke_at: Some("  ".into()),
        ..Default::default()
    };
    assert!(!snooze_woke_unseen(Some(&org), None));
    let t = thread("t1", "p1", "2026-12-19T00:00:00Z");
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
    assert_eq!(
        settle_refusal(&t, Some(&activity)),
        Err(SettleRefusal::Running)
    );
}

#[test]
fn blank_scan_and_cursor_values_name_nothing() {
    // Scan: blank candidate paths never satisfy the minimum,
    // a blank submodule parent is no parent, and a blank
    // existing-project id does not block group creation.
    let scan: ProjectsScanReposResult = serde_json::from_value(serde_json::json!({
        "path": "/home/u/group", "name": "group", "is_git": false,
        "existing_project_id": "  ",
        "candidates": [
            {"path": "  ", "name": "blank"},
            {"path": "web", "name": "web", "submodule_of": " "},
            {"path": "api", "name": "api"}
        ]
    }))
    .unwrap();
    assert!(scan_can_create_group(&scan));
    assert_eq!(
        scan_group_members(&scan, &["  ".into(), "web".into(), "api".into()]),
        vec!["web", "api"]
    );
    assert!(group_add_params(&scan, &["web".into(), "api".into()]).is_some());
    let mut pathless = scan.clone();
    pathless.path = "  ".into();
    assert!(group_add_params(&pathless, &["web".into(), "api".into()]).is_none());
    // Group members naming the group folder itself (any
    // spelling) or nothing drop out; real members stay.
    let mut group = project("p1", "Alpha");
    group.kind = ProjectKind::Group;
    group.members = [".", "./", "", "  ", "api"]
        .iter()
        .map(|path| ProjectMember {
            path: (*path).into(),
            name: (*path).into(),
            status: MemberStatus::Ok,
        })
        .collect();
    let folders = project_folders(&group);
    assert_eq!(folders.len(), 2);
    assert_eq!(folders[1].path, "/p1/api");
    // UNC drafts need a real server and share.
    let drafts = vec![RootDraft {
        id: None,
        path: "\\\\ \\ ".into(),
        alias: None,
        access: RootAccess::ReadOnly,
    }];
    assert!(
        root_draft_problems(&drafts)
            .iter()
            .any(|(_, p)| p.kind == RootProblemKind::NotAbsolute)
    );
    // A blank history cursor ends paging instead of
    // re-querying the first page.
    let mut history = HistorySearchState::default();
    history.start(palette_params(PaletteTab::All, "bug"));
    let page = koko_protocol::projects::HistorySearchResult {
        threads: Vec::new(),
        next_cursor: Some("  ".into()),
    };
    history.fold_page(&page);
    assert_eq!(history.next_cursor, None);
    assert!(history.next_page().is_none());
}

#[test]
fn paging_padded_identities_dedupe_and_blank_find_ids_list() {
    // History: a padded copy of a hit is the same thread,
    // and a padded cursor is sent trimmed.
    let mut history = HistorySearchState::default();
    history
        .start(palette_params(PaletteTab::All, "bug"))
        .unwrap();
    let page = koko_protocol::projects::HistorySearchResult {
        threads: [" a ", "a", "b"]
            .iter()
            .map(|id| ThreadSearchHit {
                thread: thread(id, "p1", "2026-12-19T00:00:00Z"),
                snippet: None,
                matched_at: None,
            })
            .collect(),
        next_cursor: Some(" cur-2 ".to_string()),
    };
    assert_eq!(history.fold_page(&page), ["a", "b"]);
    assert_eq!(history.next_cursor.as_deref(), Some("cur-2"));
    let next = history.next_page().unwrap();
    assert_eq!(next.params["cursor"], "cur-2");

    // Find: padded item ids dedupe; blank item ids have no
    // identity and list instead of collapsing.
    let hit = |item_id: &str| koko_protocol::projects::ThreadFindHit {
        seq: 7,
        turn_id: None,
        part: koko_protocol::projects::ThreadFindPart::Message,
        item_id: item_id.to_string(),
        offset: 3,
        length: 1,
        snippet: "x".to_string(),
        role: None,
        at: None,
    };
    let mut find = FindState::default();
    find.fold(
        &ThreadsFindResult {
            hits: vec![hit(" m1 "), hit("m1"), hit(""), hit("  ")],
            total: Some(4),
            truncated: false,
            through_seq: 7,
        },
        0,
    );
    assert_eq!(find.hits.len(), 3);

    // Git log: padded hashes dedupe; a blank branch is none.
    let mut graph = GitLogState::default();
    graph
        .start(GitLogParams {
            thread_id: "t1".to_string(),
            limit: None,
            offset: None,
            all_branches: false,
            query: None,
        })
        .unwrap();
    assert!(
        graph.fold_page(
            GitLogResult {
                commits: [" abc ", "abc", "def"]
                    .iter()
                    .map(|h| GitLogEntry {
                        hash: (*h).to_string(),
                        ..GitLogEntry::default()
                    })
                    .collect(),
                branch: Some("  ".to_string()),
                has_more: false,
            },
            0,
        )
    );
    assert_eq!(graph.commits.len(), 2);
    assert_eq!(graph.branch, None);
}

#[test]
fn org_effects_and_nesting_refuse_blank_identities() {
    for blank in ["", "   "] {
        assert!(org_effect(blank, OrgAction::Settle, None).is_none());
        assert!(org_effect(blank, OrgAction::Wake, None).is_none());
    }
    let snooze = org_effect(
        " t1 ",
        OrgAction::SnoozeUntil,
        Some(" 2026-12-20T09:00:00Z "),
    )
    .unwrap();
    assert_eq!(snooze.params["thread_id"], "t1");
    assert_eq!(snooze.params["snoozed_until"], "2026-12-20T09:00:00Z");

    // Blank source/parent nest and restore nothing, even
    // when blank markers exist; padded markers still match.
    let mut org = HashMap::new();
    org.insert(
        "side".to_string(),
        ThreadOrg {
            id: "side".to_string(),
            forked_from: Some(ForkLineageSummary {
                thread_id: " src ".to_string(),
                side_chat: Some(true),
                ..Default::default()
            }),
            archived_with: Some(" parent ".to_string()),
            ..Default::default()
        },
    );
    org.insert(
        " ".to_string(),
        ThreadOrg {
            id: " ".to_string(),
            archived_with: Some("parent".to_string()),
            ..Default::default()
        },
    );
    let threads = vec![thread("side", "p1", "2026-12-19T00:00:00Z")];
    assert_eq!(side_chats_of("", &threads, &org).len(), 0);
    assert_eq!(side_chats_of(" src ", &threads, &org).len(), 1);
    assert_eq!(archived_with_children("  ", &org), [] as [&str; 0]);
    assert_eq!(archived_with_children("parent", &org), ["side"]);
    // A padded summary id still finds its canonical org
    // overlay, and padded duplicate child keys restore
    // once under the canonical spelling.
    let threads = vec![thread(" side ", "p1", "2026-12-19T00:00:00Z")];
    assert_eq!(side_chats_of("src", &threads, &org).len(), 1);
    for id in [" kid", "kid "] {
        org.insert(
            id.to_string(),
            ThreadOrg {
                id: id.to_string(),
                archived_with: Some("parent".to_string()),
                ..Default::default()
            },
        );
    }
    assert_eq!(archived_with_children("parent", &org), ["kid", "side"]);
}

#[test]
fn state_folds_refuse_blank_and_padded_duplicate_ids() {
    let mut state = ProjectsState::default();
    state.fold_thread_org(ThreadOrg {
        id: "  ".to_string(),
        ..Default::default()
    });
    assert_eq!(state.org.len(), 0);
    state.fold_thread_org(ThreadOrg {
        id: " t1 ".to_string(),
        ..Default::default()
    });
    assert!(state.org.contains_key("t1"));

    state.fold_schedules(vec![schedule("s1", "One")]);
    state.fold_schedule_changed(SchedulesChangedNotification {
        schedule: Some(schedule(" s1 ", "Renamed")),
        deleted_id: Some("  ".to_string()),
        attention: Some("  ".to_string()),
    });
    assert_eq!(state.schedules.len(), 1);
    assert_eq!(state.schedules[0].name, "Renamed");
    assert_eq!(state.schedule_attention, None);
    state.fold_schedule_changed(SchedulesChangedNotification {
        schedule: Some(schedule(" ", "Blank")),
        deleted_id: None,
        attention: Some(" paused ".to_string()),
    });
    assert_eq!(state.schedules.len(), 1);
    assert_eq!(state.schedule_attention.as_deref(), Some("paused"));

    let note = |id: &str| -> NoteSummary {
        serde_json::from_value(serde_json::json!({
            "id": id, "scope": "global", "title": id, "preview": "",
            "pinned": false, "updated_at": "2026-12-19T00:00:00Z"
        }))
        .unwrap()
    };
    state.fold_notes(vec![note("n1")]);
    state.fold_note_changed(NotesChangedNotification {
        note: Some(note(" n1 ")),
        purged_id: Some(" ".to_string()),
    });
    state.fold_note_changed(NotesChangedNotification {
        note: Some(note("")),
        purged_id: None,
    });
    assert_eq!(state.notes.len(), 1);

    let task = |id: &str| -> TaskItem {
        serde_json::from_value(serde_json::json!({
            "id": id, "key": id, "scope": "global", "title": id,
            "status": "todo"
        }))
        .unwrap()
    };
    state.fold_tasks(vec![task("k1")]);
    state.fold_task_changed(TaskItemsChangedNotification {
        task: Some(task(" k1 ")),
        deleted_id: Some(String::new()),
    });
    state.fold_task_changed(TaskItemsChangedNotification {
        task: Some(task("  ")),
        deleted_id: None,
    });
    assert_eq!(state.tasks.len(), 1);
    state.notes_list_failed("  boom  ".to_string());
    assert_eq!(state.notes_error, "boom");
}

#[test]
fn activity_rows_and_tag_counts_dedupe_identities() {
    let projects = vec![project(" p1 ", " Alpha "), project("", "Blank")];
    let mut a = thread(" t1 ", " p1 ", "2026-12-19T10:00:00Z");
    a.title = "One".to_string();
    let dup = thread("t1", "p1", "2026-12-19T11:00:00Z");
    let blank = thread("  ", "p1", "2026-12-19T12:00:00Z");
    let threads = vec![a, dup, blank];
    let mut org = HashMap::new();
    org.insert(
        "t1".to_string(),
        ThreadOrg {
            id: "t1".to_string(),
            tags: vec![
                " Bug ".to_string(),
                "bug".to_string(),
                " ".to_string(),
                "ui".to_string(),
            ],
            ..Default::default()
        },
    );
    let rows = build_activity_rows(&ActivityInput {
        projects: &projects,
        threads: &threads,
        org: &org,
        activity: &HashMap::new(),
        selected_id: Some(" t1 "),
        unread: &HashSet::new(),
        tag: Some(" BUG "),
        now_ms: 0,
    });
    let thread_rows: Vec<&ActivityRow> = rows
        .iter()
        .filter(|row| matches!(row, ActivityRow::Thread { .. }))
        .collect();
    assert_eq!(thread_rows.len(), 1);
    match thread_rows[0] {
        ActivityRow::Thread {
            id,
            project_id,
            project_name,
            selected,
            tags,
            ..
        } => {
            assert_eq!(id, "t1");
            assert_eq!(project_id, "p1");
            assert_eq!(project_name, "Alpha");
            assert!(selected);
            assert_eq!(tags, &["Bug".to_string(), "ui".to_string()]);
        }
        other @ ActivityRow::Group { .. } => panic!("expected thread row, got {other:?}"),
    }
    // One thread carrying a tag twice counts once; blank
    // tags and blank projects name nothing.
    assert_eq!(
        tag_counts(&org),
        [("Bug".to_string(), 1), ("ui".to_string(), 1)]
    );
    assert_eq!(empty_project_ids(&projects, &threads).len(), 0);
    // A padded wake stamp already seen fires no reminder.
    let woke = ThreadOrg {
        snooze_woke_at: Some(" 2026-12-20T09:00:00Z ".to_string()),
        ..Default::default()
    };
    assert!(!snooze_woke_unseen(
        Some(&woke),
        Some("2026-12-20T09:00:00Z")
    ));
    assert!(snooze_woke_unseen(Some(&woke), Some("  ")));
}

#[test]
fn history_paging_ends_when_cursor_does_not_advance() {
    // A daemon that hands back the cursor the page was
    // fetched with would otherwise be re-queried forever:
    // paging ends instead of looping on the same page.
    let mut state = HistorySearchState::default();
    state.start(palette_params(PaletteTab::All, "bug")).unwrap();
    let page = |ids: &[&str], cursor: Option<&str>| koko_protocol::projects::HistorySearchResult {
        threads: ids
            .iter()
            .map(|id| koko_protocol::model::ThreadSearchHit {
                thread: thread(id, "p1", "2026-12-20T00:00:00Z"),
                snippet: None,
                matched_at: None,
            })
            .collect(),
        next_cursor: cursor.map(str::to_string),
    };
    assert_eq!(state.fold_page(&page(&["a"], Some("c1"))), ["a"]);
    state.next_page().unwrap();
    assert_eq!(state.fold_page(&page(&["b"], Some("c1"))), ["b"]);
    assert_eq!(state.next_cursor, None);
    assert!(state.next_page().is_none());
    // An advancing cursor still pages.
    let mut state = HistorySearchState::default();
    state.start(palette_params(PaletteTab::All, "bug")).unwrap();
    state.fold_page(&page(&["a"], Some("c1")));
    state.next_page().unwrap();
    state.fold_page(&page(&["b"], Some("c2")));
    assert_eq!(state.next_cursor.as_deref(), Some("c2"));
}

#[test]
fn zero_page_limits_fall_back_to_defaults() {
    // A zero limit fetches an empty page that cannot
    // advance any pager; each start restores a real size.
    let mut history = HistorySearchState::default();
    let mut params = palette_params(PaletteTab::All, "bug");
    params.limit = 0;
    let effect = history.start(params).unwrap();
    assert!(effect.params["limit"].as_u64().is_some_and(|n| n > 0));

    let mut find = FindState::default();
    let effect = find
        .start(ThreadsFindParams {
            thread_id: "t1".to_string(),
            query: "x".to_string(),
            case_sensitive: None,
            limit: Some(0),
            offset: None,
            from_at: None,
            to_at: None,
        })
        .unwrap();
    assert!(effect.params.get("limit").is_none_or(Value::is_null));

    let mut graph = GitLogState::default();
    let effect = graph
        .start(GitLogParams {
            thread_id: "t1".to_string(),
            limit: Some(0),
            offset: None,
            all_branches: false,
            query: None,
        })
        .unwrap();
    assert_eq!(effect.params["limit"], GIT_LOG_PAGE_LIMIT);
}

#[test]
fn settle_waiting_on_child_and_blank_older_stamp() {
    let mut t = thread("t1", "p1", "2026-12-20T00:00:00Z");
    // A delegated child's pending request waits on the
    // reader too; settling would bury it.
    let activity: ThreadActivitySummary = serde_json::from_value(serde_json::json!({
        "thread_id": "t1", "pending_child_request": "approval"
    }))
    .unwrap();
    assert_eq!(
        settle_refusal(&t, Some(&activity)),
        Err(SettleRefusal::Waiting)
    );
    // A blank older stamp is not already-settled.
    t.older_at = Some("  ".to_string());
    assert!(settle_refusal(&t, None).is_ok());
    t.older_at = Some("2026-12-01T00:00:00Z".to_string());
    assert_eq!(settle_refusal(&t, None), Err(SettleRefusal::AlreadySettled));
}

#[test]
fn padded_identities_match_in_rows_activity_and_tags() {
    let now = parse_rfc3339_ms("2026-12-19T12:00:00Z").unwrap();
    // Padded project + thread ids, clean lookup maps: the
    // thread still counts once (its padded duplicate does
    // not), unread still rings, org tags still chip.
    let projects = vec![project(" p1 ", "Alpha"), project("  ", "Blank")];
    let waiting = thread(" t1 ", "p1", "2026-12-19T11:00:00Z");
    let duplicate = thread("t1", " p1 ", "2026-12-19T11:00:00Z");
    let blank = thread("  ", "p1", "2026-12-19T11:00:00Z");
    let threads = vec![waiting.clone(), duplicate, blank];
    let mut org = HashMap::new();
    org.insert(
        "t1".to_string(),
        ThreadOrg {
            id: "t1".to_string(),
            tags: vec!["urgent".to_string()],
            ..Default::default()
        },
    );
    let unread = HashSet::from(["t1".to_string()]);
    let rows = project_rows(&projects, &threads, &org, &HashMap::new(), &unread, now);
    assert_eq!(rows.len(), 1, "blank project names no row");
    assert_eq!((rows[0].thread_count, rows[0].attention_count), (1, 1));

    let activity_rows = build_activity_rows(&ActivityInput {
        projects: &projects,
        threads: &threads,
        org: &org,
        activity: &HashMap::new(),
        selected_id: Some(" t1 "),
        unread: &unread,
        tag: None,
        now_ms: now,
    });
    assert!(matches!(
        &activity_rows[..],
        [
            ActivityRow::Group {
                group: ActivityGroup::NeedsAttention,
                count: 1
            },
            ActivityRow::Thread {
                id,
                project_name,
                tags,
                selected: true,
                ..
            }
        ] if id == "t1" && project_name == "Alpha" && tags == &["urgent".to_string()]
    ));

    // A padded duplicate org key is the same thread in tag
    // counts; a blank key names none.
    org.insert(
        " t1 ".to_string(),
        ThreadOrg {
            tags: vec!["urgent".to_string()],
            ..Default::default()
        },
    );
    org.insert(
        "  ".to_string(),
        ThreadOrg {
            tags: vec!["urgent".to_string()],
            ..Default::default()
        },
    );
    assert_eq!(tag_counts(&org), vec![("urgent".to_string(), 1)]);

    // Schedule/search project names resolve across padding.
    let mut state = ProjectsState::default();
    state.fold_projects(vec![project(" p1 ", "Alpha")]);
    let mut sched = schedule("s1", "Active");
    sched.project_id = "p1".to_string();
    state.fold_schedules(vec![sched]);
    assert_eq!(schedule_rows(&state)[0].project_name, "Alpha");
    let hits = vec![ThreadSearchHit {
        thread: waiting,
        snippet: None,
        matched_at: None,
    }];
    let qrows = search_rows(&hits, &projects, &org, 0);
    assert_eq!(qrows[0].project_name, "Alpha");
    assert_eq!(qrows[0].tags, vec!["urgent"]);
}

#[test]
fn project_folders_trailing_slash_spellings_are_one_folder() {
    // A trailing separator is not part of a folder's
    // identity (sessions already read it that way): the
    // same folder under "api/" and "api", or a root
    // repeating the main folder as "/group/", is one row,
    // not a second row with its own access grant.
    let mut p = project("p1", "Group");
    p.kind = ProjectKind::Group;
    p.path = "/group/".to_string();
    let member = |path: &str| ProjectMember {
        path: path.to_string(),
        name: path.to_string(),
        status: MemberStatus::Ok,
    };
    p.members = vec![member("api/"), member("api"), member("web//")];
    let root = |id: &str, path: &str| ProjectRoot {
        id: id.to_string(),
        alias: id.to_string(),
        path: path.to_string(),
        is_git: false,
        git_top_level: None,
        access: RootAccess::ReadOnly,
        status: MemberStatus::Ok,
    };
    p.roots = vec![
        root("r1", "/group"),
        root("r2", "/group/api/"),
        root("r3", "/docs/"),
        root("r4", "/docs"),
    ];
    let folders = project_folders(&p);
    let paths: Vec<&str> = folders.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["/group", "/group/api", "/group/web", "/docs"]);
}

#[test]
fn scan_group_folder_itself_is_not_a_member() {
    // "." (or "./") is the group folder itself, not a
    // member of it: it must not count toward the
    // two-member minimum or ride into projects.add.
    let scan: ProjectsScanReposResult = serde_json::from_value(serde_json::json!({
        "path": "/home/u/group", "name": "group", "is_git": false,
        "candidates": [
            {"path": ".", "name": "group"},
            {"path": "./", "name": "group again"},
            {"path": "api", "name": "api"}
        ]
    }))
    .unwrap();
    assert!(!scan_can_create_group(&scan));
    let selected = vec![".".to_string(), "./".to_string(), "api".to_string()];
    assert_eq!(scan_group_members(&scan, &selected), ["api"]);
    assert!(group_add_params(&scan, &selected).is_none());
}

#[test]
fn root_draft_padded_absolute_path_is_absolute() {
    // Padding around a picked folder path is not part of
    // the path (every other folder surface trims it): a
    // padded absolute path must not be flagged relative.
    for path in [" /docs ", "\tC:\\docs ", " \\\\server\\share "] {
        let drafts = vec![RootDraft {
            id: None,
            path: path.to_string(),
            alias: None,
            access: RootAccess::ReadOnly,
        }];
        assert!(
            root_draft_problems(&drafts).is_empty(),
            "{path:?} flagged: {:?}",
            root_draft_problems(&drafts)
        );
    }
}

#[test]
fn replace_folds_dedupe_padded_ids_and_drop_blank() {
    let mut state = ProjectsState::default();
    state.fold_projects(vec![
        project(" p1 ", "One"),
        project("p1", "Duplicate"),
        project("  ", "Blank"),
        project("p2", "Two"),
    ]);
    let ids: Vec<&str> = state.projects.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["p1", "p2"]);
    assert_eq!(state.projects[0].name, "One", "first copy wins");

    state.fold_schedules(vec![
        schedule(" s1 ", "One"),
        schedule("s1", "Duplicate"),
        schedule(" ", "Blank"),
    ]);
    assert_eq!(state.schedules.len(), 1);
    assert_eq!(state.schedules[0].id, "s1");
    // The changed upsert now updates the only copy.
    state.fold_schedule_changed(SchedulesChangedNotification {
        schedule: Some(schedule(" s1 ", "Renamed")),
        deleted_id: None,
        attention: None,
    });
    assert_eq!(state.schedules.len(), 1);
    assert_eq!(state.schedules[0].name, "Renamed");

    let note = |id: &str| -> NoteSummary {
        serde_json::from_value(serde_json::json!({
            "id": id, "scope": "global", "title": id, "preview": ""
        }))
        .unwrap()
    };
    state.fold_notes(vec![note(" n1 "), note("n1"), note("  ")]);
    assert_eq!(state.notes.len(), 1);
    assert_eq!(state.notes[0].id, "n1");

    let task = |id: &str| -> TaskItem {
        serde_json::from_value(serde_json::json!({
            "id": id, "key": "ADE-1", "scope": "global", "title": "Do", "status": "todo"
        }))
        .unwrap()
    };
    state.fold_tasks(vec![task(" k1 "), task("k1"), task("")]);
    assert_eq!(state.tasks.len(), 1);
    assert_eq!(state.tasks[0].id, "k1");
}

#[test]
fn git_log_blank_thread_fetches_and_folds_nothing() {
    let page = GitLogResult {
        commits: vec![GitLogEntry {
            hash: "a".to_string(),
            ..GitLogEntry::default()
        }],
        branch: None,
        has_more: true,
    };
    let mut state = ProjectsState::default();
    // A blank thread issues no fetch and marks nothing loading.
    assert!(
        state
            .begin_git_log(GitLogParams {
                thread_id: "  ".to_string(),
                limit: None,
                offset: None,
                all_branches: false,
                query: None,
            })
            .is_none()
    );
    assert!(state.git_log_paging.thread_id().is_none());
    // A padded thread fetches and folds under its canonical id.
    let first = state
        .begin_git_log(GitLogParams {
            thread_id: " t1 ".to_string(),
            limit: Some(1),
            offset: None,
            all_branches: false,
            query: None,
        })
        .unwrap();
    assert_eq!(first.params["thread_id"], "t1");
    state.fold_git_log("  ".to_string(), page.clone());
    assert!(state.git_log.is_none(), "blank fold keeps no graph");
    state.fold_git_log(" t1 ".to_string(), page);
    assert_eq!(state.git_log.as_ref().unwrap().0, "t1");
    assert!(state.git_log_next_page().is_some(), "paging seeded");
    assert!(!state.fold_git_log_page("  ".to_string(), 1, GitLogResult::default()));
}

#[test]
fn notes_and_tasks_fold_padded_blank_and_offset_edges() {
    use koko_protocol::projects::NoteScope;
    let note = |id: &str, extra: Value| -> NoteSummary {
        let mut value = serde_json::json!({
            "id": id, "scope": "project", "title": id, "preview": ""
        });
        value
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        serde_json::from_value(value).unwrap()
    };
    let notes = vec![
        // 12:00+09:00 is 03:00Z: earlier than 04:00Z even
        // though the string sorts later.
        note(
            "n-offset",
            serde_json::json!({ "project_id": " p1 ", "updated_at": "2026-12-19T12:00:00+09:00" }),
        ),
        note(
            " n-new ",
            serde_json::json!({ "project_id": "p1", "updated_at": " 2026-12-19T04:00:00Z " }),
        ),
        // Padded duplicate of n-new: one row.
        note(
            "n-new",
            serde_json::json!({ "project_id": "p1", "updated_at": "2026-12-19T05:00:00Z" }),
        ),
        // Blank deleted stamp: still live.
        note(
            "n-live",
            serde_json::json!({ "project_id": "p1", "deleted_at": "  ", "updated_at": "2026-12-19T06:00:00Z" }),
        ),
        note(
            "n-orphan",
            serde_json::json!({ "project_id": "  ", "updated_at": "2026-12-19T07:00:00Z" }),
        ),
    ];
    // Scope folds padded project ids on both sides; a blank
    // project argument matches only project-less notes.
    let ids = |project| -> Vec<&str> {
        notes_in_scope(&notes, NoteScope::Project, project)
            .iter()
            .map(|n| n.id.trim())
            .collect()
    };
    assert_eq!(ids(Some(" p1 ")), ["n-offset", "n-new", "n-new", "n-live"]);
    assert_eq!(ids(Some("  ")), ["n-orphan"]);
    assert_eq!(ids(None), ["n-orphan"]);

    let mut refs: Vec<&NoteSummary> = notes.iter().collect();
    sort_notes(&mut refs, DeletedNotes::Exclude);
    let sorted: Vec<&str> = refs.iter().map(|n| n.id.trim()).collect();
    // Instant order (orphan 07:00, live 06:00, new 04:00,
    // offset 03:00Z); the duplicate collapsed.
    assert_eq!(sorted, ["n-orphan", "n-live", "n-new", "n-offset"]);

    // Tasks: padded duplicate id is one card, equal ranks
    // tie-break by trimmed key, id-less cards never collapse.
    let task = |id: &str, key: &str| -> TaskItem {
        serde_json::from_value(serde_json::json!({
            "id": id, "key": key, "scope": "global", "title": key,
            "status": "todo", "rank": 1.0
        }))
        .unwrap()
    };
    let tasks = vec![
        task(" k2 ", " ADE-2 "),
        task("k1", "ADE-1"),
        task("k2", "ADE-2"),
        task(" ", "ADE-0"),
        task("", "ADE-0"),
    ];
    let keys: Vec<&str> = tasks_in_column(&tasks, TaskStatus::Todo)
        .iter()
        .map(|t| t.key.trim())
        .collect();
    assert_eq!(keys, ["ADE-0", "ADE-0", "ADE-1", "ADE-2"]);
}

#[test]
fn stamp_sorts_use_instants_not_spellings() {
    // Schedules: fractional seconds and numeric offsets
    // sort by instant. Lexically "09:00:00.500Z" precedes
    // "09:00:00Z" and a +07:00 stamp reads seven hours
    // late; neither may order the list. An unparseable
    // dated stamp sorts after dated ones, not by spelling.
    let mut frac = schedule("s-frac", "frac");
    frac.next_run_at = Some("2026-12-20T09:00:00.500Z".to_string());
    let mut plain = schedule("s-plain", "plain");
    plain.next_run_at = Some("2026-12-20T09:00:00Z".to_string());
    let mut offset = schedule("s-offset", "offset");
    // 15:00+07:00 is 08:00Z: earliest of the dated three.
    offset.next_run_at = Some("2026-12-20T15:00:00+07:00".to_string());
    let mut garbage = schedule("s-garbage", "garbage");
    garbage.next_run_at = Some("2026-12-20".to_string());
    let all = [frac, garbage, plain, offset];
    let mut refs: Vec<&Schedule> = all.iter().collect();
    sort_schedules(&mut refs);
    let ids: Vec<&str> = refs.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["s-offset", "s-plain", "s-frac", "s-garbage"]);

    // Side chats oldest-first by created instant: the
    // +07:00 child was created first despite its later
    // wall-clock spelling.
    let fork = |source: &str| ThreadOrg {
        forked_from: Some(ForkLineageSummary {
            thread_id: source.to_string(),
            side_chat: Some(true),
            ..ForkLineageSummary::default()
        }),
        ..ThreadOrg::default()
    };
    let threads = vec![
        thread("c-z", "p1", "2026-12-19T02:00:00Z"),
        thread("c-offset", "p1", "2026-12-19T08:00:00+07:00"),
    ];
    let mut org = HashMap::new();
    org.insert("c-z".to_string(), fork("t1"));
    org.insert("c-offset".to_string(), fork("t1"));
    let ids: Vec<&str> = side_chats_of("t1", &threads, &org)
        .iter()
        .map(|t| t.id.as_str())
        .collect();
    assert_eq!(ids, ["c-offset", "c-z"]);
}

#[test]
fn search_starts_canonicalize_and_paging_stops_at_saturation() {
    // History: blank/padded filter words never go on the
    // wire as real filters.
    let mut history = HistorySearchState::default();
    let effect = history
        .start(koko_protocol::projects::HistorySearchParams {
            project_id: Some("  ".to_string()),
            query: Some(" bug ".to_string()),
            updated_after: Some(" 2026-12-01T00:00:00Z ".to_string()),
            updated_before: Some(String::new()),
            ..Default::default()
        })
        .unwrap();
    assert!(effect.params.get("project_id").is_none());
    assert_eq!(effect.params["query"], "bug");
    assert_eq!(effect.params["updated_after"], "2026-12-01T00:00:00Z");
    assert!(effect.params.get("updated_before").is_none());

    // Find: a blank thread searches nothing and starts no
    // paging; padding folds, the limit clamps to the
    // documented cap, blank date bounds drop.
    let mut find = FindState::default();
    assert!(
        find.start(ThreadsFindParams {
            thread_id: "  ".to_string(),
            query: "x".to_string(),
            case_sensitive: None,
            limit: None,
            offset: None,
            from_at: None,
            to_at: None,
        })
        .is_none()
    );
    assert!(!find.loading, "no page was started");
    let effect = find
        .start(ThreadsFindParams {
            thread_id: " t1 ".to_string(),
            query: "x".to_string(),
            case_sensitive: None,
            limit: Some(50_000),
            offset: None,
            from_at: Some(" ".to_string()),
            to_at: Some(" 2026-12-20T00:00:00Z ".to_string()),
        })
        .unwrap();
    assert_eq!(effect.params["thread_id"], "t1");
    assert_eq!(effect.params["limit"], 1000);
    assert!(effect.params.get("from_at").is_none());
    assert_eq!(effect.params["to_at"], "2026-12-20T00:00:00Z");

    // A later page omitting the total keeps the known
    // total instead of erasing it.
    let page = |total: Option<u32>| -> ThreadsFindResult {
        serde_json::from_value(serde_json::json!({
            "hits": [{"seq": 1, "part": "message", "item_id": "m1",
                      "offset": 0, "length": 1, "snippet": "x"}],
            "truncated": true, "total": total, "through_seq": 9
        }))
        .unwrap()
    };
    assert!(find.fold_page(&page(Some(40)), 0));
    assert_eq!(find.total, Some(40));
    assert!(find.next_page().is_some());
    assert!(find.fold_page(&page(None), 1));
    assert_eq!(find.total, Some(40), "omitted total does not erase");
    // Saturated loaded count offers no further page.
    find.loaded = u32::MAX;
    assert_eq!(find.next_offset(), None);
    assert!(find.next_page().is_none());

    // Git log: blank query is no search; an append page
    // with no branch keeps the first page's branch, while
    // a fresh graph clears it.
    let mut graph = GitLogState::default();
    let effect = graph
        .start(GitLogParams {
            thread_id: "t1".to_string(),
            limit: None,
            offset: None,
            all_branches: false,
            query: Some("  ".to_string()),
        })
        .unwrap();
    assert!(effect.params.get("query").is_none());
    let commits = |hash: &str, branch: Option<&str>| GitLogResult {
        commits: vec![GitLogEntry {
            hash: hash.to_string(),
            ..GitLogEntry::default()
        }],
        branch: branch.map(str::to_string),
        has_more: true,
    };
    assert!(graph.fold_page(commits("a", Some("main")), 0));
    assert!(graph.next_page().is_some());
    assert!(graph.fold_page(commits("b", None), 1));
    assert_eq!(graph.branch.as_deref(), Some("main"));
    graph
        .start(GitLogParams {
            thread_id: "t1".to_string(),
            limit: None,
            offset: None,
            all_branches: false,
            query: None,
        })
        .unwrap();
    assert!(graph.fold_page(commits("c", None), 0));
    assert_eq!(graph.branch, None, "fresh graph clears the branch");
}

#[test]
fn task_column_ties_break_by_id_and_weekly_days_sort() {
    // Equal rank and key: the card identity left is the
    // id, so tied cards cannot flip with daemon order.
    let task = |id: &str| -> TaskItem {
        serde_json::from_value(serde_json::json!({
            "id": id, "key": "ADE-1", "scope": "global", "title": id,
            "status": "todo", "rank": 1.0
        }))
        .unwrap()
    };
    let tasks = vec![task("t-b"), task("t-a")];
    let ids: Vec<&str> = tasks_in_column(&tasks, TaskStatus::Todo)
        .iter()
        .map(|t| t.id.as_str())
        .collect();
    assert_eq!(ids, vec!["t-a", "t-b"]);

    // Weekdays label in week order however the daemon
    // listed them (duplicates still collapse).
    assert_eq!(
        timing_label(&ScheduleTiming::Weekly {
            days: vec![5, 1, 5, 0],
            time: "08:30".to_string()
        }),
        "Sun Mon Fri 08:30"
    );
}
