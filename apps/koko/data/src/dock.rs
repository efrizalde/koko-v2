//! Dock data wiring (M7): maps `koko_core::dock` effects to daemon
//! method + params, parses results back into dock intents, and builds
//! the JSON rows the Contract dock section renders.
//!
//! Honest gap: `koko_client::link::Link` has no typed pending variants
//! for dock calls yet (`call_raw` drops success responses), so this
//! module is the complete, tested translation layer and the socket
//! dispatch hookup is the remaining step once the link grows dock
//! pendings. Nothing here fabricates daemon state.

use koko_core::dock::{DockEffect, DockIntent, DockState, SaveState, StashAction};
use koko_protocol::dock::{
    FilesWriteParams, GitCommitParams, GitPathsParams, GitPushParams, GitStashActionParams,
    GitStashCreateParams, GitStashListResult, GitStatus, GitStatusParams, PrActionParams,
    PrListResult, TerminalsHistoryListParams, TerminalsHistoryListResult,
};
use koko_protocol::methods;
use serde_json::{json, Value};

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
    serde_json::to_value(params).ok().map(|params| DockCall { method, params })
}

/// Translate an effect into a daemon call, when it is one. Composer
/// handoff and user notifications are shell-side, not daemon calls.
#[must_use]
pub fn effect_call(effect: &DockEffect, state: &DockState, ctx: &DockContext) -> Option<DockCall> {
    match effect {
        DockEffect::RefreshGitStatus => call(
            methods::git::STATUS,
            &GitStatusParams { thread_id: ctx.thread_id.clone(), root_id: ctx.root_id.clone() },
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
            &GitStatusParams { thread_id: ctx.thread_id.clone(), root_id: None },
        ),
        DockEffect::StashAction { index, action } => call(
            match action {
                StashAction::Apply => methods::git::STASH_APPLY,
                StashAction::Pop => methods::git::STASH_POP,
                StashAction::Drop => methods::git::STASH_DROP,
            },
            &GitStashActionParams { thread_id: ctx.thread_id.clone(), index: *index },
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
        DockEffect::PullAction { number, action, merge_method } => call(
            methods::github_pr::ACTION,
            &PrActionParams {
                project_id: ctx.project_id.clone(),
                number: *number,
                action: *action,
                merge_method: merge_method.clone(),
                ..Default::default()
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
        | methods::git::STASH_DROP => {
            serde_json::from_value::<GitStatus>(result).ok().map(|s| DockIntent::GitStatusLoaded(Box::new(s)))
        }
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
        DockContext { thread_id: "t1".into(), project_id: "p1".into(), root_id: None }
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
        let c = effect_call(&DockEffect::SaveEditor { path: "a.txt".into() }, &state, &ctx()).unwrap();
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
}
