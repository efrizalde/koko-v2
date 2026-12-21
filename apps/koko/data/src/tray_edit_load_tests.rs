//! Queue-tray / edit-restore / composer-load settling:
//! restoring a failed send (or a queued message) replaced
//! whatever draft was open, tray mutations applied locally
//! while offline and resurrected (or duplicated) on the
//! reconnect queue list, and the persisted composer state
//! load could clobber edits made while its read was in
//! flight — or be clobbered by a persist tick before it
//! landed.

use super::*;
use koko_core::composer::{ComposerDraft, Delivery, PendingSend, PendingState};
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

fn draft(koko: &mut Koko, key: &str, text: &str) {
    koko.composer.drafts.insert(
        key.to_string(),
        ComposerDraft {
            text: text.to_string(),
            ..Default::default()
        },
    );
}

fn draft_text(koko: &Koko, key: &str) -> String {
    koko.composer
        .drafts
        .get(key)
        .map_or_else(String::new, |d| d.text.clone())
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

fn failed_send(koko: &mut Koko, id: &str, thread_id: &str, text: &str) {
    koko.pending_sends.add(PendingSend {
        message_id: id.to_string(),
        thread_id: thread_id.to_string(),
        parts: vec![ContentPart::Text {
            text: text.to_string(),
        }],
        state: PendingState::Failed {
            message: "boom".to_string(),
        },
        delivery: Delivery::Send,
        created_ms: 0,
    });
}

#[test]
fn edit_send_merges_into_its_own_thread_draft() {
    // The failed bubble belongs to t1; the open surface is
    // t2 with its own draft, and t1 already has a newer one.
    let mut koko = Koko {
        selected_id: Some("t2".to_string()),
        ..Koko::default()
    };
    draft(&mut koko, "thread:t1", "newer t1 draft");
    draft(&mut koko, "thread:t2", "open draft");
    failed_send(&mut koko, "m1", "t1", "failed message");
    let rev = koko.composer.restore_rev;
    koko.edit_send("m1");
    assert!(koko.pending_sends.get("m1").is_none());
    let t1 = draft_text(&koko, "thread:t1");
    assert!(t1.contains("failed message"), "restored: {t1:?}");
    assert!(t1.contains("newer t1 draft"), "kept: {t1:?}");
    assert_eq!(draft_text(&koko, "thread:t2"), "open draft");
    assert_eq!(koko.composer.restore_rev, rev, "editor not repainted");
}

#[test]
fn queue_edit_merges_keeps_draft_and_refuses_other_thread() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    draft(&mut koko, "thread:t1", "work in progress");
    koko.composer.queue.items = vec![
        queued("q1", "t1", "queued text"),
        queued("q2", "t2", "other thread"),
    ];
    koko.queue_edit("q2");
    assert_eq!(koko.composer.queue.editing, None, "stale tray row");
    assert_eq!(draft_text(&koko, "thread:t1"), "work in progress");

    koko.queue_edit("q1");
    assert_eq!(koko.composer.queue.editing.as_deref(), Some("q1"));
    let text = draft_text(&koko, "thread:t1");
    assert!(text.contains("queued text"), "loaded: {text:?}");
    assert!(text.contains("work in progress"), "kept: {text:?}");

    // Editing the same row again must not merge it twice.
    koko.queue_edit("q1");
    assert_eq!(draft_text(&koko, "thread:t1"), text);
}

#[test]
fn queue_tray_clears_on_draft_surface() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.composer.queue.items = vec![queued("q1", "t1", "queued")];
    koko.composer.queue.editing = Some("q1".to_string());
    koko.selected_id = None;
    let _ = koko.on_surface_changed();
    assert!(
        koko.composer.queue.items.is_empty(),
        "tray belongs to the open thread only"
    );
    assert_eq!(koko.composer.queue.editing, None);
}

#[test]
fn queue_send_with_ghost_editing_falls_through() {
    // The edited row was delivered/removed elsewhere while
    // the draft was open: sending must send the text as a
    // new message, not clear the draft into nothing (or
    // resurrect the row through queue_update).
    let mut koko = live_koko();
    koko.selected_id = Some("t1".to_string());
    draft(&mut koko, "thread:t1", "edited text");
    koko.composer.queue.editing = Some("ghost".to_string());
    let frames = koko.composer_send(&Store::default(), SendMode::Normal);
    assert_eq!(koko.composer.queue.editing, None);
    assert!(koko.composer.queue.items.is_empty(), "no resurrection");
    assert_eq!(koko.pending_sends.sends.len(), 1, "sent as new");
    assert!(!frames.is_empty());
}

#[test]
fn offline_queue_remove_and_steer_refuse() {
    // The frame would drop unsent: applying locally makes
    // the row resurrect on the reconnect queue list, and a
    // steer additionally leaves a failed bubble beside the
    // resurrected row (retry would duplicate it).
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    assert!(!koko.link.is_live());
    koko.composer.queue.items = vec![queued("q1", "t1", "one"), queued("q2", "t1", "two")];
    assert!(koko.queue_remove("q1").is_empty());
    assert_eq!(koko.composer.queue.items.len(), 2, "remove refused");
    assert!(!koko.composer.feedback.is_empty(), "refusal is named");
    assert!(koko.queue_steer(&Store::default(), "q2").is_empty());
    assert_eq!(koko.composer.queue.items.len(), 2, "steer refused");
    assert!(koko.pending_sends.sends.is_empty(), "no phantom bubble");
}

#[test]
fn offline_retry_keeps_the_failed_bubble() {
    let mut koko = Koko::default();
    assert!(!koko.link.is_live());
    failed_send(&mut koko, "m1", "t1", "hello");
    assert!(koko.retry_send(&Store::default(), "m1").is_empty());
    assert!(
        matches!(
            koko.pending_sends.get("m1").map(|s| &s.state),
            Some(PendingState::Failed { .. })
        ),
        "retry frame would drop; bubble must stay retryable"
    );
}

#[test]
fn load_merges_state_changed_while_read_in_flight() {
    let mut koko = Koko::default();
    draft(&mut koko, "thread:t1", "typed meanwhile");
    koko.composer.favorites = vec!["codex:new".to_string()];
    koko.composer.recents = vec!["codex:new".to_string()];
    koko.load_composer_state(
        r#"{
            "drafts": {
                "thread:t1": {"text": "persisted old"},
                "thread:t2": {"text": "persisted other"}
            },
            "stash": [{"id": "s1", "at": "", "text": "stashed"}],
            "favorites": ["codex:old", "codex:new"],
            "recents": ["codex:old"]
        }"#,
    );
    assert_eq!(draft_text(&koko, "thread:t1"), "typed meanwhile");
    assert_eq!(draft_text(&koko, "thread:t2"), "persisted other");
    assert_eq!(
        koko.composer.favorites,
        ["codex:new", "codex:old"],
        "union, current first"
    );
    assert_eq!(koko.composer.recents, ["codex:new", "codex:old"]);
    assert_eq!(koko.composer.stash.entries().len(), 1);
}

#[test]
fn persist_tick_waits_for_the_load() {
    // Writing before the read lands would replace the file
    // with the not-yet-loaded (empty) state.
    let mut koko = Koko::default();
    koko.composer.persist_dirty = true;
    koko.composer.last_persist_ms = -1000.0;
    assert!(koko.composer_tick(&Store::default()).is_none());
    assert!(koko.composer.persist_dirty, "still owed after load");
    koko.composer.loaded = true;
    assert!(koko.composer_tick(&Store::default()).is_some());
    assert!(!koko.composer.persist_dirty);
}

#[test]
fn second_load_parse_does_not_reload_over_edits() {
    // Two composerState asks before the first read lands
    // issue two reads; the second parse must not reload
    // the file over edits made after the first.
    let mut koko = Koko::default();
    let outcome = |text: &str| {
        Outcome::Storage(
            json!({ "base64": base64_encode(text.as_bytes()), "ok": true })
                .to_string()
                .into_bytes(),
        )
    };
    let persisted = r#"{"drafts": {"thread:t1": {"text": "persisted"}}}"#;
    koko.composer_parse(&mut Store::default(), "composerState", outcome(persisted))
        .unwrap();
    assert_eq!(draft_text(&koko, "thread:t1"), "persisted");
    draft(&mut koko, "thread:t1", "edited after load");
    koko.composer_parse(&mut Store::default(), "composerState", outcome(persisted))
        .unwrap();
    assert_eq!(draft_text(&koko, "thread:t1"), "edited after load");
}
