//! Composer surface/draft accessors and restore.

use super::*;

impl Koko {
    /// Surface key for drafts: `thread:{id}` / `project:{id}` /
    /// `project:free`.
    pub fn composer_key(&self) -> String {
        if let Some(key) = self.shell_coordinator_draft_key() {
            key
        } else if let Some(id) = &self.selected_id {
            format!("thread:{id}")
        } else if let Some(project) = &self.draft_project_id {
            format!("project:{project}")
        } else {
            "project:free".to_string()
        }
    }

    /// Project the composer acts on (thread's or draft target's).
    pub fn composer_project(&self) -> Option<String> {
        if let Some(thread) = self.selected_thread() {
            if koko_protocol::model::is_free_chat_project(&thread.project_id) {
                None
            } else {
                Some(thread.project_id.clone())
            }
        } else {
            self.draft_project_id.clone()
        }
    }

    /// The active draft (created empty on first touch).
    pub fn draft_mut(&mut self) -> &mut ComposerDraft {
        let key = self.composer_key();
        self.composer.drafts.entry(key).or_default()
    }

    /// The active draft, when one exists.
    pub fn draft(&self) -> Option<&ComposerDraft> {
        self.composer.drafts.get(&self.composer_key())
    }

    /// The active refs.
    pub fn refs(&self) -> DraftRefs {
        self.composer
            .refs
            .get(&self.composer_key())
            .cloned()
            .unwrap_or_default()
    }

    /// Whether the open thread is running a turn.
    pub fn composer_running(&self) -> bool {
        self.selected_thread().is_some_and(|t| {
            matches!(
                t.status,
                ThreadStatus::Running | ThreadStatus::AwaitingApproval
            )
        })
    }

    /// Target for the active surface. A thread whose target
    /// state has not landed (or landed blank) still names its
    /// provider on the thread row; without that fallback the
    /// model chip blanks and the effort chip hides until the
    /// target fetch settles.
    pub fn active_target(&self) -> ComposerTarget {
        if self.selected_id.is_some() {
            let mut target = self.composer.target.clone();
            if target.provider.kind.trim().is_empty()
                && let Some(thread) = self.selected_thread()
                && !thread.provider.kind.trim().is_empty()
            {
                target.provider = thread.provider.clone();
            }
            target
        } else {
            self.composer.draft_target.clone()
        }
    }

    /// Fetches the active provider's catalog once, so the model
    /// chip names the real model (ACP agents resolve per instance)
    /// without waiting for the picker.
    pub fn ensure_active_catalog(&mut self) -> Vec<String> {
        // Same offline guard as `request_pr_details`: never
        // mark a catalog requested for a call the link will
        // drop, or the model chip never resolves this session.
        if !self.link.is_live() {
            return Vec::new();
        }
        let provider = self.active_target().provider;
        // A blank kind names no provider: the link drops
        // that call, so marking it requested would wedge
        // the chip exactly like the offline case. The key
        // is canonical, as the answer fold keys it; a
        // padded spelling keyed a slot no answer fills.
        let Some(kind) = crate::canonical_id(&provider.kind) else {
            return Vec::new();
        };
        let key = format!("{kind}/{}", provider.instance.trim());
        if self.composer.catalogs.contains_key(&key) || !self.composer.catalog_requested.insert(key)
        {
            return Vec::new();
        }
        self.link
            .accounts_catalog(&provider, self.composer_project().as_deref())
            .send
    }

    /// Provider status for a kind (account catalog preferred).
    pub fn status_for(&self, provider: &ProviderInstance) -> Option<&ProviderStatus> {
        let key = format!("{}/{}", provider.kind.trim(), provider.instance.trim());
        self.composer.catalogs.get(&key).or_else(|| {
            self.composer
                .providers
                .iter()
                .find(|p| crate::same_id(&p.kind, &provider.kind))
        })
    }

    /// Pushes a whole-editor replacement to the Contract.
    pub fn restore_editor(&mut self, text: String, caret_utf16: usize) {
        self.composer.restore_text = text;
        self.composer.restore_caret = caret_utf16;
        self.composer.restore_rev += 1;
        self.composer.caret = caret_utf16;
    }

    /// Restores the editor from the active draft (surface switch).
    pub fn restore_from_draft(&mut self) {
        let text = self.draft().map_or_else(String::new, |d| d.text.clone());
        let caret = utf16_len(&text);
        self.composer.trigger = None;
        self.composer.dismissed_start = None;
        self.composer.recall_index = None;
        self.restore_editor(text, caret);
    }

    /// Skills cache key for the active surface.
    pub(super) fn skills_key(&self) -> String {
        let target = self.active_target();
        format!(
            "{}|{}|{}",
            self.composer_project().unwrap_or_default(),
            target.provider.kind,
            target.provider.instance
        )
    }

    /// Synthetic ACP skills from provider commands.
    pub(super) fn synthetic_skills(&self) -> Vec<SkillInfo> {
        let target = self.active_target();
        agent_command_skills(&self.composer.provider_commands, &target.provider.kind)
    }

    /// All skills assembly sees (catalog + synthetic).
    pub(super) fn all_skills(&self) -> Vec<SkillInfo> {
        let mut skills = self.synthetic_skills();
        skills.extend(self.composer.skills.iter().cloned());
        skills
    }
}
