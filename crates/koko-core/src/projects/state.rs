//! [`ProjectsState`]: the folded M8 domain state. Split from
//! `projects.rs` verbatim; public paths are re-exported by
//! the parent module.

use super::{Effect, GitLogState};
use koko_protocol::projects::{
    GitLogParams, GitLogResult, NoteSummary, NotesChangedNotification, ProjectDetail, Schedule,
    SchedulesChangedNotification, TaskItem, TaskItemsChangedNotification, ThreadOrg,
};
use std::collections::{HashMap, HashSet};

// ---- folded state ----

/// M8 state the shell folds daemon payloads into.
#[derive(Debug, Default)]
pub struct ProjectsState {
    /// Full project rows (replace on list/changed).
    pub projects: Vec<ProjectDetail>,
    /// Organization overlay by thread id.
    pub org: HashMap<String, ThreadOrg>,
    /// Schedules by id.
    pub schedules: Vec<Schedule>,
    /// Notes by id (summaries).
    pub notes: Vec<NoteSummary>,
    /// A `notes.list` answer has folded, empty list included
    /// (or its failure settled the load): surfaces may show
    /// their loaded-empty copy instead of a loading line. The
    /// list is global and scope filtering is local, so a
    /// thread/scope switch never resets this; a re-list keeps
    /// the known state until its answer folds.
    pub notes_loaded: bool,
    /// Last `notes.list` failure line ("" = none); cleared by
    /// the next successful list fold.
    pub notes_error: String,
    /// Tasks.
    pub tasks: Vec<TaskItem>,
    /// Last schedules.changed attention wording.
    pub schedule_attention: Option<String>,
    /// Accumulated `git.log` graph and the thread it belongs
    /// to (all pages folded so far, not just the last one).
    pub git_log: Option<(String, GitLogResult)>,
    /// `git.log` paging state behind `git_log`.
    pub git_log_paging: GitLogState,
}

impl ProjectsState {
    /// Folds `projects.list` / `projects.changed` (replace).
    pub fn fold_projects(&mut self, projects: Vec<ProjectDetail>) {
        self.projects = dedupe_by_id(projects, |project| &mut project.id);
    }
    /// Begins a `git.log` graph fetch: records the params
    /// (thread, query, limit) paging needs and returns the
    /// first-page effect. The previous graph stays visible
    /// until the first page folds.
    pub fn begin_git_log(&mut self, params: GitLogParams) -> Option<Effect> {
        self.git_log_paging.start(params)
    }
    /// Folds a `git.log` first page for one thread (replace).
    /// When the fetch began through [`Self::begin_git_log`]
    /// for the same thread, this also seeds paging, so
    /// [`Self::git_log_next_page`] can continue the same
    /// search; without recorded params the query is unknown
    /// and no next page is offered.
    pub fn fold_git_log(&mut self, thread_id: String, result: GitLogResult) {
        // A blank thread id names no graph; padding is not
        // identity, so a padded fold still seeds paging for
        // the canonical thread it answers.
        let thread_id = canonical_id(thread_id);
        if thread_id.is_empty() {
            return;
        }
        if self
            .git_log_paging
            .thread_id()
            .is_some_and(|id| id.trim() == thread_id)
            && self.git_log_paging.fold_page(result.clone(), 0)
        {
            self.git_log = Some((thread_id, self.git_log_paging.result()));
            return;
        }
        self.git_log_paging = GitLogState::default();
        self.git_log = Some((thread_id, result));
    }
    /// Folds a `git.log` page at `offset` (0 replaces, later
    /// offsets append deduped). Returns whether it was
    /// accepted; stale pages (wrong thread, unexpected
    /// offset) drop and leave the graph untouched.
    pub fn fold_git_log_page(
        &mut self,
        thread_id: String,
        offset: u32,
        result: GitLogResult,
    ) -> bool {
        let thread_id = canonical_id(thread_id);
        if thread_id.is_empty()
            || self
                .git_log_paging
                .thread_id()
                .is_none_or(|id| id.trim() != thread_id)
            || !self.git_log_paging.fold_page(result, offset)
        {
            return false;
        }
        self.git_log = Some((thread_id, self.git_log_paging.result()));
        true
    }
    /// Next `git.log` page effect, when more commits exist
    /// and no page is in flight.
    pub fn git_log_next_page(&mut self) -> Option<Effect> {
        self.git_log_paging.next_page()
    }
    /// Records a failed `git.log` page request so the same
    /// page can be retried.
    pub fn git_log_page_failed(&mut self) {
        self.git_log_paging.fail();
    }
    /// Folds one thread payload's organization fields.
    pub fn fold_thread_org(&mut self, mut org: ThreadOrg) {
        // A blank id keys no thread; padding is not identity.
        org.id = org.id.trim().to_string();
        if !org.id.is_empty() {
            self.org.insert(org.id.clone(), org);
        }
    }
    /// Folds `schedules.list` (replace).
    pub fn fold_schedules(&mut self, schedules: Vec<Schedule>) {
        self.schedules = dedupe_by_id(schedules, |schedule| &mut schedule.id);
    }
    /// Folds one `schedules.changed` notification (upsert/delete).
    pub fn fold_schedule_changed(&mut self, note: SchedulesChangedNotification) {
        // Blank ids delete/upsert nothing; padded spellings
        // are the same schedule, not a second row.
        if let Some(id) = note.deleted_id.as_deref().map(str::trim)
            && !id.is_empty()
        {
            self.schedules.retain(|s| s.id.trim() != id);
        }
        if let Some(mut schedule) = note.schedule {
            schedule.id = schedule.id.trim().to_string();
            if !schedule.id.is_empty() {
                match self
                    .schedules
                    .iter_mut()
                    .find(|s| s.id.trim() == schedule.id)
                {
                    Some(slot) => *slot = schedule,
                    None => self.schedules.push(schedule),
                }
            }
        }
        if let Some(attention) = note.attention {
            self.schedule_attention =
                Some(attention.trim().to_string()).filter(|attention| !attention.is_empty());
        }
    }
    /// Folds `notes.list` (replace). An empty list is still an
    /// answer: the load settles and any failure line clears.
    pub fn fold_notes(&mut self, notes: Vec<NoteSummary>) {
        self.notes = dedupe_by_id(notes, |note| &mut note.id);
        self.notes_loaded = true;
        self.notes_error.clear();
    }
    /// Settles a failed `notes.list`: the load is answered, so
    /// no surface keeps a loading line up; the failure line
    /// owns the empty surface until a list fold clears it.
    /// Notes already folded stay visible.
    pub fn notes_list_failed(&mut self, message: String) {
        self.notes_loaded = true;
        self.notes_error = message;
        self.notes_error = self.notes_error.trim().to_string();
    }
    /// Folds one `notes.changed` notification (upsert/purge).
    pub fn fold_note_changed(&mut self, note: NotesChangedNotification) {
        if let Some(id) = note.purged_id.as_deref().map(str::trim)
            && !id.is_empty()
        {
            self.notes.retain(|n| n.id.trim() != id);
        }
        if let Some(mut summary) = note.note {
            summary.id = summary.id.trim().to_string();
            if !summary.id.is_empty() {
                match self.notes.iter_mut().find(|n| n.id.trim() == summary.id) {
                    Some(slot) => *slot = summary,
                    None => self.notes.push(summary),
                }
            }
        }
    }
    /// Folds `tasks.items.list` (replace).
    pub fn fold_tasks(&mut self, tasks: Vec<TaskItem>) {
        self.tasks = dedupe_by_id(tasks, |task| &mut task.id);
    }
    /// Folds one `tasks.items.changed` notification.
    pub fn fold_task_changed(&mut self, note: TaskItemsChangedNotification) {
        if let Some(id) = note.deleted_id.as_deref().map(str::trim)
            && !id.is_empty()
        {
            self.tasks.retain(|t| t.id.trim() != id);
        }
        if let Some(mut task) = note.task {
            task.id = task.id.trim().to_string();
            if !task.id.is_empty() {
                match self.tasks.iter_mut().find(|t| t.id.trim() == task.id) {
                    Some(slot) => *slot = task,
                    None => self.tasks.push(task),
                }
            }
        }
    }
}

/// One row per id in a replace fold: padding is not
/// identity, a blank id names no row, and a repeated id is
/// the same row listed twice (the changed-notification
/// upserts would otherwise update only the first copy and
/// leave its duplicate stale forever). First copy wins,
/// matching the other list folds; ids are stored canonical
/// so later exact lookups hit.
fn dedupe_by_id<T>(rows: Vec<T>, id: impl Fn(&mut T) -> &mut String) -> Vec<T> {
    let mut seen: HashSet<String> = HashSet::new();
    rows.into_iter()
        .filter_map(|mut row| {
            let slot = id(&mut row);
            *slot = slot.trim().to_string();
            (!slot.is_empty() && seen.insert(slot.clone())).then_some(row)
        })
        .collect()
}

/// Trim an owned id, reusing its allocation when it was
/// already canonical.
fn canonical_id(mut id: String) -> String {
    if id.trim().len() != id.len() {
        id = id.trim().to_string();
    }
    id
}
