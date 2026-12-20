//! Appearance/variant/notification section descriptors.
//! Split from `settings_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{
    Json, MaterialKind, MaterialPlatform, MaterialVariant, Settings, SettingsCtx, SettingsOption,
    SettingsRow, SettingsSection, SettingsUi, SwitchState, SystemTheme, ThemePreference,
    TranscriptDensity, VariantMaterial, ZOOM_FIT_LINE, ZOOM_STEPS, button_row, density_wire,
    nearest_zoom_index, on_this_computer, switch_row, theme_wire, zoom_label, zoom_step_fits,
};

impl SettingsUi {
    pub(super) fn appearance_sections(&self, ctx: &SettingsCtx) -> Vec<SettingsSection> {
        let prefs = &self.prefs;
        let mut theme = SettingsRow::new("theme", "", "Theme", "cards")
            .desc("System follows your device\u{2019}s light and dark appearance.")
            .fires("settingsLocal", "theme");
        theme.value = theme_wire(prefs.theme).to_string();
        theme.options = vec![
            SettingsOption::new("light", "Light"),
            SettingsOption::new("dark", "Dark"),
            SettingsOption::new("system", "System"),
        ];
        theme.test_id = format!("settings-theme-{}", theme_wire(prefs.theme));

        let zoom_index = nearest_zoom_index(prefs.ui_zoom);
        let mut zoom = SettingsRow::new("ui-zoom", "settings-ui-zoom", "Interface size", "slider")
            .desc(&format!(
                "Scales text and controls in every Koko window {}.",
                on_this_computer(ctx)
            ))
            .fires("settingsLocal", "zoom");
        zoom.number = prefs.ui_zoom;
        zoom.min = ZOOM_STEPS[0];
        zoom.max = ZOOM_STEPS[ZOOM_STEPS.len() - 1];
        zoom.step = 0.05;
        zoom.value = zoom_label(prefs.ui_zoom);
        if zoom_index + 1 < ZOOM_STEPS.len()
            && !zoom_step_fits(ZOOM_STEPS[zoom_index + 1], 1200.0, 1200.0)
        {
            zoom.description = format!("{}\n{}", zoom.description, ZOOM_FIT_LINE);
        }
        let mut size_rows = vec![zoom];
        if (prefs.ui_zoom - 1.0).abs() > f64::EPSILON {
            size_rows.push(button_row(
                "ui-zoom-reset",
                "settings-ui-zoom-reset",
                "Actual size",
                "",
                "Actual size",
                "settingsLocal",
                "zoomReset",
            ));
        }

        let density = prefs.transcript_density;
        let mut density_row = SettingsRow::new(
            "transcript-density",
            "settings-transcript-density",
            "Tool calls",
            "segmented",
        )
        .desc(&format!(
            "{}{}",
            density_description(density),
            koko_core::settings_model::DENSITY_SUFFIX
        ))
        .fires("settingsLocal", "density");
        density_row.value = density_wire(density).to_string();
        density_row.options = [
            TranscriptDensity::All,
            TranscriptDensity::HideSuccessful,
            TranscriptDensity::HideAll,
            TranscriptDensity::Minimal,
        ]
        .iter()
        .map(|choice| SettingsOption::new(density_wire(*choice), choice.label()))
        .collect();

        let mut sections = vec![
            SettingsSection::new("theme", "Theme", vec![theme]),
            SettingsSection::new("size", "Size", size_rows),
            SettingsSection::new("transcript", "Transcript", vec![density_row]),
        ];
        let active_dark = prefs.theme.is_dark(if self.system_dark {
            SystemTheme::Dark
        } else {
            SystemTheme::Light
        });
        let order = if active_dark {
            ["dark", "light"]
        } else {
            ["light", "dark"]
        };
        for variant in order {
            sections.push(self.variant_section(
                variant,
                if active_dark {
                    MaterialVariant::Dark
                } else {
                    MaterialVariant::Light
                },
            ));
        }
        sections
    }

    pub(super) fn variant_section(
        &self,
        variant: &str,
        active: MaterialVariant,
    ) -> SettingsSection {
        let prefs = &self.prefs;
        let material = if variant == "dark" {
            prefs.dark_material
        } else {
            prefs.light_material
        };
        let defaults = VariantMaterial::defaults(
            if variant == "dark" {
                MaterialVariant::Dark
            } else {
                MaterialVariant::Light
            },
            self.platform,
        );
        let in_use = (variant == "dark") == (active == MaterialVariant::Dark);
        let title = if variant == "dark" {
            "Dark theme"
        } else {
            "Light theme"
        };
        let mut section = SettingsSection::new(&format!("variant-{variant}"), title, Vec::new());
        if in_use {
            section.accessory = "In use now".to_string();
        } else {
            section.accessory = match prefs.theme {
                ThemePreference::System => format!("Used when your system switches to {variant}"),
                _ => format!("Use {variant} theme"),
            };
            section.accessory_test_id = format!("settings-use-{variant}");
            section.accessory_action = "settingsLocal".to_string();
        }

        let mut window = SettingsRow::new(
            &format!("window-{variant}"),
            &format!("settings-window-{variant}"),
            "Window",
            "segmented",
        )
        .fires("settingsLocal", "window");
        window.action_arg = format!("window:{variant}");
        window.value = if material.material == MaterialKind::Solid {
            "solid"
        } else {
            "translucent"
        }
        .to_string();
        window.options = vec![
            SettingsOption::new("solid", "Solid"),
            SettingsOption::new("translucent", "Translucent"),
        ];

        let mut sidebar_only = SettingsRow::new(
            &format!("sidebar-only-{variant}"),
            &format!("settings-sidebar-only-{variant}"),
            "Sidebar only",
            "switch",
        )
        .desc("Keep the conversation solid. Only the sidebar and window frame are translucent.")
        .fires("settingsLocal", "sidebarOnly");
        sidebar_only.action_arg = format!("sidebarOnly:{variant}");
        sidebar_only.flag = material.sidebar_only();
        sidebar_only.disabled = material.material == MaterialKind::Solid;

        let open = self.advanced_open(variant, &material, &defaults);
        let mut advanced = SettingsRow::new(
            &format!("advanced-{variant}"),
            &format!("settings-advanced-{variant}"),
            "Advanced",
            "button",
        )
        .desc(&material.summary(
            if variant == "dark" {
                MaterialVariant::Dark
            } else {
                MaterialVariant::Light
            },
            self.platform,
        ))
        .fires("settingsLocal", "advancedToggle");
        advanced.action_arg = format!("advancedToggle:{variant}");
        advanced.value = if open { "Hide" } else { "Show" }.to_string();

        let mut rows = vec![window, sidebar_only, advanced];
        if open {
            rows.extend(self.variant_sliders(variant, &material, &defaults));
        }
        section.rows = rows;
        section
    }

    pub(super) fn advanced_open(
        &self,
        variant: &str,
        material: &VariantMaterial,
        defaults: &VariantMaterial,
    ) -> bool {
        let stored = if variant == "dark" {
            self.advanced_dark
        } else {
            self.advanced_light
        };
        stored.unwrap_or(material != defaults)
    }

    pub(super) fn variant_sliders(
        &self,
        variant: &str,
        material: &VariantMaterial,
        defaults: &VariantMaterial,
    ) -> Vec<SettingsRow> {
        let translucent = material.material == MaterialKind::Translucent;
        let mut rows = Vec::new();
        let slider = |id: &str, title: &str, description: &str, value: f64, key: &str| {
            let mut row = SettingsRow::new(
                &format!("{id}-{variant}"),
                &format!("settings-{id}-{variant}"),
                title,
                "slider",
            )
            .desc(description)
            .fires("settingsLocal", key);
            row.action_arg = format!("{key}:{variant}");
            row.number = value;
            row.min = 0.0;
            row.max = 100.0;
            row.step = 1.0;
            row.unit = "%".to_string();
            row.disabled = !translucent;
            row
        };
        rows.push(slider(
            "sidebar-opacity",
            "Sidebar opacity",
            "Lower values reveal more of the backdrop. The minimum keeps text readable.",
            f64::from(material.sidebar_opacity),
            "sidebarOpacity",
        ));
        rows.push(slider(
            "content-opacity",
            "Content opacity",
            "How much color covers your desktop behind the conversation. At 100%, only the sidebar is translucent.",
            f64::from(material.content_opacity),
            "contentOpacity",
        ));
        let mut surface = slider(
            "surface-opacity",
            "Surface opacity",
            "How solid the composer, menus and cards are on glass. Applies once content opacity is below 100%.",
            f64::from(material.surface_opacity.unwrap_or(55)),
            "surfaceOpacity",
        );
        surface.disabled = !translucent || material.sidebar_only();
        rows.push(surface);
        if self.platform == MaterialPlatform::Windows {
            let mut backdrop = SettingsRow::new(
                &format!("backdrop-{variant}"),
                &format!("settings-backdrop-{variant}"),
                "Backdrop",
                "segmented",
            )
            .desc("Mica adds a subtle wallpaper tint. Acrylic gives you frosted glass that blurs what\u{2019}s behind Koko.")
            .fires("settingsLocal", "backdrop");
            backdrop.action_arg = format!("backdrop:{variant}");
            backdrop.value = if variant == "dark" {
                self.backdrop_dark.clone()
            } else {
                self.backdrop_light.clone()
            };
            backdrop.options = vec![
                SettingsOption::new("mica", "Mica"),
                SettingsOption::new("acrylic", "Acrylic"),
            ];
            backdrop.disabled = !translucent;
            rows.push(backdrop);
        } else {
            let mut blur = slider(
                "blur",
                "Blur",
                "How much your desktop is blurred behind the whole window. Auto uses the macOS material.",
                f64::from(material.blur.unwrap_or(64)),
                "blur",
            );
            blur.min = 1.0;
            blur.max = 64.0;
            blur.unit = String::new();
            if material.blur.is_none() {
                blur.status = "Auto".to_string();
            }
            rows.push(blur);
            let mut auto = button_row(
                &format!("blur-auto-{variant}"),
                &format!("settings-blur-auto-{variant}"),
                "Auto",
                "",
                "Auto",
                "settingsLocal",
                "blurAuto",
            );
            auto.action_arg = format!("blurAuto:{variant}");
            auto.disabled = !translucent;
            rows.push(auto);
        }
        let mut reset = button_row(
            &format!("reset-{variant}"),
            &format!("settings-reset-{variant}"),
            "Reset to defaults",
            "",
            "Reset to defaults",
            "settingsLocal",
            "resetAdvanced",
        );
        reset.action_arg = format!("resetAdvanced:{variant}");
        reset.disabled = material == defaults;
        rows.push(reset);
        rows
    }

    pub(super) fn notifications_sections(&self) -> Vec<SettingsSection> {
        let doc = self.doc();
        let (description, label) = match self.notification_status.as_str() {
            "granted" => (
                "System alerts appear when Koko is in the background.",
                "Send test notification",
            ),
            "denied" => (
                "Allow Koko notifications in system settings, then try again.",
                "Enable notifications",
            ),
            "not-determined" => (
                "Enable access to receive alerts outside Koko.",
                "Enable notifications",
            ),
            _ => (
                "System notifications aren\u{2019}t available in this environment. In-app alerts still work.",
                "Enable notifications",
            ),
        };
        let mut access = button_row(
            "notification-access",
            "settings-notification-access",
            "Notification access",
            description,
            if self.notification_busy {
                "Working\u{2026}"
            } else {
                label
            },
            "notificationAccess",
            "",
        );
        access.disabled = self.notification_busy;
        vec![
            SettingsSection::new(
                "agent-activity",
                "Agent activity",
                vec![switch_row(
                    "notifications",
                    "settings-notifications",
                    "Show agent notifications",
                    "When work finishes, fails, or needs your input.",
                    "notifications",
                    if doc.notifications {
                        SwitchState::On
                    } else {
                        SwitchState::Off
                    },
                )],
            ),
            SettingsSection::new("system-notifications", "System notifications", vec![access]),
        ]
    }
}

/// Transcript-density descriptions (verbatim settings copy).
#[must_use]
pub fn density_description(density: TranscriptDensity) -> &'static str {
    match density {
        TranscriptDensity::All => "Every tool call shows in the transcript.",
        TranscriptDensity::HideSuccessful => {
            "A tool call shows while it runs and stays only if it fails."
        }
        TranscriptDensity::HideAll => {
            "Tool calls stay out of the transcript; failures still appear."
        }
        TranscriptDensity::Minimal => {
            "Only your prompt and the final reply carry the turn; failures still appear."
        }
    }
}

/// Preview allowed folders from the document.
#[must_use]
pub fn preview_folders(settings: &Settings) -> Vec<String> {
    settings
        .extra
        .get("preview_allowed_folders")
        .and_then(Json::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|entry| entry.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}
