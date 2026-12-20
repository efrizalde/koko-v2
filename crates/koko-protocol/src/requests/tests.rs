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

#[test]
fn answers_attachment_limits_and_empty_text() {
    let attachment = || UserInputAttachment {
        kind: "file".into(),
        name: "a.txt".into(),
        ..Default::default()
    };
    let mut q = question("Attach?", false, true);
    q.attachments = true;
    q.options = Vec::new();
    let answer = |texts: Vec<&str>, count: usize| {
        vec![UserInputAnswer {
            id: "Attach?".into(),
            answers: texts.into_iter().map(str::to_string).collect(),
            attachments: (0..count).map(|_| attachment()).collect(),
        }]
    };
    // Attachment-only answers count; the cap is inclusive.
    assert_eq!(
        validate_answers(
            std::slice::from_ref(&q),
            &answer(vec![], MAX_ANSWER_ATTACHMENTS)
        ),
        None
    );
    assert!(
        validate_answers(
            std::slice::from_ref(&q),
            &answer(vec!["see file"], MAX_ANSWER_ATTACHMENTS + 1)
        )
        .is_some()
    );
    // Whitespace-only text is no text, with or without files.
    assert!(validate_answers(std::slice::from_ref(&q), &answer(vec!["  ", "\t"], 0)).is_some());
    assert_eq!(
        validate_answers(std::slice::from_ref(&q), &answer(vec!["  "], 1)),
        None
    );
    // A question that takes no attachments rejects them even
    // beside a valid text answer.
    q.attachments = false;
    assert!(validate_answers(&[q], &answer(vec!["here"], 1)).is_some());
}

#[test]
fn answers_shape_mismatches_and_secret_notes() {
    let questions = vec![
        question("Layout?", false, true),
        question("Theme?", true, false),
    ];
    let ok = vec![
        UserInputAnswer {
            id: "Layout?".into(),
            answers: vec!["Grid".into()],
            attachments: Vec::new(),
        },
        UserInputAnswer {
            id: "Theme?".into(),
            answers: vec!["Grid".into(), "List".into()],
            attachments: Vec::new(),
        },
    ];
    assert_eq!(validate_answers(&questions, &ok), None);
    // Count and id order both have to line up.
    assert!(validate_answers(&questions, &ok[..1]).is_some());
    let mut swapped = ok.clone();
    swapped.swap(0, 1);
    assert!(validate_answers(&questions, &swapped).is_some());
    // Multi-select still rejects labels outside the options
    // when custom answers are off.
    let mut bad = ok.clone();
    bad[1].answers.push("Masonry".into());
    assert!(validate_answers(&questions, &bad).is_some());

    // A secret single choice never carries the option+note form,
    // and three texts are never an option plus one note.
    let mut secret = question("Token?", false, true);
    secret.secret = true;
    let noted = vec![UserInputAnswer {
        id: "Token?".into(),
        answers: vec!["Grid".into(), "note".into()],
        attachments: Vec::new(),
    }];
    assert!(validate_answers(&[secret], &noted).is_some());
    let open = vec![question("Layout?", false, true)];
    let three = vec![UserInputAnswer {
        id: "Layout?".into(),
        answers: vec!["Grid".into(), "note".into(), "extra".into()],
        attachments: Vec::new(),
    }];
    assert!(validate_answers(&open, &three).is_some());
    // Surrounding whitespace on the picked option still picks it.
    let padded = vec![UserInputAnswer {
        id: "Layout?".into(),
        answers: vec!["  Grid ".into(), "note".into()],
        attachments: Vec::new(),
    }];
    assert_eq!(validate_answers(&open, &padded), None);
}

#[test]
fn plan_exit_form_rejects_malformed_presentations() {
    let form = |shown: Value, exit_options: Value, approve: &str| {
        approval(
            "AskUserQuestion",
            serde_json::json!({
                "questions": [{ "question": "Proceed?", "options": shown }],
                "koko_plan_exit": { "approve_option_id": approve, "options": exit_options }
            }),
            "Proceed?",
        )
    };
    let shown = serde_json::json!([{ "label": "Proceed" }, { "label": "Refine" }]);
    let options = serde_json::json!([{ "id": "proceed", "label": "Proceed" }, { "id": "refine", "label": "Refine" }]);
    let good = form(shown.clone(), options.clone(), "proceed");
    let parsed = plan_exit_form(&good).expect("well-formed");
    assert_eq!(parsed.approve_label, "Proceed");
    assert_eq!(parsed.option_labels, ["Proceed", "Refine"]);

    // Shown order differs from the marked form.
    let reordered = form(
        serde_json::json!([{ "label": "Refine" }, { "label": "Proceed" }]),
        options.clone(),
        "proceed",
    );
    assert!(plan_exit_form(&reordered).is_none());
    // Approval id names no option; duplicate labels; one option;
    // empty ids/labels are all malformed, never guessed at.
    assert!(plan_exit_form(&form(shown.clone(), options.clone(), "missing")).is_none());
    assert!(plan_exit_form(&form(
        shown.clone(),
        serde_json::json!([{ "id": "proceed", "label": "Proceed" }, { "id": "again", "label": "Proceed" }]),
        "proceed"
    ))
    .is_none());
    assert!(
        plan_exit_form(&form(
            serde_json::json!([{ "label": "Proceed" }]),
            serde_json::json!([{ "id": "proceed", "label": "Proceed" }]),
            "proceed"
        ))
        .is_none()
    );
    assert!(
        plan_exit_form(&form(
            serde_json::json!([{ "label": "" }, { "label": "Refine" }]),
            serde_json::json!([{ "id": "", "label": "" }, { "id": "refine", "label": "Refine" }]),
            ""
        ))
        .is_none()
    );
    // A second question beside the form disqualifies it.
    let mut two = good.clone();
    two.input["questions"] = serde_json::json!([
        { "question": "Proceed?", "options": [{ "label": "Proceed" }, { "label": "Refine" }] },
        { "question": "Also?", "options": [] }
    ]);
    assert!(plan_exit_form(&two).is_none());
}

#[test]
fn catastrophic_target_and_expired_question_exactness() {
    // Targets with spaces, dots and unicode round-trip; empty
    // and multi-line targets are not the daemon's card.
    for target in ["/home/user/My Docs", "C:\\Users\\x", "/srv/データ.旧"] {
        let card = approval(
            "Bash",
            Value::Null,
            &catastrophic_confirmation_reason(target),
        );
        assert_eq!(catastrophic_delete_target(&card), Some(target));
    }
    for summary in [
        catastrophic_confirmation_reason(""),
        catastrophic_confirmation_reason("/srv/a\n/srv/b"),
        format!("{} ", catastrophic_confirmation_reason("/srv/a")),
        format!(" {}", catastrophic_confirmation_reason("/srv/a")),
    ] {
        let card = approval("Bash", Value::Null, &summary);
        assert_eq!(catastrophic_delete_target(&card), None, "{summary:?}");
    }

    // Expiry reads questions from the raw input too, but only a
    // real non-empty array, and only the exact restart reason.
    let restarted = ApprovalDecision::Deny {
        reason: Some("daemon restarted".into()),
    };
    let raw = approval(
        "AskUserQuestion",
        serde_json::json!({ "questions": [{ "question": "Layout?" }] }),
        "",
    );
    assert!(expired_question(&raw, Some(&restarted)));
    for input in [
        serde_json::json!({ "questions": [] }),
        serde_json::json!({ "questions": "Layout?" }),
        serde_json::json!({}),
    ] {
        let request = approval("AskUserQuestion", input, "");
        assert!(!expired_question(&request, Some(&restarted)));
    }
    for reason in ["Daemon restarted", "daemon restarted ", "restarted"] {
        let deny = ApprovalDecision::Deny {
            reason: Some(reason.into()),
        };
        assert!(!expired_question(&raw, Some(&deny)), "{reason}");
    }
}

#[test]
fn pending_request_kind_unknown_never_reads_as_approval() {
    // A future daemon kind decodes tolerantly, and re-saves
    // as "unknown" — never as an approval the user did not
    // get asked for.
    let future: PendingRequestKind = serde_json::from_value(serde_json::json!("consent")).unwrap();
    assert_eq!(future, PendingRequestKind::Unknown);
    assert_eq!(serde_json::to_value(future).unwrap(), "unknown");
    for (wire, kind) in [
        ("approval", PendingRequestKind::Approval),
        ("question", PendingRequestKind::Question),
    ] {
        let parsed: PendingRequestKind = serde_json::from_value(serde_json::json!(wire)).unwrap();
        assert_eq!(parsed, kind);
        assert_eq!(serde_json::to_value(kind).unwrap(), wire);
    }
    assert_eq!(PendingRequestKind::default(), PendingRequestKind::Approval);
}

#[test]
fn plan_approval_rejects_extra_or_mixed_answer_forms() {
    let request = approval(
        "AskUserQuestion",
        serde_json::json!({
            "questions": [{ "question": "Proceed?", "options": [{ "label": "Proceed" }, { "label": "Refine" }] }],
            "koko_plan_exit": {
                "approve_option_id": "proceed",
                "options": [{ "id": "proceed", "label": "Proceed" }, { "id": "refine", "label": "Refine" }]
            }
        }),
        "Proceed?",
    );
    // An approval beside an answer to some other question is
    // not the approval option alone.
    let extra = ApprovalDecision::Submit {
        response: serde_json::json!({
            "answers": { "Proceed?": "Proceed", "Also?": "yes" }
        }),
    };
    assert!(!is_plan_approval(&request, &extra));
    // Both answer spellings at once is malformed, whichever
    // one carries the approval: never guess which the daemon
    // would read.
    let mixed = ApprovalDecision::Submit {
        response: serde_json::json!({
            "answers": { "Proceed?": "Refine" },
            "koko_answers": [{ "id": "Proceed?", "answers": ["Proceed"] }]
        }),
    };
    assert!(!is_plan_approval(&request, &mixed));
    let mixed_reverse = ApprovalDecision::Submit {
        response: serde_json::json!({
            "answers": { "Proceed?": "Proceed" },
            "koko_answers": [{ "id": "Proceed?", "answers": ["Refine"] }]
        }),
    };
    assert!(!is_plan_approval(&request, &mixed_reverse));
    // A non-object native answers value must not fall through
    // to the normalized form either.
    let malformed = ApprovalDecision::Submit {
        response: serde_json::json!({
            "answers": "Proceed",
            "koko_answers": [{ "id": "Proceed?", "answers": ["Proceed"] }]
        }),
    };
    assert!(!is_plan_approval(&request, &malformed));
}

#[test]
fn plan_exit_form_rejects_blank_ids_labels_and_question() {
    let form = |question: &str, shown: Value, options: Value, approve: &str| {
        approval(
            "AskUserQuestion",
            serde_json::json!({
                "questions": [{ "question": question, "options": shown }],
                "koko_plan_exit": { "approve_option_id": approve, "options": options }
            }),
            question,
        )
    };
    // Whitespace-only ids/labels are blank, and padding does
    // not make duplicate options distinct.
    assert!(
        plan_exit_form(&form(
            "Proceed?",
            serde_json::json!([{ "label": " " }, { "label": "  " }]),
            serde_json::json!([{ "id": " ", "label": " " }, { "id": "  ", "label": "  " }]),
            " ",
        ))
        .is_none()
    );
    assert!(plan_exit_form(&form(
        "Proceed?",
        serde_json::json!([{ "label": "Proceed" }, { "label": " Proceed " }]),
        serde_json::json!([{ "id": "a", "label": "Proceed" }, { "id": "b", "label": " Proceed " }]),
        "a",
    ))
    .is_none());
    // A blank question names nothing to answer under.
    assert!(plan_exit_form(&form(
        "  ",
        serde_json::json!([{ "label": "Proceed" }, { "label": "Refine" }]),
        serde_json::json!([{ "id": "proceed", "label": "Proceed" }, { "id": "refine", "label": "Refine" }]),
        "proceed",
    ))
    .is_none());
}

#[test]
fn padded_request_identities_fold_by_trimmed_identity() {
    // A padded consent tool name keeps its card and floor.
    let consent = approval(
        " koko_computer_use ",
        serde_json::json!({"app": "Safari"}),
        "",
    );
    assert!(is_computer_consent(&consent));
    assert_eq!(answer_floor_ms(&consent), COMPUTER_ANSWER_FLOOR_MS);

    // Padded question ids and option labels validate.
    let mut padded_q = question(" Layout? ", false, true);
    padded_q.options[0].label = " Grid ".into();
    let noted = vec![UserInputAnswer {
        id: "Layout?".into(),
        answers: vec!["Grid".into(), "denser".into()],
        attachments: Vec::new(),
    }];
    assert_eq!(validate_answers(&[padded_q], &noted), None);

    // A padded plan-exit presentation canonicalizes, and a
    // padded approval answer/key still approves alone.
    let request = approval(
        " AskUserQuestion ",
        serde_json::json!({
            "questions": [{ "question": " Proceed? ", "options": [{ "label": " Proceed " }, { "label": "Refine" }] }],
            "koko_plan_exit": {
                "approve_option_id": " proceed ",
                "options": [{ "id": "proceed", "label": " Proceed " }, { "id": "refine", "label": "Refine" }]
            }
        }),
        "Proceed?",
    );
    let form = plan_exit_form(&request).expect("padded form");
    assert_eq!(form.approve_option_id, "proceed");
    assert_eq!(form.approve_label, "Proceed");
    assert_eq!(form.question, "Proceed?");
    assert_eq!(form.option_labels, ["Proceed", "Refine"]);
    let native = ApprovalDecision::Submit {
        response: serde_json::json!({ "answers": { " Proceed? ": " Proceed " } }),
    };
    assert!(is_plan_approval(&request, &native));
    let normalized = ApprovalDecision::Submit {
        response: normalized_submit(&[UserInputAnswer {
            id: " Proceed? ".into(),
            answers: vec![" proceed ".into()],
            attachments: Vec::new(),
        }]),
    };
    assert!(is_plan_approval(&request, &normalized));
    let plan_card = approval(" ExitPlanMode ", serde_json::json!({}), "");
    assert!(is_plan_approval(&plan_card, &ApprovalDecision::AllowOnce));

    // A blank catastrophic target names nothing.
    let blank = approval(
        "Bash",
        serde_json::json!({}),
        &catastrophic_confirmation_reason(" "),
    );
    assert_eq!(catastrophic_delete_target(&blank), None);
}
