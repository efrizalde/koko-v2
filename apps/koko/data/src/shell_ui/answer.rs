//! OS notices, persisted shell state, and answer-source routing.
//! Split from `shell_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::*;

/// Rail pages the Contract renders; anything else names no
/// page (a bogus pick or corrupt saved page would strand the
/// rail where no button highlights, and persist that).
/// A move delta arg, or `None` when it names no move:
/// missing, non-number, fractional, or non-finite. Reading
/// it as 0 would still clamp a stale selection onto a real
/// row nobody picked.
fn move_delta(args: &[Value]) -> Option<i64> {
    match args.first() {
        Some(Value::Number(n)) if n.is_finite() && n.fract() == 0.0 => Some(f64_i64(*n)),
        _ => None,
    }
}

fn is_rail_page(page: &str) -> bool {
    matches!(
        page,
        "home" | "notes" | "tasks" | "schedules" | "prs" | "usage"
    )
}

/// Saved panels, unknown ids dropped and duplicates collapsed
/// (a corrupt file listing a panel twice must not render it
/// twice).
fn saved_panels(value: Option<&Json>) -> Vec<ShellPanel> {
    let mut panels: Vec<ShellPanel> = Vec::new();
    if let Some(list) = value.and_then(Json::as_array) {
        for panel in list
            .iter()
            .filter_map(|panel| panel.as_str().and_then(ShellPanel::from_id))
        {
            if !panels.contains(&panel) {
                panels.push(panel);
            }
        }
    }
    panels
}

impl Koko {
    /// Takes a pending OS notification for the platform layer.
    pub fn shell_take_os_notice(&mut self) -> Option<OsNotice> {
        self.shell.os_notice.take()
    }

    /// Shell state as JSON for the parent's UI-state file.
    #[must_use]
    pub fn shell_state_json(&self) -> Json {
        let dock_threads: serde_json::Map<String, Json> = self
            .shell
            .dock
            .per_thread
            .iter()
            .map(|(thread_id, state)| {
                (
                    thread_id.clone(),
                    json!({
                        "open": state.open,
                        "panels": state.panels.iter().map(|panel| panel.id()).collect::<Vec<_>>(),
                        "active_panel": state.active_panel.id(),
                        "tabs": state.tabs.iter().map(|tab| json!({
                            "kind": tab.kind.id(),
                            "title": tab.title,
                            "ref_id": tab.ref_id,
                        })).collect::<Vec<_>>(),
                        "active_tab": state.active_tab,
                    }),
                )
            })
            .collect();
        json!({
            "zoom": self.shell.zoom,
            "rail_page": self.shell.rail_page,
            "machine_filter": self.shell.machine_filter,
            "active_space": self.shell.active_space,
            "dock": {
                "open": self.shell.dock.open,
                "width": self.shell.dock.width,
                "panels": self.shell.dock.panels.iter().map(|panel| panel.id()).collect::<Vec<_>>(),
                "active_panel": self.shell.dock.active_panel.id(),
            },
            "dock_threads": dock_threads,
        })
    }

    /// Loads shell state written by [`Self::shell_state_json`].
    pub fn shell_load_state(&mut self, state: &Json) {
        if let Some(zoom) = state.get("zoom").and_then(Json::as_f64) {
            // Snap like the settings prefs load: a corrupt saved
            // zoom (0, negative, huge) must not stick the UI at an
            // unusable scale.
            self.shell.zoom = ZOOM_STEPS[nearest_zoom_index(zoom)];
        }
        if let Some(page) = state
            .get("rail_page")
            .and_then(Json::as_str)
            .filter(|page| is_rail_page(page))
        {
            self.shell.rail_page = page.to_string();
        }
        // The pick arms refuse padded identities; a persisted
        // one matches no machine/space and would re-persist
        // forever, filtering the sidebar to nothing.
        self.shell.machine_filter =
            json_opt_str(state, "machine_filter").filter(|id| crate::is_canonical_id(id));
        self.shell.active_space =
            json_opt_str(state, "active_space").filter(|id| crate::is_canonical_id(id));
        if let Some(dock) = state.get("dock") {
            self.shell.dock.open = dock.get("open").and_then(Json::as_bool).unwrap_or(false);
            if let Some(width) = dock.get("width").and_then(Json::as_f64) {
                self.shell.dock.width = width.clamp(DOCK_MIN_WIDTH, DOCK_MAX_WIDTH);
            }
            self.shell.dock.panels = saved_panels(dock.get("panels"));
            if let Some(panel) = dock
                .get("active_panel")
                .and_then(Json::as_str)
                .and_then(ShellPanel::from_id)
            {
                self.shell.dock.active_panel = panel;
            }
        }
        if let Some(threads) = state.get("dock_threads").and_then(Json::as_object) {
            // Reloading replaces, never appends: a second load
            // must not duplicate the order or keep stale threads.
            self.shell.dock.per_thread.clear();
            self.shell.dock.per_thread_order.clear();
            for (thread_id, saved) in threads {
                if !crate::is_canonical_id(thread_id) {
                    continue;
                }
                let panels = saved_panels(saved.get("panels"));
                // One tab per key, first mention wins: the
                // open/focus path dedupes by key, so a saved
                // duplicate would render two rows fighting
                // over one active key.
                let mut tabs: Vec<DockTab> = Vec::new();
                if let Some(saved_tabs) = saved.get("tabs").and_then(Json::as_array) {
                    for tab in saved_tabs {
                        let Some(kind) = tab
                            .get("kind")
                            .and_then(Json::as_str)
                            .and_then(TabKind::from_id)
                        else {
                            continue;
                        };
                        // The open arm refuses a padded/blank
                        // ref; a persisted one keys a junk twin
                        // of the canonical tab (or, for chat, a
                        // second chat beside the one load_thread
                        // adds), and content actions would fetch
                        // the padded/blank ref. A chat tab names
                        // its own thread or it is that twin.
                        let ref_id = json_str(tab, "ref_id");
                        if !crate::is_canonical_id(&ref_id)
                            || (kind == TabKind::Chat && ref_id != *thread_id)
                        {
                            continue;
                        }
                        let tab = DockTab::new(
                            kind,
                            json_str(tab, "title").trim().to_string(),
                            thread_id.clone(),
                            ref_id,
                        );
                        if !tabs.iter().any(|kept| kept.key == tab.key) {
                            tabs.push(tab);
                        }
                    }
                }
                self.shell.dock.per_thread_order.push(thread_id.clone());
                self.shell.dock.per_thread.insert(
                    thread_id.clone(),
                    DockThreadState {
                        open: saved.get("open").and_then(Json::as_bool).unwrap_or(false),
                        panels,
                        active_panel: saved
                            .get("active_panel")
                            .and_then(Json::as_str)
                            .and_then(ShellPanel::from_id)
                            .unwrap_or(ShellPanel::Agents),
                        active_tab: {
                            let active = json_str(saved, "active_tab");
                            if tabs.iter().any(|tab| tab.key == active) {
                                active
                            } else {
                                tabs.last().map(|tab| tab.key.clone()).unwrap_or_default()
                            }
                        },
                        tabs,
                    },
                );
            }
        }
    }

    /// Answers shell-surface actions. `None` = not a shell
    /// source (the parent falls through to other modules).
    #[allow(
        clippy::too_many_lines,
        reason = "single surface builder, splitting scatters it"
    )]
    pub fn shell_answer(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Option<Result<Answer, DataError>> {
        let mut frames: Vec<String> = Vec::new();
        match source {
            "bellToggle" => self.shell_bell_toggle(),
            "bellDismissAll" => self.shell_dismiss_all_attention(),
            "bellMenu" => self.shell.menu = Some(OpenMenu::Bell),
            "markUnread" => self.shell_mark_unread(&arg_str(args, 0)),
            "nextAttention" => frames.extend(self.shell_next_attention()),
            "menuOpen" => {
                frames.extend(self.shell_menu_open(&arg_str(args, 0), &arg_str(args, 1)));
            }
            "menuPick" => frames.extend(self.shell_menu_pick(store, &arg_str(args, 0))),
            "menuClose" => self.shell.menu = None,
            "renameEdit" => {
                // A missing/non-string text arg names no edit:
                // reading it as "" would wipe the rename draft.
                if let (Some(rename), Some(text)) = (&mut self.shell.rename, arg_str_opt(args, 0)) {
                    rename.text = text;
                }
            }
            "renameCommit" => frames.extend(self.shell_rename_commit()),
            "renameCancel" => self.shell.rename = None,
            "confirmAccept" => frames.extend(self.shell_confirm_accept()),
            "confirmCancel" => self.shell.confirm = None,
            "handoffPick" => {
                if let Some(handoff) = &self.shell.handoff {
                    let thread_id = handoff.thread_id.clone();
                    frames.extend(self.shell_start_handoff(store, &thread_id, &arg_str(args, 0)));
                }
            }
            "handoffClose" => self.shell.handoff = None,
            // A bogus toast id acts on nothing; a fractional
            // cast would truncate onto a real toast.
            "toastDismiss" => {
                if let Some(id) = arg_index(args, 0).and_then(|i| u64::try_from(i).ok()) {
                    self.shell.toasts.retain(|toast| toast.id != id);
                }
            }
            "toastAction" => {
                if let Some(id) = arg_index(args, 0).and_then(|i| u64::try_from(i).ok()) {
                    frames.extend(self.shell_toast_action(store, id));
                }
            }
            "toastOpen" => {
                let id = arg_index(args, 0).and_then(|i| u64::try_from(i).ok());
                if let Some(thread_id) = id.and_then(|id| {
                    self.shell
                        .toasts
                        .iter()
                        .find(|toast| toast.id == id)
                        .and_then(|toast| toast.thread_id.clone())
                        .map(|thread_id| (id, thread_id))
                }) {
                    let (id, thread_id) = thread_id;
                    self.shell.toasts.retain(|toast| toast.id != id);
                    frames.extend(self.shell_select_thread(&thread_id));
                }
            }
            "archiveUndo" => frames.extend(self.shell_unarchive_thread(&arg_str(args, 0))),
            "unarchiveThread" => frames.extend(self.shell_unarchive_thread(&arg_str(args, 0))),
            "archivedOpen" => {
                // A missing/non-string project is not the
                // explicit "" all-projects form: reading it
                // as "" would open the dialog and refetch
                // unscoped, wiping query and cursor.
                if let Some(project) = arg_str_opt(args, 0)
                    .filter(|project| project.is_empty() || crate::is_canonical_id(project))
                {
                    frames.extend(self.shell_archived_open(if project.is_empty() {
                        None
                    } else {
                        Some(project)
                    }));
                }
            }
            "archivedClose" => self.shell.archived.open = false,
            "archivedSearch" => {
                // As renameEdit: a bogus query keeps the live
                // one, its cursor, and fetches nothing.
                if let Some(query) = arg_str_opt(args, 0) {
                    self.shell.archived.query = query;
                    self.shell.archived.cursor = None;
                    frames.extend(self.shell_archived_fetch());
                }
            }
            // A bogus switch arg acts on nothing: reading it
            // as off would reset the chosen filter and refetch.
            "archivedScope" => {
                if let Some(scope_all) = crate::settings_ui::arg_bool_opt(args, 0) {
                    self.shell.archived.scope_all = scope_all;
                    self.shell.archived.cursor = None;
                    frames.extend(self.shell_archived_fetch());
                }
            }
            "archivedDate" => {
                let range = arg_str(args, 0);
                if matches!(range.as_str(), "all" | "7" | "30" | "90") {
                    self.shell.archived.date_range = range;
                    self.shell.archived.cursor = None;
                    frames.extend(self.shell_archived_fetch());
                }
            }
            "archivedChanged" => {
                if let Some(has_changes) = crate::settings_ui::arg_bool_opt(args, 0) {
                    self.shell.archived.has_changes = has_changes;
                    self.shell.archived.cursor = None;
                    frames.extend(self.shell_archived_fetch());
                }
            }
            "archivedSelect" => {
                let id = arg_str(args, 0);
                if let Some(at) = self.shell.archived.rows.iter().position(|row| row.id == id) {
                    self.shell.archived.selected = at;
                }
            }
            "archivedOpenThread" => {
                frames.extend(self.shell_archived_open_thread(&arg_str(args, 0)));
            }
            "archivedMore" => {
                if self.shell.archived.has_more {
                    frames.extend(self.shell_archived_fetch());
                }
            }
            "paletteOpen" => frames.extend(self.shell_palette_open()),
            "paletteClose" => self.shell.palette.open = false,
            "paletteEdit" => {
                if let Some(query) = arg_str_opt(args, 0) {
                    frames.extend(self.shell_palette_edit(query));
                }
            }
            "paletteMove" => {
                let rows = self.shell_palette_rows();
                if !rows.is_empty()
                    && let Some(delta) = move_delta(args)
                {
                    let at = usize_i64(self.shell.palette.selected).saturating_add(delta);
                    self.shell.palette.selected =
                        usize::try_from(at.clamp(0, usize_i64(rows.len()) - 1)).unwrap_or(0);
                }
            }
            "palettePick" => frames.extend(self.shell_palette_pick(store, &arg_str(args, 0))),
            "coordinatorCreate" => {
                frames.extend(self.shell_create_coordinator(&arg_str(args, 0)));
            }
            "coordinatorPickProject" => {
                frames.extend(self.shell_coordinator_pick_project(&arg_str(args, 0)));
            }
            "coordinatorRefresh" => frames.extend(self.shell_coordinator_refresh()),
            "coordinatorSwitch" => {
                // The whole tuple must be text and the mode
                // a picker mode or the explicit "" default:
                // a bogus part read as ""/None would switch
                // harness with defaults nobody picked.
                let mode = match arg_str_opt(args, 3).as_deref() {
                    Some("supervised") => Some(Some(PermissionMode::Supervised)),
                    Some("accept-edits") => Some(Some(PermissionMode::AcceptEdits)),
                    Some("auto") => Some(Some(PermissionMode::Auto)),
                    Some("full-access") => Some(Some(PermissionMode::FullAccess)),
                    Some("") => Some(None),
                    _ => None,
                };
                if let (Some(kind), Some(model), Some(effort), Some(mode)) = (
                    arg_str_opt(args, 0).filter(|kind| crate::is_canonical_id(kind)),
                    arg_str_opt(args, 1)
                        .filter(|model| model.is_empty() || crate::is_canonical_id(model)),
                    arg_str_opt(args, 2)
                        .filter(|effort| effort.is_empty() || crate::is_canonical_id(effort)),
                    mode,
                ) {
                    frames.extend(self.shell_coordinator_switch(
                        &kind,
                        if model.is_empty() { None } else { Some(model) },
                        if effort.is_empty() {
                            None
                        } else {
                            Some(effort)
                        },
                        mode,
                    ));
                }
            }
            "coordinatorRedo" => {
                if let Some(project_id) = self
                    .selected_thread()
                    .and_then(|thread| thread.coordinator_project_id.clone())
                {
                    self.shell.confirm = Some(Confirm::RedoSetup { project_id });
                }
            }
            "coordinatorReset" => {
                if let Some(project_id) = self
                    .selected_thread()
                    .and_then(|thread| thread.coordinator_project_id.clone())
                {
                    self.shell.confirm = Some(Confirm::ResetCoordinator { project_id });
                }
            }
            "sessionsOpenCurrent" => {
                frames.extend(self.shell_sessions_open(self.composer_project()));
            }
            "sessionsOpen" => {
                // As archivedOpen: a bogus project arg opens
                // no all-projects dialog and clears no filter.
                if let Some(project) = arg_str_opt(args, 0)
                    .filter(|project| project.is_empty() || crate::is_canonical_id(project))
                {
                    frames.extend(self.shell_sessions_open(if project.is_empty() {
                        None
                    } else {
                        Some(project)
                    }));
                }
            }
            "sessionsClose" => {
                // Closing abandons a resume in flight; its
                // answer must not select over whatever the
                // user does next or reopen the dialog state.
                self.invalidate_surface("sessions.resume");
                self.shell.sessions.dialog.opening = false;
                self.shell.sessions.open = false;
            }
            "sessionsSearch" => {
                if let Some(query) = arg_str_opt(args, 0) {
                    self.shell.sessions.dialog.query = query;
                    frames.extend(self.shell_sessions_fetch());
                }
            }
            // An explicit "" clears the filter; a missing or
            // non-string arg names no filter and must not
            // clear the chosen one (or refetch unfiltered).
            "sessionsAgent" => {
                if let Some(kind) = arg_str_opt(args, 0)
                    .filter(|kind| kind.is_empty() || crate::is_canonical_id(kind))
                {
                    self.shell.sessions.agent = if kind.is_empty() { None } else { Some(kind) };
                    frames.extend(self.shell_sessions_fetch());
                }
            }
            "sessionsProject" => {
                if let Some(project) = arg_str_opt(args, 0)
                    .filter(|project| project.is_empty() || crate::is_canonical_id(project))
                {
                    self.shell.sessions.project = if project.is_empty() {
                        None
                    } else {
                        Some(project)
                    };
                    frames.extend(self.shell_sessions_fetch());
                }
            }
            "sessionsRefresh" => frames.extend(self.shell_sessions_fetch()),
            "sessionsEmptyAction" => match self.shell.sessions.dialog.empty_action() {
                Some(koko_core::sessions::CLEAR_SEARCH_LABEL) => {
                    self.shell.sessions.dialog.query.clear();
                    frames.extend(self.shell_sessions_fetch());
                }
                Some(koko_core::sessions::SHOW_ALL_PROJECTS_LABEL) => {
                    self.shell.sessions.project = None;
                    frames.extend(self.shell_sessions_fetch());
                }
                _ => {}
            },
            "sessionsMove" => {
                if let Some(delta) = move_delta(args) {
                    self.shell.sessions.dialog.move_selection(delta);
                }
            }
            "sessionsSelect" => {
                // A bogus index selects nothing, not row zero.
                if let Some(at) = arg_index(args, 0)
                    && at < self.shell.sessions.dialog.rows.len()
                {
                    self.shell.sessions.dialog.selected = at;
                }
            }
            "sessionsResume" => frames.extend(self.shell_sessions_resume()),
            "sessionsNext" => {
                if let Some(cursor) = self.shell.sessions.dialog.next_page()
                    && let Ok(offset) = cursor.parse::<usize>()
                {
                    self.shell.sessions.page_to(offset);
                }
            }
            "sessionsPrev" => {
                if let Some(cursor) = self.shell.sessions.dialog.previous_page() {
                    let offset = cursor
                        .as_deref()
                        .and_then(|text| text.parse::<usize>().ok())
                        .unwrap_or(0);
                    self.shell.sessions.page_to(offset);
                }
            }
            "dockToggle" => {
                self.shell.dock.open = !self.shell.dock.open;
                if self.shell.dock.open && !self.shell.dock.panels.is_empty() {
                    let panel = self.shell.dock.active_panel;
                    frames.extend(self.shell_dock_choose_panel(panel));
                }
                self.shell.persist_dirty = true;
            }
            "dockPanel" | "dockAdd" => {
                if let Some(panel) = ShellPanel::from_id(&arg_str(args, 0)) {
                    frames.extend(self.shell_dock_choose_panel(panel));
                    self.shell.persist_dirty = true;
                }
            }
            "dockTab" => {
                let key = arg_str(args, 0);
                if self.shell.dock.tabs.iter().any(|tab| tab.key == key) {
                    self.shell.dock.active_tab = key;
                }
            }
            "dockTabClose" => {
                let key = arg_str(args, 0);
                // A refused close (unknown key, non-closable
                // chat tab) removes nothing and must not
                // switch the active tab to the last one.
                let before = self.shell.dock.tabs.len();
                self.shell
                    .dock
                    .tabs
                    .retain(|tab| tab.key != key || !tab.closable());
                if self.shell.dock.tabs.len() != before && self.shell.dock.active_tab == key {
                    self.shell.dock.active_tab = self
                        .shell
                        .dock
                        .tabs
                        .last()
                        .map(|tab| tab.key.clone())
                        .unwrap_or_default();
                }
            }
            "dockResize" => {
                // NaN clamps to NaN: a NaN width renders and
                // persists as null instead of keeping the width.
                // A missing/non-number arg is no reading either:
                // reading it as 0, the minimum width.
                if let Some(Value::Number(width)) = args.first()
                    && width.is_finite()
                {
                    let width = *width;
                    self.shell.dock.width = width.clamp(DOCK_MIN_WIDTH, DOCK_MAX_WIDTH);
                    self.shell.persist_dirty = true;
                }
            }
            "dockContentAction" => {
                frames.extend(self.shell_dock_content_action(
                    store,
                    &arg_str(args, 0),
                    &arg_str(args, 1),
                    &arg_str(args, 2),
                ));
            }
            "dockPanelClose" => {
                if let Some(panel) = ShellPanel::from_id(&arg_str(args, 0)) {
                    self.shell.dock.close_panel(panel);
                    self.shell.persist_dirty = true;
                }
            }
            "changesScope" => frames.extend(self.shell_changes_scope(&arg_str(args, 0))),
            "changesCommit" => frames.extend(self.shell_changes_commit()),
            "changesPrCreate" => frames.extend(self.shell_changes_pr()),
            "changesPickTurn" => frames.extend(self.shell_changes_pick_turn(&arg_str(args, 0))),
            "changesPickCommit" => {
                frames.extend(self.shell_changes_pick_commit(&arg_str(args, 0)));
            }
            "changesFile" => frames.extend(self.shell_changes_file(&arg_str(args, 0))),
            "dockOpenTab" => {
                // A missing/non-string title or ref (or an
                // empty ref) names no tab to open.
                if let (Some(kind), Some(title), Some(ref_id)) = (
                    TabKind::from_id(&arg_str(args, 0)),
                    arg_str_opt(args, 1),
                    arg_str_opt(args, 2).filter(|r| crate::is_canonical_id(r)),
                ) {
                    frames.extend(self.shell_dock_open_tab(kind, title, ref_id));
                }
            }
            "explorerSearch" => {
                if let Some(query) = arg_str_opt(args, 0) {
                    frames.extend(self.shell_explorer_search(query));
                }
            }
            "envToggle" => self.shell.dock.env_open = !self.shell.dock.env_open,
            "terminalCreate" => frames.extend(self.shell_terminal_create()),
            "terminalPick" => {
                let id = arg_str(args, 0);
                let key = format!("terminal:{id}");
                if self.shell.dock.tabs.iter().any(|tab| tab.key == key) {
                    self.shell.dock.active_tab = key;
                }
            }
            "terminalInput" => {
                let active = self.shell_terminal_active_id();
                if let (Some(terminal), Some(text)) = (
                    self.shell
                        .terminals
                        .iter_mut()
                        .find(|terminal| terminal.id == active),
                    arg_str_opt(args, 0),
                ) {
                    terminal.input = text;
                }
            }
            "terminalSend" => frames.extend(self.shell_terminal_send()),
            "terminalClose" => frames.extend(self.shell_terminal_close(&arg_str(args, 0))),
            "usageOpen" => frames.extend(self.shell_usage_open()),
            "usagePeriod" => {
                let period = arg_str(args, 0);
                if matches!(period.as_str(), "7d" | "30d" | "all") {
                    self.shell.usage.period = period;
                    frames.extend(self.shell_usage_fetch());
                }
            }
            "usageRefresh" => frames.extend(self.shell_usage_fetch()),
            "findOpen" => frames.extend(self.shell_find_open()),
            "findClose" => self.shell.find.open = false,
            "findEdit" => {
                if let Some(query) = arg_str_opt(args, 0) {
                    frames.extend(self.shell_find_edit(&query));
                }
            }
            "findNext" => frames.extend(self.shell_find_step(1)),
            "findPrev" => frames.extend(self.shell_find_step(-1)),
            "findLoadMore" => frames.extend(self.shell_find_load_more()),
            "findCase" => {
                self.shell.find.state.case_sensitive = !self.shell.find.state.case_sensitive;
                if !self.shell.find.state.query.is_empty() {
                    // Fresh search (see shell_find_open): the
                    // previous search's pages must not append.
                    let query = std::mem::take(&mut self.shell.find.state.query);
                    self.shell.find.state.begin_search(&query);
                    frames.extend(self.shell_find_search());
                }
            }
            "spacePick" => {
                // Explicit "" picks no space; a bogus arg
                // keeps the chosen one (and does not persist).
                if let Some(id) = arg_str_opt(args, 0)
                    && (id.is_empty() || crate::is_canonical_id(&id))
                {
                    self.shell.active_space = if id.is_empty() { None } else { Some(id) };
                    self.shell.persist_dirty = true;
                }
            }
            "spacePickIndex" => {
                // A bogus index picks nothing; a fractional
                // cast would truncate onto a real space.
                if let Some(index) = arg_index(args, 0)
                    && let Some(space) = self.shell.spaces.get(index)
                {
                    self.shell.active_space = Some(space.id.clone());
                    self.shell.persist_dirty = true;
                }
            }
            "newSpaceOpen" => {
                // Rail "+" opens the same name entry as the
                // project menu, with no project to move. It
                // abandons the previous entry's ask like
                // `shell_new_space_open` does.
                self.invalidate_surface("spaces.create");
                self.shell.new_space = Some(NewSpaceUi {
                    project_id: String::new(),
                    name: String::new(),
                    sending: false,
                    rename_space_id: None,
                });
            }
            "newSpaceEdit" => {
                if let (Some(entry), Some(name)) = (&mut self.shell.new_space, arg_str_opt(args, 0))
                {
                    entry.name = name;
                }
            }
            "newSpaceCommit" => frames.extend(self.shell_new_space_commit()),
            "newSpaceCancel" => {
                self.invalidate_surface("spaces.create");
                self.shell.new_space = None;
            }
            "machineRow" => frames.extend(self.shell_machine_row_press(store)),
            "machinePick" => {
                if let Some(id) = arg_str_opt(args, 0)
                    && (id.is_empty() || crate::is_canonical_id(&id))
                {
                    self.shell.machine_filter = if id.is_empty() { None } else { Some(id) };
                    self.shell.menu = None;
                    self.shell.persist_dirty = true;
                }
            }
            "forkMachine" => frames.extend(self.shell_fork_pick_machine(&arg_str(args, 0))),
            "forkAgent" => {
                // No picker row names an empty harness kind.
                if let (Some(fork), Some(kind)) = (
                    &mut self.shell.fork,
                    arg_str_opt(args, 0).filter(|k| crate::is_canonical_id(k)),
                ) {
                    fork.provider_kind = kind;
                }
            }
            "forkNote" => {
                if let (Some(fork), Some(note)) = (&mut self.shell.fork, arg_str_opt(args, 0)) {
                    fork.note = note;
                }
            }
            "forkPush" => {
                if let Some(fork) = &mut self.shell.fork
                    && let Some(value) = crate::settings_ui::arg_bool_opt(args, 0)
                {
                    fork.push_origin = value;
                }
            }
            "forkProvision" => {
                if let Some(fork) = &mut self.shell.fork
                    && let Some(value) = crate::settings_ui::arg_bool_opt(args, 0)
                {
                    fork.provision = value;
                }
            }
            "forkConfirm" => frames.extend(self.shell_fork_confirm()),
            "forkClose" => {
                self.invalidate_surface("fork.note");
                self.invalidate_surface("fork.confirm");
                self.shell.fork = None;
            }
            "worktreeForce" => {
                if let Some(worktree) = &mut self.shell.worktree
                    && let Some(value) = crate::settings_ui::arg_bool_opt(args, 0)
                {
                    worktree.force = value;
                }
            }
            "worktreeDeleteBranch" => {
                if let Some(worktree) = &mut self.shell.worktree
                    && let Some(value) = crate::settings_ui::arg_bool_opt(args, 0)
                {
                    worktree.delete_branch = value;
                }
            }
            "worktreeRefresh" => {
                if let Some(worktree) = &self.shell.worktree {
                    let thread_id = worktree.thread_id.clone();
                    frames.extend(self.shell_open_worktree(&thread_id));
                }
            }
            "worktreeRemove" => {
                if let Some(worktree) = &mut self.shell.worktree
                    && worktree_remove_enabled(
                        worktree.inspection.as_ref(),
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
                    )
                {
                    worktree.busy = true;
                    let params = json!({
                        "thread_id": worktree.thread_id,
                        "force": worktree.force,
                        "delete_branch": worktree.delete_branch,
                    });
                    let tag = format!(
                        "worktree.remove#{}",
                        self.next_surface_generation("worktree")
                    );
                    let sent = self
                        .link
                        .surface_call(&tag, "threads.worktree.remove", params)
                        .send;
                    if sent.is_empty() {
                        // Offline the remove drops unsent and
                        // no answer would ever clear `busy`:
                        // the dialog wedged until a reconnect
                        // cycle. Hold the guard only while
                        // its own call is in flight.
                        if let Some(worktree) = &mut self.shell.worktree {
                            worktree.busy = false;
                        }
                    }
                    frames.extend(sent);
                }
            }
            "worktreeClose" => self.shell.worktree = None,
            "childToggle" => {
                let parent = arg_str(args, 0);
                if crate::is_canonical_id(&parent) {
                    let open = self.children_expanded.get(&parent).copied().unwrap_or(true);
                    self.children_expanded.insert(parent, !open);
                    self.shell.persist_dirty = true;
                }
            }
            "childDismiss" => {
                let child = arg_str(args, 0);
                if crate::is_canonical_id(&child) {
                    self.dismissed_children.insert(child);
                    self.shell.persist_dirty = true;
                }
            }
            "railPick" => {
                let page = arg_str(args, 0);
                if is_rail_page(&page) {
                    self.shell.rail_page = page.clone();
                    if page == "usage" {
                        frames.extend(self.shell_usage_fetch());
                    }
                    self.shell.persist_dirty = true;
                }
            }
            "railPanel" => {
                let page = arg_str(args, 0);
                if is_rail_page(&page) {
                    self.shell.rail_page = page;
                    if let Some(panel) = ShellPanel::from_id(&arg_str(args, 1)) {
                        frames.extend(self.shell_dock_choose_panel(panel));
                    }
                    self.shell.persist_dirty = true;
                }
            }
            "zoomIn" => self.shell_zoom_step(1),
            "zoomOut" => self.shell_zoom_step(-1),
            "zoomActual" => self.shell_set_zoom(1.0),
            "windowFocus" => {
                if let Some(focused) = crate::settings_ui::arg_bool_opt(args, 0) {
                    self.shell.window_focused = focused;
                }
            }
            "selectThreadShell" => {
                // An empty/missing id names no thread; selecting
                // "" would wipe the open transcript and draft.
                if let Some(id) = arg_str_opt(args, 0).filter(|id| crate::is_canonical_id(id)) {
                    frames.extend(self.shell_select_thread(&id));
                }
            }
            _ => return None,
        }
        self.send_frames(store, &frames);
        // persist_dirty flushes on the tick: socket mutations must
        // answer synchronously, so the storage write cannot ride
        // this reply.
        Some(ok())
    }
}
