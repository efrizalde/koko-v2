//! Integrations/skills/plugins/projects section descriptors.
//! Split from `settings_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{
    DEFAULT_BUILD_FOLDERS, Json, SettingsCtx, SettingsOption, SettingsRow, SettingsSection,
    SettingsUi, button_row, json, json_bool, json_str, json_switch, json_u64, note_row, select_row,
    switch_row,
};

impl SettingsUi {
    pub(super) fn integrations_sections(&self, ctx: &SettingsCtx) -> Vec<SettingsSection> {
        let mut agent = SettingsRow::new(
            "integrations-agent",
            "integrations-agent",
            "Agent",
            "select",
        )
        .fires("integrationsAgent", "");
        agent.value = self.integrations_agent.clone();
        agent.options = vec![
            SettingsOption::new("claude-code", "Claude Code"),
            SettingsOption::new("codex", "Codex"),
        ];
        let mut project = SettingsRow::new(
            "integrations-project",
            "integrations-project",
            "Project",
            "select",
        )
        .fires("integrationsProject", "");
        project.value = self.integrations_project.clone();
        project.options = ctx
            .projects
            .iter()
            .map(|(id, name, _)| SettingsOption::new(id, name))
            .collect();
        let mut kind = SettingsRow::new(
            "integrations-kind",
            "integrations-kind",
            "Kind",
            "segmented",
        )
        .fires("integrationsKind", "");
        kind.value = self.integrations_kind.clone();
        kind.options = vec![
            SettingsOption::new("plugins", "Plugins"),
            SettingsOption::new("connectors", "Connectors"),
        ];
        let mut search = SettingsRow::new(
            "integrations-search",
            "integrations-search",
            "Search",
            "text",
        )
        .fires("integrationsSearch", "");
        search.value = self.integrations_search.clone();
        let mut rows = vec![agent, project, kind, search];
        rows.push(button_row(
            "integrations-refresh",
            "integrations-refresh",
            if self.integrations_loaded {
                "Refresh"
            } else {
                "Loading\u{2026}"
            },
            "",
            if self.integrations_loaded {
                "Refresh"
            } else {
                "Loading\u{2026}"
            },
            "integrationsRefresh",
            "",
        ));
        if !self.integrations_problem.is_empty() {
            rows.push(note_row(
                "integrations-problem",
                &self.integrations_problem,
                "",
            ));
        } else if ctx.projects.is_empty() {
            rows.push(note_row(
                "integrations-empty",
                "Add a project from the sidebar to manage its integrations.",
                "",
            ));
        } else if self.integrations.is_empty() {
            rows.push(note_row(
                "integrations-empty",
                if self.integrations_loaded {
                    "Nothing here yet."
                } else {
                    "Loading integrations\u{2026}"
                },
                "",
            ));
        }
        for entry in &self.integrations {
            let id = json_str(entry, "id");
            if !self.integrations_search.is_empty()
                && !json_str(entry, "name")
                    .to_lowercase()
                    .contains(&self.integrations_search.to_lowercase())
            {
                continue;
            }
            let mut row = SettingsRow::new(
                &format!("integration-{id}"),
                &format!("integration-{id}"),
                &json_str(entry, "name"),
                "integration",
            )
            .desc(&json_str(entry, "description"))
            .fires("integrationsChange", &id);
            row.value = if self.integrations_busy == id {
                "Working\u{2026}".to_string()
            } else {
                json_str(entry, "action_label")
            };
            row.flag = json_bool(entry, "enabled");
            row.disabled = self.integrations_busy == id;
            rows.push(row);
        }
        vec![SettingsSection::new("integrations", "Integrations", rows)]
    }

    pub(super) fn skills_sections(&self) -> Vec<SettingsSection> {
        let mut machine_rows = Vec::new();
        let mut skill_rows = Vec::new();
        let mut folder_rows = Vec::new();
        if !self.skills_problem.is_empty() {
            skill_rows.push(note_row("skills-problem", &self.skills_problem, ""));
        }
        match &self.skills {
            // A failed first load shows its problem line
            // above, not a loading line under it forever.
            None if self.skills_problem.is_empty() => {
                skill_rows.push(note_row("skills-loading", "Loading skills\u{2026}", ""))
            }
            None => {}
            Some(inventory) => {
                if let Some(machines) = inventory.get("machines").and_then(Json::as_array) {
                    for machine in machines {
                        let id = json_str(machine, "id");
                        let missing = json_u64(machine, "missing");
                        let mut row = note_row(
                            &format!("skills-machine-{id}"),
                            &json_str(machine, "name"),
                            &format!("{} skills", json_u64(machine, "count")),
                        );
                        row.test_id = format!("skills-machine-{id}");
                        if missing > 0 {
                            row.control = "button".to_string();
                            row.value = format!("Copy {missing} missing");
                            row = row.fires("skillsCopyMissing", &id);
                        }
                        machine_rows.push(row);
                    }
                }
                let mut filter =
                    SettingsRow::new("skills-filter", "skills-filter", "Filter", "segmented")
                        .fires("skillsFilter", "");
                filter.value = self.skills_filter.clone();
                filter.options = vec![
                    SettingsOption::new("all", "All"),
                    SettingsOption::new("enabled", "Enabled"),
                    SettingsOption::new("disabled", "Disabled"),
                ];
                skill_rows.push(filter);
                let mut search =
                    SettingsRow::new("skills-search", "skills-search", "Search skills", "text")
                        .fires("skillsSearch", "");
                search.value = self.skills_search.clone();
                skill_rows.push(search);
                let skills: Vec<&Json> = inventory
                    .get("skills")
                    .and_then(Json::as_array)
                    .map(|list| list.iter().collect())
                    .unwrap_or_default();
                let filtered: Vec<&&Json> = skills
                    .iter()
                    .filter(|skill| {
                        (self.skills_filter == "all"
                            || (self.skills_filter == "enabled") == json_bool(skill, "enabled"))
                            && (self.skills_search.is_empty()
                                || json_str(skill, "name")
                                    .to_lowercase()
                                    .contains(&self.skills_search.to_lowercase()))
                    })
                    .collect();
                if skills.is_empty() {
                    skill_rows.push(note_row(
                        "skills-empty",
                        "No user skills yet",
                        "A skill is a folder with a SKILL.md in one of the folders below. Add one there, and it shows up here for every machine.",
                    ));
                } else if filtered.is_empty() {
                    skill_rows.push(note_row(
                        "skills-no-match",
                        &format!("No skills match \u{201c}{}\u{201d}.", self.skills_search),
                        "",
                    ));
                }
                let shown = if self.skills_show_all {
                    filtered.len()
                } else {
                    filtered.len().min(12)
                };
                for skill in filtered.iter().take(shown) {
                    let name = json_str(skill, "name");
                    let mut row = SettingsRow::new(
                        &format!("skill-{name}"),
                        &format!("skill-{name}"),
                        &name,
                        "skill",
                    )
                    .desc(&json_str(skill, "description"))
                    .fires("skillsCopy", &name);
                    row.value = "Copy\u{2026}".to_string();
                    skill_rows.push(row);
                }
                if filtered.len() > shown {
                    skill_rows.push(button_row(
                        "skills-more",
                        "skills-more",
                        &format!("Show {} more of {}", filtered.len() - shown, filtered.len()),
                        "",
                        "Show more",
                        "skillsMore",
                        "",
                    ));
                }
                if let Some(folders) = inventory.get("folders").and_then(Json::as_array) {
                    for folder in folders {
                        let home = json_str(folder, "home");
                        let count = json_u64(folder, "count");
                        let detail = if !json_bool(folder, "exists") {
                            "Not created".to_string()
                        } else {
                            match count {
                                0 => "No skills".to_string(),
                                1 => "1 skill".to_string(),
                                n => format!("{n} skills"),
                            }
                        };
                        let mut row = note_row(
                            &format!("skills-folder-{home}"),
                            &json_str(folder, "path"),
                            &detail,
                        );
                        row.mono = true;
                        folder_rows.push(row);
                    }
                }
                folder_rows.push(note_row(
                    "skills-folders-note",
                    "",
                    "Project skills live in each repository and travel with git, so they aren\u{2019}t listed here.",
                ));
            }
        }
        vec![
            SettingsSection::new("skills-machines", "Machines", machine_rows),
            SettingsSection::new("skills", "Skills", skill_rows),
            SettingsSection::new("skills-folders", "Skill folders", folder_rows),
        ]
    }

    pub(super) fn plugins_sections(&self) -> Vec<SettingsSection> {
        let mut machine_rows = vec![button_row(
            "plugins-refresh",
            "plugins-refresh",
            "Refresh",
            "",
            "Refresh",
            "pluginsRefresh",
            "",
        )];
        let mut plugin_rows = Vec::new();
        if !self.plugins_problem.is_empty() {
            plugin_rows.push(note_row("plugins-problem", &self.plugins_problem, ""));
        }
        match &self.plugins {
            None if self.plugins_problem.is_empty() => {
                plugin_rows.push(note_row("plugins-loading", "Loading plugins\u{2026}", ""))
            }
            None => {}
            Some(inventory) => {
                if let Some(machines) = inventory.get("machines").and_then(Json::as_array) {
                    for machine in machines {
                        let detail = if !json_bool(machine, "online") {
                            "Offline \u{b7} copies wait for it".to_string()
                        } else {
                            format!(
                                "{} plugin(s) and sources \u{b7} {} missing",
                                json_u64(machine, "count"),
                                json_u64(machine, "missing")
                            )
                        };
                        machine_rows.push(note_row(
                            &format!("plugins-machine-{}", json_str(machine, "id")),
                            &json_str(machine, "name"),
                            &detail,
                        ));
                    }
                }
                let mut filter =
                    SettingsRow::new("plugins-filter", "plugins-filter", "Filter", "segmented")
                        .fires("pluginsFilter", "");
                filter.value = self.plugins_filter.clone();
                filter.options = vec![
                    SettingsOption::new("all", "All"),
                    SettingsOption::new("enabled", "Enabled"),
                    SettingsOption::new("disabled", "Disabled"),
                ];
                plugin_rows.push(filter);
                let mut search = SettingsRow::new(
                    "plugins-search",
                    "plugins-search",
                    "Search plugins or agents",
                    "text",
                )
                .fires("pluginsSearch", "");
                search.value = self.plugins_search.clone();
                plugin_rows.push(search);
                let plugins: Vec<&Json> = inventory
                    .get("plugins")
                    .and_then(Json::as_array)
                    .map(|list| list.iter().collect())
                    .unwrap_or_default();
                let filtered: Vec<&&Json> = plugins
                    .iter()
                    .filter(|plugin| {
                        self.plugins_search.is_empty()
                            || json_str(plugin, "name")
                                .to_lowercase()
                                .contains(&self.plugins_search.to_lowercase())
                    })
                    .collect();
                if filtered.is_empty() {
                    plugin_rows.push(note_row(
                        "plugins-empty",
                        "No plugins match",
                        "Try another filter or refresh after installing a plugin in your agent.",
                    ));
                }
                for plugin in &filtered {
                    let key = json_str(plugin, "key");
                    let version = plugin
                        .get("version")
                        .and_then(Json::as_str)
                        .unwrap_or("Version unknown");
                    let mut row = SettingsRow::new(
                        &format!("plugin-{key}"),
                        &format!("plugin-{key}"),
                        &json_str(plugin, "name"),
                        "plugin",
                    )
                    .desc(&format!(
                        "{} \u{b7} {version} \u{b7} {}",
                        json_str(plugin, "provider"),
                        if json_bool(plugin, "enabled") {
                            "Enabled"
                        } else {
                            "Disabled"
                        }
                    ))
                    .fires("pluginsCopy", &key);
                    row.value = "Copy\u{2026}".to_string();
                    plugin_rows.push(row);
                }
            }
        }
        vec![
            SettingsSection::new("plugins-machines", "Machines", machine_rows),
            SettingsSection::new("plugins", "Plugins and sources", plugin_rows),
        ]
    }

    pub(super) fn projects_sections(&self, ctx: &SettingsCtx) -> Vec<SettingsSection> {
        if ctx.projects.is_empty() {
            return vec![SettingsSection::new(
                "projects",
                "Projects",
                vec![note_row(
                    "projects-empty",
                    "No projects yet",
                    "Add a project from the sidebar, then choose what happens when its threads settle.",
                )],
            )];
        }
        let doc = self.doc();
        let selected = if self.projects_selected.is_empty() {
            ctx.projects[0].0.clone()
        } else {
            self.projects_selected.clone()
        };
        let cleanup = doc
            .extra
            .get("thread_cleanup")
            .and_then(|all| all.get(&selected))
            .cloned()
            .unwrap_or_else(|| json!({}));
        let mut rows = Vec::new();
        if ctx.projects.len() > 1 {
            let mut project =
                SettingsRow::new("projects-select", "projects-select", "Project", "select")
                    .fires("projectsSelect", "");
            project.value = selected.clone();
            project.options = ctx
                .projects
                .iter()
                .map(|(id, name, _)| SettingsOption::new(id, name))
                .collect();
            rows.push(project);
        }
        rows.push(select_row(
            "projects-settle-after",
            "projects-settle-after",
            "Settle threads",
            "A thread settles when you archive it, or after it sits idle this long. Finishing a turn never settles it.",
            &format!("thread_cleanup.{selected}.settle_after"),
            cleanup.get("settle_after").and_then(Json::as_str).unwrap_or("never"),
            vec![
                SettingsOption::new("never", "Only when archived"),
                SettingsOption::new("thirty_minutes", "After 30 minutes idle"),
                SettingsOption::new("two_hours", "After 2 hours idle"),
                SettingsOption::new("one_day", "After a day idle"),
            ],
        ));
        rows.push(switch_row(
            "projects-stop-on-settle",
            "projects-stop-on-settle",
            "Stop what a thread started when it settles",
            "Dev servers and other processes its agent or terminals left running.",
            &format!("thread_cleanup.{selected}.stop_on_settle"),
            json_switch(&cleanup, "stop_on_settle"),
        ));
        rows.push(switch_row(
            "projects-clean-on-archive",
            "projects-clean-on-archive",
            "Clean build output when archiving",
            "Removes the build folders below from the thread\u{2019}s worktree. Source, tracked files and files in use stay.",
            &format!("thread_cleanup.{selected}.clean_on_archive"),
            json_switch(&cleanup, "clean_on_archive"),
        ));
        let mut folders = SettingsRow::new(
            "projects-folders",
            "projects-folders",
            "Build output folders",
            "text",
        )
        .desc("Only folders git ignores are removed.")
        .at_path(&format!("thread_cleanup.{selected}.build_folders"));
        folders.value = cleanup
            .get("build_folders")
            .and_then(Json::as_str)
            .unwrap_or(DEFAULT_BUILD_FOLDERS)
            .to_string();
        folders.mono = true;
        rows.push(folders);

        let mut worktree_rows = Vec::new();
        if !self.worktrees_loaded {
            worktree_rows.push(note_row(
                "worktrees-loading",
                "Reading worktrees\u{2026}",
                "",
            ));
        } else if !self.worktrees_problem.is_empty() {
            worktree_rows.push(note_row(
                "worktrees-problem",
                &self.worktrees_problem,
                "Reopen this page to try again.",
            ));
        } else if self.worktrees.is_empty() {
            worktree_rows.push(note_row(
                "worktrees-empty",
                "No worktrees",
                "Threads that use a worktree show here with the space they take.",
            ));
        }
        for worktree in &self.worktrees {
            let folder = json_str(worktree, "path");
            let title = {
                let thread = json_str(worktree, "thread_title");
                if thread.is_empty() {
                    folder.clone()
                } else {
                    thread
                }
            };
            let branch = worktree
                .get("branch")
                .and_then(Json::as_str)
                .unwrap_or("Detached");
            let state = if json_bool(worktree, "archived") {
                "Archived"
            } else {
                "Settled"
            };
            let mut row = SettingsRow::new(
                &format!("worktree-{folder}"),
                &format!("worktree-usage-{folder}"),
                &title,
                "worktree",
            )
            .desc(&format!("{branch} \u{b7} {state}"))
            .fires("worktreeClean", &folder);
            row.value = "Clean build output".to_string();
            row.status = self
                .worktree_clean
                .get(&folder)
                .cloned()
                .unwrap_or_else(|| {
                    self.worktree_usage
                        .get(&folder)
                        .cloned()
                        .unwrap_or_else(|| "Measuring\u{2026}".to_string())
                });
            row.mono = true;
            worktree_rows.push(row);
        }
        vec![
            SettingsSection::new("when-a-thread-settles", "When a thread settles", rows),
            SettingsSection::new("worktrees", "Worktrees", worktree_rows),
        ]
    }
}
