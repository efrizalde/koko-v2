//! Raw-JSON settings rows, nested non-identity fields in
//! surface folds, and the onboarding login phase: padded
//! wire identities/words fold canonical, blank/junk ones
//! drop or act on nothing; real values still apply.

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

fn json_str(value: &serde_json::Value, field: &str) -> String {
    value
        .get(field)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn ids(rows: &[serde_json::Value], field: &str) -> Vec<String> {
    rows.iter().map(|row| json_str(row, field)).collect()
}

#[test]
fn raw_settings_rows_fold_canonical_and_drop_junk() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_surface_event(
        &mut store,
        "settings.integrations",
        &json!({"integrations": [
            {"id": " gh ", "name": "GitHub", "enabled": true},
            {"id": "gh", "name": "Twin"},
            {"id": "  ", "name": "Blank"},
            {"name": "Missing"},
            {"id": "linear", "name": "Linear"}
        ]}),
    );
    assert_eq!(
        ids(&koko.settings_page.integrations, "id"),
        ["gh", "linear"]
    );

    koko.settings_surface_event(
        &mut store,
        "settings.network.doctor",
        &json!({"checks": [
            {"id": " ts ", "title": "Tailscale"},
            {"id": "ts", "title": "Twin"},
            {"id": "", "title": "Blank"}
        ]}),
    );
    assert_eq!(ids(&koko.settings_page.doctor_results, "id"), ["ts"]);

    koko.settings_surface_event(
        &mut store,
        "settings.worktrees",
        &json!({"worktrees": [
            {"path": " /wt/a ", "branch": "main"},
            {"path": "/wt/a", "branch": "twin"},
            {"path": " ", "branch": "blank"}
        ]}),
    );
    assert_eq!(ids(&koko.settings_page.worktrees, "path"), ["/wt/a"]);

    koko.settings_surface_event(
        &mut store,
        "settings.computer.notes",
        &json!({"notes": [
            {"id": " n1 ", "app": " Safari ", "text": "x"},
            {"id": "n1", "app": "Twin"},
            {"id": "  ", "app": "Blank"}
        ]}),
    );
    assert_eq!(ids(&koko.settings_page.computer_notes, "id"), ["n1"]);
    assert_eq!(
        json_str(&koko.settings_page.computer_notes[0], "app"),
        "Safari"
    );
}

#[test]
fn skills_and_plugins_inventories_fold_nested_identities() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_surface_event(
        &mut store,
        "settings.skills",
        &json!({
            "machines": [{"id": " m1 "}, {"id": "m1"}, {"id": " "}],
            "skills": [{"name": " review "}, {"name": "review"}, {"name": ""}],
            "folders": [{"home": " /home/a "}, {"home": "/home/a"}, {"home": "  "}]
        }),
    );
    let skills = koko.settings_page.skills.as_ref().unwrap();
    assert_eq!(ids(skills["machines"].as_array().unwrap(), "id"), ["m1"]);
    assert_eq!(
        ids(skills["skills"].as_array().unwrap(), "name"),
        ["review"]
    );
    assert_eq!(
        ids(skills["folders"].as_array().unwrap(), "home"),
        ["/home/a"]
    );

    koko.settings_surface_event(
        &mut store,
        "settings.plugins",
        &json!({
            "machines": [{"id": " m2 "}, {"id": ""}],
            "plugins": [{"key": " fmt "}, {"key": "fmt"}, {"key": " "}]
        }),
    );
    let plugins = koko.settings_page.plugins.as_ref().unwrap();
    assert_eq!(ids(plugins["machines"].as_array().unwrap(), "id"), ["m2"]);
    assert_eq!(ids(plugins["plugins"].as_array().unwrap(), "key"), ["fmt"]);
}

#[test]
fn network_status_and_raw_words_fold_canonical() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_surface_event(
        &mut store,
        "settings.network.status",
        &json!({
            "members": [{"machine_id": " m1 "}, {"machine_id": "m1"}, {"machine_id": " "}],
            "found": [{"found_id": " f1 "}, {"found_id": ""}],
            "outbox": [{"id": " o1 "}, {"id": "o1"}, {"id": "  "}]
        }),
    );
    let status = koko.settings_page.network_status.as_ref().unwrap();
    assert_eq!(
        ids(status["members"].as_array().unwrap(), "machine_id"),
        ["m1"]
    );
    assert_eq!(ids(status["found"].as_array().unwrap(), "found_id"), ["f1"]);
    assert_eq!(ids(status["outbox"].as_array().unwrap(), "id"), ["o1"]);

    koko.settings_surface_event(
        &mut store,
        "settings.daemon.info",
        &json!({
            "version": " 0.1.6 ", "hostname": " box ", "os": " linux ",
            "features": [" acp.agents.v1 ", "acp.agents.v1", " ", "other"]
        }),
    );
    let info = koko.settings_page.daemon_info.as_ref().unwrap();
    assert_eq!(json_str(info, "version"), "0.1.6");
    assert_eq!(json_str(info, "hostname"), "box");
    let features: Vec<&str> = info["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.as_str().unwrap())
        .collect();
    assert_eq!(features, ["acp.agents.v1", "other"]);

    koko.settings_surface_event(
        &mut store,
        "settings.exposure",
        &json!({"tailscale_mode": " magic_dns_ws "}),
    );
    assert_eq!(
        json_str(
            koko.settings_page.exposure.as_ref().unwrap(),
            "tailscale_mode"
        ),
        "magic_dns_ws"
    );

    koko.settings_surface_event(
        &mut store,
        "settings.computer",
        &json!({
            "driver": " cua_driver ", "os": " macos ",
            "drivers": [" cua_driver ", "cua_driver", " ", "other"]
        }),
    );
    let computer = koko.settings_page.computer.as_ref().unwrap();
    assert_eq!(json_str(computer, "driver"), "cua_driver");
    assert_eq!(json_str(computer, "os"), "macos");
    assert_eq!(computer["drivers"].as_array().unwrap().len(), 2);
}

#[test]
fn nested_typed_fields_fold_canonical() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_surface_event(
        &mut store,
        "settings.providers",
        &json!({"providers": [{
            "kind": " codex ", "display_name": " Codex ",
            "binary_path": " /usr/bin/codex ", "version": " 1.2 "
        }, {"kind": "  "}]}),
    );
    assert_eq!(koko.settings_page.providers.len(), 1);
    let provider = &koko.settings_page.providers[0];
    assert_eq!(provider.kind, "codex");
    assert_eq!(provider.display_name, "Codex");
    assert_eq!(provider.binary_path.as_deref(), Some("/usr/bin/codex"));
    assert_eq!(provider.version.as_deref(), Some("1.2"));

    koko.settings_surface_event(
        &mut store,
        "settings.accounts",
        &json!({"accounts": [{
            "provider": {"kind": " codex ", "instance": " work "},
            "name": " Work ", "color": " #f00 ", "directory": " /acc ",
            "identity": {"email": " a@b.c ", "plan": " Max ", "organization": " Org "}
        }, {
            "provider": {"kind": "codex", "instance": "work"}, "name": "Twin"
        }, {
            "provider": {"kind": " ", "instance": "x"}, "name": "Blank"
        }]}),
    );
    assert_eq!(koko.settings_page.accounts.len(), 1);
    let account = &koko.settings_page.accounts[0];
    assert_eq!(account.name, "Work");
    assert_eq!(account.color.as_deref(), Some("#f00"));
    assert_eq!(account.directory.as_deref(), Some("/acc"));
    let identity = account.identity.as_ref().unwrap();
    assert_eq!(identity.email.as_deref(), Some("a@b.c"));
    assert_eq!(identity.plan.as_deref(), Some("Max"));

    // A padded bootstrap label must not slip past the
    // hidden-token filter.
    koko.settings_surface_event(
        &mut store,
        "settings.tokens",
        &json!({"tokens": [
            {"id": " t1 ", "label": " bootstrap ", "role": " admin ",
             "scopes": [" read ", "read", " "]},
            {"id": "t2", "label": " Phone "}
        ]}),
    );
    assert_eq!(koko.settings_page.tokens.len(), 2);
    assert_eq!(koko.settings_page.tokens[0].label, "bootstrap");
    assert_eq!(koko.settings_page.tokens[0].role.as_deref(), Some("admin"));
    assert_eq!(koko.settings_page.tokens[0].scopes, ["read"]);

    koko.settings_surface_event(
        &mut store,
        "settings.acp.agents",
        &json!({"agents": [{
            "instance": " a1 ", "name": " Agent ", "latest_version": " 2.0 ",
            "agent": {"program": " /bin/agent ", "version": " 1.0 ", "source": " local "},
            "permission_modes": [" ask ", " "]
        }]}),
    );
    let agent = &koko.settings_page.acp_agents[0];
    assert_eq!(agent.name, "Agent");
    assert_eq!(agent.latest_version.as_deref(), Some("2.0"));
    assert_eq!(json_str(&agent.agent, "program"), "/bin/agent");
    assert_eq!(agent.permission_modes, ["ask"]);

    koko.settings_surface_event(
        &mut store,
        "settings.storage.stats",
        &json!({"total_bytes": 30, "categories": [
            {"id": " database ", "bytes": 10},
            {"id": "database", "bytes": 99},
            {"id": " ", "bytes": 5}
        ]}),
    );
    let stats = koko.settings_page.storage.as_ref().unwrap();
    assert_eq!(ids(&stats.categories, "id"), ["database"]);

    koko.settings_surface_event(
        &mut store,
        "settings.daemon_update.status",
        &json!({"current": " 0.1.6 ", "available": " 0.1.7 "}),
    );
    let update = koko.settings_page.daemon_update.as_ref().unwrap();
    assert_eq!(update.current, "0.1.6");
    assert_eq!(update.available.as_deref(), Some("0.1.7"));

    koko.settings_surface_event(
        &mut store,
        "settings.harness_updates",
        &json!({"updates": [{"kind": " codex ", "update_available": true}]}),
    );
    let entry = koko.settings_page.harness_updates.get("codex").unwrap();
    assert_eq!(json_str(entry, "kind"), "codex");
}

#[test]
fn onboarding_login_padded_phase_settles() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.onboarding
        .transients
        .entry("codex".to_string())
        .or_default()
        .signing_in = true;
    // A junk phase settles nothing.
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.login",
        &json!({"id": " l1 ", "kind": " codex ", "phase": " waiting "}),
    );
    assert!(koko.onboarding.transients["codex"].signing_in);
    assert_eq!(koko.onboarding.login_id, "l1");
    // The padded terminal phase folds and settles.
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.login",
        &json!({"kind": "codex", "phase": " signed_in "}),
    );
    assert!(!koko.onboarding.transients["codex"].signing_in);
}

#[test]
fn onboarding_scan_and_import_padded_states_fold() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.scan",
        &json!({
            "scan_id": " s1 ", "state": " done ",
            "providers": [{"provider": " codex ", "state": " ready ", "sessions": 2}]
        }),
    );
    assert_eq!(koko.onboarding.scan_id, "s1");
    assert!(matches!(
        koko.onboarding.projects.scan,
        crate::onboarding_ui::ScanState::Done
    ));
    assert_eq!(koko.onboarding.chips[0].kind, "codex");
    assert_eq!(koko.onboarding.chips[0].state, "ready");

    koko.onboarding.projects.import_running = true;
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.import",
        &json!({
            "job_id": " j1 ", "state": " done ",
            "projects": [{
                "root": " /repo ", "state": " done ", "project_id": " p1 ",
                "imported": 1,
                "skipped": [{"provider": " codex ", "session_id": " sess-1 "}]
            }]
        }),
    );
    assert_eq!(koko.onboarding.import_job_id, "j1");
    assert!(!koko.onboarding.projects.import_running);
    assert_eq!(
        koko.onboarding
            .imported_projects
            .get("/repo")
            .map(String::as_str),
        Some("p1")
    );
    assert_eq!(koko.onboarding.skipped[0].provider, "codex");
    assert_eq!(koko.onboarding.skipped[0].chats[0].session_id, "sess-1");
}

#[test]
fn onboarding_browse_and_scan_repos_nested_paths_fold() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.browse",
        &json!({
            "path": " /home ", "parent": " / ", "has_more": false,
            "directories": [
                {"name": " repo ", "path": " /home/repo "},
                {"name": "twin", "path": "/home/repo"},
                {"name": "blank", "path": "  "}
            ]
        }),
    );
    assert_eq!(koko.onboarding.add_project.path, "/home");
    assert_eq!(koko.onboarding.add_project.parent, "/");
    assert_eq!(koko.onboarding.add_project.entries.len(), 1);
    assert_eq!(koko.onboarding.add_project.entries[0].path, "/home/repo");
    assert_eq!(koko.onboarding.add_project.entries[0].name, "repo");

    koko.onboarding.add_project.scan_loading = true;
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.scan_repos",
        &json!({
            "path": " /home ", "name": "home", "is_git": false,
            "existing_project_id": " p9 ",
            "candidates": [
                {"path": " a ", "name": "a", "branch": " main ",
                 "submodule_of": " ", "project_id": " p1 "},
                {"path": "a", "name": "twin"},
                {"path": " ", "name": "blank"}
            ],
            "rejected": [{"path": " b ", "reason": "no"}, {"path": "b", "reason": "twin"}]
        }),
    );
    let scan = koko.onboarding.add_project.scan.as_ref().unwrap();
    assert_eq!(scan.path, "/home");
    assert_eq!(scan.existing_project_id.as_deref(), Some("p9"));
    assert_eq!(scan.candidates.len(), 1);
    assert_eq!(scan.candidates[0].path, "a");
    assert_eq!(scan.candidates[0].branch.as_deref(), Some("main"));
    assert_eq!(scan.candidates[0].submodule_of, None);
    assert_eq!(scan.candidates[0].project_id.as_deref(), Some("p1"));
    assert_eq!(scan.rejected.len(), 1);
    assert_eq!(scan.rejected[0].path, "b");
}

#[test]
fn onboarding_providers_and_accounts_fold_canonical() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.providers",
        &json!({"providers": [
            {"kind": " codex ", "display_name": " Codex "},
            {"kind": "codex", "display_name": "Twin"},
            {"kind": " "}
        ]}),
    );
    assert_eq!(koko.onboarding.providers.len(), 1);
    assert_eq!(koko.onboarding.providers[0].kind, "codex");

    koko.onboarding_surface_event(
        &mut store,
        "onboarding.accounts",
        &json!({"accounts": [
            {"provider": {"kind": " codex ", "instance": " work "}, "name": " Work "},
            {"provider": {"kind": "codex", "instance": "work"}, "name": "Twin"},
            {"provider": {"kind": "codex", "instance": " "}, "name": "Blank"}
        ]}),
    );
    assert_eq!(koko.onboarding.accounts.len(), 1);
    assert_eq!(koko.onboarding.accounts[0].provider.instance, "work");
    assert_eq!(koko.onboarding.accounts[0].name, "Work");
}

#[test]
fn shell_machines_tasks_and_buckets_fold_canonical() {
    let machines = crate::shell_ui::machines_from_json(
        &json!({"machines": [
            {"id": " m1 ", "name": " Box ", "status": " Online "},
            {"id": "m1", "name": "Twin"},
            {"id": "  ", "name": "Blank"},
            {"id": "m2", "name": "", "local": true}
        ]}),
        "This machine",
    );
    assert_eq!(machines.len(), 2);
    assert_eq!(machines[0].id, "m1");
    assert_eq!(machines[0].name, "Box");
    assert_eq!(machines[1].name, "This machine");

    let mut koko = live_koko();
    let store = Store::default();
    koko.shell_on_surface(
        &store,
        "tasks.list",
        &json!({"tasks": [
            {"id": " t1 ", "thread_id": " th1 ", "kind": " agent ", "status": " running "},
            {"id": "t1", "kind": "twin"},
            {"id": " ", "kind": "blank"}
        ]}),
    );
    assert_eq!(koko.shell.tasks.len(), 1);
    assert_eq!(koko.shell.tasks[0].kind, "agent");
    assert_eq!(koko.shell.tasks[0].status, "running");

    koko.shell_on_surface(
        &store,
        "usage.summary",
        &json!({"buckets": [
            {"key": " codex ", "turns": 1},
            {"key": "codex", "turns": 2},
            {"key": " ", "turns": 3}
        ]}),
    );
    assert_eq!(koko.shell.usage.buckets.len(), 1);
    assert_eq!(koko.shell.usage.buckets[0].key, "codex");
}

#[test]
fn thread_nested_identities_fold_on_upsert() {
    let mut koko = live_koko();
    let thread: ThreadSummary = serde_json::from_value(json!({
        "id": " th1 ", "project_id": " p1 ", "title": "T",
        "provider": {"kind": " codex ", "instance": " work "},
        "model": " gpt-x ", "effort": " high ", "cwd": " /repo ",
        "provider_session_id": " sess-1 ",
        "parent_thread_id": " th0 ", "coordinator_project_id": " p1 ",
        "worktree": {"path": " /wt ", "branch": " main "}
    }))
    .unwrap();
    koko.upsert_thread(thread, ThreadSource::Snapshot);
    let stored = &koko.threads[0];
    assert_eq!(stored.provider.kind, "codex");
    assert_eq!(stored.provider.instance, "work");
    assert_eq!(stored.model.as_deref(), Some("gpt-x"));
    assert_eq!(stored.effort.as_deref(), Some("high"));
    assert_eq!(stored.cwd, "/repo");
    assert_eq!(stored.provider_session_id.as_deref(), Some("sess-1"));
    assert_eq!(stored.parent_thread_id.as_deref(), Some("th0"));
    assert_eq!(stored.coordinator_project_id.as_deref(), Some("p1"));
    assert_eq!(
        stored.worktree.as_ref().unwrap()["branch"].as_str(),
        Some("main")
    );

    // Blank nested identities name nothing, not a junk pick.
    let thread: ThreadSummary = serde_json::from_value(json!({
        "id": "th2", "project_id": "p1", "title": "T2",
        "provider": {"kind": "codex", "instance": "default"},
        "model": "  ", "parent_thread_id": " ",
        "coordinator_project_id": ""
    }))
    .unwrap();
    koko.upsert_thread(thread, ThreadSource::Snapshot);
    let stored = koko.threads.iter().find(|t| t.id == "th2").unwrap();
    assert_eq!(stored.model, None);
    assert_eq!(stored.parent_thread_id, None);
    assert_eq!(stored.coordinator_project_id, None);
}
