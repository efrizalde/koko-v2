//! Cleared-search invalidation and malformed-answer
//! settling: clearing a search issues no new ask for the
//! link to stale-drop against, so the in-flight answer
//! (or failure) must drop in the fold instead of
//! repopulating the cleared surface. A malformed
//! `secrets.target` verdict likewise settles like its
//! failure instead of defaulting `tracked` to false.

use super::*;
use crate::shell_ui::{RemovalForce, WorktreeBusy, WorktreeInspection, worktree_remove_enabled};
use koko_core::composer::SecretTargetCheck;

fn fold_one(koko: &mut Koko, event: LinkEvent) {
    koko.fold(&mut Store::default(), vec![event]);
}

fn notes_hits(id: &str) -> LinkEvent {
    LinkEvent::NotesSearch(Box::new(
        serde_json::from_value(json!({"results": [{"id": id, "snippet": "s"}]})).unwrap(),
    ))
}

#[test]
fn malformed_secret_target_settles_like_failure() {
    let known = SecretTargetCheck {
        exists: true,
        ignored: false,
        tracked: true,
        replaces: false,
    };
    let mut koko = Koko::default();
    koko.requests.secret_check = Some(known);
    // Missing, mistyped, or non-object verdicts name no
    // target state: the tracked verdict on file stays
    // (storing stays blocked) and the error surfaces,
    // exactly as the failure fold settles.
    for result in [
        json!({}),
        json!({"exists": true, "ignored": true, "tracked": "yes", "replaces": false}),
        json!({"exists": true, "ignored": true, "tracked": false}),
        json!(null),
    ] {
        koko.requests.error.clear();
        koko.requests_on_surface("secrets.target", &result);
        assert_eq!(koko.requests.secret_check, Some(known));
        assert!(koko.requests.secret_check.is_some_and(|c| c.blocked()));
        assert!(!koko.requests.error.is_empty());
    }
    // A well-formed verdict still folds over the known one.
    koko.requests_on_surface(
        "secrets.target",
        &json!({"exists": true, "ignored": true, "tracked": false, "replaces": true}),
    );
    assert!(
        koko.requests
            .secret_check
            .is_some_and(|c| !c.blocked() && c.replaces)
    );
}

#[test]
fn cleared_note_search_drops_in_flight_answer_and_failure() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.answer_m8(&mut store, "noteSearch", &[Value::str("rent")]);
    koko.answer_m8(&mut store, "noteSearch", &[Value::str("")]);
    assert!(koko.m8_note_search.is_empty());
    // The cleared query's answer repopulates nothing and
    // clears no error raised since.
    koko.m8_error = "later".to_string();
    fold_one(&mut koko, notes_hits("n1"));
    assert!(koko.m8_note_search.is_empty());
    assert_eq!(koko.m8_error, "later");
    // Its failure likewise paints no error. (Re-clear to
    // re-arm: the answer above consumed the invalidation.)
    koko.answer_m8(&mut store, "noteSearch", &[Value::str("rent")]);
    koko.answer_m8(&mut store, "noteSearch", &[Value::str("  ")]);
    fold_one(
        &mut koko,
        LinkEvent::M8CallFailed {
            method: "notes.search".to_string(),
            message: "boom".to_string(),
        },
    );
    assert_eq!(koko.m8_error, "later");
    // A retyped query's own answer folds as before.
    koko.answer_m8(&mut store, "noteSearch", &[Value::str("rent")]);
    fold_one(&mut koko, notes_hits("n2"));
    assert_eq!(koko.m8_note_search.len(), 1);
    assert_eq!(koko.m8_note_search[0].id, "n2");
    assert!(!koko.m8_note_search_pending);
}

#[test]
fn cleared_palette_search_drops_in_flight_answer_and_failure() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    let page = |cursor: Option<&str>| {
        LinkEvent::HistorySearch(Box::new(
            serde_json::from_value(json!({
                "threads": [{"thread": {
                    "id": "t1", "project_id": "p1",
                    "title": "t1", "status": "idle"
                }}],
                "next_cursor": cursor,
            }))
            .unwrap(),
        ))
    };
    koko.answer_m8(&mut store, "setSearch", &[Value::str("bug")]);
    koko.answer_m8(&mut store, "setSearch", &[Value::str("")]);
    fold_one(&mut koko, page(Some("c1")));
    assert!(koko.search_results.is_empty());
    assert_eq!(koko.search_cursor, None);
    // The cleared query's failure paints no error either.
    koko.answer_m8(&mut store, "setSearch", &[Value::str("bug")]);
    koko.answer_m8(&mut store, "setSearch", &[Value::str("")]);
    fold_one(
        &mut koko,
        LinkEvent::M8CallFailed {
            method: "threads.search".to_string(),
            message: "boom".to_string(),
        },
    );
    assert!(koko.m8_error.is_empty());
    // A fresh query's answer folds (offline here, so the
    // ask is dropped unsent; the fold still accepts it
    // once the invalidation is spent).
    koko.answer_m8(&mut store, "setSearch", &[Value::str("bug")]);
    fold_one(&mut koko, page(Some("c2")));
    assert_eq!(koko.search_results.len(), 1);
    assert_eq!(koko.search_cursor.as_deref(), Some("c2"));
}

#[test]
fn cleared_find_drops_in_flight_answer_and_failure() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.shell.find.thread_id = "t1".to_string();
    let find = |hits: serde_json::Value| LinkEvent::ThreadFind {
        thread_id: "t1".to_string(),
        result: Box::new(
            serde_json::from_value(json!({
                "hits": hits, "truncated": false, "through_seq": 0
            }))
            .unwrap(),
        ),
    };
    let hit = json!([{
        "seq": 1, "part": "message", "item_id": "m1",
        "offset": 0, "length": 3, "snippet": "bug"
    }]);
    koko.shell_find_edit("bug");
    koko.shell_find_edit("");
    fold_one(&mut koko, find(hit.clone()));
    assert!(koko.shell.find.state.hits.is_empty());
    assert!(!koko.shell.find.state.loading);
    // The cleared query's failure sets no error line.
    koko.shell_find_edit("bug");
    koko.shell_find_edit("");
    fold_one(
        &mut koko,
        LinkEvent::M8CallFailed {
            method: "threads.find".to_string(),
            message: "boom".to_string(),
        },
    );
    assert!(koko.shell.find.state.error.is_none());
    // A retyped query's answer folds as before.
    koko.shell_find_edit("bug");
    fold_one(&mut koko, find(hit));
    assert_eq!(koko.shell.find.state.hits.len(), 1);
}

#[test]
fn malformed_worktree_blockers_block_removal() {
    // Present but unreadable blockers are blockers this
    // build cannot read, not none: removal stays off
    // even with force, on an otherwise clean inspection.
    let inspection = WorktreeInspection::from_json(&json!({
        "path": "/wt", "branch": "b", "exists": true,
        "clean": true, "merged": true, "blockers": "in use"
    }));
    assert_eq!(inspection.blockers.len(), 1);
    assert!(!worktree_remove_enabled(
        Some(&inspection),
        RemovalForce::Force,
        WorktreeBusy::Idle
    ));
    // Absent or well-formed blockers decode as before.
    let clean = WorktreeInspection::from_json(&json!({
        "path": "/wt", "branch": "b", "exists": true,
        "clean": true, "merged": true
    }));
    assert!(clean.blockers.is_empty());
    assert!(worktree_remove_enabled(
        Some(&clean),
        RemovalForce::Guarded,
        WorktreeBusy::Idle
    ));
}
