//! Per-project and Recents row sections plus tree facts.
//! Split from `sidebar.rs` verbatim; crate-internal helpers
//! only, nothing here is part of the public surface.

use super::build::{
    NestedRow, ProjectOrder, RowNesting, SidebarScope, child_root_in_older, nested_thread_rows,
};
use super::classify::{activity_state_is, child_value_str};
use super::{
    ChildPhase, GlyphState, MAX_CHILD_DEPTH, MAX_PROJECT_THREADS, ReadState,
    SUBAGENT_SIDEBAR_HOLD_MS, SidebarInput, SidebarRow, child_phase, child_stop_route, glyph_state,
    in_older, is_snoozed, parse_rfc3339_ms, pending_badge, sort_threads, thread_attention,
};
use koko_protocol::model::{ProjectSummary, ThreadActivitySummary, ThreadStatus, ThreadSummary};
use koko_protocol::projects::ThreadOrg;
use std::collections::{HashMap, HashSet};

/// Map lookup by id: padding is not identity, so the
/// trimmed spelling is tried first, verbatim second
/// (matching attention items).
pub(super) fn by_id<'a, V>(map: &'a HashMap<String, V>, id: &str) -> Option<&'a V> {
    map.get(id.trim()).or_else(|| map.get(id))
}

/// Whether an id set holds this id in either spelling.
pub(super) fn set_has(set: &HashSet<String>, id: &str) -> bool {
    set.contains(id.trim()) || set.contains(id)
}

/// Read state for a thread id in either spelling.
fn read_state(unread: &HashSet<String>, id: &str) -> ReadState {
    if set_has(unread, id) {
        ReadState::Unread
    } else {
        ReadState::Read
    }
}

/// Rows for one project: header, coordinator affordance, capped
/// recent threads with nested children, Older group, empty and
/// archived rows.
#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "mirrors wire params"
)]
pub(super) fn project_rows(
    rows: &mut Vec<SidebarRow>,
    input: &SidebarInput,
    project: &ProjectSummary,
    mut threads: Vec<&ThreadSummary>,
    children: &[&ThreadSummary],
    place: ProjectOrder,
    index: usize,
    total: usize,
    scope: SidebarScope,
) {
    sort_threads(&mut threads);
    // Coordinator first.
    if let Some(pos) = threads
        .iter()
        .position(|t| t.is_coordinator_of(&project.id))
    {
        let coord = threads.remove(pos);
        threads.insert(0, coord);
    }
    let open = scope.is_narrowing() || !set_has(input.collapsed, &project.id);
    let (status, activity_state) = project_status(&threads, input.activity);
    rows.push(SidebarRow::Project {
        id: project.id.clone(),
        name: project.name.clone(),
        first: place == ProjectOrder::First,
        open,
        active: input.selected_id.is_none()
            && input
                .draft_project_id
                .is_some_and(|id| !id.trim().is_empty() && id.trim() == project.id.trim()),
        glyph: project_glyph(&threads, input.activity),
        has_draft: set_has(input.signals.draft_projects, &project.id)
            || input
                .draft_project_id
                .is_some_and(|id| !id.trim().is_empty() && id.trim() == project.id.trim()),
        can_move_up: index > 0,
        can_move_down: index + 1 < total,
        status,
        activity_state,
    });
    if !open {
        return;
    }

    let has_coordinator = threads.iter().any(|t| t.is_coordinator_of(&project.id));
    if !scope.is_narrowing() && !has_coordinator {
        rows.push(SidebarRow::CreateCoordinator {
            project_id: project.id.clone(),
        });
    }

    let dismissals = input.signals.attention_dismissals;
    let (recent, older): (Vec<&ThreadSummary>, Vec<&ThreadSummary>) = if scope.is_narrowing() {
        (threads.clone(), Vec::new())
    } else {
        threads.iter().copied().partition(|t| {
            !in_older(
                t,
                by_id(input.activity, &t.id),
                read_state(input.unread, &t.id),
                by_id(dismissals, &t.id).copied(),
            )
        })
    };
    let older_ids: HashSet<&str> = older.iter().map(|t| t.id.trim()).collect();
    let mut combined_by_id: HashMap<&str, &ThreadSummary> = HashMap::new();
    for t in threads.iter().chain(children.iter()) {
        combined_by_id.entry(t.id.trim()).or_insert(t);
    }

    // Children follow their root thread's group. While scope.is_narrowing(),
    // only descendants of shown threads appear.
    let shown_top: HashSet<&str> = threads.iter().map(|t| t.id.trim()).collect();
    let mut allowed: HashSet<&str> = shown_top;
    if scope.is_narrowing() {
        loop {
            let before = allowed.len();
            for child in children {
                if child
                    .parent_thread_id
                    .as_deref()
                    .is_some_and(|parent| allowed.contains(parent.trim()))
                {
                    allowed.insert(child.id.trim());
                }
            }
            if allowed.len() == before {
                break;
            }
        }
    }
    let (recent_children, older_children): (Vec<&ThreadSummary>, Vec<&ThreadSummary>) = children
        .iter()
        .copied()
        .filter(|c| !scope.is_narrowing() || allowed.contains(c.id.trim()))
        .partition(|c| !child_root_in_older(c, &combined_by_id, &older_ids));

    let default_open: HashSet<&str> = children
        .iter()
        .filter_map(|c| c.parent_thread_id.as_deref().map(str::trim))
        .collect();

    let show_all = scope.is_narrowing() || set_has(input.show_all, &project.id);
    let omitted = by_id(input.omitted, &project.id).copied().unwrap_or(0);
    let omitted_in_older = if older.is_empty() { 0 } else { omitted };
    let omitted_here = omitted - omitted_in_older;

    let mut recent_all: Vec<&ThreadSummary> = recent;
    recent_all.extend(recent_children.iter().copied());
    let nested = nested_thread_rows(
        &recent_all,
        input.signals.children_expanded,
        input.selected_id,
        &default_open,
    );
    let top_rows = nested.iter().filter(|n| !n.thread.is_child()).count();
    let mut counted = 0usize;
    let mut cutting = false;
    for n in &nested {
        if !show_all {
            if n.thread.is_child() {
                if cutting {
                    continue;
                }
            } else {
                cutting = counted >= MAX_PROJECT_THREADS;
                if cutting {
                    continue;
                }
                counted += 1;
            }
        }
        rows.push(nested_row(n, input, RowNesting::Nested));
    }
    if !scope.is_narrowing() && (top_rows > MAX_PROJECT_THREADS || omitted_here > 0) {
        let expanded = show_all && omitted_here == 0;
        let count = if show_all && omitted_here > 0 {
            omitted_here
        } else {
            u32::try_from(top_rows - MAX_PROJECT_THREADS.min(top_rows))
                .unwrap_or(u32::MAX)
                .saturating_add(omitted_here)
        };
        rows.push(SidebarRow::More {
            project_id: project.id.clone(),
            count,
            expanded,
            older: false,
        });
    }
    if !older.is_empty() {
        let older_open = set_has(input.older_open, &project.id);
        rows.push(SidebarRow::Older {
            project_id: project.id.clone(),
            open: older_open,
        });
        if older_open {
            let mut older_all: Vec<&ThreadSummary> = older;
            older_all.extend(older_children.iter().copied());
            let nested_older = nested_thread_rows(
                &older_all,
                input.signals.children_expanded,
                input.selected_id,
                &default_open,
            );
            for n in &nested_older {
                rows.push(nested_row(n, input, RowNesting::Nested));
            }
            if omitted_in_older > 0 {
                rows.push(SidebarRow::More {
                    project_id: project.id.clone(),
                    count: omitted_in_older,
                    expanded: false,
                    older: true,
                });
            }
        }
    }
    if threads.is_empty() {
        rows.push(SidebarRow::NoThreads {
            project_id: project.id.clone(),
        });
    }
    if !scope.is_narrowing()
        && by_id(input.archived_counts, &project.id)
            .copied()
            .unwrap_or(0)
            > 0
    {
        rows.push(SidebarRow::Archived {
            project_id: project.id.clone(),
        });
    }
}

/// The Recents section: free chats, most recent first, capped.
pub(super) fn recents_rows(
    rows: &mut Vec<SidebarRow>,
    input: &SidebarInput,
    mut free: Vec<&ThreadSummary>,
    scope: SidebarScope,
) {
    let open = scope.is_narrowing()
        || !input
            .collapsed
            .contains(koko_protocol::model::FREE_CHAT_PROJECT_ID);
    rows.push(SidebarRow::Recents { open });
    if open {
        // Recency by instant, not string (fractional
        // seconds / numeric offsets sort lexically wrong);
        // unparseable stamps last, then lexically.
        free.sort_by(|a, b| {
            parse_rfc3339_ms(&b.updated_at)
                .unwrap_or(i64::MIN)
                .cmp(&parse_rfc3339_ms(&a.updated_at).unwrap_or(i64::MIN))
                .then_with(|| b.updated_at.trim().cmp(a.updated_at.trim()))
                .then_with(|| b.last_seq.cmp(&a.last_seq))
                .then_with(|| a.id.trim().cmp(b.id.trim()))
        });
        for t in free.iter().take(MAX_PROJECT_THREADS) {
            rows.push(thread_row(t, input, None, RowNesting::TopLevel));
        }
    }
}

/// Sidebar search also matches a thread's tags (case-insensitive
/// substring, like title/preview in [`thread_matches_search`]).
pub(super) fn org_matches_search(org: Option<&ThreadOrg>, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    !q.is_empty() && org.is_some_and(|o| o.tags.iter().any(|tag| tag.to_lowercase().contains(&q)))
}

fn nested_row(n: &NestedRow, input: &SidebarInput, nesting: RowNesting) -> SidebarRow {
    if n.thread.is_child() {
        child_row(n, input)
    } else {
        thread_row(n.thread, input, Some(n), nesting)
    }
}

fn worktree_branch(t: &ThreadSummary) -> Option<String> {
    t.worktree
        .as_ref()
        .and_then(|w| w.get("branch"))
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
}

fn thread_row(
    t: &ThreadSummary,
    input: &SidebarInput,
    n: Option<&NestedRow>,
    nesting: RowNesting,
) -> SidebarRow {
    let activity = by_id(input.activity, &t.id);
    let attention = thread_attention(
        t,
        activity,
        read_state(input.unread, &t.id),
        by_id(input.signals.attention_dismissals, &t.id).copied(),
    );
    let depth = n.map_or(0, |n| n.depth);
    let org = by_id(input.org, &t.id);
    SidebarRow::Thread {
        id: t.id.clone(),
        project_id: t.project_id.clone(),
        // A blank coordinator id is an ordinary thread
        // (matching settle refusal), not a coordinator row.
        title: if t
            .coordinator_project_id
            .as_deref()
            .is_some_and(|id| !id.trim().is_empty())
        {
            "Open coordinator".to_string()
        } else if t.title.trim().is_empty() {
            "Untitled".to_string()
        } else {
            t.title.trim().to_string()
        },
        provider_kind: t.provider.kind.trim().to_string(),
        glyph: glyph_state(
            t,
            activity,
            if attention.unread {
                ReadState::Unread
            } else {
                ReadState::Read
            },
        ),
        badge: attention.badge,
        selected: input
            .selected_id
            .is_some_and(|id| !id.trim().is_empty() && id.trim() == t.id.trim()),
        pinned: t.pinned,
        tags: org.map_or_default(|o| o.tags.clone()),
        side_chat: org.is_some_and(ThreadOrg::is_side_chat),
        snoozed: is_snoozed(org, input.now_ms),
        unread: attention.unread,
        attention: attention.kind,
        coordinator: t
            .coordinator_project_id
            .as_deref()
            .is_some_and(|id| !id.trim().is_empty()),
        older: in_older(
            t,
            activity,
            if attention.unread {
                ReadState::Unread
            } else {
                ReadState::Read
            },
            by_id(input.signals.attention_dismissals, &t.id).copied(),
        ),
        keep_out_of_older: t.keep_out_of_older,
        worktree_branch: worktree_branch(t),
        depth,
        indent_depth: depth.min(MAX_CHILD_DEPTH),
        child_count: n.map_or(0, |n| n.child_count),
        children_open: n.is_some_and(|n| n.open),
        nested: nesting.is_nested(),
        last: false,
        rails: 0,
    }
}

fn child_row(n: &NestedRow, input: &SidebarInput) -> SidebarRow {
    let t = n.thread;
    let activity = by_id(input.activity, &t.id);
    let (phase, phase_word) = child_phase(t, activity);
    let badge = pending_badge(t, activity);
    let glyph = if badge.is_some() {
        GlyphState::Pending
    } else {
        match phase {
            ChildPhase::Working | ChildPhase::Waiting => GlyphState::Working,
            ChildPhase::Failed => GlyphState::Failed,
            _ => GlyphState::None,
        }
    };
    let selected = input
        .selected_id
        .is_some_and(|id| !id.trim().is_empty() && id.trim() == t.id.trim());
    let leaving = !selected
        && !matches!(phase, ChildPhase::Working | ChildPhase::Waiting)
        && child_value_str(t, "completed_at")
            .and_then(parse_rfc3339_ms)
            .is_some_and(|settled| {
                input.signals.now_ms.saturating_sub(settled) >= SUBAGENT_SIDEBAR_HOLD_MS
            });
    SidebarRow::Child {
        id: t.id.clone(),
        project_id: t.project_id.clone(),
        parent_id: t.parent_thread_id.clone(),
        title: if t.title.trim().is_empty() {
            if t.delegation.is_some() {
                "Agent".to_string()
            } else {
                "Subagent".to_string()
            }
        } else {
            t.title.trim().to_string()
        },
        provider_kind: t.provider.kind.trim().to_string(),
        glyph,
        badge,
        selected,
        delegated: t.delegation.is_some(),
        phase,
        phase_word,
        stop_route: child_stop_route(t),
        leaving,
        depth: n.depth,
        indent_depth: n.depth.min(MAX_CHILD_DEPTH),
        child_count: n.child_count,
        children_open: n.open,
        last: false,
        rails: 0,
    }
}

fn project_glyph(
    threads: &[&ThreadSummary],
    activity: &HashMap<String, ThreadActivitySummary>,
) -> GlyphState {
    let mut monitoring = false;
    for t in threads {
        match glyph_state(t, by_id(activity, &t.id), ReadState::Read) {
            GlyphState::Pending => return GlyphState::Pending,
            GlyphState::Working => return GlyphState::Working,
            GlyphState::Monitoring => monitoring = true,
            _ => {}
        }
    }
    if monitoring {
        GlyphState::Monitoring
    } else {
        GlyphState::None
    }
}

fn project_status(
    threads: &[&ThreadSummary],
    activity: &HashMap<String, ThreadActivitySummary>,
) -> (Option<ThreadStatus>, Option<&'static str>) {
    let mut waiting = false;
    let mut running = false;
    let mut working = false;
    let mut monitoring = false;
    for t in threads {
        waiting |= t.status == ThreadStatus::AwaitingApproval;
        running |= t.status == ThreadStatus::Running;
        if let Some(a) = by_id(activity, &t.id) {
            waiting |= a.pending_child_request.is_some();
            working |= activity_state_is(Some(a), "working");
            monitoring |= activity_state_is(Some(a), "monitoring");
        }
    }
    let activity_state = if working {
        Some("working")
    } else if monitoring {
        Some("monitoring")
    } else {
        None
    };
    let status = if waiting {
        Some(ThreadStatus::AwaitingApproval)
    } else if running {
        Some(ThreadStatus::Running)
    } else if activity_state.is_some() {
        Some(ThreadStatus::Idle)
    } else {
        None
    };
    (status, activity_state)
}

fn row_depth(row: &SidebarRow) -> usize {
    match row {
        SidebarRow::Thread { depth, nested, .. } if *nested => *depth,
        SidebarRow::Child { depth, .. } => *depth,
        _ => 0,
    }
}

fn is_tree_row(row: &SidebarRow) -> bool {
    matches!(row, SidebarRow::Child { .. })
        || matches!(row, SidebarRow::Thread { nested: true, .. })
}

/// Fills `last` and `rails` on tree rows: a row is last when no
/// sibling follows before the branch dedents, and each rail bit
/// marks an ancestor whose stem runs on past the row.
pub(super) fn apply_tree_facts(rows: &mut [SidebarRow]) {
    let depths: Vec<usize> = rows.iter().map(row_depth).collect();
    let mut last: Vec<bool> = vec![false; rows.len()];
    for i in 0..rows.len() {
        if !is_tree_row(&rows[i]) {
            continue;
        }
        let depth = depths[i];
        let mut is_last = true;
        for depth_j in depths.iter().skip(i + 1) {
            if *depth_j == depth {
                is_last = false;
                break;
            }
            if *depth_j < depth {
                break;
            }
        }
        last[i] = is_last;
    }
    let mut stack: Vec<usize> = Vec::new();
    for i in 0..rows.len() {
        if !is_tree_row(&rows[i]) {
            stack.clear();
            continue;
        }
        let depth = depths[i];
        stack.truncate(depth);
        let mut rails = 0u64;
        for (level, ancestor) in stack.iter().enumerate() {
            if !last[*ancestor] && level < 64 {
                rails |= 1u64 << level;
            }
        }
        match &mut rows[i] {
            SidebarRow::Thread {
                last: row_last,
                rails: row_rails,
                ..
            }
            | SidebarRow::Child {
                last: row_last,
                rails: row_rails,
                ..
            } => {
                *row_last = last[i];
                *row_rails = rails;
            }
            _ => {}
        }
        if stack.len() == depth {
            stack.push(i);
        } else {
            stack[depth] = i;
        }
    }
}
