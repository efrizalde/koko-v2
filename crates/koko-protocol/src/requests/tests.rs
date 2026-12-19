use super::*;

fn question(id: &str, multi: bool, custom: bool) -> UserInputQuestion {
    UserInputQuestion {
        id: id.into(),
        question: id.into(),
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
        multi_select: multi,
        allow_custom: custom,
        ..Default::default()
    }
}

#[test]
fn respond_params_flatten_the_decision() {
    let params = ApprovalsRespondParams {
        approval_id: "a1".into(),
        decision: ApprovalDecision::Deny {
            reason: Some("Use staging.".into()),
        },
    };
    let value = serde_json::to_value(&params).unwrap();
    assert_eq!(value["approval_id"], "a1");
    assert_eq!(value["decision"], "deny");
    assert_eq!(value["reason"], "Use staging.");

    let params = ApprovalsRespondParams {
        approval_id: "a1".into(),
        decision: ApprovalDecision::Submit {
            response: normalized_submit(&[UserInputAnswer {
                id: "Layout?".into(),
                answers: vec!["Grid".into()],
                attachments: Vec::new(),
            }]),
        },
    };
    let value = serde_json::to_value(&params).unwrap();
    assert_eq!(value["decision"], "submit");
    assert_eq!(value["response"]["koko_answers"][0]["answers"][0], "Grid");
}

#[test]
fn answers_validate_like_the_daemon() {
    let questions = vec![question("Layout?", false, false)];
    let ok = vec![UserInputAnswer {
        id: "Layout?".into(),
        answers: vec!["Grid".into()],
        attachments: Vec::new(),
    }];
    assert_eq!(validate_answers(&questions, &ok), None);

    let unknown = vec![UserInputAnswer {
        id: "Layout?".into(),
        answers: vec!["Masonry".into()],
        attachments: Vec::new(),
    }];
    assert!(validate_answers(&questions, &unknown).is_some());

    let two = vec![UserInputAnswer {
        id: "Layout?".into(),
        answers: vec!["Grid".into(), "List".into()],
        attachments: Vec::new(),
    }];
    assert!(validate_answers(&questions, &two).is_some());

    let custom = vec![question("Layout?", false, true)];
    assert_eq!(validate_answers(&custom, &unknown), None);
}

#[test]
fn progress_decodes_with_unknowns() {
    let progress: RequestProgress = serde_json::from_value(serde_json::json!({
        "approval_id": "a1",
        "thread_id": "t1",
        "kind": "login",
        "phase": "paste_code",
        "user_code": "123456",
        "updated_at": "2026-12-10T00:00:00Z"
    }))
    .unwrap();
    assert_eq!(progress.kind, RequestKind::Login);
    assert_eq!(progress.phase, RequestPhase::PasteCode);
}

#[test]
fn single_choice_may_carry_a_note() {
    let questions = vec![question("Layout?", false, true)];
    let noted = vec![UserInputAnswer {
        id: "Layout?".into(),
        answers: vec!["Grid".into(), "denser on mobile".into()],
        attachments: Vec::new(),
    }];
    assert_eq!(validate_answers(&questions, &noted), None);

    // Note-first and exact (no custom) questions stay invalid.
    let reversed = vec![UserInputAnswer {
        id: "Layout?".into(),
        answers: vec!["denser on mobile".into(), "Grid".into()],
        attachments: Vec::new(),
    }];
    assert!(validate_answers(&questions, &reversed).is_some());
    let exact = vec![question("Layout?", false, false)];
    assert!(validate_answers(&exact, &noted).is_some());
}

#[test]
fn progress_preserves_terminal_problem_and_callback() {
    let progress: RequestProgress = serde_json::from_value(serde_json::json!({
        "approval_id": "a1",
        "thread_id": "t1",
        "kind": "login",
        "phase": "waiting",
        "terminal": {"id": "term1"},
        "problem": {"kind": "offline"},
        "callback": {"port": 4317, "path": "/callback"},
        "updated_at": "2026-12-19T00:00:00Z"
    }))
    .unwrap();
    assert_eq!(progress.terminal.unwrap()["id"], "term1");
    assert_eq!(progress.problem.unwrap()["kind"], "offline");
    assert_eq!(progress.callback.unwrap()["port"], 4317);
}

fn approval(tool: &str, input: Value, summary: &str) -> ApprovalRequest {
    ApprovalRequest {
        id: "a1".into(),
        tool_name: tool.into(),
        input,
        summary: summary.into(),
        ..Default::default()
    }
}

#[test]
fn only_the_exact_plan_approval_form_counts() {
    let exit = |options: Value| {
        approval(
            "AskUserQuestion",
            serde_json::json!({
                "questions": [{ "question": "Proceed?", "options": [{ "label": "Proceed" }, { "label": "Refine" }] }],
                "koko_plan_exit": { "approve_option_id": "proceed", "options": options }
            }),
            "Proceed?",
        )
    };
    let answer = |value: Value| ApprovalDecision::Submit {
        response: serde_json::json!({ "answers": { "Proceed?": value } }),
    };
    let good = exit(
        serde_json::json!([{ "id": "proceed", "label": "Proceed" }, { "id": "refine", "label": "Refine" }]),
    );
    assert!(is_plan_approval(&good, &answer("Proceed".into())));
    assert!(is_plan_approval(&good, &answer("proceed".into())));
    assert!(
        !is_plan_approval(&good, &answer("Refine".into())),
        "refining keeps Plan"
    );
    assert!(
        !is_plan_approval(
            &good,
            &answer(serde_json::json!(["Proceed", "but smaller"]))
        ),
        "a note beside the approval is not the exact form"
    );
    assert!(!is_plan_approval(
        &good,
        &ApprovalDecision::Deny { reason: None }
    ));
    // Normalized answers (what this client sends) count too, alone.
    let normalized = ApprovalDecision::Submit {
        response: normalized_submit(&[UserInputAnswer {
            id: "Proceed?".into(),
            answers: vec!["Proceed".into()],
            attachments: Vec::new(),
        }]),
    };
    assert!(is_plan_approval(&good, &normalized));
    let noted = ApprovalDecision::Submit {
        response: normalized_submit(&[UserInputAnswer {
            id: "Proceed?".into(),
            answers: vec!["Proceed".into(), "but smaller".into()],
            attachments: Vec::new(),
        }]),
    };
    assert!(!is_plan_approval(&good, &noted));
    let duplicate = exit(
        serde_json::json!([{ "id": "proceed", "label": "Proceed" }, { "id": "proceed", "label": "Refine" }]),
    );
    assert!(!is_plan_approval(&duplicate, &answer("Proceed".into())));
    assert!(plan_exit_form(&duplicate).is_none());
    let unmarked = approval(
        "AskUserQuestion",
        serde_json::json!({ "questions": [] }),
        "",
    );
    assert!(!is_plan_approval(&unmarked, &answer("Proceed".into())));
    let plan_card = approval(
        "ExitPlanMode",
        serde_json::json!({ "plan": "1. Do it" }),
        "",
    );
    assert!(is_plan_approval(&plan_card, &ApprovalDecision::AllowOnce));
    assert!(!is_plan_approval(
        &plan_card,
        &ApprovalDecision::Deny {
            reason: Some("Refine".into())
        }
    ));
}

#[test]
fn consent_floor_and_catastrophic_target_are_exact() {
    let consent = approval(
        COMPUTER_CONSENT_TOOL,
        serde_json::json!({"app": "Safari"}),
        "",
    );
    assert!(is_computer_consent(&consent));
    assert_eq!(answer_floor_ms(&consent), 750);
    let bash = approval("Bash", serde_json::json!({"command": "ls"}), "bash: ls");
    assert_eq!(answer_floor_ms(&bash), 0);
    assert_eq!(catastrophic_delete_target(&bash), None);

    let reason = catastrophic_confirmation_reason("/srv/data");
    let card = approval(
        "Bash",
        serde_json::json!({"command": "rm -rf /srv/data"}),
        &reason,
    );
    assert_eq!(catastrophic_delete_target(&card), Some("/srv/data"));
    let lookalike = approval(
        "Bash",
        serde_json::json!({"command": "rm -rf /tmp/x"}),
        "This command recursively deletes /tmp/x. Be careful.",
    );
    assert_eq!(catastrophic_delete_target(&lookalike), None);
}

#[test]
fn expired_question_needs_restart_deny_and_questions() {
    let mut request = approval("AskUserQuestion", serde_json::json!({}), "");
    request.questions = vec![question("Layout?", false, true)];
    let restarted = ApprovalDecision::Deny {
        reason: Some("daemon restarted".into()),
    };
    assert!(expired_question(&request, Some(&restarted)));
    assert!(!expired_question(
        &request,
        Some(&ApprovalDecision::Deny { reason: None })
    ));
    assert!(!expired_question(&request, None));
    let plain = approval("Bash", serde_json::json!({}), "");
    assert!(!expired_question(&plain, Some(&restarted)));
}

#[test]
fn user_input_tool_names_match_exactly() {
    for name in USER_INPUT_TOOLS {
        assert!(is_user_input_tool(name), "{name}");
    }
    // Approvals and near-misses stay approvals: matching is
    // exact and case-sensitive, never prefix/substring.
    for name in [
        "Bash",
        "Edit",
        "",
        "askuserquestion",
        "AskUserQuestion ",
        " AskUserQuestion",
        "koko_request_secret_v2",
        "koko_request",
        "ui",
        "mcp_elicitation_form",
    ] {
        assert!(!is_user_input_tool(name), "{name}");
    }
    // No duplicates in the table.
    let mut sorted = USER_INPUT_TOOLS.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), USER_INPUT_TOOLS.len());
}
