use super::*;
use koko_protocol::requests::UserInputOption;
use koko_protocol::requests::UserInputQuestion;

fn request(tool: &str, input: Value) -> ApprovalRequest {
    ApprovalRequest {
        id: "a1".into(),
        tool_name: tool.into(),
        input,
        summary: "bash: git status".into(),
        ..Default::default()
    }
}

#[test]
fn bash_card_has_reference_rows() {
    let card = approval_card(
        &request(
            "Bash",
            serde_json::json!({"command": "git status && git diff"}),
        ),
        "claude-code",
        "/home/test/project",
    );
    assert_eq!(card.title, "Run this command?");
    assert_eq!(card.options[0].label, "Run once");
    assert_eq!(
        card.options.last().unwrap().label,
        "Decline and tell Claude what to do instead"
    );
    assert_eq!(card.well.lines, vec!["git status", "git diff"]);
    assert!(card.reason_forwards);
    assert_eq!(card.chip, "project");
}

#[test]
fn edit_card_builds_diff_well() {
    let card = approval_card(
        &request(
            "Edit",
            serde_json::json!({
                "file_path": "src/main.rs",
                "old_string": "a\nb\nc",
                "new_string": "a\nx\nc"
            }),
        ),
        "codex",
        "",
    );
    assert_eq!(card.title, "Apply this edit?");
    assert_eq!(card.well.file, "main.rs");
    assert_eq!(card.well.added, 1);
    assert_eq!(card.well.removed, 1);
    assert_eq!(card.options[1].label, "Allow edits for this session");
    assert!(!card.reason_forwards);
}

#[test]
fn acp_shows_generic_session_row() {
    let card = approval_card(
        &request("execute", serde_json::json!({"command": "ls"})),
        "acp",
        "/home/test/workspace/koko-v2-work/seed-projects/alpha",
    );
    assert_eq!(card.options.len(), 3);
    assert_eq!(card.options[1].label, "Allow this for this session");
    assert_eq!(card.chip, "…o-v2-work/seed-projects/alpha");
}

#[test]
fn question_state_steps_and_validates() {
    let questions = vec![
        UserInputQuestion {
            id: "Layout?".into(),
            question: "Layout?".into(),
            options: vec![
                UserInputOption {
                    label: "Grid".into(),
                    ..Default::default()
                },
                UserInputOption {
                    label: "List".into(),
                    ..Default::default()
                },
            ],
            allow_custom: true,
            ..Default::default()
        },
        UserInputQuestion {
            id: "Scope?".into(),
            question: "Scope?".into(),
            multi_select: true,
            options: vec![UserInputOption {
                label: "Workspace".into(),
                ..Default::default()
            }],
            ..Default::default()
        },
    ];
    let mut state = QuestionState::new(&questions);
    assert_eq!(state.primary_label(&questions), "Next");
    assert!(state.can_advance(&questions));
    state.step = 1;
    assert_eq!(state.primary_label(&questions), "Review");
    assert!(!state.can_advance(&questions));
    state.picked[1] = vec!["Workspace".into()];
    assert!(state.can_advance(&questions));
    let answers = state.answers(&questions).unwrap();
    assert_eq!(answers[0].answers, vec!["Grid"]);
    assert_eq!(answers[1].answers, vec!["Workspace"]);
}

#[test]
fn record_copy_matches_reference() {
    let req = request("Bash", serde_json::json!({}));
    assert_eq!(
        record_text(&req, None, ApprovalOrigin::Manual, None),
        "Waiting to approve bash: git status"
    );
    assert_eq!(
        record_text(
            &req,
            Some(&ApprovalDecision::AllowOnce),
            ApprovalOrigin::FullAccess,
            None,
        ),
        "Allowed by Full access — bash: git status"
    );
    assert_eq!(
        record_text(
            &req,
            Some(&ApprovalDecision::Deny {
                reason: Some("no".into())
            }),
            ApprovalOrigin::Manual,
            None
        ),
        "Declined bash: git status"
    );
}

#[test]
fn single_choice_custom_text_becomes_a_note() {
    let questions = vec![UserInputQuestion {
        id: "Layout?".into(),
        question: "Layout?".into(),
        options: vec![UserInputOption {
            label: "Grid".into(),
            ..Default::default()
        }],
        allow_custom: true,
        ..Default::default()
    }];
    let mut state = QuestionState::new(&questions);
    state.custom[0] = "denser on mobile".into();
    let answers = state.answers(&questions).unwrap();
    assert_eq!(answers[0].answers, vec!["Grid", "denser on mobile"]);
}

#[test]
fn computer_consent_card_rows_and_floor() {
    let background = approval_card(
        &request(
            "koko_computer_use",
            serde_json::json!({"app": "Safari", "mode": "background"}),
        ),
        "claude-code",
        "",
    );
    let labels: Vec<&str> = background
        .options
        .iter()
        .map(|o| o.label.as_str())
        .collect();
    assert_eq!(
        labels,
        vec![
            "Allow for this turn",
            "Allow for this session",
            "Always allow Safari in the background",
            "Decline and tell Claude what to do instead"
        ]
    );
    assert_eq!(background.title, "Let this chat use Safari?");
    assert_eq!(background.chip, "Computer use");
    assert!(background.reason_forwards);
    assert_eq!(
        background.options[2].decision,
        ApprovalDecision::Submit {
            response: serde_json::json!({ "scope": "always" })
        }
    );
    let foreground = approval_card(
        &request(
            "koko_computer_use",
            serde_json::json!({"app": "Safari", "mode": "foreground"}),
        ),
        "claude-code",
        "",
    );
    assert_eq!(
        foreground.options.len(),
        3,
        "no Always row in the foreground"
    );
    assert_eq!(
        foreground.title,
        "Let this chat take over your cursor in Safari?"
    );

    let consent = request("koko_computer_use", serde_json::json!({"app": "Safari"}));
    assert_eq!(answer_floor_remaining_ms(&consent, Some(1_000), 1_000), 750);
    assert_eq!(answer_floor_remaining_ms(&consent, Some(1_000), 1_749), 1);
    assert_eq!(answer_floor_remaining_ms(&consent, Some(1_000), 1_750), 0);
    assert_eq!(answer_floor_remaining_ms(&consent, None, 1_000), 0);
    let bash = request("Bash", serde_json::json!({"command": "ls"}));
    assert_eq!(answer_floor_remaining_ms(&bash, Some(1_000), 1_000), 0);
}

#[test]
fn catastrophic_delete_confirm_names_target_once_only() {
    let mut card_request = request("Bash", serde_json::json!({"command": "rm -rf /srv/data"}));
    card_request.summary = koko_protocol::requests::catastrophic_confirmation_reason("/srv/data");
    let card = approval_card(&card_request, "claude-code", "/work/app");
    assert_eq!(card.title, "Delete /srv/data recursively?");
    assert_eq!(card.meta, card_request.summary);
    let labels: Vec<&str> = card.options.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(
        labels,
        vec!["Delete once", "Decline and tell Claude what to do instead"],
        "no session row on a catastrophic confirm"
    );
    assert_eq!(card.well.kind, "command");
}

#[test]
fn plan_note_beside_approval_blocks_the_send() {
    let plan = request(
        "AskUserQuestion",
        serde_json::json!({
            "questions": [{ "question": "Proceed?", "options": [{ "label": "Proceed" }, { "label": "Refine" }] }],
            "koko_plan_exit": { "approve_option_id": "proceed", "options": [{ "id": "proceed", "label": "Proceed" }, { "id": "refine", "label": "Refine" }] }
        }),
    );
    let answers = |texts: Vec<&str>| {
        vec![UserInputAnswer {
            id: "Proceed?".into(),
            answers: texts.into_iter().map(str::to_string).collect(),
            attachments: Vec::new(),
        }]
    };
    assert!(!plan_note_blocks_approval(&plan, &answers(vec!["Proceed"])));
    assert!(plan_note_blocks_approval(
        &plan,
        &answers(vec!["Proceed", "but smaller"])
    ));
    assert!(!plan_note_blocks_approval(
        &plan,
        &answers(vec!["Refine", "smaller first"])
    ));
}

#[test]
fn expired_restore_keeps_only_touched_non_secret_answers() {
    let questions = vec![
        UserInputQuestion {
            id: "Layout?".into(),
            question: "Layout?\nPick one".into(),
            options: vec![UserInputOption {
                label: "Grid".into(),
                ..Default::default()
            }],
            allow_custom: true,
            ..Default::default()
        },
        UserInputQuestion {
            id: "Token?".into(),
            question: "Token?".into(),
            secret: true,
            allow_custom: true,
            ..Default::default()
        },
        UserInputQuestion {
            id: "Tone?".into(),
            question: "Tone?".into(),
            options: vec![UserInputOption {
                label: "Warm".into(),
                ..Default::default()
            }],
            ..Default::default()
        },
    ];
    let mut state = QuestionState::new(&questions);
    // Untouched pre-picks restore nothing.
    assert_eq!(
        question_restore_lines(&questions, &state),
        Vec::<String>::new()
    );
    state.touched[0] = true;
    state.custom[0] = "denser on mobile".into();
    state.touched[1] = true;
    state.custom[1] = "hunter2".into();
    let lines = question_restore_lines(&questions, &state);
    assert_eq!(
        lines,
        vec!["For \u{201c}Layout? Pick one\u{201d}: Grid, denser on mobile"]
    );
    // Merge appends after the draft and never duplicates a line.
    let merged = merge_restore_text("my draft  \n", &lines);
    assert_eq!(merged, format!("my draft\n\n{}", lines[0]));
    assert_eq!(merge_restore_text(&merged, &lines), merged);
    assert_eq!(merge_restore_text("", &lines), lines[0]);
}

#[test]
fn async_state_joined_custom_wins_and_incomplete_is_none() {
    use koko_protocol::requests::{AsyncQuestion, AsyncQuestionRequest};
    let request = AsyncQuestionRequest {
        id: "r1".into(),
        questions: vec![
            AsyncQuestion {
                title: "Ship?".into(),
                options: vec!["Yes".into(), "No".into()],
            },
            AsyncQuestion {
                title: "Note?".into(),
                options: vec![],
            },
        ],
    };
    let mut state = AsyncState::new(&request);
    assert_eq!(state.joined(&request), None);
    state.picked[0] = Some("Yes".into());
    assert_eq!(state.joined(&request), None, "second unanswered");
    state.custom[1] = "  later  ".into();
    assert_eq!(
        state.joined(&request),
        Some(vec!["Yes".to_string(), "later".to_string()])
    );
    // Custom text beats the pick; whitespace-only custom does not.
    state.custom[0] = "maybe".into();
    assert_eq!(state.joined(&request).unwrap()[0], "maybe");
    state.custom[0] = "   ".into();
    assert_eq!(state.joined(&request).unwrap()[0], "Yes");
    // Untouched answers never restore; touched ones collapse
    // the question title to one line.
    assert_eq!(
        async_restore_lines(&request, &state),
        [] as [std::string::String; 0]
    );
    state.touched[1] = true;
    assert_eq!(
        async_restore_lines(&request, &state),
        ["For \u{201c}Note?\u{201d}: later"]
    );
    assert_eq!(
        reply_in_chat_message("multi\n line\t question", "ans"),
        "For \u{201c}multi line question\u{201d}: ans"
    );
}

#[test]
fn question_state_answered_edges() {
    let questions = vec![UserInputQuestion {
        id: "q".into(),
        question: "Q?".into(),
        options: vec![],
        allow_custom: true,
        ..Default::default()
    }];
    let mut state = QuestionState::new(&questions);
    assert!(!state.answered(&questions, 0));
    assert!(!state.answered(&questions, 9), "out of range");
    assert_eq!(state.primary_label(&questions), "Send");
    state.custom[0] = "  ".into();
    assert!(!state.answered(&questions, 0), "whitespace is no answer");
    state.custom[0] = " typed ".into();
    assert!(state.answered(&questions, 0));
    state.sending = true;
    assert!(!state.can_advance(&questions));
    assert_eq!(state.primary_label(&questions), "Sending\u{2026}");
    // Review step with every question answered can send.
    state.sending = false;
    state.step = 1;
    assert!(state.can_advance(&questions));
    assert_eq!(state.primary_label(&questions), "Send");
}
