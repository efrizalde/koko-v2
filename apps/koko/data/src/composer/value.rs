//! Composer view values: gate, rows, stash, pickers.

use super::*;

impl Koko {
    /// Send gate for the active surface.
    pub fn gate(&self) -> koko_core::composer::SendGate {
        let empty_draft = ComposerDraft::default();
        let draft = self.draft().unwrap_or(&empty_draft);
        let target = self.active_target();
        let status = self.status_for(&target.provider);
        let permission_unsupported = status.is_some_and(|s| {
            !s.supported_permission_modes.is_empty()
                && !s.supported_permission_modes.contains(&target.mode)
        });
        let sending = self.composer.create_pending.is_some()
            || self.selected_id.as_deref().is_some_and(|id| {
                self.pending_sends
                    .for_thread(id)
                    .iter()
                    .any(|s| matches!(s.state, PendingState::Sending))
            });
        send_gate(SendGateInputs {
            secret_pending: self.requests_secret_pending(),
            connected: self.link.is_live(),
            read_only: false,
            sending,
            uploading: draft
                .attachments
                .iter()
                .filter(|a| matches!(a.state, koko_core::composer::AttachmentState::Uploading))
                .count(),
            stale: draft
                .attachments
                .iter()
                .any(|a| matches!(a.state, koko_core::composer::AttachmentState::Stale)),
            empty: draft.is_empty(),
            allow_empty: false,
            permission_unsupported,
            external_reason: None,
        })
    }

    /// Placeholder for the active surface.
    fn placeholder(&self) -> String {
        if let Some(placeholder) = self.requests_placeholder() {
            return placeholder.to_string();
        }
        if self.shell_coordinator_draft_key().is_some() {
            return "Describe the outcome, constraints, and what success looks like".to_string();
        }
        if let Some(thread) = self.selected_thread() {
            if self.transcript.as_ref().is_some_and(|s| {
                s.blocks.iter().any(|b| match b {
                    crate::Block::Approval { decision, .. } => decision.is_none(),
                    _ => false,
                })
            }) {
                return "Resolve this approval request to continue".to_string();
            }
            if self.composer_running() {
                return "Ask for follow-up changes".to_string();
            }
            if thread.coordinator_project_id.is_some() {
                let name = self
                    .projects
                    .iter()
                    .find(|p| p.id == thread.project_id)
                    .map_or_else(|| "this project".to_string(), |p| p.name.clone());
                return format!("What should we work on in {name}?");
            }
        }
        "Ask anything, @ to mention, $ skills, or / commands".to_string()
    }

    /// Model chip label: ACP chips lead with the agent name
    /// (`Echo Echo small`); otherwise the resolved model's
    /// display name, falling back to the provider name when no
    /// model resolves (`Claude Code`).
    pub fn model_label(&self) -> String {
        let target = self.active_target();
        if let Some(status) = self.status_for(&target.provider) {
            if let Some(model) =
                koko_core::composer::resolved_model(status, target.model.as_deref())
                && !model.display_name.is_empty()
            {
                if target.provider.kind == "acp" && !status.display_name.is_empty() {
                    return format!("{} {}", status.display_name, model.display_name);
                }
                return model.display_name.clone();
            }
            if !status.display_name.is_empty() && target.model.is_none() {
                return status.display_name.clone();
            }
        }
        target
            .model
            .clone()
            .unwrap_or_else(|| koko_core::composer::provider_label(&target.provider.kind))
    }

    /// Effort chip label + levels + index.
    fn effort_state(&self) -> (String, Vec<String>, usize) {
        let target = self.active_target();
        let Some(status) = self.status_for(&target.provider) else {
            return (
                target
                    .effort
                    .as_deref()
                    .map_or_else(|| "Default".to_string(), effort_label),
                Vec::new(),
                0,
            );
        };
        let model = koko_core::composer::resolved_model(status, target.model.as_deref());
        let levels = effort_options(status, model, target.model.as_deref());
        let current = target
            .effort
            .clone()
            .or_else(|| model.and_then(|m| m.default_effort.clone()));
        let index = current
            .as_deref()
            .and_then(|c| levels.iter().position(|l| l == c))
            .unwrap_or(0);
        (
            current
                .as_deref()
                .map_or_else(|| "Default".to_string(), effort_label),
            levels,
            index,
        )
    }

    /// Context-ring popover rows.
    pub fn context_rows_value(&self) -> Value {
        let usage = &self.composer.usage;
        let mut rows: Vec<Value> = Vec::new();
        let mut push = |label: &str, value: String, percent: f64, has_percent: bool| {
            rows.push(
                shapes::ContextRow {
                    key: format!("ctx-{}-{label}", rows.len()),
                    label: label.to_string(),
                    value,
                    percent,
                    has_percent,
                }
                .to_value(),
            );
        };
        if let Some(cache) = &usage.prompt_cache {
            let label = if cache.expires_at.is_some() || cache.ttl_seconds.is_some() {
                "Prompt cache warm"
            } else {
                "Prompt cache"
            };
            let value = if cache.estimated {
                "estimated".to_string()
            } else {
                String::new()
            };
            push(label, value, 0.0, false);
        }
        if let (Some(context), Some(percent)) = (&usage.context, usage.context_percent()) {
            push(
                "Context",
                format!(
                    "{} of {} tokens",
                    compact_tokens(context.used_tokens),
                    compact_tokens(context.window_tokens)
                ),
                percent.round(),
                true,
            );
        }
        for limit in &usage.limits {
            // `resets_at` is unix seconds; `epoch_time` takes ms.
            let reset = limit
                .resets_at
                .map(|r| format!("resets {}", epoch_time(r.saturating_mul(1000))))
                .unwrap_or_default();
            push(&limit.name, reset, limit.used_percent.round(), true);
        }
        push(
            "Context can decrease after compaction.",
            String::new(),
            0.0,
            false,
        );
        Value::list(rows)
    }

    /// The composer resource value.
    pub fn composer_value(&self) -> Value {
        let gate = self.gate();
        let target = self.active_target();
        let (effort_label_text, levels, effort_index) = self.effort_state();
        let empty_draft = ComposerDraft::default();
        let draft = self.draft().unwrap_or(&empty_draft);
        let refs = self.refs();
        let decorations = token_ranges_utf16(&draft.text, draft, &refs, &self.all_skills())
            .iter()
            .map(|(start, end, kind)| {
                let name = match kind {
                    koko_core::composer::TokenKind::File => "file",
                    koko_core::composer::TokenKind::Thread => "thread",
                    koko_core::composer::TokenKind::Skill => "skill",
                    koko_core::composer::TokenKind::Mention => "mention",
                    koko_core::composer::TokenKind::Plugin => "mention",
                    koko_core::composer::TokenKind::Attachment => "attachment",
                };
                format!("{start},{end},{name}")
            })
            .collect::<Vec<_>>()
            .join(";");
        let budget_line = if draft.attachments.is_empty() {
            String::new()
        } else {
            format!(
                "Attachments {}/{} · {}/{} MB",
                draft.attachments.len(),
                koko_core::composer::MAX_ATTACHMENTS,
                draft.attachment_bytes() / (1024 * 1024),
                koko_core::composer::MAX_ATTACHMENT_BYTES / (1024 * 1024)
            )
        };
        let permission_tone = match target.mode {
            PermissionMode::Auto => "auto",
            PermissionMode::FullAccess => "full",
            _ => "normal",
        };
        let status = self.status_for(&target.provider);
        let permission_unsupported = status.is_some_and(|s| {
            !s.supported_permission_modes.is_empty()
                && !s.supported_permission_modes.contains(&target.mode)
        });
        let percent = self.composer.usage.context_percent().unwrap_or(-1.0);
        shapes::ComposerState {
            restore_text: self.composer.restore_text.clone(),
            restore_caret: self.composer.restore_caret as f64,
            restore_rev: self.composer.restore_rev as f64,
            attach_rev: self.composer.attach_rev as f64,
            placeholder: self.placeholder(),
            send_enabled: gate.enabled,
            send_reason: gate.reason.unwrap_or_default(),
            sending: self.composer.create_pending.is_some(),
            running: self.composer_running(),
            can_steer: can_steer(&target.provider.kind),
            feedback: self.composer.feedback.clone(),
            decorations,
            budget_line,
            completion_open: self.composer.trigger.is_some(),
            completion_empty: self.completion_empty(),
            at_filter: match self.composer.at_filter.or(self
                .composer
                .trigger
                .as_ref()
                .and_then(|t| t.at_filter))
            {
                Some(AtFilter::Threads) => "threads",
                Some(AtFilter::Files) => "files",
                Some(AtFilter::Plugins) => "plugins",
                _ => "all",
            }
            .to_string(),
            show_at_chips: self.composer_project().is_some()
                && matches!(
                    self.composer.trigger.as_ref().map(|t| t.kind),
                    Some(TriggerKind::Mention)
                ),
            model_label: self.model_label(),
            provider_kind: target.provider.kind.clone(),
            model_search_placeholder: self.model_search_placeholder(),
            effort_label: effort_label_text,
            effort_levels: levels.join(","),
            effort_index: effort_index as f64,
            permission_label: if permission_unsupported {
                "Choose permissions".to_string()
            } else {
                permission_mode_label(target.mode).to_string()
            },
            permission_mode: target.mode.as_str().to_string(),
            permission_tone: permission_tone.to_string(),
            context_percent: percent,
            context_tone: match self.composer.usage.tone() {
                koko_core::composer::RingTone::Critical => "critical",
                koko_core::composer::RingTone::Warning => "warning",
                koko_core::composer::RingTone::Normal => "normal",
            }
            .to_string(),
            has_context: self.selected_id.is_some() && self.composer.usage.has_data(),
            branch_label: self
                .composer
                .base_branch
                .clone()
                .unwrap_or_else(|| self.composer.branch_current.clone()),
            checkout_label: if self.composer.use_worktree {
                "Worktree".to_string()
            } else {
                "Checkout".to_string()
            },
            is_draft: self.selected_id.is_none(),
            queue_count: self.composer.queue.items.len() as f64,
            workspace_line: self.composer.workspace_line.clone(),
            editing_queue: self.composer.queue.editing.is_some(),
            stash_open: self.composer.stash_open,
            stash_count: self.composer.stash.len() as f64,
            stash_label: koko_core::composer::stash_list_label(self.composer.stash.len()),
        }
        .to_value()
    }

    /// Stash rows resource value (newest first).
    pub fn stash_rows_value(&self) -> Value {
        Value::list(
            self.composer
                .stash
                .list()
                .iter()
                .map(|entry| {
                    shapes::StashRow {
                        id: entry.id.clone(),
                        preview: entry.preview(),
                        at: entry.at.clone(),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Stashes the active draft and clears the composer.
    pub fn stash_prompt(&mut self, store: &mut Store) {
        let key = self.composer_key();
        let draft = self.draft().cloned().unwrap_or_default();
        if draft.is_empty() {
            self.composer.feedback = koko_core::composer::stash_empty_feedback("Ctrl+Shift+S");
            return;
        }
        let refs = self.refs();
        let id = self.next_id(store);
        let at = iso_now(store);
        match self.composer.stash.stash_draft(
            id,
            at,
            &draft,
            &refs,
            self.selected_id.clone(),
            String::new(),
        ) {
            Ok((cleared, cleared_refs)) => {
                self.composer.drafts.insert(key.clone(), cleared);
                self.composer.refs.insert(key, cleared_refs);
                self.composer.feedback = koko_core::composer::STASHED_FEEDBACK.to_string();
                self.composer.persist_dirty = true;
                self.restore_from_draft();
            }
            Err(error) => {
                self.composer.feedback = error.to_string();
            }
        }
    }

    /// Restores one stash entry into the active composer.
    pub fn stash_restore(&mut self, store: &mut Store, id: &str) {
        let key = self.composer_key();
        let current = self.draft().cloned().unwrap_or_default();
        let current_refs = self.refs();
        let context = koko_core::composer::StashRestoreContext {
            thread_id: self.selected_id.clone(),
            machine: String::new(),
            auto_id: self.next_id(store),
            at: iso_now(store),
        };
        if let Some((draft, refs, _)) =
            self.composer
                .stash
                .restore(id, &current, &current_refs, context)
        {
            self.composer.drafts.insert(key.clone(), draft);
            self.composer.refs.insert(key, refs);
            self.composer.feedback = koko_core::composer::STASH_RESTORED_FEEDBACK.to_string();
            self.composer.persist_dirty = true;
            if self.composer.stash.is_empty() {
                self.composer.stash_open = false;
            }
            self.restore_from_draft();
        }
    }

    /// Completion rows resource value.
    pub fn completion_value(&self) -> Value {
        let items = self.completion_items();
        Value::list(
            items
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    shapes::CompletionRow {
                        key: format!("completion-{index}"),
                        section: item.section.clone(),
                        first_in_section: index == 0 || items[index - 1].section != item.section,
                        title: item.title.clone(),
                        detail: item.detail.clone(),
                        trailing: item.trailing.clone(),
                        icon: item.icon.to_string(),
                        attached: item.attached,
                        index: index as f64,
                        glyph: completion_glyph(
                            self.settings_panel.icons.selected(),
                            item.icon,
                            &item.title,
                        ),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Attachment tiles resource value.
    pub fn attachments_value(&self) -> Value {
        let empty_draft = ComposerDraft::default();
        let draft = self.draft().unwrap_or(&empty_draft);
        Value::list(
            draft
                .attachments
                .iter()
                .map(|a| {
                    let (state, detail) = match &a.state {
                        koko_core::composer::AttachmentState::Uploading => {
                            ("uploading", "Uploading…".to_string())
                        }
                        koko_core::composer::AttachmentState::Ready => {
                            ("ready", size_label(a.size))
                        }
                        koko_core::composer::AttachmentState::Stale => {
                            ("stale", "expired · re-attach".to_string())
                        }
                        koko_core::composer::AttachmentState::Failed(message) => {
                            ("failed", message.clone())
                        }
                    };
                    let image = if a.is_image() {
                        a.asset_id
                            .as_deref()
                            .and_then(|id| self.resolve_image(&format!("asset:{id}")))
                            .unwrap_or_default()
                    } else {
                        String::new()
                    };
                    shapes::AttachmentRow {
                        label: a.label.clone(),
                        // Chip title: pasted content reads as pasted,
                        // not as its synthetic storage file name.
                        name: a.chip_title().to_string(),
                        state: state.to_string(),
                        detail,
                        image,
                        is_image: a.is_image(),
                        icon: self.row_icon(&a.name, RowEntry::File),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Queue tray resource value.
    pub fn queue_value(&self) -> Value {
        Value::list(
            self.composer
                .queue
                .items
                .iter()
                .map(|item| {
                    shapes::QueueRow {
                        id: item.id.clone(),
                        text: QueueState::item_text(item),
                        editing: self.composer.queue.editing.as_deref() == Some(item.id.as_str()),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Quote chips resource value.
    pub fn quotes_value(&self) -> Value {
        let empty_draft = ComposerDraft::default();
        let draft = self.draft().unwrap_or(&empty_draft);
        Value::list(
            draft
                .quotes
                .iter()
                .enumerate()
                .map(|(index, quote)| {
                    shapes::QuoteRow {
                        key: format!("quote-{index}"),
                        preview: quote.preview(),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Permission menu rows.
    pub fn permissions_value(&self) -> Value {
        let target = self.active_target();
        let status = self.status_for(&target.provider);
        let modes = [
            (
                PermissionMode::Supervised,
                "Always ask before editing files or running commands",
            ),
            (
                PermissionMode::AcceptEdits,
                "Edit files freely, ask before running commands",
            ),
            (
                PermissionMode::Auto,
                "Only ask for actions detected as potentially unsafe",
            ),
            (
                PermissionMode::FullAccess,
                "Unrestricted access to the internet and any file on your computer",
            ),
        ];
        Value::list(
            modes
                .iter()
                .map(|(mode, detail)| {
                    let disabled = status.is_some_and(|s| {
                        !s.supported_permission_modes.is_empty()
                            && !s.supported_permission_modes.contains(mode)
                    });
                    let detail = if target.pending_mode == Some(*mode) {
                        format!(
                            "{detail} \u{00b7} applies when this turn ends"
                        )
                    } else if target.mode == *mode && target.pending_mode.is_some() {
                        format!(
                            "{detail} \u{00b7} current mode \u{2014} pick to cancel the pending change"
                        )
                    } else {
                        detail.to_string()
                    };
                    shapes::PermissionRow {
                        mode: mode.as_str().to_string(),
                        label: permission_mode_label(*mode).to_string(),
                        detail,
                        selected: target.mode == *mode,
                        disabled,
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Branch rows for the draft checkout chip.
    pub fn branches_value(&self) -> Value {
        Value::list(
            self.composer
                .branches
                .iter()
                .map(|b| {
                    shapes::BranchRow {
                        name: b.name.clone(),
                        current: self.composer.base_branch.as_deref() == Some(b.name.as_str())
                            || (self.composer.base_branch.is_none()
                                && self.composer.branch_current == b.name),
                    }
                    .to_value()
                })
                .collect(),
        )
    }
}
