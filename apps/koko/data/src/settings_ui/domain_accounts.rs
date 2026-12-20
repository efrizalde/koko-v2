//! Account and ACP domain mutations.
//! Split from `settings_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{
    AccountsCreateParams, AccountsSignOutParams, AccountsUpdateParams, AcpAddLocalParams,
    AcpUpdateParams, AddAccountState, Answer, ContractValue, DataError, Json, Koko, Store, Value,
    account_cross_key, arg_bool, arg_bool_opt, arg_str, json, methods, shapes,
};

impl Koko {
    pub(super) fn settings_domain_account_mutation(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Option<Result<Answer, DataError>> {
        match source {
            "accountSelect" => {
                let id = arg_str(args, 0);
                self.settings_page.selected_account = id.clone();
                if let Some((kind, instance)) = id.split_once(':')
                    && instance != "@agent"
                {
                    self.surface_call(
                        store,
                        "settings.account.usage",
                        "providers.accounts.usage",
                        json!({ "kind": kind, "instance": instance }),
                    );
                }
                self.announce();
            }
            "accountAddOpen" => {
                self.settings_page.add_account = AddAccountState {
                    open: true,
                    kind: self
                        .settings_page
                        .providers
                        .first()
                        .map_or_else(|| "claude-code".to_string(), |p| p.kind.clone()),
                    mode: "browser".to_string(),
                    ..AddAccountState::default()
                };
                self.announce();
            }
            "accountAddClose" => {
                self.settings_page.add_account.open = false;
                self.announce();
            }
            "accountAddProvider" => {
                self.settings_page.add_account.kind = arg_str(args, 0);
                self.announce();
            }
            "accountAddName" => {
                self.settings_page.add_account.name = arg_str(args, 0);
                self.announce();
            }
            "accountAddFolder" => {
                self.settings_page.add_account.folder = arg_str(args, 0);
                self.announce();
            }
            "accountAddAdvanced" => {
                if let Some(on) = arg_bool_opt(args, 0) {
                    self.settings_page.add_account.advanced = on;
                }
                self.announce();
            }
            "accountAddMakeDefault" => {
                if let Some(on) = arg_bool_opt(args, 0) {
                    self.settings_page.add_account.make_default = on;
                }
                self.announce();
            }
            "accountAddMode" => {
                self.settings_page.add_account.mode = arg_str(args, 0);
                self.announce();
            }
            "accountStart" => {
                let add = self.settings_page.add_account.clone();
                self.settings_page.add_account.phase = "starting".to_string();
                self.settings_page.add_account.problem.clear();
                self.settings_page.add_account.handoff_port = 0;
                // No mode picker in the dialog: the default
                // browser mode becomes the code fallback on a
                // remote daemon (see `account_login`).
                let mode = if add.mode == "browser" {
                    crate::account_login::account_login_mode(
                        &add.kind,
                        if self.daemon_remote {
                            crate::account_login::DaemonLocality::Remote
                        } else {
                            crate::account_login::DaemonLocality::Local
                        },
                    )
                    .to_string()
                } else {
                    add.mode.clone()
                };
                self.settings_page.add_account.mode = mode.clone();
                let mut params = json!({
                    "kind": add.kind,
                    "mode": mode,
                    "named": !add.name.is_empty(),
                });
                if !add.folder.is_empty() {
                    params["directory"] = json!(add.folder);
                }
                self.surface_call(
                    store,
                    "settings.login",
                    "providers.accounts.login.start",
                    params,
                );
                self.announce();
            }
            "accountLoginInput" => {
                let code = arg_str(args, 0);
                self.settings_page.add_account.paste_code = code.clone();
                let id = self.settings_page.add_account.login_id.clone();
                self.surface_call(
                    store,
                    "settings.login",
                    "providers.accounts.login.input",
                    json!({ "id": id, "code": code }),
                );
                self.announce();
            }
            "accountLoginCancel" => {
                let id = self.settings_page.add_account.login_id.clone();
                self.surface_call(
                    store,
                    "settings.login",
                    "providers.accounts.login.cancel",
                    json!({ "id": id }),
                );
                self.settings_page.add_account.open = false;
                self.announce();
            }
            "accountLoginFinish" => {
                let add = self.settings_page.add_account.clone();
                self.surface_call(
                    store,
                    "settings.login",
                    "providers.accounts.login.finish",
                    json!({
                        "id": add.login_id,
                        "name": add.name,
                        "make_default": arg_bool(args, 0),
                    }),
                );
                self.announce();
            }
            "accountRename" => {
                let id = arg_str(args, 0);
                let name = arg_str(args, 1);
                if name.chars().count() > 120 {
                    self.settings_page
                        .row_status
                        .insert(id, "Enter a name up to 120 characters.".to_string());
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                }
                if let Some((kind, instance)) = id.split_once(':') {
                    let params = AccountsUpdateParams {
                        kind: kind.to_string(),
                        instance: instance.to_string(),
                        name: Some(name),
                        color: None,
                    };
                    self.surface_call(
                        store,
                        "settings.accounts.changed",
                        methods::providers::ACCOUNTS_UPDATE,
                        serde_json::to_value(params).unwrap_or_else(|_| json!({})),
                    );
                }
                self.announce();
            }
            "accountColor" => {
                let id = arg_str(args, 0);
                if let Some((kind, instance)) = id.split_once(':') {
                    let params = AccountsUpdateParams {
                        kind: kind.to_string(),
                        instance: instance.to_string(),
                        name: None,
                        color: Some(arg_str(args, 1)),
                    };
                    self.surface_call(
                        store,
                        "settings.accounts.changed",
                        methods::providers::ACCOUNTS_UPDATE,
                        serde_json::to_value(params).unwrap_or_else(|_| json!({})),
                    );
                }
                self.announce();
            }
            "accountDefault" => {
                let id = arg_str(args, 0);
                if let Some(account) = self.settings_page.accounts.iter().find(|account| {
                    format!("{}:{}", account.provider.kind, account.provider.instance) == id
                }) {
                    let key = account_cross_key(account);
                    let kind = account.provider.kind.clone();
                    self.settings_edit(
                        store,
                        &format!("accounts_shared.defaults.{kind}"),
                        Json::String(key),
                    );
                }
            }
            "accountSuggest" => {
                let id = arg_str(args, 0);
                let on = arg_bool(args, 1);
                if let Some(account) = self.settings_page.accounts.iter().find(|account| {
                    format!("{}:{}", account.provider.kind, account.provider.instance) == id
                }) {
                    let key = account_cross_key(account);
                    self.settings_edit(
                        store,
                        &format!("accounts_shared.profiles.{key}.manual_only"),
                        Json::Bool(!on),
                    );
                }
            }
            "accountProjectsOpen" => {
                self.settings_page.projects_account = arg_str(args, 0);
                self.announce();
            }
            "accountProjectsSave" => {
                let id = arg_str(args, 0);
                let paths: Vec<String> =
                    serde_json::from_str(&arg_str(args, 1)).unwrap_or_default();
                if let Some((kind, instance)) = id.split_once(':') {
                    let current = self
                        .settings_page
                        .doc()
                        .providers
                        .get(kind)
                        .map(|provider| provider.project_accounts.clone())
                        .unwrap_or_default();
                    let mut next: std::collections::BTreeMap<String, String> = current
                        .into_iter()
                        .filter(|(_, assigned)| assigned != instance)
                        .collect();
                    for path in &paths {
                        next.insert(path.clone(), instance.to_string());
                    }
                    self.settings_edit(
                        store,
                        &format!("providers.{kind}.project_accounts"),
                        serde_json::to_value(next).unwrap_or_else(|_| json!({})),
                    );
                }
                self.settings_page.projects_account.clear();
            }
            "accountSignIn" => {
                let kind = arg_str(args, 0);
                let locality = if self.daemon_remote {
                    crate::account_login::DaemonLocality::Remote
                } else {
                    crate::account_login::DaemonLocality::Local
                };
                let mode = crate::account_login::account_login_mode(&kind, locality);
                self.surface_call(
                    store,
                    "settings.login",
                    "providers.accounts.login.start",
                    json!({ "kind": kind, "mode": mode }),
                );
                self.settings_page.add_account.mode = mode.to_string();
                self.settings_page.add_account.handoff_port = 0;
                self.settings_page.add_account.open = true;
                self.settings_page.add_account.kind = kind;
                self.settings_page.add_account.phase = "starting".to_string();
                self.announce();
            }
            "accountSignOut" => {
                self.settings_page.sign_out_account = arg_str(args, 0);
                self.announce();
            }
            "accountSignOutConfirm" => {
                let id = self.settings_page.sign_out_account.clone();
                if let Some((kind, instance)) = id.split_once(':') {
                    let params = AccountsSignOutParams {
                        kind: kind.to_string(),
                        instance: instance.to_string(),
                        confirm_terminal: true,
                    };
                    self.surface_call(
                        store,
                        "settings.accounts.changed",
                        methods::providers::ACCOUNTS_SIGN_OUT,
                        serde_json::to_value(params).unwrap_or_else(|_| json!({})),
                    );
                }
                self.announce();
            }
            "accountRemove" => {
                self.settings_page.remove_account = arg_str(args, 0);
                self.announce();
            }
            "accountRemoveConfirm" => {
                let id = self.settings_page.remove_account.clone();
                if let Some((kind, instance)) = id.split_once(':') {
                    self.surface_call(
                        store,
                        "settings.accounts.changed",
                        methods::providers::ACCOUNTS_REMOVE,
                        json!({ "kind": kind, "instance": instance }),
                    );
                }
                self.announce();
            }
            "accountRemoveCancel" => {
                self.settings_page.remove_account.clear();
                self.settings_page.sign_out_account.clear();
                self.announce();
            }
            "accountCreate" => {
                let kind = arg_str(args, 0);
                let name = arg_str(args, 1);
                let params = AccountsCreateParams {
                    kind,
                    name,
                    directory: None,
                };
                self.surface_call(
                    store,
                    "settings.accounts.changed",
                    methods::providers::ACCOUNTS_CREATE,
                    serde_json::to_value(params).unwrap_or_else(|_| json!({})),
                );
                self.announce();
            }
            "accountSharing" => {
                let kind = arg_str(args, 0);
                let shared = arg_str(args, 1) == "shared";
                self.settings_edit(
                    store,
                    &format!("providers.{kind}.allow_lending"),
                    Json::Bool(shared),
                );
            }
            "acpSearch" => {
                self.settings_page.acp_search = arg_str(args, 0);
                self.announce();
            }
            "acpShowAll" => {
                self.settings_page.acp_show_all = !self.settings_page.acp_show_all;
                self.announce();
            }
            "acpRefresh" => {
                self.settings_fetch_tab(store);
                self.announce();
            }
            "acpInstall" => {
                self.settings_page.acp_install_confirm = arg_str(args, 0);
                self.announce();
            }
            "acpInstallConfirm" => {
                let id = self.settings_page.acp_install_confirm.clone();
                self.surface_call(
                    store,
                    "settings.acp.changed",
                    methods::acp::AGENTS_INSTALL,
                    json!({ "registry_id": id }),
                );
                self.announce();
            }
            "acpInstallCancel" => {
                self.settings_page.acp_install_confirm.clear();
                self.announce();
            }
            "acpOwn" => {
                let id = arg_str(args, 0);
                let program = arg_str(args, 1);
                self.surface_call(
                    store,
                    "settings.acp.changed",
                    methods::acp::AGENTS_INSTALL,
                    json!({ "registry_id": id, "program": program }),
                );
                self.announce();
            }
            "acpAddLocalOpen" => {
                self.settings_page.acp_panel = ":local".to_string();
                self.announce();
            }
            "acpAddLocal" => {
                let params = AcpAddLocalParams {
                    name: arg_str(args, 0),
                    program: arg_str(args, 1),
                    args: arg_str(args, 2)
                        .split_whitespace()
                        .map(str::to_string)
                        .collect(),
                    env: std::collections::BTreeMap::new(),
                };
                self.surface_call(
                    store,
                    "settings.acp.changed",
                    methods::acp::AGENTS_ADD_LOCAL,
                    serde_json::to_value(params).unwrap_or_else(|_| json!({})),
                );
                self.announce();
            }
            "acpPanel" => {
                let instance = arg_str(args, 0);
                let panel = arg_str(args, 1);
                self.settings_page.acp_panel = format!("{instance}:{panel}");
                self.announce();
            }
            "acpForm" => {
                self.settings_page
                    .acp_form
                    .insert(arg_str(args, 0), arg_str(args, 1));
                self.announce();
            }
            "acpUpdate" => {
                let instance = arg_str(args, 0);
                let params = AcpUpdateParams {
                    instance,
                    name: None,
                    program: self.settings_page.acp_form.get("program").cloned(),
                    args: self
                        .settings_page
                        .acp_form
                        .get("args")
                        .map(|args| args.split_whitespace().map(str::to_string).collect()),
                    env: std::collections::BTreeMap::new(),
                    upgrade: false,
                };
                self.surface_call(
                    store,
                    "settings.acp.changed",
                    methods::acp::AGENTS_UPDATE,
                    serde_json::to_value(params).unwrap_or_else(|_| json!({})),
                );
                self.announce();
            }
            "acpUpgrade" => {
                let params = AcpUpdateParams {
                    instance: arg_str(args, 0),
                    name: None,
                    program: None,
                    args: None,
                    env: std::collections::BTreeMap::new(),
                    upgrade: true,
                };
                self.surface_call(
                    store,
                    "settings.acp.changed",
                    methods::acp::AGENTS_UPDATE,
                    serde_json::to_value(params).unwrap_or_else(|_| json!({})),
                );
                self.announce();
            }
            "acpSetSecret" => {
                let instance = arg_str(args, 0);
                let value = self
                    .settings_page
                    .acp_form
                    .get("key_value")
                    .cloned()
                    .unwrap_or_default();
                self.surface_call(
                    store,
                    "settings.acp.changed",
                    "acp.agents.set_secret",
                    json!({ "instance": instance, "name": "API_KEY", "value": value }),
                );
                self.settings_page.acp_form.remove("key_value");
                self.announce();
            }
            "acpRemoveOpen" => {
                self.settings_page.acp_remove_confirm = arg_str(args, 0);
                self.announce();
            }
            "acpRemoveCancel" => {
                self.settings_page.acp_remove_confirm.clear();
                self.announce();
            }
            "acpRemove" => {
                let instance = self.settings_page.acp_remove_confirm.clone();
                self.surface_call(
                    store,
                    "settings.acp.changed",
                    methods::acp::AGENTS_REMOVE,
                    json!({ "instance": instance }),
                );
                self.announce();
            }
            "acpSignIn" => {
                self.surface_call(
                    store,
                    "settings.acp.changed",
                    methods::providers::ACCOUNTS_SIGN_IN,
                    json!({ "kind": "acp", "instance": arg_str(args, 0) }),
                );
                self.announce();
            }
            _ => return None,
        }
        Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())))
    }
}
