use serde::{Deserialize, Serialize};

/// What a `terminal.activity` notification reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TerminalActivityKind {
    /// Program wrote output (throttled, byte count only).
    #[default]
    Output,
    /// A shell command finished, with exit code and duration.
    CommandFinished,
    /// The program exited on its own.
    Exited,
    /// A kind this client predates.
    Other,
}

crate::trimmed_wire_enum!(TerminalActivityKind, Other {
    "output" => Output,
    "command_finished" => CommandFinished,
    "exited" => Exited
});

/// One terminal session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalInfo {
    /// `id`.
    #[serde(default)]
    pub id: String,
    /// `thread_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// `cwd`.
    #[serde(default)]
    pub cwd: String,
    /// `cols`.
    #[serde(default)]
    pub cols: u16,
    /// `rows`.
    #[serde(default)]
    pub rows: u16,
    /// `title`.
    #[serde(default)]
    pub title: String,
    /// `alive`.
    #[serde(default)]
    pub alive: bool,
    /// `exit_code`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// `created_at`.
    #[serde(default)]
    pub created_at: String,
}

/// Params of `terminals.create`; command overrides shell (#613).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsCreateParams {
    /// `terminal_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_id: Option<String>,
    /// `thread_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// `cwd`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// `root_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_id: Option<String>,
    /// `cols`.
    #[serde(default = "super::default_cols")]
    pub cols: u16,
    /// `rows`.
    #[serde(default = "super::default_rows")]
    pub rows: u16,
    /// `command`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<Vec<String>>,
}

impl Default for TerminalsCreateParams {
    /// Matches the serde field defaults, so `..Default::default()`
    /// construction sends the same params as an empty object.
    fn default() -> Self {
        Self {
            terminal_id: None,
            thread_id: None,
            cwd: None,
            root_id: None,
            cols: super::default_cols(),
            rows: super::default_rows(),
            command: None,
        }
    }
}

/// Params of `terminals.list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsListParams {
    /// `thread_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
}

/// Result of `terminals.list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsListResult {
    /// `terminals`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub terminals: Vec<TerminalInfo>,
}

/// Params of `terminals.input` (data base64).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsInputParams {
    /// `terminal_id`.
    pub terminal_id: String,
    /// `data`.
    pub data: String,
}

/// Params of `terminals.resize`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsResizeParams {
    /// `terminal_id`.
    pub terminal_id: String,
    /// `cols`.
    pub cols: u16,
    /// `rows`.
    pub rows: u16,
}

/// Params of `terminals.close`/`unsubscribe`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsCloseParams {
    /// `terminal_id`.
    pub terminal_id: String,
}

/// Params of `terminals.subscribe` (replay scrollback).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsSubscribeParams {
    /// `terminal_id`.
    pub terminal_id: String,
    /// `replay`.
    #[serde(default = "super::default_true")]
    pub replay: bool,
}

impl Default for TerminalsSubscribeParams {
    /// Matches the serde field defaults, so `..Default::default()`
    /// construction sends the same params as an empty object.
    fn default() -> Self {
        Self {
            terminal_id: String::new(),
            replay: super::default_true(),
        }
    }
}

/// Params of `terminals.visibility`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsVisibilityParams {
    /// `visible`.
    pub visible: bool,
}

/// Result of `terminals.visibility`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsVisibilityResult {
    /// `paused`.
    #[serde(default)]
    pub paused: bool,
}

/// Params of `terminals.activity.set`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsActivitySetParams {
    /// `enabled`.
    pub enabled: bool,
}

/// One recorded command (#184/#327); `display_command` is masked when `secret_like`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct CommandHistoryEntry {
    /// `id`.
    #[serde(default)]
    pub id: i64,
    /// `terminal_id`.
    #[serde(default)]
    pub terminal_id: String,
    /// `thread_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// `project_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// `project_name`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_name: Option<String>,
    /// `cwd`.
    #[serde(default)]
    pub cwd: String,
    /// `command`.
    #[serde(default)]
    pub command: String,
    /// `display_command`.
    #[serde(default)]
    pub display_command: String,
    /// `secret_like`.
    #[serde(default)]
    pub secret_like: bool,
    /// `exit_code`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// `started_at`.
    #[serde(default)]
    pub started_at: String,
    /// `finished_at`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
}

/// Params of `terminals.history.list` (searchable history).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsHistoryListParams {
    /// `query`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// `thread_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// `project_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// `failures_only`.
    #[serde(default)]
    pub failures_only: bool,
    /// `limit`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// Result of `terminals.history.list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsHistoryListResult {
    /// `entries`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<CommandHistoryEntry>,
    /// `total`.
    #[serde(default)]
    pub total: u32,
    /// `cap`.
    #[serde(default)]
    pub cap: u32,
}

/// Result of `terminals.history.clear`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalsHistoryClearResult {
    /// `cleared`.
    #[serde(default)]
    pub cleared: u32,
}

/// Params of `terminal.output` (data base64).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalOutputNotification {
    /// `terminal_id`.
    #[serde(default)]
    pub terminal_id: String,
    /// `data`.
    #[serde(default)]
    pub data: String,
}

/// Params of `terminal.exited`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalExitedNotification {
    /// `terminal_id`.
    #[serde(default)]
    pub terminal_id: String,
    /// `exit_code`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
}

/// Params of `terminal.activity`: finish/fail notifications, never output text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct TerminalActivityNotification {
    /// `terminal_id`.
    #[serde(default)]
    pub terminal_id: String,
    /// `thread_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// `title`.
    #[serde(default)]
    pub title: String,
    /// `kind`.
    #[serde(default)]
    pub kind: TerminalActivityKind,
    /// `exit_code`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    /// `duration_ms`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    /// `output_bytes`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_bytes: Option<u64>,
}
