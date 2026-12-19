//! Edge tests for URL building, persisted-state loads, and
//! settings-surface folding that had no coverage: ticket and
//! visual-frame URLs (`source.rs`/`fold.rs`), image request
//! paths (`transcript_rows.rs`), shell-state load
//! (`shell_ui/answer.rs`), and `fold_settings` (`settings.rs`).

use super::*;
use exact_data_seam::Response;

fn endpoint(ws_url: &str) -> Endpoint {
    Endpoint {
        ws_url: ws_url.to_string(),
        token: "tok".to_string(),
    }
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

fn surface(tag: &str, result: serde_json::Value) -> LinkEvent {
    LinkEvent::Surface {
        tag: tag.to_string(),
        result,
    }
}

#[test]
fn ticket_is_url_encoded_into_the_socket_url() {
    let mut store = Store::default();
    let mut koko = Koko {
        endpoint: Some(endpoint("ws://127.0.0.1:4173/ws")),
        ..Koko::default()
    };
    // Reserved bytes in a ticket must not split the query or
    // start a fragment: the daemon reads one ticket value.
    let answer = koko
        .parse(
            &mut store,
            "link",
            &[],
            response(200, br#"{"ticket":"a+b&c=d#e f%g"}"#.to_vec()),
        )
        .unwrap();
    assert_eq!(
        later_url(answer),
        "ws://127.0.0.1:4173/ws?ticket=a%2Bb%26c%3Dd%23e%20f%25g"
    );
}

#[test]
fn empty_or_non_string_ticket_is_an_unexpected_reply() {
    let mut store = Store::default();
    for body in [
        br#"{"ticket":""}"#.as_slice(),
        br#"{"ticket":42}"#.as_slice(),
        br#"{"ticket":null}"#.as_slice(),
        b"not json".as_slice(),
    ] {
        let mut koko = Koko {
            endpoint: Some(endpoint("ws://127.0.0.1:4173/ws")),
            ..Koko::default()
        };
        let answer = koko
            .parse(&mut store, "link", &[], response(200, body.to_vec()))
            .unwrap();
        assert!(matches!(answer, Answer::Now(_)), "{body:?}");
        assert!(
            koko.failure
                .as_deref()
                .unwrap_or_default()
                .contains("unexpected reply"),
            "{body:?}: {:?}",
            koko.failure
        );
        assert_ne!(koko.connection, ConnectionState::Connecting);
    }
}

#[test]
fn visual_frame_url_spellings_join_the_daemon_base() {
    let mut koko = Koko {
        endpoint: Some(endpoint("wss://studio.example.com:4173/ws")),
        ..Koko::default()
    };
    let fold = |koko: &mut Koko, tag: &str, result: serde_json::Value| {
        koko.fold(&mut Store::default(), vec![surface(tag, result)]);
    };
    // Relative without a leading slash still joins with one;
    // it must not glue onto the host name.
    fold(&mut koko, "visual.frame:a", json!({ "url": "frame/abc" }));
    assert_eq!(
        koko.visual_urls["a"],
        "https://studio.example.com:4173/frame/abc"
    );
    // "http" alone is not an absolute URL.
    fold(&mut koko, "visual.frame:b", json!({ "url": "httpxyz" }));
    assert_eq!(
        koko.visual_urls["b"],
        "https://studio.example.com:4173/httpxyz"
    );
    fold(
        &mut koko,
        "visual.frame:c",
        json!({ "url": "http://cdn.example.com/f" }),
    );
    assert_eq!(koko.visual_urls["c"], "http://cdn.example.com/f");
}

#[test]
fn visual_frame_ticket_is_encoded_and_empty_keeps_nothing() {
    let mut koko = Koko {
        endpoint: Some(endpoint("ws://127.0.0.1:4173/ws")),
        ..Koko::default()
    };
    koko.fold(
        &mut Store::default(),
        vec![surface("visual.frame:a", json!({ "ticket": "x/y?z#w" }))],
    );
    assert_eq!(
        koko.visual_urls["a"],
        "http://127.0.0.1:4173/visual-frame/x%2Fy%3Fz%23w"
    );
    // No url and no ticket: nothing to load, no dead entry.
    koko.fold(
        &mut Store::default(),
        vec![surface("visual.frame:b", json!({}))],
    );
    assert!(!koko.visual_urls.contains_key("b"));
}

#[test]
fn image_request_encodes_asset_and_thread_segments() {
    let mut koko = Koko {
        endpoint: Some(endpoint("ws://127.0.0.1:4173/ws")),
        ..Koko::default()
    };
    let request = koko.image_request("asset:a/b?c#d").unwrap();
    assert_eq!(request.url, "http://127.0.0.1:4173/assets/a%2Fb%3Fc%23d");

    koko.transcript = Some(TranscriptState::new("t/1?x"));
    let request = koko.image_request("pics/my cat.png").unwrap();
    assert_eq!(
        request.url,
        "http://127.0.0.1:4173/threads/t%2F1%3Fx/image?path=pics/my%20cat.png"
    );
    // No endpoint: no request, caller marks the image failed.
    let mut offline = Koko::default();
    assert!(offline.image_request("asset:a").is_none());
}

#[test]
fn resolve_image_passes_through_only_known_schemes() {
    let mut koko = Koko::default();
    for source in [
        "data:image/png;base64,AAAA",
        "http://example.com/a.png",
        "https://example.com/a.png",
    ] {
        assert_eq!(koko.resolve_image(source).as_deref(), Some(source));
    }
    // Anything else needs a fetch (or the cache), including
    // lookalike schemes.
    for source in ["httpx://example.com/a.png", "asset:1", "pics/a.png", ""] {
        assert_eq!(koko.resolve_image(source), None, "{source}");
    }
    koko.image_cache
        .insert("asset:1".to_string(), "error:404".to_string());
    assert_eq!(koko.resolve_image("asset:1").as_deref(), Some("error:404"));
}

#[test]
fn shell_load_state_snaps_corrupt_zoom_to_a_step() {
    for (saved, check) in [(0.0, "first"), (-3.0, "first"), (1e9, "last")] {
        let mut koko = Koko::default();
        koko.shell_load_state(&json!({ "zoom": saved }));
        let steps = koko_core::settings_model::ZOOM_STEPS;
        let expected = if check == "first" {
            steps[0]
        } else {
            steps[steps.len() - 1]
        };
        assert_eq!(koko.shell.zoom, expected, "zoom {saved}");
    }
    // An off-step saved zoom snaps to the nearest real step.
    let mut koko = Koko::default();
    koko.shell_load_state(&json!({ "zoom": 1.13 }));
    assert!(
        koko_core::settings_model::ZOOM_STEPS.contains(&koko.shell.zoom),
        "zoom {} is not a step",
        koko.shell.zoom
    );
    // A non-number zoom leaves the current zoom alone.
    let before = koko.shell.zoom;
    koko.shell_load_state(&json!({ "zoom": "big" }));
    assert_eq!(koko.shell.zoom, before);
}

#[test]
fn shell_load_state_reload_replaces_dock_threads() {
    let mut koko = Koko::default();
    let saved = json!({
        "dock_threads": {
            "t1": { "open": true, "panels": [], "tabs": [] },
            "t2": { "open": false, "panels": [], "tabs": [] }
        }
    });
    koko.shell_load_state(&saved);
    assert_eq!(koko.shell.dock.per_thread.len(), 2);
    assert_eq!(koko.shell.dock.per_thread_order.len(), 2);
    // Loading again (or a smaller file) replaces, never appends
    // duplicates or keeps threads the file no longer has.
    koko.shell_load_state(&saved);
    assert_eq!(koko.shell.dock.per_thread_order.len(), 2);
    koko.shell_load_state(&json!({
        "dock_threads": { "t2": { "open": true, "panels": [], "tabs": [] } }
    }));
    assert_eq!(koko.shell.dock.per_thread.len(), 1);
    assert_eq!(koko.shell.dock.per_thread_order, ["t2"]);
    assert!(koko.shell.dock.per_thread["t2"].open);
}

#[test]
fn shell_load_state_clamps_dock_width_and_drops_unknown_panels() {
    let mut koko = Koko::default();
    koko.shell_load_state(&json!({
        "dock": { "open": true, "width": 99999.0, "panels": ["nope"] }
    }));
    assert!(koko.shell.dock.open);
    assert!(koko.shell.dock.width < 99999.0);
    assert!(koko.shell.dock.panels.is_empty());
    koko.shell_load_state(&json!({ "dock": { "width": -50.0 } }));
    assert!(koko.shell.dock.width > 0.0);
}

#[test]
fn fold_settings_routes_by_tag_and_clears_loading() {
    let mut koko = Koko::default();
    koko.settings_panel.loading = true;
    koko.fold_settings(&surface(
        "usage.limits",
        json!({ "providers": [{ "provider": "pi" }] }),
    ));
    assert!(!koko.settings_panel.loading);
    assert_eq!(
        koko.settings_panel
            .limits
            .as_ref()
            .map(|l| l.providers.len()),
        Some(1)
    );
    // The changed push folds the same way.
    koko.fold_settings(&surface("usage.limits.changed", json!({ "providers": [] })));
    assert_eq!(
        koko.settings_panel
            .limits
            .as_ref()
            .map(|l| l.providers.len()),
        Some(0)
    );
    koko.fold_settings(&surface("usage.summary", json!({ "rows": [] })));
    assert!(koko.settings_panel.summary.is_some());
    koko.fold_settings(&surface(
        "providers.accounts.list",
        json!({ "accounts": [] }),
    ));
    assert!(koko.settings_panel.accounts.is_some());
    // Other surfaces' results do not touch the panel.
    koko.settings_panel.loading = true;
    koko.fold_settings(&surface("threads.list", json!({})));
    assert!(koko.settings_panel.loading);
}

#[test]
fn fold_settings_failure_only_for_panel_reads() {
    let mut koko = Koko::default();
    koko.settings_panel.loading = true;
    koko.fold_settings(&LinkEvent::SurfaceFailed {
        tag: "usage.summary".to_string(),
        message: "daemon said no".to_string(),
    });
    assert!(!koko.settings_panel.loading);
    assert_eq!(koko.settings_panel.error, "daemon said no");
    // A failure from another surface leaves the panel alone.
    koko.settings_panel.loading = true;
    koko.fold_settings(&LinkEvent::SurfaceFailed {
        tag: "threads.list".to_string(),
        message: "other".to_string(),
    });
    assert!(koko.settings_panel.loading);
    assert_eq!(koko.settings_panel.error, "daemon said no");
    // Non-surface events are ignored.
    koko.fold_settings(&LinkEvent::Lagged);
    assert!(koko.settings_panel.loading);
}

#[test]
fn load_ui_state_tolerates_wrong_shaped_fields() {
    let mut koko = Koko {
        collapsed: ["keep".to_string()].into_iter().collect(),
        ..Koko::default()
    };
    // Not JSON at all: state stands.
    koko.load_ui_state("{nope");
    assert!(koko.collapsed.contains("keep"));
    // Wrong-typed fields read as absent, mixed arrays keep the
    // strings, and unknown filter kinds fall back to all.
    koko.load_ui_state(
        r#"{"collapsed":"p1","order":["p2",3,null,"p1"],"filterKind":"bogus",
            "agent":7,"attentionDismissals":{"t1":"x","t2":5},
            "childrenExpanded":{"t1":"yes","t2":true},
            "snoozeWokeBaseline":"yes"}"#,
    );
    assert!(koko.collapsed.is_empty());
    assert_eq!(koko.project_order, ["p2", "p1"]);
    assert_eq!(koko.filter.threads, ThreadFilterKind::All);
    assert_eq!(koko.filter.agent, None);
    assert_eq!(koko.attention_dismissals.len(), 1);
    assert_eq!(koko.attention_dismissals["t2"], 5);
    assert_eq!(koko.children_expanded.len(), 1);
    assert!(!koko.snooze_woke_baseline);
}
