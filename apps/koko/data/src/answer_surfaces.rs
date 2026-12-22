//! Composer/shell/request/M7-row answer arms.

use crate::*;

impl Koko {
    /// Answers the sources this module owns; `None` falls through
    /// to the next answer module (split from `lib.rs` `answer`).
    pub(crate) fn answer_surfaces(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Option<Result<Answer, DataError>> {
        let result = match source {
            "composerState" => {
                store.observe_topic(TOPIC);
                if !self.composer.loaded && !self.composer.load_requested {
                    self.composer.load_requested = true;
                    return Some(Ok(Answer::Later(crate::host::storage_request(
                        "fs.readFile",
                        json!({ "path": composer::COMPOSER_STATE_PATH }),
                    ))));
                }
                Ok(Answer::Now(self.composer_value()))
            }
            "completionRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.completion_value()))
            }
            "attachmentRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.attachments_value()))
            }
            "queueRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.queue_value()))
            }
            "modelRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.models_value()))
            }
            "permissionRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.permissions_value()))
            }
            "contextRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.context_rows_value()))
            }
            "branchRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.branches_value()))
            }
            "quoteRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.quotes_value()))
            }
            "stashRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.stash_rows_value()))
            }
            "shellBell" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_bell_value()))
            }
            "shellToasts" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_toasts_value()))
            }
            "shellMenu" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_menu_value()))
            }
            "shellMenuRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_menu_rows_value()))
            }
            "shellRename" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_rename_value()))
            }
            "shellConfirm" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_confirm_value()))
            }
            "shellHandoff" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_handoff_value()))
            }
            "shellHandoffRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_handoff_rows_value()))
            }
            "shellWorktree" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_worktree_value()))
            }
            "shellArchivedBar" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_archived_bar_value()))
            }
            "shellArchived" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_archived_value()))
            }
            "shellArchivedRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_archived_rows_value()))
            }
            "shellPalette" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_palette_value()))
            }
            "shellPaletteRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_palette_rows_value()))
            }
            "shellCoordinator" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_coordinator_value()))
            }
            "shellSessions" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_sessions_value()))
            }
            "shellSessionRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_session_rows_value()))
            }
            "shellSessionAgents" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_session_agent_rows_value()))
            }
            "shellSessionProjects" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_session_project_rows_value()))
            }
            "shellDock" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_dock_value()))
            }
            "shellDockPanels" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_dock_panels_value()))
            }
            "shellDockTabs" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_dock_tabs_value()))
            }
            "shellDockRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_dock_rows_value()))
            }
            "shellChanges" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_changes_value()))
            }
            "shellTerminal" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_terminal_value()))
            }
            "shellTerminalRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_terminal_rows_value()))
            }
            "shellUsage" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_usage_value()))
            }
            "shellUsageRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_usage_rows_value()))
            }
            "shellUsageLimits" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_usage_limit_rows_value()))
            }
            "shellFind" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_find_value()))
            }
            "shellMachine" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_machine_value()))
            }
            "shellEnvironment" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_environment_value()))
            }
            "shellFork" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_fork_value()))
            }
            "shellSpaces" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_spaces_value()))
            }
            "shellShell" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.shell_shell_value()))
            }
            "requestStack" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.requests_stack_value()))
            }
            "requestCard" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.requests_card_value()))
            }
            "requestToasts" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(Value::list(
                    self.request_toasts
                        .iter()
                        .map(requests::RequestToast::to_value)
                        .collect(),
                )))
            }
            "secretCatch" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.secret_catch_value()))
            }
            "expiredNotice" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.expired_notice_value()))
            }
            "requestCancelTurn" => {
                let frames = self.requests_key(store, "escape");
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "requestKey" => {
                let frames = self.requests_key(store, &arg_str(args, 0));
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "requestChoose" => {
                // A bogus index chooses nothing; cast to usize
                // -1/NaN would confirm the first option.
                let frames = match arg_index(args, 0) {
                    Some(index) => self.requests_choose(store, index),
                    None => Vec::new(),
                };
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "requestPrimary" => {
                let frames = self.requests_primary(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "requestSecondary" => {
                let frames = self.requests_secondary(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "requestDeclineOpen" => {
                self.requests_decline_open();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "requestDeclineNote" => {
                // A missing/non-string text arg names no
                // edit: reading it as "" would wipe the
                // draft the user never cleared.
                if let Some(text) = arg_str_opt(args, 0) {
                    self.requests_decline_note(text);
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "requestDeclineSubmit" => {
                let frames = self.requests_decline_submit(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "requestDeclineCancel" => {
                self.requests_decline_cancel();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "requestToggleWell" => {
                self.requests_toggle_well();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "requestOpen" => {
                self.requests_open();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "requestToggleCollapsed" => {
                self.requests_toggle_collapsed();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "questionCustom" => {
                // Bogus text keeps the draft (above).
                if let Some(text) = arg_str_opt(args, 0) {
                    self.question_custom(text);
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "questionNext" => {
                let frames = self.question_next(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "questionBack" => {
                self.question_back();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "questionEditStep" => {
                if let Some(step) = arg_index(args, 0) {
                    self.question_edit_step(step);
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "questionHold" => {
                let frames = self.question_hold(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "asyncCustom" => {
                // Bogus text keeps the draft (above).
                if let Some(text) = arg_str_opt(args, 0) {
                    self.async_custom(text);
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "asyncNext" => {
                let frames = self.async_next(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "asyncBack" => {
                self.async_back();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "secretValue" => {
                // Bogus text keeps the draft (above).
                if let Some(text) = arg_str_opt(args, 0) {
                    self.secret_value(text);
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "secretToggleReveal" => {
                self.secret_toggle_reveal();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "secretSubmit" => {
                let frames = self.secret_submit(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "secretKeep" => {
                self.secret_keep();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "secretStoreOpen" => {
                self.secret_store_open();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "secretStoreCancel" => {
                self.secret_store_cancel();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "secretManualValue" => {
                // Bogus text keeps the draft (above).
                if let Some(text) = arg_str_opt(args, 0) {
                    self.secret_manual_value_set(text);
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "secretManualCancel" => {
                self.secret_manual_cancel();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "secretName" => {
                // Bogus text keeps the draft (above).
                if let Some(text) = arg_str_opt(args, 0) {
                    self.secret_name(text);
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "secretFile" => {
                // As the text drafts above, plus the daemon
                // re-check: a bogus file arg must not replace
                // the chosen target or check "" with it.
                let frames = match arg_str_opt(args, 0) {
                    Some(text) => self.secret_file(store, text),
                    None => Vec::new(),
                };
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "secretConfirm" => {
                let frames = self.secret_confirm(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "loginCode" => {
                // Bogus text keeps the draft (above).
                if let Some(text) = arg_str_opt(args, 0) {
                    self.login_code(text);
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "loginSubmitCode" => {
                let frames = self.login_submit_code(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "loginCallback" => {
                // Bogus text keeps the draft (above).
                if let Some(text) = arg_str_opt(args, 0) {
                    self.login_callback_draft(text);
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "loginSubmitCallback" => {
                let frames = self.login_submit_callback(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "proposalToggle" => {
                // An empty/missing path names no change row;
                // toggling "" would flip a junk row.
                if let Some(path) = arg_str_opt(args, 0).filter(|p| !p.is_empty()) {
                    self.proposal_toggle(&path);
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "proposalBrief" => {
                // Bogus text keeps the draft (above).
                if let Some(text) = arg_str_opt(args, 0) {
                    self.proposal_brief(text);
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "proposalAccept" => {
                let frames = self.proposal_accept(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "proposalDecline" => {
                let frames = self.proposal_decline(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "visualSend" => {
                let frames = self.visual_send(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "visualSkip" => {
                let frames = self.visual_skip(store);
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "visualReply" => {
                // A missing/non-string/blank reply names no
                // answer: submitting "" would resolve the
                // card with an empty reply nobody typed.
                let frames = match arg_str_opt(args, 0).filter(|t| !t.trim().is_empty()) {
                    Some(text) => self.visual_reply(store, &text),
                    None => Vec::new(),
                };
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "recordChangeAnswer" => {
                // All three parts must be text and the
                // correction non-blank; reading a bogus part
                // as "" would queue a junk correction.
                let frames = match (
                    arg_str_opt(args, 0),
                    arg_str_opt(args, 1),
                    arg_str_opt(args, 2).filter(|t| !t.trim().is_empty()),
                ) {
                    (Some(question), Some(chose), Some(rather)) => {
                        self.record_change_answer(store, &question, &chose, &rather)
                    }
                    _ => Vec::new(),
                };
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "recordReplyInChat" => {
                // As recordChangeAnswer: a bogus/blank answer
                // queues nothing.
                let frames = match (
                    arg_str_opt(args, 0),
                    arg_str_opt(args, 1).filter(|t| !t.trim().is_empty()),
                ) {
                    (Some(question), Some(answer)) => {
                        self.record_reply_in_chat(store, &question, &answer)
                    }
                    _ => Vec::new(),
                };
                self.send_frames(store, &frames);
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "settingsFire" => {
                // args: action, action arg, text, number, flag
                // (the contract's typed 5-tuple). A missing or
                // mistyped part names no fire: synthesizing
                // ""/0/Bool(false) here would defeat the
                // downstream bogus guards and wipe a search,
                // persist a 0, or flip a switch off.
                let (
                    Some(action),
                    Some(arg),
                    Some(text),
                    Some(Value::Number(number)),
                    Some(Value::Bool(flag)),
                ) = (
                    arg_str_opt(args, 0).filter(|a| !a.is_empty()),
                    arg_str_opt(args, 1),
                    arg_str_opt(args, 2),
                    args.get(3),
                    args.get(4),
                )
                else {
                    return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                };
                let number = *number;
                let flag = *flag;
                let fire_args: Vec<Value> = match action.as_str() {
                    "settingsEdit" => vec![Value::str(&arg), Value::str(&text)],
                    "settingsToggle" => vec![Value::str(&arg), Value::Bool(flag)],
                    "settingsNumber" | "settingsMixedUse" => {
                        vec![Value::str(&arg), Value::Number(number)]
                    }
                    "settingsLocal" => vec![
                        Value::str(&arg),
                        Value::str(&text),
                        Value::Number(number),
                        Value::Bool(flag),
                    ],
                    // Handlers that read the switch value at args[0].
                    "accountAddAdvanced"
                    | "accountAddMakeDefault"
                    | "pairingElevated"
                    | "exposureToggle"
                    | "machinesEnabled"
                    | "machinesFollowUpdates"
                    | "machinesKeepReachable"
                    | "machineRemoveStolen"
                    | "accountLoginFinish" => {
                        vec![Value::Bool(flag), Value::str(&text), Value::Number(number)]
                    }
                    // Handlers that read (id, switch) at args[0..2].
                    "accountSuggest" => vec![Value::str(&arg), Value::Bool(flag)],
                    // Select rows whose handler reads a number at args[0].
                    "pairingExpiry" => {
                        vec![Value::Number(text.parse().unwrap_or(number))]
                    }
                    _ => vec![
                        Value::str(if arg.is_empty() { &text } else { &arg }),
                        Value::str(&text),
                        Value::Number(number),
                        Value::Bool(flag),
                    ],
                };
                self.settings_answer(store, &action, &fire_args)
            }
            "requestToastDismiss" => {
                // An empty/missing key names no toast;
                // dismissing "" would drop a junk-key toast.
                if let Some(key) = arg_str_opt(args, 0).filter(|k| !k.is_empty()) {
                    self.request_toasts.retain(|toast| toast.key != key);
                }
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "expiredRestore" => {
                let _ = self.requests_expired_restore();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "expiredDismiss" => {
                self.requests_expired_dismiss();
                self.announce();
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "exportState" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.export_value()))
            }
            "m7Dock" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.m7_dock_value()))
            }
            "m7ChangeRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.m7_change_rows_value()))
            }
            "m7StashRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.m7_stash_rows_value()))
            }
            "m7FileRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.m7_file_rows_value()))
            }
            "m7Editor" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.m7_editor_value()))
            }
            "m7EditorTabRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.m7_editor_tab_rows_value()))
            }
            "m7HistoryRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.m7_history_rows_value()))
            }
            "m7PullRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.m7_pull_rows_value()))
            }
            "m7PreviewRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.m7_preview_rows_value()))
            }
            "m7DiffCommentRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.m7_diff_comment_rows_value()))
            }
            "patchLineRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.patch_line_rows_value()))
            }
            "m7GitLogRows" => {
                store.observe_topic(TOPIC);
                Ok(Answer::Now(self.m7_git_log_rows_value()))
            }
            _ => return None,
        };
        Some(result)
    }
}
