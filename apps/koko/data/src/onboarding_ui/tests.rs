use super::*;

#[test]
fn candidate_mapping_honors_scan_facts() {
    let project = json!({
        "root": "/work/alpha",
        "name": "alpha",
        "session_count": 12,
        "imported_count": 3,
        "recent_count": 5,
        "last_activity": "2026-12-01T00:00:00Z",
        "suggested": true,
        "folder_missing": false,
        "providers": [{ "provider": "codex", "sessions": 12, "imported": 3 }],
    });
    let (candidate, extra) = candidate_from_scan(&project);
    assert!(candidate.checked);
    assert!(!candidate.hidden);
    assert_eq!(candidate.chats_to_import(ImportMode::Latest50), 9);
    assert_eq!(extra.providers, vec!["codex".to_string()]);

    let missing = json!({
        "root": "/gone",
        "name": "gone",
        "session_count": 4,
        "imported_count": 0,
        "suggested": true,
        "folder_missing": true,
        "providers": [],
    });
    let (candidate, _) = candidate_from_scan(&missing);
    assert!(candidate.hidden);
    assert!(!candidate.checked);
}

#[test]
fn import_row_states_map() {
    let running = json!({ "state": "running", "done": 3, "total": 9 });
    assert_eq!(
        import_row_state(&running, ZeroImportOutcome::Imported),
        ImportRowState::Importing { done: 3, total: 9 }
    );
    let done = json!({ "state": "done", "imported": 0, "already_imported": 0, "skipped_count": 0 });
    assert_eq!(
        import_row_state(&done, ZeroImportOutcome::Added),
        ImportRowState::Added
    );
    let failed = json!({ "state": "failed" });
    assert_eq!(
        import_row_state(&failed, ZeroImportOutcome::Imported),
        ImportRowState::Failed
    );
}

#[test]
fn welcome_selection() {
    let base = WelcomeInputs {
        lists: ListsState::Loading,
        project_count: 0,
        thread_count: 0,
        thread: ThreadPresence::Closed,
        onboarding: WelcomeOnboarding::Pending,
    };
    assert_eq!(welcome_state(base), "connecting");
    assert_eq!(
        welcome_state(WelcomeInputs {
            lists: ListsState::Failed,
            ..base
        }),
        "unavailable"
    );
    let loaded = WelcomeInputs {
        lists: ListsState::Loaded,
        ..base
    };
    assert_eq!(welcome_state(loaded), "empty");
    assert_eq!(
        welcome_state(WelcomeInputs {
            onboarding: WelcomeOnboarding::DoneOrOpen,
            ..loaded
        }),
        "none"
    );
    assert_eq!(
        welcome_state(WelcomeInputs {
            project_count: 1,
            ..loaded
        }),
        "none"
    );
}

#[test]
fn tile_popover_ready_default() {
    let tile = AgentTile {
        kind: "claude-code".to_string(),
        label: "Claude Code".to_string(),
        state: AgentTileState::Ready,
    };
    let (lead, body, actions) = tile_popover(&tile, AgentDefault::Default);
    assert_eq!(lead, "Claude Code is ready");
    assert!(body.contains("New chats start"));
    assert!(actions.is_empty());
    let (_, _, actions) = tile_popover(&tile, AgentDefault::Other);
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].test_id, "agent-make-default");
}

#[test]
fn install_commands() {
    assert_eq!(
        install_command("codex", InstallMode::Install).as_deref(),
        Some("npm install -g @openai/codex")
    );
    assert_eq!(
        install_command("codex", InstallMode::Update).as_deref(),
        Some("npm install -g @openai/codex@latest")
    );
    assert!(install_command("cursor", InstallMode::Install).is_none());
    assert_eq!(sign_in_command("claude-code"), Some("claude auth login"));
}

fn picker_scan() -> ProjectsScanReposResult {
    serde_json::from_value(json!({
        "path": "/home/u/group", "name": "group", "is_git": false,
        "candidates": [
            {"path": "web", "name": "web", "branch": "main"},
            {"path": "api", "name": "api"},
            {"path": "api/vendor", "name": "vendor",
             "submodule_of": "api"}
        ],
        "rejected": [{"path": "docs", "reason": "not a repo"}]
    }))
    .unwrap()
}

#[test]
fn picker_scan_rows_mark_selection_and_unpickable() {
    let rows = picker_scan_rows(&picker_scan(), &["api".to_string()], "anime");
    assert_eq!(rows.len(), 4);
    assert!(rows[0].pickable && !rows[0].selected);
    assert!(rows[0].detail.contains("main"));
    assert!(rows[1].pickable && rows[1].selected);
    assert!(!rows[2].pickable && rows[2].badge.contains("submodule"));
    assert!(!rows[3].pickable && rows[3].badge == "rejected");
}

#[test]
fn picker_group_creation_gates() {
    let scan = picker_scan();
    let two = vec!["api".to_string(), "web".to_string()];
    assert!(picker_can_create_group(&scan, &two, &[]));
    // Fewer than 2, and submodules never count.
    assert!(!picker_can_create_group(&scan, &two[..1], &[]));
    assert!(!picker_can_create_group(
        &scan,
        &["api".to_string(), "api/vendor".to_string()],
        &[]
    ));
    // Locally known project path blocks (no conversion wire
    // call), trailing slash or not.
    assert!(!picker_can_create_group(
        &scan,
        &two,
        &["/home/u/group/".to_string()]
    ));
    let note = picker_scan_note(&scan, &two[..1], &[]);
    assert!(note.contains("1 selected") && note.contains("at least 2"));
    let note = picker_scan_note(&scan, &two, &["/home/u/group".to_string()]);
    assert!(note.contains("already a project"));
}

#[test]
fn import_lines_are_verbatim() {
    assert_eq!(
        import_line(ImportRowState::Imported { count: 4 }),
        "4 imported"
    );
    assert_eq!(
        import_line(ImportRowState::AlreadyImported { count: 2 }),
        "2 already imported"
    );
    assert_eq!(
        import_line(ImportRowState::Failed),
        "Couldn\u{2019}t import"
    );
}

fn tile(kind: &str, state: AgentTileState) -> AgentTile {
    AgentTile {
        kind: kind.to_string(),
        label: "Agent".to_string(),
        state,
    }
}

#[test]
fn tile_state_words_cover_every_state() {
    let words = [
        (AgentTileState::Checking, "checking"),
        (AgentTileState::Ready, "ready"),
        (AgentTileState::SignIn, "sign-in"),
        (AgentTileState::CheckSignIn, "check-sign-in"),
        (AgentTileState::NoModels, "no-models"),
        (AgentTileState::NotInstalled, "not-installed"),
        (AgentTileState::WaitingForBrowser, "waiting-for-browser"),
        (AgentTileState::Installing, "installing"),
        (AgentTileState::NeedsUpdate, "needs-update"),
        (AgentTileState::Disabled, "disabled"),
    ];
    for (state, word) in words {
        assert_eq!(tile_state_word(state), word, "{state:?}");
    }
}

#[test]
fn tile_popover_signin_and_check_states() {
    let (lead, _, actions) =
        tile_popover(&tile("codex", AgentTileState::SignIn), AgentDefault::Other);
    assert_eq!(lead, "Sign in to Agent");
    let ids: Vec<&str> = actions.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["signin-browser", "signin-terminal"]);
    assert!(actions.iter().all(|a| a.enabled));
    // Installed-but-unverified states offer sign-in, works, recheck.
    for state in [AgentTileState::CheckSignIn, AgentTileState::NoModels] {
        let (lead, _, actions) = tile_popover(&tile("codex", state), AgentDefault::Other);
        assert_eq!(lead, "Agent is installed", "{state:?}");
        let ids: Vec<&str> = actions.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["signin-browser", "works", "recheck"], "{state:?}");
    }
}

#[test]
fn tile_popover_not_installed_variants() {
    // Cursor installs its SDK in one step; no terminal wording.
    let (_, body, actions) = tile_popover(
        &tile("cursor", AgentTileState::NotInstalled),
        AgentDefault::Other,
    );
    assert!(body.contains("SDK"), "{body}");
    assert_eq!(actions[0].label, "Install");
    // Provider-config harnesses mention setting up a provider.
    for kind in ["omp", "opencode", "pi"] {
        let (_, body, actions) = tile_popover(
            &tile(kind, AgentTileState::NotInstalled),
            AgentDefault::Other,
        );
        assert!(body.contains("set up a provider"), "{kind}: {body}");
        assert_eq!(actions[0].label, "Install in terminal");
    }
    // The rest install then sign in.
    let (lead, body, _) = tile_popover(
        &tile("codex", AgentTileState::NotInstalled),
        AgentDefault::Other,
    );
    assert_eq!(lead, "Agent isn\u{2019}t installed");
    assert!(body.contains("then sign in"), "{body}");
}

#[test]
fn tile_popover_transient_and_update_states() {
    let (lead, _, actions) = tile_popover(
        &tile("codex", AgentTileState::NeedsUpdate),
        AgentDefault::Other,
    );
    assert_eq!(lead, "Agent needs an update");
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].id, "update");
    // In-flight and disabled states offer no actions to double-fire.
    for (state, lead) in [
        (AgentTileState::WaitingForBrowser, "Signing in to Agent"),
        (AgentTileState::Installing, "Installing Agent"),
        (AgentTileState::Disabled, "Agent is disabled"),
        (AgentTileState::Checking, "Looking for Agent"),
    ] {
        let (got, _, actions) = tile_popover(&tile("codex", state), AgentDefault::Default);
        assert_eq!(got, lead, "{state:?}");
        assert!(actions.is_empty(), "{state:?}");
    }
}

#[test]
fn captions_and_remaining_import_lines() {
    assert!(window_caption(WindowChoice::Solid).contains("opaque"));
    assert!(window_caption(WindowChoice::TranslucentSidebar).contains("sidebar"));
    assert!(window_caption(WindowChoice::FullTranslucency).contains("whole window"));
    assert!(import_caption(ImportMode::Latest50).contains("50 most recent"));
    assert!(import_caption(ImportMode::AllChats).contains("every chat"));
    assert!(import_caption(ImportMode::DontImport).contains("without their chats"));
    assert_eq!(import_line(ImportRowState::Waiting), "Waiting");
    assert_eq!(
        import_line(ImportRowState::Importing { done: 3, total: 9 }),
        "Importing 3 of 9"
    );
    assert_eq!(
        import_line(ImportRowState::Skipped { count: 2 }),
        "2 skipped"
    );
    assert_eq!(import_line(ImportRowState::Added), "Added");
}

#[test]
fn json_accessors_and_unknown_install_kinds() {
    let value = json!({"name": "alpha", "count": 7, "ratio": 1.5, "flag": true});
    assert_eq!(json_str(&value, "name"), "alpha");
    assert_eq!(json_str(&value, "count"), "");
    assert_eq!(json_str(&value, "missing"), "");
    assert_eq!(json_u64(&value, "count"), 7);
    // Floats, bools, and missing keys read as zero, never a cast.
    assert_eq!(json_u64(&value, "ratio"), 0);
    assert_eq!(json_u64(&value, "flag"), 0);
    assert_eq!(json_u64(&value, "missing"), 0);
    assert_eq!(json_u64(&json!({"n": -3}), "n"), 0);
    // Every installable kind names a package; others refuse.
    for kind in ["claude-code", "codex", "opencode", "pi", "omp"] {
        assert!(install_package(kind).is_some(), "{kind}");
    }
    assert!(install_package("cursor").is_none());
    assert!(install_package("").is_none());
    assert!(install_command("unknown", InstallMode::Update).is_none());
    assert_eq!(sign_in_command("codex"), Some("codex login"));
    assert!(sign_in_command("pi").is_none());
}
