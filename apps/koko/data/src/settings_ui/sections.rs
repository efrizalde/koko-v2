//! Row-builder helpers plus rail/state/general section descriptors.
//! Split from `settings_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{
    BACK_LABEL, Json, OLDER_CHOICES, PermissionMode, READ_RETRY_LABEL, READING_LINE,
    SEARCH_PLACEHOLDER, SETTINGS_TABS, SettingsCtx, SettingsOption, SettingsRow, SettingsSection,
    SettingsStateView, SettingsStore, SettingsTab, SettingsTabRow, SettingsUi, StorageStats,
    SwitchState, format_bytes, json_bool, json_str, json_u64, no_match_text, notes_home_wire,
    older_after_label, older_after_wire, permission_mode_name, preview_folders, search_settings,
    tab_icon,
};

/// Bytes for one storage category (from categories or extras).
#[must_use]
pub fn storage_category(stats: &StorageStats, id: &str) -> u64 {
    if let Some(bytes) = stats
        .categories
        .iter()
        .find(|entry| entry.get("id").and_then(Json::as_str) == Some(id))
        .and_then(|entry| entry.get("bytes"))
        .and_then(Json::as_u64)
    {
        return bytes;
    }
    let key = format!("{id}_bytes");
    stats.extra.get(&key).and_then(Json::as_u64).unwrap_or(0)
}

/// Worktree usage line from a `cleanup.worktree.usage` result.
#[must_use]
pub fn worktree_usage_line(result: &Json) -> String {
    if json_bool(result, "measuring") {
        return "Measuring\u{2026}".to_string();
    }
    match result.get("bytes").and_then(Json::as_u64) {
        Some(bytes) => {
            let build = json_u64(result, "build_bytes");
            if build > 0 {
                format!(
                    "{} \u{b7} {} build output",
                    format_bytes(bytes),
                    format_bytes(build)
                )
            } else {
                format_bytes(bytes)
            }
        }
        None => "Size unknown".to_string(),
    }
}

/// Worktree clean result line from a `cleanup.worktree.clean` result.
#[must_use]
pub fn worktree_clean_line(result: &Json) -> String {
    let freed = json_u64(result, "freed_bytes");
    let mut lines = Vec::new();
    if freed > 0 {
        lines.push(format!("Freed {}.", format_bytes(freed)));
    } else if json_bool(result, "removed") {
        lines.push(
            "Removed, but the disk gained no space: other links still hold the files.".to_string(),
        );
    } else {
        lines.push("Nothing to remove.".to_string());
    }
    if let Some(kept) = result.get("kept").and_then(Json::as_array) {
        for entry in kept {
            lines.push(format!(
                "Kept {}: {}.",
                json_str(entry, "path"),
                json_str(entry, "reason")
            ));
        }
    }
    lines.join("\n")
}

/// `{onThisComputer}` copy substitution.
#[must_use]
pub fn on_this_computer(ctx: &SettingsCtx) -> String {
    if ctx.local_daemon {
        "on this computer".to_string()
    } else if ctx.machine_name.is_empty() {
        "on the connected computer".to_string()
    } else {
        format!("on {}", ctx.machine_name)
    }
}

pub(super) fn provider_label(ctx: &SettingsCtx, kind: &str) -> String {
    ctx.providers
        .iter()
        .find(|provider| provider.kind == kind)
        .map_or_else(
            || kind.to_string(),
            |provider| provider.display_name.clone(),
        )
}

pub(super) fn permission_options() -> Vec<SettingsOption> {
    [
        PermissionMode::Supervised,
        PermissionMode::AcceptEdits,
        PermissionMode::Auto,
        PermissionMode::FullAccess,
    ]
    .iter()
    .map(|mode| SettingsOption {
        value: mode.as_str().to_string(),
        label: permission_mode_name(*mode).to_string(),
        detail: settings_permission_hint(*mode).to_string(),
        disabled: false,
    })
    .collect()
}

/// Settings-tab permission hints (verbatim; the core onboarding
/// hints differ slightly and stay with onboarding).
#[must_use]
pub fn settings_permission_hint(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::Supervised => "Asks before every edit, command, and network call.",
        PermissionMode::AcceptEdits => {
            "Edits files freely. Asks before commands and network calls."
        }
        PermissionMode::Auto => "The agent decides and only asks when unsure.",
        PermissionMode::FullAccess => "Never asks. Use in a sandbox or a worktree.",
        PermissionMode::Unknown => "",
    }
}

pub(super) fn switch_row(
    id: &str,
    test_id: &str,
    title: &str,
    description: &str,
    path: &str,
    state: SwitchState,
) -> SettingsRow {
    let mut row = SettingsRow::new(id, test_id, title, "switch")
        .desc(description)
        .at_path(path);
    row.flag = state.is_on();
    row
}

pub(super) fn select_row(
    id: &str,
    test_id: &str,
    title: &str,
    description: &str,
    path: &str,
    value: &str,
    options: Vec<SettingsOption>,
) -> SettingsRow {
    let mut row = SettingsRow::new(id, test_id, title, "select")
        .desc(description)
        .at_path(path);
    row.value = value.to_string();
    row.options = options;
    row
}

pub(super) fn note_row(id: &str, title: &str, description: &str) -> SettingsRow {
    SettingsRow::new(id, "", title, "note").desc(description)
}

pub(super) fn button_row(
    id: &str,
    test_id: &str,
    title: &str,
    description: &str,
    label: &str,
    action: &str,
    arg: &str,
) -> SettingsRow {
    let mut row = SettingsRow::new(id, test_id, title, "button")
        .desc(description)
        .fires(action, arg);
    row.value = label.to_string();
    row
}

impl SettingsUi {
    /// The rail tab rows (search-filtered).
    #[must_use]
    pub fn tabs(&self) -> Vec<SettingsTabRow> {
        let visible = search_settings(&self.search);
        let mut last_group = "";
        SETTINGS_TABS
            .iter()
            .filter(|info| visible.contains(&info.tab))
            .map(|info| {
                // The group heading rides only the group's first tab.
                let group = info.group.label();
                let heading = if group == last_group { "" } else { group };
                last_group = group;
                SettingsTabRow {
                    id: info.id.to_string(),
                    title: info.title.to_string(),
                    subtitle: info.subtitle.unwrap_or_default().to_string(),
                    group: heading.to_string(),
                    selected: info.tab == self.tab,
                    header_action: info.tab.header_action().unwrap_or_default().to_string(),
                    icon: tab_icon(info.id).to_string(),
                }
            })
            .collect()
    }

    /// The page state view.
    #[must_use]
    pub fn state_view(&self, ctx: &SettingsCtx) -> SettingsStateView {
        let info = self.tab.info();
        let loading = self.store.is_none() && self.read_problem.is_empty();
        let subtitle = info
            .subtitle
            .unwrap_or_default()
            .replace("{onThisComputer}", &on_this_computer(ctx));
        let elevated_blocked = matches!(self.pairing.role.as_str(), "operator" | "admin")
            && !self.pairing.allow_elevated;
        SettingsStateView {
            open: self.open,
            tab_id: self.tab.info().id.to_string(),
            title: info.title.to_string(),
            subtitle,
            header_action: self.tab.header_action().unwrap_or_default().to_string(),
            back_label: BACK_LABEL.to_string(),
            search: self.search.clone(),
            search_placeholder: SEARCH_PLACEHOLDER.to_string(),
            no_match: if search_settings(&self.search).is_empty() {
                no_match_text(&self.search)
            } else {
                String::new()
            },
            clear_search_label: koko_core::settings_model::CLEAR_SEARCH_LABEL.to_string(),
            loading,
            problem: if self.store.is_none() {
                self.read_problem.clone()
            } else {
                String::new()
            },
            retry_label: READ_RETRY_LABEL.to_string(),
            write_in_flight: self
                .store
                .as_ref()
                .is_some_and(SettingsStore::write_in_flight),
            anchor: self.anchor.clone(),
            env_name: ctx.machine_name.clone(),
            env_connected: ctx.connected,
            appearance_problem: ctx.privacy.display(&self.appearance_problem),
            add_account_open: self.add_account.open,
            pairing_open: self.pairing.open,
            pairing_code: ctx.privacy.display_secret(&self.pairing.code),
            pairing_expiry_hint: self.pairing_expiry_hint(),
            pairing_address: self.pairing.address.clone(),
            pairing_role: self.pairing.role.clone(),
            pairing_elevated: self.pairing.allow_elevated,
            pairing_create_disabled: elevated_blocked || self.pairing.creating,
            pairing_problem: ctx.privacy.display(&self.pairing.problem),
            remove_account_open: !self.remove_account.is_empty()
                || !self.sign_out_account.is_empty(),
            acp_install_confirm: self.acp_install_confirm.clone(),
            acp_remove_confirm: self.acp_remove_confirm.clone(),
            add_account_kind: self.add_account.kind.clone(),
            add_account_providers: ctx
                .providers
                .iter()
                .map(|provider| provider.kind.clone())
                .collect(),
            add_account_name: self.add_account.name.clone(),
            add_account_folder: self.add_account.folder.clone(),
            add_account_advanced: self.add_account.advanced,
            add_account_mode: self.add_account.mode.clone(),
            add_account_phase: self.add_account.phase.clone(),
            // A page whose return is owed to a loopback port
            // on another machine is never linked: it would
            // strand there (see `account_login`).
            add_account_url: if self.add_account_login_note(ctx).is_empty() {
                self.add_account.url.clone()
            } else {
                String::new()
            },
            add_account_login_note: self.add_account_login_note(ctx),
            add_account_user_code: ctx.privacy.display_secret(&self.add_account.user_code),
            add_account_paste_code: self.add_account.paste_code.clone(),
            add_account_problem: ctx.privacy.display(&self.add_account.problem),
            add_account_make_default: self.add_account.make_default,
            remove_account_sign_out: !self.sign_out_account.is_empty(),
        }
    }

    /// Remote sign-in note for the add-account dialog: set
    /// while a login on another machine waits for its loopback
    /// return, which this client cannot catch yet.
    #[must_use]
    pub fn add_account_login_note(&self, ctx: &SettingsCtx) -> String {
        let add = &self.add_account;
        let waiting = matches!(add.phase.as_str(), "starting" | "waiting" | "verifying");
        if ctx.local_daemon
            || !waiting
            || add.handoff_port == 0
            || !crate::account_login::account_login_handoff_kind(&add.kind)
        {
            return String::new();
        }
        let note =
            crate::account_login::account_login_remote_note(add.handoff_port, &ctx.machine_name);
        if ctx.accounts_login_handoff {
            // Both daemons could catch the return, but this
            // client has no local-daemon link to ask with yet.
            format!("{note} Authorizing from this computer isn't available in this client yet.")
        } else {
            note
        }
    }

    /// Pairing expiry hint line.
    #[must_use]
    pub fn pairing_expiry_hint(&self) -> String {
        if self.pairing.code.is_empty() {
            return String::new();
        }
        if self.pairing.expires_at.is_empty() {
            "Use once before it expires".to_string()
        } else {
            format!("Use once before {}", self.pairing.expires_at)
        }
    }

    /// Sections for the open tab.
    #[must_use]
    pub fn sections(&self, ctx: &SettingsCtx) -> Vec<SettingsSection> {
        if self.store.is_none() {
            return self.loading_sections();
        }
        let mut sections = match self.tab {
            SettingsTab::General => self.general_sections(ctx),
            SettingsTab::Appearance => self.appearance_sections(ctx),
            SettingsTab::Notifications => self.notifications_sections(),
            SettingsTab::Agents => self.agents_sections(ctx),
            SettingsTab::Accounts => self.accounts_sections(ctx),
            SettingsTab::Integrations => self.integrations_sections(ctx),
            SettingsTab::Skills => self.skills_sections(),
            SettingsTab::Plugins => self.plugins_sections(),
            SettingsTab::Projects => self.projects_sections(ctx),
            SettingsTab::Computer => self.computer_sections(ctx),
            SettingsTab::Machines => self.machines_sections(ctx),
            SettingsTab::Devices => self.devices_sections(ctx),
            SettingsTab::Background => self.background_sections(),
            SettingsTab::Storage => self.storage_sections(ctx),
            SettingsTab::About => self.about_sections(ctx),
        };
        for section in &mut sections {
            for row in &mut section.rows {
                // Select-like rows display the chosen option's label.
                row.value_label = row
                    .options
                    .iter()
                    .find(|option| option.value == row.value)
                    .map_or_else(|| row.value.clone(), |option| option.label.clone());
                self.apply_mixed(row);
                // The shared mark only shows with a multi-machine
                // view (a field reported by more than one machine).
                let multi_machine = self
                    .network_fields
                    .iter()
                    .any(|field| field.values.len() > 1);
                if !row.mixed && !multi_machine {
                    row.shared_path.clear();
                }
                if let Some(status) = self.row_status.get(&row.path)
                    && row.status.is_empty()
                    && !row.path.is_empty()
                {
                    row.status = status.clone();
                }
            }
        }
        sections
    }

    pub(super) fn loading_sections(&self) -> Vec<SettingsSection> {
        if self.read_problem.is_empty() {
            vec![SettingsSection::new(
                "loading",
                "",
                vec![note_row("loading", READING_LINE, "")],
            )]
        } else {
            let mut retry = button_row(
                "settings-retry",
                "settings-retry",
                &self.read_problem,
                "",
                READ_RETRY_LABEL,
                "settingsRetry",
                "",
            );
            retry.test_id = "settings-problem".to_string();
            vec![SettingsSection::new("problem", "", vec![retry])]
        }
    }

    pub(super) fn general_sections(&self, ctx: &SettingsCtx) -> Vec<SettingsSection> {
        let doc = self.doc();
        let mut agent_options: Vec<SettingsOption> = ctx
            .providers
            .iter()
            .map(|provider| SettingsOption {
                value: provider.kind.clone(),
                label: provider.display_name.clone(),
                detail: String::new(),
                disabled: !provider.available,
            })
            .collect();
        if !agent_options
            .iter()
            .any(|option| option.value == doc.default_provider)
        {
            agent_options.push(SettingsOption::new(
                &doc.default_provider,
                &provider_label(ctx, &doc.default_provider),
            ));
        }
        let mut default_agent = select_row(
            "default-agent",
            "settings-default-agent",
            "Default agent",
            "Used when you start a thread from a project.",
            "default_provider",
            &doc.default_provider,
            agent_options,
        );
        if ctx.providers.is_empty() {
            default_agent.status = "Looking for agents\u{2026}".to_string();
        }
        let mode = doc.default_permission_mode;
        let mut permissions = select_row(
            "permissions",
            "settings-permissions",
            "Default permissions",
            settings_permission_hint(mode),
            "default_permission_mode",
            mode.as_str(),
            permission_options(),
        );
        if mode == PermissionMode::FullAccess {
            permissions.status = "Never asks. Use in a sandbox or a worktree.".to_string();
        }
        let older_options = OLDER_CHOICES
            .iter()
            .map(|choice| {
                SettingsOption::new(older_after_wire(*choice), older_after_label(*choice))
            })
            .collect();
        let mut files_rows = Vec::new();
        let editor_description = if ctx.editors.is_empty() {
            "No code editor was found in Applications. Install one to open files from their tabs."
                .to_string()
        } else {
            "The editor File actions \u{203a} Open in and \u{2318}\u{21e7}O use. Picking another editor there makes it the default.".to_string()
        };
        let mut editor = SettingsRow::new(
            "file-editor",
            "settings-file-editor",
            "Open files in",
            "select",
        )
        .desc(&editor_description)
        .fires("settingsLocal", "fileEditor");
        editor.value = self.prefs.file_editor.clone().unwrap_or_default();
        editor.options = ctx
            .editors
            .iter()
            .map(|name| SettingsOption::new(name, name))
            .collect();
        editor.disabled = ctx.editors.is_empty();
        files_rows.push(editor);
        let mut wrap = SettingsRow::new("file-wrap", "settings-file-wrap", "Wrap lines", "switch")
            .desc("Long lines in file tabs wrap at the tab\u{2019}s width. Off, they scroll sideways.")
            .fires("settingsLocal", "fileWrap");
        wrap.flag = self.prefs.file_wrap;
        files_rows.push(wrap);

        let mut preview_rows = Vec::new();
        let folders = preview_folders(&doc);
        if folders.is_empty() {
            preview_rows.push(note_row(
                "preview-empty",
                "Allowed folders",
                "None yet. Koko asks the first time a page outside your projects opens in Preview.",
            ));
        } else {
            for (index, folder) in folders.iter().enumerate() {
                let mut row = SettingsRow::new(
                    &format!("preview-folder-{index}"),
                    &format!("preview-folder-{index}"),
                    folder,
                    "folder",
                )
                .fires("settingsPreviewRemove", &index.to_string());
                row.value = "Remove".to_string();
                row.mono = true;
                preview_rows.push(row);
            }
        }

        let mut notes = SettingsRow::new("global-notes", "settings-global-notes", "Global notes", "select")
            .desc(&format!(
                "Notes that belong to no project. Shared keeps one set {} for every environment window. Switching never moves or deletes a note.",
                on_this_computer(ctx)
            ))
            .fires("settingsLocal", "globalNotes");
        notes.value = notes_home_wire(self.prefs.global_notes_home).to_string();
        notes.options = vec![
            SettingsOption::new("shared", "Shared across environments"),
            SettingsOption::new("separate", "Separate per environment"),
        ];

        let mut ask_close = SettingsRow::new(
            "close-confirmation",
            "settings-close-confirmation",
            "Ask before closing while threads work",
            "switch",
        )
        .desc("Agents keep going after the window closes. The prompt lists them and offers to stop them.")
        .fires("settingsLocal", "askBeforeClose");
        ask_close.flag = self.prefs.ask_before_close;

        vec![
            SettingsSection::new(
                "new-threads",
                "New threads",
                vec![
                    default_agent,
                    permissions,
                    switch_row(
                        "worktrees",
                        "settings-worktrees",
                        "Use a worktree for new threads",
                        "Each thread gets its own branch and folder. Projects can override this.",
                        "worktrees_default",
                        if doc.worktrees_default {
                            SwitchState::On
                        } else {
                            SwitchState::Off
                        },
                    ),
                ],
            ),
            SettingsSection::new(
                "worktrees",
                "Worktrees",
                vec![switch_row(
                    "cleanup",
                    "settings-cleanup",
                    "Remove eligible archived worktrees",
                    "Automatically remove clean, merged worktrees after archiving. Keeps branches and conversation history; continuing restores the folder.",
                    "automatic_worktree_cleanup",
                    if doc.automatic_worktree_cleanup {
                        SwitchState::On
                    } else {
                        SwitchState::Off
                    },
                )],
            ),
            SettingsSection::new(
                "threads",
                "Threads",
                vec![
                    switch_row(
                        "titles",
                        "settings-titles",
                        "Generate thread titles",
                        "Names the thread from its first message using the agent.",
                        "generate_titles",
                        if doc.generate_titles {
                            SwitchState::On
                        } else {
                            SwitchState::Off
                        },
                    ),
                    select_row(
                        "older-after",
                        "settings-older-after",
                        "Move inactive threads to Older",
                        "Threads without a new turn move to the Older group at the bottom of their project. Nothing is archived.",
                        "older_after",
                        older_after_wire(doc.older_after),
                        older_options,
                    ),
                    switch_row(
                        "tell-agents",
                        "settings-tell-agents",
                        "Tell agents about Koko",
                        "Adds a short guide to new agent sessions: how to show images, link notes and tasks, and reach other threads.",
                        "tell_agents_about_koko",
                        if doc.tell_agents_about_koko {
                            SwitchState::On
                        } else {
                            SwitchState::Off
                        },
                    ),
                    ask_close,
                ],
            ),
            SettingsSection::new("files", "Files", files_rows),
            SettingsSection::new("notes", "Notes", vec![notes]),
            SettingsSection::new("preview", "Preview", preview_rows),
        ]
    }
}
