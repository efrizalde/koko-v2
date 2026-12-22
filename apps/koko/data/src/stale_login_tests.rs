//! Stale login/secret/scan answers: the remaining
//! single-slot asks outside the shell surfaces and the
//! settings reads (account sign-in in settings and
//! onboarding, the secret target check and store, and the
//! onboarding scan/import polls) tag each ask with a
//! generation. An answer to a superseded ask must drop
//! instead of folding the old login session, target check,
//! store, scan, or import over the current slot.

use super::*;
use koko_core::onboarding::ScanState;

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
    koko.socket_open = true;
    koko.socket_resource = Some(1);
    koko
}

fn settings(koko: &mut Koko, store: &mut Store, source: &str, args: &[Value]) {
    koko.settings_answer(store, source, args).unwrap();
}

fn onboarding(koko: &mut Koko, store: &mut Store, source: &str, args: &[Value]) {
    koko.onboarding_answer(store, source, args).unwrap();
}

#[test]
fn stale_settings_login_answers_drop() {
    let mut koko = live_koko();
    let mut store = Store::default();
    // Open (invalidate #1), start (#2), cancel before its
    // answer lands (invalidate #3): the cancelled
    // session's answers are dead even before a new
    // dialog opens.
    settings(&mut koko, &mut store, "accountAddOpen", &[]);
    settings(&mut koko, &mut store, "accountStart", &[]);
    assert_eq!(koko.settings_page.add_account.phase, "starting");
    settings(&mut koko, &mut store, "accountLoginCancel", &[]);
    assert!(!koko.settings_page.add_account.open);
    koko.settings_surface_event(
        &mut store,
        "settings.login#2",
        &json!({"id": "old", "phase": "waiting", "url": "https://old"}),
    );
    assert!(koko.settings_page.add_account.login_id.is_empty());
    // Reopen (invalidate #4) and start again (#5): the old
    // session's failure and signed-in answers must not fail
    // or settle the new attempt, and its id must not become
    // the one input/finish name.
    settings(&mut koko, &mut store, "accountAddOpen", &[]);
    settings(&mut koko, &mut store, "accountStart", &[]);
    koko.settings_surface_failed(&mut store, "settings.login#2", "old boom");
    assert_eq!(koko.settings_page.add_account.phase, "starting");
    assert!(koko.settings_page.add_account.problem.is_empty());
    koko.settings_surface_event(
        &mut store,
        "settings.login#2",
        &json!({"id": "old", "phase": "signed_in"}),
    );
    assert_eq!(koko.settings_page.add_account.phase, "starting");
    assert!(koko.settings_page.add_account.login_id.is_empty());
    koko.settings_surface_event(
        &mut store,
        "settings.login#5",
        &json!({"id": "new", "phase": "waiting", "url": "https://new"}),
    );
    assert_eq!(koko.settings_page.add_account.phase, "waiting");
    assert_eq!(koko.settings_page.add_account.login_id, "new");
    // Closing the dialog invalidates the in-flight login.
    settings(&mut koko, &mut store, "accountAddClose", &[]);
    koko.settings_surface_event(
        &mut store,
        "settings.login#5",
        &json!({"id": "new", "phase": "signed_in"}),
    );
    assert_eq!(koko.settings_page.add_account.phase, "waiting");
    // Cancel with a live id: the cancel's own answer drops
    // too, instead of resurrecting the session (id and
    // phase) in the closed dialog.
    settings(&mut koko, &mut store, "accountAddOpen", &[]);
    settings(&mut koko, &mut store, "accountStart", &[]);
    koko.settings_surface_event(
        &mut store,
        "settings.login#8",
        &json!({"id": "third", "phase": "waiting"}),
    );
    assert_eq!(koko.settings_page.add_account.login_id, "third");
    settings(&mut koko, &mut store, "accountLoginCancel", &[]);
    koko.settings_surface_event(
        &mut store,
        "settings.login#9",
        &json!({"id": "third", "phase": "canceled"}),
    );
    assert_eq!(koko.settings_page.add_account.phase, "waiting");
    assert!(koko.settings_page.add_account.login_id.is_empty());
    assert!(!koko.settings_page.add_account.open);
}

#[test]
fn stale_onboarding_login_answers_drop() {
    let mut koko = live_koko();
    let mut store = Store::default();
    // One login slot: starting codex supersedes the
    // claude-code sign-in, whose transient settles instead
    // of spinning beside the live attempt.
    onboarding(
        &mut koko,
        &mut store,
        "agentSignInBrowser",
        &[Value::str("claude-code")],
    );
    onboarding(
        &mut koko,
        &mut store,
        "agentSignInBrowser",
        &[Value::str("codex")],
    );
    assert!(!koko.onboarding.transients["claude-code"].signing_in);
    assert!(koko.onboarding.transients["codex"].signing_in);
    // The superseded session's failure neither clears the
    // live transient nor toasts, and its signed-in answer
    // does not become the login input/cancel name.
    koko.onboarding_surface_failed("onboarding.login#1", "old boom");
    assert!(koko.onboarding.transients["codex"].signing_in);
    assert!(koko.onboarding.toasts.is_empty());
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.login#1",
        &json!({"id": "old", "phase": "signed_in", "kind": "claude-code"}),
    );
    assert!(koko.onboarding.login_id.is_empty());
    assert!(koko.onboarding.transients["codex"].signing_in);
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.login#2",
        &json!({"id": "new", "phase": "waiting", "kind": "codex"}),
    );
    assert_eq!(koko.onboarding.login_id, "new");
    // Cancel is the newest ask (#3); its answer settles the
    // transient, and a late waiting answer (#2) cannot
    // resurrect the session afterwards.
    onboarding(&mut koko, &mut store, "onboardingLoginCancel", &[]);
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.login#3",
        &json!({"id": "new", "phase": "canceled", "kind": "codex"}),
    );
    assert!(!koko.onboarding.transients["codex"].signing_in);
    assert!(koko.onboarding.login_id.is_empty());
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.login#2",
        &json!({"id": "new", "phase": "waiting", "kind": "codex"}),
    );
    assert!(!koko.onboarding.transients["codex"].signing_in);
}

#[test]
fn stale_secret_target_and_store_answers_drop() {
    let mut koko = live_koko();
    let store = Store::default();
    koko.draft_project_id = Some("p1".to_string());
    koko.secret_manual_open();
    koko.secret_name("API_KEY".to_string());
    // Typing the file re-checks each edit: the earlier
    // file's tracked verdict must not veto (or bless) the
    // file now chosen.
    koko.secret_file(&store, ".env".to_string());
    koko.secret_file(&store, ".env.local".to_string());
    koko.requests_on_surface(
        "secrets.target#3",
        &json!({"exists": true, "ignored": false, "tracked": true, "replaces": false}),
    );
    assert!(koko.requests.secret_check.is_none());
    koko.requests_on_surface(
        "secrets.target#4",
        &json!({"exists": true, "ignored": true, "tracked": false, "replaces": false}),
    );
    assert!(
        koko.requests
            .secret_check
            .is_some_and(|check| !check.blocked())
    );
    // Renaming the secret retires the check made for the
    // old name; clearing the file retires it too instead
    // of leaving the last verdict gating a blank target.
    koko.secret_name("OTHER_KEY".to_string());
    assert!(koko.requests.secret_check.is_none());
    koko.secret_file(&store, ".env.local".to_string());
    koko.requests_on_surface(
        "secrets.target#6",
        &json!({"exists": true, "ignored": true, "tracked": false, "replaces": true}),
    );
    assert!(koko.requests.secret_check.is_some());
    koko.secret_file(&store, String::new());
    assert!(koko.requests.secret_check.is_none());
    koko.requests_on_surface(
        "secrets.target#6",
        &json!({"exists": true, "ignored": false, "tracked": true, "replaces": false}),
    );
    assert!(koko.requests.secret_check.is_none());

    // A store confirmed, cancelled, and replaced by a new
    // strip: the first store's answer must not clear the
    // new draft or report the new name as stored.
    koko.secret_file(&store, ".env.local".to_string());
    koko.secret_manual_value_set("first".to_string());
    koko.secret_confirm(&store);
    koko.secret_manual_cancel();
    koko.secret_manual_open();
    koko.secret_manual_value_set("second".to_string());
    koko.requests_on_surface_failed("secrets.store#1", "old boom");
    assert!(koko.requests.error.is_empty());
    koko.requests_on_surface("secrets.store#1", &json!({"gitignore_updated": true}));
    assert!(koko.requests.manual_secret);
    assert_eq!(koko.requests.manual_value, "second");
    // The live store's answer settles the strip as before.
    koko.secret_confirm(&store);
    koko.requests_on_surface("secrets.store#5", &json!({"gitignore_updated": false}));
    assert!(!koko.requests.manual_secret);
    assert!(koko.requests.manual_value.is_empty());
}

#[test]
fn stale_onboarding_scan_and_import_answers_drop() {
    let mut koko = live_koko();
    let mut store = Store::default();
    koko.onboarding_start_scan(&mut store);
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.scan#1",
        &json!({"scan_id": "s1", "state": "scanning", "projects": []}),
    );
    assert_eq!(koko.onboarding.scan_id, "s1");
    // Rescan supersedes the first scan: its late poll
    // answer and failure neither finish nor fail the new
    // scan, and its id does not become the polled one.
    onboarding(&mut koko, &mut store, "projectsRescan", &[]);
    koko.onboarding_surface_failed("onboarding.scan_get#1", "old boom");
    assert!(matches!(koko.onboarding.projects.scan, ScanState::Scanning));
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.scan_get#1",
        &json!({"scan_id": "s1", "state": "done", "projects": []}),
    );
    assert!(matches!(koko.onboarding.projects.scan, ScanState::Scanning));
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.scan#2",
        &json!({"scan_id": "s2", "state": "done", "projects": []}),
    );
    assert!(matches!(koko.onboarding.projects.scan, ScanState::Done));
    assert_eq!(koko.onboarding.scan_id, "s2");
    // Finishing cancels the scan: a poll answer still in
    // flight must not resurrect it as scanning.
    onboarding(&mut koko, &mut store, "projectsRescan", &[]);
    onboarding(&mut koko, &mut store, "onboardingLater", &[]);
    assert!(matches!(koko.onboarding.projects.scan, ScanState::Done));
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.scan#3",
        &json!({"scan_id": "s3", "state": "scanning", "projects": []}),
    );
    assert!(matches!(koko.onboarding.projects.scan, ScanState::Done));
    assert_eq!(koko.onboarding.scan_id, "s2");

    // Import: a finished import's late answers must not
    // settle or toast over the next import.
    koko.onboarding_start_import(&mut store);
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.import#1",
        &json!({"job_id": "j1", "state": "done", "projects": []}),
    );
    assert!(!koko.onboarding.projects.import_running);
    koko.onboarding_start_import(&mut store);
    assert!(koko.onboarding.projects.import_running);
    koko.onboarding_surface_failed("onboarding.import_get#1", "old boom");
    assert!(koko.onboarding.projects.import_running);
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.import#1",
        &json!({"job_id": "j1", "state": "done", "projects": []}),
    );
    assert!(koko.onboarding.projects.import_running);
    assert_eq!(koko.onboarding.import_job_id, "j1");
    koko.onboarding_surface_event(
        &mut store,
        "onboarding.import#2",
        &json!({"job_id": "j2", "state": "done", "projects": []}),
    );
    assert!(!koko.onboarding.projects.import_running);
    assert_eq!(koko.onboarding.import_job_id, "j2");
}
