//! Commit graph rows and lane glyphs. Split from
//! `projects.rs` verbatim; public paths are re-exported by
//! the parent module.

use koko_protocol::projects::GitLogEntry;

// ---- commit graph ----

/// One commit-graph row with its lane geometry clamped to what
/// the daemon declared (a malformed lane never widens the UI).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphRow {
    /// Full commit hash (row key).
    pub hash: String,
    /// Commit hash (short form for display).
    pub short_hash: String,
    /// Subject.
    pub subject: String,
    /// Author.
    pub author: String,
    /// Commit date as the daemon formats it.
    pub date: String,
    /// Ref labels.
    pub refs: Vec<String>,
    /// Own lane.
    pub lane: u32,
    /// Lanes to draw entering/through/leaving.
    pub incoming: Vec<u32>,
    /// Lanes passing through.
    pub through: Vec<u32>,
    /// Lanes leaving.
    pub outgoing: Vec<u32>,
    /// Total lanes (at least lane+1, at most 32 for display).
    pub lane_count: u32,
    /// HEAD commit.
    pub is_head: bool,
    /// Merge commit (2+ parents).
    pub is_merge: bool,
}

/// Most graph lanes the UI draws; beyond this rows still list.
pub const MAX_GRAPH_LANES: u32 = 32;

/// Maps daemon graph entries to display rows.
#[must_use]
pub fn graph_rows(entries: &[GitLogEntry]) -> Vec<GraphRow> {
    entries
        .iter()
        .map(|e| {
            // Declared lane count wins: a malformed own lane is
            // clamped into it, never widens the graph. A daemon
            // that declares no lanes (0) gets just the own lane.
            let declared = if e.lane_count == 0 {
                e.lane.saturating_add(1)
            } else {
                e.lane_count
            };
            let lane_count = declared.clamp(1, MAX_GRAPH_LANES);
            let clamp = |lanes: &[u32]| {
                let mut out: Vec<u32> = lanes.iter().copied().filter(|l| *l < lane_count).collect();
                out.sort_unstable();
                out.dedup();
                out
            };
            // Padding is not part of a hash or a ref label,
            // a blank ref names nothing, and the same ref
            // listed twice labels the row once.
            let hash = e.hash.trim();
            let mut refs: Vec<String> = Vec::new();
            for label in e.refs.iter().map(|label| label.trim()) {
                if !label.is_empty() && !refs.iter().any(|kept| kept == label) {
                    refs.push(label.to_string());
                }
            }
            GraphRow {
                hash: hash.to_string(),
                short_hash: hash.chars().take(8).collect(),
                // Same padding rule as hash/refs: a padded
                // subject/author/date is that text, not
                // text with leading blanks in the row.
                subject: e.subject.trim().to_string(),
                author: e.author.trim().to_string(),
                date: e.date.trim().to_string(),
                refs,
                lane: e.lane.min(lane_count - 1),
                incoming: clamp(&e.incoming),
                through: clamp(&e.through),
                outgoing: clamp(&e.outgoing),
                lane_count,
                is_head: e.is_head,
                // A merge has two distinct parents: the same
                // parent listed twice (any padding), or a
                // blank one, is still one parent.
                is_merge: {
                    let mut parents: Vec<&str> = Vec::new();
                    for parent in e.parents.iter().map(|parent| parent.trim()) {
                        if !parent.is_empty() && !parents.contains(&parent) {
                            parents.push(parent);
                        }
                    }
                    parents.len() > 1
                },
            }
        })
        .collect()
}

/// Monospace lane strip for one graph row: `●` on the commit's
/// own lane, `│` on every other lane the daemon says crosses
/// the row (incoming, through, or outgoing), blank elsewhere.
/// Branch/merge diagonals are not drawn — the strip shows lane
/// occupancy only, never invented geometry.
#[must_use]
pub fn graph_lane_glyphs(row: &GraphRow) -> String {
    // Cap at the display maximum even for a row built outside
    // `graph_rows`: a malformed lane count must not widen (or
    // hang) the strip, and an out-of-range own lane clamps to
    // the last drawn lane so its dot stays visible.
    let lane_count = row.lane_count.min(MAX_GRAPH_LANES);
    let own = row.lane.min(lane_count.saturating_sub(1));
    let mut out = String::new();
    for lane in 0..lane_count {
        if lane > 0 {
            out.push(' ');
        }
        out.push(if lane == own {
            '●'
        } else if row.incoming.contains(&lane)
            || row.through.contains(&lane)
            || row.outgoing.contains(&lane)
        {
            '│'
        } else {
            ' '
        });
    }
    out.trim_end().to_string()
}
