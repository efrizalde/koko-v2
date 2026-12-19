//! M8 request builders: the RPCs the shell issues for projects,
//! schedules, notes, and tasks. Row derivation lives in
//! `koko_core::projects` and renders through generated shapes in
//! `lib.rs`; this file only names wire methods and params.
//! Roots preview/apply plus browse/scan builders serve the folders editor; members/map builders serve the project detail panel. The git-graph caller records
//! [`git_log_params`] through core paging from the Changes panel.

use koko_protocol::projects::{
    FederatedListParams, GitLogParams, HistorySearchParams, NotesCreateParams, NotesIdParams,
    NotesPinParams, NotesSearchParams, NotesTidyParams, NotesUpdateParams, ProjectRefParams,
    ProjectsBrowseParams, ProjectsMembersRetryParams, ProjectsRootsApplyParams,
    ProjectsRootsPreviewParams, ProjectsScanReposParams, ProjectsScanReposResult,
    ProjectsUpdateParams, RootDraft, ScheduleDraft, ScheduleRef, SchedulesDeleteParams,
    SchedulesGetParams, SchedulesListParams, SchedulesPreviewParams, SchedulesSetEnabledParams,
    SchedulesUpdateParams, TaskItemsCreateParams, TaskItemsIdParams, TaskItemsUpdateParams,
    methods,
};
use serde_json::Value;

/// A schedule's run state on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleState {
    /// The schedule fires on its cadence.
    Enabled,
    /// The schedule is paused.
    Disabled,
}

/// A note's pin state on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotePin {
    /// Pinned above the rest.
    Pinned,
    /// Ordinary ordering.
    Unpinned,
}

/// Whether a members retry also copies over-size repositories.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LargeCopy {
    /// Copy over-size repositories too (confirm-gated).
    Copy,
    /// Plain retry, no large copies.
    Skip,
}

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

/// `threads.search` page (palette/history).
#[must_use]
#[allow(
    dead_code,
    reason = "daemon request builder awaiting its surface wiring"
)]
pub fn history_search(params: &HistorySearchParams) -> Option<Request> {
    req!(methods::THREADS_SEARCH, params)
}

/// Commits per `git.log` graph page.
pub const GIT_LOG_LIMIT: u32 = 100;

/// Params for the `git.log` commit graph of one thread's
/// checkout, all branches, optionally searched
/// (subject/author/hash on the daemon). An empty/blank query
/// is omitted, not sent. The shell records these through
/// `ProjectsState::begin_git_log` so paging can continue the
/// same search.
#[must_use]
pub fn git_log_params(thread_id: &str, query: &str) -> GitLogParams {
    let query = query.trim();
    GitLogParams {
        thread_id: thread_id.to_string(),
        limit: Some(GIT_LOG_LIMIT),
        offset: None,
        all_branches: true,
        query: (!query.is_empty()).then(|| query.to_string()),
    }
}

/// Commits per dock history (`git.log`) page.
pub const DOCK_GIT_LOG_LIMIT: u32 = 50;

/// Params for the dock history fetch of one thread's
/// checkout: current branch only, unsearched. Distinct from
/// the graph params above; the shell records these through
/// `ProjectsState::begin_git_log` too, so the folded first
/// page seeds paging with the query it actually ran and
/// load-more never pages a graph search over dock rows (or
/// the reverse).
#[must_use]
pub fn dock_git_log_params(thread_id: &str) -> GitLogParams {
    GitLogParams {
        thread_id: thread_id.to_string(),
        limit: Some(DOCK_GIT_LOG_LIMIT),
        offset: None,
        all_branches: false,
        query: None,
    }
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

/// `schedules.get` with run history (Runs panel).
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
pub fn schedules_set_enabled(id: &str, state: ScheduleState) -> Option<Request> {
    req!(
        methods::SCHEDULES_SET_ENABLED,
        &SchedulesSetEnabledParams {
            id: id.to_string(),
            enabled: state == ScheduleState::Enabled,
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

/// `notes.get` (full body for the editor).
#[must_use]
pub fn notes_get(id: &str) -> Option<Request> {
    req!(
        methods::NOTES_GET,
        &koko_protocol::projects::NotesGetParams {
            id: Some(id.to_string()),
            thread_id: None,
        },
    )
}

/// `notes.update` (revision-guarded).
#[must_use]
pub fn notes_update(params: &NotesUpdateParams) -> Option<Request> {
    req!(methods::NOTES_UPDATE, params)
}

/// `notes.pin`.
#[must_use]
pub fn notes_pin(id: &str, pin: NotePin) -> Option<Request> {
    req!(
        methods::NOTES_PIN,
        &NotesPinParams {
            id: id.to_string(),
            pinned: pin == NotePin::Pinned,
        },
    )
}

/// `notes.delete` (soft; restore exists).
#[must_use]
pub fn notes_delete(id: &str) -> Option<Request> {
    req!(methods::NOTES_DELETE, &NotesIdParams { id: id.to_string() })
}

/// `notes.search` for the notes page; the link drops stale
/// answers, so only the latest query folds.
#[must_use]
pub fn notes_search(query: &str) -> Option<Request> {
    req!(
        methods::NOTES_SEARCH,
        &NotesSearchParams {
            query: query.to_string(),
            limit: None,
            machine: None,
        },
    )
}

/// `notes.tidy_offer` for one project's stale notes.
#[must_use]
pub fn notes_tidy_offer(project_id: &str) -> Option<Request> {
    req!(
        methods::NOTES_TIDY_OFFER,
        &NotesTidyParams {
            project_id: project_id.to_string(),
        },
    )
}

/// `notes.tidy_snooze` (7 days); answers the updated offer.
#[must_use]
pub fn notes_tidy_snooze(project_id: &str) -> Option<Request> {
    req!(
        methods::NOTES_TIDY_SNOOZE,
        &NotesTidyParams {
            project_id: project_id.to_string(),
        },
    )
}

/// `notes.tidy_start`: ask the Coordinator to tidy stale notes.
#[must_use]
pub fn notes_tidy_start(project_id: &str) -> Option<Request> {
    req!(
        methods::NOTES_TIDY_START,
        &NotesTidyParams {
            project_id: project_id.to_string(),
        },
    )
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

/// `tasks.items.update` (revision-guarded).
#[must_use]
pub fn tasks_update(params: &TaskItemsUpdateParams) -> Option<Request> {
    req!(methods::TASKS_ITEMS_UPDATE, params)
}

/// `tasks.items.delete` (soft; restore exists).
#[must_use]
pub fn tasks_delete(id: &str) -> Option<Request> {
    req!(
        methods::TASKS_ITEMS_DELETE,
        &TaskItemsIdParams { id: id.to_string() },
    )
}

/// `projects.roots.preview` for one candidate folder.
#[must_use]
pub fn roots_preview(project_id: &str, path: &str, draft: Vec<String>) -> Option<Request> {
    req!(
        methods::PROJECTS_ROOTS_PREVIEW,
        &ProjectsRootsPreviewParams {
            project_id: project_id.to_string(),
            paths: vec![path.to_string()],
            draft: Some(draft),
        },
    )
}

/// `projects.roots.apply`: complete replacement list.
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

/// `projects.browse` for the folders-editor picker; `None`
/// lists the daemon's home directory.
#[must_use]
pub fn projects_browse(path: Option<String>) -> Option<Request> {
    req!(methods::PROJECTS_BROWSE, &ProjectsBrowseParams { path })
}

/// `projects.scan_repos` over one folder (group candidates).
#[must_use]
pub fn projects_scan_repos(path: &str) -> Option<Request> {
    req!(
        methods::PROJECTS_SCAN_REPOS,
        &ProjectsScanReposParams {
            path: path.to_string(),
            include: Vec::new(),
            depth: None,
        },
    )
}

/// `projects.members.status` for one project.
#[must_use]
pub fn projects_members_status(project_id: &str) -> Option<Request> {
    req!(
        methods::PROJECTS_MEMBERS_STATUS,
        &ProjectRefParams {
            project_id: project_id.to_string(),
        },
    )
}

/// `projects.members.retry` for pending group members.
/// `copy_large` also copies over-size repositories from another
/// machine; callers gate it behind an explicit confirm.
#[must_use]
pub fn projects_members_retry(project_id: &str, large: LargeCopy) -> Option<Request> {
    req!(
        methods::PROJECTS_MEMBERS_RETRY,
        &ProjectsMembersRetryParams {
            project_id: project_id.to_string(),
            copy_large: large == LargeCopy::Copy,
        },
    )
}

/// `projects.update` replacing a group project's member list
/// (paths relative to the group folder, primary first). Group
/// only on the wire; callers check the kind before issuing.
#[must_use]
pub fn projects_update_members(project_id: &str, members: Vec<String>) -> Option<Request> {
    req!(
        methods::PROJECTS_UPDATE,
        &ProjectsUpdateParams {
            project_id: project_id.to_string(),
            name: None,
            worktrees_default: None,
            task_prefix: None,
            brief_in_all_threads: None,
            coordinator: None,
            space_id: None,
            members: Some(members),
            worktree_copy: None,
            worktree_seed: None,
            instructions_offer_dismissed: None,
        },
    )
}

/// `projects.add {kind: group, members}` creating a group
/// project from a scan selection. `None` when the scanned
/// folder is already a project (single-to-group conversion has
/// no wire call) or fewer than two members are selected; core
/// owns those checks.
#[must_use]
pub fn projects_add_group(scan: &ProjectsScanReposResult, selected: &[String]) -> Option<Request> {
    let params = koko_core::projects::group_add_params(scan, selected)?;
    req!(methods::PROJECTS_ADD, &params)
}

/// `projects.map` for one project.
#[must_use]
pub fn projects_map(project_id: &str) -> Option<Request> {
    req!(
        methods::PROJECTS_MAP,
        &ProjectRefParams {
            project_id: project_id.to_string(),
        },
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
        let graph = serde_json::to_value(git_log_params("t1", "  fix ")).unwrap();
        assert_eq!(graph["thread_id"], "t1");
        assert_eq!(graph["all_branches"], true);
        assert_eq!(graph["limit"], GIT_LOG_LIMIT);
        assert_eq!(graph["query"], "fix");
        assert!(graph.get("offset").is_none());
        let blank = serde_json::to_value(git_log_params("t1", "   ")).unwrap();
        assert!(blank.get("query").is_none());
        // Dock history: unsearched, current branch, its own
        // page size — recorded verbatim for paging.
        let dock = serde_json::to_value(dock_git_log_params("t1")).unwrap();
        assert_eq!(dock["thread_id"], "t1");
        assert_eq!(dock["limit"], DOCK_GIT_LOG_LIMIT);
        assert!(dock.get("query").is_none());
        assert!(dock.get("all_branches").is_none());
        assert!(dock.get("offset").is_none());
        assert_eq!(notes_get("n1").unwrap().method, "notes.get");
        let get = schedules_get("s1", 20).unwrap();
        assert_eq!(get.method, "schedules.get");
        assert_eq!(get.params["run_limit"], 20);
        let search = notes_search("rent").unwrap();
        assert_eq!(search.method, "notes.search");
        assert_eq!(search.params["query"], "rent");
        assert!(search.params.get("limit").is_none());
        assert_eq!(notes_tidy_offer("p1").unwrap().method, "notes.tidy_offer");
        assert_eq!(notes_tidy_snooze("p1").unwrap().params["project_id"], "p1");
        assert_eq!(notes_tidy_start("p1").unwrap().method, "notes.tidy_start");
        let browse = projects_browse(None).unwrap();
        assert_eq!(browse.method, "projects.browse");
        assert!(browse.params.get("path").is_none());
        assert_eq!(
            projects_browse(Some("/home/u".into())).unwrap().params["path"],
            "/home/u"
        );
        let scan = projects_scan_repos("/home/u/group").unwrap();
        assert_eq!(scan.method, "projects.scan_repos");
        assert_eq!(scan.params["path"], "/home/u/group");
        assert!(scan.params.get("include").is_none());
        assert_eq!(
            projects_members_status("p1").unwrap().method,
            "projects.members.status"
        );
        let retry = projects_members_retry("p1", LargeCopy::Skip).unwrap();
        assert_eq!(retry.method, "projects.members.retry");
        assert!(retry.params.get("copy_large").is_none());
        let retry_large = projects_members_retry("p1", LargeCopy::Copy).unwrap();
        assert_eq!(retry_large.params["copy_large"], true);
        let members = projects_update_members("p1", vec!["api".into(), "web".into()]).unwrap();
        assert_eq!(members.method, "projects.update");
        assert_eq!(members.params["project_id"], "p1");
        assert_eq!(members.params["members"], serde_json::json!(["api", "web"]));
        assert!(members.params.get("name").is_none());
        assert!(members.params.get("worktree_copy").is_none());
        let scan: ProjectsScanReposResult = serde_json::from_value(serde_json::json!({
            "path": "/home/u/group", "name": "group", "is_git": false,
            "candidates": [{"path": "api", "name": "api"}, {"path": "web", "name": "web"}]
        }))
        .unwrap();
        let add = projects_add_group(&scan, &["web".into(), "api".into()]).unwrap();
        assert_eq!(add.method, "projects.add");
        assert_eq!(add.params["path"], "/home/u/group");
        assert_eq!(add.params["kind"], "group");
        assert_eq!(add.params["members"], serde_json::json!(["api", "web"]));
        assert!(projects_add_group(&scan, &["api".into()]).is_none());
        let map = projects_map("p1").unwrap();
        assert_eq!(map.method, "projects.map");
        assert_eq!(map.params["project_id"], "p1");
    }
}
