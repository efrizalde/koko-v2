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
    // A blank picked label is no answer.
    state.picked[1] = vec!["  ".into()];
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
    // Extreme timestamps clamp to the floor window instead of
    // overflowing or blocking the card for eons.
    assert_eq!(
        answer_floor_remaining_ms(&consent, Some(i64::MAX), 1_000),
        750
    );
    assert_eq!(
        answer_floor_remaining_ms(&consent, Some(i64::MIN), i64::MAX),
        0
    );
    assert_eq!(
        answer_floor_remaining_ms(&consent, Some(2_000), 1_000),
        750,
        "future-dated card waits at most the floor"
    );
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
    // A blank pick is incomplete, not an empty answer.
    state.picked[0] = Some("  ".into());
    assert_eq!(state.joined(&request), None);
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
fn restore_and_record_copy_skip_blank_values() {
    use koko_protocol::requests::{AsyncQuestion, AsyncQuestionRequest};
    // Blank picks restore nothing, a custom note repeating
    // a pick is one value, and a whitespace-only question
    // falls back to its id instead of `For "": …`.
    let questions = vec![
        UserInputQuestion {
            id: "Layout?".into(),
            question: "  ".into(),
            options: vec![UserInputOption {
                label: "Grid".into(),
                ..Default::default()
            }],
            allow_custom: true,
            multi_select: true,
            ..Default::default()
        },
        UserInputQuestion {
            id: "Tone?".into(),
            question: "Tone?".into(),
            options: vec![UserInputOption {
                label: "  ".into(),
                ..Default::default()
            }],
            ..Default::default()
        },
    ];
    let mut state = QuestionState::new(&questions);
    state.touched = vec![true, true];
    state.picked[0] = vec![" Grid ".into(), "  ".into()];
    state.custom[0] = "Grid".into();
    state.picked[1] = vec!["  ".into()];
    assert_eq!(
        question_restore_lines(&questions, &state),
        ["For \u{201c}Layout?\u{201d}: Grid"]
    );

    // Async: a blank pick restores nothing, a padded pick
    // joins and restores trimmed, a blank title is generic.
    let async_request = AsyncQuestionRequest {
        id: "r1".into(),
        questions: vec![AsyncQuestion {
            title: " ".into(),
            options: vec!["Yes".into()],
        }],
    };
    let mut async_state = AsyncState::new(&async_request);
    async_state.touched[0] = true;
    async_state.picked[0] = Some("  ".into());
    assert_eq!(async_restore_lines(&async_request, &async_state).len(), 0);
    async_state.picked[0] = Some(" Yes ".into());
    assert_eq!(
        async_state.joined(&async_request),
        Some(vec!["Yes".to_string()])
    );
    assert_eq!(
        async_restore_lines(&async_request, &async_state),
        ["For \u{201c}Question\u{201d}: Yes"]
    );

    // Record copy: whitespace summary/tool/title name
    // nothing and fall through instead of trailing blanks.
    let mut req = request("  ", serde_json::json!({}));
    req.summary = "   ".into();
    assert_eq!(
        record_text(&req, None, ApprovalOrigin::Manual, None),
        "Waiting to approve the tool"
    );
    req.tool_name = " Bash ".into();
    assert_eq!(
        record_text(
            &req,
            Some(&ApprovalDecision::AllowOnce),
            ApprovalOrigin::Manual,
            None
        ),
        "Approved Bash"
    );
    let answerer = koko_protocol::requests::RequestAnswerer {
        thread_id: "t1".into(),
        title: "  ".into(),
    };
    assert_eq!(
        record_text(&req, None, ApprovalOrigin::Manual, Some(&answerer)),
        "Answered by an agent"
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

#[test]
fn command_segments_splits_on_operators_only() {
    assert_eq!(
        command_segments("git status && git diff | head -5; echo done || echo failed"),
        vec![
            "git status",
            "git diff",
            "head -5",
            "echo done",
            "echo failed"
        ]
    );
    // A lone `&` (background / redirect) is not a separator.
    assert_eq!(command_segments("make 2>&1 &"), vec!["make 2>&1 &"]);
    assert_eq!(command_segments(""), Vec::<String>::new());
    assert_eq!(command_segments("  ; ; "), Vec::<String>::new());
    assert_eq!(command_segments("ls"), vec!["ls"]);
}

#[test]
fn command_segments_keeps_quoted_operators_together() {
    // The approval card shows these segments; splitting inside
    // quotes misrepresents the command being approved.
    assert_eq!(
        command_segments("echo \"a; b\" && grep 'x|y' file"),
        vec!["echo \"a; b\"", "grep 'x|y' file"]
    );
    assert_eq!(
        command_segments("echo \"a && b\"; echo 'c || d'"),
        vec!["echo \"a && b\"", "echo 'c || d'"]
    );
    // Escaped separators and quotes do not split or toggle.
    assert_eq!(
        command_segments("echo a\\;b && echo \"say \\\"hi; there\\\"\""),
        vec!["echo a\\;b", "echo \"say \\\"hi; there\\\"\""]
    );
    // Inside single quotes a backslash is literal, so the
    // closing quote still closes.
    assert_eq!(command_segments("echo 'a\\'; ls"), vec!["echo 'a\\'", "ls"]);
}

#[test]
fn command_segments_keeps_subshells_and_substitutions_together() {
    assert_eq!(
        command_segments("(cd sub; make) && echo $(git rev-parse HEAD; date)"),
        vec!["(cd sub; make)", "echo $(git rev-parse HEAD; date)"]
    );
    assert_eq!(
        command_segments("echo `a; b` | wc -l"),
        vec!["echo `a; b`", "wc -l"]
    );
    // An unterminated quote keeps the rest as one segment
    // rather than splitting it into invented commands.
    assert_eq!(
        command_segments("echo \"open; still open"),
        vec!["echo \"open; still open"]
    );
}

#[test]
fn card_kind_precedence_and_blocking_set() {
    // Named tools win over input-shape heuristics.
    assert_eq!(
        card_kind(&request("Bash", serde_json::json!({"content": "x"}))),
        CardKind::Command
    );
    assert_eq!(
        card_kind(&request("mystery", serde_json::json!({"cmd": "ls"}))),
        CardKind::Command
    );
    assert_eq!(
        card_kind(&request("mystery", serde_json::json!({"permissions": {}}))),
        CardKind::Grant
    );
    assert_eq!(
        card_kind(&request("mystery", serde_json::json!({"patch": "p"}))),
        CardKind::Edit
    );
    assert_eq!(
        card_kind(&request("mystery", serde_json::json!({}))),
        CardKind::Tool
    );
    // Login/permission cards do not replace the composer.
    assert!(!is_blocking(CardKind::Login));
    assert!(!is_blocking(CardKind::Permission));
    assert!(is_blocking(CardKind::Question));
    assert!(is_blocking(CardKind::Pick));
    assert_eq!(agent_name("omp"), "Pi");
    assert_eq!(agent_name("unknown-kind"), "the agent");
}

#[test]
fn pending_copy_follows_card_kind() {
    let question = request("ui_confirm", serde_json::json!({}));
    assert_eq!(pending_placeholder(&question), "Answer the questions above");
    assert_eq!(
        typing_hint(&question, "claude-code"),
        "Claude has a question · it opens when you pause"
    );
    let secret = request("koko_request_secret", serde_json::json!({}));
    assert_eq!(pending_placeholder(&secret), "Choose above to continue");
    assert_eq!(
        typing_hint(&secret, "codex"),
        "Codex needs a key · it opens when you pause"
    );
    let other = request("mystery", serde_json::json!({}));
    assert_eq!(
        pending_placeholder(&other),
        "Resolve this approval request to continue"
    );
    assert_eq!(
        typing_hint(&other, "unknown-kind"),
        "The agent needs your input · it opens when you pause"
    );
}

#[test]
fn command_segments_adjacent_and_stray_operators() {
    // A third `&`/`|` belongs to the next segment, not a
    // second separator: the card must not invent a command.
    assert_eq!(command_segments("a &&& b"), vec!["a", "& b"]);
    // A third pipe is a pipe separator in its own right.
    assert_eq!(command_segments("a ||| b"), vec!["a", "b"]);
    // Leading/trailing separators produce no empty rows.
    assert_eq!(command_segments("&& ls;"), vec!["ls"]);
    assert_eq!(command_segments("ls &&"), vec!["ls"]);
    // A stray closing paren does not wedge the depth counter:
    // later separators still split.
    assert_eq!(command_segments("echo ) ; ls"), vec!["echo )", "ls"]);
    // Newlines are ordinary characters in one segment.
    assert_eq!(
        command_segments("echo one\necho two"),
        vec!["echo one\necho two"]
    );
}

#[test]
fn command_text_argv_quoting_and_fallbacks() {
    // argv words that need quoting are single-quoted, with
    // embedded quotes escaped the shell way.
    assert_eq!(
        command_text(&serde_json::json!({"argv": ["echo", "a b", "it's", ""]})),
        "echo 'a b' 'it'\\''s' ''"
    );
    // Plain words, flags, paths, and assignments stay bare.
    assert_eq!(
        command_text(&serde_json::json!({"argv": ["git", "-C", "/tmp/x", "A=1"]})),
        "git -C /tmp/x A=1"
    );
    // `command` wins over `cmd` and `argv`; a non-string
    // `command` falls through to `cmd`.
    assert_eq!(
        command_text(&serde_json::json!({"command": "ls", "cmd": "pwd", "argv": ["id"]})),
        "ls"
    );
    assert_eq!(
        command_text(&serde_json::json!({"command": 7, "cmd": "pwd"})),
        "pwd"
    );
    // A nested raw payload is read recursively; no shape at
    // all is empty, never a fabricated command.
    assert_eq!(
        command_text(&serde_json::json!({"raw": {"raw": {"cmd": "id"}}})),
        "id"
    );
    assert_eq!(command_text(&serde_json::json!({})), "");
    assert_eq!(command_text(&serde_json::json!("ls")), "");
}

#[test]
fn shell_quote_only_bare_safe_words() {
    assert_eq!(shell_quote("plain-1.2/x"), "plain-1.2/x");
    assert_eq!(shell_quote(""), "''");
    // Glob, tilde, and substitution spellings must quote so
    // the card shows the literal argument.
    assert_eq!(shell_quote("*.rs"), "'*.rs'");
    assert_eq!(shell_quote("~/x"), "'~/x'");
    assert_eq!(shell_quote("$(id)"), "'$(id)'");
    assert_eq!(shell_quote("a;b"), "'a;b'");
}

#[test]
fn merge_restore_text_dedupes_within_the_batch() {
    let lines = vec![
        "For \u{201c}Q\u{201d}: a".to_string(),
        "For \u{201c}Q\u{201d}: a".to_string(),
        String::new(),
        "For \u{201c}Q\u{201d}: b".to_string(),
    ];
    assert_eq!(
        merge_restore_text("", &lines),
        "For \u{201c}Q\u{201d}: a\n\nFor \u{201c}Q\u{201d}: b"
    );
    // A whitespace-only draft is replaced, not prefixed.
    assert_eq!(
        merge_restore_text("  \n ", &lines[..1]),
        "For \u{201c}Q\u{201d}: a"
    );
    // Nothing fresh: the draft is returned byte-identical.
    assert_eq!(merge_restore_text("draft  \n", &[]), "draft  \n");
}

#[test]
fn padded_tool_and_provider_words_still_classify() {
    assert_eq!(agent_name(" Claude-Code "), "Claude");
    let card = approval_card(
        &request(" Bash ", serde_json::json!({"command": "ls"})),
        " Claude-Code ",
        "",
    );
    assert_eq!(card.title, "Run this command?");
    assert!(card.reason_forwards);
    assert_eq!(
        card.options.last().unwrap().label,
        "Decline and tell Claude what to do instead"
    );
    let codex = approval_card(
        &request(
            "Edit",
            serde_json::json!({
                "file_path": "a.rs", "old_string": "a", "new_string": "b"
            }),
        ),
        " CODEX ",
        "",
    );
    assert_eq!(
        codex.options[1].description,
        "Until the permission mode changes"
    );
}

#[test]
fn blank_command_spellings_and_deep_raw_do_not_hide_command() {
    // A blank `command` must not shadow argv; an empty
    // argv word is still a real (quoted) argument.
    let card = approval_card(
        &request(
            "Bash",
            serde_json::json!({"command": "  ", "argv": ["git", "", "status"]}),
        ),
        "codex",
        "",
    );
    assert_eq!(card.well.lines, vec!["git '' status"]);
    // Deeply nested `raw` wrappers terminate instead of
    // recursing without bound on a malformed payload.
    let mut input = serde_json::json!({"command": "ls"});
    for _ in 0..64 {
        input = serde_json::json!({"raw": input});
    }
    let deep = approval_card(&request("Bash", input), "codex", "");
    assert!(deep.well.lines.iter().all(|line| line.trim().is_empty()));
    // A shallow wrapper still unwraps.
    let shallow = approval_card(
        &request(
            "Bash",
            serde_json::json!({"raw": {"raw": {"command": "ls -la"}}}),
        ),
        "codex",
        "",
    );
    assert_eq!(shallow.well.lines, vec!["ls -la"]);
}

#[test]
fn plan_note_padded_answer_still_blocks_the_send() {
    // The guard exists so an approval plus a note is not
    // sent as a silent non-approval. Padding on the
    // answer id or the picked label is not a different
    // answer: it must not slip the note past the guard.
    let plan = request(
        "AskUserQuestion",
        serde_json::json!({
            "questions": [{ "question": "Proceed?", "options": [{ "label": "Proceed" }, { "label": "Refine" }] }],
            "koko_plan_exit": { "approve_option_id": "proceed", "options": [{ "id": "proceed", "label": "Proceed" }, { "id": "refine", "label": "Refine" }] }
        }),
    );
    let answer = |id: &str, texts: Vec<&str>| {
        vec![UserInputAnswer {
            id: id.into(),
            answers: texts.into_iter().map(str::to_string).collect(),
            attachments: Vec::new(),
        }]
    };
    assert!(plan_note_blocks_approval(
        &plan,
        &answer(" Proceed? ", vec!["Proceed", "but smaller"])
    ));
    assert!(plan_note_blocks_approval(
        &plan,
        &answer("Proceed?", vec![" Proceed ", "but smaller"])
    ));
    assert!(plan_note_blocks_approval(
        &plan,
        &answer("Proceed?", vec![" proceed ", "but smaller"])
    ));
    // A padded refine with a note is still just a refine.
    assert!(!plan_note_blocks_approval(
        &plan,
        &answer("Proceed?", vec![" Refine ", "smaller first"])
    ));
}
