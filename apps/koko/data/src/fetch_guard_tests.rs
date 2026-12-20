//! Tests for fetch guards and row details that had no
//! coverage: ticket URL derivation (`link_state.rs`), the
//! git-graph fetch/load-more guards (`m8_rows.rs`,
//! `dock_rows.rs`), scan-group gating (`m8_roots.rs`), and
//! populated activity/export/run/map rows.

use super::*;
use crate::shapes::ContractValue;

fn endpoint(ws_url: &str) -> Endpoint {
    Endpoint {
        ws_url: ws_url.to_string(),
        token: "tok".to_string(),
    }
}

fn project(id: &str, name: &str, path: &str, kind: &str) -> koko_protocol::projects::ProjectDetail {
    serde_json::from_value(json!({
        "id": id, "name": name, "path": path, "kind": kind
    }))
    .unwrap()
}

#[test]
fn ticket_request_keeps_ws_mount_prefix() {
    // A daemon mounted under a `/ws` path prefix serves its
    // socket at `/ws/ws`; the ticket POST belongs under the
    // same prefix, not at the host root. Stripping every
    // trailing `/ws` (the old spelling) posted to `/session`.
    let mut koko = Koko {
        endpoint: Some(endpoint("ws://host.example/ws/ws")),
        ..Koko::default()
    };
    let request = koko.ticket_request(&Store::default(), 0).unwrap();
    assert_eq!(request.url, "http://host.example/ws/session");
}

#[test]
fn ticket_request_swaps_scheme_and_marks_connecting() {
    for (ws_url, session_url) in [
        ("ws://127.0.0.1:4173/ws", "http://127.0.0.1:4173/session"),
        (
            "wss://studio.example.com:4173/ws",
            "https://studio.example.com:4173/session",
        ),
        // No socket segment at all: the base stands as-is.
        ("ws://host.example", "http://host.example/session"),
    ] {
        let mut koko = Koko {
            endpoint: Some(endpoint(ws_url)),
            ..Koko::default()
        };
        let request = koko.ticket_request(&Store::default(), 0).unwrap();
        assert_eq!(request.url, session_url, "{ws_url}");
        assert_eq!(koko.connection, ConnectionState::Connecting);
    }
}

#[test]
fn git_graph_fetch_without_thread_clears_loading_and_sends_nothing() {
    let mut koko = Koko {
        git_graph_loading: true,
        git_graph_error: "stale".to_string(),
        ..Koko::default()
    };
    assert!(koko.git_graph_fetch().is_empty());
    assert!(!koko.git_graph_loading, "no fetch, no spinner");
    // The guard does not clear a shown error or record paging
    // for a thread that does not exist.
    assert_eq!(koko.git_graph_error, "stale");
    assert!(koko.m8.git_log_paging.params.is_none());
}

#[test]
fn git_graph_fetch_offline_clears_loading_and_records_no_paging() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        git_graph_loading: true,
        git_graph_query: "fix".to_string(),
        ..Koko::default()
    };
    // The link never went live, so no frame can leave; the
    // search must not be recorded as paging either, or the
    // footer would offer to page a fetch that never ran.
    assert!(koko.git_graph_fetch().is_empty());
    assert!(!koko.git_graph_loading);
    assert!(koko.m8.git_log_paging.params.is_none());
    assert!(!koko.git_graph_can_load_more());
}

#[test]
fn git_graph_load_more_offline_keeps_affordance_and_error() {
    let page = koko_protocol::projects::GitLogResult {
        commits: vec![koko_protocol::projects::GitLogEntry {
            hash: "a".to_string(),
            ..Default::default()
        }],
        branch: Some("main".to_string()),
        has_more: true,
    };
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        git_graph_error: "page failed".to_string(),
        ..Koko::default()
    };
    koko.m8
        .begin_git_log(projects::git_log_params("t1", ""))
        .unwrap();
    koko.m8.fold_git_log("t1".to_string(), page);
    assert!(koko.git_graph_can_load_more());
    // Offline: nothing sends, and the affordance plus the
    // shown error survive for the retry once live again.
    assert!(koko.git_graph_load_more().is_empty());
    assert!(!koko.git_graph_loading);
    assert_eq!(koko.git_graph_error, "page failed");
    assert!(koko.git_graph_can_load_more());
}

#[test]
fn request_git_log_guards_record_no_paging() {
    let mut store = Store::default();
    // No selected thread.
    let mut koko = Koko::default();
    koko.request_git_log(&mut store);
    assert!(koko.m8.git_log_paging.params.is_none());
    // Selected but the link is not live: the dock fetch must
    // not record its unsearched params over the graph's.
    koko.selected_id = Some("t1".to_string());
    koko.request_git_log(&mut store);
    assert!(koko.m8.git_log_paging.params.is_none());
    assert!(koko.m8.git_log.is_none());
}

#[test]
fn scan_group_project_trailing_slash_and_gates() {
    let scan = |path: &str| -> koko_protocol::projects::ProjectsScanReposResult {
        serde_json::from_value(json!({
            "path": path, "name": "group", "is_git": false,
            "candidates": [{"path": "api", "name": "api"},
                           {"path": "web", "name": "web"}]
        }))
        .unwrap()
    };
    let mut koko = Koko::default();
    koko.m8_editor.kind = "roots".to_string();
    koko.m8_editor.id = "p1".to_string();
    koko.m8.projects = vec![project("p1", "group", "/home/u/group/", "group")];
    // Trailing slashes on either side still name the same
    // folder, so member selection opens for the group.
    koko.m8_scan = Some(scan("/home/u/group"));
    assert_eq!(koko.scan_group_project().map(|p| p.id.as_str()), Some("p1"));
    koko.m8_scan = Some(scan("/home/u/group/"));
    assert!(koko.scan_group_project().is_some());
    // A different folder, a single project, or a closed
    // editor never qualifies.
    koko.m8_scan = Some(scan("/home/u/other"));
    assert!(koko.scan_group_project().is_none());
    koko.m8_scan = Some(scan("/home/u/group"));
    koko.m8.projects = vec![project("p1", "group", "/home/u/group", "single")];
    assert!(koko.scan_group_project().is_none());
    koko.m8.projects = vec![project("p1", "group", "/home/u/group", "group")];
    koko.m8_editor.kind = String::new();
    assert!(koko.scan_group_project().is_none());
    koko.m8_editor.kind = "roots".to_string();
    koko.m8_scan = None;
    assert!(koko.scan_group_project().is_none());
}

#[test]
fn tidy_project_name_falls_back_to_id_and_empty() {
    let mut koko = Koko::default();
    assert_eq!(koko.tidy_project_name(), "");
    // An offer for a project outside the loaded list names
    // the id rather than guessing or blanking.
    koko.m8_tidy_project = "p9".to_string();
    assert_eq!(koko.tidy_project_name(), "p9");
    koko.m8.projects = vec![project("p9", "Studio", "/home/u/studio", "single")];
    assert_eq!(koko.tidy_project_name(), "Studio");
}

#[test]
fn activity_rows_mark_snoozed_indefinite_older_and_project_name() {
    let mut koko = Koko::default();
    koko.m8.projects = vec![project("p1", "Studio", "/home/u/studio", "single")];
    koko.threads = vec![
        serde_json::from_value(json!({
            "id": "t1", "project_id": "p1", "title": "Nap",
            "status": "idle", "updated_at": "2026-12-19T00:00:00Z",
            "older_at": "2026-12-19T01:00:00Z",
            "provider": {"kind": "codex", "instance": "default"}
        }))
        .unwrap(),
        serde_json::from_value(json!({
            "id": "t2", "project_id": "p1", "title": "Awake",
            "status": "idle", "updated_at": "2026-12-19T02:00:00Z",
            "provider": {"kind": "codex", "instance": "default"}
        }))
        .unwrap(),
    ];
    // Indefinite snooze carries no deadline, so the row's
    // snoozed flag comes from the org overlay alone.
    koko.m8.org.insert(
        "t1".to_string(),
        serde_json::from_value(json!({
            "id": "t1", "snoozed_indefinitely": true, "tags": ["later"]
        }))
        .unwrap(),
    );
    let rows = Vec::<RowShape>::from_value(&koko.activity_rows_value()).unwrap();
    let nap = rows.iter().find(|r| r.id == "t1").unwrap();
    assert!(nap.snoozed);
    assert!(nap.older);
    assert_eq!(nap.project_name, "Studio");
    assert_eq!(nap.tags, "later");
    let awake = rows.iter().find(|r| r.id == "t2").unwrap();
    assert!(!awake.snoozed);
    assert!(!awake.older);
}

#[test]
fn export_value_uses_selected_thread_title_and_body() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        transcript: Some(TranscriptState {
            thread_id: "t1".to_string(),
            blocks: vec![Block::Assistant {
                id: "a1".to_string(),
                segment: 0,
                turn_id: "turn".to_string(),
                seq: 1,
                at: String::new(),
                text: "shipped it".to_string(),
                thinking: None,
                thinking_complete: true,
                complete: true,
            }],
            ..Default::default()
        }),
        ..Koko::default()
    };
    koko.threads = vec![
        serde_json::from_value(json!({
            "id": "t1", "project_id": "p1", "title": "Release notes",
            "status": "idle"
        }))
        .unwrap(),
    ];
    let state = shapes::ExportState::from_value(&koko.export_value()).unwrap();
    assert!(
        state.markdown.starts_with("# Release notes\n\n"),
        "{}",
        state.markdown
    );
    assert!(state.markdown.contains("shipped it"));
    // No selected thread: the body still exports, untitled.
    koko.selected_id = None;
    let state = shapes::ExportState::from_value(&koko.export_value()).unwrap();
    assert!(!state.markdown.starts_with("# "), "{}", state.markdown);
    assert!(state.markdown.contains("shipped it"));
}

#[test]
fn schedule_run_rows_detail_parts_and_words() {
    let mut koko = Koko {
        m8_schedule_detail_id: "s1".to_string(),
        m8_schedule_runs_for: "s1".to_string(),
        ..Koko::default()
    };
    koko.m8_schedule_runs = serde_json::from_value(json!([
        {"id": "r1", "schedule_id": "s1", "trigger": "catch_up",
         "started_at": "2026-12-19T09:00:00Z", "outcome": "skipped",
         "occurrences": 3, "queued": true, "machine_name": "studio",
         "reason": "already running", "late_note": "2h late",
         "after_sleep": true},
        {"id": "r2", "schedule_id": "s1", "trigger": "future_trigger",
         "started_at": "2026-12-19T10:00:00Z", "outcome": "future_outcome"}
    ]))
    .unwrap();
    let rows = koko.schedule_run_rows();
    assert_eq!(rows[0].outcome, "Skipped");
    assert_eq!(rows[0].trigger, "catch-up");
    assert_eq!(
        rows[0].detail,
        "3 occurrences \u{b7} queued \u{b7} studio \u{b7} already running \
         \u{b7} 2h late \u{b7} after sleep"
    );
    // Unknown wire words read as unknown, never a guessed
    // outcome, and an ordinary run carries no detail.
    assert_eq!(rows[1].outcome, "Unknown");
    assert_eq!(rows[1].trigger, "unknown trigger");
    assert_eq!(rows[1].detail, "");
}

#[test]
fn detail_summary_members_loading_on_project_mismatch() {
    let mut koko = Koko {
        m8_detail_kind: "members".to_string(),
        m8_detail_project: "p2".to_string(),
        m8_members_project: "p1".to_string(),
        m8_members: Some(
            serde_json::from_value(json!({
                "members": [], "pending": [{"path": "web", "name": "web"}]
            }))
            .unwrap(),
        ),
        ..Koko::default()
    };
    // p1's status never summarises or retries under p2's panel.
    assert_eq!(koko.detail_summary(), "Loading\u{2026}");
    assert!(!koko.detail_can_retry());
    assert!(koko.member_rows().is_empty());
    // Same project but the map panel open: retry stays off.
    koko.m8_members_project = "p2".to_string();
    koko.m8_detail_kind = "map".to_string();
    assert!(!koko.detail_can_retry());
    // Closed panel: no summary at all.
    koko.m8_detail_kind = String::new();
    assert_eq!(koko.detail_summary(), "");
}

#[test]
fn begin_project_members_resets_panel_state() {
    let mut koko = Koko {
        m8_detail_kind: "map".to_string(),
        m8_detail_project: "p1".to_string(),
        m8_members_project: "p1".to_string(),
        m8_retry_confirm: true,
        m8_members: Some(serde_json::from_value(json!({"members": [], "pending": []})).unwrap()),
        ..Koko::default()
    };
    let request = koko.begin_project_members("p2").unwrap();
    assert_eq!(request.method, "projects.members.status");
    assert_eq!(request.params["project_id"], "p2");
    // The previous project's status and retry confirm do not
    // leak into the new panel; it opens loading.
    assert_eq!(koko.m8_detail_kind, "members");
    assert_eq!(koko.m8_detail_project, "p2");
    assert_eq!(koko.m8_members_project, "p2");
    assert!(koko.m8_members.is_none());
    assert!(!koko.m8_retry_confirm);
    assert_eq!(koko.detail_summary(), "Loading\u{2026}");
}

#[test]
fn fold_project_added_replaces_existing_and_clears_error() {
    let mut koko = Koko {
        m8_error: "add failed".to_string(),
        ..Koko::default()
    };
    koko.m8.projects = vec![project("p1", "Old name", "/home/u/old", "single")];
    koko.fold_project_added(project("p1", "New name", "/home/u/new", "group"));
    // Same id replaces in place: no duplicate row, and the
    // stale add error clears with the success.
    assert_eq!(koko.m8.projects.len(), 1);
    assert_eq!(koko.m8.projects[0].name, "New name");
    assert_eq!(koko.m8.projects[0].path, "/home/u/new");
    assert_eq!(koko.m8_error, "");
}

#[test]
fn map_rows_detail_variants_name_truncation_and_landing_branch() {
    let koko = Koko {
        m8_detail_kind: "map".to_string(),
        m8_detail_project: "p1".to_string(),
        m8_project_map: Some(
            serde_json::from_value(json!({
                "project_id": "p1",
                "map": {"built_at": "2026-12-19T00:00:00Z",
                    "repos": [{"path": ".", "name": "api", "branch": "feature",
                        "default_branch": "main", "head": "abcdef123456",
                        "files": 42, "truncated": true}],
                    "layout": [{"repo": ".", "path": "src", "files": 30}],
                    "commands": [{"repo": ".", "source": "package.json",
                        "name": "test", "run": "bun test"}],
                    "busy": [{"repo": ".", "path": "src", "commits": 5}],
                    "removed": [{"repo": ".", "kind": "removed",
                        "path": "src/gone.rs", "commit": "1234567890ab",
                        "date": "2026-12-18", "subject": "drop module"}]}
            }))
            .unwrap(),
        ),
        ..Koko::default()
    };
    let rows = koko.map_rows();
    assert_eq!(rows.len(), 5);
    // A truncated count and a non-default branch say so; the
    // head shortens to seven chars.
    assert_eq!(
        rows[0].detail,
        ". \u{b7} 42 files (count truncated) \u{b7} feature \u{b7} lands on main \u{b7} abcdef1"
    );
    // Layout without manifest/name adds no empty parts.
    assert_eq!(rows[1].detail, ". \u{b7} 30 files");
    assert_eq!(rows[2].detail, ". \u{b7} package.json \u{b7} bun test");
    assert_eq!(rows[3].detail, ". \u{b7} 5 commits in 30 days");
    // A removal with no `from` omits the rename clause.
    assert_eq!(
        rows[4].detail,
        ". \u{b7} 2026-12-18 \u{b7} drop module \u{b7} 1234567"
    );
    assert_eq!(rows[4].badge, "removed");
}
