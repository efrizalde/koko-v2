//! Bogus-arg tests for the request-card surface arms: a
//! missing or non-string text arg read as "" and wiped the
//! decline note, question/async custom drafts (also latching
//! them touched/open), secret/login/proposal drafts, and the
//! secret target file (re-checking "" with the daemon), an
//! empty proposal path or toast key acted on a junk "" row,
//! and a bogus visual/record reply submitted or queued an
//! empty answer. `settingsFire` synthesized Bool(false) /
//! Number(0) / "" for missing args, defeating the downstream
//! bogus guards. Every bogus arm must act on nothing and send
//! nothing; explicit empty text still clears for real.

use super::*;
use koko_core::coordinator::{BriefSave, ProposalChange, brief_card, settings_card};
use koko_core::requests::{AsyncState, QuestionState};

fn surface(koko: &mut Koko, store: &mut Store, source: &str, args: &[Value]) {
    koko.answer_surfaces(store, source, args)
        .expect("surface source answers")
        .expect("surface source ok");
}

fn bogus_text() -> Vec<Vec<Value>> {
    vec![vec![], vec![Value::Number(1.0)], vec![Value::Bool(true)]]
}

#[test]
fn decline_note_and_question_custom_bogus_keep_drafts() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.requests.decline_note = "too risky".to_string();
    koko.requests.question = Some(QuestionState {
        picked: vec![Vec::new()],
        custom: vec!["my answer".to_string()],
        attachments: vec![Vec::new()],
        touched: vec![false],
        ..Default::default()
    });
    for args in bogus_text() {
        surface(&mut koko, &mut store, "requestDeclineNote", &args);
        assert_eq!(koko.requests.decline_note, "too risky", "{args:?}");
        surface(&mut koko, &mut store, "questionCustom", &args);
        let state = koko.requests.question.as_ref().unwrap();
        assert_eq!(state.custom, ["my answer"], "{args:?}");
        assert_eq!(state.touched, [false], "{args:?}");
        assert!(!state.custom_open, "{args:?}");
    }
    // Explicit empty text still clears both for real.
    surface(
        &mut koko,
        &mut store,
        "requestDeclineNote",
        &[Value::str("")],
    );
    assert_eq!(koko.requests.decline_note, "");
    surface(&mut koko, &mut store, "questionCustom", &[Value::str("")]);
    let state = koko.requests.question.as_ref().unwrap();
    assert_eq!(state.custom, [""]);
    assert_eq!(state.touched, [true]);
}

#[test]
fn async_custom_bogus_keeps_draft_and_row_shut() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.requests.async_state = Some(AsyncState {
        picked: vec![None],
        custom: vec!["later answer".to_string()],
        touched: vec![false],
        ..Default::default()
    });
    for args in bogus_text() {
        surface(&mut koko, &mut store, "asyncCustom", &args);
        let state = koko.requests.async_state.as_ref().unwrap();
        assert_eq!(state.custom, ["later answer"], "{args:?}");
        assert_eq!(state.touched, [false], "{args:?}");
        assert!(!koko.requests.async_custom_open, "{args:?}");
    }
    surface(&mut koko, &mut store, "asyncCustom", &[Value::str("real")]);
    let state = koko.requests.async_state.as_ref().unwrap();
    assert_eq!(state.custom, ["real"]);
    assert!(koko.requests.async_custom_open);
}

#[test]
fn secret_drafts_bogus_keep_values() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.requests.secret_value = "hunter2".to_string();
    koko.requests.manual_value = "manual".to_string();
    koko.requests.secret_name = "API_KEY".to_string();
    koko.requests.secret_file = ".env.local".to_string();
    koko.draft_project_id = Some("p1".to_string());
    for args in bogus_text() {
        surface(&mut koko, &mut store, "secretValue", &args);
        assert_eq!(koko.requests.secret_value, "hunter2", "{args:?}");
        surface(&mut koko, &mut store, "secretManualValue", &args);
        assert_eq!(koko.requests.manual_value, "manual", "{args:?}");
        surface(&mut koko, &mut store, "secretName", &args);
        assert_eq!(koko.requests.secret_name, "API_KEY", "{args:?}");
        // A bogus target file must not replace the chosen one
        // (and so never re-checks "" with the daemon).
        surface(&mut koko, &mut store, "secretFile", &args);
        assert_eq!(koko.requests.secret_file, ".env.local", "{args:?}");
    }
    // Explicit values still apply, including the clear.
    surface(&mut koko, &mut store, "secretValue", &[Value::str("")]);
    assert_eq!(koko.requests.secret_value, "");
    surface(&mut koko, &mut store, "secretFile", &[Value::str(".env")]);
    assert_eq!(koko.requests.secret_file, ".env");
}

#[test]
fn login_drafts_bogus_keep_code_and_callback() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.requests.code_text = "123456".to_string();
    koko.requests.login = Some(crate::requests::LoginHandoffUi {
        callback_text: "http://localhost/cb?code=x".to_string(),
        ..Default::default()
    });
    for args in bogus_text() {
        surface(&mut koko, &mut store, "loginCode", &args);
        assert_eq!(koko.requests.code_text, "123456", "{args:?}");
        surface(&mut koko, &mut store, "loginCallback", &args);
        assert_eq!(
            koko.requests.login.as_ref().unwrap().callback_text,
            "http://localhost/cb?code=x",
            "{args:?}"
        );
    }
    surface(&mut koko, &mut store, "loginCode", &[Value::str("")]);
    assert_eq!(koko.requests.code_text, "");
    surface(
        &mut koko,
        &mut store,
        "loginCallback",
        &[Value::str("http://localhost/cb?code=y")],
    );
    assert_eq!(
        koko.requests.login.as_ref().unwrap().callback_text,
        "http://localhost/cb?code=y"
    );
}

#[test]
fn proposal_brief_bogus_keeps_text() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.requests.proposal = Some(brief_card("keep this brief", BriefSave::SaveNew));
    for args in bogus_text() {
        surface(&mut koko, &mut store, "proposalBrief", &args);
        assert_eq!(
            koko.requests
                .proposal
                .as_ref()
                .unwrap()
                .brief_text
                .as_deref(),
            Some("keep this brief"),
            "{args:?}"
        );
    }
    surface(&mut koko, &mut store, "proposalBrief", &[Value::str("")]);
    assert_eq!(
        koko.requests
            .proposal
            .as_ref()
            .unwrap()
            .brief_text
            .as_deref(),
        Some("")
    );
}

#[test]
fn proposal_toggle_bogus_path_toggles_nothing() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    let change = |path: &str| ProposalChange {
        path: path.to_string(),
        label: path.to_string(),
        old_label: String::new(),
        new_label: String::new(),
        selected: true,
    };
    koko.requests.proposal = Some(settings_card(vec![change(""), change("lead_autonomy")]));
    for args in [
        vec![],
        vec![Value::str("")],
        vec![Value::Number(1.0)],
        vec![Value::Bool(true)],
    ] {
        surface(&mut koko, &mut store, "proposalToggle", &args);
        let card = koko.requests.proposal.as_ref().unwrap();
        assert!(card.changes.iter().all(|c| c.selected), "{args:?}");
    }
    surface(
        &mut koko,
        &mut store,
        "proposalToggle",
        &[Value::str("lead_autonomy")],
    );
    let card = koko.requests.proposal.as_ref().unwrap();
    assert!(card.changes[0].selected);
    assert!(!card.changes[1].selected);
}

#[test]
fn toast_dismiss_bogus_key_dismisses_nothing() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    let toast = |key: &str| crate::requests::RequestToast {
        key: key.to_string(),
        title: "t".to_string(),
        body: "b".to_string(),
        sticky: true,
        kind: "approval".to_string(),
    };
    koko.request_toasts = vec![toast(""), toast("a1")];
    for args in [
        vec![],
        vec![Value::str("")],
        vec![Value::Number(1.0)],
        vec![Value::Bool(true)],
    ] {
        surface(&mut koko, &mut store, "requestToastDismiss", &args);
        assert_eq!(koko.request_toasts.len(), 2, "{args:?}");
    }
    surface(
        &mut koko,
        &mut store,
        "requestToastDismiss",
        &[Value::str("a1")],
    );
    assert_eq!(koko.request_toasts.len(), 1);
    assert_eq!(koko.request_toasts[0].key, "");
}

#[test]
fn visual_reply_bogus_submits_nothing() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    let mut state = TranscriptState::new("t1");
    state
        .pending_approvals
        .push(koko_protocol::transcript::ApprovalRequest {
            id: "v1".to_string(),
            thread_id: "t1".to_string(),
            tool_name: "ui_visual".to_string(),
            ..Default::default()
        });
    koko.transcript = Some(state);
    koko.requests_sync();
    for args in [
        vec![],
        vec![Value::str("")],
        vec![Value::str("   ")],
        vec![Value::Number(1.0)],
        vec![Value::Bool(true)],
    ] {
        surface(&mut koko, &mut store, "visualReply", &args);
        assert!(koko.requests.sending_id.is_empty(), "{args:?}");
    }
    // A real typed reply still submits.
    surface(
        &mut koko,
        &mut store,
        "visualReply",
        &[Value::str("the blue one")],
    );
    assert_eq!(koko.requests.sending_id, "v1");
}

#[test]
fn record_replies_bogus_queue_nothing() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.selected_id = Some("t1".to_string());
    for args in [
        vec![],
        vec![Value::str("q")],
        vec![Value::str("q"), Value::str("a")],
        vec![Value::str("q"), Value::str("a"), Value::str("")],
        vec![Value::str("q"), Value::str("a"), Value::str("  ")],
        vec![Value::Number(1.0), Value::str("a"), Value::str("b")],
        vec![Value::str("q"), Value::Number(1.0), Value::str("b")],
        vec![Value::str("q"), Value::str("a"), Value::Number(1.0)],
    ] {
        surface(&mut koko, &mut store, "recordChangeAnswer", &args);
        assert!(koko.composer.queue.items.is_empty(), "{args:?}");
    }
    for args in [
        vec![],
        vec![Value::str("q")],
        vec![Value::str("q"), Value::str("")],
        vec![Value::str("q"), Value::str("  ")],
        vec![Value::Number(1.0), Value::str("a")],
        vec![Value::str("q"), Value::Number(1.0)],
    ] {
        surface(&mut koko, &mut store, "recordReplyInChat", &args);
        assert!(koko.composer.queue.items.is_empty(), "{args:?}");
    }
    // Real corrections still queue.
    surface(
        &mut koko,
        &mut store,
        "recordChangeAnswer",
        &[Value::str("q"), Value::str("a"), Value::str("b")],
    );
    assert_eq!(koko.composer.queue.items.len(), 1);
    surface(
        &mut koko,
        &mut store,
        "recordReplyInChat",
        &[Value::str("q"), Value::str("a")],
    );
    assert_eq!(koko.composer.queue.items.len(), 2);
}

#[test]
fn settings_fire_bogus_tuple_acts_on_nothing() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    // Stage a chosen switch/search the synthesized defaults
    // would flip or wipe: settingsToggle with a missing flag
    // read as Bool(false), settingsEdit with missing text
    // read as "", a search setter with a missing arg read as
    // "" (default fire shape), settingsNumber with a missing
    // number read as 0.
    koko.settings_page.search = "keep".to_string();
    koko.settings_page.add_account.advanced = true;
    for args in [
        vec![],
        vec![Value::str("")],
        vec![Value::Number(1.0)],
        // Switch-at-0: flag missing / non-bool must not read
        // as off and flip the chosen advanced toggle.
        vec![Value::str("accountAddAdvanced")],
        vec![
            Value::str("accountAddAdvanced"),
            Value::str(""),
            Value::str(""),
            Value::Number(0.0),
            Value::str("false"),
        ],
        // Toggle: flag missing / non-bool must not read as off.
        vec![Value::str("settingsToggle"), Value::str("ui.compact")],
        vec![
            Value::str("settingsToggle"),
            Value::str("ui.compact"),
            Value::str(""),
            Value::Number(0.0),
            Value::str("false"),
        ],
        // Edit: text missing / non-string must not read as "".
        vec![Value::str("settingsEdit"), Value::str("ui.name")],
        vec![
            Value::str("settingsEdit"),
            Value::str("ui.name"),
            Value::Number(1.0),
            Value::Number(0.0),
            Value::Bool(false),
        ],
        // Number: missing / non-number must not read as 0.
        vec![Value::str("settingsNumber"), Value::str("ui.zoom")],
        vec![
            Value::str("settingsNumber"),
            Value::str("ui.zoom"),
            Value::str(""),
            Value::str("2"),
            Value::Bool(false),
        ],
        // Default shape: arg and text both missing/non-string.
        vec![Value::str("settingsSearch")],
        vec![
            Value::str("settingsSearch"),
            Value::Number(1.0),
            Value::Number(2.0),
            Value::Number(0.0),
            Value::Bool(false),
        ],
    ] {
        surface(&mut koko, &mut store, "settingsFire", &args);
        assert_eq!(koko.settings_page.search, "keep", "{args:?}");
        assert!(koko.settings_page.add_account.advanced, "{args:?}");
    }
}

#[test]
fn settings_fire_typed_tuple_still_fires() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_page.search = "keep".to_string();
    // The contract's typed 5-tuple (string, string, string,
    // number, bool) still reaches the handler: an explicit
    // empty search clears for real.
    surface(
        &mut koko,
        &mut store,
        "settingsFire",
        &[
            Value::str("settingsSearch"),
            Value::str(""),
            Value::str(""),
            Value::Number(0.0),
            Value::Bool(false),
        ],
    );
    assert_eq!(koko.settings_page.search, "");
    koko.settings_page.add_account.advanced = true;
    surface(
        &mut koko,
        &mut store,
        "settingsFire",
        &[
            Value::str("accountAddAdvanced"),
            Value::str(""),
            Value::str(""),
            Value::Number(0.0),
            Value::Bool(false),
        ],
    );
    assert!(!koko.settings_page.add_account.advanced);
}
