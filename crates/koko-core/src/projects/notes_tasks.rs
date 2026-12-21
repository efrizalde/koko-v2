//! Notes and tasks: ordering, scope filtering, checklist and
//! board-column helpers. Split from `projects.rs` verbatim;
//! public paths are re-exported by the parent module.

use crate::sidebar::parse_rfc3339_ms;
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

/// Whether a note is soft-deleted: a blank stamp names no
/// deletion instant, so the note is still live.
fn is_deleted(note: &NoteSummary) -> bool {
    note.deleted_at
        .as_deref()
        .is_some_and(|at| !at.trim().is_empty())
}

/// Notes for the pinned gallery + list: pinned first, then most
/// recently updated; soft-deleted only when asked.
pub fn sort_notes(notes: &mut Vec<&NoteSummary>, deleted: DeletedNotes) {
    notes.retain(|n| deleted == DeletedNotes::Include || !is_deleted(n));
    // One note listed twice (any id padding) is one row;
    // id-less notes have no identity to collapse on and stay.
    let mut seen: Vec<&str> = Vec::new();
    notes.retain(|n| {
        let id = n.id.trim();
        if id.is_empty() {
            return true;
        }
        if seen.contains(&id) {
            return false;
        }
        seen.push(id);
        true
    });
    notes.sort_by(|a, b| {
        b.pinned
            .cmp(&a.pinned)
            // Most recently updated first by instant, not by
            // string: padding and RFC 3339 offsets make
            // lexical order lie. Unparseable stamps sort
            // last within their pin group, then lexically,
            // so the order stays deterministic.
            .then_with(|| {
                parse_rfc3339_ms(&b.updated_at)
                    .unwrap_or(i64::MIN)
                    .cmp(&parse_rfc3339_ms(&a.updated_at).unwrap_or(i64::MIN))
            })
            .then_with(|| b.updated_at.trim().cmp(a.updated_at.trim()))
            .then_with(|| a.id.trim().cmp(b.id.trim()))
    });
}

/// Notes of one scope (and project, for project scope).
#[must_use]
pub fn notes_in_scope<'a>(
    notes: &'a [NoteSummary],
    scope: NoteScope,
    project_id: Option<&str>,
) -> Vec<&'a NoteSummary> {
    // Padding is not identity, and a blank project id names
    // no project: it matches the project-less notes, like
    // `None`, never a note whose stored id is blank padding
    // for some other project.
    let project_id = project_id.map(str::trim).filter(|id| !id.is_empty());
    notes
        .iter()
        .filter(|n| {
            n.scope == scope
                && !is_deleted(n)
                && (scope != NoteScope::Project
                    || n.project_id
                        .as_deref()
                        .map(str::trim)
                        .filter(|id| !id.is_empty())
                        == project_id)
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
    // One task listed twice (any id padding) is one card;
    // id-less tasks have no identity to collapse on and stay.
    let mut seen: Vec<&str> = Vec::new();
    let mut out: Vec<&TaskItem> = tasks
        .iter()
        .filter(|t| t.status == status)
        .filter(|t| {
            let id = t.id.trim();
            if id.is_empty() {
                return true;
            }
            if seen.contains(&id) {
                return false;
            }
            seen.push(id);
            true
        })
        .collect();
    out.sort_by(|a, b| {
        // `total_cmp` keeps the order total when a malformed
        // rank is NaN (it sorts last) instead of comparing
        // equal to everything; equal ranks (including -0.0
        // vs 0.0) still tie-break by key, padding aside.
        // Equal rank and key still tie-break by id, the
        // identity left, so tied cards cannot flip with
        // daemon order.
        if a.rank.partial_cmp(&b.rank) == Some(std::cmp::Ordering::Equal) {
            a.key
                .trim()
                .cmp(b.key.trim())
                .then_with(|| a.id.trim().cmp(b.id.trim()))
        } else {
            a.rank
                .total_cmp(&b.rank)
                .then_with(|| a.key.trim().cmp(b.key.trim()))
                .then_with(|| a.id.trim().cmp(b.id.trim()))
        }
    });
    out
}

/// Whether a task has a live run.
#[must_use]
pub fn task_is_live(task: &TaskItem) -> bool {
    task.runs.iter().any(|r| r.state.is_live())
}
