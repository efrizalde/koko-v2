//! Resource values: dock, changes, terminal, usage, find, fork, shell.
//! Split from `shell_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::*;

impl Koko {
    /// Resource `dockState`.
    #[must_use]
    pub fn shell_dock_value(&self) -> Value {
        DockView {
            open: self.shell.dock.open,
            width: self.shell.dock.width,
            active_panel: self.shell.dock.active_panel.id().to_string(),
            active_tab: self.shell.dock.active_tab.clone(),
            environment_open: self.shell.dock.env_open,
            explorer_query: self.shell.explorer_query.clone(),
            empty_text: if self.shell.dock.panels.is_empty() {
                "Open a panel to get started.".to_string()
            } else {
                String::new()
            },
        }
        .to_value()
    }

    /// Resource `dockPanels` (add-menu rows; `open` = has tab).
    #[must_use]
    pub fn shell_dock_panels_value(&self) -> Value {
        Value::list(
            ShellPanel::ALL
                .iter()
                .map(|panel| {
                    DockPanelView {
                        id: panel.id().to_string(),
                        label: panel.label().to_string(),
                        open: self.shell.dock.panels.contains(panel),
                        active: self.shell.dock.active_panel == *panel,
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Resource `dockTabs`.
    #[must_use]
    pub fn shell_dock_tabs_value(&self) -> Value {
        Value::list(
            self.shell
                .dock
                .tabs
                .iter()
                .map(|tab| {
                    DockTabView {
                        key: tab.key.clone(),
                        test_id: format!("dock-tab-{}", tab.key),
                        kind: tab.kind.id().to_string(),
                        title: tab.title.clone(),
                        active: tab.key == self.shell.dock.active_tab,
                        closable: tab.closable(),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Resource `dockRows`.
    #[must_use]
    pub fn shell_dock_rows_value(&self) -> Value {
        Value::list(
            self.shell_dock_rows()
                .iter()
                .map(|row| {
                    DockRowView {
                        id: row.id.clone(),
                        test_id: row.test_id.clone(),
                        title: row.title.clone(),
                        detail: row.detail.clone(),
                        badge: row.badge.clone(),
                        kind: row.kind.to_string(),
                        depth: f64::from(row.depth),
                        action: row.action.clone(),
                        value: row.value.clone(),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Resource `shellChanges` (Changes panel header state).
    #[must_use]
    pub fn shell_changes_value(&self) -> Value {
        let changes = &self.shell.changes;
        let thread = self.selected_thread();
        let status = changes.status.as_ref();
        let is_git = status.is_some_and(|status| status.is_git);
        let (pr_number, pr_label) = match status.and_then(|status| status.pull_request.as_ref()) {
            Some(pr) if pr.number > 0 => (
                pr.number,
                format!("#{} {}", pr.number, pr.title).trim().to_string(),
            ),
            _ => (0, String::new()),
        };
        let running_in = if thread.is_some_and(|thread| thread.worktree.is_some())
            || self.composer.use_worktree
        {
            "Worktree".to_string()
        } else if let Some(machine_id) = &self.shell.machine_filter {
            self.shell
                .machines
                .iter()
                .find(|machine| &machine.id == machine_id)
                .map(|machine| machine.name.clone())
                .unwrap_or_else(|| "Local".to_string())
        } else {
            "Local".to_string()
        };
        ChangesView {
            scope: changes.scope.id().to_string(),
            caption: changes.caption(),
            empty_text: changes.empty_text(),
            loading: changes.loading,
            error: changes.error(),
            project_name: thread
                .map(|thread| project_name_of(&self.projects, &thread.project_id))
                .unwrap_or_default(),
            running_in,
            branch: status
                .and_then(|status| status.branch.clone())
                .filter(|branch| !branch.is_empty())
                .unwrap_or_else(|| self.composer.branch_current.clone()),
            branch_detail: status.map_or_else(String::new, changes_branch_detail),
            commit_count: u64_f64(status.map_or(0, |status| status.dirty_files)),
            commit_enabled: is_git
                && status.is_some_and(|status| status.dirty_files > 0)
                && !changes.commit_busy,
            is_git,
            issue: if is_git {
                String::new()
            } else {
                status
                    .and_then(|status| status.issue.clone())
                    .filter(|issue| !issue.is_empty())
                    .unwrap_or_else(|| {
                        if status.is_some() {
                            "Not a git repository".to_string()
                        } else {
                            String::new()
                        }
                    })
            },
            pr_label,
            pr_number: u64_f64(pr_number),
            turn_id: changes.turn_id.clone(),
            commit: changes.commit.clone(),
            expanded_path: changes.expanded_path.clone(),
            patch_text: changes.patch_text.clone(),
            patch_state: changes.patch_state.to_string(),
            patch_truncated: changes.patch_truncated,
            file_count: usize_f64(changes.files.len()),
            commit_busy: changes.commit_busy,
            pr_busy: changes.pr_busy,
        }
        .to_value()
    }

    /// Resource `terminalState`.
    #[must_use]
    pub fn shell_terminal_value(&self) -> Value {
        let active = self.shell_terminal_active_id();
        let terminal = self
            .shell
            .terminals
            .iter()
            .find(|terminal| terminal.id == active);
        TerminalView {
            active_id: active,
            output: terminal
                .map(|terminal| {
                    let mut out = terminal.lines.join("\n");
                    if !terminal.partial.is_empty() {
                        if !out.is_empty() {
                            out.push('\n');
                        }
                        out.push_str(&terminal.partial);
                    }
                    out
                })
                .unwrap_or_default(),
            input: terminal
                .map(|terminal| terminal.input.clone())
                .unwrap_or_default(),
            running: terminal.is_some_and(|terminal| terminal.running),
            empty_text: if self.shell.terminals.is_empty() {
                "No terminal yet. Create one to run commands in this thread.".to_string()
            } else {
                String::new()
            },
        }
        .to_value()
    }

    /// Resource `terminalRows`.
    #[must_use]
    pub fn shell_terminal_rows_value(&self) -> Value {
        let active = self.shell_terminal_active_id();
        Value::list(
            self.shell
                .terminals
                .iter()
                .map(|terminal| {
                    TerminalRowView {
                        id: terminal.id.clone(),
                        title: terminal.title.clone(),
                        running: terminal.running,
                        active: terminal.id == active,
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Resource `usageState`.
    #[must_use]
    pub fn shell_usage_value(&self) -> Value {
        let (turns, input, output, cache, cost) = usage_totals(&self.shell.usage.buckets);
        UsageView {
            period: self.shell.usage.period.clone(),
            loading: self.shell.usage.loading,
            error: self.shell.usage.error.clone(),
            footnote: USAGE_FOOTNOTE.to_string(),
            total_line: format!(
                "{turns} turns \u{b7} {} input \u{b7} {} output \u{b7} {} cache \u{b7} ${cost:.2}",
                format_tokens(input),
                format_tokens(output),
                format_tokens(cache),
            ),
        }
        .to_value()
    }

    /// Resource `usageRows`.
    #[must_use]
    pub fn shell_usage_rows_value(&self) -> Value {
        Value::list(
            self.shell
                .usage
                .buckets
                .iter()
                .map(|bucket| {
                    UsageRowView {
                        key: bucket.key.clone(),
                        label: bucket.key.replace('/', " \u{b7} "),
                        turns: u64_f64(bucket.turns),
                        input_tokens: u64_f64(bucket.input_tokens),
                        output_tokens: u64_f64(bucket.output_tokens),
                        cache_tokens: u64_f64(bucket.cache_tokens),
                        cost_label: format!("${:.2}", bucket.cost_usd),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Resource `usageLimitRows` (label/value records).
    #[must_use]
    pub fn shell_usage_limit_rows_value(&self) -> Value {
        Value::list(
            limits_rows(&self.shell.usage.limits)
                .iter()
                .map(|(label, value)| {
                    SessionFilterView {
                        id: label.clone(),
                        label: label.clone(),
                        detail: value.clone(),
                        selected: false,
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Resource `findState`.
    #[must_use]
    pub fn shell_find_value(&self) -> Value {
        let find = &self.shell.find;
        FindView {
            open: find.open,
            query: find.state.query.clone(),
            count_label: find.state.count_label(),
            error: find.state.error.clone().unwrap_or_default(),
            case_sensitive: find.state.case_sensitive,
            jump_key: find.jump_key.clone(),
            jump_rev: u64_f64(find.jump_rev),
            focus_rev: u64_f64(find.focus_rev),
            loading: find.state.loading,
            has_more: find.state.next_offset().is_some(),
        }
        .to_value()
    }

    /// Resource `machineState`.
    #[must_use]
    pub fn shell_machine_value(&self) -> Value {
        match machine_row(&self.shell_machine_input()) {
            MachineRowModel::SettingsShortcut {
                label, connected, ..
            } => MachineView {
                label,
                connected,
                warn: false,
                multi: false,
                footer: String::new(),
            }
            .to_value(),
            MachineRowModel::FilterMenu { label, warn, .. } => {
                let offline = self
                    .shell
                    .machines
                    .iter()
                    .filter(|machine| machine.status_detail.starts_with("Offline"))
                    .count();
                let paused = self
                    .shell
                    .machines
                    .iter()
                    .filter(|machine| machine.status_detail.starts_with("Paused"))
                    .count();
                let mut footer = format!("{} machines", self.shell.machines.len());
                if offline > 0 {
                    footer.push_str(&format!(" \u{b7} {offline} offline"));
                }
                if paused > 0 {
                    footer.push_str(&format!(" \u{b7} {paused} paused"));
                }
                MachineView {
                    label,
                    connected: self.link.is_live(),
                    warn,
                    multi: true,
                    footer,
                }
                .to_value()
            }
        }
    }

    /// Resource `environmentState`.
    #[must_use]
    pub fn shell_environment_value(&self) -> Value {
        let thread = self.selected_thread();
        EnvironmentView {
            open: self.shell.dock.env_open,
            branch: self.composer.branch_current.clone(),
            base_branch: self.composer.base_branch.clone().unwrap_or_default(),
            use_worktree: thread.is_some_and(|thread| thread.worktree.is_some())
                || self.composer.use_worktree,
            worktree_branch: thread
                .and_then(Self::shell_worktree_branch)
                .unwrap_or_default(),
            provider_label: thread
                .map(|thread| provider_label(&thread.provider.kind))
                .unwrap_or_default(),
            model: thread
                .and_then(|thread| thread.model.clone())
                .unwrap_or_default(),
            permission_mode: thread
                .map(|thread| {
                    koko_core::composer::permission_mode_label(thread.permission_mode).to_string()
                })
                .unwrap_or_default(),
            cwd: thread.map(|thread| thread.cwd.clone()).unwrap_or_default(),
        }
        .to_value()
    }

    /// Resource `addProjectState`.
    #[must_use]
    pub fn shell_add_project_value(&self) -> Value {
        let add = &self.shell.add_project;
        AddProjectView {
            open: add.open,
            path: add.path.clone(),
            parent: add.parent.clone().unwrap_or_default(),
            names: add
                .directories
                .iter()
                .map(|entry| entry.name.clone())
                .collect(),
            paths: add
                .directories
                .iter()
                .map(|entry| entry.path.clone())
                .collect(),
            has_more: add.has_more,
            loading: add.loading,
            error: add.error.clone(),
        }
        .to_value()
    }

    /// Resource `forkState`.
    #[must_use]
    pub fn shell_fork_value(&self) -> Value {
        match &self.shell.fork {
            Some(fork) => ForkView {
                open: true,
                mode: fork.mode.to_string(),
                title: if fork.mode == "move" {
                    "Continue on another machine".to_string()
                } else {
                    "Fork to another machine".to_string()
                },
                machine_id: fork.machine_id.clone().unwrap_or_default(),
                provider_kind: fork.provider_kind.clone(),
                note: fork.note.clone(),
                note_loading: fork.note_loading,
                push_origin: fork.push_origin,
                provision: fork.provision,
                confirm_enabled: fork.machine_id.is_some() && !fork.sending,
                confirm_label: if fork.mode == "move" {
                    "Continue there".to_string()
                } else {
                    "Fork thread".to_string()
                },
                sending: fork.sending,
                error: fork.error.clone(),
                machines: self
                    .shell
                    .machines
                    .iter()
                    .filter(|machine| !machine.local)
                    .map(|machine| ForkMachineView {
                        id: machine.id.clone(),
                        name: machine.name.clone(),
                    })
                    .collect(),
                agents: self
                    .composer
                    .providers
                    .iter()
                    .map(|provider| provider.kind.clone())
                    .collect(),
            }
            .to_value(),
            None => ForkView::default().to_value(),
        }
    }

    /// Resource `spaceRows`.
    #[must_use]
    pub fn shell_spaces_value(&self) -> Value {
        let mut rows = vec![
            SpaceRowView {
                id: String::new(),
                name: "All spaces".to_string(),
                color: String::new(),
                active: self.shell.active_space.is_none(),
            }
            .to_value(),
        ];
        for space in &self.shell.spaces {
            rows.push(
                SpaceRowView {
                    id: space.id.clone(),
                    name: space.name.clone(),
                    color: space.color.clone(),
                    active: self.shell.active_space.as_deref() == Some(space.id.as_str()),
                }
                .to_value(),
            );
        }
        Value::list(rows)
    }

    /// Resource `shellState`.
    #[must_use]
    pub fn shell_shell_value(&self) -> Value {
        ShellView {
            rail_page: self.shell.rail_page.clone(),
            split_dir: if self.shell.panes.len() > 1 {
                self.shell.split_dir.to_string()
            } else {
                String::new()
            },
            panes: self.shell.panes.clone(),
            active_pane: usize_f64(self.shell.active_pane),
            zoom: self.shell.zoom,
            zoom_label: zoom_label(self.shell.zoom),
            zoom_rev: u64_f64(self.shell.zoom_rev),
            agents_checking: self.shell.agents_checking,
            new_space_open: self.shell.new_space.is_some(),
            new_space_name: self
                .shell
                .new_space
                .as_ref()
                .map_or_else(String::new, |entry| entry.name.clone()),
            new_space_sending: self
                .shell
                .new_space
                .as_ref()
                .is_some_and(|entry| entry.sending),
            new_space_rename: self
                .shell
                .new_space
                .as_ref()
                .is_some_and(|entry| entry.rename_space_id.is_some()),
            caught_up_text: if self.filter.attention && self.shell_attention_items().is_empty() {
                "You\u{2019}re all caught up. No threads need attention.".to_string()
            } else {
                String::new()
            },
        }
        .to_value()
    }
}

/// Compact token count (`12.3k`, `1.2M`). Pure.
#[must_use]
pub fn format_tokens(count: u64) -> String {
    if count >= 1_000_000 {
        format!("{:.1}M", u64_f64(count) / 1_000_000.0)
    } else if count >= 1_000 {
        format!("{:.1}k", u64_f64(count) / 1_000.0)
    } else {
        count.to_string()
    }
}
