//! Failed-fetch retry tests: a fetch that fails must not
//! wedge its loading state or suppress every retry of the
//! same query for the session, and the image cache must
//! stay byte-bounded with transport errors retrying on
//! reconnect.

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

fn fold_one(koko: &mut Koko, event: LinkEvent) -> Vec<String> {
    koko.fold(&mut Store::default(), vec![event])
}

#[test]
fn unscoped_composer_failure_unwedges_picker_fetches() {
    let mut koko = Koko::default();
    koko.composer.files_query = Some("ab".to_string());
    koko.composer.files_loading = true;
    koko.composer.mention_query = Some("ab".to_string());
    koko.composer.mention_loading = true;
    koko.composer.skills_key = Some("p1|claude-code|default".to_string());
    koko.composer.skills_loading = true;
    koko.composer
        .catalog_requested
        .insert("claude-code/default".to_string());
    fold_one(
        &mut koko,
        LinkEvent::ComposerCallFailed {
            thread_id: None,
            message: "daemon said no".to_string(),
        },
    );
    // Nothing stays loading and no recorded query/key
    // suppresses the retry of the same spelling.
    assert_eq!(koko.composer.files_query, None);
    assert!(!koko.composer.files_loading);
    assert_eq!(koko.composer.mention_query, None);
    assert!(!koko.composer.mention_loading);
    assert_eq!(koko.composer.skills_key, None);
    assert!(!koko.composer.skills_loading);
    assert!(koko.composer.catalog_requested.is_empty());
    assert_eq!(koko.composer.feedback, "daemon said no");
}

#[test]
fn thread_scoped_failure_keeps_picker_state() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.composer.files_query = Some("ab".to_string());
    koko.composer.files_loading = true;
    koko.composer
        .catalog_requested
        .insert("claude-code/default".to_string());
    fold_one(
        &mut koko,
        LinkEvent::ComposerCallFailed {
            thread_id: Some("t1".to_string()),
            message: "send failed".to_string(),
        },
    );
    // A send/target failure says nothing about the picker
    // fetches still in flight.
    assert_eq!(koko.composer.files_query.as_deref(), Some("ab"));
    assert!(koko.composer.files_loading);
    assert_eq!(koko.composer.catalog_requested.len(), 1);
}

#[test]
fn catalog_not_marked_requested_while_offline() {
    let mut koko = Koko::default();
    assert!(!koko.link.is_live());
    assert!(koko.ensure_active_catalog().is_empty());
    assert!(
        koko.composer.catalog_requested.is_empty(),
        "a dropped offline call must not suppress the live fetch"
    );
    let mut koko = live_koko();
    assert!(!koko.ensure_active_catalog().is_empty());
    assert_eq!(koko.composer.catalog_requested.len(), 1);
    // Second ensure while in flight sends nothing.
    assert!(koko.ensure_active_catalog().is_empty());
}

#[test]
fn pr_detail_failure_allows_refetch() {
    let mut koko = live_koko();
    koko.threads = vec![
        serde_json::from_value(json!({"id": "t1", "project_id": "p1", "title": "T"})).unwrap(),
    ];
    koko.transcript = Some(TranscriptState {
        thread_id: "t1".to_string(),
        blocks: vec![Block::Marker {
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
        }],
        ..Default::default()
    });
    assert!(!koko.request_pr_details().is_empty());
    assert!(koko.request_pr_details().is_empty(), "in flight once");
    fold_one(
        &mut koko,
        LinkEvent::SurfaceFailed {
            tag: "pr.detail:p1:7#1".to_string(),
            message: "boom".to_string(),
        },
    );
    assert!(
        !koko.request_pr_details().is_empty(),
        "a failed detail fetch retries on the next fold"
    );
}

#[test]
fn image_cache_evicts_oldest_over_byte_cap() {
    let mut koko = Koko::default();
    let chunk = "x".repeat(20 * 1024 * 1024);
    koko.cache_image("a".to_string(), chunk.clone());
    koko.cache_image("b".to_string(), chunk.clone());
    koko.cache_image("c".to_string(), chunk);
    // 60 MiB offered, 48 MiB cap: the oldest entry goes,
    // the two newest stay.
    assert_eq!(koko.resolve_image("a"), None);
    assert!(koko.resolve_image("b").is_some());
    assert!(koko.resolve_image("c").is_some());
    assert!(koko.image_cache_bytes <= 48 * 1024 * 1024);
    // Re-caching an existing key replaces, never double-counts.
    let before = koko.image_cache_bytes;
    koko.cache_image("c".to_string(), "error:404".to_string());
    assert_eq!(
        koko.image_cache_bytes,
        before - 20 * 1024 * 1024 + "error:404".len()
    );
    assert_eq!(koko.image_cache_order.len(), koko.image_cache.len());
}

#[test]
fn transient_image_errors_drop_for_reconnect_retry() {
    let mut koko = Koko::default();
    koko.cache_image("asset:1".to_string(), "error:0".to_string());
    koko.cache_image("asset:2".to_string(), "error:404".to_string());
    koko.cache_image("asset:3".to_string(), "error:toobig".to_string());
    koko.cache_image(
        "asset:4".to_string(),
        "data:image/png;base64,AAAA".to_string(),
    );
    koko.drop_transient_image_errors();
    // Only the transport failure retries; daemon-answered
    // errors and real data stay cached.
    assert_eq!(koko.resolve_image("asset:1"), None);
    assert_eq!(koko.resolve_image("asset:2").as_deref(), Some("error:404"));
    assert_eq!(
        koko.resolve_image("asset:3").as_deref(),
        Some("error:toobig")
    );
    assert!(koko.resolve_image("asset:4").is_some());
    assert_eq!(koko.image_cache_order.len(), koko.image_cache.len());
    assert_eq!(
        koko.image_cache_bytes,
        koko.image_cache.values().map(String::len).sum::<usize>()
    );
}

fn m8_failed(koko: &mut Koko, method: &str) {
    fold_one(
        koko,
        LinkEvent::M8CallFailed {
            method: method.to_string(),
            message: "daemon said no".to_string(),
        },
    );
}

#[test]
fn failed_note_detail_settles_editor_without_saving_empty_body() {
    let mut koko = Koko::default();
    koko.m8_editor.kind = "note".to_string();
    koko.m8_editor.id = "n1".to_string();
    koko.m8_editor.title = "Plan".to_string();
    koko.m8_editor.loading = true;
    m8_failed(&mut koko, "notes.get");
    assert!(!koko.m8_editor.loading, "no loading line forever");
    assert!(
        koko.m8_editor.target_missing,
        "save must not write the empty body over the note"
    );
    assert_eq!(koko.m8_error, "daemon said no");
    // A failure after the detail landed settles nothing.
    let mut koko = Koko::default();
    koko.m8_editor.kind = "note".to_string();
    koko.m8_editor.id = "n1".to_string();
    koko.m8_editor.body = "real body".to_string();
    m8_failed(&mut koko, "notes.get");
    assert!(!koko.m8_editor.target_missing);
    assert_eq!(koko.m8_editor.body, "real body");
}

#[test]
fn failed_members_and_map_first_loads_close_detail_panel() {
    let mut koko = Koko {
        m8_detail_kind: "members".to_string(),
        m8_detail_project: "p1".to_string(),
        m8_members_project: "p1".to_string(),
        ..Koko::default()
    };
    assert_eq!(koko.detail_summary(), "Loading\u{2026}");
    m8_failed(&mut koko, "projects.members.status");
    assert!(koko.m8_detail_kind.is_empty(), "panel not loading forever");
    assert!(koko.m8_detail_project.is_empty());

    let mut koko = Koko {
        m8_detail_kind: "map".to_string(),
        m8_detail_project: "p1".to_string(),
        ..Koko::default()
    };
    assert_eq!(koko.detail_summary(), "Loading\u{2026}");
    m8_failed(&mut koko, "projects.map");
    assert!(koko.m8_detail_kind.is_empty());
    assert!(koko.m8_detail_project.is_empty());
}

#[test]
fn failed_roots_and_schedule_previews_clear_checking_text() {
    let mut koko = Koko::default();
    koko.m8_editor.kind = "roots".to_string();
    koko.m8_editor.id = "p1".to_string();
    koko.m8_editor.preview = "Checking folder\u{2026}".to_string();
    koko.m8_editor.roots_preview_project = "p1".to_string();
    m8_failed(&mut koko, "projects.roots.preview");
    assert!(koko.m8_editor.preview.is_empty());
    assert!(koko.m8_editor.roots_preview_project.is_empty());

    let mut koko = Koko::default();
    koko.m8_editor.kind = "schedule".to_string();
    koko.m8_editor.preview = "Next runs: tomorrow".to_string();
    m8_failed(&mut koko, "schedules.preview");
    assert!(
        koko.m8_editor.preview.is_empty(),
        "stale runs are not the failed preview's answer"
    );
}

#[test]
fn handoff_create_failure_and_success_settle_dialog() {
    let mut koko = Koko::default();
    koko.shell.handoff = Some(shell_ui::HandoffUi {
        thread_id: "t1".to_string(),
        sending: true,
        error: String::new(),
    });
    koko.shell.pending_handoff_thread = Some("t2".to_string());
    fold_one(
        &mut koko,
        LinkEvent::SendFailed {
            thread_id: "t2".to_string(),
            message_id: "m1".to_string(),
            message: "provider unavailable".to_string(),
        },
    );
    assert_eq!(koko.shell.pending_handoff_thread, None);
    let handoff = koko.shell.handoff.as_ref().unwrap();
    assert!(!handoff.sending, "rows re-enable for a retry pick");
    assert_eq!(handoff.error, "provider unavailable");

    // Success closes the dialog over the new thread instead
    // of leaving it open and sending.
    let mut koko = Koko::default();
    koko.shell.handoff = Some(shell_ui::HandoffUi {
        thread_id: "t1".to_string(),
        sending: true,
        error: String::new(),
    });
    koko.shell.pending_handoff_thread = Some("t2".to_string());
    let event = koko_protocol::model::RawEvent {
        seq: 1,
        thread_id: Some("t2".to_string()),
        at: None,
        kind: Some("thread_created".to_string()),
        body: json!({}),
    };
    koko.shell_on_event(&Store::default(), &event);
    assert_eq!(koko.shell.pending_handoff_thread, None);
    assert!(koko.shell.handoff.is_none(), "dialog closed on success");
    assert_eq!(koko.selected_id.as_deref(), Some("t2"));
}

#[test]
fn settings_first_load_failures_settle_instead_of_loading_forever() {
    // Each section checks `!loaded` before its problem
    // line, so a failure that only set the problem left
    // "Loading…" up and the error unreachable.
    type Case = (&'static str, fn(&Koko) -> bool, fn(&Koko) -> &str);
    let cases: [Case; 6] = [
        (
            "settings.accounts",
            |k| k.settings_page.accounts_loaded,
            |k| &k.settings_page.accounts_problem,
        ),
        (
            "settings.providers",
            |k| k.settings_page.providers_loaded,
            |k| &k.settings_page.providers_problem,
        ),
        (
            "settings.acp.agents",
            |k| k.settings_page.acp_loaded,
            |k| &k.settings_page.acp_problem,
        ),
        (
            "settings.acp.registry",
            |k| k.settings_page.acp_registry_loaded,
            |k| &k.settings_page.acp_registry_problem,
        ),
        (
            "settings.tokens",
            |k| k.settings_page.tokens_loaded,
            |k| &k.settings_page.tokens_problem,
        ),
        (
            "settings.integrations",
            |k| k.settings_page.integrations_loaded,
            |k| &k.settings_page.integrations_problem,
        ),
    ];
    for (tag, loaded, problem) in cases {
        let mut koko = Koko::default();
        assert!(!loaded(&koko), "{tag} starts unloaded");
        koko.settings_surface_failed(&mut Store::default(), tag, "daemon said no");
        assert!(loaded(&koko), "{tag} failure settles the loading line");
        assert_eq!(problem(&koko), "daemon said no", "{tag} problem shows");
    }

    // The rendered rows agree: problem, no loading line.
    let mut koko = Koko::default();
    koko.settings_page.store = Some(koko_core::settings_model::SettingsStore::new(
        koko_protocol::settings::Settings::default(),
    ));
    for (tag, tab, loading_id) in [
        (
            "settings.accounts",
            koko_core::settings_model::SettingsTab::Accounts,
            "accounts-loading",
        ),
        (
            "settings.skills",
            koko_core::settings_model::SettingsTab::Skills,
            "skills-loading",
        ),
        (
            "settings.plugins",
            koko_core::settings_model::SettingsTab::Plugins,
            "plugins-loading",
        ),
        (
            "settings.tokens",
            koko_core::settings_model::SettingsTab::Devices,
            "tokens-loading",
        ),
    ] {
        koko.settings_surface_failed(&mut Store::default(), tag, "daemon said no");
        koko.settings_page.tab = tab;
        let rows: Vec<_> = koko
            .settings_page
            .sections(&settings_ui::SettingsCtx::default())
            .into_iter()
            .flat_map(|section| section.rows)
            .collect();
        assert!(
            !rows.iter().any(|row| row.id == loading_id),
            "{tag} failure leaves no {loading_id} row"
        );
        assert!(
            rows.iter().any(|row| row.title == "daemon said no"),
            "{tag} failure shows its problem row"
        );
    }
}

#[test]
fn share_failure_clears_waiting_lines() {
    let mut koko = Koko::default();
    koko.settings_page.share_waiting.insert(
        "notifications".to_string(),
        "Waiting for your other machines".to_string(),
    );
    koko.settings_page.share_base = Some(koko_protocol::settings::Settings::default());
    koko.settings_surface_failed(&mut Store::default(), "settings.share", "daemon said no");
    assert!(
        koko.settings_page.share_waiting.is_empty(),
        "a dead share does not read queued forever"
    );
    assert!(koko.settings_page.share_base.is_none());
}

#[test]
fn failed_browse_and_scan_drop_the_stale_listing() {
    let mut koko = Koko::default();
    koko.m8_editor.kind = "roots".to_string();
    koko.m8_editor.body = "/new/folder".to_string();
    koko.m8_browse = Some(koko_protocol::projects::ProjectsBrowseResult {
        path: "/old".to_string(),
        parent: None,
        directories: Vec::new(),
        has_more: false,
    });
    m8_failed(&mut koko, "projects.browse");
    assert!(
        koko.m8_browse.is_none(),
        "the old folder's listing is not the new folder's answer"
    );

    koko.m8_scan = Some(koko_protocol::projects::ProjectsScanReposResult {
        path: "/old".to_string(),
        name: "old".to_string(),
        is_git: false,
        candidates: Vec::new(),
        rejected: Vec::new(),
        existing_project_id: None,
        truncated: false,
    });
    koko.m8_scan_selected = vec!["member".to_string()];
    m8_failed(&mut koko, "projects.scan_repos");
    assert!(
        koko.m8_scan.is_none(),
        "a stale scan must not stay applicable to the old folder"
    );
    assert!(koko.m8_scan_selected.is_empty());
    assert_eq!(koko.m8_error, "daemon said no");
}
