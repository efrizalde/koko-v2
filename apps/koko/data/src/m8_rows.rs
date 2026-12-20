//! M8 list/editor row values and the git-graph caller (split from `lib.rs`).

use crate::*;

impl Koko {
    pub(crate) fn schedule_rows_value(&self) -> Value {
        Value::list(
            koko_core::projects::schedule_rows(&self.m8)
                .into_iter()
                .map(|r| {
                    shapes::ScheduleRow {
                        key: r.id.clone(),
                        id: r.id,
                        name: r.name,
                        project_name: r.project_name,
                        status: r.status.as_str().to_string(),
                        timing: r.timing,
                        time_zone: r.time_zone,
                        enabled: r.enabled,
                        next_run_at: r.next_run_at.unwrap_or_default(),
                        reason: r.reason.unwrap_or_default(),
                        unseen_failed_runs: f64::from(r.unseen_failed_runs),
                        actionable: r.actionable,
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    pub(crate) fn project_rows_value(&self) -> Value {
        Value::list(
            koko_core::projects::project_rows(
                &self.m8.projects,
                &self.threads,
                &self.m8.org,
                &self.activity,
                &self.unread,
                self.last_now_ms,
            )
            .into_iter()
            .map(|r| {
                shapes::ProjectRow {
                    icon: self.row_icon(&r.name, RowEntry::Folder),
                    key: r.id.clone(),
                    id: r.id,
                    name: r.name,
                    path: r.path,
                    kind: r.kind.to_string(),
                    folder_count: r.folder_count as f64,
                    root_count: r.root_count as f64,
                    thread_count: r.thread_count as f64,
                    attention_count: r.attention_count as f64,
                    empty: r.empty,
                }
                .to_value()
            })
            .collect(),
        )
    }

    /// Notes page rows grouped by scope (global, then each
    /// project's, then thread, then unknown-scope last), pinned
    /// first then most recently updated inside each group. The
    /// scope label names the owning project/thread when known,
    /// so a mixed list never hides where a note lives; unknown
    /// scope renders no label rather than a guessed one.
    pub(crate) fn note_rows_value(&self) -> Value {
        use koko_protocol::projects::NoteScope;
        type NoteBucket<'a> = (String, Vec<&'a koko_protocol::projects::NoteSummary>);
        fn bucket<'a>(
            buckets: &mut Vec<NoteBucket<'a>>,
            label: String,
            mut notes: Vec<&'a koko_protocol::projects::NoteSummary>,
        ) {
            koko_core::projects::sort_notes(&mut notes, koko_core::projects::DeletedNotes::Exclude);
            buckets.push((label, notes));
        }
        let mut buckets: Vec<NoteBucket<'_>> = Vec::new();
        bucket(
            &mut buckets,
            "Global".to_string(),
            koko_core::projects::notes_in_scope(&self.m8.notes, NoteScope::Global, None),
        );
        let mut claimed: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for project in &self.m8.projects {
            let notes = koko_core::projects::notes_in_scope(
                &self.m8.notes,
                NoteScope::Project,
                Some(&project.id),
            );
            claimed.extend(notes.iter().map(|n| n.id.as_str()));
            bucket(
                &mut buckets,
                format!("Project \u{b7} {}", project.name),
                notes,
            );
        }
        // Project notes whose project is not in the loaded list
        // (or carries no project id) still show, unlabelled by
        // project rather than dropped.
        let orphans: Vec<_> = self
            .m8
            .notes
            .iter()
            .filter(|n| {
                n.scope == NoteScope::Project
                    && n.deleted_at.is_none()
                    && !claimed.contains(n.id.as_str())
            })
            .collect();
        bucket(&mut buckets, "Project".to_string(), orphans);
        bucket(
            &mut buckets,
            "Thread".to_string(),
            koko_core::projects::notes_in_scope(&self.m8.notes, NoteScope::Thread, None),
        );
        bucket(
            &mut buckets,
            String::new(),
            koko_core::projects::notes_in_scope(&self.m8.notes, NoteScope::Unknown, None),
        );
        Value::list(
            buckets
                .into_iter()
                .flat_map(|(label, notes)| {
                    notes.into_iter().map(move |n| {
                        // Thread notes name their thread when it is
                        // in the loaded list.
                        let scope = if n.scope == NoteScope::Thread
                            && let Some(thread) = n
                                .thread_id
                                .as_deref()
                                .and_then(|id| self.threads.iter().find(|t| t.id == id))
                            && !thread.title.trim().is_empty()
                        {
                            format!("Thread \u{b7} {}", thread.title.trim())
                        } else {
                            label.clone()
                        };
                        shapes::NoteRow {
                            key: n.id.clone(),
                            id: n.id.clone(),
                            title: n.title.clone(),
                            preview: n.preview.clone(),
                            scope,
                            pinned: n.pinned,
                            checklist: koko_core::projects::checklist_label(n),
                        }
                        .to_value()
                    })
                })
                .collect(),
        )
    }

    pub(crate) fn task_rows_value(&self) -> Value {
        Value::list(
            koko_core::projects::TASK_COLUMNS
                .iter()
                .flat_map(|status| {
                    koko_core::projects::tasks_in_column(&self.m8.tasks, *status)
                        .into_iter()
                        .map(|t| {
                            shapes::TaskRow {
                                key: t.id.clone(),
                                id: t.id.clone(),
                                task_key: t.key.clone(),
                                title: t.title.clone(),
                                status: t.status.as_str().to_string(),
                                priority: f64::from(t.priority),
                                live: koko_core::projects::task_is_live(t),
                            }
                            .to_value()
                        })
                        .collect::<Vec<_>>()
                })
                .collect(),
        )
    }

    /// The folded `git.log` page, only while it belongs to the
    /// selected thread — a previous thread's graph never shows.
    pub(crate) fn git_graph_page(&self) -> Option<&koko_protocol::projects::GitLogResult> {
        match (&self.m8.git_log, &self.selected_id) {
            (Some((thread_id, page)), Some(selected)) if thread_id == selected => Some(page),
            _ => None,
        }
    }

    pub(crate) fn git_graph_rows_value(&self) -> Value {
        let Some(page) = self.git_graph_page() else {
            return Value::list(Vec::new());
        };
        Value::list(
            koko_core::projects::graph_rows(&page.commits)
                .into_iter()
                .map(|r| {
                    shapes::GitGraphRow {
                        key: r.hash.clone(),
                        hash: r.hash.clone(),
                        short_hash: r.short_hash.clone(),
                        subject: r.subject.clone(),
                        author: r.author.clone(),
                        date: r.date.clone(),
                        refs: r.refs.join(", "),
                        lanes: koko_core::projects::graph_lane_glyphs(&r),
                        lane: f64::from(r.lane),
                        lane_count: f64::from(r.lane_count),
                        is_head: r.is_head,
                        is_merge: r.is_merge,
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    /// Empty-state line for the commit graph ("" while rows
    /// show, a fetch runs, or an error owns the surface).
    pub(crate) fn git_graph_empty_text(&self) -> String {
        if self.git_graph_loading || !self.git_graph_error.is_empty() {
            return String::new();
        }
        if self.selected_id.is_none() {
            return "Select a thread to see its commit graph.".to_string();
        }
        match self.git_graph_page() {
            None => "Commit history not loaded yet.".to_string(),
            Some(page) if page.commits.is_empty() => {
                if self.git_graph_query.trim().is_empty() {
                    "No commits yet.".to_string()
                } else {
                    format!(
                        "No commits match \u{201c}{}\u{201d}.",
                        self.git_graph_query.trim()
                    )
                }
            }
            Some(_) => String::new(),
        }
    }

    /// Issues `git.log` for the selected thread's checkout
    /// through the typed M8 link; the answer folds into
    /// `ProjectsState::git_log` (stale searches drop in the
    /// link). Params are recorded via `begin_git_log` so the
    /// load-more footer can page the same search. No thread
    /// or not live: no call, not loading.
    pub(crate) fn git_graph_fetch(&mut self) -> Vec<String> {
        let Some(thread_id) = self.selected_id.clone() else {
            self.git_graph_loading = false;
            return Vec::new();
        };
        if !self.link.is_live() {
            self.git_graph_loading = false;
            return Vec::new();
        }
        self.git_graph_loading = true;
        self.git_graph_error.clear();
        let params = projects::git_log_params(&thread_id, &self.git_graph_query);
        match self.m8.begin_git_log(params) {
            Some(effect) => self.link.call_m8(effect.method, effect.params).send,
            None => {
                self.git_graph_loading = false;
                Vec::new()
            }
        }
    }

    /// Whether the graph footer offers another page: the
    /// folded graph belongs to the selected thread, paging
    /// recorded that same thread+query, the daemon said more
    /// exist, and no page is in flight. A first page folded
    /// without recorded params offers nothing rather than
    /// paging the wrong query; a dock history page records
    /// its unsearched params, so it only offers load-more
    /// while the graph search text is likewise empty.
    pub(crate) fn git_graph_can_load_more(&self) -> bool {
        let paging = &self.m8.git_log_paging;
        if paging.loading || !paging.has_more || self.git_graph_page().is_none() {
            return false;
        }
        let Some(params) = &paging.params else {
            return false;
        };
        let query = self.git_graph_query.trim();
        self.selected_id.as_deref() == Some(params.thread_id.as_str())
            && params.query.as_deref().unwrap_or_default() == query
    }

    /// Issues the next `git.log` page for the graph footer.
    /// The answer appends via `GitLogPage`; a failure keeps
    /// `has_more`, so the footer retries the same page.
    pub(crate) fn git_graph_load_more(&mut self) -> Vec<String> {
        if !self.link.is_live() || !self.git_graph_can_load_more() {
            return Vec::new();
        }
        match self.m8.git_log_next_page() {
            Some(effect) => {
                self.git_graph_loading = true;
                self.git_graph_error.clear();
                self.link.call_m8(effect.method, effect.params).send
            }
            None => Vec::new(),
        }
    }

    /// Folds a `git.log` next page; returns whether it was
    /// accepted. Only the selected thread's page folds, and
    /// core drops a page at an unexpected offset (stale
    /// search, duplicate) leaving the graph untouched.
    pub(crate) fn fold_git_log_page_event(
        &mut self,
        thread_id: String,
        offset: u32,
        result: koko_protocol::projects::GitLogResult,
    ) -> bool {
        if !self
            .selected_id
            .as_deref()
            .is_some_and(|id| same_id(id, &thread_id))
        {
            return false;
        }
        if !self
            .m8
            .fold_git_log_page(thread_id.trim().to_string(), offset, result)
        {
            return false;
        }
        self.git_graph_loading = false;
        self.git_graph_error.clear();
        true
    }

    /// Folds a `threads.find` next page into the find bar;
    /// returns whether it was accepted. Only the thread the
    /// search was issued for appends, and core drops a page
    /// that does not continue the current search. The current
    /// hit index is kept (no jump on append).
    pub(crate) fn fold_thread_find_page_event(
        &mut self,
        thread_id: &str,
        offset: u32,
        result: &koko_protocol::projects::ThreadsFindResult,
    ) -> bool {
        if !same_id(&self.shell.find.thread_id, thread_id) {
            return false;
        }
        self.shell
            .find
            .state
            .append_result(find_result_surfaces(result), offset)
    }

    pub(crate) fn picker_rows(rows: Vec<(String, String, bool)>) -> Value {
        Value::list(
            rows.into_iter()
                .map(|(id, label, selected)| {
                    shapes::PickerRow {
                        key: id.clone(),
                        id,
                        label,
                        selected,
                    }
                    .to_value()
                })
                .collect(),
        )
    }

    pub(crate) fn editor_project_rows_value(&self) -> Value {
        Self::picker_rows(
            self.m8
                .projects
                .iter()
                .map(|p| {
                    (
                        p.id.clone(),
                        p.name.clone(),
                        p.id == self.m8_editor.project_id,
                    )
                })
                .collect(),
        )
    }

    pub(crate) fn editor_provider_rows_value(&self) -> Value {
        Self::picker_rows(
            self.composer
                .providers
                .iter()
                .filter(|p| p.available)
                .map(|p| {
                    (
                        p.kind.clone(),
                        if p.display_name.is_empty() {
                            koko_core::composer::provider_label(&p.kind)
                        } else {
                            p.display_name.clone()
                        },
                        p.kind == self.m8_editor.provider_kind,
                    )
                })
                .collect(),
        )
    }

    pub(crate) fn editor_model_rows_value(&self) -> Value {
        let Some(status) = self
            .composer
            .providers
            .iter()
            .find(|p| p.kind == self.m8_editor.provider_kind)
        else {
            return Value::list(vec![]);
        };
        let mut rows = vec![(
            String::new(),
            "Agent default".to_string(),
            self.m8_editor.model.is_empty(),
        )];
        rows.extend(status.models.iter().map(|m| {
            (
                m.id.clone(),
                if m.display_name.is_empty() {
                    m.id.clone()
                } else {
                    m.display_name.clone()
                },
                m.id == self.m8_editor.model,
            )
        }));
        Self::picker_rows(rows)
    }
}
