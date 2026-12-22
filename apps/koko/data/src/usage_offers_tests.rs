//! Account-usage settling and the dead offers slot: a
//! refused or unreadable `providers.accounts.usage` read
//! folded nowhere (the cached percent read current, the
//! press looked ignored), and `accounts.offers` was
//! fetched on every settings tab only to stuff its raw
//! payload into a row_status slot no row path matched.
//! Usage failures/unreadable answers now settle the asked
//! account's problem line; offers is no longer asked.

use super::*;

#[test]
fn account_usage_failure_settles_only_the_asked_account() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_page
        .account_usage
        .insert("claude:main".to_string(), 80.0);
    let tag = koko.tagged_surface("settings.account.usage:claude:main");
    koko.settings_surface_failed(&mut store, &tag, "usage unavailable");
    // Cached percent kept, problem shown for that account
    // only.
    assert_eq!(koko.settings_page.account_usage["claude:main"], 80.0);
    assert_eq!(
        koko.settings_page.account_usage_problem["claude:main"],
        "usage unavailable"
    );
    assert_eq!(koko.settings_page.account_usage_problem.len(), 1);
    assert!(koko.settings_page.accounts_problem.is_empty());
}

#[test]
fn stale_account_usage_failure_drops() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    let stale = koko.tagged_surface("settings.account.usage:claude:main");
    let _current = koko.tagged_surface("settings.account.usage:claude:main");
    koko.settings_surface_failed(&mut store, &stale, "boom");
    assert!(koko.settings_page.account_usage_problem.is_empty());
    assert!(koko.settings_page.accounts_problem.is_empty());
}

#[test]
fn unreadable_account_usage_settles_and_success_clears() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_page
        .account_usage
        .insert("claude:main".to_string(), 80.0);
    // Junk percent: cache kept, problem recorded.
    let tag = koko.tagged_surface("settings.account.usage:claude:main");
    koko.settings_surface_event(
        &mut store,
        &tag,
        &json!({"kind": "claude", "instance": "main", "percent_left": "80"}),
    );
    assert_eq!(koko.settings_page.account_usage["claude:main"], 80.0);
    assert!(!koko.settings_page.account_usage_problem["claude:main"].is_empty());
    // Another account's answer settles the asked slot as
    // unreadable, never paints the stranger.
    let tag = koko.tagged_surface("settings.account.usage:claude:main");
    koko.settings_surface_event(
        &mut store,
        &tag,
        &json!({"kind": "codex", "instance": "main", "percent_left": 10.0}),
    );
    assert_eq!(koko.settings_page.account_usage["claude:main"], 80.0);
    assert!(!koko.settings_page.account_usage.contains_key("codex:main"));
    assert!(
        !koko
            .settings_page
            .account_usage_problem
            .contains_key("codex:main")
    );
    // A readable answer updates the percent and clears
    // the problem.
    let tag = koko.tagged_surface("settings.account.usage:claude:main");
    koko.settings_surface_event(
        &mut store,
        &tag,
        &json!({"kind": "claude", "instance": "main", "percent_left": 55.0}),
    );
    assert_eq!(koko.settings_page.account_usage["claude:main"], 55.0);
    assert!(koko.settings_page.account_usage_problem.is_empty());
}

#[test]
fn untagged_account_usage_failure_still_surfaces() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_surface_failed(&mut store, "settings.account.usage", "boom");
    assert_eq!(koko.settings_page.accounts_problem, "boom");
    // A bogus account id in the tag names no slot either.
    let mut koko = Koko::default();
    koko.settings_surface_failed(&mut store, "settings.account.usage: :main", "boom");
    assert_eq!(koko.settings_page.accounts_problem, "boom");
    assert!(koko.settings_page.account_usage_problem.is_empty());
}

#[test]
fn offers_is_not_fetched_or_folded() {
    let mut koko = Koko::default();
    let mut store = Store::default();
    koko.settings_fetch_tab(&mut store);
    assert!(
        !koko
            .shell
            .surface_generations
            .keys()
            .any(|key| key.contains("offers")),
        "settings tab fetch must not ask accounts.offers"
    );
    // A stray offers answer folds nowhere: no raw payload
    // lands in row_status.
    koko.settings_surface_event(
        &mut store,
        "settings.offers",
        &json!({"offers": [{"kind": "claude"}]}),
    );
    assert!(
        !koko
            .settings_page
            .row_status
            .contains_key("accounts.offers")
    );
}
