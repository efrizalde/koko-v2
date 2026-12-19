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
