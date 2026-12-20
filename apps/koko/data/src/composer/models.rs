//! Model/effort/permission picker rows and picks.

use super::*;

impl Koko {
    /// (kind `agent` rows first, then pane rows).
    pub fn models_value(&self) -> Value {
        let mut rows: Vec<Value> = Vec::new();
        let target = self.active_target();
        // A picked agent the provider list no longer carries
        // (removed account, stale pick) falls back to the
        // target's kind: otherwise the target's catalog rows
        // render under the dead kind and a pick would send it.
        let agent = if self.composer.model_agent.is_empty()
            || !self
                .composer
                .providers
                .iter()
                .any(|p| p.kind == self.composer.model_agent)
        {
            target.provider.kind.clone()
        } else {
            self.composer.model_agent.clone()
        };
        for status in &self.composer.providers {
            rows.push(
                shapes::ModelRow {
                    first_in_section: false,
                    key: format!("agent-{}", status.kind),
                    section: String::new(),
                    title: if status.display_name.is_empty() {
                        koko_core::composer::provider_label(&status.kind)
                    } else {
                        status.display_name.clone()
                    },
                    detail: status.unavailable_reason.clone().unwrap_or_default(),
                    selected: status.kind == agent,
                    kind: "agent".to_string(),
                    provider_kind: status.kind.clone(),
                    model_id: String::new(),
                    shortcut: String::new(),
                    favorite: false,
                }
                .to_value(),
            );
        }
        let Some(status) = self
            .composer
            .providers
            .iter()
            .find(|p| p.kind == agent)
            .or_else(|| self.status_for(&target.provider))
        else {
            return Value::list(rows);
        };
        let search = self.composer.model_search.trim().to_lowercase();
        let mut seen_sections: Vec<String> = Vec::new();
        let push_model = |rows: &mut Vec<Value>,
                          section: &str,
                          model: &koko_protocol::composer::ProviderModel,
                          shortcut: String,
                          seen: &mut Vec<String>| {
            let first_in_section = !section.is_empty() && !seen.iter().any(|s| s == section);
            if first_in_section {
                seen.push(section.to_string());
            }
            rows.push(
                shapes::ModelRow {
                    first_in_section,
                    key: format!("model-{section}-{}", model.id),
                    section: section.to_string(),
                    title: if model.display_name.is_empty() {
                        model.id.clone()
                    } else {
                        model.display_name.clone()
                    },
                    detail: model.description.clone().unwrap_or_default(),
                    selected: target.provider.kind == agent
                        && target.model.as_deref() == Some(model.id.as_str()),
                    kind: "model".to_string(),
                    provider_kind: agent.clone(),
                    model_id: model.id.clone(),
                    shortcut,
                    favorite: self
                        .composer
                        .favorites
                        .contains(&format!("{agent}:{}", model.id)),
                }
                .to_value(),
            );
        };
        if search.is_empty() {
            rows.push(
                shapes::ModelRow {
                    first_in_section: false,
                    key: "model-default".to_string(),
                    section: String::new(),
                    title: "Agent default".to_string(),
                    detail: String::new(),
                    selected: target.provider.kind == agent && target.model.is_none(),
                    kind: "default".to_string(),
                    provider_kind: agent.clone(),
                    model_id: String::new(),
                    shortcut: String::new(),
                    favorite: false,
                }
                .to_value(),
            );
            let mut shortcut_index = 1;
            let mut next_shortcut = || {
                let s = if shortcut_index <= 9 {
                    format!("Ctrl {shortcut_index}")
                } else {
                    String::new()
                };
                shortcut_index += 1;
                s
            };
            for fav in self.composer.favorites.clone() {
                if let Some(model_id) = fav.strip_prefix(&format!("{agent}:"))
                    && let Some(model) = status.models.iter().find(|m| m.id == model_id)
                {
                    let shortcut = next_shortcut();
                    push_model(&mut rows, "Favorites", model, shortcut, &mut seen_sections);
                }
            }
            for recent in self.composer.recents.clone() {
                if let Some(model_id) = recent.strip_prefix(&format!("{agent}:"))
                    && let Some(model) = status.models.iter().find(|m| m.id == model_id)
                {
                    let shortcut = next_shortcut();
                    push_model(&mut rows, "Recent", model, shortcut, &mut seen_sections);
                }
            }
            let cap = self.composer.model_cap.max(12);
            for model in status.models.iter().take(cap) {
                let shortcut = next_shortcut();
                push_model(&mut rows, "Models", model, shortcut, &mut seen_sections);
            }
            if status.models.len() > cap {
                rows.push(
                    shapes::ModelRow {
                        first_in_section: false,
                        key: "model-more".to_string(),
                        section: "Models".to_string(),
                        title: format!("Show {} more", status.models.len() - cap),
                        detail: String::new(),
                        selected: false,
                        kind: "more".to_string(),
                        provider_kind: agent.clone(),
                        model_id: String::new(),
                        shortcut: String::new(),
                        favorite: false,
                    }
                    .to_value(),
                );
            }
        } else {
            let mut matched: Vec<&koko_protocol::composer::ProviderModel> = status
                .models
                .iter()
                .filter(|m| {
                    m.display_name.to_lowercase().contains(&search)
                        || m.id.to_lowercase().contains(&search)
                })
                .collect();
            matched.truncate(150);
            let total = status
                .models
                .iter()
                .filter(|m| {
                    m.display_name.to_lowercase().contains(&search)
                        || m.id.to_lowercase().contains(&search)
                })
                .count();
            for (i, model) in matched.iter().enumerate() {
                let shortcut = if i < 9 {
                    format!("Ctrl {}", i + 1)
                } else {
                    String::new()
                };
                push_model(&mut rows, "Models", model, shortcut, &mut seen_sections);
            }
            if total > matched.len() {
                rows.push(
                    shapes::ModelRow {
                        first_in_section: false,
                        key: "model-showing".to_string(),
                        section: "Models".to_string(),
                        title: format!("Showing {} of {total}", matched.len()),
                        detail: String::new(),
                        selected: false,
                        kind: "info".to_string(),
                        provider_kind: agent.clone(),
                        model_id: String::new(),
                        shortcut: String::new(),
                        favorite: false,
                    }
                    .to_value(),
                );
            }
            rows.push(
                shapes::ModelRow {
                    first_in_section: false,
                    key: "model-custom".to_string(),
                    section: "Models".to_string(),
                    title: format!("Use \"{}\"", self.composer.model_search.trim()),
                    detail: "Custom model ID".to_string(),
                    selected: false,
                    kind: "custom".to_string(),
                    provider_kind: agent.clone(),
                    model_id: self.composer.model_search.trim().to_string(),
                    shortcut: String::new(),
                    favorite: false,
                }
                .to_value(),
            );
        }
        Value::list(rows)
    }

    /// Model pick (thread: target.set; draft: stored target).
    pub fn pick_model(&mut self, kind: &str, model_id: &str) -> Vec<String> {
        let mut frames = Vec::new();
        let provider = ProviderInstance {
            kind: kind.to_string(),
            instance: self
                .composer
                .accounts
                .iter()
                .find(|a| a.provider.kind == kind)
                .map_or_else(|| "default".to_string(), |a| a.provider.instance.clone()),
        };
        let mut target = self.active_target();
        target.provider = provider.clone();
        target.model = if model_id.is_empty() {
            None
        } else {
            Some(model_id.to_string())
        };
        if let Some(status) = self.status_for(&provider).cloned() {
            if let Some(model) =
                find_model(&status, target.model.as_deref()).or_else(|| default_model(&status))
            {
                target.effort = preserved_effort(target.effort.as_deref(), &status, model);
            }
            target.mode = clamp_permission_mode(target.mode, Some(&status));
        }
        if !model_id.is_empty() {
            let entry = format!("{kind}:{model_id}");
            self.composer.recents.retain(|r| r != &entry);
            self.composer.recents.insert(0, entry);
            self.composer.recents.truncate(8);
        }
        frames.extend(self.apply_target(target));
        self.composer.persist_dirty = true;
        frames
    }

    /// Effort pick.
    pub fn pick_effort(&mut self, level: &str) -> Vec<String> {
        let mut target = self.active_target();
        target.effort = if level.is_empty() {
            None
        } else {
            Some(level.to_string())
        };
        self.apply_target(target)
    }

    /// Permission-mode pick. Mid-turn the daemon holds the change
    /// pending until the turn ends, and re-picking the current mode
    /// cancels it; mirror that instead of showing the picked mode
    /// as already in force.
    pub fn pick_permission(&mut self, mode: PermissionMode) -> Vec<String> {
        let mut frames = Vec::new();
        if let Some(thread_id) = self.selected_id.clone() {
            let pick = permission_pick(
                self.composer.target.mode,
                self.composer.target.pending_mode,
                mode,
            );
            self.composer.target.mode = pick.effective;
            self.composer.target.pending_mode = pick.pending;
            if let Some(send) = pick.send {
                frames.extend(
                    self.link
                        .update_thread(&ThreadsUpdateParams {
                            thread_id,
                            title: None,
                            pinned: None,
                            permission_mode: Some(send),
                            keep_out_of_older: None,
                            move_out_of_older: false,
                        })
                        .send,
                );
            }
        } else {
            self.composer.draft_target.mode = mode;
            self.composer.persist_dirty = true;
        }
        frames
    }

    fn apply_target(&mut self, target: ComposerTarget) -> Vec<String> {
        let mut frames = Vec::new();
        if let Some(thread_id) = self.selected_id.clone() {
            self.composer.target = target.clone();
            frames.extend(
                self.link
                    .target_set(&ThreadTargetParams {
                        thread_id,
                        target: target.session_target(),
                        inherit_account: !target.account_override,
                    })
                    .send,
            );
        } else {
            self.composer.draft_target = target;
            self.composer.persist_dirty = true;
        }
        frames
    }

    /// Favorite toggle for one model.
    pub fn toggle_favorite(&mut self, kind: &str, model_id: &str) {
        let entry = format!("{kind}:{model_id}");
        if let Some(pos) = self.composer.favorites.iter().position(|f| f == &entry) {
            self.composer.favorites.remove(pos);
        } else {
            self.composer.favorites.push(entry);
        }
        self.composer.persist_dirty = true;
    }
}
