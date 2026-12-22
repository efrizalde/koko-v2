//! Search state: palette tabs, history paging, thread find
//! paging, and the git-log pager. Split from `projects.rs`
//! verbatim; public paths are re-exported by the parent module.

use super::{Effect, effect};
use koko_protocol::projects::{
    GitLogEntry, GitLogParams, GitLogResult, HistorySearchParams, ThreadFindHit, ThreadFindPart,
    ThreadsFindParams, ThreadsFindResult,
};
use std::collections::HashSet;

// ---- search: palette tabs, history paging, find paging ----

/// Command-palette thread tabs (0.2.3 #512).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PaletteTab {
    /// Active threads only.
    #[default]
    Active,
    /// Archived threads only.
    Archived,
    /// Both.
    All,
}

/// History-search params for a palette tab + query. Dates and
/// `has_changes` are set by the caller after.
#[must_use]
pub fn palette_params(tab: PaletteTab, query: &str) -> HistorySearchParams {
    HistorySearchParams {
        all_projects: true,
        query: (!query.trim().is_empty()).then(|| query.trim().to_string()),
        include_archived: tab == PaletteTab::All,
        archived_only: tab == PaletteTab::Archived,
        ..Default::default()
    }
}

/// A wire word the daemon keys on: padding is not part of
/// it, and a blank one names nothing (`None`, not `Some("")`
/// sent as a real filter).
fn clean_word(word: Option<String>) -> Option<String> {
    word.map(|word| word.trim().to_string())
        .filter(|word| !word.is_empty())
}

/// Paging state for history search: hits accumulate across
/// cursor pages, duplicates (a thread updated mid-paging) drop.
#[derive(Debug, Default)]
pub struct HistorySearchState {
    /// Params of the current search (cursor advances).
    pub params: HistorySearchParams,
    /// Hit thread ids in display order.
    pub hit_ids: Vec<String>,
    /// Cursor for the next page.
    pub next_cursor: Option<String>,
    /// A page request is in flight.
    pub loading: bool,
}

impl HistorySearchState {
    /// Starts a fresh search; returns its effect.
    pub fn start(&mut self, params: HistorySearchParams) -> Option<Effect> {
        self.params = params;
        self.params.cursor = None;
        // Blank/padded filter words name nothing / carry
        // padding the daemon does not key on: a blank
        // project id must not scope to a project named "",
        // and a blank query is no query.
        self.params.project_id = clean_word(self.params.project_id.take());
        self.params.query = clean_word(self.params.query.take());
        self.params.updated_after = clean_word(self.params.updated_after.take());
        self.params.updated_before = clean_word(self.params.updated_before.take());
        // A zero limit asks for an empty page that still
        // claims a cursor; restore the default page size.
        if self.params.limit == 0 {
            self.params.limit = HistorySearchParams::default().limit;
        }
        self.hit_ids.clear();
        self.next_cursor = None;
        self.loading = true;
        Some(effect(
            koko_protocol::projects::methods::THREADS_SEARCH,
            serde_json::to_value(&self.params).ok()?,
        ))
    }
    /// Folds one result page; returns newly added hit ids. A
    /// page arriving with no request in flight (duplicate or
    /// late answer the link did not already drop as stale) is
    /// ignored, so it cannot rewind the cursor.
    pub fn fold_page(
        &mut self,
        result: &koko_protocol::projects::HistorySearchResult,
    ) -> Vec<String> {
        if !self.loading {
            return Vec::new();
        }
        self.loading = false;
        // A blank cursor names no page; keeping it would
        // re-query the first page as if it were the next. A
        // cursor identical to the one this page was fetched
        // with does not advance either: keeping it would
        // re-query the same page forever, so paging ends.
        self.next_cursor = result
            .next_cursor
            .as_deref()
            .map(str::trim)
            .filter(|cursor| !cursor.is_empty())
            .filter(|cursor| {
                self.params
                    .cursor
                    .as_deref()
                    .is_none_or(|used| used.trim() != *cursor)
            })
            .map(str::to_string);
        let mut seen: HashSet<String> = self
            .hit_ids
            .iter()
            .map(|id| id.trim().to_string())
            .collect();
        let mut added = Vec::new();
        for hit in &result.threads {
            // A hit with no id cannot be opened and carries
            // nothing but the id here, so it drops instead of
            // collapsing every blank hit into one blank row.
            // Padding is not identity: a padded copy of a hit
            // already listed is the same thread, and the id
            // kept is the openable trimmed one.
            let id = hit.thread.id.trim();
            if id.is_empty() {
                continue;
            }
            // Insert as we go: duplicates inside one page drop too.
            if seen.insert(id.to_string()) {
                added.push(id.to_string());
            }
        }
        self.hit_ids.extend(added.iter().cloned());
        added
    }
    /// Next page effect, when a cursor remains and none loads.
    pub fn next_page(&mut self) -> Option<Effect> {
        if self.loading {
            return None;
        }
        self.params.cursor = Some(
            self.next_cursor
                .as_deref()
                .map(str::trim)
                .filter(|cursor| !cursor.is_empty())?
                .to_string(),
        );
        self.loading = true;
        Some(effect(
            koko_protocol::projects::methods::THREADS_SEARCH,
            serde_json::to_value(&self.params).ok()?,
        ))
    }
    /// Records a failed page request: the cursor is kept, so
    /// [`Self::next_page`] can retry the same page.
    pub fn fail(&mut self) {
        self.loading = false;
    }
}

/// Paging state for find-in-thread.
///
/// Dedupe note (integration with PR #5): this is the canonical
/// find paging state. PR #5 adds `core/src/find.rs` for the
/// transcript find surface; at merge, that module should
/// re-export this type (or fold its UI fields around it) rather
/// than keep a second loaded/total/truncated triple that can
/// drift from the `threads.find` paging rules tested here.
#[derive(Debug, Default)]
pub struct FindState {
    /// Params of the current search (offset advances), when
    /// started through [`Self::start`]. Without them the state
    /// only counts pages folded through [`Self::fold`] and
    /// cannot issue the next page itself.
    pub params: Option<ThreadsFindParams>,
    /// Hits accumulated across pages, deduped on append (a
    /// match written between pages shifts offsets, so a page
    /// can repeat the tail of the previous one).
    pub hits: Vec<ThreadFindHit>,
    /// Raw hits fetched so far (before dedupe): the offset
    /// the next page must ask for.
    pub loaded: u32,
    /// Total matches, when the daemon counted.
    pub total: Option<u32>,
    /// More matches beyond the loaded page.
    pub truncated: bool,
    /// A page request is in flight.
    pub loading: bool,
    /// Offset of the page answer still expected; a page
    /// folded at any other offset is stale and drops.
    expect_offset: Option<u32>,
    /// The last page came back empty: offsets cannot advance
    /// past it, so paging stops even if the daemon still
    /// claims truncation.
    exhausted: bool,
}

impl FindState {
    /// Starts a fresh search; returns its effect. Previous
    /// hits clear only when the first page folds, so the
    /// count does not flicker while it loads.
    pub fn start(&mut self, params: ThreadsFindParams) -> Option<Effect> {
        let mut params = params;
        // A blank thread id searches no thread: issuing it
        // would mark paging loading for a thread that does
        // not exist. Padding is not identity on the wire.
        params.thread_id = params.thread_id.trim().to_string();
        if params.thread_id.is_empty() {
            return None;
        }
        params.offset = None;
        params.from_at = clean_word(params.from_at.take());
        params.to_at = clean_word(params.to_at.take());
        // A zero limit fetches an empty page that cannot
        // advance; let the daemon default apply instead.
        // Past the documented 1000 cap the daemon refuses
        // the page whole, so clamp to the cap.
        params.limit = match params.limit {
            Some(0) | None => None,
            Some(limit) => Some(limit.min(1000)),
        };
        self.params = Some(params);
        self.loading = true;
        // The new search has not proven more pages yet: a
        // failed first page must not offer a next page at the
        // previous search's offset under the new query.
        self.truncated = false;
        // The previous total must not offer a next page either:
        // `next_offset` also fires on `loaded < total`.
        self.total = None;
        self.expect_offset = Some(0);
        self.exhausted = false;
        Some(effect(
            koko_protocol::projects::methods::THREADS_FIND,
            serde_json::to_value(self.params.as_ref()?).ok()?,
        ))
    }
    /// Folds one find page at `offset`; returns whether it
    /// was accepted. Offset 0 replaces, later offsets append
    /// with dedupe. A page whose offset is not the expected
    /// one (stale query, duplicate, out of order) drops
    /// whole — its hits never mix into this search.
    pub fn fold_page(&mut self, result: &ThreadsFindResult, offset: u32) -> bool {
        if self.params.is_some() && self.expect_offset != Some(offset) {
            return false;
        }
        self.loading = false;
        self.expect_offset = None;
        if offset == 0 {
            self.hits.clear();
        }
        // The part is part of the identity: one tool call can
        // match in its input and its output at the same
        // offset, and those are two hits, not a repeat.
        // Padding is not identity either, and a blank item
        // id has no identity to dedupe on: blank-id hits
        // list rather than collapsing into one.
        let mut seen: HashSet<(i64, ThreadFindPart, String, u32)> = self
            .hits
            .iter()
            .filter(|h| !h.item_id.trim().is_empty())
            .map(|h| (h.seq, h.part, h.item_id.trim().to_string(), h.offset))
            .collect();
        // Insert as we go: duplicates inside one page drop too.
        let fresh: Vec<ThreadFindHit> = result
            .hits
            .iter()
            .filter(|h| {
                h.item_id.trim().is_empty()
                    || seen.insert((h.seq, h.part, h.item_id.trim().to_string(), h.offset))
            })
            .cloned()
            .collect();
        self.hits.extend(fresh);
        self.loaded = offset.saturating_add(u32::try_from(result.hits.len()).unwrap_or(u32::MAX));
        // A later page that omits the total did not recount
        // it; erasing the known total would shrink the
        // count label and can stop paging early. The first
        // page's word stands, including "not counted".
        if offset == 0 || result.total.is_some() {
            self.total = result.total;
        }
        self.truncated = result.truncated;
        self.exhausted = result.hits.is_empty();
        true
    }
    /// Folds one find page; offset validation applies only
    /// to searches started through [`Self::start`] (the
    /// counting-only path for callers that page elsewhere).
    pub fn fold(&mut self, result: &ThreadsFindResult, offset: u32) {
        self.fold_page(result, offset);
    }
    /// Offset for the next page, when more exist.
    #[must_use]
    pub fn next_offset(&self) -> Option<u32> {
        // A saturated loaded count cannot advance: another
        // page would re-request the same offset forever.
        let more = !self.exhausted
            && self.loaded < u32::MAX
            && (self.truncated || self.total.is_some_and(|t| self.loaded < t));
        more.then_some(self.loaded)
    }
    /// Next page effect, when more matches exist, the search
    /// params are known, and no page is already in flight.
    pub fn next_page(&mut self) -> Option<Effect> {
        if self.loading {
            return None;
        }
        let offset = self.next_offset()?;
        let params = self.params.as_mut()?;
        params.offset = Some(offset);
        self.loading = true;
        self.expect_offset = Some(offset);
        Some(effect(
            koko_protocol::projects::methods::THREADS_FIND,
            serde_json::to_value(params).ok()?,
        ))
    }
    /// Records a failed page request: loaded hits and the
    /// next offset are kept, so [`Self::next_page`] retries
    /// the same page. A failed first page keeps the previous
    /// search's hits visible.
    pub fn fail(&mut self) {
        self.loading = false;
        self.expect_offset = None;
    }
    /// "3 of 900" style label source.
    #[must_use]
    pub fn count_label(&self) -> String {
        match self.total {
            // Clamp a malformed daemon total: loaded never
            // exceeds the total it is a part of.
            Some(total) => format!("{} of {total}", self.loaded.min(total)),
            None if self.truncated => format!("{}+", self.loaded),
            None => format!("{}", self.loaded),
        }
    }
}

/// Commits per `git.log` graph page.
pub const GIT_LOG_PAGE_LIMIT: u32 = 100;

/// Paging state for the `git.log` commit graph: commits
/// accumulate across offset pages, deduped by hash (a commit
/// landing between pages shifts offsets, so a page can repeat
/// the previous page's tail).
#[derive(Debug, Default)]
pub struct GitLogState {
    /// Params of the current graph (offset advances), when
    /// started through [`Self::start`]. Without them — e.g. a
    /// first page folded through the legacy replace path,
    /// whose query is unknown — no next page is issued,
    /// rather than fetching an unfiltered page into a
    /// searched graph.
    pub params: Option<GitLogParams>,
    /// Commits accumulated across pages, newest first.
    pub commits: Vec<GitLogEntry>,
    /// Current branch from the latest accepted page.
    pub branch: Option<String>,
    /// More commits exist beyond the loaded pages.
    pub has_more: bool,
    /// A page request is in flight.
    pub loading: bool,
    /// Raw commits fetched so far (before dedupe): the
    /// offset the next page must ask for.
    fetched: u32,
    /// Offset of the page answer still expected; a page
    /// folded at any other offset is stale and drops.
    expect_offset: Option<u32>,
}

impl GitLogState {
    /// Starts a fresh graph fetch (first page); returns its
    /// effect. Loaded commits clear only when the first page
    /// folds, so the graph does not blank while it loads.
    pub fn start(&mut self, params: GitLogParams) -> Option<Effect> {
        let mut params = params;
        // A blank thread id fetches no graph: issuing it
        // would mark paging loading for a thread that does
        // not exist. Padding is not identity on the wire.
        params.thread_id = params.thread_id.trim().to_string();
        if params.thread_id.is_empty() {
            return None;
        }
        params.offset = None;
        // A blank search text is no search, not a search
        // for the empty string; padding is not part of it.
        params.query = clean_word(params.query.take());
        // A zero limit fetches an empty page that cannot
        // advance; the page-size default applies instead.
        if params.limit.is_none() || params.limit == Some(0) {
            params.limit = Some(GIT_LOG_PAGE_LIMIT);
        }
        self.params = Some(params);
        self.loading = true;
        // The new search has not proven more pages yet: a
        // failed first page must not offer a next page at the
        // previous graph's offset under the new query.
        self.has_more = false;
        self.expect_offset = Some(0);
        Some(effect(
            koko_protocol::projects::methods::GIT_LOG,
            serde_json::to_value(self.params.as_ref()?).ok()?,
        ))
    }
    /// Thread the current graph belongs to, when started.
    #[must_use]
    pub fn thread_id(&self) -> Option<&str> {
        self.params.as_ref().map(|p| p.thread_id.as_str())
    }
    /// Folds one graph page at `offset`; returns whether it
    /// was accepted. Offset 0 replaces, later offsets append
    /// with hash dedupe. A page whose offset is not the
    /// expected one (stale search, duplicate, out of order)
    /// drops whole.
    pub fn fold_page(&mut self, result: GitLogResult, offset: u32) -> bool {
        if self.params.is_none() || self.expect_offset != Some(offset) {
            return false;
        }
        self.loading = false;
        self.expect_offset = None;
        if offset == 0 {
            self.commits.clear();
        }
        let mut seen: HashSet<String> = self
            .commits
            .iter()
            .map(|c| c.hash.trim().to_string())
            .filter(|hash| !hash.is_empty())
            .collect();
        // Insert as we go: duplicates inside one page drop
        // too, padded spellings included. A commit with no
        // hash has no identity to dedupe on, so it always
        // lists rather than collapsing every hashless commit
        // into one row.
        let fresh: Vec<GitLogEntry> = result
            .commits
            .iter()
            .filter(|c| c.hash.trim().is_empty() || seen.insert(c.hash.trim().to_string()))
            .cloned()
            .collect();
        self.commits.extend(fresh);
        self.fetched =
            offset.saturating_add(u32::try_from(result.commits.len()).unwrap_or(u32::MAX));
        // A blank branch names no branch. On an append page
        // it also does not erase the branch the first page
        // named; only a fresh graph (offset 0) clears it.
        let branch = result
            .branch
            .map(|branch| branch.trim().to_string())
            .filter(|branch| !branch.is_empty());
        if offset == 0 || branch.is_some() {
            self.branch = branch;
        }
        // An empty page cannot advance the offset, and a
        // saturated fetched count cannot either; paging
        // stops even if the daemon still claims more,
        // instead of re-requesting the same offset forever.
        self.has_more = result.has_more && !result.commits.is_empty() && self.fetched < u32::MAX;
        true
    }
    /// Next page effect, when the daemon said more exist, the
    /// graph params are known, and no page is in flight. The
    /// offset is the raw fetched count, not the deduped row
    /// count, so overlapped commits are not refetched.
    pub fn next_page(&mut self) -> Option<Effect> {
        if self.loading || !self.has_more {
            return None;
        }
        let params = self.params.as_mut()?;
        params.offset = Some(self.fetched);
        self.loading = true;
        self.expect_offset = Some(self.fetched);
        Some(effect(
            koko_protocol::projects::methods::GIT_LOG,
            serde_json::to_value(params).ok()?,
        ))
    }
    /// Records a failed page request: loaded commits and
    /// `has_more` are kept, so [`Self::next_page`] retries
    /// the same page.
    pub fn fail(&mut self) {
        self.loading = false;
        self.expect_offset = None;
    }
    /// The accumulated graph as one result, for the existing
    /// replace-shaped rendering path.
    #[must_use]
    pub fn result(&self) -> GitLogResult {
        GitLogResult {
            commits: self.commits.clone(),
            branch: self.branch.clone(),
            has_more: self.has_more,
        }
    }
}
