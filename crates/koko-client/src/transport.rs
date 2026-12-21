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
                if is_auth_rejection(&e) {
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
                        fan_out(&notif_reader, notif);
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
        self.call_with_timeout(method, params, Duration::from_secs(30))
            .await
    }

    async fn call_with_timeout(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, ClientError> {
        use serde::de::Error as _;
        // Padding is not part of a method name, and a blank
        // one names no call: refuse it here instead of a
        // round trip the daemon can only reject.
        let method = method.trim();
        if method.is_empty() {
            return Err(ClientError::Protocol(
                koko_protocol::error::ProtocolError::Malformed(serde_json::Error::custom(
                    "blank method",
                )),
            ));
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let request = Request::new(RequestId::Number(id), method, params);
        let frame = serde_json::to_string(&request).map_err(|e| ClientError::Protocol(e.into()))?;
        // The frame cap is symmetric: an oversized outbound
        // frame would make the daemon drop the socket and
        // fail every call in flight, so refuse it before it
        // is queued (attachments travel over HTTP, not RPC).
        check_frame_size(frame.as_bytes()).map_err(ClientError::Protocol)?;
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, tx);
        // One deadline covers queueing and the response
        // wait together: a full writer channel (wedged
        // socket, reader already gone) must not hang the
        // call past its timeout, and a slow queue must not
        // earn a second full timeout for the response.
        let deadline = tokio::time::Instant::now() + timeout;
        match tokio::time::timeout_at(deadline, self.out.send(frame)).await {
            Ok(Ok(())) => {}
            Ok(Err(_)) => {
                self.pending.lock().await.remove(&id);
                return Err(ClientError::ConnectionLost);
            }
            Err(_) => {
                self.pending.lock().await.remove(&id);
                return Err(ClientError::Timeout(method.to_string()));
            }
        }
        match tokio::time::timeout_at(deadline, rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(ClientError::ConnectionLost),
            Err(_) => {
                self.pending.lock().await.remove(&id);
                Err(ClientError::Timeout(method.to_string()))
            }
        }
    }
}

/// Whether a connect failure is the daemon rejecting the
/// credential at upgrade. The status decides, not the
/// error text: a 403 page (or an I/O error) merely
/// mentioning 401 — a port, a byte count — is unreachable,
/// not an auth verdict the pairing flow should act on.
fn is_auth_rejection(error: &tokio_tungstenite::tungstenite::Error) -> bool {
    matches!(
        error,
        tokio_tungstenite::tungstenite::Error::Http(response)
            if response.status().as_u16() == 401
    )
}

/// Fans one notification out to subscribers. Having no
/// subscribers yet is not an error: the session layer calls
/// `daemon.info` before anyone subscribes, and a notification
/// arriving in that window must be dropped, not kill the reader
/// task (which would fail every call in flight).
fn fan_out(notifications: &broadcast::Sender<Notification>, notif: Notification) {
    drop(notifications.send(notif));
}

async fn resolve(pending: &Pending, resp: Response) {
    let RequestId::Number(id) = resp.id else {
        return;
    };
    let Some(tx) = pending.lock().await.remove(&id) else {
        return;
    };
    // Error wins when both are present (a malformed frame
    // must not read as success), matching the link layer.
    let result = match (resp.result, resp.error) {
        (_, Some(err)) => Err(ClientError::Rpc {
            code: err.code,
            message: err.message,
        }),
        (Some(value), None) => Ok(value),
        (None, None) => Ok(Value::Null),
    };
    // Caller may have hung up; the result has nowhere to go then.
    drop(tx.send(result));
}

#[cfg(test)]
mod tests {
    use super::*;
    use koko_protocol::envelope::RpcError;
    use serde_json::json;

    fn pending_with(id: i64) -> (Pending, oneshot::Receiver<Result<Value, ClientError>>) {
        let (tx, rx) = oneshot::channel();
        let pending: Pending = Arc::new(Mutex::new(HashMap::from([(id, tx)])));
        (pending, rx)
    }

    fn response(id: RequestId, result: Option<Value>, error: Option<RpcError>) -> Response {
        Response { id, result, error }
    }

    #[tokio::test]
    async fn resolve_delivers_result_and_clears_pending() {
        let (pending, rx) = pending_with(7);
        resolve(
            &pending,
            response(RequestId::Number(7), Some(json!({"ok": true})), None),
        )
        .await;
        assert_eq!(rx.await.unwrap().unwrap(), json!({"ok": true}));
        assert_eq!(pending.lock().await.len(), 0);
    }

    #[tokio::test]
    async fn resolve_maps_error_to_rpc_with_code_and_message() {
        let (pending, rx) = pending_with(3);
        resolve(
            &pending,
            response(
                RequestId::Number(3),
                None,
                Some(RpcError {
                    code: -32001,
                    message: "thread busy".to_string(),
                    data: Some(json!({"retry_after_ms": 250})),
                }),
            ),
        )
        .await;
        assert!(matches!(
            rx.await.unwrap(),
            Err(ClientError::Rpc { code: -32001, message }) if message == "thread busy"
        ));
    }

    #[tokio::test]
    async fn resolve_error_wins_over_result_and_empty_is_null() {
        // Both present is malformed; the error wins, matching
        // the link layer, so a failure never reads as success.
        let (pending, rx) = pending_with(1);
        resolve(
            &pending,
            response(
                RequestId::Number(1),
                Some(json!(42)),
                Some(RpcError {
                    code: -1,
                    message: "both present".to_string(),
                    data: None,
                }),
            ),
        )
        .await;
        assert!(matches!(
            rx.await.unwrap(),
            Err(ClientError::Rpc { code: -1, .. })
        ));

        let (pending, rx) = pending_with(2);
        resolve(&pending, response(RequestId::Number(2), None, None)).await;
        assert_eq!(rx.await.unwrap().unwrap(), Value::Null);
    }

    #[tokio::test]
    async fn resolve_ignores_string_and_unknown_ids() {
        let (pending, mut rx) = pending_with(5);
        // Our ids are numeric; a string id can never correlate and
        // must not consume the pending entry.
        resolve(
            &pending,
            response(RequestId::Text("5".to_string()), Some(json!(1)), None),
        )
        .await;
        resolve(
            &pending,
            response(RequestId::Number(99), Some(json!(2)), None),
        )
        .await;
        assert_eq!(pending.lock().await.len(), 1);
        assert!(matches!(
            rx.try_recv(),
            Err(oneshot::error::TryRecvError::Empty)
        ));
        // The real response still lands afterwards.
        resolve(
            &pending,
            response(RequestId::Number(5), Some(json!(3)), None),
        )
        .await;
        assert_eq!(rx.await.unwrap().unwrap(), json!(3));
    }

    #[tokio::test]
    async fn fan_out_without_subscribers_drops_instead_of_failing() {
        // The reader task calls this before the session layer
        // subscribes; no receivers must not be treated as a
        // dead socket.
        let (tx, rx) = broadcast::channel::<Notification>(4);
        drop(rx);
        fan_out(
            &tx,
            Notification {
                method: "event".to_string(),
                params: json!({}),
            },
        );
        // A later subscriber still receives new notifications.
        let mut rx = tx.subscribe();
        fan_out(
            &tx,
            Notification {
                method: "events.ready".to_string(),
                params: json!({"head_seq": 3}),
            },
        );
        let got = rx.recv().await.unwrap();
        assert_eq!(got.method, "events.ready");
        assert_eq!(got.params["head_seq"], 3);
    }

    #[tokio::test]
    async fn call_with_dead_writer_clears_pending() {
        // Writer task gone (socket closed): the call fails as
        // connection-lost and leaves no pending entry behind
        // for a response that can never arrive.
        let (out_tx, out_rx) = tokio::sync::mpsc::channel::<String>(1);
        drop(out_rx);
        let (notif_tx, _) = broadcast::channel::<Notification>(4);
        let transport = Transport {
            out: out_tx,
            pending: Arc::new(Mutex::new(HashMap::new())),
            next_id: Arc::new(AtomicI64::new(1)),
            notifications: notif_tx,
        };
        let result = transport.call("daemon.info", json!({})).await;
        assert!(matches!(result, Err(ClientError::ConnectionLost)));
        assert_eq!(transport.pending.lock().await.len(), 0);
    }

    #[tokio::test]
    async fn call_times_out_queueing_behind_a_full_writer_channel() {
        // Writer channel full and nobody draining it (wedged
        // socket): the call must time out queueing the frame,
        // not hang forever before the response wait starts,
        // and must leave no pending entry behind.
        let (out_tx, _out_rx) = tokio::sync::mpsc::channel::<String>(1);
        out_tx.send("stuck".to_string()).await.unwrap();
        let (notif_tx, _) = broadcast::channel::<Notification>(4);
        let transport = Transport {
            out: out_tx,
            pending: Arc::new(Mutex::new(HashMap::new())),
            next_id: Arc::new(AtomicI64::new(1)),
            notifications: notif_tx,
        };
        let result = transport
            .call_with_timeout("daemon.info", json!({}), Duration::from_millis(20))
            .await;
        assert!(matches!(
            result,
            Err(ClientError::Timeout(method)) if method == "daemon.info"
        ));
        assert_eq!(transport.pending.lock().await.len(), 0);
    }

    #[tokio::test]
    async fn call_deadline_covers_queue_and_response_together() {
        // The frame queues behind a full writer channel for
        // most of the timeout, then no response ever comes:
        // the call must still time out at the one deadline,
        // not earn a second full timeout for the response.
        let (out_tx, mut out_rx) = tokio::sync::mpsc::channel::<String>(1);
        out_tx.send("stuck".to_string()).await.unwrap();
        let (notif_tx, _) = broadcast::channel::<Notification>(4);
        let transport = Transport {
            out: out_tx,
            pending: Arc::new(Mutex::new(HashMap::new())),
            next_id: Arc::new(AtomicI64::new(1)),
            notifications: notif_tx,
        };
        let drain = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(60)).await;
            // Free the queue slot, then hold the frame: the
            // response wait runs with no reader resolving it.
            let _ = out_rx.recv().await;
            let _frame = out_rx.recv().await;
            tokio::time::sleep(Duration::from_secs(5)).await;
        });
        let started = std::time::Instant::now();
        let result = transport
            .call_with_timeout("daemon.info", json!({}), Duration::from_millis(100))
            .await;
        let elapsed = started.elapsed();
        drain.abort();
        assert!(matches!(
            result,
            Err(ClientError::Timeout(method)) if method == "daemon.info"
        ));
        assert!(
            elapsed < Duration::from_millis(150),
            "one 100ms deadline, not queue + response: {elapsed:?}"
        );
        assert_eq!(transport.pending.lock().await.len(), 0);
    }

    fn transport_with(out: tokio::sync::mpsc::Sender<String>) -> Transport {
        let (notif_tx, _) = broadcast::channel::<Notification>(4);
        Transport {
            out,
            pending: Arc::new(Mutex::new(HashMap::new())),
            next_id: Arc::new(AtomicI64::new(1)),
            notifications: notif_tx,
        }
    }

    #[tokio::test]
    async fn call_refuses_blank_method_and_folds_padding() {
        let (out_tx, mut out_rx) = tokio::sync::mpsc::channel::<String>(4);
        let transport = transport_with(out_tx);
        // A blank method is refused locally: nothing queued,
        // no pending entry, no id consumed.
        for method in ["", "   "] {
            let result = transport.call(method, json!({})).await;
            assert!(
                matches!(result, Err(ClientError::Protocol(_))),
                "{method:?}"
            );
        }
        assert_eq!(transport.pending.lock().await.len(), 0);
        assert!(out_rx.try_recv().is_err());
        // Padding folds: the wire method is the bare name.
        let call = tokio::spawn({
            let transport = transport.clone();
            async move { transport.call(" daemon.info ", json!({})).await }
        });
        let frame = out_rx.recv().await.unwrap();
        let frame: Value = serde_json::from_str(&frame).unwrap();
        assert_eq!(frame["method"], "daemon.info");
        assert_eq!(frame["id"], 1, "blank calls consumed no id");
        call.abort();
    }

    #[tokio::test]
    async fn call_refuses_oversized_frame_before_queueing() {
        let (out_tx, mut out_rx) = tokio::sync::mpsc::channel::<String>(4);
        let transport = transport_with(out_tx);
        // One byte past the cap: refused locally instead of
        // making the daemon drop the socket under every
        // other call in flight.
        let blob = "x".repeat(koko_protocol::error::MAX_FRAME_BYTES);
        let result = transport.call("daemon.info", json!({ "blob": blob })).await;
        assert!(matches!(
            result,
            Err(ClientError::Protocol(
                koko_protocol::error::ProtocolError::FrameTooLarge { .. }
            ))
        ));
        assert_eq!(transport.pending.lock().await.len(), 0);
        assert!(out_rx.try_recv().is_err());
    }

    #[test]
    fn auth_rejection_is_the_status_not_the_error_text() {
        use tokio_tungstenite::tungstenite::Error;
        use tokio_tungstenite::tungstenite::http::Response;
        let http = |status: u16, body: &str| {
            Error::Http(Box::new(
                Response::builder()
                    .status(status)
                    .body(Some(body.as_bytes().to_vec()))
                    .unwrap(),
            ))
        };
        assert!(is_auth_rejection(&http(401, "")));
        // A 403 page mentioning 401 (or an I/O error naming
        // port 4013) is unreachable, not a pairing verdict.
        assert!(!is_auth_rejection(&http(403, "see error 401")));
        assert!(!is_auth_rejection(&Error::Io(std::io::Error::new(
            std::io::ErrorKind::ConnectionRefused,
            "connect 127.0.0.1:4013 refused",
        ))));
    }

    #[tokio::test]
    async fn resolve_with_dropped_receiver_still_clears_pending() {
        let (pending, rx) = pending_with(9);
        drop(rx);
        resolve(
            &pending,
            response(RequestId::Number(9), Some(json!(true)), None),
        )
        .await;
        assert_eq!(pending.lock().await.len(), 0);
    }
}
