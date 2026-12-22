//! Stack/card view-model construction.

use super::*;

/// Builds the stack chrome for the current pending list.
#[must_use]
pub fn stack_view(
    ui: &RequestsUi,
    items: &[StackItem],
    provider_kind: &str,
    now_ms: i64,
) -> RequestStackView {
    let Some(first) = items.first() else {
        return RequestStackView {
            visible: false,
            held: false,
            hint: String::new(),
            collapsed: false,
            count: 0.0,
            badge: String::new(),
            slivers: 0.0,
            blocking: false,
        };
    };
    let held = ui.held(first, now_ms);
    RequestStackView {
        visible: true,
        held,
        hint: match first {
            StackItem::Approval(request) if held => typing_hint(request, provider_kind),
            _ => String::new(),
        },
        collapsed: ui.collapsed,
        count: items.len() as f64,
        badge: if items.len() > 1 {
            format!("1 of {}", items.len())
        } else {
            String::new()
        },
        slivers: (items.len() - 1) as f64,
        blocking: first.blocking(),
    }
}

fn base_card(item: &StackItem, ui: &RequestsUi, provider_kind: &str) -> RequestCardView {
    let kind = item.kind_word().to_string();
    RequestCardView {
        test_id: panel_test_id(&kind).to_string(),
        kind,
        key: item.id().to_string(),
        title: String::new(),
        meta: String::new(),
        chip: String::new(),
        agent: agent_name(provider_kind).to_string(),
        blocking: item.blocking(),
        sending: ui.sending(item.id()),
        error: if ui.active_id == item.id() {
            ui.error.clone()
        } else {
            String::new()
        },
        well_kind: String::new(),
        well_lines: Vec::new(),
        well_file: String::new(),
        well_dir: String::new(),
        well_added: 0.0,
        well_removed: 0.0,
        well_open: ui.well_open,
        well_expand_label: String::new(),
        options: Vec::new(),
        decline_open: ui.decline_open,
        decline_note: ui.decline_note.clone(),
        decline_placeholder: format!("Tell {} what to do instead", agent_name(provider_kind)),
        decline_hint: String::new(),
        primary_label: String::new(),
        primary_enabled: false,
        secondary_label: String::new(),
        step_label: String::new(),
        review: false,
        body: String::new(),
        body_hint: String::new(),
        custom_open: false,
        custom_text: String::new(),
        deadline_label: String::new(),
        deadline_held: false,
        progress_phase: String::new(),
        progress_url: String::new(),
        progress_code: String::new(),
        progress_account: String::new(),
        progress_error: String::new(),
        code_text: ui.code_text.clone(),
        secret_value: ui.secret_value.clone(),
        secret_revealed: ui.secret_revealed,
        brief_text: String::new(),
        changes: Vec::new(),
        footnote: String::new(),
        visual_hint: String::new(),
        visual_draft: ui.visual_draft.clone(),
        login_url: String::new(),
        login_remote: String::new(),
        callback_visible: false,
        callback_why: String::new(),
        callback_placeholder: String::new(),
        callback_text: String::new(),
        hint_line: hint_line(if ui.sending(item.id()) {
            SendState::Sending
        } else {
            SendState::Idle
        }),
    }
}

fn fill_progress(
    card: &mut RequestCardView,
    progress: Option<&RequestProgress>,
    now_ms: i64,
    privacy: PrivacyMask,
) {
    let Some(progress) = progress else {
        return;
    };
    card.progress_phase = phase_word(progress.phase).to_string();
    card.progress_url = progress.url.clone().unwrap_or_default();
    // Privacy masking (M6): the device code is a bare secret and
    // the signed-in account is identity; both render masked while
    // masking is on. The sign-in URL stays verbatim (link href,
    // not displayed text).
    card.progress_code = privacy.display_secret(progress.user_code.as_deref().unwrap_or_default());
    card.progress_account = privacy.display(progress.account.as_deref().unwrap_or_default());
    card.progress_error = privacy.display(progress.error.as_deref().unwrap_or_default());
    card.deadline_label = deadline_label(Some(progress), now_ms);
    card.deadline_held = progress.phase == RequestPhase::Held;
}

fn phase_word(phase: RequestPhase) -> &'static str {
    match phase {
        RequestPhase::Asking => "asking",
        RequestPhase::Waiting => "waiting",
        RequestPhase::PasteCode => "paste_code",
        RequestPhase::Verifying => "verifying",
        RequestPhase::Done => "done",
        RequestPhase::Failed => "failed",
        RequestPhase::NotGranted => "not_granted",
        RequestPhase::Paused => "paused",
        RequestPhase::Held => "held",
        RequestPhase::Unknown => "unknown",
    }
}

fn approval_options(
    card: &ApprovalCard,
    ui: &RequestsUi,
    send: SendState,
) -> Vec<RequestOptionView> {
    let sending = send == SendState::Sending;
    card.options
        .iter()
        .enumerate()
        .map(|(i, option)| RequestOptionView {
            key: format!("option-{i}"),
            test_id: format!("approval-row-{}", i + 1),
            label: option.label.clone(),
            description: option.description.clone(),
            number: (i + 1) as f64,
            selected: false,
            cursor: ui.cursor == i,
            decline: option.decline,
            tag: String::new(),
            preview: String::new(),
            disabled: sending,
            sending: sending && ui.cursor == i,
        })
        .collect()
}

fn question_options(
    question: &UserInputQuestion,
    state: &QuestionState,
    step: usize,
    send: SendState,
) -> Vec<RequestOptionView> {
    let sending = send == SendState::Sending;
    let picked = state.picked.get(step).cloned().unwrap_or_default();
    let mut rows: Vec<RequestOptionView> = question
        .options
        .iter()
        .enumerate()
        .map(|(i, option)| RequestOptionView {
            key: format!("q{step}-option-{i}"),
            test_id: format!("question-option-{i}"),
            label: option.label.clone(),
            description: option.description.clone().unwrap_or_default(),
            number: (i + 1) as f64,
            selected: picked.contains(&option.label),
            cursor: state.cursor == i,
            decline: false,
            tag: if i == 0 && !question.multi_select {
                "Default".to_string()
            } else {
                String::new()
            },
            preview: option.preview.clone().unwrap_or_default(),
            disabled: sending,
            sending: false,
        })
        .collect();
    if question.allow_custom && !question.secret {
        rows.push(RequestOptionView {
            key: format!("q{step}-custom"),
            test_id: "question-row-custom".to_string(),
            label: "Something else…".to_string(),
            description: String::new(),
            number: (question.options.len() + 1) as f64,
            selected: false,
            cursor: state.cursor == question.options.len(),
            decline: false,
            tag: String::new(),
            preview: String::new(),
            disabled: sending,
            sending: false,
        });
    }
    rows
}

fn review_rows(questions: &[UserInputQuestion], state: &QuestionState) -> Vec<RequestOptionView> {
    questions
        .iter()
        .enumerate()
        .map(|(i, question)| {
            let answers = if question.secret {
                "Hidden answer".to_string()
            } else {
                let mut texts = state.picked.get(i).cloned().unwrap_or_default();
                let custom = state.custom.get(i).cloned().unwrap_or_default();
                if !custom.trim().is_empty() {
                    texts.push(custom.trim().to_string());
                }
                let mut line = texts.join("\n");
                if let Some(attachments) = state.attachments.get(i)
                    && !attachments.is_empty()
                {
                    let names: Vec<&str> = attachments.iter().map(|a| a.name.as_str()).collect();
                    line = format!("{line}\nWith {}", names.join(", "));
                }
                line
            };
            RequestOptionView {
                key: format!("review-{i}"),
                test_id: format!("question-review-{i}"),
                label: question_title(question),
                description: answers,
                number: 0.0,
                selected: false,
                cursor: false,
                decline: false,
                tag: String::new(),
                preview: String::new(),
                disabled: false,
                sending: false,
            }
        })
        .collect()
}

/// Builds the active card view for the stack head.
#[must_use]
pub fn card_view(
    ui: &RequestsUi,
    item: &StackItem,
    provider_kind: &str,
    cwd: &str,
    now_ms: i64,
    privacy: PrivacyMask,
) -> RequestCardView {
    let mut card = base_card(item, ui, provider_kind);
    let progress = ui.progress.get(item.id());
    fill_progress(&mut card, progress, now_ms, privacy);
    match item {
        StackItem::Async(request) => {
            let state = ui
                .async_state
                .clone()
                .unwrap_or_else(|| AsyncState::new(request));
            let step = ui.async_step.min(request.questions.len().saturating_sub(1));
            if let Some(question) = request.questions.get(step) {
                card.title.clone_from(&question.title);
                card.step_label = if request.questions.len() > 1 {
                    format!("{} of {}", step + 1, request.questions.len())
                } else {
                    String::new()
                };
                card.options = question
                    .options
                    .iter()
                    .enumerate()
                    .map(|(i, label)| RequestOptionView {
                        key: format!("async-{step}-{i}"),
                        test_id: format!("question-option-{i}"),
                        label: label.clone(),
                        description: String::new(),
                        number: (i + 1) as f64,
                        selected: state.picked.get(step).and_then(|p| p.as_deref())
                            == Some(label.as_str()),
                        cursor: ui.cursor == i,
                        decline: false,
                        tag: String::new(),
                        preview: String::new(),
                        disabled: card.sending,
                        sending: false,
                    })
                    .collect();
                card.options.push(RequestOptionView {
                    key: format!("async-{step}-custom"),
                    test_id: "question-row-custom".to_string(),
                    label: "Something else…".to_string(),
                    description: String::new(),
                    number: (question.options.len() + 1) as f64,
                    selected: false,
                    cursor: ui.cursor == question.options.len(),
                    decline: false,
                    tag: String::new(),
                    preview: String::new(),
                    disabled: card.sending,
                    sending: false,
                });
                card.custom_open = ui.async_custom_open;
                card.custom_text = state.custom.get(step).cloned().unwrap_or_default();
            }
            card.primary_label = if card.sending {
                "Sending…".to_string()
            } else if step + 1 < request.questions.len() {
                "Next".to_string()
            } else {
                "Send".to_string()
            };
            card.primary_enabled = !card.sending
                && (step + 1 < request.questions.len() || state.joined(request).is_some());
            card.secondary_label = if step > 0 {
                "Back".to_string()
            } else {
                String::new()
            };
            card
        }
        StackItem::Approval(request) => {
            approval_card_view(&mut card, ui, request, provider_kind, cwd);
            card
        }
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "single surface builder, splitting scatters it"
)]
fn approval_card_view(
    card: &mut RequestCardView,
    ui: &RequestsUi,
    request: &ApprovalRequest,
    provider_kind: &str,
    cwd: &str,
) {
    let kind = card_kind(request);
    let sending = card.sending;
    if is_visual_answer(request) {
        let title = request
            .input
            .get("title")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("Visual");
        card.title = title.to_string();
        card.visual_hint = if ui.visual_draft.is_empty() {
            format!(
                "{} is waiting for your answer. Pick in the visual, or reply in your own words.",
                agent_name(provider_kind)
            )
        } else {
            format!("{} selected. Press ↵ to send it.", ui.visual_draft)
        };
        card.primary_label = "Send".to_string();
        card.primary_enabled = !sending && !ui.visual_draft.is_empty();
        card.secondary_label = "Skip".to_string();
        return;
    }
    if let Some(proposal) = &ui.proposal {
        card.title.clone_from(&proposal.title);
        card.meta.clone_from(&proposal.detail);
        card.brief_text = proposal.brief_text.clone().unwrap_or_default();
        card.footnote = proposal
            .footnote
            .clone()
            .or_else(|| proposal.warning.clone())
            .unwrap_or_default();
        if let Some((checks, _tone)) = &proposal.checks {
            card.meta = format!("{} · {checks}", card.meta);
        }
        card.changes = proposal
            .changes
            .iter()
            .map(|change| RequestChangeView {
                key: change.path.clone(),
                test_id: change.test_id(proposal.kind),
                label: change.label.clone(),
                detail: if change.old_label.is_empty() {
                    change.new_label.clone()
                } else {
                    format!("{} → {}", change.old_label, change.new_label)
                },
                selected: change.selected,
            })
            .collect();
        card.primary_label = if sending {
            proposal.saving_label.to_string()
        } else {
            proposal.current_accept_label()
        };
        card.primary_enabled = !sending && proposal.accept_enabled();
        card.secondary_label = proposal.decline_label.to_string();
        return;
    }
    match kind {
        CardKind::Question
        | CardKind::Confirm
        | CardKind::Select
        | CardKind::TextForm
        | CardKind::Elicitation => {
            question_card_view(
                card,
                ui,
                request,
                if sending {
                    SendState::Sending
                } else {
                    SendState::Idle
                },
            );
        }
        CardKind::Login => {
            let remote = login_remote(&request.input, &ui.local_machine_ids);
            let service = request
                .input
                .get("service")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default();
            card.title = match (&remote, service.is_empty()) {
                (Some((_, name)), false) => format!("Sign in to {service} on {name}"),
                (None, false) => format!("Sign in to {service} to continue"),
                (Some((_, name)), true) => format!("Sign in on {name}"),
                (None, true) => "Sign in".to_string(),
            };
            let progress = ui.progress.get(&request.id);
            let port = progress.and_then(callback_port);
            let state = ui
                .login
                .as_ref()
                .filter(|state| state.approval_id == request.id);
            if let Some((_, name)) = &remote {
                card.login_remote.clone_from(name);
            }
            // The page link: a caught handoff URL wins; a remote
            // loopback return with no catch yet must not link to
            // the raw page (its return would strand there), so
            // the link waits for the catch or the fallback.
            card.login_url =
                if let Some(url) = state.map(|state| &state.url).filter(|u| !u.is_empty()) {
                    url.clone()
                } else if remote.is_some()
                    && port.is_some()
                    && state.is_none_or(|state| state.fallback.is_none())
                {
                    String::new()
                } else {
                    card.progress_url.clone()
                };
            if let (Some((_, name)), Some(port), Some(fallback)) =
                (&remote, port, state.and_then(|state| state.fallback))
                && card.progress_phase == "waiting"
                && progress.is_some_and(|p| p.method.as_deref() != Some("terminal"))
            {
                card.callback_visible = true;
                card.callback_why = callback_why(port, name, fallback);
                card.callback_placeholder = format!("http://localhost:{port}/…");
                card.callback_text = state.map_or_else(String::new, |s| s.callback_text.clone());
            }
            card.meta = match card.progress_phase.as_str() {
                "paste_code" => "Paste the code from your browser.".to_string(),
                "waiting" if progress.is_some_and(|p| p.method.as_deref() == Some("terminal")) => {
                    "Waiting for you to sign in in the terminal…".to_string()
                }
                "waiting" => "Waiting for you to finish in the browser…".to_string(),
                "verifying" => "Checking the sign-in…".to_string(),
                "done" => format!("Signed in as {}", card.progress_account),
                "failed" => card.progress_error.clone(),
                _ => "Choose how to sign in.".to_string(),
            };
            let remote_callback = if remote.is_some() && port.is_some() {
                RemoteCallback::Present
            } else {
                RemoteCallback::Absent
            };
            card.options = login_options(card, ui, remote_callback);
            card.primary_label = if card.progress_phase == "paste_code" {
                "Continue".to_string()
            } else {
                String::new()
            };
            card.primary_enabled = !sending && !ui.code_text.trim().is_empty();
            card.secondary_label = "Decline".to_string();
        }
        CardKind::Permission => {
            card.title = "Permission needed".to_string();
            card.meta = match card.progress_phase.as_str() {
                "not_granted" => {
                    "Not granted yet. Open Settings, allow it, then check again.".to_string()
                }
                "done" => "Granted".to_string(),
                "failed" => card.progress_error.clone(),
                _ => "Allow this in Settings, then check again.".to_string(),
            };
            card.options = permission_options(card, ui);
            card.secondary_label = "Decline".to_string();
        }
        CardKind::Secret | CardKind::Askpass => {
            card.title = if kind == CardKind::Askpass {
                "Password needed".to_string()
            } else {
                "Secret needed".to_string()
            };
            card.meta.clone_from(&request.summary);
            card.primary_label = if sending {
                "Sending…".to_string()
            } else {
                "Submit".to_string()
            };
            card.primary_enabled = !sending && !ui.secret_value.is_empty();
            card.secondary_label = "Decline".to_string();
        }
        CardKind::Pick => {
            card.title = if request.summary.is_empty() {
                "Pick one".to_string()
            } else {
                request.summary.clone()
            };
            card.meta = "Choose in the picker, then continue.".to_string();
            card.primary_label = "Continue".to_string();
            card.primary_enabled = !sending;
            card.secondary_label = "Decline".to_string();
        }
        _ => {
            let built = approval_card(request, provider_kind, cwd);
            card.title.clone_from(&built.title);
            card.meta.clone_from(&built.meta);
            card.chip.clone_from(&built.chip);
            let (lines, label) = clamped_well(
                &built.well,
                if ui.well_open {
                    WellState::Open
                } else {
                    WellState::Closed
                },
            );
            // A well with no visible lines (e.g. an ACP edit that
            // carries only a path) renders nothing, like the
            // reference card.
            let has_well = lines.iter().any(|line| !line.text.trim().is_empty());
            if has_well {
                card.well_kind = built.well.kind.to_string();
                card.well_lines = lines;
                card.well_expand_label = label;
                card.well_file.clone_from(&built.well.file);
                card.well_dir.clone_from(&built.well.dir);
                card.well_added = built.well.added as f64;
                card.well_removed = built.well.removed as f64;
            }
            card.options = approval_options(
                &built,
                ui,
                if sending {
                    SendState::Sending
                } else {
                    SendState::Idle
                },
            );
            if ui.decline_open {
                card.decline_hint = if built.reason_forwards {
                    "to send your note".to_string()
                } else {
                    "to send it as your next message".to_string()
                };
            }
            card.primary_label = String::new();
            card.secondary_label = String::new();
        }
    }
}

fn question_card_view(
    card: &mut RequestCardView,
    ui: &RequestsUi,
    request: &ApprovalRequest,
    send: SendState,
) {
    let sending = send == SendState::Sending;
    let questions = form_questions(request);
    let state = ui
        .question
        .clone()
        .unwrap_or_else(|| QuestionState::new(&questions));
    let kind = card_kind(request);
    if kind == CardKind::Confirm {
        card.title = questions
            .first()
            .map_or_else(|| "Confirm".to_string(), question_title);
        card.options = ["Confirm", "Do not confirm", "Decline"]
            .iter()
            .enumerate()
            .map(|(i, label)| RequestOptionView {
                key: format!("confirm-{i}"),
                test_id: ["confirm-yes", "confirm-no", "confirm-decline"][i].to_string(),
                label: label.to_string(),
                description: String::new(),
                number: (i + 1) as f64,
                selected: false,
                cursor: ui.cursor == i,
                decline: i == 2,
                tag: String::new(),
                preview: String::new(),
                disabled: sending,
                sending: sending && ui.cursor == i,
            })
            .collect();
        return;
    }
    if state.step >= questions.len() {
        card.title = "Review your answers".to_string();
        card.step_label = format!("{} answered", questions.len());
        card.body = "Check your answers before sending.".to_string();
        card.review = true;
        card.options = review_rows(&questions, &state);
        card.primary_label = state.primary_label(&questions).to_string();
        card.primary_enabled = state.can_advance(&questions);
        card.secondary_label = "Back".to_string();
        return;
    }
    let question = &questions[state.step];
    card.title = question_title(question);
    card.body = question_body(question);
    card.body_hint = if question.multi_select {
        "Select all that apply.".to_string()
    } else {
        String::new()
    };
    card.step_label = if questions.len() > 1 {
        let header = question.header.as_deref().unwrap_or_default();
        if header.is_empty() {
            format!("{} of {}", state.step + 1, questions.len())
        } else {
            format!("{header} · {} of {}", state.step + 1, questions.len())
        }
    } else {
        String::new()
    };
    card.options = question_options(
        question,
        &state,
        state.step,
        if sending {
            SendState::Sending
        } else {
            SendState::Idle
        },
    );
    card.custom_open = state.custom_open;
    card.custom_text = state.custom.get(state.step).cloned().unwrap_or_default();
    card.primary_label = state.primary_label(&questions).to_string();
    card.primary_enabled = state.can_advance(&questions);
    card.secondary_label = if state.step > 0 {
        "Back".to_string()
    } else {
        "Decline".to_string()
    };
    if !card.deadline_label.is_empty() && !card.deadline_held {
        card.meta = card.deadline_label.clone();
    }
}

fn login_options(
    card: &RequestCardView,
    ui: &RequestsUi,
    remote_callback: RemoteCallback,
) -> Vec<RequestOptionView> {
    let sending = card.sending;
    let mut rows: Vec<RequestOptionView> = Vec::new();
    let mut push = |key: &str, test_id: &str, label: &str, description: &str, decline: bool| {
        let index = rows.len();
        rows.push(RequestOptionView {
            key: key.to_string(),
            test_id: test_id.to_string(),
            label: label.to_string(),
            description: description.to_string(),
            number: (index + 1) as f64,
            selected: false,
            cursor: ui.cursor == index,
            decline,
            tag: String::new(),
            preview: String::new(),
            disabled: sending,
            sending: false,
        });
    };
    match card.progress_phase.as_str() {
        "paste_code" => {
            push("paste", "login-row-paste", "Paste the code", "", false);
            push("cancel", "login-row-cancel", "Cancel", "", true);
        }
        "failed" => {
            push("retry", "login-row-retry", "Try again", "", false);
            push("cancel", "login-row-cancel", "Cancel", "", true);
        }
        "waiting" | "verifying" => {
            if remote_callback == RemoteCallback::Present {
                push(
                    "open",
                    "login-row-open",
                    "Open sign-in page again",
                    "",
                    false,
                );
            }
            push("cancel", "login-row-cancel", "Cancel", "", true);
        }
        "done" => {
            push("done", "login-row-done", "Done", "", false);
        }
        _ => {
            push(
                "browser",
                "login-row-browser",
                "Sign in in your browser",
                "",
                false,
            );
            push(
                "terminal",
                "login-row-terminal",
                "Sign in in a terminal",
                "",
                false,
            );
            push("cancel", "login-row-cancel", "Cancel", "", true);
        }
    }
    rows
}

fn permission_options(card: &RequestCardView, ui: &RequestsUi) -> Vec<RequestOptionView> {
    let sending = card.sending;
    let rows: Vec<(&str, &str, &str, bool)> = match card.progress_phase.as_str() {
        "done" => vec![("done", "permission-done", "Done", false)],
        "not_granted" => vec![
            ("open", "permission-row-open", "Open Settings", false),
            ("check", "permission-row-check", "Check again", false),
            ("stop", "permission-stop", "Stop", true),
        ],
        "failed" => vec![
            ("reopen", "permission-reopen", "Try again", false),
            ("stop", "permission-stop", "Stop", true),
        ],
        _ => vec![
            ("open", "permission-row-open", "Open Settings", false),
            ("check", "permission-row-check", "Check again", false),
            ("granted", "permission-row-granted", "I allowed it", false),
            ("stop", "permission-row-decline", "Decline", true),
        ],
    };
    rows.into_iter()
        .enumerate()
        .map(|(i, (key, test_id, label, decline))| RequestOptionView {
            key: key.to_string(),
            test_id: test_id.to_string(),
            label: label.to_string(),
            description: String::new(),
            number: (i + 1) as f64,
            selected: false,
            cursor: ui.cursor == i,
            decline,
            tag: String::new(),
            preview: String::new(),
            disabled: sending,
            sending: false,
        })
        .collect()
}
