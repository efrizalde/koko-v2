//! Dock wire types (M7): files/editor, changes/Git, terminal,
//! preview, and pull requests.
//!
//! Re-declared from koko main v0.3.2 (`b482d8f`) `methods.rs`/
//! `utilities.rs` shapes; ids and timestamps stay strings (v2 style),
//! unknown fields are tolerated, absent optionals default. Diff line
//! comments (#616) are client-queued to the composer, not a wire
//! method; spreadsheet copy / word-level diff (#1015/#1028) and
//! preview zoom/find/appearance (#509) are client-side controls.

fn default_true() -> bool {
    true
}
fn default_cols() -> u16 {
    120
}
fn default_rows() -> u16 {
    32
}
fn default_pr_state() -> String {
    "open".into()
}
fn default_pr_limit() -> u32 {
    30
}
fn default_read_max() -> u64 {
    512 * 1024
}

mod files;
mod git;
mod pr;
mod preview;
mod terminal;

pub use files::*;
pub use git::*;
pub use pr::*;
pub use preview::*;
pub use terminal::*;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn git_status_round_trips_per_file_state() {
        let v = json!({"is_git":true,"branch":"feat/x","dirty_files":2,"staged_files":1,
            "unstaged_files":1,"ahead":1,"behind":0,
            "files":[{"path":"a.rs","staged":true},{"path":"b.rs","untracked":true}],
            "future_field":1});
        let s: GitStatus = serde_json::from_value(v).unwrap();
        assert_eq!(s.files.len(), 2);
        assert!(s.files[0].can_unstage() && !s.files[0].can_stage());
        assert!(s.files[1].can_stage());
        let back = serde_json::to_value(&s).unwrap();
        assert_eq!(back["files"][0]["path"], "a.rs");
        assert!(back["files"][0].get("unstaged").is_none());
    }

    #[test]
    fn params_omit_absent_optionals_and_apply_defaults() {
        let p = GitPathsParams {
            thread_id: "t1".into(),
            root_id: None,
            paths: vec!["a.rs".into()],
        };
        assert_eq!(
            serde_json::to_value(&p).unwrap(),
            json!({"thread_id":"t1","paths":["a.rs"]})
        );
        let c: TerminalsCreateParams = serde_json::from_value(json!({})).unwrap();
        assert_eq!((c.cols, c.rows), (120, 32));
        let l: PrListParams = serde_json::from_value(json!({"project_id":"p1"})).unwrap();
        assert_eq!((l.state.as_str(), l.limit), ("open", 30));
        let r: FilesReadParams =
            serde_json::from_value(json!({"project_id":"p","path":"a"})).unwrap();
        assert_eq!(r.max_bytes, 512 * 1024);
    }

    #[test]
    fn pr_action_and_preview_target_wire_names() {
        let a = PrActionParams {
            project_id: "p".into(),
            number: 7,
            action: PrActionKind::Enqueue,
            head_sha: "abc".into(),
            ..Default::default()
        };
        let v = serde_json::to_value(&a).unwrap();
        assert_eq!(v["action"], "enqueue");
        assert!(v.get("merge_method").is_none());
        let t: PreviewTargetInfo = serde_json::from_value(
            json!({"kind":"server","url":"http://localhost:5173","port":5173}),
        )
        .unwrap();
        assert!(matches!(t, PreviewTargetInfo::Server { port: 5173, .. }));
    }

    #[test]
    fn history_and_activity_decode_masked() {
        let h: TerminalsHistoryListResult = serde_json::from_value(json!({"entries":[
            {"id":1,"terminal_id":"t","cwd":"/x","command":"export K=1","display_command":"export K=***",
             "secret_like":true,"exit_code":0,"started_at":"2026-12-19T00:00:00Z"}],"total":1,"cap":500})).unwrap();
        assert!(h.entries[0].secret_like);
        let n: TerminalActivityNotification =
            serde_json::from_value(json!({"terminal_id":"t","title":"zsh",
            "kind":"command_finished","exit_code":1,"duration_ms":42}))
            .unwrap();
        assert_eq!(n.kind, TerminalActivityKind::CommandFinished);
    }

    #[test]
    fn git_writes_pause_on_operation_or_conflicts() {
        let clean = GitStatus {
            is_git: true,
            ..GitStatus::default()
        };
        assert!(!clean.writes_paused());
        let merging = GitStatus {
            operation: Some("merge".into()),
            ..GitStatus::default()
        };
        assert!(merging.writes_paused());
        let conflicted = GitStatus {
            conflicted_files: 1,
            ..GitStatus::default()
        };
        assert!(conflicted.writes_paused());
    }

    #[test]
    fn git_file_stage_unstage_gates() {
        let file = |staged, unstaged, untracked, conflicted| GitFileStatus {
            path: "a.rs".into(),
            staged,
            unstaged,
            untracked,
            conflicted,
            ..GitFileStatus::default()
        };
        // Both sides changed: stage and unstage both offered.
        let both = file(true, true, false, false);
        assert!(both.can_stage() && both.can_unstage());
        // Untracked only stages; staged only unstages; clean neither.
        assert!(file(false, false, true, false).can_stage());
        assert!(!file(false, false, true, false).can_unstage());
        assert!(!file(true, false, false, false).can_stage());
        assert!(file(true, false, false, false).can_unstage());
        let clean = file(false, false, false, false);
        assert!(!clean.can_stage() && !clean.can_unstage());
        // A conflict blocks both directions until resolved.
        let conflict = file(true, true, false, true);
        assert!(!conflict.can_stage() && !conflict.can_unstage());
    }

    #[test]
    fn future_file_and_activity_kinds_decode_as_unknown() {
        let entry: FileEntry =
            serde_json::from_value(json!({"path": "a", "kind": "socket"})).unwrap();
        assert_eq!(entry.kind, FileEntryKind::Other);
        let n: TerminalActivityNotification =
            serde_json::from_value(json!({"terminal_id": "t", "kind": "bell_rang"})).unwrap();
        assert_eq!(n.kind, TerminalActivityKind::Other);
    }

    #[test]
    fn params_default_matches_serde_defaults() {
        // `..Default::default()` construction must send the
        // same params as decoding an empty object: a derived
        // Default would send max_bytes 0, a 0x0 terminal, an
        // empty PR state, and commit_first/replay false.
        assert_eq!(FilesReadParams::default().max_bytes, 512 * 1024);
        assert_eq!(ThreadFileReadParams::default().max_bytes, 512 * 1024);
        let create = TerminalsCreateParams::default();
        assert_eq!((create.cols, create.rows), (120, 32));
        let list = PrListParams::default();
        assert_eq!((list.state.as_str(), list.limit), ("open", 30));
        assert!(PrCreateParams::default().commit_first);
        assert!(PrCreateGroupParams::default().commit_first);
        assert!(TerminalsSubscribeParams::default().replay);
        // And the wire form of a defaulted params value still
        // omits absent optionals.
        let wire = serde_json::to_value(FilesReadParams {
            project_id: "p".into(),
            path: "a".into(),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            wire,
            json!({"project_id": "p", "path": "a", "max_bytes": 512 * 1024})
        );
    }

    #[test]
    fn preview_probe_error_and_target_edges() {
        let err: PreviewProbeError = serde_json::from_value(json!("http_status")).unwrap();
        assert_eq!(err, PreviewProbeError::HttpStatus);
        let future: PreviewProbeError = serde_json::from_value(json!("quantum")).unwrap();
        assert_eq!(future, PreviewProbeError::Other);
        // Round-trip every target kind; unknown kinds refuse
        // rather than guessing a shape.
        for value in [
            json!({"kind": "file", "path": "/x.html", "root": "/x", "in_project": true}),
            json!({"kind": "external", "url": "https://example.com"}),
        ] {
            let target: PreviewTargetInfo = serde_json::from_value(value.clone()).unwrap();
            assert_eq!(serde_json::to_value(&target).unwrap(), value);
        }
        assert!(
            serde_json::from_value::<PreviewTargetInfo>(json!({"kind": "hologram", "url": "x"}))
                .is_err()
        );
        // A port past u16 refuses instead of wrapping.
        assert!(
            serde_json::from_value::<PreviewTargetInfo>(
                json!({"kind": "server", "url": "http://localhost", "port": 70000})
            )
            .is_err()
        );
    }

    #[test]
    fn pr_action_wire_names_are_exact_and_closed() {
        // Every action spelling is the daemon's; a rename
        // slip here would send a verb the daemon refuses (or
        // worse, a different verb it accepts).
        let cases = [
            (PrActionKind::Comment, "comment"),
            (PrActionKind::Approve, "approve"),
            (PrActionKind::RequestChanges, "request_changes"),
            (PrActionKind::Checkout, "checkout"),
            (PrActionKind::Merge, "merge"),
            (PrActionKind::Close, "close"),
            (PrActionKind::EnableAutoMerge, "enable_auto_merge"),
            (PrActionKind::DisableAutoMerge, "disable_auto_merge"),
            (PrActionKind::Enqueue, "enqueue"),
            (PrActionKind::Dequeue, "dequeue"),
            (PrActionKind::UpdateBranch, "update_branch"),
            (PrActionKind::MarkReady, "mark_ready"),
            (PrActionKind::Rename, "rename"),
        ];
        for (action, wire) in cases {
            assert_eq!(serde_json::to_value(action).unwrap(), json!(wire));
            let back: PrActionKind = serde_json::from_value(json!(wire)).unwrap();
            assert_eq!(back, action);
        }
        assert_eq!(PrActionKind::default(), PrActionKind::Comment);
        // Outbound-only: a future action must refuse rather
        // than decode as some action we would then perform.
        assert!(serde_json::from_value::<PrActionKind>(json!("squash_and_merge")).is_err());
        assert!(serde_json::from_value::<PrActionKind>(json!("Merge")).is_err());
    }

    #[test]
    fn future_dock_kinds_decode_as_other_and_resave_as_other() {
        // Result-side kinds this client predates decode as
        // Other, and Other resaves as the literal "other"
        // (never a guessed real kind).
        let entry: FileEntryKind = serde_json::from_value(json!("symlink")).unwrap();
        assert_eq!(entry, FileEntryKind::Other);
        assert_eq!(serde_json::to_value(entry).unwrap(), json!("other"));
        assert_eq!(FileEntryKind::default(), FileEntryKind::File);
        let activity: TerminalActivityKind = serde_json::from_value(json!("bell_rang")).unwrap();
        assert_eq!(activity, TerminalActivityKind::Other);
        assert_eq!(serde_json::to_value(activity).unwrap(), json!("other"));
        assert_eq!(
            TerminalActivityKind::default(),
            TerminalActivityKind::Output
        );
        let probe: PreviewProbeError = serde_json::from_value(json!("quantum")).unwrap();
        assert_eq!(probe, PreviewProbeError::Other);
        assert_eq!(serde_json::to_value(probe).unwrap(), json!("other"));
        // Known spellings stay exact, case included.
        assert_eq!(
            serde_json::from_value::<FileEntryKind>(json!("directory")).unwrap(),
            FileEntryKind::Directory
        );
        assert_eq!(
            serde_json::from_value::<FileEntryKind>(json!("Directory")).unwrap(),
            FileEntryKind::Other
        );
    }
}
