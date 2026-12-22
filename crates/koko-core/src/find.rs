//! Find-in-thread model (M5): the `threads.find` result state
//! behind the find bar — query, hits, current index, count
//! label, wrap-around stepping, highlight ranges, and whether a
//! hit still needs an older page loaded before it can be shown.
//!
//! Hit offsets are character offsets into the matched text part,
//! matching the daemon's `threads.find` contract; highlight
//! ranges use the same character-offset space.

use koko_protocol::surfaces::{ThreadFindHit, ThreadsFindResult};

use crate::transcript::Block;

/// Whether find matching distinguishes letter case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CaseSensitivity {
    /// `Todo` matches `todo` (the find-bar default).
    #[default]
    Insensitive,
    /// Only exact-case matches count.
    Sensitive,
}

/// Find-bar state for the open thread.
#[derive(Debug, Clone, Default)]
pub struct FindState {
    /// Current query text.
    pub query: String,
    /// Hits in transcript order.
    pub hits: Vec<ThreadFindHit>,
    /// Index of the current hit, when any.
    pub index: Option<usize>,
    /// More matches exist than were returned.
    pub truncated: bool,
    /// Raw hits fetched across pages (before dedupe): the
    /// `offset` the next `threads.find` page must ask for.
    pub fetched: u32,
    /// Seq the search read through.
    pub through_seq: i64,
    /// A search is in flight.
    pub loading: bool,
    /// Last search error, when it failed.
    pub error: Option<String>,
    /// Match case-sensitively (default: insensitive).
    pub case_sensitive: bool,
}

/// Transcript order for hits: seq, then offset within the
/// row, then part/item identity for same-offset matches.
/// The daemon promises this order, but stepping and the
/// reading-position landing both assume it, so a page that
/// arrives shuffled must not step backwards through the
/// transcript.
fn sort_hits(hits: &mut [ThreadFindHit]) {
    hits.sort_by(|a, b| {
        a.seq
            .cmp(&b.seq)
            .then_with(|| a.offset.cmp(&b.offset))
            .then_with(|| a.part.trim().cmp(b.part.trim()))
            .then_with(|| a.item_id.trim().cmp(b.item_id.trim()))
    });
}

/// Whether two hits are the same match: padding is not part
/// of a part name or item id, so a padded repeat is a repeat.
fn same_hit(a: &ThreadFindHit, b: &ThreadFindHit) -> bool {
    a.seq == b.seq
        && a.part.trim() == b.part.trim()
        && a.item_id.trim() == b.item_id.trim()
        && a.offset == b.offset
}

impl FindState {
    /// A fresh, empty find state.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a search for `query` (keeps the previous hits until
    /// the result lands, so the count does not flicker).
    pub fn begin_search(&mut self, query: &str) {
        self.query = query.to_string();
        self.loading = true;
        self.error = None;
        if query.is_empty() {
            self.hits.clear();
            self.index = None;
            self.truncated = false;
            self.fetched = 0;
            self.through_seq = 0;
            self.loading = false;
        }
    }

    /// Applies a `threads.find` result, landing on the first hit
    /// at or after the reading position `(seq, offset)` (wrapping
    /// to the first hit).
    pub fn apply_result(&mut self, result: ThreadsFindResult, reading: Option<(i64, u32)>) {
        self.fetched = u32::try_from(result.hits.len()).unwrap_or(u32::MAX);
        // Dedupe within the page like appends do (the raw
        // fetched count above still drives paging offsets):
        // a repeated hit must not be stepped onto twice.
        let mut hits: Vec<_> = Vec::new();
        for hit in result.hits {
            if !hits.iter().any(|h: &ThreadFindHit| same_hit(h, &hit)) {
                hits.push(hit);
            }
        }
        sort_hits(&mut hits);
        self.hits = hits;
        self.truncated = result.truncated;
        // Seqs start at 0: a malformed negative watermark
        // clamps there instead of becoming a negative
        // paging cursor.
        self.through_seq = result.through_seq.max(0);
        self.loading = false;
        self.error = None;
        self.index = self.first_index_from(reading);
    }

    /// Offset for the next `threads.find` page, when the
    /// daemon truncated and no page is in flight. `None`
    /// after an empty page: offsets cannot advance past it.
    #[must_use]
    pub fn next_offset(&self) -> Option<u32> {
        // A saturated fetched count cannot advance: another
        // page would re-request the same offset forever.
        (self.truncated && !self.loading && self.fetched > 0 && self.fetched < u32::MAX)
            .then_some(self.fetched)
    }

    /// Marks a next-page request in flight; returns its
    /// offset, or `None` when no page can be fetched.
    pub fn begin_next_page(&mut self) -> Option<u32> {
        let offset = self.next_offset()?;
        self.loading = true;
        self.error = None;
        Some(offset)
    }

    /// Appends a `threads.find` page fetched at `offset`,
    /// deduping hits repeated by offset shift (a match
    /// written between pages). Returns whether the page was
    /// accepted: a page whose offset is not the fetched
    /// count is stale (older query, duplicate, out of order)
    /// and drops whole. The current index is kept.
    pub fn append_result(&mut self, result: ThreadsFindResult, offset: u32) -> bool {
        if offset == 0 || offset != self.fetched {
            return false;
        }
        self.loading = false;
        self.error = None;
        // Sorting the merged list can move the current hit;
        // remember which hit it is, not just its index.
        let current = self.current().cloned();
        let raw = u32::try_from(result.hits.len()).unwrap_or(u32::MAX);
        for hit in result.hits {
            // The part is part of the identity: one tool call
            // can match in its input and its output at the
            // same offset, and those are two hits, not a repeat.
            if !self.hits.iter().any(|h| same_hit(h, &hit)) {
                self.hits.push(hit);
            }
        }
        self.fetched = offset.saturating_add(raw);
        // An empty page cannot advance the offset; paging
        // stops even if the daemon still claims truncation.
        self.truncated = result.truncated && raw > 0 && self.fetched < u32::MAX;
        // The watermark only moves forward: a later page
        // reporting an older through-seq (or a malformed
        // negative one) must not rewind it.
        self.through_seq = self.through_seq.max(result.through_seq.max(0));
        sort_hits(&mut self.hits);
        if let Some(current) = current {
            self.index = self.hits.iter().position(|h| same_hit(h, &current));
        }
        if self.index.is_none() && !self.hits.is_empty() {
            self.index = Some(0);
        }
        true
    }

    /// Records a failed search.
    pub fn fail(&mut self, message: impl Into<String>) {
        self.loading = false;
        self.error = Some(message.into());
    }

    /// Clears the search (bar closed / query emptied).
    pub fn clear(&mut self) {
        self.query.clear();
        self.hits.clear();
        self.index = None;
        self.truncated = false;
        self.fetched = 0;
        self.through_seq = 0;
        self.loading = false;
        self.error = None;
    }

    /// The current hit, when one is selected.
    #[must_use]
    pub fn current(&self) -> Option<&ThreadFindHit> {
        self.index.and_then(|i| self.hits.get(i))
    }

    /// Count label: `3 of 12`, `3 of 500+` when truncated,
    /// `No results` for a searched-but-empty query, empty before
    /// any query.
    #[must_use]
    pub fn count_label(&self) -> String {
        if self.hits.is_empty() {
            if self.query.is_empty() {
                String::new()
            } else {
                "No results".to_string()
            }
        } else {
            // A stale index past the hit list must not print
            // a count like "5 of 3"; fall back to the first.
            let current = self
                .index
                .filter(|index| *index < self.hits.len())
                .unwrap_or(0)
                + 1;
            let plus = if self.truncated { "+" } else { "" };
            format!("{current} of {}{plus}", self.hits.len())
        }
    }

    /// First hit index at or after the reading position
    /// `(seq, offset)`, wrapping to the first hit when none
    /// follows.
    #[must_use]
    pub fn first_index_from(&self, reading: Option<(i64, u32)>) -> Option<usize> {
        if self.hits.is_empty() {
            return None;
        }
        match reading {
            Some((seq, offset)) => Some(
                self.hits
                    .iter()
                    .position(|hit| hit.seq > seq || (hit.seq == seq && hit.offset >= offset))
                    .unwrap_or(0),
            ),
            None => Some(0),
        }
    }

    /// Selects hit `index` (ignored when out of range).
    pub fn select(&mut self, index: usize) {
        if index < self.hits.len() {
            self.index = Some(index);
        }
    }

    /// Steps by `delta` hits with wrap-around; returns the new
    /// current hit.
    pub fn step(&mut self, delta: i32) -> Option<&ThreadFindHit> {
        if self.hits.is_empty() {
            self.index = None;
            return None;
        }
        let len = i64::try_from(self.hits.len()).unwrap_or(1);
        // No (valid) current hit: stepping enters from the end
        // it moves toward, so next lands on the first hit and
        // previous on the last instead of skipping one.
        let current = match self.index.filter(|index| *index < self.hits.len()) {
            Some(index) => i64::try_from(index).unwrap_or(0),
            None if delta < 0 => len,
            None => -1,
        };
        let next = if delta == 0 && current < 0 {
            0
        } else {
            (current + i64::from(delta)).rem_euclid(len)
        };
        self.index = usize::try_from(next).ok();
        self.current()
    }

    /// Next hit (wrapping).
    pub fn next_hit(&mut self) -> Option<&ThreadFindHit> {
        self.step(1)
    }

    /// Previous hit (wrapping).
    pub fn prev_hit(&mut self) -> Option<&ThreadFindHit> {
        self.step(-1)
    }

    /// Whether the current hit sits before the loaded transcript
    /// window and needs an older page fetched first.
    #[must_use]
    pub fn current_needs_older_page(&self, loaded_min_seq: Option<i64>) -> bool {
        self.current()
            .is_some_and(|hit| needs_older_page(hit, loaded_min_seq))
    }
}

/// Whether `hit` lies before the loaded window (`loaded_min_seq`
/// is the smallest loaded block seq; `None` = nothing loaded, so
/// every hit needs paging).
#[must_use]
pub fn needs_older_page(hit: &ThreadFindHit, loaded_min_seq: Option<i64>) -> bool {
    match loaded_min_seq {
        Some(min) => hit.seq < min,
        None => true,
    }
}

/// Whether `hit` is inside the loaded seq range.
#[must_use]
pub fn hit_is_loaded(
    hit: &ThreadFindHit,
    loaded_min_seq: Option<i64>,
    loaded_max_seq: Option<i64>,
) -> bool {
    let after_min = loaded_min_seq.is_some_and(|min| hit.seq >= min);
    let before_max = loaded_max_seq.is_none_or(|max| hit.seq <= max);
    after_min && before_max
}

/// The loaded seq range of a block list, when non-empty.
#[must_use]
pub fn loaded_seq_range(blocks: &[Block]) -> Option<(i64, i64)> {
    let min = blocks.iter().map(Block::seq).min()?;
    let max = blocks.iter().map(Block::seq).max()?;
    Some((min, max))
}

fn fold_char(ch: char) -> char {
    // Lowercasing alone leaves final sigma and the micro
    // sign distinct from the letters they fold to in
    // caseless matching: `Σ` lowercases to `σ`, never `ς`,
    // and `Μ` to `μ`, never `µ`.
    match ch {
        '\u{3c2}' => '\u{3c3}',
        '\u{b5}' => '\u{3bc}',
        // Long s and the Greek symbol variants fold to
        // their letters in caseless matching too.
        '\u{17f}' => 's',
        '\u{3d0}' => '\u{3b2}',
        '\u{3d5}' => '\u{3c6}',
        '\u{3d6}' => '\u{3c0}',
        '\u{3f0}' => '\u{3ba}',
        '\u{3d1}' | '\u{3f1}' => '\u{3c1}',
        '\u{3f5}' => '\u{3b5}',
        _ => ch.to_lowercase().next().unwrap_or(ch),
    }
}

fn chars_match(a: char, b: char, case: CaseSensitivity) -> bool {
    if case == CaseSensitivity::Sensitive {
        a == b
    } else {
        fold_char(a) == fold_char(b)
    }
}

/// Non-overlapping highlight ranges of `query` in `text`, as
/// character offsets `(start, end)`.
#[must_use]
pub fn highlight_ranges(text: &str, query: &str, case: CaseSensitivity) -> Vec<(usize, usize)> {
    let haystack: Vec<char> = text.chars().collect();
    let needle: Vec<char> = query.chars().collect();
    if needle.is_empty() || needle.len() > haystack.len() {
        return Vec::new();
    }
    let mut ranges = Vec::new();
    let mut i = 0;
    while i + needle.len() <= haystack.len() {
        let matched = needle
            .iter()
            .enumerate()
            .all(|(j, &want)| chars_match(haystack[i + j], want, case));
        if matched {
            ranges.push((i, i + needle.len()));
            i += needle.len();
        } else {
            i += 1;
        }
    }
    ranges
}

/// The highlight range for one daemon hit inside its part text:
/// the daemon offset validated against the query, clamped to the
/// text. `None` when the offset does not hold the query (the
/// caller falls back to [`highlight_ranges`]).
#[must_use]
pub fn hit_range(
    text: &str,
    query: &str,
    case: CaseSensitivity,
    hit: &ThreadFindHit,
) -> Option<(usize, usize)> {
    let haystack: Vec<char> = text.chars().collect();
    let needle: Vec<char> = query.chars().collect();
    if needle.is_empty() {
        return None;
    }
    let start = usize::try_from(hit.offset).ok()?;
    let end = start.checked_add(needle.len())?;
    if end > haystack.len() {
        return None;
    }
    let matched = needle
        .iter()
        .enumerate()
        .all(|(j, &want)| chars_match(haystack[start + j], want, case));
    matched.then_some((start, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(seq: i64, offset: u32) -> ThreadFindHit {
        ThreadFindHit {
            seq,
            part: "message".to_string(),
            item_id: format!("m{seq}"),
            offset,
        }
    }

    fn result(hits: Vec<ThreadFindHit>, truncated: bool) -> ThreadsFindResult {
        ThreadsFindResult {
            hits,
            truncated,
            through_seq: 100,
        }
    }

    #[test]
    fn count_labels_and_truncation() {
        let mut find = FindState::new();
        assert_eq!(find.count_label(), "");
        find.begin_search("todo");
        find.apply_result(result(Vec::new(), false), None);
        assert_eq!(find.count_label(), "No results");
        find.apply_result(result(vec![hit(1, 0), hit(5, 2), hit(9, 0)], true), None);
        assert_eq!(find.count_label(), "1 of 3+");
        find.next_hit();
        assert_eq!(find.count_label(), "2 of 3+");
    }

    #[test]
    fn paging_appends_dedupes_and_drops_stale() {
        let mut find = FindState::new();
        find.begin_search("x");
        assert_eq!(find.next_offset(), None, "nothing fetched yet");
        find.apply_result(result(vec![hit(1, 0), hit(5, 0)], true), None);
        assert_eq!(find.next_offset(), Some(2));
        assert_eq!(find.begin_next_page(), Some(2));
        assert_eq!(find.next_offset(), None, "page in flight");
        // Offset shift repeats hit 5; dedupe on append, the
        // current index stays put.
        assert!(find.append_result(result(vec![hit(5, 0), hit(9, 0)], true), 2));
        let seqs: Vec<i64> = find.hits.iter().map(|h| h.seq).collect();
        assert_eq!(seqs, [1, 5, 9]);
        assert_eq!(find.index, Some(0));
        assert_eq!(find.fetched, 4, "raw count drives the offset");
        // Stale/duplicate page drops whole.
        assert!(!find.append_result(result(vec![hit(12, 0)], false), 2));
        assert_eq!(find.hits.len(), 3);
        // Failure keeps the offset for retry.
        assert_eq!(find.begin_next_page(), Some(4));
        find.fail("boom");
        assert_eq!(find.begin_next_page(), Some(4));
        assert!(find.append_result(result(vec![hit(12, 0)], false), 4));
        assert_eq!(find.next_offset(), None, "not truncated");
        assert_eq!(find.count_label(), "1 of 4");
        // Empty page claiming truncation stops paging.
        find.begin_search("y");
        find.apply_result(result(vec![hit(1, 0)], true), None);
        assert_eq!(find.begin_next_page(), Some(1));
        assert!(find.append_result(result(Vec::new(), true), 1));
        assert_eq!(find.next_offset(), None);
        // Clear resets paging.
        find.clear();
        assert_eq!(find.fetched, 0);
        assert_eq!(find.next_offset(), None);
    }

    #[test]
    fn stepping_wraps_and_first_index_follows_reading_seq() {
        let mut find = FindState::new();
        find.begin_search("x");
        find.apply_result(
            result(vec![hit(1, 0), hit(5, 0), hit(9, 0)], false),
            Some((6, 0)),
        );
        assert_eq!(find.index, Some(2));
        assert_eq!(find.next_hit().map(|h| h.seq), Some(1));
        assert_eq!(find.prev_hit().map(|h| h.seq), Some(9));
        assert_eq!(find.step(-2).map(|h| h.seq), Some(1));
        assert_eq!(find.step(1).map(|h| h.seq), Some(5));
        // Reading past the last hit wraps to the first.
        find.apply_result(result(vec![hit(1, 0), hit(5, 0)], false), Some((50, 0)));
        assert_eq!(find.index, Some(0));
        // The offset within the reading block counts.
        find.apply_result(
            result(vec![hit(5, 2), hit(5, 9), hit(9, 0)], false),
            Some((5, 4)),
        );
        assert_eq!(find.index, Some(1));
    }

    #[test]
    fn shuffled_pages_sort_into_transcript_order() {
        let mut find = FindState::new();
        find.begin_search("x");
        // A shuffled first page still steps forward through
        // the transcript, and the reading landing follows
        // transcript order, not arrival order.
        find.apply_result(
            result(vec![hit(9, 0), hit(1, 0), hit(5, 9), hit(5, 2)], true),
            Some((5, 4)),
        );
        let order: Vec<(i64, u32)> = find.hits.iter().map(|h| (h.seq, h.offset)).collect();
        assert_eq!(order, [(1, 0), (5, 2), (5, 9), (9, 0)]);
        assert_eq!(find.current().map(|h| (h.seq, h.offset)), Some((5, 9)));
        // An appended page that sorts before the current hit
        // keeps the current hit selected, not its old index.
        assert_eq!(find.begin_next_page(), Some(4));
        assert!(find.append_result(result(vec![hit(3, 0), hit(12, 0)], false), 4));
        let order: Vec<i64> = find.hits.iter().map(|h| h.seq).collect();
        assert_eq!(order, [1, 3, 5, 5, 9, 12]);
        assert_eq!(find.current().map(|h| (h.seq, h.offset)), Some((5, 9)));
        assert_eq!(find.next_hit().map(|h| h.seq), Some(9));
    }

    #[test]
    fn highlight_ranges_are_char_offsets() {
        assert_eq!(
            highlight_ranges("Todo todo TODO", "todo", CaseSensitivity::Insensitive),
            vec![(0, 4), (5, 9), (10, 14)]
        );
        assert_eq!(
            highlight_ranges("Todo todo", "todo", CaseSensitivity::Sensitive),
            vec![(5, 9)]
        );
        // Non-overlapping.
        assert_eq!(
            highlight_ranges("aaaa", "aa", CaseSensitivity::Insensitive),
            vec![(0, 2), (2, 4)]
        );
        // Character (not byte) offsets with multibyte text.
        assert_eq!(
            highlight_ranges("héllo héllo", "héllo", CaseSensitivity::Insensitive),
            vec![(0, 5), (6, 11)]
        );
        assert_eq!(
            highlight_ranges("abc", "", CaseSensitivity::Insensitive),
            Vec::new()
        );
    }

    #[test]
    fn hit_range_validates_daemon_offset() {
        let h = hit(1, 5);
        assert_eq!(
            hit_range("Todo todo", "todo", CaseSensitivity::Insensitive, &h),
            Some((5, 9))
        );
        assert_eq!(
            hit_range(
                "Todo todo",
                "todo",
                CaseSensitivity::Insensitive,
                &hit(1, 1)
            ),
            None
        );
        assert_eq!(
            hit_range(
                "Todo todo",
                "todo",
                CaseSensitivity::Insensitive,
                &hit(1, 99)
            ),
            None
        );
    }

    #[test]
    fn older_page_need_follows_loaded_window() {
        let h = hit(3, 0);
        assert!(needs_older_page(&h, Some(10)));
        assert!(!needs_older_page(&h, Some(3)));
        assert!(needs_older_page(&h, None));
        assert!(hit_is_loaded(&h, Some(1), Some(10)));
        assert!(!hit_is_loaded(&h, Some(5), Some(10)));
        let mut find = FindState::new();
        find.begin_search("x");
        find.apply_result(result(vec![hit(3, 0)], false), None);
        assert!(find.current_needs_older_page(Some(10)));
        assert!(!find.current_needs_older_page(Some(1)));
    }

    #[test]
    fn first_index_and_loaded_range_edges() {
        let mut find = FindState::new();
        assert_eq!(find.first_index_from(None), None);
        assert_eq!(find.first_index_from(Some((1, 0))), None);
        find.hits = vec![hit(2, 3), hit(2, 7), hit(4, 0)];
        assert_eq!(find.first_index_from(None), Some(0));
        // Exact reading position lands on that hit, not the next.
        assert_eq!(find.first_index_from(Some((2, 7))), Some(1));
        assert_eq!(find.first_index_from(Some((2, 8))), Some(2));
        assert_eq!(find.first_index_from(Some((-5, 0))), Some(0));
        assert_eq!(loaded_seq_range(&[]), None);
    }

    #[test]
    fn step_extremes_and_select_bounds() {
        let mut find = FindState::new();
        find.apply_result(result(vec![hit(1, 0), hit(5, 0), hit(9, 0)], false), None);
        // Out-of-range selection is ignored, not clamped.
        find.select(3);
        assert_eq!(find.index, Some(0));
        find.select(2);
        assert_eq!(find.index, Some(2));
        // Extreme deltas wrap without overflowing.
        assert!(find.step(i32::MAX).is_some());
        assert!(find.step(i32::MIN).is_some());
        assert!(find.current().is_some());
        // Stepping an empty state clears a stale index.
        find.hits.clear();
        assert!(find.step(1).is_none());
        assert_eq!(find.index, None);
    }

    #[test]
    fn append_dedupes_within_the_page_itself() {
        let mut find = FindState::new();
        find.apply_result(result(vec![hit(1, 0)], true), None);
        assert!(find.append_result(result(vec![hit(5, 0), hit(5, 0), hit(9, 0)], false), 1));
        let seqs: Vec<i64> = find.hits.iter().map(|h| h.seq).collect();
        assert_eq!(seqs, [1, 5, 9]);
        // The raw page size still drives the next offset.
        assert_eq!(find.fetched, 4);
    }

    #[test]
    fn empty_search_and_clear_reset_through_seq() {
        let mut find = FindState::new();
        find.case_sensitive = true;
        find.begin_search("x");
        find.apply_result(result(vec![hit(1, 0)], false), None);
        assert_eq!(find.through_seq, 100);
        // Emptying the query drops the old search's watermark
        // but keeps the case preference.
        find.begin_search("");
        assert_eq!(find.through_seq, 0);
        assert!(find.case_sensitive);
        find.begin_search("y");
        find.apply_result(result(vec![hit(2, 0)], false), None);
        find.clear();
        assert_eq!(find.through_seq, 0);
        assert!(find.case_sensitive);
    }

    #[test]
    fn hit_is_loaded_window_edges() {
        let h = hit(5, 0);
        assert!(hit_is_loaded(&h, Some(5), Some(5)));
        assert!(hit_is_loaded(&h, Some(1), None));
        assert!(!hit_is_loaded(&h, None, Some(9)));
        assert!(!hit_is_loaded(&h, Some(1), Some(4)));
    }

    #[test]
    fn count_label_never_exceeds_the_hit_count() {
        let mut find = FindState::new();
        find.begin_search("x");
        find.apply_result(result(vec![hit(1, 0), hit(5, 0)], true), None);
        // A stale index (hits replaced under it) falls back to
        // the first hit instead of printing "5 of 2+".
        find.index = Some(4);
        assert_eq!(find.count_label(), "1 of 2+");
        assert!(find.current().is_none());
        // Stepping recovers into range from the stale index.
        assert!(find.step(1).is_some());
        assert!(find.index.is_some_and(|i| i < find.hits.len()));
        // No index at all also counts from the first hit.
        find.index = None;
        assert_eq!(find.count_label(), "1 of 2+");
    }

    #[test]
    fn append_selects_first_hit_and_keeps_through_seq() {
        let mut find = FindState::new();
        find.begin_search("x");
        find.apply_result(result(vec![hit(1, 0)], true), None);
        find.index = None;
        let mut page = result(vec![hit(5, 0)], false);
        page.through_seq = 250;
        assert!(find.append_result(page, 1));
        assert_eq!(find.index, Some(0));
        assert_eq!(find.through_seq, 250);
        // A stale page leaves every field untouched.
        let mut stale = result(vec![hit(9, 0)], true);
        stale.through_seq = 999;
        assert!(!find.append_result(stale, 1));
        assert_eq!(find.through_seq, 250);
        assert_eq!(find.hits.len(), 2);
        assert!(!find.truncated);
    }

    #[test]
    fn negative_through_seq_clamps_to_zero() {
        // Seqs start at 0: a malformed negative watermark
        // from either the first page or an append clamps
        // there instead of becoming a negative cursor.
        let mut find = FindState::new();
        find.begin_search("x");
        let mut first = result(vec![hit(1, 0)], true);
        first.through_seq = -7;
        find.apply_result(first, None);
        assert_eq!(find.through_seq, 0);
        let mut page = result(vec![hit(5, 0)], false);
        page.through_seq = -1;
        assert!(find.append_result(page, 1));
        assert_eq!(find.through_seq, 0);
        // A later page reporting an older watermark does
        // not rewind a newer one.
        find.through_seq = 250;
        find.fetched = 2;
        let mut stale = result(vec![hit(9, 0)], false);
        stale.through_seq = 100;
        assert!(find.append_result(stale, 2));
        assert_eq!(find.through_seq, 250);
    }

    #[test]
    fn highlight_fold_is_per_character_not_expanding() {
        // Case folding compares one char to one char: the
        // Kelvin sign folds to k, but ß never expands to ss,
        // so ranges stay in the text's character offsets.
        assert_eq!(
            highlight_ranges("\u{212a}elvin", "k", CaseSensitivity::Insensitive),
            vec![(0, 1)]
        );
        assert_eq!(
            highlight_ranges("straße", "strasse", CaseSensitivity::Insensitive),
            Vec::new()
        );
        assert_eq!(
            highlight_ranges("STRASSE", "straße", CaseSensitivity::Insensitive),
            Vec::new()
        );
        // A query longer than the text matches nothing, and a
        // partial match at the end is not a range.
        assert_eq!(
            highlight_ranges("ab", "abc", CaseSensitivity::Insensitive),
            Vec::new()
        );
        assert_eq!(
            highlight_ranges("abcab", "abc", CaseSensitivity::Sensitive),
            vec![(0, 3)]
        );
    }

    #[test]
    fn highlight_fold_unifies_final_sigma_and_micro_sign() {
        // `Σ` lowercases to `σ`, so a plain lowercase fold
        // never matches word-final `ς`; caseless matching
        // treats them as one letter, both ways round. The
        // micro sign folds to Greek mu the same way.
        assert_eq!(
            highlight_ranges("ΟΔΟΣ", "οδος", CaseSensitivity::Insensitive),
            vec![(0, 4)]
        );
        assert_eq!(
            highlight_ranges("οδος", "ΟΔΟΣ", CaseSensitivity::Insensitive),
            vec![(0, 4)]
        );
        assert_eq!(
            highlight_ranges("5 \u{b5}m", "\u{3bc}", CaseSensitivity::Insensitive),
            vec![(2, 3)]
        );
        // Sensitive matching still tells them apart.
        assert_eq!(
            highlight_ranges("οδος", "οδοσ", CaseSensitivity::Sensitive),
            Vec::new()
        );
    }

    #[test]
    fn highlight_fold_unifies_long_s_and_greek_symbols() {
        // Caseless matching folds long s to s and the Greek
        // symbol variants to their letters; plain lowercase
        // leaves every one of these distinct.
        assert_eq!(
            highlight_ranges("\u{17f}ecret", "s", CaseSensitivity::Insensitive),
            vec![(0, 1)]
        );
        assert_eq!(
            highlight_ranges(
                "\u{3d1} \u{3d5} \u{3d6}",
                "\u{3c1}",
                CaseSensitivity::Insensitive
            ),
            vec![(0, 1)]
        );
        assert_eq!(
            highlight_ranges("\u{3d5}", "\u{3c6}", CaseSensitivity::Insensitive),
            vec![(0, 1)]
        );
        assert_eq!(
            highlight_ranges("\u{3d6}", "\u{3c0}", CaseSensitivity::Insensitive),
            vec![(0, 1)]
        );
    }

    #[test]
    fn append_keeps_same_offset_hits_in_different_parts() {
        // One tool call matching in its input and its output
        // at the same offset is two hits; dedupe keyed without
        // the part would drop the second as a repeat.
        let part_hit = |part: &str| ThreadFindHit {
            seq: 5,
            part: part.to_string(),
            item_id: "call-1".to_string(),
            offset: 3,
        };
        let mut find = FindState::new();
        find.begin_search("x");
        find.apply_result(result(vec![part_hit("input")], true), None);
        assert!(find.append_result(
            result(vec![part_hit("input"), part_hit("output")], false),
            1
        ));
        let parts: Vec<&str> = find.hits.iter().map(|h| h.part.as_str()).collect();
        assert_eq!(parts, ["input", "output"]);
        assert_eq!(find.fetched, 3, "raw count drives the offset");
    }

    #[test]
    fn paging_stops_when_fetched_count_saturates() {
        // Once the raw fetched count saturates at u32::MAX the
        // offset cannot advance, so offering another page
        // would re-request the same offset forever.
        let mut find = FindState::new();
        find.begin_search("x");
        find.apply_result(result(vec![hit(1, 0)], true), None);
        find.fetched = u32::MAX;
        assert_eq!(find.next_offset(), None);
        assert_eq!(find.begin_next_page(), None);
        assert!(!find.loading, "no page was started");
    }

    #[test]
    fn step_from_no_selection_lands_on_an_end_hit() {
        let mut find = FindState::new();
        find.apply_result(result(vec![hit(1, 0), hit(5, 0), hit(9, 0)], false), None);
        // No current hit: next is the first hit, not the
        // second; previous is the last.
        find.index = None;
        assert_eq!(find.next_hit().map(|h| h.seq), Some(1));
        find.index = None;
        assert_eq!(find.prev_hit().map(|h| h.seq), Some(9));
        // A stale index past the list behaves the same, and a
        // zero step recovers to the first hit (as the count
        // label already falls back to it).
        find.index = Some(99);
        assert_eq!(find.next_hit().map(|h| h.seq), Some(1));
        find.index = Some(99);
        assert_eq!(find.step(0).map(|h| h.seq), Some(1));
        // Larger steps count from the end they enter at.
        find.index = None;
        assert_eq!(find.step(2).map(|h| h.seq), Some(5));
        find.index = None;
        assert_eq!(find.step(-2).map(|h| h.seq), Some(5));
    }

    #[test]
    fn first_page_dedupes_like_appends() {
        let mut find = FindState::new();
        find.apply_result(result(vec![hit(1, 0), hit(1, 0), hit(5, 0)], true), None);
        let seqs: Vec<i64> = find.hits.iter().map(|h| h.seq).collect();
        assert_eq!(seqs, [1, 5]);
        // Raw fetched still drives the next page offset.
        assert_eq!(find.fetched, 3);
        assert_eq!(find.count_label(), "1 of 2+");
    }

    #[test]
    fn padded_hit_repeat_dedupes_on_apply_and_append() {
        // Padding is not part of a part name or item id: the
        // same match spelled with padding must not be stepped
        // onto twice.
        let padded = ThreadFindHit {
            part: " message ".to_string(),
            item_id: " m1 ".to_string(),
            ..hit(1, 0)
        };
        let mut find = FindState::new();
        find.apply_result(result(vec![hit(1, 0), padded, hit(5, 0)], true), None);
        let seqs: Vec<i64> = find.hits.iter().map(|h| h.seq).collect();
        assert_eq!(seqs, [1, 5]);
        assert_eq!(find.fetched, 3, "raw count drives the offset");
        // Same on append: a padded repeat of hit 5 adds nothing.
        let padded_five = ThreadFindHit {
            item_id: "m5 ".to_string(),
            ..hit(5, 0)
        };
        assert!(find.append_result(result(vec![padded_five], false), 3));
        assert_eq!(find.hits.len(), 2);
        // A different part at the same offset is still a
        // different hit, padded or not.
        let other_part = ThreadFindHit {
            part: " reasoning".to_string(),
            ..hit(5, 0)
        };
        find.fetched = 4;
        assert!(find.append_result(result(vec![other_part], false), 4));
        assert_eq!(find.hits.len(), 3);
    }
}
