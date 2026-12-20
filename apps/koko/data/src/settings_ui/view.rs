//! Settings row/section/tab/toast/state-view descriptors the Contract renders.
//! Split from `settings_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::{Value, flag, is_shared_field, num, text};

/// One choice in a select/segmented row.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettingsOption {
    /// Wire value the pick sends.
    pub value: String,
    /// Display label.
    pub label: String,
    /// Secondary text (hint, machines, state).
    pub detail: String,
    /// The option cannot be picked.
    pub disabled: bool,
}

impl SettingsOption {
    /// A plain option.
    #[must_use]
    pub fn new(value: &str, label: &str) -> Self {
        Self {
            value: value.to_string(),
            label: label.to_string(),
            detail: String::new(),
            disabled: false,
        }
    }

    /// The Contract record (field order is the shape order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.value),
            text(&self.label),
            text(&self.detail),
            flag(self.disabled),
        ])
    }
}

/// One settings row: a titled control with verbatim copy.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettingsRow {
    /// Stable row id (unique within the page).
    pub id: String,
    /// Reference test id.
    pub test_id: String,
    /// Row title.
    pub title: String,
    /// Description under the title.
    pub description: String,
    /// Control kind: `switch`, `select`, `segmented`, `number`,
    /// `slider`, `text`, `button`, `note`, `link`, `cards`,
    /// `account`, `agent`, `machine`, `device`, `folder`,
    /// `worktree`, `integration`, `skill`, `plugin`, `check`.
    pub control: String,
    /// Current value (select/text/button label).
    pub value: String,
    /// Display label for the current value (option label for
    /// select rows; falls back to `value`).
    pub value_label: String,
    /// Numeric value (number/slider rows).
    pub number: f64,
    /// Switch state.
    pub flag: bool,
    /// Choices for select/segmented/cards rows.
    pub options: Vec<SettingsOption>,
    /// The control is disabled.
    pub disabled: bool,
    /// Status line under the description.
    pub status: String,
    /// Settings path this row edits ("" for local/action rows).
    pub path: String,
    /// Shared-field path for the Mixed mark ("" when not shared).
    pub shared_path: String,
    /// Machines disagree on the shared field.
    pub mixed: bool,
    /// `Waiting for {machines}` while a share is queued.
    pub mixed_waiting: String,
    /// Per-machine lines for the Mixed menu (newline-joined).
    pub mixed_lines: String,
    /// `Use … on all machines` choices (value = item index).
    pub mixed_items: Vec<SettingsOption>,
    /// Mutation the control fires.
    pub action: String,
    /// First mutation argument (path, id, kind, …).
    pub action_arg: String,
    /// Slider/number minimum.
    pub min: f64,
    /// Slider/number maximum.
    pub max: f64,
    /// Slider/number step.
    pub step: f64,
    /// Unit suffix (`min`, `agents`, `%`).
    pub unit: String,
    /// Destructive styling.
    pub danger: bool,
    /// Monospace value (paths, versions).
    pub mono: bool,
}

impl SettingsRow {
    /// A row with the given identity and control.
    #[must_use]
    pub fn new(id: &str, test_id: &str, title: &str, control: &str) -> Self {
        Self {
            id: id.to_string(),
            test_id: test_id.to_string(),
            title: title.to_string(),
            control: control.to_string(),
            ..Self::default()
        }
    }

    /// Sets the description.
    #[must_use]
    pub fn desc(mut self, description: &str) -> Self {
        self.description = description.to_string();
        self
    }

    /// Sets the settings path (and shared mark when shared).
    #[must_use]
    pub fn at_path(mut self, path: &str) -> Self {
        self.path = path.to_string();
        // Clear any stale mark: rebinding to a local path must
        // not keep fanning the edit out to other machines.
        self.shared_path = if is_shared_field(path) {
            path.to_string()
        } else {
            String::new()
        };
        self.action = "settingsEdit".to_string();
        self.action_arg = path.to_string();
        self
    }

    /// Sets the mutation the control fires.
    #[must_use]
    pub fn fires(mut self, action: &str, arg: &str) -> Self {
        self.action = action.to_string();
        self.action_arg = arg.to_string();
        self
    }

    /// The Contract record (field order is the shape order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.test_id),
            text(&self.title),
            text(&self.description),
            text(&self.control),
            text(&self.value),
            text(&self.value_label),
            num(self.number),
            flag(self.flag),
            Value::list(self.options.iter().map(SettingsOption::to_value).collect()),
            flag(self.disabled),
            text(&self.status),
            text(&self.path),
            text(&self.shared_path),
            flag(self.mixed),
            text(&self.mixed_waiting),
            text(&self.mixed_lines),
            Value::list(
                self.mixed_items
                    .iter()
                    .map(SettingsOption::to_value)
                    .collect(),
            ),
            text(&self.action),
            text(&self.action_arg),
            num(self.min),
            num(self.max),
            num(self.step),
            text(&self.unit),
            flag(self.danger),
            flag(self.mono),
        ])
    }
}

/// One settings section: a heading plus its card of rows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettingsSection {
    /// Section anchor id (`compaction`, `acp-agents`, …).
    pub id: String,
    /// Section heading.
    pub title: String,
    /// Accessory label beside the heading.
    pub accessory: String,
    /// Accessory test id.
    pub accessory_test_id: String,
    /// Accessory mutation.
    pub accessory_action: String,
    /// Rows in display order.
    pub rows: Vec<SettingsRow>,
}

impl SettingsSection {
    /// A section with rows.
    #[must_use]
    pub fn new(id: &str, title: &str, rows: Vec<SettingsRow>) -> Self {
        Self {
            id: id.to_string(),
            title: title.to_string(),
            rows,
            ..Self::default()
        }
    }

    /// The Contract record (field order is the shape order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.title),
            text(&self.accessory),
            text(&self.accessory_test_id),
            text(&self.accessory_action),
            Value::list(self.rows.iter().map(SettingsRow::to_value).collect()),
        ])
    }
}

/// Rail glyph for a settings tab (platform symbol source).
pub(super) fn tab_icon(id: &str) -> &'static str {
    match id {
        "general" => "symbol:settings",
        "appearance" => "symbol:moon",
        "notifications" => "symbol:notifications",
        "agents" => "symbol:sparkles",
        "accounts" => "symbol:people",
        "integrations" => "symbol:link",
        "skills" => "symbol:book",
        "plugins" => "symbol:adjust",
        "projects" => "symbol:document",
        "computer" => "symbol:open-app",
        "machines" => "symbol:globe",
        "devices" => "symbol:smartphone",
        "background" => "symbol:timer",
        "storage" => "symbol:package",
        "about" => "symbol:info",
        _ => "symbol:circle",
    }
}

/// One rail tab row.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettingsTabRow {
    /// Tab id (`general`, …).
    pub id: String,
    /// Rail title.
    pub title: String,
    /// Page subtitle ("" for Accounts).
    pub subtitle: String,
    /// Rail group heading.
    pub group: String,
    /// The open tab.
    pub selected: bool,
    /// Header action beside the page title (`Add account`).
    pub header_action: String,
    /// Rail glyph (platform symbol name).
    pub icon: String,
}

impl SettingsTabRow {
    /// The Contract record (field order is the shape order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            text(&self.id),
            text(&self.title),
            text(&self.subtitle),
            text(&self.group),
            flag(self.selected),
            text(&self.header_action),
            text(&self.icon),
        ])
    }
}

/// One settings toast.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsToast {
    /// Stable id (`settings-save`, …).
    pub id: String,
    /// Toast title.
    pub title: String,
    /// Toast description.
    pub detail: String,
}

impl SettingsToast {
    /// The Contract record (field order is the shape order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![text(&self.id), text(&self.title), text(&self.detail)])
    }
}

/// The settings page state the Contract renders.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettingsStateView {
    /// The page is open.
    pub open: bool,
    /// Open tab id.
    pub tab_id: String,
    /// Page heading.
    pub title: String,
    /// Page subtitle.
    pub subtitle: String,
    /// Header action (`Add account` on Accounts).
    pub header_action: String,
    /// Rail back label.
    pub back_label: String,
    /// Rail search text.
    pub search: String,
    /// Rail search placeholder.
    pub search_placeholder: String,
    /// Fruitless-search line ("" when tabs match).
    pub no_match: String,
    /// Clear-search label.
    pub clear_search_label: String,
    /// The document is still reading.
    pub loading: bool,
    /// Read-failure line ("" when loaded).
    pub problem: String,
    /// Retry label for the read failure.
    pub retry_label: String,
    /// A settings write is in flight.
    pub write_in_flight: bool,
    /// Section anchor to scroll to ("" for none).
    pub anchor: String,
    /// Environment name in the rail footer.
    pub env_name: String,
    /// The daemon link is live.
    pub env_connected: bool,
    /// Appearance save problem (red label), when any.
    pub appearance_problem: String,
    /// Add-account dialog is open.
    pub add_account_open: bool,
    /// Pairing dialog is open.
    pub pairing_open: bool,
    /// Pairing code to show ("" before create).
    pub pairing_code: String,
    /// Pairing expiry hint.
    pub pairing_expiry_hint: String,
    /// Pairing connection address field.
    pub pairing_address: String,
    /// Pairing role (`viewer`/`agent`/`operator`/`admin`).
    pub pairing_role: String,
    /// Elevated-role approval switch.
    pub pairing_elevated: bool,
    /// Pairing create is disabled (elevated without approval).
    pub pairing_create_disabled: bool,
    /// Pairing problem line.
    pub pairing_problem: String,
    /// Remove-account confirm is open.
    pub remove_account_open: bool,
    /// ACP install confirm registry id ("" closed).
    pub acp_install_confirm: String,
    /// ACP remove confirm instance ("" closed).
    pub acp_remove_confirm: String,
    /// Add-account picked provider kind.
    pub add_account_kind: String,
    /// Add-account provider kinds offered.
    pub add_account_providers: Vec<String>,
    /// Add-account name field.
    pub add_account_name: String,
    /// Add-account folder field.
    pub add_account_folder: String,
    /// Add-account advanced disclosure.
    pub add_account_advanced: bool,
    /// Add-account sign-in mode.
    pub add_account_mode: String,
    /// Add-account login phase.
    pub add_account_phase: String,
    /// Add-account browser URL.
    pub add_account_url: String,
    /// Why the sign-in page is not linked (remote loopback
    /// return; "" when the page can be offered).
    pub add_account_login_note: String,
    /// Add-account device/paste code.
    pub add_account_user_code: String,
    /// Add-account paste-code field.
    pub add_account_paste_code: String,
    /// Add-account problem line.
    pub add_account_problem: String,
    /// Add-account make-default switch.
    pub add_account_make_default: bool,
    /// The account confirm is a sign-out (else a removal).
    pub remove_account_sign_out: bool,
}

impl SettingsStateView {
    /// The Contract record (field order is the shape order).
    #[must_use]
    pub fn to_value(&self) -> Value {
        Value::record(vec![
            flag(self.open),
            text(&self.tab_id),
            text(&self.title),
            text(&self.subtitle),
            text(&self.header_action),
            text(&self.back_label),
            text(&self.search),
            text(&self.search_placeholder),
            text(&self.no_match),
            text(&self.clear_search_label),
            flag(self.loading),
            text(&self.problem),
            text(&self.retry_label),
            flag(self.write_in_flight),
            text(&self.anchor),
            text(&self.env_name),
            flag(self.env_connected),
            text(&self.appearance_problem),
            flag(self.add_account_open),
            flag(self.pairing_open),
            text(&self.pairing_code),
            text(&self.pairing_expiry_hint),
            text(&self.pairing_address),
            text(&self.pairing_role),
            flag(self.pairing_elevated),
            flag(self.pairing_create_disabled),
            text(&self.pairing_problem),
            flag(self.remove_account_open),
            text(&self.acp_install_confirm),
            text(&self.acp_remove_confirm),
            text(&self.add_account_kind),
            Value::list(
                self.add_account_providers
                    .iter()
                    .map(|kind| text(kind))
                    .collect(),
            ),
            text(&self.add_account_name),
            text(&self.add_account_folder),
            flag(self.add_account_advanced),
            text(&self.add_account_mode),
            text(&self.add_account_phase),
            text(&self.add_account_url),
            text(&self.add_account_login_note),
            text(&self.add_account_user_code),
            text(&self.add_account_paste_code),
            text(&self.add_account_problem),
            flag(self.add_account_make_default),
            flag(self.remove_account_sign_out),
        ])
    }
}
