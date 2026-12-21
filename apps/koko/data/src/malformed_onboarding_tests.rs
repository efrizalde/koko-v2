//! Malformed onboarding/PR/upload success answers naming
//! nothing: detection folded nowhere with no problem shown,
//! a login/scan/import with no id or state wedged its
//! transient/scanning/running line (the tick polls by id),
//! an add naming no project closed the picker and discarded
//! its scan, a scan/import answer naming no list wiped the
//! progress shown, an unreadable PR detail stayed marked
//! requested forever, and an upload naming no asset read
//! Ready over a junk id. Each settles like its failure;
//! real answers still fold.

use super::*;
use exact_data_seam::Response;
use koko_core::onboarding::ScanState;

fn event(koko: &mut Koko, store: &mut Store, tag: &str, result: serde_json::Value) {
    koko.onboarding_surface_event(store, tag, &result);
}

#[test]
fn malformed_detection_surfaces_and_keeps_cache() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    event(
        &mut koko,
        &mut store,
        "onboarding.providers",
        json!({"providers": [{"kind": "codex"}]}),
    );
    assert!(koko.onboarding.detected);
    assert_eq!(koko.onboarding.providers.len(), 1);
    // Unreadable refresh: cache kept, problem toasted.
    event(
        &mut koko,
        &mut store,
        "onboarding.providers",
        json!({"providers": "x"}),
    );
    assert_eq!(koko.onboarding.providers.len(), 1);
    assert_eq!(koko.onboarding.toasts.len(), 1);
    assert_eq!(koko.onboarding.toasts[0].id, "onboarding-providers");
    event(
        &mut koko,
        &mut store,
        "onboarding.accounts",
        json!({"accounts": "x"}),
    );
    assert_eq!(koko.onboarding.toasts.len(), 2);
    // Failures surface the same way instead of vanishing.
    koko.onboarding_surface_failed("onboarding.accounts", "boom");
    assert_eq!(koko.onboarding.toasts.len(), 2);
    assert_eq!(koko.onboarding.toasts[1].detail, "boom");
    // Real answers fold and clear their problem.
    event(
        &mut koko,
        &mut store,
        "onboarding.providers",
        json!({"providers": []}),
    );
    event(
        &mut koko,
        &mut store,
        "onboarding.accounts",
        json!({"accounts": []}),
    );
    assert!(koko.onboarding.toasts.is_empty());
}

#[test]
fn login_answer_naming_nothing_settles_signing_in() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.onboarding
        .transients
        .entry("codex".to_string())
        .or_default()
        .signing_in = true;
    event(&mut koko, &mut store, "onboarding.login", json!({}));
    assert!(!koko.onboarding.transients["codex"].signing_in);
    assert_eq!(koko.onboarding.toasts.len(), 1);
    // A live session's phaseless ack keeps it: the id is
    // already known, so input/cancel still name it.
    koko.onboarding.login_id = "login-1".to_string();
    koko.onboarding
        .transients
        .get_mut("codex")
        .unwrap()
        .signing_in = true;
    event(&mut koko, &mut store, "onboarding.login", json!({}));
    assert!(koko.onboarding.transients["codex"].signing_in);
    assert_eq!(koko.onboarding.login_id, "login-1");
    // A settled answer naming no kind settles the slot.
    event(
        &mut koko,
        &mut store,
        "onboarding.login",
        json!({"phase": "signed_in"}),
    );
    assert!(!koko.onboarding.transients["codex"].signing_in);
    assert!(koko.onboarding.login_id.is_empty());
    // A failure clears the dead session id too.
    koko.onboarding.login_id = "login-2".to_string();
    koko.onboarding_surface_failed("onboarding.login", "boom");
    assert!(koko.onboarding.login_id.is_empty());
}

#[test]
fn scan_and_import_naming_nothing_settle_and_keep_progress() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.onboarding.projects.scan = ScanState::Scanning;
    koko.onboarding.chips = vec![crate::onboarding_ui::HarnessChipView {
        kind: "codex".to_string(),
        label: "Codex".to_string(),
        state: "ready".to_string(),
        sessions: 3,
        error: String::new(),
    }];
    // No state, no scan id: nothing polls, so it settles
    // instead of scanning forever; chips are kept.
    event(&mut koko, &mut store, "onboarding.scan", json!({}));
    assert!(matches!(
        koko.onboarding.projects.scan,
        ScanState::Failed(_)
    ));
    assert_eq!(koko.onboarding.chips.len(), 1);
    // With an id, a listless poll keeps chips and polls on.
    koko.onboarding.scan_id = "s1".to_string();
    event(
        &mut koko,
        &mut store,
        "onboarding.scan_get",
        json!({"state": "scanning"}),
    );
    assert!(matches!(koko.onboarding.projects.scan, ScanState::Scanning));
    assert_eq!(koko.onboarding.chips.len(), 1);

    koko.onboarding.projects.import_running = true;
    koko.onboarding.projects.import_done_projects = 2;
    koko.onboarding.projects.skipped_count = 1;
    koko.onboarding.skipped = vec![crate::onboarding_ui::SkippedGroupView {
        provider: "codex".to_string(),
        label: "Codex".to_string(),
        chats: vec![crate::onboarding_ui::SkippedChatView {
            session_id: "c1".to_string(),
            title: "Chat".to_string(),
            detail: String::new(),
        }],
    }];
    // No state, no job id: settles, progress kept.
    event(&mut koko, &mut store, "onboarding.import", json!({}));
    assert!(!koko.onboarding.projects.import_running);
    assert_eq!(koko.onboarding.projects.import_done_projects, 2);
    assert_eq!(koko.onboarding.projects.skipped_count, 1);
    assert_eq!(koko.onboarding.skipped.len(), 1);
    assert_eq!(koko.onboarding.toasts.len(), 1);
    // With a job id, a listless poll keeps progress too.
    koko.onboarding.import_job_id = "j1".to_string();
    koko.onboarding.projects.import_running = true;
    event(
        &mut koko,
        &mut store,
        "onboarding.import_get",
        json!({"state": "running"}),
    );
    assert!(koko.onboarding.projects.import_running);
    assert_eq!(koko.onboarding.projects.import_done_projects, 2);
    assert_eq!(koko.onboarding.skipped.len(), 1);
}

#[test]
fn project_add_naming_no_project_keeps_picker() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.selected_id = Some("t1".to_string());
    koko.onboarding.add_project.open = true;
    koko.onboarding.add_project.step_scan = true;
    koko.onboarding.add_project.scan_selected = vec!["repo".to_string()];
    event(
        &mut koko,
        &mut store,
        "onboarding.projects.add",
        json!({"id": "  "}),
    );
    assert!(koko.onboarding.add_project.open);
    assert!(koko.onboarding.add_project.step_scan);
    assert_eq!(koko.onboarding.add_project.scan_selected.len(), 1);
    assert!(!koko.onboarding.add_project.problem.is_empty());
    assert_eq!(koko.selected_id.as_deref(), Some("t1"));
    assert_eq!(koko.draft_project_id, None);
    // A real add still closes and picks the project.
    event(
        &mut koko,
        &mut store,
        "onboarding.projects.add",
        json!({"id": "p1"}),
    );
    assert!(!koko.onboarding.add_project.open);
    assert_eq!(koko.draft_project_id.as_deref(), Some("p1"));
}

#[test]
fn malformed_pr_detail_clears_requested_marker() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    for result in [json!({"number": "x"}), json!({"number": 9})] {
        koko.pr_requested.insert(("p1".to_string(), 7));
        koko.fold(
            &mut store,
            vec![LinkEvent::Surface {
                tag: "pr.detail:p1:7".to_string(),
                result,
            }],
        );
        assert!(
            !koko.pr_requested.contains(&("p1".to_string(), 7)),
            "unreadable/wrong detail must retry on a later fold"
        );
        assert!(!koko.pr_details.contains_key(&("p1".to_string(), 7)));
    }
    // A real detail still caches and stays requested.
    koko.pr_requested.insert(("p1".to_string(), 7));
    koko.fold(
        &mut store,
        vec![LinkEvent::Surface {
            tag: "pr.detail:p1:7".to_string(),
            result: json!({"number": 7, "state": "open"}),
        }],
    );
    assert!(koko.pr_details.contains_key(&("p1".to_string(), 7)));
    assert!(koko.pr_requested.contains(&("p1".to_string(), 7)));
}

#[test]
fn upload_naming_no_asset_fails_instead_of_ready() {
    let mut koko = Koko::default();
    let draft = koko
        .composer
        .drafts
        .entry("project:free".to_string())
        .or_default();
    draft
        .attachments
        .push(koko_core::composer::DraftAttachment {
            label: "file1".to_string(),
            state: koko_core::composer::AttachmentState::Uploading,
            asset_id: None,
            media_type: "text/plain".to_string(),
            name: "a.txt".to_string(),
            size: 3,
            local_path: None,
            content_hash: String::new(),
        });
    let job = |koko: &mut Koko| {
        koko.composer.upload_in_flight = Some(crate::composer::UploadJob {
            key: "project:free".to_string(),
            label: "file1".to_string(),
            stage: 1,
            source: String::new(),
            local_path: String::new(),
            text: String::new(),
        });
    };
    let outcome = |body: &str| {
        Outcome::Response(Response {
            status: 201,
            headers: Vec::new(),
            body: body.as_bytes().to_vec(),
        })
    };
    job(&mut koko);
    let _ = koko.fold_upload(outcome(r#"{"id":"  ","size":3}"#));
    let attachment = &koko.composer.drafts["project:free"].attachments[0];
    assert!(matches!(
        attachment.state,
        koko_core::composer::AttachmentState::Failed(_)
    ));
    assert_eq!(attachment.asset_id, None);
    // A padded id folds canonical and reads Ready.
    job(&mut koko);
    let _ = koko.fold_upload(outcome(r#"{"id":" a1 ","size":3}"#));
    let attachment = &koko.composer.drafts["project:free"].attachments[0];
    assert_eq!(attachment.asset_id.as_deref(), Some("a1"));
    assert_eq!(
        attachment.state,
        koko_core::composer::AttachmentState::Ready
    );
}
