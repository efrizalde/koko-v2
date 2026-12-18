//! M8 data mapping: Projects/Activity rows, schedules, notes,
//! tasks, search, and commit graph as Contract-ready JSON, plus
//! the RPC request builders the shell issues for them.
//!
//! This module is deliberately free of Exact types: row
//! derivation lives in `koko_core::projects`, wire shapes in
//! `koko_protocol::projects`, and this file only maps between
//! them and the flat JSON shapes `app.contract` renders. The
//! daemon link still drops raw-call responses (typed link events
//! for this surface are the protocol milestone's slice), so
//! request builders return `(method, params)` for the shell to
//! send and fold notifications back through
//! `koko_core::projects::ProjectsState` — nothing here pretends
//! a response arrived.

use std::collections::{HashMap, HashSet};

use koko_core::projects::{
    ActivityRow, GraphRow, ProjectRow, ProjectsState, ScheduleRow, SearchRow,
    TASK_COLUMNS, graph_rows, project_rows, schedule_rows, search_rows, sort_notes,
    tasks_in_column,
};
use koko_core::sidebar::relative_label;
use koko_protocol::model::{ThreadActivitySummary, ThreadSearchHit, ThreadSummary};
use koko_protocol::projects::ThreadOrg;
use koko_protocol::projects::{
    FederatedListParams, GitLogEntry, GitLogParams, HistorySearchParams, NotesCreateParams,
    ThreadsFindResult,
    NotesIdParams, NotesPinParams, ProjectsRootsApplyParams, ProjectsRootsPreviewParams, RootDraft,
    ScheduleDraft, ScheduleRef, SchedulesDeleteParams, SchedulesGetParams, SchedulesListParams,
    SchedulesPreviewParams, SchedulesSetEnabledParams, SchedulesUpdateParams,
    TaskItemsCreateParams, TaskItemsIdParams, ThreadsFindParams, methods,
};
use serde_json::{Value, json};

/// One RPC for the shell to issue.
pub struct Request {
    /// Wire method name.
    pub method: &'static str,
    /// JSON params.
    pub params: Value,
}

fn request(method: &'static str, params: Value) -> Request {
    Request { method, params }
}

/// Serializes params, then builds the request. A macro because
/// this crate has no direct `serde` dependency to name the
/// `Serialize` bound with.
macro_rules! req {
    ($method:expr, $params:expr $(,)?) => {
        Some(request($method, serde_json::to_value($params).ok()?))
    };
}

/// Activity rows as flat JSON (`kind` discriminates, matching
/// the M2 sidebar row convention).
#[must_use]
pub fn activity_rows_json(rows: &[ActivityRow]) -> Value {
    Value::Array(
        rows.iter()
            .map(|row| match row {
                ActivityRow::Group { group, count } => json!({
                    "kind": "group",
                    "key": format!("group-{}", group.label()),
                    "title": group.label(),
                    "count": count,
                }),
                ActivityRow::Thread {
                    id,
                    project_id,
                    project_name,
                    title,
                    provider_kind,
                    glyph,
                    selected,
                    tags,
                    side_chat,
                    snoozed_until,
                } => json!({
                    "kind": "thread",
                    "key": id,
                    "id": id,
                    "projectId": project_id,
                    "projectName": project_name,
                    "title": title,
                    "providerKind": provider_kind,
                    "glyph": format!("{glyph:?}").to_lowercase(),
                    "selected": selected,
                    "tags": tags,
                    "sideChat": side_chat,
                    "snoozedUntil": snoozed_until.clone().unwrap_or_default(),
                }),
            })
            .collect(),
    )
}

/// Project rows (identity + folder/thread/attention counts)
/// for a projects surface. `key` mirrors the sidebar row
/// convention so a Contract list can key on it directly.
#[must_use]
pub fn project_rows_json(
    state: &ProjectsState,
    threads: &[ThreadSummary],
    activity: &HashMap<String, ThreadActivitySummary>,
    unread: &HashSet<String>,
    now_ms: i64,
) -> Value {
    Value::Array(
        project_rows(&state.projects, threads, &state.org, activity, unread, now_ms)
            .iter()
            .map(|row: &ProjectRow| {
                json!({
                    "key": row.id,
                    "id": row.id,
                    "name": row.name,
                    "path": row.path,
                    "kind": row.kind,
                    "folderCount": row.folder_count,
                    "rootCount": row.root_count,
                    "rootsRevision": row.roots_revision,
                    "threadCount": row.thread_count,
                    "attentionCount": row.attention_count,
                    "empty": row.empty,
                })
            })
            .collect(),
    )
}

/// Schedule list rows in display order with status + timing.
/// Shape is a superset of the first M8 cut: `key`,
/// `projectName`, unified `reason`, and `actionable` ride
/// along so the rail schedules page mounts without lookups.
#[must_use]
pub fn schedule_rows_json(state: &ProjectsState) -> Value {
    Value::Array(
        schedule_rows(state)
            .iter()
            .map(|row: &ScheduleRow| {
                json!({
                    "key": row.id,
                    "id": row.id,
                    "name": row.name,
                    "projectId": row.project_id,
                    "projectName": row.project_name,
                    "status": row.status.as_str(),
                    "timing": row.timing,
                    "timeZone": row.time_zone,
                    "enabled": row.enabled,
                    "nextRunAt": row.next_run_at.clone().unwrap_or_default(),
                    "reason": row.reason.clone().unwrap_or_default(),
                    "unseenFailedRuns": row.unseen_failed_runs,
                    "actionable": row.actionable,
                })
            })
            .collect(),
    )
}

/// History-search / palette rows. Field names match the M2
/// `SearchHit` Contract shape (`projectName`, `providerKind`,
/// `timeLabel`, `snippet`, `selected`) plus `key`, `archived`,
/// `matchedAt`, and `tags` for the palette tabs — mounting is
/// a shape extension, not a rename.
#[must_use]
pub fn search_rows_json(
    hits: &[ThreadSearchHit],
    state: &ProjectsState,
    org: &HashMap<String, ThreadOrg>,
    selected: usize,
    now_ms: i64,
) -> Value {
    Value::Array(
        search_rows(hits, &state.projects, org, selected)
            .iter()
            .map(|row: &SearchRow| {
                // Palette relative labels are lowercase ("now").
                let label = relative_label(&row.updated_at, now_ms);
                json!({
                    "key": row.id,
                    "id": row.id,
                    "title": row.title,
                    "projectId": row.project_id,
                    "projectName": row.project_name,
                    "providerKind": row.provider_kind,
                    "timeLabel": if label == "Now" { "now".to_string() } else { label },
                    "snippet": row.snippet.clone().unwrap_or_default(),
                    "matchedAt": row.matched_at.clone().unwrap_or_default(),
                    "archived": row.archived,
                    "tags": row.tags,
                    "selected": row.selected,
                })
            })
            .collect(),
    )
}

/// Find-in-thread rows for one `threads.find` page, keyed by
/// seq+item so paging appends never collide in a Contract list.
#[must_use]
pub fn find_rows_json(result: &ThreadsFindResult) -> Value {
    Value::Array(
        result
            .hits
            .iter()
            .map(|hit| {
                json!({
                    "key": format!("{}:{}", hit.seq, hit.item_id),
                    "seq": hit.seq,
                    "turnId": hit.turn_id.clone().unwrap_or_default(),
                    "part": format!("{:?}", hit.part).to_lowercase(),
                    "itemId": hit.item_id,
                    "offset": hit.offset,
                    "length": hit.length,
                    "snippet": hit.snippet,
                    "role": hit.role.map(|r| format!("{r:?}").to_lowercase()).unwrap_or_default(),
                    "at": hit.at.clone().unwrap_or_default(),
                })
            })
            .collect(),
    )
}


/// Note rows, pinned gallery first.
#[must_use]
pub fn note_rows_json(state: &ProjectsState, include_deleted: bool) -> Value {
    let mut notes: Vec<_> = state.notes.iter().collect();
    sort_notes(&mut notes, include_deleted);
    Value::Array(
        notes
            .iter()
            .map(|n| {
                json!({
                    "id": n.id,
                    "title": n.title,
                    "preview": n.preview,
                    "scope": format!("{:?}", n.scope).to_lowercase(),
                    "projectId": n.project_id.clone().unwrap_or_default(),
                    "pinned": n.pinned,
                    "checklist": koko_core::projects::checklist_label(n),
                    "revision": n.revision,
                    "updatedAt": n.updated_at,
                    "deleted": n.deleted_at.is_some(),
                })
            })
            .collect(),
    )
}

/// Task board as columns of rows.
#[must_use]
pub fn task_board_json(state: &ProjectsState) -> Value {
    Value::Array(
        TASK_COLUMNS
            .iter()
            .map(|status| {
                json!({
                    "status": status.as_str(),
                    "tasks": tasks_in_column(&state.tasks, *status)
                        .iter()
                        .map(|t| json!({
                            "id": t.id,
                            "key": t.key,
                            "title": t.title,
                            "priority": t.priority,
                            "projectId": t.project_id.clone().unwrap_or_default(),
                            "live": koko_core::projects::task_is_live(t),
                            "revision": t.revision,
                        }))
                        .collect::<Vec<_>>(),
                })
            })
            .collect(),
    )
}

/// Commit-graph rows for the history view.
#[must_use]
pub fn graph_rows_json(entries: &[GitLogEntry]) -> Value {
    Value::Array(
        graph_rows(entries)
            .iter()
            .map(|row: &GraphRow| {
                json!({
                    "hash": row.short_hash,
                    "subject": row.subject,
                    "author": row.author,
                    "refs": row.refs,
                    "lane": row.lane,
                    "incoming": row.incoming,
                    "through": row.through,
                    "outgoing": row.outgoing,
                    "laneCount": row.lane_count,
                    "isHead": row.is_head,
                    "isMerge": row.is_merge,
                })
            })
            .collect(),
    )
}

// ---- request builders (one per user action) ----

/// `projects.roots.preview` for picked folders.
#[must_use]
pub fn roots_preview(project_id: &str, paths: Vec<String>) -> Option<Request> {
    req!(
        methods::PROJECTS_ROOTS_PREVIEW,
        &ProjectsRootsPreviewParams {
            project_id: project_id.to_string(),
            paths,
            draft: None,
        },
    )
}

/// `projects.roots.apply` with the revision the edit started at.
#[must_use]
pub fn roots_apply(
    project_id: &str,
    expected_revision: u64,
    roots: Vec<RootDraft>,
) -> Option<Request> {
    req!(
        methods::PROJECTS_ROOTS_APPLY,
        &ProjectsRootsApplyParams {
            project_id: project_id.to_string(),
            expected_revision,
            roots,
        },
    )
}

/// `threads.search` page (palette/history).
#[must_use]
pub fn history_search(params: &HistorySearchParams) -> Option<Request> {
    req!(methods::THREADS_SEARCH, params)
}

/// `threads.find` page.
#[must_use]
pub fn thread_find(thread_id: &str, query: &str, offset: u32) -> Option<Request> {
    req!(
        methods::THREADS_FIND,
        &ThreadsFindParams {
            thread_id: thread_id.to_string(),
            query: query.to_string(),
            case_sensitive: None,
            limit: None,
            offset: Some(offset),
            from_at: None,
            to_at: None,
        },
    )
}

/// `git.log` page with optional search.
#[must_use]
pub fn git_log(thread_id: &str, query: Option<String>, offset: u32) -> Option<Request> {
    req!(
        methods::GIT_LOG,
        &GitLogParams {
            thread_id: thread_id.to_string(),
            limit: None,
            offset: Some(offset),
            all_branches: true,
            query,
        },
    )
}

/// `schedules.list`, optionally one project.
#[must_use]
pub fn schedules_list(project_id: Option<String>) -> Option<Request> {
    req!(methods::SCHEDULES_LIST, &SchedulesListParams { project_id })
}

/// `schedules.get` with run history.
#[must_use]
pub fn schedules_get(id: &str, run_limit: u32) -> Option<Request> {
    req!(
        methods::SCHEDULES_GET,
        &SchedulesGetParams {
            id: id.to_string(),
            run_limit: Some(run_limit),
        },
    )
}

/// `schedules.create` from an editor draft.
#[must_use]
pub fn schedules_create(draft: &ScheduleDraft) -> Option<Request> {
    req!(methods::SCHEDULES_CREATE, draft)
}

/// `schedules.update` from an editor draft.
#[must_use]
pub fn schedules_update(id: &str, draft: ScheduleDraft) -> Option<Request> {
    req!(
        methods::SCHEDULES_UPDATE,
        &SchedulesUpdateParams {
            id: id.to_string(),
            draft,
        },
    )
}

/// `schedules.set_enabled` (pause/resume).
#[must_use]
pub fn schedules_set_enabled(id: &str, enabled: bool) -> Option<Request> {
    req!(
        methods::SCHEDULES_SET_ENABLED,
        &SchedulesSetEnabledParams {
            id: id.to_string(),
            enabled,
        },
    )
}

/// `schedules.run` (run now).
#[must_use]
pub fn schedules_run(id: &str) -> Option<Request> {
    req!(methods::SCHEDULES_RUN, &ScheduleRef { id: id.to_string() })
}

/// `schedules.delete`, keeping run sessions by default.
#[must_use]
pub fn schedules_delete(id: &str) -> Option<Request> {
    req!(
        methods::SCHEDULES_DELETE,
        &SchedulesDeleteParams {
            id: id.to_string(),
            sessions: Default::default(),
        },
    )
}

/// `schedules.preview` for the editor as the person types.
#[must_use]
pub fn schedules_preview(draft: &ScheduleDraft) -> Option<Request> {
    req!(
        methods::SCHEDULES_PREVIEW,
        &SchedulesPreviewParams {
            timing: draft.timing.clone(),
            time_zone: draft.time_zone.clone(),
            count: Some(5),
        },
    )
}

/// `notes.list`, optionally federated (`machine: "all"`).
#[must_use]
pub fn notes_list(machine: Option<String>) -> Option<Request> {
    req!(methods::NOTES_LIST, &FederatedListParams { machine })
}

/// `notes.create`.
#[must_use]
pub fn notes_create(params: &NotesCreateParams) -> Option<Request> {
    req!(methods::NOTES_CREATE, params)
}

/// `notes.pin`.
#[must_use]
pub fn notes_pin(id: &str, pinned: bool) -> Option<Request> {
    req!(
        methods::NOTES_PIN,
        &NotesPinParams {
            id: id.to_string(),
            pinned,
        },
    )
}

/// `notes.delete` (soft; restore exists).
#[must_use]
pub fn notes_delete(id: &str) -> Option<Request> {
    req!(methods::NOTES_DELETE, &NotesIdParams { id: id.to_string() })
}

/// `tasks.items.list`, optionally federated.
#[must_use]
pub fn tasks_list(machine: Option<String>) -> Option<Request> {
    req!(methods::TASKS_ITEMS_LIST, &FederatedListParams { machine })
}

/// `tasks.items.create`.
#[must_use]
pub fn tasks_create(params: &TaskItemsCreateParams) -> Option<Request> {
    req!(methods::TASKS_ITEMS_CREATE, params)
}

/// `tasks.items.delete` (soft; restore exists).
#[must_use]
pub fn tasks_delete(id: &str) -> Option<Request> {
    req!(
        methods::TASKS_ITEMS_DELETE,
        &TaskItemsIdParams { id: id.to_string() },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_builders_name_the_wire_methods() {
        assert_eq!(schedules_list(None).unwrap().method, "schedules.list");
        assert_eq!(
            notes_list(Some("all".to_string())).unwrap().params["machine"],
            "all"
        );
        assert_eq!(tasks_delete("k1").unwrap().method, "tasks.items.delete");
        let find = thread_find("t1", "bug", 500).unwrap();
        assert_eq!(find.method, "threads.find");
        assert_eq!(find.params["offset"], 500);
    }

    #[test]
    fn empty_state_maps_to_empty_rows() {
        let state = ProjectsState::default();
        assert_eq!(schedule_rows_json(&state), json!([]));
        assert_eq!(note_rows_json(&state, false), json!([]));
        assert_eq!(task_board_json(&state).as_array().unwrap().len(), 6);
        assert_eq!(activity_rows_json(&[]), json!([]));
        assert_eq!(graph_rows_json(&[]), json!([]));
        assert_eq!(
            project_rows_json(&state, &[], &HashMap::new(), &HashSet::new(), 0),
            json!([])
        );
        assert_eq!(
            search_rows_json(&[], &state, &HashMap::new(), 0, 0),
            json!([])
        );
        assert_eq!(find_rows_json(&ThreadsFindResult::default()), json!([]));
    }

    #[test]
    fn schedule_and_search_rows_carry_mount_fields() {
        let mut state = ProjectsState::default();
        state.fold_projects(
            serde_json::from_value(json!([{
                "id": "p1", "name": "Alpha", "path": "/p1"
            }]))
            .unwrap(),
        );
        state.fold_schedules(
            serde_json::from_value(json!([{
                "id": "s1", "name": "Daily", "prompt": "p",
                "project_id": "p1",
                "provider": {"kind": "codex", "instance": "default"},
                "machine": {"kind": "home"},
                "timing": {"kind": "daily", "time": "09:00"},
                "enabled": true
            }]))
            .unwrap(),
        );
        let rows = schedule_rows_json(&state);
        assert_eq!(rows[0]["key"], "s1");
        assert_eq!(rows[0]["projectName"], "Alpha");
        assert_eq!(rows[0]["status"], "active");
        assert_eq!(rows[0]["actionable"], true);

        let hits: Vec<ThreadSearchHit> = serde_json::from_value(json!([{
            "thread": {"id": "t1", "project_id": "p1", "title": "Work",
                       "updated_at": "2026-12-19T11:00:00Z"},
            "snippet": "..hit.."
        }]))
        .unwrap();
        let now = koko_core::sidebar::parse_rfc3339_ms("2026-12-19T12:00:00Z").unwrap();
        let rows = search_rows_json(&hits, &state, &HashMap::new(), 0, now);
        assert_eq!(rows[0]["projectName"], "Alpha");
        assert_eq!(rows[0]["timeLabel"], "1h");
        assert_eq!(rows[0]["selected"], true);
        assert_eq!(rows[0]["archived"], false);
    }
}
