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
