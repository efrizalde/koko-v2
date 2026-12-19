//! M8 domain state: Projects/Activity sidebar views, settle /
//! reopen, side chats, multi-folder projects, tags/snooze,
//! history search + find paging, commit graph rows, schedules,
//! notes, and tasks.
//!
//! Pure and deterministic like [`crate::sidebar`]: the shell
//! folds daemon lists + `*.changed` notifications into
//! [`ProjectsState`], derives rows here, and executes the
//! [`Effect`]s (one RPC each) the intent builders return. No
//! socket, no clock: `now_ms` is an argument wherever snooze or
//! relative labels need it.
//!
//! Honesty boundary: this module never invents daemon state.
//! Settle/snooze/tag edits are optimistic only through the
//! returned effect; local state changes when the daemon's
//! `thread_updated` / `*.changed` payload folds back in.

use serde_json::Value;

/// One RPC the shell must issue: method name + JSON params.
/// The data crate forwards it through the link's raw call path
/// until typed link events land for this surface.
#[derive(Debug, Clone, PartialEq)]
pub struct Effect {
    /// Wire method name.
    pub method: &'static str,
    /// JSON params object.
    pub params: Value,
}

fn effect(method: &'static str, params: Value) -> Effect {
    Effect { method, params }
}

mod activity;
mod folders;
mod graph;
mod notes_tasks;
mod org;
mod rows;
mod schedules;
mod search;
mod state;

pub use activity::*;
pub use folders::*;
pub use graph::*;
pub use notes_tasks::*;
pub use org::*;
pub use rows::*;
pub use schedules::*;
pub use search::*;
pub use state::*;

#[cfg(test)]
mod tests;
