//! Problem lines in the wrong slot: a project-map answer
//! naming another (or no) project wedged the panel on
//! "Loading…" and cleared the error, a refused settings
//! share cleared its waiting lines silently, a usage
//! summary success cleared the limits failure sharing its
//! error slot, and several settings problem lines only
//! rendered while their cache was empty (or were cleared
//! by a sibling read's success), so refusals over loaded
//! rows read as current. Each now settles/renders in its
//! own slot; real answers still fold and clear only their
//! own problem.

use super::*;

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
fn map_naming_another_or_no_project_settles_like_failure() {
    for answered in ["p2", "  "] {
        let mut koko = Koko {
            m8_detail_kind: "map".to_string(),
            m8_detail_project: "p1".to_string(),
            m8_error: "older error".to_string(),
            ..Koko::default()
        };
        assert!(koko.fold_m8_detail(&project_map(answered)));
        // No map stored under the wrong slot, the panel
        // does not read "Loading…" forever, and the
        // failure is named instead of the error clearing.
        assert!(koko.m8_project_map.is_none(), "{answered:?}");
        assert!(koko.m8_detail_kind.is_empty(), "{answered:?}");
        assert!(koko.m8_detail_project.is_empty(), "{answered:?}");
        assert!(
            koko.m8_error.contains("Unable to load project map"),
            "{answered:?}: {}",
            koko.m8_error
        );
    }
    // A mismatched refresh over a loaded map keeps the
    // panel and cache, as the failure fold does.
    let mut koko = Koko {
        m8_detail_kind: "map".to_string(),
        m8_detail_project: "p1".to_string(),
        ..Koko::default()
    };
    assert!(koko.fold_m8_detail(&project_map(" p1 ")));
    assert_eq!(koko.m8_project_map.as_ref().unwrap().project_id, "p1");
    assert!(koko.fold_m8_detail(&project_map("p2")));
    assert_eq!(koko.m8_detail_kind, "map");
    assert_eq!(koko.m8_project_map.as_ref().unwrap().project_id, "p1");
    assert!(koko.m8_error.contains("Unable to load project map"));
    // The asked project's own answer still folds and
    // clears the error.
    assert!(koko.fold_m8_detail(&project_map("p1")));
    assert!(koko.m8_error.is_empty());
}

#[test]
fn share_failure_surfaces_instead_of_clearing_silently() {
    let mut koko = Koko::default();
    koko.settings_page.share_waiting.insert(
        "notifications".to_string(),
        "Waiting for your other machines".to_string(),
    );
    koko.settings_surface_failed(&mut Store::default(), "settings.share", "daemon said no");
    assert!(koko.settings_page.share_waiting.is_empty());
    assert_eq!(koko.settings_page.toasts.len(), 1);
    assert!(
        koko.settings_page.toasts[0]
            .detail
            .contains("daemon said no"),
        "{:?}",
        koko.settings_page.toasts[0].detail
    );
}

#[test]
fn usage_summary_success_keeps_the_limits_error() {
    let mut koko = Koko::default();
    let store = Store::default();
    // Limits refuse first, summary lands after: the
    // limits rows are stale and must not read current.
    koko.shell_on_surface_failed(&store, "usage.limits", "limits unavailable");
    koko.shell_on_surface(
        &store,
        "usage.summary",
        &json!({"buckets": [{"key": "new"}]}),
    );
    assert_eq!(koko.shell.usage.buckets.len(), 1);
    assert_eq!(koko.shell.usage.error, "limits unavailable");
    // The other order already surfaced; keep it so.
    koko.shell.usage.error.clear();
    koko.shell_on_surface(
        &store,
        "usage.summary",
        &json!({"buckets": [{"key": "new"}]}),
    );
    koko.shell_on_surface(&store, "usage.limits", &json!({"providers": "x"}));
    assert!(!koko.shell.usage.error.is_empty());
}

fn settings_rows(koko: &Koko) -> Vec<settings_ui::SettingsRow> {
    koko.settings_page
        .sections(&settings_ui::SettingsCtx::default())
        .into_iter()
        .flat_map(|section| section.rows)
        .collect()
}

fn with_store(koko: &mut Koko) {
    koko.settings_page.store = Some(koko_core::settings_model::SettingsStore::new(
        koko_protocol::settings::Settings::default(),
    ));
}

#[test]
fn problem_rows_render_over_loaded_caches() {
    use koko_core::settings_model::SettingsTab;
    let mut koko = Koko::default();
    with_store(&mut koko);
    // Machines: a refused rename over the loaded list.
    koko.settings_page.network_status = Some(json!({"members": [{"machine_id": "m1"}]}));
    koko.settings_page.machines_problem = "rename refused".to_string();
    koko.settings_page.tab = SettingsTab::Machines;
    assert!(
        settings_rows(&koko)
            .iter()
            .any(|row| row.title == "rename refused")
    );
    // Computer: status and notes problems over their caches.
    koko.settings_page.computer = Some(json!({"supported": true, "driver": "cua_driver"}));
    koko.settings_page.computer_problem = "status refused".to_string();
    koko.settings_page.computer_notes_problem = "notes refused".to_string();
    koko.settings_page.tab = SettingsTab::Computer;
    let rows = settings_rows(&koko);
    assert!(rows.iter().any(|row| row.title == "status refused"));
    assert!(rows.iter().any(|row| row.title == "notes refused"));
    // About: an update-check failure beside loaded info.
    koko.settings_page.daemon_info = Some(json!({"version": "1.0"}));
    koko.settings_page.daemon_update_problem = "update check refused".to_string();
    koko.settings_page.tab = SettingsTab::About;
    assert!(
        settings_rows(&koko)
            .iter()
            .any(|row| row.title == "update check refused")
    );
}

#[test]
fn sibling_success_clears_only_its_own_problem() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    // ACP registry fails; the agents list landing after
    // must not clear the registry's problem (and the
    // registry's own success clears only its own).
    koko.settings_surface_failed(&mut store, "settings.acp.registry", "registry down");
    assert_eq!(koko.settings_page.acp_registry_problem, "registry down");
    assert!(koko.settings_page.acp_problem.is_empty());
    koko.settings_surface_event(&mut store, "settings.acp.agents", &json!({"agents": []}));
    assert_eq!(koko.settings_page.acp_registry_problem, "registry down");
    koko.settings_surface_event(&mut store, "settings.acp.registry", &json!({"agents": []}));
    assert!(koko.settings_page.acp_registry_problem.is_empty());

    // Computer notes fail; the status landing after must
    // not clear the notes problem.
    koko.settings_surface_failed(&mut store, "settings.computer.notes", "notes down");
    assert_eq!(koko.settings_page.computer_notes_problem, "notes down");
    koko.settings_surface_event(&mut store, "settings.computer", &json!({"supported": true}));
    assert_eq!(koko.settings_page.computer_notes_problem, "notes down");
    assert!(koko.settings_page.computer_problem.is_empty());
    koko.settings_surface_event(&mut store, "settings.computer.notes", &json!({"notes": []}));
    assert!(koko.settings_page.computer_notes_problem.is_empty());

    // Machine code and doctor fail in their own slots; a
    // status landing after clears neither, and a status
    // failure does not settle the doctor's busy flag.
    koko.settings_surface_failed(&mut store, "settings.network.code", "code down");
    koko.settings_page.doctor_busy = true;
    koko.settings_surface_failed(&mut store, "settings.network.status", "status down");
    assert!(koko.settings_page.doctor_busy);
    assert_eq!(koko.settings_page.machine_code_problem, "code down");
    assert_eq!(koko.settings_page.machines_problem, "status down");
    koko.settings_surface_event(
        &mut store,
        "settings.network.status",
        &json!({"members": []}),
    );
    assert!(koko.settings_page.machines_problem.is_empty());
    assert_eq!(koko.settings_page.machine_code_problem, "code down");
    koko.settings_surface_failed(&mut store, "settings.network.doctor", "doctor down");
    assert!(!koko.settings_page.doctor_busy);
    assert_eq!(koko.settings_page.doctor_problem, "doctor down");
    assert!(koko.settings_page.machines_problem.is_empty());

    // The network view fails in its own slot; the status
    // landing after must not clear it.
    koko.settings_surface_failed(&mut store, "settings.network_view", "view down");
    assert_eq!(koko.settings_page.network_view_problem, "view down");
    koko.settings_surface_event(
        &mut store,
        "settings.network.status",
        &json!({"members": []}),
    );
    assert_eq!(koko.settings_page.network_view_problem, "view down");
    koko.settings_surface_event(
        &mut store,
        "settings.network_view",
        &json!({"machines": [], "fields": []}),
    );
    assert!(koko.settings_page.network_view_problem.is_empty());
}
