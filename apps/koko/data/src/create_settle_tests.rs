//! Draft-create / send settling: a create (or send) in
//! flight when the socket drops never answers, and its
//! failure restore must not clobber text typed meanwhile.

use super::*;
use koko_core::composer::{ComposerDraft, Delivery, PendingSend, PendingState};
use koko_protocol::transcript::ContentPart;

fn fold_one(koko: &mut Koko, event: LinkEvent) -> Vec<String> {
    koko.fold(&mut Store::default(), vec![event])
}

fn pending(id: &str, thread_id: &str, state: PendingState) -> PendingSend {
    PendingSend {
        message_id: id.to_string(),
        thread_id: thread_id.to_string(),
        parts: vec![ContentPart::Text {
            text: "first message".to_string(),
        }],
        state,
        delivery: Delivery::Send,
        created_ms: 0,
    }
}

fn creating(koko: &mut Koko) {
    koko.composer.create_pending = Some(crate::composer::CreatePending {
        thread_id: "t-new".to_string(),
        message_id: "m1".to_string(),
        parts: vec![ContentPart::Text {
            text: "first message".to_string(),
        }],
        key: "project:free".to_string(),
    });
    koko.pending_sends
        .add(pending("m1", "t-new", PendingState::Sending));
}

fn draft_text(koko: &Koko, key: &str) -> String {
    koko.composer
        .drafts
        .get(key)
        .map_or_else(String::new, |d| d.text.clone())
}

#[test]
fn disconnect_during_create_restores_draft_and_unwedges() {
    let mut koko = Koko::default();
    creating(&mut koko);
    // Typed while the create was in flight (send gate is
    // disabled, the editor is not).
    koko.composer.drafts.insert(
        "project:free".to_string(),
        ComposerDraft {
            text: "typed meanwhile".to_string(),
            ..Default::default()
        },
    );
    fold_one(
        &mut koko,
        LinkEvent::Failed {
            message: "dropped".to_string(),
            fatal: false,
        },
    );
    assert!(
        koko.composer.create_pending.is_none(),
        "create must not wedge the send gate for the session"
    );
    assert!(koko.pending_sends.get("m1").is_none());
    let text = draft_text(&koko, "project:free");
    assert!(text.contains("first message"), "restored: {text:?}");
    assert!(text.contains("typed meanwhile"), "kept: {text:?}");
}

#[test]
fn disconnect_fails_sending_bubbles_only() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.pending_sends
        .add(pending("m1", "t1", PendingState::Sending));
    koko.pending_sends
        .add(pending("m2", "t1", PendingState::Accepted { at_ms: 5 }));
    koko.pending_sends.add(pending(
        "m3",
        "t1",
        PendingState::Failed {
            message: "earlier".to_string(),
        },
    ));
    fold_one(
        &mut koko,
        LinkEvent::Failed {
            message: "dropped".to_string(),
            fatal: false,
        },
    );
    assert!(
        matches!(
            koko.pending_sends.get("m1").map(|s| &s.state),
            Some(PendingState::Failed { .. })
        ),
        "sending bubble settles failed, not wedged sending"
    );
    assert!(matches!(
        koko.pending_sends.get("m2").map(|s| &s.state),
        Some(PendingState::Accepted { .. })
    ));
    assert!(matches!(
        koko.pending_sends.get("m3").map(|s| &s.state),
        Some(PendingState::Failed { message }) if message == "earlier"
    ));
}

#[test]
fn create_failure_keeps_text_typed_meanwhile() {
    let mut koko = Koko::default();
    creating(&mut koko);
    koko.composer.drafts.insert(
        "project:free".to_string(),
        ComposerDraft {
            text: "typed meanwhile".to_string(),
            ..Default::default()
        },
    );
    fold_one(
        &mut koko,
        LinkEvent::SendFailed {
            thread_id: "t-new".to_string(),
            message_id: "m1".to_string(),
            message: "provider unavailable".to_string(),
        },
    );
    assert!(koko.composer.create_pending.is_none());
    let text = draft_text(&koko, "project:free");
    assert!(text.contains("first message"), "restored: {text:?}");
    assert!(text.contains("typed meanwhile"), "kept: {text:?}");
}

#[test]
fn disconnect_clears_pending_handoff() {
    let mut koko = Koko::default();
    koko.shell.handoff = Some(shell_ui::HandoffUi {
        thread_id: "t1".to_string(),
        sending: true,
        error: String::new(),
    });
    koko.shell.pending_handoff_thread = Some("t2".to_string());
    fold_one(
        &mut koko,
        LinkEvent::Failed {
            message: "dropped".to_string(),
            fatal: false,
        },
    );
    assert_eq!(koko.shell.pending_handoff_thread, None);
    let handoff = koko.shell.handoff.as_ref().unwrap();
    assert!(!handoff.sending);
    assert!(!handoff.error.is_empty(), "failure is named");
}

#[test]
fn create_failure_restores_to_its_own_surface() {
    // Switched to a thread while the create was in flight:
    // the restore lands on the draft surface it cleared,
    // not over the open thread's draft.
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    creating(&mut koko);
    koko.composer.drafts.insert(
        "thread:t1".to_string(),
        ComposerDraft {
            text: "thread draft".to_string(),
            ..Default::default()
        },
    );
    let rev = koko.composer.restore_rev;
    fold_one(
        &mut koko,
        LinkEvent::SendFailed {
            thread_id: "t-new".to_string(),
            message_id: "m1".to_string(),
            message: "provider unavailable".to_string(),
        },
    );
    assert_eq!(draft_text(&koko, "project:free"), "first message");
    assert_eq!(draft_text(&koko, "thread:t1"), "thread draft");
    assert_eq!(koko.composer.restore_rev, rev, "editor not repainted");
}

#[test]
fn create_failure_merge_relabels_colliding_attachments() {
    let mut koko = Koko::default();
    koko.composer.create_pending = Some(crate::composer::CreatePending {
        thread_id: "t-new".to_string(),
        message_id: "m1".to_string(),
        parts: vec![
            ContentPart::Text {
                text: "look".to_string(),
            },
            ContentPart::Attachment {
                asset_id: "a1".to_string(),
                name: "old.png".to_string(),
                media_type: "image/png".to_string(),
                size: 3,
            },
        ],
        key: "project:free".to_string(),
    });
    // A fresh attachment picked meanwhile took the same
    // label the restored one will carry.
    let mut current = ComposerDraft {
        text: "typed meanwhile".to_string(),
        ..Default::default()
    };
    current
        .attachments
        .push(koko_core::composer::DraftAttachment {
            label: "image1".to_string(),
            asset_id: Some("a2".to_string()),
            name: "new.png".to_string(),
            media_type: "image/png".to_string(),
            size: 3,
            state: koko_core::composer::AttachmentState::Ready,
            local_path: None,
            content_hash: String::new(),
        });
    koko.composer
        .drafts
        .insert("project:free".to_string(), current);
    fold_one(
        &mut koko,
        LinkEvent::SendFailed {
            thread_id: "t-new".to_string(),
            message_id: "m1".to_string(),
            message: "provider unavailable".to_string(),
        },
    );
    let draft = &koko.composer.drafts["project:free"];
    let labels: Vec<&str> = draft.attachments.iter().map(|a| a.label.as_str()).collect();
    assert_eq!(labels.len(), 2, "both attachments kept: {labels:?}");
    assert_ne!(labels[0], labels[1], "labels stay addressable");
    assert!(draft.text.contains("look"));
    assert!(draft.text.contains("typed meanwhile"));
}
