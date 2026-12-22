//! Answer-arm tests: the M8/composer/settings/shell mutation
//! arms that had no coverage, including bogus-index args that
//! must act on nothing (a plain `as usize` cast saturates
//! -1/NaN to row zero and truncates fractions onto real rows).

use super::*;

fn project(id: &str) -> ProjectSummary {
    serde_json::from_value(json!({ "id": id, "name": format!("Project {id}") })).unwrap()
}

fn koko_with_projects() -> Koko {
    Koko {
        projects: vec![project("p1"), project("p2"), project("p3")],
        ..Koko::default()
    }
}

fn move_project(koko: &mut Koko, id: &str, dir: Value) {
    koko.answer_m8(&mut Store::default(), "moveProject", &[Value::str(id), dir]);
}

#[test]
fn move_project_steps_and_clamps_at_both_ends() {
    let mut koko = koko_with_projects();
    move_project(&mut koko, "p2", Value::Number(-1.0));
    assert_eq!(koko.project_order, ["p2", "p1", "p3"]);
    move_project(&mut koko, "p2", Value::Number(-1.0));
    assert_eq!(koko.project_order, ["p2", "p1", "p3"], "already first");
    move_project(&mut koko, "p2", Value::Number(1.0));
    assert_eq!(koko.project_order, ["p1", "p2", "p3"]);
    move_project(&mut koko, "p3", Value::Number(1.0));
    assert_eq!(koko.project_order, ["p1", "p2", "p3"], "already last");
}

#[test]
fn move_project_huge_direction_saturates_instead_of_overflowing() {
    // A bogus direction casts to i64::MIN/MAX; pos + dir used
    // to overflow (panic in debug, wrap in release) instead of
    // clamping to the end it names.
    let mut koko = koko_with_projects();
    move_project(&mut koko, "p2", Value::Number(1e30));
    assert_eq!(koko.project_order, ["p1", "p3", "p2"]);
    move_project(&mut koko, "p2", Value::Number(-1e30));
    assert_eq!(koko.project_order, ["p2", "p1", "p3"]);
    move_project(&mut koko, "p1", Value::Number(f64::INFINITY));
    assert_eq!(koko.project_order, ["p2", "p3", "p1"]);
}

#[test]
fn move_project_unknown_id_and_bogus_direction_change_nothing() {
    let mut koko = koko_with_projects();
    move_project(&mut koko, "nope", Value::Number(1.0));
    assert!(koko.project_order.is_empty(), "unknown id sets no order");
    for dir in [
        Value::Number(f64::NAN),
        Value::str("down"),
        Value::Bool(true),
    ] {
        move_project(&mut koko, "p2", dir);
        assert_eq!(koko.project_order, ["p1", "p2", "p3"]);
    }
    // Missing direction arg is a no-move, not a panic.
    koko.answer_m8(&mut Store::default(), "moveProject", &[Value::str("p2")]);
    assert_eq!(koko.project_order, ["p1", "p2", "p3"]);
}

#[test]
fn toggle_arms_flip_each_set_independently() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    for (source, id) in [
        ("toggleProject", "p1"),
        ("toggleMore", "p1"),
        ("toggleOlder", "p2"),
    ] {
        koko.answer_m8(&mut store, source, &[Value::str(id)]);
    }
    assert!(koko.collapsed.contains("p1"));
    assert!(koko.show_all.contains("p1"));
    assert!(koko.older_open.contains("p2"));
    // Toggling again removes only that set's entry.
    koko.answer_m8(&mut store, "toggleProject", &[Value::str("p1")]);
    assert!(!koko.collapsed.contains("p1"));
    assert!(koko.show_all.contains("p1"));
}

#[test]
fn set_filter_kinds_agent_and_clearing() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.answer_m8(
        &mut store,
        "setFilter",
        &[Value::str("pinned"), Value::str("codex")],
    );
    assert_eq!(koko.filter.threads, ThreadFilterKind::Pinned);
    assert_eq!(koko.filter.agent.as_deref(), Some("codex"));
    koko.answer_m8(
        &mut store,
        "setFilter",
        &[Value::str("working"), Value::str("")],
    );
    assert_eq!(koko.filter.threads, ThreadFilterKind::Working);
    assert_eq!(koko.filter.agent, None, "empty agent clears the filter");
    // Unknown kinds keep the chosen filter; "all" clears it.
    koko.answer_m8(&mut store, "setFilter", &[Value::str("bogus")]);
    assert_eq!(koko.filter.threads, ThreadFilterKind::Working);
    koko.answer_m8(
        &mut store,
        "setFilter",
        &[Value::str("all"), Value::str("")],
    );
    assert_eq!(koko.filter.threads, ThreadFilterKind::All);
    assert_eq!(koko.filter.agent, None);
}

#[test]
fn set_sidebar_view_activity_else_projects() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.answer_m8(&mut store, "setSidebarView", &[Value::str("activity")]);
    assert_eq!(
        koko.sidebar_view,
        koko_core::projects::SidebarView::Activity
    );
    // Unknown views keep the chosen one; "projects" switches.
    koko.answer_m8(&mut store, "setSidebarView", &[Value::str("bogus")]);
    assert_eq!(
        koko.sidebar_view,
        koko_core::projects::SidebarView::Activity
    );
    koko.answer_m8(&mut store, "setSidebarView", &[Value::str("projects")]);
    assert_eq!(
        koko.sidebar_view,
        koko_core::projects::SidebarView::Projects
    );
}

#[test]
fn schedule_runs_toggles_panel_and_ignores_empty_id() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.answer_m8(&mut store, "scheduleRuns", &[Value::str("s1")]);
    assert_eq!(koko.m8_schedule_detail_id, "s1");
    // Same id closes; a different id switches panels.
    koko.answer_m8(&mut store, "scheduleRuns", &[Value::str("s1")]);
    assert_eq!(koko.m8_schedule_detail_id, "");
    koko.answer_m8(&mut store, "scheduleRuns", &[Value::str("s2")]);
    assert_eq!(koko.m8_schedule_detail_id, "s2");
    koko.answer_m8(&mut store, "scheduleRuns", &[Value::str("")]);
    assert_eq!(koko.m8_schedule_detail_id, "s2", "empty id is no-op");
}

#[test]
fn note_search_blank_clears_hits_and_pending() {
    let mut koko = Koko {
        m8_note_search_pending: true,
        ..Koko::default()
    };
    let mut store = Store::default();
    koko.answer_m8(&mut store, "noteSearch", &[Value::str("rent")]);
    assert_eq!(koko.m8_note_search_query, "rent");
    assert!(koko.m8_note_search_pending);
    koko.answer_m8(&mut store, "noteSearch", &[Value::str("   ")]);
    assert!(
        !koko.m8_note_search_pending,
        "blank query waits for nothing"
    );
    assert!(koko.m8_note_search.is_empty());
}

#[test]
fn tidy_check_resets_stale_offer_and_ignores_empty_project() {
    let mut koko = Koko {
        m8_tidy_project: "p1".to_string(),
        m8_tidy_offer: Some(koko_protocol::projects::TidyOffer {
            stale: vec!["n1".to_string()],
            offer: true,
            snoozed_until: None,
        }),
        m8_tidy_note: "started".to_string(),
        ..Koko::default()
    };
    let mut store = Store::default();
    // Empty project must not clear the live offer.
    koko.answer_m8(&mut store, "tidyCheck", &[Value::str("")]);
    assert_eq!(koko.m8_tidy_project, "p1");
    assert!(koko.m8_tidy_offer.is_some());
    // A new check drops the previous project's offer and note so
    // tidyStart cannot fire on stale state.
    koko.answer_m8(&mut store, "tidyCheck", &[Value::str("p2")]);
    assert_eq!(koko.m8_tidy_project, "p2");
    assert!(koko.m8_tidy_offer.is_none());
    assert_eq!(koko.m8_tidy_note, "");
}

#[test]
fn git_graph_search_records_query() {
    let mut koko = Koko::default();
    koko.answer_m8(
        &mut Store::default(),
        "gitGraphSearch",
        &[Value::str("fix parser")],
    );
    assert_eq!(koko.git_graph_query, "fix parser");
}

fn quote(id: &str) -> koko_core::composer::QuoteChip {
    koko_core::composer::QuoteChip {
        id: id.to_string(),
        text: format!("quoted {id}"),
        truncated: false,
        source_thread_id: "t1".to_string(),
        source_seq: 1,
        comment: String::new(),
    }
}

#[test]
fn remove_quote_bogus_index_removes_nothing() {
    let mut koko = Koko::default();
    let key = koko.composer_key();
    koko.composer.drafts.entry(key.clone()).or_default().quotes = vec![quote("q1"), quote("q2")];
    let mut store = Store::default();
    for bogus in [-1.0, f64::NAN, 0.5, f64::INFINITY] {
        koko.composer_answer(&mut store, "removeQuote", &[Value::Number(bogus)])
            .unwrap();
        assert_eq!(
            koko.composer.drafts[&key].quotes.len(),
            2,
            "bogus index {bogus} removed a quote"
        );
    }
    // Out-of-range and valid indexes behave as named.
    koko.composer_answer(&mut store, "removeQuote", &[Value::Number(9.0)])
        .unwrap();
    assert_eq!(koko.composer.drafts[&key].quotes.len(), 2);
    koko.composer_answer(&mut store, "removeQuote", &[Value::Number(0.0)])
        .unwrap();
    assert_eq!(koko.composer.drafts[&key].quotes[0].id, "q2");
}

#[test]
fn stash_delete_last_entry_closes_list_unknown_keeps_it() {
    let entry = |id: &str| koko_core::composer::StashEntry {
        id: id.to_string(),
        at: "2026-12-20T00:00:00Z".to_string(),
        text: "later".to_string(),
        attachments: Vec::new(),
        quotes: Vec::new(),
        refs: Default::default(),
        thread_id: None,
        machine: String::new(),
    };
    let mut koko = Koko::default();
    koko.composer.stash = koko_core::composer::PromptStash::new(vec![entry("s1"), entry("s2")]);
    koko.composer.stash_open = true;
    let mut store = Store::default();
    koko.composer_answer(&mut store, "stashDelete", &[Value::str("nope")])
        .unwrap();
    assert_eq!(koko.composer.stash.len(), 2);
    assert!(koko.composer.stash_open);
    assert!(!koko.composer.persist_dirty, "unknown id persists nothing");
    koko.composer_answer(&mut store, "stashDelete", &[Value::str("s1")])
        .unwrap();
    assert_eq!(koko.composer.stash.len(), 1);
    assert!(koko.composer.stash_open, "one entry left: list stays open");
    koko.composer_answer(&mut store, "stashDelete", &[Value::str("s2")])
        .unwrap();
    assert!(koko.composer.stash.is_empty());
    assert!(!koko.composer.stash_open, "empty stash closes its list");
}

#[test]
fn stash_toggle_empty_sets_feedback_nonempty_flips_open() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.composer_answer(&mut store, "stashToggle", &[])
        .unwrap();
    assert!(!koko.composer.stash_open);
    assert!(!koko.composer.feedback.is_empty(), "empty stash explains");
    koko.composer.stash =
        koko_core::composer::PromptStash::new(vec![koko_core::composer::StashEntry {
            id: "s1".to_string(),
            at: String::new(),
            text: "later".to_string(),
            attachments: Vec::new(),
            quotes: Vec::new(),
            refs: Default::default(),
            thread_id: None,
            machine: String::new(),
        }]);
    koko.composer_answer(&mut store, "stashToggle", &[])
        .unwrap();
    assert!(koko.composer.stash_open);
    koko.composer_answer(&mut store, "stashClose", &[]).unwrap();
    assert!(!koko.composer.stash_open);
}

#[test]
fn composer_filter_kinds_default_to_all() {
    use koko_core::composer::AtFilter;
    let mut koko = Koko::default();
    let mut store = Store::default();
    // Unknown kinds keep the chosen filter; "all" is explicit.
    for (arg, expected) in [
        ("threads", AtFilter::Threads),
        ("files", AtFilter::Files),
        ("plugins", AtFilter::Plugins),
        ("bogus", AtFilter::Plugins),
        ("", AtFilter::Plugins),
        ("all", AtFilter::All),
    ] {
        koko.composer_answer(&mut store, "composerFilter", &[Value::str(arg)])
            .unwrap();
        assert_eq!(koko.composer.at_filter, Some(expected), "{arg:?}");
    }
}

#[test]
fn pick_branch_and_checkout_arms() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.composer_answer(&mut store, "pickBranch", &[Value::str("feat/x")])
        .unwrap();
    assert_eq!(koko.composer.base_branch.as_deref(), Some("feat/x"));
    assert!(koko.composer.persist_dirty);
    koko.composer_answer(&mut store, "pickBranch", &[Value::str("")])
        .unwrap();
    assert_eq!(koko.composer.base_branch, None, "empty branch = current");
    koko.composer_answer(&mut store, "pickCheckout", &[Value::Bool(true)])
        .unwrap();
    assert!(koko.composer.use_worktree);
    // A non-bool arg names no checkout: it keeps the chosen
    // worktree instead of reading as off.
    koko.composer_answer(&mut store, "pickCheckout", &[Value::str("yes")])
        .unwrap();
    assert!(koko.composer.use_worktree);
}

#[test]
fn model_more_and_pick_agent_reset_cap() {
    let mut koko = Koko::default();
    koko.composer.model_cap = usize::MAX;
    let mut store = Store::default();
    koko.composer_answer(&mut store, "modelMore", &[]).unwrap();
    assert_eq!(koko.composer.model_cap, usize::MAX, "cap saturates");
    koko.composer_answer(&mut store, "pickAgent", &[Value::str("codex")])
        .unwrap();
    assert_eq!(koko.composer.model_agent, "codex");
    assert_eq!(koko.composer.model_cap, 12, "new agent resets the cap");
    koko.composer_answer(&mut store, "modelSearch", &[Value::str("gpt")])
        .unwrap();
    assert_eq!(koko.composer.model_search, "gpt");
}

#[test]
fn queue_cancel_edit_clears_editing_and_draft() {
    let mut koko = Koko::default();
    // Loaded: pre-load the cleared entry stands empty as
    // a tombstone against the pending persisted load.
    koko.composer.loaded = true;
    let key = koko.composer_key();
    koko.composer.drafts.entry(key.clone()).or_default().text = "edited".to_string();
    koko.composer.queue.editing = Some("q1".to_string());
    koko.composer_answer(&mut Store::default(), "queueCancelEdit", &[])
        .unwrap();
    assert_eq!(koko.composer.queue.editing, None);
    assert!(!koko.composer.drafts.contains_key(&key));
}

#[test]
fn settings_preview_remove_bogus_index_removes_nothing() {
    let mut settings = koko_protocol::settings::Settings::default();
    settings.extra.insert(
        "preview_allowed_folders".to_string(),
        json!(["/srv/a", "/srv/b"]),
    );
    let mut koko = Koko::default();
    koko.settings_page.store = Some(koko_core::settings_model::SettingsStore::new(settings));
    let folders = |koko: &Koko| {
        koko.settings_page
            .doc()
            .extra
            .get("preview_allowed_folders")
            .cloned()
    };
    let mut store = Store::default();
    for bogus in [-1.0, f64::NAN, 0.5] {
        koko.settings_answer(&mut store, "settingsPreviewRemove", &[Value::Number(bogus)])
            .unwrap();
        assert_eq!(
            folders(&koko),
            Some(json!(["/srv/a", "/srv/b"])),
            "bogus index {bogus} removed a folder"
        );
    }
    koko.settings_answer(&mut store, "settingsPreviewRemove", &[Value::Number(0.0)])
        .unwrap();
    assert_eq!(folders(&koko), Some(json!(["/srv/b"])));
}

#[test]
fn toast_arms_bogus_id_acts_on_nothing() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    let id = koko.shell_push_toast(
        &store,
        crate::shell_ui::ToastKind::Done,
        "Done".to_string(),
        "finished".to_string(),
        Some("t1".to_string()),
        crate::shell_ui::ToastAction::OpenThread,
        None,
    );
    assert_eq!(id, 1);
    // Fractional/negative/NaN ids must not truncate/saturate
    // onto toast 1 (dismiss, action, and open alike).
    for bogus in [1.9, -1.0, f64::NAN] {
        for source in ["toastDismiss", "toastAction", "toastOpen"] {
            koko.shell_answer(&mut store, source, &[Value::Number(bogus)]);
            assert_eq!(
                koko.shell.toasts.len(),
                1,
                "{source} with bogus id {bogus} acted on the toast"
            );
        }
    }
    koko.shell_answer(&mut store, "toastDismiss", &[Value::Number(1.0)]);
    assert!(koko.shell.toasts.is_empty());
}

#[test]
fn sessions_select_bogus_index_selects_nothing() {
    let mut koko = Koko::default();
    koko.shell.sessions.dialog.rows = vec![Default::default(), Default::default()];
    koko.shell.sessions.dialog.selected = 1;
    let mut store = Store::default();
    for bogus in [-1.0, f64::NAN, 0.5, 9.0] {
        koko.shell_answer(&mut store, "sessionsSelect", &[Value::Number(bogus)]);
        assert_eq!(
            koko.shell.sessions.dialog.selected, 1,
            "bogus index {bogus} moved the selection"
        );
    }
    koko.shell_answer(&mut store, "sessionsSelect", &[Value::Number(0.0)]);
    assert_eq!(koko.shell.sessions.dialog.selected, 0);
}
