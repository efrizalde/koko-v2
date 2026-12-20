//! Raw-JSON nested payloads and the roots/browse/scan/
//! members/map detail folds: coordinator/subagent/
//! delegation overlay identities and detail-payload rows
//! stored raw twinned canonical rows, matched nothing, or
//! read blank ids as set. Padded spellings fold canonical,
//! blank/repeated identities drop; real values still apply.

use super::*;

#[test]
fn child_overlay_values_fold_canonical_on_upsert() {
    let mut koko = Koko::default();
    let thread: ThreadSummary = serde_json::from_value(json!({
        "id": " t1 ", "title": "Helper", "status": "idle",
        "subagent": {
            "status": " running ", "kind": " explore ",
            "parent": " t0 ",
            "started_at": " 2026-12-09T00:00:00Z ",
            "completed_at": "  ",
            "capabilities": {"stop": true}
        },
        "delegation": {
            "status": " completed ", "parent_thread_id": " ",
            "completed_at": " 2026-12-09T01:00:00Z "
        }
    }))
    .unwrap();
    koko.upsert_thread(thread, ThreadSource::Event);
    let stored = &koko.threads[0];
    let subagent = stored.subagent.as_ref().unwrap();
    assert_eq!(subagent["status"], "running");
    assert_eq!(subagent["kind"], "explore");
    assert_eq!(subagent["parent"], "t0");
    assert_eq!(subagent["started_at"], "2026-12-09T00:00:00Z");
    // A blank field names nothing and drops; presence of
    // the overlay itself is the child marker and stays.
    assert!(subagent.get("completed_at").is_none());
    assert_eq!(subagent["capabilities"]["stop"], true);
    let delegation = stored.delegation.as_ref().unwrap();
    assert_eq!(delegation["status"], "completed");
    assert!(delegation.get("parent_thread_id").is_none());
    assert_eq!(delegation["completed_at"], "2026-12-09T01:00:00Z");
    assert!(stored.is_child());
}

fn padded_project() -> koko_protocol::projects::ProjectDetail {
    serde_json::from_value(json!({
        "id": " p1 ", "name": "Group", "path": " /home/u/group/ ",
        "kind": "group",
        "members": [
            {"path": " ./api/ ", "name": " api "},
            {"path": "api", "name": "Twin"},
            {"path": "  ", "name": "Blank"},
            {"path": "web", "name": "web"}
        ],
        "roots": [
            {"id": " r1 ", "alias": " lib ", "path": " /home/u/lib/ ",
             "git_top_level": " /home/u/lib/ ", "access": "read_only"},
            {"id": "r2", "alias": "twin", "path": "/home/u/lib",
             "access": "read_write"},
            {"id": "r3", "alias": "blank", "path": "  ",
             "access": "read_only"}
        ],
        "worktree_copy": [" .env ", ".env", "  ", "config"],
        "repo": {
            "root_commit": " abc123 ",
            "root_commits": [" abc123 ", "abc123", " ", "def456"],
            "remote": " github.com/u/group "
        },
        "repos": [{
            "root_commit": " ", "root_commits": [],
            "remote": " github.com/u/api "
        }],
        "coordinator": {
            "lead_autonomy": " propose-large ",
            "lead_workspace": "  ",
            "role_defaults": {
                " review ": {
                    "provider": {"kind": " codex ", "instance": " work "},
                    "model": " gpt-x ", "effort": " "
                },
                "review": {"model": "twin"},
                "  ": {"model": "blank"}
            },
            "unknown_future_field": " keep me "
        }
    }))
    .unwrap()
}

fn assert_project_canonical(project: &koko_protocol::projects::ProjectDetail) {
    assert_eq!(project.path, "/home/u/group");
    let members: Vec<&str> = project
        .members
        .iter()
        .map(|member| member.path.as_str())
        .collect();
    assert_eq!(members, ["api", "web"]);
    assert_eq!(project.members[0].name, "api");
    assert_eq!(project.roots.len(), 1);
    assert_eq!(project.roots[0].id, "r1");
    assert_eq!(project.roots[0].alias, "lib");
    assert_eq!(project.roots[0].path, "/home/u/lib");
    assert_eq!(
        project.roots[0].git_top_level.as_deref(),
        Some("/home/u/lib")
    );
    assert_eq!(project.worktree_copy, [".env", "config"]);
    let repo = project.repo.as_ref().unwrap();
    assert_eq!(repo.root_commit.as_deref(), Some("abc123"));
    assert_eq!(repo.root_commits, ["abc123", "def456"]);
    assert_eq!(repo.remote.as_deref(), Some("github.com/u/group"));
    assert_eq!(project.repos[0].root_commit, None);
    assert_eq!(project.repos[0].remote.as_deref(), Some("github.com/u/api"));
    let coordinator = project.coordinator.as_ref().unwrap();
    assert_eq!(coordinator["lead_autonomy"], "propose-large");
    assert!(coordinator.get("lead_workspace").is_none());
    let roles = coordinator["role_defaults"].as_object().unwrap();
    assert_eq!(roles.len(), 1);
    assert_eq!(roles["review"]["provider"]["kind"], "codex");
    assert_eq!(roles["review"]["provider"]["instance"], "work");
    assert_eq!(roles["review"]["model"], "gpt-x");
    assert!(roles["review"].get("effort").is_none());
    // Unknown coordinator fields are the daemon's to keep.
    assert_eq!(coordinator["unknown_future_field"], " keep me ");
}

#[test]
fn project_detail_nested_payloads_fold_canonical() {
    let mut koko = Koko::default();
    koko.fold(
        &mut Store::default(),
        vec![LinkEvent::ProjectDetails(vec![padded_project()])],
    );
    assert_eq!(koko.m8.projects.len(), 1);
    assert_eq!(koko.m8.projects[0].id, "p1");
    assert_project_canonical(&koko.m8.projects[0]);
}

#[test]
fn project_added_folds_nested_payloads_canonical() {
    let mut koko = Koko::default();
    koko.fold_project_added(padded_project());
    assert_eq!(koko.m8.projects.len(), 1);
    assert_eq!(koko.m8.projects[0].id, "p1");
    assert_project_canonical(&koko.m8.projects[0]);
}

#[test]
fn browse_detail_folds_canonical() {
    let mut koko = Koko {
        m8_editor: M8Editor {
            kind: "roots".to_string(),
            ..M8Editor::default()
        },
        ..Koko::default()
    };
    let browse: koko_protocol::projects::ProjectsBrowseResult = serde_json::from_value(json!({
        "path": " /home/u/ ", "parent": " /home/ ",
        "directories": [
            {"name": " api ", "path": " /home/u/api/ "},
            {"name": "twin", "path": "/home/u/api"},
            {"name": "blank", "path": "  "},
            {"name": "web", "path": "/home/u/web"}
        ],
        "has_more": true
    }))
    .unwrap();
    assert!(koko.fold_m8_detail(&LinkEvent::ProjectsBrowse(Box::new(browse))));
    let stored = koko.m8_browse.as_ref().unwrap();
    assert_eq!(stored.path, "/home/u");
    assert_eq!(stored.parent.as_deref(), Some("/home"));
    let rows = koko.browse_rows();
    let paths: Vec<&str> = rows.iter().map(|row| row.path.as_str()).collect();
    assert_eq!(paths, ["/home/u/api", "/home/u/web"]);
    assert_eq!(rows[0].name, "api");
}

#[test]
fn scan_detail_folds_canonical_and_blank_ids_name_nothing() {
    let mut koko = Koko {
        m8_editor: M8Editor {
            kind: "roots".to_string(),
            id: "p1".to_string(),
            ..M8Editor::default()
        },
        ..Koko::default()
    };
    // The group project this scan can replace members for;
    // its member paths preselect against candidate paths.
    let mut project = padded_project();
    project.id = "p1".to_string();
    project.path = "/home/u/group".to_string();
    project.members = vec![
        serde_json::from_value(json!({"path": "api", "name": "api"})).unwrap(),
        serde_json::from_value(json!({"path": "web", "name": "web"})).unwrap(),
    ];
    koko.m8.projects = vec![project];
    let scan: koko_protocol::projects::ProjectsScanReposResult = serde_json::from_value(json!({
        "path": " /home/u/group/ ", "name": " group ",
        "is_git": false, "existing_project_id": "  ",
        "candidates": [
            {"path": " ./api/ ", "name": " api ", "branch": " main ",
             "submodule_of": "  ", "project_id": " "},
            {"path": "api", "name": "Twin"},
            {"path": "  ", "name": "Blank"},
            {"path": "web", "name": "web", "submodule_of": " api "}
        ],
        "rejected": [
            {"path": " ./vendor/ ", "reason": " no git "},
            {"path": "vendor", "reason": "twin"},
            {"path": " ", "reason": "blank"}
        ]
    }))
    .unwrap();
    assert!(koko.fold_m8_detail(&LinkEvent::ScanRepos(Box::new(scan))));
    let stored = koko.m8_scan.as_ref().unwrap();
    assert_eq!(stored.path, "/home/u/group");
    assert_eq!(stored.name, "group");
    // A blank existing id names no project.
    assert_eq!(stored.existing_project_id, None);
    assert!(!koko.scan_summary().contains("already a project"));
    let rows = koko.scan_rows();
    assert_eq!(rows.len(), 3);
    // Blank submodule/project ids read as set before: the
    // row was unpickable and badged "submodule of ".
    assert_eq!(rows[0].path, "api");
    assert!(rows[0].pickable);
    assert!(rows[0].badge.is_empty());
    assert!(rows[0].detail.contains("main"));
    assert_eq!(rows[1].badge, "submodule of api");
    assert!(!rows[1].pickable);
    assert_eq!(rows[2].path, "vendor");
    assert_eq!(rows[2].detail, "no git");
    // Preselection matched the canonical candidate paths.
    assert_eq!(koko.m8_scan_selected, ["api", "web"]);
    assert!(rows[0].selected);
    // Toggling by the canonical path works both ways.
    koko.toggle_scan_member("api");
    assert_eq!(koko.m8_scan_selected, ["web"]);
    koko.toggle_scan_member("api");
    assert_eq!(koko.m8_scan_selected, ["web", "api"]);
}

#[test]
fn members_detail_folds_canonical() {
    let mut koko = Koko {
        m8_detail_kind: "members".to_string(),
        m8_detail_project: "p1".to_string(),
        m8_members_project: "p1".to_string(),
        ..Koko::default()
    };
    let status: koko_protocol::projects::ProjectsMembersStatusResult =
        serde_json::from_value(json!({
            "members": [
                {"path": " ./api/ ", "name": " api ", "status": "ok",
                 "branch": " main ", "remote_url": " git@x:api ",
                 "instructions": " api/AGENTS.md "},
                {"path": "api", "name": "Twin", "status": "missing"},
                {"path": " ", "name": "Blank", "status": "ok"},
                {"path": "web", "name": "web", "status": "ok",
                 "branch": " ", "remote_url": "", "instructions": "  "}
            ],
            "copy_candidates": [
                {"name": " .env ", "is_dir": false},
                {"name": ".env", "is_dir": true},
                {"name": " ", "is_dir": false}
            ],
            "pending": [
                {"path": " ./docs/ ", "name": " docs ",
                 "remote_url": " git@x:docs ",
                 "problem": {"code": " clone_failed ",
                             "message": " could not clone "}},
                {"path": "docs", "name": "Twin"},
                {"path": "", "name": "Blank"}
            ]
        }))
        .unwrap();
    assert!(koko.fold_m8_detail(&LinkEvent::MembersStatus(Box::new(status))));
    let stored = koko.m8_members.as_ref().unwrap();
    assert_eq!(stored.members.len(), 2);
    assert_eq!(stored.copy_candidates.len(), 1);
    assert_eq!(stored.copy_candidates[0].name, ".env");
    assert_eq!(stored.pending.len(), 1);
    let rows = koko.member_rows();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].path, "api");
    assert!(rows[0].detail.contains("main"));
    assert!(rows[0].detail.contains("git@x:api"));
    // Blank branch/remote/instructions render no empty parts.
    assert_eq!(rows[1].path, "web");
    assert!(rows[1].detail.is_empty());
    assert_eq!(rows[2].path, "docs");
    assert!(rows[2].pending);
    assert!(rows[2].detail.contains("could not clone"));
    assert!(koko.detail_summary().contains("1 worktree-copy"));
    assert!(koko.detail_can_retry());
}

#[test]
fn map_detail_folds_canonical_and_mounts() {
    let mut koko = Koko {
        m8_detail_kind: "map".to_string(),
        m8_detail_project: "p1".to_string(),
        ..Koko::default()
    };
    let result: koko_protocol::projects::ProjectsMapResult = serde_json::from_value(json!({
        "project_id": " p1 ",
        "map": {
            "built_at": " 2026-12-09T00:00:00Z ",
            "repos": [
                {"path": " ./api/ ", "name": " api ",
                 "branch": " main ", "default_branch": " main ",
                 "head": " abc1234def ", "files": 10},
                {"path": "api", "name": "Twin", "head": "x", "files": 1},
                {"path": " ", "name": "Blank", "head": "y", "files": 1}
            ],
            "layout": [
                {"repo": " ./api ", "path": " ./src/ ", "files": 5,
                 "name": " api-crate ", "manifest": " cargo "},
                {"repo": "api", "path": "src", "files": 5},
                {"repo": " ", "path": "src", "files": 1}
            ],
            "commands": [
                {"repo": " api ", "source": " Makefile ",
                 "name": " test ", "run": " cargo test "},
                {"repo": "api", "source": "Makefile",
                 "name": "test", "run": "twin"},
                {"repo": "api", "source": " ", "name": "x", "run": "y"}
            ],
            "busy": [
                {"repo": " api ", "path": " ./src ", "commits": 3},
                {"repo": "api", "path": "src", "commits": 3},
                {"repo": "api", "path": " ", "commits": 1}
            ],
            "removed": [
                {"repo": " api ", "kind": " renamed ",
                 "path": " ./new.rs ", "from": " ./old.rs ",
                 "commit": " abc1234 ", "date": " 2026-12-01 ",
                 "subject": " rename it "},
                {"repo": "api", "kind": "renamed", "path": "new.rs",
                 "commit": "abc1234", "date": "2026-12-01",
                 "subject": "twin"},
                {"repo": "api", "kind": "deleted", "path": "gone.rs",
                 "commit": " ", "date": "2026-12-01", "subject": "x"}
            ]
        }
    }))
    .unwrap();
    assert!(koko.fold_m8_detail(&LinkEvent::ProjectMap(Box::new(result))));
    // A padded project id never matched the open detail
    // before: no rows, summary stuck on Loading.
    let rows = koko.map_rows();
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0].title, "api");
    assert!(rows[0].detail.contains("api \u{b7} 10 files"));
    assert!(rows[0].detail.contains("abc1234"));
    assert!(!rows[0].detail.contains("lands on"));
    assert_eq!(rows[1].title, "src");
    assert!(rows[1].detail.contains("cargo"));
    assert_eq!(rows[2].title, "test");
    assert!(rows[2].detail.contains("cargo test"));
    assert_eq!(rows[3].title, "src");
    assert_eq!(rows[4].title, "new.rs");
    assert_eq!(rows[4].badge, "renamed");
    assert!(rows[4].detail.contains("from old.rs"));
    let summary = koko.detail_summary();
    assert!(summary.contains("Built 2026-12-09T00:00:00Z"), "{summary}");
    assert!(summary.contains("1 repos"), "{summary}");
}

#[test]
fn tidy_offer_stale_ids_fold_canonical() {
    let mut koko = Koko {
        m8_tidy_project: "p1".to_string(),
        ..Koko::default()
    };
    let offer: koko_protocol::projects::TidyOffer = serde_json::from_value(json!({
        "stale": [" n1 ", "n1", " ", "n2"],
        "offer": true, "snoozed_until": "  "
    }))
    .unwrap();
    assert!(koko.fold_m8_detail(&LinkEvent::NotesTidyOffer(Box::new(offer))));
    let stored = koko.m8_tidy_offer.as_ref().unwrap();
    assert_eq!(stored.stale, ["n1", "n2"]);
    assert_eq!(stored.snoozed_until, None);
    assert!(koko.tidy_summary().contains("2 stale notes"));
}
