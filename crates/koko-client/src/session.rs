//! The shell-milestone connection sequence: resolve -> upgrade ->
//! `daemon.info` probe -> initial lists -> global event subscription.
//!
//! Mirrors the reference client's behavior: verify `protocol_version`
//! exactly, record `head_seq` from `threads.list`, subscribe with
//! `after_seq = head_seq`, await `events.ready`, heartbeat every 20s.

use std::time::Duration;

use koko_protocol::methods::{daemon, events, projects, threads};
use koko_protocol::model::{
    DaemonInfo, EventsSubscribeParams, EventsSubscribeResult, PROTOCOL_VERSION,
};
use serde_json::{Value, json};
use tokio::sync::broadcast;

use crate::discovery::{Endpoint, resolve};
use crate::error::ClientError;
use crate::transport::Transport;

/// What the shell needs after a successful connect sequence.
#[derive(Debug)]
pub struct Session {
    /// Verified daemon info.
    pub info: DaemonInfo,
    /// `projects.list` result (raw until M2 types it).
    pub projects: Value,
    /// `threads.list` result (raw until M2 types it).
    pub threads: Value,
    /// Global event subscription id.
    pub subscription_id: String,
    /// `head_seq` at subscribe time; live events continue from here.
    pub head_seq: i64,
}

/// Connects to the daemon and runs the M1 sequence.
///
/// # Errors
/// Discovery, transport, auth, and protocol-version failures surface as
/// [`ClientError`]; a version mismatch is fatal by design.
pub async fn connect_shell(
    data_dir: Option<&std::path::Path>,
) -> Result<(Transport, Session), ClientError> {
    let endpoint: Endpoint = resolve(data_dir)?;
    connect_shell_to(&endpoint).await
}

/// [`connect_shell`] against an explicit endpoint.
///
/// # Errors
/// Same failure modes as [`connect_shell`], minus discovery.
pub async fn connect_shell_to(endpoint: &Endpoint) -> Result<(Transport, Session), ClientError> {
    let transport = Transport::connect(endpoint).await?;

    let info_value = transport.call(daemon::INFO, json!({})).await?;
    let info: DaemonInfo =
        serde_json::from_value(info_value).map_err(|e| ClientError::Protocol(e.into()))?;
    if info.protocol_version != PROTOCOL_VERSION {
        return Err(ClientError::ProtocolVersion {
            expected: PROTOCOL_VERSION,
            got: info.protocol_version,
        });
    }

    let projects = transport.call(projects::LIST, json!({})).await?;
    let threads = transport.call(threads::LIST, json!({})).await?;
    let head_seq = head_seq_of(&threads);

    let sub_params = serde_json::to_value(EventsSubscribeParams {
        thread_id: None,
        after_seq: Some(head_seq),
        include_tool_output: None,
        gap_snapshot: None,
    })
    .map_err(|e| ClientError::Protocol(e.into()))?;
    let sub_value = transport.call(events::SUBSCRIBE, sub_params).await?;
    let sub: EventsSubscribeResult =
        serde_json::from_value(sub_value).map_err(|e| ClientError::Protocol(e.into()))?;
    let subscription_id = canonical_subscription_id(&sub.subscription_id)?;

    Ok((
        transport,
        Session {
            info,
            projects,
            threads,
            subscription_id,
            // Never report a head behind the list head the
            // subscribe cursor already used.
            head_seq: head_seq.max(sub.head_seq.max(0)),
        },
    ))
}

/// The subscription id to store and unsubscribe with.
/// Padding is not part of the id, and a blank one can never
/// be matched or unsubscribed: it is as unusable as an
/// undecodable reply, not a live session (the link layer
/// rejects it the same way).
fn canonical_subscription_id(raw: &str) -> Result<String, ClientError> {
    use serde::de::Error as _;
    let id = raw.trim();
    if id.is_empty() {
        return Err(ClientError::Protocol(
            koko_protocol::error::ProtocolError::Malformed(serde_json::Error::custom(
                "blank subscription_id",
            )),
        ));
    }
    Ok(id.to_string())
}

/// Subscribe cursor from a raw `threads.list` result. Seqs
/// start at 0: a malformed negative head clamps there instead
/// of becoming a negative subscribe cursor, and a head past
/// `i64::MAX` (a u64 JSON number) saturates instead of reading
/// as absent and replaying from the beginning.
fn head_seq_of(threads: &Value) -> i64 {
    threads.get("head_seq").map_or(0, |value| {
        value
            .as_i64()
            .or_else(|| value.as_u64().map(|n| i64::try_from(n).unwrap_or(i64::MAX)))
            .unwrap_or(0)
            .max(0)
    })
}

/// Runs the 20s `daemon.info` heartbeat until the transport dies.
/// The daemon sends no pings on client sockets, so liveness is ours.
pub async fn heartbeat(transport: Transport, mut stop: broadcast::Receiver<()>) {
    let mut tick = tokio::time::interval(Duration::from_secs(20));
    tick.tick().await;
    loop {
        tokio::select! {
            _ = tick.tick() => {
                if transport.call(daemon::INFO, json!({})).await.is_err() {
                    return;
                }
            }
            _ = stop.recv() => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{canonical_subscription_id, head_seq_of};
    use serde_json::json;

    #[test]
    fn subscription_id_folds_padding_and_rejects_blank() {
        // Padding is not part of the id stored for
        // unsubscribe; a blank id is not a live session.
        assert_eq!(canonical_subscription_id(" s1 ").unwrap(), "s1");
        assert_eq!(canonical_subscription_id("s1").unwrap(), "s1");
        assert!(canonical_subscription_id("").is_err());
        assert!(canonical_subscription_id("   ").is_err());
    }

    #[test]
    fn head_seq_clamps_and_saturates() {
        assert_eq!(head_seq_of(&json!({"head_seq": 41})), 41);
        assert_eq!(head_seq_of(&json!({"head_seq": -3})), 0);
        assert_eq!(head_seq_of(&json!({"head_seq": "41"})), 0);
        assert_eq!(head_seq_of(&json!({})), 0);
        // Past i64::MAX the cursor saturates; reading it as
        // absent would replay the whole event log.
        assert_eq!(head_seq_of(&json!({"head_seq": u64::MAX})), i64::MAX);
    }

    #[test]
    fn head_seq_malformed_shapes_replay_from_zero() {
        // Non-integer heads are malformed, not cursors:
        // replaying from 0 is safe, inventing a cursor
        // (rounding 41.9, saturating 1e30) would skip events.
        for value in [
            json!({"head_seq": 41.0}),
            json!({"head_seq": 41.9}),
            json!({"head_seq": 1e30}),
            json!({"head_seq": true}),
            json!({"head_seq": null}),
            json!({"head_seq": [41]}),
            json!({"head_seq": {"seq": 41}}),
            json!([41]),
            json!(null),
        ] {
            assert_eq!(head_seq_of(&value), 0, "{value}");
        }
        assert_eq!(head_seq_of(&json!({"head_seq": 0})), 0);
        assert_eq!(head_seq_of(&json!({"head_seq": i64::MAX})), i64::MAX);
    }
}
