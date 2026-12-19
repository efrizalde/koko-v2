//! WebSocket transport: one socket, request/response correlation,
//! notification fan-out, heartbeat.
//!
//! Auth happens at the WS upgrade (`Authorization: Bearer`), per the
//! protocol. There is no RPC hello; the session layer probes
//! `daemon.info` right after connect.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use koko_protocol::envelope::{Inbound, Notification, Request, RequestId, Response};
use koko_protocol::error::check_frame_size;
use serde_json::Value;
use tokio::sync::{Mutex, broadcast, oneshot};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::header::AUTHORIZATION;

use crate::discovery::Endpoint;
use crate::error::ClientError;

type Pending = Arc<Mutex<HashMap<i64, oneshot::Sender<Result<Value, ClientError>>>>>;

/// A live daemon connection. Cheap to clone; all clones share the socket.
#[derive(Clone)]
pub struct Transport {
    out: tokio::sync::mpsc::Sender<String>,
    pending: Pending,
    next_id: Arc<AtomicI64>,
    notifications: broadcast::Sender<Notification>,
}

impl Transport {
    /// Connects and authenticates at the WS upgrade.
    ///
    /// # Errors
    /// [`ClientError::Unreachable`] when the socket cannot be opened,
    /// [`ClientError::AuthFailed`] on a 401 upgrade rejection.
    pub async fn connect(endpoint: &Endpoint) -> Result<Self, ClientError> {
        let mut request = endpoint
            .ws_url
            .as_str()
            .into_client_request()
            .map_err(|e| ClientError::Unreachable {
                endpoint: endpoint.ws_url.clone(),
                source: std::io::Error::new(std::io::ErrorKind::InvalidInput, e.to_string()),
            })?;
        request.headers_mut().insert(
            AUTHORIZATION,
            format!("Bearer {}", endpoint.token).parse().map_err(|_| {
                ClientError::AuthFailed("token is not a valid header value".to_string())
            })?,
        );
        let (ws, _response) = tokio_tungstenite::connect_async(request)
            .await
            .map_err(|e| {
                if e.to_string().contains("401") {
                    ClientError::AuthFailed("daemon rejected the credential (401)".to_string())
                } else {
                    ClientError::Unreachable {
                        endpoint: endpoint.ws_url.clone(),
                        source: std::io::Error::new(
                            std::io::ErrorKind::ConnectionRefused,
                            e.to_string(),
                        ),
                    }
                }
            })?;

        let (mut write, mut read) = ws.split();
        let (out_tx, mut out_rx) = tokio::sync::mpsc::channel::<String>(64);
        let (notif_tx, _) = broadcast::channel::<Notification>(1024);
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));

        // Writer task.
        tokio::spawn(async move {
            while let Some(frame) = out_rx.recv().await {
                if write.send(Message::Text(frame.into())).await.is_err() {
                    break;
                }
            }
        });

        // Reader task: correlate responses, fan out notifications.
        let pending_reader = pending.clone();
        let notif_reader = notif_tx.clone();
        tokio::spawn(async move {
            while let Some(msg) = read.next().await {
                let Ok(Message::Text(text)) = msg else {
                    if msg.is_err() {
                        break;
                    }
                    continue;
                };
                if check_frame_size(text.as_bytes()).is_err() {
                    break;
                }
                match serde_json::from_str::<Inbound>(&text) {
                    Ok(Inbound::Response(resp)) => {
                        resolve(&pending_reader, resp).await;
                    }
                    Ok(Inbound::Notification(notif)) => {
                        if notif_reader.send(notif).is_err() {
                            break;
                        }
                    }
                    Err(_) => {
                        // Unparseable frames are ignored; the heartbeat
                        // detects a wedged peer.
                    }
                }
            }
            // Socket closed: fail everything in flight.
            let mut map = pending_reader.lock().await;
            for (_, tx) in map.drain() {
                // Receiver may already be gone; nothing to fail then.
                drop(tx.send(Err(ClientError::ConnectionLost)));
            }
        });

        Ok(Self {
            out: out_tx,
            pending,
            next_id: Arc::new(AtomicI64::new(1)),
            notifications: notif_tx,
        })
    }

    /// Subscribes to daemon notifications (events, `events.ready`, ...).
    pub fn notifications(&self) -> broadcast::Receiver<Notification> {
        self.notifications.subscribe()
    }

    /// Issues one RPC call and awaits its result.
    ///
    /// # Errors
    /// [`ClientError::Rpc`] for daemon errors, [`ClientError::ConnectionLost`]
    /// when the socket drops mid-call, [`ClientError::Timeout`] after 30s.
    pub async fn call(&self, method: &str, params: Value) -> Result<Value, ClientError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, tx);
        let request = Request::new(RequestId::Number(id), method, params);
        let frame = serde_json::to_string(&request).map_err(|e| ClientError::Protocol(e.into()))?;
        self.out
            .send(frame)
            .await
            .map_err(|_| ClientError::ConnectionLost)?;
        match tokio::time::timeout(Duration::from_secs(30), rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(ClientError::ConnectionLost),
            Err(_) => {
                self.pending.lock().await.remove(&id);
                Err(ClientError::Timeout(method.to_string()))
            }
        }
    }
}

async fn resolve(pending: &Pending, resp: Response) {
    let RequestId::Number(id) = resp.id else {
        return;
    };
    let Some(tx) = pending.lock().await.remove(&id) else {
        return;
    };
    let result = match (resp.result, resp.error) {
        (Some(value), _) => Ok(value),
        (None, Some(err)) => Err(ClientError::Rpc {
            code: err.code,
            message: err.message,
        }),
        (None, None) => Ok(Value::Null),
    };
    // Caller may have hung up; the result has nowhere to go then.
    drop(tx.send(result));
}
