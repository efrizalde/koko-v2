//! Client-local preference files: material JSON, load sequence, persistence.
//! Split from `settings_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{
    APP_PREFS_PATH, APPEARANCE_PATH, Answer, ContractValue, GPUX_UI_PATH, Json, Koko,
    MaterialPlatform, MaterialVariant, NOTES_HOME_PATH, Outcome, Request, Store, ThemePreference,
    VariantMaterial, ZOOM_STEPS, density_from_wire, density_wire, json, json_str,
    material_from_wire, material_wire, methods, nearest_zoom_index, notes_home_from_wire,
    notes_home_wire, shapes, theme_from_wire, theme_wire,
};

/// Variant material as stored in `appearance.json`.
#[must_use]
pub fn material_json(material: &VariantMaterial) -> Json {
    json!({
        "material": material_wire(material.material),
        "sidebarOpacity": material.sidebar_opacity,
        "contentOpacity": material.content_opacity,
        "lastContentOpacity": material.last_content_opacity,
        "blur": material.blur,
        "surfaceOpacity": material.surface_opacity,
    })
}

/// Variant material from its stored form.
#[must_use]
pub fn material_from_json(
    value: &Json,
    platform: MaterialPlatform,
    variant: MaterialVariant,
) -> VariantMaterial {
    let defaults = VariantMaterial::defaults(variant, platform);
    let get_u8 = |key: &str, fallback: u8| -> u8 {
        value
            .get(key)
            .and_then(Json::as_u64)
            .map_or(fallback, |number| number.min(255) as u8)
    };
    VariantMaterial {
        // Persisted words fold trimmed (as the backdrop
        // word does): a padded ` solid ` reading as the
        // translucent default would silently change the
        // chosen material on every restart.
        material: value
            .get("material")
            .and_then(Json::as_str)
            .map_or(defaults.material, |word| material_from_wire(word.trim())),
        sidebar_opacity: get_u8("sidebarOpacity", defaults.sidebar_opacity),
        content_opacity: get_u8("contentOpacity", defaults.content_opacity),
        last_content_opacity: get_u8("lastContentOpacity", defaults.last_content_opacity),
        blur: value
            .get("blur")
            .and_then(Json::as_u64)
            .map(|number| number.min(255) as u8),
        surface_opacity: value
            .get("surfaceOpacity")
            .and_then(Json::as_u64)
            .map(|number| number.min(255) as u8),
    }
}

impl Koko {
    /// The next local-prefs file read in the load sequence.
    pub fn settings_prefs_request(&self) -> Request {
        let path = match self.settings_page.load_step {
            0 => APPEARANCE_PATH,
            1 => APP_PREFS_PATH,
            2 => GPUX_UI_PATH,
            _ => NOTES_HOME_PATH,
        };
        crate::host::storage_request("fs.readFile", json!({ "path": path }))
    }

    /// Folds one prefs-file read; returns the next answer, if any.
    pub fn settings_parse(&mut self, source: &str, outcome: Outcome) -> Option<Answer> {
        if source == "settingsPersist" {
            match self.settings_page.persist_file.as_str() {
                "appearance" => {
                    self.settings_page.dirty.appearance = false;
                    if crate::host::storage_response(outcome).is_err() {
                        self.settings_page.appearance_problem =
                            "Couldn\u{2019}t save the appearance.".to_string();
                        self.settings_page.toast(
                            "appearance-save",
                            "Couldn\u{2019}t save the theme.",
                            "Change it in Settings \u{203a} Appearance.",
                        );
                    } else {
                        self.settings_page.appearance_problem.clear();
                    }
                }
                "app" => self.settings_page.dirty.app = false,
                "gpuix" => self.settings_page.dirty.gpuix = false,
                "notes" => self.settings_page.dirty.notes = false,
                _ => {}
            }
            self.settings_page.persist_file.clear();
            self.announce();
            return Some(Answer::Now(shapes::Reply { ok: true }.to_value()));
        }
        if !source.starts_with("settings") && !source.starts_with("onboarding") {
            return None;
        }
        if self.settings_page.prefs_loaded {
            return None;
        }
        let text = crate::host::storage_response(outcome)
            .ok()
            .and_then(|result| {
                result
                    .get("base64")
                    .and_then(Json::as_str)
                    .map(str::to_string)
            })
            .and_then(|encoded| crate::base64_decode(&encoded).ok())
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .unwrap_or_default();
        let parsed: Json = serde_json::from_str(&text).unwrap_or_else(|_| json!({}));
        match self.settings_page.load_step {
            0 => self.settings_apply_appearance(&parsed),
            1 => self.settings_apply_app_prefs(&parsed),
            2 => self.settings_apply_gpuix(&parsed),
            _ => self.settings_apply_notes_home(&parsed),
        }
        self.settings_page.load_step += 1;
        if self.settings_page.load_step < 4 {
            return Some(Answer::Later(self.settings_prefs_request()));
        }
        self.settings_page.prefs_loaded = true;
        self.announce();
        let ctx = self.settings_ctx();
        Some(Answer::Now(self.settings_page.state_view(&ctx).to_value()))
    }

    pub(crate) fn settings_apply_appearance(&mut self, parsed: &Json) {
        let platform = self.settings_page.platform;
        self.settings_page.prefs.theme = parsed
            .get("theme")
            .and_then(Json::as_str)
            .map_or(ThemePreference::System, |word| theme_from_wire(word.trim()));
        if let Some(window) = parsed.get("window") {
            if let Some(dark) = window.get("dark") {
                self.settings_page.prefs.dark_material =
                    material_from_json(dark, platform, MaterialVariant::Dark);
            }
            if let Some(light) = window.get("light") {
                self.settings_page.prefs.light_material =
                    material_from_json(light, platform, MaterialVariant::Light);
            }
        }
        // Only the segmented row's backdrops exist: a
        // padded/unknown persisted value matches no option
        // and would ride every rewrite as junk.
        let backdrop = |key: &str| match json_str(parsed, key).trim() {
            "acrylic" => "acrylic".to_string(),
            _ => "mica".to_string(),
        };
        self.settings_page.backdrop_dark = backdrop("backdropDark");
        self.settings_page.backdrop_light = backdrop("backdropLight");
    }

    pub(super) fn settings_apply_app_prefs(&mut self, parsed: &Json) {
        self.settings_page.app_extra = parsed.clone();
        if let Some(zoom) = parsed.get("ui.zoom").and_then(Json::as_f64) {
            self.settings_page.prefs.ui_zoom = ZOOM_STEPS[nearest_zoom_index(zoom)];
        }
        if let Some(density) = parsed.get("transcript.density").and_then(Json::as_str) {
            self.settings_page.prefs.transcript_density = density_from_wire(density.trim());
        }
    }

    pub(crate) fn settings_apply_gpuix(&mut self, parsed: &Json) {
        self.settings_page.gpuix_extra = parsed.clone();
        let prefs = &mut self.settings_page.prefs;
        if let Some(ask) = parsed.get("koko.askBeforeClose").and_then(Json::as_bool) {
            prefs.ask_before_close = ask;
        }
        if let Some(wrap) = parsed.get("koko.files.wrap").and_then(Json::as_bool) {
            prefs.file_wrap = wrap;
        }
        prefs.file_editor = parsed
            .get("koko.files.editor")
            .and_then(Json::as_str)
            .and_then(crate::canonical_id);
        prefs.onboarding_completed = parsed
            .get("koko.onboarding.completed")
            .and_then(Json::as_bool)
            .unwrap_or(false);
    }

    pub(super) fn settings_apply_notes_home(&mut self, parsed: &Json) {
        if let Some(home) = parsed.get("globalHome").and_then(Json::as_str) {
            self.settings_page.prefs.global_notes_home = notes_home_from_wire(home.trim());
        }
    }

    /// The appearance file body.
    #[must_use]
    pub fn appearance_body(&self) -> String {
        json!({
            "version": 3,
            "theme": theme_wire(self.settings_page.prefs.theme),
            "window": {
                "dark": material_json(&self.settings_page.prefs.dark_material),
                "light": material_json(&self.settings_page.prefs.light_material),
            },
            "backdropDark": self.settings_page.backdrop_dark,
            "backdropLight": self.settings_page.backdrop_light,
        })
        .to_string()
    }

    /// The app-prefs file body (unknown keys preserved).
    #[must_use]
    pub fn app_prefs_body(&self) -> String {
        let mut body = self.settings_page.app_extra.clone();
        if !body.is_object() {
            body = json!({});
        }
        body["ui.zoom"] = json!(self.settings_page.prefs.ui_zoom);
        body["transcript.density"] =
            json!(density_wire(self.settings_page.prefs.transcript_density));
        body.to_string()
    }

    /// The gpuix-ui file body (unknown keys preserved).
    #[must_use]
    pub fn gpuix_body(&self) -> String {
        let mut body = self.settings_page.gpuix_extra.clone();
        if !body.is_object() {
            body = json!({});
        }
        let prefs = &self.settings_page.prefs;
        body["koko.askBeforeClose"] = json!(prefs.ask_before_close);
        body["koko.files.wrap"] = json!(prefs.file_wrap);
        body["koko.files.editor"] = json!(prefs.file_editor);
        body["koko.onboarding.completed"] = json!(prefs.onboarding_completed);
        body.to_string()
    }

    /// The notes-home file body.
    #[must_use]
    pub fn notes_home_body(&self) -> String {
        json!({ "globalHome": notes_home_wire(self.settings_page.prefs.global_notes_home) })
            .to_string()
    }

    /// Marks onboarding completed (finish + returning-user marker).
    pub fn settings_mark_onboarding_completed(&mut self) {
        self.settings_page.prefs.onboarding_completed = true;
        self.settings_page.dirty.gpuix = true;
    }

    /// Settings tick: debounced prefs persist + token polling.
    pub fn settings_tick(&mut self, store: &mut Store) -> Option<Request> {
        if self.settings_page.pairing.open {
            let now = crate::host::monotonic_ms(store);
            if now - self.settings_page.last_tokens_poll_ms >= 5000.0 {
                self.settings_page.last_tokens_poll_ms = now;
                self.surface_call_tagged(
                    store,
                    "settings.tokens",
                    methods::access::TOKENS_LIST,
                    json!({}),
                );
            }
        }
        if !self.settings_page.prefs_loaded || !self.settings_page.persist_file.is_empty() {
            return None;
        }
        let dirty = self.settings_page.dirty;
        if !(dirty.appearance || dirty.app || dirty.gpuix || dirty.notes) {
            return None;
        }
        let now = crate::host::monotonic_ms(store);
        if now - self.settings_page.last_persist_ms < 400.0 {
            return None;
        }
        self.settings_page.last_persist_ms = now;
        let (name, path, body) = if dirty.appearance {
            ("appearance", APPEARANCE_PATH, self.appearance_body())
        } else if dirty.app {
            ("app", APP_PREFS_PATH, self.app_prefs_body())
        } else if dirty.gpuix {
            ("gpuix", GPUX_UI_PATH, self.gpuix_body())
        } else {
            ("notes", NOTES_HOME_PATH, self.notes_home_body())
        };
        self.settings_page.persist_file = name.to_string();
        Some(crate::host::storage_request(
            "fs.atomicWriteFile",
            json!({ "path": path, "text": body }),
        ))
    }
}
