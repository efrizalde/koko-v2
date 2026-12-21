//! ACP and embedded-agent section descriptors.
//! Split from `settings_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{
    AcpAgentSummary, AcpRegistryAgent, Json, Settings, SettingsCtx, SettingsRow, SettingsSection,
    SettingsUi, SwitchState, button_row, json, json_bool, json_str, note_row, switch_row,
};

impl SettingsUi {
    pub(super) fn acp_section(&self, doc: &Settings) -> SettingsSection {
        let supported = self
            .daemon_info
            .as_ref()
            .and_then(|info| info.get("features"))
            .and_then(Json::as_array)
            .is_none_or(|features| {
                features
                    .iter()
                    .any(|feature| feature.as_str() == Some("acp.agents.v1"))
            });
        if !supported {
            return SettingsSection::new(
                "acp-agents",
                "More agents",
                vec![note_row(
                    "acp-unsupported",
                    "Update Koko on this machine to add more agents",
                    "It runs an older Koko that can\u{2019}t install or run them.",
                )],
            );
        }
        let acp_disabled = doc.disabled_providers.iter().any(|kind| kind == "acp");
        let mut rows = vec![switch_row(
            "acp-enabled",
            "settings-agent-enabled-acp",
            "Use added agents for new work",
            "Applies to all agents in this section on this machine.",
            "disabled_providers.acp",
            if !acp_disabled {
                SwitchState::On
            } else {
                SwitchState::Off
            },
        )];
        if !self.acp_loaded {
            rows.push(note_row("acp-loading", "Looking for agents\u{2026}", ""));
        } else if !self.acp_problem.is_empty() {
            rows.push(note_row("acp-problem", &self.acp_problem, ""));
        }
        for agent in &self.acp_agents {
            let mut row = SettingsRow::new(
                &format!("acp-agent-{}", agent.instance),
                &format!("acp-agent-{}", agent.instance),
                &agent.name,
                "agent",
            )
            .desc(agent.problem.as_deref().unwrap_or_default())
            .fires("acpPanel", &agent.instance);
            row.value = acp_fix_label(agent).to_string();
            row.status = agent
                .latest_version
                .clone()
                .unwrap_or_else(|| json_str(&agent.agent, "version"));
            rows.push(row);
            if self.acp_panel.starts_with(&agent.instance) {
                rows.extend(self.acp_panel_rows(agent));
            }
        }
        rows.push(note_row("acp-registry-title", "Agents you can add", ""));
        let mut search =
            SettingsRow::new("acp-search", "acp-registry-search", "Search agents", "text")
                .fires("acpSearch", "");
        search.value = self.acp_search.clone();
        rows.push(search);
        if !self.acp_registry_loaded {
            rows.push(note_row(
                "acp-registry-loading",
                "Loading agents\u{2026}",
                "",
            ));
        } else {
            if !self.acp_registry_problem.is_empty() {
                rows.push(note_row(
                    "acp-registry-problem",
                    &self.acp_registry_problem,
                    "",
                ));
            }
            let filtered: Vec<&AcpRegistryAgent> = self
                .acp_registry
                .iter()
                .filter(|agent| {
                    self.acp_search.is_empty()
                        || agent
                            .name
                            .to_lowercase()
                            .contains(&self.acp_search.to_lowercase())
                })
                .collect();
            if filtered.is_empty() {
                let title = if self.acp_search.is_empty() {
                    "No agents run on this computer yet".to_string()
                } else {
                    format!("No agents match \u{201c}{}\u{201d}", self.acp_search)
                };
                rows.push(note_row("acp-registry-empty", &title, ""));
            }
            let shown = if self.acp_show_all {
                filtered.len()
            } else {
                filtered.len().min(6)
            };
            for agent in filtered.iter().take(shown) {
                rows.push(self.acp_registry_row(agent));
            }
            if filtered.len() > 6 {
                let (label, test_id) = if self.acp_show_all {
                    ("Show popular agents", "acp-registry-fewer")
                } else {
                    ("Show all agents", "acp-registry-all")
                };
                let label = if self.acp_show_all {
                    label.to_string()
                } else {
                    format!("Show all {} agents", filtered.len())
                };
                rows.push(button_row(
                    "acp-registry-toggle",
                    test_id,
                    &label,
                    "",
                    &label,
                    "acpShowAll",
                    "",
                ));
            }
        }
        rows.push(button_row(
            "acp-add-local",
            "acp-add-local",
            "Not in the list?",
            "Add an agent you already have on this computer.",
            "Add your own",
            "acpAddLocalOpen",
            "",
        ));
        SettingsSection::new("acp-agents", "More agents", rows)
    }

    pub(super) fn acp_registry_row(&self, agent: &AcpRegistryAgent) -> SettingsRow {
        let added = self.acp_agents.iter().any(|installed| {
            installed.agent.get("registry_id").and_then(Json::as_str) == Some(agent.id.as_str())
        });
        let publisher = agent.version.clone();
        let description = agent
            .unavailable_reason
            .as_deref()
            .or(agent.description.as_deref())
            .unwrap_or_default();
        let mut row = SettingsRow::new(
            &format!("acp-registry-{}", agent.id),
            &format!("acp-registry-{}", agent.id),
            &agent.name,
            "agent",
        )
        .desc(description)
        .fires("acpInstall", &agent.id);
        row.status = publisher;
        row.value = if added {
            "Added".to_string()
        } else if agent.unavailable_reason.is_some() {
            "Use my copy".to_string()
        } else {
            "Install".to_string()
        };
        row.disabled = added;
        row
    }

    pub(super) fn acp_panel_rows(&self, agent: &AcpAgentSummary) -> Vec<SettingsRow> {
        let mut rows = Vec::new();
        if let Some(problem) = &agent.problem {
            rows.push(note_row(
                &format!("acp-problem-{}", agent.instance),
                problem,
                "",
            ));
        }
        let panel = self
            .acp_panel
            .strip_prefix(&agent.instance)
            .map_or("", |rest| rest.trim_start_matches(':'));
        match panel {
            "command" => {
                let mut program = SettingsRow::new(
                    &format!("acp-program-{}", agent.instance),
                    &format!("acp-program-{}", agent.instance),
                    "Program",
                    "text",
                )
                .fires("acpForm", "program");
                program.value = self
                    .acp_form
                    .get("program")
                    .cloned()
                    .unwrap_or_else(|| json_str(&agent.agent, "program"));
                program.mono = true;
                rows.push(program);
                let mut args = SettingsRow::new(
                    &format!("acp-args-{}", agent.instance),
                    &format!("acp-args-{}", agent.instance),
                    "Arguments",
                    "text",
                )
                .fires("acpForm", "args");
                args.value = self.acp_form.get("args").cloned().unwrap_or_else(|| {
                    agent
                        .agent
                        .get("args")
                        .and_then(Json::as_array)
                        .map(|list| {
                            list.iter()
                                .filter_map(|a| a.as_str())
                                .collect::<Vec<_>>()
                                .join(" ")
                        })
                        .unwrap_or_default()
                });
                args.mono = true;
                rows.push(args);
                rows.push(button_row(
                    &format!("acp-command-save-{}", agent.instance),
                    "",
                    "Save command",
                    "",
                    "Save",
                    "acpUpdate",
                    &agent.instance,
                ));
            }
            "keys" => {
                let mut key = SettingsRow::new(
                    &format!("acp-key-{}", agent.instance),
                    &format!("acp-key-{}", agent.instance),
                    "API key",
                    "text",
                )
                .desc(&format!("Paste your {} API key", agent.name))
                .fires("acpForm", "key_value");
                key.value = self.acp_form.get("key_value").cloned().unwrap_or_default();
                rows.push(key);
                rows.push(button_row(
                    &format!("acp-key-save-{}", agent.instance),
                    "",
                    "Save key",
                    "",
                    "Save",
                    "acpSetSecret",
                    &agent.instance,
                ));
            }
            "terminal" => {
                rows.push(button_row(
                    &format!("acp-terminal-{}", agent.instance),
                    &format!("acp-terminal-{}", agent.instance),
                    "Sign in in a terminal",
                    "",
                    "Open terminal",
                    "acpSignIn",
                    &agent.instance,
                ));
            }
            _ => {}
        }
        rows
    }

    pub(super) fn cursor_section(&self, ctx: &SettingsCtx) -> Option<SettingsSection> {
        let cursor = ctx
            .providers
            .iter()
            .find(|provider| provider.kind == "cursor")?;
        let account = self
            .accounts
            .iter()
            .find(|account| account.provider.kind == "cursor");
        let signed_in = account.is_some_and(|account| {
            account.status == koko_protocol::composer::AccountStatus::SignedIn
        });
        let mut row = SettingsRow::new("cursor-account", "", "Account", "note");
        row.description = if !cursor.available {
            cursor
                .unavailable_reason
                .clone()
                .unwrap_or_else(|| "Not installed".to_string())
        } else if signed_in {
            "Signed in".to_string()
        } else {
            "Not signed in".to_string()
        };
        let mut rows = vec![row];
        if !cursor.available {
            rows.push(button_row(
                "cursor-install",
                "cursor-install",
                "Cursor SDK",
                "",
                "Install SDK",
                "accountSignIn",
                "cursor",
            ));
        } else if signed_in {
            rows.push(button_row(
                "cursor-sign-out",
                "cursor-sign-out",
                "Sign out",
                "",
                "Sign out",
                "accountSignOut",
                "cursor",
            ));
        } else {
            rows.push(button_row(
                "cursor-sign-in",
                "cursor-sign-in",
                "Sign in",
                "",
                "Sign in",
                "accountSignIn",
                "cursor",
            ));
        }
        Some(SettingsSection::new("cursor", "Cursor", rows))
    }

    pub(super) fn antigravity_section(
        &self,
        doc: &Settings,
        ctx: &SettingsCtx,
    ) -> Option<SettingsSection> {
        ctx.providers
            .iter()
            .find(|provider| provider.kind == "antigravity")?;
        let antigravity = doc
            .extra
            .get("antigravity")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let has_key = json_bool(&antigravity, "has_api_key");
        let tools = antigravity
            .get("koko_tools")
            .and_then(Json::as_bool)
            .unwrap_or(true);
        let mut key_row = SettingsRow::new(
            "antigravity-key",
            "antigravity-key",
            "Use a Gemini API key",
            "text",
        )
        .desc(if has_key {
            "A key is saved on this machine. Antigravity uses it for every chat."
        } else {
            "Paste a key from Google AI Studio. It stays on this machine."
        })
        .fires("antigravityKey", "");
        key_row.value = if has_key { "Remove key" } else { "Save key" }.to_string();
        let email = self
            .accounts
            .iter()
            .find(|account| account.provider.kind == "antigravity")
            .and_then(|account| account.identity.as_ref())
            .and_then(|identity| identity.email.clone())
            .unwrap_or_default();
        let mut rows = vec![key_row];
        rows.push(button_row(
            "antigravity-signin",
            "antigravity-signin",
            "Terminal login",
            &if email.is_empty() {
                "Opens Antigravity in a terminal so you can finish in your browser.".to_string()
            } else {
                format!("Signed in as {}", ctx.privacy.display(&email))
            },
            "Sign in",
            "accountSignIn",
            "antigravity",
        ));
        rows.push(switch_row(
            "antigravity-tools",
            "antigravity-koko-tools",
            "Koko tools",
            "Lets Antigravity use Koko\u{2019}s notes, tasks and agents. Koko adds one MCP server to Antigravity.",
            "antigravity.koko_tools",
            if tools {
                SwitchState::On
            } else {
                SwitchState::Off
            },
        ));
        Some(SettingsSection::new("antigravity", "Antigravity", rows))
    }
}

/// The one fix button for an ACP agent row.
#[must_use]
pub fn acp_fix_label(agent: &AcpAgentSummary) -> &'static str {
    if agent.latest_version.is_some() {
        return "Update";
    }
    match agent.problem.as_deref() {
        Some(problem) if problem.contains("key") => "Add key",
        Some(problem) if problem.contains("sign") => "Sign in",
        Some(problem) if problem.contains("command") => "Fix command",
        Some(_) => "Check again",
        None => "Check again",
    }
}
