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

#[test]
fn arg_index_rejects_negative_fractional_and_non_finite() {
    let args = |n: f64| vec![Value::Number(n)];
    assert_eq!(arg_index(&args(0.0), 0), Some(0));
    assert_eq!(arg_index(&args(3.0), 0), Some(3));
    // A plain `as usize` cast saturates each of these to 0,
    // naming the first row for an arg that names none.
    for bogus in [-1.0, -0.5, 1.5, f64::NAN, f64::INFINITY, 1e30] {
        assert_eq!(arg_index(&args(bogus), 0), None, "{bogus}");
    }
    assert_eq!(arg_index(&[], 0), None);
    assert_eq!(arg_index(&[Value::str("2")], 0), None);
}

#[test]
fn unknown_dock_and_org_verbs_name_no_action() {
    use koko_core::dock::StashAction;
    use koko_core::projects::OrgAction;
    use koko_protocol::dock::PrActionKind;
    // The verbs the Contract actually sends still map.
    assert_eq!(
        crate::answer_dock::stash_action("apply"),
        Some(StashAction::Apply)
    );
    assert_eq!(
        crate::answer_dock::stash_action("pop"),
        Some(StashAction::Pop)
    );
    assert_eq!(
        crate::answer_dock::stash_action("drop"),
        Some(StashAction::Drop)
    );
    assert_eq!(
        crate::answer_dock::pr_action("merge"),
        Some(PrActionKind::Merge)
    );
    assert_eq!(
        crate::answer_dock::pr_action("approve"),
        Some(PrActionKind::Approve)
    );
    assert_eq!(
        crate::answer_dock::pr_action("enqueue"),
        Some(PrActionKind::Enqueue)
    );
    assert_eq!(
        crate::answer_m8_editor::org_action("settle"),
        Some(OrgAction::Settle)
    );
    assert_eq!(
        crate::answer_m8_editor::org_action("snooze"),
        Some(OrgAction::SnoozeIndefinitely)
    );
    // Anything else must not default to a mutating action
    // (stash apply / PR merge / thread settle).
    for verb in ["", "bogus", "Apply", "MERGE", "settle ", "delete"] {
        assert_eq!(crate::answer_dock::stash_action(verb), None, "{verb:?}");
        assert_eq!(crate::answer_dock::pr_action(verb), None, "{verb:?}");
        assert_eq!(crate::answer_m8_editor::org_action(verb), None, "{verb:?}");
    }
}

#[test]
fn comment_open_line_validates_side_and_line() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    let open = |koko: &mut Koko, store: &mut Store, line: f64, side: &str| {
        koko.answer_dock(
            store,
            "dockM7CommentOpenLine",
            &[
                Value::str("src/a.rs"),
                Value::Number(line),
                Value::str(side),
            ],
        );
    };
    open(&mut koko, &mut store, 12.0, "LEFT");
    assert_eq!(koko.comment_line, 12);
    assert_eq!(koko.comment_side, "LEFT");
    // A bogus side never rides to the daemon verbatim, and a
    // negative line is file-level, not a saturated row.
    open(&mut koko, &mut store, -3.0, "MIDDLE");
    assert_eq!(koko.comment_line, 0);
    assert_eq!(koko.comment_side, "RIGHT");
    open(&mut koko, &mut store, 2.5, "left");
    assert_eq!(koko.comment_line, 0);
    assert_eq!(koko.comment_side, "RIGHT");
}

#[test]
fn comment_remove_bogus_index_removes_nothing() {
    let mut koko = Koko::default();
    koko.dock_key = koko.dock_context().key();
    koko.dock.diff_comments.push(koko_core::dock::DiffComment {
        path: "src/a.rs".to_string(),
        line: 1,
        side: "RIGHT".to_string(),
        body: "keep me".to_string(),
    });
    let mut store = Store::default();
    for bogus in [-1.0, f64::NAN, 0.5] {
        koko.answer_dock(&mut store, "dockM7CommentRemove", &[Value::Number(bogus)]);
        assert_eq!(koko.dock.diff_comments.len(), 1, "{bogus}");
    }
    koko.answer_dock(&mut store, "dockM7CommentRemove", &[Value::Number(0.0)]);
    assert!(koko.dock.diff_comments.is_empty());
}

#[test]
fn search_cursor_clears_on_new_query_and_tab() {
    let mut koko = Koko {
        search_cursor: Some("old-cursor".to_string()),
        search_append: true,
        ..Koko::default()
    };
    let mut store = Store::default();
    koko.answer_m8(&mut store, "setSearch", &[Value::str("new query")]);
    assert_eq!(koko.search_cursor, None, "old query's cursor is gone");
    assert!(!koko.search_append);
    koko.search_cursor = Some("tab-cursor".to_string());
    koko.search_append = true;
    koko.answer_m8(
        &mut store,
        "setSearchTab",
        &[Value::str("archived"), Value::str("new query")],
    );
    assert_eq!(koko.search_cursor, None, "old tab's cursor is gone");
    assert!(!koko.search_append);
}

#[test]
fn daemon_http_base_strips_one_ws_segment() {
    assert_eq!(
        daemon_http_base("ws://127.0.0.1:4173/ws"),
        "http://127.0.0.1:4173"
    );
    assert_eq!(
        daemon_http_base("wss://studio.example.com:4173/ws"),
        "https://studio.example.com:4173"
    );
    // A daemon mounted under a /ws prefix keeps it: only the
    // socket segment comes off.
    assert_eq!(
        daemon_http_base("ws://host.example/ws/ws"),
        "http://host.example/ws"
    );
    assert_eq!(daemon_http_base("ws://host.example"), "http://host.example");
    let mut koko = Koko {
        endpoint: Some(endpoint("ws://host.example/ws/ws")),
        ..Koko::default()
    };
    assert_eq!(
        koko.image_request("asset:a").unwrap().url,
        "http://host.example/ws/assets/a"
    );
}

#[test]
fn find_segments_double_backtick_and_fenced_code_stay_plain() {
    let marks = |text: &str| -> Vec<(String, String)> {
        find_segments(
            text,
            "hit",
            koko_core::find::CaseSensitivity::Insensitive,
            None,
            0,
        )
        .into_iter()
        .map(|s| (s.text, s.mark))
        .collect()
    };
    // Double-backtick span: a parity count of backticks reads
    // the inside as plain text and paints it.
    let segs = marks("``hit`` and hit");
    assert!(
        segs.iter().filter(|(_, m)| m == "1").count() == 1,
        "{segs:?}"
    );
    assert_eq!(segs.last().unwrap(), &("hit".to_string(), "1".to_string()));
    // Fenced block likewise; the hit after the fence paints.
    let segs = marks("```\nhit\n```\nhit");
    assert_eq!(segs.iter().filter(|(_, m)| m == "1").count(), 1, "{segs:?}");
    // An escaped backtick opens no span.
    let segs = marks("\\`hit");
    assert_eq!(segs.iter().filter(|(_, m)| m == "1").count(), 1, "{segs:?}");
    // A single-backtick span inside a double-backtick span
    // does not close it.
    let segs = marks("``a `hit` b`` hit");
    assert_eq!(segs.iter().filter(|(_, m)| m == "1").count(), 1, "{segs:?}");
}

#[test]
fn split_patch_files_quoted_and_rename_paths() {
    // Git C-quotes paths with special bytes; the key must be
    // the real path or the patch never matches its file row.
    let files =
        split_patch_files("diff --git \"a/caf\\303\\251.txt\" \"b/caf\\303\\251.txt\"\n+line\n");
    assert_eq!(files[0].0, "caf\u{e9}.txt");
    // A rename keys by the new path, spaces and all.
    let files = split_patch_files("diff --git a/old name.txt b/new name.txt\n+line\n");
    assert_eq!(files[0].0, "new name.txt");
    // A path holding a literal ` b/` segment keys whole.
    let files = split_patch_files("diff --git a/x b/y.txt b/x b/y.txt\n+line\n");
    assert_eq!(files[0].0, "x b/y.txt");
}

#[test]
fn info_mapped_and_unspecified_hosts_read_as_local() {
    let info = || {
        LinkEvent::Info(Box::new(
            serde_json::from_value(json!({
                "version": "0.1.6",
                "protocol_version": 1,
                "environment_id": "env-1",
                "hostname": "box",
                "os": "linux",
                "arch": "x86_64",
                "data_dir": "/tmp/k",
                "scopes": [],
                "started_at": "2026-12-09T00:00:00Z",
                "machine_id": "machine-1",
                "features": [],
            }))
            .unwrap(),
        ))
    };
    for (ws_url, remote) in [
        ("ws://[::ffff:127.0.0.1]:4173/ws", false),
        ("ws://0.0.0.0:4173/ws", false),
        ("ws://[::]:4173/ws", false),
        ("ws://[::ffff:192.168.1.9]:4173/ws", true),
        // Non-canonical octet spellings are not the address.
        ("ws://127.+1.0.1:4173/ws", true),
        ("ws://127.01.0.1:4173/ws", true),
    ] {
        let mut koko = Koko {
            endpoint: Some(endpoint(ws_url)),
            ..Koko::default()
        };
        koko.fold(&mut Store::default(), vec![info()]);
        assert_eq!(koko.daemon_remote, remote, "{ws_url}");
    }
}

#[test]
fn confirm_choose_past_last_row_declines_nothing() {
    let mut koko = Koko::default();
    let mut state = TranscriptState::new("t1");
    state
        .pending_approvals
        .push(koko_protocol::transcript::ApprovalRequest {
            id: "c1".to_string(),
            thread_id: "t1".to_string(),
            tool_name: "ui_confirm".to_string(),
            ..Default::default()
        });
    koko.transcript = Some(state);
    koko.requests_sync();
    // The card has three rows (confirm / do not / decline);
    // a past-end index must not fall through to Decline.
    let frames = koko.requests_choose(&Store::default(), 99);
    assert!(frames.is_empty());
    assert!(koko.requests.sending_id.is_empty(), "nothing was answered");
    // The real Decline row still declines.
    koko.requests_choose(&Store::default(), 2);
    assert_eq!(koko.requests.sending_id, "c1");
}

#[test]
fn composer_load_dedupes_picker_memory_and_blank_branch() {
    let mut koko = Koko::default();
    koko.load_composer_state(
        r#"{
            "favorites": ["codex:gpt-x", "codex:gpt-x", "", "claude:opus"],
            "recents": ["a:1", "a:1", "b:2", "c:3", "d:4", "e:5",
                        "f:6", "g:7", "h:8", "i:9"],
            "baseBranch": "   "
        }"#,
    );
    assert_eq!(koko.composer.favorites, ["codex:gpt-x", "claude:opus"]);
    assert_eq!(koko.composer.recents.len(), 8, "pick-time cap holds");
    assert_eq!(koko.composer.recents[0], "a:1");
    assert_eq!(koko.composer.base_branch, None);
}

#[test]
fn callback_port_range_and_busy_word_boundary() {
    use crate::requests::{CallbackFallback, callback_port, fallback_for_error};
    let progress = |port: serde_json::Value| koko_protocol::requests::RequestProgress {
        callback: Some(json!({ "port": port })),
        ..Default::default()
    };
    assert_eq!(callback_port(&progress(json!(65_535))), Some(65_535));
    assert_eq!(callback_port(&progress(json!(65_536))), None);
    assert_eq!(callback_port(&progress(json!(4_294_967_297_u64))), None);
    // "login used" contains "in use" but is not a busy port.
    assert_eq!(
        fallback_for_error("login used by another client"),
        CallbackFallback::Unreachable
    );
    assert_eq!(
        fallback_for_error("port 4317 is in use on this computer"),
        CallbackFallback::Busy
    );
}

#[test]
fn info_root_dot_ip_hosts_read_as_local() {
    // The root dot is part of the host spelling for IP literals
    // too, not just `localhost.`: `127.0.0.1.` is this machine.
    // A doubled dot is not a host spelling and stays remote.
    let info = || {
        LinkEvent::Info(Box::new(
            serde_json::from_value(json!({
                "version": "0.1.6",
                "protocol_version": 1,
                "environment_id": "env-1",
                "hostname": "box",
                "os": "linux",
                "arch": "x86_64",
                "data_dir": "/tmp/k",
                "scopes": [],
                "started_at": "2026-12-09T00:00:00Z",
                "machine_id": "machine-1",
                "features": [],
            }))
            .unwrap(),
        ))
    };
    for (ws_url, remote) in [
        ("ws://127.0.0.1.:4173/ws", false),
        ("ws://127.0.0.2.:4173/ws", false),
        ("ws://0.0.0.0.:4173/ws", false),
        // IPv4-mapped loopback in hex groups is still loopback.
        ("ws://[::ffff:7f00:1]:4173/ws", false),
        ("ws://localhost..:4173/ws", true),
        ("ws://127.0.0.1..:4173/ws", true),
        ("ws://192.168.1.9.:4173/ws", true),
    ] {
        let mut koko = Koko {
            endpoint: Some(endpoint(ws_url)),
            ..Koko::default()
        };
        koko.fold(&mut Store::default(), vec![info()]);
        assert_eq!(koko.daemon_remote, remote, "{ws_url}");
    }
}

#[test]
fn split_patch_files_mixed_quoted_rename_paths() {
    // Git C-quotes each side independently: a rename between a
    // special-byte name and a plain one quotes only one side.
    let files = split_patch_files("diff --git \"a/caf\\303\\251.txt\" b/plain.txt\n+line\n");
    assert_eq!(files[0].0, "plain.txt");
    let files = split_patch_files("diff --git a/plain.txt \"b/caf\\303\\251.txt\"\n+line\n");
    assert_eq!(files[0].0, "caf\u{e9}.txt");
    // The full C escape set git emits decodes, not just \n/\t:
    // a literal letter would key the section by a wrong path.
    let files = split_patch_files(
        "diff --git \"a/x\" \"b/a\\tb\\rc\\ad\\be\\vf\\fg\\\"h\\\\i.txt\"\n+line\n",
    );
    assert_eq!(files[0].0, "a\tb\rc\u{7}d\u{8}e\u{b}f\u{c}g\"h\\i.txt");
}

#[test]
fn confirm_cursor_wraps_and_bogus_digit_keeps_cursor() {
    let mut koko = Koko::default();
    let mut state = TranscriptState::new("t1");
    state
        .pending_approvals
        .push(koko_protocol::transcript::ApprovalRequest {
            id: "c1".to_string(),
            thread_id: "t1".to_string(),
            tool_name: "ui_confirm".to_string(),
            ..Default::default()
        });
    koko.transcript = Some(state);
    koko.requests_sync();
    let store = Store::default();
    // Up from the first row wraps to Decline; down wraps back.
    koko.requests_key(&store, "up");
    assert_eq!(koko.requests.cursor, 2);
    koko.requests_key(&store, "down");
    assert_eq!(koko.requests.cursor, 0);
    koko.requests_key(&store, "down");
    assert_eq!(koko.requests.cursor, 1);
    // A digit past the last row names no row: it must not
    // strand the cursor there, or the next Enter answers
    // nothing instead of the highlighted row.
    let frames = koko.requests_key(&store, "9");
    assert!(frames.is_empty());
    assert_eq!(koko.requests.cursor, 1);
    assert!(koko.requests.sending_id.is_empty());
    // Digit 0 and non-digit keys are no-ops too.
    assert!(koko.requests_digit(&store, 0).is_empty());
    assert!(koko.requests_key(&store, "x").is_empty());
    assert_eq!(koko.requests.cursor, 1);
    // Enter answers the highlighted row.
    koko.requests_key(&store, "enter");
    assert_eq!(koko.requests.sending_id, "c1");
}

#[test]
fn zoom_step_clamps_to_steps_and_syncs_prefs() {
    let mut koko = Koko::default();
    assert_eq!(koko.shell.zoom, 1.0);
    koko.shell_zoom_step(1);
    assert_eq!(koko.shell.zoom, 1.1);
    assert_eq!(koko.settings_page.prefs.ui_zoom, 1.1);
    assert!(koko.settings_page.dirty.app);
    // A huge delta clamps to the top step, never past it.
    koko.shell_zoom_step(1_000);
    assert_eq!(koko.shell.zoom, 2.0);
    koko.shell_zoom_step(-1_000);
    assert_eq!(koko.shell.zoom, 0.8);
    assert_eq!(koko.settings_page.prefs.ui_zoom, 0.8);
    // Stepping at the floor stays put and does not re-dirty
    // the prefs copy (the runtime rev still bumps so the
    // parent re-applies).
    koko.settings_page.dirty.app = false;
    let rev = koko.shell.zoom_rev;
    koko.shell_zoom_step(-1);
    assert_eq!(koko.shell.zoom, 0.8);
    assert!(!koko.settings_page.dirty.app);
    assert_eq!(koko.shell.zoom_rev, rev + 1);
}
