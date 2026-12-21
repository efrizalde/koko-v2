//! Bogus-arg tests for padded identity args the earlier
//! rounds missed: `" t1 "` passed the `is_empty`/trim guards
//! in the shell select/draft, transcript turn/PR/visual,
//! palette/coordinator/fork picks, changes/terminal picks,
//! dock content stop/remove/task rows, split-open,
//! onboarding agent kinds, and settings account
//! `kind:instance` ids — selecting, fetching, persisting, or
//! sending against a junk twin of the real identity (or
//! closing the palette over a pick nobody made). A padded
//! identity names nothing and must act on nothing; real ids
//! still apply.

use super::*;
use crate::shell_ui::{ForkUi, ShellPanel, TerminalUi};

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
fn padded_select_thread_and_new_draft_keep_selection() {
    let mut koko = live_koko();
    koko.selected_id = Some("t1".to_string());
    let mut store = Store::default();
    koko.answer_shell(&mut store, "selectThread", &[Value::str(" t2 ")]);
    koko.answer_shell(&mut store, "newDraft", &[Value::str(" p1 ")]);
    assert_eq!(koko.selected_id.as_deref(), Some("t1"));
    assert_eq!(koko.draft_project_id, None);
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
    // The explicit "" free-chat draft still opens.
    koko.answer_shell(&mut store, "newDraft", &[Value::str("")]);
    assert_eq!(koko.selected_id, None);
}

#[test]
fn padded_transcript_turn_pr_and_visual_act_on_nothing() {
    let mut koko = live_koko();
    koko.selected_id = Some("t1".to_string());
    koko.transcript = Some(TranscriptState {
        thread_id: "t1".to_string(),
        ..TranscriptState::default()
    });
    let mut store = Store::default();
    let act = |koko: &mut Koko, store: &mut Store, action: &str, params: &str, key: &str| {
        koko.answer_shell(
            store,
            "transcriptAction",
            &[Value::str(action), Value::str(params), Value::str(key)],
        );
    };
    act(&mut koko, &mut store, "undo", "", "files: turn1 ");
    act(&mut koko, &mut store, "review", "", "files: turn1 ");
    act(&mut koko, &mut store, "files-show-all", "", "files: turn1 ");
    for params in ["+7", "07", " 7", "7 "] {
        act(&mut koko, &mut store, "pr-detail", params, "");
    }
    act(&mut koko, &mut store, "open-browser", " v1 ", "");
    koko.answer_shell(
        &mut store,
        "toggleDisclosure",
        &[Value::str("patch: turn1 :src/a.rs"), Value::Bool(false)],
    );
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
    assert!(koko.shell.dock.tabs.is_empty(), "no junk tab opened");
    let transcript = koko.transcript.as_ref().unwrap();
    assert!(transcript.patches.is_empty(), "no junk patch fetch");
    assert!(
        !transcript.disclosures.contains_key("files-all: turn1 "),
        "no junk disclosure"
    );
    // Real params still work.
    act(&mut koko, &mut store, "pr-detail", "7", "");
    assert_eq!(koko.shell.dock.tabs.len(), 1);
    assert_eq!(koko.shell.dock.tabs[0].ref_id, "7");
}

#[test]
fn padded_palette_and_coordinator_picks_keep_chosen_state() {
    let mut koko = live_koko();
    koko.selected_id = Some("t1".to_string());
    koko.shell.palette.open = true;
    koko.shell.active_space = Some("sp1".to_string());
    let mut store = Store::default();
    for row in ["thread: t2 ", "project: p1 ", "space: sp2 "] {
        koko.shell_answer(&mut store, "palettePick", &[Value::str(row)])
            .unwrap()
            .unwrap();
        assert!(koko.shell.palette.open, "{row} closed the palette");
        assert_eq!(koko.selected_id.as_deref(), Some("t1"), "{row}");
        assert_eq!(koko.shell.active_space.as_deref(), Some("sp1"), "{row}");
        assert_eq!(koko.draft_project_id, None, "{row}");
    }
    for source in ["coordinatorCreate", "coordinatorPickProject"] {
        koko.shell_answer(&mut store, source, &[Value::str(" p1 ")])
            .unwrap()
            .unwrap();
        assert_eq!(koko.selected_id.as_deref(), Some("t1"), "{source}");
        assert_eq!(koko.draft_project_id, None, "{source}");
    }
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
    // A real space pick still applies and closes the palette.
    koko.shell_answer(&mut store, "palettePick", &[Value::str("space:sp2")])
        .unwrap()
        .unwrap();
    assert!(!koko.shell.palette.open);
    assert_eq!(koko.shell.active_space.as_deref(), Some("sp2"));
}

#[test]
fn padded_changes_terminal_and_fork_picks_act_on_nothing() {
    let mut koko = live_koko();
    koko.selected_id = Some("t1".to_string());
    koko.shell.changes.turn_id = "turn1".to_string();
    koko.shell.changes.commit = "abc123".to_string();
    koko.shell.changes.expanded_path = "src/a.rs".to_string();
    koko.shell.terminals = vec![TerminalUi {
        id: "term1".to_string(),
        thread_id: "t1".to_string(),
        title: "Terminal".to_string(),
        lines: Vec::new(),
        partial: String::new(),
        running: true,
        subscribed: false,
        input: String::new(),
    }];
    koko.shell.fork = Some(ForkUi {
        mode: "fork",
        thread_id: "t1".to_string(),
        machine_id: None,
        provider_kind: "codex".to_string(),
        note: String::new(),
        note_loading: false,
        push_origin: false,
        provision: false,
        sending: false,
        error: String::new(),
    });
    let mut store = Store::default();
    for (source, id) in [
        ("changesPickTurn", " turn2 "),
        ("changesPickCommit", " def456 "),
        ("terminalClose", " term1 "),
        ("forkMachine", " m1 "),
    ] {
        koko.shell_answer(&mut store, source, &[Value::str(id)])
            .unwrap()
            .unwrap();
    }
    assert_eq!(koko.shell.changes.turn_id, "turn1");
    assert_eq!(koko.shell.changes.commit, "abc123");
    assert_eq!(koko.shell.changes.expanded_path, "src/a.rs");
    assert_eq!(koko.shell.terminals.len(), 1);
    assert_eq!(koko.shell.fork.as_ref().unwrap().machine_id, None);
    assert!(!koko.shell.fork.as_ref().unwrap().note_loading);
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
}

#[test]
fn padded_dock_content_and_split_act_on_nothing() {
    let mut koko = live_koko();
    koko.selected_id = Some("t1".to_string());
    koko.shell.panes = vec!["t1".to_string()];
    let mut store = Store::default();
    for (panel, row, action, value) in [
        (ShellPanel::Agents, "row", "stop", " t2 "),
        (ShellPanel::Agents, "row", "remove-worktree", " t2 "),
        (ShellPanel::Tasks, " task1 ", "open", ""),
        (ShellPanel::Activity, " task1 ", "open", ""),
    ] {
        koko.shell.dock.active_panel = panel;
        koko.shell_answer(
            &mut store,
            "dockContentAction",
            &[Value::str(row), Value::str(action), Value::str(value)],
        )
        .unwrap()
        .unwrap();
        assert!(koko.shell.confirm.is_none(), "{panel:?} armed a confirm");
        assert!(koko.shell.dock.tabs.is_empty(), "{panel:?} opened a tab");
    }
    assert!(koko.shell_open_in_split(" t2 ", "right").is_empty());
    assert_eq!(koko.shell.panes, ["t1"]);
    assert_eq!(koko.selected_id.as_deref(), Some("t1"));
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
}

#[test]
fn padded_coordinator_override_role_value_sends_nothing() {
    let mut koko = live_koko();
    for value in [" codex :gpt-x", "codex: gpt-x ", " : "] {
        assert!(
            koko.shell_coordinator_override("p1", "role:research", value)
                .is_empty(),
            "{value} sent an update"
        );
    }
    assert!(
        koko.shell_coordinator_override(" p1 ", "autonomy", "act")
            .is_empty()
    );
    assert!(koko.shell.coord_overrides.is_empty());
    assert_eq!(
        koko.shell_coordinator_override("p1", "role:research", "codex:gpt-x")
            .len(),
        1
    );
}

#[test]
fn padded_onboarding_agent_kind_acts_on_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    for source in [
        "agentPick",
        "agentMakeDefault",
        "agentSignInBrowser",
        "agentSignInTerminal",
    ] {
        koko.onboarding_mutation(&mut store, source, &[Value::str(" codex ")])
            .unwrap();
    }
    koko.onboarding_mutation(
        &mut store,
        "agentEnabled",
        &[Value::str(" codex "), Value::Bool(false)],
    )
    .unwrap();
    assert_eq!(koko.onboarding.popover_kind, "");
    assert_eq!(koko.onboarding.picked_agent, None);
    assert!(koko.onboarding.transients.is_empty());
    assert!(koko.onboarding.terminal.is_none());
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
    koko.onboarding_mutation(&mut store, "agentPick", &[Value::str("codex")])
        .unwrap();
    assert_eq!(koko.onboarding.popover_kind, "codex");
}

#[test]
fn padded_account_kind_instance_sends_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    for id in [
        " claude-code:default",
        "claude-code:default ",
        "claude-code: default",
    ] {
        koko.settings_answer(
            &mut store,
            "accountRename",
            &[Value::str(id), Value::str("new name")],
        )
        .unwrap();
        koko.settings_answer(
            &mut store,
            "accountColor",
            &[Value::str(id), Value::str("#f00")],
        )
        .unwrap();
        koko.settings_answer(
            &mut store,
            "accountProjectsSave",
            &[Value::str(id), Value::str("[]")],
        )
        .unwrap();
    }
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
    koko.settings_answer(
        &mut store,
        "accountRename",
        &[Value::str("claude-code:default"), Value::str("new name")],
    )
    .unwrap();
    assert_eq!(staged_texts(&store).len(), 1);
}
