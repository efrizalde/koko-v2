//! Dock data wiring (M7): maps `koko_core::dock` effects to daemon
//! method + params, parses results back into dock intents, and builds
//! the JSON rows the Contract dock section renders.
//!
//! Dispatch: [`dispatch_effect`] issues an effect through the
//! link's typed dock pendings (`Link::dock_call`); results return
//! as `LinkEvent::Dock`/`DockFailed` and [`dock_intent`] folds
//! them into `koko_core::dock` intents. `lib.rs` owns the
//! `DockState` and runs this on every link event. The changes,
//! files/editor, terminal-history, preview-server, and pulls
//! sections render in the shell dock; nothing here fabricates
//! daemon state.

use koko_client::dock::DockResult;
use koko_client::link::{Link, LinkEvent, LinkOutput};
use koko_core::dock::{DockEffect, DockIntent, DockState, EditorTab, SaveState, StashAction};
use koko_protocol::dock::{
    FilesListParams, FilesReadParams, FilesWriteParams, GitCommitDraftParams, GitCommitParams,
    GitPathsParams, GitPushParams, GitStashActionParams, GitStashCreateParams, GitStashListResult,
    GitStatus, GitStatusParams, PrActionParams, PrListParams, PrListResult,
    PreviewServersListParams, TerminalsHistoryListParams, TerminalsHistoryListResult,
    TerminalsListParams,
};
use koko_protocol::methods;
use serde_json::{Value, json};

/// Context ids the data layer owns (selection state lives in `lib.rs`).
#[derive(Debug, Clone, Default)]
pub struct DockContext {
    /// Selected thread, for git/terminal/preview calls.
    pub thread_id: String,
    /// Selected project, for files/pulls calls.
    pub project_id: String,
    /// Additional-folder root, when acting on one.
    pub root_id: Option<String>,
}

/// One daemon call to issue: method name plus JSON params.
#[derive(Debug, Clone, PartialEq)]
pub struct DockCall {
    /// Wire method (`koko_protocol::methods`).
    pub method: &'static str,
    /// Serialized params.
    pub params: Value,
}

fn call<T: serde::Serialize>(method: &'static str, params: &T) -> Option<DockCall> {
    serde_json::to_value(params)
        .ok()
        .map(|params| DockCall { method, params })
}

/// Translate an effect into a daemon call, when it is one. Composer
/// handoff and user notifications are shell-side, not daemon calls.
#[must_use]
pub fn effect_call(effect: &DockEffect, state: &DockState, ctx: &DockContext) -> Option<DockCall> {
    match effect {
        DockEffect::RefreshGitStatus => call(
            methods::git::STATUS,
            &GitStatusParams {
                thread_id: ctx.thread_id.clone(),
                root_id: ctx.root_id.clone(),
            },
        ),
        DockEffect::Stage(paths) => call(methods::git::STAGE, &paths_params(ctx, paths)),
        DockEffect::Unstage(paths) => call(methods::git::UNSTAGE, &paths_params(ctx, paths)),
        DockEffect::Discard(paths) => call(methods::git::DISCARD, &paths_params(ctx, paths)),
        DockEffect::StashCreate { include_untracked } => call(
            methods::git::STASH_CREATE,
            &GitStashCreateParams {
                thread_id: ctx.thread_id.clone(),
                message: None,
                include_untracked: *include_untracked,
            },
        ),
        DockEffect::RefreshStashes => call(
            methods::git::STASH_LIST,
            &GitStatusParams {
                thread_id: ctx.thread_id.clone(),
                root_id: None,
            },
        ),
        DockEffect::StashAction { index, action } => call(
            match action {
                StashAction::Apply => methods::git::STASH_APPLY,
                StashAction::Pop => methods::git::STASH_POP,
                StashAction::Drop => methods::git::STASH_DROP,
            },
            &GitStashActionParams {
                thread_id: ctx.thread_id.clone(),
                index: *index,
            },
        ),
        DockEffect::Commit { include_unstaged } => call(
            methods::git::COMMIT,
            &GitCommitParams {
                thread_id: ctx.thread_id.clone(),
                root_id: ctx.root_id.clone(),
                message: (!state.commit_draft.trim().is_empty())
                    .then(|| state.commit_draft.clone()),
                include_unstaged: Some(*include_unstaged),
            },
        ),
        DockEffect::Push { force } => {
            let git = state.git.as_ref()?;
            call(
                methods::git::PUSH,
                &GitPushParams {
                    thread_id: ctx.thread_id.clone(),
                    root_id: ctx.root_id.clone(),
                    force: *force,
                    // Force push names exactly what it overwrites.
                    confirm_branch: force.then(|| git.branch.clone()).flatten(),
                    confirm_remote: force.then(|| git.remote.clone()).flatten(),
                },
            )
        }
        DockEffect::SaveEditor { path } => {
            let tab = state.editor_tabs.iter().find(|t| &t.path == path)?;
            if tab.read_only {
                return None;
            }
            call(
                methods::files::WRITE,
                &FilesWriteParams {
                    project_id: ctx.project_id.clone(),
                    path: tab.path.clone(),
                    content: tab.content.clone(),
                    expected_version: tab.version.clone(),
                    root_id: ctx.root_id.clone(),
                    encoding: tab.encoding.clone(),
                    convert_to_utf8: false,
                },
            )
        }
        DockEffect::RefreshHistory => call(
            methods::terminals::HISTORY_LIST,
            &TerminalsHistoryListParams {
                query: (!state.history_query.is_empty()).then(|| state.history_query.clone()),
                thread_id: Some(ctx.thread_id.clone()),
                project_id: None,
                failures_only: state.history_failures_only,
                limit: Some(100),
            },
        ),
        DockEffect::PullAction {
            number,
            action,
            merge_method,
        } => call(
            methods::github_pr::ACTION,
            &PrActionParams {
                project_id: ctx.project_id.clone(),
                number: *number,
                action: *action,
                merge_method: merge_method.clone(),
                ..Default::default()
            },
        ),
        DockEffect::ListFiles(folder) => call(
            methods::files::LIST,
            &FilesListParams {
                project_id: ctx.project_id.clone(),
                path: folder.clone(),
                thread_id: (!ctx.thread_id.is_empty()).then(|| ctx.thread_id.clone()),
                root_id: ctx.root_id.clone(),
            },
        ),
        DockEffect::ReadFile(path) => call(
            methods::files::READ,
            &FilesReadParams {
                project_id: ctx.project_id.clone(),
                path: path.clone(),
                max_bytes: 512 * 1024,
                root_id: ctx.root_id.clone(),
                ..Default::default()
            },
        ),
        DockEffect::ListTerminals => call(
            methods::terminals::LIST,
            &TerminalsListParams {
                thread_id: (!ctx.thread_id.is_empty()).then(|| ctx.thread_id.clone()),
            },
        ),
        DockEffect::ListPreviewServers => call(
            methods::previews::SERVERS_LIST,
            &PreviewServersListParams {
                thread_id: (!ctx.thread_id.is_empty()).then(|| ctx.thread_id.clone()),
            },
        ),
        DockEffect::ListPulls => call(
            methods::github_pr::LIST,
            &PrListParams {
                project_id: ctx.project_id.clone(),
                state: "open".to_string(),
                limit: 30,
            },
        ),
        DockEffect::CommitDraft => call(
            methods::git::COMMIT_DRAFT,
            &GitCommitDraftParams {
                thread_id: ctx.thread_id.clone(),
                root_id: ctx.root_id.clone(),
            },
        ),
        DockEffect::SendDiffCommentsToComposer(_) | DockEffect::NotifyTerminal { .. } => None,
    }
}

fn paths_params(ctx: &DockContext, paths: &[String]) -> GitPathsParams {
    GitPathsParams {
        thread_id: ctx.thread_id.clone(),
        root_id: ctx.root_id.clone(),
        paths: paths.to_vec(),
    }
}

/// Parse a dock call result into the intent that folds it. `None` for
/// methods whose result needs no fold (or a malformed payload, which
/// the caller surfaces as `DockIntent::Failed`).
#[must_use]
pub fn result_intent(method: &str, result: Value) -> Option<DockIntent> {
    match method {
        methods::git::STATUS
        | methods::git::STAGE
        | methods::git::UNSTAGE
        | methods::git::DISCARD
        | methods::git::STASH_CREATE
        | methods::git::STASH_APPLY
        | methods::git::STASH_POP
        | methods::git::STASH_DROP => serde_json::from_value::<GitStatus>(result)
            .ok()
            .map(|s| DockIntent::GitStatusLoaded(Box::new(s))),
        methods::git::STASH_LIST => serde_json::from_value::<GitStashListResult>(result)
            .ok()
            .map(|r| DockIntent::StashesLoaded(r.stashes)),
        methods::terminals::HISTORY_LIST => {
            serde_json::from_value::<TerminalsHistoryListResult>(result)
                .ok()
                .map(|r| DockIntent::HistoryLoaded(r.entries))
        }
        methods::github_pr::LIST => serde_json::from_value::<PrListResult>(result)
            .ok()
            .map(|r| DockIntent::PullsLoaded(r.pull_requests)),
        _ => None,
    }
}

/// Issue one dock effect through the link's typed dock pendings.
/// Shell-side effects (composer handoff, terminal notify) and
/// effects whose params cannot be built send nothing. The editor
/// path rides as the pending context so the write result folds
/// back onto its tab.
pub fn dispatch_effect(
    link: &mut Link,
    effect: &DockEffect,
    state: &DockState,
    ctx: &DockContext,
) -> LinkOutput {
    let Some(call) = effect_call(effect, state, ctx) else {
        return LinkOutput::default();
    };
    let context = match effect {
        DockEffect::SaveEditor { path } | DockEffect::ReadFile(path) => Some(path.clone()),
        DockEffect::ListFiles(folder) => Some(folder.clone()),
        _ => None,
    };
    link.dock_call(call.method, call.params, context)
}

/// Fold one link event into a dock intent, when it is a dock
/// result/failure/notification. Results with no reducer intent
/// (commit/push/PR-action acks, terminal output bytes) return
/// `None`; see [`follow_up_effect`] for the refresh they trigger.
#[must_use]
pub fn dock_intent(event: &LinkEvent) -> Option<DockIntent> {
    match event {
        LinkEvent::Dock {
            context, result, ..
        } => typed_intent(context.as_deref(), result),
        LinkEvent::DockFailed {
            method,
            context,
            message,
        } => Some(
            if matches!(
                *method,
                methods::files::WRITE | methods::thread_files::WRITE
            ) && let Some(path) = context
            {
                DockIntent::EditorSaveFailed {
                    path: path.clone(),
                    error: message.clone(),
                }
            } else {
                DockIntent::Failed(message.clone())
            },
        ),
        LinkEvent::TerminalActivity(note) => Some(DockIntent::TerminalActivity((**note).clone())),
        LinkEvent::PreviewOpenRequested(note) => {
            Some(DockIntent::PreviewOpened(note.target.clone()))
        }
        _ => None,
    }
}

/// Typed result -> reducer intent. `context` is the pending echo
/// (editor path for reads/writes, folder for listings).
#[must_use]
pub fn typed_intent(context: Option<&str>, result: &DockResult) -> Option<DockIntent> {
    Some(match result {
        DockResult::GitStatus(status) => DockIntent::GitStatusLoaded(status.clone()),
        DockResult::GitStashes(list) => DockIntent::StashesLoaded(list.stashes.clone()),
        DockResult::GitCommitDraft(draft) => DockIntent::EditCommitDraft(draft.message.clone()),
        DockResult::FilesList(list) => DockIntent::EntriesLoaded {
            folder: context.unwrap_or_default().to_string(),
            entries: list.entries.clone(),
        },
        DockResult::FilesRead(read) => DockIntent::EditorOpened(EditorTab {
            path: context.unwrap_or_default().to_string(),
            content: read.content.clone(),
            version: read.version.clone(),
            encoding: read.encoding.clone(),
            read_only: read.read_only || read.binary || read.truncated,
            ..Default::default()
        }),
        DockResult::FilesWrite(write) => DockIntent::EditorSaved {
            path: context.unwrap_or_default().to_string(),
            version: write.version.clone(),
        },
        DockResult::TerminalCreated(info) => {
            return Some(DockIntent::SelectTerminal(info.id.clone()));
        }
        DockResult::Terminals(list) => DockIntent::TerminalsLoaded(list.terminals.clone()),
        DockResult::History(list) => DockIntent::HistoryLoaded(list.entries.clone()),
        DockResult::PreviewServers(list) => DockIntent::PreviewServersLoaded(list.servers.clone()),
        DockResult::Pulls(list) => DockIntent::PullsLoaded(list.pull_requests.clone()),
        _ => return None,
    })
}

/// Refresh a successful mutation should trigger because its own
/// result carries no fresh state (commit/push answer with ids,
/// not status). `None` when the result already folded fresh
/// state or the caller re-lists (PR actions).
#[must_use]
pub fn follow_up_effect(event: &LinkEvent) -> Option<DockEffect> {
    match event {
        LinkEvent::Dock { method, result, .. } => match **result {
            DockResult::GitCommit(_) | DockResult::GitPush(_) => Some(DockEffect::RefreshGitStatus),
            // Stash verbs answer with fresh status; the stash list
            // itself is stale until re-listed.
            DockResult::GitStatus(_)
                if matches!(
                    *method,
                    methods::git::STASH_CREATE
                        | methods::git::STASH_APPLY
                        | methods::git::STASH_POP
                        | methods::git::STASH_DROP
                ) =>
            {
                Some(DockEffect::RefreshStashes)
            }
            // PR actions ack with no fresh list.
            DockResult::Ack(_) if *method == methods::github_pr::ACTION => {
                Some(DockEffect::ListPulls)
            }
            _ => None,
        },
        _ => None,
    }
}

/// JSON rows for the Contract dock section: changes, editor tabs,
/// terminals, history (masked), preview servers, pulls.
#[must_use]
pub fn dock_rows(state: &DockState) -> Value {
    json!({
        "open": state.open,
        "tab": format!("{:?}", state.tab).to_lowercase(),
        "branch": state.git.as_ref().and_then(|g| g.branch.clone()),
        "writesAllowed": state.git_writes_allowed(),
        "operation": state.git.as_ref().and_then(|g| g.operation.clone()),
        "changes": state.change_rows().iter().map(|f| json!({
            "path": f.path, "oldPath": f.old_path, "staged": f.staged,
            "unstaged": f.unstaged, "untracked": f.untracked, "conflicted": f.conflicted,
            "checked": state.checked.contains(&f.path),
            "canStage": f.can_stage(), "canUnstage": f.can_unstage(),
        })).collect::<Vec<_>>(),
        "discardConfirm": state.discard_confirm,
        "stashes": state.stashes.iter().map(|s| json!({
            "index": s.index, "message": s.message, "createdAt": s.created_at,
        })).collect::<Vec<_>>(),
        "diffComments": state.diff_comments.iter().map(|c| json!({
            "path": c.path, "line": c.line, "side": c.side, "body": c.body,
        })).collect::<Vec<_>>(),
        "editorTabs": state.editor_tabs.iter().enumerate().map(|(i, t)| json!({
            "path": t.path, "active": i == state.active_editor, "readOnly": t.read_only,
            "saveState": match t.save {
                SaveState::Clean => "clean", SaveState::Dirty => "dirty",
                SaveState::Saving => "saving", SaveState::Conflict => "conflict",
                SaveState::Failed => "failed",
            },
        })).collect::<Vec<_>>(),
        "terminals": state.terminals.iter().map(|t| json!({
            "id": t.info.id, "title": t.info.title, "cwd": t.info.cwd, "alive": t.info.alive,
            "badge": t.badge.map(|b| format!("{b:?}").to_lowercase()),
            "active": state.active_terminal.as_deref() == Some(t.info.id.as_str()),
        })).collect::<Vec<_>>(),
        // Display form only: secret-like commands never render raw.
        "history": state.history_rows().iter().map(|e| json!({
            "id": e.id, "command": e.display_command, "cwd": e.cwd,
            "exitCode": e.exit_code, "secretLike": e.secret_like,
        })).collect::<Vec<_>>(),
        "previewServers": state.preview_servers.iter().map(|s| json!({
            "url": s.url, "port": s.port, "title": s.title, "framework": s.framework,
            "inProject": s.in_project,
        })).collect::<Vec<_>>(),
        "preview": {
            "target": state.preview_target, "zoomPercent": state.preview.zoom_percent,
            "dark": state.preview.dark, "findQuery": state.preview.find_query,
            "findIndex": state.preview.find_index, "findTotal": state.preview.find_total,
        },
        "pulls": state.pull_rows().iter().map(|p| json!({
            "number": p.number, "title": p.title, "url": p.url, "isDraft": p.is_draft,
            "head": p.head, "base": p.base, "reviewDecision": p.review_decision,
            "mergeStateStatus": p.merge_state_status,
            "queueLabel": DockState::queue_label(p),
            "checks": p.checks_summary.as_ref().map(|c| json!({
                "total": c.total, "passed": c.passed, "failed": c.failed, "pending": c.pending,
            })),
        })).collect::<Vec<_>>(),
        "error": state.error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use koko_core::dock::EditorTab;
    use koko_protocol::dock::PrActionKind;

    fn ctx() -> DockContext {
        DockContext {
            thread_id: "t1".into(),
            project_id: "p1".into(),
            root_id: None,
        }
    }

    #[test]
    fn stage_and_force_push_params() {
        let mut state = DockState::default();
        state.git = Some(GitStatus {
            is_git: true,
            branch: Some("feat/x".into()),
            remote: Some("origin".into()),
            ..Default::default()
        });
        let c = effect_call(&DockEffect::Stage(vec!["a.rs".into()]), &state, &ctx()).unwrap();
        assert_eq!(c.method, "git.stage");
        assert_eq!(c.params, json!({"thread_id": "t1", "paths": ["a.rs"]}));
        let c = effect_call(&DockEffect::Push { force: true }, &state, &ctx()).unwrap();
        assert_eq!(c.params["confirm_branch"], "feat/x");
        assert_eq!(c.params["confirm_remote"], "origin");
    }

    #[test]
    fn autosave_write_preserves_version_and_encoding() {
        let mut state = DockState::default();
        state.editor_tabs.push(EditorTab {
            path: "a.txt".into(),
            content: "hi".into(),
            version: Some("v9".into()),
            encoding: Some("GBK".into()),
            ..Default::default()
        });
        let c = effect_call(
            &DockEffect::SaveEditor {
                path: "a.txt".into(),
            },
            &state,
            &ctx(),
        )
        .unwrap();
        assert_eq!(c.method, "files.write");
        assert_eq!(c.params["expected_version"], "v9");
        assert_eq!(c.params["encoding"], "GBK");
    }

    #[test]
    fn results_fold_and_rows_mask_history() {
        let intent = result_intent(
            "git.status",
            json!({"is_git": true, "dirty_files": 0, "ahead": 0, "behind": 0}),
        )
        .unwrap();
        assert!(matches!(intent, DockIntent::GitStatusLoaded(_)));
        assert!(result_intent("git.status", json!({"is_git": "nope"})).is_none());
        let mut state = DockState::default();
        state.history = vec![koko_protocol::dock::CommandHistoryEntry {
            command: "export K=secret".into(),
            display_command: "export K=***".into(),
            secret_like: true,
            ..Default::default()
        }];
        let rows = dock_rows(&state);
        assert_eq!(rows["history"][0]["command"], "export K=***");
        assert!(!rows.to_string().contains("secret\""));
        let c = effect_call(
            &DockEffect::PullAction {
                number: 2,
                action: PrActionKind::Merge,
                merge_method: Some("squash".into()),
            },
            &state,
            &ctx(),
        )
        .unwrap();
        assert_eq!(c.method, "github.pr.action");
        assert_eq!(c.params["action"], "merge");
    }
    #[test]
    fn typed_results_and_failures_fold_to_intents() {
        use koko_client::dock::DockResult;
        let ev = LinkEvent::Dock {
            method: "files.write",
            context: Some("a.txt".into()),
            result: Box::new(DockResult::FilesWrite(Box::new(
                koko_protocol::dock::FilesWriteResult {
                    version: "v3".into(),
                    size: 2,
                },
            ))),
        };
        assert_eq!(
            dock_intent(&ev),
            Some(DockIntent::EditorSaved {
                path: "a.txt".into(),
                version: "v3".into()
            })
        );
        assert!(follow_up_effect(&ev).is_none());
        let ev = LinkEvent::DockFailed {
            method: "files.write",
            context: Some("a.txt".into()),
            message: "disk full".into(),
        };
        assert_eq!(
            dock_intent(&ev),
            Some(DockIntent::EditorSaveFailed {
                path: "a.txt".into(),
                error: "disk full".into()
            })
        );
        let ev = LinkEvent::DockFailed {
            method: "git.stage",
            context: None,
            message: "index locked".into(),
        };
        assert_eq!(
            dock_intent(&ev),
            Some(DockIntent::Failed("index locked".into()))
        );
        let ev = LinkEvent::Dock {
            method: "git.commit",
            context: None,
            result: Box::new(DockResult::GitCommit(Box::default())),
        };
        assert!(dock_intent(&ev).is_none());
        assert_eq!(follow_up_effect(&ev), Some(DockEffect::RefreshGitStatus));
        // Non-dock events are not dock intents.
        assert!(dock_intent(&LinkEvent::Lagged).is_none());
    }

    #[test]
    fn dispatch_issues_typed_pending_only_when_live() {
        let mut link = Link::new();
        let state = DockState::default();
        // Not live yet: nothing is sent, nothing is queued.
        let out = dispatch_effect(&mut link, &DockEffect::RefreshGitStatus, &state, &ctx());
        assert!(out.send.is_empty());
        // Shell-side effects never reach the socket.
        let out = dispatch_effect(
            &mut link,
            &DockEffect::SendDiffCommentsToComposer(Vec::new()),
            &state,
            &ctx(),
        );
        assert!(out.send.is_empty());
    }
}
