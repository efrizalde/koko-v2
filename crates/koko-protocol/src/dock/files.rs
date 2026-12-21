use serde::{Deserialize, Serialize};

/// Directory entry kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FileEntryKind {
    /// Regular file.
    #[default]
    File,
    /// Directory.
    Directory,
    /// Anything else.
    Other,
}

crate::trimmed_wire_enum!(FileEntryKind, Other {
    "file" => File,
    "directory" => Directory
});

/// One directory entry for the file explorer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct FileEntry {
    /// `name`.
    #[serde(default)]
    pub name: String,
    /// `path`.
    #[serde(default)]
    pub path: String,
    /// `kind`.
    #[serde(default)]
    pub kind: FileEntryKind,
    /// `size`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
}

/// Params of `files.list` (empty path = root).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct FilesListParams {
    /// `project_id`.
    pub project_id: String,
    /// `path`.
    #[serde(default)]
    pub path: String,
    /// `thread_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
    /// `root_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_id: Option<String>,
}

/// Result of `files.list`: directories first, then files by name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct FilesListResult {
    /// `entries`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<FileEntry>,
}

/// Params of `files.read`; `if_version/encoding` per main (legacy decode #1006).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct FilesReadParams {
    /// `project_id`.
    pub project_id: String,
    /// `path`.
    pub path: String,
    /// `max_bytes`.
    #[serde(default = "super::default_read_max")]
    pub max_bytes: u64,
    /// `if_version`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub if_version: Option<String>,
    /// `root_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_id: Option<String>,
    /// `encoding`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
}

impl Default for FilesReadParams {
    /// Matches the serde field defaults, so `..Default::default()`
    /// construction sends the same params as an empty object.
    fn default() -> Self {
        Self {
            project_id: String::new(),
            path: String::new(),
            max_bytes: super::default_read_max(),
            if_version: None,
            root_id: None,
            encoding: None,
        }
    }
}

/// Result of `files.read`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct FilesReadResult {
    /// `content`.
    #[serde(default)]
    pub content: String,
    /// `encoding`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
    /// `truncated`.
    #[serde(default)]
    pub truncated: bool,
    /// `binary`.
    #[serde(default)]
    pub binary: bool,
    /// `size`.
    #[serde(default)]
    pub size: u64,
    /// `version`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// `unchanged`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unchanged: bool,
    /// `read_only`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read_only: bool,
}

/// Params of `files.write` (autosave #360 sends `expected_version+encoding`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct FilesWriteParams {
    /// `project_id`.
    pub project_id: String,
    /// `path`.
    pub path: String,
    /// `content`.
    pub content: String,
    /// `expected_version`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_version: Option<String>,
    /// `root_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_id: Option<String>,
    /// `encoding`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
    /// `convert_to_utf8`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub convert_to_utf8: bool,
}

/// Result of `files.write`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct FilesWriteResult {
    /// `version`.
    #[serde(default)]
    pub version: String,
    /// `size`.
    #[serde(default)]
    pub size: u64,
}

/// Params of `threads.files.read`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct ThreadFileReadParams {
    /// `thread_id`.
    pub thread_id: String,
    /// `path`.
    pub path: String,
    /// `max_bytes`.
    #[serde(default = "super::default_read_max")]
    pub max_bytes: u64,
    /// `if_version`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub if_version: Option<String>,
    /// `encoding`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
}

impl Default for ThreadFileReadParams {
    /// Matches the serde field defaults, so `..Default::default()`
    /// construction sends the same params as an empty object.
    fn default() -> Self {
        Self {
            thread_id: String::new(),
            path: String::new(),
            max_bytes: super::default_read_max(),
            if_version: None,
            encoding: None,
        }
    }
}

/// Params of `threads.files.write`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct ThreadFileWriteParams {
    /// `thread_id`.
    pub thread_id: String,
    /// `path`.
    pub path: String,
    /// `content`.
    pub content: String,
    /// `expected_version`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_version: Option<String>,
    /// `encoding`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
    /// `convert_to_utf8`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub convert_to_utf8: bool,
}

/// Params of `files.send` (dest raw: outbox shape).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct FilesSendParams {
    /// `project_id`.
    pub project_id: String,
    /// `path`.
    pub path: String,
    /// `machine`.
    pub machine: String,
    /// `dest`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dest: Option<serde_json::Value>,
}

/// Result of `files.send` (item raw).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct FilesSendResult {
    /// `item`.
    #[serde(default)]
    pub item: serde_json::Value,
    /// `files`.
    #[serde(default)]
    pub files: u32,
    /// `bytes`.
    #[serde(default)]
    pub bytes: u64,
    /// `skipped`.
    #[serde(default)]
    pub skipped: u32,
}
