//! Surface-call result folding for settings tags.
//! Split from `settings_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{
    AccessTokensResult, AcpAgentsListResult, AcpRegistryResult, DaemonUpdateStatus, Json, Koko,
    NetworkField, NetworkFieldValue, PairingCreateResult, READ_FAILED_LINE, Settings,
    SettingsStore, StoragePhase, StorageStats, Store, json, json_bool, json_str, methods,
    worktree_clean_line, worktree_usage_line,
};

use serde::Deserialize;

/// Problem line for a success answer this build cannot
/// read: it settles like the matching failure fold
/// (loaded/busy settled, cache kept, problem shown)
/// instead of wedging loading, wiping a cache to an
/// empty lie, or leaving stale rows reading current.
const UNREADABLE_ANSWER: &str = "Koko sent an answer this build could not read.";

/// The worktree row a usage/clean answer may paint: the
/// path the tag asked for, unless the answer names a
/// different one (then neither row is its slot). An
/// untagged answer keys by its own path, as before.
fn worktree_slot(asked: Option<&str>, answered: &str) -> Option<String> {
    let answered = crate::canonical_id(answered);
    match (asked.and_then(crate::canonical_id), answered) {
        (Some(asked), Some(answered)) if asked != answered => None,
        (Some(asked), _) => Some(asked),
        (None, answered) => answered,
    }
}

impl Koko {
    /// Settles one share call's waiting lines. Returns
    /// `None` for a tagged answer no in-flight call
    /// owns (a duplicate, or one whose socket died and
    /// whose lines a newer share has since replaced):
    /// it settles nothing. `Some(None)` is the untagged
    /// legacy fold, clearing wholesale. A recorded call
    /// clears only its own fields, and a field another
    /// in-flight call still carries keeps its line.
    fn settle_settings_share(&mut self, tag: &str) -> Option<Option<Vec<String>>> {
        let Some(generation) = tag.strip_prefix("settings.share#") else {
            self.settings_page.share_waiting.clear();
            return Some(None);
        };
        let generation: u64 = generation.parse().ok()?;
        let index = self
            .settings_page
            .share_in_flight
            .iter()
            .position(|(asked, _)| *asked == generation)?;
        let (_, fields) = self.settings_page.share_in_flight.remove(index);
        for field in &fields {
            let still_carried = self
                .settings_page
                .share_in_flight
                .iter()
                .any(|(_, carried)| carried.contains(field));
            if !still_carried {
                self.settings_page.share_waiting.remove(field);
            }
        }
        Some(Some(fields))
    }

    /// Folds a surface-call result for settings tags.
    pub fn settings_surface_event(&mut self, store: &mut Store, tag: &str, result: &Json) {
        // Shares run concurrently per field, so they
        // settle by their own record instead of the
        // supersede rule below: a neighbour's newer
        // share must not drop this answer (or let this
        // settle clear its waiting line).
        if tag == "settings.share" || tag.starts_with("settings.share#") {
            if self.settle_settings_share(tag).is_some() {
                self.surface_call_tagged(
                    store,
                    "settings.network_view",
                    "settings.network_view",
                    json!({}),
                );
            }
            self.announce();
            return;
        }
        // A superseded ask (the integrations/worktrees
        // project or agent since switched, a pairing or
        // machine code since re-asked, a newer storage or
        // daemon-update call, an older list/status fetch
        // or changed mutation) drops instead of painting
        // its slot over the current one.
        let Some(base) = self.surface_tag_current(tag) else {
            return;
        };
        // Per-slot tags name the slot the answer must
        // settle: an answer naming no (or another) kind,
        // account, or path must not wedge the asked slot's
        // busy row or paint its line under a stranger.
        let harness_kind = base
            .strip_prefix("settings.harness_run:")
            .map(str::to_string);
        let account_usage_id = base
            .strip_prefix("settings.account.usage:")
            .map(str::to_string);
        let worktree_usage_path = base
            .strip_prefix("settings.worktree.usage:")
            .map(str::to_string);
        let worktree_clean_path = base
            .strip_prefix("settings.worktree.clean:")
            .map(str::to_string);
        let integrations_login_id = base
            .strip_prefix("settings.integrations.login:")
            .map(str::to_string);
        // A harness run tags its kind (`settings.harness_run:<kind>`)
        // so runs of different agents supersede only their own.
        let tag = if base.starts_with("settings.harness_run:") {
            "settings.harness_run"
        } else if base.starts_with("settings.account.usage:") {
            "settings.account.usage"
        } else if base.starts_with("settings.worktree.usage:") {
            "settings.worktree.usage"
        } else if base.starts_with("settings.worktree.clean:") {
            "settings.worktree.clean"
        } else if base.starts_with("settings.integrations.login:") {
            "settings.integrations.login"
        } else {
            base.as_str()
        };
        match tag {
            "settings.get" => {
                self.settings_page.loading = false;
                // A read landing over a store whose write
                // is in flight (a retry issued before the
                // edit) would replace the store wholesale,
                // losing the optimistic edit and its
                // flight; the write's own answer (or the
                // changed push) re-syncs the document.
                if self
                    .settings_page
                    .store
                    .as_ref()
                    .is_some_and(|store| store.write_in_flight())
                {
                    self.announce();
                    return;
                }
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
                match Settings::deserialize(result) {
                    Ok(saved) => {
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
                    // An unreadable saved document confirms
                    // nothing: leaving the write in flight
                    // wedges every later edit behind it.
                    // Settle like the failure fold.
                    Err(_) => {
                        if let Some(settings_store) = self.settings_page.store.as_mut() {
                            settings_store.write_failed();
                            if let Some((title, detail)) = settings_store.take_toast() {
                                self.settings_page.toast("settings-save", title, detail);
                            }
                        }
                        self.settings_page.share_base = None;
                        self.onboarding_permission_write_failed(store);
                    }
                }
            }
            "settings.network_view" => {
                self.settings_apply_network_view(result);
                // A fan-out held for the machine list
                // (offline, or the view had not landed
                // when the write did) retries now that
                // the list is known.
                self.share_changed_fields(store);
            }
            "settings.providers" => {
                if let Ok(list) = koko_protocol::composer::ProvidersListResult::deserialize(result)
                {
                    // A padded kind twins the canonical row
                    // (and matches no harness/busy key); a
                    // blank kind names no provider.
                    self.settings_page.providers = crate::dedupe_by_id(
                        list.providers
                            .into_iter()
                            .map(|mut provider| {
                                provider.display_name = provider.display_name.trim().to_string();
                                provider.binary_path = provider
                                    .binary_path
                                    .and_then(|path| crate::canonical_id(&path));
                                provider.version = provider
                                    .version
                                    .and_then(|version| crate::canonical_id(&version));
                                provider
                            })
                            .collect(),
                        |provider| &mut provider.kind,
                    );
                    self.settings_page.providers_loaded = true;
                    self.settings_page.providers_problem.clear();
                } else {
                    self.settings_page.providers_loaded = true;
                    self.settings_page.providers_problem = UNREADABLE_ANSWER.to_string();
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
                            account.name = account.name.trim().to_string();
                            account.color =
                                account.color.and_then(|color| crate::canonical_id(&color));
                            account.directory =
                                account.directory.and_then(|dir| crate::canonical_id(&dir));
                            if let Some(identity) = &mut account.identity {
                                identity.email = identity
                                    .email
                                    .take()
                                    .and_then(|email| crate::canonical_id(&email));
                                identity.plan = identity
                                    .plan
                                    .take()
                                    .and_then(|plan| crate::canonical_id(&plan));
                                identity.organization = identity
                                    .organization
                                    .take()
                                    .and_then(|org| crate::canonical_id(&org));
                            }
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
                } else {
                    self.settings_page.accounts_loaded = true;
                    self.settings_page.accounts_problem = UNREADABLE_ANSWER.to_string();
                }
            }
            "settings.harness_updates" => {
                match result.get("updates").and_then(Json::as_array) {
                    Some(list) => {
                        // The list is the whole reading: a
                        // kind it no longer names has no
                        // update left, so merging kept its
                        // stale row offering one forever.
                        let mut updates = std::collections::HashMap::new();
                        for entry in list {
                            // Keyed by provider kind: a padded
                            // spelling matches no provider row.
                            if let Some(kind) = crate::canonical_id(&json_str(entry, "kind")) {
                                // The stored row's own kind reads
                                // canonical too, not just its key.
                                let mut entry = entry.clone();
                                crate::trim_json_field(&mut entry, "kind");
                                updates.insert(kind, entry);
                            }
                        }
                        self.settings_page.harness_updates = updates;
                    }
                    // No list named is not "no updates":
                    // keep the cache and say so, as a
                    // refused list now does.
                    None => {
                        self.settings_page.toast(
                            "harness-updates",
                            "Couldn\u{2019}t check for agent updates.",
                            UNREADABLE_ANSWER,
                        );
                    }
                }
            }
            "settings.harness_run" | "settings.harness_run_all" => {
                // The tag names the run that settled: an
                // answer naming no (or another) kind left
                // the asked agent's row busy for the
                // session. A padded result kind still
                // settles its own row (untagged legacy).
                // Run-all settles only its own guard: a
                // kind it names may have its own single
                // update still in flight.
                let run_all = base == "settings.harness_run_all";
                if run_all {
                    self.settings_page.harness_update_all_busy = false;
                }
                for kind in [
                    harness_kind.as_deref().and_then(crate::canonical_id),
                    // Only an untagged legacy ask settles
                    // by the result's kind: a tagged (or
                    // run-all) answer naming another agent
                    // must not unbusy that agent's own run.
                    (harness_kind.is_none() && !run_all)
                        .then(|| crate::canonical_id(&json_str(result, "kind")))
                        .flatten(),
                ]
                .into_iter()
                .flatten()
                {
                    self.settings_page
                        .harness_busy
                        .retain(|busy| busy.trim() != kind);
                }
                self.surface_call_tagged(
                    store,
                    "settings.harness_updates",
                    "harness_updates.list",
                    json!({}),
                );
                self.surface_call_tagged(
                    store,
                    "settings.providers",
                    methods::providers::LIST,
                    json!({}),
                );
            }
            "settings.acp.agents" => {
                if let Ok(list) = AcpAgentsListResult::deserialize(result) {
                    self.settings_page.acp_agents = crate::dedupe_by_id(
                        list.agents
                            .into_iter()
                            .map(|mut agent| {
                                agent.name = agent.name.trim().to_string();
                                agent.latest_version = agent
                                    .latest_version
                                    .and_then(|version| crate::canonical_id(&version));
                                // The raw definition's program/
                                // version render verbatim.
                                crate::trim_json_field(&mut agent.agent, "program");
                                crate::trim_json_field(&mut agent.agent, "version");
                                crate::trim_json_field(&mut agent.agent, "source");
                                agent.permission_modes = agent
                                    .permission_modes
                                    .iter()
                                    .filter_map(|mode| crate::canonical_id(mode))
                                    .collect();
                                agent
                            })
                            .collect(),
                        |agent| &mut agent.instance,
                    );
                    self.settings_page.acp_loaded = true;
                    self.settings_page.acp_problem.clear();
                } else {
                    self.settings_page.acp_loaded = true;
                    self.settings_page.acp_problem = UNREADABLE_ANSWER.to_string();
                }
            }
            "settings.acp.registry" => {
                if let Ok(list) = AcpRegistryResult::deserialize(result) {
                    self.settings_page.acp_registry = crate::dedupe_by_id(
                        list.agents
                            .into_iter()
                            .map(|mut agent| {
                                agent.name = agent.name.trim().to_string();
                                agent.version = agent.version.trim().to_string();
                                agent
                            })
                            .collect(),
                        |agent| &mut agent.id,
                    );
                    self.settings_page.acp_registry_loaded = true;
                    self.settings_page.acp_registry_problem.clear();
                } else {
                    self.settings_page.acp_registry_loaded = true;
                    self.settings_page.acp_registry_problem = UNREADABLE_ANSWER.to_string();
                }
                if let Some(problem) = result.get("problem").and_then(Json::as_str) {
                    self.settings_page.acp_registry_problem = problem.to_string();
                }
            }
            "settings.acp.changed" => {
                self.settings_page.acp_install_confirm.clear();
                self.settings_page.acp_remove_confirm.clear();
                self.settings_page.acp_panel.clear();
                self.surface_call_tagged(
                    store,
                    "settings.acp.agents",
                    methods::acp::AGENTS_LIST,
                    json!({ "probe": true }),
                );
                self.surface_call_tagged(
                    store,
                    "settings.accounts",
                    methods::providers::ACCOUNTS_LIST,
                    json!({ "refresh": false }),
                );
            }
            "settings.accounts.changed" => {
                self.settings_page.remove_account.clear();
                self.settings_page.sign_out_account.clear();
                self.surface_call_tagged(
                    store,
                    "settings.accounts",
                    methods::providers::ACCOUNTS_LIST,
                    json!({ "refresh": true }),
                );
            }
            "settings.account.usage" => {
                // No readable percent is not a reading of
                // none: storing the -1 sentinel wiped the
                // percent already shown. Out-of-range and
                // non-finite values name no percent either.
                let percent = result
                    .get("percent_left")
                    .and_then(Json::as_f64)
                    .filter(|percent| percent.is_finite() && (0.0..=100.0).contains(percent));
                // Keyed `kind:instance` like the account
                // rows: padded halves match no row, a blank
                // half names no account. The tag names the
                // account asked: an answer naming another
                // must not paint its percent over that
                // account, and one naming none settles the
                // asked account's slot.
                let answered = match (
                    crate::canonical_id(&json_str(result, "kind")),
                    crate::canonical_id(&json_str(result, "instance")),
                ) {
                    (Some(kind), Some(instance)) => Some(format!("{kind}:{instance}")),
                    _ => None,
                };
                let asked = account_usage_id.as_deref().and_then(|asked| {
                    let (kind, instance) = asked.split_once(':')?;
                    Some(format!(
                        "{}:{}",
                        crate::canonical_id(kind)?,
                        crate::canonical_id(instance)?
                    ))
                });
                let slot = match (&asked, &answered) {
                    (Some(asked), Some(answered)) if asked != answered => None,
                    (Some(asked), _) => Some(asked.clone()),
                    (None, answered) => answered.clone(),
                };
                match (slot, percent) {
                    (Some(slot), Some(percent)) => {
                        self.settings_page
                            .account_usage
                            .insert(slot.clone(), percent);
                        self.settings_page.account_usage_problem.remove(&slot);
                    }
                    // An unreadable/mismatched answer settles
                    // the asked (else answered) account like
                    // the failure fold: cached percent kept,
                    // problem shown, instead of folding
                    // nowhere and reading current.
                    _ => match asked.or(answered) {
                        Some(slot) => {
                            self.settings_page
                                .account_usage_problem
                                .insert(slot, UNREADABLE_ANSWER.to_string());
                        }
                        None => {
                            self.settings_page.accounts_problem = UNREADABLE_ANSWER.to_string();
                        }
                    },
                }
            }
            "settings.login" => self.settings_apply_login(store, result),
            "settings.pairing.create" => {
                self.settings_page.pairing.creating = false;
                if let Ok(created) = PairingCreateResult::deserialize(result)
                    && !created.code.trim().is_empty()
                {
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
                } else {
                    // No readable invitation was created;
                    // say so instead of leaving the press
                    // looking ignored (any older code stays
                    // under the problem, as on failure).
                    self.settings_page.pairing.problem = UNREADABLE_ANSWER.to_string();
                }
            }
            "settings.tokens" => {
                if let Ok(list) = AccessTokensResult::deserialize(result) {
                    // A padded `bootstrap` label slipped
                    // past the hidden-token filter; role and
                    // scopes render/compare verbatim.
                    self.settings_page.tokens = crate::dedupe_by_id(
                        list.tokens
                            .into_iter()
                            .map(|mut token| {
                                token.label = token.label.trim().to_string();
                                token.role = token.role.and_then(|role| crate::canonical_id(&role));
                                let mut seen = std::collections::HashSet::new();
                                token.scopes = token
                                    .scopes
                                    .iter()
                                    .filter_map(|scope| crate::canonical_id(scope))
                                    .filter(|scope| seen.insert(scope.clone()))
                                    .collect();
                                token
                            })
                            .collect(),
                        |token| &mut token.id,
                    );
                    self.settings_page.tokens_loaded = true;
                    self.settings_page.tokens_problem.clear();
                } else {
                    self.settings_page.tokens_loaded = true;
                    self.settings_page.tokens_problem = UNREADABLE_ANSWER.to_string();
                }
            }
            "settings.tokens.changed" | "settings.tokens.revoke_all" => {
                // Only the revoke-all answer settles its
                // guard; a single revoke's must not
                // re-enable it mid-flight.
                if base == "settings.tokens.revoke_all" {
                    self.settings_page.tokens_revoke_all_busy = false;
                }
                self.surface_call_tagged(
                    store,
                    "settings.tokens",
                    methods::access::TOKENS_LIST,
                    json!({}),
                );
            }
            "settings.exposure" => {
                // The mode word picks its segmented option
                // verbatim; padding matches no option. An
                // answer naming no tailscale state is not
                // "off": keep the cache, show the problem.
                if result.get("tailscale").and_then(Json::as_bool).is_some()
                    || !json_str(result, "tailscale_mode").trim().is_empty()
                {
                    let mut exposure = result.clone();
                    crate::trim_json_field(&mut exposure, "tailscale_mode");
                    self.settings_page.exposure = Some(exposure);
                    self.settings_page.exposure_problem.clear();
                } else {
                    self.settings_page.exposure_problem = UNREADABLE_ANSWER.to_string();
                }
            }
            "settings.storage.stats" => {
                if let Ok(mut stats) = StorageStats::deserialize(result) {
                    // Category ids key the size lookups
                    // verbatim; padded reads as zero bytes.
                    stats.categories = crate::canonical_json_rows(stats.categories, "id");
                    let moving = json_bool(result, "moving_images");
                    self.settings_page.storage = Some(stats);
                    self.settings_page.storage_phase = if moving {
                        StoragePhase::Moving
                    } else if self.settings_page.storage_phase == StoragePhase::Done {
                        StoragePhase::Done
                    } else {
                        StoragePhase::Ready
                    };
                } else {
                    // "Reading sizes…" must not outlive an
                    // answer that named no sizes.
                    self.settings_page.storage_phase = StoragePhase::Failed;
                }
            }
            "settings.storage.reclaim" => {
                // No freed count named is not a reclaim
                // that freed nothing: claiming Done painted
                // "Freed 0 B" over a compaction this build
                // cannot confirm. Settle like the failure.
                match result.get("freed_bytes").and_then(Json::as_u64) {
                    Some(freed) => {
                        self.settings_page.freed_bytes = freed;
                        self.settings_page.storage_phase = StoragePhase::Done;
                        self.surface_call_tagged(
                            store,
                            "settings.storage.stats",
                            methods::storage::STATS,
                            json!({}),
                        );
                    }
                    None => {
                        self.settings_page.storage_phase = StoragePhase::Failed;
                    }
                }
            }
            "settings.daemon_update.status" | "settings.daemon_update.check" => {
                self.settings_page.daemon_update_busy = false;
                if let Ok(mut status) = DaemonUpdateStatus::deserialize(result) {
                    status.current = status.current.trim().to_string();
                    status.available = status
                        .available
                        .and_then(|version| crate::canonical_id(&version));
                    self.settings_page.daemon_update = Some(status);
                    self.settings_page.daemon_update_problem.clear();
                } else {
                    self.settings_page.daemon_update_problem = UNREADABLE_ANSWER.to_string();
                }
            }
            "settings.daemon_update.run" => {
                self.settings_page.daemon_update_busy = false;
                self.settings_page.daemon_update_running = false;
                self.surface_call_tagged(
                    store,
                    "settings.daemon_update.status",
                    methods::daemon_update::STATUS,
                    json!({}),
                );
            }
            "settings.daemon.info" => {
                // Naming neither a version/host nor a
                // feature list is not a daemon with none:
                // replacing the cache blanked About and
                // unhid ACP (no feature list reads as
                // supported). Keep the cache, show why.
                if json_str(result, "version").trim().is_empty()
                    && json_str(result, "hostname").trim().is_empty()
                    && result.get("features").and_then(Json::as_array).is_none()
                {
                    self.settings_page.daemon_info_problem = UNREADABLE_ANSWER.to_string();
                    self.announce();
                    return;
                }
                // Feature words gate sections verbatim (a
                // padded `acp.agents.v1` hid ACP); the
                // about rows render the rest as-is.
                let mut info = result.clone();
                crate::canonical_json_words(&mut info, "features");
                for field in ["version", "hostname", "os", "arch", "data_dir"] {
                    crate::trim_json_field(&mut info, field);
                }
                self.settings_page.daemon_info = Some(info);
                self.settings_page.daemon_info_problem.clear();
            }
            "settings.activity" => {
                // Naming no counter is not an idle daemon:
                // replacing the cache zeroed every counter
                // ("Agents running 0") over live work.
                // Keep the cache, show why.
                let keys = [
                    "agents_running",
                    "idle_kept_warm",
                    "shells_open",
                    "clients_connected",
                ];
                if keys
                    .iter()
                    .any(|key| result.get(key).and_then(Json::as_u64).is_some())
                {
                    // A partial answer settles only the
                    // counters it names; the rest keep the
                    // reading already shown.
                    let mut activity = self
                        .settings_page
                        .activity
                        .take()
                        .filter(Json::is_object)
                        .unwrap_or_else(|| json!({}));
                    for key in keys {
                        if let Some(count) = result.get(key).and_then(Json::as_u64) {
                            activity[key] = json!(count);
                        }
                    }
                    self.settings_page.activity = Some(activity);
                    self.settings_page.activity_problem.clear();
                } else {
                    self.settings_page.activity_problem = UNREADABLE_ANSWER.to_string();
                }
            }
            "settings.network.status" | "settings.network.changed" | "settings.network.join" => {
                // Only the join answer settles its guard
                // (even an unreadable one, below); a
                // status/mutation answer must not
                // re-enable Add mid-join.
                if base == "settings.network.join" {
                    self.settings_page.machine_join_busy = false;
                }
                // An answer naming no member list is not
                // an empty network: keep the cache (and
                // any machine code) under the problem.
                if result.get("members").and_then(Json::as_array).is_none() {
                    self.settings_page.machines_problem = UNREADABLE_ANSWER.to_string();
                    self.announce();
                    return;
                }
                // Member/found/outbox ids fire rename,
                // pause, remove, merge, and retry verbatim:
                // padded twins match no action arg check, a
                // blank id names no machine or entry.
                let mut status = result.clone();
                crate::canonical_json_list(&mut status, "members", "machine_id");
                crate::canonical_json_list(&mut status, "found", "found_id");
                crate::canonical_json_list(&mut status, "outbox", "id");
                self.settings_page.network_status = Some(status);
                self.settings_page.machines_problem.clear();
                self.settings_page.machine_code.clear();
            }
            "settings.network.code" => {
                // A blank code names no invitation: it
                // must not wipe the code already shown.
                let code = json_str(result, "code").trim().to_string();
                if code.is_empty() {
                    self.settings_page.machine_code_problem = UNREADABLE_ANSWER.to_string();
                } else {
                    self.settings_page.machine_code_problem.clear();
                    self.settings_page.machine_code = code;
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
            }
            "settings.network.doctor" => {
                self.settings_page.doctor_busy = false;
                // No check list is not a clean bill of
                // health: keep the last results, say why.
                match result.get("checks").and_then(Json::as_array) {
                    Some(checks) => {
                        self.settings_page.doctor_results =
                            crate::canonical_json_rows(checks.clone(), "id");
                        self.settings_page.doctor_problem.clear();
                    }
                    None => {
                        self.settings_page.doctor_problem = UNREADABLE_ANSWER.to_string();
                    }
                }
            }
            "settings.integrations" => {
                // Row ids fire the change action and key
                // the busy state verbatim.
                match result.get("integrations").and_then(Json::as_array) {
                    Some(rows) => {
                        self.settings_page.integrations =
                            crate::canonical_json_rows(rows.clone(), "id");
                        self.settings_page.integrations_problem.clear();
                    }
                    None => {
                        self.settings_page.integrations_problem = UNREADABLE_ANSWER.to_string();
                    }
                }
                self.settings_page.integrations_loaded = true;
            }
            "settings.integrations.changed" => {
                self.settings_page.integrations_busy.clear();
                self.settings_fetch_tab(store);
            }
            "settings.integrations.login" => {
                // Settles only the asked row's login
                // guard, never a change still in flight
                // or another row's login.
                if let Some(id) = &integrations_login_id {
                    self.settings_page
                        .integrations_login_busy
                        .retain(|busy| busy.trim() != id);
                }
                self.settings_fetch_tab(store);
            }
            "settings.skills" if result.get("skills").and_then(Json::as_array).is_none() => {
                self.settings_page.skills_problem = UNREADABLE_ANSWER.to_string();
            }
            "settings.skills" => {
                // Machine ids fire copy-missing, skill
                // names fire copy, folder homes key rows:
                // all verbatim, so padded twins and blank
                // names must fold or drop here.
                let mut skills = result.clone();
                crate::canonical_json_list(&mut skills, "machines", "id");
                crate::canonical_json_list(&mut skills, "skills", "name");
                crate::canonical_json_list(&mut skills, "folders", "home");
                self.settings_page.skills = Some(skills);
                self.settings_page.skills_problem.clear();
            }
            "settings.plugins" if result.get("plugins").and_then(Json::as_array).is_none() => {
                self.settings_page.plugins_problem = UNREADABLE_ANSWER.to_string();
            }
            "settings.plugins" => {
                // Plugin keys fire copy verbatim; machine
                // ids key their rows.
                let mut plugins = result.clone();
                crate::canonical_json_list(&mut plugins, "machines", "id");
                crate::canonical_json_list(&mut plugins, "plugins", "key");
                self.settings_page.plugins = Some(plugins);
                self.settings_page.plugins_problem.clear();
            }
            "settings.worktrees" => {
                // Paths fire clean and key the usage/clean
                // lines (already canonical) verbatim.
                match result.get("worktrees").and_then(Json::as_array) {
                    Some(rows) => {
                        self.settings_page.worktrees =
                            crate::canonical_json_rows(rows.clone(), "path");
                        self.settings_page.worktrees_problem.clear();
                    }
                    None => {
                        self.settings_page.worktrees_problem = UNREADABLE_ANSWER.to_string();
                    }
                }
                self.settings_page.worktrees_loaded = true;
            }
            "settings.worktree.usage" => {
                // Keyed by worktree path: a padded spelling
                // matches no row's lookup. The tag names
                // the path asked: an answer naming another
                // must not paint its size under that row,
                // and one naming none settles the asked
                // row's line instead of vanishing.
                if let Some(folder) =
                    worktree_slot(worktree_usage_path.as_deref(), &json_str(result, "path"))
                {
                    let line = worktree_usage_line(result);
                    self.settings_page.worktree_usage.insert(folder, line);
                }
            }
            "settings.worktree.clean" => {
                if let Some(folder) =
                    worktree_slot(worktree_clean_path.as_deref(), &json_str(result, "path"))
                {
                    // Naming neither a freed count nor a
                    // removal is not "Nothing to remove":
                    // that line claimed the clean ran and
                    // found nothing. Say it was unreadable.
                    let line = if result.get("freed_bytes").and_then(Json::as_u64).is_some()
                        || result.get("removed").and_then(Json::as_bool).is_some()
                    {
                        worktree_clean_line(result)
                    } else {
                        UNREADABLE_ANSWER.to_string()
                    };
                    self.settings_page.worktree_clean.insert(folder, line);
                }
                self.settings_fetch_tab(store);
            }
            "settings.computer"
                if result.get("supported").and_then(Json::as_bool).is_none()
                    && json_str(result, "driver").trim().is_empty() =>
            {
                // Naming neither support nor a driver is
                // not "unsupported here": keep the cache,
                // show the problem.
                self.settings_page.computer_problem = UNREADABLE_ANSWER.to_string();
            }
            "settings.computer" => {
                // Driver/OS words compare verbatim (cursor
                // switch, permission rows); driver options
                // render and persist as chosen.
                let mut computer = result.clone();
                for field in ["driver", "os", "permission_holder", "display_session"] {
                    crate::trim_json_field(&mut computer, field);
                }
                crate::canonical_json_words(&mut computer, "drivers");
                self.settings_page.computer = Some(computer);
                self.settings_page.computer_problem.clear();
            }
            "settings.computer.notes" => {
                // Note ids fire edit/save/delete and key
                // the editor; the app rides save/delete.
                // No note list keeps the cached notes.
                match result.get("notes").and_then(Json::as_array) {
                    Some(rows) => {
                        self.settings_page.computer_notes =
                            crate::canonical_json_rows(rows.clone(), "id")
                                .into_iter()
                                .map(|mut note| {
                                    crate::trim_json_field(&mut note, "app");
                                    note
                                })
                                .collect();
                        self.settings_page.computer_notes_problem.clear();
                    }
                    None => {
                        self.settings_page.computer_notes_problem = UNREADABLE_ANSWER.to_string();
                    }
                }
            }
            "settings.computer.changed" => {
                self.surface_call_tagged(store, "settings.computer", "computer.status", json!({}));
                self.surface_call_tagged(
                    store,
                    "settings.computer.notes",
                    "computer.notes.list",
                    json!({}),
                );
            }
            _ => {}
        }
        self.announce();
    }

    /// Folds a surface-call failure for settings tags.
    pub fn settings_surface_failed(&mut self, store: &mut Store, tag: &str, message: &str) {
        // As the success fold, a share failure settles
        // only its own call: superseded by a neighbour's
        // share it used to drop silently, and landing
        // last it cleared every field's line and the
        // newer write's share base with its own.
        if tag == "settings.share" || tag.starts_with("settings.share#") {
            if let Some(settled) = self.settle_settings_share(tag) {
                if settled.is_none() {
                    // Untagged legacy fold only: a recorded
                    // call's base was already taken by its
                    // fan-out, so a base present now belongs
                    // to a newer write still to share.
                    self.settings_page.share_base = None;
                }
                self.settings_page.toast(
                    "settings-share",
                    "Couldn\u{2019}t share with your other machines.",
                    message,
                );
            }
            self.announce();
            return;
        }
        // As the success fold: a superseded ask's failure
        // neither paints its problem over the current slot
        // nor settles the newer ask's busy/loading state.
        let Some(base) = self.surface_tag_current(tag) else {
            return;
        };
        // A harness run tags its kind; its failure settles
        // only that agent's busy row, never every run's.
        let harness_kind = base
            .strip_prefix("settings.harness_run:")
            .map(str::to_string);
        // Account usage tags its account; the failure
        // settles only that account's usage line.
        let account_usage_id = base
            .strip_prefix("settings.account.usage:")
            .map(str::to_string);
        // Worktree usage/clean tag their path; the failure
        // settles that row's line (usage otherwise reads
        // "Measuring…" for the session, a refused clean
        // looked ignored).
        let worktree_usage_path = base
            .strip_prefix("settings.worktree.usage:")
            .map(str::to_string);
        let worktree_clean_path = base
            .strip_prefix("settings.worktree.clean:")
            .map(str::to_string);
        let integrations_login_id = base
            .strip_prefix("settings.integrations.login:")
            .map(str::to_string);
        let tag = if harness_kind.is_some() {
            "settings.harness_run"
        } else if account_usage_id.is_some() {
            "settings.account.usage"
        } else if worktree_usage_path.is_some() {
            "settings.worktree.usage"
        } else if worktree_clean_path.is_some() {
            "settings.worktree.clean"
        } else if integrations_login_id.is_some() {
            "settings.integrations.login"
        } else {
            base.as_str()
        };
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
            // A failed first load settles `loaded` like the
            // worktrees arm below: the sections check
            // `!loaded` before the problem line, so problem
            // alone left "Loading…" up for the session and
            // the error unreachable. A refresh failure over
            // loaded rows keeps the rows and shows the error.
            "settings.accounts" | "settings.accounts.changed" => {
                self.settings_page.accounts_loaded = true;
                self.settings_page.accounts_problem = message.to_string();
            }
            "settings.providers" => {
                self.settings_page.providers_loaded = true;
                self.settings_page.providers_problem = message.to_string();
            }
            "settings.acp.agents" => {
                self.settings_page.acp_loaded = true;
                self.settings_page.acp_problem = message.to_string();
            }
            "settings.acp.registry" => {
                self.settings_page.acp_registry_loaded = true;
                self.settings_page.acp_registry_problem = message.to_string();
            }
            "settings.acp.changed" => {
                self.settings_page.acp_problem = message.to_string();
            }
            "settings.tokens" | "settings.tokens.changed" | "settings.tokens.revoke_all" => {
                if base == "settings.tokens.revoke_all" {
                    self.settings_page.tokens_revoke_all_busy = false;
                }
                self.settings_page.tokens_loaded = true;
                self.settings_page.tokens_problem = message.to_string();
            }
            "settings.network.code" => {
                self.settings_page.machine_code_problem = message.to_string();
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
                self.settings_page.daemon_update_running = false;
                self.settings_page.daemon_update_problem = message.to_string();
            }
            "settings.network.status" | "settings.network.changed" | "settings.network.join" => {
                // A status/mutation refusal must not settle
                // the doctor's busy flag: its check is a
                // separate ask still in flight. Only the
                // join refusal settles the join guard.
                if base == "settings.network.join" {
                    self.settings_page.machine_join_busy = false;
                }
                self.settings_page.machines_problem = message.to_string();
            }
            "settings.network.doctor" => {
                self.settings_page.doctor_busy = false;
                self.settings_page.doctor_problem = message.to_string();
            }
            "settings.integrations" | "settings.integrations.changed" => {
                self.settings_page.integrations_busy.clear();
                self.settings_page.integrations_loaded = true;
                self.settings_page.integrations_problem = message.to_string();
            }
            "settings.integrations.login" => {
                // Settles only the asked row's login
                // guard, never a change still in flight.
                if let Some(id) = &integrations_login_id {
                    self.settings_page
                        .integrations_login_busy
                        .retain(|busy| busy.trim() != id);
                }
                self.settings_page.integrations_loaded = true;
                self.settings_page.integrations_problem = message.to_string();
            }
            "settings.skills" => self.settings_page.skills_problem = message.to_string(),
            "settings.plugins" => self.settings_page.plugins_problem = message.to_string(),
            "settings.worktrees" => {
                self.settings_page.worktrees_loaded = true;
                self.settings_page.worktrees_problem =
                    "Koko couldn\u{2019}t list this project\u{2019}s worktrees".to_string();
            }
            "settings.computer.notes" => {
                self.settings_page.computer_notes_problem = message.to_string();
            }
            "settings.computer" | "settings.computer.changed" => {
                self.settings_page.computer_problem = message.to_string();
            }
            "settings.login" => {
                self.settings_page.add_account.problem = message.to_string();
                self.settings_page.add_account.phase = "failed".to_string();
            }
            "settings.harness_run" | "settings.harness_run_all" => {
                if base == "settings.harness_run_all" {
                    self.settings_page.harness_update_all_busy = false;
                }
                if let Some(kind) = &harness_kind {
                    self.settings_page
                        .harness_busy
                        .retain(|busy| busy.trim() != kind);
                }
                self.settings_page.toast(
                    "harness-update",
                    "Couldn\u{2019}t update the agent.",
                    message,
                );
            }
            // A refused update check folded nowhere: the
            // cached rows read current and the press
            // looked ignored.
            "settings.harness_updates" => {
                self.settings_page.toast(
                    "harness-updates",
                    "Couldn\u{2019}t check for agent updates.",
                    message,
                );
            }
            "settings.network_view" => {
                self.settings_page.network_view_problem = message.to_string();
            }
            // No failure arm left the cached counters /
            // daemon info reading current with no word.
            "settings.activity" => {
                self.settings_page.activity_problem = message.to_string();
            }
            "settings.daemon.info" => {
                self.settings_page.daemon_info_problem = message.to_string();
            }
            // A refused usage read folded nowhere: the
            // cached percent read current and the press
            // looked ignored. Keep the percent, show the
            // problem under the asked account.
            "settings.account.usage" => {
                let slot = account_usage_id.as_deref().and_then(|asked| {
                    let (kind, instance) = asked.split_once(':')?;
                    Some(format!(
                        "{}:{}",
                        crate::canonical_id(kind)?,
                        crate::canonical_id(instance)?
                    ))
                });
                match slot {
                    Some(slot) => {
                        self.settings_page
                            .account_usage_problem
                            .insert(slot, message.to_string());
                    }
                    None => {
                        self.settings_page.accounts_problem = message.to_string();
                    }
                }
            }
            "settings.worktree.usage" => {
                if let Some(folder) = worktree_usage_path.as_deref().and_then(crate::canonical_id) {
                    self.settings_page
                        .worktree_usage
                        .insert(folder, "Size unknown".to_string());
                }
            }
            "settings.worktree.clean" => {
                if let Some(folder) = worktree_clean_path.as_deref().and_then(crate::canonical_id) {
                    self.settings_page
                        .worktree_clean
                        .insert(folder, format!("Couldn\u{2019}t clean: {message}"));
                }
            }
            _ => {}
        }
        self.announce();
    }

    /// Applies a `settings.network_view` result.
    pub(super) fn settings_apply_network_view(&mut self, result: &Json) {
        // An answer naming no machine or field list is
        // not an empty network: wiping both hid every
        // shared field (and claimed the view loaded)
        // until the next fetch. Keep the cache under
        // the problem, as a refused view now does.
        if result.get("machines").and_then(Json::as_array).is_none()
            || result.get("fields").and_then(Json::as_array).is_none()
        {
            self.settings_page.network_view_problem = UNREADABLE_ANSWER.to_string();
            return;
        }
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
        self.settings_page.network_view_problem.clear();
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
        let phase = json_str(result, "phase").trim().to_string();
        if phase.is_empty() {
            // No phase named is no progress word: folding
            // it wiped the phase, sign-in url, and code
            // already shown and read as idle over a live
            // (or orphaned) session. With a live id the
            // shown state stands; with none anywhere,
            // settle like the failure fold.
            if add.login_id.is_empty() {
                add.phase = "failed".to_string();
                add.problem = UNREADABLE_ANSWER.to_string();
            }
            return;
        }
        add.phase = phase;
        // A later phase naming no url/code/port keeps
        // the ones already shown instead of blanking
        // the sign-in the person is mid-way through.
        let url = json_str(result, "url").trim().to_string();
        if !url.is_empty() {
            add.url = url;
        }
        if let Some(port) = result
            .get("handoff")
            .and_then(|handoff| handoff.get("port"))
            .and_then(Json::as_u64)
            .filter(|port| *port > 0)
        {
            add.handoff_port = port;
        }
        let user_code = json_str(result, "user_code").trim().to_string();
        if !user_code.is_empty() {
            add.user_code = user_code;
        }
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
            self.surface_call_tagged(
                store,
                "settings.accounts",
                methods::providers::ACCOUNTS_LIST,
                json!({ "refresh": true }),
            );
        }
    }
}
