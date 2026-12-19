//! Tests for shell row values (`shell_rows.rs`): the draft
//! Continue list, agent-kind derivation, selected-thread
//! archived fallback, and the Activity view's empty state.

use super::*;
use crate::shapes::ContractValue;

const FREE: &str = "00000000-0000-0000-0000-000000000001";

fn thread(id: &str, project_id: &str, updated_at: &str, last_seq: i64) -> ThreadSummary {
    serde_json::from_value(json!({
        "id": id,
        "project_id": project_id,
        "title": format!("Thread {id}"),
        "status": "idle",
        "updated_at": updated_at,
        "last_seq": last_seq,
        "provider": {"kind": "codex", "instance": "default"},
    }))
    .unwrap()
}

fn continue_ids(koko: &Koko) -> Vec<String> {
    Vec::<shapes::ContinueItem>::from_value(&koko.continue_value(&Store::default()))
        .unwrap()
        .into_iter()
        .map(|item| item.id)
        .collect()
}

#[test]
fn continue_value_top_three_newest_with_tie_breaks() {
    let mut koko = Koko {
        draft_project_id: Some("p1".to_string()),
        ..Default::default()
    };
    koko.threads = vec![
        thread("old", "p1", "2026-12-01T00:00:00Z", 9),
        thread("tie-b", "p1", "2026-12-10T00:00:00Z", 5),
        thread("tie-a", "p1", "2026-12-10T00:00:00Z", 5),
        thread("tie-seq", "p1", "2026-12-10T00:00:00Z", 8),
        thread("other-project", "p2", "2026-12-19T00:00:00Z", 99),
    ];
    // Newest first; equal timestamps break by last_seq, then id;
    // the fourth thread and the other project never appear.
    assert_eq!(continue_ids(&koko), ["tie-seq", "tie-a", "tie-b"]);
}

#[test]
fn continue_value_excludes_archived_children_and_names_untitled() {
    let mut archived = thread("archived", "p1", "2026-12-19T00:00:00Z", 9);
    archived.status = ThreadStatus::Archived;
    let mut child: ThreadSummary = serde_json::from_value(json!({
        "id": "child", "project_id": "p1", "title": "Child",
        "status": "idle", "updated_at": "2026-12-19T00:00:00Z",
        "subagent": {"parent": "t0"},
    }))
    .unwrap();
    child.last_seq = 9;
    let mut untitled = thread("untitled", "p1", "2026-12-18T00:00:00Z", 1);
    untitled.title = String::new();
    let koko = Koko {
        draft_project_id: Some("p1".to_string()),
        threads: vec![archived, child, untitled],
        ..Default::default()
    };
    let items =
        Vec::<shapes::ContinueItem>::from_value(&koko.continue_value(&Store::default())).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, "untitled");
    assert_eq!(items[0].title, "Untitled");
    assert_eq!(items[0].provider_kind, "codex");
}

#[test]
fn continue_value_free_chat_draft_lists_only_free_chats() {
    let koko = Koko {
        threads: vec![
            thread("free", FREE, "2026-12-10T00:00:00Z", 1),
            thread("project", "p1", "2026-12-19T00:00:00Z", 9),
        ],
        ..Default::default()
    };
    assert_eq!(continue_ids(&koko), ["free"]);
    // No threads at all is an empty list, not a placeholder row.
    assert!(continue_ids(&Koko::default()).is_empty());
}

#[test]
fn agent_kinds_dedupes_drops_empty_and_keeps_filter_agent() {
    let mut koko = Koko::default();
    let mut kinds = vec!["pi", "codex", "codex", "", "claude-code"];
    koko.threads = kinds
        .drain(..)
        .enumerate()
        .map(|(i, kind)| {
            let mut t = thread(&format!("t{i}"), "p1", "2026-12-10T00:00:00Z", 1);
            t.provider.kind = kind.to_string();
            t
        })
        .collect();
    // Ordered by display label: Claude Code, Codex, pi.
    assert_eq!(koko.agent_kinds(), ["claude-code", "codex", "pi"]);
    // The active filter agent stays listed even with no thread
    // using it, so the filter can be seen and cleared.
    koko.filter.agent = Some("cursor".to_string());
    assert_eq!(koko.agent_kinds(), ["claude-code", "codex", "cursor", "pi"]);
    let mut only_filter = Koko::default();
    only_filter.filter.agent = Some("codex".to_string());
    assert_eq!(only_filter.agent_kinds(), ["codex"]);
    assert!(Koko::default().agent_kinds().is_empty());
}

#[test]
fn selected_thread_falls_back_to_archived_selection() {
    let mut koko = Koko::default();
    assert!(koko.selected_thread().is_none());
    koko.selected_id = Some("gone".to_string());
    assert!(koko.selected_thread().is_none());
    // An archived thread opened from search resolves through the
    // archived slot; a different id does not.
    koko.shell.archived_selected = Some(thread("gone", "p1", "2026-12-10T00:00:00Z", 1));
    assert_eq!(koko.selected_thread().map(|t| t.id.as_str()), Some("gone"));
    koko.selected_id = Some("other".to_string());
    assert!(koko.selected_thread().is_none());
    // A live thread wins over the archived slot for the same id.
    koko.selected_id = Some("gone".to_string());
    let mut live = thread("gone", "p1", "2026-12-19T00:00:00Z", 2);
    live.title = "Live".to_string();
    koko.threads = vec![live];
    assert_eq!(
        koko.selected_thread().map(|t| t.title.as_str()),
        Some("Live")
    );
}

#[test]
fn activity_rows_value_empty_is_label_only() {
    let rows = Vec::<RowShape>::from_value(&Koko::default().activity_rows_value()).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].kind, "label");
    assert_eq!(rows[0].key, "__activity");
    assert_eq!(rows[0].title, "Activity");
}
