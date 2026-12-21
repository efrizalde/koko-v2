//! Tests for stale/padded link-event folds (`fold.rs`,
//! `composer/fold.rs`, `transcript_rows.rs`,
//! `requests/surface.rs`): the list folds canonicalize wire
//! identities, but the per-event folds compared them raw —
//! a padded id missed its own card/queue/transcript, and a
//! late event for a thread the person left folded into the
//! open one.

use super::*;
use koko_core::composer::{Delivery, PendingSend, PendingState};
use koko_protocol::transcript::{ContentPart, UserMessage};

fn fold_one(koko: &mut Koko, event: LinkEvent) -> Vec<String> {
    koko.fold(&mut Store::default(), vec![event])
}

fn thread(id: &str) -> ThreadSummary {
    serde_json::from_value(json!({
        "id": id, "project_id": "p1", "title": "T", "status": "idle",
    }))
    .unwrap()
}

fn org(id: &str) -> koko_protocol::projects::ThreadOrg {
    serde_json::from_value(json!({ "id": id })).unwrap()
}

fn pending(id: &str, thread_id: &str) -> PendingSend {
    PendingSend {
        message_id: id.to_string(),
        thread_id: thread_id.to_string(),
        parts: vec![ContentPart::Text {
            text: "hello".to_string(),
        }],
        state: PendingState::Sending,
        delivery: Delivery::Send,
        created_ms: 0,
    }
}

fn queued(id: &str, thread_id: &str) -> koko_protocol::composer::QueuedMessage {
    koko_protocol::composer::QueuedMessage {
        id: id.to_string(),
        thread_id: thread_id.to_string(),
        message: UserMessage { parts: Vec::new() },
    }
}

#[test]
fn thread_created_other_thread_keeps_pending_create() {
    let mut koko = Koko::default();
    koko.composer.create_pending = Some(crate::composer::CreatePending {
        thread_id: "t-new".to_string(),
        message_id: "m1".to_string(),
        parts: Vec::new(),
        key: "project:free".to_string(),
    });
    // Another thread landing first must not eat the create.
    fold_one(
        &mut koko,
        LinkEvent::ThreadCreated {
            thread: Box::new(thread("t-other")),
            org: Box::new(org("t-other")),
        },
    );
    assert!(koko.composer.create_pending.is_some(), "create survives");
    assert_eq!(koko.selected_id, None);
    // The pending thread itself, padded, selects canonically.
    fold_one(
        &mut koko,
        LinkEvent::ThreadCreated {
            thread: Box::new(thread(" t-new ")),
            org: Box::new(org(" t-new ")),
        },
    );
    assert!(koko.composer.create_pending.is_none());
    assert_eq!(koko.selected_id.as_deref(), Some("t-new"));
    assert_eq!(
        koko.transcript.as_ref().map(|s| s.thread_id.as_str()),
        Some("t-new")
    );
}

#[test]
fn send_accepted_and_failed_fold_padded_message_ids() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.pending_sends.add(pending("m1", "t1"));
    fold_one(
        &mut koko,
        LinkEvent::SendAccepted {
            thread_id: " t1 ".to_string(),
            message_id: " m1 ".to_string(),
            turn_id: String::new(),
            queued: true,
        },
    );
    assert!(koko.pending_sends.get("m1").is_none(), "bubble moved");
    assert_eq!(koko.composer.queue.items.len(), 1);
    assert_eq!(koko.composer.queue.items[0].id, "m1");
    assert_eq!(koko.composer.queue.items[0].thread_id, "t1");

    koko.pending_sends.add(pending("m2", "t1"));
    fold_one(
        &mut koko,
        LinkEvent::SendFailed {
            thread_id: "t1".to_string(),
            message_id: " m2".to_string(),
            message: "  ".to_string(),
        },
    );
    let failed = koko.pending_sends.get("m2").unwrap();
    assert!(
        matches!(&failed.state, PendingState::Failed { message } if message.contains("didn't answer")),
        "blank failure copy falls back: {:?}",
        failed.state
    );
    // A blank message id settles nothing.
    fold_one(
        &mut koko,
        LinkEvent::SendFailed {
            thread_id: "t1".to_string(),
            message_id: " ".to_string(),
            message: "boom".to_string(),
        },
    );
    assert!(koko.pending_sends.get("m2").is_some());
}

#[test]
fn queue_changed_canonicalizes_and_stale_failures_drop() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    fold_one(
        &mut koko,
        LinkEvent::QueueChanged {
            thread_id: " t1 ".to_string(),
            messages: vec![
                queued(" q1 ", " t1 "),
                queued("q1", "t1"),
                queued(" ", "t1"),
                queued("q2", "t-other"),
                queued("q3", ""),
            ],
        },
    );
    let ids: Vec<&str> = koko
        .composer
        .queue
        .items
        .iter()
        .map(|m| m.id.as_str())
        .collect();
    assert_eq!(ids, ["q1", "q3"], "junk/stale queue rows drop");
    assert!(
        koko.composer
            .queue
            .items
            .iter()
            .all(|m| m.thread_id == "t1")
    );

    koko.composer.feedback = "keep".to_string();
    fold_one(
        &mut koko,
        LinkEvent::QueueCallFailed {
            thread_id: "t-other".to_string(),
            message_id: "q1".to_string(),
            message: "stale".to_string(),
        },
    );
    fold_one(
        &mut koko,
        LinkEvent::ComposerCallFailed {
            thread_id: Some("t-other".to_string()),
            message: "stale".to_string(),
        },
    );
    assert_eq!(koko.composer.feedback, "keep", "stale failures drop");
    fold_one(
        &mut koko,
        LinkEvent::ComposerCallFailed {
            thread_id: None,
            message: "picker failed".to_string(),
        },
    );
    assert_eq!(koko.composer.feedback, "picker failed");
}

#[test]
fn providers_accounts_and_catalog_fold_junk_identities() {
    let mut koko = Koko::default();
    let providers: Vec<koko_protocol::composer::ProviderStatus> = serde_json::from_value(json!([
        {"kind": " codex ", "models": [{"id": " m1 "}, {"id": "m1"}, {"id": " "}],
         "instances": [" default ", "default", ""]},
        {"kind": "codex"},
        {"kind": " "},
    ]))
    .unwrap();
    fold_one(&mut koko, LinkEvent::Providers { providers });
    assert_eq!(koko.composer.providers.len(), 1);
    assert_eq!(koko.composer.providers[0].kind, "codex");
    assert_eq!(koko.composer.providers[0].models.len(), 1);
    assert_eq!(koko.composer.providers[0].models[0].id, "m1");
    assert_eq!(koko.composer.providers[0].instances, ["default"]);

    let accounts: Vec<koko_protocol::composer::AccountSummary> = serde_json::from_value(json!([
        {"provider": {"kind": " codex ", "instance": " default "}},
        {"provider": {"kind": "codex", "instance": "default"}},
        {"provider": {"kind": " ", "instance": "x"}},
    ]))
    .unwrap();
    fold_one(&mut koko, LinkEvent::Accounts { accounts });
    assert_eq!(koko.composer.accounts.len(), 1);
    assert_eq!(koko.composer.accounts[0].provider.kind, "codex");

    let status: koko_protocol::composer::ProviderStatus =
        serde_json::from_value(json!({"kind": " codex ", "models": [{"id": " m1 "}]})).unwrap();
    fold_one(
        &mut koko,
        LinkEvent::AccountCatalog {
            provider: serde_json::from_value(json!({"kind": " codex ", "instance": " default "}))
                .unwrap(),
            status: Box::new(status),
        },
    );
    assert!(koko.composer.catalogs.contains_key("codex/default"));
    assert_eq!(koko.composer.catalogs["codex/default"].models[0].id, "m1");
    fold_one(
        &mut koko,
        LinkEvent::AccountCatalog {
            provider: serde_json::from_value(json!({"kind": " ", "instance": "x"})).unwrap(),
            status: Box::new(serde_json::from_value(json!({"kind": "x"})).unwrap()),
        },
    );
    assert_eq!(
        koko.composer.catalogs.len(),
        1,
        "blank account keys nothing"
    );
}

#[test]
fn completion_lists_and_branches_fold_junk() {
    let mut koko = Koko {
        draft_project_id: Some("p1".to_string()),
        ..Koko::default()
    };
    koko.composer.files_query = Some("a".to_string());
    fold_one(
        &mut koko,
        LinkEvent::FilesFound {
            query: "a".to_string(),
            files: vec![
                "src/a.rs".to_string(),
                "src/a.rs".to_string(),
                " ".to_string(),
                "src/b c.rs".to_string(),
            ],
            total: 4,
        },
    );
    assert_eq!(koko.composer.files, ["src/a.rs", "src/b c.rs"]);

    koko.composer.skills_key = Some("k".to_string());
    let skills: Vec<koko_protocol::composer::SkillInfo> = serde_json::from_value(json!([
        {"name": " review ", "path": "/s/review"},
        {"name": "review-again", "path": "/s/review"},
        {"name": " ", "path": "/s/blank"},
    ]))
    .unwrap();
    fold_one(
        &mut koko,
        LinkEvent::SkillsFound {
            key: "k".to_string(),
            skills,
        },
    );
    assert_eq!(koko.composer.skills.len(), 1);
    assert_eq!(koko.composer.skills[0].name, "review");

    koko.composer.mention_query = Some("t".to_string());
    let hits: Vec<koko_protocol::model::ThreadSearchHit> = serde_json::from_value(json!([
        {"thread": {"id": " t1 ", "project_id": " p1 ", "title": "One", "status": "idle"}},
        {"thread": {"id": "t1", "project_id": "p1", "title": "Twin", "status": "idle"}},
        {"thread": {"id": " ", "project_id": "p1", "title": "Blank", "status": "idle"}},
    ]))
    .unwrap();
    fold_one(
        &mut koko,
        LinkEvent::MentionThreads {
            query: "t".to_string(),
            hits,
        },
    );
    assert_eq!(koko.composer.mention_threads.len(), 1);
    assert_eq!(koko.composer.mention_threads[0].thread_id, "t1");
    assert_eq!(
        koko.composer.mention_threads[0].project_id.as_deref(),
        Some("p1")
    );

    let result: koko_protocol::composer::GitBranchesResult = serde_json::from_value(json!({
        "current": " main ",
        "branches": [
            {"name": " main ", "upstream": " origin/main "},
            {"name": "main"},
            {"name": " "},
            {"name": "dev", "upstream": " "},
        ],
    }))
    .unwrap();
    fold_one(
        &mut koko,
        LinkEvent::Branches {
            project_id: " p1 ".to_string(),
            result: Box::new(result),
        },
    );
    let names: Vec<&str> = koko
        .composer
        .branches
        .iter()
        .map(|b| b.name.as_str())
        .collect();
    assert_eq!(names, ["main", "dev"]);
    assert_eq!(koko.composer.branch_current, "main");
    assert_eq!(koko.composer.branches[1].upstream, None);
}

#[test]
fn workspace_progress_clamps_counts_and_drops_stale() {
    let mut koko = Koko::default();
    koko.composer.create_pending = Some(crate::composer::CreatePending {
        thread_id: "t-new".to_string(),
        message_id: "m1".to_string(),
        parts: Vec::new(),
        key: "project:free".to_string(),
    });
    let progress = |thread_id: &str, done: u32, total: u32| LinkEvent::WorkspaceProgress {
        progress: Box::new(
            serde_json::from_value(json!({
                "thread_id": thread_id, "done": done, "total": total,
            }))
            .unwrap(),
        ),
    };
    fold_one(&mut koko, progress("t-other", 1, 2));
    assert!(koko.composer.workspace_line.is_empty(), "stale create");
    fold_one(&mut koko, progress(" t-new ", 9, 3));
    assert_eq!(koko.composer.workspace_line, "Preparing workspace… 3 of 3");
}

#[test]
fn stale_snapshot_and_subscription_do_not_seed_open_thread() {
    let mut state = TranscriptState::new("t1");
    state.blocks.push(Block::Assistant {
        id: "a1".to_string(),
        segment: 0,
        turn_id: "turn-1".to_string(),
        seq: 1,
        at: String::new(),
        text: "keep".to_string(),
        thinking: None,
        thinking_complete: true,
        complete: true,
    });
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        transcript: Some(state),
        ..Koko::default()
    };
    let snapshot = |commands: serde_json::Value| {
        Box::new(
            serde_json::from_value::<koko_protocol::transcript::ThreadsGetResult>(json!({
                "thread": {}, "provider_commands": commands,
            }))
            .unwrap(),
        )
    };
    fold_one(
        &mut koko,
        LinkEvent::ThreadSnapshot {
            thread_id: "t-other".to_string(),
            snapshot: snapshot(json!([{"name": "stale"}])),
            page: false,
        },
    );
    assert!(koko.composer.provider_commands.is_empty(), "stale snapshot");
    fold_one(
        &mut koko,
        LinkEvent::ThreadSubscribed {
            thread_id: "t-other".to_string(),
            subscription_id: "s1".to_string(),
            head_seq: 1,
            snapshot: Some(snapshot(json!([{"name": "stale"}]))),
        },
    );
    assert_eq!(
        koko.transcript.as_ref().unwrap().blocks.len(),
        1,
        "stale gap snapshot must not reseed"
    );
    assert!(koko.composer.provider_commands.is_empty());
    // The open thread, padded, folds canonical commands.
    fold_one(
        &mut koko,
        LinkEvent::ThreadSnapshot {
            thread_id: " t1 ".to_string(),
            snapshot: snapshot(json!([
                {"name": " review ", "aliases": [" r ", "r", ""]},
                {"name": "review"},
                {"name": " "},
            ])),
            page: false,
        },
    );
    assert_eq!(koko.composer.provider_commands.len(), 1);
    assert_eq!(koko.composer.provider_commands[0].name, "review");
    assert_eq!(koko.composer.provider_commands[0].aliases, ["r"]);
}

#[test]
fn composer_event_folds_padded_thread_and_blank_names_nothing() {
    let event = |thread_id: Option<&str>, id: &str| koko_protocol::model::RawEvent {
        seq: 1,
        thread_id: thread_id.map(str::to_string),
        at: None,
        kind: Some("message_queued".to_string()),
        body: json!({
            "kind": "message_queued",
            "message": {"id": id, "thread_id": " t1 ",
                        "message": {"parts": [{"type": "text", "text": "next"}]}},
        }),
    };
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.fold_composer_event(&event(Some(" t1 "), " q1 "));
    assert_eq!(koko.composer.queue.items.len(), 1);
    assert_eq!(koko.composer.queue.items[0].id, "q1");
    assert_eq!(koko.composer.queue.items[0].thread_id, "t1");
    koko.fold_composer_event(&event(None, "q2"));
    koko.fold_composer_event(&event(Some(" "), "q3"));
    assert_eq!(
        koko.composer.queue.items.len(),
        1,
        "blank thread folds nowhere"
    );

    // No selection + no thread used to match and fold anyway.
    let mut idle = Koko::default();
    idle.fold_composer_event(&event(None, "q1"));
    assert!(idle.composer.queue.items.is_empty());
}

#[test]
fn info_history_cursor_and_schedule_preview_fold_junk() {
    let mut koko = Koko {
        endpoint: Some(Endpoint {
            ws_url: "wss://studio.example.com/ws".to_string(),
            token: "tok".to_string(),
        }),
        ..Koko::default()
    };
    let info = serde_json::from_value(json!({
        "version": " 0.1.6 ", "protocol_version": 1,
        "environment_id": "env-1", "hostname": " studio ",
        "os": "linux", "arch": "x86_64", "data_dir": "/tmp/k",
        "scopes": [], "started_at": "2026-12-09T00:00:00Z",
        "machine_id": "machine-1",
        "features": [" requests.login.handoff.v1 "],
    }))
    .unwrap();
    fold_one(&mut koko, LinkEvent::Info(Box::new(info)));
    assert_eq!(koko.daemon_version, "0.1.6");
    assert_eq!(koko.machine_name, "studio");
    assert!(koko.requests.login_handoff_feature);

    let page = |cursor: Option<&str>| {
        LinkEvent::HistorySearch(Box::new(
            serde_json::from_value(json!({"threads": [], "next_cursor": cursor})).unwrap(),
        ))
    };
    fold_one(&mut koko, page(Some(" cur-1 ")));
    assert_eq!(koko.search_cursor.as_deref(), Some("cur-1"));
    fold_one(&mut koko, page(Some(" ")));
    assert_eq!(koko.search_cursor, None, "blank cursor pages nowhere");

    koko.m8_editor.kind = "schedule".to_string();
    let preview = |error: Option<&str>, times: Vec<&str>| {
        LinkEvent::SchedulePreview(Box::new(
            serde_json::from_value(json!({"error": error, "times": times})).unwrap(),
        ))
    };
    fold_one(
        &mut koko,
        preview(Some(" "), vec![" Mon 09:00 ", "", "Mon 09:00"]),
    );
    assert_eq!(koko.m8_editor.preview, "Next runs: Mon 09:00");
    fold_one(&mut koko, preview(None, vec![" ", ""]));
    assert_eq!(koko.m8_editor.preview, "No upcoming runs.");
}

#[test]
fn tool_output_and_turn_diff_guard_thread_and_identity() {
    let tool = Block::Tool {
        turn_id: "turn-1".to_string(),
        seq: 1,
        at: String::new(),
        call: koko_protocol::transcript::ToolCall {
            id: "call-1".to_string(),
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
    let mut state = TranscriptState::new("t1");
    state.blocks.push(tool);
    state.hydrating.insert("call-1".to_string());
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        transcript: Some(state),
        ..Koko::default()
    };
    let result = || {
        Box::new(
            serde_json::from_value::<koko_protocol::transcript::ThreadsToolOutputResult>(json!({
                "output": {"ok": true},
            }))
            .unwrap(),
        )
    };
    fold_one(
        &mut koko,
        LinkEvent::ToolOutput {
            thread_id: "t-other".to_string(),
            tool_call_id: "call-1".to_string(),
            result: result(),
        },
    );
    let state = koko.transcript.as_ref().unwrap();
    assert!(
        state.hydrating.contains("call-1"),
        "stale thread paints nothing"
    );
    fold_one(
        &mut koko,
        LinkEvent::ToolOutput {
            thread_id: " t1 ".to_string(),
            tool_call_id: " call-1 ".to_string(),
            result: result(),
        },
    );
    let state = koko.transcript.as_ref().unwrap();
    assert!(state.hydrating.is_empty());
    let Block::Tool { output, .. } = &state.blocks[0] else {
        panic!("tool block");
    };
    assert!(output.is_some());

    let diff = || {
        Box::new(
            serde_json::from_value::<koko_protocol::transcript::ThreadsDiffResult>(json!({
                "patch": "",
                "files": [
                    {"path": "a.bin", "binary": true},
                    {"path": "a.bin", "binary": true},
                    {"path": " ", "binary": true},
                ],
            }))
            .unwrap(),
        )
    };
    fold_one(
        &mut koko,
        LinkEvent::TurnDiff {
            thread_id: "t-other".to_string(),
            turn_id: "turn-1".to_string(),
            diff: diff(),
        },
    );
    assert!(koko.transcript.as_ref().unwrap().diffs.is_empty());
    fold_one(
        &mut koko,
        LinkEvent::TurnDiff {
            thread_id: "t1".to_string(),
            turn_id: " turn-1 ".to_string(),
            diff: diff(),
        },
    );
    let state = koko.transcript.as_ref().unwrap();
    assert_eq!(state.diffs["turn-1"].diff.as_ref().unwrap().files.len(), 1);
    assert!(state.patches.contains_key("turn-1:a.bin"));
}

#[test]
fn thread_load_failed_stale_drops_and_blank_copy_falls_back() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    fold_one(
        &mut koko,
        LinkEvent::ThreadLoadFailed {
            thread_id: "t-other".to_string(),
            page: false,
            message: "stale".to_string(),
        },
    );
    assert_eq!(koko.failure, None);
    fold_one(
        &mut koko,
        LinkEvent::ThreadLoadFailed {
            thread_id: " t1 ".to_string(),
            page: false,
            message: " ".to_string(),
        },
    );
    assert!(
        koko.failure
            .as_deref()
            .is_some_and(|f| !f.trim().is_empty()),
        "blank failure still explains itself"
    );
}

#[test]
fn approvals_progress_and_answers_fold_by_identity() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        transcript: Some(TranscriptState::new("t1")),
        ..Koko::default()
    };
    let approvals: Vec<koko_protocol::transcript::ApprovalRequest> =
        serde_json::from_value(json!([
            {"id": " a1 ", "thread_id": " t1 ", "turn_id": " turn-1 "},
            {"id": "a1", "thread_id": "t1"},
            {"id": " ", "thread_id": "t1"},
            {"id": "a2", "thread_id": "t-other"},
            {"id": "a3", "thread_id": ""},
        ]))
        .unwrap();
    fold_one(&mut koko, LinkEvent::ApprovalsListed { approvals });
    let pending = &koko.transcript.as_ref().unwrap().pending_approvals;
    let ids: Vec<&str> = pending.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["a1", "a3"]);
    assert_eq!(pending[0].thread_id, "t1");
    assert_eq!(pending[0].turn_id, "turn-1");

    let progress = |id: &str| LinkEvent::RequestProgress {
        progress: Box::new(
            serde_json::from_value(json!({"approval_id": id, "thread_id": " t1 "})).unwrap(),
        ),
    };
    fold_one(&mut koko, progress(" a1 "));
    assert!(koko.requests.progress.contains_key("a1"));
    fold_one(&mut koko, progress(" "));
    assert_eq!(koko.requests.progress.len(), 1, "blank keys no card");

    koko.requests.sending_id = "a1".to_string();
    koko.requests.secret_value = "hunter2".to_string();
    fold_one(
        &mut koko,
        LinkEvent::RequestAnswered {
            approval_id: " ".to_string(),
        },
    );
    assert_eq!(koko.requests.sending_id, "a1", "blank settles nothing");
    assert_eq!(koko.requests.secret_value, "hunter2");
    fold_one(
        &mut koko,
        LinkEvent::RequestAnswered {
            approval_id: " a1 ".to_string(),
        },
    );
    assert!(koko.requests.sending_id.is_empty());
    assert!(koko.requests.secret_value.is_empty());
}

#[test]
fn raw_event_kind_and_archive_fold_padded_spellings() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.threads.push(thread("t1"));
    let event = koko_protocol::model::RawEvent {
        seq: 1,
        thread_id: Some(" t1 ".to_string()),
        at: None,
        kind: Some(" thread_archived ".to_string()),
        body: json!({}),
    };
    koko.fold_event(&event);
    assert!(koko.threads.is_empty(), "padded kind/thread still archives");
    assert_eq!(koko.selected_id, None);
}
