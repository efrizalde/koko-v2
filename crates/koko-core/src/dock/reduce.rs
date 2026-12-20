//! Dock intent reduction. Split from `dock.rs` verbatim;
//! public paths are re-exported by the parent module.

use std::collections::BTreeSet;

use koko_protocol::dock::{PrActionKind, TerminalActivityKind};

use super::{
    AUTOSAVE_IDLE_TICKS, DockEffect, DockIntent, DockState, DockTab, FindDirection, SaveState,
    TerminalBadge, TerminalTab, ZoomDirection,
};

/// Reduce one intent. Returns effects for the shell to execute.
#[allow(
    clippy::too_many_lines,
    reason = "single surface builder, splitting scatters it"
)] // one match arm per intent, by design
pub fn reduce(state: &mut DockState, intent: DockIntent) -> Vec<DockEffect> {
    match intent {
        DockIntent::SetOpen(open, tab) => {
            state.open = open;
            if let Some(tab) = tab {
                state.tab = tab;
            }
            if open {
                vec![DockEffect::RefreshGitStatus]
            } else {
                Vec::new()
            }
        }
        DockIntent::SelectTab(tab) => {
            state.tab = tab;
            state.open = true;
            match tab {
                DockTab::Changes => vec![
                    DockEffect::RefreshGitStatus,
                    DockEffect::RefreshStashes,
                    DockEffect::ListPulls,
                    DockEffect::ListPreviewServers,
                ],
                DockTab::Files => vec![DockEffect::ListFiles(state.folder.clone())],
                DockTab::Terminal => {
                    vec![DockEffect::ListTerminals, DockEffect::RefreshHistory]
                }
                DockTab::Preview => vec![DockEffect::ListPreviewServers],
                DockTab::Pulls => vec![DockEffect::ListPulls],
            }
        }
        DockIntent::GitStatusLoaded(status) => {
            state.git = Some(*status);
            state.error = None;
            // Drop checks for files that left the status.
            let live: BTreeSet<String> = state
                .git
                .as_ref()
                .map_or_default(|g| g.files.iter().map(|f| f.path.clone()).collect());
            state.checked.retain(|p| live.contains(p));
            Vec::new()
        }
        DockIntent::ToggleChecked(path) => {
            // A blank path checks no file.
            if !path.trim().is_empty() && !state.checked.remove(&path) {
                state.checked.insert(path);
            }
            Vec::new()
        }
        DockIntent::Stage(path) => paths_effect(state, path, DockEffect::Stage),
        DockIntent::Unstage(path) => paths_effect(state, path, DockEffect::Unstage),
        DockIntent::RequestDiscard(path) => {
            let paths = resolve_paths(state, path);
            if !paths.is_empty() && state.git_writes_allowed() {
                state.discard_confirm = Some(paths);
            }
            Vec::new()
        }
        DockIntent::ConfirmDiscard => match state.discard_confirm.take() {
            Some(paths) if state.git_writes_allowed() => vec![DockEffect::Discard(paths)],
            _ => Vec::new(),
        },
        DockIntent::CancelDiscard => {
            state.discard_confirm = None;
            Vec::new()
        }
        DockIntent::StashChecked { include_untracked } => {
            if state.git_writes_allowed() {
                vec![DockEffect::StashCreate { include_untracked }]
            } else {
                Vec::new()
            }
        }
        DockIntent::StashesLoaded(stashes) => {
            state.stashes = stashes;
            Vec::new()
        }
        DockIntent::StashAction { index, action } => {
            if state.git_writes_allowed() {
                vec![DockEffect::StashAction { index, action }]
            } else {
                Vec::new()
            }
        }
        DockIntent::EditCommitDraft(draft) => {
            state.commit_draft = draft;
            Vec::new()
        }
        DockIntent::Commit { include_unstaged } => {
            if state.git_writes_allowed() {
                vec![DockEffect::Commit { include_unstaged }]
            } else {
                Vec::new()
            }
        }
        DockIntent::Push { force } => {
            // Push is a git write like stage/commit: it pauses
            // while an operation runs or conflicts exist (a
            // force-push mid-rebase must never slip through).
            if state.git_writes_allowed() {
                vec![DockEffect::Push { force }]
            } else {
                Vec::new()
            }
        }
        DockIntent::ToggleWordDiff => {
            state.word_diff = !state.word_diff;
            Vec::new()
        }
        DockIntent::QueueDiffComment(comment) => {
            if !comment.body.trim().is_empty() {
                state.diff_comments.push(comment);
            }
            Vec::new()
        }
        DockIntent::RemoveDiffComment(index) => {
            if index < state.diff_comments.len() {
                state.diff_comments.remove(index);
            }
            Vec::new()
        }
        DockIntent::EntriesLoaded { folder, entries } => {
            state.folder = folder;
            state.entries = entries;
            Vec::new()
        }
        DockIntent::EditorOpened(tab) => {
            if let Some(i) = state.editor_tabs.iter().position(|t| t.path == tab.path) {
                state.active_editor = i;
            } else {
                state.editor_tabs.push(tab);
                state.active_editor = state.editor_tabs.len() - 1;
            }
            Vec::new()
        }
        DockIntent::EditorEdited(content) => {
            if let Some(tab) = state.editor_tabs.get_mut(state.active_editor)
                && !tab.read_only
                && tab.content != content
            {
                tab.content = content;
                tab.save = SaveState::Dirty;
                tab.idle_ticks = 0;
            }
            Vec::new()
        }
        DockIntent::EditorTick => {
            let mut fx = Vec::new();
            for tab in &mut state.editor_tabs {
                if tab.save == SaveState::Dirty {
                    // Saturate: a restored/corrupt tick count at
                    // u32::MAX must still autosave, not overflow.
                    tab.idle_ticks = tab.idle_ticks.saturating_add(1);
                    if tab.idle_ticks >= AUTOSAVE_IDLE_TICKS {
                        tab.save = SaveState::Saving;
                        fx.push(DockEffect::SaveEditor {
                            path: tab.path.clone(),
                        });
                    }
                }
            }
            fx
        }
        DockIntent::EditorSaved { path, version } => {
            if let Some(tab) = state.editor_tabs.iter_mut().find(|t| t.path == path) {
                tab.version = Some(version);
                if tab.save == SaveState::Saving {
                    tab.save = SaveState::Clean;
                }
            }
            Vec::new()
        }
        DockIntent::EditorConflict { path } => {
            if let Some(tab) = state.editor_tabs.iter_mut().find(|t| t.path == path) {
                tab.save = SaveState::Conflict;
            }
            Vec::new()
        }
        DockIntent::EditorSaveFailed { path, error } => {
            if let Some(tab) = state.editor_tabs.iter_mut().find(|t| t.path == path) {
                tab.save = SaveState::Failed;
            }
            state.error = Some(error);
            Vec::new()
        }
        DockIntent::EditorClosed(path) => {
            // Closing a tab before the active one shifts the
            // active tab left; follow it instead of landing
            // on whichever tab slid into its index.
            let closed_before_active = state
                .editor_tabs
                .iter()
                .position(|t| t.path == path)
                .is_some_and(|at| at < state.active_editor);
            state.editor_tabs.retain(|t| t.path != path);
            if closed_before_active {
                state.active_editor = state.active_editor.saturating_sub(1);
            }
            state.active_editor = state
                .active_editor
                .min(state.editor_tabs.len().saturating_sub(1));
            Vec::new()
        }
        DockIntent::TerminalsLoaded(infos) => {
            // Padding is not part of a terminal id, and a
            // blank id names no terminal (selection already
            // refuses one): list each terminal once, carrying
            // its badge across the reload.
            let mut terminals: Vec<TerminalTab> = Vec::new();
            for info in infos {
                if info.id.trim().is_empty()
                    || terminals.iter().any(|t| t.info.id.trim() == info.id.trim())
                {
                    continue;
                }
                let badge = state
                    .terminals
                    .iter()
                    .find(|t| t.info.id.trim() == info.id.trim())
                    .and_then(|t| t.badge);
                terminals.push(TerminalTab { info, badge });
            }
            state.terminals = terminals;
            // An active terminal that left the list must not
            // dangle: fall back to the first remaining tab.
            if state.active_terminal.as_ref().is_none_or(|id| {
                !state
                    .terminals
                    .iter()
                    .any(|t| t.info.id.trim() == id.trim() && !id.trim().is_empty())
            }) {
                state.active_terminal = state.terminals.first().map(|t| t.info.id.clone());
            }
            Vec::new()
        }
        DockIntent::SelectTerminal(id) => {
            // Selecting a terminal that is not listed (or a
            // blank id) must not dangle the active tab.
            if let Some(tab) = state
                .terminals
                .iter_mut()
                .find(|t| t.info.id.trim() == id.trim() && !id.trim().is_empty())
            {
                tab.badge = None;
                state.active_terminal = Some(tab.info.id.clone());
            }
            Vec::new()
        }
        DockIntent::TerminalActivity(note) => {
            let badge = match note.kind {
                TerminalActivityKind::CommandFinished => Some(if note.exit_code == Some(0) {
                    TerminalBadge::Finished
                } else {
                    TerminalBadge::Failed
                }),
                TerminalActivityKind::Exited => Some(if note.exit_code.unwrap_or(0) == 0 {
                    TerminalBadge::Exited
                } else {
                    TerminalBadge::Failed
                }),
                _ => None,
            };
            // A blank id names no terminal: no badge, and
            // no notification for a tab that cannot open.
            if note.terminal_id.trim().is_empty() {
                return Vec::new();
            }
            let focused = state.open
                && state.tab == DockTab::Terminal
                && state
                    .active_terminal
                    .as_deref()
                    .is_some_and(|id| id.trim() == note.terminal_id.trim());
            match badge {
                Some(badge) if !focused => {
                    if let Some(tab) = state
                        .terminals
                        .iter_mut()
                        .find(|t| t.info.id.trim() == note.terminal_id.trim())
                    {
                        tab.badge = Some(badge);
                    }
                    vec![DockEffect::NotifyTerminal {
                        terminal_id: note.terminal_id,
                        badge,
                    }]
                }
                _ => Vec::new(),
            }
        }
        DockIntent::HistoryLoaded(entries) => {
            state.history = entries;
            Vec::new()
        }
        DockIntent::SetHistoryFilter {
            query,
            failures_only,
        } => {
            state.history_query = query;
            state.history_failures_only = failures_only;
            vec![DockEffect::RefreshHistory]
        }
        DockIntent::PreviewServersLoaded(servers) => {
            state.preview_servers = servers;
            Vec::new()
        }
        DockIntent::PreviewOpened(target) => {
            state.preview_target = Some(target);
            state.tab = DockTab::Preview;
            state.open = true;
            Vec::new()
        }
        DockIntent::PreviewZoom(up) => {
            state.preview.zoom_step(if up {
                ZoomDirection::In
            } else {
                ZoomDirection::Out
            });
            Vec::new()
        }
        DockIntent::PreviewToggleDark => {
            state.preview.dark = !state.preview.dark;
            Vec::new()
        }
        DockIntent::PreviewFind { query, total } => {
            state.preview.find_query = query;
            state.preview.find_total = total;
            state.preview.find_index = 0;
            Vec::new()
        }
        DockIntent::PreviewFindStep(forward) => {
            state.preview.find_next(if forward {
                FindDirection::Forward
            } else {
                FindDirection::Backward
            });
            Vec::new()
        }
        DockIntent::PullsLoaded(pulls) => {
            state.pulls = pulls;
            Vec::new()
        }
        DockIntent::SetPullSort(sort) => {
            state.pull_sort = sort;
            Vec::new()
        }
        DockIntent::SetMergeMethod(method) => {
            // Store the canonical wire word: a padded/cased
            // spelling must not go back to the daemon as-is.
            let method = method.trim().to_lowercase();
            if matches!(method.as_str(), "squash" | "merge" | "rebase") {
                state.merge_method = method;
            }
            Vec::new()
        }
        DockIntent::PullAction { number, action } => {
            // PR numbers start at 1.
            if number == 0 {
                return Vec::new();
            }
            let merge_method =
                matches!(action, PrActionKind::Merge | PrActionKind::EnableAutoMerge).then(|| {
                    // A restored/persisted method gets the same
                    // canonicalization; anything unknown falls
                    // back to squash instead of reaching the wire.
                    let method = state.merge_method.trim().to_lowercase();
                    if matches!(method.as_str(), "squash" | "merge" | "rebase") {
                        method
                    } else {
                        "squash".to_string()
                    }
                });
            vec![DockEffect::PullAction {
                number,
                action,
                merge_method,
            }]
        }
        DockIntent::OpenFolder(folder) => {
            state.folder.clone_from(&folder);
            vec![DockEffect::ListFiles(folder)]
        }
        DockIntent::OpenFile(path) => {
            if let Some(i) = state.editor_tabs.iter().position(|t| t.path == path) {
                state.active_editor = i;
                Vec::new()
            } else {
                vec![DockEffect::ReadFile(path)]
            }
        }
        DockIntent::RequestCommitDraft => vec![DockEffect::CommitDraft],
        DockIntent::Failed(error) => {
            state.error = Some(error);
            Vec::new()
        }
    }
}

fn resolve_paths(state: &DockState, path: Option<String>) -> Vec<String> {
    match path {
        // A blank explicit path stages/discards nothing;
        // it must not fall back to the checked set either.
        Some(p) if p.trim().is_empty() => Vec::new(),
        Some(p) => vec![p],
        None => state.checked_paths(),
    }
}

fn paths_effect(
    state: &DockState,
    path: Option<String>,
    make: fn(Vec<String>) -> DockEffect,
) -> Vec<DockEffect> {
    let paths = resolve_paths(state, path);
    if paths.is_empty() || !state.git_writes_allowed() {
        Vec::new()
    } else {
        vec![make(paths)]
    }
}
