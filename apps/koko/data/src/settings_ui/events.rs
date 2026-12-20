//! Surface-call result folding for settings tags.
//! Split from `settings_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{
    AccessTokensResult, AcpAgentsListResult, AcpRegistryResult, DaemonUpdateStatus, Json, Koko,
    NetworkField, NetworkFieldValue, PairingCreateResult, READ_FAILED_LINE, Settings,
    SettingsStore, StoragePhase, StorageStats, Store, json, json_bool, json_str, json_u64, methods,
    worktree_clean_line, worktree_usage_line,
};

use serde::Deserialize;

impl Koko {
    /// Folds a surface-call result for settings tags.
    pub fn settings_surface_event(&mut self, store: &mut Store, tag: &str, result: &Json) {
        match tag {
            "settings.get" => {
                self.settings_page.loading = false;
                match Settings::deserialize(result) {
                    Ok(document) => {
                        self.settings_page.store = Some(SettingsStore::new(document));
                        self.settings_page.read_problem.clear();
                    }
                    Err(_) => {
                        self.settings_page.read_problem =
                            "Koko sent settings this build could not read.".to_string();
                    }
                }
            }
            "settings.update" => {
                if let Ok(saved) = Settings::deserialize(result) {
                    let next = self
                        .settings_page
                        .store
                        .as_mut()
                        .and_then(|store| store.write_succeeded(saved));
                    if next.is_none() {
                        self.share_changed_fields(store);
                    }
                    self.queue_settings_write(store, next);
                }
            }
            "settings.share" => {
                self.settings_page.share_waiting.clear();
                self.surface_call(
                    store,
                    "settings.network_view",
                    "settings.network_view",
                    json!({}),
                );
            }
            "settings.network_view" => self.settings_apply_network_view(result),
            "settings.providers" => {
                if let Ok(list) = koko_protocol::composer::ProvidersListResult::deserialize(result)
                {
                    // A padded kind twins the canonical row
                    // (and matches no harness/busy key); a
                    // blank kind names no provider.
                    self.settings_page.providers =
                        crate::dedupe_by_id(list.providers, |provider| &mut provider.kind);
                    self.settings_page.providers_loaded = true;
                }
                if let Some(map) = result
                    .get("coordinator_mcp_servers")
                    .and_then(Json::as_object)
                {
                    // Kinds/servers key settings paths: a
                    // padded spelling writes a junk twin of
                    // the real `coordinator_mcp_servers` entry.
                    let mut seen_kinds = std::collections::HashSet::new();
                    self.settings_page.coordinator_mcp = map
                        .iter()
                        .filter_map(|(kind, servers)| {
                            let kind = crate::canonical_id(kind)?;
                            if !seen_kinds.insert(kind.clone()) {
                                return None;
                            }
                            let mut seen_servers = std::collections::HashSet::new();
                            let servers = servers
                                .as_array()
                                .map(|list| {
                                    list.iter()
                                        .filter_map(|s| s.as_str().and_then(crate::canonical_id))
                                        .filter(|server| seen_servers.insert(server.clone()))
                                        .collect()
                                })
                                .unwrap_or_default();
                            Some((kind, servers))
                        })
                        .collect();
                }
            }
            "settings.accounts" => {
                if let Ok(list) = koko_protocol::composer::AccountsListResult::deserialize(result) {
                    // `kind:instance` is the account identity
                    // every action sends: padded halves twin
                    // the real account, a blank half names
                    // none, and a repeat lists once.
                    let mut seen = std::collections::HashSet::new();
                    self.settings_page.accounts = list
                        .accounts
                        .into_iter()
                        .filter_map(|mut account| {
                            account.provider.kind = crate::canonical_id(&account.provider.kind)?;
                            account.provider.instance =
                                crate::canonical_id(&account.provider.instance)?;
                            let id =
                                format!("{}:{}", account.provider.kind, account.provider.instance);
                            seen.insert(id).then_some(account)
                        })
                        .collect();
                    self.settings_page.accounts_loaded = true;
                    self.settings_page.accounts_problem.clear();
                    if self.settings_page.selected_account.is_empty()
                        && let Some(first) = self.settings_page.accounts.first()
                    {
                        self.settings_page.selected_account =
                            format!("{}:{}", first.provider.kind, first.provider.instance);
                    }
                }
            }
            "settings.harness_updates" => {
                if let Some(list) = result.get("updates").and_then(Json::as_array) {
                    for entry in list {
                        // Keyed by provider kind: a padded
                        // spelling matches no provider row.
                        if let Some(kind) = crate::canonical_id(&json_str(entry, "kind")) {
                            self.settings_page
                                .harness_updates
                                .insert(kind, entry.clone());
                        }
                    }
                }
            }
            "settings.harness_run" => {
                // A padded kind still settles its busy row;
                // a blank one settles nothing.
                if let Some(kind) = crate::canonical_id(&json_str(result, "kind")) {
                    self.settings_page
                        .harness_busy
                        .retain(|busy| busy.trim() != kind);
                }
                self.surface_call(
                    store,
                    "settings.harness_updates",
                    "harness_updates.list",
                    json!({}),
                );
                self.surface_call(
                    store,
                    "settings.providers",
                    methods::providers::LIST,
                    json!({}),
                );
            }
            "settings.acp.agents" => {
                if let Ok(list) = AcpAgentsListResult::deserialize(result) {
                    self.settings_page.acp_agents =
                        crate::dedupe_by_id(list.agents, |agent| &mut agent.instance);
                    self.settings_page.acp_loaded = true;
                    self.settings_page.acp_problem.clear();
                }
            }
            "settings.acp.registry" => {
                if let Ok(list) = AcpRegistryResult::deserialize(result) {
                    self.settings_page.acp_registry =
                        crate::dedupe_by_id(list.agents, |agent| &mut agent.id);
                    self.settings_page.acp_registry_loaded = true;
                }
                if let Some(problem) = result.get("problem").and_then(Json::as_str) {
                    self.settings_page.acp_problem = problem.to_string();
                }
            }
            "settings.acp.changed" => {
                self.settings_page.acp_install_confirm.clear();
                self.settings_page.acp_remove_confirm.clear();
                self.settings_page.acp_panel.clear();
                self.surface_call(
                    store,
                    "settings.acp.agents",
                    methods::acp::AGENTS_LIST,
                    json!({ "probe": true }),
                );
                self.surface_call(
                    store,
                    "settings.accounts",
                    methods::providers::ACCOUNTS_LIST,
                    json!({ "refresh": false }),
                );
            }
            "settings.accounts.changed" => {
                self.settings_page.remove_account.clear();
                self.settings_page.sign_out_account.clear();
                self.surface_call(
                    store,
                    "settings.accounts",
                    methods::providers::ACCOUNTS_LIST,
                    json!({ "refresh": true }),
                );
            }
            "settings.account.usage" => {
                let percent = result
                    .get("percent_left")
                    .and_then(Json::as_f64)
                    .unwrap_or(-1.0);
                // Keyed `kind:instance` like the account
                // rows: padded halves match no row, a blank
                // half names no account.
                if let (Some(kind), Some(instance)) = (
                    crate::canonical_id(&json_str(result, "kind")),
                    crate::canonical_id(&json_str(result, "instance")),
                ) {
                    self.settings_page
                        .account_usage
                        .insert(format!("{kind}:{instance}"), percent);
                }
            }
            "settings.login" => self.settings_apply_login(store, result),
            "settings.pairing.create" => {
                self.settings_page.pairing.creating = false;
                if let Ok(created) = PairingCreateResult::deserialize(result) {
                    // The code/endpoints are typed/copied
                    // verbatim on the other device: padding
                    // is not part of either, blank endpoints
                    // reach nothing.
                    self.settings_page.pairing.code = created.code.trim().to_string();
                    self.settings_page.pairing.expires_at = created.expires_at.trim().to_string();
                    let mut seen = std::collections::HashSet::new();
                    self.settings_page.pairing.endpoints = created
                        .endpoints
                        .iter()
                        .filter_map(|endpoint| crate::canonical_id(endpoint))
                        .filter(|endpoint| seen.insert(endpoint.clone()))
                        .collect();
                    self.settings_page.pairing.problem.clear();
                    if self.settings_page.pairing.address.is_empty()
                        && let Some(first) = self.settings_page.pairing.endpoints.first()
                    {
                        self.settings_page.pairing.address = first.clone();
                    }
                }
            }
            "settings.tokens" => {
                if let Ok(list) = AccessTokensResult::deserialize(result) {
                    self.settings_page.tokens =
                        crate::dedupe_by_id(list.tokens, |token| &mut token.id);
                    self.settings_page.tokens_loaded = true;
                }
            }
            "settings.tokens.changed" => {
                self.surface_call(
                    store,
                    "settings.tokens",
                    methods::access::TOKENS_LIST,
                    json!({}),
                );
            }
            "settings.exposure" => {
                self.settings_page.exposure = Some(result.clone());
                self.settings_page.exposure_problem.clear();
            }
            "settings.storage.stats" => {
                if let Ok(stats) = StorageStats::deserialize(result) {
                    let moving = json_bool(result, "moving_images");
                    self.settings_page.storage = Some(stats);
                    self.settings_page.storage_phase = if moving {
                        StoragePhase::Moving
                    } else if self.settings_page.storage_phase == StoragePhase::Done {
                        StoragePhase::Done
                    } else {
                        StoragePhase::Ready
                    };
                }
            }
            "settings.storage.reclaim" => {
                self.settings_page.freed_bytes = json_u64(result, "freed_bytes");
                self.settings_page.storage_phase = StoragePhase::Done;
                self.surface_call(
                    store,
                    "settings.storage.stats",
                    methods::storage::STATS,
                    json!({}),
                );
            }
            "settings.daemon_update.status" | "settings.daemon_update.check" => {
                self.settings_page.daemon_update_busy = false;
                if let Ok(status) = DaemonUpdateStatus::deserialize(result) {
                    self.settings_page.daemon_update = Some(status);
                    self.settings_page.daemon_update_problem.clear();
                }
            }
            "settings.daemon_update.run" => {
                self.settings_page.daemon_update_busy = false;
                self.surface_call(
                    store,
                    "settings.daemon_update.status",
                    methods::daemon_update::STATUS,
                    json!({}),
                );
            }
            "settings.daemon.info" => {
                self.settings_page.daemon_info = Some(result.clone());
            }
            "settings.activity" => {
                self.settings_page.activity = Some(result.clone());
            }
            "settings.network.status" | "settings.network.changed" => {
                self.settings_page.network_status = Some(result.clone());
                self.settings_page.machines_problem.clear();
                self.settings_page.machine_code.clear();
            }
            "settings.network.code" => {
                self.settings_page.machine_code = json_str(result, "code").trim().to_string();
                let mut seen = std::collections::HashSet::new();
                self.settings_page.machine_code_endpoints = result
                    .get("endpoints")
                    .and_then(Json::as_array)
                    .map(|list| {
                        list.iter()
                            .filter_map(|e| e.as_str().and_then(crate::canonical_id))
                            .filter(|endpoint| seen.insert(endpoint.clone()))
                            .collect()
                    })
                    .unwrap_or_default();
            }
            "settings.network.doctor" => {
                self.settings_page.doctor_busy = false;
                self.settings_page.doctor_results = result
                    .get("checks")
                    .and_then(Json::as_array)
                    .cloned()
                    .unwrap_or_default();
            }
            "settings.integrations" => {
                self.settings_page.integrations = result
                    .get("integrations")
                    .and_then(Json::as_array)
                    .cloned()
                    .unwrap_or_default();
                self.settings_page.integrations_loaded = true;
                self.settings_page.integrations_problem.clear();
            }
            "settings.integrations.changed" => {
                self.settings_page.integrations_busy.clear();
                self.settings_fetch_tab(store);
            }
            "settings.skills" => {
                self.settings_page.skills = Some(result.clone());
                self.settings_page.skills_problem.clear();
            }
            "settings.plugins" => {
                self.settings_page.plugins = Some(result.clone());
                self.settings_page.plugins_problem.clear();
            }
            "settings.worktrees" => {
                self.settings_page.worktrees = result
                    .get("worktrees")
                    .and_then(Json::as_array)
                    .cloned()
                    .unwrap_or_default();
                self.settings_page.worktrees_loaded = true;
                self.settings_page.worktrees_problem.clear();
            }
            "settings.worktree.usage" => {
                // Keyed by worktree path: a padded spelling
                // matches no row's lookup.
                if let Some(folder) = crate::canonical_id(&json_str(result, "path")) {
                    let line = worktree_usage_line(result);
                    self.settings_page.worktree_usage.insert(folder, line);
                }
            }
            "settings.worktree.clean" => {
                if let Some(folder) = crate::canonical_id(&json_str(result, "path")) {
                    let line = worktree_clean_line(result);
                    self.settings_page.worktree_clean.insert(folder, line);
                }
                self.settings_fetch_tab(store);
            }
            "settings.computer" => {
                self.settings_page.computer = Some(result.clone());
                self.settings_page.computer_problem.clear();
            }
            "settings.computer.notes" => {
                self.settings_page.computer_notes = result
                    .get("notes")
                    .and_then(Json::as_array)
                    .cloned()
                    .unwrap_or_default();
            }
            "settings.computer.changed" => {
                self.surface_call(store, "settings.computer", "computer.status", json!({}));
                self.surface_call(
                    store,
                    "settings.computer.notes",
                    "computer.notes.list",
                    json!({}),
                );
            }
            "settings.offers" => {
                self.settings_apply_offers(result);
            }
            _ => {}
        }
        self.announce();
    }

    /// Folds a surface-call failure for settings tags.
    pub fn settings_surface_failed(&mut self, store: &mut Store, tag: &str, message: &str) {
        match tag {
            "settings.get" => {
                self.settings_page.loading = false;
                self.settings_page.read_problem = READ_FAILED_LINE.to_string();
                if let Some(store) = self.settings_page.store.as_mut() {
                    store.read_failed(message);
                }
            }
            "settings.update" => {
                if let Some(settings_store) = self.settings_page.store.as_mut() {
                    settings_store.write_failed();
                    if let Some((title, detail)) = settings_store.take_toast() {
                        self.settings_page.toast("settings-save", title, detail);
                    }
                }
                self.settings_page.share_base = None;
                self.onboarding_permission_write_failed(store);
            }
            "settings.accounts" => {
                self.settings_page.accounts_problem = message.to_string();
            }
            "settings.acp.agents" | "settings.acp.registry" | "settings.acp.changed" => {
                self.settings_page.acp_problem = message.to_string();
            }
            "settings.pairing.create" => {
                self.settings_page.pairing.creating = false;
                self.settings_page.pairing.problem = message.to_string();
            }
            "settings.exposure" => {
                self.settings_page.exposure_problem = message.to_string();
            }
            "settings.storage.stats" => {
                self.settings_page.storage_phase = StoragePhase::Failed;
            }
            "settings.storage.reclaim" => {
                self.settings_page.storage_phase = StoragePhase::Failed;
            }
            "settings.daemon_update.status"
            | "settings.daemon_update.check"
            | "settings.daemon_update.run" => {
                self.settings_page.daemon_update_busy = false;
                self.settings_page.daemon_update_problem = message.to_string();
            }
            "settings.network.status" | "settings.network.changed" | "settings.network.doctor" => {
                self.settings_page.doctor_busy = false;
                self.settings_page.machines_problem = message.to_string();
            }
            "settings.integrations" | "settings.integrations.changed" => {
                self.settings_page.integrations_busy.clear();
                self.settings_page.integrations_problem = message.to_string();
            }
            "settings.skills" => self.settings_page.skills_problem = message.to_string(),
            "settings.plugins" => self.settings_page.plugins_problem = message.to_string(),
            "settings.worktrees" => {
                self.settings_page.worktrees_loaded = true;
                self.settings_page.worktrees_problem =
                    "Koko couldn\u{2019}t list this project\u{2019}s worktrees".to_string();
            }
            "settings.computer" | "settings.computer.notes" | "settings.computer.changed" => {
                self.settings_page.computer_problem = message.to_string();
            }
            "settings.login" => {
                self.settings_page.add_account.problem = message.to_string();
                self.settings_page.add_account.phase = "failed".to_string();
            }
            "settings.harness_run" => {
                self.settings_page.harness_busy.clear();
                self.settings_page.toast(
                    "harness-update",
                    "Couldn\u{2019}t update the agent.",
                    message,
                );
            }
            _ => {}
        }
        self.announce();
    }

    /// Applies a `settings.network_view` result.
    pub(super) fn settings_apply_network_view(&mut self, result: &Json) {
        // Machine ids key the field values below: a padded
        // spelling twins the machine, a blank id names none,
        // and a repeat lists once.
        let mut seen_machines = std::collections::HashSet::new();
        let machines: Vec<(String, String, bool, String)> = result
            .get("machines")
            .and_then(Json::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|machine| {
                        let id = crate::canonical_id(&json_str(machine, "id"))?;
                        if !seen_machines.insert(id.clone()) {
                            return None;
                        }
                        Some((
                            id,
                            json_str(machine, "name").trim().to_string(),
                            json_bool(machine, "is_self"),
                            json_str(machine, "state").trim().to_string(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let name_of = |id: &str| -> String {
            let id = id.trim();
            machines
                .iter()
                .find(|(machine_id, _, _, _)| machine_id == id)
                .map_or_else(|| id.to_string(), |(_, name, _, _)| name.clone())
        };
        let is_self = |id: &str| -> bool {
            let id = id.trim();
            machines
                .iter()
                .find(|(machine_id, _, _, _)| machine_id == id)
                .is_some_and(|(_, _, self_flag, _)| *self_flag)
        };
        self.settings_page.network_fields = result
            .get("fields")
            .and_then(Json::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|field| {
                        // A padded segment matches no setting
                        // the share write can name.
                        let path = json_str(field, "path");
                        if !crate::is_canonical_settings_path(path.trim()) {
                            return None;
                        }
                        Some(NetworkField {
                            path: path.trim().to_string(),
                            values: field
                                .get("values")
                                .and_then(Json::as_array)
                                .map(|values| {
                                    values
                                        .iter()
                                        .filter_map(|entry| {
                                            let machine_id = crate::canonical_id(&json_str(
                                                entry,
                                                "machine_id",
                                            ))?;
                                            Some(NetworkFieldValue {
                                                machine_name: name_of(&machine_id),
                                                is_self: is_self(&machine_id),
                                                machine_id,
                                                value: entry.get("value").cloned(),
                                            })
                                        })
                                        .collect()
                                })
                                .unwrap_or_default(),
                            pending_machines: field
                                .get("pending")
                                .and_then(Json::as_array)
                                .map(|pending| {
                                    pending
                                        .iter()
                                        .filter_map(|p| {
                                            p.as_str()
                                                .and_then(crate::canonical_id)
                                                .map(|id| name_of(&id))
                                        })
                                        .collect()
                                })
                                .unwrap_or_default(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.settings_page.network_machines = machines;
        self.settings_page.network_loaded = true;
    }

    /// Applies an `accounts.offers` result (lender summary only;
    /// offer rows render from the raw payload in the builder).
    pub(super) fn settings_apply_offers(&mut self, result: &Json) {
        self.settings_page
            .row_status
            .insert("accounts.offers".to_string(), result.to_string());
    }

    /// Applies an account-login progress payload.
    pub(super) fn settings_apply_login(&mut self, store: &mut Store, result: &Json) {
        let add = &mut self.settings_page.add_account;
        // A phase update without an id keeps the live login
        // (poll/cancel/finish send it); a padded spelling
        // folds to the canonical id they will send. The
        // phase word and code compare/render verbatim, so
        // their padding is not part of either.
        if let Some(id) = crate::canonical_id(&json_str(result, "id")) {
            add.login_id = id;
        }
        add.phase = json_str(result, "phase").trim().to_string();
        add.url = json_str(result, "url").trim().to_string();
        add.handoff_port = result
            .get("handoff")
            .and_then(|handoff| handoff.get("port"))
            .and_then(Json::as_u64)
            .unwrap_or(0);
        add.user_code = json_str(result, "user_code").trim().to_string();
        if let Some(instance) = result
            .get("instance")
            .and_then(Json::as_str)
            .and_then(crate::canonical_id)
        {
            add.instance = instance;
        }
        if let Some(error) = result
            .get("error")
            .and_then(Json::as_str)
            .filter(|error| !error.is_empty())
        {
            add.problem = error.to_string();
        }
        if add.phase == "signed_in" {
            if add.name.trim().is_empty() {
                add.name = json_str(result, "suggested_name").trim().to_string();
            }
            self.surface_call(
                store,
                "settings.accounts",
                methods::providers::ACCOUNTS_LIST,
                json!({ "refresh": true }),
            );
        }
    }
}
