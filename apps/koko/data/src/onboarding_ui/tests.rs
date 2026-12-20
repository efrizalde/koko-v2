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

fn cand(id: &str, sessions: u32) -> ProjectCandidate {
    ProjectCandidate {
        id: id.to_string(),
        name: id.rsplit('/').next().unwrap_or(id).to_string(),
        path: id.to_string(),
        session_count: sessions,
        imported_count: 0,
        suggested: false,
        checked: false,
        hidden: false,
        import_state: ImportRowState::Waiting,
    }
}

#[test]
fn state_view_names_each_scene_and_terminal() {
    let mut koko = Koko::default();
    // No flow yet: hero defaults, not visible.
    let view = koko.onboarding_state_view();
    assert!(!view.visible);
    assert_eq!(view.scene, "hero");
    assert_eq!(view.progress_index, -1.0);
    assert_eq!(view.scan_state, "idle");
    assert!(view.skipped_line.is_empty());
    assert!(view.hidden_note.is_empty());
    assert!(!view.terminal_open);

    koko.onboarding.flow = Some(OnboardingFlow::open(OnboardingScene::Projects));
    koko.onboarding.projects.scan = ScanState::Done;
    koko.onboarding.projects.candidates = vec![cand("/work/a", 1)];
    koko.onboarding.chips = vec![HarnessChipView {
        kind: "codex".to_string(),
        label: "Codex".to_string(),
        state: "done".to_string(),
        sessions: 1,
        error: String::new(),
    }];
    koko.onboarding.terminal = Some(TerminalSheet {
        kind: "codex".to_string(),
        mode: "signin".to_string(),
        command: "codex login".to_string(),
        title: "Sign in to Codex".to_string(),
    });
    let view = koko.onboarding_state_view();
    assert!(view.visible);
    assert_eq!(view.scene, "projects");
    assert!(view.subline.contains("Found 1 chat across 1 agent"));
    assert_eq!(view.scan_state, "done");
    assert!(view.terminal_open);
    assert_eq!(view.terminal_command, "codex login");
    assert_eq!(view.terminal_footer, "Close and check");

    for (scene, word) in [
        (OnboardingScene::Agents, "agents"),
        (OnboardingScene::Prefs, "prefs"),
    ] {
        koko.onboarding.flow = Some(OnboardingFlow::open(scene));
        assert_eq!(koko.onboarding_state_view().scene, word);
    }
    // A finished flow is no longer visible.
    koko.onboarding.flow = Some(OnboardingFlow::open(OnboardingScene::Hero));
    if let Some(flow) = koko.onboarding.flow.as_mut() {
        flow.finish(OnboardingFinish::Later);
    }
    assert!(!koko.onboarding_state_view().visible);
    assert!(!koko.onboarding.visible());
}

#[test]
fn state_view_pluralizes_skipped_and_hidden_counts() {
    let mut koko = Koko::default();
    let mut hidden = cand("/gone", 2);
    hidden.hidden = true;
    koko.onboarding.projects.candidates = vec![hidden];
    koko.onboarding.skipped = vec![SkippedGroupView {
        provider: "codex".to_string(),
        label: "Codex".to_string(),
        chats: vec![SkippedChatView::default()],
    }];
    let view = koko.onboarding_state_view();
    assert_eq!(view.skipped_line, "1 chat was skipped.");
    assert_eq!(
        view.hidden_note,
        "1 project whose folder no longer exists is hidden."
    );
    koko.onboarding.projects.candidates.push({
        let mut second = cand("/gone2", 1);
        second.hidden = true;
        second
    });
    koko.onboarding.skipped[0]
        .chats
        .push(SkippedChatView::default());
    let view = koko.onboarding_state_view();
    assert_eq!(view.skipped_line, "2 chats were skipped.");
    assert_eq!(
        view.hidden_note,
        "2 projects whose folders no longer exist are hidden."
    );
}

#[test]
fn projects_lede_and_empty_copy_follow_scan_state() {
    let mut koko = Koko {
        machine_name: "studio".to_string(),
        ..Koko::default()
    };
    assert!(koko.projects_lede().contains("Looking through"));
    assert_eq!(koko.projects_empty_copy(), (String::new(), String::new()));

    koko.onboarding.projects.scan = ScanState::Done;
    assert_eq!(
        koko.projects_lede(),
        "Found 0 chats across 0 agents. Pick the projects to bring in."
    );
    let (title, body) = koko.projects_empty_copy();
    assert_eq!(title, "No past chats found");
    assert!(body.contains("on studio yet"), "{body}");
    // A visible candidate clears the empty copy.
    koko.onboarding.projects.candidates = vec![cand("/work/a", 3)];
    assert_eq!(koko.projects_empty_copy().0, "");
    // Hidden-only candidates still read as empty.
    koko.onboarding.projects.candidates[0].hidden = true;
    assert_eq!(koko.projects_empty_copy().0, "No past chats found");

    koko.onboarding.projects.scan = ScanState::Failed(String::new());
    assert_eq!(koko.projects_lede(), "");
    assert_eq!(
        koko.projects_empty_copy().1,
        "Scan again, or choose a folder to work in."
    );
    koko.onboarding.projects.scan = ScanState::Failed("Disk unreadable.".to_string());
    assert_eq!(
        koko.projects_empty_copy().1,
        "Disk unreadable. Or choose a folder to work in."
    );
    assert_eq!(koko.onboarding_state_view().scan_state, "failed");
}

#[test]
fn projects_lede_saturates_corrupt_chat_counts() {
    // Core saturates its own totals for corrupt scan counts;
    // the lede must not overflow-panic on the same input.
    let mut koko = Koko::default();
    koko.onboarding.projects.scan = ScanState::Done;
    koko.onboarding.projects.candidates =
        vec![cand("/work/a", u32::MAX), cand("/work/b", u32::MAX)];
    assert!(koko.projects_lede().contains("chats across 0 agents"));
}

#[test]
fn projects_view_orders_suggested_first_and_labels_modes() {
    let mut koko = Koko::default();
    let mut plain = cand("/work/plain", 1);
    plain.checked = true;
    let mut suggested = cand("/work/suggested", 80);
    suggested.suggested = true;
    suggested.imported_count = 5;
    let mut hidden = cand("/work/hidden", 9);
    hidden.hidden = true;
    hidden.suggested = true;
    koko.onboarding.projects.candidates = vec![plain, suggested, hidden];
    koko.onboarding.candidate_extra.insert(
        "/work/suggested".to_string(),
        CandidateExtra {
            providers: vec!["codex".to_string(), "claude-code".to_string()],
            recent_count: 4,
            ..CandidateExtra::default()
        },
    );
    let rows = koko.onboarding_projects_view();
    // Hidden rows never render; suggested leads despite scan order.
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].id, "/work/suggested");
    assert_eq!(rows[0].providers, "Codex, Claude Code");
    assert_eq!(rows[0].recent_count, 4);
    // Latest50 caps 75 fresh chats at 50; 1 fresh chat is singular.
    assert_eq!(rows[0].chats_label, "50 chats");
    assert_eq!(rows[1].chats_label, "1 chat");
    koko.onboarding.projects.mode = ImportMode::AllChats;
    assert_eq!(koko.onboarding_projects_view()[0].chats_label, "75 chats");
    koko.onboarding.projects.mode = ImportMode::DontImport;
    assert_eq!(
        koko.onboarding_projects_view()[0].chats_label,
        "Projects only"
    );
}

#[test]
fn prefs_view_reads_the_active_material_variant() {
    let mut koko = Koko::default();
    koko.settings_page.prefs.dark_material.sidebar_opacity = 61;
    koko.settings_page.prefs.light_material.sidebar_opacity = 62;
    koko.settings_page.prefs.dark_material.surface_opacity = Some(70);
    koko.settings_page.prefs.dark_material.blur = Some(30);
    // System theme + dark system picks the dark material.
    koko.settings_page.system_dark = true;
    let view = koko.onboarding_prefs_view();
    assert_eq!(view.sidebar_opacity, 61.0);
    assert_eq!(view.surface_opacity, 70.0);
    assert!(!view.surface_is_default);
    assert_eq!(view.blur, 30.0);
    assert!(!view.blur_is_auto);
    assert!(view.summary.contains("Sidebar 61%"), "{}", view.summary);
    assert!(view.summary.contains("Elements 70%"), "{}", view.summary);
    assert!(view.summary.contains("Blur 30%"), "{}", view.summary);
    // Light system flips to the light material; clear its
    // surface/blur to exercise the Default/Auto spellings.
    koko.settings_page.system_dark = false;
    koko.settings_page.prefs.light_material.surface_opacity = None;
    koko.settings_page.prefs.light_material.blur = None;
    let view = koko.onboarding_prefs_view();
    assert_eq!(view.sidebar_opacity, 62.0);
    assert!(
        view.summary.contains("Elements Default"),
        "{}",
        view.summary
    );
    assert!(view.summary.contains("Blur Auto"), "{}", view.summary);
    assert_eq!(view.surface_opacity, 55.0);
    assert!(view.surface_is_default);
    assert!(view.blur_is_auto);
}

#[test]
fn welcome_view_states_and_spinner_timing() {
    let mut store = Store::default();
    store.set_clock_ms(1_700_000_000_000.0);
    let mut koko = Koko {
        machine_name: "studio".to_string(),
        ..Koko::default()
    };
    // No attempt has started yet (attempt stamp still the
    // zero default): the spinner waits for a real attempt,
    // it does not fire off the unix clock.
    let view = koko.welcome_view(&store);
    assert_eq!(view.state, "connecting");
    assert_eq!(view.title, "Connecting to studio");
    assert!(!view.show_spinner);
    // Inside the first 400 ms of an attempt: still no spinner.
    koko.attempt_started_ms = 1_700_000_000_000.0 - 399.0;
    assert!(!koko.welcome_view(&store).show_spinner);
    koko.attempt_started_ms = 1_700_000_000_000.0 - 400.0;
    assert!(koko.welcome_view(&store).show_spinner);
    // A failed load is unavailable, never connecting.
    koko.failure = Some("boom".to_string());
    let view = koko.welcome_view(&store);
    assert_eq!(view.state, "unavailable");
    assert!(!view.show_spinner && !view.show_add_project);
    // Loaded and empty offers add-project; a thread open hides it.
    koko.failure = None;
    koko.lists_loaded = true;
    let view = koko.welcome_view(&store);
    assert_eq!(view.state, "empty");
    assert!(view.show_add_project);
    koko.selected_id = Some("t1".to_string());
    assert_eq!(koko.welcome_view(&store).state, "none");
}

#[test]
fn add_project_view_gates_on_open_loading_and_scan() {
    let mut koko = Koko {
        machine_name: "studio".to_string(),
        ..Koko::default()
    };
    let view = koko.add_project_view();
    assert!(!view.open && !view.can_add);
    assert_eq!(view.title, "Add project");
    assert_eq!(view.description, "Choose a folder on studio.");
    assert_eq!(view.primary_label, "Add this folder");
    assert!(view.can_group);
    assert!(view.scan_rows.is_empty() && view.scan_note.is_empty());

    koko.onboarding.add_project.open = true;
    koko.onboarding.add_project.path = "/work".to_string();
    assert!(koko.add_project_view().can_add);
    koko.onboarding.add_project.loading = true;
    let view = koko.add_project_view();
    assert!(view.loading && !view.can_add);
    koko.onboarding.add_project.loading = false;

    // Group browse step scans instead of adding.
    koko.onboarding.add_project.group = true;
    let view = koko.add_project_view();
    assert_eq!(view.title, "Choose the group folder");
    assert_eq!(view.primary_label, "Scan this folder");
    // Scan step needs a creatable selection, not just a path.
    koko.onboarding.add_project.step_scan = true;
    koko.onboarding.add_project.scan_requested = "/work".to_string();
    koko.onboarding.add_project.scan = Some(picker_scan());
    let view = koko.add_project_view();
    assert_eq!(view.title, "Choose group members");
    assert_eq!(view.primary_label, "Create group project");
    assert!(!view.can_add);
    assert_eq!(view.scan_rows.len(), 4);
    koko.onboarding.add_project.scan_selected = vec!["api".to_string(), "web".to_string()];
    assert!(koko.add_project_view().can_add);
    // Onboarding purpose hides the group toggle.
    koko.onboarding.add_project.purpose = AddProjectPurpose::Onboarding;
    assert!(!koko.add_project_view().can_group);
}

#[test]
fn apply_scan_keeps_hand_added_once_and_scan_id() {
    let mut koko = Koko::default();
    // Hand-added folder that the scan also reports.
    koko.onboarding.projects.candidates = vec![cand("/work/alpha", 0)];
    koko.onboarding.candidate_extra.insert(
        "/work/alpha".to_string(),
        CandidateExtra {
            hand_added: true,
            ..CandidateExtra::default()
        },
    );
    koko.onboarding.scan_id = "scan-1".to_string();
    // A poll answer without scan_id must not lose the id the
    // tick polls with (apply_import guards job_id the same way).
    koko.onboarding_apply_scan(&json!({
        "state": "scanning",
        "providers": [{ "provider": "codex", "state": "done", "sessions": 3 }],
        "projects": [
            { "root": "/work/alpha", "name": "alpha", "session_count": 5,
              "suggested": true, "providers": [{ "provider": "codex" }] },
            { "root": "/work/beta", "name": "beta", "session_count": 2,
              "providers": [] }
        ]
    }));
    assert_eq!(koko.onboarding.scan_id, "scan-1");
    let ids: Vec<&str> = koko
        .onboarding
        .projects
        .candidates
        .iter()
        .map(|c| c.id.as_str())
        .collect();
    assert_eq!(ids, ["/work/alpha", "/work/beta"]);
    // The hand-added row keeps its zero-limit marker.
    assert!(koko.onboarding.candidate_extra["/work/alpha"].hand_added);
    assert_eq!(koko.onboarding.chips.len(), 1);
    assert_eq!(koko.onboarding.chips[0].sessions, 3);
    assert!(matches!(koko.onboarding.projects.scan, ScanState::Scanning));
    // Done/failed spellings map; unknown states keep scanning.
    koko.onboarding_apply_scan(&json!({ "scan_id": "scan-2", "state": "done" }));
    assert_eq!(koko.onboarding.scan_id, "scan-2");
    assert!(matches!(koko.onboarding.projects.scan, ScanState::Done));
    koko.onboarding_apply_scan(&json!({ "state": "failed", "error": "nope" }));
    assert!(matches!(
        &koko.onboarding.projects.scan,
        ScanState::Failed(problem) if problem == "nope"
    ));
}

#[test]
fn apply_import_groups_skipped_and_toasts_once() {
    let mut store = Store::default();
    let mut koko = Koko::default();
    koko.onboarding.projects.candidates = vec![cand("/work/a", 4), cand("/work/b", 2)];
    koko.onboarding.projects.import_running = true;
    let result = json!({
        "job_id": "job-1",
        "state": "done",
        "projects": [
            { "root": "/work/a", "state": "done", "imported": 3,
              "already_imported": 1, "skipped_count": 2, "project_id": "p-a",
              "skipped": [
                  { "session_id": "s1", "title": "one" },
                  { "session_id": "s2", "title": "two" }
              ] },
            { "root": "/work/b", "state": "failed", "skipped_count": 1,
              "skipped": [{ "session_id": "s3", "title": "three" }] }
        ]
    });
    // Skipped chats carry no provider here, so they share one group.
    koko.onboarding_apply_import(&mut store, &result);
    assert_eq!(koko.onboarding.import_job_id, "job-1");
    assert_eq!(koko.onboarding.projects.import_done_projects, 2);
    assert_eq!(koko.onboarding.projects.skipped_count, 3);
    assert_eq!(koko.onboarding.skipped.len(), 1);
    assert_eq!(koko.onboarding.skipped[0].chats.len(), 3);
    assert_eq!(koko.onboarding.projects.candidates[0].imported_count, 4);
    assert_eq!(
        koko.onboarding.projects.candidates[0].import_state,
        ImportRowState::Imported { count: 3 }
    );
    assert_eq!(
        koko.onboarding.projects.candidates[1].import_state,
        ImportRowState::Failed
    );
    assert!(!koko.onboarding.projects.import_running);
    assert_eq!(koko.onboarding.toasts.len(), 1);
    assert!(!koko.onboarding.announcer.is_empty());
    // Re-applying the finished answer does not toast again.
    koko.onboarding_apply_import(&mut store, &result);
    assert_eq!(koko.onboarding.toasts.len(), 1);
}

#[test]
fn corrupt_counts_saturate_instead_of_wrapping() {
    // Daemon counts past u32 must clamp, not wrap to a small
    // number (2^32 + 5 read as 5 chats).
    let huge = u64::from(u32::MAX) + 6;
    let (scanned, extra) = candidate_from_scan(&json!({
        "root": "/work/a", "name": "a", "session_count": huge,
        "imported_count": huge, "recent_count": huge,
        "project_id": "p1", "providers": []
    }));
    assert_eq!(scanned.session_count, u32::MAX);
    assert_eq!(scanned.imported_count, u32::MAX);
    assert_eq!(extra.recent_count, u32::MAX);
    assert_eq!(
        import_row_state(
            &json!({ "state": "running", "done": huge, "total": huge }),
            ZeroImportOutcome::Imported
        ),
        ImportRowState::Importing {
            done: u32::MAX,
            total: u32::MAX
        }
    );
    // Import totals saturate instead of overflow-panicking.
    let mut store = Store::default();
    let mut koko = Koko::default();
    koko.onboarding.projects.candidates = vec![cand("/work/a", 1)];
    koko.onboarding_apply_import(
        &mut store,
        &json!({
            "state": "running",
            "projects": [
                { "root": "/work/a", "state": "done",
                  "imported": u32::MAX, "already_imported": u32::MAX,
                  "skipped_count": u32::MAX },
                { "root": "/work/b", "state": "done",
                  "skipped_count": u32::MAX }
            ]
        }),
    );
    assert_eq!(
        koko.onboarding.projects.candidates[0].imported_count,
        u32::MAX
    );
    assert_eq!(koko.onboarding.projects.skipped_count, u32::MAX);
    // Scan chips saturate too.
    koko.onboarding_apply_scan(&json!({
        "state": "done",
        "providers": [{ "provider": "codex", "sessions": huge }]
    }));
    assert_eq!(koko.onboarding.chips[0].sessions, u32::MAX);
}

#[test]
fn hand_added_name_survives_trailing_slash_and_root() {
    let mut store = Store::default();
    for (path, name) in [
        ("/work/alpha", "alpha"),
        ("/work/alpha/", "alpha"),
        ("/", "/"),
    ] {
        let mut koko = Koko::default();
        koko.onboarding.add_project.purpose = AddProjectPurpose::Onboarding;
        koko.onboarding.add_project.open = true;
        koko.onboarding.add_project.path = path.to_string();
        koko.add_project_add(&mut store);
        assert_eq!(koko.onboarding.projects.candidates.len(), 1, "{path}");
        assert_eq!(koko.onboarding.projects.candidates[0].name, name, "{path}");
        assert!(!koko.onboarding.add_project.open);
    }
    // Re-adding the same folder replaces, never duplicates.
    let mut koko = Koko::default();
    koko.onboarding.add_project.purpose = AddProjectPurpose::Onboarding;
    koko.onboarding.add_project.path = "/work/alpha".to_string();
    koko.add_project_add(&mut store);
    koko.add_project_add(&mut store);
    assert_eq!(koko.onboarding.projects.candidates.len(), 1);
}

#[test]
fn surface_failures_route_by_tag() {
    let mut koko = Koko::default();
    koko.onboarding.projects.import_running = true;
    koko.onboarding.add_project.loading = true;
    koko.onboarding_surface_failed("onboarding.scan", "scan broke");
    assert!(matches!(
        &koko.onboarding.projects.scan,
        ScanState::Failed(problem) if problem == "scan broke"
    ));
    koko.onboarding_surface_failed("onboarding.import", "import broke");
    assert!(!koko.onboarding.projects.import_running);
    assert_eq!(koko.onboarding.toasts.len(), 1);
    koko.onboarding_surface_failed("onboarding.browse", "ignored detail");
    assert!(!koko.onboarding.add_project.loading);
    assert!(
        koko.onboarding
            .add_project
            .problem
            .contains("open that folder")
    );
    // A stale scan_repos failure (not in flight) changes nothing.
    koko.onboarding.add_project.step_scan = true;
    koko.onboarding_surface_failed("onboarding.scan_repos", "late");
    assert!(koko.onboarding.add_project.step_scan);
    // Unknown tags are ignored.
    let toasts = koko.onboarding.toasts.len();
    koko.onboarding_surface_failed("threads.list", "other");
    assert_eq!(koko.onboarding.toasts.len(), toasts);
}

#[test]
fn toast_replaces_same_id_and_start_scan_needs_client() {
    let mut store = Store::default();
    let mut koko = Koko::default();
    koko.onboarding.toast("a", "one", "");
    koko.onboarding.toast("b", "two", "");
    koko.onboarding.toast("a", "one again", "");
    assert_eq!(koko.onboarding.toasts.len(), 2);
    assert_eq!(koko.onboarding.toasts[1].title, "one again");
    // No live link: the scan fails in place instead of hanging.
    koko.onboarding_start_scan(&mut store);
    assert!(matches!(
        &koko.onboarding.projects.scan,
        ScanState::Failed(problem) if problem == SCAN_NO_CLIENT_ERROR
    ));
    // A scan already in flight is not restarted.
    koko.onboarding.projects.scan = ScanState::Scanning;
    koko.onboarding_start_scan(&mut store);
    assert!(matches!(koko.onboarding.projects.scan, ScanState::Scanning));
}

#[test]
fn picker_scan_rows_badge_detached_and_existing() {
    let scan: ProjectsScanReposResult = serde_json::from_value(json!({
        "path": "/home/u/group", "name": "group", "is_git": false,
        "candidates": [
            { "path": "web", "name": "web", "branch": "abc123", "detached": true },
            { "path": "api", "name": "api", "project_id": "p1" },
            { "path": "lib", "name": "lib", "added": true }
        ],
        "rejected": []
    }))
    .unwrap();
    let rows = picker_scan_rows(&scan, &[], "anime");
    assert!(
        rows[0].detail.contains("abc123 (detached)"),
        "{}",
        rows[0].detail
    );
    assert_eq!(rows[1].badge, "already a project");
    assert_eq!(rows[2].badge, "added");
}

#[test]
fn json_u32_saturates_corrupt_counts_instead_of_wrapping() {
    assert_eq!(json_u32(&json!({"count": 7}), "count"), 7);
    assert_eq!(
        json_u32(&json!({"count": u64::from(u32::MAX)}), "count"),
        u32::MAX
    );
    // Past u32::MAX clamps; wrapping would read a huge daemon
    // count as a small one.
    assert_eq!(
        json_u32(&json!({"count": u64::from(u32::MAX) + 1}), "count"),
        u32::MAX
    );
    assert_eq!(json_u32(&json!({"count": u64::MAX}), "count"), u32::MAX);
    // Missing, negative, fractional, and wrong-typed read zero.
    assert_eq!(json_u32(&json!({}), "count"), 0);
    assert_eq!(json_u32(&json!({"count": -1}), "count"), 0);
    assert_eq!(json_u32(&json!({"count": 1.5}), "count"), 0);
    assert_eq!(json_u32(&json!({"count": "7"}), "count"), 0);
    assert_eq!(json_u32(&json!(null), "count"), 0);
}
