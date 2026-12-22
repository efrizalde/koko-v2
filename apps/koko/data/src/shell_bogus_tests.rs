//! Bogus-arg tests for shell/dock answer arms the earlier
//! rounds had not reached: a missing or non-bool switch arg
//! read as off (resetting a chosen filter, fork/worktree
//! checkbox, or window focus, and refetching), an unknown
//! enum value (archived date range, usage period, rail page)
//! replaced the chosen one and persisted, and an empty id /
//! path mutated state nobody named (child expand/dismiss
//! sets, dock checked set, preview target, diff-comment
//! draft). Every bogus arm below must act on nothing; the
//! real readings still apply.

use super::*;
use crate::shell_ui::{ForkUi, WorktreeUi};

fn shell(koko: &mut Koko, source: &str, args: &[Value]) {
    koko.shell_answer(&mut Store::default(), source, args)
        .unwrap()
        .unwrap();
}

fn dock(koko: &mut Koko, source: &str, args: &[Value]) {
    koko.answer_dock(&mut Store::default(), source, args)
        .unwrap()
        .unwrap();
}

fn bogus_switches() -> [Vec<Value>; 3] {
    [
        vec![],
        vec![Value::Number(f64::NAN)],
        vec![Value::str("off")],
    ]
}

#[test]
fn archived_switch_bogus_arg_keeps_filter_and_cursor() {
    let mut koko = Koko::default();
    koko.shell.archived.scope_all = true;
    koko.shell.archived.has_changes = true;
    koko.shell.archived.cursor = Some("page-2".to_string());
    for source in ["archivedScope", "archivedChanged"] {
        for args in bogus_switches() {
            shell(&mut koko, source, &args);
        }
    }
    assert!(koko.shell.archived.scope_all);
    assert!(koko.shell.archived.has_changes);
    // No refetch either: the cursor survives and nothing loads.
    assert_eq!(koko.shell.archived.cursor.as_deref(), Some("page-2"));
    assert!(!koko.shell.archived.loading);
    // A real switch reading still applies and refetches.
    shell(&mut koko, "archivedScope", &[Value::Bool(false)]);
    assert!(!koko.shell.archived.scope_all);
    assert_eq!(koko.shell.archived.cursor, None);
    assert!(koko.shell.archived.loading);
}

#[test]
fn archived_date_bogus_range_keeps_chosen_range() {
    let mut koko = Koko::default();
    koko.shell.archived.date_range = "30".to_string();
    koko.shell.archived.cursor = Some("page-2".to_string());
    for args in [
        vec![],
        vec![Value::str("")],
        vec![Value::str("365")],
        vec![Value::str("last-week")],
        vec![Value::Number(7.0)],
    ] {
        shell(&mut koko, "archivedDate", &args);
        assert_eq!(koko.shell.archived.date_range, "30", "{args:?}");
    }
    assert_eq!(koko.shell.archived.cursor.as_deref(), Some("page-2"));
    assert!(!koko.shell.archived.loading);
    for range in ["all", "7", "30", "90"] {
        shell(&mut koko, "archivedDate", &[Value::str(range)]);
        assert_eq!(koko.shell.archived.date_range, range);
    }
}

#[test]
fn usage_period_bogus_value_keeps_chosen_period() {
    let mut koko = Koko::default();
    koko.shell.usage.period = "7d".to_string();
    for args in [
        vec![],
        vec![Value::str("")],
        vec![Value::str("90d")],
        vec![Value::Number(7.0)],
    ] {
        shell(&mut koko, "usagePeriod", &args);
        assert_eq!(koko.shell.usage.period, "7d", "{args:?}");
        assert!(!koko.shell.usage.loading, "{args:?} refetched");
    }
    shell(&mut koko, "usagePeriod", &[Value::str("30d")]);
    assert_eq!(koko.shell.usage.period, "30d");
    // Offline the refetch drops unsent, so no loading
    // flag wedges waiting for an answer that cannot come.
    assert!(!koko.shell.usage.loading);
    shell(&mut koko, "usagePeriod", &[Value::str("all")]);
    assert_eq!(koko.shell.usage.period, "all");
}

#[test]
fn fork_and_worktree_switch_bogus_arg_keeps_checkboxes() {
    let mut koko = Koko::default();
    koko.shell.fork = Some(ForkUi {
        mode: "fork",
        thread_id: "t1".to_string(),
        machine_id: None,
        provider_kind: String::new(),
        note: String::new(),
        note_loading: false,
        push_origin: true,
        provision: true,
        sending: false,
        error: String::new(),
    });
    koko.shell.worktree = Some(WorktreeUi {
        thread_id: "t1".to_string(),
        inspection: None,
        error: String::new(),
        busy: false,
        force: true,
        delete_branch: true,
    });
    for source in [
        "forkPush",
        "forkProvision",
        "worktreeForce",
        "worktreeDeleteBranch",
    ] {
        for args in bogus_switches() {
            shell(&mut koko, source, &args);
        }
    }
    let fork = koko.shell.fork.as_ref().unwrap();
    assert!(fork.push_origin && fork.provision);
    let worktree = koko.shell.worktree.as_ref().unwrap();
    assert!(worktree.force && worktree.delete_branch);
    shell(&mut koko, "forkPush", &[Value::Bool(false)]);
    assert!(!koko.shell.fork.as_ref().unwrap().push_origin);
    shell(&mut koko, "worktreeForce", &[Value::Bool(false)]);
    assert!(!koko.shell.worktree.as_ref().unwrap().force);
}

#[test]
fn window_focus_bogus_arg_keeps_focus() {
    let mut koko = Koko::default();
    koko.shell.window_focused = true;
    for args in bogus_switches() {
        shell(&mut koko, "windowFocus", &args);
        assert!(koko.shell.window_focused, "{args:?}");
    }
    shell(&mut koko, "windowFocus", &[Value::Bool(false)]);
    assert!(!koko.shell.window_focused);
}

#[test]
fn rail_pick_bogus_page_keeps_and_does_not_persist() {
    let mut koko = Koko::default();
    koko.shell.rail_page = "schedules".to_string();
    for (source, args) in [
        ("railPick", vec![]),
        ("railPick", vec![Value::str("")]),
        ("railPick", vec![Value::str("settings")]),
        ("railPanel", vec![Value::str("bogus"), Value::str("notes")]),
    ] {
        shell(&mut koko, source, &args);
        assert_eq!(koko.shell.rail_page, "schedules", "{source} {args:?}");
        assert!(!koko.shell.persist_dirty, "{source} {args:?} persisted");
    }
    for page in ["home", "schedules", "prs", "usage"] {
        shell(&mut koko, "railPick", &[Value::str(page)]);
        assert_eq!(koko.shell.rail_page, page);
    }
    shell(
        &mut koko,
        "railPanel",
        &[Value::str("notes"), Value::str("notes")],
    );
    assert_eq!(koko.shell.rail_page, "notes");
}

#[test]
fn child_empty_id_inserts_nothing() {
    let mut koko = Koko::default();
    for source in ["childToggle", "childDismiss"] {
        for args in [vec![], vec![Value::str("")], vec![Value::Number(3.0)]] {
            shell(&mut koko, source, &args);
        }
    }
    assert!(koko.children_expanded.is_empty());
    assert!(koko.dismissed_children.is_empty());
    assert!(!koko.shell.persist_dirty);
    shell(&mut koko, "childToggle", &[Value::str("t1")]);
    assert_eq!(koko.children_expanded.get("t1"), Some(&false));
    shell(&mut koko, "childDismiss", &[Value::str("t2")]);
    assert!(koko.dismissed_children.contains("t2"));
}

#[test]
fn shell_load_state_drops_unknown_rail_page_and_empty_thread() {
    let mut koko = Koko::default();
    koko.shell.rail_page = "prs".to_string();
    koko.shell_load_state(&json!({
        "rail_page": "bogus",
        "dock": { "panels": ["changes", "changes", "notes"] },
        "dock_threads": {
            "": { "open": true, "panels": [], "tabs": [] },
            "t1": {
                "open": true,
                "panels": ["notes", "notes"],
                "tabs": [{ "kind": "chat", "title": "T", "ref_id": "t1" }],
                "active_tab": "chat:gone"
            }
        }
    }));
    // A corrupt saved page must not strand the rail on a page
    // no button highlights; duplicate panels collapse.
    assert_eq!(koko.shell.rail_page, "prs");
    assert_eq!(koko.shell.dock.panels.len(), 2);
    assert_eq!(koko.shell.dock.per_thread.len(), 1);
    assert_eq!(koko.shell.dock.per_thread_order, ["t1"]);
    let saved = &koko.shell.dock.per_thread["t1"];
    assert_eq!(saved.panels.len(), 1);
    // An active tab that is not among the tabs falls back to a
    // real tab instead of dangling.
    assert_eq!(saved.active_tab, saved.tabs[0].key);
    koko.shell_load_state(&json!({ "rail_page": "usage" }));
    assert_eq!(koko.shell.rail_page, "usage");
}

#[test]
fn dock_empty_path_arms_mutate_nothing() {
    let mut koko = Koko::default();
    koko.dock_switch();
    koko.dock.checked.insert("a.rs".to_string());
    koko.dock.folder = "src".to_string();
    for source in ["dockM7ToggleChecked", "dockM7OpenFile", "dockM7PreviewOpen"] {
        for args in [vec![], vec![Value::str("")], vec![Value::Number(1.0)]] {
            dock(&mut koko, source, &args);
        }
    }
    // The empty path never joins the checked set (a bulk stage
    // would send it to the daemon) and no preview opens.
    assert_eq!(koko.dock.checked.len(), 1);
    assert!(koko.dock.checked.contains("a.rs"));
    assert_eq!(koko.dock.preview_target, None);
    assert!(koko.dock.editor_tabs.is_empty());
    dock(&mut koko, "dockM7ToggleChecked", &[Value::str("b.rs")]);
    assert!(koko.dock.checked.contains("b.rs"));
    dock(&mut koko, "dockM7PreviewOpen", &[Value::str("http://x")]);
    assert_eq!(koko.dock.preview_target.as_deref(), Some("http://x"));
}

#[test]
fn dock_comment_open_empty_path_keeps_draft() {
    let mut koko = Koko {
        comment_path: "a.rs".to_string(),
        comment_line: 12,
        comment_side: "LEFT".to_string(),
        comment_draft: "half-written".to_string(),
        ..Koko::default()
    };
    for (source, args) in [
        ("dockM7CommentOpen", vec![]),
        ("dockM7CommentOpen", vec![Value::str("")]),
        (
            "dockM7CommentOpenLine",
            vec![Value::str(""), Value::Number(3.0), Value::str("RIGHT")],
        ),
    ] {
        dock(&mut koko, source, &args);
        assert_eq!(koko.comment_path, "a.rs", "{source}");
        assert_eq!(koko.comment_line, 12, "{source}");
        assert_eq!(koko.comment_side, "LEFT", "{source}");
        assert_eq!(koko.comment_draft, "half-written", "{source}");
    }
    dock(&mut koko, "dockM7CommentOpen", &[Value::str("b.rs")]);
    assert_eq!(koko.comment_path, "b.rs");
    assert_eq!(koko.comment_draft, "");
}

#[test]
fn dock_history_filter_bogus_switch_keeps_failures_only() {
    let mut koko = Koko::default();
    koko.dock_switch();
    koko.dock.history_failures_only = true;
    for args in [
        vec![Value::str("build")],
        vec![Value::str("build"), Value::Number(f64::NAN)],
        vec![Value::str("build"), Value::str("off")],
    ] {
        dock(&mut koko, "dockM7HistoryFilter", &args);
        assert!(koko.dock.history_failures_only, "{args:?}");
        assert_eq!(koko.dock.history_query, "build");
    }
    dock(
        &mut koko,
        "dockM7HistoryFilter",
        &[Value::str("test"), Value::Bool(false)],
    );
    assert!(!koko.dock.history_failures_only);
    assert_eq!(koko.dock.history_query, "test");
}

#[test]
fn dock_merge_method_bogus_value_keeps_method() {
    let mut koko = Koko::default();
    koko.dock_switch();
    koko.dock.merge_method = "rebase".to_string();
    for args in [
        vec![],
        vec![Value::str("")],
        vec![Value::str("fast-forward")],
    ] {
        dock(&mut koko, "dockM7MergeMethod", &args);
        assert_eq!(koko.dock.merge_method, "rebase", "{args:?}");
    }
    dock(&mut koko, "dockM7MergeMethod", &[Value::str("squash")]);
    assert_eq!(koko.dock.merge_method, "squash");
}
