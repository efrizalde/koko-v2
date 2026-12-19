//! The optimistic settings store and the switch type its
//! setters take, plus JSON-path reads of a settings document.

use koko_protocol::composer::PermissionMode;
use koko_protocol::settings::{BackgroundSettings, OlderAfter, Settings, SettingsUpdateParams};
use serde_json::{Map, Value};

use super::{SAVE_FAILED_DETAIL, SAVE_FAILED_TOAST};

/// A boolean settings switch, named at the call site instead of
/// a raw `bool` (`set_notifications(SwitchState::Off)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchState {
    /// The switch is on.
    On,
    /// The switch is off.
    Off,
}

impl SwitchState {
    /// The stored boolean this switch resolves to.
    #[must_use]
    pub fn is_on(self) -> bool {
        matches!(self, Self::On)
    }
}

/// Whether a provider may take new work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderAccess {
    /// The provider is enabled for new work.
    Enabled,
    /// The provider is disabled for new work.
    Disabled,
}

/// Whether one MCP server is allowed for the Coordinator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpAccess {
    /// The server is on the Coordinator allowlist.
    Allowed,
    /// The server is not on the Coordinator allowlist.
    Denied,
}

/// The optimistic settings store: one confirmed document, one
/// current (possibly optimistic) document, and at most one
/// write in flight. Edits made while a write flies mark the
/// store dirty; when the flight lands, the next write goes out
/// with the new confirmed document as its base.
#[derive(Debug, Clone)]
pub struct SettingsStore {
    confirmed: Settings,
    current: Settings,
    in_flight: Option<Settings>,
    dirty: bool,
    toast_pending: bool,
    read_problem: Option<String>,
    revision: u64,
}

impl SettingsStore {
    /// A store seeded with the daemon's document.
    #[must_use]
    pub fn new(confirmed: Settings) -> Self {
        Self {
            current: confirmed.clone(),
            confirmed,
            in_flight: None,
            dirty: false,
            toast_pending: false,
            read_problem: None,
            revision: 0,
        }
    }

    /// The document the UI renders.
    #[must_use]
    pub fn current(&self) -> &Settings {
        &self.current
    }

    /// The last document the daemon confirmed.
    #[must_use]
    pub fn confirmed(&self) -> &Settings {
        &self.confirmed
    }

    /// Whether a write is in flight.
    #[must_use]
    pub fn write_in_flight(&self) -> bool {
        self.in_flight.is_some()
    }

    /// Monotonic edit counter (render invalidation).
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The read failure line, when the document could not load.
    #[must_use]
    pub fn read_problem(&self) -> Option<&str> {
        self.read_problem.as_deref()
    }

    /// Records a failed initial read.
    pub fn read_failed(&mut self, problem: impl Into<String>) {
        self.read_problem = Some(problem.into());
    }

    /// Applies a mutation to the current document. Returns the
    /// write to send now, or `None` when a write is already in
    /// flight (the mutation rides the next write).
    pub fn apply(&mut self, mutate: impl FnOnce(&mut Settings)) -> Option<SettingsUpdateParams> {
        mutate(&mut self.current);
        self.revision += 1;
        self.queue_write()
    }

    /// Applies a JSON-path patch (`background.session_idle_minutes`,
    /// `providers.codex.model`, ...). Unknown paths land in the
    /// document's preserved extras.
    ///
    /// # Errors
    ///
    /// Returns an error naming the bad path (never a value) when
    /// the patch cannot be written.
    pub fn apply_patch(
        &mut self,
        path: &str,
        value: Value,
    ) -> Result<Option<SettingsUpdateParams>, String> {
        let mut document = serde_json::to_value(&self.current)
            .map_err(|_| format!("settings path {path} could not be written"))?;
        set_json_path(&mut document, path, value)
            .ok_or_else(|| format!("settings path {path} could not be written"))?;
        let next: Settings = serde_json::from_value(document)
            .map_err(|_| format!("settings path {path} could not be written"))?;
        self.current = next;
        self.revision += 1;
        Ok(self.queue_write())
    }

    fn queue_write(&mut self) -> Option<SettingsUpdateParams> {
        if self.in_flight.is_some() {
            self.dirty = true;
            return None;
        }
        let params = SettingsUpdateParams::from_typed(&self.current, Some(&self.confirmed));
        self.in_flight = Some(self.current.clone());
        Some(params)
    }

    /// A write landed: adopt the daemon's document. When edits
    /// queued behind it, returns the next write to send.
    pub fn write_succeeded(&mut self, saved: Settings) -> Option<SettingsUpdateParams> {
        self.confirmed = saved;
        self.in_flight = None;
        self.read_problem = None;
        if self.dirty {
            self.dirty = false;
            let params = SettingsUpdateParams::from_typed(&self.current, Some(&self.confirmed));
            self.in_flight = Some(self.current.clone());
            self.revision += 1;
            Some(params)
        } else {
            self.current = self.confirmed.clone();
            self.revision += 1;
            None
        }
    }

    /// A write failed: revert to the confirmed document and
    /// raise the save-failed toast once.
    pub fn write_failed(&mut self) {
        self.current = self.confirmed.clone();
        self.in_flight = None;
        self.dirty = false;
        self.toast_pending = true;
        self.revision += 1;
    }

    /// Takes the pending save-failed toast, if any.
    pub fn take_toast(&mut self) -> Option<(&'static str, &'static str)> {
        if self.toast_pending {
            self.toast_pending = false;
            Some((SAVE_FAILED_TOAST, SAVE_FAILED_DETAIL))
        } else {
            None
        }
    }

    /// A `settings.changed` notification: another client (or
    /// our own echo) moved the document. With no write in
    /// flight it becomes both confirmed and current; mid-flight
    /// it updates only the confirmed base so optimistic edits
    /// are not clobbered.
    pub fn settings_changed(&mut self, settings: Settings) {
        self.confirmed = settings;
        if self.in_flight.is_none() {
            self.current = self.confirmed.clone();
        }
        self.read_problem = None;
        self.revision += 1;
    }

    /// Sets the default provider for new threads.
    pub fn set_default_provider(&mut self, kind: &str) -> Option<SettingsUpdateParams> {
        self.apply(|settings| settings.default_provider = kind.to_string())
    }

    /// Sets the default permission mode.
    pub fn set_default_permission_mode(
        &mut self,
        mode: PermissionMode,
    ) -> Option<SettingsUpdateParams> {
        self.apply(|settings| settings.default_permission_mode = mode)
    }

    /// Toggles agent notifications.
    pub fn set_notifications(&mut self, state: SwitchState) -> Option<SettingsUpdateParams> {
        self.apply(|settings| settings.notifications = state.is_on())
    }

    /// Toggles worktrees for new threads.
    pub fn set_worktrees_default(&mut self, state: SwitchState) -> Option<SettingsUpdateParams> {
        self.apply(|settings| settings.worktrees_default = state.is_on())
    }

    /// Toggles automatic worktree cleanup.
    pub fn set_automatic_worktree_cleanup(
        &mut self,
        state: SwitchState,
    ) -> Option<SettingsUpdateParams> {
        self.apply(|settings| settings.automatic_worktree_cleanup = state.is_on())
    }

    /// Toggles generated thread titles.
    pub fn set_generate_titles(&mut self, state: SwitchState) -> Option<SettingsUpdateParams> {
        self.apply(|settings| settings.generate_titles = state.is_on())
    }

    /// Sets the Older threshold.
    pub fn set_older_after(&mut self, older_after: OlderAfter) -> Option<SettingsUpdateParams> {
        self.apply(|settings| settings.older_after = older_after)
    }

    /// Enables or disables a provider for new work.
    pub fn set_provider_disabled(
        &mut self,
        kind: &str,
        access: ProviderAccess,
    ) -> Option<SettingsUpdateParams> {
        self.apply(|settings| {
            settings.disabled_providers.retain(|entry| entry != kind);
            if access == ProviderAccess::Disabled {
                settings.disabled_providers.push(kind.to_string());
            }
        })
    }

    /// Replaces the background settings.
    pub fn set_background(
        &mut self,
        background: BackgroundSettings,
    ) -> Option<SettingsUpdateParams> {
        self.apply(|settings| settings.background = background)
    }

    /// Sets question-deadline enablement and cap.
    pub fn set_ask_deadlines(
        &mut self,
        state: SwitchState,
        max_seconds: u64,
    ) -> Option<SettingsUpdateParams> {
        self.apply(|settings| {
            settings.ask_deadlines.enabled = state.is_on();
            settings.ask_deadlines.max_seconds = max_seconds;
        })
    }

    /// Allows or disallows one MCP server for the Coordinator.
    pub fn set_coordinator_mcp(
        &mut self,
        kind: &str,
        server: &str,
        access: McpAccess,
    ) -> Option<SettingsUpdateParams> {
        self.apply(|settings| {
            let entry = settings
                .coordinator_mcp_servers
                .entry(kind.to_string())
                .or_default();
            entry.retain(|name| name != server);
            if access == McpAccess::Allowed {
                entry.push(server.to_string());
            }
        })
    }

    /// Sets a provider's default model.
    pub fn set_provider_model(
        &mut self,
        kind: &str,
        model: Option<String>,
    ) -> Option<SettingsUpdateParams> {
        self.apply(|settings| {
            settings
                .providers
                .entry(kind.to_string())
                .or_default()
                .model = model;
        })
    }
}

fn set_json_path(document: &mut Value, path: &str, value: Value) -> Option<()> {
    let mut segments = path.split('.').peekable();
    let mut cursor = document;
    while let Some(segment) = segments.next() {
        if segment.is_empty() {
            return None;
        }
        if segments.peek().is_none() {
            match cursor {
                Value::Object(map) => {
                    map.insert(segment.to_string(), value);
                    return Some(());
                }
                _ => return None,
            }
        }
        match cursor {
            Value::Object(map) => {
                cursor = map
                    .entry(segment.to_string())
                    .or_insert_with(|| Value::Object(Map::new()));
                if !cursor.is_object() {
                    *cursor = Value::Object(Map::new());
                }
            }
            _ => return None,
        }
    }
    None
}

/// Reads a JSON path out of a settings document.
#[must_use]
pub fn settings_value_at(settings: &Settings, path: &str) -> Option<Value> {
    let document = serde_json::to_value(settings).ok()?;
    let mut cursor = &document;
    for segment in path.split('.') {
        cursor = cursor.get(segment)?;
    }
    Some(cursor.clone())
}
