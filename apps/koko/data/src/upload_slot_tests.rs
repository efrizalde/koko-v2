//! Upload jobs in the wrong slot: labels are per-draft
//! and reused on removal, so a removed file's upload
//! still in flight settled whatever different file was
//! re-added (or reattached) under the same label —
//! uploading the old bytes under the new name, or
//! marking it Ready/Failed from the old answer. A
//! pasted-text failure also spliced at the open draft's
//! caret into the draft since left and painted that
//! draft over the editor. Jobs now own an attachment
//! by its unique local copy path, not the label alone;
//! the real upload still settles its own file.

use super::*;
use exact_data_seam::Response;

fn attachment(label: &str, local_path: &str) -> koko_core::composer::DraftAttachment {
    koko_core::composer::DraftAttachment {
        label: label.to_string(),
        asset_id: None,
        name: format!("{label}.txt"),
        media_type: "text/plain".to_string(),
        size: 12,
        state: koko_core::composer::AttachmentState::Uploading,
        local_path: Some(local_path.to_string()),
        content_hash: String::new(),
    }
}

fn draft(
    text: &str,
    attachments: Vec<koko_core::composer::DraftAttachment>,
) -> koko_core::composer::ComposerDraft {
    koko_core::composer::ComposerDraft {
        text: text.to_string(),
        attachments,
        quotes: Vec::new(),
    }
}

fn job(key: &str, label: &str, stage: u8, local_path: &str) -> crate::composer::UploadJob {
    crate::composer::UploadJob {
        key: key.to_string(),
        label: label.to_string(),
        stage,
        source: format!("/tmp/{label}"),
        local_path: local_path.to_string(),
        text: String::new(),
    }
}

fn asset(id: &str, size: u64) -> Outcome {
    Outcome::Response(Response {
        status: 201,
        headers: Vec::new(),
        body: format!(r#"{{"id":"{id}","size":{size}}}"#).into_bytes(),
    })
}

#[test]
fn removed_then_readded_label_is_not_settled_by_old_copy() {
    let mut koko = Koko::default();
    let store = Store::default();
    koko.add_attachment(&store, "/tmp/a.png", "a.png", 10, "image/png");
    let label = koko.composer.drafts["project:free"].attachments[0]
        .label
        .clone();
    assert!(koko.next_upload_request().is_some());
    // Removed while its copy runs, a different file takes
    // the freed label and queues behind the old job.
    koko.remove_attachment(&label);
    koko.add_attachment(&store, "/tmp/b.png", "b.png", 20, "image/png");
    let added = &koko.composer.drafts["project:free"].attachments[0];
    assert_eq!(added.label, label);
    assert_eq!(added.name, "b.png");
    assert_eq!(koko.composer.uploads.len(), 1);

    // The old copy landing queues no upload of the old
    // bytes; the new file's own copy starts instead.
    assert!(koko.fold_upload(Outcome::Storage(b"{}".to_vec())).is_some());
    let in_flight = koko.composer.upload_in_flight.as_ref().unwrap();
    assert_eq!(in_flight.source, "/tmp/b.png");
    assert_eq!(in_flight.stage, 0);
    assert!(koko.composer.uploads.is_empty());
    let added = &koko.composer.drafts["project:free"].attachments[0];
    assert_eq!(added.state, koko_core::composer::AttachmentState::Uploading);
    assert_eq!(added.asset_id, None);
}

#[test]
fn removed_source_readds_while_its_old_copy_runs() {
    let mut koko = Koko::default();
    let store = Store::default();
    koko.add_attachment(&store, "/tmp/a.png", "a.png", 10, "image/png");
    let label = koko.composer.drafts["project:free"].attachments[0]
        .label
        .clone();
    assert!(koko.next_upload_request().is_some());
    koko.remove_attachment(&label);
    // The in-flight job owns nothing any more, so the
    // same file is a fresh pick, not a duplicate of a
    // file no longer attached.
    koko.add_attachment(&store, "/tmp/a.png", "a.png", 10, "image/png");
    assert_eq!(koko.composer.drafts["project:free"].attachments.len(), 1);
    assert_eq!(koko.composer.uploads.len(), 1);
    assert_ne!(koko.composer.feedback, "That file is already attached.");
}

#[test]
fn stale_upload_answer_neither_readies_nor_fails_replacement() {
    let mut koko = Koko::default();
    koko.composer.drafts.insert(
        "project:free".to_string(),
        draft("", vec![attachment("file1", "app:/data/attachments/new")]),
    );
    // The removed file's upload answers first, success
    // then (replayed as a failure) refusal: neither
    // settles the replacement holding the label.
    koko.composer.upload_in_flight =
        Some(job("project:free", "file1", 1, "app:/data/attachments/old"));
    let _ = koko.fold_upload(asset("asset-old", 99));
    koko.composer.upload_in_flight =
        Some(job("project:free", "file1", 1, "app:/data/attachments/old"));
    let _ = koko.fold_upload(Outcome::Storage(b"not json".to_vec()));
    let replaced = &koko.composer.drafts["project:free"].attachments[0];
    assert_eq!(
        replaced.state,
        koko_core::composer::AttachmentState::Uploading
    );
    assert_eq!(replaced.asset_id, None);
    assert_eq!(replaced.size, 12);

    // A queued stale upload stage drops ahead of the
    // replacement's own job instead of sending old bytes
    // under its name.
    koko.composer
        .uploads
        .push_back(job("project:free", "file1", 1, "app:/data/attachments/old"));
    koko.composer
        .uploads
        .push_back(job("project:free", "file1", 0, "app:/data/attachments/new"));
    assert!(koko.next_upload_request().is_some());
    assert_eq!(koko.composer.upload_in_flight.as_ref().unwrap().stage, 0);
    assert!(koko.composer.uploads.is_empty());

    // Its own answer still readies it.
    koko.composer.upload_in_flight =
        Some(job("project:free", "file1", 1, "app:/data/attachments/new"));
    let _ = koko.fold_upload(asset("asset-new", 34));
    let replaced = &koko.composer.drafts["project:free"].attachments[0];
    assert_eq!(replaced.state, koko_core::composer::AttachmentState::Ready);
    assert_eq!(replaced.asset_id.as_deref(), Some("asset-new"));
    assert_eq!(replaced.size, 34);
}

#[test]
fn paste_failure_after_switching_drafts_keeps_editor() {
    let mut koko = Koko {
        selected_id: Some("t2".to_string()),
        ..Koko::default()
    };
    koko.composer.drafts.insert(
        "thread:t1".to_string(),
        draft(
            "old draft",
            vec![attachment("file1", "app:/data/attachments/paste")],
        ),
    );
    koko.composer
        .drafts
        .insert("thread:t2".to_string(), draft("current", Vec::new()));
    koko.composer.caret = 3;
    koko.composer.restore_text = "current".to_string();
    koko.composer.restore_rev = 7;
    let mut paste = job("thread:t1", "file1", 1, "app:/data/attachments/paste");
    paste.text = "PASTE".to_string();
    koko.composer.upload_in_flight = Some(paste);

    let _ = koko.fold_upload(Outcome::Storage(b"not json".to_vec()));
    // The text is preserved in its own draft (appended,
    // not spliced at the open draft's caret), and the
    // open editor is not painted over with that draft.
    assert_eq!(koko.composer.drafts["thread:t1"].text, "old draftPASTE");
    assert!(koko.composer.drafts["thread:t1"].attachments.is_empty());
    assert_eq!(koko.composer.drafts["thread:t2"].text, "current");
    assert_eq!(koko.composer.restore_text, "current");
    assert_eq!(koko.composer.restore_rev, 7);
    assert_eq!(koko.composer.caret, 3);
}

#[test]
fn reattach_over_in_flight_upload_keeps_fresh_identity() {
    let mut koko = Koko::default();
    koko.composer.drafts.insert(
        "project:free".to_string(),
        draft("", vec![attachment("file1", "app:/data/attachments/old")]),
    );
    koko.composer.upload_in_flight =
        Some(job("project:free", "file1", 1, "app:/data/attachments/old"));

    koko.reattach("file1", "/tmp/new.txt", "new.txt", 42, "text/plain");
    let first_path = koko.composer.drafts["project:free"].attachments[0]
        .local_path
        .clone()
        .unwrap();
    assert_ne!(first_path, "app:/data/attachments/old");
    assert_eq!(koko.composer.uploads.len(), 1);
    assert_eq!(koko.composer.uploads[0].local_path, first_path);

    // A same-name reattach again still gets a fresh copy
    // path, replacing the queued job rather than sharing
    // the earlier pick's identity.
    koko.reattach("file1", "/tmp/new2.txt", "new.txt", 43, "text/plain");
    let second_path = koko.composer.drafts["project:free"].attachments[0]
        .local_path
        .clone()
        .unwrap();
    assert_ne!(second_path, first_path);
    assert_eq!(koko.composer.uploads.len(), 1);
    assert_eq!(koko.composer.uploads[0].source, "/tmp/new2.txt");

    // The old upload landing readies nothing; the fresh
    // pick's copy starts.
    assert!(koko.fold_upload(asset("asset-old", 99)).is_some());
    let fresh = &koko.composer.drafts["project:free"].attachments[0];
    assert_eq!(fresh.state, koko_core::composer::AttachmentState::Uploading);
    assert_eq!(fresh.asset_id, None);
    assert_eq!(
        koko.composer.upload_in_flight.as_ref().unwrap().source,
        "/tmp/new2.txt"
    );
}
