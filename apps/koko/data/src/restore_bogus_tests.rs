//! Persisted-state restore tests: the load paths must apply
//! the same canonical-identity guards as the action arms. A
//! blank/padded/duplicate identity in the file matches no
//! row, yet restoring it re-persists it forever — and a
//! padded attachment asset id would ride to the daemon as a
//! ready upload nobody made.

use super::*;

#[test]
fn load_ui_state_drops_junk_identities() {
    let mut koko = Koko::default();
    koko.load_ui_state(
        r#"{"collapsed":["p1",""," p2 ","p2"],
            "showAll":["  ","p3"],
            "olderOpen":["p4 "],
            "dismissedChildren":["","t1"],
            "order":["p2","","p1","p2"," p3"],
            "filterKind":"pinned",
            "agent":" claude ",
            "attentionDismissals":{"t1":5," t2":6,"":7},
            "childrenExpanded":{"t1":true," t2":true},
            "snoozeWokeSeen":{"t1":"2026-12-20"," t2":"2026-12-20"}}"#,
    );
    assert_eq!(koko.collapsed.len(), 2);
    assert!(koko.collapsed.contains("p1") && koko.collapsed.contains("p2"));
    assert_eq!(koko.show_all.len(), 1);
    assert!(koko.older_open.is_empty());
    assert_eq!(koko.dismissed_children.len(), 1);
    // First mention wins; duplicates and junk do not ride along.
    assert_eq!(koko.project_order, ["p2", "p1"]);
    assert_eq!(koko.filter.agent, None, "padded agent matches no row");
    assert_eq!(koko.attention_dismissals.len(), 1);
    assert_eq!(koko.attention_dismissals["t1"], 5);
    assert_eq!(koko.children_expanded.len(), 1);
    assert_eq!(koko.snooze_woke_seen.len(), 1);
    // The junk is gone from what re-persists, too.
    let saved = koko.ui_state_json();
    assert!(!saved.contains(" p2"), "{saved}");
    assert!(!saved.contains(" claude"), "{saved}");
}

#[test]
fn shell_load_state_drops_padded_identities_and_duplicate_tabs() {
    let mut koko = Koko::default();
    koko.shell_load_state(&json!({
        "machine_filter": " m1 ",
        "active_space": "s1 ",
        "dock_threads": {
            " t1": { "open": true, "panels": [], "tabs": [] },
            "t2": {
                "open": true,
                "panels": [],
                "tabs": [
                    { "kind": "file", "title": "a.rs", "ref_id": "src/a.rs" },
                    { "kind": "file", "title": "a.rs again", "ref_id": "src/a.rs" },
                    { "kind": "chat", "title": "chat", "ref_id": "" }
                ]
            }
        }
    }));
    assert_eq!(koko.shell.machine_filter, None);
    assert_eq!(koko.shell.active_space, None);
    assert_eq!(koko.shell.dock.per_thread_order, ["t2"]);
    let tabs = &koko.shell.dock.per_thread["t2"].tabs;
    assert_eq!(tabs.len(), 2, "one tab per key, first mention wins");
    assert_eq!(tabs[0].title, "a.rs");
    // Real identities still restore.
    koko.shell_load_state(&json!({
        "machine_filter": "m1",
        "active_space": "s1"
    }));
    assert_eq!(koko.shell.machine_filter.as_deref(), Some("m1"));
    assert_eq!(koko.shell.active_space.as_deref(), Some("s1"));
}

#[test]
fn load_composer_state_drops_junk_identities() {
    let mut koko = Koko::default();
    koko.load_composer_state(
        r#"{"drafts":{
              "thread:t1":{"text":"hi","attachments":[
                {"label":"a","assetId":" asset-1 ","name":"a.png"},
                {"label":"b","assetId":"asset-2","name":"b.png"}]},
              " thread:t2":{"text":"junk"},
              "":{"text":"junk"}},
            "stash":[
              {"id":"s1","text":"one"},
              {"id":"s1","text":"duplicate"},
              {"id":" s2","text":"padded"},
              {"id":"","text":"blank"}],
            "favorites":["claude-code:m1"," claude-code:m2 "],
            "recents":[" pi:m3","pi:m3"],
            "draftTarget":{"kind":" pi ","instance":" work",
                           "model":" m1 ","effort":"high ","mode":"auto"},
            "baseBranch":" feat/x "}"#,
    );
    assert_eq!(koko.composer.drafts.len(), 1);
    let draft = &koko.composer.drafts["thread:t1"];
    assert_eq!(draft.attachments[0].asset_id, None, "padded asset id");
    assert_eq!(
        draft.attachments[0].state,
        koko_core::composer::AttachmentState::Stale,
        "a padded asset id is no ready upload"
    );
    assert_eq!(draft.attachments[1].asset_id.as_deref(), Some("asset-2"));
    assert_eq!(
        draft.attachments[1].state,
        koko_core::composer::AttachmentState::Ready
    );
    let stash = koko.composer.stash.entries();
    assert_eq!(stash.len(), 1);
    assert_eq!(stash[0].text, "one", "first mention wins");
    assert_eq!(koko.composer.favorites, ["claude-code:m1"]);
    assert_eq!(koko.composer.recents, ["pi:m3"]);
    assert_eq!(koko.composer.draft_target.provider.kind, "claude-code");
    assert_eq!(koko.composer.draft_target.provider.instance, "default");
    assert_eq!(koko.composer.draft_target.model, None);
    assert_eq!(koko.composer.draft_target.effort, None);
    assert_eq!(koko.composer.base_branch, None);
}
