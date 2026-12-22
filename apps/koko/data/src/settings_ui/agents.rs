//! Agents/coordinator section descriptors.
//! Split from `settings_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{
    ASK_DEADLINE_CHOICES, CoordinatorAutonomy, CoordinatorRole, CoordinatorWorkspace, Json,
    ROTATION_BUDGET_CHOICES, RoleDefault, Settings, SettingsCtx, SettingsOption, SettingsRow,
    SettingsSection, SettingsUi, SwitchState, json, json_bool, note_row, orchestration_view,
    provider_label, select_row, switch_row,
};

impl SettingsUi {
    pub(super) fn agents_sections(&self, ctx: &SettingsCtx) -> Vec<SettingsSection> {
        let doc = self.doc();
        let mut sections = Vec::new();
        let mut updates = vec![
            switch_row(
                "harness-updates",
                "settings-harness-updates",
                "Update harnesses automatically",
                "Check daily on this machine. Install when the agent\u{2019}s turns and background work are finished.",
                "auto_update_harnesses",
                if doc.auto_update_harnesses {
                    SwitchState::On
                } else {
                    SwitchState::Off
                },
            ),
            switch_row(
                "harness-versions",
                "settings-harness-versions",
                "Show when a harness has a new version",
                "Ask each harness\u{2019}s release feed once a day. Nothing about you is sent.",
                "check_harness_versions",
                if doc.check_harness_versions {
                    SwitchState::On
                } else {
                    SwitchState::Off
                },
            ),
            note_row(
                "harness-note",
                "",
                "Uses each CLI\u{2019}s updater or its existing Homebrew package. Custom binaries and version-managed installations stay under your control.",
            ),
        ];
        if !ctx.local_daemon {
            updates.push(switch_row(
                "daemon-auto-update",
                "settings-daemon-auto-update",
                "Update the daemon automatically",
                "Check the release feed daily on this machine. Install and restart when nothing is running.",
                "auto_update_daemon",
                if doc.auto_update_daemon {
                    SwitchState::On
                } else {
                    SwitchState::Off
                },
            ));
        }
        let mut daemon_row = SettingsRow::new("kokod", "", "kokod", "note");
        if ctx.local_daemon {
            daemon_row.description = "Bundled with the app and updated with it.".to_string();
            daemon_row.value = ctx.daemon_version.clone();
            daemon_row.mono = true;
        } else {
            daemon_row.description = match &self.daemon_update {
                Some(status) => format!("{} \u{b7} {}", ctx.machine_name, status.current),
                None => ctx.machine_name.clone(),
            };
            daemon_row.control = "button".to_string();
            daemon_row.test_id = "settings-daemon-check".to_string();
            daemon_row.value = self.daemon_update_label();
            daemon_row = daemon_row.fires("daemonUpdateCheck", "");
            daemon_row.disabled = self.daemon_update_busy;
        }
        updates.push(daemon_row);
        sections.push(SettingsSection::new("updates", "Updates", updates));

        sections.push(self.omp_profiles_section(&doc, ctx));
        sections.push(self.delegation_section(&doc));
        sections.push(self.compaction_section(&doc, ctx));
        sections.push(self.questions_section(&doc));
        sections.push(self.coordinator_defaults_section(&doc, ctx));
        if !self.coordinator_mcp.is_empty() {
            sections.push(self.coordinator_tools_section(&doc, ctx));
        }
        sections.push(self.installed_agents_section(&doc, ctx));
        sections.push(self.acp_section(&doc));
        if let Some(section) = self.cursor_section(ctx) {
            sections.push(section);
        }
        if let Some(section) = self.antigravity_section(&doc, ctx) {
            sections.push(section);
        }
        sections
    }

    pub(super) fn daemon_update_label(&self) -> String {
        if self.daemon_update_busy {
            return "Checking\u{2026}".to_string();
        }
        match &self.daemon_update {
            Some(status) => match &status.available {
                Some(version) => format!("Update to {version}"),
                None => "Check for updates".to_string(),
            },
            None => "Check for updates".to_string(),
        }
    }

    pub(super) fn omp_profiles_section(
        &self,
        doc: &Settings,
        ctx: &SettingsCtx,
    ) -> SettingsSection {
        let omp = doc.providers.get("omp");
        let profile = omp
            .and_then(|provider| provider.env.get("OMP_PROFILE"))
            .cloned()
            .unwrap_or_default();
        let pick = if profile.is_empty() {
            "environment"
        } else {
            "named"
        };
        let mut row = select_row(
            "omp-default-profile",
            "settings-omp-profile",
            "Default profile",
            "For new chats.",
            "providers.omp.env.OMP_PROFILE",
            pick,
            vec![
                SettingsOption::new("environment", "Use environment"),
                SettingsOption::new("omp-default", "OMP default"),
                SettingsOption::new("named", "Named profile"),
            ],
        );
        if pick == "named" {
            row.status = format!("Profile name: {profile}");
        }
        let mut rows = vec![row];
        let mut disclosure = SettingsRow::new(
            "omp-overrides",
            "omp-project-overrides-toggle",
            "Project overrides",
            "disclosure",
        )
        .fires("settingsLocal", "ompOverrides");
        disclosure.flag = self.omp_overrides_open;
        rows.push(disclosure);
        if self.omp_overrides_open {
            for (id, name, path) in &ctx.projects {
                let override_profile = omp
                    .and_then(|provider| provider.extra.get("project_profiles"))
                    .and_then(|profiles| profiles.get(path))
                    .and_then(Json::as_str)
                    .unwrap_or_default()
                    .to_string();
                let mut project_row = SettingsRow::new(
                    &format!("omp-project-{id}"),
                    "omp-project-overrides",
                    name,
                    "text",
                )
                .desc(path)
                .at_path(&format!("providers.omp.project_profiles.{path}"));
                project_row.value = override_profile;
                project_row.mono = true;
                rows.push(project_row);
            }
        }
        rows.push(note_row(
            "omp-note",
            "",
            "Existing chats keep their profile.",
        ));
        SettingsSection::new("omp-profiles", "OMP profiles", rows)
    }

    pub(super) fn delegation_section(&self, doc: &Settings) -> SettingsSection {
        let view = orchestration_view(doc);
        let number = |id: &str,
                      test_id: &str,
                      title: &str,
                      description: &str,
                      path: &str,
                      value: u32,
                      unit: &str,
                      min: f64,
                      max: f64| {
            let mut row = SettingsRow::new(id, test_id, title, "number")
                .desc(description)
                .at_path(path);
            row.number = f64::from(value);
            row.unit = unit.to_string();
            row.min = min;
            row.max = max;
            row.step = 1.0;
            row
        };
        let rotation_options = ROTATION_BUDGET_CHOICES
            .iter()
            .map(|(tokens, label)| SettingsOption::new(&tokens.to_string(), label))
            .collect();
        SettingsSection::new(
            "delegation",
            "Delegation",
            vec![
                number(
                    "max-agents",
                    "settings-max-agents",
                    "Active agents per thread",
                    "How many delegated agents one thread can have working at once. At the limit, the thread waits for one to finish before delegating again.",
                    "orchestration.max_active_children",
                    view.max_active_children,
                    "agents",
                    1.0,
                    16.0,
                ),
                number(
                    "max-lead-agents",
                    "settings-max-lead-agents",
                    "Active agents per Coordinator",
                    "The same limit for a project\u{2019}s Coordinator, which usually runs more agents at once than an ordinary thread.",
                    "orchestration.lead_max_children",
                    view.lead_max_children,
                    "agents",
                    1.0,
                    16.0,
                ),
                select_row(
                    "rotation-budget",
                    "settings-rotation-budget",
                    "Refresh Coordinator context at",
                    "Starts a fresh session with a handoff when the Coordinator\u{2019}s context passes this size.",
                    "orchestration.rotation_budget_tokens",
                    &view.rotation_budget.to_string(),
                    rotation_options,
                ),
                number(
                    "delegation-depth",
                    "settings-delegation-depth",
                    "Delegation depth",
                    "1 lets only top-level threads delegate. 2 also lets their agents delegate again.",
                    "orchestration.max_depth",
                    view.max_depth,
                    "levels",
                    1.0,
                    4.0,
                ),
            ],
        )
    }

    pub(super) fn compaction_section(&self, doc: &Settings, ctx: &SettingsCtx) -> SettingsSection {
        let compaction = doc
            .extra
            .get("compaction")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let idle = compaction
            .get("idle")
            .and_then(Json::as_str)
            .unwrap_or("when_you_return");
        let mut rows = vec![select_row(
            "idle-compaction",
            "settings-idle-compaction",
            "Compact idle threads",
            "",
            "compaction.idle",
            idle,
            vec![
                SettingsOption {
                    value: "when_you_return".to_string(),
                    label: "When you return".to_string(),
                    detail: "When you come back to a long thread after its cache expired, the agent offers to compact it first.".to_string(),
                    disabled: false,
                },
                SettingsOption {
                    value: "before_cache_expires".to_string(),
                    label: "Before the cache expires".to_string(),
                    detail: "Threads over 200K tokens are compacted about 2 minutes before their prompt cache expires, while the history is still cached.".to_string(),
                    disabled: false,
                },
                SettingsOption {
                    value: "never".to_string(),
                    label: "Never".to_string(),
                    detail: "Threads keep their full history. Claude won\u{2019}t ask again on this account, even if you change this later.".to_string(),
                    disabled: false,
                },
            ],
        )];
        let tokens = compaction
            .get("auto_compact_tokens")
            .cloned()
            .unwrap_or_else(|| json!({}));
        for provider in &ctx.providers {
            let current = tokens.get(&provider.kind).and_then(Json::as_u64);
            let mut row = SettingsRow::new(
                &format!("auto-compact-{}", provider.kind),
                &format!("settings-auto-compact-{}", provider.kind),
                &format!("Auto-compact at \u{b7} {}", provider.display_name),
                "text",
            )
            .desc("Agents summarize a thread when its context passes this size. Default keeps each agent\u{2019}s own limit.")
            .at_path(&format!("compaction.auto_compact_tokens.{}", provider.kind));
            row.value = current.map_or_else(|| "Default".to_string(), |value| value.to_string());
            rows.push(row);
        }
        SettingsSection::new("compaction", "Compaction", rows)
    }

    pub(super) fn questions_section(&self, doc: &Settings) -> SettingsSection {
        let mut options: Vec<SettingsOption> = ASK_DEADLINE_CHOICES
            .iter()
            .map(|(seconds, label)| SettingsOption::new(&seconds.to_string(), label))
            .collect();
        options.insert(1, SettingsOption::new("600", "10 minutes"));
        let mut max_row = select_row(
            "ask-deadline-max",
            "settings-ask-deadline-max",
            "Longest wait an agent can set",
            "Shorter requests keep their own time.",
            "ask_deadlines.max_seconds",
            &doc.ask_deadlines.max_seconds.to_string(),
            options,
        );
        max_row.disabled = !doc.ask_deadlines.enabled;
        SettingsSection::new(
            "questions",
            "Questions",
            vec![
                switch_row(
                    "ask-deadlines",
                    "settings-ask-deadlines",
                    "Let agents answer for you after a deadline",
                    "An agent may set a default and a wait. Koko shows the countdown and picks the default when it ends. Off, questions wait for you.",
                    "ask_deadlines.enabled",
                    if doc.ask_deadlines.enabled {
                        SwitchState::On
                    } else {
                        SwitchState::Off
                    },
                ),
                max_row,
            ],
        )
    }

    pub(super) fn coordinator_defaults_section(
        &self,
        doc: &Settings,
        ctx: &SettingsCtx,
    ) -> SettingsSection {
        let view = orchestration_view(doc);
        let autonomy_options = [
            CoordinatorAutonomy::Act,
            CoordinatorAutonomy::ProposeLarge,
            CoordinatorAutonomy::ProposeAll,
        ]
        .iter()
        .map(|choice| SettingsOption {
            value: choice.wire().to_string(),
            label: choice.label().to_string(),
            detail: choice.hint().to_string(),
            disabled: false,
        })
        .collect();
        let workspace_options = [CoordinatorWorkspace::Shared, CoordinatorWorkspace::Worktree]
            .iter()
            .map(|choice| SettingsOption::new(choice.wire(), choice.label()))
            .collect();
        let mut rows = vec![
            select_row(
                "lead-autonomy",
                "settings-lead-autonomy",
                "Before starting work",
                view.autonomy.hint(),
                "orchestration.lead_autonomy",
                view.autonomy.wire(),
                autonomy_options,
            ),
            select_row(
                "lead-workspace",
                "settings-lead-workspace",
                "Agents work in",
                "Where the Coordinator\u{2019}s agents edit when it doesn\u{2019}t choose. An own worktree keeps parallel work apart.",
                "orchestration.lead_workspace",
                view.workspace.wire(),
                workspace_options,
            ),
            switch_row(
                "lead-push",
                "settings-lead-push",
                "Push and open pull requests without asking",
                "Merging a pull request always asks.",
                "orchestration.lead_push_without_asking",
                if view.push {
                    SwitchState::On
                } else {
                    SwitchState::Off
                },
            ),
            note_row(
                "role-defaults-note",
                "Models for each kind of work",
                "When the Coordinator delegates without choosing a model. Each project can override these in its Project tab.",
            ),
        ];
        for role in CoordinatorRole::ALL {
            let current = view
                .role_defaults
                .get(role.wire())
                .cloned()
                .unwrap_or(RoleDefault {
                    provider: None,
                    model: None,
                    effort: None,
                });
            let mut agent_options = vec![SettingsOption::new("", "Same as the Coordinator")];
            for provider in &ctx.providers {
                agent_options.push(SettingsOption {
                    value: provider.kind.clone(),
                    label: provider.display_name.clone(),
                    detail: String::new(),
                    disabled: !provider.available,
                });
            }
            rows.push(select_row(
                &format!("role-{}", role.wire()),
                &format!("settings-role-{}", role.wire()),
                role.label(),
                "",
                &format!("orchestration.role_defaults.{}.provider", role.wire()),
                current
                    .provider
                    .as_ref()
                    .map_or("", |provider| provider.kind.as_str()),
                agent_options,
            ));
            let mut model = SettingsRow::new(
                &format!("role-model-{}", role.wire()),
                &format!("settings-role-model-{}", role.wire()),
                &format!("{} model", role.label()),
                "text",
            )
            .at_path(&format!(
                "orchestration.role_defaults.{}.model",
                role.wire()
            ));
            model.value = current
                .model
                .clone()
                .unwrap_or_else(|| "Default model".to_string());
            rows.push(model);
            let mut effort = SettingsRow::new(
                &format!("role-effort-{}", role.wire()),
                &format!("settings-role-effort-{}", role.wire()),
                &format!("{} effort", role.label()),
                "text",
            )
            .at_path(&format!(
                "orchestration.role_defaults.{}.effort",
                role.wire()
            ));
            effort.value = current
                .effort
                .unwrap_or_else(|| "Default effort".to_string());
            rows.push(effort);
        }
        SettingsSection::new("coordinator-defaults", "Coordinator defaults", rows)
    }

    pub(super) fn coordinator_tools_section(
        &self,
        doc: &Settings,
        ctx: &SettingsCtx,
    ) -> SettingsSection {
        let mut rows = Vec::new();
        for (kind, servers) in &self.coordinator_mcp {
            rows.push(note_row(
                &format!("mcp-header-{kind}"),
                &provider_label(ctx, kind),
                "",
            ));
            let allowed = doc
                .coordinator_mcp_servers
                .get(kind)
                .cloned()
                .unwrap_or_default();
            for server in servers {
                rows.push(switch_row(
                    &format!("mcp-{kind}-{server}"),
                    &format!("settings-coordinator-mcp-{kind}-{server}"),
                    server,
                    "",
                    &format!("coordinator_mcp_servers.{kind}.{server}"),
                    if allowed.contains(server) {
                        SwitchState::On
                    } else {
                        SwitchState::Off
                    },
                ));
            }
        }
        SettingsSection::new("coordinator-tools", "Tools the Coordinator may use", rows)
    }

    pub(super) fn installed_agents_section(
        &self,
        doc: &Settings,
        ctx: &SettingsCtx,
    ) -> SettingsSection {
        let mut rows = Vec::new();
        if !self.providers_loaded && ctx.providers.is_empty() {
            rows.push(note_row("agents-loading", "Looking for agents\u{2026}", ""));
        } else if !self.providers_problem.is_empty() {
            rows.push(note_row("agents-problem", &self.providers_problem, ""));
        }
        for provider in &ctx.providers {
            if provider.kind == "acp" {
                continue;
            }
            let disabled = doc.disabled_providers.contains(&provider.kind);
            let state_line = if disabled {
                "Disabled for new work on this machine.".to_string()
            } else if let Some(path) = &provider.binary_path {
                path.clone()
            } else if let Some(reason) = &provider.unavailable_reason {
                reason.clone()
            } else {
                "Not found on this machine.".to_string()
            };
            let update = self.harness_updates.get(&provider.kind);
            let update_available = update.is_some_and(|entry| json_bool(entry, "update_available"));
            let busy = self.harness_busy.contains(&provider.kind);
            let mut row = SettingsRow::new(
                &format!("agent-{}", provider.kind),
                &format!("settings-agent-enabled-{}", provider.kind),
                &provider.display_name,
                "agent",
            )
            .desc(&state_line)
            .fires(
                "settingsEdit",
                &format!("disabled_providers.{}", provider.kind),
            );
            row.flag = !disabled;
            row.status = provider
                .version
                .clone()
                .unwrap_or_else(|| "Not installed".to_string());
            row.value = if busy {
                "Updating\u{2026}".to_string()
            } else if update_available {
                "Update now".to_string()
            } else {
                "Check for updates".to_string()
            };
            row.action = "harnessUpdate".to_string();
            row.action_arg = provider.kind.clone();
            row.disabled = busy || !provider.available;
            row.mono = provider.binary_path.is_some() && !disabled;
            rows.push(row);
        }
        let mut section = SettingsSection::new("installed-agents", "Installed agents", rows);
        if self.network_machines.len() > 1 {
            section.accessory = "Update on all machines".to_string();
            section.accessory_test_id = "agents-update-all-machines".to_string();
            section.accessory_action = "harnessUpdateAll".to_string();
        }
        section
    }
}
