//! Shell/sidebar row values for the data source (split from `lib.rs`).

use crate::*;

/// What a row depicts, for its icon-pack glyph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowEntry {
    /// A folder/directory row.
    Folder,
    /// A file row, classified by name.
    File,
}

impl Koko {
    /// Icon-pack glyph for a row, in the selected set (M6).
    pub(crate) fn row_icon(&self, name: &str, entry: RowEntry) -> String {
        let kind = if entry == RowEntry::Folder {
            koko_core::icons::IconKind::Folder
        } else {
            koko_core::icons::IconKind::for_file_name(name)
        };
        koko_core::icons::icon_data_url(self.settings_panel.icons.selected(), kind)
    }

    pub(crate) fn shell_inputs(&self, store: &Store) -> ShellInputs {
        ShellInputs {
            lists_loaded: self.lists_loaded,
            project_count: self
                .projects
                .iter()
                .filter(|p| !koko_protocol::model::is_free_chat_project(&p.id))
                .count(),
            thread_count: self.threads.len(),
            selected_thread: self.selected_id.clone(),
            // The onboarding surface lands in M5; until then the shell
            // behaves as post-onboarding (Draft), matching the
            // reference steady-state captures.
            onboarding_finished: true,
            ever_connected: self.ever_connected,
            connecting_for_ms: (crate::host::monotonic_ms(store) - self.attempt_started_ms).max(0.0)
                as u64,
        }
    }

    pub(crate) fn selected_thread(&self) -> Option<&ThreadSummary> {
        let id = self.selected_id.as_deref()?;
        self.threads.iter().find(|t| t.id == id).or_else(|| {
            self.shell
                .archived_selected
                .as_ref()
                .filter(|thread| thread.id == id)
        })
    }

    /// Next client-generated UUIDv7 (time + counter-mixed entropy;
    /// ids only need local uniqueness + daemon idempotence).
    pub(crate) fn next_id(&mut self, store: &Store) -> String {
        self.id_counter = self.id_counter.wrapping_add(1);
        let now_ms = crate::host::unix_ms(store) as u64;
        let mono = crate::host::monotonic_ms(store) as u64;
        let mut seed =
            now_ms ^ mono.rotate_left(17) ^ self.id_counter.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut bytes = [0u8; 10];
        for chunk in bytes.chunks_mut(8) {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            chunk.copy_from_slice(&seed.to_le_bytes()[..chunk.len()]);
        }
        koko_core::composer::uuid_v7(now_ms, bytes)
    }

    pub(crate) fn shell_value(&self, store: &Store) -> Value {
        let inputs = self.shell_inputs(store);
        let show_spinner = matches!(
            phase(&self.connection, &inputs),
            ShellPhase::Connecting { show_spinner: true }
        );
        let phase = match phase(&self.connection, &inputs) {
            ShellPhase::Connecting { .. } => "connecting",
            ShellPhase::WelcomeEmpty => "welcome",
            ShellPhase::Draft => "draft",
            ShellPhase::ThreadOpen { .. } => "thread",
            ShellPhase::Unavailable => "unavailable",
        };
        let (banner, banner_message) =
            match banner(&self.connection, &inputs, self.failure.as_deref()) {
                Banner::Hidden => ("hidden", String::new()),
                Banner::Reconnecting => ("reconnecting", String::new()),
                Banner::Failed { message } => ("failed", message),
            };
        let connection = match self.connection {
            ConnectionState::Ready => "ready",
            ConnectionState::NeedsPairing => "needs-pairing",
            ConnectionState::Backoff { .. } => "backoff",
            _ => "connecting",
        };
        let draft_label = self
            .draft_project_id
            .as_deref()
            .and_then(|id| self.projects.iter().find(|p| p.id == id))
            .map_or_else(|| "Free chat".to_string(), |p| p.name.clone());
        let draft_project = self
            .draft_project_id
            .as_deref()
            .is_some_and(|id| self.projects.iter().any(|p| p.id == id));
        // Transcript scroll anchors for the rail + scroll-to-bottom
        // button: last row key, first/last user row keys.
        let (transcript_tail, transcript_first_user, transcript_last_user) = match &self.transcript
        {
            Some(state) => {
                let ctx = RowContext {
                    now_ms: crate::host::unix_ms(store) as i64,
                    utc_offset_min: self.utc_offset_min,
                    provider_label: self.selected_thread().map_or_else(String::new, |t| {
                        koko_core::sidebar::provider_label(&t.provider.kind).to_string()
                    }),
                    machine: None,
                    pending: self
                        .pending_sends
                        .for_thread(&state.thread_id)
                        .into_iter()
                        .cloned()
                        .collect(),
                    thread_is_subagent: self
                        .selected_thread()
                        .is_some_and(|t| t.subagent.is_some() || t.parent_thread_id.is_some()),
                    selected_thread_id: state.thread_id.clone(),
                };
                let rows = build_transcript_rows(state, &ctx);
                let tail = rows.last().map_or_else(String::new, |r| r.key.clone());
                let first_user = rows
                    .iter()
                    .find(|r| r.kind == "user")
                    .map_or_else(String::new, |r| r.key.clone());
                let last_user = rows
                    .iter()
                    .rev()
                    .find(|r| r.kind == "user")
                    .map_or_else(String::new, |r| r.key.clone());
                (tail, first_user, last_user)
            }
            None => (String::new(), String::new(), String::new()),
        };
        ShellState {
            phase: phase.to_string(),
            banner: banner.to_string(),
            banner_message,
            machine_name: self.machine_name.clone(),
            model_label: self.model_label(),
            connection: connection.to_string(),
            show_spinner,
            selected_id: self.selected_id.clone().unwrap_or_default(),
            selected_title: self
                .selected_thread()
                .map_or_else(String::new, |t| t.title.clone()),
            selected_provider: self.selected_thread().map_or_else(String::new, |t| {
                koko_core::sidebar::provider_label(&t.provider.kind).to_string()
            }),
            selected_running: self.selected_thread().is_some_and(|t| {
                matches!(
                    t.status,
                    koko_protocol::model::ThreadStatus::Running
                        | koko_protocol::model::ThreadStatus::AwaitingApproval
                )
            }),
            transcript_tail,
            transcript_first_user,
            transcript_last_user,
            draft_label,
            draft_project,
            filter_summary: koko_core::sidebar::filter_summary(&self.filter),
            agents: self.agent_kinds().join(","),
        }
        .to_value()
    }

    /// The draft page's Continue list: the draft target's most
    /// recent threads (free chats for a free-chat draft), top 3.
    pub(crate) fn continue_value(&self, store: &Store) -> Value {
        let now_ms = crate::host::unix_ms(store) as i64;
        let target = self.draft_project_id.as_deref();
        let mut threads: Vec<&koko_protocol::model::ThreadSummary> = self
            .threads
            .iter()
            .filter(|t| {
                t.status != koko_protocol::model::ThreadStatus::Archived
                    && !t.is_child()
                    && match target {
                        Some(id) => t.project_id == id,
                        None => koko_protocol::model::is_free_chat_project(&t.project_id),
                    }
            })
            .collect();
        threads.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| b.last_seq.cmp(&a.last_seq))
                .then_with(|| a.id.cmp(&b.id))
        });
        Value::list(
            threads
                .iter()
                .take(3)
                .map(|t| {
                    shapes::ContinueItem {
                        id: t.id.clone(),
                        title: if t.title.is_empty() {
                            "Untitled".to_string()
                        } else {
                            t.title.clone()
                        },
                        provider_kind: t.provider.kind.clone(),
                        time_label: koko_core::sidebar::relative_label(&t.updated_at, now_ms),
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    pub(crate) fn agent_kinds(&self) -> Vec<String> {
        let mut kinds: Vec<String> = self
            .threads
            .iter()
            .map(|t| t.provider.kind.clone())
            .filter(|k| !k.is_empty())
            .collect();
        if let Some(agent) = &self.filter.agent {
            kinds.push(agent.clone());
        }
        kinds.sort();
        kinds.dedup();
        kinds.sort_by(|a, b| {
            koko_core::sidebar::provider_label(a).cmp(koko_core::sidebar::provider_label(b))
        });
        kinds
    }

    pub(crate) fn rows_value(&self) -> Value {
        if self.sidebar_view == koko_core::projects::SidebarView::Activity {
            return self.activity_rows_value();
        }
        let draft_projects: HashSet<String> = self
            .composer
            .drafts
            .iter()
            .filter(|(_, draft)| !draft.is_empty())
            .filter_map(|(key, _)| {
                if let Some(project) = key
                    .strip_prefix("project:")
                    .or_else(|| key.strip_prefix("coordinator:"))
                {
                    Some(project.to_string())
                } else if let Some(thread) = key.strip_prefix("thread:") {
                    self.threads
                        .iter()
                        .find(|t| t.id == thread)
                        .map(|t| t.project_id.clone())
                } else {
                    None
                }
            })
            .collect();
        let input = SidebarInput {
            projects: &self.projects,
            threads: &self.threads,
            activity: &self.activity,
            selected_id: self.selected_id.as_deref(),
            draft_project_id: self.draft_project_id.as_deref(),
            collapsed: &self.collapsed,
            show_all: &self.show_all,
            older_open: &self.older_open,
            project_order: &self.project_order,
            filter: &self.filter,
            // Search is the command palette, not a sidebar filter.
            search: "",
            unread: &self.unread,
            archived_counts: &self.archived_counts,
            omitted: &self.omitted,
            space_name: None,
            signals: SidebarSignals {
                attention_dismissals: &self.attention_dismissals,
                children_expanded: &self.children_expanded,
                dismissed_children: &self.dismissed_children,
                draft_projects: &draft_projects,
                now_ms: self.last_now_ms,
            },
            org: &self.m8.org,
            now_ms: self.last_now_ms,
        };
        Value::list(build_rows(&input).iter().map(row_shape).collect())
    }

    /// Activity view rows in the SidebarRow shape: a label row,
    /// group rows, then thread rows with project name + tags.
    pub(crate) fn activity_rows_value(&self) -> Value {
        use koko_core::projects::{ActivityInput, ActivityRow, build_activity_rows};
        let input = ActivityInput {
            projects: &self.m8.projects,
            threads: &self.threads,
            org: &self.m8.org,
            activity: &self.activity,
            selected_id: self.selected_id.as_deref(),
            unread: &self.unread,
            tag: None,
            now_ms: self.last_now_ms,
        };
        let mut out = vec![
            RowShape {
                kind: "label".to_string(),
                key: "__activity".to_string(),
                title: "Activity".to_string(),
                ..row_shape_default()
            }
            .to_value(),
        ];
        for row in build_activity_rows(&input) {
            let shape = match row {
                ActivityRow::Group { group, count } => RowShape {
                    kind: "group".to_string(),
                    key: format!("group-{}", group.label()),
                    title: group.label().to_string(),
                    count: count as f64,
                    ..row_shape_default()
                },
                ActivityRow::Thread {
                    id,
                    project_id,
                    project_name,
                    title,
                    provider_kind,
                    glyph,
                    selected,
                    tags,
                    side_chat,
                    snoozed_until,
                } => RowShape {
                    kind: "thread".to_string(),
                    snoozed: snoozed_until.is_some()
                        || self.m8.org.get(&id).is_some_and(|o| o.snoozed_indefinitely),
                    older: self
                        .threads
                        .iter()
                        .find(|t| t.id == id)
                        .is_some_and(|t| t.older_at.is_some()),
                    key: id.clone(),
                    id,
                    project_id,
                    project_name,
                    title,
                    provider_kind,
                    glyph: glyph_name(glyph).to_string(),
                    tags: tags.join(", "),
                    side_chat,
                    selected,
                    ..row_shape_default()
                },
            };
            out.push(shape.to_value());
        }
        Value::list(out)
    }
}
