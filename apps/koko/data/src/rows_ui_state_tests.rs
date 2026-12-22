//! Tests for row values and persisted UI state that had no
//! coverage: sidebar UI-state save/load (`transcript_rows.rs`),
//! image-source resolution, M8 note/task/editor-picker rows and
//! the git-graph empty state (`m8_rows.rs`), and roots/browse/
//! scan row gating plus scan notes (`m8_roots.rs`).

use super::*;
use crate::shapes::ContractValue;
use crate::shell_ui::OrgScan;

fn picker_rows(value: &Value) -> Vec<shapes::PickerRow> {
    Vec::<shapes::PickerRow>::from_value(value).unwrap()
}

#[test]
fn ui_state_round_trips_through_json() {
    let mut koko = Koko {
        collapsed: ["p1".to_string()].into_iter().collect(),
        show_all: ["p2".to_string()].into_iter().collect(),
        older_open: ["p3".to_string()].into_iter().collect(),
        project_order: vec!["p2".to_string(), "p1".to_string()],
        attention_dismissals: [("t1".to_string(), 42)].into_iter().collect(),
        children_expanded: [("t2".to_string(), true)].into_iter().collect(),
        dismissed_children: ["t3".to_string()].into_iter().collect(),
        snooze_woke_seen: [("t4".to_string(), "2026-12-20T00:00:00Z".to_string())]
            .into_iter()
            .collect(),
        snooze_woke_baseline: true,
        ..Default::default()
    };
    koko.filter.threads = ThreadFilterKind::Pinned;
    koko.filter.agent = Some("codex".to_string());

    let mut loaded = Koko::default();
    loaded.load_ui_state(&koko.ui_state_json());
    assert_eq!(loaded.collapsed, koko.collapsed);
    assert_eq!(loaded.show_all, koko.show_all);
    assert_eq!(loaded.older_open, koko.older_open);
    assert_eq!(loaded.project_order, koko.project_order);
    assert_eq!(loaded.filter.threads, ThreadFilterKind::Pinned);
    assert_eq!(loaded.filter.agent.as_deref(), Some("codex"));
    assert_eq!(loaded.attention_dismissals, koko.attention_dismissals);
    assert_eq!(loaded.children_expanded, koko.children_expanded);
    assert_eq!(loaded.dismissed_children, koko.dismissed_children);
    assert_eq!(loaded.snooze_woke_seen, koko.snooze_woke_seen);
    assert!(loaded.snooze_woke_baseline);
}

#[test]
fn snooze_wake_reminders_seed_once_then_remind_once() {
    let org = |id: &str, woke: Option<&str>| koko_protocol::projects::ThreadOrg {
        id: id.to_string(),
        snooze_woke_at: woke.map(str::to_string),
        ..Default::default()
    };
    let mut koko = Koko::default();
    koko.m8
        .org
        .insert("t1".to_string(), org("t1", Some("2026-12-19T00:00:00Z")));
    // UI state not loaded yet: nothing seeded, nothing shown.
    assert!(koko.snooze_wake_reminders(OrgScan::Full).is_empty());
    assert!(!koko.snooze_woke_baseline);

    // First scan seeds historical wakes silently.
    koko.ui_loaded = true;
    assert!(koko.snooze_wake_reminders(OrgScan::Full).is_empty());
    assert!(koko.snooze_woke_baseline);
    assert_eq!(koko.snooze_woke_seen["t1"], "2026-12-19T00:00:00Z");

    // A later wake reminds once, then never again for that snooze.
    koko.m8
        .org
        .insert("t1".to_string(), org("t1", Some("2026-12-20T00:00:00Z")));
    assert_eq!(
        koko.snooze_wake_reminders(OrgScan::Partial),
        [("t1".to_string(), "Thread".to_string())]
    );
    assert!(koko.snooze_wake_reminders(OrgScan::Partial).is_empty());

    // The open thread records seen without a reminder.
    koko.selected_id = Some("t1".to_string());
    koko.m8
        .org
        .insert("t1".to_string(), org("t1", Some("2026-12-21T00:00:00Z")));
    assert!(koko.snooze_wake_reminders(OrgScan::Partial).is_empty());
    assert_eq!(koko.snooze_woke_seen["t1"], "2026-12-21T00:00:00Z");

    // A full org list prunes seen entries it no longer carries.
    koko.m8.org.clear();
    assert!(koko.snooze_wake_reminders(OrgScan::Full).is_empty());
    assert!(koko.snooze_woke_seen.is_empty());
}

#[test]
fn ui_state_load_tolerates_garbage_and_partial_files() {
    let mut koko = Koko {
        collapsed: ["keep".to_string()].into_iter().collect(),
        attention_dismissals: [("t1".to_string(), 7)].into_iter().collect(),
        ..Default::default()
    };
    // Not JSON at all: state is untouched, not reset.
    koko.load_ui_state("{nope");
    assert!(koko.collapsed.contains("keep"));
    assert_eq!(koko.attention_dismissals["t1"], 7);

    // A partial/older file: sets and filter reset to defaults,
    // non-string entries drop, an unknown filter kind reads as
    // All (forward compatibility), and the dismissal maps —
    // only replaced when present — survive.
    koko.load_ui_state(
        r#"{"collapsed": ["a", 3, null], "order": [true, "p9"],
            "filterKind": "someday", "agent": 5}"#,
    );
    assert_eq!(
        koko.collapsed,
        ["a".to_string()].into_iter().collect::<HashSet<_>>()
    );
    assert_eq!(koko.project_order, vec!["p9".to_string()]);
    assert_eq!(koko.filter.threads, ThreadFilterKind::All);
    assert_eq!(koko.filter.agent, None);
    assert_eq!(koko.attention_dismissals["t1"], 7);

    // Present-but-wrong-typed map entries drop individually.
    koko.load_ui_state(
        r#"{"attentionDismissals": {"t1": "soon", "t2": 9},
            "childrenExpanded": {"t3": "yes", "t4": false}}"#,
    );
    assert_eq!(koko.attention_dismissals.len(), 1);
    assert_eq!(koko.attention_dismissals["t2"], 9);
    assert_eq!(koko.children_expanded.len(), 1);
    assert!(!koko.children_expanded["t4"]);
}

#[test]
fn resolve_image_passes_urls_through_and_uses_cache() {
    let mut koko = Koko::default();
    for url in [
        "data:image/png;base64,AAAA",
        "http://127.0.0.1:9/x.png",
        "https://example.test/x.png",
    ] {
        assert_eq!(koko.resolve_image(url).as_deref(), Some(url));
    }
    // Uncached local sources need a fetch.
    assert_eq!(koko.resolve_image("asset:a1"), None);
    assert_eq!(koko.resolve_image("shots/x.png"), None);
    koko.image_cache
        .insert("asset:a1".to_string(), "error:404".to_string());
    assert_eq!(koko.resolve_image("asset:a1").as_deref(), Some("error:404"));
    // A cached entry never shadows a passthrough URL spelling.
    koko.image_cache
        .insert("https://example.test/x.png".to_string(), "error:500".into());
    assert_eq!(
        koko.resolve_image("https://example.test/x.png").as_deref(),
        Some("https://example.test/x.png")
    );
}

#[test]
fn toggle_set_adds_then_removes() {
    let mut set: HashSet<String> = HashSet::new();
    Koko::toggle(&mut set, "p1");
    Koko::toggle(&mut set, "p2");
    Koko::toggle(&mut set, "p1");
    assert_eq!(set, ["p2".to_string()].into_iter().collect());
}

#[test]
fn git_graph_empty_text_names_each_state() {
    let mut koko = Koko::default();
    assert_eq!(
        koko.git_graph_empty_text(),
        "Select a thread to see its commit graph."
    );
    // Loading and error own the surface, even with no selection.
    koko.git_graph_loading = true;
    assert_eq!(koko.git_graph_empty_text(), "");
    koko.git_graph_loading = false;
    koko.git_graph_error = "boom".to_string();
    assert_eq!(koko.git_graph_empty_text(), "");
    koko.git_graph_error.clear();

    koko.selected_id = Some("t1".to_string());
    assert_eq!(
        koko.git_graph_empty_text(),
        "Commit history not loaded yet."
    );
    // Another thread's folded page is not this thread's graph.
    koko.m8.git_log = Some((
        "t2".to_string(),
        serde_json::from_value(json!({"commits": []})).unwrap(),
    ));
    assert_eq!(
        koko.git_graph_empty_text(),
        "Commit history not loaded yet."
    );
    assert!(koko.git_graph_page().is_none());

    koko.m8.git_log = Some((
        "t1".to_string(),
        serde_json::from_value(json!({"commits": []})).unwrap(),
    ));
    assert_eq!(koko.git_graph_empty_text(), "No commits yet.");
    koko.git_graph_query = "  fix parser  ".to_string();
    assert_eq!(
        koko.git_graph_empty_text(),
        "No commits match \u{201c}fix parser\u{201d}."
    );
    // Rows present: no empty line.
    koko.m8.git_log = Some((
        "t1".to_string(),
        serde_json::from_value(json!({"commits": [{
            "hash": "abc123", "subject": "fix parser"
        }]}))
        .unwrap(),
    ));
    assert_eq!(koko.git_graph_empty_text(), "");
}

#[test]
fn note_rows_group_by_scope_and_sort_pinned_first() {
    let mut koko = Koko::default();
    let note = |id: &str, extra: serde_json::Value| -> koko_protocol::projects::NoteSummary {
        let mut value = json!({
            "id": id, "scope": "project", "project_id": "p1",
            "title": id, "preview": "body",
            "updated_at": "2026-12-19T00:00:00Z"
        });
        value
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        serde_json::from_value(value).unwrap()
    };
    koko.m8.notes = vec![
        note("plain", json!({})),
        note("gone", json!({"deleted_at": "2026-12-19T01:00:00Z"})),
        note("pinned", json!({"pinned": true})),
        note(
            "newer",
            json!({"updated_at": "2026-12-19T02:00:00Z", "scope": "global"}),
        ),
    ];
    // p1 is not a loaded project: its notes keep a plain
    // Project label instead of dropping or guessing a name.
    let rows = Vec::<shapes::NoteRow>::from_value(&koko.note_rows_value()).unwrap();
    let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["newer", "pinned", "plain"]);
    assert_eq!(rows[0].scope, "Global");
    assert_eq!(rows[1].scope, "Project");
    assert_eq!(rows[2].scope, "Project");
    assert!(rows[1].pinned);

    // A loaded project names its bucket; thread notes follow
    // project notes and name their thread when loaded.
    koko.m8.projects = vec![
        serde_json::from_value(json!({
            "id": "p1", "name": "Alpha", "path": "/alpha"
        }))
        .unwrap(),
    ];
    koko.m8.notes.push(note(
        "thread-note",
        json!({ "scope": "thread", "thread_id": "t1" }),
    ));
    koko.threads = vec![
        serde_json::from_value(json!({
            "id": "t1", "project_id": "p1", "title": "Fix parser",
            "status": "idle", "provider": { "kind": "claude-code" }
        }))
        .unwrap(),
    ];
    let rows = Vec::<shapes::NoteRow>::from_value(&koko.note_rows_value()).unwrap();
    let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["newer", "pinned", "plain", "thread-note"]);
    assert_eq!(rows[1].scope, "Project \u{b7} Alpha");
    assert_eq!(rows[3].scope, "Thread \u{b7} Fix parser");
}

#[test]
fn task_rows_follow_board_column_order() {
    let mut koko = Koko::default();
    let task = |id: &str, status: &str| {
        serde_json::from_value(json!({
            "id": id, "key": format!("ADE-{id}"), "scope": "global",
            "title": id, "status": status, "priority": 2
        }))
        .unwrap()
    };
    koko.m8.tasks = vec![
        task("done1", "done"),
        task("inbox1", "inbox"),
        task("running1", "running"),
        task("todo1", "todo"),
    ];
    let rows = Vec::<shapes::TaskRow>::from_value(&koko.task_rows_value()).unwrap();
    let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["inbox1", "todo1", "running1", "done1"]);
    assert_eq!(rows[0].task_key, "ADE-inbox1");
    assert_eq!(rows[0].priority, 2.0);
}

#[test]
fn editor_picker_rows_mark_selection_and_fall_back_to_labels() {
    let mut koko = Koko::default();
    koko.m8.projects = vec![
        serde_json::from_value(json!({
            "id": "p1", "name": "One", "path": "/one", "kind": "single"
        }))
        .unwrap(),
        serde_json::from_value(json!({
            "id": "p2", "name": "Two", "path": "/two", "kind": "group"
        }))
        .unwrap(),
    ];
    koko.m8_editor.project_id = "p2".to_string();
    let rows = picker_rows(&koko.editor_project_rows_value());
    assert_eq!(rows.len(), 2);
    assert!(!rows[0].selected);
    assert!(rows[1].selected);
    assert_eq!(rows[1].label, "Two");

    koko.composer.providers = vec![
        serde_json::from_value(json!({
            "kind": "codex", "display_name": "", "available": true,
            "models": [
                {"id": "m1", "display_name": ""},
                {"id": "m2", "display_name": "Model Two"}
            ]
        }))
        .unwrap(),
        serde_json::from_value(json!({
            "kind": "claude-code", "display_name": "Claude",
            "available": false, "models": []
        }))
        .unwrap(),
    ];
    koko.m8_editor.provider_kind = "codex".to_string();
    // Unavailable providers are not offered; an empty display
    // name falls back to the kind label.
    let rows = picker_rows(&koko.editor_provider_rows_value());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "codex");
    assert!(rows[0].selected);
    assert!(!rows[0].label.is_empty());

    // Model rows lead with the agent-default entry; empty model
    // selects it, a named model selects itself.
    let rows = picker_rows(&koko.editor_model_rows_value());
    let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["", "m1", "m2"]);
    assert_eq!(rows[0].label, "Agent default");
    assert!(rows[0].selected);
    assert_eq!(rows[1].label, "m1");
    assert_eq!(rows[2].label, "Model Two");
    koko.m8_editor.model = "m2".to_string();
    let rows = picker_rows(&koko.editor_model_rows_value());
    assert!(!rows[0].selected);
    assert!(rows[2].selected);

    // A provider kind the daemon no longer reports offers no
    // model rows rather than another provider's models.
    koko.m8_editor.provider_kind = "gone".to_string();
    assert!(picker_rows(&koko.editor_model_rows_value()).is_empty());
}

fn scan_koko(scan: serde_json::Value) -> Koko {
    let mut koko = Koko::default();
    koko.m8_editor.kind = "roots".to_string();
    koko.m8_scan = Some(serde_json::from_value(scan).unwrap());
    koko
}

#[test]
fn scan_summary_and_rows_gate_on_the_roots_editor() {
    let mut koko = scan_koko(json!({
        "path": "/home/u/group", "name": "group", "is_git": true,
        "existing_project_id": "p1", "truncated": true,
        "candidates": [
            {"path": "web", "name": "web", "branch": "main",
             "detached": true, "project_id": "p9"},
            {"path": "api/vendor", "name": "vendor",
             "submodule_of": "api"},
            {"path": "api", "name": "api", "added": true}
        ],
        "rejected": [{"path": "docs", "reason": "not a repo"}]
    }));
    assert_eq!(
        koko.scan_summary(),
        "group \u{b7} /home/u/group \u{b7} git \u{b7} already a project \
         \u{b7} scan truncated"
    );
    koko.m8_scan_selected = vec!["web".to_string()];
    let rows = koko.scan_rows();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].detail, "web \u{b7} main (detached)");
    assert_eq!(rows[0].badge, "already a project");
    assert!(rows[0].pickable && rows[0].selected);
    assert_eq!(rows[1].badge, "submodule of api");
    assert!(!rows[1].pickable);
    assert_eq!(rows[2].badge, "added");
    assert_eq!(rows[3].key, "rejected-0");
    assert_eq!(rows[3].badge, "rejected");
    assert!(!rows[3].pickable && !rows[3].selected);

    // Closing the editor hides the scan entirely.
    koko.m8_editor.kind = "note".to_string();
    assert_eq!(koko.scan_summary(), "");
    assert!(koko.scan_rows().is_empty());
    assert_eq!(koko.scan_members_note(), "");
}

#[test]
fn scan_members_note_explains_each_ineligible_case() {
    // Fewer than two candidates: no group can be created.
    let koko = scan_koko(json!({
        "path": "/home/u/solo", "name": "solo", "is_git": false,
        "candidates": [{"path": "only", "name": "only"}]
    }));
    assert!(
        koko.scan_members_note()
            .starts_with("Fewer than 2 member candidates")
    );

    // Already a project the client does not know: conversion
    // is not offered, picks only fill the path.
    let koko = scan_koko(json!({
        "path": "/home/u/solo", "name": "solo", "is_git": false,
        "existing_project_id": "p7",
        "candidates": [
            {"path": "a", "name": "a"}, {"path": "b", "name": "b"}
        ]
    }));
    assert!(
        koko.scan_members_note()
            .starts_with("This folder is already a project;")
    );

    // Known single project at the scanned path (trailing slash
    // aside): named as a single, never silently converted.
    let mut koko = scan_koko(json!({
        "path": "/home/u/solo/", "name": "solo", "is_git": false,
        "candidates": [
            {"path": "a", "name": "a"}, {"path": "b", "name": "b"}
        ]
    }));
    koko.m8.projects = vec![
        serde_json::from_value(json!({
            "id": "p1", "name": "Solo", "path": "/home/u/solo",
            "kind": "single"
        }))
        .unwrap(),
    ];
    assert!(!koko.scan_can_create_group());
    assert!(
        koko.scan_members_note()
            .starts_with("This folder is already a single project;")
    );

    // Known group project, but its editor is not the open one:
    // point at its folders editor by name.
    koko.m8.projects = vec![
        serde_json::from_value(json!({
            "id": "p2", "name": "Crew", "path": "/home/u/solo",
            "kind": "group"
        }))
        .unwrap(),
    ];
    let note = koko.scan_members_note();
    assert!(note.contains("already the group project Crew"), "{note}");
}

#[test]
fn roots_and_browse_rows_gate_and_label_access() {
    let mut koko = Koko::default();
    koko.m8_editor.roots = vec![
        serde_json::from_value(json!({
            "id": "r1", "path": "/repo", "alias": "repo",
            "access": "read_write"
        }))
        .unwrap(),
        serde_json::from_value(json!({
            "path": "/docs", "access": "read_only"
        }))
        .unwrap(),
    ];
    koko.m8_editor.roots_problems = vec!["".to_string(), "overlaps repo".to_string()];
    koko.m8_browse = Some(
        serde_json::from_value(json!({
            "path": "/home/u", "parent": "/home",
            "directories": [{"name": "repo", "path": "/home/u/repo"}]
        }))
        .unwrap(),
    );
    // Editor closed: no rows leak.
    assert!(
        Vec::<shapes::RootRow>::from_value(&koko.roots_rows_value())
            .unwrap()
            .is_empty()
    );
    assert!(koko.browse_rows().is_empty());

    koko.m8_editor.kind = "roots".to_string();
    let rows = Vec::<shapes::RootRow>::from_value(&koko.roots_rows_value()).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].access, "read/write");
    assert_eq!(rows[0].id, "r1");
    assert_eq!(rows[1].access, "read-only");
    assert_eq!(rows[1].id, "");
    assert_eq!(rows[1].problem, "overlaps repo");
    let browse = koko.browse_rows();
    assert_eq!(browse.len(), 1);
    assert_eq!(browse[0].name, "repo");
    assert_eq!(browse[0].path, "/home/u/repo");
}

#[test]
fn fold_project_added_upserts_and_clears_scan() {
    let mut koko = scan_koko(json!({
        "path": "/home/u/group", "name": "group", "is_git": false,
        "candidates": [
            {"path": "a", "name": "a"}, {"path": "b", "name": "b"}
        ]
    }));
    koko.m8_scan_selected = vec!["a".to_string(), "b".to_string()];
    koko.m8_error = "stale".to_string();
    let project = |name: &str| {
        serde_json::from_value(json!({
            "id": "p1", "name": name, "path": "/home/u/group",
            "kind": "group"
        }))
        .unwrap()
    };
    koko.fold_project_added(project("Group"));
    assert_eq!(koko.m8.projects.len(), 1);
    assert!(koko.m8_scan.is_none());
    assert!(koko.m8_scan_selected.is_empty());
    assert!(koko.m8_error.is_empty());
    // Re-answering the same id replaces, never duplicates.
    koko.fold_project_added(project("Renamed"));
    assert_eq!(koko.m8.projects.len(), 1);
    assert_eq!(koko.m8.projects[0].name, "Renamed");
}

fn schedule_editor(koko: &mut Koko) {
    koko.m8_editor.kind = "schedule".to_string();
    koko.m8_editor.title = "  Nightly  ".to_string();
    koko.m8_editor.body = "run it".to_string();
    koko.m8_editor.project_id = " p1 ".to_string();
    koko.m8_editor.timing_kind = "daily".to_string();
    koko.m8_editor.time = "09:30".to_string();
}

#[test]
fn schedule_draft_none_for_other_editor_kinds() {
    let mut koko = Koko::default();
    assert!(koko.schedule_editor_draft().is_none());
    koko.m8_editor.kind = "note".to_string();
    assert!(koko.schedule_editor_draft().is_none());
}

#[test]
fn schedule_draft_trims_and_defaults_provider_instance() {
    let mut koko = Koko::default();
    schedule_editor(&mut koko);
    koko.m8_editor.provider_kind = "claude-code".to_string();
    let draft = koko.schedule_editor_draft().unwrap();
    assert_eq!(draft.name, "Nightly");
    assert_eq!(draft.project_id, "p1");
    assert_eq!(draft.provider.kind, "claude-code");
    assert_eq!(draft.provider.instance, "default");
    assert_eq!(draft.model, None);
    assert!(matches!(
        draft.timing,
        koko_protocol::projects::ScheduleTiming::Daily { ref time } if time == "09:30"
    ));
    // Naming a model carries it; clearing it drops it again.
    koko.m8_editor.model = "opus".to_string();
    assert_eq!(
        koko.schedule_editor_draft().unwrap().model.as_deref(),
        Some("opus")
    );
}

#[test]
fn schedule_draft_timing_kinds_parse_editor_value() {
    use koko_protocol::projects::ScheduleTiming as T;
    let mut koko = Koko::default();
    schedule_editor(&mut koko);

    koko.m8_editor.timing_kind = "weekly".to_string();
    koko.m8_editor.days = "5, 1,5,3".to_string();
    koko.m8_editor.time = "08:00".to_string();
    let draft = koko.schedule_editor_draft().unwrap();
    // Weekdays come out sorted and deduped, whatever order the
    // toggle string accumulated them in.
    assert!(matches!(
        draft.timing,
        T::Weekly { ref days, ref time } if days == &[1, 3, 5] && time == "08:00"
    ));

    koko.m8_editor.timing_kind = "cron".to_string();
    koko.m8_editor.time = " 0 9 * * 1 ".to_string();
    assert!(matches!(
        koko.schedule_editor_draft().unwrap().timing,
        T::Cron { ref expr } if expr == "0 9 * * 1"
    ));

    koko.m8_editor.timing_kind = "once".to_string();
    koko.m8_editor.time = "2026-12-25T09:00:00Z".to_string();
    assert!(matches!(
        koko.schedule_editor_draft().unwrap().timing,
        T::Once { ref at } if at == "2026-12-25T09:00:00Z"
    ));

    koko.m8_editor.timing_kind = "after_finish".to_string();
    koko.m8_editor.time = "45".to_string();
    assert!(matches!(
        koko.schedule_editor_draft().unwrap().timing,
        T::AfterFinish { minutes: 45 }
    ));
    // Garbage numbers become 0, which the draft-problems check
    // then refuses instead of sending a guessed cadence.
    koko.m8_editor.time = "soon".to_string();
    assert!(matches!(
        koko.schedule_editor_draft().unwrap().timing,
        T::AfterFinish { minutes: 0 }
    ));
}

#[test]
fn schedule_draft_every_hours_keeps_existing_anchor() {
    use koko_protocol::projects::ScheduleTiming as T;
    let mut koko = Koko::default();
    schedule_editor(&mut koko);
    koko.m8_editor.timing_kind = "every_hours".to_string();
    koko.m8_editor.time = "6".to_string();
    // New schedule: epoch anchor.
    assert!(matches!(
        koko.schedule_editor_draft().unwrap().timing,
        T::EveryHours { hours: 6, ref from } if from == "1970-01-01T00:00:00Z"
    ));
    // Editing one: its own anchor survives the hours change.
    let mut base = koko.schedule_editor_draft().unwrap();
    base.timing = T::EveryHours {
        hours: 2,
        from: "2026-01-01T00:00:00Z".to_string(),
    };
    koko.m8_editor.schedule_base = Some(base);
    assert!(matches!(
        koko.schedule_editor_draft().unwrap().timing,
        T::EveryHours { hours: 6, ref from } if from == "2026-01-01T00:00:00Z"
    ));
}

#[test]
fn schedule_draft_preserves_unknown_timing_from_base() {
    use koko_protocol::projects::ScheduleTiming as T;
    let mut koko = Koko::default();
    schedule_editor(&mut koko);
    let mut base = koko.schedule_editor_draft().unwrap();
    base.timing = T::Unknown;
    koko.m8_editor.schedule_base = Some(base);
    // The editor cannot represent a newer daemon's timing; it
    // must round-trip as Unknown (save then refuses with the
    // newer-app copy) instead of silently becoming daily 09:00.
    koko.m8_editor.timing_kind = "unknown".to_string();
    assert!(matches!(
        koko.schedule_editor_draft().unwrap().timing,
        T::Unknown
    ));
}
