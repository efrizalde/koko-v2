//! Tests for shell/dock/transcript row and request helpers that
//! had no coverage: PR-detail and turn-diff request marking
//! (`transcript_rows.rs`), image request URLs, Continue/agent
//! derivation and dock parking (`shell_rows.rs`/`dock_rows.rs`),
//! M7 stash/diff-comment rows, and M8 member/map detail rows
//! (`m8_detail.rs`).

use super::*;
use crate::shapes::ContractValue;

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

fn thread(value: serde_json::Value) -> ThreadSummary {
    serde_json::from_value(value).unwrap()
}

fn turn_end(turn_id: &str, seq: i64) -> Block {
    Block::TurnEnd {
        turn_id: turn_id.to_string(),
        seq,
        at: String::new(),
        stop_reason: koko_protocol::transcript::StopReason::Completed,
        usage: koko_protocol::transcript::Usage::default(),
        cost_usd: None,
        duration_ms: 0,
        terminal_message_id: None,
        error: None,
        problem: None,
    }
}

fn pr_marker(number: u64, seq: i64) -> Block {
    Block::Marker {
        turn_id: "t".to_string(),
        seq,
        at: String::new(),
        kind: koko_core::transcript::MarkerKind::PullRequest {
            link: koko_protocol::transcript::PullRequestLink {
                number,
                ..Default::default()
            },
        },
    }
}

fn transcript(blocks: Vec<Block>) -> TranscriptState {
    TranscriptState {
        thread_id: "t1".to_string(),
        blocks,
        ..Default::default()
    }
}

#[test]
fn pr_detail_requests_dedupe_repeated_markers() {
    let mut koko = live_koko();
    koko.threads = vec![thread(
        json!({"id": "t1", "project_id": "p1", "title": "T"}),
    )];
    koko.transcript = Some(transcript(vec![
        pr_marker(7, 1),
        pr_marker(7, 2),
        pr_marker(9, 3),
        pr_marker(7, 4),
    ]));
    let frames = koko.request_pr_details();
    assert_eq!(frames.len(), 2, "one fetch per PR number: {frames:?}");
    assert!(frames.iter().any(|f| f.contains("\"number\":7")));
    assert!(frames.iter().any(|f| f.contains("\"number\":9")));
    // Already requested: a later snapshot asks for nothing again.
    assert!(koko.request_pr_details().is_empty());
}

#[test]
fn pr_and_diff_requests_do_not_mark_requested_while_offline() {
    // The link drops calls made before it is live; marking them
    // requested anyway would suppress the fetch forever (the
    // reconnect snapshot fold is the retry path).
    let mut koko = Koko::default();
    assert!(!koko.link.is_live());
    koko.transcript = Some(transcript(vec![pr_marker(7, 1), turn_end("turn-1", 2)]));
    assert!(koko.request_pr_details().is_empty());
    assert!(koko.request_missing_diffs().is_empty());
    assert!(koko.pr_requested.is_empty());
    let state = koko.transcript.as_ref().unwrap();
    assert!(
        state.diffs.values().all(|d| !d.requested),
        "offline diff fetch must stay requestable"
    );
}

#[test]
fn missing_diffs_requests_newest_ten_and_skips_requested() {
    let mut koko = live_koko();
    let blocks: Vec<Block> = (0..12).map(|i| turn_end(&format!("turn-{i}"), i)).collect();
    koko.transcript = Some(transcript(blocks));
    // Newest turn already has its fetch in flight: it does not
    // consume one of the ten slots.
    koko.transcript.as_mut().unwrap().diffs.insert(
        "turn-11".to_string(),
        koko_core::transcript::TurnDiffState {
            requested: true,
            diff: None,
        },
    );
    let frames = koko.request_missing_diffs();
    assert_eq!(frames.len(), 10);
    assert!(frames[0].contains("turn-10"), "newest first: {}", frames[0]);
    let state = koko.transcript.as_ref().unwrap();
    assert!(!state.diffs.contains_key("turn-0"), "oldest waits");
    // The next call picks up exactly the leftover.
    let frames = koko.request_missing_diffs();
    assert_eq!(frames.len(), 1);
    assert!(frames[0].contains("turn-0"));
    assert!(koko.request_missing_diffs().is_empty());
}

#[test]
fn image_request_builds_asset_and_thread_file_urls() {
    let mut koko = Koko {
        endpoint: Some(Endpoint {
            ws_url: "wss://daemon.example:9443/ws".to_string(),
            token: "tok".to_string(),
        }),
        ..Default::default()
    };
    let asset = koko.image_request("asset:img-1").expect("asset request");
    assert_eq!(asset.method, "GET");
    assert_eq!(asset.url, "https://daemon.example:9443/assets/img-1");
    assert_eq!(
        asset.headers,
        [("Authorization".to_string(), "Bearer tok".to_string())]
    );
    // A thread-file path needs an open transcript and encodes
    // reserved bytes while keeping `/` readable.
    assert!(koko.image_request("shots/a b.png").is_none());
    koko.transcript = Some(transcript(Vec::new()));
    let file = koko.image_request("shots/a b?.png").expect("file request");
    assert_eq!(
        file.url,
        "https://daemon.example:9443/threads/t1/image?path=shots/a%20b%3F.png"
    );
}

#[test]
fn continue_value_filters_sorts_and_caps_at_three() {
    let mut koko = Koko {
        draft_project_id: Some("p1".to_string()),
        ..Default::default()
    };
    koko.threads = vec![
        thread(json!({"id": "archived", "project_id": "p1", "title": "Old",
            "status": "archived", "updated_at": "2026-12-20T00:00:00Z"})),
        thread(json!({"id": "child", "project_id": "p1", "title": "Sub",
            "status": "idle", "updated_at": "2026-12-19T00:00:00Z",
            "subagent": {"kind": "explore"}})),
        thread(
            json!({"id": "other", "project_id": "p2", "title": "Elsewhere",
            "status": "idle", "updated_at": "2026-12-19T00:00:00Z"}),
        ),
        thread(json!({"id": "a", "project_id": "p1", "title": "",
            "status": "idle", "updated_at": "2026-12-18T00:00:00Z",
            "last_seq": 3, "provider": {"kind": "codex"}})),
        thread(json!({"id": "b", "project_id": "p1", "title": "Bee",
            "status": "idle", "updated_at": "2026-12-18T00:00:00Z",
            "last_seq": 9})),
        thread(json!({"id": "c", "project_id": "p1", "title": "Cee",
            "status": "idle", "updated_at": "2026-12-17T00:00:00Z"})),
        thread(json!({"id": "d", "project_id": "p1", "title": "Dee",
            "status": "idle", "updated_at": "2026-12-16T00:00:00Z"})),
    ];
    let rows =
        Vec::<shapes::ContinueItem>::from_value(&koko.continue_value(&Store::default())).unwrap();
    let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
    // Same updated_at: higher last_seq first; capped at three.
    assert_eq!(ids, ["b", "a", "c"]);
    assert_eq!(rows[1].title, "Untitled");
    assert_eq!(rows[1].provider_kind, "codex");
}

#[test]
fn agent_kinds_dedupes_sorts_by_label_and_keeps_filter_agent() {
    let threads: Vec<ThreadSummary> = ["codex", "claude-code", "codex", ""]
        .iter()
        .enumerate()
        .map(|(i, kind)| {
            thread(json!({"id": format!("t{i}"), "project_id": "p1",
                "title": "T", "status": "idle",
                "provider": {"kind": kind}}))
        })
        .collect();
    // The filtered agent stays listed even with no thread of its
    // kind, so the filter chip never points at a missing row.
    let koko = Koko {
        threads,
        filter: SidebarFilter {
            agent: Some("pi".to_string()),
            ..Default::default()
        },
        ..Default::default()
    };
    assert_eq!(koko.agent_kinds(), ["claude-code", "codex", "pi"]);
}

#[test]
fn load_ui_state_empty_agent_clears_the_filter() {
    let mut koko = Koko::default();
    koko.filter.agent = Some("codex".to_string());
    // The answer arm stores empty as `None`; a persisted empty
    // string must not resurrect as a filter no row can match.
    koko.load_ui_state(r#"{"agent": "", "filterKind": "bogus"}"#);
    assert_eq!(koko.filter.agent, None);
    assert_eq!(koko.filter.threads, ThreadFilterKind::All);
    assert!(koko.agent_kinds().is_empty());
}

#[test]
fn dock_switch_parks_and_restores_per_thread() {
    let mut koko = Koko {
        threads: vec![
            thread(json!({"id": "t1", "project_id": "p1", "title": "One",
                "status": "idle"})),
            thread(json!({"id": "t2", "project_id": "p1", "title": "Two",
                "status": "idle"})),
        ],
        selected_id: Some("t1".to_string()),
        ..Default::default()
    };
    koko.dock_switch();
    koko.dock.commit_draft = "for t1".to_string();
    // Same key: switching again keeps the live dock untouched.
    koko.dock_switch();
    assert_eq!(koko.dock.commit_draft, "for t1");

    koko.selected_id = Some("t2".to_string());
    koko.dock_switch();
    assert!(koko.dock.commit_draft.is_empty(), "fresh dock for t2");
    koko.dock.commit_draft = "for t2".to_string();

    koko.selected_id = Some("t1".to_string());
    koko.dock_switch();
    assert_eq!(koko.dock.commit_draft, "for t1");
    koko.selected_id = Some("t2".to_string());
    koko.dock_switch();
    assert_eq!(koko.dock.commit_draft, "for t2");
}

#[test]
fn dock_context_prefers_selected_thread_over_draft_project() {
    let mut koko = Koko {
        draft_project_id: Some("p9".to_string()),
        ..Default::default()
    };
    let ctx = koko.dock_context();
    assert_eq!(ctx.thread_id, "");
    assert_eq!(ctx.project_id, "p9");
    koko.threads = vec![thread(json!({"id": "t1", "project_id": "p1",
        "title": "One", "status": "idle"}))];
    koko.selected_id = Some("t1".to_string());
    let ctx = koko.dock_context();
    assert_eq!(ctx.thread_id, "t1");
    assert_eq!(ctx.project_id, "p1");
}

#[test]
fn m7_stash_and_diff_comment_rows_label_edges() {
    let mut koko = Koko::default();
    koko.dock.stashes = vec![
        serde_json::from_value(json!({"index": 0, "message": "wip",
            "created_at": 1_700_000_000}))
        .unwrap(),
        serde_json::from_value(json!({"index": 2, "message": "",
            "created_at": 0}))
        .unwrap(),
    ];
    let rows = Vec::<shapes::M7StashRow>::from_value(&koko.m7_stash_rows_value()).unwrap();
    assert_eq!(rows[0].key, "stash-0");
    assert_eq!(rows[0].created_at, 1_700_000_000.0);
    assert_eq!(rows[1].key, "stash-2");

    koko.dock.diff_comments = vec![
        koko_core::dock::DiffComment {
            path: "src/lib.rs".to_string(),
            line: 0,
            side: "RIGHT".to_string(),
            body: "whole file".to_string(),
        },
        koko_core::dock::DiffComment {
            path: "src/lib.rs".to_string(),
            line: 42,
            side: "LEFT".to_string(),
            body: "removed line".to_string(),
        },
    ];
    let rows =
        Vec::<shapes::M7DiffCommentRow>::from_value(&koko.m7_diff_comment_rows_value()).unwrap();
    assert_eq!(rows[0].label, "src/lib.rs", "line 0 = file comment");
    assert_eq!(rows[1].label, "src/lib.rs:42 (LEFT)");
    assert_eq!(rows[1].key, "diff-comment-1");
}

#[test]
fn map_rows_caps_each_section_and_summary_counts_shown() {
    let repos: Vec<serde_json::Value> = (0..25)
        .map(|i| {
            json!({"path": format!("r{i}"), "name": format!("repo-{i}"),
                "head": "abcdef123456", "files": 1})
        })
        .collect();
    let mut koko = Koko {
        m8_detail_kind: "map".to_string(),
        m8_detail_project: "p1".to_string(),
        m8_project_map: Some(
            serde_json::from_value(json!({
                "project_id": "p1",
                "map": {"built_at": "2026-12-19T00:00:00Z", "repos": repos}
            }))
            .unwrap(),
        ),
        ..Default::default()
    };
    let rows = koko.map_rows();
    assert_eq!(rows.len(), 20, "repo section cap");
    let keys: HashSet<&str> = rows.iter().map(|r| r.key.as_str()).collect();
    assert_eq!(keys.len(), rows.len(), "row keys stay unique");
    assert!(
        koko.detail_summary().contains("showing 20 of 25 rows"),
        "{}",
        koko.detail_summary()
    );
    // Another project's map never renders under this panel.
    koko.m8_detail_project = "p2".to_string();
    assert!(koko.map_rows().is_empty());
    assert_eq!(koko.detail_summary(), "Loading\u{2026}");
}

#[test]
fn member_rows_join_detail_parts_and_name_statuses() {
    let koko = Koko {
        m8_detail_kind: "members".to_string(),
        m8_detail_project: "p1".to_string(),
        m8_members_project: "p1".to_string(),
        m8_members: Some(
            serde_json::from_value(json!({
                "members": [
                    {"path": "api", "name": "api", "status": "ok",
                     "branch": "main", "detached": true, "dirty_files": 0,
                     "remote_url": "git@example.com:api.git",
                     "instructions": "read AGENTS.md"},
                    {"path": "gone", "name": "gone", "status": "missing"},
                    {"path": "plain", "name": "plain", "status": "not_git"},
                    {"path": "odd", "name": "odd", "status": "future_state"}
                ],
                "pending": [{"path": "web", "name": "web"}]
            }))
            .unwrap(),
        ),
        ..Default::default()
    };
    let rows = koko.member_rows();
    assert_eq!(rows.len(), 5);
    assert_eq!(
        rows[0].detail, "main (detached) \u{b7} git@example.com:api.git \u{b7} read AGENTS.md",
        "zero dirty files adds no part"
    );
    assert_eq!(rows[1].status, "missing");
    assert_eq!(rows[2].status, "not a git repo");
    assert_eq!(rows[3].status, "unknown");
    assert!(rows[4].pending);
    assert_eq!(rows[4].key, "pending-0");
    assert!(rows[4].detail.is_empty());
}

#[test]
fn detail_title_names_panel_and_falls_back_to_project_id() {
    let mut koko = Koko::default();
    assert!(koko.detail_title().is_empty(), "closed panel, no title");
    koko.m8_detail_kind = "members".to_string();
    koko.m8_detail_project = "p1".to_string();
    assert_eq!(koko.detail_title(), "p1 members");
    koko.m8_detail_kind = "map".to_string();
    assert_eq!(koko.detail_title(), "p1 map");
    koko.m8.projects = vec![serde_json::from_value(json!({"id": "p1", "name": "Group"})).unwrap()];
    assert_eq!(koko.detail_title(), "Group map");
}

#[test]
fn selected_thread_falls_back_to_archived_only_on_id_match() {
    let mut koko = Koko::default();
    koko.shell.archived_selected = Some(thread(json!({
        "id": "old", "project_id": "p1", "title": "Archived",
        "status": "archived"
    })));
    koko.selected_id = Some("old".to_string());
    assert_eq!(
        koko.selected_thread().map(|t| t.title.as_str()),
        Some("Archived")
    );
    // A stale archived selection never shadows another thread id.
    koko.selected_id = Some("gone".to_string());
    assert!(koko.selected_thread().is_none());
    koko.selected_id = None;
    assert!(koko.selected_thread().is_none());
}

#[test]
fn shell_inputs_counts_only_real_projects_and_clamps_connecting() {
    let koko = Koko {
        projects: vec![
            serde_json::from_value(json!({"id": "p1", "name": "One"})).unwrap(),
            serde_json::from_value(json!({
                "id": koko_protocol::model::FREE_CHAT_PROJECT_ID,
                "name": "Free chat"
            }))
            .unwrap(),
        ],
        threads: vec![thread(json!({"id": "t1", "project_id": "p1",
            "title": "One", "status": "idle"}))],
        // Attempt start ahead of the store clock (clock reset)
        // must not wrap into a huge connecting span.
        attempt_started_ms: 60_000.0,
        ..Default::default()
    };
    let inputs = koko.shell_inputs(&Store::default());
    assert_eq!(inputs.project_count, 1);
    assert_eq!(inputs.thread_count, 1);
    assert_eq!(inputs.connecting_for_ms, 0);
}

#[test]
fn next_id_is_unique_and_uuid_v7_shaped() {
    let mut koko = Koko::default();
    let store = Store::default();
    let ids: HashSet<String> = (0..64).map(|_| koko.next_id(&store)).collect();
    assert_eq!(ids.len(), 64, "counter mixing keeps ids unique");
    for id in &ids {
        assert_eq!(id.len(), 36, "{id}");
        assert_eq!(&id[14..15], "7", "version nibble: {id}");
        assert!(
            matches!(&id[19..20], "8" | "9" | "a" | "b"),
            "variant nibble: {id}"
        );
    }
}

#[test]
fn m7_dock_value_defaults_before_git_loads() {
    let koko = Koko::default();
    let state = shapes::M7DockState::from_value(&koko.m7_dock_value()).unwrap();
    assert_eq!(state.branch, "");
    assert_eq!(state.operation, "");
    assert!(!state.loaded);
    assert!(!state.writes_allowed);
    assert_eq!(state.checked_count, 0.0);
    assert_eq!(state.discard_confirm, "");
    // No merge method chosen yet reads as the squash default,
    // never an empty method the picker cannot show.
    assert_eq!(state.merge_method, "squash");
    assert_eq!(state.comment_label, "");
    assert!(!state.git_log_loaded);
}

#[test]
fn m7_dock_value_carries_git_checked_and_comment_state() {
    let mut koko = Koko::default();
    koko.dock.git = Some(
        serde_json::from_value(json!({
            "is_git": true, "branch": "feat/x", "operation": "rebase"
        }))
        .unwrap(),
    );
    koko.dock.checked = ["a.rs".to_string(), "b.rs".to_string()].into();
    koko.dock.discard_confirm = Some(vec!["a.rs".to_string(), "b.rs".to_string()]);
    koko.dock.commit_draft = "fix it".to_string();
    koko.dock.merge_method = "rebase".to_string();
    koko.dock.error = Some("boom".to_string());
    koko.comment_path = "src/lib.rs".to_string();
    // Line 0 is a whole-file comment: label is the bare path.
    let state = shapes::M7DockState::from_value(&koko.m7_dock_value()).unwrap();
    assert_eq!(state.branch, "feat/x");
    assert_eq!(state.operation, "rebase");
    assert!(state.loaded);
    // A rebase in progress pauses git writes.
    assert!(!state.writes_allowed);
    assert_eq!(state.checked_count, 2.0);
    assert_eq!(state.discard_confirm, "a.rs, b.rs");
    assert_eq!(state.merge_method, "rebase");
    assert_eq!(state.error, "boom");
    assert_eq!(state.comment_label, "src/lib.rs");

    koko.comment_line = 42;
    koko.comment_side = "LEFT".to_string();
    let state = shapes::M7DockState::from_value(&koko.m7_dock_value()).unwrap();
    assert_eq!(state.comment_label, "src/lib.rs:42 (LEFT)");
    assert_eq!(state.comment_line, 42.0);
}

#[test]
fn m7_editor_value_names_save_states_and_tolerates_no_tab() {
    let mut koko = Koko::default();
    let state = shapes::M7EditorState::from_value(&koko.m7_editor_value()).unwrap();
    assert_eq!(state.path, "");
    assert_eq!(state.save_state, "clean");
    assert!(!state.read_only);

    let tab = |path: &str, save| koko_core::dock::EditorTab {
        path: path.to_string(),
        content: format!("body of {path}"),
        version: None,
        encoding: None,
        read_only: path.ends_with(".lock"),
        save,
        idle_ticks: 0,
    };
    use koko_core::dock::SaveState;
    koko.dock.editor_tabs = vec![
        tab("a.rs", SaveState::Dirty),
        tab("b.lock", SaveState::Conflict),
        tab("c.rs", SaveState::Failed),
        tab("d.rs", SaveState::Saving),
    ];
    for (index, word) in [(0, "dirty"), (1, "conflict"), (2, "failed"), (3, "saving")] {
        koko.dock.active_editor = index;
        let state = shapes::M7EditorState::from_value(&koko.m7_editor_value()).unwrap();
        assert_eq!(state.save_state, word, "tab {index}");
    }
    koko.dock.active_editor = 1;
    let state = shapes::M7EditorState::from_value(&koko.m7_editor_value()).unwrap();
    assert_eq!(state.path, "b.lock");
    assert!(state.read_only);
    // A stale active index past the last tab reads as no tab,
    // not a panic or the wrong buffer.
    koko.dock.active_editor = 99;
    let state = shapes::M7EditorState::from_value(&koko.m7_editor_value()).unwrap();
    assert_eq!(state.path, "");
    assert_eq!(state.save_state, "clean");

    let rows = Vec::<shapes::M7EditorTabRow>::from_value(&koko.m7_editor_tab_rows_value()).unwrap();
    assert_eq!(rows.len(), 4);
    assert!(rows.iter().all(|row| !row.active), "stale index marks none");
    koko.dock.active_editor = 2;
    let rows = Vec::<shapes::M7EditorTabRow>::from_value(&koko.m7_editor_tab_rows_value()).unwrap();
    assert_eq!(
        rows.iter().map(|row| row.active).collect::<Vec<_>>(),
        [false, false, true, false]
    );
    assert_eq!(rows[2].key, "c.rs");
}

#[test]
fn m7_file_and_preview_rows_key_by_path_and_url() {
    let mut koko = Koko::default();
    koko.dock.entries = vec![
        serde_json::from_value(json!({
            "name": "src", "path": "src", "kind": "directory"
        }))
        .unwrap(),
        serde_json::from_value(json!({
            "name": "main.rs", "path": "src/main.rs", "kind": "file"
        }))
        .unwrap(),
        // Unknown kinds from a newer daemon read as plain files.
        serde_json::from_value(json!({
            "name": "sock", "path": "sock", "kind": "socket"
        }))
        .unwrap(),
    ];
    let rows = Vec::<shapes::M7FileRow>::from_value(&koko.m7_file_rows_value()).unwrap();
    assert!(rows[0].is_dir);
    assert!(!rows[1].is_dir && !rows[2].is_dir);
    assert_eq!(rows[1].key, "src/main.rs");
    assert_eq!(rows[1].name, "main.rs");

    koko.dock.preview_servers = vec![
        serde_json::from_value(json!({
            "url": "http://localhost:5173", "port": 5173,
            "title": "Vite", "framework": "vite"
        }))
        .unwrap(),
        serde_json::from_value(json!({"url": "http://localhost:3000", "port": 3000})).unwrap(),
    ];
    let rows = Vec::<shapes::M7PreviewRow>::from_value(&koko.m7_preview_rows_value()).unwrap();
    assert_eq!(rows[0].key, "http://localhost:5173");
    assert_eq!(rows[0].port, 5173.0);
    assert_eq!(rows[0].title, "Vite");
    // Missing title/framework render empty, not a guessed name.
    assert_eq!(rows[1].title, "");
    assert_eq!(rows[1].framework, "");
}

#[test]
fn m7_history_rows_mask_exit_and_secret_state() {
    let mut koko = Koko::default();
    koko.dock.history = vec![
        serde_json::from_value(json!({
            "id": 1, "cwd": "/work", "display_command": "cargo test",
            "exit_code": 0
        }))
        .unwrap(),
        serde_json::from_value(json!({
            "id": 2, "cwd": "/work", "display_command": "export TOKEN=***",
            "secret_like": true
        }))
        .unwrap(),
    ];
    let rows = Vec::<shapes::M7HistoryRow>::from_value(&koko.m7_history_rows_value()).unwrap();
    assert_eq!(rows[0].key, "history-1");
    assert_eq!(rows[0].exit_code, 0.0);
    assert!(!rows[0].secret_like);
    // Still running / unknown exit reads -1, never a fake 0.
    assert_eq!(rows[1].exit_code, -1.0);
    assert!(rows[1].secret_like);
    assert_eq!(rows[1].command, "export TOKEN=***");
}

#[test]
fn m7_pull_rows_label_checks_queue_and_draft() {
    let mut koko = Koko::default();
    koko.dock.pulls = vec![
        serde_json::from_value(json!({
            "number": 7, "title": "Fix", "url": "https://x/7",
            "is_draft": true, "head": "feat", "base": "main",
            "checks_summary": {"passed": 3, "total": 5, "failed": 2},
            "merge_queue": {"position": 2, "state": "QUEUED"}
        }))
        .unwrap(),
        serde_json::from_value(json!({
            "number": 8, "title": "Docs", "url": "https://x/8",
            "head": "docs", "base": "main",
            "checks_summary": {"passed": 5, "total": 5, "failed": 0}
        }))
        .unwrap(),
        serde_json::from_value(json!({"number": 9, "title": "Bare"})).unwrap(),
    ];
    let rows = Vec::<shapes::M7PullRow>::from_value(&koko.m7_pull_rows_value()).unwrap();
    let by_number = |n: f64| rows.iter().find(|row| row.number == n).unwrap();
    let seven = by_number(7.0);
    assert_eq!(seven.key, "pr-7");
    assert!(seven.is_draft);
    assert_eq!(seven.checks_label, "3/5 checks, 2 failed");
    assert_eq!(seven.queue_label, "Queued #2 (queued)");
    assert_eq!(by_number(8.0).checks_label, "5/5 checks");
    // No checks summary and no queue: both labels stay empty.
    assert_eq!(by_number(9.0).checks_label, "");
    assert_eq!(by_number(9.0).queue_label, "");
}

#[test]
fn m7_change_rows_sort_conflicts_first_and_gate_stage() {
    let mut koko = Koko::default();
    koko.dock.git = Some(
        serde_json::from_value(json!({
            "is_git": true,
            "files": [
                {"path": "b.rs", "unstaged": true},
                {"path": "a.rs", "staged": true, "old_path": "old.rs"},
                {"path": "z.rs", "conflicted": true, "unstaged": true},
                {"path": "new.rs", "untracked": true}
            ]
        }))
        .unwrap(),
    );
    koko.dock.checked = ["b.rs".to_string()].into();
    let rows = Vec::<shapes::M7ChangeRow>::from_value(&koko.m7_change_rows_value()).unwrap();
    let paths: Vec<&str> = rows.iter().map(|row| row.path.as_str()).collect();
    assert_eq!(paths, ["z.rs", "a.rs", "b.rs", "new.rs"]);
    // Conflicted files offer neither stage nor unstage.
    assert!(!rows[0].can_stage && !rows[0].can_unstage);
    assert_eq!(rows[1].old_path, "old.rs");
    assert!(rows[1].can_unstage && !rows[1].can_stage);
    assert!(rows[2].checked && rows[2].can_stage);
    assert!(rows[3].untracked && rows[3].can_stage && !rows[3].checked);
    // Without git status there are no change rows at all.
    koko.dock.git = None;
    assert!(
        Vec::<shapes::M7ChangeRow>::from_value(&koko.m7_change_rows_value())
            .unwrap()
            .is_empty()
    );
}

#[test]
fn patch_line_and_git_log_rows_empty_then_populated() {
    let mut koko = Koko::default();
    assert!(
        Vec::<shapes::PatchLineRow>::from_value(&koko.patch_line_rows_value())
            .unwrap()
            .is_empty()
    );
    assert!(
        Vec::<shapes::M7GitLogRow>::from_value(&koko.m7_git_log_rows_value())
            .unwrap()
            .is_empty(),
        "no folded page, no rows"
    );

    koko.shell.changes.patch_text = "@@ -1,2 +1,2 @@\n-old line\n+new line\n context\n".to_string();
    let rows = Vec::<shapes::PatchLineRow>::from_value(&koko.patch_line_rows_value()).unwrap();
    assert!(!rows.is_empty());
    assert_eq!(rows[0].key, "patch-0");
    assert!(
        rows.iter().any(|row| row.text.contains("new line")),
        "{rows:?}"
    );

    koko.m8.git_log = Some((
        "t1".to_string(),
        serde_json::from_value(json!({"commits": [{
            "hash": "abcdef1234567890", "subject": "fix parser",
            "author": "Grope", "date": "2026-12-19"
        }]}))
        .unwrap(),
    ));
    let rows = Vec::<shapes::M7GitLogRow>::from_value(&koko.m7_git_log_rows_value()).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].key, "abcdef1234567890");
    assert_eq!(rows[0].subject, "fix parser");
    assert_eq!(rows[0].date, "2026-12-19");
}

#[test]
fn export_value_empty_without_a_transcript() {
    let koko = Koko::default();
    let state = shapes::ExportState::from_value(&koko.export_value()).unwrap();
    assert_eq!(state.markdown, "");
}
