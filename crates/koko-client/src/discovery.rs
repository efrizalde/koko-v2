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
    resolve_with(
        std::env::var("KOKO_URL").ok(),
        std::env::var("KOKO_TOKEN").ok(),
        data_dir,
    )
}

fn resolve_with(
    env_url: Option<String>,
    env_token: Option<String>,
    data_dir: Option<&Path>,
) -> Result<Endpoint, ClientError> {
    // Both overrides must be present and non-empty: a lone or
    // blank exported variable falls through to the data dir
    // instead of producing an unauthenticated endpoint.
    if let (Some(url), Some(token)) = (env_url, env_token) {
        let (url, token) = (url.trim(), token.trim());
        if !url.is_empty() && !token.is_empty() {
            return Ok(Endpoint {
                ws_url: normalize_ws_url(url),
                token: token.to_string(),
            });
        }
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
    let raw = raw.trim();
    if raw.is_empty() {
        return String::new();
    }
    let (scheme, rest) = match raw.split_once("://") {
        Some((scheme, rest)) => (
            match scheme.to_ascii_lowercase().as_str() {
                "https" | "wss" => "wss",
                _ => "ws",
            },
            rest,
        ),
        None => ("ws", raw),
    };
    // Keep any query/fragment after the `/ws` path we append.
    let (authority_path, suffix) = match rest.find(['?', '#']) {
        Some(at) => rest.split_at(at),
        None => (rest, ""),
    };
    let (authority, path) = match authority_path.split_once('/') {
        Some((authority, path)) => (authority, format!("/{path}")),
        None => (authority_path, String::new()),
    };
    let authority = with_default_port(authority);
    let path = path.trim_end_matches('/');
    let path = if path.ends_with("/ws") {
        path.to_string()
    } else {
        format!("{path}/ws")
    };
    format!("{scheme}://{authority}{path}{suffix}")
}

/// Adds [`DEFAULT_PORT`] when the authority carries no port.
/// Handles userinfo and IPv6 literals (bracketed or bare).
fn with_default_port(authority: &str) -> String {
    let (userinfo, host) = match authority.rsplit_once('@') {
        Some((userinfo, host)) => (format!("{userinfo}@"), host),
        None => (String::new(), authority),
    };
    if host.is_empty() {
        return authority.to_string();
    }
    if let Some(rest) = host.strip_prefix('[') {
        // `[::1]` needs a port; `[::1]:4173` already has one.
        // A trailing colon with no port (`[::1]:`) is no port.
        return match rest.split_once(']') {
            Some((_, "")) => format!("{userinfo}{host}:{DEFAULT_PORT}"),
            Some((_, ":")) => format!("{userinfo}{host}{DEFAULT_PORT}"),
            _ => authority.to_string(),
        };
    }
    match host.matches(':').count() {
        0 => format!("{userinfo}{host}:{DEFAULT_PORT}"),
        // `host:` carries an empty port: fill the default
        // instead of emitting an authority no socket accepts.
        1 if host.ends_with(':') => format!("{userinfo}{host}{DEFAULT_PORT}"),
        1 => authority.to_string(),
        // Bare IPv6 literal: bracket it before adding the port.
        _ => format!("{userinfo}[{host}]:{DEFAULT_PORT}"),
    }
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
    #[test]
    fn normalize_trailing_slashes_and_case() {
        // `/ws/` must not become `/ws/ws`; scheme case folds.
        assert_eq!(normalize_ws_url("host:9/ws/"), "ws://host:9/ws");
        assert_eq!(normalize_ws_url("host:9///"), "ws://host:9/ws");
        assert_eq!(normalize_ws_url("HTTP://host"), "ws://host:4173/ws");
        assert_eq!(normalize_ws_url("WSS://host/ws"), "wss://host:4173/ws");
        assert_eq!(normalize_ws_url("  host  "), "ws://host:4173/ws");
        assert_eq!(normalize_ws_url(""), "");
        assert_eq!(normalize_ws_url("   "), "");
    }

    #[test]
    fn normalize_ipv6_and_userinfo_authorities() {
        assert_eq!(normalize_ws_url("[::1]"), "ws://[::1]:4173/ws");
        assert_eq!(normalize_ws_url("[::1]:9/ws"), "ws://[::1]:9/ws");
        assert_eq!(normalize_ws_url("::1"), "ws://[::1]:4173/ws");
        assert_eq!(
            normalize_ws_url("user:pass@host"),
            "ws://user:pass@host:4173/ws"
        );
        assert_eq!(normalize_ws_url("user@host:9"), "ws://user@host:9/ws");
        // An empty port is no port: the default fills in
        // rather than leaving an unusable `host:/ws`.
        assert_eq!(normalize_ws_url("host:"), "ws://host:4173/ws");
        assert_eq!(normalize_ws_url("[::1]:"), "ws://[::1]:4173/ws");
        assert_eq!(normalize_ws_url("user@host:/ws"), "ws://user@host:4173/ws");
    }

    #[test]
    fn normalize_keeps_path_and_query() {
        assert_eq!(normalize_ws_url("host:9/custom"), "ws://host:9/custom/ws");
        assert_eq!(
            normalize_ws_url("host:9?token=abc"),
            "ws://host:9/ws?token=abc"
        );
        assert_eq!(
            normalize_ws_url("host/ws?token=abc"),
            "ws://host:4173/ws?token=abc"
        );
    }

    /// Unique scratch data dir, removed on drop.
    struct ScratchDir(PathBuf);

    impl ScratchDir {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("koko-discovery-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn write(&self, name: &str, contents: &str) {
            std::fs::write(self.0.join(name), contents).unwrap();
        }
    }

    impl Drop for ScratchDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn resolve_env_pair_wins_and_trims() {
        let dir = ScratchDir::new("env-wins");
        dir.write("daemon.token", "file-token");
        dir.write("daemon.port", "9999");
        let ep = resolve_with(
            Some(" https://example.test ".into()),
            Some(" env-token ".into()),
            Some(&dir.0),
        )
        .unwrap();
        assert_eq!(ep.ws_url, "wss://example.test:4173/ws");
        assert_eq!(ep.token, "env-token");
    }

    #[test]
    fn resolve_partial_or_blank_env_falls_through_to_files() {
        let dir = ScratchDir::new("env-partial");
        dir.write("daemon.token", " file-token\n");
        dir.write("daemon.port", " 4321\n");
        for (url, token) in [
            (Some("host:1".into()), None),
            (None, Some("tok".into())),
            (Some("  ".into()), Some("tok".into())),
            (Some("host:1".into()), Some(String::new())),
        ] {
            let ep = resolve_with(url, token, Some(&dir.0)).unwrap();
            assert_eq!(ep.ws_url, "ws://127.0.0.1:4321/ws");
            assert_eq!(ep.token, "file-token");
        }
    }

    #[test]
    fn resolve_listen_file_beats_port_file() {
        let dir = ScratchDir::new("listen");
        dir.write("daemon.token", "tok");
        dir.write("daemon.listen", "192.168.1.5:5000\n");
        dir.write("daemon.port", "4321");
        let ep = resolve_with(None, None, Some(&dir.0)).unwrap();
        assert_eq!(ep.ws_url, "ws://192.168.1.5:5000/ws");
        // A blank listen file is ignored, not an empty authority.
        dir.write("daemon.listen", "  \n");
        let ep = resolve_with(None, None, Some(&dir.0)).unwrap();
        assert_eq!(ep.ws_url, "ws://127.0.0.1:4321/ws");
    }

    #[test]
    fn resolve_missing_or_blank_files_error() {
        let dir = ScratchDir::new("missing");
        let err = resolve_with(None, None, Some(&dir.0)).unwrap_err();
        assert!(err.to_string().contains("no daemon.token"), "{err}");
        // Blank token file counts as missing.
        dir.write("daemon.token", " \n");
        dir.write("daemon.port", "4321");
        let err = resolve_with(None, None, Some(&dir.0)).unwrap_err();
        assert!(err.to_string().contains("no daemon.token"), "{err}");
        // Token without port/listen: named dir never falls back.
        dir.write("daemon.token", "tok");
        std::fs::remove_file(dir.0.join("daemon.port")).unwrap();
        let err = resolve_with(None, None, Some(&dir.0)).unwrap_err();
        assert!(err.to_string().contains("no daemon.port"), "{err}");
    }
}
