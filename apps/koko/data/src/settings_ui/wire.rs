//! Wire-name conversions and small settings helpers.
//! Split from `settings_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{
    BTreeMap, BackgroundField, CoordinatorAutonomy, CoordinatorWorkspace, GlobalNotesHome, Json,
    MaterialKind, OlderAfter, PermissionMode, RoleDefault, Settings, ThemePreference,
    TranscriptDensity, Value, WindowChoice, json, json_bool, json_str,
};

/// Orchestration settings read out of the document extras.
#[derive(Debug, Clone, PartialEq)]
pub struct OrchestrationView {
    /// Max active children per thread.
    pub max_active_children: u32,
    /// Max active children per Coordinator.
    pub lead_max_children: u32,
    /// Delegation depth.
    pub max_depth: u32,
    /// Coordinator autonomy.
    pub autonomy: CoordinatorAutonomy,
    /// Coordinator workspace.
    pub workspace: CoordinatorWorkspace,
    /// Push without asking.
    pub push: bool,
    /// Rotation budget tokens (0 = off).
    pub rotation_budget: u64,
    /// Role defaults by role wire name.
    pub role_defaults: BTreeMap<String, RoleDefault>,
}

/// Reads the orchestration block with reference defaults.
#[must_use]
pub fn orchestration_view(settings: &Settings) -> OrchestrationView {
    let raw = settings
        .extra
        .get("orchestration")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let get_u32 = |key: &str, fallback: u32| -> u32 {
        raw.get(key)
            .and_then(Json::as_u64)
            .map_or(fallback, |value| {
                // Clamp, never wrap: a stored count above u32::MAX
                // truncating to a small/zero cap would silently
                // tighten the limit the document asked to raise.
                u32::try_from(value).unwrap_or(u32::MAX)
            })
    };
    let mut role_defaults = BTreeMap::new();
    if let Some(roles) = raw.get("role_defaults").and_then(Json::as_object) {
        for (role, value) in roles {
            role_defaults.insert(
                role.clone(),
                RoleDefault {
                    provider: value.get("provider").and_then(|provider| {
                        let kind = provider.as_str().map(str::to_string).or_else(|| {
                            provider
                                .get("kind")
                                .and_then(Json::as_str)
                                .map(str::to_string)
                        })?;
                        Some(koko_protocol::model::ProviderInstance {
                            kind,
                            instance: provider
                                .get("instance")
                                .and_then(Json::as_str)
                                .unwrap_or_default()
                                .to_string(),
                        })
                    }),
                    model: value
                        .get("model")
                        .and_then(Json::as_str)
                        .map(str::to_string),
                    effort: value
                        .get("effort")
                        .and_then(Json::as_str)
                        .map(str::to_string),
                },
            );
        }
    }
    OrchestrationView {
        max_active_children: get_u32("max_active_children", 4),
        lead_max_children: get_u32("lead_max_children", 6),
        max_depth: get_u32("max_depth", 2),
        autonomy: raw
            .get("lead_autonomy")
            .and_then(Json::as_str)
            .and_then(CoordinatorAutonomy::from_wire)
            .unwrap_or_default(),
        workspace: raw
            .get("lead_workspace")
            .and_then(Json::as_str)
            .and_then(CoordinatorWorkspace::from_wire)
            .unwrap_or_default(),
        push: json_bool(&raw, "lead_push_without_asking"),
        rotation_budget: raw
            .get("rotation_budget_tokens")
            .and_then(Json::as_u64)
            .unwrap_or(200_000),
        role_defaults,
    }
}

/// Permission mode from its wire name.
#[must_use]
pub fn parse_permission_mode(raw: &str) -> PermissionMode {
    PermissionMode::parse(raw)
}

/// Theme wire name.
#[must_use]
pub fn theme_wire(theme: ThemePreference) -> &'static str {
    match theme {
        ThemePreference::Light => "light",
        ThemePreference::Dark => "dark",
        ThemePreference::System => "system",
    }
}

/// Theme from its wire name.
#[must_use]
pub fn theme_from_wire(raw: &str) -> ThemePreference {
    match raw {
        "light" => ThemePreference::Light,
        "dark" => ThemePreference::Dark,
        _ => ThemePreference::System,
    }
}

/// Material wire name.
#[must_use]
pub fn material_wire(material: MaterialKind) -> &'static str {
    match material {
        MaterialKind::Solid => "solid",
        MaterialKind::Translucent => "translucent",
    }
}

/// Material from its wire name.
#[must_use]
pub fn material_from_wire(raw: &str) -> MaterialKind {
    match raw {
        "solid" => MaterialKind::Solid,
        _ => MaterialKind::Translucent,
    }
}

/// Density wire name.
#[must_use]
pub fn density_wire(density: TranscriptDensity) -> &'static str {
    match density {
        TranscriptDensity::All => "all",
        TranscriptDensity::HideSuccessful => "hide-successful",
        TranscriptDensity::HideAll => "hide-all",
        TranscriptDensity::Minimal => "minimal",
    }
}

/// Density from its wire name.
#[must_use]
pub fn density_from_wire(raw: &str) -> TranscriptDensity {
    match raw {
        "hide-successful" => TranscriptDensity::HideSuccessful,
        "hide-all" => TranscriptDensity::HideAll,
        "minimal" => TranscriptDensity::Minimal,
        _ => TranscriptDensity::All,
    }
}

/// Global-notes home wire name.
#[must_use]
pub fn notes_home_wire(home: GlobalNotesHome) -> &'static str {
    match home {
        GlobalNotesHome::Shared => "shared",
        GlobalNotesHome::Separate => "separate",
    }
}

/// Global-notes home from its wire name.
#[must_use]
pub fn notes_home_from_wire(raw: &str) -> GlobalNotesHome {
    match raw {
        "separate" => GlobalNotesHome::Separate,
        _ => GlobalNotesHome::Shared,
    }
}

/// Window-choice wire name.
#[must_use]
pub fn window_wire(choice: WindowChoice) -> &'static str {
    match choice {
        WindowChoice::Solid => "solid",
        WindowChoice::TranslucentSidebar => "sidebar",
        WindowChoice::FullTranslucency => "full",
    }
}

/// Window choice from its wire name.
#[must_use]
pub fn window_from_wire(raw: &str) -> WindowChoice {
    match raw {
        "solid" => WindowChoice::Solid,
        "full" => WindowChoice::FullTranslucency,
        _ => WindowChoice::TranslucentSidebar,
    }
}

/// Settings path for a background field.
#[must_use]
pub fn background_path(field: BackgroundField) -> &'static str {
    match field {
        BackgroundField::SessionIdle => "background.session_idle_minutes",
        BackgroundField::MaxIdleSessions => "background.max_idle_sessions",
        BackgroundField::TerminalIdle => "background.terminal_idle_minutes",
        BackgroundField::DaemonIdleExit => "background.daemon_idle_exit_minutes",
    }
}

/// Older threshold wire name.
#[must_use]
pub fn older_after_wire(older_after: OlderAfter) -> &'static str {
    match older_after {
        OlderAfter::Never => "never",
        OlderAfter::ThreeDays => "three_days",
        OlderAfter::ThirtyDays => "thirty_days",
        OlderAfter::SevenDays | OlderAfter::Unknown => "seven_days",
    }
}

/// Tailscale reachability hint (verbatim).
#[must_use]
pub fn tailscale_hint(exposure: &Json) -> String {
    if !json_bool(exposure, "tailscale_installed") {
        return "Install Tailscale so your phone can pair without an SSH tunnel.".to_string();
    }
    if !json_bool(exposure, "tailscale") {
        return "Lets phones on your tailnet pair without an SSH tunnel.".to_string();
    }
    match json_str(exposure, "tailscale_mode").as_str() {
        "magic_dns_ws" => format!(
            "Phones connect via {} (MagicDNS WS).",
            json_str(exposure, "tailscale_dns_name")
        ),
        "tailscale_ip_ws" => format!(
            "Devices on your tailnet connect to {} directly.",
            json_str(exposure, "tailscale_ip")
        ),
        _ => format!(
            "Phones connect via {} (HTTPS).",
            json_str(exposure, "tailscale_dns_name")
        ),
    }
}

/// Tailscale connection-mode caption (verbatim).
#[must_use]
pub fn tailscale_mode_caption(exposure: &Json) -> &'static str {
    match json_str(exposure, "tailscale_mode").as_str() {
        "magic_dns_ws" => {
            "Uses your MagicDNS *.ts.net name directly on the Tailscale listener (works on Android and iOS without Tailscale Serve)."
        }
        "tailscale_ip_ws" => {
            "Uses your raw 100.x Tailscale IP directly (desktop/iOS only; Android blocks raw IP cleartext connections)."
        }
        _ => {
            "Koko automatically configures Tailscale Serve over HTTPS (wss://) for Android, iOS, and desktop."
        }
    }
}

/// Reads a boolean argument (bool, number, or text). A
/// non-finite number is not a switch reading: NaN != 0.0
/// would read as on.
#[must_use]
pub fn arg_bool(args: &[Value], index: usize) -> bool {
    match args.get(index) {
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => value.is_finite() && *value != 0.0,
        Some(value) => value.text() == "true",
        None => false,
    }
}

/// A switch argument, or `None` when it carries no reading:
/// missing or not a bool. Arms that persist or send the
/// value must act on nothing then, instead of reading a
/// bogus arg as off (or NaN as on) and applying that.
#[must_use]
pub fn arg_bool_opt(args: &[Value], index: usize) -> Option<bool> {
    match args.get(index) {
        Some(Value::Bool(value)) => Some(*value),
        _ => None,
    }
}

/// Parses an edit payload: JSON text, else a plain string.
#[must_use]
pub fn parse_edit_value(text: &str) -> Json {
    serde_json::from_str(text).unwrap_or_else(|_| Json::String(text.to_string()))
}
