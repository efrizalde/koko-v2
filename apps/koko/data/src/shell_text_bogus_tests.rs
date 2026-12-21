//! Bogus-arg tests for shell text-edit / filter-pick arms and
//! the thread-select / disclosure / tick arms: a missing or
//! non-string text arg read as "" wiped rename, space, fork,
//! and terminal drafts plus archived/palette/sessions/
//! explorer/find queries (refetching unfiltered), a bogus
//! filter pick cleared the chosen sessions/space/machine
//! filter, an empty thread id selected a "" thread over the
//! open transcript, a non-bool disclosure state expanded a
//! row, and a bogus tick offset snapped row times to UTC.
//! Explicit "" still clears where the contract sends it.

use super::*;
use crate::shell_ui::{ForkUi, NewSpaceUi, RenameState, TerminalUi};

fn shell(koko: &mut Koko, source: &str, args: &[Value]) {
    koko.shell_answer(&mut Store::default(), source, args)
        .unwrap()
        .unwrap();
}

fn bogus_text() -> [Vec<Value>; 3] {
    [vec![], vec![Value::Number(7.0)], vec![Value::Bool(true)]]
}

#[test]
fn draft_text_bogus_arg_keeps_drafts() {
    let mut koko = Koko::default();
    koko.shell.rename = Some(RenameState {
        kind: "thread",
        id: "t1".to_string(),
        text: "renamed".to_string(),
    });
    koko.shell.new_space = Some(NewSpaceUi {
        project_id: String::new(),
        name: "work".to_string(),
        sending: false,
        rename_space_id: None,
    });
    koko.shell.fork = Some(ForkUi {
        mode: "fork",
        thread_id: "t1".to_string(),
        machine_id: None,
        provider_kind: "codex".to_string(),
        note: "hand off".to_string(),
        note_loading: false,
        push_origin: false,
        provision: false,
        sending: false,
        error: String::new(),
    });
    koko.shell.terminals = vec![TerminalUi {
        id: "term1".to_string(),
        thread_id: "t1".to_string(),
        title: "sh".to_string(),
        lines: Vec::new(),
        partial: String::new(),
        running: true,
        subscribed: false,
        input: "ls -la".to_string(),
    }];
    for source in [
        "renameEdit",
        "newSpaceEdit",
        "forkAgent",
        "forkNote",
        "terminalInput",
    ] {
        for args in bogus_text() {
            shell(&mut koko, source, &args);
        }
    }
    // An empty fork-agent pick names no harness kind either.
    shell(&mut koko, "forkAgent", &[Value::str("")]);
    assert_eq!(koko.shell.rename.as_ref().unwrap().text, "renamed");
    assert_eq!(koko.shell.new_space.as_ref().unwrap().name, "work");
    let fork = koko.shell.fork.as_ref().unwrap();
    assert_eq!(fork.provider_kind, "codex");
    assert_eq!(fork.note, "hand off");
    assert_eq!(koko.shell.terminals[0].input, "ls -la");
    // Real edits still apply, explicit "" clears a draft.
    shell(&mut koko, "renameEdit", &[Value::str("")]);
    assert_eq!(koko.shell.rename.as_ref().unwrap().text, "");
    shell(&mut koko, "forkAgent", &[Value::str("claude")]);
    assert_eq!(koko.shell.fork.as_ref().unwrap().provider_kind, "claude");
    shell(&mut koko, "terminalInput", &[Value::str("pwd")]);
    assert_eq!(koko.shell.terminals[0].input, "pwd");
}

#[test]
fn query_text_bogus_arg_keeps_queries_and_cursors() {
    let mut koko = Koko::default();
    koko.shell.archived.query = "old".to_string();
    koko.shell.archived.cursor = Some("page-2".to_string());
    koko.shell.palette.query = "pal".to_string();
    koko.shell.palette.selected = 3;
    koko.shell.sessions.dialog.query = "sess".to_string();
    koko.shell.explorer_query = "src".to_string();
    koko.shell.explorer_loading = false;
    koko.shell.find.state.begin_search("needle");
    for source in [
        "archivedSearch",
        "paletteEdit",
        "sessionsSearch",
        "explorerSearch",
        "findEdit",
    ] {
        for args in bogus_text() {
            shell(&mut koko, source, &args);
        }
    }
    assert_eq!(koko.shell.archived.query, "old");
    assert_eq!(koko.shell.archived.cursor.as_deref(), Some("page-2"));
    assert!(!koko.shell.archived.loading);
    assert_eq!(koko.shell.palette.query, "pal");
    assert_eq!(koko.shell.palette.selected, 3);
    assert_eq!(koko.shell.sessions.dialog.query, "sess");
    assert_eq!(koko.shell.explorer_query, "src");
    assert!(!koko.shell.explorer_loading);
    assert_eq!(koko.shell.find.state.query, "needle");
    // Explicit "" still clears a query for real.
    shell(&mut koko, "archivedSearch", &[Value::str("")]);
    assert_eq!(koko.shell.archived.query, "");
    assert_eq!(koko.shell.archived.cursor, None);
    shell(&mut koko, "paletteEdit", &[Value::str("new")]);
    assert_eq!(koko.shell.palette.query, "new");
    assert_eq!(koko.shell.palette.selected, 0);
}

#[test]
fn filter_pick_bogus_arg_keeps_chosen_filter() {
    let mut koko = Koko::default();
    koko.shell.sessions.agent = Some("codex".to_string());
    koko.shell.sessions.project = Some("p1".to_string());
    koko.shell.active_space = Some("s1".to_string());
    koko.shell.machine_filter = Some("m1".to_string());
    koko.shell.persist_dirty = false;
    for source in [
        "sessionsAgent",
        "sessionsProject",
        "spacePick",
        "machinePick",
    ] {
        for args in bogus_text() {
            shell(&mut koko, source, &args);
        }
    }
    assert_eq!(koko.shell.sessions.agent.as_deref(), Some("codex"));
    assert_eq!(koko.shell.sessions.project.as_deref(), Some("p1"));
    assert_eq!(koko.shell.active_space.as_deref(), Some("s1"));
    assert_eq!(koko.shell.machine_filter.as_deref(), Some("m1"));
    assert!(!koko.shell.persist_dirty);
    // Explicit "" is the contract's clear-filter pick.
    for source in [
        "sessionsAgent",
        "sessionsProject",
        "spacePick",
        "machinePick",
    ] {
        shell(&mut koko, source, &[Value::str("")]);
    }
    assert_eq!(koko.shell.sessions.agent, None);
    assert_eq!(koko.shell.sessions.project, None);
    assert_eq!(koko.shell.active_space, None);
    assert_eq!(koko.shell.machine_filter, None);
}

#[test]
fn select_thread_bogus_id_keeps_open_thread() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        transcript: Some(TranscriptState::new("t1")),
        ..Koko::default()
    };
    let mut store = Store::default();
    for args in [
        vec![],
        vec![Value::str("")],
        vec![Value::Number(7.0)],
        vec![Value::Bool(true)],
    ] {
        koko.answer_shell(&mut store, "selectThread", &args);
        shell(&mut koko, "selectThreadShell", &args);
        assert_eq!(koko.selected_id.as_deref(), Some("t1"), "{args:?}");
        assert_eq!(
            koko.transcript.as_ref().map(|t| t.thread_id.as_str()),
            Some("t1")
        );
    }
    // A real id still selects.
    koko.answer_shell(&mut store, "selectThread", &[Value::str("t2")]);
    assert_eq!(koko.selected_id.as_deref(), Some("t2"));
}

#[test]
fn toggle_disclosure_bogus_state_expands_nothing() {
    let mut koko = Koko {
        transcript: Some(TranscriptState::new("t1")),
        ..Koko::default()
    };
    let mut store = Store::default();
    for args in [
        vec![Value::str("tool:x")],
        vec![Value::str("tool:x"), Value::str("true")],
        vec![Value::str("tool:x"), Value::Number(1.0)],
    ] {
        koko.answer_shell(&mut store, "toggleDisclosure", &args);
    }
    assert!(koko.transcript.as_ref().unwrap().disclosures.is_empty());
    // A real collapsed reading still expands.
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

#[test]
fn tick_bogus_offset_and_key_keep_live_values() {
    let mut koko = Koko {
        utc_offset_min: -540,
        transcript_first_key: "row-9".to_string(),
        ..Koko::default()
    };
    let mut store = Store::default();
    for args in [
        vec![],
        vec![Value::Number(f64::NAN)],
        vec![Value::str("-540")],
        vec![
            Value::Number(f64::INFINITY),
            Value::Number(0.0),
            Value::Number(0.0),
            Value::Number(0.0),
            Value::Number(7.0),
            Value::Number(0.0),
        ],
    ] {
        koko.answer_shell(&mut store, "tick", &args);
        assert_eq!(koko.utc_offset_min, -540, "{args:?}");
        assert_eq!(koko.transcript_first_key, "row-9");
    }
    // A real tick still moves both.
    koko.answer_shell(
        &mut store,
        "tick",
        &[
            Value::Number(60.0),
            Value::Number(0.0),
            Value::Number(0.0),
            Value::Number(0.0),
            Value::str("row-1"),
            Value::Number(0.0),
        ],
    );
    assert_eq!(koko.utc_offset_min, 60);
    assert_eq!(koko.transcript_first_key, "row-1");
}

#[test]
fn roots_scan_pick_empty_keeps_typed_path() {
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
    for args in bogus_text() {
        koko.answer_m8_editor(&mut store, "rootsScanPick", &args);
    }
    koko.answer_m8_editor(&mut store, "rootsScanPick", &[Value::str("")]);
    assert_eq!(koko.m8_editor.body, "/typed/path");
    assert_eq!(koko.m8_editor.problems, "keep");
    // Real picks still join, "." is the scan root itself.
    koko.answer_m8_editor(&mut store, "rootsScanPick", &[Value::str("api")]);
    assert_eq!(koko.m8_editor.body, "/home/u/group/api");
    koko.answer_m8_editor(&mut store, "rootsScanPick", &[Value::str(".")]);
    assert_eq!(koko.m8_editor.body, "/home/u/group");
}

#[test]
fn files_show_all_empty_turn_toggles_nothing() {
    let mut koko = Koko {
        transcript: Some(TranscriptState::new("t1")),
        ..Koko::default()
    };
    let mut store = Store::default();
    for key in ["files:", "files", ""] {
        koko.answer_shell(
            &mut store,
            "transcriptAction",
            &[
                Value::str("files-show-all"),
                Value::str(""),
                Value::str(key),
            ],
        );
    }
    assert!(koko.transcript.as_ref().unwrap().disclosures.is_empty());
    koko.answer_shell(
        &mut store,
        "transcriptAction",
        &[
            Value::str("files-show-all"),
            Value::str(""),
            Value::str("files:turn1"),
        ],
    );
    assert_eq!(
        koko.transcript
            .as_ref()
            .unwrap()
            .disclosures
            .get("files-all:turn1"),
        Some(&true)
    );
}
