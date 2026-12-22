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
    home_dir(std::env::var_os("HOME"), std::env::var_os("USERPROFILE")).join(".koko")
}

/// The home directory from the environment spellings. A
/// blank or padded `HOME` is no home (it would make the data
/// dir cwd-relative or a literal-space path), and Windows
/// shells commonly leave `HOME` unset entirely, naming the
/// profile only in `USERPROFILE`.
fn home_dir(home: Option<std::ffi::OsString>, userprofile: Option<std::ffi::OsString>) -> PathBuf {
    fn usable(raw: Option<std::ffi::OsString>) -> Option<PathBuf> {
        let raw = raw?;
        match raw.to_str() {
            Some(text) => {
                let text = text.trim();
                (!text.is_empty()).then(|| PathBuf::from(text))
            }
            // A non-UTF8 home is still a home.
            None => Some(PathBuf::from(raw)),
        }
    }
    usable(home)
        .or_else(|| usable(userprofile))
        .unwrap_or_else(|| PathBuf::from("."))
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
        // A hostless spelling (`ws://`, `http:///path`) is as
        // unusable as a blank one: fall through to the files
        // instead of emitting an endpoint no socket accepts.
        let ws_url = normalize_ws_url(url);
        if !token.is_empty() && usable_authority(&ws_url) {
            return Ok(Endpoint {
                ws_url,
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
    let ws_url = match (listen, port) {
        // Normalize every listen spelling (full address or
        // bare authority): a trailing slash or a missing
        // port must not produce `ws://host:9//ws` or a
        // portless authority no socket accepts.
        (Some(listen), _) => {
            // A hostless or bad-port listen file is a
            // discovery error here, like a garbage port
            // file, not an undialable endpoint later. It
            // does not fall back to the port file: the
            // listen file outranks it, so its contents are
            // the daemon's stated address.
            let ws_url = normalize_ws_url(&listen);
            if !usable_authority(&ws_url) {
                return Err(ClientError::Discovery(format!(
                    "invalid daemon.listen in {} (is kokod running?)",
                    dir.display()
                )));
            }
            ws_url
        }
        (None, Some(port)) => {
            // A garbage port file is a discovery error here,
            // not a confusing connect failure later.
            // Digits only: `+4173` parses as a u16 but is
            // not a port spelling any daemon writes.
            let port: u16 = port
                .bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| port.parse().ok())
                .flatten()
                .filter(|port| *port != 0)
                .ok_or_else(|| {
                    ClientError::Discovery(format!(
                        "invalid daemon.port in {} (is kokod running?)",
                        dir.display()
                    ))
                })?;
            format!("ws://127.0.0.1:{port}/ws")
        }
        (None, None) => {
            return Err(ClientError::Discovery(format!(
                "no daemon.port in {} (is kokod running?)",
                dir.display()
            )));
        }
    };
    Ok(Endpoint { ws_url, token })
}

/// Whether a normalized URL names a dialable authority: a
/// non-empty host and, when a port is spelled out, a real
/// one. An authority of `:4173` or `user@:4173` carries a
/// port/userinfo but no host, and `host:abc` / `host:0` /
/// `host:65536` carry a port no socket accepts; both are as
/// unusable as a blank address.
fn usable_authority(ws_url: &str) -> bool {
    // Whitespace/control anywhere (path, query, fragment
    // included) makes the whole URL one no socket accepts;
    // checking only the authority let `host:4173/my path`
    // through to fail later as unreachable instead of
    // falling through / erroring at discovery.
    if ws_url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let Some((_, rest)) = ws_url.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    // Digits only: `+4173` parses as a u16 but is not a
    // port spelling a URI accepts.
    let valid_port = |port: &str| {
        !port.is_empty()
            && port.bytes().all(|b| b.is_ascii_digit())
            && port.parse::<u16>().is_ok_and(|port| port != 0)
    };
    if let Some(bracketed) = host.strip_prefix('[') {
        return bracketed.split_once(']').is_some_and(|(inside, after)| {
            // Bracketed authorities are IPv6 literals; junk
            // inside brackets names no host a socket accepts.
            inside.parse::<std::net::Ipv6Addr>().is_ok()
                && match after.strip_prefix(':') {
                    Some(port) => valid_port(port),
                    None => after.is_empty(),
                }
        });
    }
    if host.contains(['[', ']']) {
        return false;
    }
    match host.rsplit_once(':') {
        Some((name, port)) => !name.is_empty() && !name.contains(':') && valid_port(port),
        None => !host.is_empty(),
    }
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
        // A known scheme spelled with one slash (or none)
        // still names the scheme, not a host called "ws".
        None => match raw.split_once(':') {
            Some((scheme, rest))
                if matches!(
                    scheme.to_ascii_lowercase().as_str(),
                    "ws" | "wss" | "http" | "https"
                ) =>
            {
                (
                    match scheme.to_ascii_lowercase().as_str() {
                        "https" | "wss" => "wss",
                        _ => "ws",
                    },
                    rest.trim_start_matches('/'),
                )
            }
            _ => ("ws", raw),
        },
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
        // Bare IPv6 literal: bracket it before adding the
        // port. Multi-colon junk that is no IPv6 literal
        // stays unbracketed for usable_authority to refuse.
        _ if host.parse::<std::net::Ipv6Addr>().is_ok() => {
            format!("{userinfo}[{host}]:{DEFAULT_PORT}")
        }
        _ => authority.to_string(),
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

    #[test]
    fn normalize_path_suffix_and_fragment_edges() {
        // Only a final `/ws` segment counts: lookalike endings
        // still get the suffix appended.
        assert_eq!(normalize_ws_url("host:9/aws"), "ws://host:9/aws/ws");
        assert_eq!(normalize_ws_url("host:9/ws2"), "ws://host:9/ws2/ws");
        assert_eq!(normalize_ws_url("host:9/a/ws"), "ws://host:9/a/ws");
        // Path case is significant (the daemon route is /ws).
        assert_eq!(normalize_ws_url("host:9/WS"), "ws://host:9/WS/ws");
        // Fragments ride after the appended path like queries,
        // and a query already naming /ws changes nothing.
        assert_eq!(normalize_ws_url("host:9#frag"), "ws://host:9/ws#frag");
        assert_eq!(
            normalize_ws_url("host:9/custom?x=1#frag"),
            "ws://host:9/custom/ws?x=1#frag"
        );
        // Unknown schemes fall back to plain ws; https/wss are
        // the only secure spellings.
        assert_eq!(normalize_ws_url("ftp://host"), "ws://host:4173/ws");
        assert_eq!(normalize_ws_url("HTTPS://host"), "wss://host:4173/ws");
    }

    #[test]
    fn normalize_authority_edges() {
        // Userinfo may itself contain '@' (last one splits) and
        // a port-like colon; the host still gets its default.
        assert_eq!(
            normalize_ws_url("a@b:pass@host"),
            "ws://a@b:pass@host:4173/ws"
        );
        // Bare IPv6 with a path, and bracketed with userinfo.
        assert_eq!(normalize_ws_url("::1/custom"), "ws://[::1]:4173/custom/ws");
        assert_eq!(normalize_ws_url("user@[::1]"), "ws://user@[::1]:4173/ws");
        // An explicit non-default port is never rewritten, and
        // host case is preserved for the socket layer.
        assert_eq!(
            normalize_ws_url("EXAMPLE.Test:8443"),
            "ws://EXAMPLE.Test:8443/ws"
        );
    }
    #[test]
    fn resolve_hostless_env_url_falls_through_to_files() {
        let dir = ScratchDir::new("env-hostless");
        dir.write("daemon.token", "file-token");
        dir.write("daemon.port", "4321");
        for url in ["ws://", "http:///path", "https://?token=abc"] {
            let ep =
                resolve_with(Some(url.into()), Some("env-token".into()), Some(&dir.0)).unwrap();
            assert_eq!(ep.ws_url, "ws://127.0.0.1:4321/ws", "{url}");
            assert_eq!(ep.token, "file-token", "{url}");
        }
    }

    #[test]
    fn resolve_listen_with_scheme_is_normalized() {
        let dir = ScratchDir::new("listen-scheme");
        dir.write("daemon.token", "tok");
        dir.write("daemon.listen", "https://daemon.test");
        let ep = resolve_with(None, None, Some(&dir.0)).unwrap();
        assert_eq!(ep.ws_url, "wss://daemon.test:4173/ws");
        dir.write("daemon.listen", "ws://127.0.0.1:5000/ws");
        let ep = resolve_with(None, None, Some(&dir.0)).unwrap();
        assert_eq!(ep.ws_url, "ws://127.0.0.1:5000/ws");
    }

    #[test]
    fn resolve_garbage_port_file_errors() {
        let dir = ScratchDir::new("port-garbage");
        dir.write("daemon.token", "tok");
        for port in ["abc", "0", "65536", "-1", "41.73", "4173x"] {
            dir.write("daemon.port", port);
            let err = resolve_with(None, None, Some(&dir.0)).unwrap_err();
            assert!(
                err.to_string().contains("invalid daemon.port"),
                "{port}: {err}"
            );
        }
        // Boundary ports are accepted verbatim.
        for port in ["1", "65535"] {
            dir.write("daemon.port", port);
            let ep = resolve_with(None, None, Some(&dir.0)).unwrap();
            assert_eq!(ep.ws_url, format!("ws://127.0.0.1:{port}/ws"));
        }
    }

    #[test]
    fn resolve_listen_bare_authority_is_normalized() {
        let dir = ScratchDir::new("listen-bare");
        dir.write("daemon.token", "tok");
        // Trailing slash: no doubled `//ws`.
        dir.write("daemon.listen", "192.168.1.5:5000/");
        let ep = resolve_with(None, None, Some(&dir.0)).unwrap();
        assert_eq!(ep.ws_url, "ws://192.168.1.5:5000/ws");
        // Bare host without a port gets the default port.
        dir.write("daemon.listen", "daemon.test");
        let ep = resolve_with(None, None, Some(&dir.0)).unwrap();
        assert_eq!(ep.ws_url, "ws://daemon.test:4173/ws");
        // Bracketed IPv6 authority keeps its brackets.
        dir.write("daemon.listen", "[::1]:5000");
        let ep = resolve_with(None, None, Some(&dir.0)).unwrap();
        assert_eq!(ep.ws_url, "ws://[::1]:5000/ws");
    }

    #[test]
    fn resolve_env_url_without_host_name_falls_through() {
        let dir = ScratchDir::new("env-no-host");
        dir.write("daemon.token", "file-token");
        dir.write("daemon.port", "4321");
        // A port or userinfo alone names no host to dial.
        for url in [
            "ws://:4173",
            "ws://user@:4173",
            "ws://@/path",
            "ws://[]:4173",
        ] {
            let ep =
                resolve_with(Some(url.into()), Some("env-token".into()), Some(&dir.0)).unwrap();
            assert_eq!(ep.ws_url, "ws://127.0.0.1:4321/ws", "{url}");
            assert_eq!(ep.token, "file-token", "{url}");
        }
        // Userinfo with a real host still wins over files.
        let ep = resolve_with(
            Some("ws://user@daemon.test:5000".into()),
            Some("env-token".into()),
            Some(&dir.0),
        )
        .unwrap();
        assert_eq!(ep.ws_url, "ws://user@daemon.test:5000/ws");
        assert_eq!(ep.token, "env-token");
    }

    #[test]
    fn resolve_bad_port_env_url_falls_through_to_files() {
        let dir = ScratchDir::new("env-bad-port");
        dir.write("daemon.token", "file-token");
        dir.write("daemon.port", "4321");
        // A spelled-out port no socket accepts (non-numeric,
        // zero, out of range) or junk after a bracketed host
        // is as unusable as a hostless URL.
        for url in [
            "ws://daemon.test:abc",
            "ws://daemon.test:0",
            "ws://daemon.test:65536",
            "ws://daemon.test:-1",
            "ws://[::1]:abc",
            "ws://[::1]junk",
            "ws://daemon test:4173",
        ] {
            let ep =
                resolve_with(Some(url.into()), Some("env-token".into()), Some(&dir.0)).unwrap();
            assert_eq!(ep.ws_url, "ws://127.0.0.1:4321/ws", "{url}");
            assert_eq!(ep.token, "file-token", "{url}");
        }
        // Boundary ports in the env URL still win.
        for port in ["1", "65535"] {
            let ep = resolve_with(
                Some(format!("ws://daemon.test:{port}")),
                Some("env-token".into()),
                Some(&dir.0),
            )
            .unwrap();
            assert_eq!(ep.ws_url, format!("ws://daemon.test:{port}/ws"));
        }
    }

    #[test]
    fn resolve_garbage_listen_file_errors() {
        let dir = ScratchDir::new("listen-garbage");
        dir.write("daemon.token", "tok");
        // The listen file outranks the port file, so a
        // garbage listen address errors instead of silently
        // dialing the port file's address or an undialable
        // authority.
        dir.write("daemon.port", "4321");
        for listen in [
            ":5000",
            "ws://",
            "daemon.test:abc",
            "daemon.test:0",
            "daemon.test:65536",
            "[]:4173",
            "[::1]:abc",
        ] {
            dir.write("daemon.listen", listen);
            let err = resolve_with(None, None, Some(&dir.0)).unwrap_err();
            assert!(
                err.to_string().contains("invalid daemon.listen"),
                "{listen}: {err}"
            );
        }
        // A usable listen address still beats the port file.
        dir.write("daemon.listen", "[::1]:5000");
        let ep = resolve_with(None, None, Some(&dir.0)).unwrap();
        assert_eq!(ep.ws_url, "ws://[::1]:5000/ws");
    }

    #[test]
    fn resolve_scheme_and_bracket_junk_never_dials_garbage() {
        let dir = ScratchDir::new("env-scheme-junk");
        dir.write("daemon.token", "file-token");
        dir.write("daemon.port", "4321");
        // Multi-colon junk that is no IPv6 literal, and junk
        // inside brackets, fall through to the files.
        for url in [
            "ws://daemon.test:4173:extra",
            "daemon.test:4173:extra",
            "ws://[daemon.test]:4173",
            "ws://[::1:extra]:4173",
        ] {
            let ep =
                resolve_with(Some(url.into()), Some("env-token".into()), Some(&dir.0)).unwrap();
            assert_eq!(ep.ws_url, "ws://127.0.0.1:4321/ws", "{url}");
            assert_eq!(ep.token, "file-token", "{url}");
        }
        // A known scheme with one slash names the scheme,
        // not a host called "ws".
        for (url, expected) in [
            ("ws:/daemon.test", "ws://daemon.test:4173/ws"),
            ("ws:daemon.test:5000", "ws://daemon.test:5000/ws"),
            ("https:/daemon.test", "wss://daemon.test:4173/ws"),
        ] {
            let ep =
                resolve_with(Some(url.into()), Some("env-token".into()), Some(&dir.0)).unwrap();
            assert_eq!(ep.ws_url, expected, "{url}");
            assert_eq!(ep.token, "env-token", "{url}");
        }
        // Bare IPv6 still brackets and dials.
        let ep = resolve_with(Some("::1".into()), Some("env-token".into()), Some(&dir.0)).unwrap();
        assert_eq!(ep.ws_url, "ws://[::1]:4173/ws");
    }

    #[test]
    fn signed_port_and_spaced_path_are_not_dialable() {
        let dir = ScratchDir::new("signed-port");
        dir.write("daemon.token", "file-token");
        dir.write("daemon.port", "4321");
        // `+4173` parses as a u16 and a space in the path
        // is outside the authority; both used to win over
        // the files and fail later as unreachable.
        for url in [
            "ws://daemon.test:+4173/ws",
            "ws://daemon.test:4173/my path",
            "ws://daemon.test:4173/ws?x=a b",
        ] {
            let ep =
                resolve_with(Some(url.into()), Some("env-token".into()), Some(&dir.0)).unwrap();
            assert_eq!(ep.ws_url, "ws://127.0.0.1:4321/ws", "{url}");
            assert_eq!(ep.token, "file-token", "{url}");
        }
        // The same spellings in the listen/port files are
        // discovery errors, like other garbage.
        dir.write("daemon.listen", "daemon.test:+4173");
        let err = resolve_with(None, None, Some(&dir.0)).unwrap_err();
        assert!(err.to_string().contains("invalid daemon.listen"), "{err}");
        std::fs::remove_file(dir.0.join("daemon.listen")).unwrap();
        dir.write("daemon.port", "+4321");
        let err = resolve_with(None, None, Some(&dir.0)).unwrap_err();
        assert!(err.to_string().contains("invalid daemon.port"), "{err}");
    }

    #[test]
    fn home_dir_blank_or_unset_home_falls_to_userprofile() {
        use std::ffi::OsString;
        let os = |s: &str| Some(OsString::from(s));
        assert_eq!(
            home_dir(os("/home/grope"), os("C:\\Users\\grope")),
            PathBuf::from("/home/grope")
        );
        // Padding is not part of the path.
        assert_eq!(
            home_dir(os("  /home/grope  "), None),
            PathBuf::from("/home/grope")
        );
        // Blank/unset HOME (the common Windows spelling)
        // names the profile instead of a cwd-relative dir.
        for home in [None, os(""), os("   ")] {
            assert_eq!(
                home_dir(home, os("C:\\Users\\grope")),
                PathBuf::from("C:\\Users\\grope")
            );
        }
        // Nothing usable anywhere: the cwd fallback stays.
        assert_eq!(home_dir(None, None), PathBuf::from("."));
        assert_eq!(home_dir(os(""), os("  ")), PathBuf::from("."));
    }
}
