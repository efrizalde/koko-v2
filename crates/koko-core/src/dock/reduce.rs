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
            let live: BTreeSet<&str> = state.git.as_ref().map_or_default(|g| {
                g.files
                    .iter()
                    .map(|f| f.path.trim())
                    .filter(|path| !path.is_empty())
                    .collect()
            });
            // Canonicalize surviving checks too: a padded
            // check of a live file is that file, once.
            state.checked = state
                .checked
                .iter()
                .map(|p| p.trim())
                .filter(|p| live.contains(p))
                .map(str::to_string)
                .collect();
            Vec::new()
        }
        DockIntent::ToggleChecked(path) => {
            // A blank path checks no file, and padding is
            // not identity: toggling either spelling toggles
            // the one canonical check.
            let path = path.trim();
            if !path.is_empty() {
                if state.checked.iter().any(|kept| kept.trim() == path) {
                    state.checked.retain(|kept| kept.trim() != path);
                } else {
                    state.checked.insert(path.to_string());
                }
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
            // One row per stash index: acting on a repeated
            // index would apply/pop/drop the same stash twice.
            let mut seen: BTreeSet<u32> = BTreeSet::new();
            state.stashes = stashes
                .into_iter()
                .filter(|stash| seen.insert(stash.index))
                .collect();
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
        DockIntent::QueueDiffComment(mut comment) => {
            // A blank path or body queues nothing; padding
            // is not part of the location sent to the draft.
            comment.path = comment.path.trim().to_string();
            comment.side = comment.side.trim().to_string();
            comment.body = comment.body.trim().to_string();
            if !comment.path.is_empty() && !comment.body.is_empty() {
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
            state.folder = folder.trim().to_string();
            // One row per entry path: a padded duplicate is
            // the same file, and a blank path opens nothing.
            let mut seen: BTreeSet<String> = BTreeSet::new();
            state.entries = entries
                .into_iter()
                .filter_map(|mut entry| {
                    entry.path = entry.path.trim().to_string();
                    entry.name = entry.name.trim().to_string();
                    (!entry.path.is_empty() && seen.insert(entry.path.clone())).then_some(entry)
                })
                .collect();
            Vec::new()
        }
        DockIntent::EditorOpened(mut tab) => {
            // A blank path opens no tab, and a padded copy
            // of an open file focuses its tab instead of
            // splitting the buffer (and its autosave) in two.
            tab.path = tab.path.trim().to_string();
            if tab.path.is_empty() {
                return Vec::new();
            }
            if let Some(i) = state
                .editor_tabs
                .iter()
                .position(|t| t.path.trim() == tab.path)
            {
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
            if let Some(tab) = state
                .editor_tabs
                .iter_mut()
                .find(|t| !path.trim().is_empty() && t.path.trim() == path.trim())
            {
                tab.version = Some(version);
                if tab.save == SaveState::Saving {
                    tab.save = SaveState::Clean;
                }
            }
            Vec::new()
        }
        DockIntent::EditorConflict { path } => {
            if let Some(tab) = state
                .editor_tabs
                .iter_mut()
                .find(|t| !path.trim().is_empty() && t.path.trim() == path.trim())
            {
                tab.save = SaveState::Conflict;
            }
            Vec::new()
        }
        DockIntent::EditorSaveFailed { path, error } => {
            if let Some(tab) = state
                .editor_tabs
                .iter_mut()
                .find(|t| !path.trim().is_empty() && t.path.trim() == path.trim())
            {
                tab.save = SaveState::Failed;
            }
            // A blank failure line names no failure.
            let error = error.trim();
            state.error = (!error.is_empty()).then(|| error.to_string());
            Vec::new()
        }
        DockIntent::EditorClosed(path) => {
            // Closing a tab before the active one shifts the
            // active tab left; follow it instead of landing
            // on whichever tab slid into its index.
            let closed_before_active = state
                .editor_tabs
                .iter()
                .position(|t| !path.trim().is_empty() && t.path.trim() == path.trim())
                .is_some_and(|at| at < state.active_editor);
            // A blank path closes nothing, not even a corrupt
            // blank-path tab restored from disk.
            if !path.trim().is_empty() {
                state.editor_tabs.retain(|t| t.path.trim() != path.trim());
            }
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
                    // An unlisted terminal has no tab to badge
                    // or open: notifying for it would toast
                    // for a tab that cannot be reached. The
                    // effect carries the canonical id, like
                    // every other terminal lookup.
                    let Some(tab) = state
                        .terminals
                        .iter_mut()
                        .find(|t| t.info.id.trim() == note.terminal_id.trim())
                    else {
                        return Vec::new();
                    };
                    tab.badge = Some(badge);
                    vec![DockEffect::NotifyTerminal {
                        terminal_id: tab.info.id.trim().to_string(),
                        badge,
                    }]
                }
                _ => Vec::new(),
            }
        }
        DockIntent::HistoryLoaded(entries) => {
            // One row per history id; a non-positive id names
            // no entry, so such rows never collapse together.
            let mut seen: BTreeSet<i64> = BTreeSet::new();
            state.history = entries
                .into_iter()
                .filter(|entry| entry.id <= 0 || seen.insert(entry.id))
                .collect();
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
            // One row per server URL; a blank URL opens
            // nothing and a padded copy is the same server.
            let mut seen: BTreeSet<String> = BTreeSet::new();
            state.preview_servers = servers
                .into_iter()
                .filter_map(|mut server| {
                    server.url = server.url.trim().to_string();
                    (!server.url.is_empty() && seen.insert(server.url.clone())).then_some(server)
                })
                .collect();
            Vec::new()
        }
        DockIntent::PreviewOpened(target) => {
            // A blank target opens nothing; it must not
            // switch panels onto an empty preview.
            let target = target.trim();
            if !target.is_empty() {
                state.preview_target = Some(target.to_string());
                state.tab = DockTab::Preview;
                state.open = true;
            }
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
            // One row per pull number (numbers start at 1):
            // a repeated number is the same pull, and acting
            // on both copies would double-fire the action.
            let mut seen: BTreeSet<u64> = BTreeSet::new();
            state.pulls = pulls
                .into_iter()
                .filter(|pull| pull.number != 0 && seen.insert(pull.number))
                .collect();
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
            // Empty is the root; padding around a folder is
            // not part of its path on the wire.
            let folder = folder.trim().to_string();
            state.folder.clone_from(&folder);
            vec![DockEffect::ListFiles(folder)]
        }
        DockIntent::OpenFile(path) => {
            let path = path.trim();
            if path.is_empty() {
                Vec::new()
            } else if let Some(i) = state.editor_tabs.iter().position(|t| t.path.trim() == path) {
                state.active_editor = i;
                Vec::new()
            } else {
                vec![DockEffect::ReadFile(path.to_string())]
            }
        }
        DockIntent::RequestCommitDraft => vec![DockEffect::CommitDraft],
        DockIntent::Failed(error) => {
            let error = error.trim();
            state.error = (!error.is_empty()).then(|| error.to_string());
            Vec::new()
        }
    }
}

fn resolve_paths(state: &DockState, path: Option<String>) -> Vec<String> {
    match path {
        // A blank explicit path stages/discards nothing;
        // it must not fall back to the checked set either.
        Some(p) if p.trim().is_empty() => Vec::new(),
        Some(p) => vec![p.trim().to_string()],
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
