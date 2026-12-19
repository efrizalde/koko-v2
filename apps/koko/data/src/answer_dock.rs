//! M7 dock action and settings-panel answer arms.

use crate::*;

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
                use koko_core::dock::{DockIntent, DockTab, StashAction};
                let path = arg_str(args, 0);
                let some_path = (!path.is_empty()).then_some(path.clone());
                match source {
                    "dockM7CommentOpen" => {
                        self.comment_path = path;
                        self.comment_line = 0;
                        self.comment_side = "RIGHT".to_string();
                        self.comment_draft.clear();
                        self.announce();
                        return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                    }
                    "dockM7CommentOpenLine" => {
                        self.comment_path = path;
                        self.comment_line = arg_f64(args, 1) as u32;
                        self.comment_side = arg_str(args, 2);
                        self.comment_draft.clear();
                        self.announce();
                        return Some(Ok(Answer::Now(Reply { ok: true }.to_value())));
                    }
                    "dockM7CommentDraft" => {
                        self.comment_draft = path;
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
                        let frames = self.apply_dock_intent(
                            store,
                            DockIntent::RemoveDiffComment(arg_f64(args, 0) as usize),
                        );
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
                    "dockM7StashAction" => DockIntent::StashAction {
                        index: arg_f64(args, 0) as u32,
                        action: match arg_str(args, 1).as_str() {
                            "pop" => StashAction::Pop,
                            "drop" => StashAction::Drop,
                            _ => StashAction::Apply,
                        },
                    },
                    "dockM7CommitDraft" => DockIntent::EditCommitDraft(path),
                    "dockM7Commit" => DockIntent::Commit {
                        include_unstaged: matches!(args.first(), Some(Value::Bool(true))),
                    },
                    "dockM7OpenFolder" => DockIntent::OpenFolder(path),
                    "dockM7OpenFile" => DockIntent::OpenFile(path),
                    "dockM7EditorEdited" => DockIntent::EditorEdited(path),
                    "dockM7EditorClose" => DockIntent::EditorClosed(path),
                    "dockM7HistoryFilter" => DockIntent::SetHistoryFilter {
                        query: path,
                        failures_only: matches!(args.get(1), Some(Value::Bool(true))),
                    },
                    "dockM7PullAction" => DockIntent::PullAction {
                        number: arg_f64(args, 0) as u64,
                        action: match arg_str(args, 1).as_str() {
                            "approve" => koko_protocol::dock::PrActionKind::Approve,
                            "enqueue" => koko_protocol::dock::PrActionKind::Enqueue,
                            _ => koko_protocol::dock::PrActionKind::Merge,
                        },
                    },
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
