use std::collections::{HashMap, HashSet};

use super::*;
use crate::sidebar::parse_rfc3339_ms;
use koko_protocol::model::{ProviderInstance, ThreadSearchHit, ThreadStatus, ThreadSummary};
use koko_protocol::projects::{
    GitLogEntry, GitLogParams, GitLogResult, MemberStatus, NoteSummary, ProjectDetail, ProjectKind,
    ProjectMember, ProjectRoot, ProjectsScanReposResult, RootAccess, RootDraft, RootProblemKind,
    Schedule, ScheduleDraft, ScheduleMachine, ScheduleMissed, ScheduleThreadPolicy, ScheduleTiming,
    SchedulesChangedNotification, TaskItem, TaskStatus, ThreadOrg, ThreadsFindParams,
    ThreadsFindResult,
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
    let mut existing = scan.clone();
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
