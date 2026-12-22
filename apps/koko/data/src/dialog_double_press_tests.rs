//! Dialog confirm double-press: the fork/move sheet,
//! hand-off, sessions resume, pairing create, and
//! add-project picker all set a busy/sending flag the
//! UI disables on, but the data arms never checked it
//! (add-project had no flag at all). A second dispatch
//! before the re-render — double click, keyboard
//! repeat — sent a second non-idempotent create: two
//! forks on the target machine, two hand-off threads
//! (the first orphaned when the pending slot was
//! overwritten), two session resumes, two pairing
//! invitations, and a second `projects.add` whose
//! duplicate-path failure painted over the first
//! add's success. Each arm now sends nothing while
//! its own first call is in flight, and holds the
//! guard only when a frame actually issued: an
//! offline press drops unsent and must not wedge the
//! dialog until reconnect. The confirmation dialog
//! and the toast undo are one-shots of the same
//! kind: an offline accept spent the dialog (and
//! its optimistic reset) and an offline undo spent
//! the toast, both over dropped sends; they now
//! stay for a retry after reconnect. The optimistic
//! shell mutations are the same shape: an offline
//! archive/remove/space-move renamed or removed rows
//! and toasted over dropped sends, an offline rename
//! commit spent the editor, and an offline terminal
//! send/close spent the typed line and the terminal;
//! each now keeps its state until it can send, and
//! the fork-note/usage loading flags hold only while
//! their fetch actually issued.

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

fn staged_count(store: &Store, needle: &str) -> usize {
    store
        .staged_sockets()
        .iter()
        .filter_map(|(_, op)| match op {
            SocketOp::Text(frame) => Some(frame),
            _ => None,
        })
        .filter(|frame| frame.contains(needle))
        .count()
}

fn fork_sheet(koko: &mut Koko) {
    koko.shell.fork = Some(shell_ui::ForkUi {
        mode: "fork",
        thread_id: "t1".to_string(),
        machine_id: Some("m1".to_string()),
        provider_kind: "codex".to_string(),
        note: String::new(),
        note_loading: false,
        push_origin: false,
        provision: false,
        sending: false,
        error: String::new(),
    });
}

#[test]
fn fork_confirm_sends_once_until_it_settles() {
    let mut koko = live_koko();
    fork_sheet(&mut koko);
    let first = koko.shell_fork_confirm();
    assert_eq!(first.len(), 1, "{first:?}");
    assert!(first[0].contains("threads.fork_to_machine"));
    assert!(
        koko.shell_fork_confirm().is_empty(),
        "second confirm sends no second fork"
    );
    // Its failure re-enables the sheet for a retry.
    koko.shell_on_surface_failed(&Store::default(), "fork.confirm#1", "boom");
    assert!(!koko.shell.fork.as_ref().unwrap().sending);
    assert_eq!(koko.shell_fork_confirm().len(), 1);
}

#[test]
fn offline_fork_confirm_holds_no_guard() {
    let mut koko = Koko::default();
    fork_sheet(&mut koko);
    assert!(koko.shell_fork_confirm().is_empty());
    assert!(
        !koko.shell.fork.as_ref().unwrap().sending,
        "a dropped confirm must not wedge the sheet"
    );
}

#[test]
fn handoff_start_sends_once_until_it_settles() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.threads = vec![
        serde_json::from_value(json!({
            "id": "t1", "title": "Work", "project_id": "p1",
            "provider": {"kind": "claude-code", "instance": "default"}
        }))
        .unwrap(),
    ];
    koko.transcript = Some(TranscriptState::new("t1"));
    koko.composer.providers =
        vec![serde_json::from_value(json!({"kind": "codex", "available": true})).unwrap()];
    koko.shell.handoff = Some(shell_ui::HandoffUi {
        thread_id: "t1".to_string(),
        sending: false,
        error: String::new(),
    });
    let first = koko.shell_start_handoff(&store, "t1", "codex");
    assert_eq!(first.len(), 1, "{first:?}");
    assert!(first[0].contains("threads.create"));
    let pending = koko.shell.pending_handoff_thread.clone();
    assert!(pending.is_some());
    assert!(
        koko.shell_start_handoff(&store, "t1", "codex").is_empty(),
        "second start creates no second hand-off thread"
    );
    assert_eq!(
        koko.shell.pending_handoff_thread, pending,
        "the first hand-off keeps the pending slot"
    );
}

#[test]
fn offline_handoff_start_holds_no_pending() {
    let mut koko = Koko::default();
    let store = Store::default();
    koko.threads = vec![
        serde_json::from_value(json!({
            "id": "t1", "title": "Work", "project_id": "p1",
            "provider": {"kind": "claude-code", "instance": "default"}
        }))
        .unwrap(),
    ];
    koko.transcript = Some(TranscriptState::new("t1"));
    koko.composer.providers =
        vec![serde_json::from_value(json!({"kind": "codex", "available": true})).unwrap()];
    koko.shell.handoff = Some(shell_ui::HandoffUi {
        thread_id: "t1".to_string(),
        sending: false,
        error: String::new(),
    });
    assert!(koko.shell_start_handoff(&store, "t1", "codex").is_empty());
    assert_eq!(koko.shell.pending_handoff_thread, None);
    let handoff = koko.shell.handoff.as_ref().unwrap();
    assert!(!handoff.sending);
    assert!(!handoff.error.is_empty(), "the dropped start is named");
}

#[test]
fn sessions_resume_sends_once_until_it_settles() {
    let mut koko = live_koko();
    koko.shell.sessions.dialog.rows = vec![koko_protocol::surfaces::SavedSession {
        provider: "codex".to_string(),
        id: "s1".to_string(),
        ..Default::default()
    }];
    let first = koko.shell_sessions_resume();
    assert_eq!(first.len(), 1, "{first:?}");
    assert!(first[0].contains("sessions.resume"));
    assert!(
        koko.shell_sessions_resume().is_empty(),
        "second resume sends no second resume"
    );
    // Its failure re-enables the dialog for a retry.
    koko.shell_on_surface_failed(&Store::default(), "sessions.resume#1", "boom");
    assert!(!koko.shell.sessions.dialog.opening);
    assert_eq!(koko.shell_sessions_resume().len(), 1);
}

#[test]
fn pairing_create_sends_once_until_it_settles() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.settings_answer(&mut store, "pairingCreate", &[])
        .unwrap();
    koko.settings_answer(&mut store, "pairingCreate", &[])
        .unwrap();
    assert_eq!(
        staged_count(&store, "access.pairing.create"),
        1,
        "second create mints no second invitation"
    );
    // Its answer re-enables create for a fresh code.
    koko.settings_surface_event(
        &mut store,
        "settings.pairing.create#1",
        &json!({"code": "ABC", "expires_at": "t1", "endpoints": ["a"]}),
    );
    assert!(!koko.settings_page.pairing.creating);
    koko.settings_answer(&mut store, "pairingCreate", &[])
        .unwrap();
    assert_eq!(staged_count(&store, "access.pairing.create"), 2);
}

#[test]
fn add_project_sends_once_until_it_settles() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.onboarding.add_project.open = true;
    koko.onboarding.add_project.purpose = onboarding_ui::AddProjectPurpose::Shell;
    koko.onboarding.add_project.path = "/tmp/proj".to_string();
    koko.onboarding_mutation(&mut store, "addProjectAdd", &[])
        .unwrap();
    koko.onboarding_mutation(&mut store, "addProjectAdd", &[])
        .unwrap();
    assert_eq!(
        staged_count(&store, "projects.add"),
        1,
        "second add sends no duplicate projects.add"
    );
    // Its failure re-enables the picker for a retry.
    koko.onboarding_surface_failed("onboarding.projects.add#1", "boom");
    koko.onboarding_mutation(&mut store, "addProjectAdd", &[])
        .unwrap();
    assert_eq!(staged_count(&store, "projects.add"), 2);
}

#[test]
fn offline_confirm_and_toast_undo_keep_their_one_shot() {
    let mut koko = Koko::default();
    let store = Store::default();
    koko.shell.confirm = Some(shell_ui::Confirm::MergePr {
        project_id: "p1".to_string(),
        number: 7,
    });
    assert!(koko.shell_confirm_accept().is_empty());
    assert!(
        koko.shell.confirm.is_some(),
        "an offline confirm keeps the dialog for a retry"
    );
    koko.shell.toasts.push(shell_ui::Toast {
        id: 9,
        kind: shell_ui::ToastKind::Archived,
        title: "Archived".to_string(),
        body: String::new(),
        thread_id: Some("t1".to_string()),
        action: shell_ui::ToastAction::UndoArchive {
            thread_id: "t1".to_string(),
        },
        created_ms: 0.0,
        ttl_ms: None,
        os_post: false,
    });
    assert!(koko.shell_toast_action(&store, 9).is_empty());
    assert_eq!(
        koko.shell.toasts.len(),
        1,
        "an offline undo keeps the toast for a retry"
    );

    // Live, both spend their one shot as before.
    let mut koko = live_koko();
    koko.shell.confirm = Some(shell_ui::Confirm::MergePr {
        project_id: "p1".to_string(),
        number: 7,
    });
    assert_eq!(koko.shell_confirm_accept().len(), 1);
    assert!(koko.shell.confirm.is_none());
    koko.shell.toasts.push(shell_ui::Toast {
        id: 9,
        kind: shell_ui::ToastKind::Archived,
        title: "Archived".to_string(),
        body: String::new(),
        thread_id: Some("t1".to_string()),
        action: shell_ui::ToastAction::UndoArchive {
            thread_id: "t1".to_string(),
        },
        created_ms: 0.0,
        ttl_ms: None,
        os_post: false,
    });
    assert_eq!(koko.shell_toast_action(&store, 9).len(), 1);
    assert!(koko.shell.toasts.is_empty());
}

fn shell_fixture(koko: &mut Koko) {
    koko.projects =
        vec![serde_json::from_value(json!({"id": "p1", "name": "Alpha", "path": "/a"})).unwrap()];
    koko.threads = vec![
        serde_json::from_value(json!({
            "id": "t1", "title": "Work", "project_id": "p1",
            "provider": {"kind": "claude-code", "instance": "default"}
        }))
        .unwrap(),
    ];
    koko.selected_id = Some("t1".to_string());
}

#[test]
fn offline_shell_mutations_keep_rows_and_editor() {
    let mut koko = Koko::default();
    let store = Store::default();
    shell_fixture(&mut koko);
    // Archive: no row removal, count, or undo toast.
    assert!(koko.shell_archive_thread(&store, "t1").is_empty());
    assert_eq!(koko.threads.len(), 1);
    assert!(koko.archived_counts.is_empty());
    assert!(koko.shell.toasts.is_empty());
    assert!(koko.shell.archived_selected.is_none());
    // Space move: no optimistic move, no moved toast.
    assert!(
        koko.shell_move_project_space(
            &store,
            "p1",
            Some("s1".to_string()),
            shell_ui::MoveAnnouncement::Announce,
        )
        .is_empty()
    );
    assert_eq!(koko.projects[0].space_id, None);
    assert!(koko.shell.toasts.is_empty());
    // Rename commit: the editor and the old name stay.
    koko.shell.rename = Some(shell_ui::RenameState {
        kind: "thread",
        id: "t1".to_string(),
        text: "Renamed".to_string(),
    });
    assert!(koko.shell_rename_commit().is_empty());
    assert!(koko.shell.rename.is_some());
    assert_eq!(koko.threads[0].title, "Work");
    // An empty title is a local cancel, still closes.
    koko.shell.rename.as_mut().unwrap().text = "  ".to_string();
    assert!(koko.shell_rename_commit().is_empty());
    assert!(koko.shell.rename.is_none());
    // Remove project: project, threads, selection stay.
    assert!(koko.shell_remove_project("p1").is_empty());
    assert_eq!(koko.projects.len(), 1);
    assert_eq!(koko.threads.len(), 1);
    assert_eq!(koko.selected_id.as_deref(), Some("t1"));

    // Live, the archive spends its one shot as before.
    let mut koko = live_koko();
    shell_fixture(&mut koko);
    assert_eq!(koko.shell_archive_thread(&store, "t1").len(), 1);
    assert!(koko.threads.is_empty());
    assert_eq!(koko.shell.toasts.len(), 1);
}

#[test]
fn offline_terminal_send_and_close_keep_line_and_terminal() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Default::default()
    };
    koko.shell.terminals = vec![shell_ui::TerminalUi {
        id: "term1".to_string(),
        thread_id: "t1".to_string(),
        title: "Terminal".to_string(),
        lines: Vec::new(),
        partial: String::new(),
        running: true,
        subscribed: false,
        input: "cargo test".to_string(),
    }];
    assert!(koko.shell_terminal_send().is_empty());
    assert_eq!(
        koko.shell.terminals[0].input, "cargo test",
        "the typed line stays for a retry"
    );
    assert!(koko.shell.terminal_pending_inputs.is_empty());
    assert!(koko.shell_terminal_close("term1").is_empty());
    assert_eq!(koko.shell.terminals.len(), 1);
}

#[test]
fn offline_fork_pick_and_usage_hold_no_loading() {
    let mut koko = Koko::default();
    fork_sheet(&mut koko);
    koko.shell.fork.as_mut().unwrap().machine_id = None;
    assert!(koko.shell_fork_pick_machine("m1").is_empty());
    let fork = koko.shell.fork.as_ref().unwrap();
    assert_eq!(fork.machine_id.as_deref(), Some("m1"));
    assert!(!fork.note_loading, "no fetch issued, no spinner");
    assert!(koko.shell_usage_fetch().is_empty());
    assert!(!koko.shell.usage.loading);
}
