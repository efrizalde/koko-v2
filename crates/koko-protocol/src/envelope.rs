//! JSON-RPC 2.0 envelopes: requests, responses, notifications.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A JSON-RPC request id (number or string, per spec).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RequestId {
    /// Numeric id.
    Number(i64),
    /// String id.
    Text(String),
}

/// An outbound JSON-RPC request.
#[derive(Debug, Clone, Serialize)]
pub struct Request {
    /// Protocol version, always `"2.0"`.
    pub jsonrpc: &'static str,
    /// Request id; the response carries the same id.
    pub id: RequestId,
    /// Method name, e.g. `"threads.list"`.
    pub method: String,
    /// Method parameters.
    pub params: Value,
}

impl Request {
    /// Builds a request with the given id, method, and params.
    pub fn new(id: RequestId, method: impl Into<String>, params: Value) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            method: method.into(),
            params,
        }
    }
}

/// An inbound JSON-RPC message: a response to one of our requests, or a
/// server-initiated notification (event).
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Inbound {
    /// A response correlated by `id`.
    Response(Response),
    /// A notification: has `method`, no `id`.
    Notification(Notification),
}

/// A JSON-RPC response (exactly one of `result` / `error` is present).
#[derive(Debug, Clone, Deserialize)]
pub struct Response {
    /// Correlates with the request id.
    pub id: RequestId,
    /// Success payload, when present.
    #[serde(default)]
    pub result: Option<Value>,
    /// Error payload, when present.
    #[serde(default)]
    pub error: Option<RpcError>,
}

/// A server-initiated notification (daemon event).
#[derive(Debug, Clone, Deserialize)]
pub struct Notification {
    /// Event method name.
    pub method: String,
    /// Event parameters.
    #[serde(default)]
    pub params: Value,
}

/// A JSON-RPC error object.
#[derive(Debug, Clone, Deserialize)]
pub struct RpcError {
    /// Numeric error code.
    pub code: i64,
    /// Human-readable message.
    pub message: String,
    /// Optional structured detail.
    #[serde(default)]
    pub data: Option<Value>,
}

impl RpcError {
    /// The `data.problem` detail the daemon attaches to every error.
    pub fn problem(&self) -> Option<crate::model::Problem> {
        self.data
            .as_ref()
            .and_then(|d| d.get("problem"))
            .and_then(|p| crate::model::Problem::deserialize(p).ok())
    }

    /// `data.retry_after_ms`, present on capacity refusals (safe to retry:
    /// the call was never started).
    pub fn retry_after_ms(&self) -> Option<u64> {
        self.data
            .as_ref()
            .and_then(|d| d.get("retry_after_ms"))
            .and_then(Value::as_u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn request_serializes_to_jsonrpc_2() {
        let req = Request::new(RequestId::Number(7), "threads.list", json!({}));
        let v = serde_json::to_value(&req).unwrap();
        assert_eq!(v["jsonrpc"], "2.0");
        assert_eq!(v["id"], 7);
        assert_eq!(v["method"], "threads.list");
    }

    #[test]
    fn inbound_distinguishes_response_and_notification() {
        let resp: Inbound =
            serde_json::from_value(json!({"id": 1, "result": {"ok": true}})).unwrap();
        assert!(matches!(resp, Inbound::Response(_)));
        let notif: Inbound =
            serde_json::from_value(json!({"method": "threads.updated", "params": {}})).unwrap();
        assert!(matches!(notif, Inbound::Notification(_)));
    }
}
