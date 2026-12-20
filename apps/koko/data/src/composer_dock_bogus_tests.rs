//! Bogus-arg tests for the composer picker/edit arms and the
//! M7 dock text/path arms: a missing or non-string text arg
//! read as "" and wiped the draft/search/commit/editor text,
//! unknown permission words reset the chosen mode to the
//! parser's supervised default, empty picker ids persisted
//! "" favorites and sent catalog/target frames for a provider
//! nobody picked, a non-bool checkout arg read as off, and a
//! missing dock path read as the explicit "" bulk/root form.
//! Every bogus arm must act on nothing and send nothing; the
//! explicit clear/bulk values still work.

use super::*;

fn staged_texts(store: &Store) -> Vec<String> {
    store
        .staged_sockets()
        .iter()
        .filter_map(|(_, op)| match op {
            SocketOp::Text(frame) => Some(frame.clone()),
            _ => None,
        })
        .collect()
}

fn composer(koko: &mut Koko, store: &mut Store, source: &str, args: &[Value]) {
    koko.composer_answer(store, source, args)
        .expect("composer source answers");
}

#[test]
fn composer_edit_bogus_text_keeps_draft() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    composer(
        &mut koko,
        &mut store,
        "composerEdit",
        &[Value::str("keep me"), Value::Number(4.0)],
    );
    koko.composer.persist_dirty = false;
    for args in [
        vec![],
        vec![Value::Number(1.0)],
        vec![Value::Bool(true)],
        vec![Value::Number(1.0), Value::Number(0.0)],
    ] {
        composer(&mut koko, &mut store, "composerEdit", &args);
        assert_eq!(
            koko.draft().map(|d| d.text.as_str()),
            Some("keep me"),
            "{args:?}"
        );
        assert_eq!(koko.composer.caret, 4, "{args:?}");
        assert!(!koko.composer.persist_dirty, "{args:?}");
    }
    // An explicit empty edit still clears for real.
    composer(
        &mut koko,
        &mut store,
        "composerEdit",
        &[Value::str(""), Value::Number(0.0)],
    );
    assert_eq!(koko.draft().map(|d| d.text.as_str()), Some(""));
}

#[test]
fn model_search_and_agent_bogus_keep_chosen() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.composer.model_search = "opus".to_string();
    koko.composer.model_agent = "claude".to_string();
    koko.composer.model_cap = 112;
    for args in [vec![], vec![Value::Number(1.0)], vec![Value::Bool(false)]] {
        composer(&mut koko, &mut store, "modelSearch", &args);
        assert_eq!(koko.composer.model_search, "opus", "{args:?}");
    }
    composer(&mut koko, &mut store, "modelSearch", &[Value::str("")]);
    assert_eq!(koko.composer.model_search, "");
    for args in [
        vec![],
        vec![Value::str("")],
        vec![Value::Number(1.0)],
        vec![Value::Bool(true)],
    ] {
        composer(&mut koko, &mut store, "pickAgent", &args);
        assert_eq!(koko.composer.model_agent, "claude", "{args:?}");
        assert_eq!(koko.composer.model_cap, 112, "{args:?}");
    }
    assert!(staged_texts(&store).is_empty(), "bogus picks send nothing");
    // A real agent pick still applies and resets the cap.
    composer(&mut koko, &mut store, "pickAgent", &[Value::str("codex")]);
    assert_eq!(koko.composer.model_agent, "codex");
    assert_eq!(koko.composer.model_cap, 12);
}

#[test]
fn pick_model_and_favorite_bogus_ids_act_on_nothing() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.composer.draft_target.provider.kind = "claude".to_string();
    koko.composer.draft_target.model = Some("opus".to_string());
    koko.composer.recents = vec!["claude:opus".to_string()];
    koko.composer.favorites = vec!["claude:opus".to_string()];
    for args in [
        vec![],
        vec![Value::str("")],
        vec![Value::str(""), Value::str("gpt")],
        vec![Value::str("codex")],
        vec![Value::str("codex"), Value::Number(1.0)],
        vec![Value::Number(1.0), Value::str("gpt")],
    ] {
        composer(&mut koko, &mut store, "pickModel", &args);
        assert_eq!(
            koko.composer.draft_target.provider.kind, "claude",
            "{args:?}"
        );
        assert_eq!(
            koko.composer.draft_target.model.as_deref(),
            Some("opus"),
            "{args:?}"
        );
        assert_eq!(koko.composer.recents, ["claude:opus"], "{args:?}");
        assert!(!koko.composer.persist_dirty, "{args:?}");
    }
    for args in [
        vec![],
        vec![Value::str("")],
        vec![Value::str(""), Value::str("")],
        vec![Value::str("codex"), Value::str("")],
        vec![Value::str(""), Value::str("gpt")],
        vec![Value::str("codex"), Value::Number(1.0)],
    ] {
        composer(&mut koko, &mut store, "toggleFavorite", &args);
        assert_eq!(koko.composer.favorites, ["claude:opus"], "{args:?}");
        assert!(!koko.composer.persist_dirty, "{args:?}");
    }
    assert!(staged_texts(&store).is_empty(), "bogus picks send nothing");
    // The default-model row (real kind, empty model) still picks,
    // and a real favorite toggle still toggles.
    composer(
        &mut koko,
        &mut store,
        "pickModel",
        &[Value::str("codex"), Value::str("")],
    );
    assert_eq!(koko.composer.draft_target.provider.kind, "codex");
    assert_eq!(koko.composer.draft_target.model, None);
    composer(
        &mut koko,
        &mut store,
        "toggleFavorite",
        &[Value::str("codex"), Value::str("gpt")],
    );
    assert_eq!(koko.composer.favorites, ["claude:opus", "codex:gpt"]);
}

#[test]
fn pick_effort_permission_branch_checkout_bogus_keep_chosen() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.composer.draft_target.effort = Some("high".to_string());
    koko.composer.draft_target.mode = koko_protocol::composer::PermissionMode::FullAccess;
    koko.composer.base_branch = Some("main".to_string());
    koko.composer.use_worktree = true;
    for args in [vec![], vec![Value::Number(1.0)], vec![Value::Bool(true)]] {
        composer(&mut koko, &mut store, "pickEffort", &args);
        assert_eq!(
            koko.composer.draft_target.effort.as_deref(),
            Some("high"),
            "{args:?}"
        );
        composer(&mut koko, &mut store, "pickBranch", &args);
        assert_eq!(
            koko.composer.base_branch.as_deref(),
            Some("main"),
            "{args:?}"
        );
        assert!(!koko.composer.persist_dirty, "{args:?}");
    }
    for args in [
        vec![],
        vec![Value::str("")],
        vec![Value::str("bogus")],
        vec![Value::str("Full-Access")],
        vec![Value::Number(1.0)],
    ] {
        composer(&mut koko, &mut store, "pickPermission", &args);
        assert_eq!(
            koko.composer.draft_target.mode,
            koko_protocol::composer::PermissionMode::FullAccess,
            "{args:?}"
        );
        assert!(!koko.composer.persist_dirty, "{args:?}");
    }
    for args in [vec![], vec![Value::str("false")], vec![Value::Number(0.0)]] {
        composer(&mut koko, &mut store, "pickCheckout", &args);
        assert!(koko.composer.use_worktree, "{args:?}");
        assert!(!koko.composer.persist_dirty, "{args:?}");
    }
    assert!(staged_texts(&store).is_empty(), "bogus picks send nothing");
    // Explicit values still apply, including the clears.
    composer(&mut koko, &mut store, "pickEffort", &[Value::str("")]);
    assert_eq!(koko.composer.draft_target.effort, None);
    composer(
        &mut koko,
        &mut store,
        "pickPermission",
        &[Value::str("supervised")],
    );
    assert_eq!(
        koko.composer.draft_target.mode,
        koko_protocol::composer::PermissionMode::Supervised
    );
    composer(&mut koko, &mut store, "pickBranch", &[Value::str("")]);
    assert_eq!(koko.composer.base_branch, None);
    composer(&mut koko, &mut store, "pickCheckout", &[Value::Bool(false)]);
    assert!(!koko.composer.use_worktree);
}

#[test]
fn dock_text_bogus_keeps_drafts_and_editor() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.dock_switch();
    koko.comment_draft = "note".to_string();
    koko.dock.commit_draft = "fix: thing".to_string();
    koko.dock.history_query = "cargo".to_string();
    koko.dock.history_failures_only = true;
    koko.dock.editor_tabs.push(koko_core::dock::EditorTab {
        path: "a.rs".to_string(),
        content: "fn main() {}".to_string(),
        ..koko_core::dock::EditorTab::default()
    });
    for args in [vec![], vec![Value::Number(1.0)], vec![Value::Bool(true)]] {
        koko.answer_dock(&mut store, "dockM7CommentDraft", &args);
        assert_eq!(koko.comment_draft, "note", "{args:?}");
        koko.answer_dock(&mut store, "dockM7CommitDraft", &args);
        assert_eq!(koko.dock.commit_draft, "fix: thing", "{args:?}");
        koko.answer_dock(&mut store, "dockM7EditorEdited", &args);
        assert_eq!(koko.dock.editor_tabs[0].content, "fn main() {}", "{args:?}");
        assert_eq!(
            koko.dock.editor_tabs[0].save,
            koko_core::dock::SaveState::Clean,
            "{args:?}"
        );
        koko.answer_dock(&mut store, "dockM7HistoryFilter", &args);
        assert_eq!(koko.dock.history_query, "cargo", "{args:?}");
        assert!(koko.dock.history_failures_only, "{args:?}");
    }
    // Explicit empty text still clears each field for real.
    koko.answer_dock(&mut store, "dockM7CommentDraft", &[Value::str("")]);
    assert_eq!(koko.comment_draft, "");
    koko.answer_dock(&mut store, "dockM7CommitDraft", &[Value::str("")]);
    assert_eq!(koko.dock.commit_draft, "");
    koko.answer_dock(
        &mut store,
        "dockM7HistoryFilter",
        &[Value::str(""), Value::Bool(false)],
    );
    assert_eq!(koko.dock.history_query, "");
    assert!(!koko.dock.history_failures_only);
}

#[test]
fn dock_bulk_and_root_forms_need_explicit_empty_path() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.dock_switch();
    koko.dock.git = Some(koko_protocol::dock::GitStatus {
        is_git: true,
        files: vec![koko_protocol::dock::GitFileStatus {
            path: "a.rs".to_string(),
            unstaged: true,
            ..Default::default()
        }],
        ..Default::default()
    });
    koko.dock.checked.insert("a.rs".to_string());
    koko.dock.folder = "src".to_string();
    // A missing/non-string path is not the explicit "" bulk
    // stage/discard or root-folder form: nothing is sent and
    // no discard confirmation opens.
    for source in [
        "dockM7Stage",
        "dockM7Unstage",
        "dockM7Discard",
        "dockM7OpenFolder",
    ] {
        for args in [vec![], vec![Value::Number(1.0)], vec![Value::Bool(true)]] {
            koko.answer_dock(&mut store, source, &args);
            assert_eq!(koko.dock.folder, "src", "{source} {args:?}");
            assert_eq!(koko.dock.discard_confirm, None, "{source} {args:?}");
        }
    }
    assert!(staged_texts(&store).is_empty(), "bogus paths send nothing");
    // The explicit "" forms still work: root folder opens and
    // bulk discard asks for confirmation over the checked set.
    koko.answer_dock(&mut store, "dockM7OpenFolder", &[Value::str("")]);
    assert_eq!(koko.dock.folder, "");
    koko.answer_dock(&mut store, "dockM7Discard", &[Value::str("")]);
    assert!(koko.dock.discard_confirm.is_some());
}
