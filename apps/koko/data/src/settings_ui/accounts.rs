//! Accounts and sharing section descriptors.
//! Split from `settings_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{
    AccountSummary, Json, Settings, SettingsCtx, SettingsOption, SettingsRow, SettingsSection,
    SettingsUi, SwitchState, button_row, json_bool, note_row, provider_label, select_row,
    switch_row,
};

impl SettingsUi {
    pub(super) fn accounts_sections(&self, ctx: &SettingsCtx) -> Vec<SettingsSection> {
        let doc = self.doc();
        let mut rows = Vec::new();
        if !self.accounts_loaded {
            rows.push(note_row("accounts-loading", "Loading accounts\u{2026}", ""));
        } else if !self.accounts_problem.is_empty() {
            rows.push(note_row(
                "accounts-problem",
                &ctx.privacy.display(&self.accounts_problem),
                "",
            ));
        }
        let missing: Vec<String> = ctx
            .providers
            .iter()
            .filter(|provider| !provider.available)
            .map(|provider| provider.display_name.clone())
            .collect();
        if !missing.is_empty() {
            let verb = if missing.len() == 1 {
                "isn\u{2019}t"
            } else {
                "aren\u{2019}t"
            };
            rows.push(note_row(
                "accounts-missing",
                &format!(
                    "{} {verb} installed. Set it up in Agent providers.",
                    missing.join(", ")
                ),
                "",
            ));
        }
        let mut kinds: Vec<String> = ctx.providers.iter().map(|p| p.kind.clone()).collect();
        for account in &self.accounts {
            if !kinds.contains(&account.provider.kind) {
                kinds.push(account.provider.kind.clone());
            }
        }
        for kind in &kinds {
            let group: Vec<&AccountSummary> = self
                .accounts
                .iter()
                .filter(|account| &account.provider.kind == kind)
                .collect();
            rows.push(note_row(
                &format!("accounts-group-{kind}"),
                &provider_label(ctx, kind),
                "",
            ));
            if group.is_empty() {
                // The title already says it; a status line would
                // repeat "Not signed in" under the row.
                rows.push(
                    SettingsRow::new(
                        &format!("account-none-{kind}"),
                        &format!("account-row-{kind}:@agent"),
                        "Not signed in",
                        "account",
                    )
                    .fires("accountSelect", &format!("{kind}:@agent")),
                );
            }
            for account in group {
                let id = format!("{}:{}", account.provider.kind, account.provider.instance);
                let mut row = SettingsRow::new(
                    &format!("account-{id}"),
                    &format!("account-row-{id}"),
                    &ctx.privacy.display(&account.name),
                    "account",
                )
                .desc(
                    account
                        .identity
                        .as_ref()
                        .map_or_else(String::new, |identity| {
                            format!(
                                "{} \u{b7} {}",
                                ctx.privacy
                                    .display(identity.email.as_deref().unwrap_or_default()),
                                identity.plan.clone().unwrap_or_default()
                            )
                        })
                        .as_str(),
                )
                .fires("accountSelect", &id);
                row.flag = id == self.selected_account;
                row.status = match account.status {
                    koko_protocol::composer::AccountStatus::SignedIn => "Signed in",
                    koko_protocol::composer::AccountStatus::NeedsSignIn => "Needs sign-in",
                    koko_protocol::composer::AccountStatus::SignedOut => "Signed out",
                    koko_protocol::composer::AccountStatus::Unknown => "Unknown",
                }
                .to_string();
                if let Some(percent) = self.account_usage.get(&id)
                    && *percent >= 0.0
                {
                    row.value = format!("{}%", percent.round());
                }
                rows.push(row);
            }
        }
        let mut sections = vec![SettingsSection::new("accounts", "Accounts", rows)];
        if let Some(detail) = self.account_detail_section(&doc, ctx) {
            sections.push(detail);
        }
        sections.push(self.sharing_section(&doc, ctx));
        sections
    }

    pub(super) fn account_detail_section(
        &self,
        doc: &Settings,
        ctx: &SettingsCtx,
    ) -> Option<SettingsSection> {
        let selected = &self.selected_account;
        if selected.is_empty() {
            return None;
        }
        if let Some(kind) = selected.strip_suffix(":@agent") {
            return Some(SettingsSection::new(
                "account-detail",
                &provider_label(ctx, kind),
                vec![
                    note_row("account-not-signed-in", "Not signed in", ""),
                    button_row(
                        "account-signin",
                        "account-signin",
                        "Account",
                        "",
                        "Sign in",
                        "accountSignIn",
                        kind,
                    ),
                ],
            ));
        }
        let account = self.accounts.iter().find(|account| {
            format!("{}:{}", account.provider.kind, account.provider.instance) == *selected
        })?;
        let kind = &account.provider.kind;
        let instance = &account.provider.instance;
        let detail = account
            .identity
            .as_ref()
            .map_or_else(String::new, |identity| {
                format!(
                    "{} \u{b7} {}",
                    ctx.privacy
                        .display(identity.email.as_deref().unwrap_or_default()),
                    identity.plan.clone().unwrap_or_default()
                )
            });
        let mut rows = vec![note_row(
            "account-detail-summary",
            &ctx.privacy.display(&account.name),
            &detail,
        )];
        if let Some(percent) = self.account_usage.get(selected)
            && *percent >= 0.0
        {
            rows.push(note_row(
                "account-usage",
                &format!("{}% left", percent.round()),
                "",
            ));
        }
        if let Some(problem) = self.account_usage_problem.get(selected) {
            rows.push(note_row(
                "account-usage-problem",
                "Usage unknown",
                &ctx.privacy.display(problem),
            ));
        }
        let default_key = account_default_key(doc, kind);
        let is_default = default_key == account_cross_key(account);
        let mut default_row = switch_row(
            "account-default",
            &format!("account-default-{selected}"),
            &format!("Default for {}", provider_label(ctx, kind)),
            "",
            &format!("accounts_shared.defaults.{kind}"),
            if is_default {
                SwitchState::On
            } else {
                SwitchState::Off
            },
        );
        default_row.action = "accountDefault".to_string();
        default_row.action_arg = selected.clone();
        default_row.disabled = is_default;
        rows.push(default_row);
        let manual_only = doc
            .extra
            .get("accounts_shared")
            .and_then(|shared| shared.get("profiles"))
            .and_then(|profiles| profiles.get(account_cross_key(account)))
            .is_some_and(|profile| json_bool(profile, "manual_only"));
        let mut suggest = switch_row(
            "account-suggest",
            &format!("account-suggest-{selected}"),
            "Suggest it when another account runs out",
            "",
            &format!(
                "accounts_shared.profiles.{}.manual_only",
                account_cross_key(account)
            ),
            if manual_only {
                SwitchState::Off
            } else {
                SwitchState::On
            },
        );
        suggest.action = "accountSuggest".to_string();
        suggest.action_arg = selected.clone();
        rows.push(suggest);
        rows.push(button_row(
            "account-projects",
            &format!("account-projects-{selected}"),
            "Projects",
            "",
            "Choose\u{2026}",
            "accountProjectsOpen",
            selected,
        ));
        let mut name_row = SettingsRow::new("account-rename", "account-rename", "Name", "text")
            .desc("Enter a name up to 120 characters.")
            .fires("accountRename", selected);
        name_row.value = account.name.clone();
        rows.push(name_row);
        let mut color_row = SettingsRow::new("account-color", "account-color", "Color", "cards")
            .fires("accountColor", selected);
        color_row.value = account.color.clone().unwrap_or_default();
        color_row.options = ["blue", "green", "orange", "pink", "purple", "teal"]
            .iter()
            .map(|color| SettingsOption::new(color, color))
            .collect();
        rows.push(color_row);
        let idle_override = doc
            .providers
            .get(kind)
            .and_then(|provider| provider.extra.get("idle_compaction"))
            .and_then(|idle| idle.get(instance))
            .and_then(Json::as_str)
            .unwrap_or_default()
            .to_string();
        rows.push(select_row(
            "account-idle",
            &format!("account-idle-{selected}"),
            "Compact idle threads",
            "",
            &format!("providers.{kind}.idle_compaction.{instance}"),
            &idle_override,
            vec![
                SettingsOption::new("", "Use the agent setting"),
                SettingsOption::new("when_you_return", "When you return"),
                SettingsOption::new("before_cache_expires", "Before the cache expires"),
                SettingsOption::new("never", "Never"),
            ],
        ));
        let mut sign_out = button_row(
            "account-sign-out",
            &format!("account-sign-out-{selected}"),
            "Sign out",
            "",
            "Sign out\u{2026}",
            "accountSignOut",
            selected,
        );
        sign_out.danger = true;
        rows.push(sign_out);
        let mut remove = button_row(
            "account-remove",
            &format!("account-remove-{selected}"),
            if self.network_machines.len() > 1 {
                "Remove from all machines\u{2026}"
            } else {
                "Remove account\u{2026}"
            },
            "",
            "Remove",
            "accountRemove",
            selected,
        );
        remove.danger = true;
        rows.push(remove);
        Some(SettingsSection::new("account-detail", &account.name, rows))
    }

    pub(super) fn sharing_section(&self, doc: &Settings, ctx: &SettingsCtx) -> SettingsSection {
        let mut rows = vec![note_row(
            "sharing-caption",
            "A machine without its own sign-in uses the one you choose.",
            "",
        )];
        let mut kinds: Vec<String> = ctx.providers.iter().map(|p| p.kind.clone()).collect();
        kinds.retain(|kind| kind != "acp");
        for kind in &kinds {
            let lending = doc
                .providers
                .get(kind)
                .and_then(|provider| provider.extra.get("allow_lending"))
                .and_then(Json::as_bool)
                .unwrap_or(false);
            let mut row = SettingsRow::new(
                &format!("sharing-{kind}"),
                &format!("sharing-{kind}"),
                &provider_label(ctx, kind),
                "select",
            )
            .at_path(&format!("providers.{kind}.allow_lending"));
            row.value = if lending { "shared" } else { "own" }.to_string();
            row.options = vec![
                SettingsOption::new("own", "Each machine signs in"),
                SettingsOption::new("shared", "Share this machine\u{2019}s sign-in"),
            ];
            rows.push(row);
        }
        SettingsSection::new("accounts-sharing", "Shared sign-ins", rows)
    }
}

/// The cross-machine account key (`kind:email`).
#[must_use]
pub fn account_cross_key(account: &AccountSummary) -> String {
    let email = account
        .identity
        .as_ref()
        .and_then(|identity| identity.email.clone())
        .unwrap_or_default();
    format!("{}:{email}", account.provider.kind)
}

/// The current default-account key for a kind.
#[must_use]
pub fn account_default_key(settings: &Settings, kind: &str) -> String {
    settings
        .extra
        .get("accounts_shared")
        .and_then(|shared| shared.get("defaults"))
        .and_then(|defaults| defaults.get(kind))
        .and_then(Json::as_str)
        .map(str::to_string)
        .or_else(|| {
            settings
                .providers
                .get(kind)
                .and_then(|provider| provider.default_account.clone())
        })
        .unwrap_or_default()
}
