//! Nested/wire identity folds the top-level rounds missed:
//! onboarding login/scan/import answers, scan candidates,
//! schedule provider/model, roots drafts, and persisted
//! editor/backdrop prefs. A blank nested id names nothing
//! (it must not wipe, select, or mark imported), and a
//! padded spelling folds to the canonical identity instead
//! of twinning it. Real values still apply.

use super::*;
use crate::onboarding_ui::candidate_from_scan;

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

fn staged_texts(store: &Store) -> Vec<String> {
    store
        .staged_sockets()
        .iter()
        .filter_map(|(_, op)| match op {
            SocketOp::Text(frame) => Some(frame.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn onboarding_login_fold_keeps_live_id_and_canonicalizes() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.onboarding.login_id = "login-1".to_string();
    // A phase update with no/blank/non-string id keeps the
    // live login instead of wiping it.
    for result in [
        json!({"phase": "waiting"}),
        json!({"id": "  ", "phase": "waiting"}),
        json!({"id": 7, "phase": "waiting"}),
    ] {
        koko.onboarding_surface_event(&mut store, "onboarding.login", &result);
        assert_eq!(koko.onboarding.login_id, "login-1", "{result}");
    }
    // A padded id folds canonical; input sends it trimmed,
    // and a padded code sends trimmed instead of burning
    // the attempt on its padding.
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.login",
        &json!({"id": " login-2 ", "phase": "waiting", "kind": " codex "}),
    );
    assert_eq!(koko.onboarding.login_id, "login-2");
    let mut koko = live_koko();
    koko.onboarding.login_id = "login-2".to_string();
    let mut store = Store::default();
    koko.onboarding_mutation(
        &mut store,
        "onboardingLoginInput",
        &[Value::str(" 123456 ")],
    )
    .unwrap();
    let frames = staged_texts(&store);
    assert_eq!(frames.len(), 1, "{frames:?}");
    assert!(frames[0].contains("\"code\":\"123456\""), "{frames:?}");
    assert!(frames[0].contains("\"id\":\"login-2\""), "{frames:?}");
}

#[test]
fn onboarding_project_add_blank_id_keeps_selection() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.selected_id = Some("t1".to_string());
    for id in ["", "  "] {
        koko.onboarding_surface_event(&mut store, "onboarding.projects.add", &json!({"id": id}));
        assert_eq!(koko.draft_project_id, None, "{id:?}");
        assert!(!koko.draft_chosen, "{id:?}");
        assert_eq!(koko.selected_id.as_deref(), Some("t1"), "{id:?}");
    }
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.projects.add",
        &json!({"id": " p1 "}),
    );
    assert_eq!(koko.draft_project_id.as_deref(), Some("p1"));
    assert!(koko.draft_chosen);
    assert_eq!(koko.selected_id, None);
}

#[test]
fn onboarding_scan_and_import_ids_fold_canonical() {
    let mut koko = Koko::default();
    koko.onboarding.scan_id = "scan-1".to_string();
    koko.onboarding_apply_scan(&json!({
        "scan_id": "  ", "state": "scanning",
        "providers": [
            {"provider": " codex ", "state": "ready", "sessions": 1},
            {"provider": "  ", "state": "ready", "sessions": 1},
            {"provider": "codex", "state": "ready", "sessions": 2}
        ]
    }));
    assert_eq!(koko.onboarding.scan_id, "scan-1");
    // Blank kinds chip nothing; padded folds canonical.
    assert_eq!(
        koko.onboarding
            .chips
            .iter()
            .map(|chip| chip.kind.as_str())
            .collect::<Vec<_>>(),
        ["codex", "codex"]
    );
    koko.onboarding_apply_scan(&json!({"scan_id": " scan-2 ", "state": "scanning"}));
    assert_eq!(koko.onboarding.scan_id, "scan-2");

    let mut store = Store::default();
    koko.onboarding.import_job_id = "job-1".to_string();
    koko.onboarding_apply_import(
        &mut store,
        &json!({"job_id": " ", "state": "running", "projects": [
            {"root": "/a", "state": "done", "project_id": "  "},
            {"root": "/b", "state": "done", "project_id": " p2 "}
        ]}),
    );
    assert_eq!(koko.onboarding.import_job_id, "job-1");
    assert_eq!(koko.onboarding.imported_projects.len(), 1);
    assert_eq!(
        koko.onboarding
            .imported_projects
            .get("/b")
            .map(String::as_str),
        Some("p2")
    );
}

#[test]
fn scan_candidate_blank_project_and_root_name_nothing() {
    // Blank project_id is no imported project: the
    // candidate stays checked/waiting, providers fold.
    let (candidate, extra) = candidate_from_scan(&json!({
        "root": " /work/a ", "name": "a", "session_count": 3,
        "imported_count": 0, "suggested": true, "project_id": "  ",
        "providers": [{"provider": " codex "}, {"provider": " "},
                      {"provider": "codex"}]
    }));
    assert_eq!(candidate.id, "/work/a");
    assert_eq!(candidate.path, "/work/a");
    assert!(candidate.checked);
    assert!(!candidate.hidden);
    assert_eq!(extra.project_id, None);
    assert_eq!(extra.providers, ["codex"]);

    let (candidate, extra) = candidate_from_scan(&json!({
        "root": "/work/b", "name": "b", "session_count": 1,
        "imported_count": 2, "suggested": true, "project_id": " p9 ",
        "providers": []
    }));
    assert!(!candidate.checked);
    assert_eq!(extra.project_id.as_deref(), Some("p9"));

    // A blank root names no folder: never checked/imported.
    let (candidate, _) = candidate_from_scan(&json!({
        "root": "  ", "name": "", "session_count": 1,
        "imported_count": 0, "suggested": true, "providers": []
    }));
    assert!(!candidate.checked);
    assert!(candidate.hidden);
}

#[test]
fn add_project_typed_path_trims_before_adding() {
    let mut koko = live_koko();
    koko.onboarding.add_project.path = "  /work/a  ".to_string();
    let mut store = Store::default();
    koko.add_project_add(&mut store);
    assert_eq!(koko.onboarding.add_project.path, "/work/a");
    let frames = staged_texts(&store);
    assert!(
        frames.iter().any(|frame| frame.contains("\"/work/a\"")),
        "{frames:?}"
    );
    assert!(
        !frames.iter().any(|frame| frame.contains("  /work/a")),
        "{frames:?}"
    );
    // A padded browse folder trims; whitespace-only is
    // not the explicit "" home row and browses nothing.
    let mut store = Store::default();
    koko.onboarding_mutation(&mut store, "addProjectOpenFolder", &[Value::str("  ")])
        .unwrap();
    assert!(staged_texts(&store).is_empty());
    koko.onboarding_mutation(&mut store, "addProjectOpenFolder", &[Value::str(" /work ")])
        .unwrap();
    let frames = staged_texts(&store);
    assert!(
        frames.iter().any(|frame| frame.contains("\"/work\"")),
        "{frames:?}"
    );
}

#[test]
fn roots_scan_pick_only_listed_candidates() {
    let mut koko = Koko {
        m8_scan: Some(
            serde_json::from_value(json!({
                "path": "/home/u/group", "name": "group", "is_git": false,
                "candidates": [{"path": "api", "name": "api"}]
            }))
            .unwrap(),
        ),
        ..Koko::default()
    };
    koko.m8_editor.kind = "roots".to_string();
    koko.m8_editor.body = "/typed/path".to_string();
    koko.m8_editor.problems = "keep".to_string();
    let mut store = Store::default();
    for rel in [" api ", "../etc", "nope", "api/vendor"] {
        koko.answer_m8_editor(&mut store, "rootsScanPick", &[Value::str(rel)]);
        assert_eq!(koko.m8_editor.body, "/typed/path", "{rel:?}");
        assert_eq!(koko.m8_editor.problems, "keep", "{rel:?}");
    }
    koko.answer_m8_editor(&mut store, "rootsScanPick", &[Value::str("api")]);
    assert_eq!(koko.m8_editor.body, "/home/u/group/api");
    koko.answer_m8_editor(&mut store, "rootsScanPick", &[Value::str(".")]);
    assert_eq!(koko.m8_editor.body, "/home/u/group");
}

#[test]
fn roots_preview_padded_candidate_twins_nothing() {
    let mut koko = Koko::default();
    koko.m8_editor.kind = "roots".to_string();
    koko.m8_editor.id = "p1".to_string();
    koko.m8_editor.roots_preview_project = "p1".to_string();
    koko.m8_editor.body = "/docs".to_string();
    koko.m8_editor
        .roots
        .push(koko_protocol::projects::RootDraft {
            id: Some("r1".to_string()),
            path: "/docs".to_string(),
            alias: Some("docs".to_string()),
            access: koko_protocol::projects::RootAccess::ReadOnly,
        });
    let preview: koko_protocol::projects::ProjectsRootsPreviewResult =
        serde_json::from_value(json!({
            "candidates": [{"path": " /docs ", "canonical": " /docs ",
                "alias": " docs ", "access": "read_write",
                "existing_root_id": " r1 "}],
            "revision": 4
        }))
        .unwrap();
    koko.fold_roots_preview(&preview);
    assert_eq!(koko.m8_editor.roots.len(), 1);
    assert_eq!(
        koko.m8_editor.roots[0].access,
        koko_protocol::projects::RootAccess::ReadOnly,
        "padded twin must not widen the drafted root"
    );

    // A blank candidate drafts nothing and keeps the body.
    koko.m8_editor.roots_preview_project = "p1".to_string();
    koko.m8_editor.body = "/typed".to_string();
    let preview: koko_protocol::projects::ProjectsRootsPreviewResult =
        serde_json::from_value(json!({
            "candidates": [{"path": "  ", "alias": " ", "access": "read_write"}],
            "revision": 5
        }))
        .unwrap();
    koko.fold_roots_preview(&preview);
    assert_eq!(koko.m8_editor.roots.len(), 1);
    assert_eq!(koko.m8_editor.body, "/typed");
    assert!(!koko.m8_editor.problems.is_empty());

    // A real padded candidate appends canonical.
    koko.m8_editor.roots_preview_project = "p1".to_string();
    let preview: koko_protocol::projects::ProjectsRootsPreviewResult =
        serde_json::from_value(json!({
            "candidates": [{"path": " /new ", "alias": " new ",
                "access": "read_only", "existing_root_id": " "}],
            "revision": 6
        }))
        .unwrap();
    koko.fold_roots_preview(&preview);
    assert_eq!(koko.m8_editor.roots.len(), 2);
    assert_eq!(koko.m8_editor.roots[1].path, "/new");
    assert_eq!(koko.m8_editor.roots[1].alias.as_deref(), Some("new"));
    assert_eq!(koko.m8_editor.roots[1].id, None);
}

#[test]
fn project_added_blank_id_keeps_scan_selection() {
    let mut koko = Koko {
        m8_scan: Some(
            serde_json::from_value(json!({
                "path": "/home/u/group", "name": "group", "is_git": false,
                "candidates": [{"path": "api", "name": "api"}]
            }))
            .unwrap(),
        ),
        m8_scan_selected: vec!["api".to_string(), "web".to_string()],
        m8_error: "keep".to_string(),
        ..Koko::default()
    };
    let project: koko_protocol::projects::ProjectDetail = serde_json::from_value(json!({
        "id": "  ", "name": "junk", "path": "/junk", "kind": "group"
    }))
    .unwrap();
    koko.fold_project_added(project);
    assert!(koko.m8.projects.is_empty());
    assert!(koko.m8_scan.is_some(), "junk answer cleared the scan");
    assert_eq!(koko.m8_scan_selected, ["api", "web"]);
    assert_eq!(koko.m8_error, "keep");

    let project: koko_protocol::projects::ProjectDetail = serde_json::from_value(json!({
        "id": " p1 ", "name": "group", "path": "/home/u/group", "kind": "group"
    }))
    .unwrap();
    koko.fold_project_added(project);
    assert_eq!(koko.m8.projects.len(), 1);
    assert_eq!(koko.m8.projects[0].id, "p1");
    assert!(koko.m8_scan.is_none());
    assert!(koko.m8_scan_selected.is_empty());
}

#[test]
fn schedule_and_roots_editor_nested_identities_fold() {
    let mut koko = Koko::default();
    koko.m8.schedules = vec![
        serde_json::from_value(json!({
            "id": "s1", "name": "Nightly", "prompt": "p", "project_id": " p1 ",
            "provider": {"kind": " codex ", "instance": " work "},
            "model": " gpt-x ",
            "machine": {"kind": "home"},
            "timing": {"kind": "daily", "time": "09:00"},
            "enabled": true
        }))
        .unwrap(),
    ];
    let mut store = Store::default();
    koko.answer_m8_editor(
        &mut store,
        "m8EditorOpen",
        &[Value::str("schedule"), Value::str("s1")],
    );
    assert_eq!(koko.m8_editor.provider_kind, "codex");
    assert_eq!(koko.m8_editor.provider_instance, "work");
    assert_eq!(koko.m8_editor.model, "gpt-x");
    let draft = koko.schedule_editor_draft().expect("draft");
    assert_eq!(draft.provider.kind, "codex");
    assert_eq!(draft.provider.instance, "work");
    assert_eq!(draft.model.as_deref(), Some("gpt-x"));
    assert_eq!(draft.project_id, "p1");

    // Blank nested identities name no provider/model.
    koko.m8_editor.provider_kind = "  ".to_string();
    koko.m8_editor.model = " ".to_string();
    let draft = koko.schedule_editor_draft().expect("draft");
    assert_eq!(draft.model, None);

    koko.m8.projects = vec![
        serde_json::from_value(json!({
            "id": "p1", "name": "Alpha", "path": "/alpha", "kind": "single",
            "roots": [
                {"id": " r1 ", "path": " /docs ", "alias": " docs ",
                 "access": "read_only"},
                {"id": "r2", "path": "/docs", "alias": "twin",
                 "access": "read_write"},
                {"id": " ", "path": "  ", "alias": " ", "access": "read_write"}
            ]
        }))
        .unwrap(),
    ];
    koko.answer_m8_editor(
        &mut store,
        "m8EditorOpen",
        &[Value::str("roots"), Value::str("p1")],
    );
    assert_eq!(koko.m8_editor.roots.len(), 1, "{:?}", koko.m8_editor.roots);
    assert_eq!(koko.m8_editor.roots[0].id.as_deref(), Some("r1"));
    assert_eq!(koko.m8_editor.roots[0].path, "/docs");
    assert_eq!(koko.m8_editor.roots[0].alias.as_deref(), Some("docs"));
    assert_eq!(
        koko.m8_editor.roots[0].access,
        koko_protocol::projects::RootAccess::ReadOnly
    );
}

#[test]
fn persisted_editor_and_backdrop_junk_canonicalizes() {
    let mut koko = Koko::default();
    koko.settings_apply_gpuix(&json!({"koko.files.editor": "  "}));
    assert_eq!(koko.settings_page.prefs.file_editor, None);
    koko.settings_apply_gpuix(&json!({"koko.files.editor": " code "}));
    assert_eq!(
        koko.settings_page.prefs.file_editor.as_deref(),
        Some("code")
    );
    koko.settings_local("fileEditor", "   ", 0.0, None);
    assert_eq!(koko.settings_page.prefs.file_editor, None);
    koko.settings_local("fileEditor", " nvim ", 0.0, None);
    assert_eq!(
        koko.settings_page.prefs.file_editor.as_deref(),
        Some("nvim")
    );

    koko.settings_apply_appearance(&json!({
        "backdropDark": " acrylic ", "backdropLight": "glass"
    }));
    assert_eq!(koko.settings_page.backdrop_dark, "acrylic");
    assert_eq!(koko.settings_page.backdrop_light, "mica");
    koko.settings_apply_appearance(&json!({"backdropDark": "  "}));
    assert_eq!(koko.settings_page.backdrop_dark, "mica");
}
