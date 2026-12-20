//! M7 dock action and settings-panel answer arms.

use crate::*;

/// Stash verb from the Contract; an unknown verb names no
/// action (defaulting to apply would mutate the worktree for
/// a verb nobody chose).
pub(crate) fn stash_action(verb: &str) -> Option<koko_core::dock::StashAction> {
    use koko_core::dock::StashAction;
    match verb {
        "apply" => Some(StashAction::Apply),
        "pop" => Some(StashAction::Pop),
        "drop" => Some(StashAction::Drop),
        _ => None,
    }
}

/// Pull-request verb from the Contract; an unknown verb names
/// no action (defaulting to merge would land a PR nobody
/// chose to merge).
pub(crate) fn pr_action(verb: &str) -> Option<koko_protocol::dock::PrActionKind> {
    use koko_protocol::dock::PrActionKind;
    match verb {
        "merge" => Some(PrActionKind::Merge),
        "approve" => Some(PrActionKind::Approve),
        "enqueue" => Some(PrActionKind::Enqueue),
        _ => None,
    }
}

impl Koko {
    /// Answers the sources this module owns; `None` falls through
    /// to the next answer module (split from `lib.rs` `answer`).
    pub(crate) fn answer_dock(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Option<Result<Answer, DataError>> {
        let result = match source {
            "dockM7Panel"
            | "dockM7Refresh"
            | "dockM7ToggleChecked"
            | "dockM7Stage"
            | "dockM7Unstage"
            | "dockM7Discard"
            | "dockM7DiscardConfirm"
            | "dockM7DiscardCancel"
            | "dockM7Stash"
            | "dockM7StashAction"
            | "dockM7CommitDraft"
            | "dockM7Commit"
            | "dockM7Push"
            | "dockM7OpenFolder"
            | "dockM7OpenFile"
            | "dockM7EditorEdited"
            | "dockM7EditorClose"
            | "dockM7HistoryFilter"
            | "dockM7PullAction"
            | "dockM7MergeMethod"
            | "dockM7PreviewOpen"
            | "dockM7CommentOpen"
            | "dockM7CommentOpenLine"
            | "dockM7CommentDraft"
            | "dockM7CommentQueue"
            | "dockM7CommentRemove"
            | "dockM7CommentSend"
            | "dockM7GitLog"
            | "dockM7Draft" => {
                use koko_core::dock::{DockIntent, DockTab};
                let path = arg_str(args, 0);
                let some_path = (!path.is_empty()).then_some(path.clone());
                match source {
                    // An empty path names no file: opening it
                    // would wipe the in-progress comment draft.
                    "dockM7CommentOpen" if path.trim().is_empty() => {
                        return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                    }
                    "dockM7CommentOpen" => {
                        // Padding is not part of the path: the
                        // queued comment must name the canonical
                        // file, like the core dock intents fold.
                        self.comment_path = path.trim().to_string();
                        self.comment_line = 0;
                        self.comment_side = "RIGHT".to_string();
                        self.comment_draft.clear();
                        self.announce();
                        return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                    }
                    "dockM7CommentOpenLine" if path.trim().is_empty() => {
                        return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                    }
                    "dockM7CommentOpenLine" => {
                        self.comment_path = path.trim().to_string();
                        self.comment_line = arg_index(args, 1)
                            .and_then(|line| u32::try_from(line).ok())
                            .unwrap_or(0);
                        // Only the two diff sides exist; anything
                        // else would ride to the daemon verbatim.
                        self.comment_side = if arg_str(args, 2).trim() == "LEFT" {
                            "LEFT".to_string()
                        } else {
                            "RIGHT".to_string()
                        };
                        self.comment_draft.clear();
                        self.announce();
                        return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                    }
                    "dockM7CommentDraft" => {
                        // Missing/non-string keeps the draft;
                        // an explicit "" still clears it.
                        let Some(draft) = arg_str_opt(args, 0) else {
                            return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                        };
                        self.comment_draft = draft;
                        self.announce();
                        return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                    }
                    "dockM7CommentQueue" => {
                        if !self.comment_path.is_empty() && !self.comment_draft.trim().is_empty() {
                            let comment = koko_core::dock::DiffComment {
                                path: std::mem::take(&mut self.comment_path),
                                line: std::mem::take(&mut self.comment_line),
                                side: std::mem::replace(
                                    &mut self.comment_side,
                                    "RIGHT".to_string(),
                                ),
                                body: std::mem::take(&mut self.comment_draft),
                            };
                            let frames = self
                                .apply_dock_intent(store, DockIntent::QueueDiffComment(comment));
                            self.send_frames(store, &frames);
                        }
                        return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                    }
                    "dockM7CommentRemove" => {
                        // A bogus index removes nothing; cast to
                        // usize it would saturate to the first
                        // queued comment.
                        let Some(index) = arg_index(args, 0) else {
                            return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                        };
                        let frames =
                            self.apply_dock_intent(store, DockIntent::RemoveDiffComment(index));
                        self.send_frames(store, &frames);
                        return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                    }
                    "dockM7CommentSend" => {
                        if let Some(effect) = koko_core::dock::take_diff_comments(&mut self.dock)
                            && let koko_core::dock::DockEffect::SendDiffCommentsToComposer(comments) =
                                effect
                        {
                            self.append_diff_comments(&comments);
                        }
                        self.announce();
                        return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                    }
                    "dockM7GitLog" => {
                        self.request_git_log(store);
                        return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                    }
                    "dockM7Panel" if path == "changes" => {
                        self.request_git_log(store);
                    }
                    _ => {}
                }
                // An empty path names no file: toggling it
                // would put "" in the checked set a bulk stage
                // sends to the daemon, and opening/previewing
                // it would act on nothing the user picked.
                // A whitespace-only path is not the explicit
                // "" bulk/root form either: stage/unstage/
                // discard/open-folder on it would act on a
                // junk path (or, read as bulk, on everything).
                if (path.trim().is_empty()
                    && matches!(
                        source,
                        "dockM7ToggleChecked" | "dockM7OpenFile" | "dockM7PreviewOpen"
                    ))
                    || (!path.is_empty()
                        && path.trim().is_empty()
                        && matches!(
                            source,
                            "dockM7Stage" | "dockM7Unstage" | "dockM7Discard" | "dockM7OpenFolder"
                        ))
                {
                    return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                }
                // A missing/non-string path is not the
                // explicit "" form: stage/unstage/discard
                // would bulk-act on the checked set and
                // open-folder would jump to the root, and a
                // missing text arg would wipe the commit
                // draft / editor buffer it reads as "".
                if arg_str_opt(args, 0).is_none()
                    && matches!(
                        source,
                        "dockM7Stage"
                            | "dockM7Unstage"
                            | "dockM7Discard"
                            | "dockM7OpenFolder"
                            | "dockM7CommitDraft"
                            | "dockM7EditorEdited"
                    )
                {
                    return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                }
                if source == "dockM7HistoryFilter" {
                    // Read the current filter from the dock the
                    // intent will land on, not a parked one.
                    self.dock_switch();
                }
                let intent = match source {
                    "dockM7Panel" => match path.as_str() {
                        "changes" => DockIntent::SelectTab(DockTab::Changes),
                        "explorer" => DockIntent::SelectTab(DockTab::Files),
                        _ => return Some(Ok(Answer::Now(Reply { ok: true }.to_value()))),
                    },
                    "dockM7Refresh" => DockIntent::SelectTab(DockTab::Changes),
                    "dockM7ToggleChecked" => DockIntent::ToggleChecked(path),
                    "dockM7Stage" => DockIntent::Stage(some_path),
                    "dockM7Unstage" => DockIntent::Unstage(some_path),
                    "dockM7Discard" => DockIntent::RequestDiscard(some_path),
                    "dockM7DiscardConfirm" => DockIntent::ConfirmDiscard,
                    "dockM7DiscardCancel" => DockIntent::CancelDiscard,
                    "dockM7Stash" => DockIntent::StashChecked {
                        include_untracked: matches!(args.first(), Some(Value::Bool(true))),
                    },
                    "dockM7StashAction" => {
                        let (Some(index), Some(action)) = (
                            arg_index(args, 0).and_then(|i| u32::try_from(i).ok()),
                            stash_action(&arg_str(args, 1)),
                        ) else {
                            return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                        };
                        DockIntent::StashAction { index, action }
                    }
                    "dockM7CommitDraft" => DockIntent::EditCommitDraft(path),
                    "dockM7Commit" => DockIntent::Commit {
                        include_unstaged: matches!(args.first(), Some(Value::Bool(true))),
                    },
                    "dockM7OpenFolder" => DockIntent::OpenFolder(path),
                    "dockM7OpenFile" => DockIntent::OpenFile(path),
                    "dockM7EditorEdited" => DockIntent::EditorEdited(path),
                    "dockM7EditorClose" => DockIntent::EditorClosed(path),
                    "dockM7HistoryFilter" => DockIntent::SetHistoryFilter {
                        // A missing/non-string query keeps the
                        // live filter instead of clearing it.
                        query: arg_str_opt(args, 0)
                            .unwrap_or_else(|| self.dock.history_query.clone()),
                        // A bogus switch arg keeps the chosen
                        // filter instead of reading as off.
                        failures_only: crate::settings_ui::arg_bool_opt(args, 1)
                            .unwrap_or(self.dock.history_failures_only),
                    },
                    "dockM7PullAction" => {
                        let (Some(number), Some(action)) = (
                            arg_index(args, 0)
                                .and_then(|n| u64::try_from(n).ok())
                                .filter(|n| *n > 0),
                            pr_action(&arg_str(args, 1)),
                        ) else {
                            return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                        };
                        DockIntent::PullAction { number, action }
                    }
                    "dockM7MergeMethod" => DockIntent::SetMergeMethod(path),
                    "dockM7PreviewOpen" => DockIntent::PreviewOpened(path),
                    "dockM7Draft" => DockIntent::RequestCommitDraft,
                    _ => DockIntent::Push { force: false },
                };
                let frames = self.apply_dock_intent(store, intent);
                self.send_frames(store, &frames);
                Ok(Answer::Now(Reply { ok: true }.to_value()))
            }
            "settingsPanel"
            | "railUsageRows"
            | "usageSummaryRows"
            | "accountListRows"
            | "settingsSearchRows"
            | "iconPackRows"
            | "settingsPanelOpen"
            | "settingsRefresh"
            | "settingsPanelSearch"
            | "setPrivacyMask"
            | "pickIconPack" => self.m6_settings_answer(store, source, args),
            _ => return None,
        };
        Some(result)
    }
}
