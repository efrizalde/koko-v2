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
