//! M8 request builders: the RPCs the shell issues for projects,
//! schedules, notes, and tasks. Row derivation lives in
//! `koko_core::projects` and renders through generated shapes in
//! `lib.rs`; this file only names wire methods and params.
//! Builders with no caller yet (create/update/preview, roots,
//! find, git log) stay because their surfaces are the next M8
//! slices; row JSON builders were deleted once shapes replaced
//! them.

use koko_protocol::projects::{
    FederatedListParams, GitLogParams, HistorySearchParams, NotesCreateParams, NotesIdParams,
    NotesPinParams, ProjectsRootsApplyParams, ProjectsRootsPreviewParams, RootDraft, ScheduleDraft,
    ScheduleRef, SchedulesDeleteParams, SchedulesGetParams, SchedulesListParams,
    SchedulesPreviewParams, SchedulesSetEnabledParams, SchedulesUpdateParams,
    TaskItemsCreateParams, TaskItemsIdParams, ThreadsFindParams, methods,
};
use serde_json::Value;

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

/// `projects.roots.preview` for picked folders.
#[must_use]
#[allow(
    dead_code,
    reason = "daemon request builder awaiting its surface wiring"
)]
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
#[allow(
    dead_code,
    reason = "daemon request builder awaiting its surface wiring"
)]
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
#[allow(
    dead_code,
    reason = "daemon request builder awaiting its surface wiring"
)]
pub fn history_search(params: &HistorySearchParams) -> Option<Request> {
    req!(methods::THREADS_SEARCH, params)
}

/// `threads.find` page.
#[must_use]
#[allow(
    dead_code,
    reason = "daemon request builder awaiting its surface wiring"
)]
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
#[allow(
    dead_code,
    reason = "daemon request builder awaiting its surface wiring"
)]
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
#[allow(
    dead_code,
    reason = "daemon request builder awaiting its surface wiring"
)]
pub fn schedules_list(project_id: Option<String>) -> Option<Request> {
    req!(methods::SCHEDULES_LIST, &SchedulesListParams { project_id })
}

/// `schedules.get` with run history.
#[must_use]
#[allow(
    dead_code,
    reason = "daemon request builder awaiting its surface wiring"
)]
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
#[allow(
    dead_code,
    reason = "daemon request builder awaiting its surface wiring"
)]
pub fn schedules_create(draft: &ScheduleDraft) -> Option<Request> {
    req!(methods::SCHEDULES_CREATE, draft)
}

/// `schedules.update` from an editor draft.
#[must_use]
#[allow(
    dead_code,
    reason = "daemon request builder awaiting its surface wiring"
)]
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
#[allow(
    dead_code,
    reason = "daemon request builder awaiting its surface wiring"
)]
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
#[allow(
    dead_code,
    reason = "daemon request builder awaiting its surface wiring"
)]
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
#[allow(
    dead_code,
    reason = "daemon request builder awaiting its surface wiring"
)]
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
}
