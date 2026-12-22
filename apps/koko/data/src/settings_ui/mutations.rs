//! Settings answer router and local/document mutation entry points.
//! Split from `settings_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{
    Answer, ContractValue, DataError, Json, Koko, MaterialKind, MaterialPlatform, MaterialVariant,
    McpAccess, ProviderAccess, SettingsCtx, SettingsSection, SettingsTab, SettingsTabRow,
    SettingsToast, Store, SwitchState, ThemePreference, TranslucencyScope, Value, VariantMaterial,
    ZOOM_STEPS, arg_bool_opt, arg_index, arg_str, arg_str_opt, density_from_wire, json, methods,
    mixed_use_items, nearest_zoom_index, notes_home_from_wire, parse_edit_value, preview_folders,
    search_enter_pick, shapes, theme_from_wire, window_from_wire,
};

impl Koko {
    /// Settings resource/mutation router (parent calls from `answer`).
    pub fn settings_answer(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        match source {
            "settingsState" => {
                if !self.settings_page.prefs_loaded {
                    return Ok(Answer::Later(self.settings_prefs_request()));
                }
                let ctx = self.settings_ctx();
                Ok(Answer::Now(self.settings_page.state_view(&ctx).to_value()))
            }
            "settingsTabs" => {
                if !self.settings_page.prefs_loaded {
                    return Ok(Answer::Later(self.settings_prefs_request()));
                }
                Ok(Answer::Now(Value::list(
                    self.settings_page
                        .tabs()
                        .iter()
                        .map(SettingsTabRow::to_value)
                        .collect(),
                )))
            }
            "settingsSections" => {
                if !self.settings_page.prefs_loaded {
                    return Ok(Answer::Later(self.settings_prefs_request()));
                }
                let ctx = self.settings_ctx();
                Ok(Answer::Now(Value::list(
                    self.settings_page
                        .sections(&ctx)
                        .iter()
                        .map(SettingsSection::to_value)
                        .collect(),
                )))
            }
            "settingsToasts" => Ok(Answer::Now(Value::list(
                self.settings_page
                    .toasts
                    .iter()
                    .map(SettingsToast::to_value)
                    .collect(),
            ))),
            _ => self.settings_mutation(store, source, args),
        }
    }

    /// The builder context from shell state.
    pub fn settings_ctx(&self) -> SettingsCtx {
        SettingsCtx {
            providers: if self.settings_page.providers.is_empty() {
                self.composer.providers.clone()
            } else {
                self.settings_page.providers.clone()
            },
            projects: self
                .projects
                .iter()
                .map(|project| {
                    (
                        project.id.clone(),
                        project.name.clone(),
                        project.path.clone(),
                    )
                })
                .collect(),
            machine_name: self.machine_name.clone(),
            local_daemon: !self.daemon_remote,
            accounts_login_handoff: self.accounts_login_handoff_feature,
            editors: Vec::new(),
            connected: self.link.is_live(),
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            daemon_version: self.daemon_version.clone(),
            privacy: self.settings_panel.privacy,
        }
    }

    pub(super) fn settings_mutation(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        match source {
            "settingsOpen" => {
                // A missing/non-string tab or section is not
                // the explicit "","" deep link: reading it
                // as "" would open settings and wipe the
                // anchor nobody chose to clear.
                if let (Some(tab), Some(section)) = (arg_str_opt(args, 0), arg_str_opt(args, 1)) {
                    self.settings_open(store, &tab, &section);
                }
            }
            "settingsClose" => {
                self.settings_page.open = false;
                self.settings_page.anchor.clear();
                self.announce();
            }
            "settingsTab" => {
                if let Some(tab) = SettingsTab::from_id(&arg_str(args, 0)) {
                    self.settings_page.tab = tab;
                    self.settings_page.anchor.clear();
                    self.settings_fetch_tab(store);
                }
                self.announce();
            }
            "settingsSearch" => {
                // A missing/non-string query keeps the live
                // one; an explicit "" still clears it.
                if let Some(query) = arg_str_opt(args, 0) {
                    self.settings_page.search = query;
                }
                self.announce();
            }
            "settingsSearchEnter" => {
                if let Some(tab) = search_enter_pick(&self.settings_page.search) {
                    self.settings_page.tab = tab;
                    self.settings_fetch_tab(store);
                }
                self.announce();
            }
            "settingsClearSearch" => {
                self.settings_page.search.clear();
                self.announce();
            }
            "settingsRetry" => {
                // An offline retry cleared the problem
                // (and with it the retry row) and set
                // loading over the dropped fetch: the
                // page read "Reading…" with no way back,
                // and the flag blocked the doc fetch on
                // later opens. Keep the problem row.
                if self.link.is_live() {
                    self.settings_page.read_problem.clear();
                    self.settings_page.loading = true;
                    self.surface_call_tagged(
                        store,
                        "settings.get",
                        methods::settings::GET,
                        json!({}),
                    );
                }
                self.announce();
            }
            "settingsEdit" => {
                // A missing/non-string value names no edit:
                // reading it as "" would persist an empty
                // string over the setting. An explicit ""
                // still clears a text setting.
                let path = arg_str(args, 0);
                if let Some(text) = arg_str_opt(args, 1) {
                    let value = parse_edit_value(&text);
                    self.settings_edit_typed(store, &path, value);
                }
            }
            "settingsToggle" => {
                // A missing/non-bool switch arg persists
                // nothing; reading it as off would write
                // false over a real setting.
                let path = arg_str(args, 0);
                if !path.is_empty()
                    && let Some(on) = arg_bool_opt(args, 1)
                {
                    self.settings_edit_typed(store, &path, Json::Bool(on));
                }
            }
            "settingsNumber" => {
                // Number rows are u32 fields; a bogus number
                // cast to u64 persists 0 (negative/NaN) or
                // u64::MAX (infinity) instead of acting on
                // nothing.
                let path = arg_str(args, 0);
                // A missing/non-number arg is no reading:
                // reading it as 0, a real value here.
                let number = match args.get(1) {
                    Some(Value::Number(n)) => n.round(),
                    _ => f64::NAN,
                };
                if number.is_finite() && (0.0..=f64::from(u32::MAX)).contains(&number) {
                    self.settings_edit_typed(store, &path, json!(number as u64));
                }
            }
            "settingsLocal" => {
                let key = arg_str(args, 0);
                let text = arg_str(args, 1);
                // A missing/non-number arg is no reading:
                // reading it as 0, which the slider and
                // zoom arms would persist; NaN keeps the
                // chosen values through their finite guards.
                let number = match args.get(2) {
                    Some(Value::Number(n)) => *n,
                    _ => f64::NAN,
                };
                // A missing/non-bool switch arg carries no
                // reading; reading it as off would persist
                // false over a chosen switch/scope.
                // The file-editor row clears on an explicit
                // ""; a missing/non-string text arg names no
                // editor and must not clear the chosen one.
                if key == "fileEditor" && arg_str_opt(args, 1).is_none() {
                    self.announce();
                    return Ok(Answer::Now(shapes::Reply { ok: true }.to_value()));
                }
                let state = arg_bool_opt(args, 3).map(|on| {
                    if on {
                        SwitchState::On
                    } else {
                        SwitchState::Off
                    }
                });
                self.settings_local(&key, &text, number, state);
            }
            "settingsMixedUse" => {
                // A bogus index picks nothing; cast to usize
                // -1/NaN would apply the first mixed value.
                let path = arg_str(args, 0);
                if let Some(index) = arg_index(args, 1) {
                    self.settings_mixed_use(store, &path, index);
                }
            }
            "settingsPreviewRemove" => {
                // A bogus index removes nothing; cast to usize
                // -1/NaN would remove (and persist) folder zero.
                let mut folders = preview_folders(&self.settings_page.doc());
                if let Some(index) = arg_index(args, 0)
                    && index < folders.len()
                {
                    folders.remove(index);
                    self.settings_edit(store, "preview_allowed_folders", json!(folders));
                }
            }
            "settingsToastDismiss" => {
                let id = arg_str(args, 0);
                self.settings_page.toasts.retain(|toast| toast.id != id);
                self.announce();
            }
            "settingsSystemDark" => {
                if let Some(dark) = arg_bool_opt(args, 0) {
                    self.settings_page.system_dark = dark;
                }
                self.announce();
            }
            "settingsPlatform" => {
                // An unknown platform word keeps the reported
                // platform instead of resetting it to
                // LinuxSharp (which also swaps the backdrop
                // row for a blur slider).
                match arg_str(args, 0).as_str() {
                    "macos" => self.settings_page.platform = MaterialPlatform::MacOs,
                    "windows" => self.settings_page.platform = MaterialPlatform::Windows,
                    "linux-blur" => self.settings_page.platform = MaterialPlatform::LinuxBlur,
                    "linux-sharp" => self.settings_page.platform = MaterialPlatform::LinuxSharp,
                    "none" => self.settings_page.platform = MaterialPlatform::None,
                    _ => {}
                }
                self.announce();
            }
            "settingsNotificationStatus" => {
                // A missing/non-string status is no host
                // report: it must not wipe the shown status
                // or clear the busy flag mid-operation.
                if let Some(status) = arg_str_opt(args, 0) {
                    self.settings_page.notification_status = status;
                    self.settings_page.notification_busy = false;
                }
                self.announce();
            }
            "settingsAppUpdate" => {
                // A missing/non-string status is no host
                // report: it must not wipe the shown status
                // or clear the busy flag mid-operation.
                if let Some(status) = arg_str_opt(args, 0) {
                    self.settings_page.app_update_status = status;
                    self.settings_page.app_update_busy = false;
                }
                self.announce();
            }
            "settingsCli" => {
                // A missing/non-string status is no host
                // report: it must not wipe the shown status
                // or clear the busy flag mid-operation.
                if let Some(status) = arg_str_opt(args, 0) {
                    self.settings_page.cli_status = status;
                    self.settings_page.cli_busy = false;
                }
                self.announce();
            }
            // The host-reported rows disable while busy,
            // but the arms never checked the flag they
            // set: a second dispatch before the re-render
            // re-fired the host action (and re-toasted a
            // dismissed notification toast). The host
            // report, or a disconnect, settles the guard.
            "notificationAccess" => {
                if !self.settings_page.notification_busy {
                    self.settings_page.notification_busy = true;
                    self.settings_page.toast(
                        "notification-test",
                        "Notifications are ready. You\u{2019}ll hear when an agent needs you.",
                        "",
                    );
                }
                self.announce();
            }
            "appUpdateCheck" | "appUpdateRun" => {
                if !self.settings_page.app_update_busy {
                    self.settings_page.app_update_busy = true;
                }
                self.announce();
            }
            "cliInstall" | "cliUninstall" | "cliRemoveOther" => {
                if !self.settings_page.cli_busy {
                    self.settings_page.cli_busy = true;
                }
                self.announce();
            }
            _ => return self.settings_domain_mutation(store, source, args),
        }
        Ok(Answer::Now(shapes::Reply { ok: true }.to_value()))
    }

    /// Routes an edit, special-casing toggles that are not plain
    /// document paths (disabled providers, MCP allowlist, OMP).
    pub(super) fn settings_edit_typed(&mut self, store: &mut Store, path: &str, value: Json) {
        // An empty or padded-segment path names no setting;
        // applying it would persist a junk entry (or row
        // status) beside the real one.
        if !crate::is_canonical_settings_path(path) {
            return;
        }
        if let Some(kind) = path.strip_prefix("disabled_providers.") {
            // Only a bool reading enables/disables; a garbage
            // typed value used to read as enabled and
            // re-enable a provider the user turned off.
            let Some(enabled) = value.as_bool() else {
                return;
            };
            if kind.is_empty() {
                return;
            }
            let params = self.settings_page.store.as_mut().and_then(|s| {
                s.set_provider_disabled(
                    kind,
                    if enabled {
                        ProviderAccess::Enabled
                    } else {
                        ProviderAccess::Disabled
                    },
                )
            });
            self.queue_settings_write(store, params);
            self.announce();
            return;
        }
        if let Some(rest) = path.strip_prefix("coordinator_mcp_servers.")
            && let Some((kind, server)) = rest.split_once('.')
        {
            // Only a bool reading allows/denies; a garbage
            // typed value used to read as denied and drop
            // the server from the allowlist.
            let Some(on) = value.as_bool() else {
                return;
            };
            if kind.is_empty() || server.is_empty() {
                return;
            }
            let params = self.settings_page.store.as_mut().and_then(|s| {
                s.set_coordinator_mcp(
                    kind,
                    server,
                    if on {
                        McpAccess::Allowed
                    } else {
                        McpAccess::Denied
                    },
                )
            });
            self.queue_settings_write(store, params);
            self.announce();
            return;
        }
        if path == "providers.omp.env.OMP_PROFILE" {
            // Only a text pick names a profile; a non-text
            // value used to clear the stored profile.
            // A padded pick is no profile name either; it
            // would store verbatim beside the real profile.
            let Some(pick) = value
                .as_str()
                .filter(|pick| crate::is_canonical_id(pick))
                .map(str::to_string)
            else {
                return;
            };
            let current = self
                .settings_page
                .doc()
                .providers
                .get("omp")
                .and_then(|provider| provider.env.get("OMP_PROFILE"))
                .cloned()
                .unwrap_or_default();
            let next = match pick.as_str() {
                "environment" => String::new(),
                "omp-default" => "default".to_string(),
                "named" if current.is_empty() => "default".to_string(),
                _ => pick,
            };
            self.settings_edit(store, path, Json::String(next));
            return;
        }
        if let Some(provider) = path.strip_prefix("compaction.auto_compact_tokens.") {
            if provider.is_empty() {
                return;
            }
            // Only a real count sets the threshold and only
            // the Default choice (or clearing the text row)
            // clears it; garbage used to fall through to
            // Null and silently clear a chosen threshold.
            let tokens = match &value {
                Json::Number(number) => number.as_u64().map(Some),
                Json::String(text) if text == "Default" || text.is_empty() => Some(None),
                // Only the canonical spelling is a count:
                // "+100000"/"0100000" name no row value.
                Json::String(text) => text
                    .parse::<u64>()
                    .ok()
                    .filter(|tokens| text == &tokens.to_string())
                    .map(Some),
                _ => None,
            };
            match tokens {
                Some(Some(tokens)) => self.settings_edit(store, path, json!(tokens)),
                Some(None) => self.settings_edit(store, path, Json::Null),
                None => {}
            }
            return;
        }
        if path == "network.enabled" {
            // Only a bool reading toggles the network; a
            // garbage typed value used to send enabled=false.
            let Some(enabled) = value.as_bool() else {
                return;
            };
            self.surface_call_tagged(
                store,
                "settings.network.changed",
                "network.set_enabled",
                json!({ "enabled": enabled, "only_if_unconfigured": false }),
            );
            self.announce();
            return;
        }
        self.settings_edit(store, path, value);
    }

    /// Applies a `Use … on all machines` Mixed pick.
    pub(super) fn settings_mixed_use(&mut self, store: &mut Store, path: &str, index: usize) {
        let Some(field) = self
            .settings_page
            .network_fields
            .iter()
            .find(|field| field.path == path)
            .cloned()
        else {
            return;
        };
        let items = mixed_use_items(&field);
        let Some(item) = items.get(index) else {
            return;
        };
        // A second pick on a field already sharing sent
        // a twin settings.share; an offline pick wedged
        // its "Waiting for…" line over a dropped send.
        if !self.link.is_live() || self.settings_page.share_waiting.contains_key(path) {
            return;
        }
        self.settings_page.share_waiting.insert(
            path.to_string(),
            format!("Waiting for {}", item.machines.join(", ")),
        );
        self.settings_share_call(
            store,
            vec![path.to_string()],
            json!({ "fields": { path: item.value.as_ref().unwrap_or(&Json::Null) } }),
        );
        self.announce();
    }

    /// Applies a client-local preference edit. `state` is
    /// `None` when the switch arg carried no bool reading:
    /// switch/scope keys then act on nothing instead of
    /// reading it as off. Unknown enum words likewise keep
    /// the chosen preference (the wire parsers default, so
    /// each arm names its real values first).
    pub fn settings_local(
        &mut self,
        key: &str,
        text: &str,
        number: f64,
        state: Option<SwitchState>,
    ) {
        let flag = state.map(SwitchState::is_on);
        let (name, variant) = match key.split_once(':') {
            Some((name, variant)) => (name, variant),
            None => (key, ""),
        };
        let prefs = &mut self.settings_page.prefs;
        match name {
            "theme" if matches!(text, "light" | "dark" | "system") => {
                prefs.theme = theme_from_wire(text);
                self.settings_page.dirty.appearance = true;
            }
            "useVariant" if matches!(variant, "dark" | "light") => {
                prefs.theme = if variant == "dark" {
                    ThemePreference::Dark
                } else {
                    ThemePreference::Light
                };
                self.settings_page.dirty.appearance = true;
            }
            // A non-finite or non-positive zoom snaps to the
            // smallest step instead of keeping the chosen one.
            "zoom" if number.is_finite() && number > 0.0 => {
                let index = nearest_zoom_index(number);
                prefs.ui_zoom = ZOOM_STEPS[index];
                self.settings_page.dirty.app = true;
                let zoom = prefs.ui_zoom;
                self.shell.zoom = zoom;
                self.shell.zoom_rev += 1;
            }
            "zoomReset" => {
                prefs.ui_zoom = 1.0;
                self.settings_page.dirty.app = true;
                self.shell.zoom = 1.0;
                self.shell.zoom_rev += 1;
            }
            "density" if matches!(text, "all" | "hide-successful" | "hide-all" | "minimal") => {
                prefs.transcript_density = density_from_wire(text);
                self.settings_page.dirty.app = true;
            }
            "askBeforeClose" => {
                if let Some(flag) = flag {
                    prefs.ask_before_close = flag;
                    self.settings_page.dirty.gpuix = true;
                }
            }
            "fileWrap" => {
                if let Some(flag) = flag {
                    prefs.file_wrap = flag;
                    self.settings_page.dirty.gpuix = true;
                }
            }
            "fileEditor" => {
                // A whitespace-only editor names none (the
                // explicit "" clear, typed as spaces); a
                // padded name folds to the editor it names
                // instead of persisting a junk twin.
                prefs.file_editor = crate::canonical_id(text);
                self.settings_page.dirty.gpuix = true;
            }
            "globalNotes" if matches!(text, "shared" | "separate") => {
                prefs.global_notes_home = notes_home_from_wire(text);
                self.settings_page.dirty.notes = true;
            }
            // A bogus variant names neither variant; it used
            // to fall through to editing the light one.
            "window" | "sidebarOnly" | "sidebarOpacity" | "contentOpacity" | "surfaceOpacity"
            | "blur" | "blurAuto" | "backdrop" | "resetAdvanced"
                if matches!(variant, "dark" | "light") =>
            {
                self.settings_local_material(
                    name,
                    variant,
                    text,
                    number,
                    flag.map(|flag| {
                        if flag {
                            TranslucencyScope::SidebarOnly
                        } else {
                            TranslucencyScope::WholeWindow
                        }
                    }),
                );
            }
            "ompOverrides" => {
                self.settings_page.omp_overrides_open = !self.settings_page.omp_overrides_open;
            }
            "advancedToggle" if matches!(variant, "dark" | "light") => {
                let material = if variant == "dark" {
                    self.settings_page.prefs.dark_material
                } else {
                    self.settings_page.prefs.light_material
                };
                let defaults = VariantMaterial::defaults(
                    if variant == "dark" {
                        MaterialVariant::Dark
                    } else {
                        MaterialVariant::Light
                    },
                    self.settings_page.platform,
                );
                let open = self
                    .settings_page
                    .advanced_open(variant, &material, &defaults);
                if variant == "dark" {
                    self.settings_page.advanced_dark = Some(!open);
                } else {
                    self.settings_page.advanced_light = Some(!open);
                }
            }
            "windowChoice" if matches!(text, "solid" | "sidebar" | "full") => {
                let choice = window_from_wire(text);
                let platform = self.settings_page.platform;
                choice.apply(
                    &mut self.settings_page.prefs.dark_material,
                    MaterialVariant::Dark,
                    platform,
                );
                choice.apply(
                    &mut self.settings_page.prefs.light_material,
                    MaterialVariant::Light,
                    platform,
                );
                self.settings_page.dirty.appearance = true;
            }
            _ => {}
        }
        self.announce();
    }

    pub(super) fn settings_local_material(
        &mut self,
        name: &str,
        variant: &str,
        text: &str,
        number: f64,
        scope: Option<TranslucencyScope>,
    ) {
        let platform = self.settings_page.platform;
        let dark = variant == "dark";
        let material = if dark {
            &mut self.settings_page.prefs.dark_material
        } else {
            &mut self.settings_page.prefs.light_material
        };
        // Bogus readings act on nothing and stay clean; only
        // an applied edit dirties the appearance file.
        let mut applied = true;
        match name {
            "window" if text == "solid" => {
                material.material = MaterialKind::Solid;
            }
            "window" if text == "translucent" => {
                material.material = MaterialKind::Translucent;
                material.content_opacity = material.last_content_opacity;
            }
            "sidebarOnly" => match scope {
                Some(scope) => material.set_sidebar_only(scope),
                None => applied = false,
            },
            // A non-finite slider value clamps to NaN and casts
            // to 0: fully transparent / unblurred instead of
            // keeping the current material.
            "sidebarOpacity" if number.is_finite() => {
                material.sidebar_opacity = number.round().clamp(0.0, 100.0) as u8;
            }
            "contentOpacity" if number.is_finite() => {
                material.content_opacity = number.round().clamp(0.0, 100.0) as u8;
                material.last_content_opacity = material.content_opacity;
            }
            "surfaceOpacity" if number.is_finite() => {
                material.surface_opacity = Some(number.round().clamp(0.0, 100.0) as u8);
            }
            "blur" if number.is_finite() => {
                material.blur = Some(number.round().clamp(1.0, 64.0) as u8);
            }
            "blurAuto" => material.blur = None,
            "backdrop" if matches!(text, "mica" | "acrylic") => {
                if variant == "dark" {
                    self.settings_page.backdrop_dark = text.to_string();
                } else {
                    self.settings_page.backdrop_light = text.to_string();
                }
            }
            "resetAdvanced" => material.reset_advanced(
                if dark {
                    MaterialVariant::Dark
                } else {
                    MaterialVariant::Light
                },
                platform,
            ),
            _ => applied = false,
        }
        if applied {
            self.settings_page.dirty.appearance = true;
        }
    }
}

impl Koko {
    pub(super) fn settings_domain_mutation(
        &mut self,
        store: &mut Store,
        source: &str,
        args: &[Value],
    ) -> Result<Answer, DataError> {
        if let Some(result) = self.settings_domain_account_mutation(store, source, args) {
            return result;
        }
        if let Some(result) = self.settings_domain_machine_mutation(store, source, args) {
            return result;
        }
        if let Some(result) = self.settings_domain_integration_mutation(store, source, args) {
            return result;
        }
        Ok(Answer::Now(shapes::Reply { ok: true }.to_value()))
    }
}
