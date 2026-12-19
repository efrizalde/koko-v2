use super::*;

#[test]
fn schedule_detail_and_notes_search_fold_into_state() {
    let mut koko = Koko {
        m8_error: "stale".to_string(),
        ..Koko::default()
    };
    let detail: koko_protocol::projects::ScheduleDetail =
        serde_json::from_value(json!({"schedule": {
            "id": "s1", "name": "Daily", "prompt": "p",
            "project_id": "p1",
            "provider": {"kind": "codex", "instance": "default"},
            "machine": {"kind": "home"},
            "timing": {"kind": "daily", "time": "09:00"},
            "enabled": true
        }, "runs": []}))
        .unwrap();
    assert!(koko.fold_m8_detail(&LinkEvent::ScheduleDetail(Box::new(detail))));
    assert_eq!(koko.m8.schedules.len(), 1);
    assert_eq!(koko.m8.schedules[0].name, "Daily");
    assert!(koko.m8_error.is_empty());
    let hits: koko_protocol::projects::NotesSearchResult =
        serde_json::from_value(json!({"results": [
            {"id": "n1", "snippet": "hi"}]}))
        .unwrap();
    assert!(koko.fold_m8_detail(&LinkEvent::NotesSearch(Box::new(hits))));
    assert_eq!(koko.m8_note_search[0].id, "n1");
    // Non-detail events are not claimed.
    assert!(!koko.fold_m8_detail(&LinkEvent::Lagged));
}

fn schedule_detail(id: &str, runs: serde_json::Value) -> LinkEvent {
    let detail: koko_protocol::projects::ScheduleDetail =
        serde_json::from_value(json!({"schedule": {
            "id": id, "name": "Daily", "prompt": "p",
            "project_id": "p1",
            "provider": {"kind": "codex", "instance": "default"},
            "machine": {"kind": "home"},
            "timing": {"kind": "daily", "time": "09:00"},
            "enabled": true
        }, "runs": runs}))
        .unwrap();
    LinkEvent::ScheduleDetail(Box::new(detail))
}

#[test]
fn schedule_runs_mount_only_for_the_open_schedule() {
    let mut koko = Koko {
        m8_schedule_detail_id: "s1".to_string(),
        ..Koko::default()
    };
    // Asked, not answered: loading, no rows.
    assert_eq!(koko.schedule_runs_empty(), "Loading run history\u{2026}");
    assert!(koko.schedule_run_rows().is_empty());
    assert!(koko.fold_m8_detail(&schedule_detail(
        "s1",
        json!([{"id": "r1", "schedule_id": "s1", "trigger": "manual",
                "started_at": "2026-12-19T09:00:00Z",
                "outcome": "failed", "reason": "boom"}])
    )));
    let rows = koko.schedule_run_rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].outcome, "Failed");
    assert_eq!(rows[0].trigger, "manual");
    assert_eq!(rows[0].detail, "boom");
    assert!(koko.schedule_runs_empty().is_empty());
    // Opening another schedule hides s1's history until its
    // own answer folds; an empty history says so.
    koko.m8_schedule_detail_id = "s2".to_string();
    assert!(koko.schedule_run_rows().is_empty());
    assert!(koko.fold_m8_detail(&schedule_detail("s2", json!([]))));
    assert_eq!(koko.schedule_runs_empty(), "No runs recorded yet.");
}

#[test]
fn note_search_mounts_hits_with_titles_and_pending() {
    let mut koko = Koko::default();
    koko.m8.notes = vec![
        serde_json::from_value(json!({
            "id": "n1", "scope": "global", "title": "Rent",
            "preview": "due", "checklist": {"done": 0, "total": 0}
        }))
        .unwrap(),
    ];
    koko.m8_note_search_query = "rent".to_string();
    koko.m8_note_search_pending = true;
    assert_eq!(koko.note_search_empty(), "Searching\u{2026}");
    let hits: koko_protocol::projects::NotesSearchResult =
        serde_json::from_value(json!({"results": [
            {"id": "n1", "snippet": "rent due"},
            {"id": "n9", "snippet": "elsewhere"}]}))
        .unwrap();
    assert!(koko.fold_m8_detail(&LinkEvent::NotesSearch(Box::new(hits))));
    assert!(!koko.m8_note_search_pending);
    let rows = koko.note_search_rows();
    assert_eq!(rows[0].title, "Rent");
    // A hit outside the loaded list keeps its id, not a guess.
    assert_eq!(rows[1].title, "n9");
    assert!(koko.note_search_empty().is_empty());
    // Clearing the query unmounts the hits.
    koko.m8_note_search_query.clear();
    assert!(koko.note_search_rows().is_empty());
}

#[test]
fn tidy_offer_mounts_summary_and_snooze() {
    let mut koko = Koko::default();
    assert!(koko.tidy_summary().is_empty());
    koko.m8_tidy_project = "p1".to_string();
    assert!(koko.tidy_summary().starts_with("Checking stale notes"));
    let offer: koko_protocol::projects::TidyOffer =
        serde_json::from_value(json!({"stale": ["a", "b", "c", "d", "e"], "offer": true})).unwrap();
    assert!(koko.fold_m8_detail(&LinkEvent::NotesTidyOffer(Box::new(offer))));
    assert!(koko.tidy_summary().contains("5 stale notes"));
    let snoozed: koko_protocol::projects::TidyOffer =
        serde_json::from_value(json!({"stale": ["a"], "offer": false,
               "snoozed_until": "2026-12-26T00:00:00Z"}))
        .unwrap();
    assert!(koko.fold_m8_detail(&LinkEvent::NotesTidyOffer(Box::new(snoozed))));
    assert!(koko.tidy_summary().contains("snoozed until"));
}

fn roots_editor_koko() -> Koko {
    let mut koko = Koko::default();
    koko.m8_editor.kind = "roots".to_string();
    koko.m8_editor.id = "p1".to_string();
    koko.m8_editor.roots_revision = 3;
    koko.m8_editor.roots_preview_project = "p1".to_string();
    koko
}

fn preview(value: serde_json::Value) -> LinkEvent {
    let result: koko_protocol::projects::ProjectsRootsPreviewResult =
        serde_json::from_value(value).unwrap();
    LinkEvent::RootsPreview(Box::new(result))
}

#[test]
fn roots_preview_folds_into_editor_with_revision() {
    // Regression: fold_m8_detail used to swallow the answer
    // before the editor arm in fold() could see it.
    let mut koko = roots_editor_koko();
    koko.m8_editor.body = "/docs".to_string();
    assert!(koko.fold_m8_detail(&preview(json!({
        "candidates": [{"path": "/docs", "canonical": "/real/docs",
            "alias": "docs", "is_git": true, "access": "read_write"}],
        "revision": 4
    }))));
    assert_eq!(koko.m8_editor.roots_revision, 4);
    assert_eq!(koko.m8_editor.roots.len(), 1);
    assert_eq!(koko.m8_editor.roots[0].path, "/real/docs");
    assert_eq!(
        koko.m8_editor.roots[0].access,
        koko_protocol::projects::RootAccess::ReadWrite
    );
    assert!(koko.m8_editor.body.is_empty());
    assert!(koko.m8_editor.preview.contains("Added docs"));
}

#[test]
fn roots_preview_problem_and_stale_answers_do_not_add() {
    let mut koko = roots_editor_koko();
    assert!(koko.fold_m8_detail(&preview(json!({
        "candidates": [{"path": "/nope", "alias": "nope",
            "problem": {"kind": "not_found", "message": "No such folder."}}],
        "revision": 3
    }))));
    assert!(koko.m8_editor.roots.is_empty());
    assert_eq!(koko.m8_editor.problems, "No such folder.");
    // A late answer for another project's editor drops.
    koko.m8_editor.roots_preview_project = "other".to_string();
    assert!(koko.fold_m8_detail(&preview(json!({
        "candidates": [{"path": "/docs", "alias": "docs"}],
        "revision": 9
    }))));
    assert!(koko.m8_editor.roots.is_empty());
    assert_eq!(koko.m8_editor.roots_revision, 3);
}

#[test]
fn roots_preview_keeps_narrower_drafted_access() {
    let mut koko = roots_editor_koko();
    koko.m8_editor
        .roots
        .push(koko_protocol::projects::RootDraft {
            id: Some("r1".to_string()),
            path: "/docs".to_string(),
            alias: Some("docs".to_string()),
            access: koko_protocol::projects::RootAccess::ReadOnly,
        });
    assert!(koko.fold_m8_detail(&preview(json!({
        "candidates": [{"path": "/docs", "alias": "docs",
            "access": "read_write", "existing_root_id": "r1"}],
        "revision": 4
    }))));
    assert_eq!(koko.m8_editor.roots.len(), 1);
    assert_eq!(
        koko.m8_editor.roots[0].access,
        koko_protocol::projects::RootAccess::ReadOnly
    );
}

#[test]
fn browse_scan_members_map_rows_render_folded_results() {
    let mut koko = roots_editor_koko();
    let browse: koko_protocol::projects::ProjectsBrowseResult = serde_json::from_value(json!({
        "path": "/home/u", "parent": "/home", "has_more": true,
        "directories": [{"name": "docs", "path": "/home/u/docs"}]
    }))
    .unwrap();
    assert!(koko.fold_m8_detail(&LinkEvent::ProjectsBrowse(Box::new(browse))));
    let rows = koko.browse_rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].path, "/home/u/docs");

    let scan: koko_protocol::projects::ProjectsScanReposResult = serde_json::from_value(json!({
        "path": "/home/u/group", "name": "group", "is_git": false,
        "candidates": [
            {"path": "api", "name": "api", "branch": "main"},
            {"path": "api/vendor", "name": "vendor",
             "submodule_of": "api"}
        ],
        "rejected": [{"path": "/x", "reason": "not a folder"}]
    }))
    .unwrap();
    assert!(koko.fold_m8_detail(&LinkEvent::ScanRepos(Box::new(scan))));
    let rows = koko.scan_rows();
    assert_eq!(rows.len(), 3);
    assert!(rows[0].pickable && rows[0].detail.contains("main"));
    assert!(!rows[1].pickable && rows[1].badge.contains("submodule"));
    assert!(!rows[2].pickable && rows[2].badge == "rejected");
    assert!(koko.scan_summary().contains("group"));

    koko.m8_detail_kind = "members".to_string();
    koko.m8_detail_project = "p1".to_string();
    koko.m8_members_project = "p1".to_string();
    let members: koko_protocol::projects::ProjectsMembersStatusResult =
        serde_json::from_value(json!({
            "members": [{"path": "api", "name": "api", "status": "ok",
                "branch": "main", "dirty_files": 2}],
            "agents_md": true,
            "pending": [{"path": "web", "name": "web",
                "problem": {"message": "clone failed"}}]
        }))
        .unwrap();
    assert!(koko.fold_m8_detail(&LinkEvent::MembersStatus(Box::new(members))));
    let rows = koko.member_rows();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].status, "ok");
    assert!(rows[0].detail.contains("2 uncommitted"));
    assert!(rows[1].pending && rows[1].detail.contains("clone failed"));
    assert!(koko.detail_can_retry());
    assert!(koko.detail_summary().contains("AGENTS.md"));
    // Another project's panel never shows these members.
    koko.m8_detail_project = "p2".to_string();
    assert!(koko.member_rows().is_empty());
    assert!(!koko.detail_can_retry());

    koko.m8_detail_kind = "map".to_string();
    koko.m8_detail_project = "p1".to_string();
    let map: koko_protocol::projects::ProjectsMapResult = serde_json::from_value(json!({
        "project_id": "p1",
        "map": {"built_at": "2026-12-19T00:00:00Z",
            "repos": [{"path": ".", "name": "api", "branch": "main",
                "default_branch": "main",
                "head": "abcdef123456", "files": 42}],
            "layout": [{"repo": ".", "path": "src", "files": 30,
                "name": "api", "manifest": "cargo"}],
            "commands": [{"repo": ".", "source": "package.json",
                "name": "test", "run": "bun test"}],
            "busy": [{"repo": ".", "path": "src", "commits": 5}],
            "removed": [{"repo": ".", "kind": "renamed",
                "path": "src/new.rs", "from": "src/old.rs",
                "commit": "1234567890ab", "date": "2026-12-18",
                "subject": "rename module"}]}
    }))
    .unwrap();
    assert!(koko.fold_m8_detail(&LinkEvent::ProjectMap(Box::new(map))));
    let rows = koko.map_rows();
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0].badge, "repo");
    assert!(rows[0].detail.contains("42 files"));
    assert!(rows[0].detail.contains("abcdef1"));
    assert_eq!(rows[1].badge, "layout");
    assert_eq!(rows[1].title, "src");
    assert!(rows[1].detail.contains("30 files"));
    assert!(rows[1].detail.contains("cargo"));
    assert_eq!(rows[2].badge, "command");
    assert_eq!(rows[3].badge, "busy");
    assert_eq!(rows[4].badge, "renamed");
    assert_eq!(rows[4].title, "src/new.rs");
    assert!(rows[4].detail.contains("from src/old.rs"));
    assert!(rows[4].detail.contains("rename module"));
    assert!(koko.detail_summary().contains("1 repos"));
    assert!(koko.detail_summary().contains("1 layout areas"));
    assert!(koko.detail_summary().contains("1 removed/renamed"));
    koko.m8_detail_project = "p2".to_string();
    assert!(koko.map_rows().is_empty());
}

fn group_koko(kind: &str, path: &str) -> Koko {
    let mut koko = roots_editor_koko();
    let project: koko_protocol::projects::ProjectDetail = serde_json::from_value(json!({
        "id": "p1", "name": "group", "path": path, "kind": kind,
        "members": [
            {"path": "api", "name": "api"},
            {"path": "legacy", "name": "legacy"}
        ]
    }))
    .unwrap();
    koko.m8.fold_projects(vec![project]);
    koko
}

fn fold_scan(koko: &mut Koko, path: &str) {
    let scan: koko_protocol::projects::ProjectsScanReposResult = serde_json::from_value(json!({
        "path": path, "name": "group", "is_git": false,
        "candidates": [
            {"path": "web", "name": "web", "branch": "main"},
            {"path": "api", "name": "api", "branch": "main"},
            {"path": "api/vendor", "name": "vendor",
             "submodule_of": "api"}
        ],
        "rejected": []
    }))
    .unwrap();
    assert!(koko.fold_m8_detail(&LinkEvent::ScanRepos(Box::new(scan))));
}

#[test]
fn scan_member_selection_preselects_toggles_and_applies() {
    let mut koko = group_koko("group", "/home/u/group");
    fold_scan(&mut koko, "/home/u/group");
    // Current members preselected, including unscanned
    // "legacy", so apply cannot silently drop it.
    assert_eq!(koko.m8_scan_selected, ["api", "legacy"]);
    assert!(koko.scan_can_apply_members());
    let rows = koko.scan_rows();
    assert!(!rows[0].selected && rows[1].selected);
    // Submodules never toggle.
    koko.toggle_scan_member("api/vendor");
    assert_eq!(koko.m8_scan_selected, ["api", "legacy"]);
    koko.toggle_scan_member("web");
    let req = koko.scan_apply_members_request().unwrap();
    assert_eq!(req.method, "projects.update");
    // Scan order first (primary = web), preserved member last.
    assert_eq!(req.params["members"], json!(["web", "api", "legacy"]));
    // Dropping below two members blocks apply.
    koko.toggle_scan_member("web");
    koko.toggle_scan_member("api");
    assert_eq!(koko.m8_scan_selected, ["legacy"]);
    assert!(!koko.scan_can_apply_members());
    assert!(koko.scan_apply_members_request().is_none());
    assert!(koko.scan_members_note().contains("at least 2"));
}

#[test]
fn scan_member_apply_needs_group_folder_scan() {
    // Single project folder: no conversion exists on the
    // wire, so selection stays off and the note says why.
    let mut koko = group_koko("single", "/home/u/group");
    fold_scan(&mut koko, "/home/u/group");
    assert!(koko.m8_scan_selected.is_empty());
    assert!(!koko.scan_can_apply_members());
    assert!(!koko.scan_can_create_group());
    assert!(koko.scan_members_note().contains("converting"));
    koko.toggle_scan_member("web");
    assert!(koko.m8_scan_selected.is_empty());
    assert!(koko.scan_confirm_request().is_none());
    // Group project but a different, new folder scanned:
    // members cannot apply to this project, but the scan
    // can create a new group project there.
    let mut koko = group_koko("group", "/home/u/group");
    fold_scan(&mut koko, "/home/u/elsewhere");
    assert!(koko.m8_scan_selected.is_empty());
    assert!(!koko.scan_can_apply_members());
    assert!(koko.scan_can_create_group());
    assert!(koko.scan_members_note().contains("new group"));
    assert!(koko.scan_apply_members_request().is_none());
}

#[test]
fn scan_creates_group_project_and_folds_answer() {
    // Single project editor, new folder scanned: selecting
    // two candidates confirms via projects.add group.
    let mut koko = group_koko("single", "/home/u/single");
    fold_scan(&mut koko, "/home/u/elsewhere");
    assert!(koko.scan_can_create_group());
    koko.toggle_scan_member("api/vendor");
    assert!(koko.m8_scan_selected.is_empty());
    koko.toggle_scan_member("api");
    assert!(koko.scan_confirm_request().is_none());
    koko.toggle_scan_member("web");
    let req = koko.scan_confirm_request().unwrap();
    assert_eq!(req.method, "projects.add");
    assert_eq!(req.params["path"], "/home/u/elsewhere");
    assert_eq!(req.params["kind"], "group");
    // Scan order first: web is primary.
    assert_eq!(req.params["members"], json!(["web", "api"]));
    // The typed answer upserts the group and clears the
    // scan so it cannot confirm twice.
    let project: koko_protocol::projects::ProjectDetail = serde_json::from_value(json!({
        "id": "p9", "name": "elsewhere", "path": "/home/u/elsewhere",
        "kind": "group",
        "members": [{"path": "web", "name": "web"},
                    {"path": "api", "name": "api"}]
    }))
    .unwrap();
    koko.fold_project_added(project);
    assert!(koko.m8.projects.iter().any(|p| p.id == "p9"
        && p.kind == koko_protocol::projects::ProjectKind::Group
        && p.members.len() == 2));
    assert!(koko.m8_scan.is_none());
    assert!(koko.m8_scan_selected.is_empty());
    // A scan the daemon says is already a project never
    // offers creation, even for an unknown project id.
    let scan: koko_protocol::projects::ProjectsScanReposResult = serde_json::from_value(json!({
        "path": "/home/u/taken", "name": "taken", "is_git": false,
        "existing_project_id": "p-other",
        "candidates": [
            {"path": "web", "name": "web"},
            {"path": "api", "name": "api"}
        ]
    }))
    .unwrap();
    assert!(koko.fold_m8_detail(&LinkEvent::ScanRepos(Box::new(scan))));
    assert!(!koko.scan_can_create_group());
    assert!(koko.scan_members_note().contains("converting"));
    koko.toggle_scan_member("web");
    assert!(koko.m8_scan_selected.is_empty());
}

#[test]
fn members_retry_copy_large_needs_confirm() {
    let mut koko = roots_editor_koko();
    koko.m8_detail_kind = "members".to_string();
    koko.m8_detail_project = "p1".to_string();
    koko.m8_members_project = "p1".to_string();
    let members: koko_protocol::projects::ProjectsMembersStatusResult =
        serde_json::from_value(json!({
            "members": [],
            "pending": [{"path": "web", "name": "web"}]
        }))
        .unwrap();
    assert!(koko.fold_m8_detail(&LinkEvent::MembersStatus(Box::new(members))));
    assert!(koko.detail_can_retry());
    // Copy-large without the confirm step sends nothing.
    assert!(
        koko.members_retry_request(projects::LargeCopy::Copy)
            .is_none()
    );
    // Plain retry omits copy_large and clears any confirm.
    koko.m8_retry_confirm = true;
    let req = koko
        .members_retry_request(projects::LargeCopy::Skip)
        .unwrap();
    assert_eq!(req.method, "projects.members.retry");
    assert!(req.params.get("copy_large").is_none());
    assert!(!koko.m8_retry_confirm);
    // Confirm step, then copy-large goes out once.
    koko.m8_retry_confirm = true;
    let req = koko
        .members_retry_request(projects::LargeCopy::Copy)
        .unwrap();
    assert_eq!(req.params["copy_large"], true);
    assert!(!koko.m8_retry_confirm);
    assert!(
        koko.members_retry_request(projects::LargeCopy::Copy)
            .is_none()
    );
}

#[test]
fn begin_project_members_opens_panel_and_asks_status() {
    let mut koko = Koko {
        m8_detail_kind: "map".to_string(),
        m8_detail_project: "old".to_string(),
        m8_retry_confirm: true,
        ..Koko::default()
    };
    let req = koko.begin_project_members("p1").unwrap();
    assert_eq!(req.method, "projects.members.status");
    assert_eq!(req.params["project_id"], "p1");
    assert_eq!(koko.m8_detail_kind, "members");
    assert_eq!(koko.m8_detail_project, "p1");
    assert_eq!(koko.m8_members_project, "p1");
    assert!(koko.m8_members.is_none());
    assert!(!koko.m8_retry_confirm);
}
