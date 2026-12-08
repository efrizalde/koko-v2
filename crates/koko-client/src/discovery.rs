//! Endpoint + credential resolution.
//!
//! Order (matching the reference client): explicit config, then
//! `KOKO_URL`/`KOKO_TOKEN`, then the local data dir files
//! (`daemon.port`/`daemon.listen`/`daemon.token`). A named data dir
//! without a port file is an error, never a silent fallback.

use std::path::{Path, PathBuf};

use crate::error::ClientError;

/// Default daemon port.
pub const DEFAULT_PORT: u16 = 4173;

/// A resolved daemon endpoint + credential.
#[derive(Debug, Clone)]
pub struct Endpoint {
    /// WebSocket URL, e.g. `ws://127.0.0.1:4173/ws`.
    pub ws_url: String,
    /// Bearer token (bootstrap or paired-device token).
    pub token: String,
}

/// The default data dir: `~/.koko` on every OS.
pub fn default_data_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from);
    home.join(".koko")
}

fn read_trimmed(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Resolves the endpoint from env overrides, else the data dir files.
///
/// # Errors
/// [`ClientError::Discovery`] when no token is available or a named data
/// dir has no port file.
pub fn resolve(data_dir: Option<&Path>) -> Result<Endpoint, ClientError> {
    if let (Ok(url), Ok(token)) = (std::env::var("KOKO_URL"), std::env::var("KOKO_TOKEN")) {
        return Ok(Endpoint {
            ws_url: normalize_ws_url(&url),
            token,
        });
    }
    let dir = data_dir.map_or_else(default_data_dir, Path::to_path_buf);
    let token = read_trimmed(&dir.join("daemon.token")).ok_or_else(|| {
        ClientError::Discovery(format!(
            "no daemon.token in {} (is kokod running?)",
            dir.display()
        ))
    })?;
    let listen = read_trimmed(&dir.join("daemon.listen"));
    let port = read_trimmed(&dir.join("daemon.port"));
    let authority = match (listen, port) {
        (Some(listen), _) => listen,
        (None, Some(port)) => format!("127.0.0.1:{port}"),
        (None, None) => {
            return Err(ClientError::Discovery(format!(
                "no daemon.port in {} (is kokod running?)",
                dir.display()
            )));
        }
    };
    Ok(Endpoint {
        ws_url: format!("ws://{authority}/ws"),
        token,
    })
}

/// Normalizes a user-supplied daemon address to a `/ws` WebSocket URL:
/// http->ws, https->wss, default port for bare hosts, `/ws` suffix.
pub fn normalize_ws_url(raw: &str) -> String {
    let mut url = raw.trim().to_string();
    if let Some(rest) = url.strip_prefix("http://") {
        url = format!("ws://{rest}");
    } else if let Some(rest) = url.strip_prefix("https://") {
        url = format!("wss://{rest}");
    } else if !url.starts_with("ws://") && !url.starts_with("wss://") {
        url = format!("ws://{url}");
    }
    // Bare host without port: add the default daemon port.
    let after_scheme = url.split("://").nth(1).unwrap_or("");
    let host_part = after_scheme.split('/').next().unwrap_or("");
    if !host_part.contains(':') {
        url = url.replacen(host_part, &format!("{host_part}:{DEFAULT_PORT}"), 1);
    }
    if !url.ends_with("/ws") {
        url = format!("{}/ws", url.trim_end_matches('/'));
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_addresses() {
        assert_eq!(normalize_ws_url("127.0.0.1:4174"), "ws://127.0.0.1:4174/ws");
        assert_eq!(normalize_ws_url("http://host:4173"), "ws://host:4173/ws");
        assert_eq!(normalize_ws_url("https://host"), "wss://host:4173/ws");
        assert_eq!(normalize_ws_url("ws://host:9/ws"), "ws://host:9/ws");
    }
}
