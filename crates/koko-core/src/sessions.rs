//! Saved-session (resume) domain model (M5): merging provider
//! session lists, paging, scope resolution, and the Resume
//! session dialog's state and copy. Sessions are the
//! harnesses' own saved conversations, not Koko threads;
//! resuming imports one as a thread.

use std::collections::HashSet;

use koko_protocol::composer::ProviderStatus;
use koko_protocol::surfaces::SavedSession;

/// Provider kinds whose saved sessions can be resumed.
pub const SESSION_PROVIDER_KINDS: [&str; 6] =
    ["claude-code", "codex", "opencode", "pi", "omp", "cursor"];

/// Client page size for `sessions.list`.
pub const SESSIONS_PAGE_SIZE: usize = 100;

/// Dialog title.
pub const DIALOG_TITLE: &str = "Resume session";
/// Dialog description.
pub const DIALOG_DESCRIPTION: &str = "Pick a conversation and continue where you left off.";
/// Search field placeholder.
pub const SEARCH_PLACEHOLDER: &str = "Title, folder, or session ID";
/// Fallback row title.
pub const UNTITLED_SESSION: &str = "Untitled session";
/// Badge for a session already imported.
pub const IN_KOKO_BADGE: &str = "In Koko";
/// Footer hint.
pub const FOOTER_HINT: &str = "\u{2191} \u{2193} to browse \u{b7} \u{21b5} to resume";
/// Footer line while opening.
pub const OPENING_LINE: &str = "Opening the saved conversation\u{2026}";
/// Loading line while a search query is in flight.
pub const LOADING_LINE: &str = "Searching sessions\u{2026}";
/// Loading line for the first scan.
pub const FINDING_LINE: &str = "Finding saved sessions\u{2026}";
/// Empty-state title.
pub const EMPTY_TITLE: &str = "No saved sessions here";
/// Empty-state body when scoped to a project.
pub const EMPTY_BODY_SCOPED: &str = "Look in all projects or start a conversation in your agent.";
/// Empty-state body when unscoped.
pub const EMPTY_BODY: &str = "Start a conversation in an installed agent, then refresh this list.";
/// No-match body.
pub const NO_MATCH_BODY: &str = "Try another title, folder, or session ID.";
/// Error title.
pub const ERROR_TITLE: &str = "Sessions couldn\u{2019}t be loaded";
/// Error body.
pub const ERROR_BODY: &str = "Check the agent details below and try again.";
/// Empty-state action clearing the project scope.
pub const SHOW_ALL_PROJECTS_LABEL: &str = "Show all projects";
/// Empty-state action clearing the search query.
pub const CLEAR_SEARCH_LABEL: &str = "Clear search";
/// Primary label while opening.
pub const OPENING_LABEL: &str = "Opening\u{2026}";
/// Primary label for an imported session.
pub const OPEN_THREAD_LABEL: &str = "Open thread";
/// Primary label for a fresh resume.
pub const RESUME_LABEL: &str = "Resume session";
/// Previous-page button label.
pub const PREVIOUS_LABEL: &str = "Previous sessions";
/// Next-page button label.
pub const NEXT_LABEL: &str = "Next sessions";
/// Load-more button label.
pub const LOAD_MORE_LABEL: &str = "Load more sessions";
/// All-agents scope label.
pub const ALL_AGENTS_LABEL: &str = "All agents";

/// Whether a provider kind has resumable sessions.
#[must_use]
pub fn is_session_provider(kind: &str) -> bool {
    // Kinds are wire words: padding/casing is not identity.
    SESSION_PROVIDER_KINDS.contains(&kind.trim().to_lowercase().as_str())
}

/// Kinds to query for the All-agents scope: session providers
/// that are available.
#[must_use]
pub fn all_agents_kinds(statuses: &[ProviderStatus]) -> Vec<String> {
    SESSION_PROVIDER_KINDS
        .iter()
        .filter(|kind| {
            statuses
                .iter()
                .any(|status| status.kind.trim().eq_ignore_ascii_case(kind) && status.available)
        })
        .map(|kind| (*kind).to_string())
        .collect()
}

/// The scope a sessions query runs in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionScope {
    /// Every available session provider.
    AllAgents,
    /// One provider kind.
    Provider(String),
    /// One project (any provider).
    Project {
        /// Project id.
        project_id: String,
    },
    /// One provider inside one project.
    ProviderInProject {
        /// Provider kind.
        provider: String,
        /// Project id.
        project_id: String,
    },
}

/// One `sessions.list` call to make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionsQuery {
    /// Provider kind.
    pub provider: String,
    /// Search query, when typed.
    pub query: Option<String>,
    /// Project restriction, when scoped.
    pub project_id: Option<String>,
    /// Page cursor, when paging.
    pub cursor: Option<String>,
}

/// Resolves a scope into the per-kind queries to run. A
/// project scope still fans out per provider; the daemon
/// restricts each list to the project.
#[must_use]
pub fn scope_queries(
    scope: &SessionScope,
    statuses: &[ProviderStatus],
    query: &str,
    cursor: Option<&str>,
) -> Vec<SessionsQuery> {
    let query = {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    };
    // A blank cursor names no page; padding is not part of
    // the cursor the daemon issued.
    let cursor = cursor
        .map(str::trim)
        .filter(|cursor| !cursor.is_empty())
        .map(str::to_string);
    let make = |provider: &str, project_id: Option<String>| SessionsQuery {
        provider: provider.to_string(),
        query: query.clone(),
        project_id,
        cursor: cursor.clone(),
    };
    // An explicit provider scope still names a session
    // provider: a blank or unknown kind has no sessions to
    // list, and querying it verbatim only earns a refusal.
    // Kinds are wire words, so the canonical spelling is
    // what goes out. A blank project id likewise names no
    // project; it must not widen into an unscoped query.
    let clean_kind = |kind: &str| {
        let kind = kind.trim().to_lowercase();
        is_session_provider(&kind).then_some(kind)
    };
    let clean_project = |project_id: &str| {
        let project_id = project_id.trim();
        (!project_id.is_empty()).then(|| project_id.to_string())
    };
    match scope {
        SessionScope::AllAgents => all_agents_kinds(statuses)
            .iter()
            .map(|kind| make(kind, None))
            .collect(),
        SessionScope::Provider(kind) => clean_kind(kind)
            .map(|kind| make(&kind, None))
            .into_iter()
            .collect(),
        SessionScope::Project { project_id } => match clean_project(project_id) {
            Some(project_id) => all_agents_kinds(statuses)
                .iter()
                .map(|kind| make(kind, Some(project_id.clone())))
                .collect(),
            None => Vec::new(),
        },
        SessionScope::ProviderInProject {
            provider,
            project_id,
        } => match (clean_kind(provider), clean_project(project_id)) {
            (Some(kind), Some(project_id)) => vec![make(&kind, Some(project_id))],
            _ => Vec::new(),
        },
    }
}

/// Whether a session belongs to one of the visible projects
/// (sessions from projects in another space are filtered out).
#[must_use]
pub fn session_in_visible_projects(session: &SavedSession, project_paths: &[String]) -> bool {
    if project_paths.is_empty() {
        return true;
    }
    // An unknown cwd belongs to no project; without this it
    // would equal the trimmed root path below.
    if session.cwd.trim().is_empty() {
        return false;
    }
    // Trailing separators on either side name the same
    // directory; the root path owns every absolute cwd.
    // Windows daemons report backslash paths, so compare in
    // one separator spelling. Padding around a recorded
    // path is not part of the directory name.
    let cwd = session.cwd.trim().replace('\\', "/");
    let cwd = cwd.trim_end_matches('/');
    project_paths.iter().any(|path| {
        if path.trim().is_empty() {
            return false;
        }
        let path = path.trim().replace('\\', "/");
        let path = path.trim_end_matches('/');
        cwd == path
            || cwd
                .strip_prefix(path)
                .is_some_and(|rest| rest.starts_with('/'))
    })
}

/// Merges per-kind lists: deduped by `provider:id`, newest
/// first. Ties break by provider then id for a stable order.
#[must_use]
pub fn merge_sessions(lists: &[Vec<SavedSession>]) -> Vec<SavedSession> {
    // Borrowed pair key: no per-session key allocation, and a
    // provider/id pair can never collide the way a formatted
    // "provider:id" string could.
    // Identity is the trimmed provider (a wire word) + id;
    // a blank provider or id names no session, so such rows
    // never collapse into one another.
    let mut seen: HashSet<(String, &str)> = HashSet::new();
    let mut merged: Vec<SavedSession> = Vec::new();
    for list in lists {
        for session in list {
            let provider = session.provider.trim().to_lowercase();
            let id = session.id.trim();
            if provider.is_empty() || id.is_empty() || seen.insert((provider, id)) {
                merged.push(session.clone());
            }
        }
    }
    // Recency by instant, not string: padding, fractional
    // seconds, and numeric offsets all make lexical order
    // lie. Unparseable stamps sort last, then lexically.
    merged.sort_by(|a, b| {
        crate::sidebar::parse_rfc3339_ms(&b.updated_at)
            .unwrap_or(i64::MIN)
            .cmp(&crate::sidebar::parse_rfc3339_ms(&a.updated_at).unwrap_or(i64::MIN))
            .then_with(|| b.updated_at.trim().cmp(a.updated_at.trim()))
            .then(a.provider.trim().cmp(b.provider.trim()))
            .then(a.id.trim().cmp(b.id.trim()))
    });
    merged
}

/// Filters sessions to visible projects and a search query
/// (title, folder, or session id; case-insensitive).
#[must_use]
pub fn filter_sessions(
    sessions: &[SavedSession],
    project_paths: &[String],
    query: &str,
) -> Vec<SavedSession> {
    let needle = query.trim().to_lowercase();
    sessions
        .iter()
        .filter(|session| session_in_visible_projects(session, project_paths))
        .filter(|session| {
            needle.is_empty()
                || session.title.to_lowercase().contains(&needle)
                || session.cwd.to_lowercase().contains(&needle)
                || session.id.to_lowercase().contains(&needle)
        })
        .cloned()
        .collect()
}

/// Row title for a session.
#[must_use]
pub fn session_title(session: &SavedSession) -> String {
    let title = session.title.trim();
    if title.is_empty() {
        UNTITLED_SESSION.to_string()
    } else {
        title.to_string()
    }
}

/// Row subtitle: provider label and folder.
#[must_use]
pub fn session_subtitle(session: &SavedSession) -> String {
    let provider = crate::composer::provider_label(&session.provider);
    let cwd = session.cwd.trim();
    if cwd.is_empty() {
        provider
    } else {
        format!("{provider} \u{b7} {cwd}")
    }
}

/// Whether the session already lives in Koko as a thread.
/// A blank thread id names no thread, so it is not imported.
#[must_use]
pub fn session_imported(session: &SavedSession) -> bool {
    session
        .thread_id
        .as_deref()
        .is_some_and(|id| !id.trim().is_empty())
}

/// One page of merged sessions plus its cursor state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionsPage {
    /// Rows on this page.
    pub rows: Vec<SavedSession>,
    /// Cursor for the next page, when the daemon gave one.
    pub next_cursor: Option<String>,
    /// A previous page exists.
    pub has_previous: bool,
}

impl SessionsPage {
    /// Whether more sessions can load.
    #[must_use]
    pub fn has_more(&self) -> bool {
        // A blank cursor names no page; offering Next would
        // re-query the first page forever.
        self.next_cursor
            .as_deref()
            .is_some_and(|cursor| !cursor.trim().is_empty())
    }

    /// Footer buttons to show, in order.
    #[must_use]
    pub fn footer_buttons(&self) -> Vec<&'static str> {
        let mut buttons = Vec::new();
        if self.has_previous {
            buttons.push(PREVIOUS_LABEL);
        }
        if self.has_more() {
            buttons.push(NEXT_LABEL);
            buttons.push(LOAD_MORE_LABEL);
        }
        buttons
    }
}

/// Dialog load state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionsLoadState {
    /// First load in flight.
    Loading,
    /// Rows ready.
    Ready,
    /// Load failed with a problem sentence.
    Failed(String),
}

/// The Resume session dialog state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionsDialog {
    /// Load state.
    pub load: SessionsLoadState,
    /// Merged, filtered rows.
    pub rows: Vec<SavedSession>,
    /// Selected row index.
    pub selected: usize,
    /// Search text.
    pub query: String,
    /// The dialog opened scoped to a project.
    pub scoped: bool,
    /// A resume is in flight.
    pub opening: bool,
    /// Next-page cursor.
    pub next_cursor: Option<String>,
    /// Cursor stack for Previous.
    pub cursor_stack: Vec<Option<String>>,
}

impl Default for SessionsDialog {
    fn default() -> Self {
        Self {
            load: SessionsLoadState::Loading,
            rows: Vec::new(),
            selected: 0,
            query: String::new(),
            scoped: false,
            opening: false,
            next_cursor: None,
            cursor_stack: Vec::new(),
        }
    }
}

impl SessionsDialog {
    /// Replaces the rows after a load, keeping the selection in range.
    pub fn set_rows(&mut self, rows: Vec<SavedSession>, next_cursor: Option<String>) {
        // One row per session identity, as in the merge: a
        // padded duplicate must not offer the same resume
        // twice. Blank provider/id rows name no session and
        // never collapse into one another.
        let mut seen: HashSet<(String, String)> = HashSet::new();
        self.rows = rows
            .into_iter()
            .filter(|session| {
                let provider = session.provider.trim().to_lowercase();
                let id = session.id.trim();
                provider.is_empty() || id.is_empty() || seen.insert((provider, id.to_string()))
            })
            .collect();
        // Keep the cursor the daemon issued, not its padded
        // echo: querying with the padding names no page.
        self.next_cursor = next_cursor
            .map(|cursor| cursor.trim().to_string())
            .filter(|cursor| !cursor.is_empty());
        self.load = SessionsLoadState::Ready;
        if self.selected >= self.rows.len() {
            self.selected = self.rows.len().saturating_sub(1);
        }
    }

    /// Records a load failure.
    pub fn set_failed(&mut self, problem: impl Into<String>) {
        self.load = SessionsLoadState::Failed(problem.into());
    }

    /// The selected session, when one is selected.
    #[must_use]
    pub fn selected_session(&self) -> Option<&SavedSession> {
        self.rows.get(self.selected)
    }

    /// Moves the selection by `delta`, clamped.
    pub fn move_selection(&mut self, delta: i64) {
        if self.rows.is_empty() {
            return;
        }
        let current = i64::try_from(self.selected).unwrap_or(i64::MAX);
        let last = i64::try_from(self.rows.len() - 1).unwrap_or(i64::MAX);
        let next = current.saturating_add(delta).clamp(0, last);
        self.selected = usize::try_from(next).unwrap_or(0);
    }

    /// Primary button label.
    #[must_use]
    pub fn primary_label(&self) -> &'static str {
        if self.opening {
            OPENING_LABEL
        } else if self.selected_session().is_some_and(session_imported) {
            OPEN_THREAD_LABEL
        } else {
            RESUME_LABEL
        }
    }

    /// Whether the primary button is enabled.
    #[must_use]
    pub fn primary_enabled(&self) -> bool {
        !self.opening && self.selected_session().is_some()
    }

    /// Footer line.
    #[must_use]
    pub fn footer_line(&self) -> &'static str {
        if self.opening {
            OPENING_LINE
        } else {
            FOOTER_HINT
        }
    }

    /// Empty-state title for the current rows/query.
    #[must_use]
    pub fn empty_title(&self) -> Option<String> {
        match &self.load {
            SessionsLoadState::Loading => Some(
                if self.query.trim().is_empty() {
                    FINDING_LINE
                } else {
                    LOADING_LINE
                }
                .to_string(),
            ),
            SessionsLoadState::Failed(_) => Some(ERROR_TITLE.to_string()),
            SessionsLoadState::Ready if self.rows.is_empty() => {
                if self.query.trim().is_empty() {
                    Some(EMPTY_TITLE.to_string())
                } else {
                    Some(format!(
                        "No sessions match \u{201c}{}\u{201d}",
                        self.query.trim()
                    ))
                }
            }
            SessionsLoadState::Ready => None,
        }
    }

    /// Empty-state body.
    #[must_use]
    pub fn empty_body(&self) -> Option<String> {
        match &self.load {
            SessionsLoadState::Failed(_) => Some(ERROR_BODY.to_string()),
            SessionsLoadState::Ready if self.rows.is_empty() && self.query.trim().is_empty() => {
                Some(
                    if self.scoped {
                        EMPTY_BODY_SCOPED
                    } else {
                        EMPTY_BODY
                    }
                    .to_string(),
                )
            }
            SessionsLoadState::Ready if self.rows.is_empty() => Some(NO_MATCH_BODY.to_string()),
            _ => None,
        }
    }

    /// Empty-state action label, when one applies.
    #[must_use]
    pub fn empty_action(&self) -> Option<&'static str> {
        if !matches!(self.load, SessionsLoadState::Ready) || !self.rows.is_empty() {
            return None;
        }
        if !self.query.trim().is_empty() {
            Some(CLEAR_SEARCH_LABEL)
        } else if self.scoped {
            Some(SHOW_ALL_PROJECTS_LABEL)
        } else {
            None
        }
    }

    /// Advances to the next page, pushing the cursor stack.
    /// Returns the cursor to query with.
    pub fn next_page(&mut self) -> Option<String> {
        let cursor = self
            .next_cursor
            .as_deref()
            .map(str::trim)
            .filter(|cursor| !cursor.is_empty())?
            .to_string();
        // The cursor that led here is already on the stack:
        // advancing again before a load replaces it (double
        // click, or a daemon repeating its cursor) would
        // push the same page twice and strand Previous on
        // it. A repeated cursor names no further page.
        if self
            .cursor_stack
            .last()
            .is_some_and(|top| top.as_deref().map(str::trim) == Some(cursor.as_str()))
        {
            return None;
        }
        self.cursor_stack.push(Some(cursor.clone()));
        Some(cursor)
    }

    /// Goes back a page. Returns the cursor to query with
    /// (None = first page).
    pub fn previous_page(&mut self) -> Option<Option<String>> {
        let popped = self.cursor_stack.pop()?;
        // The popped cursor is the one that led to the page
        // being left, so it is exactly the next-page cursor
        // of the page returned to; without restoring it, Next
        // would skip a page using the stale cursor.
        self.next_cursor = popped;
        Some(self.cursor_stack.last().cloned().flatten())
    }

    /// Footer buttons for the current page.
    #[must_use]
    pub fn footer_buttons(&self) -> Vec<&'static str> {
        let mut buttons = Vec::new();
        if !self.cursor_stack.is_empty() {
            buttons.push(PREVIOUS_LABEL);
        }
        if self
            .next_cursor
            .as_deref()
            .is_some_and(|cursor| !cursor.trim().is_empty())
        {
            buttons.push(NEXT_LABEL);
            buttons.push(LOAD_MORE_LABEL);
        }
        buttons
    }
}

/// `sessions.resume` outcome: open the imported thread, or
/// resume into a new one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResumeDecision {
    /// Already imported: open its thread.
    OpenThread {
        /// Existing thread id.
        thread_id: String,
    },
    /// Resume the saved session.
    Resume {
        /// Provider kind.
        provider: String,
        /// Native session id.
        session_id: String,
        /// Project to resume into, when scoped.
        project_id: Option<String>,
    },
}

/// Decides what resuming a session does.
#[must_use]
pub fn resume_decision(session: &SavedSession, project_id: Option<&str>) -> ResumeDecision {
    // Padding is not identity: the ids that go back out
    // are the trimmed ones, and a blank project scope is
    // no scope rather than an empty-string project.
    match session
        .thread_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        Some(thread_id) => ResumeDecision::OpenThread {
            thread_id: thread_id.to_string(),
        },
        None => ResumeDecision::Resume {
            provider: session.provider.trim().to_lowercase(),
            session_id: session.id.trim().to_string(),
            project_id: project_id
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_string),
        },
    }
}

/// Toast after `threads.release` (`/reconnect`).
pub const RELEASE_TOAST: (&str, &str) = (
    "Agent released",
    "Your next message resumes the saved conversation.",
);

#[cfg(test)]
mod tests {
    use super::*;

    fn session(provider: &str, id: &str, updated_at: &str) -> SavedSession {
        SavedSession {
            provider: provider.to_string(),
            id: id.to_string(),
            title: format!("Session {id}"),
            cwd: "/work/alpha".to_string(),
            updated_at: updated_at.to_string(),
            model: None,
            thread_id: None,
        }
    }

    fn status(kind: &str, available: bool) -> ProviderStatus {
        ProviderStatus {
            kind: kind.to_string(),
            display_name: kind.to_string(),
            available,
            binary_path: None,
            version: None,
            unavailable_reason: None,
            supported_permission_modes: Vec::new(),
            supports_fork: false,
            supports_model_switch: false,
            supports_effort_switch: false,
            supported_efforts: Vec::new(),
            models: Vec::new(),
            instances: Vec::new(),
        }
    }

    #[test]
    fn merge_dedupes_and_sorts_newest_first() {
        let merged = merge_sessions(&[
            vec![
                session("codex", "a", "2026-12-01T00:00:00Z"),
                session("codex", "b", "2026-12-03T00:00:00Z"),
            ],
            vec![
                session("codex", "a", "2026-12-01T00:00:00Z"),
                session("pi", "c", "2026-12-02T00:00:00Z"),
            ],
        ]);
        let ids: Vec<&str> = merged.iter().map(|entry| entry.id.as_str()).collect();
        assert_eq!(ids, vec!["b", "c", "a"]);
    }

    #[test]
    fn merge_dedupe_key_cannot_collide_on_colons() {
        // "a:b" + "c" and "a" + "b:c" are distinct sessions; a
        // formatted "provider:id" key would merge them.
        let merged = merge_sessions(&[vec![
            session("a:b", "c", "2026-12-01T00:00:00Z"),
            session("a", "b:c", "2026-12-01T00:00:00Z"),
            session("a:b", "c", "2026-12-01T00:00:00Z"),
        ]]);
        assert_eq!(merged.len(), 2);
    }

    #[test]
    fn scope_resolution_fans_out() {
        let statuses = vec![status("claude-code", true), status("codex", false)];
        assert_eq!(all_agents_kinds(&statuses), vec!["claude-code".to_string()]);
        let queries = scope_queries(&SessionScope::AllAgents, &statuses, " fix ", None);
        assert_eq!(queries.len(), 1);
        assert_eq!(queries[0].query.as_deref(), Some("fix"));
        let project = scope_queries(
            &SessionScope::Project {
                project_id: "p1".to_string(),
            },
            &statuses,
            "",
            None,
        );
        assert_eq!(project[0].project_id.as_deref(), Some("p1"));
        assert!(project[0].query.is_none());
    }

    #[test]
    fn filtering_by_project_and_query() {
        let mut outside = session("codex", "x", "2026-12-01T00:00:00Z");
        outside.cwd = "/elsewhere".to_string();
        let rows = vec![session("codex", "a", "2026-12-01T00:00:00Z"), outside];
        let filtered = filter_sessions(&rows, &["/work/alpha".to_string()], "session a");
        assert_eq!(filtered.len(), 1);
        assert_eq!(session_title(&filtered[0]), "Session a");
        let mut untitled = session("pi", "u", "2026-12-01T00:00:00Z");
        untitled.title = String::new();
        assert_eq!(session_title(&untitled), UNTITLED_SESSION);
    }

    #[test]
    fn dialog_labels_and_paging() {
        let mut dialog = SessionsDialog::default();
        assert_eq!(dialog.empty_title().as_deref(), Some(FINDING_LINE));
        let mut imported = session("codex", "a", "2026-12-01T00:00:00Z");
        imported.thread_id = Some("t1".to_string());
        dialog.set_rows(vec![imported], Some("cursor2".to_string()));
        assert_eq!(dialog.primary_label(), OPEN_THREAD_LABEL);
        assert!(dialog.primary_enabled());
        dialog.opening = true;
        assert_eq!(dialog.primary_label(), OPENING_LABEL);
        assert_eq!(dialog.footer_line(), OPENING_LINE);
        dialog.opening = false;
        assert_eq!(dialog.next_page().as_deref(), Some("cursor2"));
        assert!(dialog.footer_buttons().contains(&PREVIOUS_LABEL));
        assert_eq!(
            resume_decision(dialog.selected_session().expect("row"), None),
            ResumeDecision::OpenThread {
                thread_id: "t1".to_string()
            }
        );
        dialog.set_rows(Vec::new(), None);
        dialog.query = "nope".to_string();
        assert_eq!(
            dialog.empty_title().as_deref(),
            Some("No sessions match \u{201c}nope\u{201d}")
        );
        assert_eq!(dialog.empty_action(), Some(CLEAR_SEARCH_LABEL));
        dialog.query = String::new();
        dialog.scoped = true;
        assert_eq!(dialog.empty_title().as_deref(), Some(EMPTY_TITLE));
        assert_eq!(dialog.empty_body().as_deref(), Some(EMPTY_BODY_SCOPED));
        assert_eq!(dialog.empty_action(), Some(SHOW_ALL_PROJECTS_LABEL));
    }

    #[test]
    fn visible_projects_match_on_path_boundaries() {
        let paths = vec!["/work/alpha".to_string()];
        let mut row = session("codex", "a", "2026-12-01T00:00:00Z");
        assert!(session_in_visible_projects(&row, &paths));
        row.cwd = "/work/alpha/sub/dir".to_string();
        assert!(session_in_visible_projects(&row, &paths));
        // A sibling sharing the prefix string is not inside.
        row.cwd = "/work/alpha2".to_string();
        assert!(!session_in_visible_projects(&row, &paths));
        // No visible-project restriction shows everything.
        assert!(session_in_visible_projects(&row, &[]));
    }

    #[test]
    fn filter_matches_title_folder_and_id_case_insensitively() {
        let mut row = session("codex", "AbC-123", "2026-12-01T00:00:00Z");
        row.title = "Fix Login".to_string();
        row.cwd = "/Work/Beta".to_string();
        let rows = vec![row];
        for query in ["login", "BETA", "abc-1", "  "] {
            assert_eq!(filter_sessions(&rows, &[], query).len(), 1, "{query}");
        }
        assert_eq!(filter_sessions(&rows, &[], "gamma").len(), 0);
    }

    #[test]
    fn scope_queries_cover_provider_scopes_and_cursor() {
        // Canonical kind order wins over status order; unavailable
        // and non-session kinds never fan out.
        let statuses = vec![
            status("cursor", true),
            status("acp", true),
            status("codex", true),
            status("pi", false),
            status("claude-code", true),
        ];
        assert_eq!(
            all_agents_kinds(&statuses),
            vec!["claude-code", "codex", "cursor"]
        );
        assert!(is_session_provider("omp"));
        assert!(!is_session_provider("acp"));
        let one = scope_queries(
            &SessionScope::Provider("pi".to_string()),
            &statuses,
            " q ",
            Some("cur"),
        );
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].provider, "pi");
        assert_eq!(one[0].query.as_deref(), Some("q"));
        assert_eq!(one[0].cursor.as_deref(), Some("cur"));
        assert!(one[0].project_id.is_none());
        let scoped = scope_queries(
            &SessionScope::ProviderInProject {
                provider: "codex".to_string(),
                project_id: "p9".to_string(),
            },
            &statuses,
            "",
            None,
        );
        assert_eq!(scoped[0].project_id.as_deref(), Some("p9"));
        assert!(scoped[0].query.is_none());
        assert!(scoped[0].cursor.is_none());
    }

    #[test]
    fn dialog_selection_clamps_and_shrinks() {
        let mut dialog = SessionsDialog::default();
        dialog.move_selection(1);
        assert_eq!(dialog.selected, 0);
        assert!(!dialog.primary_enabled());
        dialog.set_rows(
            vec![
                session("codex", "a", "2026-12-01T00:00:00Z"),
                session("codex", "b", "2026-12-01T00:00:00Z"),
            ],
            None,
        );
        dialog.move_selection(10);
        assert_eq!(dialog.selected, 1);
        dialog.move_selection(-10);
        assert_eq!(dialog.selected, 0);
        dialog.move_selection(i64::MAX);
        assert_eq!(dialog.selected, 1);
        // Shrinking under the selection pulls it back in range.
        dialog.set_rows(vec![session("codex", "a", "2026-12-01T00:00:00Z")], None);
        assert_eq!(dialog.selected, 0);
        dialog.set_rows(Vec::new(), None);
        assert_eq!(dialog.selected, 0);
        assert!(dialog.selected_session().is_none());
    }

    #[test]
    fn dialog_paging_walks_the_cursor_stack() {
        let mut dialog = SessionsDialog::default();
        assert_eq!(dialog.next_page(), None);
        assert_eq!(dialog.previous_page(), None);
        dialog.set_rows(Vec::new(), Some("c2".to_string()));
        assert_eq!(dialog.footer_buttons(), vec![NEXT_LABEL, LOAD_MORE_LABEL]);
        assert_eq!(dialog.next_page().as_deref(), Some("c2"));
        dialog.set_rows(Vec::new(), Some("c3".to_string()));
        assert_eq!(dialog.next_page().as_deref(), Some("c3"));
        dialog.set_rows(Vec::new(), None);
        assert_eq!(dialog.footer_buttons(), vec![PREVIOUS_LABEL]);
        // Back to page two (cursor c2), then the first page.
        assert_eq!(dialog.previous_page(), Some(Some("c2".to_string())));
        assert_eq!(dialog.previous_page(), Some(None));
        assert_eq!(dialog.previous_page(), None);
    }

    #[test]
    fn dialog_empty_states_and_row_copy() {
        let mut dialog = SessionsDialog {
            query: "fix".to_string(),
            ..SessionsDialog::default()
        };
        assert_eq!(dialog.empty_title().as_deref(), Some(LOADING_LINE));
        assert_eq!(dialog.empty_body(), None);
        assert_eq!(dialog.empty_action(), None);
        dialog.set_failed("daemon offline");
        assert_eq!(dialog.empty_title().as_deref(), Some(ERROR_TITLE));
        assert_eq!(dialog.empty_body().as_deref(), Some(ERROR_BODY));
        assert_eq!(dialog.empty_action(), None);
        let mut row = session("claude-code", "a", "2026-12-01T00:00:00Z");
        dialog.set_rows(vec![row.clone()], None);
        assert_eq!(dialog.empty_title(), None);
        assert_eq!(dialog.empty_body(), None);
        assert_eq!(session_subtitle(&row), "Claude Code \u{b7} /work/alpha");
        row.cwd = String::new();
        assert_eq!(session_subtitle(&row), "Claude Code");
        assert!(!session_imported(&row));
        assert_eq!(
            resume_decision(&row, Some("p1")),
            ResumeDecision::Resume {
                provider: "claude-code".to_string(),
                session_id: "a".to_string(),
                project_id: Some("p1".to_string()),
            }
        );
        let page = SessionsPage {
            rows: Vec::new(),
            next_cursor: Some("c".to_string()),
            has_previous: true,
        };
        assert!(page.has_more());
        assert_eq!(
            page.footer_buttons(),
            vec![PREVIOUS_LABEL, NEXT_LABEL, LOAD_MORE_LABEL]
        );
    }

    #[test]
    fn visible_projects_tolerate_trailing_slashes_and_root() {
        let mut row = session("codex", "a", "2026-12-01T00:00:00Z");
        // A project path recorded with a trailing slash still
        // owns its own directory and children.
        assert!(session_in_visible_projects(
            &row,
            &["/work/alpha/".to_string()]
        ));
        row.cwd = "/work/alpha/sub".to_string();
        assert!(session_in_visible_projects(
            &row,
            &["/work/alpha/".to_string()]
        ));
        // A sibling sharing a name prefix is not a child.
        row.cwd = "/work/alphabet".to_string();
        assert!(!session_in_visible_projects(
            &row,
            &["/work/alpha/".to_string()]
        ));
        // The root project owns every absolute cwd; an empty
        // recorded path owns nothing.
        assert!(session_in_visible_projects(&row, &["/".to_string()]));
        assert!(!session_in_visible_projects(&row, &[String::new()]));
        // A cwd recorded with a trailing slash matches its project.
        row.cwd = "/work/alpha/".to_string();
        assert!(session_in_visible_projects(
            &row,
            &["/work/alpha".to_string()]
        ));
    }

    #[test]
    fn visible_projects_match_windows_separators() {
        let mut row = session("codex", "a", "2026-12-01T00:00:00Z");
        // A Windows daemon reports backslash paths: children of
        // the project must not filter out, and the two
        // separator spellings name the same directory.
        row.cwd = "C:\\work\\alpha\\sub".to_string();
        assert!(session_in_visible_projects(
            &row,
            &["C:\\work\\alpha".to_string()]
        ));
        assert!(session_in_visible_projects(
            &row,
            &["C:/work/alpha/".to_string()]
        ));
        row.cwd = "C:/work/alpha".to_string();
        assert!(session_in_visible_projects(
            &row,
            &["C:\\work\\alpha\\".to_string()]
        ));
        // A sibling sharing a name prefix is still not a child.
        row.cwd = "C:\\work\\alphabet".to_string();
        assert!(!session_in_visible_projects(
            &row,
            &["C:\\work\\alpha".to_string()]
        ));
        // UNC shares compare the same way.
        row.cwd = "\\\\server\\share\\repo".to_string();
        assert!(session_in_visible_projects(
            &row,
            &["\\\\server\\share".to_string()]
        ));
    }

    #[test]
    fn unknown_cwd_belongs_to_no_project() {
        let mut row = session("codex", "a", "2026-12-01T00:00:00Z");
        row.cwd = String::new();
        // Not even the root project owns an unknown cwd, but
        // the unscoped list still shows the session.
        assert!(!session_in_visible_projects(&row, &["/".to_string()]));
        assert!(session_in_visible_projects(&row, &[]));
        assert_eq!(
            filter_sessions(&[row.clone()], &["/".to_string()], "").len(),
            0
        );
        // A whitespace-only cwd renders no dangling separator.
        row.cwd = "  ".to_string();
        assert_eq!(session_subtitle(&row), "Codex");
        row.cwd = " /work/alpha ".to_string();
        assert_eq!(session_subtitle(&row), "Codex \u{b7} /work/alpha");
    }

    #[test]
    fn merge_ties_break_by_provider_then_id_first_wins() {
        let at = "2026-12-01T00:00:00Z";
        let mut stale = session("codex", "a", at);
        stale.title = "First copy".to_string();
        let mut newer_dup = session("codex", "a", "2026-12-09T00:00:00Z");
        newer_dup.title = "Later duplicate".to_string();
        let merged = merge_sessions(&[
            vec![session("pi", "b", at), stale, session("codex", "c", at)],
            vec![newer_dup, session("claude-code", "z", at)],
        ]);
        let keys: Vec<(&str, &str)> = merged
            .iter()
            .map(|s| (s.provider.as_str(), s.id.as_str()))
            .collect();
        // Same timestamp: provider, then id, for a stable order.
        assert_eq!(
            keys,
            vec![
                ("claude-code", "z"),
                ("codex", "a"),
                ("codex", "c"),
                ("pi", "b")
            ]
        );
        // The first copy of a duplicate wins; a later list
        // cannot resurrect it with a newer timestamp.
        assert_eq!(merged[1].title, "First copy");
        assert_eq!(merge_sessions(&[]).len(), 0);
        assert_eq!(merge_sessions(&[Vec::new(), Vec::new()]).len(), 0);
    }

    #[test]
    fn previous_page_restores_next_cursor_for_reentry() {
        let mut dialog = SessionsDialog::default();
        dialog.set_rows(Vec::new(), Some("c2".to_string()));
        assert_eq!(dialog.next_page().as_deref(), Some("c2"));
        dialog.set_rows(Vec::new(), Some("c3".to_string()));
        assert_eq!(dialog.next_page().as_deref(), Some("c3"));
        dialog.set_rows(Vec::new(), None);
        // Back on page two, Next must offer c3 again — not
        // stay cursorless, and not skip ahead.
        assert_eq!(dialog.previous_page(), Some(Some("c2".to_string())));
        assert_eq!(
            dialog.footer_buttons(),
            vec![PREVIOUS_LABEL, NEXT_LABEL, LOAD_MORE_LABEL]
        );
        assert_eq!(dialog.next_page().as_deref(), Some("c3"));
        dialog.set_rows(Vec::new(), None);
        assert_eq!(dialog.previous_page(), Some(Some("c2".to_string())));
        assert_eq!(dialog.previous_page(), Some(None));
        // Back on page one, Next offers c2 (the cursor that
        // first led to page two), never the stale c3.
        assert_eq!(dialog.next_page().as_deref(), Some("c2"));
    }

    #[test]
    fn next_page_refuses_the_cursor_already_on_the_stack() {
        // Advancing again before a load replaces the cursor
        // (double click, repeated daemon cursor) must not
        // push the same page twice.
        let mut dialog = SessionsDialog::default();
        dialog.set_rows(Vec::new(), Some("c2".to_string()));
        assert_eq!(dialog.next_page().as_deref(), Some("c2"));
        assert_eq!(dialog.next_page(), None);
        assert_eq!(dialog.cursor_stack.len(), 1);
        // A load repeating the same cursor names no further
        // page either; Previous still returns to page one,
        // and Next then offers c2 again.
        dialog.set_rows(Vec::new(), Some("c2".to_string()));
        assert_eq!(dialog.next_page(), None);
        assert_eq!(dialog.previous_page(), Some(None));
        assert_eq!(dialog.next_page().as_deref(), Some("c2"));
    }

    #[test]
    fn blank_thread_id_does_not_count_as_imported() {
        let mut row = session("codex", "a", "2026-12-01T00:00:00Z");
        for blank in ["", "  "] {
            row.thread_id = Some(blank.to_string());
            assert!(!session_imported(&row), "{blank:?}");
            // Resuming must not try to open a nameless thread.
            assert_eq!(
                resume_decision(&row, Some("p1")),
                ResumeDecision::Resume {
                    provider: "codex".to_string(),
                    session_id: "a".to_string(),
                    project_id: Some("p1".to_string()),
                }
            );
        }
        row.thread_id = Some("t1".to_string());
        assert!(session_imported(&row));
    }
    #[test]
    fn blank_cursor_offers_no_next_page() {
        // A blank cursor names no page: no Next button, and
        // next_page must not re-query the first page.
        let page = SessionsPage {
            rows: Vec::new(),
            next_cursor: Some("  ".to_string()),
            has_previous: false,
        };
        assert!(!page.has_more());
        assert_eq!(page.footer_buttons(), Vec::<&str>::new());
        let mut dialog = SessionsDialog::default();
        dialog.set_rows(Vec::new(), Some("  ".to_string()));
        assert_eq!(dialog.next_cursor, None);
        assert_eq!(dialog.next_page(), None);
        assert_eq!(dialog.footer_buttons(), Vec::<&str>::new());
    }

    #[test]
    fn merge_blank_ids_list_and_padded_providers_dedupe() {
        let merged = merge_sessions(&[vec![
            session("codex", "", "2026-12-01T00:00:00Z"),
            session("codex", " ", "2026-12-02T00:00:00Z"),
            session("codex", "a", "2026-12-03T00:00:00Z"),
            session(" Codex ", " a ", "2026-12-03T00:00:00Z"),
        ]]);
        assert_eq!(merged.len(), 3);
        assert!(is_session_provider(" Codex "));
        assert!(!is_session_provider("  "));
        let statuses = vec![status(" codex ", true), status("pi", true)];
        assert_eq!(
            all_agents_kinds(&statuses),
            vec!["codex".to_string(), "pi".to_string()]
        );
    }

    #[test]
    fn scope_queries_refuse_blank_and_unknown_scopes() {
        let statuses = vec![status("codex", true)];
        // A blank or unknown provider kind names no session
        // list; it must not go out verbatim.
        for kind in ["", "  ", "acp", "future-kind"] {
            assert!(
                scope_queries(
                    &SessionScope::Provider(kind.to_string()),
                    &statuses,
                    "",
                    None
                )
                .is_empty(),
                "{kind:?}"
            );
        }
        // A padded, differently-cased kind queries under its
        // canonical spelling, cursor trimmed with it.
        let one = scope_queries(
            &SessionScope::Provider(" Codex ".to_string()),
            &statuses,
            "",
            Some(" cur "),
        );
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].provider, "codex");
        assert_eq!(one[0].cursor.as_deref(), Some("cur"));
        // A blank cursor is no cursor, not a first-page
        // re-query under a whitespace spelling.
        let one = scope_queries(
            &SessionScope::Provider("codex".to_string()),
            &statuses,
            "",
            Some("  "),
        );
        assert!(one[0].cursor.is_none());
        // A blank project id names no project: no queries,
        // never an unscoped fan-out or an empty-string id.
        for scope in [
            SessionScope::Project {
                project_id: "  ".to_string(),
            },
            SessionScope::ProviderInProject {
                provider: "codex".to_string(),
                project_id: String::new(),
            },
            SessionScope::ProviderInProject {
                provider: "acp".to_string(),
                project_id: "p1".to_string(),
            },
        ] {
            assert_eq!(scope_queries(&scope, &statuses, "", None).len(), 0);
        }
        let scoped = scope_queries(
            &SessionScope::Project {
                project_id: " p1 ".to_string(),
            },
            &statuses,
            "",
            None,
        );
        assert_eq!(scoped[0].project_id.as_deref(), Some("p1"));
    }

    #[test]
    fn padded_paths_and_ids_resolve_to_their_trimmed_identity() {
        let mut row = session(" Codex ", " a ", "2026-12-01T00:00:00Z");
        row.cwd = " /work/alpha/sub ".to_string();
        assert!(session_in_visible_projects(
            &row,
            &[" /work/alpha ".to_string()]
        ));
        // A whitespace cwd belongs to no project, not even
        // a whitespace "project path".
        row.cwd = "  ".to_string();
        assert!(!session_in_visible_projects(&row, &["  ".to_string()]));
        assert!(!session_in_visible_projects(&row, &["/".to_string()]));
        // Resume sends trimmed ids; a blank project scope
        // is no scope.
        assert_eq!(
            resume_decision(&row, Some("  ")),
            ResumeDecision::Resume {
                provider: "codex".to_string(),
                session_id: "a".to_string(),
                project_id: None,
            }
        );
        row.thread_id = Some(" t1 ".to_string());
        assert_eq!(
            resume_decision(&row, Some("p1")),
            ResumeDecision::OpenThread {
                thread_id: "t1".to_string()
            }
        );
        // A padded daemon cursor is kept trimmed, so the
        // next page queries the page it names.
        let mut dialog = SessionsDialog::default();
        dialog.set_rows(Vec::new(), Some(" c2 ".to_string()));
        assert_eq!(dialog.next_cursor.as_deref(), Some("c2"));
        assert_eq!(dialog.next_page().as_deref(), Some("c2"));
    }

    #[test]
    fn padded_stamps_sort_by_instant_and_rows_dedupe() {
        // A padded newer stamp must not sort behind an older
        // one by its padding.
        let merged = merge_sessions(&[vec![
            session("codex", "old", "2026-12-01T00:00:00Z"),
            session("codex", "new", " 2026-12-02T00:00:00Z"),
        ]]);
        assert_eq!(merged[0].id, "new");
        // Fractional/offset stamps sort by instant too:
        // .500Z beats the plain second, +07:00 reads seven
        // hours earlier than its spelling.
        let merged = merge_sessions(&[vec![
            session("codex", "offset", "2026-12-02T15:00:00+07:00"),
            session("codex", "plain", "2026-12-02T09:00:00Z"),
            session("codex", "frac", "2026-12-02T09:00:00.500Z"),
        ]]);
        let ids: Vec<&str> = merged.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["frac", "plain", "offset"]);
        // set_rows lists one row per identity; blank-id rows
        // still never collapse into one another.
        let mut dialog = SessionsDialog::default();
        dialog.set_rows(
            vec![
                session("codex", "a", "2026-12-02T00:00:00Z"),
                session(" Codex ", " a ", "2026-12-02T00:00:00Z"),
                session("codex", "", "2026-12-01T00:00:00Z"),
                session("codex", " ", "2026-12-01T00:00:00Z"),
            ],
            None,
        );
        assert_eq!(dialog.rows.len(), 3);
    }
}
