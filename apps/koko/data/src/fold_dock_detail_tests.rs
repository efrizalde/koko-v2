//! Dock/detail/org folds the earlier rounds left raw: a PR
//! detail naming another PR merged the wrong one, turn-diff
//! file rows keyed patches by padded paths, dock git status/
//! checkpoints/commits and session rows stored nested junk,
//! org overlays read blank deadlines as set and seeded the
//! tag editor with repeats, and find hits jumped to padded
//! row keys. Padded spellings fold canonical, blank/mismatched
//! identities drop; real values still apply.

use super::*;
use crate::shell_ui::WorktreeInspection;

fn fold_one(koko: &mut Koko, event: LinkEvent) {
    koko.fold(&mut Store::default(), vec![event]);
}

fn surface(tag: &str, result: serde_json::Value) -> LinkEvent {
    LinkEvent::Surface {
        tag: tag.to_string(),
        result,
    }
}

#[test]
fn pr_detail_for_another_pr_stores_nothing() {
    let mut koko = Koko::default();
    // The row's merge action fires on the payload number, so
    // an answer naming PR 9 under a request for 7 must not
    // store: merging would target a PR nobody opened.
    fold_one(
        &mut koko,
        surface(
            "pr.detail:p1:7",
            json!({"number": 9, "title": "Other", "state": "open"}),
        ),
    );
    assert!(koko.pr_details.is_empty());
    fold_one(&mut koko, surface("pr.detail:p1:0", json!({"number": 0})));
    assert!(koko.pr_details.is_empty());
    // A missing number is the requested one by omission, and
    // word/url fields fold canonical.
    fold_one(
        &mut koko,
        surface(
            "pr.detail:p1:7",
            json!({
                "title": " Fix ", "state": " open ", "head": " feat ",
                "base": " main ", "head_sha": " abc ",
                "merge_state_status": " clean ",
                "review_decision": " approved ",
                "checks": " success ",
                "url": " https://example.test/pr/7 "
            }),
        ),
    );
    let detail = &koko.pr_details[&("p1".to_string(), 7)];
    assert_eq!(detail.number, 7);
    assert_eq!(detail.title, "Fix");
    assert_eq!(detail.state, "open");
    assert_eq!(detail.head, "feat");
    assert_eq!(detail.base, "main");
    assert_eq!(detail.head_sha, "abc");
    assert_eq!(detail.merge_state_status, "clean");
    assert_eq!(detail.review_decision, "approved");
    assert_eq!(detail.checks, "success");
    assert_eq!(detail.url, "https://example.test/pr/7");
}

#[test]
fn turn_diff_files_fold_canonical_and_key_patches() {
    let mut koko = Koko {
        transcript: Some(TranscriptState {
            thread_id: "t1".to_string(),
            ..Default::default()
        }),
        ..Koko::default()
    };
    let diff: koko_protocol::transcript::ThreadsDiffResult = serde_json::from_value(json!({
        "from": " main ", "to": " feat ",
        "files": [
            {"path": " logo.png ", "status": " added ", "binary": true,
             "old_path": "  ", "repo": " api "},
            {"path": "logo.png", "binary": true},
            {"path": "  ", "binary": true},
            {"path": "src/lib.rs", "status": "modified",
             "old_path": " src/old.rs "}
        ],
        "patch": ""
    }))
    .unwrap();
    fold_one(
        &mut koko,
        LinkEvent::TurnDiff {
            thread_id: "t1".to_string(),
            turn_id: "turn-1".to_string(),
            diff: Box::new(diff),
        },
    );
    let state = koko.transcript.as_ref().unwrap();
    // The binary patch keys the canonical path the row picks.
    assert!(state.patches.contains_key("turn-1:logo.png"));
    assert_eq!(state.patches.len(), 1);
    let stored = state.diffs["turn-1"].diff.as_ref().unwrap();
    assert_eq!(stored.from, "main");
    assert_eq!(stored.to, "feat");
    assert_eq!(stored.files.len(), 2);
    assert_eq!(stored.files[0].path, "logo.png");
    assert_eq!(stored.files[0].status, "added");
    assert_eq!(stored.files[0].old_path, None);
    assert_eq!(stored.files[0].repo.as_deref(), Some("api"));
    assert_eq!(stored.files[1].old_path.as_deref(), Some("src/old.rs"));
}

#[test]
fn dock_git_status_checkpoints_and_commits_fold_nested() {
    let mut koko = Koko::default();
    let store = Store::default();
    koko.selected_id = Some("t1".to_string());
    koko.shell.changes.thread_id = "t1".to_string();
    koko.shell_on_surface(
        &store,
        "dock.gitstatus",
        &json!({
            "is_git": true, "branch": "  ", "upstream": " origin/main ",
            "remote_url": "  ", "issue": "  ",
            "pull_request": {"number": 0, "title": "Nobody"}
        }),
    );
    let status = koko.shell.changes.status.as_ref().unwrap();
    // Blank words name nothing: the branch fallback and the
    // not-a-repo copy must not be shadowed, and a numberless
    // PR opens nothing.
    assert_eq!(status.branch, None);
    assert_eq!(status.upstream.as_deref(), Some("origin/main"));
    assert_eq!(status.remote_url, None);
    assert_eq!(status.issue, None);
    assert!(status.pull_request.is_none());
    koko.shell_on_surface(
        &store,
        "dock.gitstatus",
        &json!({
            "is_git": true, "branch": " feat ",
            "pull_request": {"number": 12, "title": " Ship ",
                             "url": " https://example.test/pr/12 "}
        }),
    );
    let status = koko.shell.changes.status.as_ref().unwrap();
    assert_eq!(status.branch.as_deref(), Some("feat"));
    let pr = status.pull_request.as_ref().unwrap();
    assert_eq!(pr.number, 12);
    assert_eq!(pr.title, "Ship");
    assert_eq!(pr.url, "https://example.test/pr/12");

    koko.shell_on_surface(
        &store,
        "dock.checkpoints",
        &json!({"checkpoints": [
            {"thread_id": " other ", "turn_id": "turn-x"},
            {"thread_id": " t1 ", "turn_id": " turn1 ",
             "before": " ref-a ", "after": "  ",
             "provider_turn_id": " pt1 ", "provider_turn_end": " ",
             "created_at": " 2026-12-09T00:00:00Z "},
            {"thread_id": "", "turn_id": "turn2"}
        ]}),
    );
    // Another thread's checkpoint would diff its turn under
    // this thread; a blank thread id is this panel's.
    let checkpoints = &koko.shell.changes.checkpoints;
    assert_eq!(checkpoints.len(), 2);
    assert_eq!(checkpoints[0].thread_id, "t1");
    assert_eq!(checkpoints[0].turn_id, "turn1");
    assert_eq!(checkpoints[0].before, "ref-a");
    assert_eq!(checkpoints[0].after, None);
    assert_eq!(checkpoints[0].provider_turn_id.as_deref(), Some("pt1"));
    assert_eq!(checkpoints[0].provider_turn_end, None);
    assert_eq!(checkpoints[0].created_at, "2026-12-09T00:00:00Z");
    assert_eq!(checkpoints[1].thread_id, "t1");

    koko.shell_on_surface(
        &store,
        "dock.gitlog",
        &json!({"commits": [
            {"hash": " abc123 ", "author": " Ada ",
             "date": " 2026-12-09 ", "subject": " ship it "}
        ]}),
    );
    let commit = &koko.shell.changes.commits[0];
    assert_eq!(commit.hash, "abc123");
    assert_eq!(commit.author, "Ada");
    assert_eq!(commit.date, "2026-12-09");
    assert_eq!(commit.subject, "ship it");

    koko.shell_on_surface(
        &store,
        "dock.diff",
        &json!({"files": [
            {"path": " src/a.rs ", "status": " modified ",
             "old_path": " src/old.rs ", "repo": "  "}
        ]}),
    );
    let file = &koko.shell.changes.files[0];
    assert_eq!(file.path, "src/a.rs");
    assert_eq!(file.status, "modified");
    assert_eq!(file.old_path.as_deref(), Some("src/old.rs"));
    assert_eq!(file.repo, None);
}

#[test]
fn org_overlay_folds_nested_identities() {
    let mut koko = Koko::default();
    let org: koko_protocol::projects::ThreadOrg = serde_json::from_value(json!({
        "id": " t1 ",
        "older_at": "  ",
        "snoozed_until": " ",
        "snooze_woke_at": " 2026-12-09T00:00:00Z ",
        "tags": [" work ", "work", "  ", "later"],
        "archived_with": "  ",
        "comparison_group_id": " grp1 ",
        "members": [
            {"path": " ./api/ ", "name": " api ", "included": true,
             "source_path": " /home/u/api/ ", "base_branch": " main "},
            {"path": "api", "name": "Twin"},
            {"path": "  ", "name": "Blank"}
        ],
        "roots": [
            {"root_id": " r1 ", "alias": " lib ",
             "source_path": " /home/u/lib/ ",
             "effective_path": " /home/u/lib-wt/ ",
             "base_branch": "  "},
            {"root_id": "r1", "alias": "twin",
             "source_path": "/elsewhere", "effective_path": "/elsewhere"}
        ],
        "forked_from": {
            "thread_id": " t0 ", "turn_id": " turn0 ",
            "title": " Source ", "conversation": " native ",
            "environment": " worktree ", "side_chat": true
        }
    }))
    .unwrap();
    koko.m8.fold_thread_org(canonical_org(org));
    let stored = &koko.m8.org["t1"];
    // Blank stamps name no deadline/settling.
    assert_eq!(stored.older_at, None);
    assert_eq!(stored.snoozed_until, None);
    assert_eq!(
        stored.snooze_woke_at.as_deref(),
        Some("2026-12-09T00:00:00Z")
    );
    assert_eq!(stored.tags, ["work", "later"]);
    assert_eq!(stored.archived_with, None);
    assert_eq!(stored.comparison_group_id.as_deref(), Some("grp1"));
    assert_eq!(stored.members.len(), 1);
    assert_eq!(stored.members[0].path, "api");
    assert_eq!(stored.members[0].name, "api");
    assert_eq!(stored.members[0].source_path, "/home/u/api");
    assert_eq!(stored.members[0].base_branch.as_deref(), Some("main"));
    assert_eq!(stored.roots.len(), 1);
    assert_eq!(stored.roots[0].root_id, "r1");
    assert_eq!(stored.roots[0].alias, "lib");
    assert_eq!(stored.roots[0].source_path, "/home/u/lib");
    assert_eq!(stored.roots[0].effective_path, "/home/u/lib-wt");
    assert_eq!(stored.roots[0].base_branch, None);
    let fork = stored.forked_from.as_ref().unwrap();
    assert_eq!(fork.thread_id, "t0");
    assert_eq!(fork.turn_id, "turn0");
    assert_eq!(fork.title, "Source");
    assert_eq!(fork.conversation, "native");
    assert_eq!(fork.environment, "worktree");
    assert_eq!(fork.side_chat, Some(true));
}

#[test]
fn session_rows_and_worktree_inspection_fold_nested() {
    let mut koko = Koko::default();
    let store = Store::default();
    koko.shell.sessions.outstanding = 1;
    koko.shell_on_surface(
        &store,
        "sessions.list:codex",
        &json!({"sessions": [
            {"provider": "codex", "id": "s1", "cwd": "/repo",
             "updated_at": " 2026-12-09T00:00:00Z ",
             "model": " gpt-x ", "thread_id": "  "},
            {"provider": "codex", "id": "s2", "cwd": "/repo",
             "model": "  ", "thread_id": " t9 "}
        ]}),
    );
    let sessions = &koko.shell.sessions.partial["codex"];
    assert_eq!(sessions.len(), 2);
    assert_eq!(sessions[0].updated_at, "2026-12-09T00:00:00Z");
    assert_eq!(sessions[0].model.as_deref(), Some("gpt-x"));
    // A blank imported-thread id is not an import.
    assert_eq!(sessions[0].thread_id, None);
    assert_eq!(sessions[1].model, None);
    assert_eq!(sessions[1].thread_id.as_deref(), Some("t9"));

    let inspection = WorktreeInspection::from_json(&json!({
        "path": " /home/u/wt ", "branch": " feat ", "exists": true,
        "blockers": [" dirty ", "dirty", "  ", "unmerged"]
    }));
    assert_eq!(inspection.path, "/home/u/wt");
    assert_eq!(inspection.branch, "feat");
    assert_eq!(inspection.blockers, ["dirty", "unmerged"]);
}

#[test]
fn find_hits_trim_item_ids_and_pr_create_zero_opens_nothing() {
    let result: koko_protocol::projects::ThreadsFindResult = serde_json::from_value(json!({
        "hits": [
            {"seq": 1, "part": "tool_input", "item_id": " call-1 ",
             "offset": 2, "length": 3, "snippet": "hit"},
            {"seq": 2, "part": "message", "item_id": "  ",
             "offset": 0, "length": 3, "snippet": "hit"}
        ],
        "truncated": true, "through_seq": 9
    }))
    .unwrap();
    let mapped = find_result_surfaces(&result);
    // The jump key is `tool:<item_id>` verbatim; the blank
    // hit stays so the raw count still drives paging.
    assert_eq!(mapped.hits.len(), 2);
    assert_eq!(mapped.hits[0].item_id, "call-1");
    assert_eq!(mapped.hits[1].item_id, "");

    let mut koko = Koko::default();
    let store = Store::default();
    koko.shell_on_surface(&store, "github.pr.create", &json!({"number": 0}));
    assert!(koko.shell.dock.tabs.is_empty());
    koko.shell_on_surface(&store, "github.pr.create", &json!({"number": 5}));
    assert_eq!(koko.shell.dock.tabs.len(), 1);
}
