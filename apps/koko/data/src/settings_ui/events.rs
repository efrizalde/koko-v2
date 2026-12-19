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
                if let Ok(list) = serde_json::from_value::<
                    koko_protocol::composer::ProvidersListResult,
                >(result.clone())
                {
                    self.settings_page.providers = list.providers;
                    self.settings_page.providers_loaded = true;
                }
                if let Some(map) = result
                    .get("coordinator_mcp_servers")
                    .and_then(Json::as_object)
                {
                    self.settings_page.coordinator_mcp = map
                        .iter()
                        .map(|(kind, servers)| {
                            (
                                kind.clone(),
                                servers
                                    .as_array()
                                    .map(|list| {
                                        list.iter()
                                            .filter_map(|s| s.as_str().map(str::to_string))
                                            .collect()
                                    })
                                    .unwrap_or_default(),
                            )
                        })
                        .collect();
                }
            }
            "settings.accounts" => {
                if let Ok(list) = serde_json::from_value::<
                    koko_protocol::composer::AccountsListResult,
                >(result.clone())
                {
                    self.settings_page.accounts = list.accounts;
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
                        let kind = json_str(entry, "kind");
                        if !kind.is_empty() {
                            self.settings_page
                                .harness_updates
                                .insert(kind, entry.clone());
                        }
                    }
                }
            }
            "settings.harness_run" => {
                let kind = json_str(result, "kind");
                self.settings_page.harness_busy.retain(|busy| busy != &kind);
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
                    self.settings_page.acp_agents = list.agents;
                    self.settings_page.acp_loaded = true;
                    self.settings_page.acp_problem.clear();
                }
            }
            "settings.acp.registry" => {
                if let Ok(list) = AcpRegistryResult::deserialize(result) {
                    self.settings_page.acp_registry = list.agents;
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
                let kind = json_str(result, "kind");
                let instance = json_str(result, "instance");
                let percent = result
                    .get("percent_left")
                    .and_then(Json::as_f64)
                    .unwrap_or(-1.0);
                if !kind.is_empty() {
                    self.settings_page
                        .account_usage
                        .insert(format!("{kind}:{instance}"), percent);
                }
            }
            "settings.login" => self.settings_apply_login(store, result),
            "settings.pairing.create" => {
                self.settings_page.pairing.creating = false;
                if let Ok(created) = PairingCreateResult::deserialize(result) {
                    self.settings_page.pairing.code = created.code;
                    self.settings_page.pairing.expires_at = created.expires_at;
                    self.settings_page.pairing.endpoints = created.endpoints;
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
                    self.settings_page.tokens = list.tokens;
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
                self.settings_page.machine_code = json_str(result, "code");
                self.settings_page.machine_code_endpoints = result
                    .get("endpoints")
                    .and_then(Json::as_array)
                    .map(|list| {
                        list.iter()
                            .filter_map(|e| e.as_str().map(str::to_string))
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
                let folder = json_str(result, "path");
                let line = worktree_usage_line(result);
                if !folder.is_empty() {
                    self.settings_page.worktree_usage.insert(folder, line);
                }
            }
            "settings.worktree.clean" => {
                let folder = json_str(result, "path");
                let line = worktree_clean_line(result);
                if !folder.is_empty() {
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
        let machines: Vec<(String, String, bool, String)> = result
            .get("machines")
            .and_then(Json::as_array)
            .map(|list| {
                list.iter()
                    .map(|machine| {
                        (
                            json_str(machine, "id"),
                            json_str(machine, "name"),
                            json_bool(machine, "is_self"),
                            json_str(machine, "state"),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let name_of = |id: &str| -> String {
            machines
                .iter()
                .find(|(machine_id, _, _, _)| machine_id == id)
                .map_or_else(|| id.to_string(), |(_, name, _, _)| name.clone())
        };
        let is_self = |id: &str| -> bool {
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
                    .map(|field| NetworkField {
                        path: json_str(field, "path"),
                        values: field
                            .get("values")
                            .and_then(Json::as_array)
                            .map(|values| {
                                values
                                    .iter()
                                    .map(|entry| {
                                        let machine_id = json_str(entry, "machine_id");
                                        NetworkFieldValue {
                                            machine_name: name_of(&machine_id),
                                            is_self: is_self(&machine_id),
                                            machine_id,
                                            value: entry.get("value").cloned(),
                                        }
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
                                    .filter_map(|p| p.as_str().map(name_of))
                                    .collect()
                            })
                            .unwrap_or_default(),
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
        add.login_id = json_str(result, "id");
        add.phase = json_str(result, "phase");
        add.url = json_str(result, "url");
        add.handoff_port = result
            .get("handoff")
            .and_then(|handoff| handoff.get("port"))
            .and_then(Json::as_u64)
            .unwrap_or(0);
        add.user_code = json_str(result, "user_code");
        if let Some(instance) = result.get("instance").and_then(Json::as_str) {
            add.instance = instance.to_string();
        }
        if let Some(error) = result
            .get("error")
            .and_then(Json::as_str)
            .filter(|error| !error.is_empty())
        {
            add.problem = error.to_string();
        }
        if add.phase == "signed_in" {
            if add.name.is_empty() {
                add.name = json_str(result, "suggested_name");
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
