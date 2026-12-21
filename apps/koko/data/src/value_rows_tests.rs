//! Tests for contract value mapping that had no coverage:
//! `transcript_value` image/PR/visual/table/spacer rows
//! (`transcript_rows.rs`), M8 schedule/project/git-graph rows
//! and `m8_state_value` (`m8_rows.rs`, `m8_state.rs`), the
//! settings-panel values (`settings.rs`), and `fold_event`
//! thread lifecycle routing (`transcript_rows.rs`).

use super::*;
use crate::shapes::ContractValue;

fn transcript(blocks: Vec<Block>) -> TranscriptState {
    TranscriptState {
        thread_id: "t1".to_string(),
        blocks,
        ..Default::default()
    }
}

/// A settled turn carrying `blocks`: image rows emit with the
/// answer, table rows from its Markdown, visual rows from the
/// (expanded) work chunks.
fn settled(blocks: Vec<Block>) -> TranscriptState {
    settled_answer("done", blocks)
}

fn settled_answer(answer: &str, blocks: Vec<Block>) -> TranscriptState {
    let mut all = vec![Block::Assistant {
        id: "a1".to_string(),
        segment: 0,
        turn_id: "turn".to_string(),
        seq: 90,
        at: String::new(),
        text: answer.to_string(),
        thinking: None,
        thinking_complete: true,
        complete: true,
    }];
    all.extend(blocks);
    all.push(Block::TurnEnd {
        turn_id: "turn".to_string(),
        seq: 99,
        at: String::new(),
        stop_reason: koko_protocol::transcript::StopReason::Completed,
        usage: koko_protocol::transcript::Usage::default(),
        cost_usd: None,
        duration_ms: 0,
        terminal_message_id: Some("a1".to_string()),
        error: None,
        problem: None,
    });
    let mut state = transcript(all);
    state.disclosures.insert("work:turn".to_string(), true);
    state
}

fn image(id: &str, seq: i64, source: &str) -> Block {
    Block::Image {
        id: id.to_string(),
        turn_id: "turn".to_string(),
        seq,
        at: String::new(),
        source: source.to_string(),
        media: None,
    }
}

fn koko_with(state: TranscriptState) -> Koko {
    Koko {
        transcript: Some(state),
        ..Default::default()
    }
}

fn transcript_rows(koko: &Koko) -> (Vec<shapes::TranscriptRow>, Option<String>) {
    let (value, missing) = koko.transcript_value(&Store::default());
    (
        Vec::<shapes::TranscriptRow>::from_value(&value).unwrap(),
        missing,
    )
}

#[test]
fn transcript_value_empty_without_a_transcript() {
    let (value, missing) = Koko::default().transcript_value(&Store::default());
    assert!(
        Vec::<shapes::TranscriptRow>::from_value(&value)
            .unwrap()
            .is_empty()
    );
    assert_eq!(missing, None);
}

#[test]
fn transcript_value_image_errors_name_the_status() {
    for (status, detail) in [
        ("404", "Image not found. Retry once the agent has saved it."),
        ("413", "Image is over 50 MB."),
        ("toobig", "Image is too large to display."),
        ("415", "Unsupported image format."),
        ("401", "This computer's access was revoked. Pair it again."),
        ("403", "This computer's access was revoked. Pair it again."),
        ("500", "Couldn't load this image."),
    ] {
        let mut koko = koko_with(settled(vec![image("i1", 1, "asset:a")]));
        koko.image_cache
            .insert("asset:a".to_string(), format!("error:{status}"));
        let (rows, missing) = transcript_rows(&koko);
        let row = rows.iter().find(|r| r.kind == "image").unwrap();
        assert_eq!(row.icon, "error", "{status}");
        assert_eq!(row.detail, detail, "{status}");
        assert!(row.extra.is_empty(), "{status}: error leaks no source");
        assert_eq!(missing, None, "{status}: settled, no fetch owed");
    }
}

#[test]
fn transcript_value_reports_only_the_first_missing_image() {
    let koko = koko_with(settled(vec![
        image("i1", 1, "asset:first"),
        image("i2", 2, "asset:second"),
        image("i3", 3, "https://example.com/x.png"),
    ]));
    let (rows, missing) = transcript_rows(&koko);
    assert_eq!(missing.as_deref(), Some("asset:first"));
    let images: Vec<_> = rows.iter().filter(|r| r.kind == "image").collect();
    assert_eq!(images.len(), 3);
    assert_eq!(images[0].icon, "loading");
    assert!(images[0].extra.is_empty());
    assert_eq!(images[1].icon, "loading");
    // A passthrough URL needs no fetch and renders ready.
    assert_eq!(images[2].icon, "ready");
    assert_eq!(images[2].extra, "https://example.com/x.png");
}

#[test]
fn transcript_value_cached_image_renders_ready_with_data_url() {
    let mut koko = koko_with(settled(vec![image("i1", 1, "asset:a")]));
    koko.image_cache.insert(
        "asset:a".to_string(),
        "data:image/png;base64,AAAA".to_string(),
    );
    let (rows, missing) = transcript_rows(&koko);
    let row = rows.iter().find(|r| r.kind == "image").unwrap();
    assert_eq!(row.icon, "ready");
    assert_eq!(row.extra, "data:image/png;base64,AAAA");
    assert_eq!(missing, None);
}

#[test]
fn transcript_value_table_cells_and_spacer_height() {
    let koko = koko_with(settled_answer(
        "| Name | Count |\n| --- | --- |\n| alpha | 3 |",
        vec![],
    ));
    let (rows, _) = transcript_rows(&koko);
    let table: Vec<_> = rows.iter().filter(|r| r.kind == "tablerow").collect();
    assert_eq!(table.len(), 2, "header + one body row, separator skipped");
    let header: Vec<&str> = table[0].cells.iter().map(|c| c.text.as_str()).collect();
    assert_eq!(header, ["Name", "Count"]);
    let body: Vec<&str> = table[1].cells.iter().map(|c| c.text.as_str()).collect();
    assert_eq!(body, ["alpha", "3"]);
    // Non-table rows carry no cells; the tail spacer reserves
    // composer room (196 + overlay extra, idle here).
    assert!(
        rows.iter()
            .filter(|r| r.kind != "tablerow")
            .all(|r| r.cells.is_empty())
    );
    let spacer = rows.iter().find(|r| r.kind == "spacer").unwrap();
    assert_eq!(spacer.height, 196.0);
    assert!(
        rows.iter()
            .filter(|r| r.kind != "spacer")
            .all(|r| r.height == 0.0)
    );
}

#[test]
fn transcript_value_pr_detail_replaces_marker_row_wholesale() {
    let mut koko = koko_with(transcript(vec![Block::Marker {
        turn_id: "turn".to_string(),
        seq: 1,
        at: String::new(),
        kind: koko_core::transcript::MarkerKind::PullRequest {
            link: koko_protocol::transcript::PullRequestLink {
                owner: "efrizalde".to_string(),
                repo: "koko".to_string(),
                number: 7,
                url: "https://example.com/pr/7".to_string(),
                reason: "created".to_string(),
            },
        },
    }]));
    // No detail folded yet: the marker row stands as-is.
    let (rows, _) = transcript_rows(&koko);
    let row = rows.iter().find(|r| r.kind == "pr").unwrap();
    assert_eq!(row.text, "efrizalde/koko #7");
    assert_eq!(row.detail, "efrizalde/koko");
    assert_eq!(row.extra, "https://example.com/pr/7");

    koko.threads = vec![
        serde_json::from_value(json!({"id": "t1", "project_id": "p1", "title": "T"})).unwrap(),
    ];
    koko.pr_details.insert(
        ("p1".to_string(), 7),
        serde_json::from_value(json!({
            "number": 7, "title": "Fix parser", "state": "merged",
            "url": "https://example.com/pr/7"
        }))
        .unwrap(),
    );
    let (rows, _) = transcript_rows(&koko);
    let row = rows.iter().find(|r| r.kind == "pr").unwrap();
    assert_eq!(row.text, "Fix parser");
    // The detail row's state word and URL must survive mapping,
    // not the marker's owner/repo detail.
    assert_eq!(row.detail, "Merged");
    assert_eq!(row.extra, "https://example.com/pr/7");
    assert_eq!(row.icon, "pr");
    assert_eq!(row.action_params, "7");
}

#[test]
fn transcript_value_visual_url_overrides_mode_extra() {
    let mut koko = koko_with(settled(vec![Block::Visual {
        turn_id: "turn".to_string(),
        seq: 1,
        visual: koko_protocol::transcript::HtmlVisual {
            id: "v1".to_string(),
            title: "Chart".to_string(),
            height: 240,
        },
    }]));
    let (rows, _) = transcript_rows(&koko);
    let row = rows.iter().find(|r| r.kind == "visual").unwrap();
    assert_eq!(row.extra, "static", "no folded URL yet: mode word");

    koko.visual_urls
        .insert("v1".to_string(), "http://127.0.0.1/visual/v1".to_string());
    let (rows, _) = transcript_rows(&koko);
    let row = rows.iter().find(|r| r.kind == "visual").unwrap();
    assert_eq!(row.extra, "http://127.0.0.1/visual/v1");
    assert_eq!(row.action_params, "v1");
}

#[test]
fn schedule_and_project_rows_map_counts_and_names() {
    let mut koko = Koko::default();
    koko.m8.projects = vec![
        serde_json::from_value(json!({
            "id": "p1", "name": "Alpha", "path": "/alpha", "kind": "single"
        }))
        .unwrap(),
    ];
    koko.m8.schedules = vec![
        serde_json::from_value(json!({
            "id": "s1", "name": "Nightly", "prompt": "p", "project_id": "p1",
            "provider": {"kind": "codex", "instance": "default"},
            "machine": {"kind": "home"},
            "timing": {"kind": "daily", "time": "09:00"},
            "enabled": true, "unseen_failed_runs": 2
        }))
        .unwrap(),
    ];
    let rows = Vec::<shapes::ScheduleRow>::from_value(&koko.schedule_rows_value()).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].key, "s1");
    assert_eq!(rows[0].project_name, "Alpha");
    assert!(rows[0].enabled);
    assert_eq!(rows[0].unseen_failed_runs, 2.0);
    assert!(rows[0].next_run_at.is_empty(), "absent next run is blank");

    let rows = Vec::<shapes::ProjectRow>::from_value(&koko.project_rows_value()).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "p1");
    assert_eq!(rows[0].path, "/alpha");
    assert_eq!(rows[0].thread_count, 0.0);
    assert!(rows[0].empty);
    assert!(!rows[0].icon.is_empty(), "folder glyph resolved");
}

#[test]
fn git_graph_rows_join_refs_and_hide_other_threads() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Default::default()
    };
    koko.m8.git_log = Some((
        "t2".to_string(),
        serde_json::from_value(json!({"commits": [{
            "hash": "abc123", "subject": "other thread"
        }]}))
        .unwrap(),
    ));
    assert!(
        Vec::<shapes::GitGraphRow>::from_value(&koko.git_graph_rows_value())
            .unwrap()
            .is_empty(),
        "another thread's graph never renders"
    );

    koko.m8.git_log = Some((
        "t1".to_string(),
        serde_json::from_value(json!({
            "branch": "main",
            "commits": [{
                "hash": "abc123def", "subject": "fix parser",
                "author": "Grope", "refs": ["HEAD", "main"], "is_head": true
            }]
        }))
        .unwrap(),
    ));
    let rows = Vec::<shapes::GitGraphRow>::from_value(&koko.git_graph_rows_value()).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].key, "abc123def");
    assert_eq!(rows[0].subject, "fix parser");
    assert_eq!(rows[0].refs, "HEAD, main");
    assert!(rows[0].is_head);
}

#[test]
fn m8_state_value_gates_browse_scan_and_detail_titles() {
    let mut koko = Koko {
        m8_browse: Some(
            serde_json::from_value(json!({
                "path": "/home", "parent": "/", "has_more": true
            }))
            .unwrap(),
        ),
        m8_schedule_detail_id: "s9".to_string(),
        ..Default::default()
    };
    // Editor is not the roots editor: browse state stays hidden
    // even though a listing is folded.
    let state = shapes::M8State::from_value(&koko.m8_state_value()).unwrap();
    assert!(state.browse_path.is_empty());
    assert!(!state.browse_has_more);
    // Unknown schedule id still titles its runs panel by id.
    assert_eq!(state.schedule_detail_title, "s9 runs");
    assert_eq!(state.schedule_count, 0.0);
    assert!(!state.has_more_search);

    koko.m8_editor.kind = "roots".to_string();
    koko.search_cursor = Some("cursor".to_string());
    let state = shapes::M8State::from_value(&koko.m8_state_value()).unwrap();
    assert_eq!(state.browse_path, "/home");
    assert_eq!(state.browse_parent, "/");
    assert!(state.browse_has_more);
    assert!(state.has_more_search);

    // A folded schedule names the panel; closing clears it.
    koko.m8.schedules = vec![
        serde_json::from_value(json!({
            "id": "s9", "name": "Nightly", "prompt": "p", "project_id": "p1",
            "provider": {"kind": "codex", "instance": "default"},
            "machine": {"kind": "home"},
            "timing": {"kind": "daily", "time": "09:00"}, "enabled": true
        }))
        .unwrap(),
    ];
    let state = shapes::M8State::from_value(&koko.m8_state_value()).unwrap();
    assert_eq!(state.schedule_detail_title, "Nightly runs");
    assert_eq!(state.schedule_count, 1.0);
    koko.m8_schedule_detail_id.clear();
    let state = shapes::M8State::from_value(&koko.m8_state_value()).unwrap();
    assert!(state.schedule_detail_title.is_empty());
}

#[test]
fn settings_panel_value_defaults_before_store_loads() {
    let koko = Koko::default();
    let state = shapes::SettingsPanelState::from_value(&koko.settings_panel_value()).unwrap();
    assert!(!state.loaded);
    assert!(!state.loading);
    assert!(!state.privacy_mask);
    assert!(state.notifications, "no store yet: notifications on");
    assert!(!state.dirty);
    assert!(!state.saving);
    assert_eq!(state.icon_set, "anime");
}

#[test]
fn rail_and_summary_values_are_empty_until_folded() {
    let koko = Koko::default();
    assert!(
        Vec::<shapes::RailUsageRow>::from_value(&koko.rail_usage_value())
            .unwrap()
            .is_empty()
    );
    assert!(
        Vec::<shapes::UsageSummaryRow>::from_value(&koko.usage_summary_value())
            .unwrap()
            .is_empty()
    );
    assert!(
        Vec::<shapes::AccountListRow>::from_value(&koko.account_list_value())
            .unwrap()
            .is_empty()
    );
}

#[test]
fn rail_usage_value_formats_windows_and_null_tightest() {
    let mut koko = Koko::default();
    koko.settings_panel.limits = Some(
        serde_json::from_value(json!({
            "providers": [
                { "provider": "pi", "limits": [] },
                { "provider": "claude-code", "limits": [
                    { "name": "Weekly", "used_percent": 25.0 },
                    { "name": "Daily", "used_percent": 60.0 }
                ] }
            ],
            "refreshing": ["claude-code"]
        }))
        .unwrap(),
    );
    let rows = Vec::<shapes::RailUsageRow>::from_value(&koko.rail_usage_value()).unwrap();
    assert_eq!(rows.len(), 2);
    let claude = rows.iter().find(|r| r.key.starts_with("claude")).unwrap();
    assert!(claude.has_remaining);
    assert_eq!(claude.remaining, 40.0, "tightest window wins");
    assert!(claude.refreshing);
    assert!(
        claude.windows.contains("Weekly 75% left"),
        "{}",
        claude.windows
    );
    assert!(
        claude.windows.contains("Daily 40% left"),
        "{}",
        claude.windows
    );
    let pi = rows.iter().find(|r| r.key.starts_with("pi")).unwrap();
    assert!(!pi.has_remaining);
    assert_eq!(pi.remaining, -1.0, "null tightest maps to the -1 sentinel");
    assert!(pi.windows.is_empty());
}

#[test]
fn account_and_icon_values_carry_keys_and_previews() {
    let mut koko = Koko::default();
    koko.settings_panel.accounts = Some(
        serde_json::from_value(json!({
            "accounts": [{
                "provider": { "kind": "claude-code", "instance": "default" },
                "name": "person@example.com",
                "identity": { "email": "person@example.com", "plan": "Max" },
                "status": "signed_in", "is_default": true
            }]
        }))
        .unwrap(),
    );
    let rows = Vec::<shapes::AccountListRow>::from_value(&koko.account_list_value()).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].key, "claude-code:default");
    assert_eq!(rows[0].name, "person@example.com");
    assert!(rows[0].is_default);

    let rows = Vec::<shapes::IconPackRow>::from_value(&koko.icon_pack_value()).unwrap();
    assert!(!rows.is_empty());
    assert_eq!(rows.iter().filter(|r| r.selected).count(), 1);
    assert!(
        rows.iter()
            .all(|r| r.preview_folder.starts_with("data:") && r.preview_file.starts_with("data:"))
    );

    // Search value mirrors the panel query; blank finds nothing.
    assert!(
        Vec::<shapes::SettingsSearchRow>::from_value(&koko.settings_search_value())
            .unwrap()
            .is_empty()
    );
}

fn raw_event(
    kind: &str,
    thread_id: Option<&str>,
    body: serde_json::Value,
) -> koko_protocol::model::RawEvent {
    koko_protocol::model::RawEvent {
        seq: 1,
        thread_id: thread_id.map(str::to_string),
        at: None,
        kind: Some(kind.to_string()),
        body,
    }
}

#[test]
fn fold_event_thread_lifecycle_upserts_and_removes() {
    let mut koko = Koko::default();
    let created = raw_event(
        "thread_created",
        Some("t1"),
        json!({"thread": {
            "id": "t1", "project_id": "p1", "title": "Fix parser",
            "status": "idle", "provider": {"kind": "codex"}
        }}),
    );
    koko.fold_event(&created);
    assert_eq!(koko.threads.len(), 1);
    assert_eq!(koko.threads[0].title, "Fix parser");

    // An update replaces in place, never duplicates.
    let updated = raw_event(
        "thread_updated",
        Some("t1"),
        json!({"thread": {
            "id": "t1", "project_id": "p1", "title": "Fix lexer",
            "status": "idle", "provider": {"kind": "codex"}
        }}),
    );
    koko.fold_event(&updated);
    assert_eq!(koko.threads.len(), 1);
    assert_eq!(koko.threads[0].title, "Fix lexer");

    // Archiving removes it; archiving again is a no-op.
    koko.fold_event(&raw_event("thread_archived", Some("t1"), json!({})));
    assert!(koko.threads.is_empty());
    koko.fold_event(&raw_event("thread_archived", Some("t1"), json!({})));
    assert!(koko.threads.is_empty());
}

#[test]
fn fold_event_unknown_and_malformed_kinds_are_ignored() {
    let mut koko = Koko::default();
    // Unknown kind: no frames, no state change.
    let frames = koko.fold_event(&raw_event("something_new", Some("t1"), json!({})));
    assert!(frames.is_empty());
    assert!(koko.threads.is_empty());
    // A thread_created without a decodable thread payload
    // upserts nothing rather than inventing a row.
    let frames = koko.fold_event(&raw_event(
        "thread_created",
        Some("t1"),
        json!({"thread": {"bogus": true}}),
    ));
    assert!(frames.is_empty());
    assert!(koko.threads.is_empty());
    // No kind at all is likewise inert.
    let mut event = raw_event("", None, json!({}));
    event.kind = None;
    assert!(koko.fold_event(&event).is_empty());
}
