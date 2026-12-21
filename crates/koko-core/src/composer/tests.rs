use koko_protocol::composer::{
    ContextUsage, PermissionMode, PromptCache, ProviderCommand, ProviderUsage, SkillInfo,
    SkillScope, UsageLimit,
};
use koko_protocol::transcript::ContentPart;

use super::*;

fn skill(name: &str, path: &str) -> SkillInfo {
    SkillInfo {
        name: name.to_string(),
        display_name: None,
        description: Some(format!("{name} description")),
        path: path.to_string(),
        scope: SkillScope::User,
        enabled: true,
        home: None,
        plugin: None,
    }
}

fn attachment(label: &str, asset: &str) -> DraftAttachment {
    DraftAttachment {
        label: label.to_string(),
        asset_id: Some(asset.to_string()),
        name: format!("{label}.png"),
        media_type: "image/png".to_string(),
        size: 10,
        state: AttachmentState::Ready,
        local_path: None,
        content_hash: String::new(),
    }
}

#[test]
fn uuid_shapes() {
    let v7 = uuid_v7(0x018f_0000_0000, [0xab; 10]);
    assert_eq!(v7.len(), 36);
    assert_eq!(&v7[14..15], "7");
    assert!(v7.starts_with("018f0000-0000-7"));
    let v4 = uuid_v4([0xcd; 16]);
    assert_eq!(&v4[14..15], "4");
    assert!(is_nil_uuid("00000000-0000-0000-0000-000000000000"));
    assert!(!is_nil_uuid(&v4));
}

#[test]
fn attachment_chip_kinds() {
    let mut pasted_text = attachment("file1", "asset-1");
    pasted_text.name = "pasted-text.txt".to_string();
    pasted_text.media_type = "text/plain".to_string();
    assert_eq!(pasted_text.kind(), AttachmentKind::PastedText);
    assert_eq!(pasted_text.chip_title(), "Pasted text");

    let mut pasted_image = attachment("image1", "asset-2");
    pasted_image.name = "pasted-image.png".to_string();
    assert_eq!(pasted_image.kind(), AttachmentKind::PastedImage);
    assert_eq!(pasted_image.chip_title(), "Pasted image");

    let image = attachment("image2", "asset-3");
    assert_eq!(image.kind(), AttachmentKind::Image);
    assert_eq!(image.chip_title(), "image2.png");

    // A real file that happens to share the synthetic name but
    // not the media type stays a file chip under its own name.
    let mut impostor = attachment("file2", "asset-4");
    impostor.name = "pasted-text.txt".to_string();
    impostor.media_type = "application/octet-stream".to_string();
    assert_eq!(impostor.kind(), AttachmentKind::File);
    assert_eq!(impostor.chip_title(), "pasted-text.txt");
}

#[test]
fn assembly_places_parts() {
    let mut draft = ComposerDraft {
        text: "Fix @src/checkout.rs with $review and @image1 please".to_string(),
        attachments: vec![attachment("image1", "asset-1")],
        quotes: vec![],
    };
    let mut refs = DraftRefs::default();
    refs.file_paths.insert("src/checkout.rs".to_string());
    let skills = vec![skill("review", "/skills/review/SKILL.md")];
    let parts = assemble_parts(&draft, &refs, &skills);
    assert_eq!(parts.len(), 7);
    assert!(matches!(&parts[0], ContentPart::Text { text } if text == "Fix "));
    assert!(matches!(&parts[1], ContentPart::FileMention { path } if path == "src/checkout.rs"));
    assert!(matches!(&parts[2], ContentPart::Text { text } if text == " with "));
    assert!(matches!(&parts[3], ContentPart::Skill { name, .. } if name == "review"));
    assert!(matches!(&parts[4], ContentPart::Text { text } if text == " and @image1"));
    assert!(matches!(&parts[5], ContentPart::Attachment { asset_id, .. } if asset_id == "asset-1"));
    assert!(matches!(&parts[6], ContentPart::Text { text } if text == " please"));
    // Unpicked @path stays text; unmentioned attachment appends.
    draft.text = "see @other.rs".to_string();
    let parts = assemble_parts(&draft, &DraftRefs::default(), &[]);
    assert!(matches!(&parts[0], ContentPart::Text { text } if text == "see @other.rs"));
    assert!(matches!(&parts[1], ContentPart::Attachment { .. }));
}

#[test]
fn ambiguous_tokens_stay_text() {
    let draft = ComposerDraft {
        text: "see @\"Same\" now".to_string(),
        ..Default::default()
    };
    let mut refs = DraftRefs::default();
    refs.thread_refs.push(ThreadRef {
        token: "@\"Same\"".to_string(),
        thread_id: "t1".to_string(),
        title: "Same".to_string(),
        project_id: None,
    });
    refs.thread_refs.push(ThreadRef {
        token: "@\"Same\"".to_string(),
        thread_id: "t2".to_string(),
        title: "Same".to_string(),
        project_id: None,
    });
    let parts = assemble_parts(&draft, &refs, &[]);
    assert_eq!(parts.len(), 1);
    assert!(matches!(&parts[0], ContentPart::Text { .. }));
}

#[test]
fn slash_skills_convert_but_paths_do_not() {
    let skills = vec![skill("review", "/skills/review/SKILL.md")];
    let parts = convert_typed_slash_skills(
        vec![ContentPart::Text {
            text: "run /review on /src/app.ts".to_string(),
        }],
        &skills,
    );
    assert_eq!(parts.len(), 3);
    assert!(matches!(&parts[1], ContentPart::Skill { name, .. } if name == "review"));
    assert!(matches!(&parts[2], ContentPart::Text { text } if text == " on /src/app.ts"));
    assert!(has_typed_slash_candidate("run /review"));
    assert!(!has_typed_slash_candidate("open /src/app.ts"));
}

#[test]
fn triggers_detect() {
    let t = detect_trigger("look at @src/che", 16).unwrap();
    assert_eq!(t.kind, TriggerKind::Mention);
    assert_eq!(t.query, "src/che");
    assert_eq!(t.start_utf16, 8);
    assert!(detect_trigger("mail a@b.com", 12).is_none());
    let t = detect_trigger("/skill:rev", 10).unwrap();
    assert!(t.skills_only);
    assert_eq!(t.query, "rev");
    let t = detect_trigger("use $re", 7).unwrap();
    assert_eq!(t.kind, TriggerKind::Skill);
    assert!(detect_trigger("price $5", 8).is_none());
    let t = detect_trigger("@file:src", 9).unwrap();
    assert_eq!(t.at_filter, Some(AtFilter::Files));
    assert_eq!(t.query, "src");
}

#[test]
fn insert_and_remove_tokens() {
    let trigger = detect_trigger("fix @che", 8).unwrap();
    let (text, caret) = insert_token("fix @che", &trigger, 8, "@src/checkout.rs");
    assert_eq!(text, "fix @src/checkout.rs ");
    assert_eq!(caret, 21);
    assert_eq!(remove_token(&text, "@src/checkout.rs"), "fix ");
}

#[test]
fn delivery_routes() {
    assert_eq!(
        delivery_for(TurnState::Idle, SteerRequest::NotRequested, "codex"),
        Delivery::Send
    );
    assert_eq!(
        delivery_for(TurnState::Running, SteerRequest::NotRequested, "codex"),
        Delivery::Queue
    );
    assert_eq!(
        delivery_for(TurnState::Running, SteerRequest::Requested, "codex"),
        Delivery::Steer
    );
    assert_eq!(
        delivery_for(TurnState::Running, SteerRequest::Requested, "acp"),
        Delivery::Queue
    );
}

#[test]
fn usage_merges_per_window() {
    let mut projection = UsageProjection::default();
    projection.seed(&ProviderUsage {
        context: Some(ContextUsage {
            used_tokens: 50,
            window_tokens: 100,
        }),
        limits: Some(vec![UsageLimit {
            name: "5h".to_string(),
            used_percent: 10.0,
            window_minutes: Some(300),
            resets_at: None,
        }]),
        prompt_cache: None,
    });
    projection.merge(&ProviderUsage {
        context: None,
        limits: Some(vec![
            UsageLimit {
                name: "5h".to_string(),
                used_percent: 96.0,
                window_minutes: Some(300),
                resets_at: None,
            },
            UsageLimit {
                name: "weekly".to_string(),
                used_percent: 5.0,
                window_minutes: Some(10_080),
                resets_at: None,
            },
        ]),
        prompt_cache: Some(PromptCache {
            ttl_seconds: Some(300),
            expires_at: None,
            estimated: false,
        }),
    });
    assert_eq!(projection.context_percent(), Some(50.0));
    assert_eq!(projection.limits.len(), 2);
    assert_eq!(projection.tone(), RingTone::Critical);
    projection.clear_context();
    assert!(projection.context.is_none());
    assert_eq!(projection.limits.len(), 2);
}

#[test]
fn send_gate_reasons() {
    let base = SendGateInputs {
        connected: true,
        ..Default::default()
    };
    assert!(send_gate(base).enabled);
    let empty = SendGateInputs {
        empty: true,
        ..base
    };
    assert_eq!(
        send_gate(empty).reason.as_deref(),
        Some("Write a message or attach a file.")
    );
    let offline = SendGateInputs {
        connected: false,
        ..base
    };
    assert_eq!(
        send_gate(offline).reason.as_deref(),
        Some("Reconnect to send a message.")
    );
}

#[test]
fn draft_roundtrip_restores_refs() {
    let parts = vec![
        ContentPart::Text {
            text: "fix ".to_string(),
        },
        ContentPart::FileMention {
            path: "src/a.rs".to_string(),
        },
        ContentPart::Text {
            text: " with ".to_string(),
        },
        ContentPart::Skill {
            name: "review".to_string(),
            path: "/s/review".to_string(),
        },
        ContentPart::Attachment {
            asset_id: "a1".to_string(),
            name: "shot.png".to_string(),
            media_type: "image/png".to_string(),
            size: 5,
        },
    ];
    let (draft, refs) = draft_from_parts(&parts);
    assert_eq!(draft.text, "fix @src/a.rs with $review");
    assert!(refs.file_paths.contains("src/a.rs"));
    assert_eq!(draft.attachments[0].label, "image1");
    let skills = vec![skill("review", "/s/review")];
    let reassembled = assemble_parts(&draft, &refs, &skills);
    assert!(matches!(&reassembled[1], ContentPart::FileMention { .. }));
    assert!(matches!(&reassembled[3], ContentPart::Skill { .. }));
}

#[test]
fn draft_from_parts_same_name_mentions_both_survive_resend() {
    let mention = |path: &str| ContentPart::Mention {
        name: "Docs".to_string(),
        path: path.to_string(),
        display_name: None,
    };
    let parts = vec![
        mention("/a"),
        ContentPart::Text {
            text: " and ".to_string(),
        },
        mention("/b"),
    ];
    let (draft, refs) = draft_from_parts(&parts);
    // Distinct tokens, or ambiguity suppression drops both.
    assert_ne!(refs.mention_refs[0].token, refs.mention_refs[1].token);
    let reassembled = assemble_parts(&draft, &refs, &[]);
    let paths: Vec<&str> = reassembled
        .iter()
        .filter_map(|p| match p {
            ContentPart::Mention { path, .. } => Some(path.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(paths, ["/a", "/b"]);
}

#[test]
fn fuzzy_ranks_prefix_first() {
    let prefix = fuzzy_score("che", "checkout.rs").unwrap();
    let scattered = fuzzy_score("che", "src/cache.rs").unwrap();
    assert!(prefix > scattered);
    assert!(fuzzy_score("xyz", "checkout.rs").is_none());
}

#[test]
fn command_list_filters_natives() {
    let native = vec![
        ProviderCommand {
            name: "model".to_string(),
            description: "switch".to_string(),
            ..Default::default()
        },
        ProviderCommand {
            name: "archive".to_string(),
            description: "archive it".to_string(),
            ..Default::default()
        },
        ProviderCommand {
            name: "review".to_string(),
            description: "review code".to_string(),
            ..Default::default()
        },
    ];
    let items = command_items(
        "",
        CommandContext {
            draft: false,
            free_chat: false,
            can_compact: true,
            can_clear: false,
        },
        &native,
        "claude-code",
        &[],
        &[],
        CommandScope::All,
    );
    let names: Vec<&str> = items.iter().map(|i| i.title.as_str()).collect();
    assert!(!names.contains(&"Model"));
    assert!(names.contains(&"Claude:archive"));
    assert!(names.contains(&"Review"));
    assert!(names.contains(&"Compact"));
}

fn fake_key(length: usize, seed: u32) -> String {
    let alphabet = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut x = seed;
    let mut out = String::new();
    for _ in 0..length {
        x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345) & 0x7fff_ffff;
        out.push(alphabet[(x >> 8) as usize % alphabet.len()] as char);
    }
    out
}

#[test]
fn secret_prefix_rules_and_assignments() {
    let anthropic = format!("sk-ant-api03-{}", fake_key(88, 7));
    let text = format!("here it is: {anthropic} thanks");
    let found = find_secret(&text).expect("anthropic");
    assert_eq!(found.provider, "Anthropic");
    assert_eq!(found.name, "ANTHROPIC_API_KEY");
    assert_eq!(found.value, anthropic);
    assert_eq!(
        &text[utf16_to_byte(&text, found.start)..utf16_to_byte(&text, found.end)],
        anthropic
    );

    let assigned = format!("MY_SERVICE_KEY={anthropic}");
    let found = find_secret(&assigned).expect("assigned");
    assert_eq!(found.name, "MY_SERVICE_KEY");
    assert_eq!(found.start, 0);
    assert_eq!(found.end, utf16_len(&assigned));

    let github = format!("ghp_{}", fake_key(36, 5));
    let found = find_secret(&format!("key: {github}")).expect("github");
    assert_eq!(found.name, "GITHUB_TOKEN");

    let entropy_value = fake_key(40, 21);
    let found = find_secret(&format!("ACME_API_TOKEN={entropy_value}")).expect("entropy");
    assert_eq!(found.provider, "a key");
    assert_eq!(found.name, "ACME_API_TOKEN");
    assert!(find_secret(&format!("some random text {entropy_value}")).is_none());
}

#[test]
fn secret_non_secrets_and_insert_scanning() {
    for text in [
        "4b825dc642cb6eb9a060e54bf8d69288fbee4904",
        "REQUEST_KEY=123e4567-e89b-12d3-a456-426614174000",
        "https://github.com/efrizalde/ade/pull/123/files?diff=split&w=1",
        "postgres://user:password@localhost:5432/main",
        "sk-learn is a library",
    ] {
        assert!(find_secret(text).is_none(), "{text}");
    }
    let stripe_test = format!("sk_test_{}", fake_key(30, 8));
    assert!(find_secret(&stripe_test).is_none());
    let anthropic = format!("sk-ant-api03-{}", fake_key(88, 7));
    assert!(scan_insert("", "sk-").is_none());
    assert!(
        scan_insert(
            "please use this: ",
            &format!("please use this: {anthropic}")
        )
        .is_some()
    );
    assert!(scan_insert(&format!("{anthropic} extra"), &anthropic).is_none());
    assert_eq!(inserted_range("ab cd", "ab XYZ cd"), Some((3, 7)));
    assert_eq!(to_env_name("apiKey").as_deref(), Some("API_KEY"));
    assert_eq!(to_env_name("9lives").as_deref(), Some("_9LIVES"));
    assert!(valid_env_name("ANTHROPIC_API_KEY"));
    assert!(!valid_env_name("anthropic"));
    // Debug never leaks the value.
    let found = find_secret(&anthropic).expect("match");
    assert!(!format!("{found:?}").contains(&anthropic));
    let in_text = find_secret(&format!("use {anthropic} now")).expect("in text");
    let replaced =
        in_text.replace_with_stored(&format!("use {anthropic} now"), "ANTHROPIC_API_KEY");
    assert_eq!(replaced, "use $ANTHROPIC_API_KEY now");
}

#[test]
fn secret_scan_unicode_boundaries_and_url_authority() {
    // Multibyte chars where fixed byte offsets used to slice
    // inside them: no panic, no match.
    for text in ["ghéx", "xoxéx", "ghé ghé ghé ghé ghé"] {
        assert!(find_secret(text).is_none(), "{text}");
    }
    assert!(find_secret(&format!("AKIA{}é", "A".repeat(15))).is_none());
    assert!(find_secret(&format!("AIza{}é", "A".repeat(34))).is_none());
    assert!(scan_insert("", "ghé ghé ghé ghé").is_none());
    // A port colon plus `@` in the path is not credentials.
    assert!(find_secret("https://example.com:8080/@user").is_none());
    assert!(find_secret("postgres://localhost:5432/@db").is_none());
    assert!(find_secret("https://example.com/path?next=/@user").is_none());
    // Real userinfo still catches.
    let found = find_secret("https://user:s3cret-pw@example.com/x").expect("userinfo");
    assert_eq!(found.provider, "a service URL");
}

#[test]
fn secret_assignment_name_must_be_a_component() {
    let value = fake_key(40, 21);
    // `KEY` buried in an ordinary word is not a key
    // assignment, however random the value looks.
    for name in ["MONKEY", "TURKEY", "HOCKEY", "betoken"] {
        assert!(find_secret(&format!("{name}={value}")).is_none(), "{name}");
    }
    // Component and compound spellings still catch.
    for name in ["API_KEY", "apiKey", "APIKEY", "authToken", "AUTHTOKEN"] {
        let found = find_secret(&format!("{name}={value}")).expect(name);
        assert_eq!(found.value, value, "{name}");
    }
    // A digit-led name is not an environment variable.
    assert!(find_secret(&format!("123KEY={value}")).is_none());
    // Trailing sentence/code punctuation is not part of
    // the stored value.
    for tail in [";", ",", ")"] {
        let found = find_secret(&format!("ACME_TOKEN={value}{tail} next")).expect(tail);
        assert_eq!(found.value, value, "{tail}");
    }
    // A Windows path assigned to a key-ish name is a path.
    assert!(find_secret(&format!("ACME_KEY=C:\\Users\\grope\\{value}")).is_none());
}

#[test]
fn secret_quoted_json_key_assignment_catches() {
    let value = fake_key(40, 21);
    // A pasted JSON config: the key's closing quote sits
    // between the name and the separator, which used to
    // slip the whole assignment past the catch.
    let text = format!(r#"{{"api_key": "{value}", "debug": true}}"#);
    let found = find_secret(&text).expect("json assignment");
    assert_eq!(found.value, value);
    assert_eq!(found.name, "API_KEY");
    // Replacement takes the quoted key and value whole,
    // leaving no stray quote behind (the stored token is
    // space-padded against its non-whitespace neighbours).
    assert_eq!(
        found.replace_with_stored(&text, "API_KEY"),
        r#"{ $API_KEY , "debug": true}"#
    );
    // Single-quoted and spaced spellings catch too.
    for text in [
        format!("{{'acme_token' : '{value}'}}"),
        format!(r#"{{"acme_token" : {value}}}"#),
    ] {
        let found = find_secret(&text).expect(&text);
        assert_eq!(found.value, value, "{text}");
    }
    // The name-component and entropy gates still apply
    // behind quotes.
    assert!(find_secret(&format!(r#"{{"monkey": "{value}"}}"#)).is_none());
    assert!(find_secret(r#"{"api_key": "short"}"#).is_none());
}

#[test]
fn secret_export_and_url_trailing_punctuation() {
    let anthropic = format!("sk-ant-api03-{}", fake_key(88, 7));
    // `export` must be its own word: `notexport` keeps its
    // head when the secret is replaced by the stored token.
    let text = format!("notexport ANTHROPIC_API_KEY={anthropic}");
    let found = find_secret(&text).expect("anthropic");
    assert_eq!(
        found.replace_with_stored(&text, "ANTHROPIC_API_KEY"),
        "notexport $ANTHROPIC_API_KEY"
    );
    let text = format!("cmd; export ANTHROPIC_API_KEY={anthropic}");
    let found = find_secret(&text).expect("anthropic");
    assert_eq!(
        found.replace_with_stored(&text, "ANTHROPIC_API_KEY"),
        "cmd; $ANTHROPIC_API_KEY"
    );
    // Sentence punctuation after a credentialed URL is not
    // part of the stored URL.
    let found = find_secret("(see https://user:s3cret-pw@example.com/x).").expect("url");
    assert_eq!(found.value, "https://user:s3cret-pw@example.com/x");
    // Placeholder passwords spelled as variable references
    // or common stand-ins are not secrets.
    for password in ["$DB_PASSWORD", "%DB_PASSWORD%", "password123", "letmein"] {
        let text = format!("postgres://user:{password}@localhost/db");
        assert!(find_secret(&text).is_none(), "{text}");
    }
    // Acronym boundaries split in env names.
    assert_eq!(to_env_name("APIKey").as_deref(), Some("API_KEY"));
    assert_eq!(
        to_env_name("HTTPSConnection").as_deref(),
        Some("HTTPS_CONNECTION")
    );
}

#[test]
fn secret_pem_header_must_name_a_private_key() {
    // A certificate block in front of a private key does
    // not swallow the certificate into the secret value.
    let text = "-----BEGIN CERTIFICATE-----\nMIIBcertbody\n-----END CERTIFICATE-----\n\
                -----BEGIN PRIVATE KEY-----\nMIIEkeybody\n-----END PRIVATE KEY-----";
    let found = find_secret(text).expect("private key");
    assert!(
        found.value.starts_with("-----BEGIN PRIVATE KEY-----"),
        "{}",
        found.value
    );
    assert!(!found.value.contains("CERTIFICATE"), "{}", found.value);
    // An alg=none JWT (empty signature) still carries claims.
    let jwt = "eyJhbGciOiJub25lIiwidHlwIjoiSldUIn0.eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6IkpvaG4ifQ.";
    let found = find_secret(&format!("token {jwt} end")).expect("jwt");
    assert_eq!(found.provider, "a JWT");
}

#[test]
fn secret_kept_value_does_not_mask_a_second_secret() {
    use std::collections::BTreeSet;
    let anthropic = format!("sk-ant-api03-{}", fake_key(88, 7));
    let github = format!("ghp_{}", fake_key(36, 5));
    let paste = format!("{anthropic} {github}");
    // The kept Anthropic key comes first; the unkept GitHub
    // token after it must still be caught.
    let kept = BTreeSet::from([anthropic.clone()]);
    let caught = SecretCatch::scan("", &paste, &kept).expect("github caught");
    assert_eq!(caught.secret.value, github);
    // Relocate likewise sees past another secret in front.
    let caught = SecretCatch::scan("", &github, &BTreeSet::new()).expect("caught");
    let moved = caught.relocate(&paste).expect("still present");
    assert_eq!(moved.secret.value, github);
}

#[test]
fn secret_gate_wins() {
    let gate = send_gate(SendGateInputs {
        secret_pending: true,
        connected: false,
        empty: true,
        ..SendGateInputs::default()
    });
    assert!(!gate.enabled);
    assert_eq!(gate.reason.as_deref(), Some(SECRET_GATE_REASON));
}

#[test]
fn stash_round_trip_and_cap() {
    let mut stash = PromptStash::default();
    let draft = ComposerDraft {
        text: "  fix   the\nlogin  ".to_string(),
        ..ComposerDraft::default()
    };
    let (cleared, _) = stash
        .stash_draft(
            "a".to_string(),
            "2026-01-01T00:00:00Z".to_string(),
            &draft,
            &DraftRefs::default(),
            None,
            String::new(),
        )
        .expect("stash");
    assert!(cleared.is_empty());
    assert_eq!(stash.list()[0].preview(), "fix the login");
    let current = ComposerDraft {
        text: "other work".to_string(),
        ..ComposerDraft::default()
    };
    let (restored, _, auto) = stash
        .restore(
            "a",
            &current,
            &DraftRefs::default(),
            StashRestoreContext {
                thread_id: None,
                machine: String::new(),
                auto_id: "auto".to_string(),
                at: "2026-01-01T00:01:00Z".to_string(),
            },
        )
        .expect("restore");
    assert_eq!(restored.text, draft.text);
    assert_eq!(auto.as_deref(), Some("auto"));
    assert_eq!(stash.list()[0].id, "auto");
    assert_eq!(stash_list_label(1), "Stashed prompts (1)");
    for index in 0..STASH_LIMIT {
        assert!(
            stash.add(StashEntry {
                id: format!("e{index}"),
                at: String::new(),
                text: String::new(),
                attachments: Vec::new(),
                quotes: Vec::new(),
                refs: DraftRefs::default(),
                thread_id: None,
                machine: String::new(),
            }) || index >= STASH_LIMIT - 1
        );
    }
    assert_eq!(stash.len(), STASH_LIMIT);
    assert!(!stash.add(StashEntry {
        id: "overflow".to_string(),
        at: String::new(),
        text: String::new(),
        attachments: Vec::new(),
        quotes: Vec::new(),
        refs: DraftRefs::default(),
        thread_id: None,
        machine: String::new(),
    }));
}

#[test]
fn stash_restore_takes_first_and_drops_duplicate_ids() {
    let entry = |text: &str| StashEntry {
        id: "dup".to_string(),
        at: String::new(),
        text: text.to_string(),
        attachments: Vec::new(),
        quotes: Vec::new(),
        refs: DraftRefs::default(),
        thread_id: None,
        machine: String::new(),
    };
    let mut stash = PromptStash::new(vec![entry("first"), entry("second")]);
    let (restored, _, auto) = stash
        .restore(
            "dup",
            &ComposerDraft::default(),
            &DraftRefs::default(),
            StashRestoreContext {
                thread_id: None,
                machine: String::new(),
                auto_id: "auto".to_string(),
                at: String::new(),
            },
        )
        .expect("restore");
    assert_eq!(restored.text, "first");
    assert!(auto.is_none());
    assert!(stash.is_empty());
}

#[test]
fn local_command_surface_routing() {
    assert_eq!(
        LocalCommand::Resume.surface_action(),
        LocalCommandAction::OpenSessionsDialog
    );
    assert_eq!(
        LocalCommand::Environment.surface_action(),
        LocalCommandAction::OpenDock(DockPanel::Changes)
    );
    assert_eq!(
        LocalCommand::Terminal.surface_action(),
        LocalCommandAction::CreateTerminal
    );
    assert_eq!(
        LocalCommand::Reconnect
            .completion_toast()
            .map(|toast| toast.0),
        Some("Agent released")
    );
    assert_eq!(
        LocalCommand::Settings.surface_action(),
        LocalCommandAction::OpenSettings
    );
}

#[test]
fn permission_pick_cancels_pending_by_restoring_current_mode() {
    use PermissionMode::{Auto, FullAccess, Supervised};
    // Mid-turn change: effective stays, picked mode is pending.
    let pick = permission_pick(FullAccess, None, Auto);
    assert_eq!(pick.effective, FullAccess);
    assert_eq!(pick.pending, Some(Auto));
    assert_eq!(pick.send, Some(Auto));
    assert!(!pick.cancels_pending);
    // Restoring the current mode cancels the pending change and
    // must reach the daemon, or it would apply at turn end.
    let cancel = permission_pick(FullAccess, Some(Auto), FullAccess);
    assert_eq!(cancel.effective, FullAccess);
    assert_eq!(cancel.pending, None);
    assert_eq!(cancel.send, Some(FullAccess));
    assert!(cancel.cancels_pending);
    // No-ops send nothing.
    assert_eq!(permission_pick(Supervised, None, Supervised).send, None);
    assert_eq!(
        permission_pick(FullAccess, Some(Auto), Auto).send,
        None,
        "re-picking the pending mode changes nothing"
    );
    // Picking a third mode replaces the pending change.
    let replace = permission_pick(FullAccess, Some(Auto), Supervised);
    assert_eq!(replace.pending, Some(Supervised));
    assert_eq!(replace.send, Some(Supervised));
}

// Host-construct equivalents (paste / drop / file picker):
// the host delivers bytes and names; these cover the pure
// intake decisions core makes from them.

fn picked(label: &str, name: &str, media_type: &str, size: u64) -> DraftAttachment {
    DraftAttachment {
        label: label.to_string(),
        asset_id: None,
        name: name.to_string(),
        media_type: media_type.to_string(),
        size,
        state: AttachmentState::Uploading,
        local_path: Some(format!("app:/data/attachments/{name}")),
        content_hash: String::new(),
    }
}

#[test]
fn attachment_budget_refusal_boundaries() {
    let empty = ComposerDraft::default();
    // Exactly at the single-upload cap passes; one byte over refuses.
    assert!(empty.budget_refusal(MAX_UPLOAD_BYTES).is_none());
    assert_eq!(
        empty.budget_refusal(MAX_UPLOAD_BYTES + 1).as_deref(),
        Some("That file is over the 50 MB upload limit.")
    );
    // Count cap: the 21st attachment refuses whatever its size.
    let mut full = ComposerDraft::default();
    for i in 0..MAX_ATTACHMENTS {
        full.attachments
            .push(picked(&format!("file{}", i + 1), "a.txt", "text/plain", 1));
    }
    assert_eq!(
        full.budget_refusal(1).as_deref(),
        Some("At most 20 attachments per message.")
    );
    // Oversize outranks the count cap (checked first).
    assert_eq!(
        full.budget_refusal(MAX_UPLOAD_BYTES + 1).as_deref(),
        Some("That file is over the 50 MB upload limit.")
    );
    // Cumulative byte cap: landing exactly on it passes.
    let mut heavy = ComposerDraft::default();
    heavy.attachments.push(picked(
        "file1",
        "big.bin",
        "application/octet-stream",
        MAX_ATTACHMENT_BYTES - 10,
    ));
    assert!(heavy.budget_refusal(10).is_none());
    assert_eq!(
        heavy.budget_refusal(11).as_deref(),
        Some("Attachments would pass the 100 MB limit for one message.")
    );
}

#[test]
fn attachment_labels_reuse_gaps_per_kind() {
    let mut draft = ComposerDraft::default();
    // Mixed picked/dropped set: image and file counters are
    // independent, allocated in arrival order.
    for (name, media) in [
        ("shot.png", "image/png"),
        ("notes.pdf", "application/pdf"),
        ("photo.jpg", "image/jpeg"),
    ] {
        let label = next_attachment_label(media, &draft.taken_labels());
        draft.attachments.push(picked(&label, name, media, 10));
    }
    let labels: Vec<&str> = draft.attachments.iter().map(|a| a.label.as_str()).collect();
    assert_eq!(labels, ["image1", "file1", "image2"]);
    // Removing image1 frees its label for the next image;
    // surviving labels never renumber.
    draft.attachments.retain(|a| a.label != "image1");
    assert_eq!(
        next_attachment_label("image/png", &draft.taken_labels()),
        "image1"
    );
    assert_eq!(
        next_attachment_label("text/plain", &draft.taken_labels()),
        "file2"
    );
}

#[test]
fn picked_and_pasted_files_become_chip_rows() {
    let mut draft = ComposerDraft::default();
    for (name, media, size) in [
        ("diagram.png", "image/png", 2048),
        ("pasted-image.png", "image/png", 4096),
        ("pasted-text.txt", "text/plain", LARGE_PASTE_BYTES as u64),
        ("report.pdf", "application/pdf", 8192),
    ] {
        assert!(draft.budget_refusal(size).is_none());
        let label = next_attachment_label(media, &draft.taken_labels());
        draft.attachments.push(picked(&label, name, media, size));
    }
    let rows: Vec<(AttachmentKind, &str)> = draft
        .attachments
        .iter()
        .map(|a| (a.kind(), a.chip_title()))
        .collect();
    assert_eq!(
        rows,
        [
            (AttachmentKind::Image, "diagram.png"),
            (AttachmentKind::PastedImage, "Pasted image"),
            (AttachmentKind::PastedText, "Pasted text"),
            (AttachmentKind::File, "report.pdf"),
        ]
    );
    assert!(!draft.is_empty());
    assert_eq!(
        draft.attachment_bytes(),
        2048 + 4096 + LARGE_PASTE_BYTES as u64 + 8192
    );
    // A picked file merely named like a paste, wrong media
    // type, stays a plain file chip under its own name.
    let impostor = picked("file9", "pasted-image.png", "application/pdf", 1);
    assert_eq!(impostor.kind(), AttachmentKind::File);
    assert_eq!(impostor.chip_title(), "pasted-image.png");
}

#[test]
fn assemble_orders_mentioned_then_unmentioned_attachments() {
    let mut mentioned = attachment("image1", "asset-1");
    mentioned.name = "shot.png".to_string();
    let mut unmentioned = attachment("file1", "asset-2");
    unmentioned.name = "notes.pdf".to_string();
    unmentioned.media_type = "application/pdf".to_string();
    // Still uploading (no asset yet): never reaches the wire.
    let uploading = picked("file2", "later.txt", "text/plain", 3);
    let draft = ComposerDraft {
        // @image1 mentioned twice: its part rides once, at
        // the first mention; label text stays both times.
        text: "see @image1 and again @image1 please".to_string(),
        attachments: vec![unmentioned, mentioned, uploading],
        quotes: Vec::new(),
    };
    let parts = assemble_parts(&draft, &DraftRefs::default(), &[]);
    let asset_ids: Vec<&str> = parts
        .iter()
        .filter_map(|p| match p {
            ContentPart::Attachment { asset_id, .. } => Some(asset_id.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(asset_ids, ["asset-1", "asset-2"]);
    // Mentioned part sits directly after its first label.
    assert!(matches!(&parts[0], ContentPart::Text { text } if text == "see @image1"));
    assert!(matches!(&parts[1], ContentPart::Attachment { asset_id, .. } if asset_id == "asset-1"));
    assert!(matches!(&parts[2], ContentPart::Text { text } if text == " and again @image1 please"));
}

#[test]
fn draft_from_parts_restores_pasted_and_picked_attachments() {
    let parts = vec![
        ContentPart::Text {
            text: "look".to_string(),
        },
        // Inline pasted image: no asset, needs re-attach,
        // but still presents as a pasted-image chip.
        ContentPart::Image {
            media_type: "image/png".to_string(),
            data: "aGVsbG8=".to_string(),
        },
        ContentPart::Attachment {
            asset_id: "a1".to_string(),
            name: "pasted-text.txt".to_string(),
            media_type: "text/plain".to_string(),
            size: 40_000,
        },
        ContentPart::Attachment {
            asset_id: "a2".to_string(),
            name: "photo.jpg".to_string(),
            media_type: "image/jpeg".to_string(),
            size: 5000,
        },
    ];
    let (draft, _refs) = draft_from_parts(&parts);
    let rows: Vec<(&str, AttachmentKind)> = draft
        .attachments
        .iter()
        .map(|a| (a.label.as_str(), a.kind()))
        .collect();
    assert_eq!(
        rows,
        [
            ("image1", AttachmentKind::PastedImage),
            ("file1", AttachmentKind::PastedText),
            ("image2", AttachmentKind::Image),
        ]
    );
    assert!(matches!(
        draft.attachments[0].state,
        AttachmentState::Failed(_)
    ));
    assert_eq!(draft.attachments[1].state, AttachmentState::Ready);
    // Re-assembling drops the un-uploaded pasted image and
    // keeps the ready attachments in draft order.
    let reassembled = assemble_parts(&draft, &DraftRefs::default(), &[]);
    let asset_ids: Vec<&str> = reassembled
        .iter()
        .filter_map(|p| match p {
            ContentPart::Attachment { asset_id, .. } => Some(asset_id.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(asset_ids, ["a1", "a2"]);
}

#[test]
fn send_gate_waits_for_uploads_then_stale() {
    let base = SendGateInputs {
        connected: true,
        ..Default::default()
    };
    let uploading = SendGateInputs {
        uploading: 2,
        ..base
    };
    assert_eq!(
        send_gate(uploading).reason.as_deref(),
        Some("Wait for attachments to finish uploading.")
    );
    // Uploading outranks stale; stale alone asks for re-attach.
    let both = SendGateInputs {
        stale: true,
        ..uploading
    };
    assert_eq!(
        send_gate(both).reason.as_deref(),
        Some("Wait for attachments to finish uploading.")
    );
    let stale = SendGateInputs {
        stale: true,
        ..base
    };
    assert_eq!(
        send_gate(stale).reason.as_deref(),
        Some("Re-attach or remove the highlighted file first.")
    );
}

#[test]
fn inserted_range_deletions_replacements_and_utf16() {
    assert_eq!(inserted_range("abc", "abc"), None);
    assert_eq!(inserted_range("abc", "ac"), None);
    assert_eq!(inserted_range("abc", ""), None);
    assert_eq!(inserted_range("abc", "axc"), Some((1, 2)));
    // Repeated-char appends attribute the insert to the end.
    assert_eq!(inserted_range("aa", "aaa"), Some((2, 3)));
    // Ranges are UTF-16 units: the emoji counts as two.
    assert_eq!(inserted_range("a", "a\u{1f600}b"), Some((1, 4)));
    assert_eq!(inserted_range("", "hi"), Some((0, 2)));
}

#[test]
fn secret_catch_scan_respects_kept_values_and_relocates() {
    use std::collections::BTreeSet;
    let anthropic = format!("sk-ant-api03-{}", fake_key(88, 7));
    let next = format!("use {anthropic} please");
    let caught = SecretCatch::scan("use  please", &next, &BTreeSet::new()).expect("caught");
    assert_eq!(caught.phase, SecretCatchPhase::Detected);
    assert!(caught.blocks_send());
    // A value the user already kept as text is not caught again.
    let kept = BTreeSet::from([anthropic.clone()]);
    assert!(SecretCatch::scan("use  please", &next, &kept).is_none());
    // Relocation follows the value when text shifts around it...
    let shifted = format!("note: {next}");
    let moved = caught.relocate(&shifted).expect("still there");
    assert_eq!(moved.secret.value, anthropic);
    assert!(moved.secret.start > caught.secret.start);
    // ...and clears when the secret leaves or is swapped out.
    assert!(caught.relocate("use nothing please").is_none());
    let other = format!("sk-ant-api03-{}", fake_key(88, 99));
    assert!(caught.relocate(&format!("use {other} please")).is_none());
}

#[test]
fn secret_catch_phases_and_keep_as_text() {
    use std::collections::BTreeSet;
    let anthropic = format!("sk-ant-api03-{}", fake_key(88, 7));
    let mut caught =
        SecretCatch::scan("", &anthropic, &BTreeSet::from(["older".to_string()])).expect("caught");
    caught.open_name_form();
    assert_eq!(caught.phase, SecretCatchPhase::Name);
    caught.cancel_name_form();
    assert_eq!(caught.phase, SecretCatchPhase::Detected);
    let kept = caught.keep_as_text();
    assert!(kept.contains(&anthropic));
    assert!(kept.contains("older"));
}

#[test]
fn secret_target_check_precedence_and_feedback() {
    let tracked = SecretTargetCheck {
        exists: true,
        ignored: false,
        tracked: true,
        replaces: true,
    };
    assert!(tracked.blocked());
    assert_eq!(tracked.confirm_label(), "Replace");
    assert!(tracked.message(".env", "API_KEY").contains("Git tracks"));
    let replaces = SecretTargetCheck {
        exists: true,
        ignored: true,
        tracked: false,
        replaces: true,
    };
    assert!(!replaces.blocked());
    assert!(replaces.message(".env", "API_KEY").contains("already has"));
    let unignored = SecretTargetCheck::default();
    assert_eq!(unignored.confirm_label(), "Store");
    assert!(unignored.message(".env", "API_KEY").contains(".gitignore"));
    let clean = SecretTargetCheck {
        exists: true,
        ignored: true,
        ..SecretTargetCheck::default()
    };
    assert!(clean.message(".env", "API_KEY").contains("Git ignores"));
    assert_eq!(
        secret_stored_feedback("API_KEY", ".env", GitignoreUpdate::Updated),
        "Stored API_KEY in .env and added it to .gitignore"
    );
    assert_eq!(
        secret_stored_feedback("API_KEY", ".env", GitignoreUpdate::Unchanged),
        "Stored API_KEY in .env"
    );
}

#[test]
fn quote_chip_caps_previews_and_serializes() {
    assert!(QuoteChip::new("q".into(), "  \n ", "t".into(), 1).is_none());
    let mut chip =
        QuoteChip::new("q".into(), "\n  first line  \nsecond", "t".into(), 3).expect("chip");
    assert_eq!(chip.preview(), "first line");
    assert!(!chip.truncated);
    chip.comment = "  why? ".to_string();
    assert_eq!(
        chip.serialize(),
        "Quoting the assistant's earlier reply:\n> first line  \n> second\n\nwhy?"
    );
    let long_line = "x".repeat(80);
    let wide = QuoteChip::new("q".into(), &long_line, "t".into(), 1).expect("chip");
    assert_eq!(wide.preview(), format!("{}\u{2026}", "x".repeat(63)));
    let at_cap =
        QuoteChip::new("q".into(), &"y".repeat(MAX_QUOTE_CHARS), "t".into(), 1).expect("chip");
    assert!(!at_cap.truncated);
    let over =
        QuoteChip::new("q".into(), &"y".repeat(MAX_QUOTE_CHARS + 1), "t".into(), 1).expect("chip");
    assert!(over.truncated);
    assert_eq!(over.text.chars().count(), MAX_QUOTE_CHARS);
    assert!(over.serialize().contains("selection truncated"));
}

#[test]
fn thread_and_mention_tokens_disambiguate() {
    use std::collections::BTreeSet;
    let none = BTreeSet::new();
    assert_eq!(
        thread_token("  Fix   login ", None, &none),
        "@\"Fix login\""
    );
    assert_eq!(thread_token("   ", None, &none), "@\"Untitled\"");
    assert_eq!(
        thread_token("Say \"hi\"", None, &none),
        "@\"Say \\\"hi\\\"\""
    );
    let taken = BTreeSet::from(["@\"Fix login\"".to_string()]);
    assert_eq!(
        thread_token("Fix login", Some("Web"), &taken),
        "@\"Fix login \u{b7} Web\""
    );
    assert_eq!(
        thread_token("Fix login", None, &taken),
        "@\"Fix login (2)\""
    );
    let both = BTreeSet::from([
        "@\"Fix login\"".to_string(),
        "@\"Fix login \u{b7} Web\"".to_string(),
    ]);
    assert_eq!(
        thread_token("Fix login", Some("Web"), &both),
        "@\"Fix login (2) \u{b7} Web\""
    );
    // A whitespace-only project name does not disambiguate.
    assert_eq!(
        thread_token("Fix login", Some("  "), &taken),
        "@\"Fix login (2)\""
    );
    let mention_taken = BTreeSet::from(["@\"Notes\"".to_string(), "@\"Notes (2)\"".to_string()]);
    assert_eq!(mention_token("Notes", &mention_taken), "@\"Notes (3)\"");
    assert_eq!(mention_token("", &none), "@\"Untitled\"");
}

#[test]
fn agent_command_skills_are_acp_only_and_deduped() {
    let command = |name: &str, description: &str| ProviderCommand {
        name: name.to_string(),
        description: description.to_string(),
        ..ProviderCommand::default()
    };
    let commands = vec![
        command("$deploy now", "ship it"),
        command("$Deploy Now", "duplicate, other case"),
        command("$", "blank"),
        command("plain", "not a skill"),
        command("$a/b", ""),
    ];
    assert!(agent_command_skills(&commands, "codex").is_empty());
    let skills = agent_command_skills(&commands, "acp");
    let names: Vec<&str> = skills.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, vec!["deploy now", "a/b"]);
    assert_eq!(skills[0].path, "acp://skill/deploy%20now");
    assert_eq!(skills[0].description.as_deref(), Some("ship it"));
    assert_eq!(skills[1].path, "acp://skill/a%2Fb");
    assert!(skills[1].description.is_none());
    assert!(skills.iter().all(|s| s.enabled));
}

#[test]
fn native_command_specs_apply_provider_filters() {
    let command = |name: &str| ProviderCommand {
        name: name.to_string(),
        description: format!("{name} desc"),
        ..ProviderCommand::default()
    };
    let names = |specs: Vec<NativeCommandSpec>| -> Vec<String> {
        specs.into_iter().map(|s| s.name).collect()
    };
    // Control commands and skill-sourced rows never list.
    let mut skill_row = command("review");
    skill_row.source = Some("skill".to_string());
    assert_eq!(
        names(native_command_specs(
            &[command("model"), skill_row, command("review-code")],
            "codex"
        )),
        vec!["review-code".to_string()]
    );
    let labelled = native_command_specs(&[command("review-code")], "codex");
    assert_eq!(labelled[0].label, "Review code");
    assert_eq!(labelled[0].invocation, "review-code");
    // omp terminal commands hide; omp compact lists only with
    // subcommands, prefixed so the local /compact stays reachable.
    let mut compact = command("compact");
    assert_eq!(native_command_specs(&[compact.clone()], "omp").len(), 0);
    compact.subcommands = vec![command("now")];
    assert_eq!(
        names(native_command_specs(
            &[command("stats"), command("browser"), compact],
            "omp"
        )),
        vec!["omp:compact".to_string()]
    );
    // Antigravity hides its own browser/schedule; collisions with
    // local commands take the provider short name.
    assert_eq!(
        names(native_command_specs(
            &[command("browser"), command("schedule"), command("archive")],
            "antigravity"
        )),
        vec!["agy:archive".to_string()]
    );
    // ACP $ commands surface as skills, not native rows.
    assert_eq!(native_command_specs(&[command("$deploy")], "acp").len(), 0);
}

#[test]
fn provider_label_steer_and_compact_tables() {
    assert_eq!(provider_label("claude-code"), "Claude Code");
    assert_eq!(provider_label("omp"), "Oh My Pi");
    assert_eq!(provider_label("some-new-harness"), "some-new-harness");
    for kind in ["claude-code", "codex", "cursor", "pi", "omp"] {
        assert!(can_steer(kind), "{kind}");
    }
    for kind in ["opencode", "antigravity", "grok-build", "acp", ""] {
        assert!(!can_steer(kind), "{kind}");
    }
    // Compact needs a live session and a supporting harness.
    assert!(can_compact("opencode", ProviderSession::Present));
    assert!(!can_compact("opencode", ProviderSession::Absent));
    assert!(!can_compact("acp", ProviderSession::Present));
    assert!(!can_compact("grok-build", ProviderSession::Present));
}

#[test]
fn draft_emptiness_labels_and_bytes() {
    let mut draft = ComposerDraft {
        text: "  \n".to_string(),
        ..ComposerDraft::default()
    };
    assert!(draft.is_empty());
    draft
        .quotes
        .push(QuoteChip::new("q".into(), "quoted", "t".into(), 1).expect("chip"));
    assert!(!draft.is_empty());
    draft.quotes.clear();
    draft.attachments = vec![attachment("image1", "a1"), attachment("file1", "a2")];
    assert!(!draft.is_empty());
    assert_eq!(draft.attachment_bytes(), 20);
    assert!(draft.taken_labels().contains("image1"));
    assert!(draft.taken_labels().contains("file1"));
}

#[test]
fn fuzzy_score_survives_lowercase_expansion() {
    // 'İ' lowercases to two chars ('i' + combining dot); the
    // expanded lowercase form is longer than the candidate, so
    // indexing the original by lowercase position must not panic
    // or misread neighbouring characters.
    assert!(fuzzy_score("i\u{307}", "İ").is_some());
    assert!(fuzzy_score("i\u{307}st", "İstanbul").is_some());
    assert!(fuzzy_score("i", "İstanbul").is_some());
    assert!(fuzzy_score("xyz", "İstanbul").is_none());
    // Scoring for plain ASCII is unchanged: exact case beats
    // folded case, word-boundary hits beat mid-word hits.
    let exact = fuzzy_score("che", "checkout.rs").unwrap();
    let folded = fuzzy_score("che", "Checkout.rs").unwrap();
    assert!(exact > folded);
    let boundary = fuzzy_score("che", "x/checkout").unwrap();
    let mid_word = fuzzy_score("che", "xcheckout").unwrap();
    assert!(boundary > mid_word);
    assert_eq!(fuzzy_score("", "anything"), Some(0));
    assert!(fuzzy_score("longerquery", "short").is_none());
}

#[test]
fn skill_token_with_lowercase_expansion_stays_in_bounds() {
    // A skill whose name lowercases to more bytes than it
    // occupies ('İ' -> 'i' + combining dot) must still tokenize
    // at its real byte range; a range past the end of the text
    // would panic assembly when slicing the remainder.
    let skills = vec![skill("İstanbul", "/skills/istanbul/SKILL.md")];
    let draft = ComposerDraft {
        text: "$İstanbul".to_string(),
        ..Default::default()
    };
    let parts = assemble_parts(&draft, &DraftRefs::default(), &skills);
    assert_eq!(parts.len(), 1);
    assert!(matches!(&parts[0], ContentPart::Skill { name, .. } if name == "İstanbul"));

    let draft = ComposerDraft {
        text: "run $İstanbul now".to_string(),
        ..Default::default()
    };
    let parts = assemble_parts(&draft, &DraftRefs::default(), &skills);
    assert_eq!(parts.len(), 3);
    assert!(matches!(&parts[0], ContentPart::Text { text } if text == "run "));
    assert!(matches!(&parts[1], ContentPart::Skill { .. }));
    assert!(matches!(&parts[2], ContentPart::Text { text } if text == " now"));

    // Case-insensitive matching still applies to plain names,
    // and a disabled skill never tokenizes.
    let mut disabled = skill("review", "/skills/review/SKILL.md");
    disabled.enabled = false;
    let draft = ComposerDraft {
        text: "run $REVIEW and $review".to_string(),
        ..Default::default()
    };
    let parts = assemble_parts(&draft, &DraftRefs::default(), &[disabled]);
    assert_eq!(parts.len(), 1);
    assert!(matches!(&parts[0], ContentPart::Text { .. }));
    let parts = assemble_parts(
        &draft,
        &DraftRefs::default(),
        &[skill("review", "/skills/review/SKILL.md")],
    );
    assert_eq!(
        parts
            .iter()
            .filter(|p| matches!(p, ContentPart::Skill { .. }))
            .count(),
        2
    );
}

#[test]
fn plugin_aliases_trim_and_dedupe() {
    let mut plugin = skill("acme", "/plugins/acme");
    plugin.scope = SkillScope::Plugin;
    plugin.display_name = Some("  Acme Tools  ".to_string());
    assert_eq!(plugin_aliases(&plugin), ["Acme Tools", "acme"]);
    plugin.display_name = Some("acme".to_string());
    assert_eq!(plugin_aliases(&plugin), ["acme"]);
    plugin.display_name = Some("   ".to_string());
    assert_eq!(plugin_aliases(&plugin), ["acme"]);
    plugin.display_name = None;
    plugin.name = "  ".to_string();
    assert_eq!(plugin_aliases(&plugin), Vec::<String>::new());
}

#[test]
fn trigger_and_token_edits_handle_utf16_and_boundaries() {
    // Emoji before the trigger: offsets are UTF-16 units.
    let text = "\u{1f600} @src/che";
    let trigger = detect_trigger(text, 11).unwrap();
    assert_eq!(trigger.kind, TriggerKind::Mention);
    assert_eq!(trigger.start_utf16, 3);
    assert_eq!(trigger.query, "src/che");
    let (edited, caret) = insert_token(text, &trigger, 11, "@src/checkout.rs");
    assert_eq!(edited, "\u{1f600} @src/checkout.rs ");
    assert_eq!(caret, 3 + 16 + 1);

    // Filter prefixes for every mention kind.
    let t = detect_trigger("@thread:plan", 12).unwrap();
    assert_eq!(t.at_filter, Some(AtFilter::Threads));
    assert_eq!(t.query, "plan");
    let t = detect_trigger("@plugins:acme", 13).unwrap();
    assert_eq!(t.at_filter, Some(AtFilter::Plugins));
    assert_eq!(t.query, "acme");
    // An unknown prefix stays part of the query.
    let t = detect_trigger("@note:plan", 10).unwrap();
    assert_eq!(t.at_filter, None);
    assert_eq!(t.query, "note:plan");

    // Skill triggers reject queries that cannot be skill names.
    assert!(detect_trigger("$9lives", 7).is_none());
    assert!(detect_trigger("$a/b", 4).is_none());
    let t = detect_trigger("$my-skill:v2", 12).unwrap();
    assert_eq!(t.query, "my-skill:v2");
    // Caret before the trigger character sees no trigger.
    assert!(detect_trigger("fix @che", 4).is_none());
    assert!(detect_trigger("", 0).is_none());

    // remove_token only removes a boundary-valid first hit.
    assert_eq!(
        remove_token("fix @src/x.rs, then", "@src/x.rs"),
        "fix , then"
    );
    assert_eq!(
        remove_token("fix @src/x.rs @src/x.rs", "@src/x.rs"),
        "fix @src/x.rs"
    );
    assert_eq!(
        remove_token("mail a@src/x.rs", "@src/x.rs"),
        "mail a@src/x.rs"
    );
    assert_eq!(remove_token("nothing here", "@src/x.rs"), "nothing here");
}

#[test]
fn insert_token_stale_trigger_never_duplicates_or_overflows() {
    // Caret before the trigger start (text shrank since the
    // trigger was detected): the backwards range collapses
    // to an insertion at the start instead of duplicating
    // the text between caret and start.
    let trigger = detect_trigger("fix @che", 8).unwrap();
    let (edited, caret) = insert_token("fix @che", &trigger, 2, "@src/x.rs");
    assert_eq!(edited, "fix @src/x.rs @che");
    assert_eq!(caret, 4 + 9 + 1);

    // A corrupt trigger start past the text clamps to the
    // end; the caret follows the clamped start and cannot
    // overflow even at usize::MAX.
    let mut stale = trigger.clone();
    stale.start_utf16 = usize::MAX;
    let (edited, caret) = insert_token("fix @che", &stale, usize::MAX, "@src/x.rs");
    assert_eq!(edited, "fix @che@src/x.rs ");
    assert_eq!(caret, 8 + 9 + 1);

    // A start inside a surrogate pair clamps to the next
    // char boundary, and the caret counts from there.
    let mut mid_pair = trigger;
    mid_pair.start_utf16 = 1;
    let (edited, caret) = insert_token("\u{1f600} @che", &mid_pair, 7, "@src/x.rs");
    assert_eq!(edited, "\u{1f600}@src/x.rs ");
    assert_eq!(caret, 2 + 9 + 1);
}

#[test]
fn secret_name_and_entropy_helpers() {
    assert_eq!(to_env_name("apiKey").as_deref(), Some("API_KEY"));
    assert_eq!(to_env_name("my api-key").as_deref(), Some("MY_API_KEY"));
    assert_eq!(to_env_name("123abc").as_deref(), Some("_123ABC"));
    assert_eq!(
        to_env_name("  spaced  name ").as_deref(),
        Some("SPACED_NAME")
    );
    assert_eq!(to_env_name(""), None);
    assert_eq!(to_env_name("!!!"), None);
    assert_eq!(to_env_name(&"a".repeat(129)), None);
    assert!(valid_env_name("API_KEY"));
    assert!(valid_env_name("_PRIVATE1"));
    assert!(!valid_env_name("api_key"));
    assert!(!valid_env_name("1KEY"));
    assert!(!valid_env_name(""));
    assert!(!valid_env_name(&"A".repeat(129)));

    assert_eq!(secret_entropy(""), 0.0);
    assert_eq!(secret_entropy("aaaa"), 0.0);
    assert!((secret_entropy("ab") - 1.0).abs() < f64::EPSILON);
    assert!((secret_entropy("abcd") - 2.0).abs() < f64::EPSILON);

    // Random-looking values pass; structured lookalikes do not.
    assert!(secret_looks_random("aB3xY9qW7zK2mN5pR8tV4wX6"));
    assert!(secret_looks_random("0123456789abcdef0123456789abcdef"));
    assert!(!secret_looks_random(
        "0123456789abcdef0123456789abcdef01234567"
    )); // 40-hex SHA
    assert!(!secret_looks_random("550e8400-e29b-41d4-a716-446655440000")); // UUID
    assert!(!secret_looks_random("https://example.com/some/path"));
    assert!(!secret_looks_random("/home/user/some/long/path/here"));
    assert!(!secret_looks_random("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"));
    // Built by concatenation so push protection does not flag
    // the test fixture as a real Stripe test key.
    let stripe_test = ["sk", "test", "abcdefghijklmnopqrstuvwx"].join("_");
    assert!(!secret_looks_random(&stripe_test));
}

#[test]
fn secret_match_replacement_and_redaction() {
    let secret = SecretMatch {
        start: 4,
        end: 15,
        value_start: 4,
        value_end: 15,
        value: "supersecret".to_string(),
        provider: "a key",
        name: "API_KEY".to_string(),
    };
    // Debug never carries the value.
    let debug = format!("{secret:?}");
    assert!(!debug.contains("supersecret"));
    assert!(debug.contains("<redacted>"));
    assert_eq!(
        secret.detected_line(WorkspacePresence::Present),
        "A key, pasted just now"
    );
    assert_eq!(
        secret.detected_line(WorkspacePresence::Absent),
        SECRET_NO_WORKSPACE_LINE
    );
    // Neighbours that are not whitespace get padding; the
    // stored token replaces exactly the caught range.
    assert_eq!(
        secret.replace_with_stored("use supersecretnow", "API_KEY"),
        "use $API_KEY now"
    );
    let at_start = SecretMatch {
        start: 0,
        end: 11,
        ..secret.clone()
    };
    assert_eq!(
        at_start.replace_with_stored("supersecret rest", "API_KEY"),
        "$API_KEY rest"
    );
    // An inverted range replaces nothing instead of
    // duplicating the text (secret included) around the
    // token.
    let inverted = SecretMatch {
        start: 15,
        end: 4,
        ..secret.clone()
    };
    assert_eq!(
        inverted.replace_with_stored("use supersecretnow", "API_KEY"),
        "use supersecret $API_KEY now"
    );
    // UTF-16 ranges after an emoji (2 units) + space.
    let after_emoji = SecretMatch {
        start: 3,
        end: 14,
        ..secret
    };
    assert_eq!(
        after_emoji.replace_with_stored("\u{1f600} supersecret!", "API_KEY"),
        "\u{1f600} $API_KEY !"
    );
}

#[test]
fn utf16_offsets_clamp_and_round_trip() {
    // "a" + emoji (2 UTF-16 units, 4 bytes) + "b".
    let text = "a\u{1f600}b";
    assert_eq!(utf16_len(text), 4);
    assert_eq!(byte_to_utf16(text, 0), 0);
    assert_eq!(byte_to_utf16(text, 1), 1);
    assert_eq!(byte_to_utf16(text, 5), 3);
    assert_eq!(byte_to_utf16(text, 6), 4);
    // Past the end clamps to the full length.
    assert_eq!(byte_to_utf16(text, 999), 4);
    assert_eq!(utf16_to_byte(text, 0), 0);
    assert_eq!(utf16_to_byte(text, 1), 1);
    assert_eq!(utf16_to_byte(text, 3), 5);
    assert_eq!(utf16_to_byte(text, 999), text.len());
    for byte in [0, 1, 5, 6] {
        assert_eq!(utf16_to_byte(text, byte_to_utf16(text, byte)), byte);
    }
    assert_eq!(byte_to_utf16("", 5), 0);
    assert_eq!(utf16_to_byte("", 5), 0);
    // Offsets inside a surrogate pair / multi-byte char round
    // forward to just after it in both directions, so a range
    // converted either way never splits the char.
    assert_eq!(utf16_to_byte(text, 2), 5);
    for byte in [2, 3, 4] {
        assert_eq!(byte_to_utf16(text, byte), 3, "byte {byte}");
    }
    // Combining marks are their own scalar: no grapheme magic.
    let combining = "e\u{301}";
    assert_eq!(utf16_len(combining), 2);
    assert_eq!(utf16_to_byte(combining, 1), 1);
    assert_eq!(byte_to_utf16(combining, 1), 1);
    assert_eq!(utf16_to_byte(combining, 2), combining.len());
}

#[test]
fn token_ranges_utf16_after_emoji_and_stash_feedback() {
    let skills = vec![skill("review", "/skills/review")];
    let text = "\u{1f600} $review now";
    let ranges = token_ranges_utf16(
        text,
        &ComposerDraft::default(),
        &DraftRefs::default(),
        &skills,
    );
    // Emoji (2 units) + space puts the token at unit 3.
    assert_eq!(ranges.len(), 1);
    assert_eq!((ranges[0].0, ranges[0].1), (3, 10));
    assert_eq!(
        stash_empty_feedback("Ctrl+S"),
        "No stashed prompts yet \u{2014} Ctrl+S stashes the current draft"
    );
}

#[test]
fn secret_replace_at_text_edges_adds_no_padding() {
    let secret = SecretMatch {
        start: 4,
        end: 15,
        value_start: 4,
        value_end: 15,
        value: "supersecret".to_string(),
        provider: "a key",
        name: "API_KEY".to_string(),
    };
    // End of text is not a non-whitespace neighbour: no
    // trailing pad is invented.
    assert_eq!(
        secret.replace_with_stored("use supersecret", "API_KEY"),
        "use $API_KEY"
    );
    let whole = SecretMatch {
        start: 0,
        end: 11,
        ..secret
    };
    assert_eq!(
        whole.replace_with_stored("supersecret", "API_KEY"),
        "$API_KEY"
    );
}

#[test]
fn env_name_never_exceeds_the_valid_length() {
    // A 128-char digit-leading name would need a 129th char for
    // the `_` prefix, past what valid_env_name accepts.
    let raw = format!("9{}", "a".repeat(127));
    assert_eq!(to_env_name(&raw), None);
    let raw = format!("9{}", "a".repeat(126));
    let name = to_env_name(&raw).expect("127 chars plus prefix fits");
    assert_eq!(name.len(), 128);
    assert!(valid_env_name(&name));
}

#[test]
fn skill_items_groups_own_before_other_agents() {
    let mut other = skill("alpha", "/other/alpha");
    other.home = Some(serde_json::json!("/home/other"));
    let mut disabled = skill("alpine", "/skills/alpine");
    disabled.enabled = false;
    let mut plugin = skill("alps", "/skills/alps");
    plugin.scope = SkillScope::Plugin;
    let own = skill("alphabet", "/skills/alphabet");
    let synthetic = skill("altruist", "/synthetic/altruist");
    let items = skill_items(
        "al",
        &[other, disabled, plugin, own],
        std::slice::from_ref(&synthetic),
    );
    let titles: Vec<(&str, &str)> = items
        .iter()
        .map(|item| (item.section.as_str(), item.title.as_str()))
        .collect();
    // Disabled and plugin-scope skills never appear; the own
    // group (synthetic merged in) precedes other agents even
    // when an other-agent name matches better.
    assert_eq!(
        titles,
        vec![
            ("Skills", "alphabet"),
            ("Skills", "altruist"),
            ("Other agents", "alpha"),
        ]
    );
    assert_eq!(skill_items("zzzz", &[skill("alpha", "/a")], &[]).len(), 0);
}

#[test]
fn skill_items_description_match_ranks_below_name_match() {
    let mut by_description = skill("zzz", "/skills/zzz");
    by_description.description = Some("deploy helper".to_string());
    let by_name = skill("deploy", "/skills/deploy");
    let items = skill_items("deploy", &[by_description, by_name], &[]);
    let titles: Vec<&str> = items.iter().map(|item| item.title.as_str()).collect();
    assert_eq!(titles, vec!["deploy", "zzz"]);
}

#[test]
fn mention_items_caps_kinds_under_all_and_uncaps_filtered() {
    let files: Vec<String> = (0..5).map(|i| format!("src/file{i}.rs")).collect();
    let threads: Vec<ThreadCandidate> = (0..5)
        .map(|i| ThreadCandidate {
            thread_id: format!("t{i}"),
            title: format!("Thread {i}"),
            snippet: String::new(),
            project_id: None,
            project_name: "Koko".to_string(),
        })
        .collect();
    let draft = ComposerDraft::default();
    let refs = DraftRefs::default();
    let all = mention_items("", AtFilter::All, &files, &threads, &[], &draft, &refs);
    assert_eq!(all.iter().filter(|i| i.section == "Files").count(), 3);
    assert_eq!(all.iter().filter(|i| i.section == "Threads").count(), 3);
    let only_files = mention_items("", AtFilter::Files, &files, &threads, &[], &draft, &refs);
    assert_eq!(only_files.len(), 5);
    assert!(only_files.iter().all(|i| i.section == "Files"));
}

#[test]
fn mention_items_attached_group_leads_and_toggles_off() {
    let draft = ComposerDraft {
        text: "see @image1 and @src/main.rs".to_string(),
        attachments: vec![attachment("image1", "asset-1")],
        quotes: Vec::new(),
    };
    let mut refs = DraftRefs::default();
    refs.file_paths.insert("src/main.rs".to_string());
    let items = mention_items(
        "",
        AtFilter::All,
        &["src/main.rs".to_string()],
        &[],
        &[],
        &draft,
        &refs,
    );
    let attached: Vec<&CompletionItem> = items.iter().filter(|i| i.attached).collect();
    assert_eq!(attached.len(), 2);
    assert!(attached.iter().all(|i| i.section == "Attached"));
    assert!(matches!(
        &attached[0].action,
        CompletionAction::RemoveToken { token } if token == "@image1"
    ));
    assert_eq!(attached[0].icon, "image");
    // The attachment is not offered again as a Files row while
    // its token is in the text.
    assert!(
        !items
            .iter()
            .any(|i| matches!(&i.action, CompletionAction::Attachment { .. }))
    );
}

#[test]
fn mention_items_plugins_rank_and_skip_disabled() {
    let mut beta = skill("beta", "/plugins/beta");
    beta.scope = SkillScope::Plugin;
    let mut alpha = skill("alpha", "/plugins/alpha");
    alpha.scope = SkillScope::Plugin;
    let mut disabled = skill("alphabet", "/plugins/alphabet");
    disabled.scope = SkillScope::Plugin;
    disabled.enabled = false;
    let draft = ComposerDraft::default();
    let refs = DraftRefs::default();
    let items = mention_items(
        "alph",
        AtFilter::Plugins,
        &[],
        &[],
        &[beta, alpha, disabled],
        &draft,
        &refs,
    );
    let titles: Vec<&str> = items.iter().map(|item| item.title.as_str()).collect();
    assert_eq!(titles, vec!["alpha"]);
    assert!(matches!(
        &items[0].action,
        CompletionAction::Plugin { name, .. } if name == "alpha"
    ));
}

#[test]
fn mention_items_plugin_ties_break_by_name_then_path() {
    // Equal scores (empty query) must not list in daemon
    // order: tied plugins order by name, then path, so the
    // popover cannot flip rows between reads.
    let plugin = |name: &str, path: &str| {
        let mut item = skill(name, path);
        item.scope = SkillScope::Plugin;
        item
    };
    let draft = ComposerDraft::default();
    let refs = DraftRefs::default();
    for skills in [
        vec![
            plugin("beta", "/plugins/beta"),
            plugin("alpha", "/plugins/zeta"),
            plugin("alpha", "/plugins/alpha"),
        ],
        vec![
            plugin("alpha", "/plugins/alpha"),
            plugin("alpha", "/plugins/zeta"),
            plugin("beta", "/plugins/beta"),
        ],
    ] {
        let items = mention_items("", AtFilter::Plugins, &[], &[], &skills, &draft, &refs);
        let keys: Vec<(&str, &str)> = items
            .iter()
            .map(|item| match &item.action {
                CompletionAction::Plugin { name, path, .. } => (name.as_str(), path.as_str()),
                other => panic!("expected plugin row, got {other:?}"),
            })
            .collect();
        assert_eq!(
            keys,
            [
                ("alpha", "/plugins/alpha"),
                ("alpha", "/plugins/zeta"),
                ("beta", "/plugins/beta"),
            ]
        );
    }
}

#[test]
fn secret_range_is_half_open_on_the_value() {
    let anthropic = format!("sk-ant-api03-{}", fake_key(88, 7));
    let text = format!("xx {anthropic} yy");
    let found = find_secret(&text).expect("match");
    let (vs, ve) = (found.value_start, found.value_end);
    assert_eq!((vs, ve), (3, 3 + anthropic.len()));
    // A range merely touching the value does not overlap it.
    assert!(find_secret_in_range(&text, 0, vs).is_none());
    assert!(find_secret_in_range(&text, ve, utf16_len(&text)).is_none());
    // One unit of overlap on either side is enough.
    assert!(find_secret_in_range(&text, 0, vs + 1).is_some());
    assert!(find_secret_in_range(&text, ve - 1, ve).is_some());
    // Empty and reversed ranges match nothing.
    assert!(find_secret_in_range(&text, vs, vs).is_none());
    assert!(find_secret_in_range(&text, ve, vs).is_none());
    assert!(find_secret_in_range("", 0, 0).is_none());
}

#[test]
fn secret_range_offsets_are_utf16_and_pick_earliest() {
    let first = format!("sk-ant-api03-{}", fake_key(88, 7));
    let second = format!("ghp_{}", fake_key(36, 5));
    // The emoji is two UTF-16 units, so the value starts at 3.
    let text = format!("\u{1f600} {first} and {second}");
    let found = find_secret(&text).expect("first wins");
    assert_eq!(found.value, first);
    assert_eq!(found.value_start, 3);
    // A range covering only the second secret returns that one.
    let second_start = utf16_len(&text) - second.len();
    let found = find_secret_in_range(&text, second_start, utf16_len(&text)).expect("second");
    assert_eq!(found.value, second);
    assert_eq!(found.provider, "GitHub");
}

#[test]
fn secret_quoted_assignment_range_includes_closing_quote() {
    let anthropic = format!("sk-ant-api03-{}", fake_key(88, 7));
    for quote in ['"', '\''] {
        let text = format!("MY_KEY={quote}{anthropic}{quote} done");
        let found = find_secret(&text).expect("quoted assignment");
        assert_eq!(found.name, "MY_KEY");
        assert_eq!(
            &text[utf16_to_byte(&text, found.start)..utf16_to_byte(&text, found.end)],
            format!("MY_KEY={quote}{anthropic}{quote}")
        );
        assert_eq!(
            &text[utf16_to_byte(&text, found.value_start)..utf16_to_byte(&text, found.value_end)],
            anthropic
        );
    }
    // A mismatched closing quote is not swallowed into the range.
    let text = format!("MY_KEY=\"{anthropic}' done");
    let found = find_secret(&text).expect("mismatched quote");
    assert_eq!(found.end, found.value_end);
}

#[test]
fn structured_tokens_sort_dedupe_and_suppress_ambiguity() {
    let mut draft = ComposerDraft::default();
    draft.attachments.push(attachment("image1", "asset-1"));
    let mut unready = attachment("image2", "asset-2");
    unready.asset_id = None;
    draft.attachments.push(unready);
    let mut refs = DraftRefs::default();
    refs.file_paths.insert("src/main.rs".to_string());
    refs.thread_refs.push(ThreadRef {
        token: "@\"Plan\"".to_string(),
        thread_id: "t1".to_string(),
        title: "Plan".to_string(),
        project_id: None,
    });
    // Same token text picked for a different identity: ambiguous,
    // so it stays plain text.
    refs.mention_refs.push(MentionRef {
        token: "@\"Plan\"".to_string(),
        name: "Plan".to_string(),
        path: "notes/plan".to_string(),
        display_name: None,
    });
    let text = "@image1 see @src/main.rs, @\"Plan\" and @image2 $deploy";
    let tokens = structured_tokens(text, &draft, &refs, &[skill("deploy", "/skills/deploy")]);
    let kinds: Vec<TokenKind> = tokens.iter().map(|t| t.kind).collect();
    // @image2 has no asset yet and @"Plan" is ambiguous: both plain.
    assert_eq!(
        kinds,
        vec![TokenKind::Attachment, TokenKind::File, TokenKind::Skill]
    );
    for token in &tokens {
        assert!(token.start < token.end && token.end <= text.len());
    }
    assert_eq!(&text[tokens[1].start..tokens[1].end], "@src/main.rs");
    // Empty inputs produce no tokens, even with refs present.
    assert!(structured_tokens("", &draft, &refs, &[]).is_empty());
    assert!(
        structured_tokens(
            "plain text",
            &ComposerDraft::default(),
            &DraftRefs::default(),
            &[]
        )
        .is_empty()
    );
}

#[test]
fn structured_tokens_case_and_boundary_rules() {
    let skills = [skill("Deploy", "/skills/deploy")];
    let draft = ComposerDraft::default();
    let refs = DraftRefs::default();
    // Skill names match case-insensitively at a boundary.
    let tokens = structured_tokens("run $DEPLOY now", &draft, &refs, &skills);
    assert_eq!(tokens.len(), 1);
    assert_eq!(tokens[0].kind, TokenKind::Skill);
    // Glued to other text or followed by a word char: no token.
    assert!(structured_tokens("run x$deploy now", &draft, &refs, &skills).is_empty());
    assert!(structured_tokens("run $deployment now", &draft, &refs, &skills).is_empty());
    // Disabled and blank-named skills never tokenize.
    let mut disabled = skill("deploy", "/skills/deploy");
    disabled.enabled = false;
    assert!(structured_tokens("$deploy", &draft, &refs, &[disabled]).is_empty());
    assert!(structured_tokens("$", &draft, &refs, &[skill("  ", "/skills/x")]).is_empty());
}

#[test]
fn stash_preview_fallbacks_truncate_like_text() {
    let entry = |text: &str, quotes: Vec<QuoteChip>| StashEntry {
        id: "e".to_string(),
        at: String::new(),
        text: text.to_string(),
        attachments: Vec::new(),
        quotes,
        refs: DraftRefs::default(),
        thread_id: None,
        machine: String::new(),
    };
    // A quote-only draft previews the quote, capped at the
    // same 80 chars as draft text (a quote chip can hold
    // thousands of chars; the list row must not).
    let long_quote =
        QuoteChip::new("q".to_string(), &"word ".repeat(40), "t".to_string(), 1).expect("quote");
    let preview = entry("   ", vec![long_quote]).preview();
    assert_eq!(preview.chars().count(), 80);
    assert!(preview.ends_with('\u{2026}'));
    // Exactly 80 chars is not truncated; 81 is.
    assert_eq!(entry(&"x".repeat(80), Vec::new()).preview().len(), 80);
    let preview = entry(&"x".repeat(81), Vec::new()).preview();
    assert_eq!(preview.chars().count(), 80);
    assert!(preview.ends_with('\u{2026}'));
    // A cut landing just after a space puts the ellipsis
    // after the word, not after a trailing blank.
    let preview = entry(&format!("{} more words here", "x".repeat(78)), Vec::new()).preview();
    assert_eq!(preview, format!("{}\u{2026}", "x".repeat(78)));
    // Nothing to show at all.
    assert_eq!(entry(" \n ", Vec::new()).preview(), "Empty prompt");
    assert_eq!(stash_list_label(0), "Stashed prompts");
    assert_eq!(
        stash_empty_feedback("Ctrl+S"),
        "No stashed prompts yet \u{2014} Ctrl+S stashes the current draft"
    );
}

#[test]
fn command_items_query_caps_and_skills_only_scope() {
    let skills: Vec<SkillInfo> = (0..30)
        .map(|i| skill(&format!("alpha{i:02}"), &format!("/skills/alpha{i:02}")))
        .collect();
    let ctx = CommandContext {
        draft: false,
        free_chat: false,
        can_compact: true,
        can_clear: true,
    };
    // With a query the merged list caps at 16 rows.
    let items = command_items("alpha", ctx, &[], "codex", &skills, &[], CommandScope::All);
    assert_eq!(items.len(), 16);
    // SkillsOnly (the `$` trigger) never offers local/native
    // commands, even when a command name matches the query.
    let items = command_items(
        "settings",
        ctx,
        &[],
        "codex",
        &[skill("settings-helper", "/skills/settings-helper")],
        &[],
        CommandScope::SkillsOnly,
    );
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].section, "Skills");
    // Empty query in All scope is the fixed browse order: no
    // rank cap, commands before skills.
    let items = command_items("", ctx, &[], "codex", &skills, &[], CommandScope::All);
    assert!(items.len() > 16);
    assert_eq!(items[0].section, "Commands");
}

#[test]
fn fuzzy_score_gaps_and_case() {
    // Consecutive beats scattered; exact case beats folded.
    let tight = fuzzy_score("abc", "abc").unwrap();
    let scattered = fuzzy_score("abc", "axbxc").unwrap();
    assert!(tight > scattered);
    // Word-boundary hits earn their bonus back: a hyphenated
    // candidate outscores the same letters mid-word.
    assert!(fuzzy_score("abc", "a-b-c").unwrap() > scattered);
    assert!(fuzzy_score("abc", "ABC").unwrap() < tight);
    // A match late in a long candidate still matches, scoring
    // below the same match at the start.
    let late = fuzzy_score("abc", "xxxxxxxxxxxxxxxxxxxxabc").unwrap();
    assert!(late < tight);
    // Repeated query chars need repeated candidate chars.
    assert!(fuzzy_score("aaa", "aa").is_none());
    assert!(fuzzy_score("aaa", "banana").is_some());
}

#[test]
fn attachment_media_type_case_and_parameters() {
    // Media types are case-insensitive and may carry
    // parameters; neither spelling demotes an image chip.
    let mut image = attachment("photo", "asset-9");
    image.media_type = "Image/PNG".to_string();
    assert!(image.is_image());
    assert_eq!(image.kind(), AttachmentKind::Image);
    image.media_type = " image/png; charset=binary ".to_string();
    assert!(image.is_image());
    // A bare type with no subtype names no format.
    image.media_type = "image/".to_string();
    assert!(!image.is_image());
    assert_eq!(image.kind(), AttachmentKind::File);
    // Multibyte garbage must not panic on the prefix slice.
    image.media_type = "a\u{e9}\u{e9}\u{e9}".to_string();
    assert!(!image.is_image());
    // Pasted text with a parameterized, upper-case type.
    let mut pasted = attachment("file9", "asset-10");
    pasted.name = "pasted-text.txt".to_string();
    pasted.media_type = "TEXT/Plain; charset=utf-8".to_string();
    assert_eq!(pasted.kind(), AttachmentKind::PastedText);
}

#[test]
fn uuid_variant_bits_and_timestamp_truncation() {
    // All-ones randomness must still leave the version and
    // variant nibbles exact, in both shapes.
    let v7 = uuid_v7(u64::MAX, [0xff; 10]);
    assert_eq!(v7, "ffffffff-ffff-7fff-bfff-ffffffffffff");
    let v4 = uuid_v4([0xff; 16]);
    assert_eq!(v4, "ffffffff-ffff-4fff-bfff-ffffffffffff");
    // The v7 timestamp field is 48 bits: bits above it drop
    // instead of bleeding into the version nibble, and the
    // nil check is exact (no whitespace/case forgiveness).
    assert_eq!(
        uuid_v7(0x1_0000_0000_0000, [0; 10]),
        "00000000-0000-7000-8000-000000000000"
    );
    assert!(is_nil_uuid(""));
    assert!(!is_nil_uuid(" 00000000-0000-0000-0000-000000000000"));
    assert!(!is_nil_uuid("00000000-0000-0000-0000-000000000001"));
}

#[test]
fn stash_preview_skips_blank_attachment_names() {
    let mut entry = StashEntry {
        id: "e".to_string(),
        at: String::new(),
        text: "  ".to_string(),
        attachments: vec![attachment("a", "asset-1"), attachment("b", "asset-2")],
        quotes: Vec::new(),
        refs: DraftRefs::default(),
        thread_id: None,
        machine: String::new(),
    };
    entry.attachments[0].name = "   ".to_string();
    entry.attachments[1].name = " notes.txt ".to_string();
    assert_eq!(entry.preview(), "notes.txt");
    // No readable name at all: the quote/empty fallback,
    // never a bare ", " row.
    entry.attachments[1].name = String::new();
    assert_eq!(entry.preview(), "Empty prompt");
}

#[test]
fn stash_restore_over_cap_refuses_instead_of_dropping_current() {
    // A persisted stash over the cap (load never prunes):
    // restoring cannot auto-stash the current draft even
    // after the entry leaves, so it refuses untouched
    // rather than discarding the current draft.
    let entry = |id: String| StashEntry {
        id,
        at: String::new(),
        text: "stashed".to_string(),
        attachments: Vec::new(),
        quotes: Vec::new(),
        refs: DraftRefs::default(),
        thread_id: None,
        machine: String::new(),
    };
    let mut stash = PromptStash::new((0..=STASH_LIMIT).map(|i| entry(format!("e{i}"))).collect());
    let current = ComposerDraft {
        text: "current work".to_string(),
        ..ComposerDraft::default()
    };
    let context = || StashRestoreContext {
        thread_id: None,
        machine: String::new(),
        auto_id: "auto".to_string(),
        at: String::new(),
    };
    assert!(
        stash
            .restore("e0", &current, &DraftRefs::default(), context())
            .is_none()
    );
    assert_eq!(stash.len(), STASH_LIMIT + 1);
    // With an empty current draft nothing can be lost, so
    // the same over-cap restore proceeds.
    let (restored, _, auto) = stash
        .restore(
            "e0",
            &ComposerDraft::default(),
            &DraftRefs::default(),
            context(),
        )
        .expect("restore");
    assert_eq!(restored.text, "stashed");
    assert!(auto.is_none());
    // At exactly the cap the leaving entry frees the slot
    // the auto-stash needs.
    let (restored, _, auto) = stash
        .restore("e1", &current, &DraftRefs::default(), context())
        .expect("restore at cap");
    assert_eq!(restored.text, "stashed");
    assert_eq!(auto.as_deref(), Some("auto"));
}

#[test]
fn padded_or_cased_provider_kind_and_commands_still_gate() {
    assert_eq!(provider_label(" Claude-Code "), "Claude Code");
    assert_eq!(provider_label(" some-harness "), "some-harness");
    assert!(can_steer(" CODEX "));
    assert!(can_compact(" Omp ", ProviderSession::Present));
    assert!(!can_compact(" omp ", ProviderSession::Absent));
    let command = |name: &str, source: Option<&str>| ProviderCommand {
        name: name.to_string(),
        source: source.map(str::to_string),
        ..ProviderCommand::default()
    };
    // Blank/control/skill rows hide however padded; a real
    // row lists under its trimmed invocation.
    let specs = native_command_specs(
        &[
            command("  ", None),
            command(" Model ", None),
            command("review", Some(" Skill ")),
            command(" stats ", None),
            command(" review-code ", None),
        ],
        " OMP ",
    );
    assert_eq!(specs.len(), 1);
    assert_eq!(specs[0].name, "review-code");
    assert_eq!(specs[0].invocation, "review-code");
    // ACP skills: padded kind/name, blank description is none.
    let skills = agent_command_skills(
        &[ProviderCommand {
            name: " $deploy ".into(),
            description: "  ".into(),
            ..ProviderCommand::default()
        }],
        " ACP ",
    );
    assert_eq!(skills.len(), 1);
    assert_eq!(skills[0].name, "deploy");
    assert!(skills[0].description.is_none());
}

#[test]
fn blank_skill_and_token_identities_name_nothing() {
    // Blank display name/description/plugin/home: the row
    // falls back to the invocation name, stays in the own
    // group, and keeps its scope label. A blank invocation
    // name never gets a row at all.
    let mut blank = skill("review", "/skills/review");
    blank.display_name = Some("   ".into());
    blank.description = Some("  ".into());
    blank.plugin = Some(" ".into());
    blank.home = Some(serde_json::json!("  "));
    let items = skill_items("", &[blank, skill("  ", "/skills/blank")], &[]);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].section, "Skills");
    assert_eq!(items[0].title, "review");
    assert_eq!(items[0].detail, "");
    assert_eq!(items[0].trailing, "User");
    // Null/false homes are also no other agent; a real home is.
    for home in [serde_json::Value::Null, serde_json::json!(false)] {
        let mut item = skill("review", "/skills/review");
        item.home = Some(home);
        assert_eq!(skill_items("", &[item], &[])[0].section, "Skills");
    }
    // Blank attachment asset/label, blank thread/mention
    // identities, and blank file paths tokenize nothing —
    // in particular not every bare `@` in the draft.
    let mut draft = ComposerDraft::default();
    draft.attachments.push(attachment("  ", "asset-1"));
    draft.attachments.push(attachment("image1", "  "));
    let mut refs = DraftRefs::default();
    refs.file_paths.insert("  ".into());
    refs.thread_refs.push(ThreadRef {
        token: "@\"Plan\"".into(),
        thread_id: " ".into(),
        title: "Plan".into(),
        project_id: None,
    });
    refs.mention_refs.push(MentionRef {
        token: "@notes".into(),
        name: "notes".into(),
        path: " ".into(),
        display_name: None,
    });
    assert!(structured_tokens("@ @image1 @\"Plan\" @notes", &draft, &refs, &[]).is_empty());
    // Two plugins with blank paths must not collapse into
    // one identity; neither tokenizes.
    let mut plugin_a = skill("acme", "  ");
    plugin_a.scope = SkillScope::Plugin;
    let mut plugin_b = skill("globex", "");
    plugin_b.scope = SkillScope::Plugin;
    assert!(
        structured_tokens(
            "@acme @globex",
            &ComposerDraft::default(),
            &DraftRefs::default(),
            &[plugin_a, plugin_b]
        )
        .is_empty()
    );
    // A padded skill name still tokenizes under its real name.
    let tokens = structured_tokens(
        "run $review now",
        &ComposerDraft::default(),
        &DraftRefs::default(),
        &[skill(" review ", "/skills/review")],
    );
    assert_eq!(tokens.len(), 1);
    assert!(matches!(
        &tokens[0].part,
        ContentPart::Skill { name, .. } if name == "review"
    ));
    // A blank external send-gate reason disables nothing.
    let gate = send_gate(SendGateInputs {
        connected: true,
        external_reason: Some("   "),
        ..Default::default()
    });
    assert!(gate.enabled);
    assert_eq!(gate.reason, None);
}

#[test]
fn blank_and_padded_attachment_identities_name_nothing() {
    // Media reading is one rule: padded/cased image types get
    // image labels, a bare `image/` does not.
    let none = std::collections::BTreeSet::new();
    assert_eq!(next_attachment_label(" IMAGE/PNG ", &none), "image1");
    assert_eq!(next_attachment_label("image/", &none), "file1");
    assert_eq!(next_attachment_label("image/;x", &none), "file1");
    // A padded label still occupies its trimmed name, so the
    // next image cannot reuse it; blank labels occupy nothing.
    let mut draft = ComposerDraft::default();
    draft.attachments.push(attachment(" image1 ", "a1"));
    draft.attachments.push(attachment("  ", "a2"));
    assert_eq!(
        next_attachment_label("image/png", &draft.taken_labels()),
        "image2"
    );
    // Padded/cased synthetic paste names still read as pastes.
    let mut pasted = attachment("file1", "a3");
    pasted.name = " Pasted-Text.TXT ".to_string();
    pasted.media_type = " Text/Plain ".to_string();
    assert_eq!(pasted.kind(), AttachmentKind::PastedText);
    assert_eq!(pasted.chip_title(), "Pasted text");
    // Blank names title as a generic attachment; padding is
    // not title, and none of it rides the wire part.
    let mut blank = attachment("file2", " a4 ");
    blank.name = "   ".to_string();
    blank.media_type = " application/pdf ".to_string();
    assert_eq!(blank.chip_title(), "Attachment");
    assert!(matches!(
        blank.part(),
        ContentPart::Attachment { ref asset_id, ref name, ref media_type, .. }
            if asset_id == "a4" && name.is_empty() && media_type == "application/pdf"
    ));
    let mut padded = attachment("file3", "a5");
    padded.name = " report.pdf ".to_string();
    assert_eq!(padded.chip_title(), "report.pdf");
    // Quote ids trim; a negative seq names no jump target.
    let chip = QuoteChip::new(" q1 ".into(), "hi", " t1 ".into(), -5).unwrap();
    assert_eq!(chip.id, "q1");
    assert_eq!(chip.source_thread_id, "t1");
    assert_eq!(chip.source_seq, 0);
}

#[test]
fn blank_pending_queue_and_stash_ids_never_collapse() {
    use koko_protocol::composer::QueuedMessage;
    use koko_protocol::transcript::UserMessage;
    let send = |id: &str, thread: &str| PendingSend {
        message_id: id.to_string(),
        thread_id: thread.to_string(),
        parts: Vec::new(),
        state: PendingState::Sending,
        delivery: Delivery::Send,
        created_ms: 0,
    };
    let mut pending = PendingSends::default();
    pending.add(send("", "t1"));
    pending.add(send("  ", "t1"));
    pending.add(send(" m1 ", " t1 "));
    // Blank-id sends keep separate slots; blank lookups and
    // removals match nothing, padded ones match trimmed.
    assert_eq!(pending.sends.len(), 3);
    assert!(pending.get("").is_none());
    pending.remove(" ");
    assert_eq!(pending.sends.len(), 3);
    assert!(pending.get("m1").is_some());
    assert_eq!(pending.for_thread("t1").len(), 3);
    assert!(pending.for_thread(" ").is_empty());
    pending.fail("m1", "  ".to_string());
    assert_eq!(
        pending.get("m1").unwrap().failure_line().as_deref(),
        Some("Your message is saved.")
    );
    // Queue: duplicate ids dedupe last-wins, blank ids keep
    // separate rows and cannot be upserted/removed by name.
    let queued = |id: &str, text: &str| QueuedMessage {
        id: id.to_string(),
        thread_id: "t1".to_string(),
        message: UserMessage {
            parts: vec![ContentPart::Text {
                text: text.to_string(),
            }],
        },
    };
    let mut queue = QueueState::default();
    queue.replace(vec![
        queued("q1", "one"),
        queued("", "blank a"),
        queued(" q1 ", "one v2"),
        queued(" ", "blank b"),
    ]);
    assert_eq!(queue.items.len(), 3);
    assert_eq!(QueueState::item_text(&queue.items[0]), "one v2");
    queue.upsert(queued("", "blank c"));
    assert_eq!(queue.items.len(), 4);
    queue.remove("");
    assert_eq!(queue.items.len(), 4);
    queue.editing = Some("  ".to_string());
    queue.replace(queue.items.clone());
    assert_eq!(queue.editing, None);
    // Stash: blank lookups take nothing; padded ids match.
    let mut stash = PromptStash::default();
    let draft = ComposerDraft {
        text: "hi".to_string(),
        ..ComposerDraft::default()
    };
    stash
        .stash_draft(
            " s1 ".to_string(),
            " now ".to_string(),
            &draft,
            &DraftRefs::default(),
            Some("  ".to_string()),
            " desk ".to_string(),
        )
        .unwrap();
    assert_eq!(stash.entries()[0].id, "s1");
    assert_eq!(stash.entries()[0].thread_id, None);
    assert_eq!(stash.entries()[0].machine, "desk");
    assert!(stash.get("").is_none());
    assert!(!stash.remove(" "));
    assert!(stash.get(" s1 ").is_some());
    assert_eq!(stash_empty_feedback("  "), "No stashed prompts yet");
    // External gate reasons trim instead of leaking padding.
    let gate = send_gate(SendGateInputs {
        connected: true,
        external_reason: Some("  Waiting for the machine.  "),
        ..Default::default()
    });
    assert_eq!(gate.reason.as_deref(), Some("Waiting for the machine."));
}

#[test]
fn blank_mention_identities_occupy_no_rows() {
    let threads = vec![
        ThreadCandidate {
            thread_id: "  ".to_string(),
            title: "Ghost".to_string(),
            snippet: String::new(),
            project_id: None,
            project_name: String::new(),
        },
        ThreadCandidate {
            thread_id: " t1 ".to_string(),
            title: "  ".to_string(),
            snippet: " snip ".to_string(),
            project_id: Some(" ".to_string()),
            project_name: " Koko ".to_string(),
        },
    ];
    let mut plugin = skill("  ", "/plugins/ghost");
    plugin.scope = SkillScope::Plugin;
    let mut named = skill(" alpha ", " /plugins/alpha ");
    named.scope = SkillScope::Plugin;
    named.display_name = Some("  ".to_string());
    named.description = Some(" does things ".to_string());
    let mut draft = ComposerDraft {
        text: "see @image1".to_string(),
        attachments: vec![attachment(" image1 ", "a1"), attachment(" ", "a2")],
        quotes: Vec::new(),
    };
    draft.attachments[0].name = "  ".to_string();
    let items = mention_items(
        "",
        AtFilter::All,
        &[" ".to_string(), "src/main.rs".to_string()],
        &threads,
        &[plugin, named],
        &draft,
        &DraftRefs::default(),
    );
    let titles: Vec<&str> = items.iter().map(|i| i.title.as_str()).collect();
    assert!(!titles.contains(&"Ghost"));
    assert!(titles.contains(&"Untitled"));
    assert!(titles.contains(&"alpha"));
    assert!(titles.contains(&"Attachment"));
    assert!(items.iter().all(|i| !i.title.trim().is_empty()));
    let thread = items.iter().find(|i| i.section == "Threads").unwrap();
    assert!(matches!(
        &thread.action,
        CompletionAction::Thread { thread_id, project_id, .. }
            if thread_id == "t1" && project_id.is_none()
    ));
    let plugin = items.iter().find(|i| i.section == "Plugins").unwrap();
    assert_eq!(plugin.detail, "does things");
    assert!(matches!(
        &plugin.action,
        CompletionAction::Plugin { name, path, display_name }
            if name == "alpha" && path == "/plugins/alpha" && display_name.is_none()
    ));
}

#[test]
fn padded_asset_and_blank_part_identities_do_not_duplicate() {
    // A padded asset id mentioned by label appends once, not
    // once as the token part and again as unmentioned.
    let mut draft = ComposerDraft {
        text: "see @image1".to_string(),
        attachments: vec![attachment(" image1 ", " a1 ")],
        quotes: Vec::new(),
    };
    draft.attachments.push(attachment("file1", "  "));
    let parts = assemble_parts(&draft, &DraftRefs::default(), &[]);
    let assets: Vec<&str> = parts
        .iter()
        .filter_map(|p| match p {
            ContentPart::Attachment { asset_id, .. } => Some(asset_id.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(assets, ["a1"]);
    // Restoring parts: blank identities mint no tokens/refs,
    // duplicate assets restore once, blank assets need
    // re-attach, inline image size ignores base64 padding.
    let parts = vec![
        ContentPart::FileMention {
            path: " ".to_string(),
        },
        ContentPart::ThreadReference {
            thread_id: " ".to_string(),
            title: "Ghost".to_string(),
            project_id: None,
        },
        ContentPart::Skill {
            name: " ".to_string(),
            path: "/skills/ghost".to_string(),
        },
        ContentPart::Mention {
            name: "alpha".to_string(),
            path: " ".to_string(),
            display_name: None,
        },
        ContentPart::Attachment {
            asset_id: "a1".to_string(),
            name: "x.png".to_string(),
            media_type: "image/png".to_string(),
            size: 10,
        },
        ContentPart::Attachment {
            asset_id: " a1 ".to_string(),
            name: "x.png".to_string(),
            media_type: "image/png".to_string(),
            size: 10,
        },
        ContentPart::Attachment {
            asset_id: " ".to_string(),
            name: "y.png".to_string(),
            media_type: "image/png".to_string(),
            size: 10,
        },
        ContentPart::Image {
            media_type: "image/png".to_string(),
            data: "aGVs\nbG8=".to_string(),
        },
    ];
    let (draft, refs) = draft_from_parts(&parts);
    assert_eq!(draft.text, "");
    assert!(refs.file_paths.is_empty());
    assert_eq!(refs.thread_refs.len(), 0);
    assert_eq!(refs.mention_refs.len(), 0);
    assert_eq!(draft.attachments.len(), 3);
    assert!(matches!(draft.attachments[0].state, AttachmentState::Ready));
    assert!(matches!(
        draft.attachments[1].state,
        AttachmentState::Failed(_)
    ));
    assert_eq!(draft.attachments[1].asset_id, None);
    assert_eq!(draft.attachments[2].size, 5);
    // A padded skill name still converts typed /name.
    let parts = convert_typed_slash_skills(
        vec![ContentPart::Text {
            text: "/review now".to_string(),
        }],
        &[skill(" review ", " /skills/review ")],
    );
    assert!(matches!(
        &parts[0],
        ContentPart::Skill { name, path } if name == "review" && path == "/skills/review"
    ));
}

#[test]
fn native_command_specs_dedupe_padded_and_cased_duplicates() {
    let command = |name: &str, source: Option<&str>, description: &str| ProviderCommand {
        name: name.to_string(),
        source: source.map(str::to_string),
        description: description.to_string(),
        ..ProviderCommand::default()
    };
    // First listing wins; a hidden skill-source copy does
    // not consume the name for the real command after it.
    let specs = native_command_specs(
        &[
            command("review", Some("skill"), "hidden"),
            command(" Review ", None, "  Review the diff  "),
            command("review", None, "duplicate"),
            command("REVIEW", None, "duplicate"),
            command("ship", None, "Ship it"),
        ],
        "codex",
    );
    let names: Vec<&str> = specs.iter().map(|s| s.invocation.as_str()).collect();
    assert_eq!(names, ["Review", "ship"]);
    assert_eq!(specs[0].description, "Review the diff");
}

#[test]
fn stash_preview_reads_past_blank_quotes_and_caps_names() {
    let quote = |text: &str| QuoteChip {
        id: "q".to_string(),
        text: text.to_string(),
        truncated: false,
        source_thread_id: "t1".to_string(),
        source_seq: 1,
        comment: String::new(),
    };
    let entry = |attachments: Vec<DraftAttachment>, quotes: Vec<QuoteChip>| StashEntry {
        id: "e".to_string(),
        at: String::new(),
        text: "  ".to_string(),
        attachments,
        quotes,
        refs: DraftRefs::default(),
        thread_id: None,
        machine: String::new(),
    };
    // A blank first quote must not preview as empty when a
    // later quote has words.
    assert_eq!(
        entry(Vec::new(), vec![quote("  "), quote("real words")]).preview(),
        "real words"
    );
    // Attachment names get the same one-line cap as text.
    let mut long = attachment("file1", "asset-1");
    long.name = "a".repeat(120);
    let preview = entry(vec![long], Vec::new()).preview();
    assert_eq!(preview.chars().count(), 80);
    assert!(preview.ends_with('\u{2026}'));
}

#[test]
fn stash_blank_ids_never_strand_a_draft() {
    let draft = ComposerDraft {
        text: "keep me".to_string(),
        ..ComposerDraft::default()
    };
    let mut stash = PromptStash::default();
    // A blank id could never be restored or deleted, so the
    // stash refuses and the composer keeps the draft.
    assert_eq!(
        stash.stash_draft(
            "  ".to_string(),
            String::new(),
            &draft,
            &DraftRefs::default(),
            None,
            String::new(),
        ),
        Err(STASH_BLANK_ID_ERROR)
    );
    assert!(stash.is_empty());

    // Restoring over a live draft with a blank auto-stash id
    // refuses untouched instead of stranding the live draft.
    stash
        .stash_draft(
            "a".to_string(),
            String::new(),
            &draft,
            &DraftRefs::default(),
            None,
            String::new(),
        )
        .unwrap();
    let current = ComposerDraft {
        text: "live work".to_string(),
        ..ComposerDraft::default()
    };
    assert!(
        stash
            .restore(
                "a",
                &current,
                &DraftRefs::default(),
                StashRestoreContext {
                    thread_id: None,
                    machine: String::new(),
                    auto_id: " ".to_string(),
                    at: String::new(),
                },
            )
            .is_none()
    );
    assert_eq!(stash.len(), 1, "entry stays put on refusal");
    // A padded auto id reports the trimmed stored spelling.
    let (_, _, auto) = stash
        .restore(
            "a",
            &current,
            &DraftRefs::default(),
            StashRestoreContext {
                thread_id: None,
                machine: String::new(),
                auto_id: " auto ".to_string(),
                at: String::new(),
            },
        )
        .unwrap();
    assert_eq!(auto.as_deref(), Some("auto"));
    assert!(stash.get("auto").is_some());
}

#[test]
fn completion_duplicate_rows_collapse_to_one() {
    // The same skill from the synthetic list and the catalog
    // is one row; the same name at another path is distinct.
    let synthetic = skill("deploy", "/skills/deploy");
    let catalog = skill("deploy", "/skills/deploy");
    let elsewhere = skill("deploy", "/other/deploy");
    let items = skill_items("deploy", &[catalog, elsewhere], &[synthetic]);
    assert_eq!(items.len(), 2);

    // Duplicate thread/file candidates do not eat the
    // capped rows under All, and duplicate attached tokens
    // toggle once.
    let candidate = |id: &str| ThreadCandidate {
        thread_id: id.to_string(),
        title: format!("Thread {id}"),
        snippet: String::new(),
        project_id: None,
        project_name: "Koko".to_string(),
    };
    let draft = ComposerDraft {
        text: "see @image1".to_string(),
        attachments: vec![attachment("image1", "a1"), attachment("image1", "a2")],
        quotes: Vec::new(),
    };
    let items = mention_items(
        "",
        AtFilter::All,
        &[
            "src/a.rs".to_string(),
            "src/a.rs".to_string(),
            "src/b.rs".to_string(),
            "src/c.rs".to_string(),
        ],
        &[
            candidate("t1"),
            candidate("t1"),
            candidate("t2"),
            candidate("t3"),
        ],
        &[],
        &draft,
        &DraftRefs::default(),
    );
    assert_eq!(items.iter().filter(|i| i.section == "Attached").count(), 1);
    assert_eq!(items.iter().filter(|i| i.section == "Threads").count(), 3);
    assert_eq!(items.iter().filter(|i| i.section == "Files").count(), 3);
}

#[test]
fn mention_items_padded_tokens_and_files_dedupe() {
    // A padded thread ref toggles the trimmed token in the
    // text, once, even listed twice.
    let draft = ComposerDraft {
        text: "see @\"Same\" now".to_string(),
        ..Default::default()
    };
    let mut refs = DraftRefs::default();
    for id in ["t1", "t1"] {
        refs.thread_refs.push(ThreadRef {
            token: " @\"Same\" ".to_string(),
            thread_id: id.to_string(),
            title: "Same".to_string(),
            project_id: None,
        });
    }
    let items = mention_items("", AtFilter::All, &[], &[], &[], &draft, &refs);
    assert_eq!(items.len(), 1);
    assert!(matches!(
        &items[0].action,
        CompletionAction::RemoveToken { token } if token == "@\"Same\""
    ));

    // A padded copy of a file path is the same Files row;
    // the first spelling wins.
    let files = vec![
        "src/main.rs".to_string(),
        " src/main.rs ".to_string(),
        "src/lib.rs".to_string(),
    ];
    let items = mention_items(
        "",
        AtFilter::Files,
        &files,
        &[],
        &[],
        &ComposerDraft::default(),
        &DraftRefs::default(),
    );
    let titles: Vec<&str> = items.iter().map(|i| i.title.as_str()).collect();
    assert_eq!(titles, vec!["src/main.rs", "src/lib.rs"]);
}

#[test]
fn mention_items_padded_file_paths_toggle_and_offer_trimmed() {
    // A padded attached file ref toggles the trimmed token
    // in the text (it previously matched nothing), once.
    let draft = ComposerDraft {
        text: "see @src/main.rs now".to_string(),
        ..Default::default()
    };
    let mut refs = DraftRefs::default();
    refs.file_paths.insert(" src/main.rs ".to_string());
    refs.file_paths.insert("src/main.rs".to_string());
    let items = mention_items("", AtFilter::All, &[], &[], &[], &draft, &refs);
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(items[0].title, "src/main.rs");
    assert!(matches!(
        &items[0].action,
        CompletionAction::RemoveToken { token } if token == "@src/main.rs"
    ));

    // A padded Files candidate is offered (and inserted)
    // under its trimmed spelling, not the padded one.
    let files = vec![" src/lib.rs ".to_string()];
    let items = mention_items(
        "",
        AtFilter::Files,
        &files,
        &[],
        &[],
        &ComposerDraft::default(),
        &DraftRefs::default(),
    );
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "src/lib.rs");
    assert!(matches!(
        &items[0].action,
        CompletionAction::File { path } if path == "src/lib.rs"
    ));
}

#[test]
fn skill_items_ties_break_by_trimmed_name_then_path() {
    // Equal scores must not flip with daemon order: the
    // plugin lane already tie-breaks this way, the skill
    // lane sorted on the untrimmed name alone.
    let items = skill_items(
        "",
        &[
            skill("deploy", "/skills/b-deploy"),
            skill(" beta", "/skills/beta"),
            skill("deploy", "/skills/a-deploy"),
            skill("alpha", "/skills/alpha"),
        ],
        &[],
    );
    let rows: Vec<(&str, &str)> = items
        .iter()
        .map(|item| match &item.action {
            CompletionAction::Skill { name, path } => (name.as_str(), path.as_str()),
            _ => panic!("skill row expected"),
        })
        .collect();
    assert_eq!(
        rows,
        vec![
            ("alpha", "/skills/alpha"),
            ("beta", "/skills/beta"),
            ("deploy", "/skills/a-deploy"),
            ("deploy", "/skills/b-deploy"),
        ]
    );
}

#[test]
fn structured_tokens_trim_picked_file_paths() {
    // A padded picked path is the same file the mention
    // menu offers trimmed; it must tokenize the trimmed
    // token and carry the trimmed path on the wire part.
    let mut refs = DraftRefs::default();
    refs.file_paths.insert(" src/main.rs ".to_string());
    let tokens = structured_tokens(
        "see @src/main.rs now",
        &ComposerDraft::default(),
        &refs,
        &[],
    );
    assert_eq!(tokens.len(), 1);
    assert_eq!(tokens[0].kind, TokenKind::File);
    assert!(matches!(
        &tokens[0].part,
        ContentPart::FileMention { path } if path == "src/main.rs"
    ));
}
