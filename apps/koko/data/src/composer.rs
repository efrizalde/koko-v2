//! Composer state for the shell (M4): drafts, completion,
//! send/queue/steer delivery, pickers, attachments, usage.
//!
//! The Contract owns the editor text (instant typing); this
//! module mirrors it through `composerEdit` and pushes whole
//! replacements back through a restore revision (send-clear,
//! token picks, draft switches, recall, failed-send Edit).

use std::collections::{BTreeSet, HashMap, VecDeque};

use exact_data_seam::{Answer, DataError, Outcome, Request, Store, Value};
use koko_core::composer::{
    AtFilter, CommandContext, CompletionAction, CompletionItem, ComposerDraft, ComposerTarget,
    Delivery, DraftAttachment, DraftRefs, LARGE_PASTE_BYTES, LocalCommand, MentionRef, PendingSend,
    PendingState, QueueState, SendGateInputs, ThreadRef, Trigger, TriggerKind, UsageProjection,
    agent_command_skills, assemble_parts, can_compact, can_steer, clamp_permission_mode,
    command_items, default_model, delivery_for, detect_trigger, draft_from_parts, effort_label,
    effort_options, find_model, insert_token, mention_items, mention_token, next_attachment_label,
    permission_mode_label, permission_pick, preserved_effort, recall_history, remove_token,
    send_gate, skill_items, thread_token, token_ranges_utf16, utf16_len,
};
use koko_protocol::composer::{
    BranchInfo, PermissionMode, ProviderCommand, ProviderStatus, QueuedMessage, SkillInfo,
    ThreadTargetParams, ThreadsCreateParams, ThreadsUpdateParams,
};
use koko_protocol::model::{ProviderInstance, ThreadStatus};
use koko_protocol::transcript::{ContentPart, UserMessage};
use serde_json::json;

use crate::shapes::{self, ContractValue};
use crate::{Koko, arg_f64, arg_str};

/// App-storage file holding persisted drafts + picker memory.
pub const COMPOSER_STATE_PATH: &str = "app:/data/composer.json";
/// Cap on persisted drafts (reference store cap).
const MAX_DRAFTS: usize = 100;

/// One in-flight attachment pipeline step.
#[derive(Debug, Clone)]
pub struct UploadJob {
    /// Draft key owning the attachment.
    pub key: String,
    /// Attachment label.
    pub label: String,
    /// Stage: 0 = copy into app data, 1 = upload bytes,
    /// 2 = write pasted text file.
    pub stage: u8,
    /// Source path (`doc:` pick or app path).
    pub source: String,
    /// App-local copy path once copied.
    pub local_path: String,
    /// Pasted text for stage 2.
    pub text: String,
}

/// A draft send awaiting `threads.create`.
#[derive(Debug, Clone)]
pub struct CreatePending {
    /// Client-chosen thread id.
    pub thread_id: String,
    /// Client message id.
    pub message_id: String,
    /// Parts sent (restores the draft on failure).
    pub parts: Vec<ContentPart>,
}

/// Current time as an ISO 8601 UTC string (stash timestamps).
fn iso_now(store: &Store) -> String {
    let ms = crate::host::unix_ms(store) as i64;
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let day_secs = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        day_secs / 3600,
        (day_secs % 3600) / 60,
        day_secs % 60
    )
}

/// Gregorian calendar date for a day count since 1970-01-01.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// All composer-side state.
#[derive(Debug, Default)]
pub struct ComposerUi {
    /// Drafts by surface key.
    pub drafts: HashMap<String, ComposerDraft>,
    /// Picker-backed token references by surface key.
    pub refs: HashMap<String, DraftRefs>,
    /// Caret (UTF-16) in the active editor.
    pub caret: usize,
    /// Active completion trigger.
    pub trigger: Option<Trigger>,
    /// Trigger start dismissed with Escape.
    pub dismissed_start: Option<usize>,
    /// `@` filter override from the chips.
    pub at_filter: Option<AtFilter>,
    /// Latest file-search results.
    pub files: Vec<String>,
    /// Query the file results answer.
    pub files_query: String,
    /// File search in flight.
    pub files_loading: bool,
    /// Latest mention-thread candidates.
    pub mention_threads: Vec<koko_core::composer::ThreadCandidate>,
    /// Query the mention results answer.
    pub mention_query: String,
    /// Mention search in flight.
    pub mention_loading: bool,
    /// Skills for the current project/provider.
    pub skills: Vec<SkillInfo>,
    /// Key the skills answer.
    pub skills_key: String,
    /// Skills load in flight.
    pub skills_loading: bool,
    /// Provider statuses + catalogs.
    pub providers: Vec<ProviderStatus>,
    /// Per-account catalogs (`kind/instance`).
    pub catalogs: HashMap<String, ProviderStatus>,
    /// Catalog fetches already requested (`kind/instance`).
    pub catalog_requested: std::collections::HashSet<String>,
    /// Configured accounts.
    pub accounts: Vec<koko_protocol::composer::AccountSummary>,
    /// Next-message target for the active surface.
    pub target: ComposerTarget,
    /// Draft-surface target (persisted).
    pub draft_target: ComposerTarget,
    /// Provider commands for the open thread.
    pub provider_commands: Vec<ProviderCommand>,
    /// Context-ring projection.
    pub usage: UsageProjection,
    /// Follow-up queue for the open thread.
    pub queue: QueueState,
    /// Composer feedback line (call failures, refusals).
    pub feedback: String,
    /// Whole-editor replacement for the Contract to apply.
    pub restore_text: String,
    /// Caret after a restore.
    pub restore_caret: usize,
    /// Restore revision (bumps on every replacement).
    pub restore_rev: u64,
    /// Bumps when the shell should open the file picker.
    pub attach_rev: u64,
    /// Branches for the draft project.
    pub branches: Vec<BranchInfo>,
    /// Current branch name.
    pub branch_current: String,
    /// Chosen base branch (None = current).
    pub base_branch: Option<String>,
    /// Draft creates a worktree.
    pub use_worktree: bool,
    /// Favorite models (`kind:model`).
    pub favorites: Vec<String>,
    /// Recent models (`kind:model`, newest first).
    pub recents: Vec<String>,
    /// Model-picker search text.
    pub model_search: String,
    /// Model-picker agent (provider kind).
    pub model_agent: String,
    /// Model-picker catalog cap (Show more).
    pub model_cap: usize,
    /// Persisted state loaded.
    pub loaded: bool,
    /// Persist pending.
    pub persist_dirty: bool,
    /// Last persist (monotonic ms).
    pub last_persist_ms: f64,
    /// Upload pipeline.
    pub uploads: VecDeque<UploadJob>,
    /// Upload currently in flight.
    pub upload_in_flight: Option<UploadJob>,
    /// Draft create in flight.
    pub create_pending: Option<CreatePending>,
    /// Recall cursor (index into history from the end).
    pub recall_index: Option<usize>,
    /// Draft text saved when recall began.
    pub recall_saved: String,
    /// Worktree seeding progress line.
    pub workspace_line: String,
    /// Stashed prompts (persisted).
    pub stash: koko_core::composer::PromptStash,
    /// The stash list is open.
    pub stash_open: bool,
}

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

    /// Target for the active surface.
    pub fn active_target(&self) -> ComposerTarget {
        if self.selected_id.is_some() {
            self.composer.target.clone()
        } else {
            self.composer.draft_target.clone()
        }
    }

    /// Fetches the active provider's catalog once, so the model
    /// chip names the real model (ACP agents resolve per instance)
    /// without waiting for the picker.
    pub fn ensure_active_catalog(&mut self) -> Vec<String> {
        let provider = self.active_target().provider;
        let key = format!("{}/{}", provider.kind, provider.instance);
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
        let key = format!("{}/{}", provider.kind, provider.instance);
        self.composer.catalogs.get(&key).or_else(|| {
            self.composer
                .providers
                .iter()
                .find(|p| p.kind == provider.kind)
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
    fn skills_key(&self) -> String {
        let target = self.active_target();
        format!(
            "{}|{}|{}",
            self.composer_project().unwrap_or_default(),
            target.provider.kind,
            target.provider.instance
        )
    }

    /// Synthetic ACP skills from provider commands.
    fn synthetic_skills(&self) -> Vec<SkillInfo> {
        let target = self.active_target();
        agent_command_skills(&self.composer.provider_commands, &target.provider.kind)
    }

    /// All skills assembly sees (catalog + synthetic).
    fn all_skills(&self) -> Vec<SkillInfo> {
        let mut skills = self.synthetic_skills();
        skills.extend(self.composer.skills.iter().cloned());
        skills
    }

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
                    if self.composer.files_query != trigger.query {
                        self.composer.files_query = trigger.query.clone();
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
                        self.composer.mention_query = String::new();
                        self.composer.mention_loading = false;
                    } else if self.composer.mention_query != trigger.query {
                        self.composer.mention_query = trigger.query.clone();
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
        if self.composer.skills_key == key {
            return frames;
        }
        self.composer.skills_key = key.clone();
        self.composer.skills_loading = true;
        let target = self.active_target();
        let params = koko_protocol::composer::SkillsListParams {
            instance: Some(target.provider.instance.clone()),
            project_id: self
                .composer_project()
                .unwrap_or_else(|| koko_protocol::model::FREE_CHAT_PROJECT_ID.to_string()),
            provider: target.provider.kind.clone(),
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

    fn candidate(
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
        let draft = self.draft().cloned().unwrap_or_default();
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
                    &draft,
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
                let has_session = thread.is_some_and(|t| t.provider_session_id.is_some());
                let ctx = CommandContext {
                    draft: self.selected_id.is_none(),
                    free_chat: self.composer_project().is_none(),
                    can_compact: can_compact(&target.provider.kind, has_session),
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
                    trigger.skills_only,
                )
            }
        }
    }

    /// Empty/loading copy for the completion popover.
    fn completion_empty(&self) -> String {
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

    /// Send gate for the active surface.
    pub fn gate(&self) -> koko_core::composer::SendGate {
        let draft = self.draft().cloned().unwrap_or_default();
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
            let reset = limit
                .resets_at
                .map(|r| format!("resets {}", epoch_time(r)))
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
        let draft = self.draft().cloned().unwrap_or_default();
        let refs = self.refs();
        let decorations = token_ranges_utf16(&draft.text, &draft, &refs, &self.all_skills())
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
        let draft = self.draft().cloned().unwrap_or_default();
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
                        icon: self.row_icon(&a.name, false),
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
        let draft = self.draft().cloned().unwrap_or_default();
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

    /// Model-picker rows: agent rail + model pane in one list
    /// (kind `agent` rows first, then pane rows).
    pub fn models_value(&self) -> Value {
        let mut rows: Vec<Value> = Vec::new();
        let target = self.active_target();
        let agent = if self.composer.model_agent.is_empty() {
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

    /// Applies a completion pick.
    pub fn composer_pick(&mut self, store: &mut Store, index: usize) -> Vec<String> {
        let mut frames = Vec::new();
        let items = self.completion_items();
        let Some(item) = items.get(index).cloned() else {
            return frames;
        };
        let Some(trigger) = self.composer.trigger.clone() else {
            return frames;
        };
        let key = self.composer_key();
        let text = self.draft().map_or_else(String::new, |d| d.text.clone());
        let caret = self.composer.caret;
        match &item.action {
            CompletionAction::File { path } => {
                self.composer
                    .refs
                    .entry(key.clone())
                    .or_default()
                    .file_paths
                    .insert(path.clone());
                let (new_text, new_caret) =
                    insert_token(&text, &trigger, caret, &format!("@{path}"));
                self.set_draft_text(&key, new_text, new_caret);
            }
            CompletionAction::Thread {
                thread_id,
                title,
                project_id,
                project_name,
            } => {
                let refs = self.composer.refs.entry(key.clone()).or_default();
                let taken: BTreeSet<String> = refs
                    .thread_refs
                    .iter()
                    .filter(|r| r.thread_id != *thread_id)
                    .map(|r| r.token.clone())
                    .collect();
                let token = thread_token(title, Some(project_name), &taken);
                refs.thread_refs.retain(|r| r.thread_id != *thread_id);
                refs.thread_refs.push(ThreadRef {
                    token: token.clone(),
                    thread_id: thread_id.clone(),
                    title: title.clone(),
                    project_id: project_id.clone(),
                });
                let (new_text, new_caret) = insert_token(&text, &trigger, caret, &token);
                self.set_draft_text(&key, new_text, new_caret);
            }
            CompletionAction::Skill { name, .. } => {
                let (new_text, new_caret) =
                    insert_token(&text, &trigger, caret, &format!("${name}"));
                self.set_draft_text(&key, new_text, new_caret);
            }
            CompletionAction::Plugin {
                name,
                path,
                display_name,
            } => {
                let refs = self.composer.refs.entry(key.clone()).or_default();
                let taken: BTreeSet<String> = refs
                    .mention_refs
                    .iter()
                    .filter(|r| r.path != *path)
                    .map(|r| r.token.clone())
                    .collect();
                let label = display_name.as_deref().unwrap_or(name);
                let token = mention_token(label, &taken);
                refs.mention_refs.retain(|r| r.path != *path);
                refs.mention_refs.push(MentionRef {
                    token: token.clone(),
                    name: name.clone(),
                    path: path.clone(),
                    display_name: display_name.clone(),
                });
                let (new_text, new_caret) = insert_token(&text, &trigger, caret, &token);
                self.set_draft_text(&key, new_text, new_caret);
            }
            CompletionAction::Attachment { label } => {
                let (new_text, new_caret) =
                    insert_token(&text, &trigger, caret, &format!("@{label}"));
                self.set_draft_text(&key, new_text, new_caret);
            }
            CompletionAction::NativeCommand { invocation } => {
                let (new_text, new_caret) =
                    insert_token(&text, &trigger, caret, &format!("/{invocation}"));
                self.set_draft_text(&key, new_text, new_caret);
            }
            CompletionAction::RemoveToken { token } => {
                let new_text = remove_token(&text, token);
                let new_caret = utf16_len(&new_text);
                self.set_draft_text(&key, new_text, new_caret);
            }
            CompletionAction::LocalCommand(cmd) => {
                // Delete the trigger text, then run the handler.
                let byte_start = koko_core::composer::utf16_to_byte(&text, trigger.start_utf16);
                let byte_caret = koko_core::composer::utf16_to_byte(&text, caret);
                let mut new_text = text[..byte_start].to_string();
                new_text.push_str(&text[byte_caret..]);
                self.set_draft_text(&key, new_text, trigger.start_utf16);
                frames.extend(self.run_local_command(store, *cmd));
            }
        }
        self.composer.trigger = None;
        self.composer.at_filter = None;
        self.composer.persist_dirty = true;
        frames.extend(self.refresh_completion());
        frames
    }

    pub(crate) fn set_draft_text(&mut self, key: &str, text: String, caret_utf16: usize) {
        self.composer
            .drafts
            .entry(key.to_string())
            .or_default()
            .text = text.clone();
        self.restore_editor(text, caret_utf16);
    }

    /// Runs a local `/` command handler.
    fn run_local_command(&mut self, store: &mut Store, cmd: LocalCommand) -> Vec<String> {
        self.shell_run_local_command(store, cmd)
    }

    /// Surface switch bookkeeping: restore draft, load target,
    /// queue, branches, providers.
    pub fn on_surface_changed(&mut self) -> Vec<String> {
        let mut frames = Vec::new();
        self.composer.feedback.clear();
        self.composer.workspace_line.clear();
        self.restore_from_draft();
        if let Some(id) = self.selected_id.clone() {
            frames.extend(self.link.target_get(&id).send);
            frames.extend(self.link.queue_list(&id).send);
            // Target falls back to the thread's own settings until
            // target.get answers.
            if let Some(thread) = self.selected_thread().cloned() {
                self.composer.target = ComposerTarget {
                    provider: thread.provider.clone(),
                    model: thread.model.clone(),
                    effort: thread.effort.clone(),
                    mode: thread.permission_mode,
                    ..ComposerTarget::default()
                };
            }
            self.composer.usage = UsageProjection::default();
            self.composer.provider_commands.clear();
            self.composer.queue = QueueState::default();
        } else {
            if let Some(project_id) = self.composer_project() {
                frames.extend(self.link.git_branches(&project_id).send);
            } else {
                self.composer.branches.clear();
                self.composer.branch_current.clear();
            }
        }
        frames.extend(
            self.link
                .providers_list(
                    self.composer_project().as_deref(),
                    koko_client::link::ProviderRefresh::Cached,
                )
                .send,
        );
        frames.extend(self.refresh_completion());
        frames
    }

    /// The send path (draft create / send / steer / queue).
    pub fn composer_send(&mut self, store: &Store, steer: bool) -> Vec<String> {
        let mut frames = Vec::new();
        let gate = self.gate();
        if !gate.enabled {
            self.composer.feedback = gate.reason.unwrap_or_default();
            return frames;
        }
        self.composer.feedback.clear();
        let key = self.composer_key();
        let draft = self.draft().cloned().unwrap_or_default();
        if self.shell_coordinator_draft_key().is_some() {
            let image_only = draft.text.trim().is_empty() && !draft.attachments.is_empty();
            match self.shell_coordinator_send(store, &draft.text, image_only) {
                Ok(frames) => return frames,
                Err(reason) => {
                    self.composer.feedback = reason;
                    return frames;
                }
            }
        }
        let refs = self.refs();
        let parts = assemble_parts(&draft, &refs, &self.all_skills());
        let message = UserMessage {
            parts: parts.clone(),
        };
        let now_ms = crate::host::unix_ms(store) as i64;
        // Editing a queued message: replace it in place.
        if let Some(editing_id) = self.composer.queue.editing.clone() {
            if let Some(thread_id) = self.selected_id.clone() {
                let queued = QueuedMessage {
                    id: editing_id,
                    thread_id,
                    message,
                };
                self.composer.queue.upsert(queued.clone());
                frames.extend(self.link.queue_update(&queued).send);
            }
            self.composer.queue.editing = None;
            self.clear_draft(&key);
            return frames;
        }
        if self.selected_id.is_none() {
            // Draft create.
            let target = self.composer.draft_target.clone();
            let thread_id = self.next_id(store);
            let message_id = self.next_id(store);
            let params = ThreadsCreateParams {
                pin_account: target.account_override,
                project_id: self.composer_project(),
                provider: target.provider.clone(),
                model: target.model.clone(),
                effort: target.effort.clone(),
                permission_mode: Some(target.mode),
                use_worktree: if self.composer_project().is_some() {
                    Some(self.composer.use_worktree)
                } else {
                    None
                },
                base_branch: self.composer.base_branch.clone(),
                title: None,
                message: Some(message),
                thread_id: Some(thread_id.clone()),
                message_id: Some(message_id.clone()),
                members: None,
                base_branches: None,
            };
            self.composer.create_pending = Some(CreatePending {
                thread_id: thread_id.clone(),
                message_id: message_id.clone(),
                parts: parts.clone(),
            });
            self.pending_sends.add(PendingSend {
                message_id,
                thread_id,
                parts,
                state: PendingState::Sending,
                delivery: Delivery::Send,
                created_ms: now_ms,
            });
            frames.extend(self.link.create_thread(&params).send);
            self.clear_draft(&key);
            return frames;
        }
        let Some(thread_id) = self.selected_id.clone() else {
            return frames;
        };
        let target = self.composer.target.clone();
        let delivery = delivery_for(self.composer_running(), steer, &target.provider.kind);
        let message_id = self.next_id(store);
        match delivery {
            Delivery::Send => {
                self.pending_sends.add(PendingSend {
                    message_id: message_id.clone(),
                    thread_id: thread_id.clone(),
                    parts,
                    state: PendingState::Sending,
                    delivery,
                    created_ms: now_ms,
                });
                frames.extend(
                    self.link
                        .send_message(&thread_id, &message, &message_id)
                        .send,
                );
            }
            Delivery::Steer => {
                self.pending_sends.add(PendingSend {
                    message_id: message_id.clone(),
                    thread_id: thread_id.clone(),
                    parts,
                    state: PendingState::Sending,
                    delivery,
                    created_ms: now_ms,
                });
                let queued = QueuedMessage {
                    id: message_id,
                    thread_id,
                    message,
                };
                frames.extend(self.link.steer_message(&queued).send);
            }
            Delivery::Queue => {
                let queued = QueuedMessage {
                    id: message_id,
                    thread_id,
                    message,
                };
                self.composer.queue.upsert(queued.clone());
                frames.extend(self.link.queue_add(&queued).send);
            }
        }
        self.clear_draft(&key);
        frames
    }

    fn clear_draft(&mut self, key: &str) {
        self.composer.drafts.remove(key);
        self.composer.refs.remove(key);
        self.composer.trigger = None;
        self.composer.recall_index = None;
        self.restore_editor(String::new(), 0);
        self.composer.persist_dirty = true;
    }

    /// Retries a failed pending send (same message id).
    pub fn retry_send(&mut self, store: &Store, message_id: &str) -> Vec<String> {
        let mut frames = Vec::new();
        let Some(send) = self.pending_sends.get(message_id).cloned() else {
            return frames;
        };
        let message = UserMessage {
            parts: send.parts.clone(),
        };
        let now_ms = crate::host::unix_ms(store) as i64;
        self.pending_sends.add(PendingSend {
            state: PendingState::Sending,
            delivery: Delivery::Send,
            created_ms: now_ms,
            ..send.clone()
        });
        frames.extend(
            self.link
                .send_message(&send.thread_id, &message, message_id)
                .send,
        );
        frames
    }

    /// Restores a failed send into the composer for editing.
    pub fn edit_send(&mut self, message_id: &str) {
        let Some(send) = self.pending_sends.get(message_id).cloned() else {
            return;
        };
        self.pending_sends.remove(message_id);
        let (draft, refs) = draft_from_parts(&send.parts);
        let key = self.composer_key();
        let text = draft.text.clone();
        let caret = utf16_len(&text);
        self.composer.drafts.insert(key.clone(), draft);
        self.composer.refs.insert(key, refs);
        self.restore_editor(text, caret);
        self.composer.persist_dirty = true;
    }

    /// Prompt recall (↑ older / ↓ newer).
    pub fn recall(&mut self, older: bool) {
        let sent: Vec<UserMessage> = self
            .transcript
            .as_ref()
            .map(|s| {
                s.blocks
                    .iter()
                    .filter_map(|b| match b {
                        crate::Block::User { message, .. } => Some(message.clone()),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let pending: Vec<&PendingSend> = self
            .selected_id
            .as_deref()
            .map(|id| self.pending_sends.for_thread(id))
            .unwrap_or_default();
        let history = recall_history(&sent, &pending);
        if history.is_empty() {
            return;
        }
        let key = self.composer_key();
        match self.composer.recall_index {
            None => {
                if !older {
                    return;
                }
                self.composer.recall_saved =
                    self.draft().map_or_else(String::new, |d| d.text.clone());
                self.composer.recall_index = Some(0);
            }
            Some(index) => {
                if older {
                    self.composer.recall_index = Some((index + 1).min(history.len() - 1));
                } else if index == 0 {
                    self.composer.recall_index = None;
                    let saved = self.composer.recall_saved.clone();
                    let caret = utf16_len(&saved);
                    self.set_draft_text(&key, saved, caret);
                    return;
                } else {
                    self.composer.recall_index = Some(index - 1);
                }
            }
        }
        let index = self.composer.recall_index.unwrap_or(0);
        let message = &history[history.len() - 1 - index];
        let (draft, refs) = draft_from_parts(&message.parts);
        let text = draft.text.clone();
        let caret = if older { 0 } else { utf16_len(&text) };
        self.composer.drafts.insert(key.clone(), draft);
        self.composer.refs.insert(key, refs);
        self.restore_editor(text, caret);
    }

    /// Adds a picked/dropped/pasted file to the draft.
    pub fn add_attachment(
        &mut self,
        store: &Store,
        path: &str,
        name: &str,
        size: u64,
        media_type: &str,
    ) -> Vec<String> {
        let key = self.composer_key();
        let media = if media_type.is_empty() {
            media_type_for(name)
        } else {
            media_type.to_string()
        };
        // Duplicate content/path refused with feedback.
        let duplicate = self.draft().is_some_and(|d| {
            d.attachments.iter().any(|a| {
                a.local_path.as_deref() == Some(path)
                    || (a.name == name && a.size == size && size > 0)
            })
        });
        if duplicate {
            self.composer.feedback = "That file is already attached.".to_string();
            return Vec::new();
        }
        let upload_id = self.next_id(store);
        let draft = self.draft_mut();
        if let Some(refusal) = draft.budget_refusal(size) {
            self.composer.feedback = refusal;
            return Vec::new();
        }
        let label = next_attachment_label(&media, &draft.taken_labels());
        let local_path = format!(
            "app:/data/attachments/{}-{}",
            upload_id,
            sanitize_name(name)
        );
        draft.attachments.push(DraftAttachment {
            label: label.clone(),
            asset_id: None,
            name: name.to_string(),
            media_type: media,
            size,
            state: koko_core::composer::AttachmentState::Uploading,
            local_path: Some(local_path.clone()),
            content_hash: String::new(),
        });
        self.composer.uploads.push_back(UploadJob {
            key,
            label,
            stage: 0,
            source: path.to_string(),
            local_path,
            text: String::new(),
        });
        self.composer.feedback.clear();
        self.composer.persist_dirty = true;
        Vec::new()
    }

    /// Large text paste → `pasted-text.txt` attachment.
    pub fn paste_large(&mut self, store: &Store, text: &str) -> Vec<String> {
        if text.len() < LARGE_PASTE_BYTES {
            return Vec::new();
        }
        let key = self.composer_key();
        let upload_id = self.next_id(store);
        let draft = self.draft_mut();
        if let Some(refusal) = draft.budget_refusal(text.len() as u64) {
            self.composer.feedback = refusal;
            return Vec::new();
        }
        let label = next_attachment_label("text/plain", &draft.taken_labels());
        let local_path = format!("app:/data/attachments/{}-pasted-text.txt", upload_id);
        draft.attachments.push(DraftAttachment {
            label: label.clone(),
            asset_id: None,
            name: "pasted-text.txt".to_string(),
            media_type: "text/plain".to_string(),
            size: text.len() as u64,
            state: koko_core::composer::AttachmentState::Uploading,
            local_path: Some(local_path.clone()),
            content_hash: String::new(),
        });
        self.composer.uploads.push_back(UploadJob {
            key,
            label,
            stage: 2,
            source: String::new(),
            local_path,
            text: text.to_string(),
        });
        self.composer.feedback = "Pasted as a file attachment.".to_string();
        self.composer.persist_dirty = true;
        Vec::new()
    }

    /// Starts the next upload step, when idle. Returns the
    /// request to answer `Later` with.
    pub fn next_upload_request(&mut self) -> Option<Request> {
        if self.composer.upload_in_flight.is_some() {
            return None;
        }
        let job = self.composer.uploads.pop_front()?;
        let request = match job.stage {
            0 => crate::host::storage_request(
                "copyFile",
                json!({ "from": job.source, "to": job.local_path }),
            ),
            2 => crate::host::storage_request(
                "fs.atomicWriteFile",
                json!({ "path": job.local_path, "text": job.text }),
            ),
            _ => {
                let endpoint = self.endpoint().ok()?.clone();
                let base = endpoint
                    .ws_url
                    .replacen("ws://", "http://", 1)
                    .replacen("wss://", "https://", 1)
                    .trim_end_matches("/ws")
                    .to_string();
                let draft = self.composer.drafts.get(&job.key)?;
                let attachment = draft.attachments.iter().find(|a| a.label == job.label)?;
                Request::post_json(&format!("{base}/assets"), "")
                    .header("Authorization", &format!("Bearer {}", endpoint.token))
                    .header("Content-Type", &attachment.media_type)
                    .header("x-koko-filename", &attachment.name)
                    .body_from(job.local_path.clone())
                    .timeout(120_000)
            }
        };
        self.composer.upload_in_flight = Some(job);
        Some(request)
    }

    /// Folds an upload outcome; returns the next request, if any.
    pub fn fold_upload(&mut self, outcome: Outcome) -> Option<Request> {
        let job = self.composer.upload_in_flight.take()?;
        match job.stage {
            0 | 2 => {
                if crate::host::storage_response(outcome).is_ok() {
                    let mut next = job.clone();
                    next.stage = 1;
                    self.composer.uploads.push_front(next);
                } else {
                    self.fail_attachment(&job, "Couldn't read that file.");
                }
            }
            _ => {
                let resolved = match outcome {
                    Outcome::Response(resp) if resp.status == 200 || resp.status == 201 => {
                        serde_json::from_slice::<koko_protocol::composer::AssetInfo>(&resp.body)
                            .ok()
                    }
                    Outcome::Response(resp) if resp.status == 413 => None,
                    _ => None,
                };
                match resolved {
                    Some(asset) => {
                        if let Some(draft) = self.composer.drafts.get_mut(&job.key)
                            && let Some(a) =
                                draft.attachments.iter_mut().find(|a| a.label == job.label)
                        {
                            a.asset_id = Some(asset.id.clone());
                            a.size = asset.size;
                            a.state = koko_core::composer::AttachmentState::Ready;
                        }
                        // Preview fetch for image tiles.
                        let _ = asset;
                    }
                    None => {
                        // Pasted-text failure puts the text back inline.
                        if !job.text.is_empty() {
                            let caret = self.composer.caret;
                            let draft = self.composer.drafts.entry(job.key.clone()).or_default();
                            draft.attachments.retain(|a| a.label != job.label);
                            let byte = koko_core::composer::utf16_to_byte(&draft.text, caret);
                            draft.text.insert_str(byte, &job.text);
                            let text = draft.text.clone();
                            self.restore_editor(text, caret + utf16_len(&job.text));
                        } else {
                            self.fail_attachment(&job, "Upload failed. Try again.");
                        }
                    }
                }
            }
        }
        self.composer.persist_dirty = true;
        self.announce();
        self.next_upload_request()
    }

    fn fail_attachment(&mut self, job: &UploadJob, message: &str) {
        if let Some(draft) = self.composer.drafts.get_mut(&job.key)
            && let Some(a) = draft.attachments.iter_mut().find(|a| a.label == job.label)
        {
            a.state = koko_core::composer::AttachmentState::Failed(message.to_string());
        }
    }

    /// Removes an attachment from the draft.
    pub fn remove_attachment(&mut self, label: &str) {
        let key = self.composer_key();
        if let Some(draft) = self.composer.drafts.get_mut(&key) {
            draft.attachments.retain(|a| a.label != label);
        }
        self.composer.uploads.retain(|j| j.label != label);
        self.composer.persist_dirty = true;
    }

    /// Re-attaches a stale/failed attachment from a fresh pick.
    pub fn reattach(&mut self, label: &str, path: &str, name: &str, size: u64, media: &str) {
        let key = self.composer_key();
        let local_path = format!("app:/data/attachments/{}-{}", label, sanitize_name(name));
        if let Some(draft) = self.composer.drafts.get_mut(&key)
            && let Some(a) = draft.attachments.iter_mut().find(|a| a.label == label)
        {
            a.name = name.to_string();
            a.size = size;
            if !media.is_empty() {
                a.media_type = media.to_string();
            }
            a.asset_id = None;
            a.state = koko_core::composer::AttachmentState::Uploading;
            a.local_path = Some(local_path.clone());
        }
        self.composer.uploads.push_back(UploadJob {
            key,
            label: label.to_string(),
            stage: 0,
            source: path.to_string(),
            local_path,
            text: String::new(),
        });
        self.composer.persist_dirty = true;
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

    /// Queue tray actions.
    pub fn queue_edit(&mut self, id: &str) {
        let Some(item) = self
            .composer
            .queue
            .items
            .iter()
            .find(|m| m.id == id)
            .cloned()
        else {
            return;
        };
        let (draft, refs) = draft_from_parts(&item.message.parts);
        let key = self.composer_key();
        let text = draft.text.clone();
        let caret = utf16_len(&text);
        self.composer.drafts.insert(key.clone(), draft);
        self.composer.refs.insert(key, refs);
        self.composer.queue.editing = Some(id.to_string());
        self.restore_editor(text, caret);
    }

    /// Steers a queued message now.
    pub fn queue_steer(&mut self, store: &Store, id: &str) -> Vec<String> {
        let mut frames = Vec::new();
        let Some(item) = self
            .composer
            .queue
            .items
            .iter()
            .find(|m| m.id == id)
            .cloned()
        else {
            return frames;
        };
        self.composer.queue.remove(id);
        self.pending_sends.add(PendingSend {
            message_id: item.id.clone(),
            thread_id: item.thread_id.clone(),
            parts: item.message.parts.clone(),
            state: PendingState::Sending,
            delivery: Delivery::Steer,
            created_ms: crate::host::unix_ms(store) as i64,
        });
        frames.extend(self.link.steer_message(&item).send);
        frames
    }

    /// Removes a queued message.
    pub fn queue_remove(&mut self, id: &str) -> Vec<String> {
        let mut frames = Vec::new();
        if let Some(thread_id) = self.selected_id.clone() {
            self.composer.queue.remove(id);
            frames.extend(self.link.queue_remove(&thread_id, id).send);
        }
        frames
    }

    /// Folds composer link events. Returns frames to send.
    pub fn fold_composer(&mut self, event: &koko_client::link::LinkEvent) -> Vec<String> {
        use koko_client::link::LinkEvent;
        let mut frames = Vec::new();
        match event {
            LinkEvent::ThreadCreated { thread, org } => {
                self.m8.fold_thread_org((**org).clone());
                frames.extend(self.upsert_thread((**thread).clone(), false));
                if let Some(create) = self.composer.create_pending.take()
                    && create.thread_id == thread.id
                {
                    self.selected_id = Some(thread.id.clone());
                    self.draft_project_id = None;
                    self.draft_chosen = true;
                    self.transcript = Some(crate::TranscriptState::new(&thread.id));
                    frames.extend(self.link.open_thread(&thread.id).send);
                    frames.extend(self.on_surface_changed());
                }
                self.announce();
            }
            LinkEvent::SendAccepted {
                thread_id,
                message_id,
                queued,
                ..
            } => {
                if *queued {
                    // Steer fell back to the queue: move the pending
                    // bubble into the tray.
                    if let Some(send) = self.pending_sends.get(message_id).cloned() {
                        self.pending_sends.remove(message_id);
                        self.composer.queue.upsert(QueuedMessage {
                            id: message_id.clone(),
                            thread_id: thread_id.clone(),
                            message: UserMessage { parts: send.parts },
                        });
                    }
                } else {
                    self.pending_sends.accept(message_id, self.last_now_ms);
                }
                self.announce();
            }
            LinkEvent::SendFailed {
                thread_id,
                message_id,
                message,
            } => {
                let fallback = if message.trim().is_empty() {
                    "Koko didn't answer. Try again.".to_string()
                } else {
                    message.clone()
                };
                if self
                    .composer
                    .create_pending
                    .as_ref()
                    .is_some_and(|create| create.message_id == *message_id)
                    && let Some(create) = self.composer.create_pending.take()
                {
                    self.pending_sends.remove(message_id);
                    let (draft, refs) = draft_from_parts(&create.parts);
                    let text = draft.text.clone();
                    let caret = utf16_len(&text);
                    let key = self.composer_key();
                    self.composer.drafts.insert(key.clone(), draft);
                    self.composer.refs.insert(key, refs);
                    self.restore_editor(text, caret);
                    self.composer.feedback = format!("{fallback} Your message is saved.");
                    self.composer.persist_dirty = true;
                    self.announce();
                    return frames;
                }
                let _ = thread_id;
                self.pending_sends.fail(message_id, fallback);
                self.announce();
            }
            LinkEvent::QueueChanged {
                thread_id,
                messages,
            } => {
                if self.selected_id.as_deref() == Some(thread_id.as_str()) {
                    self.composer.queue.replace(messages.clone());
                    self.announce();
                }
            }
            LinkEvent::QueueCallFailed { message, .. } => {
                self.composer.feedback = message.clone();
                if let Some(id) = self.selected_id.clone() {
                    frames.extend(self.link.queue_list(&id).send);
                }
                self.announce();
            }
            LinkEvent::ComposerCallFailed { message, .. } => {
                self.composer.feedback = message.clone();
                self.announce();
            }
            LinkEvent::TargetState { thread_id, state } => {
                if self.selected_id.as_deref() == Some(thread_id.as_str()) {
                    self.composer.target = ComposerTarget::from_state(state);
                    frames.extend(self.ensure_active_catalog());
                    self.announce();
                }
            }
            LinkEvent::ThreadUpdated { thread, org } => {
                self.m8.fold_thread_org((**org).clone());
                frames.extend(self.upsert_thread((**thread).clone(), false));
                if self.selected_id.as_deref() == Some(thread.id.as_str()) {
                    self.composer.target.mode = thread.permission_mode;
                }
                self.announce();
            }
            LinkEvent::Providers { providers } => {
                self.composer.providers = providers.clone();
                frames.extend(self.ensure_active_catalog());
                self.announce();
            }
            LinkEvent::AccountCatalog { provider, status } => {
                self.composer.catalogs.insert(
                    format!("{}/{}", provider.kind, provider.instance),
                    (**status).clone(),
                );
                self.announce();
            }
            LinkEvent::Accounts { accounts } => {
                self.composer.accounts = accounts.clone();
            }
            LinkEvent::FilesFound { query, files, .. } => {
                if self.composer.files_query == *query {
                    self.composer.files = files.clone();
                    self.composer.files_loading = false;
                    self.announce();
                }
            }
            LinkEvent::SkillsFound { key, skills } => {
                if self.composer.skills_key == *key {
                    self.composer.skills = skills.clone();
                    self.composer.skills_loading = false;
                    self.announce();
                }
            }
            LinkEvent::MentionThreads { query, hits } => {
                if self.composer.mention_query == *query {
                    self.composer.mention_threads =
                        hits.iter().map(|h| self.candidate(&h.thread)).collect();
                    self.composer.mention_loading = false;
                    self.announce();
                }
            }
            LinkEvent::Branches { project_id, result } => {
                if self.composer_project().as_deref() == Some(project_id.as_str()) {
                    self.composer.branches = result.branches.clone();
                    self.composer.branch_current = result.current.clone().unwrap_or_default();
                    self.announce();
                }
            }
            LinkEvent::WorkspaceProgress { progress } => {
                self.composer.workspace_line = if progress.total > 0 {
                    format!(
                        "Preparing workspace… {} of {}",
                        progress.done, progress.total
                    )
                } else {
                    "Preparing workspace…".to_string()
                };
                self.announce();
            }
            LinkEvent::WorkspaceSkipped { .. } => {
                self.composer.workspace_line.clear();
                self.announce();
            }
            LinkEvent::Live { .. } => {
                frames.extend(
                    self.link
                        .providers_list(
                            self.composer_project().as_deref(),
                            koko_client::link::ProviderRefresh::Cached,
                        )
                        .send,
                );
                frames.extend(self.link.accounts_list().send);
                frames.extend(self.on_surface_changed());
            }
            LinkEvent::ThreadSnapshot { snapshot, .. } => {
                if let Some(usage) = &snapshot.provider_usage {
                    self.composer.usage.seed(usage);
                }
                self.composer.provider_commands = snapshot.provider_commands.clone();
            }
            LinkEvent::ThreadSubscribed {
                snapshot: Some(snapshot),
                ..
            } => {
                if let Some(usage) = &snapshot.provider_usage {
                    self.composer.usage.seed(usage);
                }
                self.composer.provider_commands = snapshot.provider_commands.clone();
            }
            _ => {}
        }
        frames
    }

    /// Folds one daemon event's composer side (queue, usage,
    /// commands, pending-send swap).
    pub fn fold_composer_event(&mut self, event: &koko_protocol::model::RawEvent) {
        if event.thread_id.as_deref() != self.selected_id.as_deref() {
            return;
        }
        let decoded = koko_protocol::transcript::decode_event(&event.body);
        use koko_protocol::transcript::TranscriptEvent;
        match decoded {
            TranscriptEvent::TurnStarted { message_id, .. }
            | TranscriptEvent::MessageSteered { message_id, .. } => {
                self.pending_sends.remove(&message_id);
                self.composer.queue.remove(&message_id);
            }
            TranscriptEvent::MessageQueued { message } => {
                self.composer.queue.upsert(message);
                self.announce();
            }
            TranscriptEvent::MessageRemoved { message_id } => {
                self.composer.queue.remove(&message_id);
                self.announce();
            }
            TranscriptEvent::MessageQueueUpdated { message } => {
                self.composer.queue.upsert(message);
                self.announce();
            }
            TranscriptEvent::ProviderCommandsUpdated { commands } => {
                self.composer.provider_commands = commands;
                self.announce();
            }
            TranscriptEvent::ProviderUsageUpdated { usage } => {
                self.composer.usage.merge(&usage);
                self.announce();
            }
            TranscriptEvent::SessionTransitioned { .. } => {
                self.composer.usage.reset();
                self.announce();
            }
            TranscriptEvent::ContextRotated { session_kept } => {
                if !session_kept {
                    self.composer.usage.clear_context();
                }
                self.announce();
            }
            TranscriptEvent::SessionCleared => {
                self.composer.usage.clear_context();
                self.announce();
            }
            _ => {}
        }
    }

    /// Periodic composer housekeeping (persist debounce, pending
    /// expiry). Returns a persist request when due.
    pub fn composer_tick(&mut self, store: &Store) -> Option<Request> {
        let now = crate::host::monotonic_ms(store);
        self.pending_sends
            .expire(crate::host::unix_ms(store) as i64);
        if self.composer.persist_dirty && now - self.composer.last_persist_ms >= 400.0 {
            self.composer.persist_dirty = false;
            self.composer.last_persist_ms = now;
            return Some(crate::host::storage_request(
                "fs.atomicWriteFile",
                json!({ "path": COMPOSER_STATE_PATH, "text": self.composer_state_json() }),
            ));
        }
        None
    }

    fn composer_state_json(&self) -> String {
        let drafts: serde_json::Map<String, serde_json::Value> = self
            .composer
            .drafts
            .iter()
            .filter(|(_, d)| !d.is_empty())
            .take(MAX_DRAFTS)
            .map(|(key, d)| {
                (
                    key.clone(),
                    json!({
                        "text": d.text,
                        "attachments": d.attachments.iter().map(|a| json!({
                            "label": a.label,
                            "assetId": a.asset_id,
                            "name": a.name,
                            "mediaType": a.media_type,
                            "size": a.size,
                            "localPath": a.local_path,
                        })).collect::<Vec<_>>(),
                        "quotes": d.quotes.iter().map(|q| json!({
                            "id": q.id,
                            "text": q.text,
                            "comment": q.comment,
                            "sourceThreadId": q.source_thread_id,
                            "sourceSeq": q.source_seq,
                            "truncated": q.truncated,
                        })).collect::<Vec<_>>(),
                    }),
                )
            })
            .collect();
        let stash: Vec<serde_json::Value> = self
            .composer
            .stash
            .entries()
            .iter()
            .map(|entry| {
                json!({
                    "id": entry.id,
                    "at": entry.at,
                    "text": entry.text,
                    "threadId": entry.thread_id,
                    "attachments": entry.attachments.iter().map(|a| json!({
                        "label": a.label,
                        "assetId": a.asset_id,
                        "name": a.name,
                        "mediaType": a.media_type,
                        "size": a.size,
                        "localPath": a.local_path,
                    })).collect::<Vec<_>>(),
                    "quotes": entry.quotes.iter().map(|q| json!({
                        "id": q.id,
                        "text": q.text,
                        "comment": q.comment,
                        "sourceThreadId": q.source_thread_id,
                        "sourceSeq": q.source_seq,
                        "truncated": q.truncated,
                    })).collect::<Vec<_>>(),
                })
            })
            .collect();
        json!({
            "drafts": drafts,
            "stash": stash,
            "favorites": self.composer.favorites,
            "recents": self.composer.recents,
            "draftTarget": {
                "kind": self.composer.draft_target.provider.kind,
                "instance": self.composer.draft_target.provider.instance,
                "model": self.composer.draft_target.model,
                "effort": self.composer.draft_target.effort,
                "mode": self.composer.draft_target.mode.as_str(),
            },
            "useWorktree": self.composer.use_worktree,
            "baseBranch": self.composer.base_branch,
        })
        .to_string()
    }

    /// Loads persisted composer state.
    pub fn load_composer_state(&mut self, text: &str) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else {
            return;
        };
        if let Some(drafts) = v.get("drafts").and_then(|d| d.as_object()) {
            for (key, d) in drafts {
                let mut draft = ComposerDraft {
                    text: d
                        .get("text")
                        .and_then(|t| t.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    ..ComposerDraft::default()
                };
                if let Some(attachments) = d.get("attachments").and_then(|a| a.as_array()) {
                    for a in attachments {
                        draft.attachments.push(DraftAttachment {
                            label: str_field(a, "label"),
                            asset_id: a
                                .get("assetId")
                                .and_then(|x| x.as_str())
                                .map(str::to_string),
                            name: str_field(a, "name"),
                            media_type: str_field(a, "mediaType"),
                            size: a
                                .get("size")
                                .and_then(serde_json::Value::as_u64)
                                .unwrap_or(0),
                            state: if a.get("assetId").and_then(|x| x.as_str()).is_some() {
                                koko_core::composer::AttachmentState::Ready
                            } else {
                                koko_core::composer::AttachmentState::Stale
                            },
                            local_path: a
                                .get("localPath")
                                .and_then(|x| x.as_str())
                                .map(str::to_string),
                            content_hash: String::new(),
                        });
                    }
                }
                if let Some(quotes) = d.get("quotes").and_then(|q| q.as_array()) {
                    for q in quotes {
                        draft.quotes.push(koko_core::composer::QuoteChip {
                            id: str_field(q, "id"),
                            text: str_field(q, "text"),
                            truncated: q
                                .get("truncated")
                                .and_then(serde_json::Value::as_bool)
                                .unwrap_or(false),
                            source_thread_id: str_field(q, "sourceThreadId"),
                            source_seq: q
                                .get("sourceSeq")
                                .and_then(serde_json::Value::as_i64)
                                .unwrap_or(0),
                            comment: str_field(q, "comment"),
                        });
                    }
                }
                self.composer.drafts.insert(key.clone(), draft);
            }
        }
        let list = |key: &str| -> Vec<String> {
            v.get(key)
                .and_then(|a| a.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        };
        if let Some(entries) = v.get("stash").and_then(|s| s.as_array()) {
            let mut loaded = Vec::new();
            for e in entries {
                let mut attachments = Vec::new();
                if let Some(items) = e.get("attachments").and_then(|a| a.as_array()) {
                    for a in items {
                        attachments.push(DraftAttachment {
                            label: str_field(a, "label"),
                            asset_id: a
                                .get("assetId")
                                .and_then(|x| x.as_str())
                                .map(str::to_string),
                            name: str_field(a, "name"),
                            media_type: str_field(a, "mediaType"),
                            size: a
                                .get("size")
                                .and_then(serde_json::Value::as_u64)
                                .unwrap_or(0),
                            state: if a.get("assetId").and_then(|x| x.as_str()).is_some() {
                                koko_core::composer::AttachmentState::Ready
                            } else {
                                koko_core::composer::AttachmentState::Stale
                            },
                            local_path: a
                                .get("localPath")
                                .and_then(|x| x.as_str())
                                .map(str::to_string),
                            content_hash: String::new(),
                        });
                    }
                }
                let mut quotes = Vec::new();
                if let Some(items) = e.get("quotes").and_then(|q| q.as_array()) {
                    for q in items {
                        quotes.push(koko_core::composer::QuoteChip {
                            id: str_field(q, "id"),
                            text: str_field(q, "text"),
                            truncated: q
                                .get("truncated")
                                .and_then(serde_json::Value::as_bool)
                                .unwrap_or(false),
                            source_thread_id: str_field(q, "sourceThreadId"),
                            source_seq: q
                                .get("sourceSeq")
                                .and_then(serde_json::Value::as_i64)
                                .unwrap_or(0),
                            comment: str_field(q, "comment"),
                        });
                    }
                }
                loaded.push(koko_core::composer::StashEntry {
                    id: str_field(e, "id"),
                    at: str_field(e, "at"),
                    text: str_field(e, "text"),
                    attachments,
                    quotes,
                    refs: DraftRefs::default(),
                    thread_id: e
                        .get("threadId")
                        .and_then(|x| x.as_str())
                        .map(str::to_string),
                    machine: String::new(),
                });
            }
            self.composer.stash = koko_core::composer::PromptStash::new(loaded);
        }
        self.composer.favorites = list("favorites");
        self.composer.recents = list("recents");
        if let Some(target) = v.get("draftTarget") {
            self.composer.draft_target = ComposerTarget {
                provider: ProviderInstance {
                    kind: str_field(target, "kind"),
                    instance: str_field(target, "instance"),
                },
                model: target
                    .get("model")
                    .and_then(|x| x.as_str())
                    .map(str::to_string),
                effort: target
                    .get("effort")
                    .and_then(|x| x.as_str())
                    .map(str::to_string),
                mode: target
                    .get("mode")
                    .and_then(|x| x.as_str())
                    .map_or(PermissionMode::Supervised, PermissionMode::parse),
                ..ComposerTarget::default()
            };
            if self.composer.draft_target.provider.kind.is_empty() {
                self.composer.draft_target.provider.kind = "claude-code".to_string();
            }
            if self.composer.draft_target.provider.instance.is_empty() {
                self.composer.draft_target.provider.instance = "default".to_string();
            }
        }
        self.composer.use_worktree = v
            .get("useWorktree")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        self.composer.base_branch = v
            .get("baseBranch")
            .and_then(|x| x.as_str())
            .map(str::to_string);
    }

    /// Data-source entry for composer mutations.
    pub fn composer_answer(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        let ok = || Ok(Answer::Now(crate::shapes::Reply { ok: true }.to_value()));
        match source {
            "stashToggle" => {
                if self.composer.stash.is_empty() {
                    self.composer.feedback =
                        koko_core::composer::stash_empty_feedback("Ctrl+Shift+S");
                } else {
                    self.composer.stash_open = !self.composer.stash_open;
                }
                ok()
            }
            "stashPrompt" => {
                self.stash_prompt(store);
                ok()
            }
            "stashRestore" => {
                let id = arg_str(args, 0).to_string();
                self.stash_restore(store, &id);
                ok()
            }
            "stashDelete" => {
                let id = arg_str(args, 0);
                if self.composer.stash.remove(&id) {
                    self.composer.persist_dirty = true;
                    if self.composer.stash.is_empty() {
                        self.composer.stash_open = false;
                    }
                }
                ok()
            }
            "stashClose" => {
                self.composer.stash_open = false;
                ok()
            }
            "composerEdit" => {
                let text = arg_str(args, 0);
                let caret = arg_f64(args, 1) as usize;
                let key = self.composer_key();
                let previous = self
                    .composer
                    .drafts
                    .get(&key)
                    .map_or_else(String::new, |draft| draft.text.clone());
                self.composer.drafts.entry(key).or_default().text = text.clone();
                self.secret_scan_text(&previous, &text);
                self.requests_note_typing(crate::host::unix_ms(store) as i64);
                self.composer.caret = caret;
                self.composer.recall_index = None;
                self.composer.persist_dirty = true;
                let frames = self.refresh_completion();
                self.send_frames(store, &frames);
                ok()
            }
            "composerCaret" => {
                self.composer.caret = arg_f64(args, 0) as usize;
                let frames = self.refresh_completion();
                self.send_frames(store, &frames);
                ok()
            }
            "composerPick" => {
                let frames = self.composer_pick(store, arg_f64(args, 0) as usize);
                self.send_frames(store, &frames);
                ok()
            }
            "composerDismiss" => {
                if let Some(trigger) = &self.composer.trigger {
                    self.composer.dismissed_start = Some(trigger.start_utf16);
                }
                self.composer.trigger = None;
                ok()
            }
            "composerFilter" => {
                self.composer.at_filter = Some(match arg_str(args, 0).as_str() {
                    "threads" => AtFilter::Threads,
                    "files" => AtFilter::Files,
                    "plugins" => AtFilter::Plugins,
                    _ => AtFilter::All,
                });
                ok()
            }
            "composerSend" => {
                let steer = matches!(args.first(), Some(Value::Bool(true)));
                let frames = self.composer_send(store, steer);
                self.send_frames(store, &frames);
                ok()
            }
            "retrySend" => {
                let frames = self.retry_send(store, &arg_str(args, 0));
                self.send_frames(store, &frames);
                ok()
            }
            "editSend" => {
                self.edit_send(&arg_str(args, 0));
                ok()
            }
            "recallPrev" => {
                self.recall(true);
                ok()
            }
            "recallNext" => {
                self.recall(false);
                ok()
            }
            "addAttachment" => {
                let joined = arg_str(args, 0);
                let mut frames: Vec<String> = Vec::new();
                for line in joined.lines() {
                    if line.is_empty() {
                        continue;
                    }
                    let mut parts = line.split('\t');
                    let path = parts.next().unwrap_or_default().to_string();
                    let name = parts
                        .next()
                        .filter(|n| !n.is_empty())
                        .map(str::to_string)
                        .unwrap_or_else(|| file_name_of(&path));
                    let size = parts
                        .next()
                        .and_then(|s| s.parse::<u64>().ok())
                        .unwrap_or_else(|| arg_f64(args, 2) as u64);
                    let media = parts.next().unwrap_or_default().to_string();
                    frames.extend(self.add_attachment(store, &path, &name, size, &media));
                }
                self.send_frames(store, &frames);
                match self.next_upload_request() {
                    Some(request) => Ok(Answer::Later(request)),
                    None => ok(),
                }
            }
            "reattachAttachment" => {
                self.reattach(
                    &arg_str(args, 0),
                    &arg_str(args, 1),
                    &arg_str(args, 2),
                    arg_f64(args, 3) as u64,
                    &arg_str(args, 4),
                );
                match self.next_upload_request() {
                    Some(request) => Ok(Answer::Later(request)),
                    None => ok(),
                }
            }
            "pasteLarge" => {
                let frames = self.paste_large(store, &arg_str(args, 0));
                self.send_frames(store, &frames);
                match self.next_upload_request() {
                    Some(request) => Ok(Answer::Later(request)),
                    None => ok(),
                }
            }
            "removeAttachment" => {
                self.remove_attachment(&arg_str(args, 0));
                ok()
            }
            "removeQuote" => {
                let index = arg_f64(args, 0) as usize;
                let key = self.composer_key();
                if let Some(draft) = self.composer.drafts.get_mut(&key)
                    && index < draft.quotes.len()
                {
                    draft.quotes.remove(index);
                }
                self.composer.persist_dirty = true;
                ok()
            }
            "pickModel" => {
                let frames = self.pick_model(&arg_str(args, 0), &arg_str(args, 1));
                self.send_frames(store, &frames);
                ok()
            }
            "pickAgent" => {
                self.composer.model_agent = arg_str(args, 0);
                self.composer.model_cap = 12;
                let provider = ProviderInstance {
                    kind: self.composer.model_agent.clone(),
                    instance: self
                        .composer
                        .accounts
                        .iter()
                        .find(|a| a.provider.kind == self.composer.model_agent)
                        .map_or_else(|| "default".to_string(), |a| a.provider.instance.clone()),
                };
                let frames = self
                    .link
                    .accounts_catalog(&provider, self.composer_project().as_deref())
                    .send;
                self.send_frames(store, &frames);
                ok()
            }
            "modelSearch" => {
                self.composer.model_search = arg_str(args, 0);
                ok()
            }
            "modelMore" => {
                self.composer.model_cap += 100;
                ok()
            }
            "toggleFavorite" => {
                self.toggle_favorite(&arg_str(args, 0), &arg_str(args, 1));
                ok()
            }
            "pickEffort" => {
                let frames = self.pick_effort(&arg_str(args, 0));
                self.send_frames(store, &frames);
                ok()
            }
            "pickPermission" => {
                let frames = self.pick_permission(PermissionMode::parse(&arg_str(args, 0)));
                self.send_frames(store, &frames);
                ok()
            }
            "pickBranch" => {
                let name = arg_str(args, 0);
                self.composer.base_branch = if name.is_empty() { None } else { Some(name) };
                self.composer.persist_dirty = true;
                ok()
            }
            "pickCheckout" => {
                self.composer.use_worktree = matches!(args.first(), Some(Value::Bool(true)));
                self.composer.persist_dirty = true;
                ok()
            }
            "queueEdit" => {
                self.queue_edit(&arg_str(args, 0));
                ok()
            }
            "queueSteer" => {
                let frames = self.queue_steer(store, &arg_str(args, 0));
                self.send_frames(store, &frames);
                ok()
            }
            "queueRemove" => {
                let frames = self.queue_remove(&arg_str(args, 0));
                self.send_frames(store, &frames);
                ok()
            }
            "queueCancelEdit" => {
                self.composer.queue.editing = None;
                let key = self.composer_key();
                self.clear_draft(&key);
                ok()
            }
            "workspaceSkip" => {
                if let Some(id) = self.selected_id.clone() {
                    let frames = self.link.workspace_skip(&id).send;
                    self.send_frames(store, &frames);
                }
                ok()
            }
            "composerTick" => match self.composer_tick(store) {
                Some(request) => Ok(Answer::Later(request)),
                None => ok(),
            },
            _ => Err(DataError::UnknownSource(source.into())),
        }
    }

    /// Parse entry for composer Later outcomes (uploads, persist).
    pub fn composer_parse(
        &mut self,
        _store: &mut Store,
        source: &str,
        outcome: Outcome,
    ) -> Result<Answer, DataError> {
        match source {
            "addAttachment" | "reattachAttachment" | "pasteLarge" => {
                match self.fold_upload(outcome) {
                    Some(request) => Ok(Answer::Later(request)),
                    None => Ok(Answer::Now(crate::shapes::Reply { ok: true }.to_value())),
                }
            }
            "composerTick" => {
                let _ = crate::host::storage_response(outcome);
                Ok(Answer::Now(crate::shapes::Reply { ok: true }.to_value()))
            }
            "composerState" => {
                self.composer.loaded = true;
                if let Ok(result) = crate::host::storage_response(outcome)
                    && let Some(b64) = result.get("base64").and_then(|b| b.as_str())
                    && let Ok(bytes) = crate::base64_decode(b64)
                    && let Ok(text) = String::from_utf8(bytes)
                {
                    self.load_composer_state(&text);
                }
                self.restore_from_draft();
                Ok(Answer::Now(self.composer_value()))
            }
            _ => Err(DataError::UnknownSource(source.into())),
        }
    }
}

fn str_field(v: &serde_json::Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| x.as_str())
        .unwrap_or_default()
        .to_string()
}

fn file_name_of(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}

fn sanitize_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn media_type_for(name: &str) -> String {
    let lower = name.to_lowercase();
    if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".gif") {
        "image/gif"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".txt") || lower.ends_with(".md") {
        "text/plain"
    } else if lower.ends_with(".pdf") {
        "application/pdf"
    } else {
        "application/octet-stream"
    }
    .to_string()
}

fn size_label(size: u64) -> String {
    if size >= 1024 * 1024 {
        format!("{:.1} MB", size as f64 / (1024.0 * 1024.0))
    } else if size >= 1024 {
        format!("{:.0} KB", size as f64 / 1024.0)
    } else {
        format!("{size} B")
    }
}

fn compact_tokens(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        format!("{:.1}M", tokens as f64 / 1_000_000.0)
    } else if tokens >= 1000 {
        format!("{}k", tokens / 1000)
    } else {
        tokens.to_string()
    }
}

fn epoch_time(epoch_ms: i64) -> String {
    // Epoch milliseconds → `HH:MM` UTC (popover detail).
    let secs = epoch_ms.div_euclid(1000);
    let day = secs.rem_euclid(86_400);
    format!("{:02}:{:02}", day / 3600, (day % 3600) / 60)
}

/// Icon-pack glyph for a completion row (M6), or "" when the row
/// has no file to classify: thread/skill/plugin/command rows keep
/// their `symbol:` role in the contract rather than borrowing a
/// file glyph they do not depict. File and image rows carry the
/// path/name as their title, so classification reuses
/// `IconKind::for_file_name`; the Files command is a folder.
fn completion_glyph(pack: &str, icon: &str, title: &str) -> String {
    let kind = match icon {
        "file" | "image" => koko_core::icons::IconKind::for_file_name(title),
        "folder" => koko_core::icons::IconKind::Folder,
        _ => return String::new(),
    };
    koko_core::icons::icon_data_url(pack, kind)
}

#[cfg(test)]
mod tests {
    use super::completion_glyph;

    #[test]
    fn completion_glyph_classifies_file_rows_only() {
        let code = completion_glyph("anime", "file", "src/main.rs");
        assert!(code.starts_with("data:image/svg+xml,"), "{code}");
        // Extension decides: a doc and an image differ from code.
        assert_ne!(code, completion_glyph("anime", "file", "README.md"));
        assert_ne!(code, completion_glyph("anime", "image", "shot.png"));
        // Folder rows draw the folder glyph, not a document.
        assert_eq!(
            completion_glyph("anime", "folder", "Files"),
            koko_core::icons::icon_data_url("anime", koko_core::icons::IconKind::Folder)
        );
        // No file source: no glyph, symbol role stays.
        for icon in ["thread", "skill", "plugin", "command", "settings", "attach"] {
            assert_eq!(completion_glyph("anime", icon, "Anything"), "", "{icon}");
        }
        // Pack choice re-skins the same row.
        assert_ne!(code, completion_glyph("kawaii", "file", "src/main.rs"));
    }
}
