//! Malformed daemon-info/activity/reclaim/worktree
//! answers and padded raw events: an answer naming no
//! counter zeroed the Background counters, one naming
//! no version/host/features blanked About and unhid ACP,
//! a reclaim naming no freed count claimed "Freed 0 B",
//! a refused worktree measure read "Measuring…" for the
//! session and a refused clean looked ignored, a clean
//! naming neither freed nor removed claimed "Nothing to
//! remove", and the attention fold matched the raw
//! event's thread id/kind verbatim where the transcript
//! and composer folds canonicalize (padded spellings
//! dropped toasts/unread, left resolved approvals'
//! sticky toasts up, and wedged the handoff dialog).
//! Each now keeps its cache under a problem line,
//! settles like its failure, or folds canonically.

use super::*;
use crate::settings_ui::StoragePhase;

fn thread(id: &str) -> ThreadSummary {
    serde_json::from_value(json!({"id": id, "title": "T", "project_id": "p1"})).unwrap()
}

fn event(thread_id: &str, kind: &str, body: serde_json::Value) -> koko_protocol::model::RawEvent {
    koko_protocol::model::RawEvent {
        seq: 7,
        thread_id: Some(thread_id.to_string()),
        at: None,
        kind: Some(kind.to_string()),
        body,
    }
}

#[test]
fn activity_answer_naming_no_counter_keeps_the_cache() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_surface_event(
        &mut store,
        "settings.activity",
        &json!({"agents_running": 2, "idle_kept_warm": 1, "shells_open": 3, "clients_connected": 1}),
    );
    assert!(koko.settings_page.activity_problem.is_empty());
    // Naming no counter is not an idle daemon.
    for junk in [json!({}), json!([]), json!({"agents_running": "two"})] {
        koko.settings_surface_event(&mut store, "settings.activity", &junk);
        let activity = koko.settings_page.activity.as_ref().unwrap();
        assert_eq!(activity["agents_running"], 2, "{junk}");
        assert_eq!(activity["shells_open"], 3, "{junk}");
        assert!(!koko.settings_page.activity_problem.is_empty(), "{junk}");
    }
    // A partial answer settles only the counters it
    // names; the rest keep the reading shown.
    koko.settings_surface_event(
        &mut store,
        "settings.activity",
        &json!({"agents_running": 0}),
    );
    let activity = koko.settings_page.activity.as_ref().unwrap();
    assert_eq!(activity["agents_running"], 0);
    assert_eq!(activity["shells_open"], 3);
    assert!(koko.settings_page.activity_problem.is_empty());
    // A refused read keeps the cache under the problem
    // instead of folding nowhere.
    koko.settings_surface_failed(&mut store, "settings.activity", "daemon busy");
    assert_eq!(koko.settings_page.activity_problem, "daemon busy");
    assert_eq!(
        koko.settings_page.activity.as_ref().unwrap()["shells_open"],
        3
    );
}

#[test]
fn daemon_info_answer_naming_nothing_keeps_the_cache() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_surface_event(
        &mut store,
        "settings.daemon.info",
        &json!({"version": "0.1.6", "hostname": "box", "features": []}),
    );
    assert!(koko.settings_page.daemon_info_problem.is_empty());
    // No version/host/features is not a daemon with
    // none: it blanked About and unhid ACP.
    for junk in [json!({}), json!("nope"), json!({"version": "  "})] {
        koko.settings_surface_event(&mut store, "settings.daemon.info", &junk);
        let info = koko.settings_page.daemon_info.as_ref().unwrap();
        assert_eq!(info["version"], "0.1.6", "{junk}");
        assert!(!koko.settings_page.daemon_info_problem.is_empty(), "{junk}");
    }
    // A feature list alone is a readable answer.
    koko.settings_surface_event(
        &mut store,
        "settings.daemon.info",
        &json!({"features": ["acp.agents.v1"]}),
    );
    assert!(koko.settings_page.daemon_info_problem.is_empty());
    // A refused read surfaces instead of folding nowhere.
    koko.settings_surface_failed(&mut store, "settings.daemon.info", "timed out");
    assert_eq!(koko.settings_page.daemon_info_problem, "timed out");
    assert!(koko.settings_page.daemon_info.is_some());
}

#[test]
fn reclaim_answer_naming_no_freed_count_settles_failed() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_page.storage_phase = StoragePhase::Reclaiming;
    koko.settings_page.freed_bytes = 99;
    // No freed count is not "Freed 0 B".
    for junk in [json!({}), json!({"freed_bytes": "lots"})] {
        koko.settings_page.storage_phase = StoragePhase::Reclaiming;
        koko.settings_surface_event(&mut store, "settings.storage.reclaim", &junk);
        assert_eq!(
            koko.settings_page.storage_phase,
            StoragePhase::Failed,
            "{junk}"
        );
        assert_eq!(koko.settings_page.freed_bytes, 99, "{junk}");
    }
    koko.settings_surface_event(
        &mut store,
        "settings.storage.reclaim",
        &json!({"freed_bytes": 0}),
    );
    assert_eq!(koko.settings_page.storage_phase, StoragePhase::Done);
    assert_eq!(koko.settings_page.freed_bytes, 0);
}

#[test]
fn worktree_measure_and_clean_failures_settle_their_row() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    // A refused measure must not read "Measuring…"
    // for the session.
    let tag = koko.tagged_surface("settings.worktree.usage:/wt/a");
    koko.settings_surface_failed(&mut store, &tag, "gone");
    assert_eq!(
        koko.settings_page
            .worktree_usage
            .get("/wt/a")
            .map(String::as_str),
        Some("Size unknown")
    );
    // A refused clean says why on its row.
    let tag = koko.tagged_surface("settings.worktree.clean:/wt/a");
    koko.settings_surface_failed(&mut store, &tag, "still in use");
    let line = koko.settings_page.worktree_clean.get("/wt/a").unwrap();
    assert!(line.contains("still in use"), "{line}");
    // An untagged failure names no row: nothing paints.
    koko.settings_surface_failed(&mut store, "settings.worktree.usage", "gone");
    koko.settings_surface_failed(&mut store, "settings.worktree.clean", "gone");
    assert_eq!(koko.settings_page.worktree_usage.len(), 1);
    assert_eq!(koko.settings_page.worktree_clean.len(), 1);
}

#[test]
fn worktree_clean_answer_naming_nothing_is_unreadable() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    let tag = koko.tagged_surface("settings.worktree.clean:/wt/a");
    koko.settings_surface_event(&mut store, &tag, &json!({"path": "/wt/a"}));
    let line = koko.settings_page.worktree_clean.get("/wt/a").unwrap();
    assert!(!line.contains("Nothing to remove"), "{line}");
    // A readable empty clean still says so.
    let tag = koko.tagged_surface("settings.worktree.clean:/wt/a");
    koko.settings_surface_event(
        &mut store,
        &tag,
        &json!({"path": "/wt/a", "freed_bytes": 0, "removed": false}),
    );
    assert_eq!(
        koko.settings_page
            .worktree_clean
            .get("/wt/a")
            .map(String::as_str),
        Some("Nothing to remove.")
    );
}

#[test]
fn padded_event_thread_and_kind_fold_like_the_transcript() {
    let mut koko = Koko {
        threads: vec![thread("t1")],
        ..Default::default()
    };
    koko.shell.window_focused = false;
    // Padded thread id and kind: the finished turn still
    // marks unread and toasts.
    koko.shell_on_event(
        &Store::default(),
        &event(
            " t1 ",
            " turn_completed ",
            json!({"stop_reason": "completed"}),
        ),
    );
    assert!(koko.unread.contains("t1"));
    assert_eq!(koko.shell.toasts.len(), 1);
    assert_eq!(koko.shell.toasts[0].thread_id.as_deref(), Some("t1"));
    // A padded resolution withdraws the sticky approval
    // toast instead of leaving it up.
    koko.shell.toasts[0].kind = shell_ui::ToastKind::Approval;
    koko.shell_on_event(
        &Store::default(),
        &event(" t1 ", "approval_resolved", json!({})),
    );
    assert!(koko.shell.toasts.is_empty());
    // A blank thread id names no thread.
    koko.shell_on_event(
        &Store::default(),
        &event("  ", "turn_completed", json!({"stop_reason": "completed"})),
    );
    assert!(koko.shell.toasts.is_empty());
}

#[test]
fn padded_handoff_event_closes_the_dialog() {
    let mut koko = Koko::default();
    koko.shell.handoff = Some(shell_ui::HandoffUi {
        thread_id: "t1".to_string(),
        sending: true,
        error: String::new(),
    });
    koko.shell.pending_handoff_thread = Some("t2".to_string());
    koko.shell_on_event(
        &Store::default(),
        &event(" t2 ", " thread_created ", json!({})),
    );
    assert!(koko.shell.pending_handoff_thread.is_none());
    assert!(koko.shell.handoff.is_none(), "dialog closed on success");
    assert_eq!(koko.selected_id.as_deref(), Some("t2"));
}
