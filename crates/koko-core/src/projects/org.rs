//! Thread organization intents: settle, snooze, side chats,
//! and archived-with-children. Split from `projects.rs`
//! verbatim; public paths are re-exported by the parent module.

use super::{Effect, effect};
use koko_protocol::model::{ThreadActivitySummary, ThreadStatus, ThreadSummary};
use koko_protocol::projects::{ThreadOrg, normalize_thread_tags};
use std::collections::HashMap;

// ---- thread organization intents ----

/// Why settle is unavailable, mirroring the daemon's refusals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettleRefusal {
    /// A turn is running.
    Running,
    /// Waiting on the person.
    Waiting,
    /// Archived threads are already settled.
    Archived,
    /// The project Coordinator never settles.
    Coordinator,
    /// Already settled.
    AlreadySettled,
}

/// Whether `threads.update {settle: true}` will be accepted.
///
/// # Errors
/// Returns the refusal the daemon would give, so the menu can
/// disable Settle with the reason instead of failing on click.
pub fn settle_refusal(
    thread: &ThreadSummary,
    activity: Option<&ThreadActivitySummary>,
) -> Result<(), SettleRefusal> {
    if thread.status == ThreadStatus::Archived {
        return Err(SettleRefusal::Archived);
    }
    if thread
        .coordinator_project_id
        .as_deref()
        .is_some_and(|id| !id.trim().is_empty())
    {
        return Err(SettleRefusal::Coordinator);
    }
    if thread.status == ThreadStatus::Running
        || activity.is_some_and(|a| {
            // Same normalization as the sidebar's working
            // check: a padded/cased state is still working.
            a.state
                .as_deref()
                .is_some_and(|state| state.trim().eq_ignore_ascii_case("working"))
        })
    {
        return Err(SettleRefusal::Running);
    }
    if thread.status == ThreadStatus::AwaitingApproval
        || activity
            .is_some_and(|a| a.pending_request.is_some() || a.pending_child_request.is_some())
    {
        return Err(SettleRefusal::Waiting);
    }
    // A blank older stamp settles nothing.
    if thread
        .older_at
        .as_deref()
        .is_some_and(|at| !at.trim().is_empty())
    {
        return Err(SettleRefusal::AlreadySettled);
    }
    Ok(())
}

/// Snooze choices the menu offers; the client computes the
/// deadline instant in local time and passes RFC 3339.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnoozeChoice {
    /// One hour from now.
    Hour,
    /// Tomorrow morning (caller supplies the instant).
    Tomorrow,
    /// No deadline; manual Wake only.
    Indefinitely,
}

/// Builds the `threads.update` effect for one organization
/// action. `deadline_rfc3339` is required for timed snoozes.
#[must_use]
pub fn org_effect(
    thread_id: &str,
    action: OrgAction,
    deadline_rfc3339: Option<&str>,
) -> Option<Effect> {
    use koko_protocol::projects::{ThreadsUpdateOrgParams, methods};
    // A blank thread id names no thread: refuse rather
    // than send an update the daemon cannot route (or
    // worse, routes to a blank-id row). Padding is not
    // part of the id.
    let thread_id = thread_id.trim();
    if thread_id.is_empty() {
        return None;
    }
    let mut params = ThreadsUpdateOrgParams::new(thread_id);
    match action {
        OrgAction::Settle => params.settle = true,
        OrgAction::Reopen => params.move_out_of_older = true,
        OrgAction::NeverAutoSettle(on) => params.keep_out_of_older = Some(on),
        OrgAction::SetTags(tags) => params.tags = Some(normalize_thread_tags(&tags)),
        OrgAction::SnoozeUntil => {
            // A blank deadline is no deadline: refuse rather
            // than send an instant the daemon cannot parse.
            let deadline = deadline_rfc3339.map(str::trim).filter(|d| !d.is_empty())?;
            params.snoozed_until = Some(Some(deadline.to_string()));
        }
        OrgAction::SnoozeIndefinitely => params.snooze_indefinitely = Some(true),
        OrgAction::Wake => {
            params.snoozed_until = Some(None);
            params.snooze_indefinitely = Some(false);
        }
        OrgAction::PromoteSideChat => {
            params.permission_mode = Some(koko_protocol::composer::PermissionMode::AcceptEdits);
        }
    }
    Some(effect(
        methods::THREADS_UPDATE,
        serde_json::to_value(&params).ok()?,
    ))
}

/// One organization action on a thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OrgAction {
    /// Settle now.
    Settle,
    /// Reopen a settled thread.
    Reopen,
    /// Toggle "Never auto-settle".
    NeverAutoSettle(bool),
    /// Replace tags (normalized before sending).
    SetTags(Vec<String>),
    /// Snooze until the supplied deadline.
    SnoozeUntil,
    /// Snooze with no deadline.
    SnoozeIndefinitely,
    /// Wake from any snooze (Undo uses this too).
    Wake,
    /// Promote a side chat: it started `supervised`, promotion
    /// raises it to accept-edits like a normal thread.
    PromoteSideChat,
}

/// Side chats nested under their source thread, for the
/// per-thread dock / Thread details card.
#[must_use]
pub fn side_chats_of<'a, S: std::hash::BuildHasher>(
    source_id: &str,
    threads: &'a [ThreadSummary],
    org: &HashMap<String, ThreadOrg, S>,
) -> Vec<&'a ThreadSummary> {
    // A blank source names no thread: blank fork markers
    // must not all nest under it. Padding is not identity.
    let source_id = source_id.trim();
    if source_id.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<&ThreadSummary> = threads
        .iter()
        .filter(|t| {
            org.get(t.id.trim())
                .or_else(|| org.get(&t.id))
                .is_some_and(|o| {
                    o.is_side_chat()
                        && o.forked_from
                            .as_ref()
                            .is_some_and(|f| f.thread_id.trim() == source_id)
                })
        })
        .collect();
    // Oldest first by instant, not string (fractional
    // seconds / numeric offsets sort lexically wrong);
    // unparseable stamps sort last, then lexically.
    out.sort_by(|a, b| {
        crate::sidebar::parse_rfc3339_ms(&a.created_at)
            .unwrap_or(i64::MAX)
            .cmp(&crate::sidebar::parse_rfc3339_ms(&b.created_at).unwrap_or(i64::MAX))
            .then_with(|| a.created_at.trim().cmp(b.created_at.trim()))
            .then_with(|| a.id.trim().cmp(b.id.trim()))
    });
    out
}

/// Children archived with a parent (#457): restoring the parent
/// brings back exactly these.
#[must_use]
pub fn archived_with_children<'a, S: std::hash::BuildHasher>(
    parent_id: &str,
    org: &'a HashMap<String, ThreadOrg, S>,
) -> Vec<&'a str> {
    let parent_id = parent_id.trim();
    if parent_id.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<&str> = org
        .iter()
        .filter(|(id, o)| {
            !id.trim().is_empty()
                && o.archived_with
                    .as_deref()
                    .is_some_and(|with| with.trim() == parent_id)
        })
        .map(|(id, _)| id.trim())
        .collect();
    // A padded duplicate key is the same child, restored
    // once under its canonical spelling.
    out.sort_unstable();
    out.dedup();
    out
}
