//! Tests for link-event folding (`fold.rs`) and the
//! `DataSource` surface (`source.rs`): daemon-info locality,
//! history-search paging, editor detail folds, M8 call
//! done/failed routing, transcript diff/tool hydration, surface
//! results, bake queries, and the ticket/image parse arms.

use super::*;
use crate::shapes::ContractValue;
use exact_data_seam::Response;

fn endpoint(ws_url: &str) -> Endpoint {
    Endpoint {
        ws_url: ws_url.to_string(),
        token: "tok".to_string(),
    }
}

fn info_event(hostname: &str, features: &[&str]) -> LinkEvent {
    let info = serde_json::from_value(json!({
        "version": "0.1.6",
        "protocol_version": 1,
        "environment_id": "env-1",
        "hostname": hostname,
        "os": "linux",
        "arch": "x86_64",
        "data_dir": "/tmp/k",
        "scopes": [],
        "started_at": "2026-12-09T00:00:00Z",
        "machine_id": "machine-1",
        "features": features,
    }))
    .unwrap();
    LinkEvent::Info(Box::new(info))
}

fn fold_one(koko: &mut Koko, event: LinkEvent) -> Vec<String> {
    koko.fold(&mut Store::default(), vec![event])
}

fn response(status: u16, body: Vec<u8>) -> Outcome {
    Outcome::Response(Response {
        status,
        headers: Vec::new(),
        body,
    })
}

fn later_url(answer: Answer) -> String {
    match answer {
        Answer::Later(request) => request.url,
        Answer::Now(value) => panic!("expected Later, got Now({value:?})"),
    }
}

#[test]
fn info_remote_daemon_names_hostname_and_features() {
    let mut koko = Koko {
        endpoint: Some(endpoint("wss://studio.example.com:4173/ws")),
        ..Koko::default()
    };
    fold_one(
        &mut koko,
        info_event(
            "studio",
            &["requests.login.handoff.v1", "accounts.login.handoff.v1"],
        ),
    );
    assert!(koko.daemon_remote);
    assert_eq!(koko.machine_name, "studio");
    assert_eq!(koko.daemon_version, "0.1.6");
    assert_eq!(koko.connection, ConnectionState::Authenticating);
    assert!(koko.requests.login_handoff_feature);
    assert!(koko.accounts_login_handoff_feature);
    assert!(
        koko.requests
            .local_machine_ids
            .iter()
            .any(|id| id == "machine-1")
    );
    assert!(
        koko.requests
            .local_machine_ids
            .iter()
            .any(|id| id == "env-1")
    );
}

#[test]
fn info_loopback_hosts_read_as_local() {
    // Exact-host comparison: lookalike hosts are remote, IPv6
    // loopback and the 127/8 block are local, and no endpoint
    // yet reads as local (machine label included).
    let cases: [(Option<&str>, bool); 14] = [
        (Some("ws://127.0.0.1:4173/ws"), false),
        (Some("ws://127.0.0.2:4173/ws"), false),
        (Some("ws://localhost:4173/ws"), false),
        (Some("ws://[::1]:4173/ws"), false),
        // Hostnames are case-insensitive, may carry the root
        // dot, and IPv6 loopback has expanded spellings.
        (Some("ws://LOCALHOST:4173/ws"), false),
        (Some("ws://localhost.:4173/ws"), false),
        (Some("ws://[0:0:0:0:0:0:0:1]:4173/ws"), false),
        // Userinfo does not hide the host, in either direction.
        (Some("ws://user:secret@127.0.0.1:4173/ws"), false),
        (Some("ws://localhost@daemon.example/ws"), true),
        (None, false),
        (Some("ws://127.0.0.1.example.com/ws"), true),
        (Some("ws://localhost.example.com/ws"), true),
        (Some("ws://192.168.1.9:4173/ws"), true),
        (Some("ws://[::2]:4173/ws"), true),
    ];
    for (ws_url, remote) in cases {
        let mut koko = Koko {
            endpoint: ws_url.map(endpoint),
            ..Koko::default()
        };
        fold_one(&mut koko, info_event("box", &[]));
        assert_eq!(koko.daemon_remote, remote, "{ws_url:?}");
        assert_eq!(
            koko.machine_name,
            if remote { "box" } else { "This computer" },
            "{ws_url:?}"
        );
        assert!(!koko.requests.login_handoff_feature, "{ws_url:?}");
    }
}

#[test]
fn history_search_replaces_then_appends_without_duplicates() {
    let hit = |id: &str| -> koko_protocol::model::ThreadSearchHit {
        serde_json::from_value(json!({
            "thread": {"id": id, "project_id": "p1", "title": id, "status": "idle"}
        }))
        .unwrap()
    };
    let page = |ids: &[&str], cursor: Option<&str>| {
        LinkEvent::HistorySearch(Box::new(
            serde_json::from_value(json!({
                "threads": ids.iter().map(|id| json!({
                    "thread": {"id": id, "project_id": "p1", "title": id, "status": "idle"}
                })).collect::<Vec<_>>(),
                "next_cursor": cursor,
            }))
            .unwrap(),
        ))
    };
    let mut koko = Koko {
        search_results: vec![hit("stale")],
        ..Koko::default()
    };
    fold_one(&mut koko, page(&["a", "b"], Some("c1")));
    let ids: Vec<&str> = koko
        .search_results
        .iter()
        .map(|h| h.thread.id.as_str())
        .collect();
    assert_eq!(ids, ["a", "b"], "first page replaces");
    assert_eq!(koko.search_cursor.as_deref(), Some("c1"));

    koko.search_append = true;
    fold_one(&mut koko, page(&["b", "c"], None));
    let ids: Vec<&str> = koko
        .search_results
        .iter()
        .map(|h| h.thread.id.as_str())
        .collect();
    assert_eq!(ids, ["a", "b", "c"], "cursor page appends, deduped");
    assert!(!koko.search_append);
    assert_eq!(koko.search_cursor, None);
}

#[test]
fn schedule_preview_folds_only_into_schedule_editor() {
    let preview = |times: &[&str], error: Option<&str>| {
        LinkEvent::SchedulePreview(Box::new(
            serde_json::from_value(json!({"times": times, "error": error})).unwrap(),
        ))
    };
    let mut koko = Koko::default();
    koko.m8_editor.kind = "note".to_string();
    fold_one(&mut koko, preview(&["2026-12-21T09:00:00Z"], None));
    assert_eq!(koko.m8_editor.preview, "", "other editors ignore it");

    koko.m8_editor.kind = "schedule".to_string();
    fold_one(&mut koko, preview(&[], None));
    assert_eq!(koko.m8_editor.preview, "No upcoming runs.");
    fold_one(
        &mut koko,
        preview(&["2026-12-21T09:00:00Z", "2026-12-22T09:00:00Z"], None),
    );
    assert_eq!(
        koko.m8_editor.preview,
        "Next runs: 2026-12-21T09:00:00Z, 2026-12-22T09:00:00Z"
    );
    fold_one(&mut koko, preview(&[], Some("bad timing")));
    assert_eq!(koko.m8_editor.preview, "bad timing", "error wins");
}

#[test]
fn note_detail_fills_only_the_matching_editor() {
    let detail = |id: &str| {
        LinkEvent::NoteDetail(Box::new(
            serde_json::from_value(json!({
                "note": {"id": id, "scope": "global", "title": "Kept", "revision": 3, "body": "text"}
            }))
            .unwrap(),
        ))
    };
    let mut koko = Koko::default();
    koko.m8_editor.kind = "note".to_string();
    koko.m8_editor.id = "n1".to_string();
    koko.m8_editor.loading = true;
    fold_one(&mut koko, detail("n2"));
    assert_eq!(koko.m8_editor.title, "", "stale answer dropped");
    assert!(koko.m8_editor.loading);
    fold_one(&mut koko, detail("n1"));
    assert_eq!(koko.m8_editor.title, "Kept");
    assert_eq!(koko.m8_editor.body, "text");
    assert_eq!(koko.m8_editor.revision, 3);
    assert!(!koko.m8_editor.loading);
}

#[test]
fn m8_call_done_closes_saved_editor_and_clears_error() {
    let mut koko = Koko {
        m8_error: "old".to_string(),
        m8_browse: Some(serde_json::from_value(json!({"path": "/tmp"})).unwrap()),
        m8_scan_selected: vec!["a".to_string()],
        ..Koko::default()
    };
    koko.m8_editor.kind = "schedule".to_string();
    koko.m8_editor.id = "s1".to_string();
    // A non-editor mutation leaves the editor open; its
    // done clears the error showing when it was issued
    // (counted here as send_m8 counts it live).
    koko.m8_done_calls
        .push(("schedules.delete", koko.m8_error_gen));
    fold_one(
        &mut koko,
        LinkEvent::M8CallDone {
            method: "schedules.delete".to_string(),
        },
    );
    assert_eq!(koko.m8_editor.kind, "schedule");
    assert_eq!(koko.m8_error, "");

    koko.m8_error = "old".to_string();
    // The save that sent this update was counted against
    // the editor; its answer closes it.
    koko.m8_editor_calls.push((
        "schedules.update",
        Some(M8EditorSave {
            kind: "schedule".to_string(),
            id: "s1".to_string(),
            generation: 0,
            snapshot: koko.m8_editor_snapshot(),
        }),
    ));
    koko.m8_done_calls
        .push(("schedules.update", koko.m8_error_gen));
    fold_one(
        &mut koko,
        LinkEvent::M8CallDone {
            method: "schedules.update".to_string(),
        },
    );
    assert_eq!(koko.m8_editor.kind, "", "saved editor closes");
    assert!(koko.m8_browse.is_none());
    assert!(koko.m8_scan_selected.is_empty());
    assert_eq!(koko.m8_error, "");
}

#[test]
fn m8_call_failed_routes_by_method() {
    let failed = |method: &str| LinkEvent::M8CallFailed {
        method: method.to_string(),
        message: "boom".to_string(),
    };
    let mut koko = Koko {
        git_graph_loading: true,
        m8_note_search_pending: true,
        m8_schedule_detail_id: "s1".to_string(),
        m8_schedule_runs_for: "other".to_string(),
        m8_tidy_project: "p1".to_string(),
        ..Koko::default()
    };
    fold_one(&mut koko, failed(koko_protocol::projects::methods::GIT_LOG));
    assert!(!koko.git_graph_loading);
    assert_eq!(koko.git_graph_error, "boom");
    assert_eq!(koko.m8_error, "", "graph failure stays on its surface");

    fold_one(
        &mut koko,
        failed(koko_protocol::projects::methods::NOTES_SEARCH),
    );
    assert!(!koko.m8_note_search_pending);
    assert_eq!(koko.m8_error, "boom");

    // Runs fetch for a schedule no longer open closes the panel;
    // the open schedule's own failure keeps it.
    fold_one(
        &mut koko,
        failed(koko_protocol::projects::methods::SCHEDULES_GET),
    );
    assert_eq!(koko.m8_schedule_detail_id, "");
    koko.m8_schedule_detail_id = "s1".to_string();
    koko.m8_schedule_runs_for = "s1".to_string();
    fold_one(
        &mut koko,
        failed(koko_protocol::projects::methods::SCHEDULES_GET),
    );
    assert_eq!(koko.m8_schedule_detail_id, "s1");

    fold_one(
        &mut koko,
        failed(koko_protocol::projects::methods::NOTES_TIDY_OFFER),
    );
    assert_eq!(koko.m8_tidy_project, "");
    assert!(koko.m8_tidy_offer.is_none());
}

fn transcript(blocks: Vec<Block>) -> TranscriptState {
    TranscriptState {
        thread_id: "t1".to_string(),
        blocks,
        ..Default::default()
    }
}

#[test]
fn turn_diff_marks_binary_files_loaded_without_a_patch() {
    let mut koko = Koko {
        transcript: Some(transcript(vec![])),
        ..Koko::default()
    };
    let diff: koko_protocol::transcript::ThreadsDiffResult = serde_json::from_value(json!({
        "files": [
            {"path": "logo.png", "binary": true},
            {"path": "src/lib.rs", "binary": false}
        ],
        "patch": ""
    }))
    .unwrap();
    fold_one(
        &mut koko,
        LinkEvent::TurnDiff {
            thread_id: "t1".to_string(),
            turn_id: "turn-1".to_string(),
            diff: Box::new(diff),
        },
    );
    let state = koko.transcript.as_ref().unwrap();
    assert_eq!(
        state.patches.get("turn-1:logo.png"),
        Some(&koko_core::transcript::PatchState::Loaded(
            "Binary file".to_string()
        )),
        "binary-only diff must not leave the row loading"
    );
    assert!(!state.patches.contains_key("turn-1:src/lib.rs"));
    assert!(state.diffs["turn-1"].diff.is_some());
}

#[test]
fn turn_diff_failed_fails_loading_patches_for_that_turn_only() {
    use koko_core::transcript::PatchState;
    let mut state = transcript(vec![]);
    state
        .patches
        .insert("turn-1:a.rs".to_string(), PatchState::Loading);
    state.patches.insert(
        "turn-1:b.rs".to_string(),
        PatchState::Loaded("kept".to_string()),
    );
    state
        .patches
        .insert("turn-2:a.rs".to_string(), PatchState::Loading);
    let mut koko = Koko {
        transcript: Some(state),
        ..Koko::default()
    };
    fold_one(
        &mut koko,
        LinkEvent::TurnDiffFailed {
            thread_id: "t1".to_string(),
            turn_id: "turn-1".to_string(),
        },
    );
    let state = koko.transcript.as_ref().unwrap();
    assert_eq!(state.patches["turn-1:a.rs"], PatchState::Failed);
    assert_eq!(
        state.patches["turn-1:b.rs"],
        PatchState::Loaded("kept".to_string())
    );
    assert_eq!(state.patches["turn-2:a.rs"], PatchState::Loading);
    assert!(state.diffs["turn-1"].requested, "no refetch loop");
    assert!(state.diffs["turn-1"].diff.is_none());
}

#[test]
fn tool_output_hydrates_matching_block_and_failure_clears_hydrating() {
    let tool = |id: &str| Block::Tool {
        turn_id: "turn-1".to_string(),
        seq: 1,
        at: String::new(),
        call: koko_protocol::transcript::ToolCall {
            id: id.to_string(),
            ..Default::default()
        },
        output: None,
        stream: String::new(),
        output_omitted: true,
        stream_omitted: true,
        is_error: false,
        complete: true,
        mcp_app: None,
    };
    let mut state = transcript(vec![tool("call-1"), tool("call-2")]);
    state.hydrating.insert("call-1".to_string());
    state.hydrating.insert("call-2".to_string());
    let mut koko = Koko {
        transcript: Some(state),
        ..Koko::default()
    };
    let result: koko_protocol::transcript::ThreadsToolOutputResult =
        serde_json::from_value(json!({
            "output": {"ok": true},
            "is_error": true,
            "stream": "partial",
            "stream_omitted": false
        }))
        .unwrap();
    fold_one(
        &mut koko,
        LinkEvent::ToolOutput {
            thread_id: "t1".to_string(),
            tool_call_id: "call-1".to_string(),
            result: Box::new(result),
        },
    );
    fold_one(
        &mut koko,
        LinkEvent::ToolOutputFailed {
            thread_id: "t1".to_string(),
            tool_call_id: "call-2".to_string(),
        },
    );
    let state = koko.transcript.as_ref().unwrap();
    assert!(state.hydrating.is_empty());
    let Block::Tool {
        output,
        stream,
        output_omitted,
        stream_omitted,
        is_error,
        ..
    } = &state.blocks[0]
    else {
        panic!("tool block");
    };
    assert_eq!(output.as_ref().unwrap()["ok"], true);
    assert_eq!(stream, "partial");
    assert!(!output_omitted);
    assert!(!stream_omitted);
    assert!(is_error);
    let Block::Tool { output, .. } = &state.blocks[1] else {
        panic!("tool block");
    };
    assert!(output.is_none(), "failed hydration leaves the row omitted");
}

#[test]
fn lagged_and_failed_fold_connection_state() {
    let mut koko = Koko {
        refresh_in_flight: true,
        ..Koko::default()
    };
    fold_one(&mut koko, LinkEvent::Lagged);
    assert!(koko.reconnect_now);

    fold_one(
        &mut koko,
        LinkEvent::Failed {
            message: "dropped".to_string(),
            fatal: false,
        },
    );
    assert!(!koko.refresh_in_flight);
    assert_eq!(koko.failure.as_deref(), Some("dropped"));
    assert!(!koko.fatal);

    fold_one(
        &mut koko,
        LinkEvent::Failed {
            message: "revoked".to_string(),
            fatal: true,
        },
    );
    assert!(koko.fatal);
    assert_eq!(koko.connection, ConnectionState::NeedsPairing);
}

#[test]
fn live_marks_ready_and_clears_failure() {
    let mut koko = Koko {
        failure: Some("old".to_string()),
        connection: ConnectionState::Connecting,
        ..Koko::default()
    };
    fold_one(
        &mut koko,
        LinkEvent::Live {
            subscription_id: "s1".to_string(),
            head_seq: 5,
        },
    );
    assert_eq!(koko.connection, ConnectionState::Ready);
    assert!(koko.ever_connected);
    assert_eq!(koko.failure, None);
}

#[test]
fn surface_pr_detail_and_visual_frame_urls_fold() {
    let mut koko = Koko {
        endpoint: Some(endpoint("ws://127.0.0.1:4173/ws")),
        ..Koko::default()
    };
    let surface = |tag: &str, result: serde_json::Value| LinkEvent::Surface {
        tag: tag.to_string(),
        result,
    };
    fold_one(
        &mut koko,
        surface("pr.detail:p1:7", json!({"number": 7, "title": "Fix"})),
    );
    assert_eq!(koko.pr_details[&("p1".to_string(), 7)].title, "Fix");
    // Undecodable detail and non-numeric tags store nothing.
    fold_one(&mut koko, surface("pr.detail:p1:8", json!("nope")));
    fold_one(&mut koko, surface("pr.detail:p1:x", json!({"number": 9})));
    assert!(!koko.pr_details.contains_key(&("p1".to_string(), 8)));
    assert_eq!(koko.pr_details.len(), 1);

    fold_one(
        &mut koko,
        surface("visual.frame:v1", json!({"url": "/frame/abc"})),
    );
    assert_eq!(koko.visual_urls["v1"], "http://127.0.0.1:4173/frame/abc");
    fold_one(
        &mut koko,
        surface(
            "visual.frame:v2",
            json!({"url": "https://cdn.example.com/f"}),
        ),
    );
    assert_eq!(koko.visual_urls["v2"], "https://cdn.example.com/f");
    fold_one(
        &mut koko,
        surface("visual.frame:v3", json!({"ticket": "tkt"})),
    );
    assert_eq!(
        koko.visual_urls["v3"],
        "http://127.0.0.1:4173/visual-frame/tkt"
    );
}

#[test]
fn git_log_for_unselected_thread_is_dropped() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        git_graph_loading: true,
        ..Koko::default()
    };
    let result = serde_json::from_value(json!({})).unwrap();
    fold_one(
        &mut koko,
        LinkEvent::GitLog {
            thread_id: "t2".to_string(),
            result: Box::new(result),
        },
    );
    assert!(koko.git_graph_loading, "stale page does not settle loading");
}

#[test]
fn thread_load_failed_page_keeps_banner_first_page_sets_it() {
    let mut koko = Koko {
        transcript: Some(transcript(vec![])),
        ..Koko::default()
    };
    fold_one(
        &mut koko,
        LinkEvent::ThreadLoadFailed {
            thread_id: "t1".to_string(),
            page: true,
            message: "older failed".to_string(),
        },
    );
    assert_eq!(koko.failure, None);
    fold_one(
        &mut koko,
        LinkEvent::ThreadLoadFailed {
            thread_id: "t1".to_string(),
            page: false,
            message: "load failed".to_string(),
        },
    );
    assert_eq!(koko.failure.as_deref(), Some("load failed"));
}

#[test]
fn query_bake_values_and_unknown_source() {
    let mut koko = Koko::default();
    assert_eq!(koko.app_id(), "day.efri.koko");
    assert!(koko.grants().contains("net.websocket wss:"));
    assert!(koko.native().is_some());

    let shell = ShellState::from_value(&koko.query("shellState", &[]).unwrap()).unwrap();
    assert_eq!(shell.phase, "connecting");
    assert_eq!(shell.machine_name, "This computer");
    assert_eq!(shell.draft_label, "Free chat");
    let link = LinkState::from_value(&koko.query("link", &[]).unwrap()).unwrap();
    assert_eq!(link.connection, "connecting");
    for source in [
        "sidebarRows",
        "transcriptRows",
        "searchResults",
        "scheduleRows",
        "m7ChangeRows",
        "usageSummaryRows",
    ] {
        assert_eq!(
            koko.query(source, &[]).unwrap(),
            Value::list(vec![]),
            "{source} bakes empty"
        );
    }
    // State-shaped bakes answer values, not errors.
    for source in [
        "composerState",
        "settingsPanel",
        "m8State",
        "m7Dock",
        "m7Editor",
        "exportState",
    ] {
        assert!(koko.query(source, &[]).is_ok(), "{source}");
    }
    assert!(matches!(
        koko.query("nope", &[]),
        Err(DataError::UnknownSource(source)) if source == "nope"
    ));
}

#[test]
fn parse_link_ticket_exchange_outcomes() {
    let mut store = Store::default();
    // Revoked access is fatal and names pairing, no retry.
    let mut koko = Koko {
        endpoint: Some(endpoint("ws://127.0.0.1:4173/ws")),
        ..Koko::default()
    };
    let answer = koko
        .parse(&mut store, "link", &[], response(401, Vec::new()))
        .unwrap();
    assert!(matches!(answer, Answer::Now(_)));
    assert!(koko.fatal);
    assert_eq!(koko.connection, ConnectionState::NeedsPairing);
    assert!(koko.failure.as_deref().unwrap().contains("Pair it again"));

    // Other failures retry through a fresh ticket request.
    let mut koko = Koko {
        endpoint: Some(endpoint("ws://127.0.0.1:4173/ws")),
        ..Koko::default()
    };
    let answer = koko
        .parse(&mut store, "link", &[], response(500, Vec::new()))
        .unwrap();
    assert_eq!(later_url(answer), "http://127.0.0.1:4173/session");
    assert_eq!(
        koko.failure.as_deref(),
        Some("Connection setup failed (500).")
    );
    assert!(matches!(
        koko.connection,
        ConnectionState::Backoff { .. } | ConnectionState::Connecting
    ));

    // A 200 without a ticket is an unexpected reply, not a socket.
    let mut koko = Koko {
        endpoint: Some(endpoint("ws://127.0.0.1:4173/ws")),
        ..Koko::default()
    };
    let answer = koko
        .parse(&mut store, "link", &[], response(200, b"{}".to_vec()))
        .unwrap();
    assert!(matches!(answer, Answer::Now(_)));
    assert!(
        koko.failure
            .as_deref()
            .unwrap()
            .contains("unexpected reply")
    );

    // A ticket opens the socket with it attached.
    let answer = koko
        .parse(
            &mut store,
            "link",
            &[],
            response(200, br#"{"ticket":"abc"}"#.to_vec()),
        )
        .unwrap();
    assert_eq!(later_url(answer), "ws://127.0.0.1:4173/ws?ticket=abc");
    assert_eq!(koko.connection, ConnectionState::Connecting);
}

#[test]
fn parse_link_closed_retries_unless_fatal() {
    let mut store = Store::default();
    let closed = || Outcome::Closed {
        code: 1006,
        reason: String::new(),
        was_clean: false,
    };
    let mut koko = Koko {
        endpoint: Some(endpoint("ws://127.0.0.1:4173/ws")),
        socket_open: true,
        refresh_in_flight: true,
        ..Koko::default()
    };
    let answer = koko.parse(&mut store, "link", &[], closed()).unwrap();
    assert_eq!(later_url(answer), "http://127.0.0.1:4173/session");
    assert!(!koko.socket_open);
    assert!(!koko.refresh_in_flight);

    koko.fatal = true;
    let answer = koko.parse(&mut store, "link", &[], closed()).unwrap();
    assert!(matches!(answer, Answer::Now(_)), "fatal never retries");
}

#[test]
fn parse_transcript_rows_image_fetch_outcomes() {
    let mut store = Store::default();
    let mut koko = Koko::default();
    // No fetch in flight: rows answer now.
    let answer = koko
        .parse(&mut store, "transcriptRows", &[], response(200, Vec::new()))
        .unwrap();
    assert!(matches!(answer, Answer::Now(_)));
    assert!(koko.image_cache.is_empty());

    // PNG bytes cache as a data URL under the in-flight key.
    koko.image_in_flight = Some("asset:1".to_string());
    let png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    koko.parse(&mut store, "transcriptRows", &[], response(200, png))
        .unwrap();
    assert!(
        koko.image_cache["asset:1"].starts_with("data:image/png;base64,"),
        "{}",
        koko.image_cache["asset:1"]
    );
    assert_eq!(koko.image_in_flight, None);

    // HTTP failure caches its status marker.
    koko.image_in_flight = Some("asset:2".to_string());
    koko.parse(&mut store, "transcriptRows", &[], response(404, Vec::new()))
        .unwrap();
    assert_eq!(koko.image_cache["asset:2"], "error:404");

    // Over the local display cap is its own marker, not the
    // daemon's 50 MB 413.
    koko.image_in_flight = Some("asset:3".to_string());
    koko.parse(
        &mut store,
        "transcriptRows",
        &[],
        response(200, vec![0u8; 8 * 1024 * 1024 + 1]),
    )
    .unwrap();
    assert_eq!(koko.image_cache["asset:3"], "error:toobig");
}

#[test]
fn parse_sidebar_rows_loads_persisted_ui_state() {
    let mut store = Store::default();
    let mut koko = Koko::default();
    let persisted = base64_encode(br#"{"collapsed":["p1"],"filterKind":"pinned"}"#);
    let outcome = Outcome::Storage(
        json!({"base64": persisted, "ok": true})
            .to_string()
            .into_bytes(),
    );
    let answer = koko.parse(&mut store, "sidebarRows", &[], outcome).unwrap();
    assert!(matches!(answer, Answer::Now(_)));
    assert!(koko.ui_loaded);
    assert!(koko.collapsed.contains("p1"));
    assert_eq!(koko.filter.threads, ThreadFilterKind::Pinned);

    // Garbage storage still marks loaded and answers rows.
    let mut koko = Koko::default();
    let answer = koko
        .parse(
            &mut store,
            "sidebarRows",
            &[],
            Outcome::Storage(b"not json".to_vec()),
        )
        .unwrap();
    assert!(matches!(answer, Answer::Now(_)));
    assert!(koko.ui_loaded);
    assert!(koko.collapsed.is_empty());
}

#[test]
fn link_target_captures_socket_resource_only_for_link() {
    let mut store = Store::default();
    let mut koko = Koko {
        fatal: true,
        ..Koko::default()
    };
    let closed = || Outcome::Closed {
        code: 1000,
        reason: String::new(),
        was_clean: true,
    };
    koko.parse_for(Target::Mutation(0), &mut store, "link", &[], closed())
        .unwrap();
    assert_eq!(koko.socket_resource, None, "mutations own no socket");
    koko.parse_for(Target::Resource(7), &mut store, "link", &[], closed())
        .unwrap();
    assert_eq!(koko.socket_resource, Some(7));
    // Other sources never move the socket owner.
    koko.parse_for(
        Target::Resource(9),
        &mut store,
        "toggleProject",
        &[],
        Outcome::Storage(b"{}".to_vec()),
    )
    .unwrap();
    assert_eq!(koko.socket_resource, Some(7));
}
