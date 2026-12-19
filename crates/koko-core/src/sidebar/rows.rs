//! Row types the sidebar renders: the input bundle, the
//! client-side signals, and the flat [`SidebarRow`] list.
//! Split from `sidebar.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{AttentionKind, ChildPhase, GlyphState, SidebarFilter};
use koko_protocol::model::{ProjectSummary, ThreadActivitySummary, ThreadStatus, ThreadSummary};
use koko_protocol::projects::ThreadOrg;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

/// Client-side signals the row builder folds in: attention
/// dismissals, child expansion/dismissal, draft projects, and the
/// clock child recency is measured against.
#[derive(Debug, Clone, Copy)]
pub struct SidebarSignals<'a> {
    /// Attention dismissals: thread id to dismissed `last_seq`.
    pub attention_dismissals: &'a HashMap<String, i64>,
    /// Explicit child-branch expansion by parent thread id.
    pub children_expanded: &'a HashMap<String, bool>,
    /// Child ids the reader dismissed from the sidebar.
    pub dismissed_children: &'a HashSet<String>,
    /// Projects holding a composer draft.
    pub draft_projects: &'a HashSet<String>,
    /// Now, unix milliseconds.
    pub now_ms: i64,
}

impl Default for SidebarSignals<'_> {
    fn default() -> Self {
        static DISMISSALS: LazyLock<HashMap<String, i64>> = LazyLock::new(HashMap::new);
        static EXPANDED: LazyLock<HashMap<String, bool>> = LazyLock::new(HashMap::new);
        static CHILDREN: LazyLock<HashSet<String>> = LazyLock::new(HashSet::new);
        static DRAFTS: LazyLock<HashSet<String>> = LazyLock::new(HashSet::new);
        Self {
            attention_dismissals: &DISMISSALS,
            children_expanded: &EXPANDED,
            dismissed_children: &CHILDREN,
            draft_projects: &DRAFTS,
            now_ms: 0,
        }
    }
}

/// Everything [`build_rows`] needs. The shell owns this state; the
/// builder is pure.
pub struct SidebarInput<'a> {
    /// All projects (any order; ordering applied here).
    pub projects: &'a [ProjectSummary],
    /// Top-level threads (archived and children filtered here too).
    pub threads: &'a [ThreadSummary],
    /// Activity by thread id.
    pub activity: &'a HashMap<String, ThreadActivitySummary>,
    /// Currently open thread, when one is.
    pub selected_id: Option<&'a str>,
    /// Project of the active draft (no thread selected), when drafting.
    pub draft_project_id: Option<&'a str>,
    /// Collapsed project ids (Recents uses the free-chat id).
    pub collapsed: &'a HashSet<String>,
    /// Projects expanded past the row cap.
    pub show_all: &'a HashSet<String>,
    /// Projects whose Older group is open.
    pub older_open: &'a HashSet<String>,
    /// User project order.
    pub project_order: &'a [String],
    /// Sidebar filter.
    pub filter: &'a SidebarFilter,
    /// Sidebar search text (empty = not searching).
    pub search: &'a str,
    /// Threads with unread replies.
    pub unread: &'a HashSet<String>,
    /// Archived thread counts per project.
    pub archived_counts: &'a HashMap<String, u32>,
    /// Settled threads per project the bounded list left out.
    pub omitted: &'a HashMap<String, u32>,
    /// Active space name when there are two or more spaces.
    pub space_name: Option<&'a str>,
    /// Attention/child/draft signals (see [`SidebarSignals`]).
    pub signals: SidebarSignals<'a>,
    /// Organization overlay by thread id (tags/snooze/side chat).
    /// Empty until the link folds [`ThreadWithOrg`] pairs; rows
    /// then simply carry no tags and never read as snoozed.
    pub org: &'a HashMap<String, ThreadOrg>,
    /// Clock for snooze deadlines (0 = nothing timed is snoozed).
    pub now_ms: i64,
}

/// One rendered sidebar row.
#[derive(Debug, Clone, PartialEq)]
pub enum SidebarRow {
    /// Section label ("Projects", or the active space's name).
    Label {
        /// Space name to show instead of "Projects".
        space_name: Option<String>,
    },
    /// An explanatory message row (empty states).
    Message {
        /// Message text.
        text: String,
        /// Whether to offer clearing the filter.
        clear_filter: bool,
    },
    /// A project header row.
    Project {
        /// Project id.
        id: String,
        /// Display name.
        name: String,
        /// First project (no top padding).
        first: bool,
        /// Expanded.
        open: bool,
        /// The active draft targets this project.
        active: bool,
        /// Aggregate glyph (shown while collapsed).
        glyph: GlyphState,
        /// A composer draft exists for this project.
        has_draft: bool,
        /// The project can move up in the visible order.
        can_move_up: bool,
        /// The project can move down in the visible order.
        can_move_down: bool,
        /// Aggregate status (`awaiting-approval` / `running` /
        /// `idle` with background activity), when any.
        status: Option<ThreadStatus>,
        /// Aggregate activity (`working` / `monitoring`), when any.
        activity_state: Option<&'static str>,
    },
    /// A thread row.
    Thread {
        /// Thread id.
        id: String,
        /// Owning project id.
        project_id: String,
        /// Display title ("Open coordinator" for coordinators).
        title: String,
        /// Provider kind (leading mark).
        provider_kind: String,
        /// Trailing glyph.
        glyph: GlyphState,
        /// Pending badge text, when waiting.
        badge: Option<&'static str>,
        /// This thread is open.
        selected: bool,
        /// Pinned (hover action state).
        pinned: bool,
        /// Tags to chip on the row (from the org overlay).
        tags: Vec<String>,
        /// Side chat under its source thread.
        side_chat: bool,
        /// Snoozed at the input clock (deadline or indefinite).
        snoozed: bool,
        /// Unread (menu state; the glyph already encodes it).
        unread: bool,
        /// Attention kind, when the thread asks for the reader.
        attention: Option<AttentionKind>,
        /// The thread is its project's Coordinator.
        coordinator: bool,
        /// The thread sits in its project's Older group.
        older: bool,
        /// "Never move to Older" is set.
        keep_out_of_older: bool,
        /// Worktree branch, when the thread runs in a worktree.
        worktree_branch: Option<String>,
        /// Nesting depth (0 = top level).
        depth: usize,
        /// Indentation level, capped at [`MAX_CHILD_DEPTH`].
        indent_depth: usize,
        /// Direct nested children shown under this row.
        child_count: usize,
        /// The child branch is open.
        children_open: bool,
        /// The row participates in the project tree (Recents rows do not).
        nested: bool,
        /// Last among its siblings (tree connector fact).
        last: bool,
        /// Bit per outer level whose tree stem runs on past this row.
        rails: u64,
    },
    /// A nested child row (subagent mirror or delegated child).
    Child {
        /// Child thread id.
        id: String,
        /// Owning project id.
        project_id: String,
        /// Parent thread id, when known.
        parent_id: Option<String>,
        /// Display title.
        title: String,
        /// Provider kind (leading mark).
        provider_kind: String,
        /// Trailing glyph.
        glyph: GlyphState,
        /// Pending badge text, when waiting.
        badge: Option<&'static str>,
        /// This child is open.
        selected: bool,
        /// Delegated child (vs subagent mirror).
        delegated: bool,
        /// Phase the row shows.
        phase: ChildPhase,
        /// Phase word ("Working", "Done", ...).
        phase_word: &'static str,
        /// Stop route (`tasks.stop` / `threads.interrupt`), when stoppable.
        stop_route: Option<&'static str>,
        /// Settled past the hold: the row is leaving.
        leaving: bool,
        /// Nesting depth (1 = direct child of a top-level thread).
        depth: usize,
        /// Indentation level, capped at [`MAX_CHILD_DEPTH`].
        indent_depth: usize,
        /// Direct nested children shown under this row.
        child_count: usize,
        /// The child branch is open.
        children_open: bool,
        /// Last among its siblings (tree connector fact).
        last: bool,
        /// Bit per outer level whose tree stem runs on past this row.
        rails: u64,
    },
    /// "Show N more" / "Show less" disclosure.
    More {
        /// Project the row expands.
        project_id: String,
        /// Hidden thread count.
        count: u32,
        /// Expanded with nothing left on the daemon ("Show less").
        expanded: bool,
        /// This disclosure belongs to the Older group.
        older: bool,
    },
    /// The Older group disclosure.
    Older {
        /// Project the group belongs to.
        project_id: String,
        /// Group open.
        open: bool,
    },
    /// Opens the project's archived threads.
    Archived {
        /// Project with archived threads.
        project_id: String,
    },
    /// "No threads yet" inside an empty project.
    NoThreads {
        /// Empty project.
        project_id: String,
    },
    /// "Create coordinator" affordance for a project without one.
    CreateCoordinator {
        /// Project lacking a coordinator.
        project_id: String,
    },
    /// The Recents disclosure (free chats).
    Recents {
        /// Section open.
        open: bool,
    },
}
