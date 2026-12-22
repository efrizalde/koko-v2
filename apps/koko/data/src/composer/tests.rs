use super::*;

#[test]
fn completion_glyph_classifies_file_rows_only() {
    let code = completion_glyph("anime", "file", "src/main.rs");
    assert!(code.starts_with("data:image/svg+xml,"), "{code}");
    // Extension decides: a doc and an image differ from code.
    assert_ne!(code, completion_glyph("anime", "file", "README.md"));
    assert_ne!(code, completion_glyph("anime", "image", "shot.png"));
    // Folder rows draw the folder glyph, not a document.
    assert_eq!(
        completion_glyph("anime", "folder", "Files"),
        koko_core::icons::icon_data_url("anime", koko_core::icons::IconKind::Folder)
    );
    // No file source: no glyph, symbol role stays.
    for icon in ["thread", "skill", "plugin", "command", "settings", "attach"] {
        assert_eq!(completion_glyph("anime", icon, "Anything"), "", "{icon}");
    }
    // Pack choice re-skins the same row.
    assert_ne!(code, completion_glyph("kawaii", "file", "src/main.rs"));
}

#[test]
fn civil_from_days_epoch_leap_years_and_before() {
    assert_eq!(super::civil_from_days(0), (1970, 1, 1));
    assert_eq!(super::civil_from_days(-1), (1969, 12, 31));
    assert_eq!(super::civil_from_days(20_806), (2026, 12, 19));
    // 2000 and 2024 are leap years; 1900 and 2100 are not, so
    // March 1 follows Feb 28 there (no Feb 29 in between).
    assert_eq!(super::civil_from_days(11_016), (2000, 2, 29));
    assert_eq!(super::civil_from_days(19_782), (2024, 2, 29));
    assert_eq!(super::civil_from_days(-25_508), (1900, 3, 1));
    assert_eq!(super::civil_from_days(-25_509), (1900, 2, 28));
    assert_eq!(super::civil_from_days(47_541), (2100, 3, 1));
    assert_eq!(super::civil_from_days(47_540), (2100, 2, 28));
}

fn attachment(label: &str, asset_id: Option<&str>) -> DraftAttachment {
    DraftAttachment {
        label: label.to_string(),
        asset_id: asset_id.map(str::to_string),
        name: format!("{label}.txt"),
        media_type: "text/plain".to_string(),
        size: 12,
        state: if asset_id.is_some() {
            koko_core::composer::AttachmentState::Ready
        } else {
            koko_core::composer::AttachmentState::Stale
        },
        local_path: Some(format!("app:/data/attachments/{label}.txt")),
        content_hash: String::new(),
    }
}

fn draft(text: &str, attachments: Vec<DraftAttachment>) -> ComposerDraft {
    ComposerDraft {
        text: text.to_string(),
        attachments,
        quotes: Vec::new(),
    }
}

fn job(key: &str, label: &str, stage: u8, text: &str) -> UploadJob {
    UploadJob {
        key: key.to_string(),
        label: label.to_string(),
        stage,
        source: format!("/tmp/{label}"),
        // Matches `attachment()`'s copy path: a job owns
        // its attachment by that path, not the label.
        local_path: format!("app:/data/attachments/{label}.txt"),
        text: text.to_string(),
    }
}

fn pending(id: &str, thread_id: &str, text: &str, state: PendingState) -> PendingSend {
    PendingSend {
        message_id: id.to_string(),
        thread_id: thread_id.to_string(),
        parts: vec![ContentPart::Text {
            text: text.to_string(),
        }],
        state,
        delivery: Delivery::Send,
        created_ms: 0,
    }
}

#[test]
fn size_and_token_labels_at_unit_boundaries() {
    assert_eq!(size_label(0), "0 B");
    assert_eq!(size_label(1023), "1023 B");
    assert_eq!(size_label(1024), "1 KB");
    assert_eq!(size_label(1536), "2 KB");
    assert_eq!(size_label(1024 * 1024 - 1), "1024 KB");
    assert_eq!(size_label(1024 * 1024), "1.0 MB");
    assert_eq!(size_label(3 * 1024 * 1024 / 2), "1.5 MB");

    assert_eq!(compact_tokens(0), "0");
    assert_eq!(compact_tokens(999), "999");
    assert_eq!(compact_tokens(1000), "1k");
    assert_eq!(compact_tokens(1999), "1k");
    assert_eq!(compact_tokens(999_999), "999k");
    assert_eq!(compact_tokens(1_000_000), "1.0M");
    assert_eq!(compact_tokens(2_500_000), "2.5M");
}

#[test]
fn epoch_time_wraps_days_and_handles_negative() {
    assert_eq!(epoch_time(0), "00:00");
    assert_eq!(epoch_time(59_999), "00:00");
    assert_eq!(epoch_time(60_000), "00:01");
    assert_eq!(epoch_time(86_340_000), "23:59");
    assert_eq!(epoch_time(86_400_000), "00:00");
    assert_eq!(epoch_time(-1), "23:59");
    assert_eq!(epoch_time(-86_400_000), "00:00");
}

#[test]
fn media_type_sanitize_and_file_name_edges() {
    assert_eq!(media_type_for("Shot.PNG"), "image/png");
    assert_eq!(media_type_for("a.JPEG"), "image/jpeg");
    assert_eq!(media_type_for("notes.md"), "text/plain");
    assert_eq!(media_type_for("archive.tar.gz"), "application/octet-stream");
    assert_eq!(media_type_for("no-extension"), "application/octet-stream");
    assert_eq!(media_type_for(".png"), "image/png");

    assert_eq!(sanitize_name("my file (1).png"), "my_file__1_.png");
    assert_eq!(sanitize_name("../etc/passwd"), ".._etc_passwd");
    assert_eq!(sanitize_name("caf\u{e9}.txt"), "caf_.txt");
    assert_eq!(sanitize_name(""), "");

    assert_eq!(file_name_of("/a/b/c.txt"), "c.txt");
    assert_eq!(file_name_of("c.txt"), "c.txt");
    assert_eq!(file_name_of("/a/b/"), "");
    assert_eq!(file_name_of(""), "");

    let value = json!({ "name": "x", "count": 3 });
    assert_eq!(str_field(&value, "name"), "x");
    assert_eq!(str_field(&value, "count"), "");
    assert_eq!(str_field(&value, "missing"), "");
    assert_eq!(str_field(&json!("text"), "name"), "");
}

#[test]
fn composer_key_and_active_target_follow_surface() {
    let mut koko = Koko::default();
    assert_eq!(koko.composer_key(), "project:free");
    koko.draft_project_id = Some("p1".to_string());
    assert_eq!(koko.composer_key(), "project:p1");
    koko.selected_id = Some("t1".to_string());
    assert_eq!(koko.composer_key(), "thread:t1");

    koko.composer.draft_target.model = Some("draft-model".to_string());
    koko.composer.target.model = Some("thread-model".to_string());
    assert_eq!(koko.active_target().model.as_deref(), Some("thread-model"));
    koko.selected_id = None;
    assert_eq!(koko.active_target().model.as_deref(), Some("draft-model"));
}

#[test]
fn restore_from_draft_clears_transient_state_and_counts_utf16() {
    let mut koko = Koko::default();
    koko.composer
        .drafts
        .insert("project:free".to_string(), draft("a\u{1f600}b", Vec::new()));
    koko.composer.dismissed_start = Some(3);
    koko.composer.recall_index = Some(1);
    let rev = koko.composer.restore_rev;
    koko.restore_from_draft();
    assert_eq!(koko.composer.restore_text, "a\u{1f600}b");
    // The emoji is a UTF-16 surrogate pair: a + pair + b = 4.
    assert_eq!(koko.composer.restore_caret, 4);
    assert_eq!(koko.composer.caret, 4);
    assert_eq!(koko.composer.restore_rev, rev + 1);
    assert_eq!(koko.composer.dismissed_start, None);
    assert_eq!(koko.composer.recall_index, None);

    let mut empty = Koko::default();
    empty.restore_from_draft();
    assert_eq!(empty.composer.restore_text, "");
    assert_eq!(empty.composer.restore_caret, 0);
}

#[test]
fn status_for_prefers_account_catalog_over_provider() {
    let mut koko = Koko::default();
    koko.composer.providers.push(ProviderStatus {
        kind: "codex".to_string(),
        display_name: "provider".to_string(),
        ..ProviderStatus::default()
    });
    koko.composer.catalogs.insert(
        "codex/work".to_string(),
        ProviderStatus {
            kind: "codex".to_string(),
            display_name: "catalog".to_string(),
            ..ProviderStatus::default()
        },
    );
    let work = ProviderInstance {
        kind: "codex".to_string(),
        instance: "work".to_string(),
    };
    assert_eq!(koko.status_for(&work).unwrap().display_name, "catalog");
    let other = ProviderInstance {
        kind: "codex".to_string(),
        instance: "personal".to_string(),
    };
    assert_eq!(koko.status_for(&other).unwrap().display_name, "provider");
    let unknown = ProviderInstance {
        kind: "nope".to_string(),
        instance: "default".to_string(),
    };
    assert!(koko.status_for(&unknown).is_none());
}

#[test]
fn pick_model_draft_recents_dedupe_cap_and_instance() {
    let mut koko = Koko::default();
    koko.composer
        .accounts
        .push(koko_protocol::composer::AccountSummary {
            provider: ProviderInstance {
                kind: "codex".to_string(),
                instance: "work".to_string(),
            },
            ..Default::default()
        });
    koko.composer.recents = (0..8).map(|i| format!("codex:m{i}")).collect();
    koko.composer.recents[3] = "codex:gpt-x".to_string();

    let frames = koko.pick_model("codex", "gpt-x");
    assert!(frames.is_empty(), "draft pick sends no frames");
    assert_eq!(koko.composer.draft_target.provider.instance, "work");
    assert_eq!(koko.composer.draft_target.model.as_deref(), Some("gpt-x"));
    assert_eq!(koko.composer.recents.len(), 8);
    assert_eq!(koko.composer.recents[0], "codex:gpt-x");
    assert_eq!(
        koko.composer
            .recents
            .iter()
            .filter(|r| *r == "codex:gpt-x")
            .count(),
        1
    );
    assert!(koko.composer.persist_dirty);

    // Empty model id means the agent default, and is not a recent.
    let recents = koko.composer.recents.clone();
    koko.pick_model("codex", "");
    assert_eq!(koko.composer.draft_target.model, None);
    assert_eq!(koko.composer.recents, recents);

    // Unknown kind falls back to the default instance.
    koko.pick_model("claude-code", "opus");
    assert_eq!(koko.composer.draft_target.provider.instance, "default");
}

#[test]
fn pick_effort_permission_and_favorite_on_draft() {
    let mut koko = Koko::default();
    koko.pick_effort("high");
    assert_eq!(koko.composer.draft_target.effort.as_deref(), Some("high"));
    koko.pick_effort("");
    assert_eq!(koko.composer.draft_target.effort, None);

    let frames = koko.pick_permission(PermissionMode::FullAccess);
    assert!(frames.is_empty());
    assert_eq!(koko.composer.draft_target.mode, PermissionMode::FullAccess);
    assert!(koko.composer.persist_dirty);

    koko.toggle_favorite("codex", "gpt-x");
    koko.toggle_favorite("claude-code", "gpt-x");
    assert_eq!(
        koko.composer.favorites,
        ["codex:gpt-x", "claude-code:gpt-x"]
    );
    koko.toggle_favorite("codex", "gpt-x");
    assert_eq!(koko.composer.favorites, ["claude-code:gpt-x"]);
}

#[test]
fn composer_state_round_trips_drafts_stash_and_target() {
    let mut koko = Koko::default();
    let mut with_quote = draft("hello", vec![attachment("image1", Some("a1"))]);
    with_quote.quotes.push(koko_core::composer::QuoteChip {
        id: "q1".to_string(),
        text: "quoted".to_string(),
        truncated: true,
        source_thread_id: "t0".to_string(),
        source_seq: 42,
        comment: "look".to_string(),
    });
    koko.composer
        .drafts
        .insert("thread:t1".to_string(), with_quote);
    // Whitespace-only drafts carry nothing and are not persisted.
    koko.composer
        .drafts
        .insert("project:free".to_string(), draft("   ", Vec::new()));
    koko.composer.stash =
        koko_core::composer::PromptStash::new(vec![koko_core::composer::StashEntry {
            id: "s1".to_string(),
            at: "2026-12-19T00:00:00Z".to_string(),
            text: "later".to_string(),
            attachments: vec![attachment("file1", None)],
            quotes: Vec::new(),
            refs: DraftRefs::default(),
            thread_id: Some("t1".to_string()),
            machine: String::new(),
        }]);
    koko.composer.favorites = vec!["codex:gpt-x".to_string()];
    koko.composer.recents = vec!["codex:gpt-x".to_string()];
    koko.composer.draft_target.provider = ProviderInstance {
        kind: "codex".to_string(),
        instance: "work".to_string(),
    };
    koko.composer.draft_target.model = Some("gpt-x".to_string());
    koko.composer.draft_target.effort = Some("high".to_string());
    koko.composer.draft_target.mode = PermissionMode::AcceptEdits;
    koko.composer.use_worktree = true;
    koko.composer.base_branch = Some("main".to_string());

    let text = koko.composer_state_json();
    let mut loaded = Koko::default();
    loaded.load_composer_state(&text);

    assert!(!loaded.composer.drafts.contains_key("project:free"));
    let restored = &loaded.composer.drafts["thread:t1"];
    assert_eq!(restored.text, "hello");
    assert_eq!(restored.attachments.len(), 1);
    assert_eq!(restored.attachments[0].asset_id.as_deref(), Some("a1"));
    assert_eq!(
        restored.attachments[0].state,
        koko_core::composer::AttachmentState::Ready
    );
    assert_eq!(restored.quotes.len(), 1);
    assert_eq!(restored.quotes[0].source_seq, 42);
    assert!(restored.quotes[0].truncated);

    let stash = loaded.composer.stash.entries();
    assert_eq!(stash.len(), 1);
    assert_eq!(stash[0].text, "later");
    assert_eq!(stash[0].thread_id.as_deref(), Some("t1"));
    // No asset id survived, so the stashed attachment is stale.
    assert_eq!(
        stash[0].attachments[0].state,
        koko_core::composer::AttachmentState::Stale
    );

    assert_eq!(loaded.composer.favorites, ["codex:gpt-x"]);
    assert_eq!(loaded.composer.recents, ["codex:gpt-x"]);
    assert_eq!(loaded.composer.draft_target.provider.kind, "codex");
    assert_eq!(loaded.composer.draft_target.provider.instance, "work");
    assert_eq!(loaded.composer.draft_target.model.as_deref(), Some("gpt-x"));
    assert_eq!(loaded.composer.draft_target.effort.as_deref(), Some("high"));
    assert_eq!(
        loaded.composer.draft_target.mode,
        PermissionMode::AcceptEdits
    );
    assert!(loaded.composer.use_worktree);
    assert_eq!(loaded.composer.base_branch.as_deref(), Some("main"));
}

#[test]
fn load_composer_state_tolerates_malformed_fields() {
    let mut koko = Koko::default();
    koko.composer.favorites = vec!["keep:me".to_string()];
    koko.load_composer_state("not json");
    assert_eq!(koko.composer.favorites, ["keep:me"], "bad JSON is a no-op");

    koko.load_composer_state(
        r#"{
            "drafts": {"thread:t1": {
                "text": 5,
                "attachments": [
                    {"label": "file1", "assetId": "", "size": -3},
                    {"label": "image1", "assetId": "a1", "size": 10}
                ],
                "quotes": [{"id": "q", "text": "hi", "sourceSeq": "x"}]
            }},
            "favorites": ["a:b", 3, null],
            "draftTarget": {"kind": "", "instance": "", "model": "", "effort": "", "mode": "bogus"}
        }"#,
    );
    let restored = &koko.composer.drafts["thread:t1"];
    assert_eq!(restored.text, "");
    // An empty asset id is no asset: stale, not ready.
    assert_eq!(restored.attachments[0].asset_id, None);
    assert_eq!(
        restored.attachments[0].state,
        koko_core::composer::AttachmentState::Stale
    );
    assert_eq!(restored.attachments[0].size, 0);
    assert_eq!(
        restored.attachments[1].state,
        koko_core::composer::AttachmentState::Ready
    );
    assert_eq!(restored.quotes[0].source_seq, 0);
    // Existing picks union with the file's (a pick made
    // while the read was in flight is newer than the file).
    assert_eq!(koko.composer.favorites, ["keep:me", "a:b"]);
    assert_eq!(koko.composer.draft_target.provider.kind, "claude-code");
    assert_eq!(koko.composer.draft_target.provider.instance, "default");
    assert_eq!(koko.composer.draft_target.model, None);
    assert_eq!(koko.composer.draft_target.effort, None);
    assert_eq!(koko.composer.draft_target.mode, PermissionMode::Supervised);
    assert!(!koko.composer.use_worktree);
    assert_eq!(koko.composer.base_branch, None);
}

#[test]
fn remove_attachment_only_cancels_its_own_drafts_jobs() {
    let mut koko = Koko::default();
    // Active surface is project:free; another draft reuses the
    // same label, as labels are per-draft.
    koko.composer.drafts.insert(
        "project:free".to_string(),
        draft("", vec![attachment("image1", None)]),
    );
    koko.composer.drafts.insert(
        "thread:t1".to_string(),
        draft("", vec![attachment("image1", None)]),
    );
    koko.composer
        .uploads
        .push_back(job("project:free", "image1", 0, ""));
    koko.composer
        .uploads
        .push_back(job("thread:t1", "image1", 0, ""));

    koko.remove_attachment("image1");
    assert!(koko.composer.drafts["project:free"].attachments.is_empty());
    assert_eq!(koko.composer.drafts["thread:t1"].attachments.len(), 1);
    assert_eq!(koko.composer.uploads.len(), 1);
    assert_eq!(koko.composer.uploads[0].key, "thread:t1");
    assert!(koko.composer.persist_dirty);
}

#[test]
fn reattach_missing_attachment_queues_nothing() {
    let mut koko = Koko::default();
    koko.reattach("image1", "/tmp/x.png", "x.png", 10, "image/png");
    assert!(koko.composer.uploads.is_empty());
    assert!(!koko.composer.persist_dirty);
}

#[test]
fn reattach_replaces_queued_job_and_resets_attachment() {
    let mut koko = Koko::default();
    let mut stale = attachment("image1", Some("old-asset"));
    stale.media_type = "image/png".to_string();
    koko.composer
        .drafts
        .insert("project:free".to_string(), draft("", vec![stale]));
    koko.composer
        .uploads
        .push_back(job("project:free", "image1", 1, ""));
    koko.composer
        .uploads
        .push_back(job("thread:t1", "image1", 0, ""));

    // Empty media keeps the attachment's known type.
    koko.reattach("image1", "/tmp/new pic.png", "new pic.png", 99, "");
    let restored = &koko.composer.drafts["project:free"].attachments[0];
    assert_eq!(restored.name, "new pic.png");
    assert_eq!(restored.size, 99);
    assert_eq!(restored.media_type, "image/png");
    assert_eq!(restored.asset_id, None);
    assert_eq!(
        restored.state,
        koko_core::composer::AttachmentState::Uploading
    );
    assert_eq!(
        restored.local_path.as_deref(),
        Some("app:/data/attachments/image1-1-new_pic.png")
    );
    // One fresh stage-0 job for this draft; the other draft's
    // same-label job is untouched.
    assert_eq!(koko.composer.uploads.len(), 2);
    let mine: Vec<_> = koko
        .composer
        .uploads
        .iter()
        .filter(|j| j.key == "project:free")
        .collect();
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].stage, 0);
    assert_eq!(mine[0].source, "/tmp/new pic.png");
}

#[test]
fn next_upload_drops_ghost_job_and_starts_the_next() {
    let mut koko = Koko::default();
    // Stage-1 job whose attachment was removed while queued,
    // ahead of a real stage-0 job.
    koko.composer
        .uploads
        .push_back(job("project:free", "image1", 1, ""));
    koko.composer
        .uploads
        .push_back(job("project:free", "file1", 0, ""));
    let request = koko.next_upload_request();
    assert!(request.is_some(), "the live job behind the ghost starts");
    assert!(koko.composer.uploads.is_empty());
    let in_flight = koko.composer.upload_in_flight.as_ref().unwrap();
    assert_eq!(in_flight.label, "file1");
    assert_eq!(in_flight.stage, 0);

    // While one upload is in flight, nothing else starts.
    koko.composer
        .uploads
        .push_back(job("project:free", "file2", 0, ""));
    assert!(koko.next_upload_request().is_none());
    assert_eq!(koko.composer.uploads.len(), 1);
}

#[test]
fn fold_upload_without_in_flight_is_a_no_op() {
    let mut koko = Koko::default();
    assert!(koko.fold_upload(Outcome::Storage(b"{}".to_vec())).is_none());
    assert!(!koko.composer.persist_dirty);
}

#[test]
fn fold_upload_copy_failure_marks_attachment_failed() {
    let mut koko = Koko::default();
    koko.composer.drafts.insert(
        "project:free".to_string(),
        draft("", vec![attachment("file1", None)]),
    );
    koko.composer.upload_in_flight = Some(job("project:free", "file1", 0, ""));
    assert!(
        koko.fold_upload(Outcome::Storage(b"not json".to_vec()))
            .is_none()
    );
    assert_eq!(
        koko.composer.drafts["project:free"].attachments[0].state,
        koko_core::composer::AttachmentState::Failed("Couldn't read that file.".to_string())
    );
    assert!(koko.composer.uploads.is_empty());
}

#[test]
fn fold_upload_copy_success_advances_to_upload_stage() {
    let mut koko = Koko::default();
    koko.composer.drafts.insert(
        "project:free".to_string(),
        draft("", vec![attachment("file1", None)]),
    );
    koko.composer.upload_in_flight = Some(job("project:free", "file1", 0, ""));
    // The stage-1 start depends on endpoint resolution, which a
    // test host may or may not have; either way exactly one
    // stage-1 job survives (queued or in flight), never zero.
    let _ = koko.fold_upload(Outcome::Storage(b"{}".to_vec()));
    let stage_one = koko
        .composer
        .uploads
        .iter()
        .chain(koko.composer.upload_in_flight.iter())
        .filter(|j| j.stage == 1 && j.label == "file1")
        .count();
    assert_eq!(stage_one, 1);
    assert_ne!(
        koko.composer.drafts["project:free"].attachments[0].state,
        koko_core::composer::AttachmentState::Failed("Couldn't read that file.".to_string())
    );
}

#[test]
fn fold_upload_pasted_text_failure_reinserts_at_caret() {
    let mut koko = Koko::default();
    koko.composer.drafts.insert(
        "project:free".to_string(),
        draft("\u{1f600}x", vec![attachment("file1", None)]),
    );
    // Caret just after the emoji (2 UTF-16 units).
    koko.composer.caret = 2;
    koko.composer.upload_in_flight = Some(job("project:free", "file1", 1, "PASTE"));
    let _ = koko.fold_upload(Outcome::Storage(b"not json".to_vec()));
    let restored = &koko.composer.drafts["project:free"];
    assert_eq!(restored.text, "\u{1f600}PASTEx");
    assert!(restored.attachments.is_empty());
    assert_eq!(koko.composer.restore_text, "\u{1f600}PASTEx");
    assert_eq!(koko.composer.restore_caret, 2 + 5);
}

#[test]
fn fold_upload_pasted_text_removed_in_flight_stays_removed() {
    let mut koko = Koko::default();
    koko.composer
        .drafts
        .insert("project:free".to_string(), draft("keep", Vec::new()));
    koko.composer.upload_in_flight = Some(job("project:free", "file1", 1, "PASTE"));
    let _ = koko.fold_upload(Outcome::Storage(b"not json".to_vec()));
    assert_eq!(koko.composer.drafts["project:free"].text, "keep");
}

#[test]
fn recall_walks_history_and_restores_saved_draft_whole() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.composer.drafts.insert(
        "thread:t1".to_string(),
        draft("wip", vec![attachment("image1", Some("a1"))]),
    );
    koko.pending_sends
        .add(pending("m1", "t1", "first", PendingState::Sending));
    koko.pending_sends
        .add(pending("m2", "t1", "second", PendingState::Sending));
    // A failed send is not history, and another thread's sends
    // are not this thread's history.
    koko.pending_sends.add(pending(
        "m3",
        "t1",
        "failed",
        PendingState::Failed {
            message: "boom".to_string(),
        },
    ));
    koko.pending_sends
        .add(pending("m4", "t2", "elsewhere", PendingState::Sending));

    // Newer with no recall open is a no-op.
    koko.recall(RecallDirection::Newer);
    assert_eq!(koko.composer.drafts["thread:t1"].text, "wip");

    koko.recall(RecallDirection::Older);
    assert_eq!(koko.composer.drafts["thread:t1"].text, "second");
    assert_eq!(koko.composer.restore_caret, 0);
    koko.recall(RecallDirection::Older);
    assert_eq!(koko.composer.drafts["thread:t1"].text, "first");
    // Clamped at the oldest entry.
    koko.recall(RecallDirection::Older);
    assert_eq!(koko.composer.drafts["thread:t1"].text, "first");
    koko.recall(RecallDirection::Newer);
    assert_eq!(koko.composer.drafts["thread:t1"].text, "second");
    assert_eq!(koko.composer.restore_caret, 6);

    // Stepping past the newest entry restores the saved draft
    // with its attachment, not just its text.
    koko.recall(RecallDirection::Newer);
    let restored = &koko.composer.drafts["thread:t1"];
    assert_eq!(restored.text, "wip");
    assert_eq!(restored.attachments.len(), 1);
    assert_eq!(restored.attachments[0].label, "image1");
    assert_eq!(koko.composer.recall_index, None);
    assert!(koko.composer.recall_saved.is_none());
}

#[test]
fn recall_with_shrunken_history_clamps_instead_of_panicking() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.pending_sends
        .add(pending("m1", "t1", "only", PendingState::Sending));
    // Cursor left over from a longer history.
    koko.composer.recall_index = Some(9);
    koko.composer.recall_saved = Some((draft("saved", Vec::new()), DraftRefs::default()));
    koko.recall(RecallDirection::Newer);
    assert_eq!(koko.composer.drafts["thread:t1"].text, "saved");
    assert_eq!(koko.composer.recall_index, None);
}

#[test]
fn recall_without_history_is_a_no_op() {
    let mut koko = Koko::default();
    koko.composer
        .drafts
        .insert("project:free".to_string(), draft("wip", Vec::new()));
    let rev = koko.composer.restore_rev;
    koko.recall(RecallDirection::Older);
    assert_eq!(koko.composer.drafts["project:free"].text, "wip");
    assert_eq!(koko.composer.restore_rev, rev);
    assert_eq!(koko.composer.recall_index, None);
}

fn queued(id: &str, text: &str) -> QueuedMessage {
    QueuedMessage {
        id: id.to_string(),
        thread_id: "t1".to_string(),
        message: UserMessage {
            parts: vec![ContentPart::Text {
                text: text.to_string(),
            }],
        },
    }
}

fn live_koko() -> Koko {
    let mut koko = Koko::default();
    koko.link.on_open();
    for frame in [
        json!({"id": 1, "result": {
            "version": "0.1.6", "protocol_version": 1,
            "environment_id": "env-1", "hostname": "box", "os": "linux",
            "arch": "x86_64", "data_dir": "/tmp/k", "scopes": [],
            "started_at": "2026-12-09T00:00:00Z",
            "machine_id": "env-1", "features": []
        }}),
        json!({"id": 2, "result": {"projects": []}}),
        json!({"id": 3, "result": {"threads": [], "head_seq": 5}}),
        json!({"id": 4, "result": {
            "subscription_id": "s1", "head_seq": 5, "replay_ready": true
        }}),
        json!({"method": "events.ready", "params": {
            "subscription_id": "s1", "head_seq": 5
        }}),
    ] {
        koko.link.on_frame(&frame.to_string());
    }
    assert!(koko.link.is_live());
    koko
}

#[test]
fn queue_remove_without_selected_thread_names_the_rows_thread() {
    let mut koko = live_koko();
    koko.composer.queue.items = vec![queued("q1", "one"), queued("q2", "two")];
    koko.composer.queue.editing = Some("q1".to_string());
    let frames = koko.queue_remove("q1");
    assert_eq!(frames.len(), 1, "daemon frame names the row's thread");
    assert_eq!(koko.composer.queue.items.len(), 1);
    assert_eq!(koko.composer.queue.items[0].id, "q2");
    assert_eq!(koko.composer.queue.editing, None);
}

#[test]
fn queue_edit_unknown_id_is_a_no_op_and_known_id_loads_draft() {
    let mut koko = Koko {
        selected_id: Some("t1".to_string()),
        ..Koko::default()
    };
    koko.composer.queue.items = vec![queued("q1", "queued text")];
    let rev = koko.composer.restore_rev;
    koko.queue_edit("missing");
    assert_eq!(koko.composer.restore_rev, rev);
    assert_eq!(koko.composer.queue.editing, None);

    koko.queue_edit("q1");
    assert_eq!(koko.composer.queue.editing.as_deref(), Some("q1"));
    assert_eq!(koko.composer.drafts["thread:t1"].text, "queued text");
    assert_eq!(koko.composer.restore_text, "queued text");
    assert_eq!(koko.composer.restore_caret, 11);
    // Editing loads the draft; the queue item stays until sent.
    assert_eq!(koko.composer.queue.items.len(), 1);
}

#[test]
fn edit_send_unknown_id_is_a_no_op_and_known_id_restores_draft() {
    let mut koko = Koko::default();
    koko.pending_sends.add(pending(
        "m1",
        "t1",
        "send me again",
        PendingState::Failed {
            message: "boom".to_string(),
        },
    ));
    let rev = koko.composer.restore_rev;
    koko.edit_send("missing");
    assert_eq!(koko.composer.restore_rev, rev);
    assert!(koko.pending_sends.get("m1").is_some());

    koko.edit_send("m1");
    assert!(koko.pending_sends.get("m1").is_none());
    // Restores into its own thread's draft, not the open
    // (draft) surface, and does not repaint that editor.
    assert_eq!(koko.composer.drafts["thread:t1"].text, "send me again");
    assert_eq!(koko.composer.restore_rev, rev);
    assert!(koko.composer.persist_dirty);
}

#[test]
fn branches_value_marks_base_over_current() {
    use crate::shapes::ContractValue;
    let mut koko = Koko::default();
    let branch = |name: &str| BranchInfo {
        name: name.to_string(),
        ..Default::default()
    };
    koko.composer.branches = vec![branch("main"), branch("feature")];
    koko.composer.branch_current = "main".to_string();
    let rows = Vec::<shapes::BranchRow>::from_value(&koko.branches_value()).unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| (r.name.as_str(), r.current))
            .collect::<Vec<_>>(),
        vec![("main", true), ("feature", false)]
    );
    // A chosen base wins over the checkout's current branch.
    koko.composer.base_branch = Some("feature".to_string());
    let rows = Vec::<shapes::BranchRow>::from_value(&koko.branches_value()).unwrap();
    assert_eq!(
        rows.iter().map(|r| r.current).collect::<Vec<_>>(),
        vec![false, true]
    );
}

#[test]
fn permissions_value_pending_and_unsupported_modes() {
    use crate::shapes::ContractValue;
    let mut koko = Koko::default();
    koko.composer.draft_target.mode = PermissionMode::Supervised;
    koko.composer.draft_target.pending_mode = Some(PermissionMode::Auto);
    koko.composer.providers = vec![ProviderStatus {
        kind: koko.composer.draft_target.provider.kind.clone(),
        supported_permission_modes: vec![PermissionMode::Supervised, PermissionMode::Auto],
        ..Default::default()
    }];
    let rows = Vec::<shapes::PermissionRow>::from_value(&koko.permissions_value()).unwrap();
    assert_eq!(rows.len(), 4);
    let by_mode = |mode: &str| rows.iter().find(|r| r.mode == mode).unwrap();
    assert!(by_mode("supervised").selected);
    assert!(!by_mode("supervised").disabled);
    assert!(
        by_mode("supervised")
            .detail
            .contains("pick to cancel the pending change"),
        "{}",
        by_mode("supervised").detail
    );
    assert!(
        by_mode("auto")
            .detail
            .contains("applies when this turn ends"),
        "{}",
        by_mode("auto").detail
    );
    // Modes the provider cannot honor render disabled, not hidden.
    assert!(by_mode("full-access").disabled);
}

#[test]
fn queue_and_quote_rows_carry_editing_and_preview() {
    use crate::shapes::ContractValue;
    let mut koko = Koko::default();
    koko.composer.queue.items = vec![queued("q1", "one"), queued("q2", "two")];
    koko.composer.queue.editing = Some("q2".to_string());
    let rows = Vec::<shapes::QueueRow>::from_value(&koko.queue_value()).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].text, "one");
    assert!(!rows[0].editing);
    assert!(rows[1].editing);

    let mut draft = draft("hi", Vec::new());
    draft.quotes = vec![
        koko_core::composer::QuoteChip::new(
            "c1".to_string(),
            "\n  quoted line\nsecond",
            "t1".to_string(),
            7,
        )
        .unwrap(),
    ];
    koko.composer.drafts.insert(koko.composer_key(), draft);
    let rows = Vec::<shapes::QuoteRow>::from_value(&koko.quotes_value()).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].key, "quote-0");
    assert_eq!(rows[0].preview, "quoted line");
}

#[test]
fn context_rows_cache_context_and_limit_reset() {
    use crate::shapes::ContractValue;
    use koko_protocol::composer::{ContextUsage, PromptCache, UsageLimit};
    let mut koko = Koko::default();
    // No usage yet: only the compaction note.
    let rows = Vec::<shapes::ContextRow>::from_value(&koko.context_rows_value()).unwrap();
    assert_eq!(rows.len(), 1);
    assert!(!rows[0].has_percent);

    koko.composer.usage.prompt_cache = Some(PromptCache {
        ttl_seconds: Some(300),
        estimated: true,
        ..Default::default()
    });
    koko.composer.usage.context = Some(ContextUsage {
        used_tokens: 50_000,
        window_tokens: 200_000,
    });
    koko.composer.usage.limits = vec![UsageLimit {
        name: "Weekly".to_string(),
        used_percent: 42.6,
        // Unix seconds (2026-01-01T00:00:00Z), as the daemon
        // sends it; the label is a UTC wall time.
        resets_at: Some(1_767_225_600),
        ..Default::default()
    }];
    let rows = Vec::<shapes::ContextRow>::from_value(&koko.context_rows_value()).unwrap();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].label, "Prompt cache warm");
    assert_eq!(rows[0].value, "estimated");
    assert_eq!(rows[1].label, "Context");
    assert_eq!(rows[1].value, "50k of 200k tokens");
    assert_eq!(rows[1].percent, 25.0);
    assert_eq!(rows[2].label, "Weekly");
    assert_eq!(rows[2].value, "resets 00:00");
    assert_eq!(rows[2].percent, 43.0);
    // Keys stay unique per row for the contract list.
    let keys: std::collections::HashSet<&str> = rows.iter().map(|r| r.key.as_str()).collect();
    assert_eq!(keys.len(), rows.len());
}

#[test]
fn completion_empty_copy_by_trigger_and_loading() {
    let mut koko = Koko::default();
    assert_eq!(koko.completion_empty(), "");
    let trigger = |kind: TriggerKind, at_filter: Option<AtFilter>| Trigger {
        kind,
        start_utf16: 0,
        query: "zzz".to_string(),
        at_filter,
        skills_only: false,
    };
    koko.composer.trigger = Some(trigger(TriggerKind::Skill, None));
    assert_eq!(koko.completion_empty(), "No matching skills");
    koko.composer.skills_loading = true;
    assert_eq!(koko.completion_empty(), "Loading agent skills…");
    koko.composer.skills_loading = false;

    koko.composer.trigger = Some(trigger(TriggerKind::Command, None));
    assert_eq!(koko.completion_empty(), "No matching commands");

    koko.composer.trigger = Some(trigger(TriggerKind::Mention, Some(AtFilter::Files)));
    assert_eq!(koko.completion_empty(), "No matching files");
    koko.composer.at_filter = Some(AtFilter::Threads);
    assert_eq!(koko.completion_empty(), "No matching threads");
    koko.composer.files_loading = true;
    assert_eq!(koko.completion_empty(), "Searching…");
}

#[test]
fn candidate_maps_free_chat_and_untitled() {
    let koko = Koko {
        projects: vec![
            serde_json::from_value(json!({
                "id": "p1", "name": "Alpha"
            }))
            .unwrap(),
        ],
        ..Default::default()
    };
    let thread = |id: &str, project: &str, title: &str| {
        serde_json::from_value::<koko_protocol::model::ThreadSummary>(json!({
            "id": id, "project_id": project, "title": title,
            "status": "idle", "latest_reply_preview": "last words"
        }))
        .unwrap()
    };
    let in_project = koko.candidate(&thread("t1", "p1", ""));
    assert_eq!(in_project.title, "Untitled");
    assert_eq!(in_project.snippet, "last words");
    assert_eq!(in_project.project_id.as_deref(), Some("p1"));
    assert_eq!(in_project.project_name, "Alpha");

    let free = koko.candidate(&thread(
        "t2",
        koko_protocol::model::FREE_CHAT_PROJECT_ID,
        "Chat",
    ));
    assert_eq!(free.project_id, None);
    assert_eq!(free.project_name, "Free chat");
}

#[test]
fn active_target_falls_back_to_thread_provider_when_blank() {
    let mut koko = Koko::default();
    koko.threads.push(
        serde_json::from_value(json!({
            "id": "t1", "project_id": "p1", "title": "Chat",
            "status": "idle",
            "provider": {"kind": "claude-code", "instance": "default"}
        }))
        .unwrap(),
    );
    koko.selected_id = Some("t1".to_string());
    // Blank target state (fetch not landed): the chip still
    // names the thread's provider instead of blanking.
    assert_eq!(koko.active_target().provider.kind, "claude-code");
    assert_eq!(koko.model_label(), "Claude Code");
    // A landed target wins over the thread row.
    koko.composer.target.provider.kind = "codex".to_string();
    assert_eq!(koko.active_target().provider.kind, "codex");
}

#[test]
fn model_label_falls_back_to_model_then_provider() {
    let mut koko = Koko::default();
    koko.composer.draft_target.provider.kind = "claude-code".to_string();
    koko.composer.draft_target.model = None;
    assert_eq!(koko.model_label(), "Claude Code");
    koko.composer.draft_target.model = Some("custom-model".to_string());
    assert_eq!(koko.model_label(), "custom-model");
}

fn provider_with_models(kind: &str, models: &[&str]) -> ProviderStatus {
    ProviderStatus {
        kind: kind.to_string(),
        models: models
            .iter()
            .map(|id| koko_protocol::composer::ProviderModel {
                id: (*id).to_string(),
                ..Default::default()
            })
            .collect(),
        ..ProviderStatus::default()
    }
}

fn model_rows(koko: &Koko) -> Vec<shapes::ModelRow> {
    let Value::List(rows) = koko.models_value() else {
        panic!("models_value is a list");
    };
    rows.iter()
        .map(|row| shapes::ModelRow::from_value(row).expect("ModelRow"))
        .collect()
}

#[test]
fn models_value_sections_favorites_recents_and_stale_entries() {
    let mut koko = Koko::default();
    koko.composer.providers = vec![
        provider_with_models("codex", &["gpt-x", "gpt-y", "gpt-z"]),
        provider_with_models("claude-code", &["opus"]),
    ];
    koko.composer.draft_target.provider.kind = "codex".to_string();
    koko.composer.draft_target.model = Some("gpt-y".to_string());
    // Stale favorite/recent (model gone) and another agent's
    // entries never render; live ones keep their order.
    koko.composer.favorites = vec![
        "codex:gone".to_string(),
        "codex:gpt-z".to_string(),
        "claude-code:opus".to_string(),
    ];
    koko.composer.recents = vec!["codex:gpt-x".to_string(), "codex:gone".to_string()];

    let rows = model_rows(&koko);
    let keys: Vec<&str> = rows.iter().map(|row| row.key.as_str()).collect();
    assert_eq!(
        keys,
        [
            "agent-codex",
            "agent-claude-code",
            "model-default",
            "model-Favorites-gpt-z",
            "model-Recent-gpt-x",
            "model--gpt-x",
            "model--gpt-y",
            "model--gpt-z",
        ]
    );
    assert!(rows[0].selected, "target agent selected");
    assert!(!rows[1].selected);
    assert!(!rows[2].selected, "a model is picked, not the default");
    // First row of each named section carries the header flag;
    // the main catalog list is unheaded in the reference.
    assert!(rows[3].first_in_section && rows[3].favorite);
    assert!(rows[4].first_in_section && !rows[4].favorite);
    assert!(!rows[5].first_in_section && rows[5].section.is_empty());
    assert!(!rows[6].first_in_section && rows[6].selected);
    // Shortcuts number across sections in render order.
    assert_eq!(rows[3].shortcut, "Ctrl 1");
    assert_eq!(rows[4].shortcut, "Ctrl 2");
    assert_eq!(rows[5].shortcut, "Ctrl 3");
    assert!(
        rows.iter()
            .all(|row| row.provider_kind == "codex" || row.kind == "agent")
    );
}

#[test]
fn models_value_cap_more_row_and_search_truncation() {
    let mut koko = Koko::default();
    let ids: Vec<String> = (0..200).map(|i| format!("model-{i:03}")).collect();
    let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
    koko.composer.providers = vec![provider_with_models("codex", &refs)];
    koko.composer.draft_target.provider.kind = "codex".to_string();
    koko.composer.draft_target.model = None;

    // Default cap floors at 12 even when model_cap is 0.
    let rows = model_rows(&koko);
    let models = rows
        .iter()
        .filter(|row| row.section.is_empty() && row.kind != "agent" && row.kind != "default");
    assert_eq!(models.count(), 13, "12 models + the more row");
    let more = rows.last().expect("more row");
    assert_eq!(more.kind, "more");
    assert_eq!(more.title, "Show 188 more");
    assert!(rows[1].selected, "no model picked: default selected");
    // Only the first nine models carry a Ctrl shortcut.
    let shortcuts: Vec<&str> = rows
        .iter()
        .map(|row| row.shortcut.as_str())
        .filter(|shortcut| !shortcut.is_empty())
        .collect();
    assert_eq!(shortcuts.len(), 9);
    assert_eq!(shortcuts[8], "Ctrl 9");

    koko.composer.model_cap = 500;
    let rows = model_rows(&koko);
    assert_eq!(rows.iter().filter(|row| row.kind == "model").count(), 200);
    assert!(!rows.iter().any(|row| row.kind == "more"));

    // Search truncates at 150 matches, reports the true total,
    // and always offers the trimmed text as a custom id.
    koko.composer.model_search = "  MODEL- ".to_string();
    let rows = model_rows(&koko);
    assert_eq!(rows.iter().filter(|row| row.kind == "model").count(), 150);
    let showing = rows.iter().find(|row| row.kind == "info").expect("info");
    assert_eq!(showing.title, "Showing 150 of 200");
    let custom = rows.last().expect("custom row");
    assert_eq!(custom.kind, "custom");
    assert_eq!(custom.model_id, "MODEL-");
    assert_eq!(custom.title, "MODEL-");
    assert_eq!(custom.detail, "Use as model ID");

    // No match at all: just the custom row past the agent rows.
    koko.composer.model_search = "caf\u{e9}-only".to_string();
    let rows = model_rows(&koko);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].kind, "custom");
    assert_eq!(rows[1].model_id, "caf\u{e9}-only");
}

#[test]
fn models_value_stale_agent_pick_falls_back_to_target() {
    let mut koko = Koko::default();
    koko.composer.providers = vec![provider_with_models("codex", &["gpt-x"])];
    koko.composer.draft_target.provider.kind = "codex".to_string();
    koko.composer.draft_target.model = Some("gpt-x".to_string());
    // The picked agent vanished from the provider list: rows
    // must not render the target catalog under the dead kind.
    koko.composer.model_agent = "removed-agent".to_string();
    let rows = model_rows(&koko);
    assert!(rows.iter().all(|row| row.provider_kind == "codex"));
    assert!(rows[0].selected);
    assert!(
        rows.iter()
            .any(|row| row.model_id == "gpt-x" && row.selected)
    );

    // No providers at all: no rows, no panic.
    koko.composer.providers.clear();
    assert!(model_rows(&koko).is_empty());
}

#[test]
fn model_search_placeholder_names_browsed_agent() {
    let mut koko = Koko::default();
    koko.composer.providers = vec![
        ProviderStatus {
            display_name: "Codex".to_string(),
            ..provider_with_models("codex", &["gpt-x"])
        },
        ProviderStatus {
            display_name: "Claude Code".to_string(),
            ..provider_with_models("claude-code", &["opus"])
        },
    ];
    koko.composer.draft_target.provider.kind = "codex".to_string();
    assert_eq!(koko.model_search_placeholder(), "Search Codex models");
    // Browsing another agent renames the search, not the target.
    koko.composer.model_agent = "claude-code".to_string();
    assert_eq!(koko.model_search_placeholder(), "Search Claude Code models");
    // A stale browsed agent falls back to the target's label.
    koko.composer.model_agent = "removed-agent".to_string();
    assert_eq!(koko.model_search_placeholder(), "Search Codex models");
    // Offline refresh sends nothing and marks nothing requested,
    // so a later ensure can still fetch the catalog.
    assert!(koko.refresh_model_catalog().is_empty());
    assert!(koko.composer.catalog_requested.is_empty());
}

#[test]
fn add_attachment_refuses_queued_source_path_and_oversize() {
    let store = Store::default();
    let mut koko = Koko::default();
    koko.add_attachment(&store, "/tmp/pic.png", "pic.png", 0, "");
    let draft = koko.draft().expect("draft");
    assert_eq!(draft.attachments.len(), 1);
    assert_eq!(draft.attachments[0].media_type, "image/png");
    assert_eq!(koko.composer.uploads.len(), 1);

    // Same source again while queued, size still unknown (0):
    // refused by path, not added as a second upload.
    koko.add_attachment(&store, "/tmp/pic.png", "pic.png", 0, "");
    assert_eq!(koko.draft().expect("draft").attachments.len(), 1);
    assert_eq!(koko.composer.uploads.len(), 1);
    assert_eq!(koko.composer.feedback, "That file is already attached.");

    // A different path with the same name and a known size is
    // still a duplicate by name+size once size is known.
    koko.add_attachment(&store, "/other/pic.png", "pic.png", 42, "");
    assert_eq!(koko.draft().expect("draft").attachments.len(), 2);
    koko.add_attachment(&store, "/elsewhere/pic.png", "pic.png", 42, "");
    assert_eq!(koko.draft().expect("draft").attachments.len(), 2);

    // Oversize is refused by budget and queues nothing.
    let uploads = koko.composer.uploads.len();
    koko.add_attachment(&store, "/tmp/huge.bin", "huge.bin", u64::MAX, "");
    assert_eq!(koko.draft().expect("draft").attachments.len(), 2);
    assert_eq!(koko.composer.uploads.len(), uploads);
    assert!(!koko.composer.feedback.is_empty());
}

#[test]
fn paste_large_threshold_and_budget_refusal() {
    let store = Store::default();
    let mut koko = Koko::default();
    // One byte under the threshold stays inline: no attachment.
    koko.paste_large(&store, &"x".repeat(LARGE_PASTE_BYTES - 1));
    assert!(koko.draft().is_none() || koko.draft().unwrap().attachments.is_empty());
    assert!(koko.composer.uploads.is_empty());

    // Exactly at the threshold it becomes a pasted-text file;
    // multibyte text counts bytes, not chars.
    let text = "\u{e9}".repeat(LARGE_PASTE_BYTES / 2);
    assert_eq!(text.len(), LARGE_PASTE_BYTES);
    koko.paste_large(&store, &text);
    let draft = koko.draft().expect("draft");
    assert_eq!(draft.attachments.len(), 1);
    assert_eq!(draft.attachments[0].name, "pasted-text.txt");
    assert_eq!(draft.attachments[0].size, LARGE_PASTE_BYTES as u64);
    assert_eq!(koko.composer.uploads.len(), 1);
    assert_eq!(koko.composer.uploads[0].stage, 2);
    assert_eq!(koko.composer.feedback, "Pasted as a file attachment.");
}

#[test]
fn upload_assets_url_keeps_ws_mount_prefix() {
    // A daemon mounted under a `/ws` prefix serves assets
    // under it too; stripping every trailing `/ws` posted
    // uploads to the host root instead.
    let mut koko = Koko {
        endpoint: Some(crate::Endpoint {
            ws_url: "ws://host.example/ws/ws".to_string(),
            token: "tok".to_string(),
        }),
        ..Koko::default()
    };
    koko.composer.drafts.insert(
        "project:free".to_string(),
        draft("", vec![attachment("file1", None)]),
    );
    koko.composer
        .uploads
        .push_back(job("project:free", "file1", 1, ""));
    let request = koko.next_upload_request().expect("upload starts");
    assert_eq!(request.url, "http://host.example/ws/assets");
    assert_eq!(
        koko.composer.upload_in_flight.as_ref().unwrap().label,
        "file1"
    );
}
