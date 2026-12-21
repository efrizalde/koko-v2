//! Stale M8 detail answers: the typed detail reads
//! (members, map, tidy, browse, scan, roots preview,
//! schedule runs/preview, note detail) carry no tag and
//! mostly no identity, so an answer to a superseded ask
//! folded over the current slot: another project's
//! members under this panel (retry then acted on them),
//! a tidy offer for the project since switched, a scan
//! for the folder since left arming group creation, a
//! roots preview appending the folder since replaced, a
//! gone-note answer settling the note since opened. The
//! link drops stale search/find/graph answers; these
//! reads are counted here instead.

use super::*;

fn live_koko() -> Koko {
    let mut koko = Koko::default();
    koko.link.on_open();
    for frame in [
        json!({"id": 1, "result": {
            "version": "0.1.6", "protocol_version": 1,
            "environment_id": "env-1", "hostname": "box", "os": "linux",
            "arch": "x86_64", "data_dir": "/tmp/k", "scopes": [],
            "started_at": "2026-12-09T00:00:00Z",
            "machine_id": "env-1", "features": []
        }}),
        json!({"id": 2, "result": {"projects": []}}),
        json!({"id": 3, "result": {"threads": [], "head_seq": 5}}),
        json!({"id": 4, "result": {
            "subscription_id": "s1", "head_seq": 5, "replay_ready": true
        }}),
        json!({"method": "events.ready", "params": {
            "subscription_id": "s1", "head_seq": 5
        }}),
    ] {
        koko.link.on_frame(&frame.to_string());
    }
    assert!(koko.link.is_live());
    koko.socket_open = true;
    koko.socket_resource = Some(1);
    koko
}

fn m8(koko: &mut Koko, store: &mut Store, source: &str, args: &[Value]) {
    let _ = koko.answer_m8(store, source, args).unwrap();
}

fn editor(koko: &mut Koko, store: &mut Store, source: &str, args: &[Value]) {
    let _ = koko.answer_m8_editor(store, source, args).unwrap();
}

fn members(name: &str) -> LinkEvent {
    let status: koko_protocol::projects::ProjectsMembersStatusResult =
        serde_json::from_value(json!({
            "members": [{"path": name, "name": name, "status": "ok"}],
            "pending": [{"path": "web", "name": "web"}]
        }))
        .unwrap();
    LinkEvent::MembersStatus(Box::new(status))
}

fn project_map(id: &str) -> LinkEvent {
    let map: koko_protocol::projects::ProjectsMapResult = serde_json::from_value(json!({
        "project_id": id,
        "map": {"built_at": "2026-12-19T00:00:00Z", "repos": [],
            "layout": [], "commands": [], "busy": [], "removed": []}
    }))
    .unwrap();
    LinkEvent::ProjectMap(Box::new(map))
}

#[test]
fn stale_members_and_map_answers_drop() {
    let mut koko = live_koko();
    let mut store = Store::default();
    // Open p1's members, switch to p2 before p1 answers:
    // p1's members must not paint (or arm retry) under p2.
    editor(&mut koko, &mut store, "projectMembers", &[Value::str("p1")]);
    editor(&mut koko, &mut store, "projectMembers", &[Value::str("p2")]);
    assert!(koko.fold_m8_detail(&members("api")));
    assert!(koko.m8_members.is_none());
    assert!(koko.member_rows().is_empty());
    assert!(!koko.detail_can_retry());
    assert!(koko.fold_m8_detail(&members("web")));
    assert_eq!(koko.member_rows()[0].name, "web");
    assert!(koko.detail_can_retry());
    // Closing the panel invalidates the refresh in flight.
    editor(&mut koko, &mut store, "projectMembers", &[Value::str("p2")]);
    assert!(koko.m8_detail_kind.is_empty());
    // Map: p1's answer after switching to p2 drops, and
    // p2's own answer still folds.
    editor(&mut koko, &mut store, "projectMap", &[Value::str("p1")]);
    editor(&mut koko, &mut store, "projectMap", &[Value::str("p2")]);
    assert!(koko.fold_m8_detail(&project_map("p1")));
    assert!(koko.m8_project_map.is_none());
    assert!(koko.fold_m8_detail(&project_map("p2")));
    assert_eq!(koko.m8_project_map.as_ref().unwrap().project_id, "p2");
    // A stale members failure neither closes the panel
    // since opened nor paints its error over it.
    editor(&mut koko, &mut store, "projectMembers", &[Value::str("p1")]);
    editor(&mut koko, &mut store, "projectMembers", &[Value::str("p2")]);
    koko.fold(
        &mut store,
        vec![LinkEvent::M8CallFailed {
            method: "projects.members.status".to_string(),
            message: "old boom".to_string(),
        }],
    );
    assert_eq!(koko.m8_detail_project, "p2");
    assert!(koko.m8_error.is_empty());
    assert!(koko.fold_m8_detail(&members("web")));
    assert_eq!(koko.member_rows()[0].name, "web");
}

#[test]
fn stale_tidy_and_schedule_runs_answers_drop() {
    let mut koko = live_koko();
    let mut store = Store::default();
    // Tidy check p1, then p2: p1's offer must not show
    // (or start/snooze) under p2's name.
    m8(&mut koko, &mut store, "tidyCheck", &[Value::str("p1")]);
    m8(&mut koko, &mut store, "tidyCheck", &[Value::str("p2")]);
    let offer: koko_protocol::projects::TidyOffer =
        serde_json::from_value(json!({"stale": ["a"], "offer": true})).unwrap();
    assert!(koko.fold_m8_detail(&LinkEvent::NotesTidyOffer(Box::new(offer))));
    assert!(koko.m8_tidy_offer.is_none());
    assert!(koko.tidy_summary().starts_with("Checking stale notes"));
    let offer: koko_protocol::projects::TidyOffer =
        serde_json::from_value(json!({"stale": ["a", "b"], "offer": true})).unwrap();
    assert!(koko.fold_m8_detail(&LinkEvent::NotesTidyOffer(Box::new(offer))));
    assert!(koko.tidy_summary().contains("2 stale notes"));
    // Runs for s1, then s2: s1's history must not become
    // the open panel's (leaving s2 loading forever).
    m8(&mut koko, &mut store, "scheduleRuns", &[Value::str("s1")]);
    m8(&mut koko, &mut store, "scheduleRuns", &[Value::str("s2")]);
    let detail = |id: &str| {
        let detail: koko_protocol::projects::ScheduleDetail =
            serde_json::from_value(json!({"schedule": {
                "id": id, "name": "Daily", "prompt": "p",
                "project_id": "p1",
                "provider": {"kind": "codex", "instance": "default"},
                "machine": {"kind": "home"},
                "timing": {"kind": "daily", "time": "09:00"},
                "enabled": true
            }, "runs": []}))
            .unwrap();
        LinkEvent::ScheduleDetail(Box::new(detail))
    };
    assert!(koko.fold_m8_detail(&detail("s1")));
    assert_ne!(koko.m8_schedule_runs_for, "s1");
    assert_eq!(koko.schedule_runs_empty(), "Loading run history\u{2026}");
    assert!(koko.fold_m8_detail(&detail("s2")));
    assert_eq!(koko.schedule_runs_empty(), "No runs recorded yet.");
    // Closing the runs panel invalidates its in-flight ask.
    m8(&mut koko, &mut store, "scheduleRuns", &[Value::str("s1")]);
    m8(&mut koko, &mut store, "scheduleRuns", &[Value::str("s1")]);
    assert!(koko.m8_schedule_detail_id.is_empty());
    assert!(koko.fold_m8_detail(&detail("s1")));
    assert_ne!(koko.m8_schedule_runs_for, "s1");
}

#[test]
fn stale_browse_scan_and_roots_preview_drop() {
    let mut koko = live_koko();
    let mut store = Store::default();
    editor(
        &mut koko,
        &mut store,
        "m8EditorOpen",
        &[Value::str("roots"), Value::str("p1")],
    );
    // Browse /a, pick /b before /a answers: /a's listing
    // must not paint under /b.
    koko.m8_editor.body = "/a".to_string();
    editor(&mut koko, &mut store, "rootsBrowse", &[]);
    editor(
        &mut koko,
        &mut store,
        "rootsBrowsePick",
        &[Value::str("/b")],
    );
    let browse = |path: &str| {
        let browse: koko_protocol::projects::ProjectsBrowseResult = serde_json::from_value(json!({
            "path": path, "parent": "/",
            "directories": [{"name": "docs", "path": format!("{path}/docs")}]
        }))
        .unwrap();
        LinkEvent::ProjectsBrowse(Box::new(browse))
    };
    assert!(koko.fold_m8_detail(&browse("/a")));
    assert!(koko.m8_browse.is_none());
    assert!(koko.fold_m8_detail(&browse("/b")));
    assert_eq!(koko.browse_rows()[0].path, "/b/docs");
    // Scan /a, then /b: /a's scan must not arm group
    // creation (or member picks) in this editor.
    koko.m8_editor.body = "/a".to_string();
    editor(&mut koko, &mut store, "rootsScan", &[]);
    koko.m8_editor.body = "/b".to_string();
    editor(&mut koko, &mut store, "rootsScan", &[]);
    let scan = |path: &str| {
        let scan: koko_protocol::projects::ProjectsScanReposResult =
            serde_json::from_value(json!({
                "path": path, "name": "group", "is_git": false,
                "candidates": [
                    {"path": "api", "name": "api"},
                    {"path": "web", "name": "web"}
                ],
                "rejected": []
            }))
            .unwrap();
        LinkEvent::ScanRepos(Box::new(scan))
    };
    assert!(koko.fold_m8_detail(&scan("/a")));
    assert!(koko.m8_scan.is_none());
    assert!(!koko.scan_can_create_group());
    assert!(koko.fold_m8_detail(&scan("/b")));
    assert!(koko.scan_summary().contains("/b"));
    // Preview /a, replace with /b and preview again: /a's
    // candidate must not append to the draft (and /b's
    // answer must not then drop as already settled).
    koko.m8_editor.body = "/a".to_string();
    editor(&mut koko, &mut store, "rootsPreview", &[]);
    koko.m8_editor.body = "/b".to_string();
    editor(&mut koko, &mut store, "rootsPreview", &[]);
    let preview = |path: &str| {
        let result: koko_protocol::projects::ProjectsRootsPreviewResult =
            serde_json::from_value(json!({
                "revision": 4,
                "candidates": [{
                    "path": path, "canonical": path, "alias": "lib",
                    "is_git": false, "access": "read_only"
                }]
            }))
            .unwrap();
        LinkEvent::RootsPreview(Box::new(result))
    };
    assert!(koko.fold_m8_detail(&preview("/a")));
    assert!(koko.m8_editor.roots.is_empty());
    assert!(koko.fold_m8_detail(&preview("/b")));
    assert_eq!(koko.m8_editor.roots.len(), 1);
    assert_eq!(koko.m8_editor.roots[0].path, "/b");
    // Closing the editor invalidates a browse in flight:
    // reopening roots for another project must not inherit
    // the old folder's listing.
    editor(&mut koko, &mut store, "rootsBrowse", &[]);
    editor(&mut koko, &mut store, "m8EditorClose", &[]);
    editor(
        &mut koko,
        &mut store,
        "m8EditorOpen",
        &[Value::str("roots"), Value::str("p2")],
    );
    assert!(koko.fold_m8_detail(&browse("/b")));
    assert!(koko.m8_browse.is_none());
    assert!(koko.browse_rows().is_empty());
}

#[test]
fn stale_note_detail_and_schedule_preview_drop() {
    let mut koko = live_koko();
    let mut store = Store::default();
    // Open note n1, switch to n2: n1's "gone" answer must
    // not settle n2's editor as missing (blocking save),
    // and n1's body must not paint over n2's.
    editor(
        &mut koko,
        &mut store,
        "m8EditorOpen",
        &[Value::str("note"), Value::str("n1")],
    );
    editor(
        &mut koko,
        &mut store,
        "m8EditorOpen",
        &[Value::str("note"), Value::str("n2")],
    );
    assert!(koko.m8_editor.loading);
    let gone: koko_protocol::projects::NotesGetResult =
        serde_json::from_value(json!({"note": null})).unwrap();
    koko.fold(&mut store, vec![LinkEvent::NoteDetail(Box::new(gone))]);
    assert!(koko.m8_editor.loading);
    assert!(!koko.m8_editor.target_missing);
    let detail: koko_protocol::projects::NotesGetResult = serde_json::from_value(json!({
        "note": {"id": "n2", "scope": "global", "title": "Two",
            "revision": 3, "body": "second"}
    }))
    .unwrap();
    koko.fold(&mut store, vec![LinkEvent::NoteDetail(Box::new(detail))]);
    assert!(!koko.m8_editor.loading);
    assert_eq!(koko.m8_editor.body, "second");
    // Schedule preview: edit the draft and preview again;
    // the first preview's runs must not read as the new
    // draft's.
    editor(
        &mut koko,
        &mut store,
        "m8EditorOpen",
        &[Value::str("schedule"), Value::str("")],
    );
    editor(&mut koko, &mut store, "m8SchedulePreview", &[]);
    editor(
        &mut koko,
        &mut store,
        "m8EditorEdit",
        &[Value::str("time"), Value::str("10:00")],
    );
    editor(&mut koko, &mut store, "m8SchedulePreview", &[]);
    let preview = |time: &str| {
        let preview: koko_protocol::projects::SchedulesPreviewResult =
            serde_json::from_value(json!({"times": [time]})).unwrap();
        LinkEvent::SchedulePreview(Box::new(preview))
    };
    koko.fold(&mut store, vec![preview("2026-12-22T09:00:00Z")]);
    assert!(koko.m8_editor.preview.is_empty());
    koko.fold(&mut store, vec![preview("2026-12-22T10:00:00Z")]);
    assert!(koko.m8_editor.preview.contains("10:00"));
}

#[test]
fn disconnect_resets_detail_ask_counts() {
    let mut koko = live_koko();
    let mut store = Store::default();
    // Two members asks in flight when the socket dies:
    // neither answers, and the first ask after reconnect
    // must fold its answer, not drop it as the stale
    // first of the dead pair.
    editor(&mut koko, &mut store, "projectMembers", &[Value::str("p1")]);
    editor(&mut koko, &mut store, "projectMembers", &[Value::str("p2")]);
    koko.unwedge_in_flight();
    editor(&mut koko, &mut store, "projectMembers", &[Value::str("p1")]);
    assert!(koko.fold_m8_detail(&members("api")));
    assert_eq!(koko.member_rows()[0].name, "api");
}
