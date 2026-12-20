//! Resource values: bell, toasts, menus, dialogs, palette, sessions.
//! Split from `shell_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::*;

/// Decodes machines from a `network.status` result (tolerant:
/// the v2 protocol has no typed network payload yet). Pure.
#[must_use]
pub fn machines_from_json(result: &Json, local_name: &str) -> Vec<MachineChoice> {
    let Some(items) = result.get("machines").and_then(Json::as_array) else {
        return Vec::new();
    };
    let mut seen = std::collections::HashSet::new();
    items
        .iter()
        .filter_map(|item| {
            // Machine ids pick/route verbatim: a padded
            // spelling twins the canonical machine, a
            // blank id names none, repeats list once.
            let id = crate::canonical_id(&json_str(item, "id"))?;
            if !seen.insert(id.clone()) {
                return None;
            }
            let local = item.get("local").and_then(Json::as_bool).unwrap_or(false);
            let status = item
                .get("status")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .trim()
                .to_lowercase();
            let status_detail = if status.contains("offline") || status.contains("away") {
                "Offline".to_string()
            } else if status.contains("paused") {
                "Paused".to_string()
            } else if status.contains("link") {
                "Link down".to_string()
            } else {
                "Online".to_string()
            };
            Some(MachineChoice {
                id,
                name: {
                    let name = json_str(item, "name").trim().to_string();
                    if name.is_empty() && local {
                        local_name.to_string()
                    } else {
                        name
                    }
                },
                local,
                status_detail,
            })
        })
        .collect()
}

impl Koko {
    /// Resource `bellState`.
    #[must_use]
    pub fn shell_bell_value(&self) -> Value {
        let items = self.shell_attention_items();
        BellView {
            dot: bell_kind(&items)
                .map(|kind| kind.as_str().to_string())
                .unwrap_or_default(),
            count: usize_f64(items.len()),
            filter_on: self.filter.attention,
        }
        .to_value()
    }

    /// Resource `toastRows`.
    #[must_use]
    pub fn shell_toasts_value(&self) -> Value {
        Value::list(
            self.shell
                .toasts
                .iter()
                .map(|toast| {
                    ToastView {
                        id: u64_f64(toast.id),
                        kind: toast.kind.as_str().to_string(),
                        title: toast.title.clone(),
                        body: toast.body.clone(),
                        thread_id: toast.thread_id.clone().unwrap_or_default(),
                        action_label: toast.action_label().to_string(),
                        sticky: toast.ttl_ms.is_none(),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Resource `menuState`.
    #[must_use]
    pub fn shell_menu_value(&self) -> Value {
        match (&self.shell.menu, self.shell_menu_model()) {
            (Some(menu), Some(model)) => MenuView {
                open: true,
                test_id: model.test_id.to_string(),
                width: model.width.map(f64::from).unwrap_or(0.0),
                anchor_id: menu.anchor_id(),
            }
            .to_value(),
            _ => MenuView::default().to_value(),
        }
    }

    /// Resource `menuRows`.
    #[must_use]
    pub fn shell_menu_rows_value(&self) -> Value {
        match self.shell_menu_model() {
            Some(model) => Value::list(
                menu_rows_flatten(&model)
                    .iter()
                    .map(MenuRowView::to_value)
                    .collect(),
            ),
            None => Value::list(vec![]),
        }
    }

    /// Resource `renameState`.
    #[must_use]
    pub fn shell_rename_value(&self) -> Value {
        match &self.shell.rename {
            Some(rename) => RenameView {
                active: true,
                kind: rename.kind.to_string(),
                id: rename.id.clone(),
                text: rename.text.clone(),
                test_id: format!("rename-{}", rename.id),
            }
            .to_value(),
            None => RenameView::default().to_value(),
        }
    }

    /// Resource `confirmState`.
    #[must_use]
    pub fn shell_confirm_value(&self) -> Value {
        match &self.shell.confirm {
            Some(confirm) => ConfirmView {
                open: true,
                test_id: confirm.test_id().to_string(),
                title: confirm.title().to_string(),
                detail: confirm.detail(),
                confirm_label: confirm.confirm_label().to_string(),
                destructive: matches!(confirm, Confirm::RemoveChildWorktree { .. }),
            }
            .to_value(),
            None => ConfirmView::default().to_value(),
        }
    }

    /// Resource `handoffState` (+ `handoffRows` via menu rows).
    #[must_use]
    pub fn shell_handoff_value(&self) -> Value {
        match &self.shell.handoff {
            Some(handoff) => {
                let current = self
                    .shell_thread(&handoff.thread_id)
                    .map(|thread| thread.provider.kind.clone())
                    .unwrap_or_default();
                let model = handoff_model(&self.shell_handoff_providers(), &current);
                HandoffView {
                    open: true,
                    title: model.title.to_string(),
                    description: model.description.to_string(),
                    empty_text: if model.items.is_empty() {
                        model.empty_text.to_string()
                    } else {
                        String::new()
                    },
                    sending: handoff.sending,
                    error: handoff.error.clone(),
                }
                .to_value()
            }
            None => HandoffView::default().to_value(),
        }
    }

    /// Resource `handoffRows`.
    #[must_use]
    pub fn shell_handoff_rows_value(&self) -> Value {
        let Some(handoff) = &self.shell.handoff else {
            return Value::list(vec![]);
        };
        let current = self
            .shell_thread(&handoff.thread_id)
            .map(|thread| thread.provider.kind.clone())
            .unwrap_or_default();
        let model = handoff_model(&self.shell_handoff_providers(), &current);
        Value::list(
            model
                .items
                .iter()
                .map(|item| {
                    MenuRowView {
                        id: item.id.clone(),
                        test_id: item.test_id.clone(),
                        label: item.label.clone(),
                        detail: item.detail.clone(),
                        shortcut: String::new(),
                        icon: item.icon.to_string(),
                        disabled: item.disabled,
                        destructive: false,
                        checked: -1.0,
                        separator: false,
                        submenu: false,
                        depth: 0.0,
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Resource `worktreeState`.
    #[must_use]
    pub fn shell_worktree_value(&self) -> Value {
        let Some(worktree) = &self.shell.worktree else {
            return WorktreeView::default().to_value();
        };
        let title = self
            .shell_thread(&worktree.thread_id)
            .map(thread_title)
            .unwrap_or_else(|| "This thread".to_string());
        let lead = if title.ends_with(['.', '!', '?', '\u{2026}']) {
            title
        } else {
            format!("{title}.")
        };
        let inspection = worktree.inspection.as_ref();
        let removed = inspection.is_some_and(|found| !found.exists);
        WorktreeView {
            open: true,
            title: if removed {
                "Worktree removed".to_string()
            } else {
                "Remove this worktree?".to_string()
            },
            description: format!(
                "{lead} Keep this conversation and saved source. Continuing recreates its worktree."
            ),
            path: inspection.map(|found| found.path.clone()).unwrap_or_default(),
            branch_line: inspection
                .map(|found| format!("Branch: {}", found.branch))
                .unwrap_or_default(),
            status_line: inspection
                .filter(|found| found.exists)
                .map(|found| {
                    format!(
                        "{} {}",
                        if found.clean {
                            "Source is clean."
                        } else {
                            "Source has changes."
                        },
                        if found.merged {
                            "The branch is merged into the project checkout."
                        } else {
                            "The branch has commits that are not merged into the project checkout."
                        }
                    )
                })
                .unwrap_or_else(|| {
                    if removed {
                        "The folder is removed. Your conversation and source recovery ref remain available."
                            .to_string()
                    } else {
                        String::new()
                    }
                }),
            blockers: inspection
                .map(|found| found.blockers.clone())
                .unwrap_or_default(),
            show_force: inspection.is_some_and(WorktreeInspection::unsafe_to_remove),
            force: worktree.force,
            delete_branch: worktree.delete_branch,
            delete_branch_enabled: inspection.is_some_and(|found| found.merged),
            ignored_line: inspection
                .filter(|found| found.ignored_files > 0)
                .map(|found| {
                    format!(
                        "{} ignored files remain. Move deliverables or remove build output before continuing.",
                        found.ignored_files
                    )
                })
                .unwrap_or_default(),
            loading_line: if inspection.is_none() && worktree.error.is_empty() {
                "Checking worktree owners and source\u{2026}".to_string()
            } else {
                String::new()
            },
            error: worktree.error.clone(),
            remove_label: if worktree.busy {
                "Removing\u{2026}".to_string()
            } else if worktree.force {
                "Remove worktree anyway".to_string()
            } else {
                "Remove worktree".to_string()
            },
            remove_enabled: worktree_remove_enabled(
                inspection,
                if worktree.force {
                    RemovalForce::Force
                } else {
                    RemovalForce::Guarded
                },
                if worktree.busy {
                    WorktreeBusy::Busy
                } else {
                    WorktreeBusy::Idle
                },
            ),
            removed,
            busy: worktree.busy,
        }
        .to_value()
    }

    /// Resource `archivedBar`.
    #[must_use]
    pub fn shell_archived_bar_value(&self) -> Value {
        let archived = self
            .shell
            .archived_selected
            .as_ref()
            .filter(|thread| self.selected_id.as_deref() == Some(thread.id.as_str()));
        ArchivedBarView {
            visible: archived.is_some(),
            thread_id: archived.map(|thread| thread.id.clone()).unwrap_or_default(),
        }
        .to_value()
    }

    /// Resource `archivedDialog`.
    #[must_use]
    pub fn shell_archived_value(&self) -> Value {
        let archived = &self.shell.archived;
        ArchivedView {
            open: archived.open,
            title: "Archived".to_string(),
            description: archived
                .project_id
                .as_deref()
                .map(|id| project_name_of(&self.projects, id))
                .unwrap_or_default(),
            query: archived.query.clone(),
            scope_all: archived.scope_all,
            date_range: archived.date_range.clone(),
            has_changes: archived.has_changes,
            result_line: archived.result_line(),
            empty_title: archived.empty_title().unwrap_or_default().to_string(),
            error: archived.error.clone(),
            loading: archived.loading,
            has_more: archived.has_more,
        }
        .to_value()
    }

    /// Resource `archivedRows`.
    #[must_use]
    pub fn shell_archived_rows_value(&self) -> Value {
        Value::list(
            self.shell
                .archived
                .rows
                .iter()
                .enumerate()
                .map(|(index, row)| {
                    ArchivedRowView {
                        id: row.id.clone(),
                        test_id: format!("archived-thread-{}", row.id),
                        title: row.title.clone(),
                        detail: row.detail.clone(),
                        project_name: if self.shell.archived.scope_all {
                            row.project_name.clone()
                        } else {
                            String::new()
                        },
                        time_label: relative_time_label(
                            &row.updated_at,
                            self.last_now_ms,
                            self.utc_offset_min,
                        ),
                        selected: index == self.shell.archived.selected,
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Resource `paletteState`.
    #[must_use]
    pub fn shell_palette_value(&self) -> Value {
        PaletteView {
            open: self.shell.palette.open,
            query: self.shell.palette.query.clone(),
            placeholder: PALETTE_PLACEHOLDER.to_string(),
            empty_text: PALETTE_EMPTY.to_string(),
            selected: usize_f64(self.shell.palette.selected),
        }
        .to_value()
    }

    /// Resource `paletteRows`.
    #[must_use]
    pub fn shell_palette_rows_value(&self) -> Value {
        let mut views: Vec<Value> = Vec::new();
        let mut last_group = "";
        for (index, row) in self.shell_palette_rows().iter().enumerate() {
            if row.group != last_group {
                last_group = row.group;
                views.push(
                    PaletteRowView {
                        id: format!("header:{}", row.group),
                        test_id: format!("palette-group-{}", row.group),
                        group: row.group.to_string(),
                        title: row.group.to_string(),
                        header: true,
                        ..PaletteRowView::default()
                    }
                    .to_value(),
                );
            }
            views.push(
                PaletteRowView {
                    id: row.id.clone(),
                    test_id: format!("palette-item-{}", row.id),
                    group: row.group.to_string(),
                    title: row.title.clone(),
                    detail: row.detail.clone(),
                    icon: palette_row_icon(self.settings_panel.icons.selected(), row),
                    archived: row.archived,
                    selected: index == self.shell.palette.selected,
                    shortcut: row.shortcut.to_string(),
                    header: false,
                }
                .to_value(),
            );
        }
        Value::list(views)
    }

    /// Resource `coordinatorState`.
    #[must_use]
    pub fn shell_coordinator_value(&self) -> Value {
        let selected = self.selected_thread();
        let is_coordinator = selected.is_some_and(is_coordinator_thread);
        let placeholder = if is_coordinator {
            let project = selected
                .and_then(|thread| thread.coordinator_project_id.as_deref())
                .map(|id| project_name_of(&self.projects, id))
                .unwrap_or_else(|| "this project".to_string());
            thread_placeholder(&project)
        } else {
            self.shell.draft.placeholder()
        };
        let send_reason = if self.shell.draft.purpose == DraftPurpose::Coordinator
            && self.selected_id.is_none()
        {
            let key = self.shell.draft.draft_key();
            let text = self
                .composer
                .drafts
                .get(&key)
                .map(|draft| draft.text.clone())
                .unwrap_or_default();
            self.shell
                .draft
                .validate_send(&text, DraftContent::Text)
                .err()
                .unwrap_or_default()
                .to_string()
        } else {
            String::new()
        };
        let running = selected.is_some_and(|thread| {
            matches!(
                thread.status,
                ThreadStatus::Running | ThreadStatus::AwaitingApproval
            )
        });
        CoordinatorView {
            purpose: match self.shell.draft.purpose {
                DraftPurpose::Coordinator => "coordinator".to_string(),
                DraftPurpose::Thread => "thread".to_string(),
            },
            eyebrow: self.shell.draft.eyebrow().to_string(),
            hint: self.shell.draft.hint().unwrap_or_default().to_string(),
            placeholder,
            project_id: self.shell.draft.project_id.clone().unwrap_or_default(),
            project_name: self.shell.draft.project_name.clone().unwrap_or_default(),
            send_reason,
            is_coordinator,
            titlebar_label: if is_coordinator {
                "Project coordinator".to_string()
            } else {
                String::new()
            },
            chip: if is_coordinator {
                selected
                    .and_then(|thread| edits_not_blocked_chip(&thread.provider.kind))
                    .unwrap_or_default()
            } else {
                String::new()
            },
            refresh_label: if is_coordinator {
                "Refresh context".to_string()
            } else {
                String::new()
            },
            refresh_enabled: is_coordinator
                && refresh_context_available(
                    if running {
                        TurnActivity::Running
                    } else {
                        TurnActivity::Idle
                    },
                    if self.shell.coord_refreshing {
                        ContextRefresh::Rotating
                    } else {
                        ContextRefresh::Idle
                    },
                ),
            busy: self.shell.coord_pending.is_some() || self.shell.coord_refreshing,
            error: self.shell.coord_error.clone(),
        }
        .to_value()
    }

    /// Resource `sessionsState`.
    #[must_use]
    pub fn shell_sessions_value(&self) -> Value {
        let sessions = &self.shell.sessions;
        let dialog = &sessions.dialog;
        let buttons = dialog.footer_buttons();
        SessionsView {
            open: sessions.open,
            title: koko_core::sessions::DIALOG_TITLE.to_string(),
            description: koko_core::sessions::DIALOG_DESCRIPTION.to_string(),
            query: dialog.query.clone(),
            search_placeholder: koko_core::sessions::SEARCH_PLACEHOLDER.to_string(),
            agent_label: sessions
                .agent
                .as_deref()
                .map(provider_label)
                .unwrap_or_else(|| "All agents".to_string()),
            project_label: sessions
                .project
                .as_deref()
                .map(|id| project_name_of(&self.projects, id))
                .unwrap_or_else(|| "All projects".to_string()),
            show_project_filter: sessions.scoped,
            primary_label: dialog.primary_label().to_string(),
            primary_enabled: dialog.primary_enabled(),
            footer_line: dialog.footer_line().to_string(),
            empty_title: dialog.empty_title().unwrap_or_default(),
            empty_body: if sessions.error.is_empty() {
                dialog.empty_body().unwrap_or_default()
            } else {
                sessions.error.clone()
            },
            empty_action: dialog.empty_action().unwrap_or_default().to_string(),
            errors: sessions.errors.clone(),
            loading: matches!(dialog.load, SessionsLoadState::Loading),
            opening: dialog.opening,
            show_previous: buttons.contains(&koko_core::sessions::PREVIOUS_LABEL),
            show_next: buttons.contains(&koko_core::sessions::NEXT_LABEL),
            show_load_more: buttons.contains(&koko_core::sessions::LOAD_MORE_LABEL),
        }
        .to_value()
    }

    /// Resource `sessionRows`.
    #[must_use]
    pub fn shell_session_rows_value(&self) -> Value {
        Value::list(
            self.shell
                .sessions
                .dialog
                .rows
                .iter()
                .enumerate()
                .map(|(index, session)| {
                    SessionRowView {
                        id: format!("{}:{}", session.provider, session.id),
                        provider: session.provider.clone(),
                        title: session_title(session),
                        subtitle: session_subtitle(session),
                        time_label: relative_time_label(
                            &session.updated_at,
                            self.last_now_ms,
                            self.utc_offset_min,
                        ),
                        in_koko: session_imported(session),
                        selected: index == self.shell.sessions.dialog.selected,
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Resource `sessionAgentRows`.
    #[must_use]
    pub fn shell_session_agent_rows_value(&self) -> Value {
        let mut rows = vec![
            SessionFilterView {
                id: String::new(),
                label: "All agents".to_string(),
                detail: String::new(),
                selected: self.shell.sessions.agent.is_none(),
            }
            .to_value(),
        ];
        for kind in SESSION_PROVIDER_KINDS {
            let installed = self
                .composer
                .providers
                .iter()
                .any(|provider| provider.kind == kind && provider.available);
            rows.push(
                SessionFilterView {
                    id: kind.to_string(),
                    label: provider_label(kind),
                    detail: if installed {
                        String::new()
                    } else {
                        "Not installed".to_string()
                    },
                    selected: self.shell.sessions.agent.as_deref() == Some(kind),
                }
                .to_value(),
            );
        }
        Value::list(rows)
    }

    /// Resource `sessionProjectRows`.
    #[must_use]
    pub fn shell_session_project_rows_value(&self) -> Value {
        let mut rows = vec![
            SessionFilterView {
                id: String::new(),
                label: "All projects".to_string(),
                detail: String::new(),
                selected: self.shell.sessions.project.is_none(),
            }
            .to_value(),
        ];
        for project in &self.projects {
            rows.push(
                SessionFilterView {
                    id: project.id.clone(),
                    label: project.name.clone(),
                    detail: String::new(),
                    selected: self.shell.sessions.project.as_deref() == Some(project.id.as_str()),
                }
                .to_value(),
            );
        }
        Value::list(rows)
    }
}
