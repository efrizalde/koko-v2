//! Integrations/skills/plugins/projects/computer domain mutations.
//! Split from `settings_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{
    Answer, ContractValue, DataError, Json, Koko, Store, Value, arg_str, json, json_bool, json_str,
    shapes,
};

impl Koko {
    pub(super) fn settings_domain_integration_mutation(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Option<Result<Answer, DataError>> {
        match source {
            "integrationsAgent" => {
                self.settings_page.integrations_agent = arg_str(args, 0).to_string();
                self.settings_fetch_tab(store);
                self.announce();
            }
            "integrationsProject" => {
                self.settings_page.integrations_project = arg_str(args, 0).to_string();
                self.settings_fetch_tab(store);
                self.announce();
            }
            "integrationsKind" => {
                self.settings_page.integrations_kind = arg_str(args, 0).to_string();
                self.announce();
            }
            "integrationsSearch" => {
                self.settings_page.integrations_search = arg_str(args, 0).to_string();
                self.announce();
            }
            "integrationsRefresh" => {
                self.settings_fetch_tab(store);
                self.announce();
            }
            "integrationsChange" => {
                let id = arg_str(args, 0).to_string();
                let enabled = self
                    .settings_page
                    .integrations
                    .iter()
                    .find(|entry| json_str(entry, "id") == id)
                    .is_some_and(|entry| json_bool(entry, "enabled"));
                self.settings_page.integrations_busy = id.clone();
                self.surface_call(
                    store,
                    "settings.integrations.changed",
                    "integrations.change",
                    json!({
                        "project_id": self.settings_page.integrations_project,
                        "provider": self.settings_page.integrations_agent,
                        "id": id,
                        "kind": self.settings_page.integrations_kind,
                        "action": if enabled { "disable" } else { "enable" },
                    }),
                );
                self.announce();
            }
            "integrationsLogin" => {
                self.surface_call(
                    store,
                    "settings.integrations.changed",
                    "integrations.login",
                    json!({ "thread_id": self.selected_id.clone().unwrap_or_default(), "id": arg_str(args, 0) }),
                );
                self.announce();
            }
            "skillsFilter" => {
                self.settings_page.skills_filter = arg_str(args, 0).to_string();
                self.announce();
            }
            "skillsSearch" => {
                self.settings_page.skills_search = arg_str(args, 0).to_string();
                self.announce();
            }
            "skillsMore" => {
                self.settings_page.skills_show_all = true;
                self.announce();
            }
            "skillsRefresh" => {
                self.settings_fetch_tab(store);
                self.announce();
            }
            "skillsCopy" => {
                self.surface_call(
                    store,
                    "settings.skills",
                    "skills.copy",
                    json!({ "name": arg_str(args, 0) }),
                );
                self.announce();
            }
            "skillsCopyMissing" => {
                self.surface_call(
                    store,
                    "settings.skills",
                    "skills.copy",
                    json!({ "machine_id": arg_str(args, 0) }),
                );
                self.announce();
            }
            "pluginsFilter" => {
                self.settings_page.plugins_filter = arg_str(args, 0).to_string();
                self.announce();
            }
            "pluginsSearch" => {
                self.settings_page.plugins_search = arg_str(args, 0).to_string();
                self.announce();
            }
            "pluginsRefresh" => {
                self.settings_fetch_tab(store);
                self.announce();
            }
            "pluginsCopy" => {
                self.surface_call(
                    store,
                    "settings.plugins",
                    "plugins.copy",
                    json!({ "key": arg_str(args, 0) }),
                );
                self.announce();
            }
            "projectsSelect" => {
                self.settings_page.projects_selected = arg_str(args, 0).to_string();
                self.settings_page.worktrees_loaded = false;
                self.settings_fetch_tab(store);
                self.announce();
            }
            "worktreesRefresh" => {
                self.settings_fetch_tab(store);
                self.announce();
            }
            "worktreeUsage" => {
                self.surface_call(
                    store,
                    "settings.worktree.usage",
                    "cleanup.worktree.usage",
                    json!({ "project_id": self.settings_page.projects_selected, "path": arg_str(args, 0) }),
                );
                self.announce();
            }
            "worktreeClean" => {
                self.surface_call(
                    store,
                    "settings.worktree.clean",
                    "cleanup.worktree.clean",
                    json!({ "project_id": self.settings_page.projects_selected, "path": arg_str(args, 0) }),
                );
                self.announce();
            }
            "computerSetup" => {
                self.surface_call(
                    store,
                    "settings.computer.changed",
                    "computer.setup",
                    json!({ "action": arg_str(args, 0) }),
                );
                self.announce();
            }
            "computerNoteEdit" => {
                let id = arg_str(args, 0).to_string();
                self.settings_page.note_text = self
                    .settings_page
                    .computer_notes
                    .iter()
                    .find(|note| json_str(note, "id") == id)
                    .map_or_else(String::new, |note| json_str(note, "text"));
                self.settings_page.note_edit = id;
                self.announce();
            }
            "computerNoteText" => {
                self.settings_page.note_text = arg_str(args, 1).to_string();
                self.announce();
            }
            "computerNoteSave" => {
                let id = arg_str(args, 0).to_string();
                let app = self
                    .settings_page
                    .computer_notes
                    .iter()
                    .find(|note| json_str(note, "id") == id)
                    .map_or_else(String::new, |note| json_str(note, "app"));
                self.surface_call(
                    store,
                    "settings.computer.changed",
                    "computer.notes.set",
                    json!({ "id": id, "app": app, "text": self.settings_page.note_text }),
                );
                self.settings_page.note_edit.clear();
                self.announce();
            }
            "computerNoteDelete" => {
                let id = arg_str(args, 0).to_string();
                if let Some(note) = self
                    .settings_page
                    .computer_notes
                    .iter()
                    .find(|note| json_str(note, "id") == id)
                    .cloned()
                {
                    let app = json_str(&note, "app");
                    self.settings_page.deleted_note = Some(note);
                    self.settings_page.toast(
                        "computer-note-delete",
                        &format!("Deleted the notes on {app}"),
                        "Undo",
                    );
                }
                self.surface_call(
                    store,
                    "settings.computer.changed",
                    "computer.notes.set",
                    json!({ "id": id, "delete": true }),
                );
                self.announce();
            }
            "computerNoteUndo" => {
                if let Some(note) = self.settings_page.deleted_note.take() {
                    self.surface_call(
                        store,
                        "settings.computer.changed",
                        "computer.notes.set",
                        note,
                    );
                }
                self.announce();
            }
            "computerAllowedRemove" => {
                let app = arg_str(args, 0).to_string();
                let mut allowed: Vec<String> = self
                    .settings_page
                    .doc()
                    .extra
                    .get("computer_use")
                    .and_then(|computer| computer.get("allowed_apps"))
                    .and_then(Json::as_array)
                    .map(|list| {
                        list.iter()
                            .filter_map(|entry| entry.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                allowed.retain(|entry| entry != &app);
                self.settings_edit(store, "computer_use.allowed_apps", json!(allowed));
            }
            "antigravityKey" => {
                let value = arg_str(args, 0).to_string();
                self.settings_edit(
                    store,
                    "antigravity.has_api_key",
                    Json::Bool(!value.is_empty()),
                );
            }
            _ => return None,
        }
        Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())))
    }
}
