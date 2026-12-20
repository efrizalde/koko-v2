//! Bogus-arg tests for whitespace-only identity args in the
//! pick/filter arms the empty-id guards already covered: a
//! `" "` provider kind, model, effort, branch, project, or
//! agent read as a real choice, so picks persisted/sent a
//! target nobody chose, favorites/recents gained junk
//! entries, dialogs opened scoped to project `" "` (wiping
//! query and filters), and a whitespace thread id selected
//! over the open transcript. A whitespace-only identity
//! names nothing and must act on nothing; explicit `""`
//! clears/defaults and real ids still apply.

use super::*;
use crate::shell_ui::ForkUi;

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

fn composer(koko: &mut Koko, store: &mut Store, source: &str, args: &[Value]) {
    koko.composer_answer(store, source, args).unwrap();
}

fn shell(koko: &mut Koko, store: &mut Store, source: &str, args: &[Value]) {
    koko.shell_answer(store, source, args).unwrap().unwrap();
}

#[test]
fn whitespace_composer_picks_keep_chosen_target() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.composer.model_agent = "claude".to_string();
    koko.composer.model_cap = 42;
    koko.composer.draft_target.provider.kind = "claude".to_string();
    koko.composer.draft_target.model = Some("opus".to_string());
    koko.composer.draft_target.effort = Some("high".to_string());
    koko.composer.base_branch = Some("main".to_string());
    koko.composer.recents = vec!["claude:opus".to_string()];
    koko.composer.favorites = vec!["claude:opus".to_string()];
    for (source, args) in [
        ("pickAgent", vec![Value::str(" \t")]),
        ("pickModel", vec![Value::str(" "), Value::str("gpt")]),
        ("pickModel", vec![Value::str("codex"), Value::str(" ")]),
        ("toggleFavorite", vec![Value::str(" "), Value::str("gpt")]),
        ("toggleFavorite", vec![Value::str("codex"), Value::str(" ")]),
        ("pickEffort", vec![Value::str(" ")]),
        ("pickBranch", vec![Value::str(" ")]),
    ] {
        composer(&mut koko, &mut store, source, &args);
        assert_eq!(koko.composer.model_agent, "claude", "{source}");
        assert_eq!(koko.composer.model_cap, 42, "{source}");
        assert_eq!(
            koko.composer.draft_target.provider.kind, "claude",
            "{source}"
        );
        assert_eq!(
            koko.composer.draft_target.model.as_deref(),
            Some("opus"),
            "{source}"
        );
        assert_eq!(
            koko.composer.draft_target.effort.as_deref(),
            Some("high"),
            "{source}"
        );
        assert_eq!(
            koko.composer.base_branch.as_deref(),
            Some("main"),
            "{source}"
        );
        assert_eq!(koko.composer.recents, ["claude:opus"], "{source}");
        assert_eq!(koko.composer.favorites, ["claude:opus"], "{source}");
        assert!(!koko.composer.persist_dirty, "{source}");
    }
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
    // Explicit "" clears and real picks still apply.
    composer(&mut koko, &mut store, "pickEffort", &[Value::str("")]);
    assert_eq!(koko.composer.draft_target.effort, None);
    composer(&mut koko, &mut store, "pickBranch", &[Value::str("")]);
    assert_eq!(koko.composer.base_branch, None);
    composer(
        &mut koko,
        &mut store,
        "pickModel",
        &[Value::str("codex"), Value::str("")],
    );
    assert_eq!(koko.composer.draft_target.provider.kind, "codex");
    assert_eq!(koko.composer.draft_target.model, None);
}

#[test]
fn whitespace_filter_agent_keeps_filter() {
    let mut koko = Koko::default();
    koko.filter.threads = ThreadFilterKind::Pinned;
    koko.filter.agent = Some("claude".to_string());
    koko.answer_m8(
        &mut Store::default(),
        "setFilter",
        &[Value::str("working"), Value::str(" ")],
    );
    assert_eq!(koko.filter.threads, ThreadFilterKind::Pinned);
    assert_eq!(koko.filter.agent.as_deref(), Some("claude"));
    // Explicit "" still clears the agent for real.
    koko.answer_m8(
        &mut Store::default(),
        "setFilter",
        &[Value::str("working"), Value::str("")],
    );
    assert_eq!(koko.filter.threads, ThreadFilterKind::Working);
    assert_eq!(koko.filter.agent, None);
}

#[test]
fn whitespace_editor_picks_keep_fields() {
    let mut koko = Koko::default();
    koko.m8_editor.kind = "schedule".to_string();
    koko.m8_editor.project_id = "p1".to_string();
    koko.m8_editor.provider_kind = "claude".to_string();
    koko.m8_editor.provider_instance = "work".to_string();
    koko.m8_editor.model = "opus".to_string();
    for field in ["project", "provider", "model"] {
        koko.answer_m8_editor(
            &mut Store::default(),
            "m8EditorEdit",
            &[Value::str(field), Value::str(" ")],
        );
        assert_eq!(koko.m8_editor.project_id, "p1", "{field}");
        assert_eq!(koko.m8_editor.provider_kind, "claude", "{field}");
        assert_eq!(koko.m8_editor.provider_instance, "work", "{field}");
        assert_eq!(koko.m8_editor.model, "opus", "{field}");
    }
    // The model default row (explicit "") still clears.
    koko.answer_m8_editor(
        &mut Store::default(),
        "m8EditorEdit",
        &[Value::str("model"), Value::str("")],
    );
    assert_eq!(koko.m8_editor.model, "");
}

#[test]
fn whitespace_dialog_project_opens_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.shell.archived.query = "old".to_string();
    koko.shell.sessions.agent = Some("claude".to_string());
    koko.shell.sessions.project = Some("p1".to_string());
    for source in ["archivedOpen", "sessionsOpen"] {
        shell(&mut koko, &mut store, source, &[Value::str(" ")]);
        assert!(!koko.shell.archived.open, "{source}");
        assert_eq!(koko.shell.archived.query, "old", "{source}");
        assert!(!koko.shell.sessions.open, "{source}");
        assert_eq!(
            koko.shell.sessions.agent.as_deref(),
            Some("claude"),
            "{source}"
        );
        assert_eq!(
            koko.shell.sessions.project.as_deref(),
            Some("p1"),
            "{source}"
        );
    }
    // Whitespace filter picks likewise keep the chosen filters.
    for source in ["sessionsAgent", "sessionsProject"] {
        shell(&mut koko, &mut store, source, &[Value::str(" ")]);
        assert_eq!(
            koko.shell.sessions.agent.as_deref(),
            Some("claude"),
            "{source}"
        );
        assert_eq!(
            koko.shell.sessions.project.as_deref(),
            Some("p1"),
            "{source}"
        );
    }
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
    // The explicit "" all-projects form still opens.
    shell(&mut koko, &mut store, "archivedOpen", &[Value::str("")]);
    assert!(koko.shell.archived.open);
    assert_eq!(koko.shell.archived.project_id, None);
}

#[test]
fn whitespace_coordinator_switch_sends_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    for args in [
        vec![
            Value::str(" "),
            Value::str("gpt"),
            Value::str("high"),
            Value::str("auto"),
        ],
        vec![
            Value::str("codex"),
            Value::str(" "),
            Value::str("high"),
            Value::str("auto"),
        ],
        vec![
            Value::str("codex"),
            Value::str("gpt"),
            Value::str(" "),
            Value::str("auto"),
        ],
        vec![
            Value::str(""),
            Value::str("gpt"),
            Value::str("high"),
            Value::str("auto"),
        ],
    ] {
        shell(&mut koko, &mut store, "coordinatorSwitch", &args);
    }
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
}

#[test]
fn whitespace_fork_agent_and_tab_ref_act_on_nothing() {
    let mut koko = Koko::default();
    let mut store = Store::default();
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
    shell(&mut koko, &mut store, "forkAgent", &[Value::str(" ")]);
    assert_eq!(
        koko.shell
            .fork
            .as_ref()
            .map(|fork| fork.provider_kind.as_str()),
        Some("codex")
    );
    // A whitespace tab ref opens no junk tab; a real ref does.
    shell(
        &mut koko,
        &mut store,
        "dockOpenTab",
        &[Value::str("file"), Value::str("a.rs"), Value::str(" ")],
    );
    assert!(koko.shell.dock.tabs.is_empty());
    shell(&mut koko, &mut store, "forkAgent", &[Value::str("claude")]);
    assert_eq!(
        koko.shell
            .fork
            .as_ref()
            .map(|fork| fork.provider_kind.as_str()),
        Some("claude")
    );
}

#[test]
fn whitespace_thread_and_draft_ids_select_nothing() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.selected_id = Some("t1".to_string());
    koko.draft_project_id = Some("p1".to_string());
    koko.answer_shell(&mut store, "selectThread", &[Value::str(" ")]);
    assert_eq!(koko.selected_id.as_deref(), Some("t1"));
    shell(
        &mut koko,
        &mut store,
        "selectThreadShell",
        &[Value::str(" ")],
    );
    assert_eq!(koko.selected_id.as_deref(), Some("t1"));
    koko.answer_shell(&mut store, "newDraft", &[Value::str(" ")]);
    assert_eq!(koko.selected_id.as_deref(), Some("t1"));
    assert_eq!(koko.draft_project_id.as_deref(), Some("p1"));
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
    // The explicit "" free-chat draft still opens.
    koko.answer_shell(&mut store, "newDraft", &[Value::str("")]);
    assert_eq!(koko.selected_id, None);
    assert_eq!(koko.draft_project_id, None);
}

#[test]
fn whitespace_disclosure_key_expands_nothing() {
    let mut koko = Koko {
        transcript: Some(TranscriptState {
            thread_id: "t1".to_string(),
            ..TranscriptState::default()
        }),
        ..Koko::default()
    };
    let mut store = Store::default();
    koko.answer_shell(
        &mut store,
        "toggleDisclosure",
        &[Value::str(" "), Value::Bool(false)],
    );
    let transcript = koko.transcript.as_ref().unwrap();
    assert!(transcript.disclosures.is_empty());
    assert!(
        staged_texts(&store).is_empty(),
        "{:?}",
        staged_texts(&store)
    );
    // A real key still toggles.
    koko.answer_shell(
        &mut store,
        "toggleDisclosure",
        &[Value::str("tool:x"), Value::Bool(false)],
    );
    assert_eq!(
        koko.transcript.as_ref().unwrap().disclosures.get("tool:x"),
        Some(&true)
    );
}
