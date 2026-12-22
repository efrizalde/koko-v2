use serde_json::{Value, json};

use super::*;
use crate::settings_model::CoordinatorAutonomy;

fn status(kind: &str, modes: Vec<PermissionMode>) -> ProviderStatus {
    ProviderStatus {
        kind: kind.to_string(),
        display_name: kind.to_string(),
        available: true,
        binary_path: None,
        version: None,
        unavailable_reason: None,
        supported_permission_modes: modes,
        supports_fork: false,
        supports_model_switch: false,
        supports_effort_switch: false,
        supported_efforts: vec!["low".to_string(), "high".to_string()],
        models: Vec::new(),
        instances: vec!["default".to_string()],
    }
}

#[test]
fn draft_keys_and_validation() {
    let mut draft =
        CoordinatorDraft::coordinator(Some("p1".to_string()), Some("Alpha".to_string()));
    assert_eq!(draft.draft_key(), "coordinator:p1");
    assert_eq!(draft.eyebrow(), DRAFT_EYEBROW);
    assert_eq!(draft.validate_send("ship it", DraftContent::Text), Ok(()));
    assert_eq!(
        draft.validate_send("", DraftContent::ImageOnly),
        Err(IMAGE_ONLY_REASON)
    );
    draft.pick_project("p2".to_string(), "Beta".to_string());
    assert_eq!(draft.purpose, DraftPurpose::Coordinator);
    // Padded ids key the same draft; blank ids are no
    // project, and placeholder names trim or fall back.
    let padded =
        CoordinatorDraft::coordinator(Some(" p1 ".to_string()), Some(" Alpha ".to_string()));
    assert_eq!(padded.draft_key(), "coordinator:p1");
    let blank = CoordinatorDraft::coordinator(Some("  ".to_string()), None);
    assert_eq!(blank.draft_key(), "coordinator:none");
    let thread = CoordinatorDraft {
        purpose: DraftPurpose::Thread,
        project_id: Some(" ".to_string()),
        project_name: Some("  ".to_string()),
    };
    assert_eq!(thread.draft_key(), "project:free");
    assert_eq!(thread.placeholder(), "What should we work on?");
    let named = CoordinatorDraft {
        purpose: DraftPurpose::Thread,
        project_id: Some(" p1 ".to_string()),
        project_name: Some(" Alpha ".to_string()),
    };
    assert_eq!(named.draft_key(), "project:p1");
    assert_eq!(named.placeholder(), "What should we work on in Alpha?");
    let no_project = CoordinatorDraft::coordinator(None, None);
    assert_eq!(
        no_project.validate_send("hi", DraftContent::Text),
        Err(NO_PROJECT_REASON)
    );
}

#[test]
fn target_validation_defaults_supervised() {
    let statuses = vec![status(
        "claude-code",
        vec![PermissionMode::Supervised, PermissionMode::Auto],
    )];
    let target = CoordinatorTarget {
        provider: ProviderInstance {
            kind: "claude-code".to_string(),
            instance: String::new(),
        },
        model: None,
        effort: Some("high".to_string()),
        permission_mode: None,
    };
    let validated = validate_target(&target, &statuses).expect("valid");
    assert_eq!(validated.permission_mode, Some(PermissionMode::Supervised));
    assert_eq!(validated.provider.instance, "default");
    let bad_effort = CoordinatorTarget {
        effort: Some("max".to_string()),
        ..target.clone()
    };
    assert_eq!(
        validate_target(&bad_effort, &statuses),
        Err(BAD_EFFORT_ERROR)
    );
    let bad_mode = CoordinatorTarget {
        permission_mode: Some(PermissionMode::FullAccess),
        ..target
    };
    assert_eq!(
        validate_target(&bad_mode, &statuses),
        Err(BAD_PERMISSION_ERROR)
    );
    assert_eq!(
        validate_target(
            &CoordinatorTarget {
                provider: ProviderInstance {
                    kind: "codex".to_string(),
                    instance: "default".to_string(),
                },
                model: None,
                effort: None,
                permission_mode: None,
            },
            &statuses,
        ),
        Err(NO_HARNESS_ERROR)
    );
}

#[test]
fn race_decision_resends_to_winner() {
    let params = build_open_params(
        "p1",
        &CoordinatorTarget {
            provider: ProviderInstance {
                kind: "codex".to_string(),
                instance: "default".to_string(),
            },
            model: None,
            effort: None,
            permission_mode: Some(PermissionMode::Supervised),
        },
        Some("hello"),
        Some("mine"),
        Some("msg1"),
    );
    assert!(matches!(
        decide_before_send(None, params),
        CoordinatorSendDecision::Open { .. }
    ));
    let result: CoordinatorOpenResult = serde_json::from_value(json!({
        "thread": { "id": "winner", "project_id": "p1", "title": "Alpha coordinator" },
        "created": false
    }))
    .expect("result");
    assert_eq!(
        decide_after_open("mine", &result),
        CoordinatorSendDecision::ResendToWinner {
            thread_id: "winner".to_string()
        }
    );
}

#[test]
fn chrome_deltas() {
    assert_eq!(
        edits_not_blocked_chip("codex").as_deref(),
        Some("Edits not blocked on Codex")
    );
    assert!(edits_not_blocked_chip("claude-code").is_none());
    assert_eq!(
        harness_switch_block(
            TurnActivity::Running,
            ContextRefresh::Idle,
            BackgroundTasks::Inactive
        ),
        Some(SwitchBlock::Running)
    );
    assert!(!refresh_context_available(
        TurnActivity::Idle,
        ContextRefresh::Rotating
    ));
    assert_eq!(
        thread_placeholder("Alpha"),
        "What should we work on in Alpha?"
    );
}

#[test]
fn overrides_clean_and_effective() {
    let empty = CoordinatorOverrides::default();
    assert_eq!(empty.to_json(), Value::Null);
    let overrides = CoordinatorOverrides {
        lead_autonomy: Some(CoordinatorAutonomy::Act),
        ..CoordinatorOverrides::default()
    };
    assert_eq!(overrides.to_json()["lead_autonomy"], json!("act"));
    let effective = effective_settings(&CoordinatorDefaults::default(), Some(&overrides));
    assert_eq!(effective.lead_autonomy, CoordinatorAutonomy::Act);
    assert_eq!(effective.lead_max_children, BUILTIN_MAX_CHILDREN);
    assert_eq!(effective.rotation_budget_tokens, BUILTIN_ROTATION_BUDGET);
}

#[test]
fn proposal_cards_copy_and_labels() {
    let brief = brief_card("Ship the thing.", BriefSave::SaveNew);
    assert_eq!(brief.title, "Save this as the project brief?");
    assert_eq!(brief.accept_label, "Save brief");
    assert!(brief.accept_enabled());
    let settings = settings_card(vec![
        ProposalChange {
            path: "lead_autonomy".to_string(),
            label: "Before starting work".to_string(),
            old_label: "Propose large".to_string(),
            new_label: "Act".to_string(),
            selected: true,
        },
        ProposalChange {
            path: "lead_workspace".to_string(),
            label: "Agents work in".to_string(),
            old_label: "This checkout".to_string(),
            new_label: "Own worktree".to_string(),
            selected: false,
        },
    ]);
    assert_eq!(settings.current_accept_label(), "Apply 1 change");
    assert_eq!(settings.accepted_paths(), vec!["lead_autonomy".to_string()]);
    assert_eq!(
        settings.changes[0].test_id(ProposalKind::Settings),
        "coordinator-setting-lead_autonomy"
    );
    let git = git_card(&GitAction::MergePr {
        number: 42,
        title: "Fix login".to_string(),
        squash: true,
        checks: ChecksSummary {
            total: 3,
            passed: 3,
            ..ChecksSummary::default()
        },
    });
    assert_eq!(git.title, "Squash-merge PR #42?");
    assert_eq!(git.warning.as_deref(), Some(MERGE_WARNING));
    assert_eq!(git.checks.expect("checks").0, "3 checks passed");
}

use crate::settings_model::CoordinatorWorkspace;
use koko_protocol::composer::ProviderModel;

fn change(path: &str, selected: bool) -> ProposalChange {
    ProposalChange {
        path: path.to_string(),
        label: path.to_string(),
        old_label: "old".to_string(),
        new_label: "new".to_string(),
        selected,
    }
}

fn role_default(model: Option<&str>, effort: Option<&str>) -> RoleDefault {
    RoleDefault {
        provider: Some(ProviderInstance {
            kind: "claude-code".to_string(),
            instance: "default".to_string(),
        }),
        model: model.map(str::to_string),
        effort: effort.map(str::to_string),
    }
}

#[test]
fn checks_label_precedence_and_plurals() {
    assert_eq!(checks_label(ChecksSummary::default()), None);
    // No checks reported yet, even with stray counts, stays silent.
    assert_eq!(
        checks_label(ChecksSummary {
            failed: 2,
            ..ChecksSummary::default()
        }),
        None
    );
    // Failing beats running beats passed.
    let mixed = ChecksSummary {
        total: 5,
        passed: 2,
        failed: 1,
        pending: 2,
        skipped: 0,
    };
    assert_eq!(
        checks_label(mixed),
        Some(("1 check failing".to_string(), ChecksTone::Bad))
    );
    let running = ChecksSummary {
        total: 3,
        passed: 1,
        pending: 2,
        ..ChecksSummary::default()
    };
    assert_eq!(
        checks_label(running),
        Some(("2 checks running".to_string(), ChecksTone::Pending))
    );
    let passed = ChecksSummary {
        total: 1,
        passed: 1,
        ..ChecksSummary::default()
    };
    assert_eq!(
        checks_label(passed),
        Some(("1 check passed".to_string(), ChecksTone::Ok))
    );
}

#[test]
fn git_cards_push_open_pr_and_merge_copy() {
    let push = git_card(&GitAction::Push {
        remote: "origin".to_string(),
        branch: "feat/x".to_string(),
        ahead: 1,
    });
    assert_eq!(push.title, "Push feat/x?");
    assert_eq!(push.detail, "1 commit to send to origin.");
    assert_eq!(push.current_accept_label(), "Push");
    assert!(push.accept_enabled());
    assert!(push.warning.is_none() && push.checks.is_none());

    let open = git_card(&GitAction::OpenPr {
        remote: "origin".to_string(),
        branch: "feat/x".to_string(),
        ahead: 3,
        title: "Add x".to_string(),
        base: "main".to_string(),
    });
    assert_eq!(open.title, "Push feat/x and open a pull request?");
    assert_eq!(open.detail, "3 commits ahead of main on origin.");
    let open_no_base = git_card(&GitAction::OpenPr {
        remote: "upstream".to_string(),
        branch: "feat/x".to_string(),
        ahead: 2,
        title: "Add x".to_string(),
        base: String::new(),
    });
    assert_eq!(open_no_base.detail, "2 commits to send to upstream.");

    let merge = git_card(&GitAction::MergePr {
        number: 7,
        title: "Fix y".to_string(),
        squash: false,
        checks: ChecksSummary::default(),
    });
    assert_eq!(merge.title, "Merge PR #7?");
    assert_eq!(merge.detail, "Fix y");
    assert_eq!(merge.checks, None, "no checks reported, no line");
}

#[test]
fn brief_and_notes_card_gates() {
    let replace = brief_card("New brief.", BriefSave::ReplaceExisting);
    assert_eq!(replace.title, "Replace the project brief?");
    assert!(replace.accept_enabled());
    assert!(!brief_card("   ", BriefSave::SaveNew).accept_enabled());
    assert!(!brief_card("", BriefSave::SaveNew).accept_enabled());

    assert_eq!(notes_card(vec![]).title, "Apply 0 note changes?");
    assert_eq!(
        notes_card(vec![change("a", true)]).title,
        "Apply 1 note change?"
    );
    let notes = notes_card(vec![
        change("a", true),
        change("b", false),
        change("c", true),
    ]);
    assert_eq!(notes.title, "Apply 3 note changes?");
    assert_eq!(notes.current_accept_label(), "Apply 2 changes");
    assert_eq!(
        notes.accepted_paths(),
        vec!["a".to_string(), "c".to_string()]
    );
    assert!(notes.accept_enabled());
    assert_eq!(
        notes.changes[0].test_id(ProposalKind::Notes),
        "coordinator-note-a"
    );

    let none_selected = settings_card(vec![change("lead_autonomy", false)]);
    assert_eq!(none_selected.current_accept_label(), "Apply 0 changes");
    assert!(!none_selected.accept_enabled());
}

#[test]
fn setting_value_labels_cover_each_path() {
    let label = |path: &str, value: Value| setting_value_label(path, Some(&value), &[]);
    assert_eq!(setting_value_label("lead_autonomy", None, &[]), "Default");
    assert_eq!(
        label("lead_autonomy", json!("propose_first")),
        "Propose all"
    );
    assert_eq!(label("lead_autonomy", json!("act")), "Act");
    // Unknown wire values surface raw rather than guessing a label.
    assert_eq!(label("lead_autonomy", json!("bogus")), "\"bogus\"");
    assert_eq!(label("lead_workspace", json!("worktree")), "Own worktree");
    assert_eq!(label("lead_workspace", json!("shared")), "This checkout");
    assert_eq!(
        label("lead_push_without_asking", json!(true)),
        "Without asking"
    );
    assert_eq!(label("lead_push_without_asking", json!(false)), "Ask first");
    assert_eq!(label("lead_push_without_asking", json!("yes")), "Ask first");
    assert_eq!(label("rotation_budget_tokens", json!(0)), "Off");
    assert_eq!(label("rotation_budget_tokens", json!(200_000)), "200k");
    assert_eq!(label("rotation_budget_tokens", json!(1_500)), "1500");
    assert_eq!(label("lead_max_children", json!(1)), "1 agent");
    assert_eq!(label("lead_max_children", json!(6)), "6 agents");
    assert_eq!(
        label(
            "role_defaults.review",
            json!({"provider": {"kind": "claude-code"}, "model": "opus", "effort": "high"})
        ),
        "opus \u{b7} high"
    );
    assert_eq!(label("role_defaults.review", json!({})), "Default");
    assert_eq!(label("role_defaults.review", json!("opus")), "Default");
    assert_eq!(label("future_field", json!("text")), "text");
    assert_eq!(label("future_field", json!(42)), "42");
}

#[test]
fn proposal_kind_for_tool_names() {
    assert_eq!(
        proposal_kind_for_tool("koko_coordinator_brief"),
        Some(ProposalKind::Brief)
    );
    assert_eq!(
        proposal_kind_for_tool("koko_coordinator_settings"),
        Some(ProposalKind::Settings)
    );
    assert_eq!(
        proposal_kind_for_tool("koko_coordinator_notes"),
        Some(ProposalKind::Notes)
    );
    assert_eq!(proposal_kind_for_tool("koko_git"), Some(ProposalKind::Git));
    assert_eq!(proposal_kind_for_tool("koko_git_push"), None);
    assert_eq!(proposal_kind_for_tool("KOKO_GIT"), None);
    assert_eq!(proposal_kind_for_tool(""), None);
    // Padded names classify like card_kind's trim.
    assert_eq!(
        proposal_kind_for_tool(" koko_git "),
        Some(ProposalKind::Git)
    );
}

#[test]
fn role_default_cleaned_and_label_edges() {
    assert_eq!(RoleDefault::default().cleaned(), None);
    let blank = RoleDefault {
        provider: None,
        model: Some("  ".to_string()),
        effort: Some(String::new()),
    };
    assert_eq!(blank.cleaned(), None);
    assert_eq!(blank.label(&[]), None);

    let padded = RoleDefault {
        provider: Some(ProviderInstance {
            kind: "codex".to_string(),
            instance: " ".to_string(),
        }),
        model: Some(" gpt-x ".to_string()),
        effort: Some(" high ".to_string()),
    };
    let cleaned = padded.cleaned().expect("kept");
    assert_eq!(
        cleaned.provider.as_ref().expect("provider").instance,
        "default"
    );
    assert_eq!(cleaned.model.as_deref(), Some("gpt-x"));
    assert_eq!(cleaned.label(&[]).as_deref(), Some("gpt-x \u{b7} high"));

    // Effort alone and provider alone still label the chip.
    let effort_only = RoleDefault {
        effort: Some("low".to_string()),
        ..RoleDefault::default()
    };
    assert_eq!(effort_only.label(&[]).as_deref(), Some("low"));
    assert_eq!(
        role_default(None, None).label(&[]).as_deref(),
        Some("Claude Code")
    );
    let model_only = RoleDefault {
        model: Some("opus".to_string()),
        ..RoleDefault::default()
    };
    assert_eq!(model_only.label(&[]).as_deref(), Some("opus"));
}

#[test]
fn model_display_name_catalog_lookup() {
    let mut catalog = status("claude-code", vec![]);
    catalog.models = vec![
        ProviderModel {
            id: "opus".to_string(),
            display_name: "Opus 5.5".to_string(),
            resolved_id: Some("claude-opus-5-5".to_string()),
            ..ProviderModel::default()
        },
        ProviderModel {
            id: "haiku".to_string(),
            display_name: String::new(),
            ..ProviderModel::default()
        },
    ];
    let statuses = vec![catalog];
    assert_eq!(
        model_display_name(&statuses, "claude-code", "opus"),
        "Opus 5.5"
    );
    // Alias selectors resolve through the concrete id too.
    assert_eq!(
        model_display_name(&statuses, "claude-code", "claude-opus-5-5"),
        "Opus 5.5"
    );
    // Empty display name and unknown model/kind fall back to the id.
    assert_eq!(
        model_display_name(&statuses, "claude-code", "haiku"),
        "haiku"
    );
    assert_eq!(
        model_display_name(&statuses, "claude-code", "sonnet"),
        "sonnet"
    );
    assert_eq!(model_display_name(&statuses, "codex", "opus"), "opus");
    assert_eq!(model_display_name(&[], "claude-code", "opus"), "opus");
}

#[test]
fn overrides_json_full_and_with_role() {
    let overrides = CoordinatorOverrides {
        role_defaults: [(CoordinatorRole::Review, role_default(Some("opus"), None))]
            .into_iter()
            .collect(),
        lead_autonomy: Some(CoordinatorAutonomy::ProposeAll),
        lead_workspace: Some(CoordinatorWorkspace::Worktree),
        lead_push_without_asking: Some(true),
        lead_max_children: Some(3),
        rotation_budget_tokens: Some(100_000),
    };
    let wire = overrides.to_json();
    assert_eq!(wire["lead_autonomy"], json!("propose_first"));
    assert_eq!(wire["lead_workspace"], json!("worktree"));
    assert_eq!(wire["lead_push_without_asking"], json!(true));
    assert_eq!(wire["lead_max_children"], json!(3));
    assert_eq!(wire["rotation_budget_tokens"], json!(100_000));
    assert_eq!(
        wire["role_defaults"]["review"],
        json!({"provider": {"kind": "claude-code", "instance": "default"}, "model": "opus"})
    );
    let params = overrides.to_update_params("p1");
    assert_eq!(params.project_id, "p1");
    assert_eq!(params.coordinator, Some(Some(wire)));

    // Clearing the only role empties the override back to null.
    let only_role = CoordinatorOverrides::default().with_role(
        CoordinatorRole::Test,
        Some(role_default(Some("opus"), None)),
    );
    assert!(only_role.to_json().is_object());
    let cleared = only_role.with_role(CoordinatorRole::Test, None);
    assert_eq!(cleared.to_json(), Value::Null);
    // An all-blank role default cleans away instead of persisting.
    let blank_role = CoordinatorOverrides::default()
        .with_role(CoordinatorRole::Test, Some(RoleDefault::default()));
    assert_eq!(blank_role.cleaned(), None);
    assert_eq!(blank_role.to_json(), Value::Null);
}

#[test]
fn effective_settings_precedence_per_field() {
    let defaults = CoordinatorDefaults {
        role_defaults: [(CoordinatorRole::Review, role_default(Some("opus"), None))]
            .into_iter()
            .collect(),
        lead_autonomy: Some(CoordinatorAutonomy::Act),
        lead_workspace: Some(CoordinatorWorkspace::Worktree),
        lead_push_without_asking: Some(true),
        lead_max_children: Some(4),
        rotation_budget_tokens: Some(50_000),
    };
    // No project: globals win over built-ins.
    let global = effective_settings(&defaults, None);
    assert_eq!(global.lead_autonomy, CoordinatorAutonomy::Act);
    assert_eq!(global.lead_max_children, 4);
    assert_eq!(global.rotation_budget_tokens, 50_000);
    // Project overrides only the fields it sets.
    let project = CoordinatorOverrides {
        lead_max_children: Some(2),
        lead_push_without_asking: Some(false),
        ..CoordinatorOverrides::default()
    };
    let effective = effective_settings(&defaults, Some(&project));
    assert_eq!(effective.lead_max_children, 2);
    assert!(!effective.lead_push_without_asking);
    assert_eq!(effective.lead_autonomy, CoordinatorAutonomy::Act);
    assert_eq!(effective.lead_workspace, CoordinatorWorkspace::Worktree);
    // Neither: built-ins.
    let builtin = effective_settings(&CoordinatorDefaults::default(), None);
    assert_eq!(builtin.lead_autonomy, CoordinatorAutonomy::ProposeLarge);
    assert_eq!(builtin.lead_workspace, CoordinatorWorkspace::Shared);
    assert!(!builtin.lead_push_without_asking);
}

#[test]
fn effective_settings_empty_role_keeps_global_default() {
    let defaults = CoordinatorDefaults {
        role_defaults: [(CoordinatorRole::Review, role_default(Some("opus"), None))]
            .into_iter()
            .collect(),
        ..CoordinatorDefaults::default()
    };
    // An empty project role is unset (chip shows Inherited), so the
    // effective settings must keep the global role too.
    let project = CoordinatorOverrides::default()
        .with_role(CoordinatorRole::Review, Some(RoleDefault::default()));
    let effective = effective_settings(&defaults, Some(&project));
    assert_eq!(
        effective.role_defaults[&CoordinatorRole::Review]
            .model
            .as_deref(),
        Some("opus")
    );
    // A real project role replaces the global one, cleaned.
    let project = CoordinatorOverrides::default().with_role(
        CoordinatorRole::Review,
        Some(role_default(Some(" sonnet "), Some("low"))),
    );
    let effective = effective_settings(&defaults, Some(&project));
    let review = &effective.role_defaults[&CoordinatorRole::Review];
    assert_eq!(review.model.as_deref(), Some("sonnet"));
    assert_eq!(review.effort.as_deref(), Some("low"));
}

#[test]
fn role_chip_set_inherited_coordinator() {
    let defaults = CoordinatorDefaults {
        role_defaults: [(CoordinatorRole::Review, role_default(Some("opus"), None))]
            .into_iter()
            .collect(),
        ..CoordinatorDefaults::default()
    };
    assert_eq!(
        role_chip(CoordinatorRole::Review, &defaults, None, &[]),
        RoleChip::Inherited {
            label: "Default \u{b7} opus".to_string()
        }
    );
    assert_eq!(
        role_chip(CoordinatorRole::Design, &defaults, None, &[]),
        RoleChip::Coordinator {
            label: SAME_AS_COORDINATOR.to_string()
        }
    );
    let project = CoordinatorOverrides::default().with_role(
        CoordinatorRole::Review,
        Some(role_default(Some("sonnet"), Some("high"))),
    );
    assert_eq!(
        role_chip(CoordinatorRole::Review, &defaults, Some(&project), &[]),
        RoleChip::Set {
            label: "sonnet \u{b7} high".to_string()
        }
    );
    // Empty own role falls through to the inherited default.
    let project = CoordinatorOverrides::default()
        .with_role(CoordinatorRole::Review, Some(RoleDefault::default()));
    assert!(matches!(
        role_chip(CoordinatorRole::Review, &defaults, Some(&project), &[]),
        RoleChip::Inherited { .. }
    ));
}

#[test]
fn checks_label_all_skipped_is_not_zero_passed() {
    let skipped = ChecksSummary {
        total: 2,
        skipped: 2,
        ..ChecksSummary::default()
    };
    assert_eq!(
        checks_label(skipped),
        Some(("2 checks skipped".to_string(), ChecksTone::Ok))
    );
    let one = ChecksSummary {
        total: 1,
        skipped: 1,
        ..ChecksSummary::default()
    };
    assert_eq!(
        checks_label(one),
        Some(("1 check skipped".to_string(), ChecksTone::Ok))
    );
    // Passed wins the line when some checks did pass.
    let mixed = ChecksSummary {
        total: 3,
        passed: 2,
        skipped: 1,
        ..ChecksSummary::default()
    };
    assert_eq!(
        checks_label(mixed),
        Some(("2 checks passed".to_string(), ChecksTone::Ok))
    );
}

#[test]
fn proposal_kind_for_tool_is_exact() {
    assert_eq!(
        proposal_kind_for_tool("koko_coordinator_brief"),
        Some(ProposalKind::Brief)
    );
    assert_eq!(
        proposal_kind_for_tool("koko_coordinator_settings"),
        Some(ProposalKind::Settings)
    );
    assert_eq!(
        proposal_kind_for_tool("koko_coordinator_notes"),
        Some(ProposalKind::Notes)
    );
    assert_eq!(proposal_kind_for_tool("koko_git"), Some(ProposalKind::Git));
    assert_eq!(proposal_kind_for_tool("koko_git_push"), None);
    assert_eq!(proposal_kind_for_tool(""), None);
    assert_eq!(proposal_kind_for_tool("KOKO_GIT"), None);
}

#[test]
fn brief_and_notes_card_accept_gating() {
    let empty = brief_card("   ", BriefSave::SaveNew);
    assert_eq!(empty.title, "Save this as the project brief?");
    assert!(!empty.accept_enabled(), "blank brief cannot save");
    let filled = brief_card("Ship it", BriefSave::ReplaceExisting);
    assert_eq!(filled.title, "Replace the project brief?");
    assert!(filled.accept_enabled());
    assert_eq!(filled.current_accept_label(), "Save brief");
    let notes = notes_card(vec![change("a.md", false), change("b.md", true)]);
    assert_eq!(notes.title, "Apply 2 note changes?");
    assert_eq!(notes.current_accept_label(), "Apply 1 change");
    assert!(notes.accept_enabled());
    assert_eq!(notes.accepted_paths(), vec!["b.md".to_string()]);
    assert_eq!(
        notes.changes[0].test_id(ProposalKind::Notes),
        "coordinator-note-a.md"
    );
    let none_selected = notes_card(vec![change("a.md", false)]);
    assert_eq!(none_selected.title, "Apply 1 note change?");
    assert!(!none_selected.accept_enabled());
    assert_eq!(none_selected.current_accept_label(), "Apply 0 changes");
}

#[test]
fn git_card_open_pr_base_wording() {
    let with_base = git_card(&GitAction::OpenPr {
        remote: "origin".to_string(),
        branch: "feat/x".to_string(),
        ahead: 2,
        title: "Add x".to_string(),
        base: "main".to_string(),
    });
    assert_eq!(with_base.title, "Push feat/x and open a pull request?");
    assert_eq!(with_base.detail, "2 commits ahead of main on origin.");
    assert_eq!(with_base.accept_label, "Push and open PR");
    let no_base = git_card(&GitAction::OpenPr {
        remote: "upstream".to_string(),
        branch: "fix/y".to_string(),
        ahead: 1,
        title: "Fix y".to_string(),
        base: String::new(),
    });
    assert_eq!(no_base.detail, "1 commit to send to upstream.");
    let merge = git_card(&GitAction::MergePr {
        number: 7,
        title: "Tidy".to_string(),
        squash: false,
        checks: ChecksSummary::default(),
    });
    assert_eq!(merge.title, "Merge PR #7?");
    assert_eq!(merge.detail, "Tidy");
    assert_eq!(merge.checks, None, "no checks, no checks line");
}

#[test]
fn setting_value_label_paths() {
    assert_eq!(setting_value_label("lead_autonomy", None, &[]), "Default");
    assert_eq!(
        setting_value_label("lead_push_without_asking", Some(&json!(true)), &[]),
        "Without asking"
    );
    assert_eq!(
        setting_value_label("lead_push_without_asking", Some(&json!(false)), &[]),
        "Ask first"
    );
    // A non-boolean falls to the safe side.
    assert_eq!(
        setting_value_label("lead_push_without_asking", Some(&json!("yes")), &[]),
        "Ask first"
    );
    assert_eq!(
        setting_value_label("lead_max_children", Some(&json!(1)), &[]),
        "1 agent"
    );
    assert_eq!(
        setting_value_label("lead_max_children", Some(&json!(3)), &[]),
        "3 agents"
    );
    assert_eq!(
        setting_value_label("unknown_path", Some(&json!("raw")), &[]),
        "raw"
    );
    assert_eq!(
        setting_value_label("unknown_path", Some(&json!(42)), &[]),
        "42"
    );
    // Unknown enum wire values show raw rather than guessing.
    assert_eq!(
        setting_value_label("lead_autonomy", Some(&json!("yolo")), &[]),
        "\"yolo\""
    );
    assert_eq!(
        setting_value_label("role_defaults.review", Some(&json!({})), &[]),
        "Default"
    );
}

#[test]
fn role_default_blank_provider_kind_is_no_provider() {
    // A kind-less provider must not persist as {"kind":""} or
    // label the chip blank; model/effort beside it still count.
    let blank_kind = RoleDefault {
        provider: Some(ProviderInstance {
            kind: "  ".to_string(),
            instance: "work".to_string(),
        }),
        model: None,
        effort: None,
    };
    assert_eq!(blank_kind.cleaned(), None);
    assert_eq!(blank_kind.label(&[]), None);

    let with_model = RoleDefault {
        model: Some("opus".to_string()),
        ..blank_kind.clone()
    };
    let cleaned = with_model.cleaned().expect("model keeps it");
    assert_eq!(cleaned.provider, None);
    assert_eq!(cleaned.label(&[]).as_deref(), Some("opus"));

    // Padded kind/instance trim instead of persisting verbatim.
    let padded = RoleDefault {
        provider: Some(ProviderInstance {
            kind: " codex ".to_string(),
            instance: " work ".to_string(),
        }),
        model: None,
        effort: None,
    };
    let cleaned = padded.cleaned().expect("kept");
    let provider = cleaned.provider.as_ref().expect("provider");
    assert_eq!(provider.kind, "codex");
    assert_eq!(provider.instance, "work");
    assert_eq!(cleaned.label(&[]).as_deref(), Some("Codex"));
}

#[test]
fn role_chip_blank_kind_falls_back_to_inherited() {
    let defaults = CoordinatorDefaults {
        role_defaults: [(CoordinatorRole::Review, role_default(Some("opus"), None))]
            .into_iter()
            .collect(),
        ..CoordinatorDefaults::default()
    };
    let project = CoordinatorOverrides::default().with_role(
        CoordinatorRole::Review,
        Some(RoleDefault {
            provider: Some(ProviderInstance {
                kind: String::new(),
                instance: String::new(),
            }),
            model: None,
            effort: None,
        }),
    );
    assert!(matches!(
        role_chip(CoordinatorRole::Review, &defaults, Some(&project), &[]),
        RoleChip::Inherited { .. }
    ));
    assert_eq!(project.to_json(), Value::Null);
}

fn target(kind: &str, instance: &str) -> CoordinatorTarget {
    CoordinatorTarget {
        provider: ProviderInstance {
            kind: kind.to_string(),
            instance: instance.to_string(),
        },
        model: None,
        effort: None,
        permission_mode: None,
    }
}

#[test]
fn validate_target_unavailable_and_blank_fields() {
    // A catalog entry that is not available is no harness at
    // all, even when the kind matches exactly.
    let mut unavailable = status("codex", vec![PermissionMode::Supervised]);
    unavailable.available = false;
    assert_eq!(
        validate_target(&target("codex", ""), &[unavailable]),
        Err(NO_HARNESS_ERROR)
    );
    // Blank model/effort spellings clean to absent, and a
    // whitespace-only instance counts as unpicked.
    let statuses = vec![status("codex", vec![PermissionMode::Supervised])];
    let blank = CoordinatorTarget {
        model: Some("  ".to_string()),
        effort: Some("\t".to_string()),
        ..target("codex", " ")
    };
    let validated = validate_target(&blank, &statuses).expect("valid");
    assert_eq!(validated.model, None);
    assert_eq!(validated.effort, None);
    assert_eq!(validated.provider.instance, "default");
    // Surrounding whitespace on real values is trimmed.
    let padded = CoordinatorTarget {
        model: Some(" gpt-x ".to_string()),
        effort: Some(" high ".to_string()),
        ..target("codex", "work")
    };
    let validated = validate_target(&padded, &statuses).expect("valid");
    assert_eq!(validated.model.as_deref(), Some("gpt-x"));
    assert_eq!(validated.effort.as_deref(), Some("high"));
    // An explicitly picked instance is kept verbatim.
    assert_eq!(validated.provider.instance, "work");
    // Padding on the catalog row is not a different harness,
    // and the validated kind is the trimmed word.
    let padded_catalog = vec![status(" codex ", vec![PermissionMode::Supervised])];
    let validated = validate_target(&target("codex", ""), &padded_catalog).expect("valid");
    assert_eq!(validated.provider.kind, "codex");
}

#[test]
fn validate_target_effort_uses_model_catalog() {
    let mut catalog = status("codex", vec![PermissionMode::Supervised]);
    catalog.models = vec![ProviderModel {
        id: "fast".to_string(),
        resolved_id: Some("fast-1".to_string()),
        efforts: vec!["low".to_string()],
        ..ProviderModel::default()
    }];
    // The model's own effort list wins over the provider's:
    // "high" is provider-supported but not for this model.
    let by_id = CoordinatorTarget {
        model: Some("fast".to_string()),
        effort: Some("high".to_string()),
        ..target("codex", "")
    };
    assert_eq!(
        validate_target(&by_id, std::slice::from_ref(&catalog)),
        Err(BAD_EFFORT_ERROR)
    );
    // Lookup also matches the resolved id.
    let by_resolved = CoordinatorTarget {
        model: Some("fast-1".to_string()),
        effort: Some("low".to_string()),
        ..target("codex", "")
    };
    assert!(validate_target(&by_resolved, std::slice::from_ref(&catalog)).is_ok());
    // An unknown model falls back to provider efforts.
    let unknown = CoordinatorTarget {
        model: Some("mystery".to_string()),
        effort: Some("high".to_string()),
        ..target("codex", "")
    };
    assert!(validate_target(&unknown, std::slice::from_ref(&catalog)).is_ok());
    // No offered efforts anywhere: any effort passes through
    // rather than being refused against an empty list.
    let mut open = status("codex", vec![PermissionMode::Supervised]);
    open.supported_efforts.clear();
    let any = CoordinatorTarget {
        effort: Some("max".to_string()),
        ..target("codex", "")
    };
    let validated = validate_target(&any, &[open]).expect("valid");
    assert_eq!(validated.effort.as_deref(), Some("max"));
}

#[test]
fn validate_target_permission_and_instance_defaults() {
    // Empty supported list: explicit mode passes, absent mode
    // defaults to Supervised.
    let open = vec![status("codex", Vec::new())];
    let explicit = CoordinatorTarget {
        permission_mode: Some(PermissionMode::FullAccess),
        ..target("codex", "")
    };
    let validated = validate_target(&explicit, &open).expect("valid");
    assert_eq!(validated.permission_mode, Some(PermissionMode::FullAccess));
    let validated = validate_target(&target("codex", ""), &open).expect("valid");
    assert_eq!(validated.permission_mode, Some(PermissionMode::Supervised));
    // Supported list without Supervised: first mode is the
    // default instead of an unsupported Supervised.
    let auto_only = vec![status(
        "codex",
        vec![PermissionMode::Auto, PermissionMode::FullAccess],
    )];
    let validated = validate_target(&target("codex", ""), &auto_only).expect("valid");
    assert_eq!(validated.permission_mode, Some(PermissionMode::Auto));
    // Instance default: "default" wins wherever it sits, else
    // the first instance, else "default" with no instances.
    let mut named = status("codex", vec![PermissionMode::Supervised]);
    named.instances = vec!["work".to_string(), "default".to_string()];
    let validated =
        validate_target(&target("codex", ""), std::slice::from_ref(&named)).expect("valid");
    assert_eq!(validated.provider.instance, "default");
    named.instances = vec!["work".to_string(), "play".to_string()];
    let validated =
        validate_target(&target("codex", ""), std::slice::from_ref(&named)).expect("valid");
    assert_eq!(validated.provider.instance, "work");
    named.instances.clear();
    let validated = validate_target(&target("codex", ""), &[named]).expect("valid");
    assert_eq!(validated.provider.instance, "default");
}

#[test]
fn switch_block_precedence_and_refresh_gate() {
    use BackgroundTasks::{Active, Inactive};
    use ContextRefresh::{Idle as RefreshIdle, Rotating};
    use TurnActivity::{Idle as TurnIdle, Running};
    // Running outranks rotating, which outranks background.
    assert_eq!(
        harness_switch_block(Running, Rotating, Active),
        Some(SwitchBlock::Running)
    );
    assert_eq!(
        harness_switch_block(TurnIdle, Rotating, Active),
        Some(SwitchBlock::Rotating)
    );
    assert_eq!(
        harness_switch_block(TurnIdle, RefreshIdle, Active),
        Some(SwitchBlock::BackgroundTasks)
    );
    assert_eq!(harness_switch_block(TurnIdle, RefreshIdle, Inactive), None);
    assert_eq!(SwitchBlock::Running.message(), SWITCH_RUNNING_GUARD);
    assert!(SwitchBlock::Rotating.message().contains("refreshing"));
    assert!(
        SwitchBlock::BackgroundTasks
            .message()
            .contains("background")
    );
    // Refresh needs both the turn and any rotation idle.
    assert!(refresh_context_available(TurnIdle, RefreshIdle));
    assert!(!refresh_context_available(Running, RefreshIdle));
    assert!(!refresh_context_available(Running, Rotating));
}

#[test]
fn edits_enforced_table_and_coordinator_thread() {
    for kind in ["claude-code", "opencode", "pi", "omp"] {
        assert!(edits_enforced(kind), "{kind}");
        assert!(edits_not_blocked_chip(kind).is_none(), "{kind}");
    }
    for kind in ["codex", "cursor", "antigravity", "", "Claude-Code"] {
        assert!(!edits_enforced(kind), "{kind}");
        assert!(edits_not_blocked_chip(kind).is_some(), "{kind}");
    }
    assert_eq!(
        edits_not_blocked_chip("cursor").as_deref(),
        Some("Edits not blocked on Cursor")
    );
    let coordinator: ThreadSummary = serde_json::from_value(json!({
        "id": "t1", "project_id": "p1", "title": "Alpha coordinator",
        "coordinator_project_id": "p1"
    }))
    .expect("thread");
    assert!(is_coordinator_thread(&coordinator));
    let ordinary: ThreadSummary = serde_json::from_value(json!({
        "id": "t2", "project_id": "p1", "title": "Fix bug"
    }))
    .expect("thread");
    assert!(!is_coordinator_thread(&ordinary));
}

#[test]
fn open_params_and_send_decisions() {
    let picked = target("codex", "default");
    // Blank opening messages clean to absent; ids pass through.
    let params = build_open_params("p1", &picked, Some("  "), Some("mine"), None);
    assert_eq!(params.opening_message, None);
    assert_eq!(params.thread_id.as_deref(), Some("mine"));
    assert_eq!(params.message_id, None);
    let params = build_open_params("p1", &picked, Some(" go "), None, Some("m1"));
    assert_eq!(params.opening_message.as_deref(), Some("go"));
    // An existing coordinator short-circuits the open.
    assert_eq!(
        decide_before_send(Some("coord-1"), params),
        CoordinatorSendDecision::SendNormal {
            thread_id: "coord-1".to_string()
        }
    );
    // Our own thread coming back is Opened, created or not.
    for created in [true, false] {
        let result: CoordinatorOpenResult = serde_json::from_value(json!({
            "thread": { "id": "mine", "project_id": "p1", "title": "Alpha coordinator" },
            "created": created
        }))
        .expect("result");
        assert_eq!(
            decide_after_open("mine", &result),
            CoordinatorSendDecision::Opened {
                thread_id: "mine".to_string(),
                created
            }
        );
    }
}

#[test]
fn blank_ids_do_not_count_as_existing_coordinator() {
    // A blank project id is no project picked.
    let draft = CoordinatorDraft::coordinator(Some("  ".to_string()), None);
    assert_eq!(
        draft.validate_send("hi", DraftContent::Text),
        Err(NO_PROJECT_REASON)
    );
    // A blank existing-coordinator id opens instead of
    // sending to a nameless thread.
    let params = build_open_params("p1", &target("codex", "default"), Some("go"), None, None);
    assert!(matches!(
        decide_before_send(Some(""), params.clone()),
        CoordinatorSendDecision::Open { .. }
    ));
    assert!(matches!(
        decide_before_send(Some("   "), params),
        CoordinatorSendDecision::Open { .. }
    ));
    // A blank coordinator_project_id does not make a thread
    // its project's Coordinator.
    let thread: ThreadSummary = serde_json::from_value(json!({
        "id": "t1", "project_id": "p1", "title": "Fix bug",
        "coordinator_project_id": ""
    }))
    .expect("thread");
    assert!(!is_coordinator_thread(&thread));
}

#[test]
fn checks_label_total_without_breakdown_is_none() {
    // A total with every count zero (neutral/cancelled only,
    // or a malformed summary) must not read as "0 checks
    // passed" with an Ok tone.
    assert_eq!(
        checks_label(ChecksSummary {
            total: 3,
            ..ChecksSummary::default()
        }),
        None
    );
    // Skipped-only still names what happened.
    assert_eq!(
        checks_label(ChecksSummary {
            total: 2,
            skipped: 2,
            ..ChecksSummary::default()
        }),
        Some(("2 checks skipped".to_string(), ChecksTone::Ok))
    );
}

#[test]
fn validate_target_effort_uses_variant_catalog() {
    use koko_protocol::composer::ModelVariant;
    let mut catalog = status("codex", vec![PermissionMode::Supervised]);
    catalog.models = vec![ProviderModel {
        id: "fast".to_string(),
        efforts: vec!["low".to_string()],
        variants: vec![
            ModelVariant {
                id: "fast+1m".to_string(),
                efforts: vec!["max".to_string()],
                ..ModelVariant::default()
            },
            ModelVariant {
                id: "fast+plain".to_string(),
                ..ModelVariant::default()
            },
        ],
        ..ProviderModel::default()
    }];
    let pick = |model: &str, effort: &str| CoordinatorTarget {
        model: Some(model.to_string()),
        effort: Some(effort.to_string()),
        ..target("codex", "")
    };
    // A variant selector is sendable, so its own effort
    // list governs: "max" is variant-only, "low"/"high"
    // (model/provider) do not leak into it.
    assert!(validate_target(&pick("fast+1m", "max"), std::slice::from_ref(&catalog)).is_ok());
    assert_eq!(
        validate_target(&pick("fast+1m", "low"), std::slice::from_ref(&catalog)),
        Err(BAD_EFFORT_ERROR)
    );
    assert_eq!(
        validate_target(&pick("fast+1m", "high"), std::slice::from_ref(&catalog)),
        Err(BAD_EFFORT_ERROR)
    );
    // A variant with no efforts of its own uses the model's.
    assert!(validate_target(&pick("fast+plain", "low"), std::slice::from_ref(&catalog)).is_ok());
    assert_eq!(
        validate_target(&pick("fast+plain", "high"), std::slice::from_ref(&catalog)),
        Err(BAD_EFFORT_ERROR)
    );
    // A model with no efforts of its own uses the
    // provider's list instead of accepting anything.
    catalog.models[0].efforts.clear();
    catalog.models[0].variants.clear();
    assert!(validate_target(&pick("fast", "high"), std::slice::from_ref(&catalog)).is_ok());
    assert_eq!(
        validate_target(&pick("fast", "max"), std::slice::from_ref(&catalog)),
        Err(BAD_EFFORT_ERROR)
    );
}

#[test]
fn validate_target_trims_kind_and_instance() {
    let statuses = vec![status("codex", vec![PermissionMode::Supervised])];
    // Padding is not part of the kind or the instance:
    // both clean like model/effort already did.
    let validated = validate_target(&target(" codex ", " work "), &statuses).expect("valid");
    assert_eq!(validated.provider.kind, "codex");
    assert_eq!(validated.provider.instance, "work");
    // A blank kind names no harness, even when a malformed
    // catalog row carries a blank kind and is available.
    let blank_catalog = vec![status("", vec![PermissionMode::Supervised])];
    assert_eq!(
        validate_target(&target("  ", ""), &blank_catalog),
        Err(NO_HARNESS_ERROR)
    );
    // Blank catalog instances are skipped when defaulting.
    let mut named = status("codex", vec![PermissionMode::Supervised]);
    named.instances = vec![String::new(), "  ".to_string(), "work".to_string()];
    let validated =
        validate_target(&target("codex", ""), std::slice::from_ref(&named)).expect("valid");
    assert_eq!(validated.provider.instance, "work");
    named.instances = vec![" ".to_string()];
    let validated = validate_target(&target("codex", ""), &[named]).expect("valid");
    assert_eq!(validated.provider.instance, "default");
}

#[test]
fn open_params_and_decisions_clean_padded_ids() {
    let picked = target("codex", "default");
    // Blank thread/message ids are absent, not empty-string
    // ids; padded ids and project id trim.
    let params = build_open_params(" p1 ", &picked, Some("go"), Some("  "), Some(""));
    assert_eq!(params.project_id, "p1");
    assert_eq!(params.thread_id, None);
    assert_eq!(params.message_id, None);
    let params = build_open_params("p1", &picked, Some("go"), Some(" mine "), Some(" m1 "));
    assert_eq!(params.thread_id.as_deref(), Some("mine"));
    assert_eq!(params.message_id.as_deref(), Some("m1"));
    // A padded existing-coordinator id sends to the real id.
    assert_eq!(
        decide_before_send(Some(" coord-1 "), params),
        CoordinatorSendDecision::SendNormal {
            thread_id: "coord-1".to_string()
        }
    );
    // A padded echo of our optimistic thread is ours, not a
    // race winner; a padded winner id trims too.
    let ours: CoordinatorOpenResult = serde_json::from_value(json!({
        "thread": { "id": " mine ", "project_id": "p1", "title": "Alpha coordinator" },
        "created": true
    }))
    .expect("result");
    assert_eq!(
        decide_after_open("mine", &ours),
        CoordinatorSendDecision::Opened {
            thread_id: "mine".to_string(),
            created: true
        }
    );
    let winner: CoordinatorOpenResult = serde_json::from_value(json!({
        "thread": { "id": " winner ", "project_id": "p1", "title": "Alpha coordinator" },
        "created": false
    }))
    .expect("result");
    assert_eq!(
        decide_after_open("mine", &winner),
        CoordinatorSendDecision::ResendToWinner {
            thread_id: "winner".to_string()
        }
    );
}

#[test]
fn checks_label_clamps_breakdown_to_total() {
    // A malformed summary whose breakdown exceeds its total
    // must not print more checks than exist.
    assert_eq!(
        checks_label(ChecksSummary {
            total: 2,
            failed: 5,
            ..ChecksSummary::default()
        }),
        Some(("2 checks failing".to_string(), ChecksTone::Bad))
    );
    assert_eq!(
        checks_label(ChecksSummary {
            total: 3,
            passed: 9,
            ..ChecksSummary::default()
        }),
        Some(("3 checks passed".to_string(), ChecksTone::Ok))
    );
    assert_eq!(
        checks_label(ChecksSummary {
            total: 1,
            pending: 4,
            ..ChecksSummary::default()
        }),
        Some(("1 check running".to_string(), ChecksTone::Pending))
    );
    assert_eq!(
        checks_label(ChecksSummary {
            total: 2,
            skipped: 7,
            ..ChecksSummary::default()
        }),
        Some(("2 checks skipped".to_string(), ChecksTone::Ok))
    );
}

#[test]
fn effective_settings_clean_global_role_defaults() {
    // Stored global defaults clean like project overrides:
    // blank roles drop out, padded fields trim, instead of
    // becoming effective roles that label blank.
    let mut defaults = CoordinatorDefaults::default();
    defaults.role_defaults.insert(
        CoordinatorRole::Research,
        RoleDefault {
            provider: None,
            model: Some("   ".to_string()),
            effort: None,
        },
    );
    defaults.role_defaults.insert(
        CoordinatorRole::Review,
        RoleDefault {
            provider: None,
            model: Some(" opus ".to_string()),
            effort: Some(" high ".to_string()),
        },
    );
    let effective = effective_settings(&defaults, None);
    assert!(
        !effective
            .role_defaults
            .contains_key(&CoordinatorRole::Research)
    );
    let review = &effective.role_defaults[&CoordinatorRole::Review];
    assert_eq!(review.model.as_deref(), Some("opus"));
    assert_eq!(review.effort.as_deref(), Some("high"));
}

#[test]
fn model_display_name_blank_and_padded_catalog_entries() {
    let mut statuses = vec![status("claude-code", Vec::new())];
    statuses[0].models = vec![ProviderModel {
        id: "opus".to_string(),
        display_name: "   ".to_string(),
        ..Default::default()
    }];
    // A blank catalog name falls back to the model id, and
    // padded kind/model still find the entry.
    assert_eq!(
        model_display_name(&statuses, " claude-code ", " opus "),
        "opus"
    );
    // A resolved alias on an earlier row must not shadow a
    // later row whose own id is the model.
    statuses[0].models = vec![
        ProviderModel {
            id: "other".to_string(),
            display_name: "Other".to_string(),
            resolved_id: Some("opus".to_string()),
            ..Default::default()
        },
        ProviderModel {
            id: "opus".to_string(),
            display_name: "   ".to_string(),
            ..Default::default()
        },
    ];
    assert_eq!(model_display_name(&statuses, "claude-code", "opus"), "opus");
    statuses[0].models = vec![ProviderModel {
        id: "opus".to_string(),
        display_name: "   ".to_string(),
        ..Default::default()
    }];
    statuses[0].models[0].display_name = " Opus 5.5 ".to_string();
    assert_eq!(
        model_display_name(&statuses, "claude-code", "opus"),
        "Opus 5.5"
    );
}

#[test]
fn setting_value_label_padded_path_integral_float_and_blank() {
    let label = |path: &str, value: Value| setting_value_label(path, Some(&value), &[]);
    assert_eq!(label(" lead_max_children ", json!(2.0)), "2 agents");
    assert_eq!(label("rotation_budget_tokens", json!(200_000.0)), "200k");
    // Fractional/negative counts stay raw, never rounded
    // into a plausible label.
    assert_eq!(label("lead_max_children", json!(1.5)), "1.5");
    assert_eq!(label("lead_max_children", json!(-2)), "-2");
    assert_eq!(label("lead_max_children", json!(0)), "0 agents");
    // A blank proposed string is no value; a padded one
    // labels trimmed.
    assert_eq!(label("brief", json!("   ")), "Default");
    assert_eq!(label("brief", json!("  hello  ")), "hello");
}

#[test]
fn git_card_padded_names_and_blank_base() {
    let push = git_card(&GitAction::Push {
        remote: " origin ".to_string(),
        branch: " feat/x ".to_string(),
        ahead: 1,
    });
    assert_eq!(push.title, "Push feat/x?");
    assert_eq!(push.detail, "1 commit to send to origin.");
    // A whitespace-only base is no base, not "ahead of   on".
    let open = git_card(&GitAction::OpenPr {
        remote: "origin".to_string(),
        branch: "feat/x".to_string(),
        ahead: 2,
        title: "  Title  ".to_string(),
        base: "   ".to_string(),
    });
    assert_eq!(open.detail, "2 commits to send to origin.");
    let merge = git_card(&GitAction::MergePr {
        number: 7,
        title: "  Title  ".to_string(),
        squash: false,
        checks: ChecksSummary::default(),
    });
    assert_eq!(merge.detail, "Title");
}

#[test]
fn effective_settings_invalid_counts_fall_through() {
    // Out-of-range stored counts are corrupt, not choices:
    // a project 0 / 1-token budget falls to the global, and
    // a corrupt global falls to the built-in.
    let defaults = CoordinatorDefaults {
        lead_max_children: Some(4),
        rotation_budget_tokens: Some(50_000),
        ..CoordinatorDefaults::default()
    };
    let project = CoordinatorOverrides {
        lead_max_children: Some(0),
        rotation_budget_tokens: Some(1),
        ..CoordinatorOverrides::default()
    };
    let effective = effective_settings(&defaults, Some(&project));
    assert_eq!(effective.lead_max_children, 4);
    assert_eq!(effective.rotation_budget_tokens, 50_000);
    let corrupt = CoordinatorDefaults {
        lead_max_children: Some(999),
        rotation_budget_tokens: Some(49_999),
        ..CoordinatorDefaults::default()
    };
    let effective = effective_settings(&corrupt, None);
    assert_eq!(effective.lead_max_children, BUILTIN_MAX_CHILDREN);
    assert_eq!(effective.rotation_budget_tokens, BUILTIN_ROTATION_BUDGET);
    // Cleaned overrides drop the corrupt counts entirely, so
    // they never go back on the wire.
    assert_eq!(project.cleaned(), None);
    assert_eq!(project.to_json(), Value::Null);
}

#[test]
fn git_card_blank_parts_and_zero_pr_number_read_honestly() {
    let push = git_card(&GitAction::Push {
        remote: " ".to_string(),
        branch: String::new(),
        ahead: 1,
    });
    assert_eq!(push.title, "Push this branch?");
    assert_eq!(push.detail, "1 commit to send.");

    let open = git_card(&GitAction::OpenPr {
        remote: String::new(),
        branch: "feat/x".to_string(),
        ahead: 2,
        title: "X".to_string(),
        base: "main".to_string(),
    });
    assert_eq!(open.detail, "2 commits ahead of main.");

    // PR #0 names no pull request.
    let merge = git_card(&GitAction::MergePr {
        number: 0,
        title: "Fix".to_string(),
        squash: false,
        checks: ChecksSummary::default(),
    });
    assert_eq!(merge.title, "Merge this pull request?");
}

#[test]
fn accepted_paths_dedupe_and_drop_blank() {
    // The accept count must match what applying sends: a
    // duplicated path applies once, a blank path never.
    let card = settings_card(vec![
        change("lead_autonomy", true),
        change("lead_autonomy", true),
        change("  ", true),
        change("lead_workspace", false),
    ]);
    assert_eq!(card.accepted_paths(), vec!["lead_autonomy".to_string()]);
    assert_eq!(card.current_accept_label(), "Apply 1 change");
    let blank_only = notes_card(vec![change("", true)]);
    assert_eq!(blank_only.accepted_paths(), Vec::<String>::new());
    assert!(!blank_only.accept_enabled());
    // The notes title counts distinct real paths, not rows:
    // duplicates and blanks must not inflate it past what
    // applying can send.
    let notes = notes_card(vec![
        change("a.md", true),
        change(" a.md ", false),
        change("  ", true),
        change("b.md", false),
    ]);
    assert_eq!(notes.title, "Apply 2 note changes?");
}

#[test]
fn model_display_name_blank_names_no_catalog_row() {
    // A blank kind/model names nothing: it must not match
    // a malformed blank catalog row and borrow its name.
    let mut catalog = status("  ", Vec::new());
    catalog.models = vec![ProviderModel {
        id: " ".to_string(),
        display_name: "Ghost".to_string(),
        resolved_id: Some("  ".to_string()),
        ..Default::default()
    }];
    let statuses = vec![catalog];
    assert_eq!(model_display_name(&statuses, "", ""), "");
    assert_eq!(model_display_name(&statuses, " ", "  "), "");
}

#[test]
fn padded_kind_and_project_name_fold_by_identity() {
    // Padding is not part of the kind: a padded enforced
    // harness shows no edits-not-blocked chip. Case stays
    // significant (the wire spelling).
    for kind in [" pi ", "claude-code\t", " omp"] {
        assert!(edits_enforced(kind), "{kind:?}");
        assert!(edits_not_blocked_chip(kind).is_none(), "{kind:?}");
    }
    assert!(!edits_enforced(" PI "));
    // A padded project name does not double the spaces,
    // and a blank one falls back like a missing project.
    assert_eq!(
        thread_placeholder(" Alpha "),
        "What should we work on in Alpha?"
    );
    assert_eq!(
        thread_placeholder("  "),
        "What should we work on in this project?"
    );
}
