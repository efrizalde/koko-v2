//! Optimistic settings-document writes, tab fetches, and open/changed folding.
//! Split from `settings_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{
    BackgroundField, COMPACTION_THRESHOLD_ERROR, Json, Koko, Settings, SettingsStore, SettingsTab,
    SettingsUpdateParams, StoragePhase, Store, json, methods, settings_value_at,
    validate_ask_deadline_max, validate_background_value, validate_compaction_threshold,
    validate_delegation_depth, validate_max_children, validate_rotation_budget,
};

use serde::Deserialize;

impl Koko {
    /// Sends one generic surface call and forwards its frames.
    pub fn surface_call(&mut self, store: &mut Store, tag: &str, method: &str, params: Json) {
        if self.link.is_live() {
            let out = self.link.surface_call(tag, method, params);
            self.send_frames(store, &out.send);
        }
    }

    /// Sends one surface call whose answer folds into a
    /// single slot a newer ask can supersede (a switched
    /// project/agent/folder, a re-asked code, a newer
    /// storage or daemon-update call): the tag carries a
    /// generation and a superseded answer drops in the
    /// fold instead of painting over the current slot.
    pub fn surface_call_tagged(
        &mut self,
        store: &mut Store,
        base: &str,
        method: &str,
        params: Json,
    ) {
        let tag = self.tagged_surface(base);
        self.surface_call(store, &tag, method, params);
    }

    /// Sends one `settings.share` call, recording the
    /// fields it carries under its tag generation. A
    /// share is a mutation, not a slot read: a second
    /// field's share must not supersede the first (its
    /// failure would drop silently and the winner's
    /// settle cleared every waiting line wholesale), so
    /// the fold settles each call by its own record.
    pub(super) fn settings_share_call(
        &mut self,
        store: &mut Store,
        fields: Vec<String>,
        params: Json,
    ) {
        if !self.link.is_live() {
            return;
        }
        let generation = self.next_surface_generation("settings.share");
        self.settings_page
            .share_in_flight
            .push((generation, fields));
        self.surface_call(
            store,
            &format!("settings.share#{generation}"),
            "settings.share",
            params,
        );
    }

    /// Queues a settings write the store produced.
    pub fn queue_settings_write(
        &mut self,
        store: &mut Store,
        params: Option<SettingsUpdateParams>,
    ) {
        let Some(params) = params else {
            return;
        };
        if self.settings_page.share_base.is_none() {
            self.settings_page.share_base = self
                .settings_page
                .store
                .as_ref()
                .map(|store| store.confirmed().clone());
        }
        let body = serde_json::to_value(&params).unwrap_or_else(|_| json!({}));
        // Tagged: the store serializes writes, but a
        // flight rolled back by the disconnect unwedge
        // frees the slot for a newer edit; the dead
        // flight's late answer must not consume the new
        // flight (adopting its older document as
        // current) or roll the new edit back.
        self.surface_call_tagged(store, "settings.update", methods::settings::UPDATE, body);
    }

    /// Applies one settings edit by JSON path, with validation.
    pub fn settings_edit(&mut self, store: &mut Store, path: &str, value: Json) {
        // A padded/blank segment names no setting: it skips
        // every validator and lands in the preserved extras.
        if !crate::is_canonical_settings_path(path) {
            return;
        }
        if let Some(problem) = self.validate_settings_edit(path, &value) {
            self.settings_page
                .row_status
                .insert(path.to_string(), problem.to_string());
            self.announce();
            return;
        }
        self.settings_page.row_status.remove(path);
        let Some(settings_store) = self.settings_page.store.as_mut() else {
            return;
        };
        match settings_store.apply_patch(path, value) {
            Ok(params) => self.queue_settings_write(store, params),
            Err(problem) => {
                self.settings_page
                    .row_status
                    .insert(path.to_string(), problem);
            }
        }
        self.announce();
    }

    /// Validates an edit against the core validators.
    pub(super) fn validate_settings_edit(&self, path: &str, value: &Json) -> Option<&'static str> {
        match path {
            "ask_deadlines.max_seconds" => value
                .as_u64()
                .is_some_and(validate_ask_deadline_max)
                .then_some(())
                .map_or(Some("Pick a wait between 1 minute and 4 hours."), |()| None),
            "orchestration.max_active_children" | "orchestration.lead_max_children" => value
                .as_u64()
                .is_some_and(|count| u32::try_from(count).is_ok_and(validate_max_children))
                .then_some(())
                .map_or(Some("Use a number from 1 to 16."), |()| None),
            "orchestration.max_depth" => value
                .as_u64()
                .is_some_and(|depth| u32::try_from(depth).is_ok_and(validate_delegation_depth))
                .then_some(())
                .map_or(Some("Use a number from 1 to 4."), |()| None),
            "orchestration.rotation_budget_tokens" => value
                .as_u64()
                .is_some_and(validate_rotation_budget)
                .then_some(())
                .map_or(Some("Use 0 (off) or at least 50 000 tokens."), |()| None),
            _ if path.starts_with("compaction.auto_compact_tokens.") => {
                // Null is Default; a non-number is not silently
                // Default too.
                if value.is_null() {
                    None
                } else if let Some(tokens) = value.as_u64() {
                    validate_compaction_threshold(Some(tokens)).err()
                } else {
                    Some(COMPACTION_THRESHOLD_ERROR)
                }
            }
            _ if path.starts_with("background.") => {
                let field = match path {
                    "background.session_idle_minutes" => BackgroundField::SessionIdle,
                    "background.max_idle_sessions" => BackgroundField::MaxIdleSessions,
                    "background.terminal_idle_minutes" => BackgroundField::TerminalIdle,
                    "background.daemon_idle_exit_minutes" => BackgroundField::DaemonIdleExit,
                    _ => return None,
                };
                value
                    .as_u64()
                    .is_some_and(|count| {
                        u32::try_from(count)
                            .is_ok_and(|count| validate_background_value(field, count))
                    })
                    .then_some(())
                    .map_or(Some("That number is too large."), |()| None)
            }
            _ => None,
        }
    }

    /// Fans changed shared fields out after a landed write.
    /// The base is consumed only once the fan-out is
    /// decided: an offline fold, a network view that has
    /// not landed yet (the machine list is still unknown,
    /// not single), or a newer write still in flight (its
    /// fields are not in the confirmed document yet, and
    /// consuming the base here would strand them) all
    /// keep it, and the reconnect / network-view folds
    /// retry. Only a loaded single-machine view, an
    /// empty diff, or a sent share settles it.
    pub(crate) fn share_changed_fields(&mut self, store: &mut Store) {
        if self.settings_page.share_base.is_none() || !self.link.is_live() {
            return;
        }
        if !self.settings_page.network_loaded {
            return;
        }
        if self
            .settings_page
            .store
            .as_ref()
            .is_some_and(|settings| settings.write_in_flight())
        {
            return;
        }
        if self.settings_page.network_machines.len() <= 1 {
            self.settings_page.share_base = None;
            return;
        }
        let Some(base) = self.settings_page.share_base.take() else {
            return;
        };
        // Borrow the confirmed settings while diffing; only the
        // changed-fields map outlives the borrow, so no whole-Settings
        // clone is needed before mutating `self` below.
        let fields = {
            let Some(current) = self.settings_page.store.as_ref().map(|s| s.confirmed()) else {
                // No confirmed document to diff yet: keep
                // the base for the retry that has one.
                self.settings_page.share_base = Some(base);
                return;
            };
            let mut fields = serde_json::Map::new();
            for path in koko_core::settings_model::SHARED_FIELDS {
                let before = settings_value_at(&base, path);
                let after = settings_value_at(current, path);
                if before != after {
                    fields.insert(path.to_string(), after.unwrap_or(Json::Null));
                }
            }
            for (kind, provider) in &current.providers {
                let path = format!("providers.{kind}.model");
                let before = settings_value_at(&base, &path);
                let after = provider.model.as_deref();
                let changed = match (&before, after) {
                    (Some(Json::String(previous)), Some(model)) => previous != model,
                    (None, None) => false,
                    _ => true,
                };
                if changed {
                    fields.insert(
                        path,
                        after.map_or(Json::Null, |model| Json::String(model.to_string())),
                    );
                }
            }
            fields
        };
        if fields.is_empty() {
            return;
        }
        for path in fields.keys() {
            self.settings_page
                .share_waiting
                .insert(path.clone(), "Waiting for your other machines".to_string());
        }
        let carried: Vec<String> = fields.keys().cloned().collect();
        self.settings_share_call(store, carried, json!({ "fields": fields }));
    }

    /// Fetches everything the open tab needs.
    pub fn settings_fetch_tab(&mut self, store: &mut Store) {
        // An offline open sets no loading flag over the
        // dropped fetch: left set, it blocked the doc
        // fetch on every later open, even after
        // reconnect, and the page read "Reading…" for
        // the session.
        if self.settings_page.store.is_none() && !self.settings_page.loading && self.link.is_live()
        {
            self.settings_page.loading = true;
            self.surface_call_tagged(store, "settings.get", methods::settings::GET, json!({}));
        }
        self.surface_call_tagged(
            store,
            "settings.network_view",
            "settings.network_view",
            json!({}),
        );
        match self.settings_page.tab {
            SettingsTab::General | SettingsTab::Agents | SettingsTab::Accounts => {
                self.surface_call_tagged(
                    store,
                    "settings.providers",
                    methods::providers::LIST,
                    json!({}),
                );
                self.surface_call_tagged(
                    store,
                    "settings.accounts",
                    methods::providers::ACCOUNTS_LIST,
                    json!({ "refresh": false }),
                );
                self.surface_call_tagged(
                    store,
                    "settings.harness_updates",
                    "harness_updates.list",
                    json!({}),
                );
                self.surface_call_tagged(
                    store,
                    "settings.acp.agents",
                    methods::acp::AGENTS_LIST,
                    json!({ "probe": true }),
                );
                self.surface_call_tagged(
                    store,
                    "settings.acp.registry",
                    methods::acp::REGISTRY_LIST,
                    json!({ "force_refresh": false }),
                );
                // No `accounts.offers` ask: nothing renders
                // its answer (no offer rows, no protocol
                // result type); the raw payload used to be
                // stuffed into a row_status slot no row
                // path ever matched.
                // A status ask while a check/run is in
                // flight would supersede its answer and
                // clear the busy slot under it,
                // re-enabling the row mid-update.
                if !self.settings_page.daemon_update_busy {
                    self.surface_call_tagged(
                        store,
                        "settings.daemon_update.status",
                        methods::daemon_update::STATUS,
                        json!({}),
                    );
                }
            }
            SettingsTab::Integrations => {
                let project = self.settings_integrations_project();
                if !project.is_empty() {
                    self.surface_call_tagged(
                        store,
                        "settings.integrations",
                        "integrations.list",
                        json!({ "project_id": project, "provider": self.settings_page.integrations_agent }),
                    );
                }
            }
            SettingsTab::Skills => {
                self.surface_call_tagged(store, "settings.skills", "skills.inventory", json!({}));
            }
            SettingsTab::Plugins => {
                self.surface_call_tagged(store, "settings.plugins", "plugins.inventory", json!({}));
            }
            SettingsTab::Projects => {
                let project = self.settings_projects_selected();
                if !project.is_empty() {
                    self.surface_call_tagged(
                        store,
                        "settings.worktrees",
                        "cleanup.worktrees",
                        json!({ "project_id": project }),
                    );
                }
            }
            SettingsTab::Computer => {
                self.surface_call_tagged(store, "settings.computer", "computer.status", json!({}));
                self.surface_call_tagged(
                    store,
                    "settings.computer.notes",
                    "computer.notes.list",
                    json!({}),
                );
            }
            SettingsTab::Machines => {
                // No `machines.info` ask: nothing folds its
                // answer (no state field, no protocol result
                // type) and the tab renders entirely from
                // `network.status` plus the settings doc, so
                // the call was dead traffic whose failure
                // also settled nothing.
                self.surface_call_tagged(
                    store,
                    "settings.network.status",
                    methods::network::STATUS,
                    json!({}),
                );
            }
            SettingsTab::Devices => {
                self.surface_call_tagged(
                    store,
                    "settings.tokens",
                    methods::access::TOKENS_LIST,
                    json!({}),
                );
                self.surface_call_tagged(
                    store,
                    "settings.exposure",
                    "access.exposure.get",
                    json!({}),
                );
            }
            SettingsTab::Background => {
                self.surface_call_tagged(store, "settings.activity", "daemon.activity", json!({}));
            }
            SettingsTab::Storage => {
                // Reopening the tab while a reclaim runs
                // must not repaint the phase Loading or
                // supersede the reclaim's answer: the
                // stats answer would settle Ready
                // mid-compaction and re-enable the
                // reclaim row. The reclaim's own answer
                // re-asks the sizes.
                if self.settings_page.storage_phase != StoragePhase::Reclaiming {
                    self.settings_page.storage_phase = StoragePhase::Loading;
                    self.surface_call_tagged(
                        store,
                        "settings.storage.stats",
                        methods::storage::STATS,
                        json!({}),
                    );
                }
            }
            SettingsTab::About => {
                self.surface_call_tagged(
                    store,
                    "settings.daemon.info",
                    methods::daemon::INFO,
                    json!({}),
                );
                // A status ask while a check/run is in
                // flight would supersede its answer and
                // clear the busy slot under it,
                // re-enabling the row mid-update.
                if !self.settings_page.daemon_update_busy {
                    self.surface_call_tagged(
                        store,
                        "settings.daemon_update.status",
                        methods::daemon_update::STATUS,
                        json!({}),
                    );
                }
            }
            SettingsTab::Appearance | SettingsTab::Notifications => {}
        }
    }

    /// The integrations project pick (first project by default).
    pub(super) fn settings_integrations_project(&mut self) -> String {
        if self.settings_page.integrations_project.is_empty()
            && let Some(project) = self.projects.first()
        {
            self.settings_page.integrations_project = project.id.clone();
        }
        self.settings_page.integrations_project.clone()
    }

    /// The projects-tab project pick (first project by default).
    pub(super) fn settings_projects_selected(&mut self) -> String {
        if self.settings_page.projects_selected.is_empty()
            && let Some(project) = self.projects.first()
        {
            self.settings_page.projects_selected = project.id.clone();
        }
        self.settings_page.projects_selected.clone()
    }

    /// Opens the settings page (deep link: tab + section anchor).
    pub fn settings_open(&mut self, store: &mut Store, tab_id: &str, section: &str) {
        self.settings_page.open = true;
        if let Some(tab) = SettingsTab::from_id(tab_id) {
            self.settings_page.tab = tab;
        }
        self.settings_page.anchor = section.to_string();
        self.settings_fetch_tab(store);
        self.announce();
    }

    /// Folds a `settings.changed` notification.
    pub fn settings_changed_event(&mut self, settings: &Json) {
        if let Ok(document) = Settings::deserialize(settings) {
            match self.settings_page.store.as_mut() {
                Some(store) => store.settings_changed(document),
                None => self.settings_page.store = Some(SettingsStore::new(document)),
            }
            self.settings_page.loading = false;
            self.settings_page.read_problem.clear();
            self.announce();
        }
    }
}
