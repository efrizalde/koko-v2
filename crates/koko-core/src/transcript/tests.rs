use super::detail_rows::markdown_rows;
use super::*;
use koko_protocol::transcript::decode_entry;
use serde_json::json;

fn snapshot(entries: &[Value], last_seq: i64) -> koko_protocol::transcript::ThreadsGetResult {
    serde_json::from_value(json!({
        "thread": {"id": "t1", "last_seq": last_seq},
        "transcript": entries,
        "next_before_seq": 3,
        "as_of_seq": last_seq,
    }))
    .unwrap()
}

#[test]
fn approval_row_text_marks_full_access_origin() {
    let approval = ApprovalRequest {
        summary: "run the tests".to_string(),
        ..Default::default()
    };
    assert_eq!(
        approval_row_text(
            &approval,
            Some(&ApprovalDecision::AllowOnce),
            ApprovalOrigin::FullAccess,
        ),
        "Allowed run the tests (auto)"
    );
    assert_eq!(
        approval_row_text(
            &approval,
            Some(&ApprovalDecision::AllowOnce),
            ApprovalOrigin::Manual,
        ),
        "Allowed run the tests"
    );
}

#[test]
fn seed_and_group_settled_turn() {
    let snap = snapshot(
        &[
            json!({"role": "user", "id": "m1", "turn_id": "turn1", "seq": 1,
                   "message": {"parts": [{"type": "text", "text": "hi"}]},
                   "at": "2026-12-09T06:00:00Z"}),
            json!({"role": "assistant", "id": "a1", "turn_id": "turn1", "seq": 2,
                   "segment": 0, "text": "working on it", "complete": true,
                   "at": "2026-12-09T06:00:01Z"}),
            json!({"role": "tool_call", "turn_id": "turn1", "seq": 3,
                   "call": {"id": "c1", "name": "Read", "input": {"file_path": "/a/b/c.rs"}},
                   "output": "contents", "is_error": false, "complete": true,
                   "at": "2026-12-09T06:00:02Z"}),
            json!({"role": "assistant", "id": "a2", "turn_id": "turn1", "seq": 4,
                   "segment": 0, "text": "done **now**", "thinking": "hmm",
                   "complete": true, "at": "2026-12-09T06:00:03Z"}),
            json!({"role": "turn_summary", "turn_id": "turn1", "seq": 5,
                   "stop_reason": "completed", "usage": {}, "duration_ms": 4200,
                   "terminal_message_id": "a2", "at": "2026-12-09T06:00:04Z"}),
        ],
        5,
    );
    let mut state = TranscriptState::new("t1");
    state.seed(&snap);
    assert_eq!(state.blocks.len(), 5);
    let groups = group_turns(&state.blocks);
    assert_eq!(groups.len(), 1);
    let group = &groups[0];
    assert!(!group.running);
    let answer = group.answer.as_ref().unwrap();
    assert_eq!(answer.text, "done **now**");
    assert_eq!(answer.thinking.as_deref(), Some("hmm"));
    // Work holds the interim prose + tool, not the answer.
    assert_eq!(group.work.len(), 2);

    let ctx = RowContext {
        now_ms: crate::sidebar::parse_rfc3339_ms("2026-12-09T06:05:00Z").unwrap(),
        utc_offset_min: 0,
        provider_label: "Claude Code".to_string(),
        machine: None,
        pending: Vec::new(),
        thread_is_subagent: false,
        selected_thread_id: "t1".to_string(),
    };
    let rows = build_rows(&state, &ctx);
    let kinds: Vec<&str> = rows.iter().map(|r| r.kind).collect();
    assert_eq!(
        kinds,
        [
            "earlier", "date", "user", "work", "prose", "footer", "spacer"
        ]
    );
    assert_eq!(rows[0].text, "Scroll up for earlier messages");
    assert_eq!(rows[3].text, "Worked for 4s");
    assert_eq!(rows[1].text, "Today · Wednesday, Dec 9, 2026");
    // The hover footer rides on the bubble row (no layout row of
    // its own): copy text, clock, and actions are the user's.
    let user = &rows[2];
    assert_eq!(user.detail_text, "hi");
    assert_eq!(user.meta, "6:00 AM");
    assert!(user.can_copy && user.can_save);
    assert_eq!(user.action_id, "copy");
    assert_eq!(user.secondary_id, "save-note");
}

#[test]
fn work_runs_fold_into_summary_rows() {
    let snap = snapshot(
        &[
            json!({"role": "user", "id": "m1", "turn_id": "turn1", "seq": 1,
                   "message": {"parts": [{"type": "text", "text": "fix it"}]},
                   "at": "2026-12-09T06:00:00Z"}),
            json!({"role": "tool_call", "turn_id": "turn1", "seq": 2,
                   "call": {"id": "c1", "name": "Edit",
                            "input": {"file_path": "/a/reserve.ts"}},
                   "output": "ok", "is_error": false, "complete": true,
                   "at": "2026-12-09T06:00:01Z"}),
            json!({"role": "tool_call", "turn_id": "turn1", "seq": 3,
                   "call": {"id": "c2", "name": "Bash",
                            "input": {"command": "bun test"}},
                   "output": "pass", "is_error": false, "complete": true,
                   "at": "2026-12-09T06:00:02Z"}),
            json!({"role": "tool_call", "turn_id": "turn1", "seq": 4,
                   "call": {"id": "c3", "name": "Grep",
                            "input": {"pattern": "markPaid", "path": "src/checkout"}},
                   "output": "boom", "is_error": true, "complete": true,
                   "at": "2026-12-09T06:00:03Z"}),
            json!({"role": "assistant", "id": "a2", "turn_id": "turn1", "seq": 5,
                   "segment": 0, "text": "done", "complete": true,
                   "at": "2026-12-09T06:00:04Z"}),
            json!({"role": "turn_summary", "turn_id": "turn1", "seq": 6,
                   "stop_reason": "completed", "usage": {}, "duration_ms": 9000,
                   "terminal_message_id": "a2", "at": "2026-12-09T06:00:05Z"}),
        ],
        6,
    );
    let mut state = TranscriptState::new("t1");
    state.seed(&snap);
    let ctx = RowContext {
        now_ms: crate::sidebar::parse_rfc3339_ms("2026-12-09T06:05:00Z").unwrap(),
        utc_offset_min: 0,
        provider_label: "Claude Code".to_string(),
        machine: None,
        pending: Vec::new(),
        thread_is_subagent: false,
        selected_thread_id: "t1".to_string(),
    };
    state.toggle_disclosure("work:turn1", DisclosureDefault::Closed);
    let rows = build_rows(&state, &ctx);
    let run = rows.iter().find(|r| r.kind == "run").unwrap();
    assert_eq!(run.text, "Edited 1 file · ran 1 command");
    assert_eq!(run.meta, "1 failed");
    assert!(!rows.iter().any(|r| r.kind == "tool"));
    state.toggle_disclosure(&run.key, DisclosureDefault::Closed);
    let rows = build_rows(&state, &ctx);
    let tools: Vec<&TranscriptRow> = rows.iter().filter(|r| r.kind == "tool").collect();
    assert_eq!(tools.len(), 3);
    assert!(tools.iter().all(|r| r.indent));
    assert_eq!(
        tools[2].text,
        "Failed to search for markPaid in src/checkout"
    );
    assert_eq!(tools[2].icon, "alert");
}

#[test]
fn reconcile_places_final_thinking_exactly_once() {
    let mut state = TranscriptState::new("t1");
    state.seed(&snapshot(&[], 0));
    let mut ev = |seq, kind: Value| {
        let event = koko_protocol::transcript::decode_event(&kind);
        state.apply_event(seq, Some("turn1"), "2026-12-09T06:00:00Z", &event)
    };
    assert!(ev(
        1,
        json!({"kind": "turn_started", "message_id": "m1",
        "message": {"parts": [{"type": "text", "text": "go"}]}})
    ));
    assert!(ev(
        2,
        json!({"kind": "assistant_text_delta", "message_id": "a1", "delta": "Hel"})
    ));
    assert!(ev(
        3,
        json!({"kind": "tool_call_started",
        "call": {"id": "c1", "name": "Bash", "input": {"command": "ls"}}})
    ));
    assert!(ev(
        4,
        json!({"kind": "assistant_text_delta", "message_id": "a1", "delta": "lo"})
    ));
    assert!(ev(
        5,
        json!({"kind": "assistant_message_completed", "message_id": "a1",
        "text": "Hello!", "thinking": "plan"})
    ));
    assert!(ev(
        6,
        json!({"kind": "turn_completed", "stop_reason": "completed",
        "usage": {}, "duration_ms": 1000, "terminal_message_id": "a1"})
    ));
    let groups = group_turns(&state.blocks);
    let answer = groups[0].answer.as_ref().unwrap();
    assert_eq!(answer.text, "Hello!");
    // Not "planplanplan": one copy across all segments.
    assert_eq!(answer.thinking.as_deref(), Some("plan"));

    // A thinking-only completion keeps its thinking.
    let mut state = TranscriptState::new("t1");
    state.seed(&snapshot(&[], 0));
    let mut ev = |seq, kind: Value| {
        let event = koko_protocol::transcript::decode_event(&kind);
        state.apply_event(seq, Some("turn1"), "2026-12-09T06:00:00Z", &event)
    };
    assert!(ev(
        1,
        json!({"kind": "turn_started", "message_id": "m1",
        "message": {"parts": [{"type": "text", "text": "go"}]}})
    ));
    assert!(ev(
        2,
        json!({"kind": "assistant_message_completed", "message_id": "a1",
        "text": "", "thinking": "only thinking"})
    ));
    assert!(ev(
        3,
        json!({"kind": "turn_completed", "stop_reason": "completed",
        "usage": {}, "duration_ms": 1000, "terminal_message_id": "a1"})
    ));
    let groups = group_turns(&state.blocks);
    assert_eq!(
        groups[0].answer.as_ref().unwrap().thinking.as_deref(),
        Some("only thinking")
    );
}

#[test]
fn fold_deltas_and_reconcile() {
    let mut state = TranscriptState::new("t1");
    state.seed(&snapshot(&[], 0));
    let mut ev = |seq, kind: Value| {
        let event = koko_protocol::transcript::decode_event(&kind);
        state.apply_event(seq, Some("turn1"), "2026-12-09T06:00:00Z", &event)
    };
    assert!(ev(
        1,
        json!({"kind": "turn_started", "message_id": "m1",
        "message": {"parts": [{"type": "text", "text": "go"}]}})
    ));
    assert!(ev(
        2,
        json!({"kind": "assistant_text_delta", "message_id": "a1", "delta": "Hel"})
    ));
    assert!(ev(
        3,
        json!({"kind": "assistant_text_delta", "message_id": "a1", "delta": "lo"})
    ));
    // Duplicate seq is a no-op.
    assert!(!ev(
        3,
        json!({"kind": "assistant_text_delta", "message_id": "a1", "delta": "x"})
    ));
    assert!(ev(
        4,
        json!({"kind": "tool_call_started",
        "call": {"id": "c1", "name": "Bash", "input": {"command": "ls"}}})
    ));
    // Text after a tool opens a new segment.
    assert!(ev(
        5,
        json!({"kind": "assistant_text_delta", "message_id": "a1", "delta": " world"})
    ));
    assert!(ev(
        6,
        json!({"kind": "assistant_message_completed", "message_id": "a1",
        "text": "Hello world!", "thinking": null})
    ));
    assert!(ev(
        7,
        json!({"kind": "turn_completed", "stop_reason": "completed",
        "usage": {}, "duration_ms": 1000, "terminal_message_id": "a1"})
    ));
    let groups = group_turns(&state.blocks);
    assert_eq!(groups[0].answer.as_ref().unwrap().text, "Hello world!");
}

#[test]
fn markdown_split_and_diff() {
    let parts = split_markdown("intro\n\n```rust\nfn main() {}\n```\n\n![cat](cat.png)\n\nend");
    assert_eq!(parts.len(), 4);
    assert!(matches!(&parts[1], MarkdownPart::Code { lang, .. } if lang == "rust"));
    assert!(matches!(&parts[2], MarkdownPart::Image { src, .. } if src == "cat.png"));
    let runs = split_diff_runs("@@ -1 +1 @@\n-old\n+new\n ctx");
    assert_eq!(runs.len(), 4);
    assert_eq!(runs[1].kind, "removed");
    assert!(looks_like_patch("--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b"));
    // Tables split into tablerow rows around prose.
    let mut rows = Vec::new();
    markdown_rows(
        "before\n\n| A | B |\n| --- | --- |\n| `x` | 1 |\n\nafter",
        "k",
        &mut rows,
    );
    let kinds: Vec<&str> = rows.iter().map(|r| r.kind).collect();
    assert_eq!(kinds, ["prose", "tablerow", "tablerow", "prose"]);
    assert_eq!(rows[1].extra, "header");
    assert_eq!(rows[1].text, "A\tB");
    assert_eq!(rows[2].text, "`x`\t1");
    assert_eq!(clock_time("2026-12-08T03:00:00Z", 0), "3:00 AM");
    assert_eq!(clock_time("2026-12-08T15:04:00Z", 0), "3:04 PM");
    assert_eq!(clock_time("2026-12-09T02:13:00Z", 420), "9:13 AM");
    assert_eq!(day_key("2026-12-08T20:30:00Z", 420), "2026-12-09");
}

#[test]
fn tool_lines_and_failure_card() {
    let read = ToolCall {
        id: "1".into(),
        name: "Read".into(),
        input: json!({"file_path": "/home/x/src/main.rs"}),
        parent_id: None,
    };
    let tl = tool_line(&read, ToolCompletion::Complete);
    assert_eq!(tl.verb, "Read");
    assert_eq!(tl.detail, "…/src/main.rs");
    let grep = ToolCall {
        id: "2".into(),
        name: "Grep".into(),
        input: json!({"pattern": "todo", "path": "src"}),
        parent_id: None,
    };
    assert_eq!(
        tool_line(&grep, ToolCompletion::Running).detail,
        "for todo in src"
    );

    let problem: Problem = serde_json::from_value(json!({
        "kind": "tool_missing", "subject": "claude", "detail": "spawn claude ENOENT"
    }))
    .unwrap();
    let card = failure_card(Some(&problem), "err", "Claude Code", None);
    assert_eq!(card.title, "Install Claude Code to send your message");
    assert_eq!(
        card.body,
        "Claude Code isn't installed on this computer, or Koko can't find it."
    );
    assert_eq!(card.primary.unwrap().label, "Install Claude Code");
    assert_eq!(card.tone, "info");
    let bare = failure_card(None, "boom", "Claude Code", None);
    assert_eq!(bare.title, "Couldn't finish this reply");
    assert!(bare.primary.is_none());
    assert_eq!(bare.tone, "danger");

    // A daemon problem with its own title and hint (ACP session
    // reopen failure) renders both verbatim.
    let reopen: Problem = serde_json::from_value(json!({
        "kind": "internal", "subject": "acp",
        "title": "Echo couldn't reopen this conversation",
        "hint": "Try again, or start a new thread if it keeps happening.",
        "detail": "session/load echo-session-1: method not found: session/load"
    }))
    .unwrap();
    let card = failure_card(Some(&reopen), "err", "Echo", None);
    assert_eq!(card.title, "Echo couldn't reopen this conversation");
    assert_eq!(
        card.body,
        "Try again, or start a new thread if it keeps happening."
    );
}

fn test_ctx() -> RowContext {
    RowContext {
        now_ms: crate::sidebar::parse_rfc3339_ms("2026-12-09T06:05:00Z").unwrap(),
        utc_offset_min: 0,
        provider_label: "Claude Code".to_string(),
        machine: None,
        pending: Vec::new(),
        thread_is_subagent: false,
        selected_thread_id: "t1".to_string(),
    }
}

#[test]
fn earlier_row_loading_and_error_states() {
    let mut state = TranscriptState::new("t1");
    state.seed(&snapshot(
        &[
            json!({"role": "user", "id": "m1", "turn_id": "turn1", "seq": 4,
                   "message": {"parts": [{"type": "text", "text": "hi"}]},
                   "at": "2026-12-09T06:00:00Z"}),
        ],
        4,
    ));
    state.note_page_started(3);
    let rows = build_rows(&state, &test_ctx());
    assert_eq!(rows[0].kind, "earlier");
    assert_eq!(rows[0].text, "Loading earlier messages…");
    assert!(rows[0].live);
    state.note_page_failed(3, "Network down");
    let rows = build_rows(&state, &test_ctx());
    assert_eq!(rows[0].text, "Network down");
    assert!(rows[0].error);
    assert_eq!(rows[0].action_id, "retry-earlier");
    assert_eq!(rows[0].extra, "Retry");
}

#[test]
fn subagent_prompt_clamp_toggles() {
    let prompt = (1..=8)
        .map(|i| format!("line {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let snap = snapshot(
        &[
            json!({"role": "user", "id": "m1", "turn_id": "turn1", "seq": 1,
                   "message": {"parts": [{"type": "text", "text": prompt}]},
                   "at": "2026-12-09T06:00:00Z"}),
        ],
        1,
    );
    let mut state = TranscriptState::new("t1");
    state.seed(&snap);
    let mut ctx = test_ctx();
    ctx.thread_is_subagent = true;
    let rows = build_rows(&state, &ctx);
    let user = rows.iter().find(|r| r.kind == "user").unwrap();
    assert!(user.clamped);
    assert_eq!(user.text.lines().count(), 6);
    let toggle = rows.iter().find(|r| r.kind == "prompttoggle").unwrap();
    assert_eq!(toggle.text, "Show full prompt");
    assert_eq!(toggle.toggle, "prompt:2026-12-09T06:00:00Z");
    state.toggle_disclosure(&toggle.toggle, DisclosureDefault::Closed);
    let rows = build_rows(&state, &ctx);
    let user = rows.iter().find(|r| r.kind == "user").unwrap();
    assert!(!user.clamped);
    assert_eq!(user.text.lines().count(), 8);
    let toggle = rows.iter().find(|r| r.kind == "prompttoggle").unwrap();
    assert_eq!(toggle.text, "Show less");
    // Non-subagent threads never clamp.
    let rows = build_rows(&state, &test_ctx());
    assert!(!rows.iter().any(|r| r.kind == "prompttoggle"));
}

#[test]
fn launch_groups_fold_consecutive_launches() {
    let snap = snapshot(
        &[
            json!({"role": "user", "id": "m1", "turn_id": "turn1", "seq": 1,
                   "message": {"parts": [{"type": "text", "text": "go"}]},
                   "at": "2026-12-09T06:00:00Z"}),
            json!({"role": "tool_call", "turn_id": "turn1", "seq": 2,
                   "call": {"id": "c1", "name": "Task",
                            "input": {"description": "Search the repo", "provider": "codex"}},
                   "output": "done", "is_error": false, "complete": true,
                   "at": "2026-12-09T06:00:01Z"}),
            json!({"role": "assistant", "id": "a1", "turn_id": "turn1", "seq": 3,
                   "segment": 0, "text": "", "thinking": "planning", "complete": true,
                   "at": "2026-12-09T06:00:02Z"}),
            json!({"role": "tool_call", "turn_id": "turn1", "seq": 4,
                   "call": {"id": "c2", "name": "Task",
                            "input": {"description": "Write tests"}},
                   "output": "done", "is_error": false, "complete": true,
                   "at": "2026-12-09T06:00:03Z"}),
            json!({"role": "tool_call", "turn_id": "turn1", "seq": 5,
                   "call": {"id": "c3", "name": "koko_agent_delegate",
                            "input": {"description": "Review", "provider": "claude-code"}},
                   "output": "done", "is_error": false, "complete": true,
                   "at": "2026-12-09T06:00:04Z"}),
            json!({"role": "tool_call", "turn_id": "turn1", "seq": 6,
                   "call": {"id": "c4", "name": "koko_agent_delegate",
                            "input": {"description": "Verify"}},
                   "output": "boom", "is_error": true, "complete": true,
                   "at": "2026-12-09T06:00:05Z"}),
            json!({"role": "assistant", "id": "a2", "turn_id": "turn1", "seq": 7,
                   "segment": 0, "text": "done", "complete": true,
                   "at": "2026-12-09T06:00:06Z"}),
            json!({"role": "turn_summary", "turn_id": "turn1", "seq": 8,
                   "stop_reason": "completed", "usage": {}, "duration_ms": 9000,
                   "terminal_message_id": "a2", "at": "2026-12-09T06:00:07Z"}),
        ],
        8,
    );
    let mut state = TranscriptState::new("t1");
    state.seed(&snap);
    state.toggle_disclosure("work:turn1", DisclosureDefault::Closed);
    let rows = build_rows(&state, &test_ctx());
    let groups: Vec<&TranscriptRow> = rows.iter().filter(|r| r.kind == "launchgroup").collect();
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].text, "2 subagents");
    assert_eq!(groups[0].key, "subagents:tool:c1");
    assert_eq!(groups[0].detail, "2 done");
    assert!(!groups[0].expanded);
    assert_eq!(groups[1].text, "2 delegated agents");
    assert_eq!(groups[1].key, "delegations:tool:c3");
    assert_eq!(groups[1].detail, "1 done · 1 failed");
    assert!(groups[1].expanded); // failed opens by default
    // Held thinking renders above the subagent group.
    let thinking_at = rows.iter().position(|r| r.kind == "thinking").unwrap();
    let group_at = rows.iter().position(|r| r.kind == "launchgroup").unwrap();
    assert!(thinking_at < group_at);
    let members: Vec<&TranscriptRow> = rows.iter().filter(|r| r.kind == "launchmember").collect();
    assert_eq!(members.len(), 2); // only the open delegation group
    assert_eq!(members[0].text, "Review");
    assert_eq!(members[0].meta, "claude-code");
    assert!(members.iter().all(|r| r.indent && r.depth == 1));
    assert_eq!(members[1].detail, "Failed");
    // Explicit disclosure opens the subagent group too.
    state.toggle_disclosure("subagents:tool:c1", DisclosureDefault::Closed);
    let rows = build_rows(&state, &test_ctx());
    let members: Vec<&TranscriptRow> = rows.iter().filter(|r| r.kind == "launchmember").collect();
    assert_eq!(members.len(), 4);
    assert_eq!(members[0].text, "Search the repo");
    assert_eq!(members[0].meta, "codex");
}

#[test]
fn pull_request_and_visual_presentation() {
    let detail: koko_protocol::surfaces::PullRequestDetail = serde_json::from_value(json!({
        "number": 42, "title": "Fix checkout", "state": "open", "draft": false,
        "head": "fix/checkout", "base": "main", "additions": 10, "deletions": 3,
        "merge_state_status": "dirty", "review_decision": "changes_requested",
        "checks": {"passed": 3, "failed": 1, "pending": 0, "total": 4},
        "url": "https://example.test/pr/42"
    }))
    .unwrap();
    let p = pull_request_presentation(&detail);
    assert_eq!(p.state_word, "Has conflicts");
    assert_eq!(p.checks_label, "1 failing");
    assert_eq!(p.review_label, "Changes requested");
    assert_eq!(p.diffstat, "+10 -3");
    assert_eq!(p.branch_label, "fix/checkout → main");
    assert!(!p.can_merge);
    assert_eq!(p.merge_block_reason, "Has conflicts");
    let r = pull_request_detail_row(&detail);
    assert_eq!(r.kind, "pr");
    assert_eq!(r.action_params, "42");
    assert_eq!(r.action_id, "");

    let visual = HtmlVisual {
        id: "v1".to_string(),
        title: String::new(),
        height: 320,
    };
    let vp = visual_presentation(&visual, VisualSupport::StaticOnly);
    assert_eq!(vp.title, "Visual");
    assert_eq!(vp.status, "Static preview");
    assert_eq!(vp.mode, "static");
    assert!(vp.can_open_browser);
}

#[test]
fn unknown_entry_decodes_tolerantly() {
    let entry = decode_entry(&json!({"role": "future_thing", "seq": 9, "turn_id": "t"}));
    assert!(matches!(entry, TranscriptEntry::Unknown { .. }));
    assert_eq!(entry.seq(), 9);
}

#[test]
fn export_markdown_names_turns_and_tools() {
    let mut state = TranscriptState::new("t1");
    state.blocks = vec![
        Block::User {
            id: "u1".into(),
            turn_id: "turn-1".into(),
            seq: 1,
            at: String::new(),
            message: UserMessage {
                parts: vec![ContentPart::Text {
                    text: "Fix it".into(),
                }],
            },
        },
        Block::Assistant {
            id: "a1".into(),
            segment: 0,
            turn_id: "turn-1".into(),
            seq: 2,
            at: String::new(),
            text: "Done.".into(),
            thinking: Some("secret reasoning".into()),
            thinking_complete: true,
            complete: true,
        },
    ];
    let md = export_markdown(&state, "Fix the test");
    assert_eq!(
        md,
        "# Fix the test\n\n## You\n\nFix it\n\n## Assistant\n\nDone.\n"
    );
    assert!(!md.contains("secret reasoning"));
}

fn user_block(turn: &str, seq: i64) -> Block {
    Block::User {
        id: format!("u{seq}"),
        turn_id: turn.to_string(),
        seq,
        at: format!("2026-12-09T06:00:{seq:02}Z"),
        message: UserMessage::default(),
    }
}

fn assistant_block(turn: &str, seq: i64, id: &str, text: &str, thinking: Option<&str>) -> Block {
    Block::Assistant {
        id: id.to_string(),
        segment: 0,
        turn_id: turn.to_string(),
        seq,
        at: String::new(),
        text: text.to_string(),
        thinking: thinking.map(str::to_string),
        thinking_complete: true,
        complete: true,
    }
}

fn end_block(turn: &str, seq: i64, reason: StopReason, terminal: Option<&str>) -> Block {
    Block::TurnEnd {
        turn_id: turn.to_string(),
        seq,
        at: String::new(),
        stop_reason: reason,
        usage: Usage::default(),
        cost_usd: None,
        duration_ms: 0,
        terminal_message_id: terminal.map(str::to_string),
        error: None,
        problem: None,
    }
}

#[test]
fn group_turns_empty_and_running() {
    assert_eq!(group_turns(&[]).len(), 0);
    let blocks = vec![
        user_block("t1", 1),
        assistant_block("t1", 2, "a1", "working", None),
    ];
    let groups = group_turns(&blocks);
    assert_eq!(groups.len(), 1);
    assert!(groups[0].running);
    assert_eq!(groups[0].prompt, Some(0));
    assert_eq!(groups[0].started_at, "2026-12-09T06:00:01Z");
    assert!(groups[0].answer.is_none());
    assert_eq!(groups[0].work, vec![1]);
    // No prompt loaded (history page): not running, no start time.
    let orphan = vec![assistant_block("t9", 1, "a1", "hi", None)];
    let groups = group_turns(&orphan);
    assert!(!groups[0].running);
    assert_eq!(groups[0].prompt, None);
    assert_eq!(groups[0].started_at, "");
}

#[test]
fn group_turns_completed_fallback_picks_last_nonempty() {
    let blocks = vec![
        user_block("t1", 1),
        assistant_block("t1", 2, "a1", "first", None),
        assistant_block("t1", 3, "a2", "final", Some("thinking")),
        assistant_block("t1", 4, "a3", "   ", None),
        end_block("t1", 5, StopReason::Completed, None),
    ];
    let groups = group_turns(&blocks);
    let answer = groups[0].answer.as_ref().expect("fallback answer");
    assert_eq!(answer.message_id, "a2", "blank tail segment skipped");
    assert_eq!(answer.text, "final");
    assert_eq!(answer.thinking.as_deref(), Some("thinking"));
    assert_eq!(answer.first_index, 2);
    // Interim + blank segments stay work; the answer leaves it.
    assert_eq!(groups[0].work, vec![1, 3]);
    assert!(!groups[0].running);
}

#[test]
fn group_turns_fallback_skips_blank_id_segments() {
    // The last non-empty segment has a blank id: picking it
    // would join every blank-id segment into one answer.
    // The fallback takes the last identified message, and
    // with none identified there is no answer at all.
    let blocks = vec![
        user_block("t1", 1),
        assistant_block("t1", 2, "", "anonymous one", None),
        assistant_block("t1", 3, "a1", "identified", None),
        assistant_block("t1", 4, "  ", "anonymous two", None),
        end_block("t1", 5, StopReason::Completed, None),
    ];
    let groups = group_turns(&blocks);
    let answer = groups[0].answer.as_ref().expect("identified answer");
    assert_eq!(answer.message_id, "a1");
    assert_eq!(answer.text, "identified");
    assert_eq!(groups[0].work, vec![1, 3], "blank segments stay work");

    let blocks = vec![
        user_block("t1", 1),
        assistant_block("t1", 2, "", "anonymous", None),
        end_block("t1", 3, StopReason::Completed, Some("  ")),
    ];
    let groups = group_turns(&blocks);
    assert!(groups[0].answer.is_none());
    assert_eq!(groups[0].work, vec![1]);
}

#[test]
fn group_turns_no_fallback_when_not_completed() {
    for reason in [
        StopReason::Interrupted,
        StopReason::Error,
        StopReason::MaxTurns,
    ] {
        let blocks = vec![
            user_block("t1", 1),
            assistant_block("t1", 2, "a1", "partial", None),
            end_block("t1", 3, reason, None),
        ];
        let groups = group_turns(&blocks);
        assert!(groups[0].answer.is_none(), "{reason:?}");
        assert_eq!(groups[0].work, vec![1], "partial stays chronological");
    }
    // A terminal id naming no loaded message yields no answer, and
    // does not fall back to another message.
    let blocks = vec![
        user_block("t1", 1),
        assistant_block("t1", 2, "a1", "text", None),
        end_block("t1", 3, StopReason::Completed, Some("missing")),
    ];
    let groups = group_turns(&blocks);
    assert!(groups[0].answer.is_none());
    assert_eq!(groups[0].work, vec![1]);
}

#[test]
fn group_turns_answer_segments_join_in_order() {
    let blocks = vec![
        user_block("t1", 1),
        assistant_block("t1", 2, "a1", "Hello ", Some("first ")),
        assistant_block("t1", 3, "a2", "interim", None),
        assistant_block("t1", 4, "a1", "world", Some("second")),
        end_block("t1", 5, StopReason::Completed, Some("a1")),
    ];
    let groups = group_turns(&blocks);
    let answer = groups[0].answer.as_ref().expect("answer");
    assert_eq!(answer.text, "Hello world");
    assert_eq!(answer.thinking.as_deref(), Some("first second"));
    assert_eq!(answer.first_index, 1);
    assert_eq!(groups[0].work, vec![2]);
    // No thinking anywhere reads as None, not an empty string.
    let blocks = vec![
        user_block("t1", 1),
        assistant_block("t1", 2, "a1", "done", Some("")),
        end_block("t1", 3, StopReason::Completed, Some("a1")),
    ];
    assert!(
        group_turns(&blocks)[0]
            .answer
            .as_ref()
            .expect("answer")
            .thinking
            .is_none()
    );
}

#[test]
fn group_turns_padded_turn_and_answer_identities_fold() {
    // Padded spellings of one turn are one group under the
    // canonical id, and a padded terminal/segment id still
    // joins the answer instead of leaving it as work.
    let blocks = vec![
        user_block(" t1 ", 1),
        assistant_block("t1", 2, " a1 ", "Hello ", None),
        assistant_block(" t1", 3, "a1", "world", None),
        end_block("t1 ", 4, StopReason::Completed, Some(" a1 ")),
    ];
    let groups = group_turns(&blocks);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].turn_id, "t1");
    let answer = groups[0].answer.as_ref().expect("answer");
    assert_eq!(answer.message_id, "a1");
    assert_eq!(answer.text, "Hello world");
    assert_eq!(groups[0].work, [] as [usize; 0]);
    // A blank terminal id names nothing: the completed
    // fallback still picks the final message.
    let blocks = vec![
        user_block("t1", 1),
        assistant_block("t1", 2, "a1", "final", None),
        end_block("t1", 3, StopReason::Completed, Some("  ")),
    ];
    let groups = group_turns(&blocks);
    assert_eq!(
        groups[0].answer.as_ref().expect("fallback").message_id,
        "a1"
    );
}

#[test]
fn files_card_finds_padded_diff_patch_and_reverted_keys() {
    let mut state = TranscriptState::new("t1");
    state.blocks = vec![
        user_block("t1", 1),
        assistant_block("t1", 2, "a1", "done", None),
        end_block("t1", 3, StopReason::Completed, Some("a1")),
    ];
    // Diff/patch/reverted state keyed under padded turn
    // spellings still belongs to the canonical group.
    state.diffs.insert(
        " t1 ".to_string(),
        TurnDiffState {
            requested: true,
            diff: Some(koko_protocol::transcript::ThreadsDiffResult {
                files: vec![koko_protocol::transcript::DiffFile {
                    path: "a.rs".to_string(),
                    additions: 1,
                    ..Default::default()
                }],
                ..Default::default()
            }),
        },
    );
    state.patches.insert(
        " t1 :a.rs".to_string(),
        PatchState::Loaded("patch text".to_string()),
    );
    state.disclosures.insert("patch:t1:a.rs".to_string(), true);
    let ctx = RowContext {
        now_ms: 0,
        utc_offset_min: 0,
        provider_label: String::new(),
        machine: None,
        pending: Vec::new(),
        thread_is_subagent: false,
        selected_thread_id: "t1".to_string(),
    };
    let rows = build_rows(&state, &ctx);
    let file = rows.iter().find(|r| r.kind == "file").expect("file row");
    assert_eq!(file.detail_text, "patch text");
    // A padded reverted entry hides the card.
    state.reverted_turns.insert(" t1 ".to_string());
    let rows = build_rows(&state, &ctx);
    assert!(rows.iter().all(|r| r.kind != "files" && r.kind != "file"));
}

#[test]
fn group_turns_images_gallery_only_once_settled() {
    let image = Block::Image {
        id: "img1".to_string(),
        turn_id: "t1".to_string(),
        seq: 2,
        at: String::new(),
        source: "file:///x.png".to_string(),
        media: None,
    };
    // While running the image stays in sequence as work.
    let running = vec![user_block("t1", 1), image.clone()];
    let groups = group_turns(&running);
    assert_eq!(groups[0].work, vec![1]);
    assert_eq!(groups[0].images, Vec::<usize>::new());
    // Settled with an answer: the image moves to the gallery.
    let settled = vec![
        user_block("t1", 1),
        image,
        assistant_block("t1", 3, "a1", "done", None),
        end_block("t1", 4, StopReason::Completed, Some("a1")),
    ];
    let groups = group_turns(&settled);
    assert_eq!(groups[0].images, vec![1]);
    assert_eq!(groups[0].work, Vec::<usize>::new());
}

#[test]
fn group_turns_interleaved_order_markers_and_second_prompt() {
    let marker = Block::Marker {
        turn_id: "t2".to_string(),
        seq: 6,
        at: String::new(),
        kind: MarkerKind::SessionCleared,
    };
    let blocks = vec![
        user_block("t1", 1),
        user_block("t2", 2),
        assistant_block("t1", 3, "a1", "one", None),
        user_block("t1", 4),
        assistant_block("t2", 5, "a2", "two", None),
        marker,
        end_block("t2", 7, StopReason::Completed, Some("a2")),
    ];
    let groups = group_turns(&blocks);
    // First-appearance order, indices stay global.
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].turn_id, "t1");
    assert_eq!(groups[1].turn_id, "t2");
    assert!(groups[0].running, "t1 never settled");
    // The second user block in a turn is work, not the prompt.
    assert_eq!(groups[0].prompt, Some(0));
    assert_eq!(groups[0].work, vec![2, 3]);
    assert_eq!(groups[1].markers, vec![5]);
    assert_eq!(groups[1].end, Some(6));
    assert_eq!(groups[1].work, Vec::<usize>::new());
}

#[test]
fn tool_output_text_shapes_and_priority() {
    assert_eq!(tool_output_text(&json!("raw")), "raw");
    assert_eq!(tool_output_text(&Value::Null), "");
    assert_eq!(tool_output_text(&json!(42)), "42");
    assert_eq!(tool_output_text(&json!(true)), "true");
    // First known string key wins, in documented priority order.
    assert_eq!(
        tool_output_text(&json!({"stdout": "out", "text": "txt"})),
        "txt"
    );
    assert_eq!(
        tool_output_text(&json!({"message": "msg", "stdout": "out"})),
        "out"
    );
    // Non-string values under known keys fall through.
    assert_eq!(
        tool_output_text(&json!({"text": 3, "output": "fallback"})),
        "fallback"
    );
    // Content-block arrays concatenate their text blocks.
    assert_eq!(
        tool_output_text(&json!({"content": [{"text": "a"}, {"type": "image"}, {"text": "b"}]})),
        "ab"
    );
    assert_eq!(
        tool_output_text(&json!([{"text": "x"}, {"text": "y"}])),
        "xy"
    );
    // Unknown shapes render as pretty JSON rather than vanishing.
    assert!(tool_output_text(&json!({"weird": [1]})).contains("\"weird\""));
    assert!(tool_output_text(&json!([1, 2])).contains('1'));
}

#[test]
fn tool_result_language_from_file_name_only() {
    let call = |name: &str, path: &str| ToolCall {
        id: "1".into(),
        name: name.into(),
        input: json!({"file_path": path}),
        parent_id: None,
    };
    assert_eq!(tool_result_language(&call("Read", "/a/b/main.rs")), "rs");
    assert_eq!(tool_result_language(&call("Read", "/a/b/Main.RS")), "rs");
    assert_eq!(tool_result_language(&call("view", "C:\\src\\lib.rs")), "rs");
    // Dotted directory, no extension on the file itself.
    assert_eq!(tool_result_language(&call("Read", "/a.b/Makefile")), "text");
    assert_eq!(tool_result_language(&call("Read", "/a/file.")), "text");
    assert_eq!(tool_result_language(&call("Read", "/a/.gitignore")), "text");
    assert_eq!(
        tool_result_language(&call("Read", "/a/archive.tar.gz")),
        "gz"
    );
    // Non-read tools never claim a language.
    assert_eq!(tool_result_language(&call("Bash", "/a/main.rs")), "text");
    assert_eq!(
        tool_result_language(&call("Read", "/a/file.verylongextension")),
        "text"
    );
}

#[test]
fn prepend_page_merges_older_blocks_and_moves_cursor() {
    let page = |entries: &[Value], next_before_seq: Value| {
        serde_json::from_value::<koko_protocol::transcript::ThreadsGetResult>(json!({
            "thread": {"id": "t1", "last_seq": 10},
            "transcript": entries,
            "next_before_seq": next_before_seq,
            "as_of_seq": 10,
        }))
        .unwrap()
    };
    let user = |id: &str, seq: i64, text: &str| {
        json!({"role": "user", "id": id, "turn_id": "turn1", "seq": seq,
               "message": {"parts": [{"type": "text", "text": text}]},
               "at": "2026-12-09T06:00:00Z"})
    };
    let mut state = TranscriptState::new("t1");
    state.seed(&page(&[user("m2", 5, "newer copy")], json!(5)));
    assert_eq!(state.next_before_seq, Some(5));

    // Loading/error state is keyed to the current cursor only.
    assert!(!state.page_loading());
    state.note_page_started(5);
    assert!(state.page_loading());
    state.note_page_failed(5, "boom");
    assert!(!state.page_loading());
    assert_eq!(state.page_error_text(), Some("boom"));
    // Retrying the same cursor clears the error.
    state.note_page_started(5);
    assert_eq!(state.page_error_text(), None);

    // The older page carries an earlier beginning of m2 (seq 4)
    // plus m1; the older beginning wins, order is by seq.
    state.prepend_page(&page(
        &[user("m1", 2, "first"), user("m2", 4, "older beginning")],
        json!(2),
    ));
    let ids: Vec<String> = state.blocks.iter().map(Block::id).collect();
    assert_eq!(ids, vec!["user:m1", "user:m2"]);
    assert_eq!(state.blocks[1].seq(), 4);
    assert_eq!(state.next_before_seq, Some(2));
    assert!(!state.page_loading());
    assert_eq!(state.page_error_text(), None);

    // An equal-seq copy in a later page does not replace the
    // existing block, and a null cursor ends paging.
    state.prepend_page(&page(&[user("m1", 2, "stale copy")], Value::Null));
    assert_eq!(state.blocks.len(), 2);
    match &state.blocks[0] {
        Block::User { message, .. } => assert_eq!(user_text(message), "first"),
        other => panic!("expected user block, got {other:?}"),
    }
    assert_eq!(state.next_before_seq, None);
    state.note_page_started(2);
    assert!(!state.page_loading());
}

#[test]
fn user_message_part_helpers() {
    let message: koko_protocol::transcript::UserMessage = serde_json::from_value(json!({
        "parts": [
            {"type": "text", "text": "see "},
            {"type": "file_mention", "path": "src/main.rs"},
            {"type": "text", "text": " and "},
            {"type": "skill", "name": "deploy", "path": "/skills/deploy"},
            {"type": "attachment", "asset_id": "a1", "name": "log.txt",
             "media_type": "text/plain"},
            {"type": "image", "media_type": "image/png", "data": "AAAA"},
        ]
    }))
    .unwrap();
    assert_eq!(user_text(&message), "see @src/main.rs and $deploy");
    assert_eq!(system_row_text(&message), None);
    assert_eq!(
        user_attachments(&message),
        vec![(
            "log.txt".to_string(),
            "text/plain".to_string(),
            "a1".to_string()
        )]
    );
    assert_eq!(
        user_images(&message),
        vec!["data:image/png;base64,AAAA".to_string()]
    );
}

#[test]
fn user_copy_text_prefers_text_parts_and_falls_back_to_rendered() {
    let message = UserMessage {
        parts: vec![
            ContentPart::Text {
                text: "fix ".to_string(),
            },
            ContentPart::FileMention {
                path: "src/main.rs".to_string(),
            },
            ContentPart::Text {
                text: "please".to_string(),
            },
        ],
    };
    // Copy is the literal text parts only, mentions excluded.
    assert_eq!(user_copy_text(&message), "fix please");
    // No text parts: fall back to the rendered bubble text.
    let mention_only = UserMessage {
        parts: vec![
            ContentPart::FileMention {
                path: "src/main.rs".to_string(),
            },
            ContentPart::Skill {
                name: "deploy".to_string(),
                path: "/skills/deploy".to_string(),
            },
        ],
    };
    assert_eq!(user_copy_text(&mention_only), "@src/main.rs$deploy");
    // Whitespace-only text parts also fall back.
    let blank = UserMessage {
        parts: vec![
            ContentPart::Text {
                text: "  \n".to_string(),
            },
            ContentPart::FileMention {
                path: "a.rs".to_string(),
            },
        ],
    };
    assert_eq!(user_copy_text(&blank), "  \n@a.rs");
    assert_eq!(user_copy_text(&UserMessage::default()), "");
}

#[test]
fn entry_to_block_drops_unknown_and_non_root_content() {
    let unknown = decode_entry(&json!({"role": "future_thing", "seq": 1}));
    assert!(entry_to_block(&unknown).is_none());
    let subagent = decode_entry(&json!({
        "role": "assistant", "id": "a1", "turn_id": "t", "seq": 2,
        "segment": 0, "text": "subagent work", "complete": true,
        "origin": {"kind": "agent", "task_id": "task-1"},
        "at": "2026-12-09T06:00:01Z"
    }));
    assert!(entry_to_block(&subagent).is_none());
    let root = decode_entry(&json!({
        "role": "assistant", "id": "a2", "turn_id": "t", "seq": 3,
        "segment": 0, "text": "root answer", "complete": true,
        "at": "2026-12-09T06:00:02Z"
    }));
    assert!(matches!(
        entry_to_block(&root),
        Some(Block::Assistant { text, .. }) if text == "root answer"
    ));
    let user = decode_entry(&json!({
        "role": "user", "id": "m1", "turn_id": "t", "seq": 1,
        "message": {"parts": [{"type": "text", "text": "hi"}]},
        "at": "2026-12-09T06:00:00Z"
    }));
    assert!(matches!(
        entry_to_block(&user),
        Some(Block::User { id, seq: 1, .. }) if id == "m1"
    ));
}

fn tool_call(name: &str, input: Value) -> ToolCall {
    ToolCall {
        id: "1".into(),
        name: name.into(),
        input,
        parent_id: None,
    }
}

#[test]
fn tool_line_verbs_cover_kinds_and_tenses() {
    let cases = [
        (
            "Bash",
            json!({"command": "ls"}),
            "command",
            "Ran",
            "Running",
        ),
        (
            "Read",
            json!({"file_path": "src/main.rs"}),
            "read",
            "Read",
            "Reading",
        ),
        (
            "Grep",
            json!({"pattern": "todo"}),
            "search",
            "Searched",
            "Searching",
        ),
        ("Ls", json!({"path": "src"}), "list", "Listed", "Listing"),
        (
            "Write",
            json!({"file_path": "a.txt"}),
            "write",
            "Wrote",
            "Writing",
        ),
        (
            "Edit",
            json!({"file_path": "a.txt"}),
            "edit",
            "Edited",
            "Editing",
        ),
        (
            "WebFetch",
            json!({"url": "https://x.test"}),
            "fetch",
            "Fetched",
            "Fetching",
        ),
        (
            "Task",
            json!({"description": "dig"}),
            "delegate",
            "Delegated",
            "Delegating",
        ),
        (
            "TodoWrite",
            json!({}),
            "plan",
            "Updated the plan",
            "Updating the plan",
        ),
        (
            "ViewImage",
            json!({"path": "a.png"}),
            "image",
            "Viewed",
            "Viewing",
        ),
        ("Frobnicate", json!({}), "other", "Used", "Using"),
    ];
    for (name, input, kind, done, running) in cases {
        let call = tool_call(name, input);
        let complete = tool_line(&call, ToolCompletion::Complete);
        assert_eq!(
            (complete.kind, complete.verb.as_str()),
            (kind, done),
            "{name}"
        );
        let live = tool_line(&call, ToolCompletion::Running);
        assert_eq!((live.kind, live.verb.as_str()), (kind, running), "{name}");
    }
}

#[test]
fn tool_line_command_title_strips_only_whole_words() {
    let detail = |title: &str| {
        tool_line(
            &tool_call("Bash", json!({"title": title})),
            ToolCompletion::Complete,
        )
        .detail
    };
    assert_eq!(detail("Run: bun test"), "bun test");
    assert_eq!(detail("Execute build"), "build");
    assert_eq!(detail("Terminal: ls -la"), "ls -la");
    // A title that merely starts with those letters is not a
    // command prefix and must survive whole.
    assert_eq!(detail("Runner diagnostics"), "Runner diagnostics");
    assert_eq!(detail("Commandeer the fleet"), "Commandeer the fleet");
    // A bare "terminal" title names nothing.
    assert_eq!(detail("terminal"), "");
}

#[test]
fn tool_line_web_search_names_the_web() {
    for name in ["WebSearch", "SearchWeb"] {
        let tl = tool_line(
            &tool_call(name, json!({"query": "rust traits"})),
            ToolCompletion::Complete,
        );
        assert_eq!(tl.kind, "search", "{name}");
        assert_eq!(tl.detail, "the web for rust traits", "{name}");
    }
    let bare = tool_line(&tool_call("WebSearch", json!({})), ToolCompletion::Running);
    assert_eq!(bare.detail, "the web");
}

#[test]
fn tool_line_edit_patch_paths_dedupe_and_skip_dev_null() {
    let patch = "--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1 +1 @@\n-x\n+y\n\
                 --- /dev/null\n+++ b/src/b.rs\t2026-12-20 05:00:00\n@@ -0,0 +1 @@\n+z\n\
                 --- a/src/a.rs\n+++ b/src/a.rs\n@@ -2 +2 @@\n-p\n+q\n";
    let tl = tool_line(
        &tool_call("ApplyPatch", json!({"patch": patch})),
        ToolCompletion::Complete,
    );
    assert_eq!(tl.kind, "edit");
    // The tab-separated timestamp is not part of the path, the
    // repeated file is listed once, /dev/null never appears.
    assert_eq!(tl.detail, "src/a.rs, src/b.rs");
}

#[test]
fn tool_line_compact_paths() {
    let detail = |path: &str| {
        tool_line(
            &tool_call("Read", json!({"file_path": path})),
            ToolCompletion::Complete,
        )
        .detail
    };
    assert_eq!(detail("main.rs"), "main.rs");
    assert_eq!(detail("src/main.rs"), "src/main.rs");
    assert_eq!(detail("/home/x/src/main.rs"), "…/src/main.rs");
    assert_eq!(detail("C:\\Users\\x\\src\\main.rs"), "…/src/main.rs");
    assert_eq!(detail("src/"), "src");
    assert_eq!(detail("."), "current directory");
    assert_eq!(detail(".."), "parent directory");
    assert_eq!(detail("/"), "");
    assert_eq!(detail("file:///home/x/src/main.rs"), "…/src/main.rs");
}

#[test]
fn tool_line_humanizes_unknown_names() {
    let detail =
        |name: &str| tool_line(&tool_call(name, json!({})), ToolCompletion::Complete).detail;
    assert_eq!(detail("frobnicate_widget"), "frobnicate widget");
    assert_eq!(detail("mcp.getURLPath"), "get URL path");
    assert_eq!(detail("server.doThing"), "do thing");
    // A detail from the input wins over the humanized name.
    let tl = tool_line(
        &tool_call("frobnicate", json!({"query": "why"})),
        ToolCompletion::Complete,
    );
    assert_eq!(tl.detail, "why");
}

#[test]
fn tool_line_titled_calls_name_the_kind() {
    // ACP-style titles: the leading verb picks the kind even
    // when the tool name itself is generic.
    let tl = tool_line(
        &tool_call("Bash", json!({"title": "Reading tests/checkout.rs"})),
        ToolCompletion::Running,
    );
    assert_eq!(tl.kind, "read");
    assert_eq!(tl.verb, "Reading");
    assert_eq!(tl.detail, "tests/checkout.rs");
    // An unrecognized leading word leaves the command fallback.
    let tl = tool_line(
        &tool_call("Bash", json!({"title": "Pondering deeply"})),
        ToolCompletion::Complete,
    );
    assert_eq!(tl.kind, "command");
    assert_eq!(tl.detail, "Pondering deeply");
}

fn problem(kind: &str, subject: Option<&str>) -> Problem {
    let mut value = json!({ "kind": kind, "detail": "raw detail" });
    if let Some(subject) = subject {
        value["subject"] = json!(subject);
    }
    serde_json::from_value(value).unwrap()
}

#[test]
fn failure_card_signed_out_without_subject_names_provider() {
    // No subject: the title must not start with a blank label
    // (" is signed out"); the thread's provider names it instead,
    // like the guarded update/not-found branches fall back.
    let card = failure_card(
        Some(&problem("signed_out", None)),
        "err",
        "Claude Code",
        None,
    );
    assert_eq!(card.title, "Claude Code is signed out");
    assert_eq!(card.primary.unwrap().id, "sign_in");
    let remote = failure_card(
        Some(&problem("signed_out", Some(""))),
        "err",
        "Codex",
        Some("box"),
    );
    assert_eq!(remote.title, "Codex is signed out on box");
    // A named subject still wins over the provider label.
    let named = failure_card(
        Some(&problem("signed_out", Some("gh"))),
        "err",
        "Claude Code",
        None,
    );
    assert_eq!(named.title, "GitHub CLI is signed out");
    // Neither subject nor provider: still a readable title.
    let bare = failure_card(Some(&problem("signed_out", None)), "err", "", None);
    assert_eq!(bare.title, "Your agent is signed out");
}

#[test]
fn failure_card_access_kinds_matrix() {
    let offline = failure_card(Some(&problem("offline", None)), "err", "Codex", Some("box"));
    assert_eq!(offline.title, "Couldn't reach Codex on box");
    assert_eq!(offline.tone, "neutral");
    assert_eq!(offline.detail, "raw detail");

    let update = failure_card(
        Some(&problem("update_needed", Some("codex"))),
        "err",
        "Codex",
        None,
    );
    assert_eq!(update.title, "Update Codex");
    assert_eq!(update.primary.unwrap().id, "update_agent");
    let update_koko = failure_card(
        Some(&problem("update_needed", None)),
        "err",
        "Codex",
        Some("box"),
    );
    assert_eq!(update_koko.title, "Update Koko to send your message");
    assert_eq!(update_koko.body, "This needs a newer Koko on box.");

    // A model subject offers another model; attachment/gh subjects
    // are plain not-found with a refresh.
    let model = failure_card(
        Some(&problem("not_found", Some("gpt-9"))),
        "err",
        "Codex",
        None,
    );
    assert_eq!(model.title, "Gpt-9 couldn't use this model");
    assert_eq!(model.primary.unwrap().id, "choose_model");
    for subject in ["attachment", "github_remote", "gh"] {
        let card = failure_card(
            Some(&problem("not_found", Some(subject))),
            "err",
            "Codex",
            None,
        );
        assert_eq!(card.title, "Couldn't send your message", "{subject}");
        assert_eq!(card.primary.unwrap().label, "Refresh", "{subject}");
    }

    let invalid = failure_card(Some(&problem("invalid_input", None)), "err", "Codex", None);
    assert_eq!(invalid.title, "Couldn't send your message");
    assert!(invalid.primary.is_none());
    assert_eq!(invalid.tone, "warning");

    let conflict = failure_card(Some(&problem("conflict", None)), "err", "Codex", None);
    assert_eq!(conflict.primary.unwrap().id, "retry");
    assert_eq!(conflict.tone, "warning");

    // Unknown kinds keep the generic stopped card.
    let unknown = failure_card(Some(&problem("quantum", None)), "err", "Codex", None);
    assert_eq!(unknown.title, "Codex stopped before it could answer");
    assert_eq!(unknown.tone, "danger");
}

#[test]
fn failure_card_rate_limit_reset_and_daemon_action_override() {
    let mut p = problem("permission", Some("rate_limit"));
    p.hint = Some("Your limit resets at 9pm. More words follow.".to_string());
    let card = failure_card(Some(&p), "err", "Codex", None);
    assert_eq!(card.title, "Codex reached its usage limit");
    assert_eq!(
        card.body,
        "Your limit resets at 9pm. Wait for the limit to reset, \
         or use another account or model, then send your message again."
    );
    assert_eq!(card.primary.unwrap().id, "use_another_account");

    // A decimal in the reset time is not the sentence end.
    p.hint = Some("Your limit resets at 3.30 PM. More words follow.".to_string());
    let card = failure_card(Some(&p), "err", "Codex", None);
    assert!(
        card.body.starts_with("Your limit resets at 3.30 PM. Wait"),
        "{}",
        card.body
    );

    // A hint that is not a reset sentence is not spliced in.
    p.hint = Some("Slow down.".to_string());
    let card = failure_card(Some(&p), "err", "Codex", None);
    assert!(card.body.starts_with("Wait for the limit"));

    // Daemon-supplied actions replace the built-in ones.
    let p: Problem = serde_json::from_value(json!({
        "kind": "offline",
        "action": {"id": "reconnect", "label": "Reconnect"},
        "secondary": {"id": "details", "label": "Details"}
    }))
    .unwrap();
    let card = failure_card(Some(&p), "err", "Codex", None);
    assert_eq!(card.primary.unwrap().id, "reconnect");
    assert_eq!(card.secondary.unwrap().id, "details");
    // No daemon detail: the raw error becomes the detail.
    assert_eq!(card.detail, "err");
}

fn pr_detail(value: Value) -> koko_protocol::surfaces::PullRequestDetail {
    serde_json::from_value(value).unwrap()
}

#[test]
fn pr_presentation_state_and_merge_block_matrix() {
    let cases = [
        (json!({"state": "merged"}), "Merged", "Already merged"),
        (json!({"state": "closed"}), "Closed", "Closed"),
        (
            json!({"state": "open", "draft": true}),
            "Draft",
            "Draft pull request",
        ),
        (
            json!({"state": "open", "merge_state_status": "BLOCKED"}),
            "Open",
            "Blocked by branch protection",
        ),
        (
            json!({"state": "open", "merge_state_status": "behind"}),
            "Open",
            "Branch is behind base",
        ),
        (
            json!({"state": "open", "merge_state_status": "clean"}),
            "Open",
            "",
        ),
        (json!({"state": ""}), "Open", ""),
        (json!({"state": "queued"}), "Queued", ""),
    ];
    for (value, word, block) in cases {
        let p = pull_request_presentation(&pr_detail(value));
        assert_eq!(p.state_word, word);
        assert_eq!(p.merge_block_reason, block);
        assert_eq!(p.can_merge, block.is_empty());
        // Untitled PRs fall back to their number.
        assert_eq!(p.title, "#0");
        assert_eq!(p.branch_label, "");
    }
    // Draft beats a blocked merge state in the reason, conflicts
    // beat draft in the state word.
    let p = pull_request_presentation(&pr_detail(
        json!({"state": "open", "draft": true, "merge_state_status": "dirty"}),
    ));
    assert_eq!(p.state_word, "Has conflicts");
    assert_eq!(p.merge_block_reason, "Draft pull request");
}

#[test]
fn pr_presentation_review_labels() {
    let cases = [
        ("approved", "open", "Approved"),
        ("changes_requested", "open", "Changes requested"),
        ("commented", "open", "Commented"),
        ("dismissed", "open", "Review dismissed"),
        ("review_required", "open", "Needs review"),
        ("", "open", "Needs review"),
        ("", "merged", ""),
        ("awaiting_re_review", "open", "Awaiting re review"),
    ];
    for (decision, state, label) in cases {
        let p = pull_request_presentation(&pr_detail(
            json!({"state": state, "review_decision": decision}),
        ));
        assert_eq!(p.review_label, label, "{decision}/{state}");
    }
}

#[test]
fn pr_checks_label_shapes() {
    let label = |checks: Value| {
        pull_request_presentation(&pr_detail(json!({"state": "open", "checks": checks})))
            .checks_label
    };
    assert_eq!(label(json!("success")), "Checks passing");
    assert_eq!(label(json!("FAILURE")), "Checks failing");
    assert_eq!(label(json!("running")), "Checks pending");
    assert_eq!(label(json!("")), "No checks");
    assert_eq!(label(json!("skipped")), "skipped");
    assert_eq!(label(json!(null)), "No checks");
    assert_eq!(label(json!({})), "No checks");
    assert_eq!(label(json!({"state": "passing"})), "Checks passing");
    assert_eq!(label(json!({"status": "failing"})), "Checks failing");
    // Counts: failing outranks pending, total grows to the sum.
    assert_eq!(
        label(json!({"passed": 2, "failed": 1, "pending": 3, "total": 4})),
        "1 failing"
    );
    assert_eq!(
        label(json!({"passed": 2, "pending": 1, "total": 2})),
        "1 pending"
    );
    assert_eq!(
        label(json!({"passed": 2, "total": 1})),
        "2/2 checks passing"
    );
    assert_eq!(label(json!({"total": 0})), "No checks");
    // Array of runs: conclusion wins, unknown words are pending.
    assert_eq!(
        label(json!([
            {"conclusion": "success"},
            {"conclusion": "timed_out"},
            {"status": "in_progress"},
            {"conclusion": "cancelled"}
        ])),
        "2 failing"
    );
    assert_eq!(
        label(json!([{"conclusion": "success"}, {"state": "passed"}])),
        "2/2 checks passing"
    );
    assert_eq!(label(json!([])), "No checks");
}

#[test]
fn pr_checks_label_huge_counts_do_not_overflow() {
    // Daemon-supplied counts near u64::MAX must saturate, not
    // overflow-panic (debug) or wrap to a small total (release).
    let p = pull_request_presentation(&pr_detail(json!({
        "state": "open",
        "checks": {"passed": u64::MAX, "failed": 0, "pending": 1}
    })));
    assert_eq!(p.checks_label, "1 pending");
    let p = pull_request_presentation(&pr_detail(json!({
        "state": "open",
        "checks": {"passed": u64::MAX, "total": u64::MAX}
    })));
    assert_eq!(p.checks_label, format!("{0}/{0} checks passing", u64::MAX));
}

#[test]
fn visual_presentation_live_and_approval_decisions() {
    let visual = HtmlVisual {
        id: "v1".to_string(),
        title: "  Chart  ".to_string(),
        height: 0,
    };
    let live = visual_presentation(&visual, VisualSupport::Live);
    assert_eq!(live.title, "  Chart  ");
    assert_eq!(live.status, "Live visual");
    assert_eq!(live.mode, "live");
    assert_eq!(live.height, 0);

    let approval = ApprovalRequest {
        summary: "run the tests".to_string(),
        ..Default::default()
    };
    let text = |decision: Option<&ApprovalDecision>| {
        approval_row_text(&approval, decision, ApprovalOrigin::Manual)
    };
    assert_eq!(
        text(Some(&ApprovalDecision::AllowAlways)),
        "Always allowed run the tests"
    );
    assert_eq!(
        text(Some(&ApprovalDecision::Deny { reason: None })),
        "Denied run the tests"
    );
    assert_eq!(
        text(Some(&ApprovalDecision::Submit {
            response: json!({})
        })),
        "Answered: run the tests"
    );
    assert_eq!(text(None), "Waiting to approve run the tests");
    assert_eq!(
        text(Some(&ApprovalDecision::Unknown)),
        "Waiting to approve run the tests"
    );

    // No summary: the tool line's detail names the action.
    let bare = ApprovalRequest {
        tool_name: "Read".to_string(),
        input: json!({"file_path": "/home/x/src/main.rs"}),
        ..Default::default()
    };
    assert_eq!(
        approval_row_text(
            &bare,
            Some(&ApprovalDecision::AllowOnce),
            ApprovalOrigin::Manual
        ),
        "Allowed …/src/main.rs"
    );
}

#[test]
fn markdown_table_escaped_pipes_and_empty_cells() {
    // `\|` inside a cell is a literal pipe (union types in prose
    // tables), not a cell boundary; empty cells keep their place.
    let mut rows = Vec::new();
    markdown_rows(
        "| Type | Note |\n| --- | --- |\n| string \\| null | |\n| a | b \\| c |",
        "k",
        &mut rows,
    );
    let texts: Vec<&str> = rows.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(texts, ["Type\tNote", "string | null\t", "a\tb | c"]);
    assert_eq!(rows[0].extra, "header");

    // A separator-looking line without a header pipe run is prose,
    // and a lone header with no separator stays prose too.
    let mut rows = Vec::new();
    markdown_rows("| just | pipes |\nno separator here", "k", &mut rows);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].kind, "prose");
}

#[test]
fn markdown_table_escaped_backslash_leaves_pipe_a_separator() {
    // `\\|` is an escaped backslash followed by a cell
    // boundary, not a literal pipe: the row keeps both
    // cells, and a trailing `\\|` still ends with the
    // outer pipe instead of minting an empty cell.
    let mut rows = Vec::new();
    markdown_rows(
        "| Path | Note |\n| --- | --- |\n| C:\\\\ | drive |\n| a\\\\| b |",
        "k",
        &mut rows,
    );
    let texts: Vec<&str> = rows.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(texts, ["Path\tNote", "C:\\\tdrive", "a\\\tb"]);
    // Three backslashes: a literal backslash plus a
    // literal pipe inside one cell.
    let mut rows = Vec::new();
    markdown_rows(
        "| A | B |\n| --- | --- |\n| x\\\\\\|y | z |",
        "k",
        &mut rows,
    );
    let texts: Vec<&str> = rows.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(texts, ["A\tB", "x\\|y\tz"]);
}

#[test]
fn pr_checks_skipped_runs_are_not_pending() {
    let label = |checks: Value| {
        pull_request_presentation(&pr_detail(json!({"state": "open", "checks": checks})))
            .checks_label
    };
    // Skipped/neutral runs settled without a verdict: they
    // must not read as pending forever.
    assert_eq!(
        label(json!([
            {"conclusion": "success"},
            {"conclusion": "skipped"},
            {"conclusion": "neutral"}
        ])),
        "1/3 checks passing"
    );
    assert_eq!(
        label(json!([{"conclusion": "skipped"}])),
        "0/1 checks passing"
    );
    // A total with no breakdown falls back to the state word
    // instead of "0/N checks passing".
    assert_eq!(
        label(json!({"total": 5, "state": "success"})),
        "Checks passing"
    );
    assert_eq!(label(json!({"total": 5})), "No checks");
}

#[test]
fn group_turns_terminal_empty_and_interleaved() {
    // The terminal message is the answer even when its text is
    // empty (reasoning-only settlement): no fallback to an
    // earlier interim message.
    let blocks = vec![
        user_block("t1", 1),
        assistant_block("t1", 2, "a1", "interim", None),
        assistant_block("t1", 3, "a2", "", Some("thought")),
        end_block("t1", 4, StopReason::Completed, Some("a2")),
    ];
    let groups = group_turns(&blocks);
    let answer = groups[0].answer.as_ref().expect("terminal answer");
    assert_eq!(answer.message_id, "a2");
    assert_eq!(answer.text, "");
    assert_eq!(answer.thinking.as_deref(), Some("thought"));
    assert_eq!(groups[0].work, vec![1]);

    // Interleaved turns keep first-seen order; a second user
    // block in one turn is work, not a second prompt.
    let blocks = vec![
        user_block("t1", 1),
        user_block("t2", 2),
        user_block("t1", 3),
        assistant_block("t2", 4, "a1", "hi", None),
    ];
    let groups = group_turns(&blocks);
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].turn_id, "t1");
    assert_eq!(groups[0].prompt, Some(0));
    assert_eq!(groups[0].work, vec![2]);
    assert_eq!(groups[1].turn_id, "t2");
    assert_eq!(groups[1].work, vec![3]);
}

#[test]
fn disclosure_default_resolves_to_expanded_state() {
    assert!(DisclosureDefault::Open.is_open());
    assert!(!DisclosureDefault::Closed.is_open());
    assert_ne!(DisclosureDefault::Open, DisclosureDefault::Closed);
}

#[test]
fn running_rows_survive_clock_extremes() {
    // A corrupt host clock at either i64 extreme must not
    // overflow against the turn's real start/activity times:
    // the working header clamps instead of panicking.
    let mut state = TranscriptState::new("t1");
    state.blocks = vec![user_block("turn1", 1)];
    for now_ms in [i64::MIN, i64::MAX] {
        let ctx = RowContext {
            now_ms,
            utc_offset_min: 0,
            provider_label: "Claude Code".to_string(),
            machine: None,
            pending: Vec::new(),
            thread_is_subagent: false,
            selected_thread_id: "t1".to_string(),
        };
        let rows = build_rows(&state, &ctx);
        let work = rows.iter().find(|r| r.kind == "work").unwrap();
        assert!(work.text.starts_with("Working for "), "{}", work.text);
        if now_ms == i64::MIN {
            // Clock before the turn started: zero elapsed,
            // and no silence notice for a negative silence.
            assert_eq!(work.text, "Working for 0s");
            assert_eq!(work.detail, "");
        }
    }
}

#[test]
fn seed_last_seq_past_i64_max_saturates() {
    // The raw thread record can carry a u64 last_seq; seeding
    // must saturate the cursor, not rewind it to 0.
    let snap: koko_protocol::transcript::ThreadsGetResult = serde_json::from_value(json!({
        "thread": {"id": "t1", "last_seq": u64::MAX},
        "transcript": [],
    }))
    .unwrap();
    let mut state = TranscriptState::new("t1");
    state.seed(&snap);
    assert_eq!(state.last_seq, i64::MAX);
    assert_eq!(state.through_seq, i64::MAX);
}

#[test]
fn tool_line_blank_values_fall_through_to_title() {
    // Whitespace-only input values are absent, not a detail:
    // the title (or next key) names the work instead.
    let tl = tool_line(
        &tool_call("Bash", json!({"command": "   ", "title": "Run: bun test"})),
        ToolCompletion::Complete,
    );
    assert_eq!(tl.detail, "bun test");
    let tl = tool_line(
        &tool_call(
            "Grep",
            json!({"pattern": " ", "query": "todo", "path": "src"}),
        ),
        ToolCompletion::Running,
    );
    assert_eq!(tl.detail, "for todo in src");
    let tl = tool_line(
        &tool_call(
            "Read",
            json!({"file_path": "\t", "title": " Reading src/main.rs"}),
        ),
        ToolCompletion::Running,
    );
    assert_eq!(tl.detail, "src/main.rs");
    // A blank-only call still renders an empty detail, no panic.
    let tl = tool_line(
        &tool_call("Bash", json!({"command": "  "})),
        ToolCompletion::Complete,
    );
    assert_eq!(tl.detail, "");
}

#[test]
fn pr_presentation_trims_padded_wire_words() {
    // Padded wire words are still those words: a merged PR
    // must never offer merge because its state had spaces.
    let p = pull_request_presentation(&pr_detail(json!({
        "state": " merged ", "merge_state_status": " clean ",
        "review_decision": " approved ", "checks": " FAILURE "
    })));
    assert_eq!(p.state_word, "Merged");
    assert!(!p.can_merge);
    assert_eq!(p.merge_block_reason, "Already merged");
    assert_eq!(p.review_label, "Approved");
    assert_eq!(p.checks_label, "Checks failing");
    let p = pull_request_presentation(&pr_detail(json!({
        "state": "open", "merge_state_status": " dirty ",
        "checks": [{"conclusion": " success "}, {"conclusion": " skipped "}]
    })));
    assert_eq!(p.state_word, "Has conflicts");
    assert!(!p.can_merge);
    assert_eq!(p.checks_label, "1/2 checks passing");
    let p = pull_request_presentation(&pr_detail(json!({
        "state": " open ", "review_decision": "  ", "checks": {"state": " pending "}
    })));
    assert_eq!(p.state_word, "Open");
    assert_eq!(p.review_label, "Needs review");
    assert_eq!(p.checks_label, "Checks pending");
}

#[test]
fn failure_card_padded_wire_words_still_name_the_problem() {
    // Padded kind/subject/provider/machine are the same
    // words; untrimmed they fell to the generic card or
    // labelled it with leading blanks.
    let card = failure_card(
        Some(&problem(" signed_out ", Some(" claude "))),
        "err",
        " Codex ",
        Some(" box "),
    );
    assert_eq!(card.title, "Claude Code is signed out on box");
    assert_eq!(card.primary.unwrap().id, "sign_in");
    let offline = failure_card(Some(&problem("offline", None)), "err", "  ", Some("   "));
    assert_eq!(offline.title, "Couldn't reach Your agent");
    let rate = failure_card(
        Some(&problem(" permission ", Some(" rate_limit "))),
        "err",
        "",
        None,
    );
    assert_eq!(rate.title, "Your agent reached its usage limit");
}

#[test]
fn failure_card_blank_copy_fields_keep_fallbacks() {
    // Blank title/hint/detail from the daemon must not blank
    // the card: each falls back like an absent field.
    let mut p = problem("conflict", None);
    p.title = Some("   ".to_string());
    p.hint = Some(String::new());
    p.detail = Some("  ".to_string());
    let card = failure_card(Some(&p), "raw error", "Codex", None);
    assert_eq!(card.title, "Couldn't send your message");
    assert!(card.body.starts_with("Something changed"));
    assert_eq!(card.detail, "raw error");
    let mut p = problem("quantum", None);
    p.title = Some("  Custom title  ".to_string());
    p.hint = Some("  Custom hint.  ".to_string());
    let card = failure_card(Some(&p), "err", "Codex", None);
    assert_eq!(card.title, "Custom title");
    assert_eq!(card.body, "Custom hint.");
}

#[test]
fn failure_card_blank_daemon_action_keeps_builtin() {
    // A daemon action with a blank id/label would replace a
    // working button with a dead blank one.
    for action in [
        json!({"id": "", "label": "Reconnect"}),
        json!({"id": "reconnect", "label": "  "}),
        json!({}),
    ] {
        let p: Problem = serde_json::from_value(json!({
            "kind": "offline", "action": action,
            "secondary": {"id": " details ", "label": " Details "}
        }))
        .unwrap();
        let card = failure_card(Some(&p), "err", "Codex", None);
        assert_eq!(card.primary.unwrap().id, "retry", "{action}");
        let secondary = card.secondary.unwrap();
        assert_eq!(
            (secondary.id.as_str(), secondary.label.as_str()),
            ("details", "Details")
        );
    }
}

#[test]
fn markdown_fence_language_case_keeps_special_renderings() {
    let mut rows = Vec::new();
    markdown_rows(
        "```Diff\n@@ -1 +1 @@\n-a\n+b\n```\n\n```MERMAID\ngraph TD\n```",
        "k",
        &mut rows,
    );
    assert!(rows.iter().any(|r| r.kind == "diff" && r.extra == "diff"));
    assert!(rows.iter().any(|r| r.kind == "diffrun"));
    assert!(
        rows.iter()
            .any(|r| r.kind == "code" && r.extra == "Mermaid diagram")
    );
    assert!(rows.iter().any(|r| r.kind == "caption"));
}

#[test]
fn pr_marker_reason_padded_or_cased_still_labels() {
    for (reason, meta) in [
        (" created ", "Opened"),
        ("PUSHED", "Pushed"),
        (" reopened ", "reopened"),
        ("  ", ""),
    ] {
        let block = Block::Marker {
            turn_id: "t1".into(),
            seq: 1,
            at: String::new(),
            kind: MarkerKind::PullRequest {
                link: PullRequestLink {
                    owner: "o".into(),
                    repo: "r".into(),
                    number: 7,
                    url: "https://example.invalid/7".into(),
                    reason: reason.into(),
                },
            },
        };
        let Block::Marker { kind, .. } = &block else {
            unreachable!()
        };
        let row = super::detail_rows::marker_row(&block, kind);
        assert_eq!(row.meta, meta, "{reason:?}");
    }
}

#[test]
fn marker_rows_blank_padded_and_invalid_counts() {
    let row = |kind: MarkerKind| {
        let block = Block::Marker {
            turn_id: "t1".into(),
            seq: 1,
            at: String::new(),
            kind,
        };
        let Block::Marker { kind, .. } = &block else {
            unreachable!()
        };
        super::detail_rows::marker_row(&block, kind)
    };
    // Settings divider: blank parts drop, padding trims, an
    // all-blank change still names itself.
    let settings = |provider: &str, model: Option<&str>, effort: Option<&str>| {
        row(MarkerKind::SettingsChanged {
            provider: provider.into(),
            model: model.map(str::to_string),
            effort: effort.map(str::to_string),
        })
        .text
    };
    assert_eq!(
        settings(" Codex ", Some("  "), Some(" high ")),
        "Codex · high"
    );
    assert_eq!(settings(" ", Some(""), None), "Settings changed");
    // Rotation: zero window is no window; used past the
    // window clamps; one token is singular.
    let rotation = |used: u64, window: Option<u64>| {
        row(MarkerKind::Rotation {
            reason: String::new(),
            pending: false,
            used_tokens: used,
            window_tokens: window,
        })
        .text
    };
    assert_eq!(rotation(5, Some(0)), "Context refreshed");
    assert_eq!(rotation(9, Some(4)), "Context refreshed (4 of 4 tokens)");
    assert_eq!(rotation(1, Some(1)), "Context refreshed (1 of 1 token)");
    // History: blank machine, singular count, omitted adds.
    let history = row(MarkerKind::History {
        from_machine_name: "  ".into(),
        from_title: String::new(),
        items: vec![json!({})],
        omitted: 0,
    });
    assert_eq!(history.text, "Earlier messages");
    assert_eq!(history.meta, "1 message");
    let history = row(MarkerKind::History {
        from_machine_name: " studio ".into(),
        from_title: String::new(),
        items: vec![json!({})],
        omitted: u32::MAX,
    });
    assert_eq!(history.text, "Earlier on studio");
    assert_eq!(
        history.meta,
        format!("{} messages", u64::from(u32::MAX) + 1)
    );
    // Browser host: blank names a page, padding trims.
    for (host, resolved, text) in [
        (" ", true, "Opened a page"),
        (" example.com ", true, "Opened example.com"),
        ("", false, "Open a page?"),
        ("example.com", false, "Open example.com?"),
    ] {
        assert_eq!(
            row(MarkerKind::BrowserOpen {
                host: host.into(),
                resolved,
            })
            .text,
            text
        );
    }
    // Outside-repo names: blanks drop, duplicates collapse,
    // an empty list carries no dangling colon.
    assert_eq!(
        row(MarkerKind::OutsideRepoChanged {
            names: vec![" api ".into(), String::new(), "api".into(), "web".into()],
        })
        .text,
        "Changed outside this repo: api, web"
    );
    assert_eq!(
        row(MarkerKind::OutsideRepoChanged { names: vec![] }).text,
        "Changed outside this repo"
    );
}

#[test]
fn pr_marker_blank_owner_repo_and_zero_number() {
    let row = |kind: MarkerKind| {
        let block = Block::Marker {
            turn_id: "t1".into(),
            seq: 1,
            at: String::new(),
            kind,
        };
        let Block::Marker { kind, .. } = &block else {
            unreachable!()
        };
        super::detail_rows::marker_row(&block, kind)
    };
    // PR card: blank owner/repo and number 0 render no
    // "/ #0" and carry no actions; padding trims.
    let pr = |owner: &str, repo: &str, number: u64| {
        row(MarkerKind::PullRequest {
            link: PullRequestLink {
                owner: owner.into(),
                repo: repo.into(),
                number,
                url: " https://example.invalid/7 ".into(),
                reason: "created".into(),
            },
        })
    };
    let blank = pr(" ", "", 0);
    assert_eq!(blank.text, "Pull request");
    assert_eq!(blank.detail, "");
    assert_eq!(blank.action_id, "");
    assert_eq!(blank.secondary_id, "");
    assert_eq!(blank.action_params, "");
    assert_eq!(pr("", "r", 7).text, "Pull request #7");
    assert_eq!(pr("o", "r", 0).text, "o/r");
    let named = pr(" o ", " r ", 7);
    assert_eq!(named.text, "o/r #7");
    assert_eq!(named.detail, "o/r");
    assert_eq!(named.extra, "https://example.invalid/7");
    assert_eq!(named.action_id, "open-pr");
}

#[test]
fn prepend_page_keeps_blank_id_blocks_and_float_check_counts() {
    let page = |entries: &[Value]| {
        serde_json::from_value::<koko_protocol::transcript::ThreadsGetResult>(json!({
            "thread": {"id": "t1", "last_seq": 10},
            "transcript": entries,
            "next_before_seq": null,
            "as_of_seq": 10,
        }))
        .unwrap()
    };
    let user = |id: &str, seq: i64, text: &str| {
        json!({"role": "user", "id": id, "turn_id": "turn1", "seq": seq,
               "message": {"parts": [{"type": "text", "text": text}]},
               "at": "2026-12-09T06:00:00Z"})
    };
    // Blank ids name no block: both copies list, neither
    // collapses into the other.
    let mut state = TranscriptState::new("t1");
    state.seed(&page(&[user("", 5, "newer")]));
    state.prepend_page(&page(&[user("", 2, "older"), user(" ", 3, "also older")]));
    assert_eq!(state.blocks.len(), 3);
    let texts: Vec<String> = state
        .blocks
        .iter()
        .map(|block| match block {
            Block::User { message, .. } => user_text(message),
            other => panic!("expected user block, got {other:?}"),
        })
        .collect();
    assert_eq!(texts, ["older", "also older", "newer"]);
    // Integral-float check counts are counts, not zeroes
    // hiding a failure; fractional ones are not counts.
    let label = |checks: Value| {
        pull_request_presentation(&pr_detail(json!({"state": "open", "checks": checks})))
            .checks_label
    };
    assert_eq!(label(json!({"failed": 1.0, "total": 1.0})), "1 failing");
    assert_eq!(
        label(json!({"passed": 2.0, "total": 2.0})),
        "2/2 checks passing"
    );
    assert_eq!(label(json!({"failed": 0.5, "total": 1})), "No checks");
    assert_eq!(label(json!({"failed": -1.0, "total": 1})), "No checks");
}

#[test]
fn assistant_segment_counter_saturates_at_u32_max() {
    let mut state = TranscriptState::new("t1");
    state.seed(&snapshot(
        &[
            json!({"role": "assistant", "id": "a1", "turn_id": "turn1", "seq": 2,
                 "segment": u32::MAX, "text": "done", "complete": true,
                 "at": "2026-12-09T06:00:00Z"}),
        ],
        2,
    ));
    // A further delta mints the next segment: saturating,
    // never wrapping to segment 0 (a duplicate block id).
    let event = koko_protocol::transcript::decode_event(
        &json!({"kind": "assistant_text_delta", "message_id": "a1", "delta": "more"}),
    );
    assert!(state.apply_event(3, Some("turn1"), "2026-12-09T06:00:00Z", &event));
    let segments: Vec<u32> = state
        .blocks
        .iter()
        .filter_map(|block| match block {
            Block::Assistant { segment, .. } => Some(*segment),
            _ => None,
        })
        .collect();
    assert_eq!(segments, [u32::MAX, u32::MAX]);
}

#[test]
fn pr_blank_check_words_and_unknown_mergeability_fail_closed() {
    // A blank conclusion/state must not shadow the real
    // status beside it and read as pending / no checks.
    let label = |checks: Value| {
        pull_request_presentation(&pr_detail(json!({"state": "open", "checks": checks})))
            .checks_label
    };
    assert_eq!(
        label(json!([{"conclusion": "  ", "status": "success"}])),
        "1/1 checks passing"
    );
    assert_eq!(
        label(json!([{"conclusion": "", "status": " ", "state": "failure"}])),
        "1 failing"
    );
    assert_eq!(
        label(json!({"state": " ", "status": "pending"})),
        "Checks pending"
    );
    // UNKNOWN mergeability is still being computed: merge
    // must not be offered on it. Blank/padded branches name
    // no branch label.
    let p = pull_request_presentation(&pr_detail(json!({
        "state": "open", "merge_state_status": " UNKNOWN ",
        "head": " feat ", "base": "  "
    })));
    assert!(!p.can_merge);
    assert_eq!(p.merge_block_reason, "Mergeability unknown");
    assert_eq!(p.head, "feat");
    assert_eq!(p.base, "");
    assert_eq!(p.branch_label, "");
    let p = pull_request_presentation(&pr_detail(json!({
        "state": "open", "head": " feat ", "base": " main "
    })));
    assert_eq!(p.branch_label, "feat \u{2192} main");
    // A whitespace-only approval summary falls back to the
    // tool detail instead of rendering "Allowed   ".
    let approval = ApprovalRequest {
        summary: "   ".to_string(),
        tool_name: "Bash".to_string(),
        input: json!({"command": "cargo test"}),
        ..Default::default()
    };
    let text = approval_row_text(
        &approval,
        Some(&ApprovalDecision::AllowOnce),
        ApprovalOrigin::Manual,
    );
    assert!(!text.trim_end().ends_with("Allowed"), "{text}");
    assert!(text.contains("cargo test"), "{text}");
}

#[test]
fn padded_and_blank_request_ids_fold_by_identity() {
    let mut state = TranscriptState::new("t1");
    state.seed(&snapshot(&[], 0));
    macro_rules! ev {
        ($seq:expr, $kind:expr) => {{
            let event = koko_protocol::transcript::decode_event(&$kind);
            state.apply_event($seq, Some("turn1"), "2026-12-09T06:00:00Z", &event)
        }};
    }
    // The same approval requested twice, once padded, is
    // pending once; a blank id is never pending (it can
    // neither be answered nor resolved).
    assert!(ev!(
        1,
        json!({"kind": "approval_requested",
        "approval": {"id": "a1", "summary": "run it"}})
    ));
    assert!(ev!(
        2,
        json!({"kind": "approval_requested",
        "approval": {"id": " a1 ", "summary": "run it"}})
    ));
    assert!(ev!(
        3,
        json!({"kind": "approval_requested",
        "approval": {"id": "  ", "summary": "nameless"}})
    ));
    assert_eq!(state.pending_approvals.len(), 1);
    // A blank resolution clears nothing; a padded one
    // resolves the request it names.
    assert!(ev!(
        4,
        json!({"kind": "approval_resolved", "approval_id": " "})
    ));
    assert_eq!(state.pending_approvals.len(), 1);
    assert!(ev!(
        5,
        json!({"kind": "approval_resolved", "approval_id": " a1"})
    ));
    assert_eq!(state.pending_approvals.len(), 0);
    // Async questions fold the same way.
    assert!(ev!(
        6,
        json!({"kind": "async_questions_requested",
        "request": {"id": "q1", "questions": []}})
    ));
    assert!(ev!(
        7,
        json!({"kind": "async_questions_requested",
        "request": {"id": "q1 ", "questions": []}})
    ));
    assert!(ev!(
        8,
        json!({"kind": "async_questions_requested",
        "request": {"id": "", "questions": []}})
    ));
    assert_eq!(state.pending_questions.len(), 1);
    assert!(ev!(
        9,
        json!({"kind": "async_questions_answered",
        "request_id": " q1 ", "answers": [], "message_id": "m1"})
    ));
    assert_eq!(state.pending_questions.len(), 0);
}

#[test]
fn blank_runtime_task_ids_never_merge_and_padded_ids_update() {
    let mut state = TranscriptState::new("t1");
    state.seed(&snapshot(&[], 0));
    macro_rules! ev {
        ($seq:expr, $kind:expr) => {{
            let event = koko_protocol::transcript::decode_event(&$kind);
            state.apply_event($seq, Some("turn1"), "2026-12-09T06:00:00Z", &event)
        }};
    }
    assert!(ev!(
        1,
        json!({"kind": "runtime_task_started",
        "task": {"id": "job1", "title": "build", "status": "running"}})
    ));
    // Padded spelling updates the same task block.
    assert!(ev!(
        2,
        json!({"kind": "runtime_task_updated",
        "task": {"id": " job1 ", "title": "build", "status": "done"}})
    ));
    // Blank ids name no task: each lists its own block
    // instead of collapsing into one another.
    assert!(ev!(
        3,
        json!({"kind": "runtime_task_started",
        "task": {"id": "", "title": "one", "status": "running"}})
    ));
    assert!(ev!(
        4,
        json!({"kind": "runtime_task_started",
        "task": {"id": " ", "title": "two", "status": "running"}})
    ));
    let tasks = state
        .blocks
        .iter()
        .filter(|b| matches!(b, Block::RuntimeTask { .. }))
        .count();
    assert_eq!(tasks, 3);
    // Block identity ignores padding, so page merges dedupe
    // a padded copy against the original.
    let padded = state.blocks[0].id();
    assert_eq!(padded, "task:job1");
}

#[test]
fn seed_dedupes_pending_requests_and_drops_blank_ids() {
    let mut snap = snapshot(&[], 0);
    snap.pending_approvals = vec![
        ApprovalRequest {
            id: "a1".into(),
            ..Default::default()
        },
        ApprovalRequest {
            id: " a1".into(),
            ..Default::default()
        },
        ApprovalRequest {
            id: " ".into(),
            ..Default::default()
        },
    ];
    let mut state = TranscriptState::new("t1");
    state.seed(&snap);
    assert_eq!(state.pending_approvals.len(), 1);
    assert_eq!(state.pending_approvals[0].id, "a1");
}

#[test]
fn user_message_parts_fold_blank_and_padded_edges() {
    let message: koko_protocol::transcript::UserMessage = serde_json::from_value(json!({
        "parts": [
            {"type": "system_row", "kind": "schedule", "text": "  "},
            {"type": "text", "text": "see "},
            {"type": "file_mention", "path": "  "},
            {"type": "file_mention", "path": " src/main.rs "},
            {"type": "mention", "name": " alpha ", "display_name": "  "},
            {"type": "mention", "name": "beta", "display_name": " Beta "},
            {"type": "skill", "name": " "},
            {"type": "skill", "name": " deploy "},
            {"type": "attachment", "asset_id": "  ", "name": "ghost.txt",
             "media_type": "text/plain"},
            {"type": "attachment", "asset_id": " a1 ", "name": "  ",
             "media_type": " text/plain "},
            {"type": "attachment", "asset_id": "a1", "name": "log.txt",
             "media_type": "text/plain"},
            {"type": "image", "media_type": "  ", "data": "AAAA"},
            {"type": "image", "media_type": "image/png", "data": "  "},
            {"type": "image", "media_type": " image/png ", "data": " AAAA "},
            {"type": "image", "media_type": "image/png", "data": "AAAA"},
            {"type": "media", "media": {"hash": "  "}},
            {"type": "media", "media": {"hash": " h1 "}},
            {"type": "media", "media": {"hash": "h1"}},
        ]
    }))
    .unwrap();
    // A blank system row swallows nothing; blank mentions
    // leave no stray sigil; padding is not part of a name.
    assert_eq!(system_row_text(&message), None);
    assert_eq!(user_text(&message), "see @src/main.rs@alpha@Beta$deploy");
    // Blank asset ids drop, duplicates fold, blank names
    // fall back to the asset id.
    assert_eq!(
        user_attachments(&message),
        vec![("a1".to_string(), "text/plain".to_string(), "a1".to_string())]
    );
    // No broken data:/asset: sources; duplicates render once.
    assert_eq!(
        user_images(&message),
        vec![
            "data:image/png;base64,AAAA".to_string(),
            "asset:h1".to_string()
        ]
    );
    // A real system row still wins over the bubble.
    let system: koko_protocol::transcript::UserMessage = serde_json::from_value(json!({
        "parts": [
            {"type": "system_row", "kind": "schedule", "text": "  "},
            {"type": "system_row", "kind": "schedule", "text": "ran"},
            {"type": "text", "text": "hi"},
        ]
    }))
    .unwrap();
    assert_eq!(system_row_text(&system), Some("ran".to_string()));
}

#[test]
fn prepend_page_equal_seq_order_is_deterministic() {
    let user = |id: &str, seq: i64| {
        json!({"role": "user", "id": id, "turn_id": "turn1", "seq": seq,
               "message": {"parts": [{"type": "text", "text": id}]},
               "at": "2026-12-09T06:00:00Z"})
    };
    // Equal seqs are corrupt, but the merge must not order
    // them by hash-map iteration: the same set lists the
    // same way however the page and snapshot split it.
    let mut a = TranscriptState::new("t1");
    a.seed(&snapshot(&[user("m3", 5), user("m1", 5)], 5));
    a.prepend_page(&snapshot(&[user("m2", 5), user("m0", 5)], 5));
    let mut b = TranscriptState::new("t1");
    b.seed(&snapshot(&[user("m0", 5), user("m2", 5)], 5));
    b.prepend_page(&snapshot(&[user("m1", 5), user("m3", 5)], 5));
    let ids = |state: &TranscriptState| state.blocks.iter().map(Block::id).collect::<Vec<_>>();
    assert_eq!(ids(&a), ["user:m0", "user:m1", "user:m2", "user:m3"]);
    assert_eq!(ids(&a), ids(&b));
}

#[test]
fn assistant_block_id_escapes_segment_separator() {
    // `x#1` segment 0 and `x` segment 1 are distinct blocks:
    // their stable ids must not collide (dedupe/disclosure
    // key on this string), while ordinary ids keep the
    // established `id#segment` spelling.
    let mut hashed = assistant_block("turn1", 1, "x#1", "a", None);
    let mut plain = assistant_block("turn1", 2, "x", "b", None);
    if let Block::Assistant { segment, .. } = &mut plain {
        *segment = 1;
    }
    assert_ne!(hashed.id(), plain.id());
    if let Block::Assistant { segment, .. } = &mut hashed {
        *segment = 2;
    }
    assert_eq!(assistant_block("turn1", 3, "x", "c", None).id(), "x#0");
}

#[test]
fn seed_dedupes_identified_blocks_like_prepend() {
    // A snapshot listing one block twice (padded copy
    // included) is one row, as in `prepend_page`; the
    // later copy wins. Blank-id blocks have no identity
    // to collapse on and both stay.
    let user = |id: &str, seq: i64, text: &str| {
        json!({"role": "user", "id": id, "turn_id": "turn1", "seq": seq,
               "message": {"parts": [{"type": "text", "text": text}]},
               "at": "2026-12-09T06:00:00Z"})
    };
    let snap = snapshot(
        &[
            user("m1", 1, "first copy"),
            user(" m1 ", 1, "later copy"),
            user("", 2, "anonymous one"),
            user(" ", 3, "anonymous two"),
        ],
        3,
    );
    let mut state = TranscriptState::new("t1");
    state.seed(&snap);
    let ids: Vec<String> = state.blocks.iter().map(Block::id).collect();
    assert_eq!(ids, vec!["user:m1", "user:", "user:"]);
    assert!(matches!(
        &state.blocks[0],
        Block::User { message, .. } if format!("{:?}", message.parts).contains("later copy")
    ));
}
