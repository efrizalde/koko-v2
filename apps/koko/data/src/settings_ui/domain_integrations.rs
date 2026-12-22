//! Integrations/skills/plugins/projects/computer domain mutations.
//! Split from `settings_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{
    Answer, ContractValue, DataError, Json, Koko, Store, Value, arg_str_opt, json, json_bool,
    json_str, shapes,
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
                // Only the agent picks exist; a bogus word
                // replaced the chosen agent and refetched.
                if let Some(agent) = arg_str_opt(args, 0)
                    .filter(|agent| matches!(agent.as_str(), "claude-code" | "codex"))
                {
                    self.settings_page.integrations_agent = agent;
                    self.settings_fetch_tab(store);
                }
                self.announce();
            }
            "integrationsProject" => {
                if let Some(project) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x)) {
                    self.settings_page.integrations_project = project;
                    self.settings_fetch_tab(store);
                }
                self.announce();
            }
            "integrationsKind" => {
                if let Some(kind) = arg_str_opt(args, 0)
                    .filter(|kind| matches!(kind.as_str(), "plugins" | "connectors"))
                {
                    self.settings_page.integrations_kind = kind;
                }
                self.announce();
            }
            "integrationsSearch" => {
                if let Some(search) = arg_str_opt(args, 0) {
                    self.settings_page.integrations_search = search;
                }
                self.announce();
            }
            "integrationsRefresh" => {
                self.settings_fetch_tab(store);
                self.announce();
            }
            "integrationsChange" => {
                // A bogus/stale id named no listed row and
                // sent an "enable" for it anyway.
                let Some((id, enabled)) = arg_str_opt(args, 0).and_then(|id| {
                    self.settings_page
                        .integrations
                        .iter()
                        .find(|entry| json_str(entry, "id") == id)
                        .map(|entry| (id, json_bool(entry, "enabled")))
                }) else {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                };
                // The row disables while its change is
                // in flight, but the arm never checked:
                // a second dispatch re-sent the same
                // enable/disable. A different row still
                // goes through. An offline press drops
                // unsent and holds no busy guard.
                if self.settings_page.integrations_busy == id {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                }
                if self.link.is_live() {
                    self.settings_page.integrations_busy = id.clone();
                }
                self.surface_call_tagged(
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
                if let Some(id) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x)) {
                    // No busy slot: a second dispatch
                    // started a twin login for the row.
                    // The per-row tag keeps a different
                    // row's login (or a change/list fetch)
                    // from superseding this answer or
                    // settling its guard. An offline press
                    // drops unsent and holds no guard.
                    if !self.settings_page.integrations_login_busy.contains(&id) {
                        if self.link.is_live() {
                            self.settings_page.integrations_login_busy.push(id.clone());
                        }
                        self.surface_call_tagged(
                            store,
                            &format!("settings.integrations.login:{id}"),
                            "integrations.login",
                            json!({ "thread_id": self.selected_id.as_deref().unwrap_or_default(), "id": id }),
                        );
                    }
                }
                self.announce();
            }
            "skillsFilter" => {
                if let Some(filter) = arg_str_opt(args, 0)
                    .filter(|filter| matches!(filter.as_str(), "all" | "enabled" | "disabled"))
                {
                    self.settings_page.skills_filter = filter;
                }
                self.announce();
            }
            "skillsSearch" => {
                if let Some(search) = arg_str_opt(args, 0) {
                    self.settings_page.skills_search = search;
                }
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
                if let Some(id) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x)) {
                    self.surface_call_tagged(
                        store,
                        "settings.skills",
                        "skills.copy",
                        json!({ "name": id }),
                    );
                }
                self.announce();
            }
            "skillsCopyMissing" => {
                if let Some(id) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x)) {
                    self.surface_call_tagged(
                        store,
                        "settings.skills",
                        "skills.copy",
                        json!({ "machine_id": id }),
                    );
                }
                self.announce();
            }
            "pluginsFilter" => {
                if let Some(filter) = arg_str_opt(args, 0)
                    .filter(|filter| matches!(filter.as_str(), "all" | "enabled" | "disabled"))
                {
                    self.settings_page.plugins_filter = filter;
                }
                self.announce();
            }
            "pluginsSearch" => {
                if let Some(search) = arg_str_opt(args, 0) {
                    self.settings_page.plugins_search = search;
                }
                self.announce();
            }
            "pluginsRefresh" => {
                self.settings_fetch_tab(store);
                self.announce();
            }
            "pluginsCopy" => {
                if let Some(id) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x)) {
                    self.surface_call_tagged(
                        store,
                        "settings.plugins",
                        "plugins.copy",
                        json!({ "key": id }),
                    );
                }
                self.announce();
            }
            "projectsSelect" => {
                // A bogus pick cleared the chosen project
                // and dropped the loaded worktrees.
                if let Some(project) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x)) {
                    self.settings_page.projects_selected = project;
                    self.settings_page.worktrees_loaded = false;
                    self.settings_fetch_tab(store);
                }
                self.announce();
            }
            "worktreesRefresh" => {
                self.settings_fetch_tab(store);
                self.announce();
            }
            "worktreeUsage" => {
                // An empty path named no worktree to
                // measure or clean.
                if let Some(path) = arg_str_opt(args, 0).filter(|path| !path.trim().is_empty()) {
                    // Tagged per path, like the clean
                    // below: re-measuring one worktree
                    // supersedes its older line only.
                    self.surface_call_tagged(
                        store,
                        &format!("settings.worktree.usage:{path}"),
                        "cleanup.worktree.usage",
                        json!({ "project_id": self.settings_page.projects_selected, "path": path }),
                    );
                }
                self.announce();
            }
            "worktreeClean" => {
                // An empty path named no worktree to
                // measure or clean.
                if let Some(path) = arg_str_opt(args, 0).filter(|path| !path.trim().is_empty()) {
                    self.surface_call_tagged(
                        store,
                        &format!("settings.worktree.clean:{path}"),
                        "cleanup.worktree.clean",
                        json!({ "project_id": self.settings_page.projects_selected, "path": path }),
                    );
                }
                self.announce();
            }
            "computerSetup" => {
                if let Some(action) = arg_str_opt(args, 0).filter(|action| {
                    matches!(
                        action.as_str(),
                        "accessibility" | "screen-recording" | "grant" | "install"
                    )
                }) {
                    self.surface_call_tagged(
                        store,
                        "settings.computer.changed",
                        "computer.setup",
                        json!({ "action": action }),
                    );
                }
                self.announce();
            }
            "computerNoteEdit" => {
                // A bogus/stale id wiped the editor draft
                // and pointed it at no note.
                if let Some(note) = arg_str_opt(args, 0).and_then(|id| {
                    self.settings_page
                        .computer_notes
                        .iter()
                        .find(|note| json_str(note, "id") == id)
                        .cloned()
                }) {
                    self.settings_page.note_text = json_str(&note, "text");
                    self.settings_page.note_edit = json_str(&note, "id");
                }
                self.announce();
            }
            "computerNoteText" => {
                // Bogus text wiped the draft; text naming a
                // different note than the one being edited
                // overwrote it with stale typing.
                if let (Some(id), Some(text)) = (arg_str_opt(args, 0), arg_str_opt(args, 1))
                    && id == self.settings_page.note_edit
                {
                    self.settings_page.note_text = text;
                }
                self.announce();
            }
            "computerNoteSave" => {
                let Some((id, app)) = arg_str_opt(args, 0).and_then(|id| {
                    self.settings_page
                        .computer_notes
                        .iter()
                        .find(|note| json_str(note, "id") == id)
                        .map(|note| (id, json_str(note, "app")))
                }) else {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                };
                self.surface_call_tagged(
                    store,
                    "settings.computer.changed",
                    "computer.notes.set",
                    json!({ "id": id, "app": app, "text": self.settings_page.note_text }),
                );
                // An offline save drops unsent: closing
                // the editor over it lost the draft.
                if self.link.is_live() {
                    self.settings_page.note_edit.clear();
                }
                self.announce();
            }
            "computerNoteDelete" => {
                // A bogus/stale id still sent a delete for
                // a note that is not there.
                let Some(note) = arg_str_opt(args, 0).and_then(|id| {
                    self.settings_page
                        .computer_notes
                        .iter()
                        .find(|note| json_str(note, "id") == id)
                        .cloned()
                }) else {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                };
                let id = json_str(&note, "id");
                let app = json_str(&note, "app");
                // An offline delete drops unsent: the
                // toast claimed a deletion that never
                // happened and armed an undo for it.
                if self.link.is_live() {
                    self.settings_page.deleted_note = Some(note);
                    self.settings_page.toast(
                        "computer-note-delete",
                        &format!("Deleted the notes on {app}"),
                        "Undo",
                    );
                    self.surface_call_tagged(
                        store,
                        "settings.computer.changed",
                        "computer.notes.set",
                        json!({ "id": id, "delete": true }),
                    );
                }
                self.announce();
            }
            "computerNoteUndo" => {
                // An offline undo drops unsent: taking
                // the note spent the one undo on it.
                if self.link.is_live()
                    && let Some(note) = self.settings_page.deleted_note.take()
                {
                    self.surface_call_tagged(
                        store,
                        "settings.computer.changed",
                        "computer.notes.set",
                        note,
                    );
                }
                self.announce();
            }
            "computerAllowedRemove" => {
                let Some(app) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x)) else {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                };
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
                // Removing an app that is not allowed
                // rewrote the stored list for nothing.
                if allowed.contains(&app) {
                    allowed.retain(|entry| entry != &app);
                    self.settings_edit(store, "computer_use.allowed_apps", json!(allowed));
                }
            }
            "antigravityKey" => {
                // Bogus text read as "" and persisted
                // has_api_key false; an explicit "" still
                // removes the key flag.
                if let Some(value) = arg_str_opt(args, 0) {
                    self.settings_edit(
                        store,
                        "antigravity.has_api_key",
                        Json::Bool(!value.trim().is_empty()),
                    );
                }
            }
            _ => return None,
        }
        Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())))
    }
}
