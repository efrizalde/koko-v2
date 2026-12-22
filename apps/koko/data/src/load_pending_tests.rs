//! Load-race and queue pending-ack settling (tests94
//! leftovers): the persisted sidebar state load raced
//! its own edits like the composer load did, a draft
//! cleared before the composer load landed
//! resurrected from the file, and optimistic queue
//! mutations had no record to overlay on stale queue
//! lists or roll back on failure.

use super::*;
use crate::composer::QueuePendingKind;
use koko_core::composer::ComposerDraft;
use koko_protocol::composer::QueuedMessage;
use koko_protocol::transcript::{ContentPart, UserMessage};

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

fn storage_outcome(text: &str) -> Outcome {
    Outcome::Storage(
        json!({ "base64": base64_encode(text.as_bytes()), "ok": true })
            .to_string()
            .into_bytes(),
    )
}

fn queued(id: &str, thread_id: &str, text: &str) -> QueuedMessage {
    QueuedMessage {
        id: id.to_string(),
        thread_id: thread_id.to_string(),
        message: UserMessage {
            parts: vec![ContentPart::Text {
                text: text.to_string(),
            }],
        },
    }
}

fn queue_ids(koko: &Koko) -> Vec<&str> {
    koko.composer
        .queue
        .items
        .iter()
        .map(|m| m.id.as_str())
        .collect()
}

fn queue_texts(koko: &Koko) -> Vec<String> {
    koko.composer
        .queue
        .items
        .iter()
        .map(|m| match &m.message.parts[0] {
            ContentPart::Text { text } => text.clone(),
            _ => String::new(),
        })
        .collect()
}

fn draft_text(koko: &Koko, key: &str) -> String {
    koko.composer
        .drafts
        .get(key)
        .map_or_else(String::new, |d| d.text.clone())
}

fn fold_one(koko: &mut Koko, event: LinkEvent) {
    koko.fold(&mut Store::default(), vec![event]);
}

#[test]
fn sidebar_load_issues_once_and_parses_once() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    let first = koko.answer(&mut store, "sidebarRows", &[]).unwrap();
    assert!(matches!(first, Answer::Later(_)), "first ask reads");
    let second = koko.answer(&mut store, "sidebarRows", &[]).unwrap();
    assert!(
        matches!(second, Answer::Now(_)),
        "re-ask in flight answers from memory, no second read"
    );
    let persisted = r#"{"collapsed":["p1"]}"#;
    koko.parse(&mut store, "sidebarRows", &[], storage_outcome(persisted))
        .unwrap();
    assert!(koko.ui_loaded);
    assert!(koko.collapsed.contains("p1"));
    koko.collapsed.insert("p2".to_string());
    koko.parse(&mut store, "sidebarRows", &[], storage_outcome(persisted))
        .unwrap();
    assert!(
        koko.collapsed.contains("p2"),
        "second parse must not reload over edits"
    );
}

#[test]
fn sidebar_load_merges_edits_made_while_read_in_flight() {
    let mut koko = Koko::default();
    koko.collapsed.insert("p2".to_string());
    koko.project_order = vec!["p2".to_string(), "p1".to_string()];
    koko.filter.threads = ThreadFilterKind::Pinned;
    koko.filter.agent = Some("codex".to_string());
    koko.shell.zoom = 1.25;
    koko.shell.rail_page = "notes".to_string();
    koko.shell.machine_filter = Some("m2".to_string());
    koko.shell.dock.open = true;
    koko.shell.dock.panels = vec![shell_ui::ShellPanel::Notes];
    koko.shell.dock.active_panel = shell_ui::ShellPanel::Notes;
    koko.attention_dismissals.insert("t9".to_string(), 3);
    koko.children_expanded.insert("t8".to_string(), false);
    koko.load_ui_state_merged(
        r#"{
            "collapsed": ["p1"], "showAll": ["p1"],
            "order": ["p1", "p2"],
            "filterKind": "working", "agent": "pi",
            "shell": {
                "zoom": 0.8, "rail_page": "usage",
                "machine_filter": "m1", "active_space": "s1",
                "dock": {"open": false, "width": 500,
                         "panels": ["tasks"], "active_panel": "tasks"},
                "dock_threads": {"t1": {
                    "open": true, "panels": ["notes"],
                    "active_panel": "notes",
                    "tabs": [
                        {"kind": "chat", "title": "Chat", "ref_id": "t1"},
                        {"kind": "file", "title": "a.rs", "ref_id": "a.rs"}
                    ],
                    "active_tab": "file:a.rs"
                }}
            },
            "attentionDismissals": {"t1": 7},
            "childrenExpanded": {"t1": true},
            "snoozeWokeBaseline": true
        }"#,
    );
    assert!(koko.collapsed.contains("p1"), "file entry kept");
    assert!(koko.collapsed.contains("p2"), "in-flight collapse kept");
    assert!(koko.show_all.contains("p1"));
    assert_eq!(koko.project_order, ["p2", "p1"], "in-flight move wins");
    assert_eq!(koko.filter.threads, ThreadFilterKind::Pinned);
    assert_eq!(koko.filter.agent.as_deref(), Some("codex"));
    assert_eq!(koko.shell.zoom, 1.25, "in-flight zoom wins");
    assert_eq!(koko.shell.rail_page, "notes");
    assert_eq!(koko.shell.machine_filter.as_deref(), Some("m2"));
    assert_eq!(koko.shell.active_space.as_deref(), Some("s1"));
    assert!(koko.shell.dock.open, "in-flight dock open wins");
    // Panels union like the other sets: the file's open
    // panel and the one opened in flight both stand.
    assert_eq!(
        koko.shell.dock.panels,
        [shell_ui::ShellPanel::Tasks, shell_ui::ShellPanel::Notes]
    );
    assert_eq!(koko.shell.dock.active_panel, shell_ui::ShellPanel::Notes);
    assert_eq!(koko.shell.dock.width, 500.0, "untouched width loads");
    let saved = &koko.shell.dock.per_thread["t1"];
    assert_eq!(saved.tabs.len(), 2, "saved dock tabs kept");
    assert_eq!(koko.attention_dismissals["t1"], 7);
    assert_eq!(koko.attention_dismissals["t9"], 3);
    assert!(koko.children_expanded["t1"]);
    assert!(!koko.children_expanded["t8"]);
    assert!(koko.snooze_woke_baseline);
}

#[test]
fn sidebar_load_keeps_saved_dock_over_fresh_thread_entry() {
    // Selecting a thread before the load lands parks a
    // fresh per-thread dock entry (lone chat tab) when
    // switching away; that auto-created entry is not an
    // edit and must not win over the saved one.
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.shell.dock.load_thread("t1");
    koko.shell.dock.save_thread("t1");
    koko.shell.dock.load_thread("t1");
    koko.load_ui_state_merged(
        r#"{"shell": {"dock_threads": {"t1": {
            "open": true, "panels": ["notes"], "active_panel": "notes",
            "tabs": [
                {"kind": "chat", "title": "Chat", "ref_id": "t1"},
                {"kind": "file", "title": "a.rs", "ref_id": "a.rs"}
            ],
            "active_tab": "file:a.rs"
        }}}}"#,
    );
    let saved = &koko.shell.dock.per_thread["t1"];
    assert!(saved.open);
    assert_eq!(saved.panels, [shell_ui::ShellPanel::Notes]);
    assert_eq!(saved.tabs.len(), 2);
    // The live dock adopts the saved tabs, so switching
    // away cannot park the lone chat tab over them.
    assert_eq!(koko.shell.dock.tabs.len(), 2);
    assert_eq!(koko.shell.dock.active_tab, "file:a.rs");
}

#[test]
fn sidebar_persist_waits_for_the_load() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    // The toggle arms persist immediately; pre-load the
    // write would replace the file the read returns.
    let answer = koko
        .answer(&mut store, "toggleProject", &[Value::str("p1")])
        .unwrap();
    assert!(matches!(answer, Answer::Now(_)), "no write pre-load");
    assert!(koko.collapsed.contains("p1"));
    assert!(koko.shell.persist_dirty, "write stays owed");
    let answer = koko.answer(&mut store, "tick", &[]).unwrap();
    assert!(matches!(answer, Answer::Now(_)), "tick holds the write");
    assert!(koko.shell.persist_dirty);
    koko.parse(
        &mut store,
        "sidebarRows",
        &[],
        storage_outcome(r#"{"collapsed":["p9"]}"#),
    )
    .unwrap();
    assert!(koko.collapsed.contains("p1"), "toggle merged");
    assert!(koko.collapsed.contains("p9"), "file entry loaded");
    let answer = koko.answer(&mut store, "tick", &[]).unwrap();
    assert!(matches!(answer, Answer::Later(_)), "flush after load");
    assert!(!koko.shell.persist_dirty);
}

#[test]
fn cleared_draft_does_not_resurrect_on_load() {
    // Typed then cleared while the read was in flight:
    // the empty entry is a tombstone, not an untouched
    // surface the file may refill.
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    let mut store = Store::default();
    for text in ["hello", ""] {
        koko.composer_answer(
            &mut store,
            "composerEdit",
            &[Value::str(text), Value::Number(0.0)],
        )
        .unwrap();
    }
    koko.load_composer_state(
        r#"{"drafts": {
            "thread:t1": {"text": "persisted old"},
            "thread:t2": {"text": "persisted other"}
        }}"#,
    );
    assert_eq!(draft_text(&koko, "thread:t1"), "", "cleared stays cleared");
    assert_eq!(draft_text(&koko, "thread:t2"), "persisted other");
}

#[test]
fn pending_add_survives_stale_list_and_settles() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.composer.queue.items = vec![queued("q1", "t1", "one")];
    koko.composer.queue.editing = Some("q1".to_string());
    koko.record_queue_pending(QueuePendingKind::Add, queued("q1", "t1", "one"), None, 0);
    // A list issued before the add landed answers empty.
    fold_one(
        &mut koko,
        LinkEvent::QueueChanged {
            thread_id: "t1".to_string(),
            messages: Vec::new(),
        },
    );
    assert_eq!(queue_ids(&koko), ["q1"], "stale list drops nothing");
    assert_eq!(
        koko.composer.queue.editing.as_deref(),
        Some("q1"),
        "edit of the optimistic row stays live"
    );
    assert_eq!(koko.composer.queue_pending.len(), 1);
    fold_one(
        &mut koko,
        LinkEvent::QueueChanged {
            thread_id: "t1".to_string(),
            messages: vec![queued("q1", "t1", "one")],
        },
    );
    assert_eq!(queue_ids(&koko), ["q1"]);
    assert!(koko.composer.queue_pending.is_empty(), "reflected settles");
}

#[test]
fn pending_update_and_remove_overlay_stale_list() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.composer.queue.items = vec![queued("q2", "t1", "edited")];
    koko.record_queue_pending(
        QueuePendingKind::Update,
        queued("q2", "t1", "edited"),
        Some(queued("q2", "t1", "old")),
        0,
    );
    koko.record_queue_pending(
        QueuePendingKind::Remove,
        queued("q3", "t1", "three"),
        None,
        1,
    );
    fold_one(
        &mut koko,
        LinkEvent::QueueChanged {
            thread_id: "t1".to_string(),
            messages: vec![queued("q2", "t1", "old"), queued("q3", "t1", "three")],
        },
    );
    assert_eq!(queue_ids(&koko), ["q2"], "removed row stays gone");
    assert_eq!(queue_texts(&koko), ["edited"], "edit stays shown");
    assert_eq!(koko.composer.queue_pending.len(), 2);
    fold_one(
        &mut koko,
        LinkEvent::QueueChanged {
            thread_id: "t1".to_string(),
            messages: vec![queued("q2", "t1", "edited")],
        },
    );
    assert!(koko.composer.queue_pending.is_empty());
    assert_eq!(queue_texts(&koko), ["edited"]);
}

#[test]
fn pending_add_then_remove_shows_neither_on_stale_list() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.record_queue_pending(QueuePendingKind::Add, queued("q1", "t1", "one"), None, 0);
    koko.record_queue_pending(QueuePendingKind::Remove, queued("q1", "t1", "one"), None, 0);
    // List predating both: neither, and the remove must
    // not settle ahead of its add and let it reappear.
    fold_one(
        &mut koko,
        LinkEvent::QueueChanged {
            thread_id: "t1".to_string(),
            messages: Vec::new(),
        },
    );
    assert!(queue_ids(&koko).is_empty());
    assert_eq!(koko.composer.queue_pending.len(), 2);
    // Add landed, remove in flight: still hidden.
    fold_one(
        &mut koko,
        LinkEvent::QueueChanged {
            thread_id: "t1".to_string(),
            messages: vec![queued("q1", "t1", "one")],
        },
    );
    assert!(queue_ids(&koko).is_empty());
    assert_eq!(koko.composer.queue_pending.len(), 1);
    fold_one(
        &mut koko,
        LinkEvent::QueueChanged {
            thread_id: "t1".to_string(),
            messages: Vec::new(),
        },
    );
    assert!(koko.composer.queue_pending.is_empty());
}

#[test]
fn queue_add_failure_restores_text_to_draft() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.composer.drafts.insert(
        "thread:t1".to_string(),
        ComposerDraft {
            text: "typed since".to_string(),
            ..Default::default()
        },
    );
    koko.composer.queue.items = vec![queued("q1", "t1", "queued text")];
    koko.record_queue_pending(
        QueuePendingKind::Add,
        queued("q1", "t1", "queued text"),
        None,
        0,
    );
    fold_one(
        &mut koko,
        LinkEvent::QueueCallFailed {
            thread_id: "t1".to_string(),
            message_id: "q1".to_string(),
            message: "queue is full".to_string(),
        },
    );
    assert!(queue_ids(&koko).is_empty(), "ghost row removed");
    let draft = draft_text(&koko, "thread:t1");
    assert!(draft.contains("queued text"), "text saved: {draft:?}");
    assert!(draft.contains("typed since"), "newer draft kept: {draft:?}");
    assert_eq!(koko.composer.feedback, "queue is full");
    assert!(koko.composer.queue_pending.is_empty());
}

#[test]
fn queue_update_failure_restores_prior_and_edited_text() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.composer.queue.items = vec![queued("q2", "t1", "edited")];
    koko.record_queue_pending(
        QueuePendingKind::Update,
        queued("q2", "t1", "edited"),
        Some(queued("q2", "t1", "old")),
        0,
    );
    fold_one(
        &mut koko,
        LinkEvent::QueueCallFailed {
            thread_id: "t1".to_string(),
            message_id: "q2".to_string(),
            message: "nope".to_string(),
        },
    );
    assert_eq!(queue_texts(&koko), ["old"], "daemon row restored");
    assert!(
        draft_text(&koko, "thread:t1").contains("edited"),
        "edit not lost"
    );
    assert!(koko.composer.queue_pending.is_empty());
}

#[test]
fn queue_remove_failure_restores_row_in_place() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.composer.queue.items = vec![queued("q1", "t1", "one"), queued("q3", "t1", "three")];
    koko.record_queue_pending(QueuePendingKind::Remove, queued("q2", "t1", "two"), None, 1);
    fold_one(
        &mut koko,
        LinkEvent::QueueCallFailed {
            thread_id: "t1".to_string(),
            message_id: "q2".to_string(),
            message: "nope".to_string(),
        },
    );
    assert_eq!(queue_ids(&koko), ["q1", "q2", "q3"]);
    assert!(koko.composer.queue_pending.is_empty());
}

#[test]
fn queue_failure_while_away_saves_draft_not_tray() {
    let mut koko = Koko {
        selected_id: Some("t2".to_string()),
        ..Koko::default()
    };
    koko.composer.queue.items = vec![queued("qx", "t2", "open thread")];
    koko.composer.feedback = "keep".to_string();
    koko.record_queue_pending(
        QueuePendingKind::Add,
        queued("q1", "t1", "left behind"),
        None,
        0,
    );
    fold_one(
        &mut koko,
        LinkEvent::QueueCallFailed {
            thread_id: "t1".to_string(),
            message_id: "q1".to_string(),
            message: "stale banner".to_string(),
        },
    );
    assert_eq!(queue_ids(&koko), ["qx"], "open tray untouched");
    assert!(
        draft_text(&koko, "thread:t1").contains("left behind"),
        "text saved on its own thread"
    );
    assert_eq!(koko.composer.feedback, "keep", "no stale banner");
    assert!(koko.composer.queue_pending.is_empty());
}

#[test]
fn steer_overlay_suppresses_row_until_send_answer() {
    let mut koko = live_koko();
    koko.selected_id = Some("t1".to_string());
    koko.composer.queue.items = vec![queued("q1", "t1", "one")];
    let frames = koko.queue_steer(&Store::default(), "q1");
    assert!(!frames.is_empty());
    assert!(queue_ids(&koko).is_empty());
    assert_eq!(koko.composer.queue_pending.len(), 1);
    // A list issued before the steer landed still
    // carries the row; it must not reappear beside the
    // sending bubble.
    fold_one(
        &mut koko,
        LinkEvent::QueueChanged {
            thread_id: "t1".to_string(),
            messages: vec![queued("q1", "t1", "one")],
        },
    );
    assert!(queue_ids(&koko).is_empty());
    fold_one(
        &mut koko,
        LinkEvent::SendAccepted {
            thread_id: "t1".to_string(),
            message_id: "q1".to_string(),
            turn_id: String::new(),
            queued: false,
        },
    );
    assert!(koko.composer.queue_pending.is_empty(), "answer settles");
}

fn raw_event(kind: &str, body: serde_json::Value) -> koko_protocol::model::RawEvent {
    koko_protocol::model::RawEvent {
        seq: 1,
        thread_id: Some("t1".to_string()),
        at: None,
        kind: Some(kind.to_string()),
        body,
    }
}

#[test]
fn settings_panel_load_issues_once_and_parses_once() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    let first = koko.answer(&mut store, "settingsPanel", &[]).unwrap();
    assert!(matches!(first, Answer::Later(_)), "first ask reads");
    let second = koko.answer(&mut store, "settingsPanel", &[]).unwrap();
    assert!(
        matches!(second, Answer::Now(_)),
        "re-ask in flight answers from memory, no second read"
    );
    let persisted = r#"{"privacyMask":true,"iconSet":"kawaii"}"#;
    koko.parse(&mut store, "settingsPanel", &[], storage_outcome(persisted))
        .unwrap();
    assert!(koko.settings_panel.prefs_loaded);
    assert!(koko.settings_panel.privacy.enabled());
    assert_eq!(koko.settings_panel.icons.selected(), "kawaii");
    koko.parse(
        &mut store,
        "settingsPanel",
        &[],
        storage_outcome(r#"{"privacyMask":false,"iconSet":"anime"}"#),
    )
    .unwrap();
    assert!(
        koko.settings_panel.privacy.enabled(),
        "second parse must not reload over the load"
    );
    assert_eq!(koko.settings_panel.icons.selected(), "kawaii");
}

#[test]
fn settings_edits_before_load_win_and_persist_after_it() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.answer(&mut store, "settingsPanel", &[]).unwrap();
    // Edits while the read is in flight apply in
    // memory and owe the persist: writing now would
    // replace the file's not-yet-loaded fields.
    let answer = koko
        .answer(&mut store, "pickIconPack", &[Value::str("kawaii")])
        .unwrap();
    assert!(matches!(answer, Answer::Now(_)), "no write pre-load");
    assert!(koko.settings_panel.prefs_persist_owed);
    // The untouched mask still loads from the file;
    // the picked pack stands over the file's.
    let answer = koko
        .parse(
            &mut store,
            "settingsPanel",
            &[],
            storage_outcome(r#"{"privacyMask":true,"iconSet":"anime"}"#),
        )
        .unwrap();
    assert!(
        matches!(answer, Answer::Later(_)),
        "owed persist flushes from the load parse"
    );
    assert!(!koko.settings_panel.prefs_persist_owed);
    assert!(koko.settings_panel.privacy.enabled(), "untouched loads");
    assert_eq!(koko.settings_panel.icons.selected(), "kawaii");
    let answer = koko
        .parse(&mut store, "settingsPanel", &[], storage_outcome(""))
        .unwrap();
    assert!(matches!(answer, Answer::Now(_)), "write landed");
}

#[test]
fn settings_edit_returned_to_default_still_wins_over_file() {
    // Mask on then off, and the default pack picked,
    // before the load: values equal the defaults, but
    // the choices are newer than the file's.
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.answer(&mut store, "settingsPanel", &[]).unwrap();
    for next in [true, false] {
        koko.answer(&mut store, "setPrivacyMask", &[Value::Bool(next)])
            .unwrap();
    }
    koko.answer(&mut store, "pickIconPack", &[Value::str("anime")])
        .unwrap();
    koko.parse(
        &mut store,
        "settingsPanel",
        &[],
        storage_outcome(r#"{"privacyMask":true,"iconSet":"kawaii"}"#),
    )
    .unwrap();
    assert!(
        !koko.settings_panel.privacy.enabled(),
        "explicit off stands"
    );
    assert_eq!(koko.settings_panel.icons.selected(), "anime");
}

#[test]
fn settings_edit_before_any_ask_issues_the_read_not_a_write() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    let answer = koko
        .answer(&mut store, "setPrivacyMask", &[Value::Bool(true)])
        .unwrap();
    assert!(matches!(answer, Answer::Later(_)), "read issued");
    assert!(!koko.settings_panel.prefs_loaded);
    assert!(koko.settings_panel.prefs_persist_owed);
    // The read merges under the edit (mask stands, the
    // untouched pack loads), then the owed write goes.
    let answer = koko
        .parse(
            &mut store,
            "setPrivacyMask",
            &[],
            storage_outcome(r#"{"privacyMask":false,"iconSet":"kawaii"}"#),
        )
        .unwrap();
    assert!(matches!(answer, Answer::Later(_)), "owed write flushes");
    assert!(koko.settings_panel.privacy.enabled());
    assert_eq!(koko.settings_panel.icons.selected(), "kawaii");
    let answer = koko
        .parse(&mut store, "setPrivacyMask", &[], storage_outcome(""))
        .unwrap();
    assert!(matches!(answer, Answer::Now(_)), "write landed");
}

#[test]
fn queue_add_delivered_before_any_list_leaves_no_ghost() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.composer.queue.items = vec![queued("q1", "t1", "one")];
    koko.record_queue_pending(QueuePendingKind::Add, queued("q1", "t1", "one"), None, 0);
    // Delivered before any queue list or queued event
    // was seen: the delivery event settles the add.
    koko.fold_composer_event(&raw_event(
        "turn_started",
        json!({"kind": "turn_started", "message_id": "q1"}),
    ));
    assert!(queue_ids(&koko).is_empty());
    assert!(koko.composer.queue_pending.is_empty(), "delivery settles");
    fold_one(
        &mut koko,
        LinkEvent::QueueChanged {
            thread_id: "t1".to_string(),
            messages: Vec::new(),
        },
    );
    assert!(queue_ids(&koko).is_empty(), "no ghost overlay");

    // Removed daemon-side before any list: same.
    koko.composer.queue.items = vec![queued("q2", "t1", "two")];
    koko.record_queue_pending(QueuePendingKind::Add, queued("q2", "t1", "two"), None, 0);
    koko.fold_composer_event(&raw_event(
        "message_removed",
        json!({"kind": "message_removed", "message_id": "q2"}),
    ));
    assert!(koko.composer.queue_pending.is_empty(), "removal settles");
    fold_one(
        &mut koko,
        LinkEvent::QueueChanged {
            thread_id: "t1".to_string(),
            messages: Vec::new(),
        },
    );
    assert!(queue_ids(&koko).is_empty(), "no ghost overlay");
}

#[test]
fn failed_steer_row_stays_suppressed_until_bubble_resolved() {
    let mut koko = live_koko();
    koko.selected_id = Some("t1".to_string());
    koko.composer.queue.items = vec![queued("q1", "t1", "one")];
    assert!(!koko.queue_steer(&Store::default(), "q1").is_empty());
    fold_one(
        &mut koko,
        LinkEvent::SendFailed {
            thread_id: "t1".to_string(),
            message_id: "q1".to_string(),
            message: "steer refused".to_string(),
        },
    );
    assert_eq!(
        koko.composer.queue_pending.len(),
        1,
        "steer record stays as suppression"
    );
    // The daemon row is still queued: neither a list
    // nor a queued event returns it beside the
    // failed bubble.
    fold_one(
        &mut koko,
        LinkEvent::QueueChanged {
            thread_id: "t1".to_string(),
            messages: vec![queued("q1", "t1", "one")],
        },
    );
    assert!(queue_ids(&koko).is_empty(), "list keeps it hidden");
    koko.fold_composer_event(&raw_event(
        "message_queued",
        json!({"kind": "message_queued", "message": {
            "id": "q1", "thread_id": "t1",
            "message": {"parts": [{"type": "text", "text": "one"}]}
        }}),
    ));
    assert!(queue_ids(&koko).is_empty(), "event keeps it hidden");
    // Resolving the bubble into the draft ends the
    // suppression; the row returns on the next list.
    koko.edit_send("q1");
    assert!(koko.composer.queue_pending.is_empty());
    assert!(draft_text(&koko, "thread:t1").contains("one"));
    fold_one(
        &mut koko,
        LinkEvent::QueueChanged {
            thread_id: "t1".to_string(),
            messages: vec![queued("q1", "t1", "one")],
        },
    );
    assert_eq!(queue_ids(&koko), ["q1"], "row returns after edit");
}

#[test]
fn unwedge_keeps_standing_steer_suppression_only() {
    let mut koko = live_koko();
    koko.selected_id = Some("t1".to_string());
    koko.composer.queue.items = vec![queued("q1", "t1", "one")];
    assert!(!koko.queue_steer(&Store::default(), "q1").is_empty());
    koko.record_queue_pending(QueuePendingKind::Add, queued("q9", "t1", "nine"), None, 0);
    koko.unwedge_in_flight();
    assert_eq!(
        koko.composer.queue_pending.len(),
        1,
        "add clears, standing steer keeps suppressing"
    );
    assert_eq!(koko.composer.queue_pending[0].row.id, "q1");
    fold_one(
        &mut koko,
        LinkEvent::QueueChanged {
            thread_id: "t1".to_string(),
            messages: vec![queued("q1", "t1", "one")],
        },
    );
    assert!(queue_ids(&koko).is_empty(), "no row beside failed bubble");
}

fn raw_event_on(
    thread_id: &str,
    kind: &str,
    body: serde_json::Value,
) -> koko_protocol::model::RawEvent {
    koko_protocol::model::RawEvent {
        seq: 1,
        thread_id: Some(thread_id.to_string()),
        at: None,
        kind: Some(kind.to_string()),
        body,
    }
}

#[test]
fn queue_add_delivered_while_away_leaves_no_ghost() {
    let mut koko = Koko {
        selected_id: Some("t2".to_string()),
        ..Koko::default()
    };
    koko.composer.queue.items = vec![queued("qx", "t2", "open thread")];
    koko.record_queue_pending(QueuePendingKind::Add, queued("q1", "t1", "one"), None, 0);
    // Delivered while its thread is not open: the
    // delivery event still settles the add, and the
    // open tray is untouched.
    koko.fold_composer_event(&raw_event_on(
        "t1",
        "turn_started",
        json!({"kind": "turn_started", "message_id": "q1"}),
    ));
    assert!(koko.composer.queue_pending.is_empty(), "delivery settles");
    assert_eq!(queue_ids(&koko), ["qx"], "open tray untouched");
    // On return the empty list shows no ghost.
    koko.selected_id = Some("t1".to_string());
    koko.composer.queue.items.clear();
    fold_one(
        &mut koko,
        LinkEvent::QueueChanged {
            thread_id: "t1".to_string(),
            messages: Vec::new(),
        },
    );
    assert!(queue_ids(&koko).is_empty(), "no ghost overlay");

    // Removed daemon-side while away: same.
    koko.selected_id = Some("t2".to_string());
    koko.record_queue_pending(QueuePendingKind::Add, queued("q2", "t1", "two"), None, 0);
    koko.fold_composer_event(&raw_event_on(
        "t1",
        "message_removed",
        json!({"kind": "message_removed", "message_id": "q2"}),
    ));
    assert!(koko.composer.queue_pending.is_empty(), "removal settles");

    // Queued event while away settles the add too,
    // without painting the row into the open tray.
    koko.record_queue_pending(QueuePendingKind::Add, queued("q3", "t1", "three"), None, 0);
    koko.fold_composer_event(&raw_event_on(
        "t1",
        "message_queued",
        json!({"kind": "message_queued", "message": {
            "id": "q3", "thread_id": "t1",
            "message": {"parts": [{"type": "text", "text": "three"}]}
        }}),
    ));
    assert!(koko.composer.queue_pending.is_empty(), "queued settles");
    assert!(queue_ids(&koko).is_empty(), "open tray untouched");

    // Another thread's event naming a reused id
    // settles nothing.
    koko.record_queue_pending(QueuePendingKind::Add, queued("q4", "t1", "four"), None, 0);
    koko.fold_composer_event(&raw_event_on(
        "t9",
        "turn_started",
        json!({"kind": "turn_started", "message_id": "q4"}),
    ));
    assert_eq!(koko.composer.queue_pending.len(), 1, "bogus thread ignored");
}

#[test]
fn queue_list_while_away_settles_reflected_ops_only() {
    let mut koko = Koko {
        selected_id: Some("t2".to_string()),
        ..Koko::default()
    };
    koko.composer.queue.items = vec![queued("qx", "t2", "open thread")];
    koko.record_queue_pending(QueuePendingKind::Add, queued("q1", "t1", "one"), None, 0);
    koko.record_queue_pending(QueuePendingKind::Remove, queued("q2", "t1", "two"), None, 1);
    koko.record_queue_pending(QueuePendingKind::Add, queued("q3", "t1", "three"), None, 2);
    // A list answer landing after the switch away:
    // q1 listed and q2 gone reflect their ops; q3
    // absent may predate its add, so it stays.
    fold_one(
        &mut koko,
        LinkEvent::QueueChanged {
            thread_id: "t1".to_string(),
            messages: vec![queued("q1", "t1", "one")],
        },
    );
    assert_eq!(queue_ids(&koko), ["qx"], "open tray untouched");
    assert_eq!(koko.composer.queue_pending.len(), 1);
    assert_eq!(koko.composer.queue_pending[0].row.id, "q3");

    // A remove behind its own unsettled add never
    // settles first on an away list either.
    koko.record_queue_pending(QueuePendingKind::Add, queued("q4", "t1", "four"), None, 0);
    koko.record_queue_pending(
        QueuePendingKind::Remove,
        queued("q4", "t1", "four"),
        None,
        0,
    );
    fold_one(
        &mut koko,
        LinkEvent::QueueChanged {
            thread_id: "t1".to_string(),
            messages: Vec::new(),
        },
    );
    assert_eq!(
        koko.composer.queue_pending.len(),
        3,
        "add and its remove both stay recorded"
    );
}

#[test]
fn steer_fallback_while_away_records_overlay_not_tray() {
    let mut koko = live_koko();
    koko.selected_id = Some("t1".to_string());
    koko.composer.queue.items = vec![queued("q1", "t1", "one")];
    assert!(!koko.queue_steer(&Store::default(), "q1").is_empty());
    // Switch away; the open tray now shows t2's row.
    koko.selected_id = Some("t2".to_string());
    koko.composer.queue.items = vec![queued("qx", "t2", "open thread")];
    // The steer fell back to the queue while away:
    // the row must not land in t2's tray.
    fold_one(
        &mut koko,
        LinkEvent::SendAccepted {
            thread_id: "t1".to_string(),
            message_id: "q1".to_string(),
            turn_id: String::new(),
            queued: true,
        },
    );
    assert_eq!(queue_ids(&koko), ["qx"], "open tray untouched");
    assert_eq!(koko.composer.queue_pending.len(), 1, "fallback recorded");
    assert_eq!(koko.composer.queue_pending[0].kind, QueuePendingKind::Add);
    // On return a stale empty list still shows the
    // row, and the real list settles the record.
    koko.selected_id = Some("t1".to_string());
    koko.composer.queue.items.clear();
    fold_one(
        &mut koko,
        LinkEvent::QueueChanged {
            thread_id: "t1".to_string(),
            messages: Vec::new(),
        },
    );
    assert_eq!(queue_ids(&koko), ["q1"], "overlay shows fallback row");
    fold_one(
        &mut koko,
        LinkEvent::QueueChanged {
            thread_id: "t1".to_string(),
            messages: vec![queued("q1", "t1", "one")],
        },
    );
    assert_eq!(queue_ids(&koko), ["q1"]);
    assert!(koko.composer.queue_pending.is_empty(), "reflected settles");
}

#[test]
fn steer_delivered_while_away_settles_bubble_and_overlay() {
    let mut koko = live_koko();
    koko.selected_id = Some("t1".to_string());
    koko.composer.queue.items = vec![queued("q1", "t1", "one")];
    assert!(!koko.queue_steer(&Store::default(), "q1").is_empty());
    koko.selected_id = Some("t2".to_string());
    koko.composer.queue.items = vec![queued("qx", "t2", "open thread")];
    koko.fold_composer_event(&raw_event_on(
        "t1",
        "message_steered",
        json!({"kind": "message_steered", "message_id": "q1"}),
    ));
    assert!(koko.pending_sends.get("q1").is_none(), "bubble settled");
    assert!(koko.composer.queue_pending.is_empty(), "overlay settled");
    assert_eq!(queue_ids(&koko), ["qx"], "open tray untouched");
}

#[test]
fn queue_failure_rolls_back_only_its_own_thread() {
    // Queue ids are per-thread: a failure for t2's q1
    // must not roll back t1's q1 (tray row gone, text
    // dumped into t1's draft) just because t1 is open.
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.composer.queue.items = vec![queued("q1", "t1", "open row")];
    koko.composer.feedback = "keep".to_string();
    koko.record_queue_pending(
        QueuePendingKind::Add,
        queued("q1", "t1", "open row"),
        None,
        0,
    );
    koko.record_queue_pending(
        QueuePendingKind::Add,
        queued("q1", "t2", "away row"),
        None,
        0,
    );
    fold_one(
        &mut koko,
        LinkEvent::QueueCallFailed {
            thread_id: "t2".to_string(),
            message_id: "q1".to_string(),
            message: "away failed".to_string(),
        },
    );
    assert_eq!(queue_ids(&koko), ["q1"], "open tray untouched");
    assert_eq!(koko.composer.queue_pending.len(), 1, "only t2 settled");
    assert_eq!(koko.composer.queue_pending[0].row.thread_id, "t1");
    assert!(
        draft_text(&koko, "thread:t2").contains("away row"),
        "failed text saved on its own thread"
    );
    assert_eq!(draft_text(&koko, "thread:t1"), "", "no cross-thread draft");
    assert_eq!(koko.composer.feedback, "keep", "no stale banner");
    // A failure naming no thread settles nothing.
    fold_one(
        &mut koko,
        LinkEvent::QueueCallFailed {
            thread_id: "  ".to_string(),
            message_id: "q1".to_string(),
            message: "bogus".to_string(),
        },
    );
    assert_eq!(koko.composer.queue_pending.len(), 1, "blank thread ignored");
    assert_eq!(queue_ids(&koko), ["q1"]);
}

#[test]
fn send_answers_settle_only_their_threads_queue_ops() {
    let mut koko = live_koko();
    koko.selected_id = Some("t1".to_string());
    koko.composer.queue.items = vec![queued("q1", "t1", "one")];
    assert!(!koko.queue_steer(&Store::default(), "q1").is_empty());
    // A steer record for the same id on another thread
    // is a different message.
    koko.record_queue_pending(
        QueuePendingKind::Steer,
        queued("q1", "t2", "other"),
        None,
        0,
    );
    fold_one(
        &mut koko,
        LinkEvent::SendAccepted {
            thread_id: "t1".to_string(),
            message_id: "q1".to_string(),
            turn_id: String::new(),
            queued: false,
        },
    );
    assert_eq!(koko.composer.queue_pending.len(), 1, "only t1 settled");
    assert_eq!(koko.composer.queue_pending[0].row.thread_id, "t2");

    // Same for a failure: the bubble fails, its own
    // thread's add settles, the reused id elsewhere
    // stays recorded.
    koko.record_queue_pending(QueuePendingKind::Add, queued("q2", "t1", "two"), None, 0);
    koko.record_queue_pending(
        QueuePendingKind::Add,
        queued("q2", "t2", "other two"),
        None,
        0,
    );
    koko.pending_sends.add(koko_core::composer::PendingSend {
        message_id: "q2".to_string(),
        thread_id: "t1".to_string(),
        parts: vec![ContentPart::Text {
            text: "two".to_string(),
        }],
        state: koko_core::composer::PendingState::Sending,
        delivery: koko_core::composer::Delivery::Send,
        created_ms: 0,
    });
    fold_one(
        &mut koko,
        LinkEvent::SendFailed {
            thread_id: "t1".to_string(),
            message_id: "q2".to_string(),
            message: "refused".to_string(),
        },
    );
    let remaining: Vec<(&str, &str)> = koko
        .composer
        .queue_pending
        .iter()
        .map(|op| (op.row.thread_id.as_str(), op.row.id.as_str()))
        .collect();
    assert_eq!(remaining, [("t2", "q1"), ("t2", "q2")]);
    assert!(matches!(
        koko.pending_sends.get("q2").map(|send| &send.state),
        Some(koko_core::composer::PendingState::Failed { .. })
    ));

    // An answer with no bubble (expired since) scopes
    // to its own thread, and a blank thread scopes to
    // nothing.
    koko.pending_sends.remove("q1");
    fold_one(
        &mut koko,
        LinkEvent::SendAccepted {
            thread_id: "  ".to_string(),
            message_id: "q1".to_string(),
            turn_id: String::new(),
            queued: false,
        },
    );
    assert_eq!(koko.composer.queue_pending.len(), 2, "blank thread ignored");
    fold_one(
        &mut koko,
        LinkEvent::SendAccepted {
            thread_id: "t2".to_string(),
            message_id: "q1".to_string(),
            turn_id: String::new(),
            queued: false,
        },
    );
    assert_eq!(koko.composer.queue_pending.len(), 1, "t2 steer settled");
    assert_eq!(koko.composer.queue_pending[0].row.id, "q2");
}

#[test]
fn steer_suppression_and_unwedge_are_thread_scoped() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    // Only t2 has a steer record for q1: t1's queued
    // event for its own q1 still paints the row.
    koko.record_queue_pending(
        QueuePendingKind::Steer,
        queued("q1", "t2", "other"),
        None,
        0,
    );
    koko.fold_composer_event(&raw_event_on(
        "t1",
        "message_queued",
        json!({"kind": "message_queued", "message": {
            "id": "q1", "thread_id": "t1",
            "message": {"parts": [{"type": "text", "text": "one"}]}
        }}),
    ));
    assert_eq!(
        queue_ids(&koko),
        ["q1"],
        "other thread's steer hides nothing"
    );

    // Unwedge keeps a steer only for the standing
    // bubble's own (thread, id), not a reused id.
    koko.record_queue_pending(QueuePendingKind::Steer, queued("q9", "t1", "nine"), None, 0);
    koko.record_queue_pending(
        QueuePendingKind::Steer,
        queued("q9", "t2", "other nine"),
        None,
        0,
    );
    koko.pending_sends.add(koko_core::composer::PendingSend {
        message_id: "q9".to_string(),
        thread_id: "t2".to_string(),
        parts: vec![ContentPart::Text {
            text: "other nine".to_string(),
        }],
        state: koko_core::composer::PendingState::Sending,
        delivery: koko_core::composer::Delivery::Steer,
        created_ms: 0,
    });
    koko.unwedge_in_flight();
    assert_eq!(koko.composer.queue_pending.len(), 1, "only t2 steer stands");
    assert_eq!(koko.composer.queue_pending[0].row.thread_id, "t2");
    assert_eq!(koko.composer.queue_pending[0].row.id, "q9");
}
