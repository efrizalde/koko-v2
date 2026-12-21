//! Stale `projects.add` answers: the add-project picker
//! tagged its browse and scan asks but not the add itself,
//! so an answer landing after the picker closed and
//! reopened (or backed out of the group scan step) closed
//! the new picker, cleared its scan, and yanked the draft
//! target and selection to the folder added from the
//! session since left; its failure painted the new
//! picker's problem line. The M8 group-create fold likewise
//! cleared whatever scan was current, not the one that
//! created the project.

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

fn picker(koko: &mut Koko, store: &mut Store, source: &str, args: &[Value]) {
    koko.onboarding_mutation(store, source, args).unwrap();
}

#[test]
fn stale_picker_add_after_close_and_reopen_drops() {
    let mut koko = live_koko();
    let mut store = Store::default();
    // Open (add generation 1 invalidated), add /work/a (#2),
    // close (3), reopen (4) on another folder.
    picker(
        &mut koko,
        &mut store,
        "addProjectOpen",
        &[Value::Bool(false)],
    );
    koko.onboarding.add_project.path = "/work/a".to_string();
    picker(&mut koko, &mut store, "addProjectAdd", &[]);
    picker(&mut koko, &mut store, "addProjectClose", &[]);
    koko.selected_id = Some("t1".to_string());
    picker(
        &mut koko,
        &mut store,
        "addProjectOpen",
        &[Value::Bool(false)],
    );
    koko.onboarding.add_project.path = "/work/b".to_string();
    // The first session's answer neither closes the new
    // picker nor yanks the draft target/selection, and its
    // failure paints no problem on it.
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.projects.add#2",
        &json!({"id": "p1"}),
    );
    koko.onboarding_surface_failed("onboarding.projects.add#2", "boom");
    let state = &koko.onboarding.add_project;
    assert!(state.open);
    assert_eq!(state.path, "/work/b");
    assert!(state.problem.is_empty());
    assert_eq!(koko.draft_project_id, None);
    assert!(!koko.draft_chosen);
    assert_eq!(koko.selected_id.as_deref(), Some("t1"));
    // The current session's add still folds both ways:
    // failure keeps the picker open with its problem, the
    // retry's success closes it and picks the project.
    picker(&mut koko, &mut store, "addProjectAdd", &[]);
    koko.onboarding_surface_failed("onboarding.projects.add#5", "boom");
    assert!(koko.onboarding.add_project.open);
    assert!(!koko.onboarding.add_project.problem.is_empty());
    picker(&mut koko, &mut store, "addProjectAdd", &[]);
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.projects.add#6",
        &json!({"id": "p2"}),
    );
    assert!(!koko.onboarding.add_project.open);
    assert_eq!(koko.draft_project_id.as_deref(), Some("p2"));
    assert!(koko.draft_chosen);
    assert_eq!(koko.selected_id, None);
}

#[test]
fn stale_group_add_after_back_or_toggle_drops() {
    let mut koko = live_koko();
    let mut store = Store::default();
    let scan = json!({
        "path": "/work/g", "name": "g", "is_git": false,
        "candidates": [{"path": "web", "name": "web"}, {"path": "api", "name": "api"}],
    });
    // Group picker: scan /work/g, pick both members, confirm
    // the group add (#2), then back out of the scan step.
    picker(
        &mut koko,
        &mut store,
        "addProjectOpen",
        &[Value::Bool(true)],
    );
    koko.onboarding.add_project.path = "/work/g".to_string();
    picker(&mut koko, &mut store, "addProjectAdd", &[]);
    koko.onboarding_surface_event(&mut store, "onboarding.scan_repos#2", &scan);
    for member in ["web", "api"] {
        picker(
            &mut koko,
            &mut store,
            "addProjectToggleMember",
            &[Value::str(member)],
        );
    }
    picker(&mut koko, &mut store, "addProjectAdd", &[]);
    // Re-picking Group changes nothing and keeps the ask.
    picker(
        &mut koko,
        &mut store,
        "addProjectGroup",
        &[Value::Bool(true)],
    );
    assert!(koko.onboarding.add_project.step_scan);
    picker(&mut koko, &mut store, "addProjectBack", &[]);
    koko.selected_id = Some("t1".to_string());
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.projects.add#2",
        &json!({"id": "p1"}),
    );
    koko.onboarding_surface_failed("onboarding.projects.add#2", "boom");
    let state = &koko.onboarding.add_project;
    assert!(state.open && !state.step_scan);
    assert!(state.problem.is_empty());
    assert_eq!(koko.draft_project_id, None);
    assert_eq!(koko.selected_id.as_deref(), Some("t1"));
    // Same abandonment via the mode toggle: scan again,
    // confirm (#5), switch to Single, late answer drops.
    koko.onboarding.add_project.path = "/work/g".to_string();
    picker(&mut koko, &mut store, "addProjectAdd", &[]);
    koko.onboarding_surface_event(&mut store, "onboarding.scan_repos#5", &scan);
    for member in ["web", "api"] {
        picker(
            &mut koko,
            &mut store,
            "addProjectToggleMember",
            &[Value::str(member)],
        );
    }
    picker(&mut koko, &mut store, "addProjectAdd", &[]);
    picker(
        &mut koko,
        &mut store,
        "addProjectGroup",
        &[Value::Bool(false)],
    );
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.projects.add#5",
        &json!({"id": "p1"}),
    );
    assert!(koko.onboarding.add_project.open);
    assert_eq!(koko.draft_project_id, None);
    assert_eq!(koko.selected_id.as_deref(), Some("t1"));
}

#[test]
fn added_project_clears_only_its_own_scan() {
    let mut koko = Koko {
        m8_scan: Some(
            serde_json::from_value(json!({
                "path": "/home/u/other", "name": "other", "is_git": false,
                "candidates": [{"path": "web", "name": "web"}, {"path": "api", "name": "api"}],
            }))
            .unwrap(),
        ),
        m8_scan_selected: vec!["web".to_string(), "api".to_string()],
        m8_error: "keep me".to_string(),
        ..Koko::default()
    };
    // The group confirmed from an earlier scan lands after a
    // different folder was scanned: its row upserts, but the
    // current scan, selection, and error stay.
    let elsewhere: koko_protocol::projects::ProjectDetail = serde_json::from_value(json!({
        "id": "p9", "name": "elsewhere", "path": "/home/u/elsewhere/",
        "kind": "group",
        "members": [{"path": "web", "name": "web"}, {"path": "api", "name": "api"}]
    }))
    .unwrap();
    koko.fold_project_added(elsewhere);
    assert!(koko.m8.projects.iter().any(|p| p.id == "p9"));
    assert!(koko.m8_scan.is_some());
    assert_eq!(koko.m8_scan_selected, ["web", "api"]);
    assert_eq!(koko.m8_error, "keep me");
    // The answer for the scanned folder itself still clears
    // the scan so it cannot confirm twice.
    let other: koko_protocol::projects::ProjectDetail = serde_json::from_value(json!({
        "id": "p10", "name": "other", "path": "/home/u/other",
        "kind": "group",
        "members": [{"path": "web", "name": "web"}, {"path": "api", "name": "api"}]
    }))
    .unwrap();
    koko.fold_project_added(other);
    assert!(koko.m8_scan.is_none());
    assert!(koko.m8_scan_selected.is_empty());
    assert!(koko.m8_error.is_empty());
}
