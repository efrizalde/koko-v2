//! Account and ACP domain mutations.
//! Split from `settings_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{
    AccountsCreateParams, AccountsSignOutParams, AccountsUpdateParams, AcpAddLocalParams,
    AcpUpdateParams, AddAccountState, Answer, ContractValue, DataError, Json, Koko, Store, Value,
    account_cross_key, arg_bool_opt, arg_str, arg_str_opt, json, methods, shapes,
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
                // An empty/bogus id names no account; it
                // cleared the chosen selection.
                // Both halves must be canonical: a padded
                // instance rides to the usage call verbatim.
                let Some(id) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_account_id(x))
                else {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                };
                self.settings_page.selected_account = id.clone();
                if let Some((kind, instance)) = id.split_once(':')
                    && instance != "@agent"
                {
                    // Tagged per account: re-picking the
                    // same account supersedes its older
                    // usage read, another account's does not.
                    self.surface_call_tagged(
                        store,
                        &format!("settings.account.usage:{id}"),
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
                // A login answer still in flight belongs
                // to the previous dialog, not this one.
                self.invalidate_surface("settings.login");
                self.announce();
            }
            "accountAddClose" => {
                self.settings_page.add_account.open = false;
                self.invalidate_surface("settings.login");
                self.announce();
            }
            "accountAddProvider" => {
                if let Some(kind) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x)) {
                    self.settings_page.add_account.kind = kind;
                }
                self.announce();
            }
            "accountAddName" => {
                // Bogus text read as "" and wiped the draft;
                // an explicit "" still clears.
                if let Some(name) = arg_str_opt(args, 0) {
                    self.settings_page.add_account.name = name;
                }
                self.announce();
            }
            "accountAddFolder" => {
                if let Some(folder) = arg_str_opt(args, 0) {
                    self.settings_page.add_account.folder = folder;
                }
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
                // Only the sign-in modes exist; a bogus word
                // rode to the daemon verbatim on start.
                if let Some(mode) = arg_str_opt(args, 0).filter(|mode| {
                    matches!(
                        mode.as_str(),
                        "browser" | "paste" | "device_code" | "terminal"
                    )
                }) {
                    self.settings_page.add_account.mode = mode;
                }
                self.announce();
            }
            "accountStart" => {
                // The start button only exists while the
                // dialog is open and idle/failed: a stale or
                // repeated start (double click, keyboard
                // repeat) sent a second login.start and
                // orphaned the first login session.
                let add = self.settings_page.add_account.clone();
                if !add.open || !matches!(add.phase.as_str(), "" | "idle" | "failed") {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                }
                self.settings_page.add_account.phase = "starting".to_string();
                self.settings_page.add_account.problem.clear();
                // A retry must not let input/finish name
                // the previous attempt's session or code.
                self.settings_page.add_account.login_id.clear();
                self.settings_page.add_account.url.clear();
                self.settings_page.add_account.user_code.clear();
                self.settings_page.add_account.paste_code.clear();
                self.settings_page.add_account.instance.clear();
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
                self.surface_call_tagged(
                    store,
                    "settings.login",
                    "providers.accounts.login.start",
                    params,
                );
                self.announce();
            }
            "accountLoginInput" => {
                // Bogus text wiped the paste draft and sent
                // an empty code to the daemon.
                let Some(code) = arg_str_opt(args, 0) else {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                };
                self.settings_page.add_account.paste_code = code.clone();
                // No login in flight names no session: the
                // draft still records, but sending input for
                // id "" (or a cancelled login) is bogus.
                let id = self.settings_page.add_account.login_id.clone();
                if !id.is_empty() {
                    self.surface_call_tagged(
                        store,
                        "settings.login",
                        "providers.accounts.login.input",
                        json!({ "id": id, "code": code }),
                    );
                }
                self.announce();
            }
            "accountLoginCancel" => {
                // Cancelling with no login in flight sent
                // cancel for id ""; clearing the id also
                // stops a stale finish/input naming the
                // cancelled session afterwards.
                let id = std::mem::take(&mut self.settings_page.add_account.login_id);
                if !id.is_empty() {
                    // Tag then invalidate: the cancel's own
                    // answer (and the cancelled session's)
                    // drops instead of resurrecting the
                    // session in the closed dialog.
                    let tag = self.tagged_surface("settings.login");
                    self.invalidate_surface("settings.login");
                    self.surface_call(
                        store,
                        &tag,
                        "providers.accounts.login.cancel",
                        json!({ "id": id }),
                    );
                } else {
                    self.invalidate_surface("settings.login");
                }
                self.settings_page.add_account.open = false;
                self.announce();
            }
            "accountLoginFinish" => {
                // A bogus flag read as make_default off and
                // finished the login anyway.
                let Some(make_default) = arg_bool_opt(args, 0) else {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                };
                let add = self.settings_page.add_account.clone();
                // Settle once: a repeated finish re-sent
                // login.finish for the same session. The
                // failure fold resets phase to "failed", so
                // retry after a real failure still works.
                if !add.login_id.is_empty() && add.phase != "finishing" {
                    self.settings_page.add_account.phase = "finishing".to_string();
                    self.surface_call_tagged(
                        store,
                        "settings.login",
                        "providers.accounts.login.finish",
                        json!({
                            "id": add.login_id,
                            "name": add.name,
                            "make_default": make_default,
                        }),
                    );
                }
                self.announce();
            }
            "accountRename" => {
                // Bogus text read as "" and renamed the
                // account to nothing.
                let (Some(id), Some(name)) = (arg_str_opt(args, 0), arg_str_opt(args, 1)) else {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                };
                // An explicit blank name renames to nothing
                // just as a bogus arg did.
                if name.trim().is_empty() {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                }
                if name.chars().count() > 120 {
                    self.settings_page
                        .row_status
                        .insert(id, "Enter a name up to 120 characters.".to_string());
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                }
                if let Some((kind, instance)) = id.split_once(':').filter(|(kind, instance)| {
                    crate::is_canonical_id(kind) && crate::is_canonical_id(instance)
                }) {
                    let params = AccountsUpdateParams {
                        kind: kind.to_string(),
                        instance: instance.to_string(),
                        name: Some(name),
                        color: None,
                    };
                    self.surface_call_tagged(
                        store,
                        "settings.accounts.changed",
                        methods::providers::ACCOUNTS_UPDATE,
                        serde_json::to_value(params).unwrap_or_else(|_| json!({})),
                    );
                }
                self.announce();
            }
            "accountColor" => {
                // A blank/padded color rode to the daemon
                // verbatim; row picks and hex values are
                // canonical spellings.
                let (Some(id), Some(color)) = (
                    arg_str_opt(args, 0),
                    arg_str_opt(args, 1).filter(|color| crate::is_canonical_id(color)),
                ) else {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                };
                if let Some((kind, instance)) = id.split_once(':').filter(|(kind, instance)| {
                    crate::is_canonical_id(kind) && crate::is_canonical_id(instance)
                }) {
                    let params = AccountsUpdateParams {
                        kind: kind.to_string(),
                        instance: instance.to_string(),
                        name: None,
                        color: Some(color),
                    };
                    self.surface_call_tagged(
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
                // A bogus switch read as off and persisted
                // manual_only for the account.
                let (Some(id), Some(on)) = (arg_str_opt(args, 0), arg_bool_opt(args, 1)) else {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                };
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
                if let Some(id) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_account_id(x))
                {
                    self.settings_page.projects_account = id;
                }
                self.announce();
            }
            "accountProjectsSave" => {
                // A bogus/unparseable path list read as []
                // and wiped every assignment for the account;
                // a real "[]" still clears.
                let (Some(id), Some(paths)) = (
                    arg_str_opt(args, 0),
                    arg_str_opt(args, 1)
                        .and_then(|text| serde_json::from_str::<Vec<String>>(&text).ok())
                        // A blank entry names no folder; filing
                        // it would assign "" to the account.
                        .filter(|paths| paths.iter().all(|path| !path.trim().is_empty())),
                ) else {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                };
                if let Some((kind, instance)) = id.split_once(':').filter(|(kind, instance)| {
                    crate::is_canonical_id(kind) && crate::is_canonical_id(instance)
                }) {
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
                    self.settings_page.projects_account.clear();
                }
            }
            "accountSignIn" => {
                let Some(kind) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x)) else {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                };
                // A login already in flight must not be
                // orphaned by a repeated sign-in start.
                if self.settings_page.add_account.open
                    && !matches!(
                        self.settings_page.add_account.phase.as_str(),
                        "" | "idle" | "failed"
                    )
                {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                }
                let locality = if self.daemon_remote {
                    crate::account_login::DaemonLocality::Remote
                } else {
                    crate::account_login::DaemonLocality::Local
                };
                let mode = crate::account_login::account_login_mode(&kind, locality);
                self.surface_call_tagged(
                    store,
                    "settings.login",
                    "providers.accounts.login.start",
                    json!({ "kind": kind, "mode": mode }),
                );
                self.settings_page.add_account.mode = mode.to_string();
                self.settings_page.add_account.handoff_port = 0;
                // As accountStart: no previous session's
                // id/code/problem rides into this attempt.
                self.settings_page.add_account.login_id.clear();
                self.settings_page.add_account.url.clear();
                self.settings_page.add_account.user_code.clear();
                self.settings_page.add_account.paste_code.clear();
                self.settings_page.add_account.instance.clear();
                self.settings_page.add_account.problem.clear();
                self.settings_page.add_account.open = true;
                self.settings_page.add_account.kind = kind;
                self.settings_page.add_account.phase = "starting".to_string();
                self.announce();
            }
            "accountSignOut" => {
                // A bogus/empty id cleared the pending
                // confirm target.
                if let Some(id) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_account_id(x))
                {
                    self.settings_page.sign_out_account = id;
                    // A changed answer still in flight must
                    // not clear this confirm when it lands.
                    self.invalidate_surface("settings.accounts.changed");
                }
                self.announce();
            }
            "accountSignOutConfirm" => {
                // Take the target (as machineRemoveConfirm
                // does): leaving it set re-sent sign-out on
                // a repeated/stale confirm before the
                // daemon's changed fold cleared it.
                let id = std::mem::take(&mut self.settings_page.sign_out_account);
                if let Some((kind, instance)) = id.split_once(':') {
                    let params = AccountsSignOutParams {
                        kind: kind.to_string(),
                        instance: instance.to_string(),
                        confirm_terminal: true,
                    };
                    self.surface_call_tagged(
                        store,
                        "settings.accounts.changed",
                        methods::providers::ACCOUNTS_SIGN_OUT,
                        serde_json::to_value(params).unwrap_or_else(|_| json!({})),
                    );
                }
                self.announce();
            }
            "accountRemove" => {
                // A bogus/empty id cleared the pending
                // confirm target.
                if let Some(id) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_account_id(x))
                {
                    self.settings_page.remove_account = id;
                    self.invalidate_surface("settings.accounts.changed");
                }
                self.announce();
            }
            "accountRemoveConfirm" => {
                // Take the target: a repeated confirm
                // re-sent the destructive remove.
                let id = std::mem::take(&mut self.settings_page.remove_account);
                if let Some((kind, instance)) = id.split_once(':') {
                    self.surface_call_tagged(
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
                let (Some(kind), Some(name)) = (
                    arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x)),
                    arg_str_opt(args, 1).filter(|name| !name.trim().is_empty()),
                ) else {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                };
                let params = AccountsCreateParams {
                    kind,
                    name,
                    directory: None,
                };
                self.surface_call_tagged(
                    store,
                    "settings.accounts.changed",
                    methods::providers::ACCOUNTS_CREATE,
                    serde_json::to_value(params).unwrap_or_else(|_| json!({})),
                );
                self.announce();
            }
            "accountSharing" => {
                // A bogus word read as "own" and persisted
                // allow_lending false.
                let (Some(kind), Some(shared)) = (
                    arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x)),
                    match arg_str_opt(args, 1).as_deref() {
                        Some("shared") => Some(true),
                        Some("own") => Some(false),
                        _ => None,
                    },
                ) else {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                };
                self.settings_edit(
                    store,
                    &format!("providers.{kind}.allow_lending"),
                    Json::Bool(shared),
                );
            }
            "acpSearch" => {
                if let Some(search) = arg_str_opt(args, 0) {
                    self.settings_page.acp_search = search;
                }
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
                if let Some(id) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x)) {
                    self.settings_page.acp_install_confirm = id;
                    // A changed answer still in flight must
                    // not clear this confirm/panel on landing.
                    self.invalidate_surface("settings.acp.changed");
                }
                self.announce();
            }
            "acpInstallConfirm" => {
                // Take the target: a repeated confirm
                // re-sent the install.
                let id = std::mem::take(&mut self.settings_page.acp_install_confirm);
                if !id.is_empty() {
                    self.surface_call_tagged(
                        store,
                        "settings.acp.changed",
                        methods::acp::AGENTS_INSTALL,
                        json!({ "registry_id": id }),
                    );
                }
                self.announce();
            }
            "acpInstallCancel" => {
                self.settings_page.acp_install_confirm.clear();
                self.announce();
            }
            "acpOwn" => {
                let (Some(id), Some(program)) = (
                    arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x)),
                    arg_str_opt(args, 1).filter(|program| !program.trim().is_empty()),
                ) else {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                };
                self.surface_call_tagged(
                    store,
                    "settings.acp.changed",
                    methods::acp::AGENTS_INSTALL,
                    json!({ "registry_id": id, "program": program }),
                );
                self.announce();
            }
            "acpAddLocalOpen" => {
                self.settings_page.acp_panel = ":local".to_string();
                self.invalidate_surface("settings.acp.changed");
                self.announce();
            }
            "acpAddLocal" => {
                let (Some(name), Some(program), Some(extra)) = (
                    arg_str_opt(args, 0).filter(|name| !name.trim().is_empty()),
                    arg_str_opt(args, 1).filter(|program| !program.trim().is_empty()),
                    arg_str_opt(args, 2),
                ) else {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                };
                let params = AcpAddLocalParams {
                    name,
                    program,
                    args: extra.split_whitespace().map(str::to_string).collect(),
                    env: std::collections::BTreeMap::new(),
                };
                self.surface_call_tagged(
                    store,
                    "settings.acp.changed",
                    methods::acp::AGENTS_ADD_LOCAL,
                    serde_json::to_value(params).unwrap_or_else(|_| json!({})),
                );
                self.announce();
            }
            "acpPanel" => {
                if let (Some(instance), Some(panel)) = (
                    arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x)),
                    arg_str_opt(args, 1),
                ) {
                    self.settings_page.acp_panel = format!("{instance}:{panel}");
                    self.invalidate_surface("settings.acp.changed");
                }
                self.announce();
            }
            "acpForm" => {
                // Bogus text wiped the form draft (the API
                // key included); a bogus field name filed
                // junk entries in the form map.
                if let (Some(field), Some(value)) = (
                    arg_str_opt(args, 0)
                        .filter(|field| matches!(field.as_str(), "program" | "args" | "key_value")),
                    arg_str_opt(args, 1),
                ) {
                    self.settings_page.acp_form.insert(field, value);
                }
                self.announce();
            }
            "acpUpdate" => {
                let Some(instance) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x))
                else {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                };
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
                self.surface_call_tagged(
                    store,
                    "settings.acp.changed",
                    methods::acp::AGENTS_UPDATE,
                    serde_json::to_value(params).unwrap_or_else(|_| json!({})),
                );
                self.announce();
            }
            "acpUpgrade" => {
                let Some(instance) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x))
                else {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                };
                let params = AcpUpdateParams {
                    instance,
                    name: None,
                    program: None,
                    args: None,
                    env: std::collections::BTreeMap::new(),
                    upgrade: true,
                };
                self.surface_call_tagged(
                    store,
                    "settings.acp.changed",
                    methods::acp::AGENTS_UPDATE,
                    serde_json::to_value(params).unwrap_or_else(|_| json!({})),
                );
                self.announce();
            }
            "acpSetSecret" => {
                // A bogus instance sent the secret to ""
                // and dropped the typed key draft.
                let Some(instance) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x))
                else {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                };
                let value = self
                    .settings_page
                    .acp_form
                    .get("key_value")
                    .cloned()
                    .unwrap_or_default();
                // An empty key names no secret: a repeated
                // set (the draft is dropped after the
                // first) sent value "" to the daemon.
                if value.is_empty() {
                    self.announce();
                    return Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())));
                }
                self.surface_call_tagged(
                    store,
                    "settings.acp.changed",
                    "acp.agents.set_secret",
                    json!({ "instance": instance, "name": "API_KEY", "value": value }),
                );
                self.settings_page.acp_form.remove("key_value");
                self.announce();
            }
            "acpRemoveOpen" => {
                if let Some(id) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x)) {
                    self.settings_page.acp_remove_confirm = id;
                    self.invalidate_surface("settings.acp.changed");
                }
                self.announce();
            }
            "acpRemoveCancel" => {
                self.settings_page.acp_remove_confirm.clear();
                self.announce();
            }
            "acpRemove" => {
                // Take the target: a repeated confirm
                // re-sent the destructive remove.
                let instance = std::mem::take(&mut self.settings_page.acp_remove_confirm);
                if !instance.is_empty() {
                    self.surface_call_tagged(
                        store,
                        "settings.acp.changed",
                        methods::acp::AGENTS_REMOVE,
                        json!({ "instance": instance }),
                    );
                }
                self.announce();
            }
            "acpSignIn" => {
                if let Some(instance) = arg_str_opt(args, 0).filter(|x| crate::is_canonical_id(x)) {
                    self.surface_call_tagged(
                        store,
                        "settings.acp.changed",
                        methods::providers::ACCOUNTS_SIGN_IN,
                        json!({ "kind": "acp", "instance": instance }),
                    );
                }
                self.announce();
            }
            _ => return None,
        }
        Some(Ok(Answer::Now(shapes::Reply { ok: true }.to_value())))
    }
}
