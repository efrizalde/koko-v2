//! Completion trigger refresh and candidate rows.

use super::*;

impl Koko {
    /// Recomputes the trigger and fires the searches it needs.
    pub fn refresh_completion(&mut self) -> Vec<String> {
        let mut frames = Vec::new();
        if !self.link.is_live() {
            self.composer.trigger = None;
            return frames;
        }
        let text = self.draft().map_or_else(String::new, |d| d.text.clone());
        let caret = self.composer.caret.min(utf16_len(&text));
        let trigger = detect_trigger(&text, caret);
        let trigger = match trigger {
            Some(t) if self.composer.dismissed_start == Some(t.start_utf16) => None,
            other => other,
        };
        if trigger.is_none() {
            self.composer.dismissed_start = None;
            self.composer.at_filter = None;
        }
        self.composer.trigger = trigger.clone();
        let Some(trigger) = trigger else {
            return frames;
        };
        let project = self.composer_project();
        match trigger.kind {
            TriggerKind::Mention => {
                if let Some(project_id) = &project {
                    if self.composer.files_query.as_deref() != Some(trigger.query.as_str()) {
                        self.composer.files_query = Some(trigger.query.clone());
                        self.composer.files_loading = true;
                        let out = self.link.files_search(
                            project_id,
                            &trigger.query,
                            self.selected_id.as_deref(),
                        );
                        frames.extend(out.send);
                    }
                    if trigger.query.is_empty() {
                        self.composer.mention_threads = self.recent_candidates();
                        self.composer.mention_query = Some(String::new());
                        self.composer.mention_loading = false;
                    } else if self.composer.mention_query.as_deref() != Some(trigger.query.as_str())
                    {
                        self.composer.mention_query = Some(trigger.query.clone());
                        self.composer.mention_loading = true;
                        let out = self.link.search_threads_scoped(project_id, &trigger.query);
                        frames.extend(out.send);
                    }
                } else {
                    self.composer.mention_threads = self.recent_candidates();
                }
                frames.extend(self.ensure_skills());
            }
            TriggerKind::Skill | TriggerKind::Command => {
                frames.extend(self.ensure_skills());
            }
        }
        frames
    }

    /// Loads skills when the cache key moved.
    fn ensure_skills(&mut self) -> Vec<String> {
        let mut frames = Vec::new();
        let key = self.skills_key();
        if self.composer.skills_key.as_deref() == Some(key.as_str()) {
            return frames;
        }
        self.composer.skills_key = Some(key.clone());
        self.composer.skills_loading = true;
        let target = self.active_target();
        let params = koko_protocol::composer::SkillsListParams {
            instance: Some(target.provider.instance.clone()),
            project_id: self
                .composer_project()
                .unwrap_or_else(|| koko_protocol::model::FREE_CHAT_PROJECT_ID.to_string()),
            provider: target.provider.kind,
            include_other_agents: true,
        };
        let out = self.link.skills_list(&key, &params);
        frames.extend(out.send);
        frames
    }

    /// Recent threads as @ candidates (empty query).
    fn recent_candidates(&self) -> Vec<koko_core::composer::ThreadCandidate> {
        let project = self.composer_project();
        let mut threads: Vec<&koko_protocol::model::ThreadSummary> = self
            .threads
            .iter()
            .filter(|t| {
                t.status != ThreadStatus::Archived
                    && !t.is_child()
                    && self.selected_id.as_deref() != Some(t.id.as_str())
            })
            .collect();
        threads.sort_by(|a, b| {
            let a_same = project.as_deref() == Some(a.project_id.as_str());
            let b_same = project.as_deref() == Some(b.project_id.as_str());
            b_same
                .cmp(&a_same)
                .then_with(|| b.updated_at.cmp(&a.updated_at))
        });
        threads.iter().take(12).map(|t| self.candidate(t)).collect()
    }

    pub(super) fn candidate(
        &self,
        t: &koko_protocol::model::ThreadSummary,
    ) -> koko_core::composer::ThreadCandidate {
        koko_core::composer::ThreadCandidate {
            thread_id: t.id.clone(),
            title: if t.title.is_empty() {
                "Untitled".to_string()
            } else {
                t.title.clone()
            },
            snippet: t.latest_reply_preview.clone().unwrap_or_default(),
            project_id: if koko_protocol::model::is_free_chat_project(&t.project_id) {
                None
            } else {
                Some(t.project_id.clone())
            },
            project_name: self
                .projects
                .iter()
                .find(|p| p.id == t.project_id)
                .map_or_else(|| "Free chat".to_string(), |p| p.name.clone()),
        }
    }

    /// Current completion rows (core-computed).
    pub fn completion_items(&self) -> Vec<CompletionItem> {
        let Some(trigger) = &self.composer.trigger else {
            return Vec::new();
        };
        let empty_draft = ComposerDraft::default();
        let draft = self.draft().unwrap_or(&empty_draft);
        let refs = self.refs();
        match trigger.kind {
            TriggerKind::Mention => {
                let filter = self
                    .composer
                    .at_filter
                    .or(trigger.at_filter)
                    .unwrap_or(AtFilter::All);
                mention_items(
                    &trigger.query,
                    filter,
                    &self.composer.files,
                    &self.composer.mention_threads,
                    &self.composer.skills,
                    draft,
                    &refs,
                )
            }
            TriggerKind::Skill => skill_items(
                &trigger.query,
                &self.composer.skills,
                &self.synthetic_skills(),
            ),
            TriggerKind::Command => {
                let target = self.active_target();
                let thread = self.selected_thread();
                let session = if thread.is_some_and(|t| t.provider_session_id.is_some()) {
                    ProviderSession::Present
                } else {
                    ProviderSession::Absent
                };
                let ctx = CommandContext {
                    draft: self.selected_id.is_none(),
                    free_chat: self.composer_project().is_none(),
                    can_compact: can_compact(&target.provider.kind, session),
                    can_clear: self
                        .link
                        .info
                        .as_ref()
                        .is_some_and(|i| i.features.iter().any(|f| f == "session.clear.v1"))
                        && thread.is_some_and(|t| !t.is_child()),
                };
                command_items(
                    &trigger.query,
                    ctx,
                    &self.composer.provider_commands,
                    &target.provider.kind,
                    &self.composer.skills,
                    &self.synthetic_skills(),
                    if trigger.skills_only {
                        CommandScope::SkillsOnly
                    } else {
                        CommandScope::All
                    },
                )
            }
        }
    }

    /// Empty/loading copy for the completion popover.
    pub(super) fn completion_empty(&self) -> String {
        let Some(trigger) = &self.composer.trigger else {
            return String::new();
        };
        if !self.completion_items().is_empty() {
            return String::new();
        }
        match trigger.kind {
            TriggerKind::Skill => {
                if self.composer.skills_loading {
                    "Loading agent skills…".to_string()
                } else {
                    "No matching skills".to_string()
                }
            }
            TriggerKind::Mention => {
                if self.composer.files_loading || self.composer.mention_loading {
                    "Searching…".to_string()
                } else {
                    match self.composer.at_filter.or(trigger.at_filter) {
                        Some(AtFilter::Files) => "No matching files".to_string(),
                        Some(AtFilter::Threads) => "No matching threads".to_string(),
                        Some(AtFilter::Plugins) => "No matching plugins".to_string(),
                        _ => "No matches".to_string(),
                    }
                }
            }
            TriggerKind::Command => {
                if self.composer.skills_loading {
                    "Loading agent skills…".to_string()
                } else {
                    "No matching commands".to_string()
                }
            }
        }
    }
}
