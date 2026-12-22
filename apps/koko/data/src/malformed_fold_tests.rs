//! Malformed answers on the remaining folds: a visual
//! frame naming nothing (or refused) toasted nowhere, a
//! schedule detail naming no/other schedule wedged the
//! run-history loading line, a preview asked for another
//! thread hijacked the open dock, a catalog answer naming
//! no account left its key requested forever, junk usage
//! limits wiped the cache, and blank turn ids spent the
//! bounded diff-fetch slots. Each now settles like its
//! failure fold or refuses fail-closed.

use super::*;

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

fn surface(tag: &str, result: serde_json::Value) -> LinkEvent {
    LinkEvent::Surface {
        tag: tag.to_string(),
        result,
    }
}

fn visual_koko() -> Koko {
    Koko {
        endpoint: Some(Endpoint {
            ws_url: "ws://127.0.0.1:4173/ws".to_string(),
            token: "tok".to_string(),
        }),
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    }
}

#[test]
fn visual_frame_malformed_and_failed_answers_toast() {
    let mut koko = visual_koko();
    let store = &mut Store::default();
    // A real frame folds and toasts nothing.
    koko.fold(
        store,
        vec![surface("visual.frame:v1", json!({"ticket": "x"}))],
    );
    assert!(koko.visual_urls.contains_key("v1"));
    assert!(koko.shell.toasts.is_empty());
    // Naming no frame: the shown frame stays, the press
    // no longer looks ignored.
    koko.fold(store, vec![surface("visual.frame:v1", json!({}))]);
    assert!(koko.visual_urls.contains_key("v1"));
    assert_eq!(koko.shell.toasts.len(), 1);
    assert_eq!(koko.shell.toasts[0].title, "Unable to load visual");
    // Unreadable shape likewise.
    koko.fold(store, vec![surface("visual.frame:v2", json!({"url": 3}))]);
    assert!(!koko.visual_urls.contains_key("v2"));
    assert_eq!(koko.shell.toasts.len(), 2);
    // A refused frame surfaces the daemon's word; a blank
    // one still says something.
    koko.fold(
        store,
        vec![LinkEvent::SurfaceFailed {
            tag: "visual.frame:v3".to_string(),
            message: "gone".to_string(),
        }],
    );
    assert_eq!(koko.shell.toasts.len(), 3);
    assert_eq!(koko.shell.toasts[2].body, "gone");
    koko.shell.toasts.clear();
    koko.fold(
        store,
        vec![LinkEvent::SurfaceFailed {
            tag: "visual.frame:v3".to_string(),
            message: "  ".to_string(),
        }],
    );
    assert_eq!(koko.shell.toasts.len(), 1);
    assert!(!koko.shell.toasts[0].body.trim().is_empty());
    // A superseded ask's failure stays silent.
    let stale = koko.tagged_surface("visual.frame:v4");
    let _current = koko.tagged_surface("visual.frame:v4");
    koko.fold(
        store,
        vec![LinkEvent::SurfaceFailed {
            tag: stale,
            message: "gone".to_string(),
        }],
    );
    assert_eq!(koko.shell.toasts.len(), 1);
}

fn schedule_detail(id: &str, runs: serde_json::Value) -> LinkEvent {
    let detail: koko_protocol::projects::ScheduleDetail =
        serde_json::from_value(json!({"schedule": {
            "id": id, "name": "Daily", "prompt": "p",
            "project_id": "p1",
            "provider": {"kind": "codex", "instance": "default"},
            "machine": {"kind": "home"},
            "timing": {"kind": "daily", "time": "09:00"},
            "enabled": true
        }, "runs": runs}))
        .unwrap();
    LinkEvent::ScheduleDetail(Box::new(detail))
}

#[test]
fn schedule_detail_naming_no_or_another_schedule_settles() {
    for answered in ["", "s2"] {
        let mut koko = Koko {
            m8_schedule_detail_id: "s1".to_string(),
            ..Koko::default()
        };
        assert_eq!(koko.schedule_runs_empty(), "Loading run history\u{2026}");
        assert!(koko.fold_m8_detail(&schedule_detail(answered, json!([]))));
        // Settled like the failure fold, not loading forever
        // with the error cleared.
        assert!(koko.m8_schedule_detail_id.is_empty(), "{answered:?}");
        assert!(!koko.m8_error.is_empty(), "{answered:?}");
        assert!(koko.schedule_runs_empty().is_empty(), "{answered:?}");
    }
    // The open schedule's own detail folds; another
    // schedule's runs never list under it.
    let mut koko = Koko {
        m8_schedule_detail_id: "s1".to_string(),
        ..Koko::default()
    };
    assert!(koko.fold_m8_detail(&schedule_detail(
        "s1",
        json!([
            {"id": "r1", "schedule_id": "s2", "trigger": "manual",
             "started_at": "2026-12-19T09:00:00Z", "outcome": "failed"},
            {"id": "r2", "schedule_id": " s1 ", "trigger": "manual",
             "started_at": "2026-12-19T09:00:00Z", "outcome": "failed"}
        ]),
    )));
    assert_eq!(koko.m8_schedule_runs.len(), 1);
    assert_eq!(koko.m8_schedule_runs[0].id, "r2");
    assert!(koko.m8_error.is_empty());
}

#[test]
fn preview_requested_for_another_thread_opens_nothing() {
    let note = |thread_id: &str, target: &str| {
        LinkEvent::PreviewOpenRequested(Box::new(
            koko_protocol::dock::PreviewOpenRequestedNotification {
                thread_id: thread_id.to_string(),
                target: target.to_string(),
                title: Some("  ".to_string()),
                requested_by_agent: true,
            },
        ))
    };
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    let store = &mut Store::default();
    koko.fold(store, vec![note("t2", "http://localhost:3000")]);
    assert!(koko.shell.dock.tabs.is_empty());
    assert!(!koko.shell.dock.open);
    assert!(koko.dock.preview_target.is_none());
    // Blank target on the open thread likewise.
    koko.fold(store, vec![note("t1", "  ")]);
    assert!(koko.shell.dock.tabs.is_empty());
    assert!(koko.dock.preview_target.is_none());
    // The open thread's own preview opens, title falling
    // back instead of reading blank.
    koko.fold(store, vec![note(" t1 ", " http://localhost:3000 ")]);
    assert_eq!(koko.shell.dock.tabs.len(), 1);
    assert_eq!(koko.shell.dock.tabs[0].title, "Preview");
    assert_eq!(
        koko.dock.preview_target.as_deref(),
        Some("http://localhost:3000")
    );
}

#[test]
fn catalog_answer_naming_no_account_allows_retry() {
    // A blank-instance answer settles its own requested
    // key instead of suppressing every retry.
    let mut koko = Koko::default();
    koko.composer.catalog_requested.insert("codex/".to_string());
    let status: koko_protocol::composer::ProviderStatus =
        serde_json::from_value(json!({"kind": "codex"})).unwrap();
    koko.fold(
        &mut Store::default(),
        vec![LinkEvent::AccountCatalog {
            provider: serde_json::from_value(json!({"kind": " codex ", "instance": " "})).unwrap(),
            status: Box::new(status),
        }],
    );
    assert!(koko.composer.catalogs.is_empty());
    assert!(koko.composer.catalog_requested.is_empty());
    // A blank kind marks nothing requested (the link
    // drops that call); a padded kind keys canonically,
    // as the answer fold does.
    let mut koko = live_koko();
    koko.composer.draft_target.provider =
        serde_json::from_value(json!({"kind": " ", "instance": "default"})).unwrap();
    assert!(koko.ensure_active_catalog().is_empty());
    assert!(koko.composer.catalog_requested.is_empty());
    koko.composer.draft_target.provider =
        serde_json::from_value(json!({"kind": " codex ", "instance": " default "})).unwrap();
    assert!(!koko.ensure_active_catalog().is_empty());
    assert!(koko.composer.catalog_requested.contains("codex/default"));
}

#[test]
fn blank_and_repeated_turns_spend_no_diff_slots() {
    let turn_end = |turn_id: &str, seq: i64| Block::TurnEnd {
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
    };
    let mut koko = live_koko();
    let mut state = TranscriptState::new("t1");
    state.blocks = vec![
        turn_end("turn-1", 1),
        turn_end("  ", 2),
        turn_end(" turn-1 ", 3),
        turn_end("", 4),
    ];
    koko.transcript = Some(state);
    let frames = koko.request_missing_diffs();
    assert_eq!(frames.len(), 1);
    let state = koko.transcript.as_ref().unwrap();
    assert_eq!(state.diffs.len(), 1);
    assert!(state.diffs["turn-1"].requested);
}

#[test]
fn usage_limits_junk_keeps_the_cache_and_surfaces() {
    let mut koko = Koko::default();
    let store = Store::default();
    koko.shell_on_surface(&store, "usage.limits", &json!({"providers": []}));
    let cached = koko.shell.usage.limits.clone();
    koko.shell.usage.loading = true;
    koko.shell_on_surface(&store, "usage.limits", &json!({"providers": "x"}));
    assert_eq!(koko.shell.usage.limits, cached);
    assert!(!koko.shell.usage.loading);
    assert!(!koko.shell.usage.error.is_empty());
    // An unreadable push neither wipes nor invalidates.
    let tag = koko.tagged_surface("usage.limits");
    koko.shell_on_surface(&store, "usage.limits.changed", &json!("junk"));
    assert_eq!(koko.shell.usage.limits, cached);
    assert!(koko.surface_tag_current(&tag).is_some());
    // A readable push folds.
    koko.shell_on_surface(
        &store,
        "usage.limits.changed",
        &json!({"providers": [], "refreshing": ["codex"]}),
    );
    assert_ne!(koko.shell.usage.limits, cached);
}

#[test]
fn login_handoff_whitespace_url_offers_the_fallback() {
    let mut koko = Koko::default();
    koko.requests.login = Some(requests::LoginHandoffUi {
        approval_id: "a1".to_string(),
        catching: true,
        ..Default::default()
    });
    koko.login_on_handoff(&json!({"url": "   "}));
    let login = koko.requests.login.as_ref().unwrap();
    assert!(login.url.is_empty());
    assert_eq!(
        login.fallback,
        Some(requests::CallbackFallback::Unreachable)
    );
}
