//! Dock data wiring (M7): maps `koko_core::dock` effects to daemon
//! method + params and parses results back into dock intents.
//! Contract rows are built as shapes in `lib.rs`.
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
use koko_core::dock::{DockEffect, DockIntent, DockState, EditorTab, StashAction};
#[cfg(test)]
use koko_protocol::dock::GitStatus;
use koko_protocol::dock::{
    FilesListParams, FilesReadParams, FilesWriteParams, GitCommitDraftParams, GitCommitParams,
    GitPathsParams, GitPushParams, GitStashActionParams, GitStashCreateParams, GitStatusParams,
    PrActionParams, PrListParams, PreviewServersListParams, TerminalsHistoryListParams,
    TerminalsListParams,
};
use koko_protocol::methods;
use serde_json::Value;
#[cfg(test)]
use serde_json::json;

/// Context ids the data layer owns (selection state lives in `lib.rs`).
#[derive(Debug, Clone, Default)]
pub struct DockContext {
    /// Selected thread, for git/terminal/preview calls.
    pub thread_id: String,
    /// Selected project, for files/pulls calls.
    pub project_id: String,
    /// Additional-folder root, when acting on one. `None` is the
    /// project main folder; no root picker exists yet, so the
    /// data layer always acts on the main folder.
    pub root_id: Option<String>,
}

impl DockContext {
    /// Identity of the dock this context acts on. State is keyed
    /// by it and every pending call carries it, so a late result
    /// for a thread/project the person left cannot fold into the
    /// newly selected dock.
    #[must_use]
    pub fn key(&self) -> String {
        format!(
            "{}\u{1f}{}\u{1f}{}",
            self.thread_id,
            self.project_id,
            self.root_id.as_deref().unwrap_or_default()
        )
    }
}

/// Split a pending context echo into (dock key, caller context).
/// Contexts issued before keying (no separator pair) return an
/// empty key, which never matches a live dock.
#[must_use]
pub fn split_context(context: Option<&str>) -> (String, Option<String>) {
    let Some(context) = context else {
        return (String::new(), None);
    };
    let mut parts = context.splitn(4, '\u{1f}');
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(t), Some(p), Some(r), rest) => (
            format!("{t}\u{1f}{p}\u{1f}{r}"),
            rest.filter(|c| !c.is_empty()).map(str::to_string),
        ),
        _ => (String::new(), Some(context.to_string())),
    }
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

/// The (method, identity) a dock mutation counts under
/// while in flight, when it is one whose issuing row or
/// button stays live until the answer folds: a second
/// press would send a real duplicate (a second stash pop
/// pops the *next* stash, a second commit commits again,
/// a second PR merge merges against the merged PR).
/// Reads, idempotent stage/unstage, and the
/// confirm-consumed discard count nothing. The editor
/// autosave counts per tab: editing during a save
/// re-dirties the tab, and the next tick would dispatch
/// a second write carrying the pre-save
/// `expected_version`, which the daemon's version guard
/// rejects against the version the first write just
/// created — the newer buffer then sits failed instead
/// of saving. The generated commit draft counts too:
/// its answer overwrites the draft, so a second ask
/// (or an edit meanwhile) must not race the first.
#[must_use]
pub fn mutation_identity(effect: &DockEffect) -> Option<(&'static str, String)> {
    Some(match effect {
        DockEffect::StashCreate { include_untracked } => (
            methods::git::STASH_CREATE,
            format!("untracked:{include_untracked}"),
        ),
        DockEffect::StashAction { index, action } => (
            match action {
                StashAction::Apply => methods::git::STASH_APPLY,
                StashAction::Pop => methods::git::STASH_POP,
                StashAction::Drop => methods::git::STASH_DROP,
            },
            format!("stash:{index}"),
        ),
        DockEffect::Commit { include_unstaged } => {
            (methods::git::COMMIT, format!("unstaged:{include_unstaged}"))
        }
        DockEffect::Push { force } => (methods::git::PUSH, format!("force:{force}")),
        DockEffect::PullAction {
            number,
            action,
            merge_method,
        } => (
            methods::github_pr::ACTION,
            format!(
                "pr:{number}:{action:?}:{}",
                merge_method.as_deref().unwrap_or_default()
            ),
        ),
        DockEffect::SaveEditor { path } => (methods::files::WRITE, format!("editor:{path}")),
        DockEffect::CommitDraft => (methods::git::COMMIT_DRAFT, "commit-draft".to_string()),
        _ => return None,
    })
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
    let caller = match effect {
        DockEffect::SaveEditor { path } | DockEffect::ReadFile(path) => path.clone(),
        DockEffect::ListFiles(folder) => folder.clone(),
        _ => String::new(),
    };
    let context = format!("{}\u{1f}{caller}", ctx.key());
    link.dock_call(call.method, call.params, Some(context))
}

/// Fold one link event into a dock intent, when it is a dock
/// result/failure/notification. Results with no reducer intent
/// (commit/push/PR-action acks, terminal output bytes) return
/// `None`; see [`follow_up_effect`] for the refresh they trigger.
#[must_use]
pub fn dock_intent(event: &LinkEvent) -> Option<(String, DockIntent)> {
    match event {
        LinkEvent::Dock {
            context, result, ..
        } => {
            let (key, caller) = split_context(context.as_deref());
            typed_intent(caller.as_deref(), result).map(|intent| (key, intent))
        }
        LinkEvent::DockFailed {
            method,
            context,
            message,
        } => {
            let (key, caller) = split_context(context.as_deref());
            Some((
                key,
                if matches!(
                    *method,
                    methods::files::WRITE | methods::thread_files::WRITE
                ) && let Some(path) = caller
                {
                    DockIntent::EditorSaveFailed {
                        path,
                        error: message.clone(),
                    }
                } else {
                    DockIntent::Failed(message.clone())
                },
            ))
        }
        // Notifications carry no pending key; empty key means the
        // caller folds them into the current dock only when the
        // terminal/preview belongs there (checked in lib.rs).
        LinkEvent::TerminalActivity(note) => Some((
            String::new(),
            DockIntent::TerminalActivity((**note).clone()),
        )),
        LinkEvent::PreviewOpenRequested(note) => Some((
            String::new(),
            DockIntent::PreviewOpened(note.target.clone()),
        )),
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
pub fn follow_up_effect(event: &LinkEvent) -> Option<(String, DockEffect)> {
    match event {
        LinkEvent::Dock {
            method,
            context,
            result,
        } => {
            let (key, _) = split_context(context.as_deref());
            let effect = match **result {
                DockResult::GitCommit(_) | DockResult::GitPush(_) => {
                    Some(DockEffect::RefreshGitStatus)
                }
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
            };
            effect.map(|effect| (key, effect))
        }
        _ => None,
    }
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
        let state = DockState {
            git: Some(GitStatus {
                is_git: true,
                branch: Some("feat/x".into()),
                remote: Some("origin".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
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
    fn results_fold_to_intents() {
        // Typed results fold; late results keep their dock key so
        // lib.rs can drop them after a thread switch.
        let event = LinkEvent::DockFailed {
            method: "git.status",
            context: Some("t1\u{1f}p1\u{1f}\u{1f}".into()),
            message: "boom".into(),
        };
        let (key, intent) = dock_intent(&event).unwrap();
        assert_eq!(key, ctx().key());
        assert!(matches!(intent, DockIntent::Failed(_)));
        let (key, caller) = split_context(Some("t2\u{1f}p2\u{1f}r1\u{1f}src/main.rs"));
        assert_ne!(key, ctx().key());
        assert_eq!(caller.as_deref(), Some("src/main.rs"));
        assert_eq!(split_context(None).0, "");
        let state = DockState::default();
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
            context: Some("t1\u{1f}p1\u{1f}\u{1f}a.txt".into()),
            result: Box::new(DockResult::FilesWrite(Box::new(
                koko_protocol::dock::FilesWriteResult {
                    version: "v3".into(),
                    size: 2,
                },
            ))),
        };
        assert_eq!(
            dock_intent(&ev),
            Some((
                ctx().key(),
                DockIntent::EditorSaved {
                    path: "a.txt".into(),
                    version: "v3".into()
                }
            ))
        );
        assert!(follow_up_effect(&ev).is_none());
        let ev = LinkEvent::DockFailed {
            method: "files.write",
            context: Some("t1\u{1f}p1\u{1f}\u{1f}a.txt".into()),
            message: "disk full".into(),
        };
        assert_eq!(
            dock_intent(&ev),
            Some((
                ctx().key(),
                DockIntent::EditorSaveFailed {
                    path: "a.txt".into(),
                    error: "disk full".into()
                }
            ))
        );
        let ev = LinkEvent::DockFailed {
            method: "git.stage",
            context: None,
            message: "index locked".into(),
        };
        assert_eq!(
            dock_intent(&ev),
            Some((String::new(), DockIntent::Failed("index locked".into())))
        );
        let ev = LinkEvent::Dock {
            method: "git.commit",
            context: None,
            result: Box::new(DockResult::GitCommit(Box::default())),
        };
        assert!(dock_intent(&ev).is_none());
        assert_eq!(
            follow_up_effect(&ev),
            Some((String::new(), DockEffect::RefreshGitStatus))
        );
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

    #[test]
    fn effect_calls_name_methods_and_carry_context() {
        let state = DockState {
            history_query: "cargo".into(),
            history_failures_only: true,
            ..Default::default()
        };
        let rooted = DockContext {
            root_id: Some("root-2".into()),
            ..ctx()
        };
        let c = effect_call(&DockEffect::RefreshGitStatus, &state, &rooted).unwrap();
        assert_eq!(c.method, "git.status");
        assert_eq!(c.params["root_id"], "root-2");
        for (effect, method) in [
            (DockEffect::Unstage(vec!["a".into()]), "git.unstage"),
            (DockEffect::Discard(vec!["a".into()]), "git.discard"),
            (DockEffect::RefreshStashes, "git.stash_list"),
            (DockEffect::ListPulls, "github.pr.list"),
            (DockEffect::CommitDraft, "git.commit_draft"),
            (DockEffect::ListTerminals, "terminals.list"),
            (DockEffect::ListPreviewServers, "previews.servers.list"),
        ] {
            let c = effect_call(&effect, &state, &ctx()).unwrap();
            assert_eq!(c.method, method, "{effect:?}");
        }
        let c = effect_call(&DockEffect::RefreshHistory, &state, &ctx()).unwrap();
        assert_eq!(c.params["query"], "cargo");
        assert_eq!(c.params["failures_only"], true);
        assert_eq!(c.params["limit"], 100);
        // Empty history query is omitted, not sent as "".
        let c = effect_call(&DockEffect::RefreshHistory, &DockState::default(), &ctx()).unwrap();
        assert!(c.params.get("query").is_none(), "{}", c.params);
        let c = effect_call(
            &DockEffect::StashAction {
                index: 2,
                action: StashAction::Pop,
            },
            &state,
            &ctx(),
        )
        .unwrap();
        assert_eq!(c.method, "git.stash_pop");
        assert_eq!(c.params["index"], 2);
    }

    #[test]
    fn effect_calls_refuse_unbuildable_params() {
        let state = DockState::default();
        // Push with no git status cannot name what it overwrites.
        assert!(effect_call(&DockEffect::Push { force: true }, &state, &ctx()).is_none());
        assert!(effect_call(&DockEffect::Push { force: false }, &state, &ctx()).is_none());
        // Saving a tab that is not open, or is read-only, sends nothing.
        assert!(
            effect_call(
                &DockEffect::SaveEditor {
                    path: "gone.txt".into()
                },
                &state,
                &ctx()
            )
            .is_none()
        );
        let mut state = DockState::default();
        state.editor_tabs.push(EditorTab {
            path: "ro.txt".into(),
            read_only: true,
            ..Default::default()
        });
        assert!(
            effect_call(
                &DockEffect::SaveEditor {
                    path: "ro.txt".into()
                },
                &state,
                &ctx()
            )
            .is_none()
        );
        // Blank commit draft is omitted so the daemon drafts one;
        // a real draft is sent verbatim (not trimmed).
        let c = effect_call(
            &DockEffect::Commit {
                include_unstaged: false,
            },
            &state,
            &ctx(),
        )
        .unwrap();
        assert!(c.params.get("message").is_none(), "{}", c.params);
        state.commit_draft = "  fix: thing  ".into();
        let c = effect_call(
            &DockEffect::Commit {
                include_unstaged: true,
            },
            &state,
            &ctx(),
        )
        .unwrap();
        assert_eq!(c.params["message"], "  fix: thing  ");
        assert_eq!(c.params["include_unstaged"], true);
    }

    #[test]
    fn split_context_round_trips_and_rejects_unkeyed() {
        let key = ctx().key();
        let (split_key, caller) = split_context(Some(&format!("{key}\u{1f}src/a.rs")));
        assert_eq!(split_key, key);
        assert_eq!(caller.as_deref(), Some("src/a.rs"));
        // Caller paths may themselves contain the separator; only
        // the first three fields are the key.
        let (_, caller) = split_context(Some(&format!("{key}\u{1f}a\u{1f}b")));
        assert_eq!(caller.as_deref(), Some("a\u{1f}b"));
        // Empty caller reads as no caller; unkeyed contexts keep
        // the whole string as caller with an empty (unmatchable) key.
        assert_eq!(split_context(Some(&format!("{key}\u{1f}"))).1, None);
        assert_eq!(
            split_context(Some("plain")),
            (String::new(), Some("plain".to_string()))
        );
        assert_eq!(
            split_context(Some("")),
            (String::new(), Some(String::new()))
        );
        assert_eq!(split_context(None), (String::new(), None));
        // Rooted and unrooted docks key differently.
        let rooted = DockContext {
            root_id: Some("r".into()),
            ..ctx()
        };
        assert_ne!(rooted.key(), key);
    }

    #[test]
    fn follow_up_effects_only_for_mutation_acks() {
        let dock = |method: &'static str, result: DockResult| LinkEvent::Dock {
            method,
            context: Some(format!("{}\u{1f}", ctx().key())),
            result: Box::new(result),
        };
        assert_eq!(
            follow_up_effect(&dock("git.push", DockResult::GitPush(Box::default()))),
            Some((ctx().key(), DockEffect::RefreshGitStatus))
        );
        assert_eq!(
            follow_up_effect(&dock(
                "git.stash_create",
                DockResult::GitStatus(Box::default())
            )),
            Some((ctx().key(), DockEffect::RefreshStashes))
        );
        // A plain status refresh does not re-list stashes.
        assert!(
            follow_up_effect(&dock("git.status", DockResult::GitStatus(Box::default()))).is_none()
        );
        assert!(follow_up_effect(&LinkEvent::Lagged).is_none());
    }

    #[test]
    fn typed_intent_files_read_forces_read_only_when_unsafe_to_save() {
        use koko_client::dock::DockResult;
        use koko_protocol::dock::FilesReadResult;
        let read = |result: FilesReadResult| match typed_intent(
            Some("src/a.rs"),
            &DockResult::FilesRead(Box::new(result)),
        ) {
            Some(DockIntent::EditorOpened(tab)) => tab,
            other => panic!("expected EditorOpened, got {other:?}"),
        };
        let plain = read(FilesReadResult {
            content: "hi".into(),
            version: Some("v1".into()),
            ..Default::default()
        });
        assert_eq!(plain.path, "src/a.rs");
        assert_eq!(plain.content, "hi");
        assert!(!plain.read_only);
        // Binary, truncated, or daemon-flagged reads must never
        // autosave back over the real file.
        for result in [
            FilesReadResult {
                binary: true,
                ..Default::default()
            },
            FilesReadResult {
                truncated: true,
                ..Default::default()
            },
            FilesReadResult {
                read_only: true,
                ..Default::default()
            },
        ] {
            assert!(read(result).read_only);
        }
        // No pending context: the tab path is empty, not invented.
        match typed_intent(None, &DockResult::FilesRead(Box::default())) {
            Some(DockIntent::EditorOpened(tab)) => assert_eq!(tab.path, ""),
            other => panic!("expected EditorOpened, got {other:?}"),
        }
    }

    #[test]
    fn typed_intent_lists_draft_terminal_and_acks() {
        use koko_client::dock::DockResult;
        use koko_protocol::dock::{
            FilesListResult, GitCommitDraftResult, GitStashListResult, TerminalInfo,
        };
        // Folder comes from the pending context echo.
        assert_eq!(
            typed_intent(
                Some("src"),
                &DockResult::FilesList(Box::<FilesListResult>::default())
            ),
            Some(DockIntent::EntriesLoaded {
                folder: "src".into(),
                entries: Vec::new(),
            })
        );
        assert_eq!(
            typed_intent(
                None,
                &DockResult::GitStashes(Box::<GitStashListResult>::default())
            ),
            Some(DockIntent::StashesLoaded(Vec::new()))
        );
        assert_eq!(
            typed_intent(
                None,
                &DockResult::GitCommitDraft(Box::new(GitCommitDraftResult {
                    message: "fix: thing".into(),
                }))
            ),
            Some(DockIntent::EditCommitDraft("fix: thing".into()))
        );
        let created = TerminalInfo {
            id: "term-1".into(),
            ..Default::default()
        };
        assert_eq!(
            typed_intent(None, &DockResult::TerminalCreated(Box::new(created))),
            Some(DockIntent::SelectTerminal("term-1".into()))
        );
        // Acks and commit results carry no reducer intent.
        assert!(typed_intent(None, &DockResult::Ack(json!({"ok": true}))).is_none());
        assert!(typed_intent(None, &DockResult::GitCommit(Box::default())).is_none());
        assert!(typed_intent(None, &DockResult::GitPush(Box::default())).is_none());
    }

    #[test]
    fn effect_calls_files_stash_create_and_empty_thread_omission() {
        let state = DockState::default();
        let c = effect_call(&DockEffect::ListFiles("src".into()), &state, &ctx()).unwrap();
        assert_eq!(c.method, "files.list");
        assert_eq!(c.params["project_id"], "p1");
        assert_eq!(c.params["path"], "src");
        assert_eq!(c.params["thread_id"], "t1");
        let c = effect_call(&DockEffect::ReadFile("src/a.rs".into()), &state, &ctx()).unwrap();
        assert_eq!(c.method, "files.read");
        assert_eq!(c.params["path"], "src/a.rs");
        assert_eq!(c.params["max_bytes"], 512 * 1024);
        let c = effect_call(
            &DockEffect::StashCreate {
                include_untracked: true,
            },
            &state,
            &ctx(),
        )
        .unwrap();
        assert_eq!(c.method, "git.stash_create");
        assert_eq!(c.params["include_untracked"], true);
        assert!(c.params.get("message").is_none(), "{}", c.params);
        // No selected thread: thread-scoped listings omit the id
        // instead of sending an empty string the daemon would
        // treat as a real thread.
        let anonymous = DockContext {
            thread_id: String::new(),
            ..ctx()
        };
        for effect in [
            DockEffect::ListFiles(String::new()),
            DockEffect::ListTerminals,
            DockEffect::ListPreviewServers,
        ] {
            let c = effect_call(&effect, &state, &anonymous).unwrap();
            assert!(
                c.params.get("thread_id").is_none(),
                "{effect:?}: {}",
                c.params
            );
        }
        // Stash apply/drop name their methods like pop does.
        for (action, method) in [
            (StashAction::Apply, "git.stash_apply"),
            (StashAction::Drop, "git.stash_drop"),
        ] {
            let c = effect_call(
                &DockEffect::StashAction { index: 0, action },
                &state,
                &ctx(),
            )
            .unwrap();
            assert_eq!(c.method, method);
        }
    }

    #[test]
    fn effect_call_push_and_shell_side_effects() {
        let state = DockState {
            git: Some(GitStatus {
                is_git: true,
                branch: Some("main".into()),
                remote: Some("origin".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        // A plain push must not carry force-confirm fields.
        let c = effect_call(&DockEffect::Push { force: false }, &state, &ctx()).unwrap();
        assert_eq!(c.method, "git.push");
        assert!(c.params.get("confirm_branch").is_none(), "{}", c.params);
        assert!(c.params.get("confirm_remote").is_none(), "{}", c.params);
        // Terminal notifications are shell-side, never daemon calls.
        assert!(
            effect_call(
                &DockEffect::NotifyTerminal {
                    terminal_id: "term-1".into(),
                    badge: koko_core::dock::TerminalBadge::Finished,
                },
                &state,
                &ctx(),
            )
            .is_none()
        );
    }

    #[test]
    fn follow_up_effects_for_stash_verbs_and_pr_ack() {
        use koko_client::dock::DockResult;
        let dock = |method: &'static str, result: DockResult| LinkEvent::Dock {
            method,
            context: Some(format!("{}\u{1f}", ctx().key())),
            result: Box::new(result),
        };
        for method in ["git.stash_apply", "git.stash_pop", "git.stash_drop"] {
            assert_eq!(
                follow_up_effect(&dock(method, DockResult::GitStatus(Box::default()))),
                Some((ctx().key(), DockEffect::RefreshStashes)),
                "{method}"
            );
        }
        assert_eq!(
            follow_up_effect(&dock("github.pr.action", DockResult::Ack(json!({})))),
            Some((ctx().key(), DockEffect::ListPulls))
        );
        // An ack from any other method triggers no re-list.
        assert!(follow_up_effect(&dock("git.stage", DockResult::Ack(json!({})))).is_none());
        // Failures never trigger follow-ups.
        assert!(
            follow_up_effect(&LinkEvent::DockFailed {
                method: "git.commit",
                context: None,
                message: "boom".into(),
            })
            .is_none()
        );
    }
}
