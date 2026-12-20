//! M8 wire types: projects (multi-folder/group), sidebar
//! organization (settle/reopen, tags, snooze, side chats), history
//! search + find-in-thread, commit graph, schedules, notes, tasks.
//!
//! Shapes mirror koko main v0.3.2 (`b482d8f`): `methods.rs`
//! projects/threads/notes/tasks sections, `model.rs` `Project` /
//! `Thread` organization fields, and `schedule.rs`. Unknown fields
//! are ignored and unknown enum values decode as `Unknown` where
//! the wire allows it, so additive daemon changes never break an
//! older client. Timestamps stay RFC 3339 strings (the M1-M4
//! convention in [`crate::model`]); ids stay strings.
//!
//! Method names live here, not in [`crate::methods`], so each
//! milestone owns its registry slice without merge conflicts.

use serde::{Deserialize, Deserializer};

/// Method names for this milestone's surface.
pub mod methods {
    /// List projects (`refresh_git` optional).
    pub const PROJECTS_LIST: &str = "projects.list";
    /// Browse daemon-host directories for the add-project picker.
    pub const PROJECTS_BROWSE: &str = "projects.browse";
    /// Add a single or group project.
    pub const PROJECTS_ADD: &str = "projects.add";
    /// Update project fields / group members.
    pub const PROJECTS_UPDATE: &str = "projects.update";
    /// Remove a project (folders are never touched).
    pub const PROJECTS_REMOVE: &str = "projects.remove";
    /// Retry adding group members another machine added.
    pub const PROJECTS_MEMBERS_RETRY: &str = "projects.members.retry";
    /// Live group-member state.
    pub const PROJECTS_MEMBERS_STATUS: &str = "projects.members.status";
    /// Validate additional folders before they join (#997/#1011).
    pub const PROJECTS_ROOTS_PREVIEW: &str = "projects.roots.preview";
    /// Replace additional folders, revision-guarded.
    pub const PROJECTS_ROOTS_APPLY: &str = "projects.roots.apply";
    /// Scan a folder for group-member repositories.
    pub const PROJECTS_SCAN_REPOS: &str = "projects.scan_repos";
    /// Daemon-built project map.
    pub const PROJECTS_MAP: &str = "projects.map";
    /// Create shared instruction files in a group folder.
    pub const PROJECTS_INSTRUCTIONS_CREATE: &str = "projects.instructions.create";
    /// Plan adding this project to another machine.
    pub const PROJECTS_PROVISION_PLAN: &str = "projects.provision_plan";
    /// Add this project to another machine.
    pub const PROJECTS_PROVISION: &str = "projects.provision";
    /// Provisioning progress.
    pub const PROJECTS_PROVISION_STATUS: &str = "projects.provision.status";
    /// Full thread-history search with dates and paging (#703).
    pub const THREADS_SEARCH: &str = "threads.search";
    /// Find in one thread's whole persisted history.
    pub const THREADS_FIND: &str = "threads.find";
    /// Settle/reopen/tags/snooze and other thread fields.
    pub const THREADS_UPDATE: &str = "threads.update";
    /// Fork a thread; `side_chat: true` makes a side chat.
    pub const THREADS_FORK: &str = "threads.fork";
    /// Commit-history branch graph with search (#1018).
    pub const GIT_LOG: &str = "git.log";
    /// List schedules (optionally one project).
    pub const SCHEDULES_LIST: &str = "schedules.list";
    /// One schedule plus its runs.
    pub const SCHEDULES_GET: &str = "schedules.get";
    /// Create a schedule from a draft.
    pub const SCHEDULES_CREATE: &str = "schedules.create";
    /// Replace a schedule from a draft.
    pub const SCHEDULES_UPDATE: &str = "schedules.update";
    /// Pause/resume a schedule.
    pub const SCHEDULES_SET_ENABLED: &str = "schedules.set_enabled";
    /// Point a kept-thread schedule at a (moved) thread or none.
    pub const SCHEDULES_KEEP_THREAD: &str = "schedules.keep_thread";
    /// Delete a schedule, optionally its run sessions.
    pub const SCHEDULES_DELETE: &str = "schedules.delete";
    /// Run now; the next due time does not move.
    pub const SCHEDULES_RUN: &str = "schedules.run";
    /// Preview the next run times of a timing.
    pub const SCHEDULES_PREVIEW: &str = "schedules.preview";
    /// Hand a schedule to the machine it runs on.
    pub const SCHEDULES_MOVE: &str = "schedules.move";
    /// Approve a repository-shared schedule on this machine.
    pub const SCHEDULES_APPROVE: &str = "schedules.approve";
    /// Write a schedule into the repository file.
    pub const SCHEDULES_SHARE: &str = "schedules.share";
    /// Clear unseen failed-run count.
    pub const SCHEDULES_MARK_SEEN: &str = "schedules.mark_seen";
    /// List notes (optionally federated across machines).
    pub const NOTES_LIST: &str = "notes.list";
    /// One note by id or thread.
    pub const NOTES_GET: &str = "notes.get";
    /// Create a note.
    pub const NOTES_CREATE: &str = "notes.create";
    /// Update a note, revision-guarded.
    pub const NOTES_UPDATE: &str = "notes.update";
    /// Pin/unpin a note (pinned gallery).
    pub const NOTES_PIN: &str = "notes.pin";
    /// Move a note between scopes.
    pub const NOTES_MOVE: &str = "notes.move";
    /// Soft-delete a note (30 days in Recently deleted).
    pub const NOTES_DELETE: &str = "notes.delete";
    /// Restore a soft-deleted note.
    pub const NOTES_RESTORE: &str = "notes.restore";
    /// Permanently remove a deleted note.
    pub const NOTES_PURGE: &str = "notes.purge";
    /// Search notes (optionally federated).
    pub const NOTES_SEARCH: &str = "notes.search";
    /// Whether stale project notes should be tidied.
    pub const NOTES_TIDY_OFFER: &str = "notes.tidy_offer";
    /// Snooze the tidy offer for 7 days.
    pub const NOTES_TIDY_SNOOZE: &str = "notes.tidy_snooze";
    /// Ask the Coordinator to tidy stale notes.
    pub const NOTES_TIDY_START: &str = "notes.tidy_start";
    /// List user tasks (optionally federated).
    pub const TASKS_ITEMS_LIST: &str = "tasks.items.list";
    /// One task by id or key.
    pub const TASKS_ITEMS_GET: &str = "tasks.items.get";
    /// Create a task.
    pub const TASKS_ITEMS_CREATE: &str = "tasks.items.create";
    /// Update/reorder a task.
    pub const TASKS_ITEMS_UPDATE: &str = "tasks.items.update";
    /// Soft-delete a task (30 days).
    pub const TASKS_ITEMS_DELETE: &str = "tasks.items.delete";
    /// Restore a soft-deleted task.
    pub const TASKS_ITEMS_RESTORE: &str = "tasks.items.restore";
    /// Send a task to an agent thread.
    pub const TASKS_ITEMS_SEND: &str = "tasks.items.send";
    /// Send several tasks, separate or combined.
    pub const TASKS_ITEMS_SEND_BATCH: &str = "tasks.items.send_batch";
    /// Follow up on a task's run.
    pub const TASKS_ITEMS_FOLLOWUP: &str = "tasks.items.followup";
}

/// Notification names for this surface.
pub mod notifications {
    /// Projects changed; params carry the full list.
    pub const PROJECTS_CHANGED: &str = "projects.changed";
    /// A schedule or run changed.
    pub const SCHEDULES_CHANGED: &str = "schedules.changed";
    /// A note changed or was purged.
    pub const NOTES_CHANGED: &str = "notes.changed";
    /// A task changed or was deleted.
    pub const TASK_ITEMS_CHANGED: &str = "tasks.items.changed";
    /// Provisioning progress changed.
    pub const PROJECTS_PROVISION_CHANGED: &str = "projects.provision.changed";
}

/// Deserializes a present field (value or `null`) as `Some(..)`;
/// pair with `#[serde(default)]` so absent stays `None`. This is
/// how the daemon encodes "leave it" vs "clear it".
#[allow(
    clippy::option_option,
    reason = "absent vs explicitly null on the wire"
)] // absent vs null vs value is the wire contract
pub(crate) fn present_or_null<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

fn default_true() -> bool {
    true
}

mod core;
mod notes;
mod org;
mod schedules;
mod tasks;

pub use core::*;
pub use notes::*;
pub use org::*;
pub use schedules::*;
pub use tasks::*;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn project_detail_decodes_group_and_roots_and_defaults() {
        let p: ProjectDetail = serde_json::from_value(json!({
            "id": "p1", "name": "Group", "path": "/g", "is_git": false,
            "kind": "group",
            "members": [{"path": "api", "name": "api", "status": "ok"}],
            "roots": [{"id": "r1", "alias": "docs", "path": "/docs",
                       "is_git": true, "access": "read_write", "status": "ok"}],
            "roots_revision": 3, "future_field": {"x": 1}
        }))
        .unwrap();
        assert_eq!(p.kind, ProjectKind::Group);
        assert_eq!(p.members[0].status, MemberStatus::Ok);
        assert_eq!(p.roots[0].access, RootAccess::ReadWrite);
        assert_eq!(p.roots_revision, 3);
        assert!(p.worktree_seed, "seed defaults on like main");

        let old: ProjectDetail =
            serde_json::from_value(json!({"id": "p0", "name": "Old"})).unwrap();
        assert_eq!(old.kind, ProjectKind::Single);
        assert!(old.roots.is_empty() && old.members.is_empty());
    }

    #[test]
    #[allow(
        clippy::option_option,
        reason = "absent vs explicitly null on the wire"
    )] // absent vs null vs value is the wire contract
    fn present_or_null_distinguishes_absent_from_clear() {
        let absent: ProjectsUpdateParams =
            serde_json::from_value(json!({"project_id": "p1"})).unwrap();
        assert_eq!(absent.worktrees_default, None);
        let clear: ProjectsUpdateParams =
            serde_json::from_value(json!({"project_id": "p1", "worktrees_default": null})).unwrap();
        assert_eq!(clear.worktrees_default, Some(None));
        // And back: Some(None) encodes as explicit null, None omits.
        let wire = serde_json::to_value(&clear).unwrap();
        assert_eq!(wire["worktrees_default"], Value::Null);
        let wire = serde_json::to_value(&absent).unwrap();
        assert!(wire.get("worktrees_default").is_none());

        let mut wake = ThreadsUpdateOrgParams::new("t1");
        wake.snoozed_until = Some(None);
        let wire = serde_json::to_value(&wake).unwrap();
        assert_eq!(wire["snoozed_until"], Value::Null);
        assert!(wire.get("settle").is_none(), "false flags stay off wire");
    }

    #[test]
    fn thread_org_decodes_tags_snooze_side_chat() {
        let org: ThreadOrg = serde_json::from_value(json!({
            "id": "t1", "tags": ["urgent"], "snoozed_indefinitely": true,
            "forked_from": {"thread_id": "t0", "side_chat": true},
            "roots": [{"root_id": "r1", "alias": "docs",
                       "source_path": "/docs", "effective_path": "/wt/docs",
                       "access": "read_only"}]
        }))
        .unwrap();
        assert!(org.is_side_chat());
        assert!(org.has_snooze());
        assert_eq!(org.roots[0].access, RootAccess::ReadOnly);
        let plain: ThreadOrg = serde_json::from_value(json!({"id": "t2"})).unwrap();
        assert!(!plain.is_side_chat() && !plain.has_snooze());
    }

    #[test]
    fn tags_normalize_like_the_daemon() {
        let tags = vec![
            " urgent ".to_string(),
            "Urgent".to_string(),
            String::new(),
            "waiting  on review".to_string(),
        ];
        assert_eq!(
            normalize_thread_tags(&tags),
            ["urgent", "waiting on review"]
        );
        assert_eq!(
            normalize_thread_tags(&["x".repeat(40)]),
            ["x".repeat(MAX_THREAD_TAG_CHARS)]
        );
        let many: Vec<String> = (0..20).map(|i| format!("t{i}")).collect();
        assert_eq!(normalize_thread_tags(&many).len(), MAX_THREAD_TAGS);
    }

    #[test]
    fn schedule_timing_tagged_and_unknown_tolerated() {
        let daily: ScheduleTiming =
            serde_json::from_value(json!({"kind": "daily", "time": "09:00"})).unwrap();
        assert_eq!(
            daily,
            ScheduleTiming::Daily {
                time: "09:00".to_string()
            }
        );
        let weekly = ScheduleTiming::Weekly {
            days: vec![1, 3],
            time: "08:30".to_string(),
        };
        assert_eq!(
            serde_json::to_value(&weekly).unwrap(),
            json!({"kind": "weekly", "days": [1, 3], "time": "08:30"})
        );
        // A future timing kind must not break listing old clients.
        let future: ScheduleTiming =
            serde_json::from_value(json!({"kind": "moon_phase", "phase": "full"})).unwrap();
        assert_eq!(future, ScheduleTiming::Unknown);
        let machine: ScheduleMachine =
            serde_json::from_value(json!({"kind": "fixed", "machine_id": "m1", "name": "Desk"}))
                .unwrap();
        assert!(matches!(machine, ScheduleMachine::Fixed { .. }));
    }

    #[test]
    fn schedule_list_and_repo_states() {
        let list: SchedulesListResult = serde_json::from_value(json!({
            "schedules": [{
                "id": "s1", "name": "Nightly", "prompt": "check",
                "project_id": "p1",
                "provider": {"kind": "codex", "instance": "default"},
                "machine": {"kind": "home"},
                "timing": {"kind": "cron", "expr": "0 9 * * 1"},
                "time_zone": "Asia/Jakarta", "enabled": true,
                "repo": {"key": "nightly", "content_hash": "abc"}
            }],
            "time_zone": "Asia/Jakarta"
        }))
        .unwrap();
        let s = &list.schedules[0];
        assert_eq!(s.repo.as_ref().unwrap().state(), ScheduleRepoState::Pending);
        assert_eq!(s.draft().name, "Nightly");
        assert_eq!(s.thread_policy, ScheduleThreadPolicy::NewEach);
    }

    #[test]
    fn notes_tasks_and_federation_decode() {
        let notes: NotesListResult = serde_json::from_value(json!({
            "notes": [{"id": "n1", "scope": "project", "project_id": "p1",
                       "title": "Brief", "preview": "hi", "pinned": true,
                       "revision": 2, "checklist": {"done": 1, "total": 3}}],
            "federation": {"sections": [], "skipped": [
                {"machine_id": "m2", "machine_name": "Laptop", "reason": "offline"}],
                "footer": "Laptop offline"}
        }))
        .unwrap();
        assert!(notes.notes[0].pinned);
        assert_eq!(
            notes.federation.unwrap().skipped[0].reason,
            FederationSkipReason::Offline
        );

        let note: Note = serde_json::from_value(json!({
            "id": "n1", "scope": "global", "title": "T", "preview": "",
            "body": "# hi"
        }))
        .unwrap();
        assert_eq!(note.body, "# hi");
        assert_eq!(note.summary.title, "T");

        let tasks: TaskItemsListResult = serde_json::from_value(json!({
            "tasks": [{"id": "k1", "key": "ADE-1", "scope": "project",
                       "title": "Do", "status": "needs_review", "rank": 1.5,
                       "runs": []}]
        }))
        .unwrap();
        assert_eq!(tasks.tasks[0].status, TaskStatus::NeedsReview);
        assert!(!tasks.tasks[0].status.is_user_settable());
    }

    #[test]
    fn search_find_and_git_log_decode_with_defaults() {
        let params = HistorySearchParams {
            all_projects: true,
            archived_only: true,
            ..Default::default()
        };
        let wire = serde_json::to_value(&params).unwrap();
        assert_eq!(wire["limit"], THREAD_SEARCH_DEFAULT_LIMIT);
        assert_eq!(wire["archived_only"], true);

        let find: ThreadsFindResult = serde_json::from_value(json!({
            "hits": [{"seq": 7, "part": "tool_output", "item_id": "c1",
                      "offset": 3, "length": 4, "snippet": "..hit.."}],
            "truncated": true, "total": 900, "through_seq": 42
        }))
        .unwrap();
        assert_eq!(find.hits[0].part, ThreadFindPart::ToolOutput);
        assert_eq!(find.total, Some(900));

        let log: GitLogResult = serde_json::from_value(json!({
            "commits": [{"hash": "abc", "subject": "s", "lane": 1,
                         "incoming": [0, 1], "through": [0],
                         "outgoing": [1], "lane_count": 2, "is_head": true}],
            "branch": "main", "has_more": true
        }))
        .unwrap();
        assert_eq!(log.commits[0].lane_count, 2);
        assert!(log.has_more);
    }

    #[test]
    fn unknown_enum_values_decode_as_unknown() {
        let status: TaskStatus = serde_json::from_value(json!("blocked")).unwrap();
        assert_eq!(status, TaskStatus::Unknown);
        let access: RootAccess = serde_json::from_value(json!("admin")).unwrap();
        assert_eq!(access, RootAccess::Unknown);
        assert_eq!(
            access.narrowest(RootAccess::ReadWrite),
            RootAccess::ReadOnly
        );
    }

    #[test]
    fn unknown_kind_and_access_serialize_as_safe_fallbacks() {
        // A future daemon value decodes as Unknown; saving it back
        // (projects.add / roots.apply) must emit the documented
        // fallback, never the literal "unknown".
        let kind: ProjectKind = serde_json::from_value(json!("workspace")).unwrap();
        assert_eq!(kind, ProjectKind::Unknown);
        assert_eq!(serde_json::to_value(kind).unwrap(), json!("single"));
        assert!(!kind.is_single());
        assert!(ProjectKind::Single.is_single());
        assert_eq!(
            serde_json::to_value(ProjectKind::Group).unwrap(),
            json!("group")
        );
        let access: RootAccess = serde_json::from_value(json!("admin")).unwrap();
        assert_eq!(serde_json::to_value(access).unwrap(), json!("read_only"));
        assert_eq!(
            serde_json::to_value(RootAccess::ReadWrite).unwrap(),
            json!("read_write")
        );
        let draft = RootDraft {
            id: Some("r1".into()),
            path: "/x".into(),
            alias: None,
            access,
        };
        assert_eq!(serde_json::to_value(&draft).unwrap()["access"], "read_only");
    }

    #[test]
    fn narrowest_never_widens_access() {
        use RootAccess::{ReadOnly, ReadWrite, Unknown};
        for (a, b, want) in [
            (ReadWrite, ReadWrite, ReadWrite),
            (ReadWrite, ReadOnly, ReadOnly),
            (ReadOnly, ReadWrite, ReadOnly),
            (ReadOnly, ReadOnly, ReadOnly),
            (Unknown, ReadWrite, ReadOnly),
            (ReadWrite, Unknown, ReadOnly),
            (Unknown, Unknown, ReadOnly),
        ] {
            assert_eq!(a.narrowest(b), want, "{a:?} + {b:?}");
            assert_eq!(b.narrowest(a), want, "commutative {a:?} + {b:?}");
        }
    }

    #[test]
    fn task_status_wire_and_user_settable_tables() {
        for (status, wire, settable) in [
            (TaskStatus::Inbox, "inbox", true),
            (TaskStatus::Todo, "todo", true),
            (TaskStatus::Running, "running", false),
            (TaskStatus::NeedsReview, "needs_review", false),
            (TaskStatus::Done, "done", true),
            (TaskStatus::Canceled, "canceled", true),
            (TaskStatus::Unknown, "unknown", false),
        ] {
            assert_eq!(status.as_str(), wire);
            assert_eq!(status.is_user_settable(), settable, "{wire}");
            if status != TaskStatus::Unknown {
                let back: TaskStatus = serde_json::from_value(json!(wire)).unwrap();
                assert_eq!(back, status);
            }
        }
    }

    #[test]
    fn task_run_state_live_table() {
        for (state, live) in [
            (TaskRunState::Running, true),
            (TaskRunState::Waiting, true),
            (TaskRunState::Completed, false),
            (TaskRunState::Failed, false),
            (TaskRunState::Interrupted, false),
            (TaskRunState::Unknown, false),
        ] {
            assert_eq!(state.is_live(), live, "{state:?}");
        }
        let future: TaskRunState = serde_json::from_value(json!("paused")).unwrap();
        assert_eq!(future, TaskRunState::Unknown);
        assert!(!future.is_live());
    }

    #[test]
    fn schedule_thread_policy_keeps_thread_and_wire_names() {
        for (policy, wire, keeps) in [
            (ScheduleThreadPolicy::Continue, "continue", true),
            (ScheduleThreadPolicy::NewEach, "new_each", false),
            (ScheduleThreadPolicy::FreshSession, "fresh_session", true),
            // A policy this client predates never keeps a thread
            // and re-saves as the new-each default it reads as,
            // never the literal "unknown".
            (ScheduleThreadPolicy::Unknown, "new_each", false),
        ] {
            assert_eq!(policy.keeps_thread(), keeps, "{wire}");
            assert_eq!(serde_json::to_value(policy).unwrap(), json!(wire));
            if policy != ScheduleThreadPolicy::Unknown {
                let back: ScheduleThreadPolicy = serde_json::from_value(json!(wire)).unwrap();
                assert_eq!(back, policy);
            }
        }
        assert_eq!(
            ScheduleThreadPolicy::default(),
            ScheduleThreadPolicy::NewEach
        );
        let future: ScheduleThreadPolicy = serde_json::from_value(json!("rotate")).unwrap();
        assert_eq!(future, ScheduleThreadPolicy::Unknown);
        assert!(!future.keeps_thread());
    }

    #[test]
    fn schedule_delivery_and_missed_defaults_and_unknowns() {
        assert_eq!(ScheduleDelivery::default(), ScheduleDelivery::Queue);
        assert_eq!(ScheduleMissed::default(), ScheduleMissed::RunOnce);
        for (delivery, wire) in [
            (ScheduleDelivery::Queue, "queue"),
            (ScheduleDelivery::SteerOrStart, "steer_or_start"),
        ] {
            assert_eq!(serde_json::to_value(delivery).unwrap(), json!(wire));
            let back: ScheduleDelivery = serde_json::from_value(json!(wire)).unwrap();
            assert_eq!(back, delivery);
        }
        for (missed, wire) in [
            (ScheduleMissed::RunOnce, "run_once"),
            (ScheduleMissed::Skip, "skip"),
        ] {
            assert_eq!(serde_json::to_value(missed).unwrap(), json!(wire));
            let back: ScheduleMissed = serde_json::from_value(json!(wire)).unwrap();
            assert_eq!(back, missed);
        }
        let delivery: ScheduleDelivery = serde_json::from_value(json!("interrupt")).unwrap();
        assert_eq!(delivery, ScheduleDelivery::Unknown);
        let missed: ScheduleMissed = serde_json::from_value(json!("catch_up_all")).unwrap();
        assert_eq!(missed, ScheduleMissed::Unknown);
        // Unknowns re-save as the defaults they read as, never
        // the literal "unknown" (drafts are re-sent whole).
        assert_eq!(serde_json::to_value(delivery).unwrap(), json!("queue"));
        assert_eq!(serde_json::to_value(missed).unwrap(), json!("run_once"));
    }

    #[test]
    fn schedule_draft_with_unknown_policies_resaves_defaults() {
        // A schedule from a newer daemon, decoded and turned
        // back into an update draft: every policy this client
        // predates must land on the wire as its default, and
        // the queue-default delivery is omitted entirely.
        let draft: ScheduleDraft = serde_json::from_value(json!({
            "name": "nightly",
            "prompt": "tidy",
            "project_id": "p1",
            "provider": {"kind": "codex", "instance": "default"},
            "machine": {"kind": "home"},
            "timing": {"kind": "daily", "time": "09:00"},
            "thread_policy": "rotate",
            "delivery": "interrupt",
            "missed": "catch_up_all"
        }))
        .expect("draft parses");
        assert_eq!(draft.thread_policy, ScheduleThreadPolicy::Unknown);
        let wire = serde_json::to_value(&draft).expect("draft serializes");
        assert_eq!(wire["thread_policy"], "new_each");
        assert_eq!(wire["missed"], "run_once");
        assert!(wire.get("delivery").is_none(), "{wire}");
    }

    #[test]
    fn tags_truncation_dedupes_and_cap_ignores_drops() {
        // Truncation is by character, not byte: 30 two-byte
        // chars cut to 24 whole chars.
        let wide = "\u{e9}".repeat(30);
        assert_eq!(
            normalize_thread_tags(&[wide]),
            ["\u{e9}".repeat(MAX_THREAD_TAG_CHARS)]
        );
        // Tags differing only past the cut store identically,
        // so the second is a duplicate of the stored form.
        let a = format!("{}-alpha", "x".repeat(MAX_THREAD_TAG_CHARS));
        let b = format!("{}-beta", "x".repeat(MAX_THREAD_TAG_CHARS));
        assert_eq!(normalize_thread_tags(&[a, b]).len(), 1);
        // A cut landing on the collapsed space trims it.
        let spaced = format!("{} tail", "y".repeat(MAX_THREAD_TAG_CHARS - 1));
        assert_eq!(
            normalize_thread_tags(&[spaced]),
            ["y".repeat(MAX_THREAD_TAG_CHARS - 1)]
        );
        // Empties and duplicates do not consume cap slots.
        let mut tags = vec![String::new(), "  ".to_string(), "T0".to_string()];
        tags.extend((0..MAX_THREAD_TAGS).map(|i| format!("t{i}")));
        let normalized = normalize_thread_tags(&tags);
        assert_eq!(normalized.len(), MAX_THREAD_TAGS);
        assert_eq!(normalized[0], "T0", "first spelling wins");
        assert_eq!(normalized[MAX_THREAD_TAGS - 1], "t7");
    }

    fn repo_source() -> ScheduleRepoSource {
        ScheduleRepoSource {
            key: "nightly".to_string(),
            content_hash: "abc".to_string(),
            approved_hash: None,
            retired_at: None,
            problem: None,
        }
    }

    #[test]
    fn repo_schedule_state_matrix() {
        let mut source = repo_source();
        assert_eq!(source.state(), ScheduleRepoState::Pending);
        assert!(!source.approved());
        source.approved_hash = Some("abc".to_string());
        assert_eq!(source.state(), ScheduleRepoState::Approved);
        assert!(source.approved());
        source.content_hash = "def".to_string();
        assert_eq!(source.state(), ScheduleRepoState::Changed);
        assert!(!source.approved());
        // Retired wins over every other state and never runs.
        source.content_hash = "abc".to_string();
        source.retired_at = Some("2026-12-20T00:00:00Z".to_string());
        assert_eq!(source.state(), ScheduleRepoState::Retired);
        assert!(!source.approved());
    }

    #[test]
    fn repo_schedule_problem_is_invalid_and_never_approved() {
        // An entry that does not parse carries a problem; even a
        // hash matching a past approval must not read Approved.
        let mut source = repo_source();
        source.approved_hash = Some("abc".to_string());
        source.problem = Some("bad timing".to_string());
        assert_eq!(source.state(), ScheduleRepoState::Invalid);
        assert!(!source.approved());
        // Unapproved invalid entries are Invalid, not Pending.
        source.approved_hash = None;
        assert_eq!(source.state(), ScheduleRepoState::Invalid);
        // Empty hash (unparseable entry) is Invalid too.
        source.problem = None;
        source.content_hash = String::new();
        assert_eq!(source.state(), ScheduleRepoState::Invalid);
    }

    #[test]
    fn schedule_proposal_approval_needs_current_hash() {
        let mut proposal = ScheduleProposal {
            thread_id: "t1".to_string(),
            proposed_at: "2026-12-20T00:00:00Z".to_string(),
            revision: 2,
            content_hash: "abc".to_string(),
            approved_hash: None,
        };
        assert!(!proposal.approved());
        proposal.approved_hash = Some("stale".to_string());
        assert!(!proposal.approved());
        proposal.approved_hash = Some("abc".to_string());
        assert!(proposal.approved());
        // Empty hashes never count, even when both sides empty.
        proposal.content_hash = String::new();
        proposal.approved_hash = Some(String::new());
        assert!(!proposal.approved());
    }

    #[test]
    fn schedule_unknown_kinds_decode_and_defaults_hold() {
        let timing: ScheduleTiming =
            serde_json::from_value(json!({"kind": "lunar", "phase": "full"})).unwrap();
        assert_eq!(timing, ScheduleTiming::Unknown);
        let machine: ScheduleMachine = serde_json::from_value(json!({"kind": "pool"})).unwrap();
        assert_eq!(machine, ScheduleMachine::Unknown);
        assert_eq!(
            ScheduleThreadPolicy::default(),
            ScheduleThreadPolicy::NewEach
        );
        assert!(ScheduleThreadPolicy::Continue.keeps_thread());
        assert!(ScheduleThreadPolicy::FreshSession.keeps_thread());
        assert!(!ScheduleThreadPolicy::NewEach.keeps_thread());
        assert!(!ScheduleThreadPolicy::Unknown.keeps_thread());
        // Queue delivery is the omitted default on the wire.
        let draft: ScheduleDraft = serde_json::from_value(json!({
            "project_id": "p1",
            "provider": {"kind": "codex"},
            "machine": {"kind": "home"},
            "timing": {"kind": "daily", "time": "09:00"}
        }))
        .unwrap();
        assert_eq!(draft.delivery, ScheduleDelivery::Queue);
        assert!(draft.enabled, "drafts enable by default");
        let wire = serde_json::to_value(&draft).unwrap();
        assert!(wire.get("delivery").is_none(), "queue stays omitted");
        assert_eq!(wire["timing"]["kind"], "daily");
    }

    #[test]
    fn schedule_draft_keeps_editable_fields_only() {
        let schedule: Schedule = serde_json::from_value(json!({
            "id": "s1", "name": "Nightly", "prompt": "run",
            "project_id": "p1", "provider": {"kind": "codex"},
            "machine": {"kind": "any"},
            "timing": {"kind": "weekly", "days": [1, 3], "time": "08:30"},
            "time_zone": "Asia/Tokyo", "thread_policy": "continue",
            "delivery": "steer_or_start", "missed": "skip",
            "enabled": false, "next_run_at": "2026-12-21T08:30:00+09:00",
            "thread_id": "t9", "unseen_failed_runs": 2
        }))
        .unwrap();
        let draft = schedule.draft();
        assert_eq!(draft.name, "Nightly");
        assert_eq!(draft.time_zone, "Asia/Tokyo");
        assert_eq!(draft.thread_policy, ScheduleThreadPolicy::Continue);
        assert_eq!(draft.delivery, ScheduleDelivery::SteerOrStart);
        assert_eq!(draft.missed, ScheduleMissed::Skip);
        assert!(!draft.enabled);
        let wire = serde_json::to_value(&draft).unwrap();
        assert!(wire.get("id").is_none() && wire.get("thread_id").is_none());
        assert_eq!(wire["delivery"], "steer_or_start");
    }

    #[test]
    fn task_status_wire_and_settable_matrix() {
        for (status, wire, settable) in [
            (TaskStatus::Inbox, "inbox", true),
            (TaskStatus::Todo, "todo", true),
            (TaskStatus::Running, "running", false),
            (TaskStatus::NeedsReview, "needs_review", false),
            (TaskStatus::Done, "done", true),
            (TaskStatus::Canceled, "canceled", true),
            (TaskStatus::Unknown, "unknown", false),
        ] {
            assert_eq!(status.as_str(), wire);
            assert_eq!(status.is_user_settable(), settable, "{wire}");
            let decoded: TaskStatus = serde_json::from_value(json!(wire)).unwrap();
            assert_eq!(decoded, status);
        }
        // A future status decodes as Unknown, never an error.
        let future: TaskStatus = serde_json::from_value(json!("blocked")).unwrap();
        assert_eq!(future, TaskStatus::Unknown);
    }

    #[test]
    fn task_run_state_live_matrix_and_unknowns() {
        assert!(TaskRunState::Running.is_live());
        assert!(TaskRunState::Waiting.is_live());
        for state in [
            TaskRunState::Completed,
            TaskRunState::Failed,
            TaskRunState::Interrupted,
            TaskRunState::Unknown,
        ] {
            assert!(!state.is_live());
        }
        let future: TaskRunState = serde_json::from_value(json!("paused")).unwrap();
        assert_eq!(future, TaskRunState::Unknown);
        let scope: TaskScope = serde_json::from_value(json!("team")).unwrap();
        assert_eq!(scope, TaskScope::Unknown);
        assert_eq!(TaskBatchMode::default(), TaskBatchMode::Separate);
    }

    #[test]
    fn task_item_decodes_minimal_and_params_omit_absent() {
        let task: TaskItem = serde_json::from_value(json!({
            "id": "t1", "key": "ADE-12", "scope": "global",
            "title": "Ship", "status": "todo", "future": true
        }))
        .unwrap();
        assert_eq!(task.key, "ADE-12");
        assert!(task.runs.is_empty() && task.note_ids.is_empty());
        assert_eq!(task.priority, 0);
        let params = TaskItemsGetParams {
            id: None,
            key: Some("ADE-12".to_string()),
        };
        let wire = serde_json::to_value(&params).unwrap();
        assert_eq!(wire, json!({"key": "ADE-12"}));
        let empty: TaskItemsListResult = serde_json::from_value(json!({})).unwrap();
        assert!(empty.tasks.is_empty() && empty.federation.is_none());
    }

    #[test]
    fn schedule_run_occurrences_default_to_one() {
        let run: ScheduleRun = serde_json::from_value(json!({
            "id": "r1", "schedule_id": "s1", "trigger": "catch_up",
            "started_at": "2026-12-20T00:00:00Z", "outcome": "skipped"
        }))
        .unwrap();
        assert_eq!(run.occurrences, 1);
        assert_eq!(run.trigger, ScheduleRunTrigger::CatchUp);
        assert_eq!(run.outcome, ScheduleRunOutcome::Skipped);
        let future: ScheduleRunOutcome = serde_json::from_value(json!("timed_out")).unwrap();
        assert_eq!(future, ScheduleRunOutcome::Unknown);
    }

    #[test]
    fn schedule_delete_sessions_unknown_serializes_as_keep() {
        for (choice, wire) in [
            (ScheduleSessionsOnDelete::Keep, "keep"),
            (ScheduleSessionsOnDelete::Archive, "archive"),
            (ScheduleSessionsOnDelete::Delete, "delete"),
            // A future choice reads as keep; it must never go
            // back as the literal "unknown" the daemon refuses.
            (ScheduleSessionsOnDelete::Unknown, "keep"),
        ] {
            assert_eq!(choice.as_str(), wire);
            assert_eq!(serde_json::to_value(choice).unwrap(), json!(wire));
        }
        let future: ScheduleSessionsOnDelete = serde_json::from_value(json!("shred")).unwrap();
        assert_eq!(future, ScheduleSessionsOnDelete::Unknown);
        let params = SchedulesDeleteParams {
            id: "s1".to_string(),
            sessions: future,
        };
        assert_eq!(
            serde_json::to_value(&params).unwrap(),
            json!({"id": "s1", "sessions": "keep"})
        );
        // Absent sessions default to keep on decode.
        let params: SchedulesDeleteParams = serde_json::from_value(json!({"id": "s1"})).unwrap();
        assert_eq!(params.sessions, ScheduleSessionsOnDelete::Keep);
    }

    #[test]
    fn task_batch_mode_unknown_serializes_as_separate() {
        for (mode, wire) in [
            (TaskBatchMode::Separate, "separate"),
            (TaskBatchMode::Combined, "combined"),
            (TaskBatchMode::Unknown, "separate"),
        ] {
            assert_eq!(mode.as_str(), wire);
            assert_eq!(serde_json::to_value(mode).unwrap(), json!(wire));
            if mode != TaskBatchMode::Unknown {
                let back: TaskBatchMode = serde_json::from_value(json!(wire)).unwrap();
                assert_eq!(back, mode);
            }
        }
        let future: TaskBatchMode = serde_json::from_value(json!("swarm")).unwrap();
        assert_eq!(future, TaskBatchMode::Unknown);
    }

    #[test]
    fn task_params_omit_unknown_status_and_scope() {
        // Copying a future status/scope into params omits the
        // field (daemon default / leave unchanged) instead of
        // sending "unknown"; known values still go out.
        let create = TaskItemsCreateParams {
            scope: TaskScope::Global,
            project_id: None,
            title: "Ship".to_string(),
            body: None,
            status: Some(TaskStatus::Unknown),
            priority: None,
            note_ids: None,
            source: None,
        };
        let wire = serde_json::to_value(&create).unwrap();
        assert!(wire.get("status").is_none(), "{wire}");
        assert_eq!(wire["scope"], "global");

        let update = TaskItemsUpdateParams {
            id: "t1".to_string(),
            expected_revision: Some(3),
            title: None,
            body: None,
            status: Some(TaskStatus::Unknown),
            priority: None,
            scope: Some(TaskScope::Unknown),
            project_id: None,
            note_ids: None,
            pending_followup: None,
            before_id: None,
        };
        let wire = serde_json::to_value(&update).unwrap();
        assert!(wire.get("status").is_none(), "{wire}");
        assert!(wire.get("scope").is_none(), "{wire}");

        let known = TaskItemsUpdateParams {
            status: Some(TaskStatus::Done),
            scope: Some(TaskScope::Project),
            ..update
        };
        let wire = serde_json::to_value(&known).unwrap();
        assert_eq!(wire["status"], "done");
        assert_eq!(wire["scope"], "project");
    }

    #[test]
    fn note_params_omit_unknown_category_and_role() {
        let create = NotesCreateParams {
            scope: NoteScope::Global,
            project_id: None,
            title: Some("Brief".to_string()),
            body: None,
            project_role: Some(ProjectNoteRole::Unknown),
            category: Some(NoteCategory::Unknown),
        };
        let wire = serde_json::to_value(&create).unwrap();
        assert!(wire.get("project_role").is_none(), "{wire}");
        assert!(wire.get("category").is_none(), "{wire}");

        let update = NotesUpdateParams {
            id: Some("n1".to_string()),
            thread_id: None,
            expected_revision: 2,
            title: None,
            body: None,
            category: Some(NoteCategory::Unknown),
            clear_category: false,
        };
        let wire = serde_json::to_value(&update).unwrap();
        assert!(wire.get("category").is_none(), "{wire}");
        // Clearing stays explicit and distinct from omitting.
        let clearing = NotesUpdateParams {
            clear_category: true,
            ..update
        };
        let wire = serde_json::to_value(&clearing).unwrap();
        assert_eq!(wire["clear_category"], true);
        assert!(wire.get("category").is_none(), "{wire}");

        let known = NotesCreateParams {
            project_role: Some(ProjectNoteRole::Brief),
            category: Some(NoteCategory::Decision),
            ..create
        };
        let wire = serde_json::to_value(&known).unwrap();
        assert_eq!(wire["project_role"], "brief");
        assert_eq!(wire["category"], "decision");
    }

    #[test]
    fn normalize_thread_tags_dedupes_unicode_case() {
        // Case-insensitive means more than ASCII: the first
        // spelling wins for accented and Greek tags too.
        let tags = vec![
            "\u{c4}nderung".to_string(),
            "\u{e4}NDERUNG".to_string(),
            "\u{3a3}igma".to_string(),
            "\u{3c3}IGMA".to_string(),
            "plain".to_string(),
            "PLAIN".to_string(),
        ];
        assert_eq!(
            normalize_thread_tags(&tags),
            ["\u{c4}nderung", "\u{3a3}igma", "plain"]
        );
    }

    #[test]
    fn normalize_thread_tags_truncation_can_create_duplicates() {
        // Two tags differing only past the length cap are the
        // same stored tag; the second is dropped, and a tag
        // cut at a word boundary keeps no trailing space.
        let long = format!("{} alpha", "x".repeat(MAX_THREAD_TAG_CHARS - 1));
        let tags = vec![long.clone(), format!("{long} beta")];
        let out = normalize_thread_tags(&tags);
        assert_eq!(out.len(), 1);
        assert!(!out[0].ends_with(' '), "{out:?}");
        assert_eq!(out[0].chars().count(), MAX_THREAD_TAG_CHARS - 1);
    }

    #[test]
    fn repo_source_state_precedence_edges() {
        let source = |content: &str, approved: Option<&str>| ScheduleRepoSource {
            key: "nightly".to_string(),
            content_hash: content.to_string(),
            approved_hash: approved.map(str::to_string),
            retired_at: None,
            problem: None,
        };
        assert_eq!(source("abc", None).state(), ScheduleRepoState::Pending);
        assert_eq!(
            source("abc", Some("old")).state(),
            ScheduleRepoState::Changed
        );
        assert_eq!(
            source("abc", Some("abc")).state(),
            ScheduleRepoState::Approved
        );
        // An empty content hash is invalid even with a past
        // approval on file, and never counts as approved.
        let empty = source("", Some("abc"));
        assert_eq!(empty.state(), ScheduleRepoState::Invalid);
        assert!(!empty.approved());
        // A parse problem beats a matching approval; retirement
        // beats both.
        let mut broken = source("abc", Some("abc"));
        broken.problem = Some("bad timing".to_string());
        assert_eq!(broken.state(), ScheduleRepoState::Invalid);
        assert!(!broken.approved());
        broken.retired_at = Some("2026-12-20T00:00:00Z".to_string());
        assert_eq!(broken.state(), ScheduleRepoState::Retired);
        assert!(!broken.approved());
    }

    #[test]
    fn thread_org_side_chat_and_snooze_edges() {
        let mut org = ThreadOrg::default();
        assert!(!org.is_side_chat() && !org.has_snooze());
        // A plain fork (side_chat absent or false) is not a
        // side chat; only an explicit true marks one.
        org.forked_from = Some(ForkLineageSummary::default());
        assert!(!org.is_side_chat());
        org.forked_from.as_mut().unwrap().side_chat = Some(false);
        assert!(!org.is_side_chat());
        org.forked_from.as_mut().unwrap().side_chat = Some(true);
        assert!(org.is_side_chat());
        org.snoozed_until = Some("2026-12-21T09:00:00Z".to_string());
        assert!(org.has_snooze());
        org.snoozed_until = None;
        org.snoozed_indefinitely = true;
        assert!(org.has_snooze());
    }

    #[test]
    fn threads_update_org_wake_is_explicit_null() {
        // Some(None) wakes: the field goes out as null, which
        // is distinct from absent (leave the snooze alone).
        let mut params = ThreadsUpdateOrgParams::new("t1");
        let wire = serde_json::to_value(&params).unwrap();
        assert_eq!(wire, json!({"thread_id": "t1"}));
        params.snoozed_until = Some(None);
        let wire = serde_json::to_value(&params).unwrap();
        assert_eq!(wire["snoozed_until"], Value::Null);
        params.snoozed_until = Some(Some("2026-12-21T09:00:00Z".to_string()));
        let wire = serde_json::to_value(&params).unwrap();
        assert_eq!(wire["snoozed_until"], "2026-12-21T09:00:00Z");
        // And each form decodes back to itself.
        for value in [
            json!({"thread_id": "t1"}),
            json!({"thread_id": "t1", "snoozed_until": null}),
            json!({"thread_id": "t1", "snoozed_until": "2026-12-21T09:00:00Z"}),
        ] {
            let decoded: ThreadsUpdateOrgParams = serde_json::from_value(value.clone()).unwrap();
            assert_eq!(serde_json::to_value(&decoded).unwrap(), value);
        }
    }

    #[test]
    fn unknown_kinds_and_scopes_never_serialize_back() {
        // Unknown timing/machine/scope have no safe word to
        // send back: serialization fails instead of emitting
        // "unknown" for the daemon to refuse (or worse, a
        // guessed timing/machine/scope that moves the item).
        assert!(serde_json::to_value(ScheduleTiming::Unknown).is_err());
        assert!(serde_json::to_value(ScheduleMachine::Unknown).is_err());
        assert!(serde_json::to_value(NoteScope::Unknown).is_err());
        assert!(serde_json::to_value(TaskScope::Unknown).is_err());
        let draft: ScheduleDraft = serde_json::from_value(json!({
            "project_id": "p1",
            "provider": {"kind": "codex"},
            "machine": {"kind": "pool"},
            "timing": {"kind": "lunar", "phase": "full"}
        }))
        .unwrap();
        assert!(serde_json::to_value(&draft).is_err());
        // Known values still round-trip exactly.
        assert_eq!(
            serde_json::to_value(ScheduleTiming::Daily {
                time: "09:00".to_string()
            })
            .unwrap(),
            json!({"kind": "daily", "time": "09:00"})
        );
        assert_eq!(
            serde_json::to_value(NoteScope::Thread).unwrap(),
            json!("thread")
        );
        // Daemon-set task statuses omit from create params
        // like unknown ones; user-settable ones still go out.
        let create = TaskItemsCreateParams {
            scope: TaskScope::Global,
            project_id: None,
            title: "Ship".to_string(),
            body: None,
            status: Some(TaskStatus::Running),
            priority: None,
            note_ids: None,
            source: None,
        };
        let wire = serde_json::to_value(&create).unwrap();
        assert!(wire.get("status").is_none(), "{wire}");
        let create = TaskItemsCreateParams {
            status: Some(TaskStatus::NeedsReview),
            ..create
        };
        assert!(
            serde_json::to_value(&create)
                .unwrap()
                .get("status")
                .is_none()
        );
    }
}
