use serde::{Deserialize, Serialize};

/// Normalized preview target (tagged by `kind`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PreviewTargetInfo {
    /// Local HTML file.
    File {
        /// File path.
        path: String,
        /// Granted root.
        root: String,
        /// Inside the project.
        in_project: bool,
    },
    /// Dev server.
    Server {
        /// Server URL.
        url: String,
        /// Server port.
        port: u16,
    },
    /// External address.
    External {
        /// External URL.
        url: String,
    },
}

impl<'de> Deserialize<'de> for PreviewTargetInfo {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case")]
        enum Wire {
            File {
                path: String,
                root: String,
                in_project: bool,
            },
            Server {
                url: String,
                port: u16,
            },
            External {
                url: String,
            },
        }
        // Strict: no Unknown variant, unknown tags refuse.
        let wire = crate::decode_trimmed_tagged::<D, Wire>(deserializer, "kind", None)?
            .ok_or_else(|| serde::de::Error::custom("unknown preview target kind"))?;
        Ok(match wire {
            Wire::File {
                path,
                root,
                in_project,
            } => Self::File {
                path,
                root,
                in_project,
            },
            Wire::Server { url, port } => Self::Server { url, port },
            Wire::External { url } => Self::External { url },
        })
    }
}

impl Default for PreviewTargetInfo {
    fn default() -> Self {
        Self::External { url: String::new() }
    }
}

/// Why a preview probe failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewProbeError {
    /// Nothing listening.
    ConnectionRefused,
    /// Probe timed out.
    TimedOut,
    /// DNS failure.
    Dns,
    /// TLS failure.
    Tls,
    /// HTTP error status.
    HttpStatus,
    /// Not HTTP at all.
    NotHttp,
    /// A failure this client predates.
    Other,
}

crate::trimmed_wire_enum!(PreviewProbeError, Other {
    "connection_refused" => ConnectionRefused,
    "timed_out" => TimedOut,
    "dns" => Dns,
    "tls" => Tls,
    "http_status" => HttpStatus,
    "not_http" => NotHttp
});

/// Params of `previews.open`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PreviewOpenParams {
    /// `thread_id`.
    pub thread_id: String,
    /// `target`.
    pub target: String,
    /// `allow_folder`.
    #[serde(default)]
    pub allow_folder: bool,
    /// `proxy`.
    #[serde(default)]
    pub proxy: bool,
}

/// Folder grant a preview needs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PreviewFolderRequest {
    /// `folder`.
    #[serde(default)]
    pub folder: String,
    /// `grantable`.
    #[serde(default)]
    pub grantable: bool,
}

/// Result of `previews.open`/`previews.server.open`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PreviewOpenResult {
    /// `target`.
    #[serde(default)]
    pub target: PreviewTargetInfo,
    /// `ticket`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticket: Option<String>,
    /// `path`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// `needs_permission`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs_permission: Option<PreviewFolderRequest>,
}

/// Params of `previews.server.open`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PreviewServerOpenParams {
    /// `url`.
    pub url: String,
    /// `proxy`.
    #[serde(default)]
    pub proxy: bool,
}

/// Params of `previews.close`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PreviewCloseParams {
    /// `ticket`.
    pub ticket: String,
}

/// Params of `previews.probe`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PreviewProbeParams {
    /// `url`.
    pub url: String,
}

/// Frame-blocking header found by probe.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PreviewFrameBlock {
    /// `header`.
    #[serde(default)]
    pub header: String,
    /// `value`.
    #[serde(default)]
    pub value: String,
}

/// Result of `previews.probe`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PreviewProbeResult {
    /// `reachable`.
    #[serde(default)]
    pub reachable: bool,
    /// `status`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    /// `error`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<PreviewProbeError>,
    /// `blocked_by`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_by: Option<PreviewFrameBlock>,
    /// `title`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// `location`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
}

/// Params of `previews.servers.list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PreviewServersListParams {
    /// `thread_id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_id: Option<String>,
}

/// One detected dev server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PreviewServer {
    /// `url`.
    #[serde(default)]
    pub url: String,
    /// `port`.
    #[serde(default)]
    pub port: u16,
    /// `host`.
    #[serde(default)]
    pub host: String,
    /// `pid`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    /// `process_name`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process_name: Option<String>,
    /// `cwd`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// `title`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// `favicon`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favicon: Option<String>,
    /// `framework`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framework: Option<String>,
    /// `in_project`.
    #[serde(default)]
    pub in_project: bool,
}

/// Result of `previews.servers.list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PreviewServersListResult {
    /// `servers`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub servers: Vec<PreviewServer>,
    /// `scanned_at`.
    #[serde(default)]
    pub scanned_at: String,
    /// `method`.
    #[serde(default)]
    pub method: String,
}

/// Params of `previews.open_requested`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PreviewOpenRequestedNotification {
    /// `thread_id`.
    #[serde(default)]
    pub thread_id: String,
    /// `target`.
    #[serde(default)]
    pub target: String,
    /// `title`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// `requested_by_agent`.
    #[serde(default)]
    pub requested_by_agent: bool,
}

/// Params of `ports.forward` (origin raw string: manual/preview).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PortsForwardParams {
    /// `machine`.
    pub machine: String,
    /// `remote_port`.
    pub remote_port: u16,
    /// `local_port`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_port: Option<u16>,
    /// `https`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub https: bool,
    /// `origin`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
}

/// One port forward (certificate fields raw/omitted typed subset).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PortForward {
    /// `id`.
    #[serde(default)]
    pub id: String,
    /// `machine_id`.
    #[serde(default)]
    pub machine_id: String,
    /// `machine_name`.
    #[serde(default)]
    pub machine_name: String,
    /// `remote_port`.
    #[serde(default)]
    pub remote_port: u16,
    /// `local_port`.
    #[serde(default)]
    pub local_port: u16,
    /// `connections`.
    #[serde(default)]
    pub connections: u32,
    /// `created_at`.
    #[serde(default)]
    pub created_at: String,
    /// `rtt_ms`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rtt_ms: Option<u32>,
    /// `https_available`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub https_available: bool,
    /// `https_port`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub https_port: Option<u16>,
}

/// Result of `ports.list`/`ports.stop`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PortsListResult {
    /// `forwards`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forwards: Vec<PortForward>,
}

/// Params of `ports.stop`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PortsStopParams {
    /// `id`.
    pub id: String,
}

/// Params of `ports.keep` (renew preview forward leases).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PortsKeepParams {
    /// `ids`.
    pub ids: Vec<String>,
}

/// Result of `ports.keep`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "wire shape mirrors daemon fields"
)] // wire shape mirrors daemon
pub struct PortsKeepResult {
    /// `kept`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<String>,
}
