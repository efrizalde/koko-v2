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
    // Seqs start at 0: a malformed negative head clamps there
    // instead of becoming a negative subscribe cursor.
    let head_seq = threads
        .get("head_seq")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        .max(0);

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

    Ok((
        transport,
        Session {
            info,
            projects,
            threads,
            subscription_id: sub.subscription_id,
            head_seq: sub.head_seq.max(0),
        },
    ))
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
