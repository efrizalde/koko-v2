//! Settings answer router and local/document mutation entry points.
//! Split from `settings_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{
    Answer, ContractValue, DataError, Json, Koko, MaterialKind, MaterialPlatform, MaterialVariant,
    McpAccess, ProviderAccess, SettingsCtx, SettingsSection, SettingsTab, SettingsTabRow,
    SettingsToast, Store, SwitchState, ThemePreference, TranslucencyScope, Value, VariantMaterial,
    ZOOM_STEPS, arg_bool, arg_bool_opt, arg_f64, arg_index, arg_str, density_from_wire, json,
    methods, mixed_use_items, nearest_zoom_index, notes_home_from_wire, parse_edit_value,
    preview_folders, search_enter_pick, shapes, theme_from_wire, window_from_wire,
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
                let tab = arg_str(args, 0);
                let section = arg_str(args, 1);
                self.settings_open(store, &tab, &section);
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
                self.settings_page.search = arg_str(args, 0);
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
                self.settings_page.read_problem.clear();
                self.settings_page.loading = true;
                self.surface_call(store, "settings.get", methods::settings::GET, json!({}));
                self.announce();
            }
            "settingsEdit" => {
                let path = arg_str(args, 0);
                let value = parse_edit_value(&arg_str(args, 1));
                self.settings_edit_typed(store, &path, value);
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
                let number = arg_f64(args, 1).round();
                if number.is_finite() && (0.0..=f64::from(u32::MAX)).contains(&number) {
                    self.settings_edit_typed(store, &path, json!(number as u64));
                }
            }
            "settingsLocal" => {
                let key = arg_str(args, 0);
                let text = arg_str(args, 1);
                let number = arg_f64(args, 2);
                let state = if arg_bool(args, 3) {
                    SwitchState::On
                } else {
                    SwitchState::Off
                };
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
                self.settings_page.platform = match arg_str(args, 0).as_str() {
                    "macos" => MaterialPlatform::MacOs,
                    "windows" => MaterialPlatform::Windows,
                    "linux-blur" => MaterialPlatform::LinuxBlur,
                    "none" => MaterialPlatform::None,
                    _ => MaterialPlatform::LinuxSharp,
                };
                self.announce();
            }
            "settingsNotificationStatus" => {
                self.settings_page.notification_status = arg_str(args, 0);
                self.settings_page.notification_busy = false;
                self.announce();
            }
            "settingsAppUpdate" => {
                self.settings_page.app_update_status = arg_str(args, 0);
                self.settings_page.app_update_busy = false;
                self.announce();
            }
            "settingsCli" => {
                self.settings_page.cli_status = arg_str(args, 0);
                self.settings_page.cli_busy = false;
                self.announce();
            }
            "notificationAccess" => {
                self.settings_page.notification_busy = true;
                self.settings_page.toast(
                    "notification-test",
                    "Notifications are ready. You\u{2019}ll hear when an agent needs you.",
                    "",
                );
                self.announce();
            }
            "appUpdateCheck" | "appUpdateRun" => {
                self.settings_page.app_update_busy = true;
                self.announce();
            }
            "cliInstall" | "cliUninstall" | "cliRemoveOther" => {
                self.settings_page.cli_busy = true;
                self.announce();
            }
            _ => return self.settings_domain_mutation(store, source, args),
        }
        Ok(Answer::Now(shapes::Reply { ok: true }.to_value()))
    }

    /// Routes an edit, special-casing toggles that are not plain
    /// document paths (disabled providers, MCP allowlist, OMP).
    pub(super) fn settings_edit_typed(&mut self, store: &mut Store, path: &str, value: Json) {
        if let Some(kind) = path.strip_prefix("disabled_providers.") {
            let enabled = value.as_bool().unwrap_or(true);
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
            let on = value.as_bool().unwrap_or(false);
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
            let pick = value.as_str().unwrap_or_default().to_string();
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
        if path.starts_with("compaction.auto_compact_tokens.") {
            let tokens = match &value {
                Json::Number(number) => number.as_u64(),
                Json::String(text) if text == "Default" || text.is_empty() => None,
                Json::String(text) => text.parse::<u64>().ok(),
                _ => None,
            };
            match tokens {
                Some(tokens) => self.settings_edit(store, path, json!(tokens)),
                None => self.settings_edit(store, path, Json::Null),
            }
            return;
        }
        if path == "network.enabled" {
            let enabled = value.as_bool().unwrap_or(false);
            self.surface_call(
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
        self.settings_page.share_waiting.insert(
            path.to_string(),
            format!("Waiting for {}", item.machines.join(", ")),
        );
        self.surface_call(
            store,
            "settings.share",
            "settings.share",
            json!({ "fields": { path: item.value.as_ref().unwrap_or(&Json::Null) } }),
        );
        self.announce();
    }

    /// Applies a client-local preference edit.
    pub fn settings_local(&mut self, key: &str, text: &str, number: f64, state: SwitchState) {
        let flag = state.is_on();
        let (name, variant) = match key.split_once(':') {
            Some((name, variant)) => (name, variant),
            None => (key, ""),
        };
        let prefs = &mut self.settings_page.prefs;
        match name {
            "theme" => {
                prefs.theme = theme_from_wire(text);
                self.settings_page.dirty.appearance = true;
            }
            "useVariant" => {
                prefs.theme = if variant == "dark" {
                    ThemePreference::Dark
                } else {
                    ThemePreference::Light
                };
                self.settings_page.dirty.appearance = true;
            }
            "zoom" => {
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
            "density" => {
                prefs.transcript_density = density_from_wire(text);
                self.settings_page.dirty.app = true;
            }
            "askBeforeClose" => {
                prefs.ask_before_close = flag;
                self.settings_page.dirty.gpuix = true;
            }
            "fileWrap" => {
                prefs.file_wrap = flag;
                self.settings_page.dirty.gpuix = true;
            }
            "fileEditor" => {
                prefs.file_editor = if text.is_empty() {
                    None
                } else {
                    Some(text.to_string())
                };
                self.settings_page.dirty.gpuix = true;
            }
            "globalNotes" => {
                prefs.global_notes_home = notes_home_from_wire(text);
                self.settings_page.dirty.notes = true;
            }
            "window" | "sidebarOnly" | "sidebarOpacity" | "contentOpacity" | "surfaceOpacity"
            | "blur" | "blurAuto" | "backdrop" | "resetAdvanced" => {
                self.settings_local_material(
                    name,
                    variant,
                    text,
                    number,
                    if flag {
                        TranslucencyScope::SidebarOnly
                    } else {
                        TranslucencyScope::WholeWindow
                    },
                );
            }
            "ompOverrides" => {
                self.settings_page.omp_overrides_open = !self.settings_page.omp_overrides_open;
            }
            "advancedToggle" => {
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
            "windowChoice" => {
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
        scope: TranslucencyScope,
    ) {
        let platform = self.settings_page.platform;
        let dark = variant == "dark";
        let material = if dark {
            &mut self.settings_page.prefs.dark_material
        } else {
            &mut self.settings_page.prefs.light_material
        };
        match name {
            "window" => {
                if text == "solid" {
                    material.material = MaterialKind::Solid;
                } else {
                    material.material = MaterialKind::Translucent;
                    material.content_opacity = material.last_content_opacity;
                }
            }
            "sidebarOnly" => material.set_sidebar_only(scope),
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
            "backdrop" => {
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
            _ => {}
        }
        self.settings_page.dirty.appearance = true;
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
