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
