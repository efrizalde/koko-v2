//! Sidebar view state: the thread panel as one flat list of rows.
//!
//! Pure and deterministic: the shell folds daemon lists + events into
//! thread/project state, then [`build_rows`] derives the exact rows
//! the UI renders (virtualized list). Ordering and grouping mirror
//! the reference sidebar: projects in the user's order (unranked
//! ones alphabetical after), coordinator first, pinned then most
//! recent, at most [`MAX_PROJECT_THREADS`] top rows until "Show N
//! more", inactive threads in each project's Older group, an
//! Archived row when the project has archived threads, then Recents
//! (free chats). Child threads (subagent mirrors, delegated
//! children) nest under their parents while they work, while they
//! are open, and for a brief hold after they settle.

use std::collections::HashMap;

use koko_protocol::model::ThreadSummary;
use koko_protocol::projects::ThreadOrg;
use serde::Deserialize;
use serde_json::Value;

/// A thread row decoded whole: the M2 [`ThreadSummary`] plus the
/// M8 organization overlay ([`ThreadOrg`]: tags, snooze, side-chat
/// lineage, archived-with) from the *same* daemon JSON object.
///
/// The link currently folds only the summary out of
/// `threads.list` / `thread_created` / `thread_updated` payloads,
/// which drops the org fields on the floor. This pair is the
/// mounting point for that slice: decode with
/// [`ThreadWithOrg::decode`] where the raw payload is still in
/// hand, keep summaries in the existing list, and fold `org`
/// into the map [`SidebarInput::org`] reads.
#[derive(Debug, Clone)]
pub struct ThreadWithOrg {
    /// The M2 summary subset.
    pub summary: ThreadSummary,
    /// The M8 organization overlay (defaults when absent).
    pub org: ThreadOrg,
}

impl ThreadWithOrg {
    /// Decodes both halves from one thread JSON object. `None`
    /// only when the summary itself does not decode (no id/title);
    /// a malformed org overlay never loses the row — it falls
    /// back to unorganized, keyed by the summary id. Pre-M8
    /// payloads decode as unorganized. The org id is always the
    /// summary id: both halves came from one object, so a
    /// disagreeing overlay id is malformed and must never become
    /// a target for org updates.
    #[must_use]
    pub fn decode(value: &Value) -> Option<Self> {
        let summary = ThreadSummary::deserialize(value).ok()?;
        let mut org = ThreadOrg::deserialize(value).unwrap_or_default();
        org.id.clone_from(&summary.id);
        Some(Self { summary, org })
    }

    /// Decodes a `threads.list`-shaped result (`{"threads": [...]}`)
    /// or a bare thread array, skipping rows that do not decode.
    #[must_use]
    pub fn decode_list(value: &Value) -> Vec<Self> {
        let rows = value
            .get("threads")
            .and_then(Value::as_array)
            .or_else(|| value.as_array());
        rows.map_or_else(Vec::new, |rows| {
            rows.iter().filter_map(Self::decode).collect()
        })
    }
}

/// Org overlay map from decoded pairs, keyed by thread id (the
/// shape [`SidebarInput::org`] and `koko_core::projects` read).
#[must_use]
pub fn org_map(pairs: &[ThreadWithOrg]) -> HashMap<String, ThreadOrg> {
    pairs
        .iter()
        .map(|pair| (pair.summary.id.clone(), pair.org.clone()))
        .collect()
}

/// Whether a snooze is in force at `now_ms`. Canonical home:
/// `koko_core::projects::is_snoozed` delegates here so the
/// sidebar and Activity views can never disagree. A timed
/// snooze whose deadline passed has woken (the daemon also
/// clears it and stamps `snooze_woke_at`).
#[must_use]
pub fn is_snoozed(org: Option<&ThreadOrg>, now_ms: i64) -> bool {
    let Some(org) = org else { return false };
    if org.snoozed_indefinitely {
        return true;
    }
    org.snoozed_until
        .as_deref()
        .and_then(parse_rfc3339_ms)
        .is_some_and(|until| until > now_ms)
}

/// Top-level thread rows shown per project before "Show N more".
pub const MAX_PROJECT_THREADS: usize = 8;

/// How long a settled child row holds its result before leaving.
pub const SUBAGENT_SIDEBAR_HOLD_MS: i64 = 600;

/// A child settled longer ago than this never appears in the sidebar.
pub const SUBAGENT_SIDEBAR_RECENT_MS: i64 = 1500;

/// Deepest indentation level drawn for nested child rows.
pub const MAX_CHILD_DEPTH: usize = 3;

/// Which threads the sidebar filter shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThreadFilterKind {
    /// All threads.
    #[default]
    All,
    /// Pinned threads only.
    Pinned,
    /// Threads working or waiting on the user.
    Working,
}

/// The sidebar's thread filter (the filter menu in the Projects
/// header).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SidebarFilter {
    /// Thread subset.
    pub threads: ThreadFilterKind,
    /// Only threads run by this provider kind, when set.
    pub agent: Option<String>,
    /// The bell's attention filter is on.
    pub attention: bool,
}

impl SidebarFilter {
    /// Whether the thread/agent filter narrows the list. A
    /// blank agent names no provider and narrows nothing.
    pub fn is_filtering(&self) -> bool {
        self.threads != ThreadFilterKind::All
            || self
                .agent
                .as_deref()
                .is_some_and(|agent| !agent.trim().is_empty())
    }

    /// Whether any sidebar narrowing (filter, search aside) is on.
    pub fn is_narrowing(&self) -> bool {
        self.is_filtering() || self.attention
    }
}

mod attention;
mod build;
mod classify;
mod rows;
mod sections;

pub use attention::*;
pub use build::*;
pub use classify::*;
pub use rows::*;

#[cfg(test)]
mod tests;
