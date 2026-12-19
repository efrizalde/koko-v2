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
