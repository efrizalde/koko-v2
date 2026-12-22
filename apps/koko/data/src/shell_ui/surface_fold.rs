//! Folding surface-call results for shell tags.
//! Split from `shell_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use serde::Deserialize;

use super::*;

/// The generation a surface tag (or an already-mapped key)
/// counts under: bases folding into one slot share theirs,
/// so a newer ask of any of them supersedes the rest.
fn surface_generation_key(base: &str) -> std::borrow::Cow<'_, str> {
    // Archive and its undo are one slot per thread: an
    // archive answer landing after that thread's undo must
    // not resurrect the archived bar, and vice versa, but
    // archiving a second thread supersedes nothing about
    // the first (its failure still has to resync).
    if let Some(thread_id) = base.strip_prefix("threads.unarchive:") {
        return std::borrow::Cow::Owned(format!("threads.archive:{thread_id}"));
    }
    std::borrow::Cow::Borrowed(match base {
        "worktree.inspect" | "worktree.remove" => "worktree",
        "settings.integrations.changed" => "settings.integrations",
        // The network status slot paints from the status
        // fetch and from every network mutation's answer:
        // whichever was asked later supersedes the rest,
        // so an older answer cannot repaint the machines
        // (or clear a code shown since) over the newer.
        "settings.network.changed" => "settings.network.status",
        // The coordinator harness slot: a switch and a
        // redo-setup both replace the coordinator thread,
        // so whichever was asked later supersedes the
        // other (a stale setup must not select its thread
        // over a newer switch, nor paint its error).
        "coordinator.setup" => "coordinator.switch",
        // The space name entry is one slot whether it
        // creates or renames: a stale answer must not take
        // or clear the entry opened since it was asked
        // (moving that entry's project into the old space).
        "spaces.update" => "spaces.create",
        // Archive and its undo are one slot: an archive
        // answer landing after the undo must not resurrect
        // the archived bar, and vice versa.
        "threads.unarchive" => "threads.archive",
        "settings.daemon_update.status"
        | "settings.daemon_update.check"
        | "settings.daemon_update.run" => "settings.daemon_update",
        "settings.storage.stats" | "settings.storage.reclaim" => "settings.storage",
        // The onboarding scan/import and their polls fold
        // into one slot each: a rescan or a new import
        // supersedes the previous run's poll answers.
        "onboarding.scan_get" => "onboarding.scan",
        "onboarding.import_get" => "onboarding.import",
        _ if base.starts_with("sessions.list:") => "sessions.list",
        _ => base,
    })
}

/// Whether a folded terminal create takes focus.
enum TerminalFocus {
    /// Latest create: panel and active tab follow it.
    Take,
    /// Superseded create: register only, focus stays.
    Keep,
}

impl Koko {
    /// Bumps and returns the generation for a repeated
    /// surface call; the issue site tags the call
    /// `<base>#<generation>` so its answer can be told
    /// apart from a newer ask of the same surface.
    pub(crate) fn next_surface_generation(&mut self, key: &str) -> u64 {
        let generation = self
            .shell
            .surface_generations
            .entry(surface_generation_key(key).to_string())
            .or_insert(0);
        *generation = generation.wrapping_add(1);
        *generation
    }

    /// Invalidates answers still in flight for a surface
    /// without issuing a new ask (the surface closed or
    /// its context moved on).
    pub(crate) fn invalidate_surface(&mut self, key: &str) {
        self.next_surface_generation(key);
    }

    /// The generation-tagged tag for one ask of a repeated
    /// surface call, for issue sites outside the shell
    /// (settings and the add-project picker fold through
    /// `surface_tag_current` the same way).
    pub(crate) fn tagged_surface(&mut self, base: &str) -> String {
        format!("{base}#{}", self.next_surface_generation(base))
    }

    /// The base tag to fold, or `None` when the answer is
    /// stale: a newer ask of the same surface was issued
    /// after this one, so folding it would paint the old
    /// query/thread/dialog over the current one (and clear
    /// the newer ask's loading state). Untagged calls fold
    /// as before. Surfaces folding into one slot share a
    /// generation (`surface_generation_key`): the worktree
    /// dialog, the per-provider `sessions.list` calls of
    /// one fetch, the integrations list and its change
    /// call, the daemon-update busy slot, and the storage
    /// phase.
    pub(crate) fn surface_tag_current(&self, tag: &str) -> Option<String> {
        let Some((base, generation)) = tag.rsplit_once('#') else {
            return Some(tag.to_string());
        };
        let Ok(generation) = generation.parse::<u64>() else {
            return Some(tag.to_string());
        };
        let key = surface_generation_key(base);
        (self.shell.surface_generations.get(key.as_ref()) == Some(&generation))
            .then(|| base.to_string())
    }

    /// Subscribes a known terminal that is not already
    /// subscribed, tagged per terminal: a refused
    /// subscribe leaves the tab open with no output ever
    /// arriving, so its failure must name the terminal
    /// it starves (and a re-subscribe supersedes the
    /// earlier ask). Already-subscribed terminals are
    /// not re-asked: a second subscription could replay
    /// or duplicate output. The flag clears on refusal
    /// and on disconnect, so the next list retries.
    fn shell_terminal_subscribe(&mut self, id: &str) -> Vec<String> {
        let Some(terminal) = self
            .shell
            .terminals
            .iter_mut()
            .find(|terminal| crate::same_id(&terminal.id, id))
        else {
            return Vec::new();
        };
        if terminal.subscribed {
            return Vec::new();
        }
        terminal.subscribed = true;
        let id = terminal.id.clone();
        let tag = self.tagged_surface(&format!("terminals.subscribe:{id}"));
        self.link
            .surface_call(
                &tag,
                methods::terminals::SUBSCRIBE,
                json!({ "terminal_id": id }),
            )
            .send
    }

    /// Folds a `terminals.create` answer: registers and
    /// subscribes the terminal, opening its tab; `focus`
    /// decides whether it also takes the panel/active tab
    /// (a superseded create keeps the newer one's focus).
    fn shell_terminal_created(
        &mut self,
        store: &Store,
        result: &Json,
        focus: TerminalFocus,
    ) -> Vec<String> {
        let mut frames = Vec::new();
        // A blank id subscribes/opens nothing; a
        // padded one folds so output folds and the
        // subscribe names the canonical terminal.
        if let Ok(info) = TerminalInfo::deserialize(result)
            && let Some(id) = crate::canonical_id(&info.id)
        {
            let thread_id = info.thread_id.trim().to_string();
            let title = if info.command.trim().is_empty() {
                "Terminal".to_string()
            } else {
                info.command.trim().to_string()
            };
            if !self
                .shell
                .terminals
                .iter()
                .any(|t| crate::same_id(&t.id, &id))
            {
                self.shell.terminals.push(TerminalUi {
                    id: id.clone(),
                    thread_id: thread_id.clone(),
                    title: title.clone(),
                    lines: Vec::new(),
                    partial: String::new(),
                    running: info.running,
                    subscribed: false,
                    input: String::new(),
                });
            }
            frames.extend(self.shell_terminal_subscribe(&id));
            // The tab opens either way (the terminal
            // exists); only the latest create takes the
            // panel and the active tab.
            let key = dock_tab_open(
                &mut self.shell.dock.tabs,
                DockTab::new(TabKind::Terminal, title, thread_id, id),
            );
            if matches!(focus, TerminalFocus::Take) {
                self.shell.dock.choose_panel(ShellPanel::Activity);
                self.shell.dock.active_tab = key;
            }
        } else if matches!(focus, TerminalFocus::Take) {
            // The daemon answered without naming a
            // terminal: no tab opens, and without a
            // word the press looks ignored. A superseded
            // create stays silent; the newer ask owns
            // the surface.
            self.shell_push_toast(
                store,
                ToastKind::Notice,
                "Unable to create terminal".to_string(),
                "The daemon returned no terminal.".to_string(),
                self.selected_id.clone(),
                ToastAction::None,
                Some(DEFAULT_TOAST_TTL_MS),
            );
        }
        frames
    }

    /// Folds a surface-call result for shell tags.
    #[allow(
        clippy::too_many_lines,
        reason = "single surface builder, splitting scatters it"
    )]
    pub fn shell_on_surface(&mut self, store: &Store, tag: &str, result: &Json) -> Vec<String> {
        let mut frames = Vec::new();
        let Some(base) = self.surface_tag_current(tag) else {
            // A superseded terminal create still registers
            // its terminal (it exists on the daemon and
            // output needs the subscribe); it just must
            // not steal focus from the newer create.
            if tag.rsplit_once('#').is_some_and(|(base, generation)| {
                base == "terminals.create" && generation.parse::<u64>().is_ok()
            }) {
                return self.shell_terminal_created(store, result, TerminalFocus::Keep);
            }
            return frames;
        };
        // A project update tags its project
        // (`projects.update:<id>`): updates of different
        // projects supersede only their own slot.
        let update_project = base.strip_prefix("projects.update:").map(str::to_string);
        // A worktree removal tags its child and a PR merge
        // its number, for the same per-slot reason.
        let worktree_child = base
            .strip_prefix("delegations.worktree_remove:")
            .map(str::to_string);
        let merge_number = base
            .strip_prefix("github.pr.action:")
            .and_then(|number| number.parse::<u64>().ok())
            .filter(|number| *number > 0);
        // Archive/undo tag their thread, for the same
        // per-slot reason (and so the answer can be checked
        // against the thread the ask named).
        let archive_thread = base.strip_prefix("threads.archive:").map(str::to_string);
        let unarchive_thread = base.strip_prefix("threads.unarchive:").map(str::to_string);
        let tag = if update_project.is_some() {
            "projects.update"
        } else if worktree_child.is_some() {
            "delegations.worktree_remove"
        } else if merge_number.is_some() {
            "github.pr.action"
        } else if archive_thread.is_some() {
            "threads.archive"
        } else if unarchive_thread.is_some() {
            "threads.unarchive"
        } else {
            base.as_str()
        };
        match tag {
            "threads.archive" => {
                // A padded id is the canonical thread, not
                // a stranger the selection never matches.
                // The answer must name the thread the ask
                // named: another thread's summary would
                // paint its archived bar over this one.
                let answered = ThreadSummary::deserialize(result)
                    .ok()
                    .and_then(crate::canonical_thread)
                    .filter(|thread| {
                        archive_thread
                            .as_deref()
                            .is_none_or(|asked| crate::same_id(asked, &thread.id))
                    });
                match answered {
                    Some(thread)
                        if self
                            .selected_id
                            .as_deref()
                            .is_some_and(|selected| crate::same_id(selected, &thread.id)) =>
                    {
                        self.shell.archived_selected = Some(thread);
                    }
                    // Archiving an unselected thread paints
                    // no bar; that answer is complete.
                    Some(_) => {}
                    // A success naming no (or another)
                    // thread settles nothing: the row left
                    // optimistically, so resync like the
                    // failure fold instead of trusting it.
                    None => {
                        if let Some(thread_id) = &archive_thread
                            && self
                                .shell
                                .archived_selected
                                .as_ref()
                                .is_some_and(|thread| crate::same_id(&thread.id, thread_id))
                        {
                            self.shell.archived_selected = None;
                        }
                        frames.extend(self.link.refresh_threads(None).send);
                    }
                }
            }
            "threads.unarchive" => {
                if let Ok(thread) = ThreadSummary::deserialize(result)
                    && let Some(id) = crate::canonical_id(&thread.id)
                    && unarchive_thread
                        .as_deref()
                        .is_none_or(|asked| crate::same_id(asked, &id))
                {
                    frames.extend(self.upsert_thread(thread, ThreadSource::Snapshot));
                    // The bar/row clear only once the undo
                    // landed: clearing them at ask time left
                    // a failed undo with neither, though the
                    // thread stayed archived on the daemon.
                    if self
                        .shell
                        .archived_selected
                        .as_ref()
                        .is_some_and(|archived| crate::same_id(&archived.id, &id))
                    {
                        self.shell.archived_selected = None;
                    }
                    self.shell
                        .archived
                        .rows
                        .retain(|row| !crate::same_id(&row.id, &id));
                    if self
                        .selected_id
                        .as_deref()
                        .is_some_and(|selected| crate::same_id(selected, &id))
                    {
                        frames.extend(self.shell_select_thread(&id));
                    }
                } else {
                    // The bar/row stay, as on failure; say
                    // why instead of looking ignored.
                    self.shell.archived.error =
                        "Unable to restore thread: the daemon returned no thread.".to_string();
                }
            }
            "threads.release" => {
                if self.shell.pending_release {
                    self.shell.pending_release = false;
                    self.shell_push_toast(
                        store,
                        ToastKind::Released,
                        RELEASE_TOAST.0.to_string(),
                        RELEASE_TOAST.1.to_string(),
                        self.selected_id.clone(),
                        ToastAction::None,
                        Some(DEFAULT_TOAST_TTL_MS),
                    );
                }
            }
            "archived.search" => {
                self.shell.archived.loading = false;
                if let Ok(found) = koko_protocol::model::ThreadsSearchResult::deserialize(result) {
                    let now_days =
                        (self.last_now_ms + self.utc_offset_min * 60_000).div_euclid(86_400_000);
                    let appending = self.shell.archived.cursor.is_some();
                    // Row ids are picked/restored verbatim:
                    // padded twins the canonical thread, a
                    // blank id names none, a repeat lists
                    // once (also against the appended page).
                    let mut seen: HashSet<String> = if appending {
                        self.shell
                            .archived
                            .rows
                            .iter()
                            .map(|row| row.id.clone())
                            .collect()
                    } else {
                        HashSet::new()
                    };
                    let mut rows: Vec<ArchivedRow> = found
                        .threads
                        .into_iter()
                        .filter(|hit| {
                            hit.thread.status == ThreadStatus::Archived && !hit.thread.is_child()
                        })
                        .filter_map(|hit| {
                            let id = crate::canonical_id(&hit.thread.id)?;
                            if !seen.insert(id.clone()) {
                                return None;
                            }
                            let title = thread_title(&hit.thread);
                            let project_name =
                                project_name_of(&self.projects, hit.thread.project_id.trim());
                            Some(ArchivedRow {
                                id,
                                title,
                                detail: hit.snippet.unwrap_or_else(|| "Title match".to_string()),
                                project_name,
                                updated_at: hit.thread.updated_at,
                            })
                        })
                        .collect();
                    rows = archived_date_filter(rows, &self.shell.archived.date_range, now_days);
                    if appending {
                        self.shell.archived.rows.extend(rows);
                    } else {
                        self.shell.archived.rows = rows;
                        self.shell.archived.selected = 0;
                    }
                    // A blank cursor pages nowhere; a padded
                    // one rides verbatim to the next fetch.
                    self.shell.archived.cursor = result
                        .get("next_cursor")
                        .and_then(Json::as_str)
                        .and_then(crate::canonical_id);
                    self.shell.archived.has_more = self.shell.archived.cursor.is_some();
                    self.shell.archived.error.clear();
                } else {
                    // Rows/cursor from the last good page
                    // stay, as on failure; an unreadable
                    // answer is not an empty result.
                    self.shell.archived.error = "Unable to search archived threads.".to_string();
                }
            }
            "palette.search" => {
                self.shell.palette.searching = false;
                if let Ok(found) = koko_protocol::model::ThreadsSearchResult::deserialize(result) {
                    // Hit ids are picked verbatim: fold
                    // padded, drop blank, list repeats once.
                    let mut seen = HashSet::new();
                    self.shell.palette.hits = found
                        .threads
                        .into_iter()
                        .filter_map(|mut hit| {
                            hit.thread = crate::canonical_thread(hit.thread)?;
                            seen.insert(hit.thread.id.clone()).then_some(hit)
                        })
                        .collect();
                } else {
                    // The previous query's hits must not
                    // read as this query's answer.
                    self.shell.palette.hits.clear();
                }
            }
            "coordinator.open" => {
                // A blank thread id names no winner: the
                // resend would address the opening message
                // to nobody.
                if let Ok(opened) = CoordinatorOpenResult::deserialize(result)
                    && crate::canonical_id(&opened.thread.id).is_some()
                {
                    let pending = self.shell.coord_pending.take();
                    let optimistic = pending
                        .as_ref()
                        .map(|pending| pending.optimistic_id.clone())
                        .unwrap_or_default();
                    let decision = decide_after_open(&optimistic, &opened);
                    frames.extend(self.upsert_thread(opened.thread, ThreadSource::Snapshot));
                    match decision {
                        CoordinatorSendDecision::Opened { thread_id, .. } => {
                            frames.extend(self.shell_select_thread(&thread_id));
                        }
                        CoordinatorSendDecision::ResendToWinner { thread_id } => {
                            frames.extend(self.shell_select_thread(&thread_id));
                            if let Some(pending) = pending {
                                let message = UserMessage {
                                    parts: vec![ContentPart::Text {
                                        text: pending.opening_text,
                                    }],
                                };
                                let message_id = self.next_id(store);
                                frames.extend(
                                    self.link
                                        .send_message(&thread_id, &message, &message_id)
                                        .send,
                                );
                            }
                        }
                        _ => {}
                    }
                    self.shell.coord_error.clear();
                } else {
                    // No winner named: the pending open
                    // would read busy forever and the
                    // opening text would vanish with it.
                    // Settle like the failure fold.
                    self.shell.coord_pending = None;
                    self.shell.coord_error =
                        "Unable to open Coordinator: the daemon returned no thread.".to_string();
                }
            }
            "coordinator.switch" | "coordinator.setup" => {
                if let Ok(thread) = ThreadSummary::deserialize(result)
                    && let Some(id) = crate::canonical_id(&thread.id)
                {
                    frames.extend(self.upsert_thread(thread, ThreadSource::Snapshot));
                    if tag == "coordinator.setup" {
                        frames.extend(self.shell_select_thread(&id));
                    }
                    self.shell.coord_error.clear();
                } else {
                    self.shell.coord_error =
                        "Unable to switch Coordinator: the daemon returned no thread.".to_string();
                }
            }
            "coordinator.refresh" => {
                self.shell.coord_refreshing = false;
                // An answer naming no count is not a
                // count of none: keep the last known
                // reading instead of clearing it.
                if let Some(tokens) = result
                    .get("context_used_tokens")
                    .or_else(|| result.get("tokens"))
                    .or_else(|| result.get("used_tokens"))
                    .and_then(Json::as_u64)
                {
                    self.shell.coord_context_tokens = Some(tokens);
                    self.shell.coord_error.clear();
                } else {
                    self.shell.coord_error = "Unable to refresh Coordinator.".to_string();
                }
            }
            "sessions.resume" => {
                self.shell.sessions.dialog.opening = false;
                let thread = ThreadSummary::deserialize(result).ok().or_else(|| {
                    result
                        .get("thread")
                        .and_then(|thread| ThreadSummary::deserialize(thread).ok())
                });
                // A blank id resumes nothing and must not
                // close the dialog over a pick nobody made;
                // a padded one selects its canonical thread.
                if let Some(thread) = thread
                    && let Some(id) = crate::canonical_id(&thread.id)
                {
                    frames.extend(self.upsert_thread(thread, ThreadSource::Snapshot));
                    self.shell.sessions.open = false;
                    self.shell.sessions.error.clear();
                    frames.extend(self.shell_select_thread(&id));
                } else {
                    // The dialog stays, as on failure; say
                    // why instead of looking ignored.
                    self.shell.sessions.error =
                        "Unable to resume session: the daemon returned no thread.".to_string();
                }
            }
            "projects.update" => {
                if let Ok(mut project) = ProjectSummary::deserialize(result)
                    && let Some(id) = crate::canonical_id(&project.id)
                    // The answer must name the project the
                    // ask named: a mismatched id would paint
                    // one project's row over another's slot.
                    && update_project
                        .as_deref()
                        .is_none_or(|asked| crate::same_id(asked, &id))
                    && let Some(existing) = self
                        .projects
                        .iter_mut()
                        .find(|p| crate::same_id(&p.id, &id))
                {
                    project.id = id;
                    project.path = project.path.trim().to_string();
                    project.space_id = project
                        .space_id
                        .and_then(|space| crate::canonical_id(&space));
                    *existing = project;
                } else {
                    // The optimistic edit is unconfirmed
                    // (unreadable, mismatched, or for a
                    // project no longer listed): resync
                    // like the failure fold.
                    frames.extend(self.link.refresh_projects().send);
                }
            }
            "projects.remove" => {
                frames.extend(self.link.refresh_projects().send);
            }
            "spaces.list" => {
                if let Ok(list) = SpacesListResult::deserialize(result) {
                    self.shell.spaces_loaded = true;
                    let mut spaces = crate::dedupe_by_id(
                        list.spaces
                            .into_iter()
                            .map(|mut space| {
                                space.name = space.name.trim().to_string();
                                space.color = space.color.trim().to_string();
                                space
                            })
                            .collect(),
                        |space| &mut space.id,
                    );
                    spaces.sort_by_key(|space| space.position);
                    self.shell.spaces = spaces;
                } else {
                    // An unreadable list is not an empty
                    // one, and must not claim spaces are
                    // supported: keep the cache and say so,
                    // as a refused list does.
                    self.shell_push_toast(
                        store,
                        ToastKind::Notice,
                        "Unable to load spaces".to_string(),
                        "The daemon returned no space list.".to_string(),
                        self.selected_id.clone(),
                        ToastAction::None,
                        Some(DEFAULT_TOAST_TTL_MS),
                    );
                }
            }
            "spaces.create" => {
                let created = Space::deserialize(result).ok();
                if let Some(entry) = self.shell.new_space.take() {
                    frames.extend(self.shell_refresh_spaces());
                    if let Some(space) = created
                        && let Some(space_id) = crate::canonical_id(&space.id)
                        && let Some(project_id) = crate::canonical_id(&entry.project_id)
                    {
                        frames.extend(self.shell_move_project_space(
                            store,
                            &project_id,
                            Some(space_id),
                            MoveAnnouncement::Announce,
                        ));
                    } else if crate::canonical_id(&entry.project_id).is_some() {
                        // A move was owed (a palette create
                        // owes none) but the entry closed
                        // without it: without a word the
                        // create looks like it did both.
                        self.shell_push_toast(
                            store,
                            ToastKind::Notice,
                            "Project not moved".to_string(),
                            "The daemon returned no space to move it into.".to_string(),
                            self.selected_id.clone(),
                            ToastAction::None,
                            Some(DEFAULT_TOAST_TTL_MS),
                        );
                    }
                }
            }
            "spaces.update" => {
                self.shell.new_space = None;
                frames.extend(self.shell_refresh_spaces());
            }
            "worktree.inspect" | "worktree.remove" => {
                if let Some(worktree) = &mut self.shell.worktree {
                    worktree.busy = false;
                    // An answer naming no `exists` is not
                    // a removed worktree: folding it as
                    // one cleared the thread's worktree
                    // and the dialog's inspection.
                    if result.get("exists").and_then(Json::as_bool).is_none() {
                        worktree.error = "Unable to inspect worktree.".to_string();
                    } else {
                        worktree.error.clear();
                        worktree.inspection = Some(WorktreeInspection::from_json(result));
                        worktree.force = false;
                        let exists = worktree
                            .inspection
                            .as_ref()
                            .is_some_and(|inspection| inspection.exists);
                        if !exists
                            && let Some(thread) = self
                                .threads
                                .iter_mut()
                                .find(|t| crate::same_id(&t.id, &worktree.thread_id))
                        {
                            thread.worktree = None;
                        }
                    }
                }
            }
            "delegations.worktree_remove" => {
                // The answer must name the child the ask
                // named: a mismatched id would upsert a
                // stranger's summary over that child's slot.
                if let Ok(thread) = ThreadSummary::deserialize(result)
                    && let Some(id) = crate::canonical_id(&thread.id)
                    && worktree_child
                        .as_deref()
                        .is_none_or(|asked| crate::same_id(asked, &id))
                {
                    frames.extend(self.upsert_thread(thread, ThreadSource::Snapshot));
                    self.shell.changes.status_error.clear();
                } else {
                    // As on failure: the child row still
                    // shows its worktree, so say why.
                    self.shell.changes.status_error =
                        "Unable to remove worktree: the daemon returned no thread.".to_string();
                }
            }
            "github.pr.action" => {
                if let Some(number) = merge_number {
                    // The cached detail still reads open;
                    // drop it (and its requested marker) so
                    // the next transcript fold refetches the
                    // merged state.
                    self.pr_details.retain(|(_, cached), _| *cached != number);
                    self.pr_requested.retain(|(_, cached)| *cached != number);
                    self.shell_push_toast(
                        store,
                        ToastKind::PullRequest,
                        "Pull request merged".to_string(),
                        format!("#{number} merged into its base branch."),
                        self.selected_id.clone(),
                        ToastAction::None,
                        Some(DEFAULT_TOAST_TTL_MS),
                    );
                    if self.shell.dock.open && self.shell.dock.active_panel == ShellPanel::Changes {
                        frames.extend(self.shell_changes_refresh());
                    }
                }
            }
            "terminals.create" => {
                frames.extend(self.shell_terminal_created(store, result, TerminalFocus::Take));
            }
            _ if base.starts_with("terminals.input:") => {
                // The send landed: drop its stashed line
                // (a failure would have restored it).
                self.shell.terminal_pending_inputs.remove(&base);
            }
            _ if base.starts_with("terminals.subscribe:") => {
                // The ask already marked the terminal; the
                // landed answer confirms it (a refusal
                // clears the flag for the next list).
                if let Some(id) = base.strip_prefix("terminals.subscribe:")
                    && let Some(terminal) = self
                        .shell
                        .terminals
                        .iter_mut()
                        .find(|terminal| crate::same_id(&terminal.id, id))
                {
                    terminal.subscribed = true;
                }
            }
            "terminals.list" => {
                if let Some(items) = result.get("terminals").and_then(Json::as_array) {
                    // A repeat (padded twin included) lists
                    // and subscribes once.
                    let mut seen = HashSet::new();
                    for item in items {
                        let Ok(info) = TerminalInfo::deserialize(item) else {
                            continue;
                        };
                        let Some(id) = crate::canonical_id(&info.id) else {
                            continue;
                        };
                        if !seen.insert(id.clone()) {
                            continue;
                        }
                        if let Some(terminal) = self
                            .shell
                            .terminals
                            .iter_mut()
                            .find(|terminal| crate::same_id(&terminal.id, &id))
                        {
                            // The daemon's word settles a
                            // terminal that stopped elsewhere;
                            // it never resurrects one already
                            // seen exited (that answer predates
                            // the exit). Blank fields clobber
                            // nothing known.
                            if !info.running {
                                terminal.running = false;
                            }
                            if !info.thread_id.trim().is_empty() {
                                terminal.thread_id = info.thread_id.trim().to_string();
                            }
                            if !info.command.trim().is_empty() {
                                terminal.title = info.command.trim().to_string();
                            }
                        } else {
                            self.shell.terminals.push(TerminalUi {
                                id: id.clone(),
                                thread_id: info.thread_id.trim().to_string(),
                                title: if info.command.trim().is_empty() {
                                    "Terminal".to_string()
                                } else {
                                    info.command.trim().to_string()
                                },
                                lines: Vec::new(),
                                partial: String::new(),
                                running: info.running,
                                subscribed: false,
                                input: String::new(),
                            });
                        }
                        // A listed terminal nobody subscribed
                        // (another client, an earlier session,
                        // a refused or socket-lost subscribe)
                        // would sit silent forever: subscribe
                        // it now, exited ones included, as
                        // creation does. Already-subscribed
                        // terminals are not re-asked.
                        frames.extend(self.shell_terminal_subscribe(&id));
                    }
                } else {
                    // A success answer naming no list is not
                    // an empty list: the cache stays and the
                    // failure surfaces, as a refused list
                    // does.
                    self.shell_push_toast(
                        store,
                        ToastKind::Notice,
                        "Unable to load terminals".to_string(),
                        "The daemon returned no terminal list.".to_string(),
                        self.selected_id.clone(),
                        ToastAction::None,
                        Some(DEFAULT_TOAST_TTL_MS),
                    );
                }
            }
            "tasks.list" => {
                self.shell.tasks_loading = false;
                // The panel rows answer the selected thread:
                // a list fetched for a thread since left (no
                // newer fetch issued) must not paint its
                // tasks under the new selection.
                if !self.shell.tasks_thread.is_empty()
                    && self
                        .selected_id
                        .as_deref()
                        .is_none_or(|selected| !crate::same_id(selected, &self.shell.tasks_thread))
                {
                    return frames;
                }
                if let Some(items) = result.get("tasks").and_then(Json::as_array) {
                    let tasks: Vec<TaskSummary> = items
                        .iter()
                        .filter_map(|item| TaskSummary::deserialize(item).ok())
                        .map(|mut task| {
                            task.thread_id = task.thread_id.trim().to_string();
                            task.kind = task.kind.trim().to_string();
                            task.status = task.status.trim().to_string();
                            task
                        })
                        .collect();
                    self.shell.tasks = crate::dedupe_by_id(tasks, |task| &mut task.id);
                } else {
                    // No list named is not an empty list:
                    // the cached tasks stay and the
                    // failure surfaces, as a refused list
                    // does.
                    self.shell_push_toast(
                        store,
                        ToastKind::Notice,
                        "Unable to load tasks".to_string(),
                        "The daemon returned no task list.".to_string(),
                        self.selected_id.clone(),
                        ToastAction::None,
                        Some(DEFAULT_TOAST_TTL_MS),
                    );
                }
            }
            "tasks.stop" => {
                frames.extend(self.shell_tasks_fetch());
            }
            "usage.summary" => {
                self.shell.usage.loading = false;
                if let Ok(summary) = UsageSummaryResult::deserialize(result) {
                    self.shell.usage.buckets =
                        crate::dedupe_by_id(summary.buckets, |bucket| &mut bucket.key);
                    // The error slot is shared with the
                    // limits read issued beside this one:
                    // clearing it here erased a limits
                    // refusal that landed first, leaving
                    // stale limit rows reading current. The
                    // fetch clears the slot at issue time.
                } else {
                    // Cached buckets stay, as on failure;
                    // an unreadable answer is not zero
                    // usage.
                    self.shell.usage.error = "Unable to load usage.".to_string();
                }
            }
            "usage.limits" => {
                // Any junk stored here wiped the cached
                // limits to empty rows with no word: an
                // unreadable answer settles like its
                // failure fold, cache kept. (The settings
                // panel already reads it this way.)
                if koko_protocol::settings::UsageLimitsResult::deserialize(result).is_ok() {
                    self.shell.usage.limits = result.clone();
                } else {
                    self.shell.usage.loading = false;
                    self.shell.usage.error = "Unable to load usage limits.".to_string();
                }
            }
            "usage.limits.changed" => {
                // The push is newer than any limits fetch
                // still in flight: its answer must not
                // repaint the older limits over the push.
                // An unreadable push is no newer word: it
                // neither wipes the cache nor invalidates
                // the fetch that could still answer.
                if koko_protocol::settings::UsageLimitsResult::deserialize(result).is_ok() {
                    self.invalidate_surface("usage.limits");
                    self.shell.usage.limits = result.clone();
                }
            }
            "github.pr.create" => {
                self.shell.changes.pr_busy = false;
                let (title, body) = LocalCommand::PullRequest
                    .completion_toast()
                    .unwrap_or(("Pull request opened", "It is linked in the transcript."));
                self.shell_push_toast(
                    store,
                    ToastKind::PullRequest,
                    title.to_string(),
                    body.to_string(),
                    self.selected_id.clone(),
                    ToastAction::None,
                    Some(DEFAULT_TOAST_TTL_MS),
                );
                if let Some(number) = pr_number_from_json(result) {
                    let key = dock_tab_open(
                        &mut self.shell.dock.tabs,
                        DockTab::new(
                            TabKind::Pr,
                            format!("PR #{number}"),
                            self.selected_id.clone().unwrap_or_default(),
                            number.to_string(),
                        ),
                    );
                    self.shell.dock.active_tab = key;
                    self.shell.dock.open = true;
                }
                if self.shell.dock.open && self.shell.dock.active_panel == ShellPanel::Changes {
                    frames.extend(self.shell_changes_refresh());
                }
            }
            "dock.gitstatus" => {
                if self
                    .selected_id
                    .as_deref()
                    .is_some_and(|id| crate::same_id(id, &self.shell.changes.thread_id))
                {
                    match GitStatus::deserialize(result) {
                        Ok(status) => {
                            self.shell.changes.status = Some(crate::canonical_git_status(status));
                            self.shell.changes.status_error.clear();
                        }
                        Err(_) => {
                            self.shell.changes.status_error =
                                "Unable to load git status.".to_string();
                        }
                    }
                }
            }
            "dock.checkpoints" => {
                if self
                    .selected_id
                    .as_deref()
                    .is_some_and(|id| crate::same_id(id, &self.shell.changes.thread_id))
                {
                    let Ok(found) = CheckpointsResult::deserialize(result) else {
                        // Unreadable is not "no checkpoints":
                        // settle like the failure fold
                        // instead of loading forever.
                        if self.shell.changes.scope == ChangesScope::Turn {
                            self.shell.changes.loading = false;
                            self.shell.changes.loaded = true;
                            self.shell.changes.diff_error =
                                "Unable to load checkpoints.".to_string();
                        }
                        return frames;
                    };
                    // A checkpoint naming another thread is
                    // stale junk for this panel (picking it
                    // would diff that turn under this thread);
                    // a blank thread id is this panel's.
                    let panel_thread = self.shell.changes.thread_id.trim().to_string();
                    self.shell.changes.checkpoints = crate::dedupe_by_id(
                        found
                            .checkpoints
                            .into_iter()
                            .filter(|entry| {
                                entry.thread_id.trim().is_empty()
                                    || crate::same_id(&entry.thread_id, &panel_thread)
                            })
                            .map(|mut entry| {
                                entry.thread_id = panel_thread.clone();
                                entry.before = entry.before.trim().to_string();
                                entry.after = entry.after.and_then(|r| crate::canonical_id(&r));
                                entry.provider_turn_id = entry
                                    .provider_turn_id
                                    .and_then(|id| crate::canonical_id(&id));
                                entry.provider_turn_end = entry
                                    .provider_turn_end
                                    .and_then(|id| crate::canonical_id(&id));
                                entry.created_at = entry.created_at.trim().to_string();
                                entry
                            })
                            .collect(),
                        |entry| &mut entry.turn_id,
                    );
                    let known =
                        self.shell.changes.checkpoints.iter().any(|entry| {
                            crate::same_id(&entry.turn_id, &self.shell.changes.turn_id)
                        });
                    if !known {
                        self.shell.changes.turn_id = self
                            .shell
                            .changes
                            .checkpoints
                            .last()
                            .map(|entry| entry.turn_id.clone())
                            .unwrap_or_default();
                    }
                    if self.shell.changes.scope == ChangesScope::Turn {
                        if self.shell.changes.turn_id.is_empty() {
                            self.shell.changes.loading = false;
                            self.shell.changes.loaded = true;
                        } else {
                            frames.extend(self.shell_changes_fetch_diff());
                        }
                    }
                }
            }
            "dock.gitlog" => {
                if self
                    .selected_id
                    .as_deref()
                    .is_some_and(|id| crate::same_id(id, &self.shell.changes.thread_id))
                {
                    let Ok(found) = GitLogResult::deserialize(result) else {
                        // Unreadable is not an empty repo:
                        // settle like the failure fold
                        // instead of loading forever.
                        self.shell.changes.commits.clear();
                        self.shell.changes.commit.clear();
                        if self.shell.changes.scope == ChangesScope::Commit {
                            self.shell.changes.loading = false;
                            self.shell.changes.loaded = true;
                            self.shell.changes.diff_error = "Unable to load commits.".to_string();
                        }
                        return frames;
                    };
                    self.shell.changes.commits = crate::dedupe_by_id(
                        found
                            .commits
                            .into_iter()
                            .map(|mut entry| {
                                entry.author = entry.author.trim().to_string();
                                entry.date = entry.date.trim().to_string();
                                entry.subject = entry.subject.trim().to_string();
                                entry
                            })
                            .collect(),
                        |entry| &mut entry.hash,
                    );
                    let known = self
                        .shell
                        .changes
                        .commits
                        .iter()
                        .any(|entry| crate::same_id(&entry.hash, &self.shell.changes.commit));
                    if !known {
                        self.shell.changes.commit = self
                            .shell
                            .changes
                            .commits
                            .first()
                            .map(|entry| entry.hash.clone())
                            .unwrap_or_default();
                    }
                    if self.shell.changes.scope == ChangesScope::Commit {
                        if self.shell.changes.commit.is_empty() {
                            self.shell.changes.loading = false;
                            self.shell.changes.loaded = true;
                        } else {
                            frames.extend(self.shell_changes_fetch_diff());
                        }
                    }
                }
            }
            "dock.diff" => {
                if self
                    .selected_id
                    .as_deref()
                    .is_some_and(|id| crate::same_id(id, &self.shell.changes.thread_id))
                {
                    self.shell.changes.loading = false;
                    self.shell.changes.loaded = true;
                    match ThreadsDiffResult::deserialize(result) {
                        Ok(diff) => {
                            self.shell.changes.diff_error.clear();
                            self.shell.changes.diff_from = if diff.from.trim().is_empty() {
                                result
                                    .get("base")
                                    .and_then(Json::as_str)
                                    .unwrap_or_default()
                                    .trim()
                                    .to_string()
                            } else {
                                diff.from.trim().to_string()
                            };
                            // File paths are picked/patched
                            // verbatim: fold padded, drop
                            // blank, list repeats once.
                            self.shell.changes.files = crate::canonical_diff_files(diff.files);
                            let expanded = self.shell.changes.expanded_path.trim().to_string();
                            if !expanded.is_empty() {
                                if self
                                    .shell
                                    .changes
                                    .files
                                    .iter()
                                    .any(|file| file.path == expanded)
                                {
                                    frames.extend(self.shell_changes_fetch_patch(&expanded));
                                } else {
                                    self.shell.changes.expanded_path.clear();
                                    self.shell.changes.patch_state = "";
                                }
                            }
                        }
                        Err(_) => {
                            self.shell.changes.diff_error = "Unable to load changes.".to_string();
                        }
                    }
                }
            }
            "dock.patch" => {
                if self
                    .selected_id
                    .as_deref()
                    .is_some_and(|id| crate::same_id(id, &self.shell.changes.thread_id))
                {
                    match ThreadsDiffResult::deserialize(result) {
                        Ok(diff) => {
                            let binary = diff.files.iter().any(|file| {
                                file.path.trim() == self.shell.changes.expanded_path.trim()
                                    && file.binary
                            });
                            self.shell.changes.patch_truncated = diff.patch_truncated;
                            if binary {
                                self.shell.changes.patch_state = "binary";
                                self.shell.changes.patch_text.clear();
                            } else if diff.patch.is_empty() {
                                self.shell.changes.patch_state = "failed";
                                self.shell.changes.patch_text.clear();
                            } else {
                                self.shell.changes.patch_state = "ready";
                                self.shell.changes.patch_text = diff.patch;
                            }
                        }
                        Err(_) => {
                            self.shell.changes.patch_state = "failed";
                            self.shell.changes.patch_text.clear();
                        }
                    }
                }
            }
            "dock.commit" => {
                self.shell.changes.commit_busy = false;
                let message = commit_message_from_json(result);
                self.shell_push_toast(
                    store,
                    ToastKind::Notice,
                    "Committed".to_string(),
                    if message.is_empty() {
                        "Your changes are committed.".to_string()
                    } else {
                        message
                    },
                    self.selected_id.clone(),
                    ToastAction::None,
                    Some(DEFAULT_TOAST_TTL_MS),
                );
                frames.extend(self.shell_changes_refresh());
            }
            "explorer.search" => {
                self.shell.explorer_loading = false;
                match result.get("files").and_then(Json::as_array) {
                    Some(files) => {
                        let mut seen = HashSet::new();
                        self.shell.explorer_files = files
                            .iter()
                            .filter_map(|file| file.as_str().and_then(crate::canonical_id))
                            .filter(|file| seen.insert(file.clone()))
                            .collect();
                    }
                    // No list named is not an empty
                    // project: the cached files stay and
                    // the failure surfaces, as a refused
                    // search now does.
                    None => {
                        self.shell_push_toast(
                            store,
                            ToastKind::Notice,
                            "Unable to load files".to_string(),
                            "The daemon returned no file list.".to_string(),
                            self.selected_id.clone(),
                            ToastAction::None,
                            Some(DEFAULT_TOAST_TTL_MS),
                        );
                    }
                }
            }
            "network.status" => {
                if result.get("machines").and_then(Json::as_array).is_some() {
                    self.shell.machines = machines_from_json(result, &self.machine_name);
                } else {
                    // No list named is not a single
                    // machine: wiping the cache hid every
                    // other machine (and move/filter with
                    // it) until reconnect. Keep it and
                    // say so, as a refused status does.
                    self.shell_push_toast(
                        store,
                        ToastKind::Notice,
                        "Unable to load machines".to_string(),
                        "The daemon returned no machine list.".to_string(),
                        self.selected_id.clone(),
                        ToastAction::None,
                        Some(DEFAULT_TOAST_TTL_MS),
                    );
                }
            }
            "fork.note" => {
                if let Some(fork) = &mut self.shell.fork {
                    fork.note_loading = false;
                    // An answer naming no note is not an
                    // empty note: keep the one shown.
                    match result
                        .get("note")
                        .and_then(Json::as_str)
                        .or_else(|| result.as_str())
                    {
                        Some(note) => {
                            fork.note = note.to_string();
                            fork.error.clear();
                        }
                        None => fork.error = "Unable to load fork note.".to_string(),
                    }
                }
            }
            "fork.confirm" => {
                if let Some(fork) = &mut self.shell.fork {
                    fork.sending = false;
                }
                // A blank id forks nothing and keeps the
                // sheet; a padded one selects canonical.
                if let Ok(thread) = ThreadSummary::deserialize(result)
                    && let Some(id) = crate::canonical_id(&thread.id)
                {
                    frames.extend(self.upsert_thread(thread, ThreadSource::Snapshot));
                    self.shell.fork = None;
                    frames.extend(self.shell_select_thread(&id));
                } else if let Some(fork) = &mut self.shell.fork {
                    // The sheet stays, as on failure; say
                    // why instead of looking ignored.
                    fork.error = "Unable to fork: the daemon returned no thread.".to_string();
                }
            }
            _ => {
                if let Some(provider) = tag
                    .strip_prefix("sessions.list:")
                    .and_then(crate::canonical_id)
                {
                    let sessions = match SessionsListResult::deserialize(result) {
                        Ok(list) => {
                            list.sessions
                                .into_iter()
                                .filter_map(|mut session| {
                                    session.id = crate::canonical_id(&session.id)?;
                                    session.provider = session.provider.trim().to_string();
                                    session.cwd = session.cwd.trim().to_string();
                                    session.updated_at = session.updated_at.trim().to_string();
                                    session.model =
                                        session.model.and_then(|model| crate::canonical_id(&model));
                                    // A blank imported-thread id
                                    // reads as already imported;
                                    // a padded one matches no row.
                                    session.thread_id =
                                        session.thread_id.and_then(|id| crate::canonical_id(&id));
                                    Some(session)
                                })
                                .collect()
                        }
                        Err(_) => {
                            // Unreadable is not "no sessions":
                            // name it like the failure fold,
                            // or the dialog reads empty.
                            self.shell.sessions.errors.push(format!(
                                "{}: the daemon returned no session list",
                                provider_label(&provider)
                            ));
                            Vec::new()
                        }
                    };
                    let sessions = crate::dedupe_by_id(sessions, |session| &mut session.id);
                    self.shell.sessions.partial.insert(provider, sessions);
                    self.shell.sessions.outstanding =
                        self.shell.sessions.outstanding.saturating_sub(1);
                    if self.shell.sessions.outstanding == 0 {
                        self.shell_sessions_finish();
                    }
                }
            }
        }
        frames
    }

    /// Finishes a sessions fetch once every provider answered.
    pub(crate) fn shell_sessions_finish(&mut self) {
        let paths: Vec<String> = self
            .projects
            .iter()
            .map(|project| project.path.clone())
            .collect();
        self.shell.sessions.all = sessions_finish_fetch(
            &self.shell.sessions.partial,
            &paths,
            &self.shell.sessions.dialog.query,
        );
        if self.shell.sessions.all.is_empty() && !self.shell.sessions.errors.is_empty() {
            let problem = self.shell.sessions.errors.join("\n");
            self.shell.sessions.dialog.set_failed(problem);
            return;
        }
        self.shell.sessions.page_to(0);
    }
}
