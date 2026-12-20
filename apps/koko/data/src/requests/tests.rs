use super::*;
use koko_protocol::requests::UserInputOption;

fn approval(tool: &str, input: serde_json::Value) -> StackItem {
    StackItem::Approval(Box::new(ApprovalRequest {
        id: "a1".to_string(),
        thread_id: "t1".to_string(),
        tool_name: tool.to_string(),
        input,
        summary: "bash: git status".to_string(),
        ..Default::default()
    }))
}

#[test]
fn stack_badge_and_slivers() {
    let ui = RequestsUi::default();
    let items = vec![
        approval("Bash", serde_json::json!({"command": "ls"})),
        approval("Bash", serde_json::json!({"command": "pwd"})),
    ];
    let view = stack_view(&ui, &items, "claude-code", 1_000);
    assert!(view.visible);
    assert_eq!(view.badge, "1 of 2");
    assert_eq!(view.slivers, 1.0);
    assert!(!view.blocking);
    assert!(!view.held);
}

#[test]
fn typing_guard_holds_blocking_cards() {
    let mut ui = RequestsUi {
        typing_last_ms: 10_000,
        ..Default::default()
    };
    let question = approval("koko_ask_user", serde_json::json!({}));
    assert!(ui.held(&question, 10_500));
    assert!(!ui.held(&question, 12_000));
    ui.typing_opened = true;
    assert!(!ui.held(&question, 10_500));
    let tool = approval("Bash", serde_json::json!({"command": "ls"}));
    ui.typing_opened = false;
    assert!(!ui.held(&tool, 10_500));
}

#[test]
fn approval_card_rows_and_well_clamp() {
    let ui = RequestsUi::default();
    let item = approval(
        "Bash",
        serde_json::json!({"command": "a && b; c | d && e && f && g && h"}),
    );
    let card = card_view(
        &ui,
        &item,
        "claude-code",
        "/home/test/project",
        0,
        PrivacyMask::default(),
    );
    assert_eq!(card.title, "Run this command?");
    assert_eq!(card.options[0].test_id, "approval-row-1");
    assert_eq!(card.options[0].label, "Run once");
    assert!(card.options.last().unwrap().decline);
    assert_eq!(card.well_lines.len(), COMMAND_CLAMP);
    assert_eq!(card.well_expand_label, "Show all 8 lines");
    assert_eq!(card.well_lines[0].mark, "$");
}

#[test]
fn question_card_steps_review_and_custom() {
    let mut ui = RequestsUi::default();
    let item = StackItem::Approval(Box::new(ApprovalRequest {
        id: "q1".to_string(),
        tool_name: "koko_ask_user".to_string(),
        questions: vec![
            UserInputQuestion {
                id: "layout".to_string(),
                header: Some("Layout".to_string()),
                question: "Layout?\n\nPick one.".to_string(),
                options: vec![
                    UserInputOption {
                        label: "Grid".to_string(),
                        ..Default::default()
                    },
                    UserInputOption {
                        label: "List".to_string(),
                        ..Default::default()
                    },
                ],
                allow_custom: true,
                ..Default::default()
            },
            UserInputQuestion {
                id: "scope".to_string(),
                question: "Scope?".to_string(),
                multi_select: true,
                options: vec![UserInputOption {
                    label: "Workspace".to_string(),
                    ..Default::default()
                }],
                ..Default::default()
            },
        ],
        ..Default::default()
    }));
    ui.ensure_active(Some(&item));
    let card = card_view(
        &ui,
        &item,
        "claude-code",
        "/home/test/project",
        0,
        PrivacyMask::default(),
    );
    assert_eq!(card.title, "Layout?");
    assert_eq!(card.body, "Pick one.");
    assert_eq!(card.step_label, "Layout · 1 of 2");
    assert_eq!(card.options[0].tag, "Default");
    assert_eq!(card.options.last().unwrap().label, "Something else…");
    assert_eq!(card.primary_label, "Next");
    assert!(card.primary_enabled);
    if let Some(state) = &mut ui.question {
        state.step = 2;
        state.picked[1] = vec!["Workspace".to_string()];
    }
    let card = card_view(
        &ui,
        &item,
        "claude-code",
        "/home/test/project",
        0,
        PrivacyMask::default(),
    );
    assert!(card.review);
    assert_eq!(card.title, "Review your answers");
    assert_eq!(card.options[0].description, "Grid");
    assert_eq!(card.primary_label, "Send");
}

#[test]
fn deadline_labels() {
    assert_eq!(wait_text(45_000), "45 s");
    assert_eq!(wait_text(600_000), "10 min");
    assert_eq!(wait_text(5_400_000), "1 h 30 min");
    let progress = RequestProgress {
        phase: RequestPhase::Asking,
        remaining_ms: Some(90_000),
        ..Default::default()
    };
    assert_eq!(
        deadline_label(Some(&progress), 0),
        "Answering automatically in 1 min"
    );
    assert_eq!(
        parse_rfc3339_ms("2026-12-10T00:00:00Z"),
        Some(1_796_860_800_000)
    );
}

#[test]
fn toast_copy() {
    let item = approval("Bash", serde_json::json!({}));
    let toast = toast_for(&item, "claude-code");
    assert_eq!(toast.body, "Needs approval: bash: git status");
    assert!(toast.sticky);
}

#[test]
fn proposal_settings_card() {
    let item = approval(
        "koko_coordinator_settings",
        serde_json::json!({
            "changes": [
                {"path": "lead_autonomy", "label": "Before starting work", "old": "Act", "new": "Propose large"}
            ]
        }),
    );
    let StackItem::Approval(request) = &item else {
        panic!("approval");
    };
    let card = build_proposal(request).expect("proposal");
    assert_eq!(card.current_accept_label(), "Apply 1 change");
    assert_eq!(card.accepted_paths(), vec!["lead_autonomy"]);
    let mut ui = RequestsUi::default();
    ui.ensure_active(Some(&item));
    let view = card_view(&ui, &item, "claude-code", "", 0, PrivacyMask::default());
    assert_eq!(view.kind, "coordinator");
    assert_eq!(view.changes[0].test_id, "coordinator-setting-lead_autonomy");
    assert_eq!(view.changes[0].detail, "Act → Propose large");
}

#[test]
fn form_questions_fallback() {
    let StackItem::Approval(request) = approval(
        "ui_select",
        serde_json::json!({"message": "Pick", "options": ["a", "b"]}),
    ) else {
        panic!("approval");
    };
    let questions = form_questions(&request);
    assert_eq!(questions.len(), 1);
    assert_eq!(questions[0].options.len(), 2);
    assert_eq!(question_title(&questions[0]), "Pick");
}

#[test]
fn expired_notice_copy() {
    let none = expired_notice_view(&[]);
    assert!(!none.visible);
    let one = expired_notice_view(&["For “Layout?”: Grid".to_string()]);
    assert!(one.visible);
    assert_eq!(one.title, "A question expired before your answer was sent");
    assert_eq!(one.restore_label, "Restore answer");
    assert_eq!(one.dismiss_label, "Dismiss");
    let many = expired_notice_view(&["a".to_string(), "b".to_string(), "c".to_string()]);
    assert!(many.visible);
    assert!(many.line.contains("3 typed answers"), "{}", many.line);
    assert_eq!(many.restore_label, "Restore answers");
}

#[test]
fn expired_notice_restore_and_dismiss_are_thread_scoped() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Default::default()
    };
    koko.requests.expired = vec![
        ExpiredDraft {
            key: "q1".to_string(),
            thread_id: "t1".to_string(),
            lines: vec!["For “Layout?”: Grid".to_string()],
        },
        ExpiredDraft {
            key: "q2".to_string(),
            thread_id: "t2".to_string(),
            lines: vec!["For “Scope?”: Workspace".to_string()],
        },
    ];
    // Only the open thread's lines surface in the notice.
    assert_eq!(
        koko.requests_expired_lines(),
        vec!["For “Layout?”: Grid".to_string()]
    );
    koko.draft_mut().text = "draft".to_string();
    assert!(koko.requests_expired_restore());
    assert_eq!(koko.draft_mut().text, "draft\n\nFor “Layout?”: Grid");
    // Restored drafts are forgotten; the other thread's survive,
    // and a second restore has nothing to do.
    assert_eq!(koko.requests.expired.len(), 1);
    assert_eq!(koko.requests.expired[0].thread_id, "t2");
    assert!(!koko.requests_expired_restore());

    koko.selected_id = Some("t2".to_string());
    assert_eq!(koko.requests_expired_lines().len(), 1);
    koko.requests_expired_dismiss();
    assert!(koko.requests.expired.is_empty());
    assert!(koko.requests_expired_lines().is_empty());
}

fn login_request(machine: Option<(&str, &str)>) -> ApprovalRequest {
    let mut input = serde_json::json!({
        "cli": "gh", "service": "GitHub", "methods": ["browser", "terminal"]
    });
    if let Some((id, name)) = machine {
        input["machine_id"] = serde_json::json!(id);
        input["machine_name"] = serde_json::json!(name);
    }
    ApprovalRequest {
        id: "login-1".to_string(),
        thread_id: "t1".to_string(),
        tool_name: "koko_request_login".to_string(),
        input,
        ..Default::default()
    }
}

fn login_progress(phase: RequestPhase) -> RequestProgress {
    RequestProgress {
        approval_id: "login-1".to_string(),
        thread_id: "t1".to_string(),
        kind: koko_protocol::requests::RequestKind::Login,
        phase,
        method: Some("browser".to_string()),
        url: Some("https://github.com/login/device".to_string()),
        callback: Some(serde_json::json!({"port": 4317, "path": "/callback"})),
        ..Default::default()
    }
}

/// Drives a Koko link to live the way the daemon handshake does.
fn live_koko() -> Koko {
    let mut koko = Koko::default();
    koko.link.on_open();
    for frame in [
        serde_json::json!({"id": 1, "result": {
            "version": "0.1.6", "protocol_version": 1,
            "environment_id": "env-1", "hostname": "box", "os": "linux",
            "arch": "x86_64", "data_dir": "/tmp/k", "scopes": [],
            "started_at": "2026-12-09T00:00:00Z",
            "machine_id": "env-1",
            "features": ["requests.login.handoff.v1"]
        }}),
        serde_json::json!({"id": 2, "result": {"projects": []}}),
        serde_json::json!({"id": 3, "result": {"threads": [], "head_seq": 5}}),
        serde_json::json!({"id": 4, "result": {
            "subscription_id": "s1", "head_seq": 5, "replay_ready": true
        }}),
        serde_json::json!({"method": "events.ready", "params": {
            "subscription_id": "s1", "head_seq": 5
        }}),
    ] {
        koko.link.on_frame(&frame.to_string());
    }
    assert!(koko.link.is_live());
    koko.requests.local_machine_ids = vec!["env-1".to_string()];
    koko.requests.login_handoff_feature = true;
    koko
}

#[test]
fn login_remote_names_only_other_machines() {
    let local = vec!["env-1".to_string()];
    let remote = login_request(Some(("env-2", "fedora")));
    assert_eq!(
        login_remote(&remote.input, &local),
        Some(("env-2".to_string(), "fedora".to_string()))
    );
    // Same machine, absent machine, and unknown local ids all
    // read as this computer.
    let own = login_request(Some(("env-1", "box")));
    assert_eq!(login_remote(&own.input, &local), None);
    assert_eq!(login_remote(&login_request(None).input, &local), None);
    assert_eq!(login_remote(&remote.input, &[]), None);
    // An unnamed remote still gets copy.
    let unnamed = login_request(Some(("env-2", "")));
    assert_eq!(
        login_remote(&unnamed.input, &local).unwrap().1,
        "the other machine"
    );
}

#[test]
fn remote_login_progress_issues_handoff_and_links_result() {
    let mut koko = live_koko();
    let request = login_request(Some(("env-2", "fedora")));
    koko.login_arm_page(&request);
    // Asking-phase progress offers nothing yet.
    let frames = koko.requests_on_progress(login_progress(RequestPhase::Asking));
    assert!(frames.is_empty());
    assert!(koko.requests.login.as_ref().unwrap().wants_page);
    // Waiting with a loopback callback: catch it here first.
    let frames = koko.requests_on_progress(login_progress(RequestPhase::Waiting));
    assert_eq!(frames.len(), 1);
    assert!(
        frames[0].contains("requests.login.handoff"),
        "{}",
        frames[0]
    );
    assert!(
        frames[0].contains("\"machine_id\":\"env-2\""),
        "{}",
        frames[0]
    );
    assert!(
        frames[0].contains("\"approval_id\":\"login-1\""),
        "{}",
        frames[0]
    );
    let state = koko.requests.login.as_ref().unwrap();
    assert!(state.catching && !state.wants_page && state.fallback.is_none());
    // A second progress update does not re-issue the catch.
    assert!(
        koko.requests_on_progress(login_progress(RequestPhase::Waiting))
            .is_empty()
    );
    koko.requests_on_surface(
        LOGIN_HANDOFF_TAG,
        &serde_json::json!({"url": "https://github.com/login/device?via=handoff"}),
    );
    let state = koko.requests.login.as_ref().unwrap();
    assert!(!state.catching);
    assert_eq!(state.url, "https://github.com/login/device?via=handoff");
    assert!(state.fallback.is_none());
}

#[test]
fn remote_login_handoff_failure_falls_back_to_callback_paste() {
    let mut koko = live_koko();
    koko.login_arm_page(&login_request(Some(("env-2", "fedora"))));
    let frames = koko.requests_on_progress(login_progress(RequestPhase::Waiting));
    assert_eq!(frames.len(), 1);
    koko.requests_on_surface_failed(LOGIN_HANDOFF_TAG, "port 4317 is in use on this computer");
    let state = koko.requests.login.as_ref().unwrap();
    assert_eq!(state.fallback, Some(CallbackFallback::Busy));
    assert!(state.url.is_empty() && !state.catching);
    // The card shows the paste form with busy-port copy and
    // links the raw page so the user can still open it.
    let item = StackItem::Approval(Box::new(login_request(Some(("env-2", "fedora")))));
    let card = card_view(
        &koko.requests,
        &item,
        "claude-code",
        "",
        0,
        PrivacyMask::default(),
    );
    assert_eq!(card.title, "Sign in to GitHub on fedora");
    assert_eq!(card.login_remote, "fedora");
    assert!(card.callback_visible);
    assert!(
        card.callback_why.contains("Port 4317 is in use"),
        "{}",
        card.callback_why
    );
    assert_eq!(card.callback_placeholder, "http://localhost:4317/…");
    assert_eq!(card.login_url, "https://github.com/login/device");
    assert!(card.options.iter().any(|row| row.key == "open"));
    // Drafts ride the state and clear when the card settles.
    koko.login_callback_draft("http://localhost:4317/callback?code=x".to_string());
    assert_eq!(
        koko.requests.login.as_ref().unwrap().callback_text,
        "http://localhost:4317/callback?code=x"
    );
    koko.requests_on_answered("login-1");
    assert!(
        koko.requests
            .login
            .as_ref()
            .unwrap()
            .callback_text
            .is_empty()
    );
}

#[test]
fn remote_login_without_feature_skips_catch() {
    let mut koko = live_koko();
    koko.requests.login_handoff_feature = false;
    koko.login_arm_page(&login_request(Some(("env-2", "fedora"))));
    let frames = koko.requests_on_progress(login_progress(RequestPhase::Waiting));
    assert!(frames.is_empty());
    let state = koko.requests.login.as_ref().unwrap();
    assert_eq!(state.fallback, Some(CallbackFallback::Unreachable));
    assert!(!state.catching && !state.wants_page);
    assert_eq!(
        callback_why(4317, "fedora", CallbackFallback::Unreachable),
        "The page ends at localhost:4317 on fedora, which this computer can't reach."
    );
}

#[test]
fn local_login_links_progress_url_without_handoff() {
    let mut koko = live_koko();
    koko.login_arm_page(&login_request(None));
    let frames = koko.requests_on_progress(login_progress(RequestPhase::Waiting));
    assert!(frames.is_empty());
    let state = koko.requests.login.as_ref().unwrap();
    assert!(state.machine_id.is_empty() && state.fallback.is_none());
    let item = StackItem::Approval(Box::new(login_request(None)));
    let card = card_view(
        &koko.requests,
        &item,
        "claude-code",
        "",
        0,
        PrivacyMask::default(),
    );
    assert_eq!(card.title, "Sign in to GitHub to continue");
    assert_eq!(card.login_url, "https://github.com/login/device");
    assert!(card.login_remote.is_empty() && !card.callback_visible);
    // No open-again row locally; the link serves. Cancel stays.
    assert_eq!(
        card.options
            .iter()
            .map(|row| row.key.as_str())
            .collect::<Vec<_>>(),
        vec!["cancel"]
    );
}

#[test]
fn remote_login_before_catch_hides_raw_page_link() {
    // Another client chose the browser: no armed state here, so
    // the raw page (whose return strands on fedora) is not
    // linked; the open-again row arms the catch instead.
    let mut ui = RequestsUi {
        local_machine_ids: vec!["env-1".to_string()],
        ..Default::default()
    };
    ui.progress
        .insert("login-1".to_string(), login_progress(RequestPhase::Waiting));
    let item = StackItem::Approval(Box::new(login_request(Some(("env-2", "fedora")))));
    let card = card_view(&ui, &item, "claude-code", "", 0, PrivacyMask::default());
    assert!(card.login_url.is_empty());
    assert!(!card.callback_visible);
    assert_eq!(
        card.options
            .iter()
            .map(|row| row.key.as_str())
            .collect::<Vec<_>>(),
        vec!["open", "cancel"]
    );
    assert_eq!(card.meta, "Waiting for you to finish in the browser…");
}

fn question_state(steps: usize) -> QuestionState {
    QuestionState {
        picked: vec![Vec::new(); steps],
        custom: vec![String::new(); steps],
        attachments: vec![Vec::new(); steps],
        touched: vec![false; steps],
        ..Default::default()
    }
}

#[test]
fn question_custom_writes_only_current_step() {
    let mut koko = Koko::default();
    // No card: nothing to write, and the custom row stays shut.
    koko.question_custom("orphan".to_string());
    assert!(koko.requests.question.is_none());

    koko.requests.question = Some(question_state(2));
    koko.requests.question.as_mut().unwrap().step = 1;
    koko.question_custom("second".to_string());
    let state = koko.requests.question.as_ref().unwrap();
    assert_eq!(state.custom, vec![String::new(), "second".to_string()]);
    assert_eq!(state.touched, vec![false, true]);
    assert!(state.custom_open);
}

#[test]
fn question_attachments_cap_per_step_and_detach_bounds() {
    let mut koko = Koko::default();
    koko.requests.question = Some(question_state(2));
    let attach = |name: &str| koko_protocol::requests::UserInputAttachment {
        kind: "file".to_string(),
        name: name.to_string(),
        ..Default::default()
    };
    for index in 0..8 {
        koko.question_attach(attach(&format!("f{index}")));
    }
    let state = koko.requests.question.as_ref().unwrap();
    assert_eq!(
        state.attachments[0].len(),
        koko_protocol::requests::MAX_ANSWER_ATTACHMENTS
    );
    assert!(state.attachments[1].is_empty());
    // Out-of-range detach is a no-op; in-range removes in place.
    koko.question_detach(99);
    koko.question_detach(0);
    let state = koko.requests.question.as_ref().unwrap();
    assert_eq!(state.attachments[0][0].name, "f1");
    assert_eq!(state.attachments[0].len(), 5);
}

#[test]
fn question_back_floors_and_edit_step_clamps_to_review() {
    let mut koko = Koko::default();
    koko.requests.question = Some(question_state(2));
    koko.requests.cursor = 3;
    koko.question_back();
    let state = koko.requests.question.as_ref().unwrap();
    assert_eq!(state.step, 0);
    assert_eq!(koko.requests.cursor, 3, "floor back keeps the cursor");

    // Review is step == len; a contract arg past it (huge f64
    // saturates to usize::MAX) must not strand the card beyond
    // review, where custom/attach writes silently vanish.
    koko.question_edit_step(usize::MAX);
    let state = koko.requests.question.as_ref().unwrap();
    assert_eq!(state.step, 2);
    assert_eq!(koko.requests.cursor, 0);
    koko.question_back();
    assert_eq!(koko.requests.question.as_ref().unwrap().step, 1);
}

#[test]
fn async_custom_and_back_are_step_scoped() {
    let mut koko = Koko::default();
    // No async card: typing must not latch the custom row open
    // for whatever card arrives next.
    koko.async_custom("orphan".to_string());
    assert!(!koko.requests.async_custom_open);

    koko.requests.async_state = Some(AsyncState {
        picked: vec![None, None],
        custom: vec![String::new(), String::new()],
        touched: vec![false, false],
        ..Default::default()
    });
    koko.requests.async_step = 1;
    koko.async_custom("second".to_string());
    let state = koko.requests.async_state.as_ref().unwrap();
    assert_eq!(state.custom, vec![String::new(), "second".to_string()]);
    assert_eq!(state.touched, vec![false, true]);
    assert!(koko.requests.async_custom_open);

    koko.requests.cursor = 2;
    koko.async_back();
    assert_eq!(koko.requests.async_step, 0);
    assert_eq!(koko.requests.cursor, 0);
    assert!(!koko.requests.async_custom_open);
    koko.async_back();
    assert_eq!(koko.requests.async_step, 0, "back floors at first step");
}

#[test]
fn secret_manual_open_clears_stale_check_and_value() {
    let mut koko = Koko::default();
    koko.requests.manual_value = "leftover".to_string();
    koko.requests.secret_check = Some(SecretTargetCheck {
        tracked: true,
        ..Default::default()
    });
    koko.secret_manual_open();
    assert!(koko.requests.manual_secret);
    assert!(koko.requests.manual_value.is_empty());
    assert_eq!(koko.requests.secret_file, ".env.local");
    // A blocked check from an earlier target must not veto the
    // manual strip before its own target is ever checked.
    assert!(koko.requests.secret_check.is_none());

    // A file the user already named survives reopening.
    koko.requests.secret_file = ".env.prod".to_string();
    koko.secret_manual_value_set("typed".to_string());
    koko.secret_manual_cancel();
    assert!(!koko.requests.manual_secret);
    assert!(koko.requests.manual_value.is_empty());
    koko.secret_manual_open();
    assert_eq!(koko.requests.secret_file, ".env.prod");
}

#[test]
fn secret_scan_keep_and_store_phases() {
    // Deterministic fake key in the shape the scanner catches.
    let key: String = std::iter::repeat_n("aB3x", 22).collect();
    let secret = format!("sk-ant-api03-{key}");
    let mut koko = Koko::default();
    koko.secret_scan_text("use  please", &format!("use {secret} please"));
    let catch = koko.requests.secret_catch.as_ref().expect("caught");
    assert_eq!(catch.secret.value, secret);
    assert!(!koko.requests.secret_name.is_empty());

    // Store privately opens the name form; back returns to it.
    koko.secret_store_open();
    assert_eq!(
        koko.requests.secret_catch.as_ref().unwrap().phase,
        SecretCatchPhase::Name
    );
    assert_eq!(koko.requests.secret_file, ".env.local");
    koko.secret_store_cancel();
    assert_eq!(
        koko.requests.secret_catch.as_ref().unwrap().phase,
        SecretCatchPhase::Detected
    );

    // Keep as text remembers the value: the same insert is not
    // caught again, but a different secret still is.
    koko.secret_keep();
    assert!(koko.requests.secret_catch.is_none());
    koko.secret_scan_text("use  please", &format!("use {secret} please"));
    assert!(koko.requests.secret_catch.is_none());
}

#[test]
fn secret_value_and_reveal_toggle() {
    let mut koko = Koko::default();
    assert!(!koko.requests.secret_revealed);
    koko.secret_value("hunter2".to_string());
    koko.secret_toggle_reveal();
    assert!(koko.requests.secret_revealed);
    assert_eq!(koko.requests.secret_value, "hunter2");
    koko.secret_toggle_reveal();
    assert!(!koko.requests.secret_revealed);
}

#[test]
fn deadline_pause_dedupes_same_state() {
    let mut koko = Koko::default();
    let store = Store::default();
    // Already counting down: a resume sends nothing.
    assert!(
        koko.requests_deadline_pause(&store, DeadlineState::Running)
            .is_empty()
    );
    assert!(!koko.requests.deadline_paused);
    // Pause flips local state even with no card to act on, and a
    // repeat pause is deduped instead of re-sending.
    assert!(
        koko.requests_deadline_pause(&store, DeadlineState::Paused)
            .is_empty()
    );
    assert!(koko.requests.deadline_paused);
    assert!(
        koko.requests_deadline_pause(&store, DeadlineState::Paused)
            .is_empty()
    );
    assert!(koko.requests.deadline_paused);
}

#[test]
fn parse_rfc3339_ms_offsets_fraction_and_impossible_dates() {
    let zulu = parse_rfc3339_ms("2026-12-10T00:00:00Z").expect("zulu");
    // The same instant spelled with offsets parses identically.
    assert_eq!(parse_rfc3339_ms("2026-12-10T09:00:00+09:00"), Some(zulu));
    assert_eq!(parse_rfc3339_ms("2026-12-09T19:00:00-05:00"), Some(zulu));
    // Fractional seconds count, to millisecond precision.
    assert_eq!(
        parse_rfc3339_ms("2026-12-10T00:00:00.500Z"),
        Some(zulu + 500)
    );
    assert_eq!(
        parse_rfc3339_ms("2026-12-10T00:00:00.5+00:00"),
        Some(zulu + 500)
    );
    // Impossible or malformed stamps are no instant at all, not
    // a neighbouring one: Feb 31, hour 99, signed fields, a
    // missing zone, and trailing junk all reject.
    for stamp in [
        "2026-02-31T00:00:00Z",
        "2026-12-10T99:00:00Z",
        "2026-13-10T00:00:00Z",
        "+202-12-10T00:00:00Z",
        "2026-12-10T00:00:00",
        "2026-12-10T00:00:00Zjunk",
        "2026-12-10T00:00:00+24:00",
        "2026/12/10T00:00:00Z",
        "",
    ] {
        assert_eq!(parse_rfc3339_ms(stamp), None, "{stamp}");
    }
    // Leap day exists only in leap years.
    assert!(parse_rfc3339_ms("2028-02-29T00:00:00Z").is_some());
    assert_eq!(parse_rfc3339_ms("2026-02-29T00:00:00Z"), None);
}

#[test]
fn wait_text_rounds_up_at_unit_boundaries() {
    assert_eq!(wait_text(1), "1 s");
    assert_eq!(wait_text(59_000), "59 s");
    // A partial minute still reads as the minute it ends in.
    assert_eq!(wait_text(59_001), "1 min");
    assert_eq!(wait_text(119_000), "1 min");
    assert_eq!(wait_text(3_599_000), "59 min");
    assert_eq!(wait_text(3_600_000), "1 h");
    assert_eq!(wait_text(3_660_000), "1 h 1 min");
    assert_eq!(wait_text(90_000_000), "25 h");
}

#[test]
fn deadline_label_held_expired_and_unparseable() {
    assert_eq!(deadline_label(None, 0), "");
    let held = RequestProgress {
        phase: RequestPhase::Held,
        remaining_ms: Some(90_000),
        ..Default::default()
    };
    // Held wins over any remaining time the daemon last sent.
    assert_eq!(deadline_label(Some(&held), 0), "Waiting for you");
    let spent = RequestProgress {
        remaining_ms: Some(0),
        ..Default::default()
    };
    assert_eq!(deadline_label(Some(&spent), 0), "Answering automatically…");
    // ends_at in the past reads the same; a malformed ends_at
    // is no countdown rather than a wrong one.
    let past = RequestProgress {
        ends_at: Some("2026-12-10T00:00:00Z".to_string()),
        ..Default::default()
    };
    let end = parse_rfc3339_ms("2026-12-10T00:00:00Z").expect("end");
    assert_eq!(
        deadline_label(Some(&past), end + 1),
        "Answering automatically…"
    );
    assert_eq!(
        deadline_label(Some(&past), end - 45_000),
        "Answering automatically in 45 s"
    );
    let broken = RequestProgress {
        ends_at: Some("2026-02-31T00:00:00Z".to_string()),
        ..Default::default()
    };
    assert_eq!(deadline_label(Some(&broken), 0), "");
    assert_eq!(deadline_label(Some(&RequestProgress::default()), 0), "");
}

#[test]
fn question_title_and_body_split_first_paragraph() {
    let question = |header: Option<&str>, text: &str| UserInputQuestion {
        header: header.map(str::to_string),
        question: text.to_string(),
        ..Default::default()
    };
    let q = question(Some("Layout"), "  Pick one?  \n\nGrid or list.\n\nMore.");
    assert_eq!(question_title(&q), "Pick one?");
    assert_eq!(question_body(&q), "Grid or list.\n\nMore.");
    // No second paragraph: empty body, title is the whole text.
    let q = question(None, "Only this?");
    assert_eq!(question_title(&q), "Only this?");
    assert_eq!(question_body(&q), "");
    // Empty text falls back to the header, then to "Question".
    assert_eq!(
        question_title(&question(Some("Scope"), " \n\nbody")),
        "Scope"
    );
    assert_eq!(question_title(&question(None, "")), "Question");
    // The cap counts chars, not bytes.
    let long = question(None, &"é".repeat(TITLE_CAP + 50));
    assert_eq!(question_title(&long).chars().count(), TITLE_CAP);
}

#[test]
fn clamped_well_diff_budget_marks_and_labels() {
    let well = |kind: &'static str, lines: usize, marks: Vec<String>| CardWell {
        kind,
        lines: (0..lines).map(|i| format!("line {i}")).collect(),
        marks,
        file: String::new(),
        dir: String::new(),
        added: 0,
        removed: 0,
    };
    // Diffs clamp at DIFF_CLAMP, commands at COMMAND_CLAMP.
    let diff = well("diff", DIFF_CLAMP + 2, vec!["+".to_string()]);
    let (lines, label) = clamped_well(&diff, WellState::Closed);
    assert_eq!(lines.len(), DIFF_CLAMP);
    assert_eq!(label, format!("Show all {} lines", DIFF_CLAMP + 2));
    // A supplied mark wins; missing diff marks stay blank
    // rather than borrowing the command gutter.
    assert_eq!(lines[0].mark, "+");
    assert_eq!(lines[1].mark, "");
    let (lines, label) = clamped_well(&diff, WellState::Open);
    assert_eq!(lines.len(), DIFF_CLAMP + 2);
    assert_eq!(label, "Show less");
    // Exactly at budget: no expand label in either state.
    let exact = well("command", COMMAND_CLAMP, Vec::new());
    for state in [WellState::Closed, WellState::Open] {
        let (lines, label) = clamped_well(&exact, state);
        assert_eq!(lines.len(), COMMAND_CLAMP);
        assert_eq!(label, "");
    }
    // Command gutter: `$` first, `&&` after, unless marked.
    let command = well("command", 3, vec![String::new(), "*".to_string()]);
    let (lines, _) = clamped_well(&command, WellState::Closed);
    let marks: Vec<&str> = lines.iter().map(|line| line.mark.as_str()).collect();
    assert_eq!(marks, ["", "*", "&&"]);
    let plain = well("command", 2, Vec::new());
    let (lines, _) = clamped_well(&plain, WellState::Closed);
    assert_eq!(lines[0].mark, "$");
    assert_eq!(lines[1].mark, "&&");
}

#[test]
fn callback_port_and_fallback_classification() {
    let progress = |callback: Option<serde_json::Value>| RequestProgress {
        callback,
        ..Default::default()
    };
    assert_eq!(
        callback_port(&progress(Some(serde_json::json!({"port": 4317})))),
        Some(4317)
    );
    // No callback, no port, a zero/string/negative port: the
    // page has no loopback return to catch.
    for callback in [
        None,
        Some(serde_json::json!({})),
        Some(serde_json::json!({"port": 0})),
        Some(serde_json::json!({"port": "4317"})),
        Some(serde_json::json!({"port": -1})),
        Some(serde_json::json!(4317)),
    ] {
        assert_eq!(callback_port(&progress(callback)), None);
    }
    assert_eq!(
        fallback_for_error("listen tcp 127.0.0.1:4317: address already IN USE"),
        CallbackFallback::Busy
    );
    assert_eq!(
        fallback_for_error("the other machine went away"),
        CallbackFallback::Unreachable
    );
    assert_eq!(fallback_for_error(""), CallbackFallback::Unreachable);
}

#[test]
fn stack_kind_words_and_blocking_by_tool() {
    let kind = |tool: &str| {
        let item = approval(tool, serde_json::json!({}));
        (item.kind_word(), item.blocking(), item.id().to_string())
    };
    assert_eq!(kind("Bash"), ("approval", false, "a1".to_string()));
    assert_eq!(kind("koko_visual_answer").0, "visual");
    assert!(kind("koko_visual_answer").1, "visual replaces composer");
    // Proposal tools read coordinator even when the card kind
    // alone would not (koko_git).
    assert_eq!(kind("koko_git").0, "coordinator");
    assert_eq!(kind("koko_coordinator_notes").0, "coordinator");
    assert_eq!(kind("ui_confirm"), ("form", true, "a1".to_string()));
    assert_eq!(kind("ui_input").0, "form");
    assert_eq!(kind("koko_request_secret"), ("secret", true, "a1".into()));
    assert_eq!(kind("koko_askpass").0, "secret");
    assert_eq!(kind("koko_request_login"), ("login", false, "a1".into()));
    assert_eq!(kind("koko_request_permission").0, "permission");
    assert!(!kind("koko_request_permission").1);
    assert_eq!(kind("koko_request_pick"), ("pick", true, "a1".into()));
    // Async questions never block the composer.
    let async_item = StackItem::Async(Box::new(AsyncQuestionRequest {
        id: "async-1".to_string(),
        ..Default::default()
    }));
    assert_eq!(async_item.kind_word(), "async");
    assert!(!async_item.blocking());
    assert_eq!(async_item.id(), "async-1");
}

#[test]
fn card_height_estimate_grows_with_each_region() {
    // Start from a real card, then blank every region the
    // estimate reads: padding + title row + hints footer only.
    let ui = RequestsUi::default();
    let item = approval("Bash", serde_json::json!({"command": "ls"}));
    let mut empty = card_view(&ui, &item, "claude-code", "", 0, PrivacyMask::default());
    empty.meta.clear();
    empty.body.clear();
    empty.body_hint.clear();
    empty.well_kind.clear();
    empty.well_lines.clear();
    empty.well_file.clear();
    empty.well_expand_label.clear();
    empty.progress_phase.clear();
    empty.progress_url.clear();
    empty.progress_code.clear();
    empty.progress_error.clear();
    let options: Vec<_> = empty.options.iter().take(2).cloned().collect();
    assert_eq!(options.len(), 2);
    empty.options.clear();
    empty.primary_label.clear();
    empty.secondary_label.clear();
    empty.error.clear();
    empty.decline_open = false;
    assert_eq!(card_height_estimate(&empty), 62.0);

    let mut card = empty.clone();
    card.meta = "Claude \u{b7} now".to_string();
    card.body = "short".to_string();
    let with_meta_body = card_height_estimate(&card);
    assert!(with_meta_body > 62.0 + 28.0, "{with_meta_body}");
    // A long body clamps instead of growing without bound.
    card.body = "x".repeat(100_000);
    let clamped = card_height_estimate(&card);
    card.body = "x".repeat(20_000);
    assert_eq!(card_height_estimate(&card), clamped);

    // Options, well, progress, actions and error each add.
    let mut full = empty;
    full.well_kind = "diff".to_string();
    full.well_file = "main.rs".to_string();
    full.well_expand_label = "Show all 9 lines".to_string();
    full.progress_phase = "waiting".to_string();
    full.primary_label = "Run".to_string();
    full.error = "failed".to_string();
    full.well_lines = (0..3)
        .map(|i| RequestWellLine {
            text: format!("line {i}"),
            mark: "+".to_string(),
        })
        .collect();
    full.options = options;
    let height = card_height_estimate(&full);
    // 62 + well 26+19+3*17+24 + progress 70 + options 10+72+4
    // + actions 40 + error 26.
    assert_eq!(height, 62.0 + 120.0 + 70.0 + 86.0 + 40.0 + 26.0);
    // The decline field only counts while options render.
    full.decline_open = true;
    assert_eq!(card_height_estimate(&full), height + 27.0);
    full.options.clear();
    assert_eq!(card_height_estimate(&full), height - 86.0);
}

fn git_proposal(input: serde_json::Value) -> ProposalCard {
    let StackItem::Approval(request) = approval("koko_git", input) else {
        panic!("approval");
    };
    build_proposal(&request).expect("git proposal")
}

#[test]
fn git_proposal_push_defaults_remote_and_clamps_ahead() {
    let card = git_proposal(serde_json::json!({
        "action": "push", "branch": "feat/x", "ahead": 1
    }));
    assert_eq!(card.title, "Push feat/x?");
    assert_eq!(card.detail, "1 commit to send to origin.");
    assert_eq!(card.accept_label, "Push");
    // A corrupt ahead count saturates instead of wrapping small.
    let card = git_proposal(serde_json::json!({
        "action": "push", "branch": "feat/x", "remote": "upstream",
        "ahead": 9_999_999_999_u64
    }));
    assert_eq!(
        card.detail,
        format!("{} commits to send to upstream.", u32::MAX)
    );
    // Wrong-typed fields read as absent, not a panic.
    let card = git_proposal(serde_json::json!({
        "action": "push", "branch": 7, "ahead": "many"
    }));
    assert_eq!(card.detail, "0 commits to send to origin.");
}

#[test]
fn git_proposal_merge_squash_defaults_on() {
    let card = git_proposal(serde_json::json!({
        "action": "merge", "number": 12, "title": "Fix parser"
    }));
    assert_eq!(card.title, "Squash-merge PR #12?");
    assert_eq!(card.detail, "Fix parser");
    assert_eq!(card.accept_label, "Merge PR");
    let card = git_proposal(serde_json::json!({
        "action": "merge", "number": 12, "title": "Fix parser",
        "squash": false
    }));
    assert_eq!(card.title, "Merge PR #12?");
    // Missing number reads 0; the card names no invented PR.
    let card = git_proposal(serde_json::json!({"action": "merge"}));
    assert_eq!(card.title, "Squash-merge this pull request?");
}

#[test]
fn git_proposal_unknown_action_opens_a_pull_request() {
    // The daemon's open-PR spelling (and anything unrecognized)
    // falls through to the open-PR card with its base named.
    let card = git_proposal(serde_json::json!({
        "action": "open_pr", "branch": "feat/x", "base": "main",
        "ahead": 3, "title": "Fix parser"
    }));
    assert_eq!(card.title, "Push feat/x and open a pull request?");
    assert_eq!(card.detail, "3 commits ahead of main on origin.");
    assert_eq!(card.accept_label, "Push and open PR");
    let card = git_proposal(serde_json::json!({"branch": "feat/x"}));
    assert_eq!(card.detail, "0 commits to send to origin.");
    // Non-git tools build no proposal at all.
    let StackItem::Approval(request) = approval("Bash", serde_json::json!({})) else {
        panic!("approval");
    };
    assert!(build_proposal(&request).is_none());
}

#[test]
fn proposal_change_paths_fold_canonical() {
    let item = approval(
        "koko_coordinator_settings",
        serde_json::json!({
            "changes": [
                {"path": " lead_autonomy ", "label": " Before ",
                 "old": " Act ", "new": " Propose large "},
                {"path": "lead_autonomy", "label": "Twin"},
                {"path": "  ", "label": "Blank"},
                {"label": "Missing"},
                {"path": "role_defaults.review", "label": "Reviewer"}
            ]
        }),
    );
    let StackItem::Approval(request) = &item else {
        panic!("approval");
    };
    let card = build_proposal(request).expect("proposal");
    // Padded/blank/repeated paths twin or name nothing:
    // one canonical row each, first mention wins.
    assert_eq!(card.changes.len(), 2);
    assert_eq!(card.changes[0].path, "lead_autonomy");
    assert_eq!(card.changes[0].label, "Before");
    assert_eq!(card.changes[0].old_label, "Act");
    assert_eq!(card.changes[0].new_label, "Propose large");
    assert_eq!(
        card.accepted_paths(),
        vec!["lead_autonomy", "role_defaults.review"]
    );
    assert_eq!(card.current_accept_label(), "Apply 2 changes");
}

#[test]
fn git_proposal_padded_action_and_refs_fold_canonical() {
    // A padded action word fell through to the open-PR card.
    let card = git_proposal(serde_json::json!({
        "action": " push ", "branch": " feat/x ", "remote": "  ",
        "ahead": 1
    }));
    assert_eq!(card.title, "Push feat/x?");
    assert_eq!(card.detail, "1 commit to send to origin.");
    assert_eq!(card.accept_label, "Push");
    let card = git_proposal(serde_json::json!({
        "action": " merge ", "number": 12, "title": " Fix parser "
    }));
    assert_eq!(card.title, "Squash-merge PR #12?");
    assert_eq!(card.detail, "Fix parser");
}

#[test]
fn panel_test_id_and_hint_line_name_each_card_kind() {
    assert_eq!(panel_test_id("question"), "question-panel");
    assert_eq!(panel_test_id("form"), "question-panel");
    assert_eq!(panel_test_id("async"), "question-panel");
    assert_eq!(panel_test_id("login"), "login-panel");
    assert_eq!(panel_test_id("permission"), "permission-panel");
    assert_eq!(panel_test_id("secret"), "secret-panel");
    assert_eq!(panel_test_id("coordinator"), "coordinator-panel");
    assert_eq!(panel_test_id("visual"), "visual-answer-bar");
    assert_eq!(panel_test_id("approval"), "approval-panel");
    assert_eq!(panel_test_id("something-new"), "approval-panel");
    assert_eq!(hint_line(SendState::Sending), "Sending your choice…");
    assert!(hint_line(SendState::Idle).contains("to choose"));
}

#[test]
fn stack_kind_and_blocking_by_tool_family() {
    let kind = |tool: &str| approval(tool, serde_json::json!({})).kind_word();
    assert_eq!(kind("koko_visual_answer"), "visual");
    assert_eq!(kind("koko_coordinator_brief"), "coordinator");
    assert_eq!(kind("koko_git"), "coordinator");
    assert_eq!(kind("koko_ask_user"), "question");
    assert_eq!(kind("ui_confirm"), "form");
    assert_eq!(kind("ui_input"), "form");
    assert_eq!(kind("koko_request_secret"), "secret");
    assert_eq!(kind("koko_askpass"), "secret");
    assert_eq!(kind("koko_request_login"), "login");
    assert_eq!(kind("koko_request_permission"), "permission");
    assert_eq!(kind("koko_request_pick"), "pick");
    assert_eq!(kind("Bash"), "approval");
    assert_eq!(kind("some_future_tool"), "approval");
    assert_eq!(kind(""), "approval");

    // The visual-answer bar replaces the composer even though
    // its card kind is not in the blocking set; async questions
    // never block.
    assert!(approval("koko_visual_answer", serde_json::json!({})).blocking());
    assert!(approval("koko_ask_user", serde_json::json!({})).blocking());
    assert!(!approval("Bash", serde_json::json!({"command": "ls"})).blocking());
    let async_item = StackItem::Async(Box::new(AsyncQuestionRequest {
        id: "q-async".to_string(),
        questions: Vec::new(),
    }));
    assert_eq!(async_item.id(), "q-async");
    assert_eq!(async_item.kind_word(), "async");
    assert!(!async_item.blocking());
}

#[test]
fn ensure_active_clears_card_state_and_snapshots_typed_answers() {
    let question_item = StackItem::Approval(Box::new(ApprovalRequest {
        id: "q1".to_string(),
        thread_id: "t1".to_string(),
        tool_name: "koko_ask_user".to_string(),
        questions: vec![UserInputQuestion {
            id: "layout".to_string(),
            question: "Layout?".to_string(),
            options: vec![UserInputOption {
                label: "Grid".to_string(),
                ..Default::default()
            }],
            allow_custom: true,
            ..Default::default()
        }],
        ..Default::default()
    }));
    let mut ui = RequestsUi::default();
    ui.ensure_active(Some(&question_item));
    assert_eq!(ui.active_id, "q1");
    // Type an answer, plus card-local state that must not leak
    // into the next card.
    let state = ui.question.as_mut().expect("question state");
    state.custom[0] = "  two columns  ".to_string();
    state.touched[0] = true;
    ui.cursor = 3;
    ui.secret_value = "hunter2".to_string();
    ui.secret_revealed = true;
    ui.code_text = "123456".to_string();
    ui.decline_open = true;
    ui.decline_note = "no".to_string();
    ui.error = "boom".to_string();

    // Same card again: a no-op, typed state survives.
    ui.ensure_active(Some(&question_item));
    assert_eq!(ui.secret_value, "hunter2");
    assert!(ui.expired.is_empty());

    // The card leaves unanswered: typed words snapshot for
    // restore, everything card-local clears.
    ui.ensure_active(None);
    assert_eq!(ui.active_id, "");
    assert_eq!(ui.cursor, 0);
    assert!(ui.secret_value.is_empty() && !ui.secret_revealed);
    assert!(ui.code_text.is_empty());
    assert!(!ui.decline_open && ui.decline_note.is_empty());
    assert!(ui.error.is_empty());
    assert!(ui.question.is_none());
    assert_eq!(ui.expired.len(), 1);
    assert_eq!(ui.expired[0].key, "q1");
    assert_eq!(ui.expired[0].thread_id, "t1");
    assert_eq!(ui.expired[0].lines.len(), 1);
    assert!(ui.expired[0].lines[0].contains("two columns"));

    // Re-activating and leaving again replaces the snapshot
    // instead of stacking a second copy.
    ui.ensure_active(Some(&question_item));
    let state = ui.question.as_mut().expect("question state");
    state.custom[0] = "rows".to_string();
    state.touched[0] = true;
    ui.ensure_active(None);
    assert_eq!(ui.expired.len(), 1);
    assert!(ui.expired[0].lines[0].contains("rows"));
}

#[test]
fn form_questions_fallback_parses_malformed_native_input() {
    let request = |tool: &str, input: serde_json::Value| ApprovalRequest {
        id: "f1".to_string(),
        tool_name: tool.to_string(),
        input,
        ..Default::default()
    };
    // Options mix bare strings, label objects, and junk rows;
    // junk is dropped, order kept. Text falls through the
    // question/message/prompt/title keys in order.
    let questions = form_questions(&request(
        "ui_select",
        serde_json::json!({
            "message": "Pick a colour",
            "options": ["Red", {"label": "Blue"}, 42, {"name": "Green"}, null],
        }),
    ));
    assert_eq!(questions.len(), 1);
    assert_eq!(questions[0].id, "f1");
    assert_eq!(questions[0].question, "Pick a colour");
    let labels: Vec<&str> = questions[0]
        .options
        .iter()
        .map(|option| option.label.as_str())
        .collect();
    assert_eq!(labels, ["Red", "Blue"]);
    assert!(!questions[0].allow_custom, "select is not a text form");

    // Text forms allow custom answers; a non-string question
    // and non-array options degrade to empty, not a panic.
    let questions = form_questions(&request(
        "ui_input",
        serde_json::json!({ "question": 7, "title": "Name?", "options": "Red" }),
    ));
    assert_eq!(questions[0].question, "Name?");
    assert!(questions[0].options.is_empty());
    assert!(questions[0].allow_custom);

    // Normalized questions win over the native input entirely.
    let mut normalized = request("ui_select", serde_json::json!({"message": "native"}));
    normalized.questions = vec![UserInputQuestion {
        id: "n1".to_string(),
        question: "Normalized?".to_string(),
        ..Default::default()
    }];
    let questions = form_questions(&normalized);
    assert_eq!(questions.len(), 1);
    assert_eq!(questions[0].question, "Normalized?");
}

#[test]
fn question_choose_past_custom_row_opens_nothing() {
    // The custom row is exactly `options.len()` and only when
    // the question allows it; a bogus index past it (digit 9
    // on a two-option card) names no row and must not open
    // the custom field or strand the cursor.
    let koko_with = |allow_custom: bool| {
        let mut koko = Koko::default();
        let mut state = crate::TranscriptState::new("t1");
        state.pending_approvals.push(ApprovalRequest {
            id: "q1".to_string(),
            thread_id: "t1".to_string(),
            tool_name: "koko_ask_user".to_string(),
            questions: vec![UserInputQuestion {
                id: "layout".to_string(),
                question: "Layout?".to_string(),
                options: vec![
                    UserInputOption {
                        label: "Grid".to_string(),
                        ..Default::default()
                    },
                    UserInputOption {
                        label: "List".to_string(),
                        ..Default::default()
                    },
                ],
                allow_custom,
                ..Default::default()
            }],
            ..Default::default()
        });
        koko.transcript = Some(state);
        koko.requests_sync();
        koko
    };
    let store = Store::default();

    // No custom row: index == len is already bogus.
    let mut koko = koko_with(false);
    koko.requests_choose(&store, 2);
    koko.requests_choose(&store, 8);
    let state = koko.requests.question.as_ref().unwrap();
    assert!(!state.custom_open);
    assert_eq!(state.cursor, 0);
    assert_eq!(koko.requests.cursor, 0);
    // The single-select pre-pick is untouched by bogus rows.
    assert_eq!(state.picked[0], ["Grid"]);

    // Custom allowed: the custom row opens it, past it does not.
    let mut koko = koko_with(true);
    koko.requests_choose(&store, 8);
    let state = koko.requests.question.as_ref().unwrap();
    assert!(!state.custom_open, "past the custom row is bogus");
    assert_eq!(state.cursor, 0);
    koko.requests_choose(&store, 2);
    let state = koko.requests.question.as_ref().unwrap();
    assert!(state.custom_open);
    assert_eq!(state.cursor, 2);
}

#[test]
fn async_choose_past_custom_row_opens_nothing() {
    let mut koko = Koko::default();
    let mut state = crate::TranscriptState::new("t1");
    state
        .pending_questions
        .push(koko_protocol::requests::AsyncQuestionRequest {
            id: "a1".to_string(),
            questions: vec![koko_protocol::requests::AsyncQuestion {
                title: "Layout?".to_string(),
                options: vec!["Grid".to_string(), "List".to_string()],
            }],
        });
    koko.transcript = Some(state);
    koko.requests_sync();
    let store = Store::default();
    koko.requests_choose(&store, 8);
    assert!(!koko.requests.async_custom_open);
    assert_eq!(koko.requests.cursor, 0);
    // The custom row itself (options.len()) still opens.
    koko.requests_choose(&store, 2);
    assert!(koko.requests.async_custom_open);
    assert_eq!(koko.requests.cursor, 2);
}
