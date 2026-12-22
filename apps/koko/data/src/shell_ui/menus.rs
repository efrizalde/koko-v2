//! Context menu models, opening, and menu-action dispatch.
//! Split from `shell_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::*;

impl Koko {
    /// Fork/move targets for a thread (other machines). Zero on
    /// a single-machine daemon, which hides the menu items.
    pub(crate) fn shell_fork_targets(&self, thread: &ThreadSummary) -> usize {
        if thread.is_child() || self.shell.machines.len() < 2 {
            0
        } else {
            self.shell.machines.len() - 1
        }
    }

    pub(crate) fn shell_worktree_branch(thread: &ThreadSummary) -> Option<String> {
        thread
            .worktree
            .as_ref()
            .and_then(|worktree| worktree.get("branch"))
            .and_then(Json::as_str)
            .map(str::to_string)
            .filter(|branch| !branch.is_empty())
    }

    /// Builds the open menu's model from live state.
    #[must_use]
    #[allow(
        clippy::too_many_lines,
        reason = "single surface builder, splitting scatters it"
    )]
    pub fn shell_menu_model(&self) -> Option<MenuModel> {
        match self.shell.menu.clone()? {
            OpenMenu::Thread { thread_id } => {
                let thread = self.shell_thread(&thread_id)?;
                Some(thread_menu(&ThreadMenuInput {
                    thread_id: thread_id.clone(),
                    pinned: thread.pinned,
                    unread: self.unread.contains(&thread_id),
                    in_older: thread.older_at.is_some(),
                    keep_out_of_older: thread.keep_out_of_older,
                    coordinator: is_coordinator_thread(thread),
                    fork_targets: self.shell_fork_targets(thread),
                    moved: false,
                    can_open_right: true,
                    can_open_below: true,
                    worktree_branch: Self::shell_worktree_branch(thread),
                }))
            }
            OpenMenu::Titlebar { thread_id } => {
                let thread = self.shell_thread(&thread_id)?;
                let running = matches!(
                    thread.status,
                    ThreadStatus::Running | ThreadStatus::AwaitingApproval
                );
                Some(titlebar_menu(&TitlebarMenuInput {
                    in_split: self.shell.panes.len() > 1,
                    can_split_right: self.shell.panes.len() <= 1,
                    can_split_down: self.shell.panes.len() <= 1,
                    is_subagent: thread.subagent.is_some(),
                    can_stop_subagent: running,
                    worktree: thread.worktree.is_some(),
                    coordinator: is_coordinator_thread(thread),
                    refreshing_context: self.shell.coord_refreshing,
                    context_busy: running || self.shell.coord_refreshing,
                    context_used_tokens: self.shell.coord_context_tokens,
                    pinned: thread.pinned,
                    fork_targets: self.shell_fork_targets(thread),
                    moved: false,
                }))
            }
            OpenMenu::Project { project_id } => {
                let project = self
                    .projects
                    .iter()
                    .find(|project| project.id == project_id)?;
                let order = self.shell_project_order();
                let at = order.iter().position(|id| id == &project_id).unwrap_or(0);
                Some(project_menu(&ProjectMenuInput {
                    project_id: project_id.clone(),
                    is_group: false,
                    can_move_up: at > 0,
                    can_move_down: at + 1 < order.len(),
                    spaces_supported: self.shell.spaces_loaded,
                    spaces: self
                        .shell
                        .spaces
                        .iter()
                        .map(|space| SpaceChoice {
                            id: space.id.clone(),
                            name: space.name.clone(),
                            current: project.space_id.as_deref() == Some(space.id.as_str()),
                        })
                        .collect(),
                    can_provision: self.shell.machines.len() > 1,
                }))
            }
            OpenMenu::Child { child_id } => {
                let child = self.shell_thread(&child_id)?;
                let working = matches!(
                    child.status,
                    ThreadStatus::Running | ThreadStatus::AwaitingApproval
                );
                Some(child_menu(&ChildMenuInput {
                    child_id: child_id.clone(),
                    parent_id: child.parent_thread_id.clone(),
                    delegated: child.delegation.is_some(),
                    working,
                    can_stop: working,
                }))
            }
            OpenMenu::Bell => Some(bell_menu(&BellMenuInput {
                attention_filter: self.filter.attention,
                attention_count: self.shell_attention_items().len(),
            })),
            OpenMenu::Machine => match machine_row(&self.shell_machine_input()) {
                MachineRowModel::FilterMenu { menu, .. } => Some(menu),
                MachineRowModel::SettingsShortcut { .. } => None,
            },
            OpenMenu::App => Some(app_menu(&AppMenuInput {
                is_mac: cfg!(target_os = "macos"),
                agents_checking: self.shell.agents_checking,
                agents_ready: Some(
                    self.composer
                        .providers
                        .iter()
                        .filter(|provider| provider.available)
                        .count(),
                ),
                version: env!("CARGO_PKG_VERSION").to_string(),
            })),
            OpenMenu::Handoff { thread_id } => {
                let thread = self.shell_thread(&thread_id)?;
                Some(handoff_menu(
                    &self.shell_handoff_providers(),
                    &thread.provider.kind,
                ))
            }
        }
    }

    /// Project ids in sidebar order (persisted order, then new).
    pub(crate) fn shell_project_order(&self) -> Vec<String> {
        let mut order: Vec<String> = self
            .project_order
            .iter()
            .filter(|id| self.projects.iter().any(|project| &project.id == *id))
            .cloned()
            .collect();
        for project in &self.projects {
            if !order.contains(&project.id) {
                order.push(project.id.clone());
            }
        }
        order
    }

    pub(crate) fn shell_machine_input(&self) -> MachineMenuInput {
        MachineMenuInput {
            machines: self.shell.machines.clone(),
            selected: self.shell.machine_filter.clone(),
            connected: self.link.is_live(),
            local_name: self.machine_name.clone(),
        }
    }

    pub(crate) fn shell_handoff_providers(&self) -> Vec<HandoffProvider> {
        self.composer
            .providers
            .iter()
            .map(|provider| HandoffProvider {
                kind: provider.kind.clone(),
                available: provider.available,
                default_model: koko_core::composer::default_model(provider)
                    .map(|model| model.display_name.clone()),
            })
            .collect()
    }

    /// Opens a menu (kind + anchor ids from the Contract).
    pub fn shell_menu_open(&mut self, kind: &str, id: &str) -> Vec<String> {
        let mut frames = Vec::new();
        // An unknown kind, or an empty anchor id for a menu
        // that acts on one, names no menu: replacing the open
        // menu would close it, and a "" anchor would let its
        // rows pin/archive/dismiss against nothing.
        let anchored = matches!(
            kind,
            "thread" | "titlebar" | "project" | "child" | "handoff"
        );
        if (anchored && !crate::is_canonical_id(id))
            || !matches!(
                kind,
                "thread"
                    | "titlebar"
                    | "project"
                    | "child"
                    | "bell"
                    | "machine"
                    | "app"
                    | "handoff"
            )
        {
            return frames;
        }
        self.shell.menu = match kind {
            "thread" => Some(OpenMenu::Thread {
                thread_id: id.to_string(),
            }),
            "titlebar" => Some(OpenMenu::Titlebar {
                thread_id: id.to_string(),
            }),
            "project" => {
                frames.extend(self.shell_refresh_spaces());
                Some(OpenMenu::Project {
                    project_id: id.to_string(),
                })
            }
            "child" => Some(OpenMenu::Child {
                child_id: id.to_string(),
            }),
            "bell" => Some(OpenMenu::Bell),
            "machine" => match machine_row(&self.shell_machine_input()) {
                MachineRowModel::FilterMenu { .. } => Some(OpenMenu::Machine),
                MachineRowModel::SettingsShortcut { .. } => None,
            },
            "app" => Some(OpenMenu::App),
            "handoff" => Some(OpenMenu::Handoff {
                thread_id: id.to_string(),
            }),
            _ => None,
        };
        frames
    }

    /// Picks a menu row by flattened row id.
    pub fn shell_menu_pick(&mut self, store: &mut Store, row_id: &str) -> Vec<String> {
        let Some(model) = self.shell_menu_model() else {
            self.shell.menu = None;
            return Vec::new();
        };
        let Some(item) = menu_item_find(&model, row_id) else {
            return Vec::new();
        };
        if item.disabled || item.separator || !item.submenu.is_empty() {
            return Vec::new();
        }
        let action = item.action.clone();
        let menu = self.shell.menu.take();
        self.shell_dispatch_menu_action(store, menu, action)
    }

    /// Dispatches one menu action.
    #[allow(
        clippy::too_many_lines,
        reason = "single surface builder, splitting scatters it"
    )]
    pub fn shell_dispatch_menu_action(
        &mut self,
        store: &mut Store,
        menu: Option<OpenMenu>,
        action: MenuAction,
    ) -> Vec<String> {
        let mut frames = Vec::new();
        let thread_id = match &menu {
            Some(OpenMenu::Thread { thread_id })
            | Some(OpenMenu::Titlebar { thread_id })
            | Some(OpenMenu::Handoff { thread_id }) => Some(thread_id.clone()),
            Some(OpenMenu::Child { child_id }) => Some(child_id.clone()),
            _ => self.selected_id.clone(),
        };
        let project_id = match &menu {
            Some(OpenMenu::Project { project_id }) => Some(project_id.clone()),
            _ => thread_id
                .as_deref()
                .and_then(|id| self.shell_thread(id))
                .map(|thread| thread.project_id.clone())
                .filter(|id| !is_free_chat_project(id)),
        };
        match action {
            MenuAction::None => {}
            MenuAction::RenameThread => {
                if let Some(id) = thread_id {
                    let title = self
                        .shell_thread(&id)
                        .map(|thread| thread.title.clone())
                        .unwrap_or_default();
                    self.shell.rename = Some(RenameState {
                        kind: "thread",
                        id,
                        text: title,
                    });
                }
            }
            MenuAction::TogglePin => {
                if let Some(id) = thread_id {
                    let pinned = self
                        .shell_thread(&id)
                        .map(|thread| !thread.pinned)
                        .unwrap_or(true);
                    if let Some(thread) = self.threads.iter_mut().find(|t| t.id == id) {
                        thread.pinned = pinned;
                    }
                    frames.extend(
                        self.link
                            .update_thread(&ThreadsUpdateParams {
                                thread_id: id,
                                title: None,
                                pinned: Some(pinned),
                                permission_mode: None,
                                keep_out_of_older: None,
                                move_out_of_older: false,
                            })
                            .send,
                    );
                }
            }
            MenuAction::MarkUnread => {
                if let Some(id) = thread_id {
                    self.shell_mark_unread(&id);
                }
            }
            MenuAction::MoveOutOfOlder => {
                if let Some(id) = thread_id {
                    if let Some(thread) = self.threads.iter_mut().find(|t| t.id == id) {
                        thread.older_at = None;
                    }
                    frames.extend(
                        self.link
                            .update_thread(&ThreadsUpdateParams {
                                thread_id: id,
                                title: None,
                                pinned: None,
                                permission_mode: None,
                                keep_out_of_older: None,
                                move_out_of_older: true,
                            })
                            .send,
                    );
                }
            }
            MenuAction::ToggleKeepOutOfOlder => {
                if let Some(id) = thread_id {
                    let keep = self
                        .shell_thread(&id)
                        .map(|thread| !thread.keep_out_of_older)
                        .unwrap_or(true);
                    if let Some(thread) = self.threads.iter_mut().find(|t| t.id == id) {
                        thread.keep_out_of_older = keep;
                    }
                    frames.extend(
                        self.link
                            .update_thread(&ThreadsUpdateParams {
                                thread_id: id,
                                title: None,
                                pinned: None,
                                permission_mode: None,
                                keep_out_of_older: Some(keep),
                                move_out_of_older: false,
                            })
                            .send,
                    );
                }
            }
            MenuAction::OpenHandoff { target } => {
                if let Some(id) = thread_id {
                    match target {
                        Some(kind) => frames.extend(self.shell_start_handoff(store, &id, &kind)),
                        None => {
                            self.shell.handoff = Some(HandoffUi {
                                thread_id: id,
                                sending: false,
                                error: String::new(),
                            });
                        }
                    }
                }
            }
            MenuAction::ForkToMachine => {
                if let Some(id) = thread_id {
                    self.shell_open_fork("fork", &id);
                }
            }
            MenuAction::MoveToMachine => {
                if let Some(id) = thread_id {
                    self.shell_open_fork("move", &id);
                }
            }
            MenuAction::OpenRight => {
                if let Some(id) = thread_id {
                    frames.extend(self.shell_open_in_split(&id, "right"));
                }
            }
            MenuAction::OpenBelow => {
                if let Some(id) = thread_id {
                    frames.extend(self.shell_open_in_split(&id, "down"));
                }
            }
            MenuAction::SplitRight => frames.extend(self.shell_split_pane("right")),
            MenuAction::SplitDown => frames.extend(self.shell_split_pane("down")),
            MenuAction::ExpandPane => {
                if let Some(id) = self
                    .shell
                    .panes
                    .get(self.shell.active_pane)
                    .cloned()
                    .or_else(|| self.selected_id.clone())
                {
                    self.shell.panes = vec![id.clone()];
                    self.shell.active_pane = 0;
                    frames.extend(self.shell_select_thread(&id));
                }
            }
            MenuAction::ClosePane => frames.extend(self.shell_close_pane()),
            MenuAction::OpenParent => {
                if let Some(parent) = thread_id
                    .as_deref()
                    .and_then(|id| self.shell_thread(id))
                    .and_then(|thread| thread.parent_thread_id.clone())
                {
                    frames.extend(self.shell_select_thread(&parent));
                }
            }
            MenuAction::OpenChild => {
                if let Some(id) = thread_id {
                    frames.extend(self.shell_select_thread(&id));
                }
            }
            MenuAction::DismissChild => {
                if let Some(id) = thread_id {
                    self.dismissed_children.insert(id);
                    self.shell.persist_dirty = true;
                }
            }
            MenuAction::StopChild { route } => {
                if let Some(id) = thread_id {
                    frames.extend(self.shell_stop_child(&id, route));
                }
            }
            MenuAction::RemoveWorktree => {
                if let Some(id) = thread_id {
                    frames.extend(self.shell_open_worktree(&id));
                }
            }
            MenuAction::ArchiveThread => {
                if let Some(id) = thread_id {
                    frames.extend(self.shell_archive_thread(store, &id));
                }
            }
            MenuAction::RefreshContext => frames.extend(self.shell_coordinator_refresh()),
            MenuAction::NewThread => {
                frames.extend(self.shell_open_draft(project_id, DraftPurpose::Thread));
            }
            MenuAction::ResumeSession => frames.extend(self.shell_sessions_open(project_id)),
            MenuAction::RenameProject => {
                if let Some(id) = project_id {
                    let name = self
                        .projects
                        .iter()
                        .find(|project| project.id == id)
                        .map(|project| project.name.clone())
                        .unwrap_or_default();
                    self.shell.rename = Some(RenameState {
                        kind: "project",
                        id,
                        text: name,
                    });
                }
            }
            MenuAction::Repositories => {
                // The members panel lives on the schedules rail
                // page (projects section); navigate there and
                // open it for this project.
                if let Some(id) = project_id {
                    self.shell.rail_page = "schedules".to_string();
                    self.shell.persist_dirty = true;
                    let req = self.begin_project_members(&id);
                    self.send_m8(store, req);
                    self.announce();
                }
            }
            MenuAction::MoveProjectUp => {
                if let Some(id) = project_id {
                    self.shell_move_project(&id, -1);
                }
            }
            MenuAction::MoveProjectDown => {
                if let Some(id) = project_id {
                    self.shell_move_project(&id, 1);
                }
            }
            MenuAction::MoveToSpace { space_id } => {
                if let Some(id) = project_id {
                    match space_id {
                        Some(space) => {
                            frames.extend(self.shell_move_project_space(
                                store,
                                &id,
                                Some(space),
                                MoveAnnouncement::Announce,
                            ));
                        }
                        None => {
                            self.shell.new_space = Some(NewSpaceUi {
                                project_id: id,
                                name: String::new(),
                                sending: false,
                                rename_space_id: None,
                            });
                        }
                    }
                }
            }
            MenuAction::ProvisionProject => {
                self.shell_push_toast(
                    store,
                    ToastKind::Notice,
                    "Not available yet".to_string(),
                    "Adding a project to another machine needs the multi-machine daemon surfaces."
                        .to_string(),
                    None,
                    ToastAction::None,
                    Some(DEFAULT_TOAST_TTL_MS),
                );
            }
            MenuAction::RemoveProject => {
                if let Some(id) = project_id {
                    frames.extend(self.shell_remove_project(&id));
                }
            }
            MenuAction::ToggleAttentionFilter => self.shell_bell_toggle(),
            MenuAction::DismissAllAttention => self.shell_dismiss_all_attention(),
            MenuAction::OpenSettings { section } => {
                self.settings_open(store, section, section);
            }
            MenuAction::FilterMachine { machine_id } => {
                self.shell.machine_filter = machine_id;
                self.shell.persist_dirty = true;
            }
            MenuAction::AddProject => frames.extend(self.shell_add_project_open(store)),
            MenuAction::CommandsAndShortcuts => frames.extend(self.shell_palette_open()),
            MenuAction::ZoomIn => self.shell_zoom_step(1),
            MenuAction::ZoomOut => self.shell_zoom_step(-1),
            MenuAction::ZoomActualSize => self.shell_set_zoom(1.0),
            MenuAction::ReloadAgents => {
                self.shell.agents_checking = true;
                frames.extend(
                    self.link
                        .providers_list(
                            self.composer_project().as_deref(),
                            koko_client::link::ProviderRefresh::Forced,
                        )
                        .send,
                );
            }
            MenuAction::AgentSettings => {
                self.settings_open(store, "agents", "agents");
            }
            MenuAction::About => {
                self.settings_open(store, "about", "about");
            }
        }
        frames
    }
}
