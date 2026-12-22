//! Disconnect unwedge tests: a socket drop kills every
//! in-flight call without a failure event, so the loading /
//! busy / requested state those calls owned must settle on
//! disconnect (and on link replacement), or surfaces spin
//! or stay disabled for the whole session.

use super::*;

fn fold_one(koko: &mut Koko, event: LinkEvent) -> Vec<String> {
    koko.fold(&mut Store::default(), vec![event])
}

fn disconnect(koko: &mut Koko) {
    fold_one(
        koko,
        LinkEvent::Failed {
            message: "dropped".to_string(),
            fatal: false,
        },
    );
}

#[test]
fn disconnect_settles_loading_busy_and_requested_state() {
    let mut koko = Koko {
        refresh_in_flight: true,
        git_graph_loading: true,
        m8_note_search_pending: true,
        ..Koko::default()
    };
    // PR 7 detail in flight, PR 8 already cached.
    koko.pr_requested.insert(("p1".to_string(), 7));
    koko.pr_requested.insert(("p1".to_string(), 8));
    koko.pr_details.insert(
        ("p1".to_string(), 8),
        koko_protocol::surfaces::PullRequestDetail {
            number: 8,
            ..Default::default()
        },
    );
    koko.transcript = Some(TranscriptState {
        thread_id: "t1".to_string(),
        page_in_flight: Some(42),
        ..Default::default()
    });
    let state = koko.transcript.as_mut().unwrap();
    state.hydrating.insert("tool-1".to_string());
    state.patches.insert(
        "turn:a.rs".to_string(),
        koko_core::transcript::PatchState::Loading,
    );
    state.patches.insert(
        "turn:b.rs".to_string(),
        koko_core::transcript::PatchState::Loaded("diff".to_string()),
    );
    state.diffs.entry("turn".to_string()).or_default().requested = true;
    // Composer pickers mid-fetch.
    koko.composer.files_query = Some("src".to_string());
    koko.composer.files_loading = true;
    koko.composer.mention_query = Some("fix".to_string());
    koko.composer.mention_loading = true;
    koko.composer.skills_key = Some("codex".to_string());
    koko.composer.skills_loading = true;
    koko.composer
        .catalog_requested
        .insert("codex/default".to_string());
    // Request card answer in flight.
    koko.requests.sending_id = "req-1".to_string();
    // Shell surfaces.
    koko.shell.usage.loading = true;
    koko.shell.archived.loading = true;
    koko.shell.tasks_loading = true;
    koko.shell.explorer_loading = true;
    koko.shell.changes.loading = true;
    koko.shell.changes.patch_state = "loading";
    koko.shell.changes.commit_busy = true;
    koko.shell.changes.pr_busy = true;
    koko.shell.agents_checking = true;
    koko.shell.palette.searching = true;
    koko.shell.sessions.outstanding = 3;
    koko.shell.coord_refreshing = true;
    koko.shell.find.state.loading = true;
    // Dock editor save in flight, current and parked.
    koko.selected_id = Some("t1".to_string());
    koko.dock_key = koko.dock_context().key();
    koko.dock.editor_tabs.push(koko_core::dock::EditorTab {
        path: "a.rs".to_string(),
        save: koko_core::dock::SaveState::Saving,
        ..Default::default()
    });
    let mut parked = koko_core::dock::DockState::default();
    parked.editor_tabs.push(koko_core::dock::EditorTab {
        path: "b.rs".to_string(),
        save: koko_core::dock::SaveState::Saving,
        ..Default::default()
    });
    koko.dock_cache.insert("thread:t2".to_string(), parked);
    // Settings page/panel busy state.
    koko.settings_panel.loading = true;
    koko.settings_page.loading = true;
    koko.settings_page.daemon_update_busy = true;
    koko.settings_page.doctor_busy = true;
    koko.settings_page.integrations_busy = "github".to_string();
    koko.settings_page.notification_busy = true;
    koko.settings_page.app_update_busy = true;
    koko.settings_page.cli_busy = true;
    koko.settings_page.harness_busy.push("codex".to_string());
    koko.settings_page.harness_update_all_busy = true;
    koko.settings_page.tokens_revoke_all_busy = true;
    koko.settings_page.machine_join_busy = true;
    koko.settings_page
        .integrations_login_busy
        .push("github".to_string());
    koko.settings_page.pairing.creating = true;
    koko.settings_page.storage_phase = settings_ui::StoragePhase::Loading;
    koko.settings_page
        .share_waiting
        .insert("theme".to_string(), "Waiting".to_string());
    koko.settings_page.add_account.phase = "starting".to_string();
    // Onboarding picker scan in flight.
    koko.onboarding.add_project.loading = true;
    koko.onboarding.add_project.scan_loading = true;
    koko.onboarding.add_project.step_scan = true;

    disconnect(&mut koko);

    assert!(!koko.refresh_in_flight);
    assert!(!koko.git_graph_loading);
    assert!(!koko.m8_note_search_pending);
    assert!(
        !koko.pr_requested.contains(&("p1".to_string(), 7)),
        "in-flight PR detail retries after reconnect"
    );
    assert!(
        koko.pr_requested.contains(&("p1".to_string(), 8)),
        "cached PR detail stays requested"
    );
    let state = koko.transcript.as_ref().unwrap();
    assert_eq!(state.page_in_flight, None);
    assert!(state.hydrating.is_empty());
    assert!(
        !state.patches.contains_key("turn:a.rs"),
        "loading patch drops so re-expanding refetches"
    );
    assert!(
        state.patches.contains_key("turn:b.rs"),
        "loaded patch stays"
    );
    assert!(
        !state.diffs["turn"].requested,
        "unloaded turn diff refetches after reconnect"
    );
    assert_eq!(koko.composer.files_query, None);
    assert!(!koko.composer.files_loading);
    assert_eq!(koko.composer.mention_query, None);
    assert!(!koko.composer.mention_loading);
    assert_eq!(koko.composer.skills_key, None);
    assert!(!koko.composer.skills_loading);
    assert!(koko.composer.catalog_requested.is_empty());
    assert!(koko.requests.sending_id.is_empty());
    assert!(!koko.shell.usage.loading);
    assert!(!koko.shell.archived.loading);
    assert!(!koko.shell.tasks_loading);
    assert!(!koko.shell.explorer_loading);
    assert!(!koko.shell.changes.loading);
    assert_eq!(koko.shell.changes.patch_state, "failed");
    assert!(!koko.shell.changes.commit_busy);
    assert!(!koko.shell.changes.pr_busy);
    assert!(!koko.shell.agents_checking);
    assert!(!koko.shell.palette.searching);
    assert_eq!(koko.shell.sessions.outstanding, 0);
    assert!(!koko.shell.coord_refreshing);
    assert!(!koko.shell.find.state.loading);
    assert_eq!(
        koko.dock.editor_tabs[0].save,
        koko_core::dock::SaveState::Failed
    );
    assert_eq!(
        koko.dock_cache["thread:t2"].editor_tabs[0].save,
        koko_core::dock::SaveState::Failed
    );
    assert!(!koko.settings_panel.loading);
    assert!(!koko.settings_page.loading);
    assert!(!koko.settings_page.daemon_update_busy);
    assert!(!koko.settings_page.doctor_busy);
    assert!(koko.settings_page.integrations_busy.is_empty());
    assert!(!koko.settings_page.notification_busy);
    assert!(!koko.settings_page.app_update_busy);
    assert!(!koko.settings_page.cli_busy);
    assert!(koko.settings_page.harness_busy.is_empty());
    assert!(!koko.settings_page.harness_update_all_busy);
    assert!(!koko.settings_page.tokens_revoke_all_busy);
    assert!(!koko.settings_page.machine_join_busy);
    assert!(koko.settings_page.integrations_login_busy.is_empty());
    assert!(!koko.settings_page.pairing.creating);
    assert_eq!(
        koko.settings_page.storage_phase,
        settings_ui::StoragePhase::Failed
    );
    assert!(koko.settings_page.share_waiting.is_empty());
    assert_eq!(koko.settings_page.add_account.phase, "failed");
    assert!(!koko.onboarding.add_project.loading);
    assert!(!koko.onboarding.add_project.scan_loading);
    assert!(!koko.onboarding.add_project.step_scan);
}

#[test]
fn disconnect_rolls_back_optimistic_settings_write() {
    let mut koko = Koko::default();
    let mut store =
        koko_core::settings_model::SettingsStore::new(koko_protocol::settings::Settings::default());
    // An edit goes out; a second edit queues behind it.
    assert!(store.apply(|s| s.notifications = false).is_some());
    assert!(store.write_in_flight());
    koko.settings_page.store = Some(store);

    disconnect(&mut koko);

    let store = koko.settings_page.store.as_mut().unwrap();
    assert!(
        !store.write_in_flight(),
        "the dead flight must not queue later edits forever"
    );
    assert!(
        store.current().notifications,
        "optimistic edit rolls back like a failed write"
    );
    assert!(
        store.apply(|s| s.notifications = false).is_some(),
        "the next edit sends again after reconnect"
    );
}

#[test]
fn agents_checking_clears_when_providers_settle() {
    let mut koko = Koko::default();
    koko.shell.agents_checking = true;
    fold_one(
        &mut koko,
        LinkEvent::Providers {
            providers: Vec::new(),
        },
    );
    assert!(!koko.shell.agents_checking, "reload answered");

    koko.shell.agents_checking = true;
    fold_one(
        &mut koko,
        LinkEvent::ComposerCallFailed {
            thread_id: None,
            message: "boom".to_string(),
        },
    );
    assert!(!koko.shell.agents_checking, "reload failed");
}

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
    koko
}

#[test]
fn note_editor_refetches_detail_on_reconnect() {
    let mut koko = live_koko();
    koko.m8_editor.kind = "note".to_string();
    koko.m8_editor.id = "note-1".to_string();
    koko.m8_editor.loading = true;
    let frames = fold_one(
        &mut koko,
        LinkEvent::Live {
            subscription_id: "s1".to_string(),
            head_seq: 5,
        },
    );
    assert!(
        frames.iter().any(|frame| frame.contains("notes.get")),
        "still-loading note editor re-asks on Live: {frames:?}"
    );
    assert!(koko.m8_editor.loading, "still loading until it answers");

    // A settled editor does not refetch.
    koko.m8_editor.loading = false;
    let frames = fold_one(
        &mut koko,
        LinkEvent::Live {
            subscription_id: "s2".to_string(),
            head_seq: 6,
        },
    );
    assert!(!frames.iter().any(|frame| frame.contains("notes.get")));
}

#[test]
fn disconnect_settles_dialog_sending_and_login_catch() {
    let mut koko = Koko::default();
    koko.shell.fork = Some(shell_ui::ForkUi {
        mode: "fork",
        thread_id: "t1".to_string(),
        machine_id: Some("m1".to_string()),
        provider_kind: String::new(),
        note: String::new(),
        note_loading: true,
        push_origin: false,
        provision: false,
        sending: true,
        error: String::new(),
    });
    koko.shell.handoff = Some(shell_ui::HandoffUi {
        thread_id: "t1".to_string(),
        sending: true,
        error: String::new(),
    });
    koko.shell.pending_release = true;
    // Sessions fetch mid-flight and a resume opening.
    koko.shell.sessions.outstanding = 2;
    koko.shell.sessions.dialog.opening = true;
    // Login catch in flight, no page URL yet.
    koko.requests.login = Some(requests::LoginHandoffUi {
        approval_id: "a1".to_string(),
        catching: true,
        ..Default::default()
    });
    // Daemon-driven sign-in phases.
    koko.settings_page.add_account.phase = "waiting".to_string();

    disconnect(&mut koko);

    let fork = koko.shell.fork.as_ref().unwrap();
    assert!(!fork.sending, "fork confirm retryable after reconnect");
    assert!(!fork.note_loading);
    assert!(!koko.shell.handoff.as_ref().unwrap().sending);
    assert!(
        !koko.shell.pending_release,
        "a dead release must not toast for a later one"
    );
    assert_eq!(koko.shell.sessions.outstanding, 0);
    assert!(
        !matches!(
            koko.shell.sessions.dialog.load,
            koko_core::sessions::SessionsLoadState::Loading
        ),
        "sessions dialog stops loading"
    );
    assert!(
        !koko.shell.sessions.dialog.opening,
        "resume primary re-enables"
    );
    let login = koko.requests.login.as_ref().unwrap();
    assert!(!login.catching);
    assert_eq!(
        login.fallback,
        Some(requests::CallbackFallback::Unreachable),
        "paste-the-address fallback offered"
    );
    assert_eq!(
        koko.settings_page.add_account.phase, "failed",
        "waiting sign-in settles so it can restart"
    );

    koko.settings_page.add_account.phase = "verifying".to_string();
    disconnect(&mut koko);
    assert_eq!(koko.settings_page.add_account.phase, "failed");
}

#[test]
fn live_settles_state_set_by_offline_actions() {
    // Actions taken while disconnected set busy state for
    // calls dropped unsent; no disconnect transition
    // follows, so the reconnect Live must settle them.
    let mut koko = live_koko();
    koko.shell.fork = Some(shell_ui::ForkUi {
        mode: "move",
        thread_id: "t1".to_string(),
        machine_id: Some("m1".to_string()),
        provider_kind: String::new(),
        note: String::new(),
        note_loading: false,
        push_origin: false,
        provision: false,
        sending: true,
        error: String::new(),
    });
    koko.shell.sessions.outstanding = 1;
    koko.composer.files_query = Some("src".to_string());
    koko.composer.files_loading = true;
    let mut store =
        koko_core::settings_model::SettingsStore::new(koko_protocol::settings::Settings::default());
    assert!(store.apply(|s| s.notifications = false).is_some());
    koko.settings_page.store = Some(store);

    fold_one(
        &mut koko,
        LinkEvent::Live {
            subscription_id: "s2".to_string(),
            head_seq: 6,
        },
    );

    assert!(
        !koko.shell.fork.as_ref().unwrap().sending,
        "offline fork confirm does not wedge the sheet"
    );
    assert_eq!(koko.shell.sessions.outstanding, 0);
    assert!(
        !matches!(
            koko.shell.sessions.dialog.load,
            koko_core::sessions::SessionsLoadState::Loading
        ),
        "offline sessions fetch stops loading"
    );
    assert!(
        !koko.settings_page.store.as_ref().unwrap().write_in_flight(),
        "offline settings edit rolls back instead of queueing forever"
    );
}

#[test]
fn disconnect_settles_loading_detail_surfaces() {
    // Schedule runs history in flight.
    let mut koko = Koko {
        m8_schedule_detail_id: "s1".to_string(),
        m8_schedule_runs_for: "s0".to_string(),
        ..Koko::default()
    };
    disconnect(&mut koko);
    assert!(
        koko.m8_schedule_detail_id.is_empty(),
        "runs panel not loading forever"
    );

    // Members panel first load in flight.
    let mut koko = Koko {
        m8_detail_kind: "members".to_string(),
        m8_detail_project: "p1".to_string(),
        m8_members_project: "p1".to_string(),
        ..Koko::default()
    };
    disconnect(&mut koko);
    assert!(koko.m8_detail_kind.is_empty());
    assert!(koko.m8_detail_project.is_empty());

    // Map panel first load in flight.
    let mut koko = Koko {
        m8_detail_kind: "map".to_string(),
        m8_detail_project: "p1".to_string(),
        ..Koko::default()
    };
    disconnect(&mut koko);
    assert!(koko.m8_detail_kind.is_empty());

    // Roots check in flight.
    let mut koko = Koko::default();
    koko.m8_editor.kind = "roots".to_string();
    koko.m8_editor.id = "p1".to_string();
    koko.m8_editor.preview = "Checking folder\u{2026}".to_string();
    koko.m8_editor.roots_preview_project = "p1".to_string();
    disconnect(&mut koko);
    assert!(koko.m8_editor.preview.is_empty());
    assert!(koko.m8_editor.roots_preview_project.is_empty());
}

#[test]
fn disconnect_settles_tidy_check_and_settings_first_loads() {
    let mut koko = Koko {
        m8_tidy_project: "p1".to_string(),
        ..Koko::default()
    };
    assert!(koko.tidy_summary().starts_with("Checking stale notes"));
    disconnect(&mut koko);
    assert!(
        koko.m8_tidy_project.is_empty(),
        "the tidy check died with the socket; reconnect never re-asks it"
    );
    assert!(koko.tidy_summary().is_empty());

    // A landed offer stays across the drop.
    let mut koko = Koko {
        m8_tidy_project: "p1".to_string(),
        m8_tidy_offer: Some(koko_protocol::projects::TidyOffer {
            stale: vec!["n1".to_string()],
            offer: true,
            snoozed_until: None,
        }),
        ..Koko::default()
    };
    disconnect(&mut koko);
    assert_eq!(koko.m8_tidy_project, "p1");
    assert!(koko.m8_tidy_offer.is_some());

    // Settings first loads in flight settle like their
    // failure folds; nothing re-asks them while the page
    // stays open after reconnect.
    let mut koko = Koko::default();
    disconnect(&mut koko);
    let page = &koko.settings_page;
    assert!(page.accounts_loaded && page.accounts_problem == "connection lost");
    assert!(page.providers_loaded && page.providers_problem == "connection lost");
    assert!(page.acp_loaded && page.acp_registry_loaded);
    assert!(page.tokens_loaded && page.tokens_problem == "connection lost");
    assert!(page.integrations_loaded && page.integrations_problem == "connection lost");
    assert_eq!(page.skills_problem, "connection lost");
    assert_eq!(page.plugins_problem, "connection lost");
    assert_eq!(page.computer_problem, "connection lost");

    // Loaded rows keep their state: no problem over them.
    let mut koko = Koko::default();
    koko.settings_page.accounts_loaded = true;
    koko.settings_page.skills = Some(json!({}));
    disconnect(&mut koko);
    assert!(koko.settings_page.accounts_problem.is_empty());
    assert!(koko.settings_page.skills_problem.is_empty());
}
