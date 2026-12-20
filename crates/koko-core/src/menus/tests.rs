use super::*;

fn labels(menu: &MenuModel) -> Vec<&str> {
    menu.items
        .iter()
        .filter(|i| !i.separator)
        .map(|i| i.label.as_str())
        .collect()
}

fn item<'a>(menu: &'a MenuModel, id: &str) -> &'a MenuItem {
    menu.items.iter().find(|i| i.id == id).unwrap()
}

#[test]
fn thread_menu_gates() {
    let input = ThreadMenuInput {
        thread_id: "t1".to_string(),
        in_older: true,
        keep_out_of_older: true,
        fork_targets: 2,
        can_open_right: true,
        worktree_branch: Some("koko/t1".to_string()),
        ..Default::default()
    };
    let menu = thread_menu(&input);
    assert_eq!(
        labels(&menu),
        vec![
            "Rename thread",
            "Pin",
            "Mark unread",
            "Move out of Older",
            "Never move to Older",
            "Hand off to another agent",
            "Fork to another machine…",
            "Continue on another machine…",
            "Open to right",
            "Open below",
            "Remove worktree…",
            "Branch",
            "Archive",
        ]
    );
    assert_eq!(item(&menu, "keep-out-of-older").checked, Some(true));
    assert!(item(&menu, "worktree-branch").disabled);
    assert_eq!(item(&menu, "worktree-branch").detail, "koko/t1");
    assert!(item(&menu, "below").disabled);
    assert!(
        !labels(&menu)
            .iter()
            .any(|l| l.contains("Delete") || l.contains("Copy"))
    );

    // Single machine: no fork/move. Coordinator: no Older toggle.
    // Moved thread: fork stays, move goes.
    let input = ThreadMenuInput {
        coordinator: true,
        moved: true,
        fork_targets: 1,
        ..Default::default()
    };
    let menu = thread_menu(&input);
    assert!(!labels(&menu).contains(&"Never move to Older"));
    assert!(labels(&menu).contains(&"Fork to another machine…"));
    assert!(!labels(&menu).contains(&"Continue on another machine…"));

    let menu = thread_menu(&ThreadMenuInput::default());
    assert!(!labels(&menu).contains(&"Fork to another machine…"));
    assert!(!labels(&menu).contains(&"Move out of Older"));
}

#[test]
fn titlebar_menu_split_subagent_coordinator() {
    let input = TitlebarMenuInput {
        in_split: true,
        can_split_right: true,
        is_subagent: true,
        can_stop_subagent: true,
        ..Default::default()
    };
    let menu = titlebar_menu(&input);
    assert!(labels(&menu).contains(&"Expand pane"));
    assert!(labels(&menu).contains(&"Stop subagent"));
    assert!(!labels(&menu).contains(&"Archive"));
    assert_eq!(
        item(&menu, "stop").action,
        MenuAction::StopChild {
            route: StopRoute::TasksStop
        }
    );

    let input = TitlebarMenuInput {
        coordinator: true,
        context_busy: true,
        context_used_tokens: Some(42_000),
        ..Default::default()
    };
    let menu = titlebar_menu(&input);
    assert!(item(&menu, "refresh-context").disabled);
    assert_eq!(item(&menu, "refresh-context").detail, "42000 tokens used");
}

#[test]
fn project_child_bell() {
    let input = ProjectMenuInput {
        project_id: "p1".to_string(),
        is_group: true,
        can_move_down: true,
        spaces_supported: true,
        spaces: vec![
            SpaceChoice {
                id: "s1".to_string(),
                name: "Work".to_string(),
                current: true,
            },
            SpaceChoice {
                id: "s2".to_string(),
                name: "Play".to_string(),
                current: false,
            },
        ],
        can_provision: true,
        ..Default::default()
    };
    let menu = project_menu(&input);
    assert!(labels(&menu).contains(&"Repositories…"));
    assert!(item(&menu, "move-up").disabled);
    let space = item(&menu, "space");
    assert_eq!(space.submenu.len(), 2);
    assert_eq!(space.submenu[0].label, "Play");
    assert_eq!(space.submenu[1].label, "New space…");
    assert!(!item(&menu, "remove").requires_confirmation);
    assert!(item(&menu, "remove").destructive);

    let child = child_menu(&ChildMenuInput {
        child_id: "c1".to_string(),
        parent_id: Some("t1".to_string()),
        delegated: true,
        working: true,
        can_stop: true,
    });
    assert_eq!(
        item(&child, "stop").action,
        MenuAction::StopChild {
            route: StopRoute::ThreadsInterrupt
        }
    );
    assert!(labels(&child).contains(&"Archive"));
    let child = child_menu(&ChildMenuInput {
        child_id: "c2".to_string(),
        ..Default::default()
    });
    assert!(!labels(&child).contains(&"Archive"));

    let bell = bell_menu(&BellMenuInput {
        attention_filter: false,
        attention_count: 0,
    });
    assert_eq!(bell.width, Some(224));
    assert_eq!(
        labels(&bell),
        vec!["Notifications", "Show notifications", "Dismiss all"]
    );
    assert!(item(&bell, "dismiss").disabled);
    let bell = bell_menu(&BellMenuInput {
        attention_filter: true,
        attention_count: 3,
    });
    assert_eq!(item(&bell, "toggle").label, "Show all threads");
    assert!(!item(&bell, "dismiss").disabled);
}

#[test]
fn machine_app_handoff() {
    let single = machine_row(&MachineMenuInput {
        local_name: "This Mac".to_string(),
        connected: true,
        ..Default::default()
    });
    assert!(matches!(single, MachineRowModel::SettingsShortcut { .. }));
    let multi = machine_row(&MachineMenuInput {
        machines: vec![
            MachineChoice {
                id: "m1".to_string(),
                name: "Mac".to_string(),
                local: true,
                status_detail: "Online".to_string(),
            },
            MachineChoice {
                id: "m2".to_string(),
                name: "Box".to_string(),
                local: false,
                status_detail: "Offline · sends when it returns".to_string(),
            },
        ],
        selected: Some("m2".to_string()),
        ..Default::default()
    });
    match multi {
        MachineRowModel::FilterMenu { label, warn, menu } => {
            assert_eq!(label, "Box");
            assert!(warn);
            assert_eq!(item(&menu, "m2").checked, Some(true));
            assert_eq!(item(&menu, "m1").label, "Mac (this computer)");
        }
        other @ MachineRowModel::SettingsShortcut { .. } => {
            panic!("expected filter menu, got {other:?}")
        }
    }

    let app = app_menu(&AppMenuInput {
        agents_ready: Some(4),
        version: "0.1.8".to_string(),
        ..Default::default()
    });
    assert!(labels(&app).contains(&"Zoom in"));
    assert_eq!(item(&app, "reload-agents").detail, "4 ready");
    let app = app_menu(&AppMenuInput {
        is_mac: true,
        ..Default::default()
    });
    assert!(!labels(&app).contains(&"Zoom in"));

    let providers = vec![
        HandoffProvider {
            kind: "claude-code".to_string(),
            available: true,
            default_model: Some("Sonnet".to_string()),
        },
        HandoffProvider {
            kind: "codex".to_string(),
            available: true,
            default_model: Some("GPT".to_string()),
        },
        HandoffProvider {
            kind: "cursor".to_string(),
            available: false,
            default_model: None,
        },
    ];
    let handoff = handoff_model(&providers, "claude-code");
    assert_eq!(handoff.items.len(), 1);
    assert_eq!(handoff.items[0].label, "Codex");
    assert_eq!(handoff.items[0].detail, "GPT");
    let menu = handoff_menu(&providers, "claude-code");
    assert_eq!(menu.items[0].label, "Hand off to Codex");
}

#[test]
fn handoff_empty_and_unknown_current() {
    // No providers at all: empty rows, empty-state copy present.
    let model = handoff_model(&[], "codex");
    assert_eq!(model.items.len(), 0);
    assert_ne!(model.empty_text, "");
    assert_eq!(handoff_menu(&[], "codex").items.len(), 0);

    // Only the current provider, or only unavailable ones: still empty.
    let providers = vec![
        HandoffProvider {
            kind: "codex".to_string(),
            available: true,
            default_model: None,
        },
        HandoffProvider {
            kind: "cursor".to_string(),
            available: false,
            default_model: None,
        },
    ];
    assert_eq!(handoff_model(&providers, "codex").items.len(), 0);

    // Current kind not in the list: every available provider is a
    // target; unknown kinds label verbatim, missing model = no detail.
    let providers = vec![HandoffProvider {
        kind: "new-harness".to_string(),
        available: true,
        default_model: None,
    }];
    let model = handoff_model(&providers, "codex");
    assert_eq!(model.items.len(), 1);
    assert_eq!(model.items[0].label, "new-harness");
    assert_eq!(model.items[0].detail, "");
    assert_eq!(
        model.items[0].action,
        MenuAction::OpenHandoff {
            target: Some("new-harness".to_string())
        }
    );
}

#[test]
fn machine_row_edges() {
    // Zero machines still reads as the single-machine shortcut.
    let row = machine_row(&MachineMenuInput {
        local_name: "This Mac".to_string(),
        connected: false,
        ..Default::default()
    });
    match row {
        MachineRowModel::SettingsShortcut {
            label, connected, ..
        } => {
            assert_eq!(label, "This Mac");
            assert!(!connected);
        }
        other @ MachineRowModel::FilterMenu { .. } => {
            panic!("expected shortcut, got {other:?}")
        }
    }

    let machines = vec![
        MachineChoice {
            id: "m1".to_string(),
            name: "Mac".to_string(),
            local: true,
            status_detail: "Online".to_string(),
        },
        MachineChoice {
            id: "m2".to_string(),
            name: "Box".to_string(),
            local: false,
            status_detail: "Online".to_string(),
        },
    ];
    // All online: no warn; no selection checks "All machines".
    let row = machine_row(&MachineMenuInput {
        machines: machines.clone(),
        ..Default::default()
    });
    match row {
        MachineRowModel::FilterMenu { label, warn, menu } => {
            assert_eq!(label, "All machines");
            assert!(!warn);
            assert_eq!(item(&menu, "all").checked, Some(true));
            assert_eq!(item(&menu, "m1").checked, Some(false));
        }
        other @ MachineRowModel::SettingsShortcut { .. } => {
            panic!("expected filter menu, got {other:?}")
        }
    }

    // A stale selected id (machine forgotten) falls back to the
    // "All machines" label and checks nothing.
    let row = machine_row(&MachineMenuInput {
        machines: machines.clone(),
        selected: Some("gone".to_string()),
        ..Default::default()
    });
    match row {
        MachineRowModel::FilterMenu { label, menu, .. } => {
            assert_eq!(label, "All machines");
            assert_eq!(item(&menu, "all").checked, Some(false));
            assert_eq!(item(&menu, "m1").checked, Some(false));
            assert_eq!(item(&menu, "m2").checked, Some(false));
        }
        other @ MachineRowModel::SettingsShortcut { .. } => {
            panic!("expected filter menu, got {other:?}")
        }
    }

    // Link-down status warns even without the word "Offline".
    let mut machines = machines;
    machines[1].status_detail = "link down · retrying".to_string();
    let row = machine_row(&MachineMenuInput {
        machines,
        ..Default::default()
    });
    assert!(matches!(
        row,
        MachineRowModel::FilterMenu { warn: true, .. }
    ));
}

#[test]
fn app_menu_agent_detail_states() {
    // Checking wins over a stale ready count.
    let app = app_menu(&AppMenuInput {
        agents_checking: true,
        agents_ready: Some(4),
        ..Default::default()
    });
    assert_eq!(item(&app, "reload-agents").detail, "Checking…");
    // Zero ready is a real count, not unknown.
    let app = app_menu(&AppMenuInput {
        agents_ready: Some(0),
        ..Default::default()
    });
    assert_eq!(item(&app, "reload-agents").detail, "0 ready");
    // Unknown: no detail; empty version: no About detail.
    let app = app_menu(&AppMenuInput::default());
    assert_eq!(item(&app, "reload-agents").detail, "");
    assert_eq!(item(&app, "about").detail, "");
}

#[test]
fn thread_menu_pinned_unread_and_separator_invariants() {
    // Pinned threads are already out of Older's reach: no
    // move-out row even when in_older is stale-set.
    let menu = thread_menu(&ThreadMenuInput {
        thread_id: "t9".to_string(),
        pinned: true,
        unread: true,
        in_older: true,
        ..Default::default()
    });
    assert!(!labels(&menu).contains(&"Move out of Older"));
    assert_eq!(item(&menu, "pin").label, "Unpin");
    assert_eq!(item(&menu, "pin").icon, "pin-filled");
    // Already unread: marking again is disabled, not hidden.
    assert!(item(&menu, "mark-unread").disabled);
    // Separators are inert and never the first or last row.
    assert!(!menu.items.first().expect("rows").separator);
    assert!(!menu.items.last().expect("rows").separator);
    for row in menu.items.iter().filter(|i| i.separator) {
        assert!(row.disabled);
        assert_eq!(row.action, MenuAction::None);
        assert_eq!(row.label, "");
    }
    // Archive is the destructive tail; rename carries the id.
    let archive = menu.items.last().expect("rows");
    assert_eq!(archive.id, "archive");
    assert!(archive.destructive);
    assert_eq!(item(&menu, "rename").test_id, "thread-menu-rename-t9");
}

#[test]
fn titlebar_menu_refreshing_and_subagent_gates() {
    // Refreshing copy wins over the token count, and either
    // busy flag disables the row.
    let menu = titlebar_menu(&TitlebarMenuInput {
        coordinator: true,
        refreshing_context: true,
        context_used_tokens: Some(9_999),
        ..Default::default()
    });
    let refresh = item(&menu, "refresh-context");
    assert!(refresh.disabled);
    assert_eq!(refresh.detail, "Refreshing context…");

    // Idle coordinator with no token count: enabled, no detail.
    let menu = titlebar_menu(&TitlebarMenuInput {
        coordinator: true,
        ..Default::default()
    });
    let refresh = item(&menu, "refresh-context");
    assert!(!refresh.disabled);
    assert_eq!(refresh.detail, "");

    // Subagent that cannot stop: parent row stays, stop goes,
    // and rename/pin/archive stay suppressed.
    let menu = titlebar_menu(&TitlebarMenuInput {
        is_subagent: true,
        can_stop_subagent: false,
        pinned: true,
        ..Default::default()
    });
    assert!(labels(&menu).contains(&"Open parent thread"));
    assert!(!labels(&menu).contains(&"Stop subagent"));
    assert!(!labels(&menu).contains(&"Rename thread"));
    assert!(!labels(&menu).contains(&"Unpin"));
}

#[test]
fn project_menu_space_submenu_edges() {
    // Spaces unsupported: no submenu row at all.
    let menu = project_menu(&ProjectMenuInput {
        project_id: "p1".to_string(),
        spaces: vec![SpaceChoice {
            id: "s1".to_string(),
            name: "Work".to_string(),
            current: false,
        }],
        ..Default::default()
    });
    assert!(!labels(&menu).contains(&"Move to space"));
    assert!(!labels(&menu).contains(&"Repositories…"));
    assert!(!labels(&menu).contains(&"Add to another machine…"));

    // Every space is current (or none exist): the submenu is
    // just "New space…", never empty.
    for spaces in [
        vec![SpaceChoice {
            id: "s1".to_string(),
            name: "Work".to_string(),
            current: true,
        }],
        Vec::new(),
    ] {
        let menu = project_menu(&ProjectMenuInput {
            project_id: "p1".to_string(),
            spaces_supported: true,
            spaces,
            ..Default::default()
        });
        let space = item(&menu, "space");
        assert_eq!(space.submenu.len(), 1);
        assert_eq!(
            space.submenu[0].action,
            MenuAction::MoveToSpace { space_id: None }
        );
    }
}

#[test]
fn child_and_bell_menu_gates() {
    // Stop needs both working and can_stop; either alone hides it.
    for (working, can_stop) in [(true, false), (false, true), (false, false)] {
        let menu = child_menu(&ChildMenuInput {
            child_id: "c1".to_string(),
            working,
            can_stop,
            ..Default::default()
        });
        assert!(!labels(&menu).contains(&"Stop"), "{working} {can_stop}");
        assert!(!labels(&menu).contains(&"Open parent"));
    }
    // A subagent mirror stops via tasks, a delegated child via
    // interrupt, and only delegated children archive.
    let mirror = child_menu(&ChildMenuInput {
        child_id: "c1".to_string(),
        working: true,
        can_stop: true,
        ..Default::default()
    });
    assert_eq!(
        item(&mirror, "stop").action,
        MenuAction::StopChild {
            route: StopRoute::TasksStop
        }
    );
    assert_eq!(StopRoute::TasksStop.method(), "tasks.stop");
    assert_eq!(StopRoute::ThreadsInterrupt.method(), "threads.interrupt");

    // The bell header is an inert label; dismiss enables at 1.
    let bell = bell_menu(&BellMenuInput {
        attention_filter: false,
        attention_count: 1,
    });
    let header = &bell.items[0];
    assert_eq!(header.label, "Notifications");
    assert!(header.disabled);
    assert_eq!(header.action, MenuAction::None);
    assert!(!item(&bell, "dismiss").disabled);
}

#[test]
fn machine_warn_and_handoff_duplicate_edges() {
    let machine = |id: &str, detail: &str| MachineChoice {
        id: id.to_string(),
        name: id.to_string(),
        local: false,
        status_detail: detail.to_string(),
    };
    let warn = |detail: &str| {
        matches!(
            machine_row(&MachineMenuInput {
                machines: vec![machine("m1", "Online"), machine("m2", detail)],
                ..Default::default()
            }),
            MachineRowModel::FilterMenu { warn: true, .. }
        )
    };
    // Status copy is not case-normalized on the wire.
    assert!(warn("OFFLINE"));
    assert!(warn("Link down \u{b7} retrying"));
    assert!(warn("link-down"));
    // A word merely containing "link" is not a dropped link.
    assert!(!warn("Online \u{b7} unlinked profile"));
    assert!(!warn("Online"));

    // Duplicate provider rows mint one handoff item per kind,
    // first row wins, in both handoff surfaces.
    let provider = |kind: &str, model: &str| HandoffProvider {
        kind: kind.to_string(),
        available: true,
        default_model: Some(model.to_string()),
    };
    let providers = [
        provider("codex", "first"),
        provider("codex", "second"),
        provider("pi", "only"),
    ];
    let model = handoff_model(&providers, "claude-code");
    assert_eq!(model.items.len(), 2);
    assert_eq!(model.items[0].detail, "first");
    let menu = handoff_menu(&providers, "claude-code");
    assert_eq!(menu.items.len(), 2);
    assert_eq!(menu.items[0].detail, "first");

    // A blank parent id opens nothing: no parent row.
    let menu = child_menu(&ChildMenuInput {
        child_id: "c1".to_string(),
        parent_id: Some("  ".to_string()),
        ..Default::default()
    });
    assert!(menu.items.iter().all(|i| i.id != "parent"));
}

#[test]
fn handoff_never_offers_current_blank_or_duplicate_kinds() {
    let provider = |kind: &str| HandoffProvider {
        kind: kind.to_string(),
        available: true,
        default_model: Some("  ".to_string()),
    };
    let providers = vec![
        provider(" codex "),
        provider(""),
        provider("pi"),
        provider(" Pi "),
        provider("cursor"),
    ];
    let model = handoff_model(&providers, "Codex");
    let targets: Vec<Option<String>> = model
        .items
        .iter()
        .map(|item| match &item.action {
            MenuAction::OpenHandoff { target } => target.clone(),
            _ => None,
        })
        .collect();
    assert_eq!(
        targets,
        vec![Some("pi".to_string()), Some("cursor".to_string())]
    );
    assert!(model.items.iter().all(|item| item.detail.is_empty()));
    assert_eq!(handoff_menu(&providers, " codex ").items.len(), 2);
}

#[test]
fn machine_and_child_menus_refuse_blank_identities() {
    let machine = |id: &str, name: &str| MachineChoice {
        id: id.to_string(),
        name: name.to_string(),
        local: false,
        status_detail: " Online ".to_string(),
    };
    // Blank/duplicate machines are one (or no) machine: a
    // single real machine stays a settings shortcut.
    let row = machine_row(&MachineMenuInput {
        machines: vec![
            machine(" m1 ", "Box"),
            machine("m1", "Copy"),
            machine(" ", "Blank"),
        ],
        local_name: "  ".to_string(),
        ..Default::default()
    });
    assert!(matches!(
        row,
        MachineRowModel::SettingsShortcut { ref label, .. } if label == "Box"
    ));
    // Two real machines: padded selection checks its row,
    // blank names fall back to the id.
    let row = machine_row(&MachineMenuInput {
        machines: vec![machine("m1", "Box"), machine(" m2 ", "  ")],
        selected: Some(" m2 ".to_string()),
        ..Default::default()
    });
    match row {
        MachineRowModel::FilterMenu { label, menu, .. } => {
            assert_eq!(label, "m2");
            let checked: Vec<&str> = menu
                .items
                .iter()
                .filter(|item| item.checked == Some(true))
                .map(|item| item.id.as_str())
                .collect();
            assert_eq!(checked, ["m2"]);
            assert!(
                menu.items
                    .iter()
                    .all(|item| item.detail == "Online" || item.detail.is_empty())
            );
        }
        other @ MachineRowModel::SettingsShortcut { .. } => {
            panic!("expected filter menu, got {other:?}")
        }
    }
    // A blank selection is all machines, checked as such.
    let row = machine_row(&MachineMenuInput {
        machines: vec![machine("m1", "Box"), machine("m2", "Desk")],
        selected: Some("  ".to_string()),
        ..Default::default()
    });
    assert!(matches!(
        row,
        MachineRowModel::FilterMenu { ref label, .. } if label == "All machines"
    ));
    // A blank child id disables its own rows; the parent
    // row still opens the parent.
    let menu = child_menu(&ChildMenuInput {
        child_id: "  ".to_string(),
        parent_id: Some("p1".to_string()),
        delegated: true,
        working: true,
        can_stop: true,
    });
    for id in ["open", "stop", "archive"] {
        assert!(item(&menu, id).disabled, "{id}");
    }
    assert!(!item(&menu, "parent").disabled);
}

#[test]
fn thread_and_project_menus_fold_padded_and_blank_identities() {
    // Padding is not part of the id in test ids, and a
    // padded branch shows trimmed.
    let menu = thread_menu(&ThreadMenuInput {
        thread_id: " t1 ".to_string(),
        worktree_branch: Some(" feat/x ".to_string()),
        ..Default::default()
    });
    assert_eq!(item(&menu, "rename").test_id, "thread-menu-rename-t1");
    assert_eq!(item(&menu, "worktree-branch").detail, "feat/x");
    assert!(!item(&menu, "rename").disabled);

    // A blank branch names no worktree: no remove/branch rows.
    let menu = thread_menu(&ThreadMenuInput {
        thread_id: "t1".to_string(),
        worktree_branch: Some("  ".to_string()),
        ..Default::default()
    });
    assert!(!labels(&menu).contains(&"Remove worktree…"));
    assert!(!labels(&menu).contains(&"Branch"));

    // A blank thread/project id disables every row rather
    // than acting on nothing (matching the child menu).
    let menu = thread_menu(&ThreadMenuInput {
        thread_id: "  ".to_string(),
        fork_targets: 1,
        worktree_branch: Some("feat/x".to_string()),
        ..Default::default()
    });
    assert!(menu.items.iter().all(|i| i.disabled));
    let menu = project_menu(&ProjectMenuInput {
        project_id: " ".to_string(),
        spaces_supported: true,
        spaces: vec![SpaceChoice {
            id: "s1".to_string(),
            name: "Work".to_string(),
            current: false,
        }],
        ..Default::default()
    });
    assert!(menu.items.iter().all(|i| i.disabled));
    assert!(item(&menu, "space").submenu.iter().all(|i| i.disabled));

    // Spaces fold on trimmed identity: a padded duplicate
    // lists once, a stale non-current copy of the current
    // space is not offered, blank ids drop, and a blank
    // name falls back to the id.
    let menu = project_menu(&ProjectMenuInput {
        project_id: " p1 ".to_string(),
        spaces_supported: true,
        spaces: vec![
            SpaceChoice {
                id: " s1 ".to_string(),
                name: " Work ".to_string(),
                current: false,
            },
            SpaceChoice {
                id: "s1".to_string(),
                name: "Work again".to_string(),
                current: false,
            },
            SpaceChoice {
                id: "s2".to_string(),
                name: "Home".to_string(),
                current: false,
            },
            SpaceChoice {
                id: " s2 ".to_string(),
                name: "Home".to_string(),
                current: true,
            },
            SpaceChoice {
                id: "  ".to_string(),
                name: "Nowhere".to_string(),
                current: false,
            },
            SpaceChoice {
                id: "s3".to_string(),
                name: "  ".to_string(),
                current: false,
            },
        ],
        ..Default::default()
    });
    assert_eq!(
        item(&menu, "new-thread").test_id,
        "project-menu-new-thread-p1"
    );
    let submenu = &item(&menu, "space").submenu;
    let offered: Vec<(&str, &MenuAction)> = submenu
        .iter()
        .map(|i| (i.label.as_str(), &i.action))
        .collect();
    assert_eq!(
        offered,
        [
            (
                "Work",
                &MenuAction::MoveToSpace {
                    space_id: Some("s1".to_string())
                }
            ),
            (
                "s3",
                &MenuAction::MoveToSpace {
                    space_id: Some("s3".to_string())
                }
            ),
            ("New space…", &MenuAction::MoveToSpace { space_id: None }),
        ]
    );
}
