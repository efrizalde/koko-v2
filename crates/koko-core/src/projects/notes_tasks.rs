//! Notes and tasks: ordering, scope filtering, checklist and
//! board-column helpers. Split from `projects.rs` verbatim;
//! public paths are re-exported by the parent module.

use koko_protocol::projects::{NoteScope, NoteSummary, TaskItem, TaskStatus};

// ---- notes / tasks ----

/// Whether soft-deleted notes stay in a listing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeletedNotes {
    /// Keep soft-deleted notes.
    Include,
    /// Drop soft-deleted notes.
    Exclude,
}

/// Notes for the pinned gallery + list: pinned first, then most
/// recently updated; soft-deleted only when asked.
pub fn sort_notes(notes: &mut Vec<&NoteSummary>, deleted: DeletedNotes) {
    notes.retain(|n| deleted == DeletedNotes::Include || n.deleted_at.is_none());
    notes.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            .then_with(|| b.updated_at.cmp(&a.updated_at))
            .then_with(|| a.id.cmp(&b.id))
    });
}

/// Notes of one scope (and project, for project scope).
#[must_use]
pub fn notes_in_scope<'a>(
    notes: &'a [NoteSummary],
    scope: NoteScope,
    project_id: Option<&str>,
) -> Vec<&'a NoteSummary> {
    notes
        .iter()
        .filter(|n| {
            n.scope == scope
                && n.deleted_at.is_none()
                && (scope != NoteScope::Project || n.project_id.as_deref() == project_id)
        })
        .collect()
}

/// Checklist label ("2/5"), empty when the note has no checklist.
#[must_use]
pub fn checklist_label(note: &NoteSummary) -> String {
    if note.checklist.total == 0 {
        String::new()
    } else {
        // Clamp a malformed daemon count: done never exceeds total.
        format!(
            "{}/{}",
            note.checklist.done.min(note.checklist.total),
            note.checklist.total
        )
    }
}

/// Board columns in display order.
pub const TASK_COLUMNS: [TaskStatus; 6] = [
    TaskStatus::Inbox,
    TaskStatus::Todo,
    TaskStatus::Running,
    TaskStatus::NeedsReview,
    TaskStatus::Done,
    TaskStatus::Canceled,
];

/// Tasks of one column, by rank then key.
#[must_use]
pub fn tasks_in_column(tasks: &[TaskItem], status: TaskStatus) -> Vec<&TaskItem> {
    let mut out: Vec<&TaskItem> = tasks.iter().filter(|t| t.status == status).collect();
    out.sort_by(|a, b| {
        // `total_cmp` keeps the order total when a malformed
        // rank is NaN (it sorts last) instead of comparing
        // equal to everything; equal ranks (including -0.0
        // vs 0.0) still tie-break by key.
        if a.rank.partial_cmp(&b.rank) == Some(std::cmp::Ordering::Equal) {
            a.key.cmp(&b.key)
        } else {
            a.rank.total_cmp(&b.rank).then_with(|| a.key.cmp(&b.key))
        }
    });
    out
}

/// Whether a task has a live run.
#[must_use]
pub fn task_is_live(task: &TaskItem) -> bool {
    task.runs.iter().any(|r| r.state.is_live())
}
