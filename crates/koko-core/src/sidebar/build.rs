//! [`build_rows`]: assembling the flat sidebar row list,
//! including nested child threads. Split from `sidebar.rs`
//! verbatim; public paths are re-exported by the parent module.

use super::classify::{child_value_str, order_project_refs};
use super::sections::{
    apply_tree_facts, by_id as by_id_map, org_matches_search, project_rows, recents_rows, set_has,
};
use super::{
    SUBAGENT_SIDEBAR_RECENT_MS, SidebarInput, SidebarRow, attention_items, filter_empty_text,
    is_child_working, parse_rfc3339_ms, thread_matches_filter, thread_matches_search,
};
use koko_protocol::model::{ProjectSummary, ThreadStatus, ThreadSummary, is_free_chat_project};
use std::collections::{HashMap, HashSet};

/// Builds the flat sidebar row list.
#[allow(
    clippy::too_many_lines,
    reason = "single surface builder, splitting scatters it"
)]
pub fn build_rows(input: &SidebarInput) -> Vec<SidebarRow> {
    let searching = !input.search.trim().is_empty();
    let filtering = input.filter.is_filtering() || searching;
    let narrowing = filtering || input.filter.attention;
    let dismissals = input.signals.attention_dismissals;

    let attention_ids: Option<HashSet<&str>> = input.filter.attention.then(|| {
        attention_items(input.threads, input.activity, input.unread, dismissals)
            .iter()
            .map(|item| {
                // Leak-free: ids are borrowed from the input threads.
                input
                    .threads
                    .iter()
                    .find(|t| t.id.trim() == item.thread_id)
                    .map_or("", |t| t.id.as_str())
            })
            .collect()
    });

    let top_visible = |t: &ThreadSummary| -> bool {
        t.status != ThreadStatus::Archived
            && !t.is_child()
            && attention_ids
                .as_ref()
                .is_none_or(|ids| ids.contains(t.id.as_str()))
            && thread_matches_filter(t, input.filter, by_id_map(input.activity, &t.id))
            && (thread_matches_search(t, input.search)
                || org_matches_search(by_id_map(input.org, &t.id), input.search))
    };

    let mut by_project: HashMap<&str, Vec<&ThreadSummary>> = HashMap::new();
    let mut free: Vec<&ThreadSummary> = Vec::new();
    for t in input.threads.iter().filter(|t| top_visible(t)) {
        if is_free_chat_project(t.project_id.trim()) {
            free.push(t);
        } else {
            by_project.entry(t.project_id.trim()).or_default().push(t);
        }
    }

    let projects: Vec<&ProjectSummary> = input
        .projects
        .iter()
        .filter(|p| !is_free_chat_project(p.id.trim()))
        .collect();
    let ordered = order_project_refs(&projects, input.project_order);
    let visible_projects: Vec<&ProjectSummary> = if narrowing {
        ordered
            .into_iter()
            .filter(|p| by_project.get(p.id.trim()).is_some_and(|v| !v.is_empty()))
            .collect()
    } else {
        ordered
    };

    let shown_children = visible_child_threads(input);
    let mut rows = vec![SidebarRow::Label {
        space_name: input.space_name.map(str::to_string),
    }];

    if projects.is_empty() {
        rows.push(SidebarRow::Message {
            text: "No projects yet. Add a folder to see its threads here.".to_string(),
            clear_filter: false,
        });
    } else if narrowing && visible_projects.is_empty() && free.is_empty() {
        let (text, clear_filter) = if input.filter.attention && !filtering {
            (
                "You're all caught up. No threads need attention.".to_string(),
                false,
            )
        } else if searching {
            (
                format!("No threads match \u{201c}{}\u{201d}.", input.search.trim()),
                true,
            )
        } else {
            (format!("{}.", filter_empty_text(input.filter)), true)
        };
        rows.push(SidebarRow::Message { text, clear_filter });
    } else if narrowing && visible_projects.is_empty() {
        rows.push(SidebarRow::Message {
            text: format!("{} in projects.", filter_empty_text(input.filter)),
            clear_filter: true,
        });
    } else {
        let total = visible_projects.len();
        for (index, project) in visible_projects.iter().enumerate() {
            let threads = by_project
                .get(project.id.trim())
                .cloned()
                .unwrap_or_default();
            let children: Vec<&ThreadSummary> = shown_children
                .iter()
                .copied()
                .filter(|c| c.project_id.trim() == project.id.trim())
                .collect();
            project_rows(
                &mut rows,
                input,
                project,
                threads,
                &children,
                if index == 0 {
                    ProjectOrder::First
                } else {
                    ProjectOrder::Following
                },
                index,
                total,
                if narrowing {
                    SidebarScope::Narrowing
                } else {
                    SidebarScope::Browsing
                },
            );
        }
    }

    if !free.is_empty() {
        recents_rows(
            &mut rows,
            input,
            free,
            if narrowing {
                SidebarScope::Narrowing
            } else {
                SidebarScope::Browsing
            },
        );
    }

    apply_tree_facts(&mut rows);
    rows
}

/// Child threads the sidebar shows: working, open, or settled
/// within the recency window, plus the ancestors that keep them
/// reachable. Dismissed children stay gone until they work again
/// (or are opened).
fn visible_child_threads<'a>(input: &SidebarInput<'a>) -> Vec<&'a ThreadSummary> {
    let candidates: Vec<&ThreadSummary> = input
        .threads
        .iter()
        .filter(|t| t.is_child() && t.status != ThreadStatus::Archived)
        .collect();
    let mut by_id: HashMap<&str, &ThreadSummary> = HashMap::new();
    for t in &candidates {
        by_id.entry(t.id.trim()).or_insert(t);
    }
    let selected = |t: &ThreadSummary| {
        input
            .selected_id
            .is_some_and(|id| !id.trim().is_empty() && id.trim() == t.id.trim())
    };
    let dismissed = |t: &ThreadSummary| {
        set_has(input.signals.dismissed_children, &t.id) && !selected(t) && !is_child_working(t)
    };
    let recent = |t: &ThreadSummary| {
        child_value_str(t, "completed_at")
            .and_then(parse_rfc3339_ms)
            .is_some_and(|settled| {
                input.signals.now_ms.saturating_sub(settled) < SUBAGENT_SIDEBAR_RECENT_MS
            })
    };
    let mut keep: HashSet<&str> = HashSet::new();
    for t in &candidates {
        if dismissed(t) {
            continue;
        }
        if is_child_working(t) || selected(t) || recent(t) {
            keep.insert(t.id.trim());
        }
    }
    // Keep ancestors of kept children so the branch stays reachable.
    let kept: Vec<&str> = keep.iter().copied().collect();
    for id in kept {
        let mut current = by_id.get(id).copied();
        for _ in 0..16 {
            let Some(parent_id) = current.and_then(|t| t.parent_thread_id.as_deref()) else {
                break;
            };
            let Some(parent) = by_id.get(parent_id.trim()) else {
                break;
            };
            if dismissed(parent) || !keep.insert(parent.id.trim()) {
                break;
            }
            current = Some(parent);
        }
    }
    let mut shown: Vec<&ThreadSummary> = candidates
        .into_iter()
        .filter(|t| keep.contains(t.id.trim()))
        .collect();
    shown.sort_by(|a, b| {
        let started = |t: &ThreadSummary| {
            child_value_str(t, "started_at")
                .and_then(parse_rfc3339_ms)
                .unwrap_or(0)
        };
        started(a).cmp(&started(b)).then_with(|| a.id.cmp(&b.id))
    });
    shown
}

/// One flattened nested row: a thread plus its tree position.
pub(super) struct NestedRow<'a> {
    pub(super) thread: &'a ThreadSummary,
    pub(super) depth: usize,
    pub(super) child_count: usize,
    pub(super) open: bool,
}

/// Whether a flattened row itself shows, or only its open
/// descendants can.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RowVisibility {
    Visible,
    Hidden,
}

/// Whether the sidebar list is narrowed by search/filter, which
/// forces groups open and skips the Older split.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SidebarScope {
    Browsing,
    Narrowing,
}

impl SidebarScope {
    pub(super) const fn is_narrowing(self) -> bool {
        matches!(self, Self::Narrowing)
    }
}

/// A project header's place in the visible project list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ProjectOrder {
    First,
    Following,
}

/// Whether a thread row sits inside the nested tree or at the
/// top level (Recents).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RowNesting {
    Nested,
    TopLevel,
}

impl RowNesting {
    pub(super) const fn is_nested(self) -> bool {
        matches!(self, Self::Nested)
    }
}

fn append_nested_row<'a>(
    out: &mut Vec<NestedRow<'a>>,
    visited: &mut HashSet<&'a str>,
    children: &HashMap<&str, Vec<&'a ThreadSummary>>,
    open_of: &dyn Fn(&ThreadSummary) -> bool,
    thread: &'a ThreadSummary,
    depth: usize,
    visibility: RowVisibility,
) {
    if !visited.insert(thread.id.trim()) {
        return;
    }
    let kids: &[&ThreadSummary] = children.get(thread.id.trim()).map_or(&[], Vec::as_slice);
    let open = open_of(thread);
    if visibility == RowVisibility::Visible {
        out.push(NestedRow {
            thread,
            depth,
            child_count: kids.len(),
            open,
        });
    }
    for kid in kids {
        append_nested_row(
            out,
            visited,
            children,
            open_of,
            kid,
            depth + 1,
            if visibility == RowVisibility::Visible && open {
                RowVisibility::Visible
            } else {
                RowVisibility::Hidden
            },
        );
    }
}

/// Flattens threads into nested rows: children under their parents,
/// collapsed branches hidden, orphans and cycles still reachable,
/// the open thread's ancestors forced open unless explicitly closed.
pub(super) fn nested_thread_rows<'a>(
    threads: &[&'a ThreadSummary],
    expanded: &HashMap<String, bool>,
    selected_id: Option<&str>,
    default_open: &HashSet<&str>,
) -> Vec<NestedRow<'a>> {
    // Keyed by trimmed id: a padded duplicate is the same
    // thread, and a padded parent marker still nests.
    let mut by_id: HashMap<&str, &ThreadSummary> = HashMap::new();
    for t in threads {
        if !t.id.trim().is_empty() {
            by_id.entry(t.id.trim()).or_insert(t);
        }
    }
    let mut children: HashMap<&str, Vec<&ThreadSummary>> = HashMap::new();
    for t in threads {
        if let Some(parent) = t.parent_thread_id.as_deref()
            && parent.trim() != t.id.trim()
            && by_id.contains_key(parent.trim())
        {
            children.entry(parent.trim()).or_default().push(t);
        }
    }
    let mut ancestors: HashSet<&str> = HashSet::new();
    let mut current = selected_id.and_then(|id| by_id.get(id.trim()).copied());
    for _ in 0..16 {
        let Some(parent_id) = current.and_then(|t| t.parent_thread_id.as_deref()) else {
            break;
        };
        let Some(parent) = by_id.get(parent_id.trim()) else {
            break;
        };
        if !ancestors.insert(parent.id.trim()) {
            break;
        }
        current = Some(parent);
    }
    let open_of = |t: &ThreadSummary| {
        by_id_map(expanded, &t.id).copied().unwrap_or_else(|| {
            ancestors.contains(t.id.trim())
                || default_open.iter().any(|id| id.trim() == t.id.trim())
        })
    };

    let mut out: Vec<NestedRow> = Vec::new();
    let mut visited: HashSet<&str> = HashSet::new();
    for t in threads {
        let is_root = t.parent_thread_id.as_deref().is_none_or(|parent| {
            parent.trim() == t.id.trim() || !by_id.contains_key(parent.trim())
        });
        if is_root {
            append_nested_row(
                &mut out,
                &mut visited,
                &children,
                &open_of,
                t,
                0,
                RowVisibility::Visible,
            );
        }
    }
    // Cycles: anything unreachable from a root still shows.
    for t in threads {
        if !visited.contains(t.id.trim()) {
            append_nested_row(
                &mut out,
                &mut visited,
                &children,
                &open_of,
                t,
                0,
                RowVisibility::Visible,
            );
        }
    }
    out
}

/// Whether a shown child's root thread sits in the Older group.
pub(super) fn child_root_in_older(
    child: &ThreadSummary,
    by_id: &HashMap<&str, &ThreadSummary>,
    older_ids: &HashSet<&str>,
) -> bool {
    let mut current = Some(child);
    for _ in 0..16 {
        let Some(t) = current else { break };
        if older_ids.iter().any(|id| id.trim() == t.id.trim()) {
            return true;
        }
        current = t
            .parent_thread_id
            .as_deref()
            .and_then(|id| by_id.get(id.trim()).copied());
    }
    false
}
