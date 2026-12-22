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
#[derive(Debug, Clone)]
pub enum Inbound {
    /// A response correlated by `id`.
    Response(Response),
    /// A notification: has `method`, no `id`.
    Notification(Notification),
}

impl<'de> Deserialize<'de> for Inbound {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        // A frame carrying `method`/`params` but neither
        // `result` nor `error` is a server-initiated
        // request/notification, even when it also carries an
        // `id`: decoding it as an empty response would
        // falsely resolve whichever pending call shares that
        // id with a null success. A frame with a result or
        // error is a response (id wins, method ignored).
        let server_initiated = value.as_object().is_some_and(|object| {
            (object.contains_key("method") || object.contains_key("params"))
                && !object.contains_key("result")
                && !object.contains_key("error")
        });
        if server_initiated {
            return Notification::deserialize(value)
                .map(Self::Notification)
                .map_err(serde::de::Error::custom);
        }
        // A result/error frame whose response shape is
        // malformed (a non-object error, a missing id) but
        // which names a method still reads as that
        // notification instead of vanishing.
        match Response::deserialize(value.clone()) {
            Ok(response) => Ok(Self::Response(response)),
            Err(response_err) => Notification::deserialize(value)
                .map(Self::Notification)
                .map_err(|_| serde::de::Error::custom(response_err)),
        }
    }
}

/// A JSON-RPC response (exactly one of `result` / `error` is present).
#[derive(Debug, Clone, Deserialize)]
pub struct Response {
    /// Correlates with the request id.
    pub id: RequestId,
    /// Success payload, when present. An explicit
    /// `"result": null` is a success carrying `Value::Null`,
    /// distinct from an absent result: plain `Option<Value>`
    /// decoding would conflate the two and swallow the reply.
    #[serde(default, deserialize_with = "present_result")]
    pub result: Option<Value>,
    /// Error payload, when present.
    #[serde(default)]
    pub error: Option<RpcError>,
}

fn present_result<'de, D>(deserializer: D) -> Result<Option<Value>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Value::deserialize(deserializer).map(Some)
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
    #[allow(
        clippy::cast_sign_loss,
        clippy::cast_possible_truncation,
        reason = "range and integrality checked before conversion, exact"
    )]
    pub fn retry_after_ms(&self) -> Option<u64> {
        let value = self.data.as_ref()?.get("retry_after_ms")?;
        // An integral float spelling (250.0, as JS-number
        // encoders emit) is the same delay; fractional,
        // negative, or out-of-range values stay malformed.
        value.as_u64().or_else(|| {
            value
                .as_f64()
                .filter(|n| {
                    n.is_finite()
                        && n.fract() == 0.0
                        && *n >= 0.0
                        && *n < 18_446_744_073_709_551_616.0
                })
                .map(|n| n as u64)
        })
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

    #[test]
    fn inbound_tolerance_edges() {
        // A notification without params defaults to null,
        // not a decode failure.
        let notif: Inbound = serde_json::from_value(json!({"method": "events.ready"})).unwrap();
        assert!(matches!(
            notif,
            Inbound::Notification(n) if n.method == "events.ready" && n.params.is_null()
        ));
        // String ids decode as text; a frame carrying both
        // id and method is a response (id wins).
        let resp: Inbound = serde_json::from_value(json!({"id": "abc", "result": null})).unwrap();
        assert!(matches!(
            resp,
            Inbound::Response(r) if r.id == RequestId::Text("abc".to_string())
        ));
        let both: Inbound =
            serde_json::from_value(json!({"id": 1, "method": "event", "result": {}})).unwrap();
        assert!(matches!(both, Inbound::Response(_)));
        // A fractional id is neither number nor text id:
        // the frame does not decode at all.
        assert!(serde_json::from_value::<Inbound>(json!({"id": 1.5, "result": {}})).is_err());
        // An error response carries no result and vice versa.
        let err: Inbound =
            serde_json::from_value(json!({"id": 2, "error": {"code": -32000, "message": "no"}}))
                .unwrap();
        assert!(matches!(
            err,
            Inbound::Response(r) if r.result.is_none() && r.error.is_some()
        ));
    }

    #[test]
    fn server_request_with_id_is_not_an_empty_response() {
        // A server-initiated frame carrying an id plus
        // method/params (but no result/error) must not
        // decode as an empty response: that would falsely
        // resolve the pending call sharing the id.
        let frame: Inbound =
            serde_json::from_value(json!({"id": 1, "method": "event", "params": {"seq": 9}}))
                .unwrap();
        assert!(matches!(
            frame,
            Inbound::Notification(n) if n.method == "event" && n.params["seq"] == 9
        ));
        // Params without a method is malformed, not a
        // response either: it fails to decode whole.
        assert!(serde_json::from_value::<Inbound>(json!({"id": 1, "params": {}})).is_err());
        // A non-string method likewise never becomes a
        // response just because the id parses.
        assert!(serde_json::from_value::<Inbound>(json!({"id": 1, "method": 7})).is_err());
        // Result/error frames stay responses even with a
        // stray method field.
        let err: Inbound = serde_json::from_value(
            json!({"id": 1, "method": "event", "error": {"code": -1, "message": "x"}}),
        )
        .unwrap();
        assert!(matches!(err, Inbound::Response(r) if r.error.is_some()));
    }

    #[test]
    fn explicit_null_result_is_success_not_absent() {
        // `"result": null` must decode as Some(Null): the
        // absent-result frame below is the only None.
        let null_result: Inbound =
            serde_json::from_value(json!({"id": 5, "result": null})).unwrap();
        assert!(matches!(
            null_result,
            Inbound::Response(r) if r.result == Some(Value::Null) && r.error.is_none()
        ));
        let absent: Inbound = serde_json::from_value(json!({"id": 5})).unwrap();
        assert!(matches!(
            absent,
            Inbound::Response(r) if r.result.is_none() && r.error.is_none()
        ));
    }

    #[test]
    fn rpc_error_problem_and_retry_extraction() {
        let err: RpcError = serde_json::from_value(json!({
            "code": -32000, "message": "busy",
            "data": {"problem": {"kind": "capacity", "title": "Busy",
                                 "retryable": true},
                     "retry_after_ms": 250}
        }))
        .unwrap();
        let problem = err.problem().unwrap();
        assert_eq!(problem.kind, "capacity");
        assert!(problem.retryable);
        assert_eq!(err.retry_after_ms(), Some(250));
        // Malformed or absent detail extracts as None,
        // never a panic or a fabricated problem.
        let bare: RpcError = serde_json::from_value(json!({"code": -1, "message": "x"})).unwrap();
        assert!(bare.problem().is_none());
        assert_eq!(bare.retry_after_ms(), None);
        let malformed: RpcError = serde_json::from_value(json!({
            "code": -1, "message": "x",
            "data": {"problem": {"title": "no kind"},
                     "retry_after_ms": -5}
        }))
        .unwrap();
        assert!(malformed.problem().is_none());
        assert_eq!(malformed.retry_after_ms(), None);
        let fractional: RpcError = serde_json::from_value(json!({
            "code": -1, "message": "x", "data": {"retry_after_ms": 1.5}
        }))
        .unwrap();
        assert_eq!(fractional.retry_after_ms(), None);
        // An integral float spelling is the same delay;
        // negative and out-of-range floats stay malformed.
        for (raw, expected) in [
            (json!(250.0), Some(250)),
            (json!(0.0), Some(0)),
            (json!(-5.0), None),
            (json!(18_446_744_073_709_551_616.0), None),
        ] {
            let err: RpcError = serde_json::from_value(json!({
                "code": -1, "message": "x", "data": {"retry_after_ms": raw}
            }))
            .unwrap();
            assert_eq!(err.retry_after_ms(), expected, "{raw}");
        }
    }

    #[test]
    fn request_id_numeric_extremes_round_trip() {
        for id in [0, -1, i64::MAX, i64::MIN] {
            let req = Request::new(RequestId::Number(id), "daemon.info", json!({}));
            let wire = serde_json::to_value(&req).unwrap();
            assert_eq!(wire["id"], json!(id));
            let back: Inbound = serde_json::from_value(json!({"id": id, "result": null})).unwrap();
            assert!(matches!(
                back,
                Inbound::Response(r) if r.id == RequestId::Number(id)
            ));
        }
        // An integral float is not an integer id: correlating
        // it as one would answer the wrong pending call.
        assert!(serde_json::from_value::<Inbound>(json!({"id": 1.0, "result": {}})).is_err());
        // A numeric string stays a text id, never coerced.
        let text: Inbound = serde_json::from_value(json!({"id": "7", "result": {}})).unwrap();
        assert!(matches!(
            text,
            Inbound::Response(r) if r.id == RequestId::Text("7".to_string())
        ));
    }

    #[test]
    fn inbound_null_id_and_null_error_edges() {
        // `id: null` cannot correlate a response, so a frame
        // that also names a method reads as a notification.
        let notif: Inbound =
            serde_json::from_value(json!({"id": null, "method": "event", "params": {"seq": 1}}))
                .unwrap();
        assert!(matches!(
            notif,
            Inbound::Notification(n) if n.method == "event" && n.params["seq"] == 1
        ));
        // With no method either, the frame decodes as neither.
        assert!(serde_json::from_value::<Inbound>(json!({"id": null, "result": {}})).is_err());
        assert!(serde_json::from_value::<Inbound>(json!({})).is_err());
        // An explicit `"error": null` beside a result is a
        // success, not an error response.
        let ok: Inbound =
            serde_json::from_value(json!({"id": 3, "result": {"ok": true}, "error": null}))
                .unwrap();
        assert!(matches!(
            ok,
            Inbound::Response(r) if r.error.is_none() && r.result.is_some()
        ));
    }

    #[test]
    fn rpc_error_detail_extraction_rejects_wrong_shapes() {
        // `data` that is not an object carries no problem or
        // retry hint, whatever it contains.
        for data in [
            json!("retry_after_ms"),
            json!([250]),
            json!(250),
            json!(null),
        ] {
            let err: RpcError =
                serde_json::from_value(json!({"code": -1, "message": "x", "data": data})).unwrap();
            assert!(err.problem().is_none());
            assert_eq!(err.retry_after_ms(), None);
        }
        // The largest retry hint survives; a string spelling
        // of one does not parse as a number.
        let err: RpcError = serde_json::from_value(json!({
            "code": -1, "message": "x",
            "data": {"retry_after_ms": u64::MAX, "problem": "capacity"}
        }))
        .unwrap();
        assert_eq!(err.retry_after_ms(), Some(u64::MAX));
        assert!(err.problem().is_none(), "problem must be an object");
        let err: RpcError = serde_json::from_value(json!({
            "code": -1, "message": "x", "data": {"retry_after_ms": "250"}
        }))
        .unwrap();
        assert_eq!(err.retry_after_ms(), None);
    }

    #[test]
    fn notification_params_keep_any_json_shape() {
        // Daemon events are not all objects: array/scalar
        // params must survive decoding so the link layer can
        // route or drop them by method, not lose the frame.
        for params in [json!([1, 2]), json!("ready"), json!(42), json!(true)] {
            let notif: Inbound =
                serde_json::from_value(json!({"method": "event", "params": params.clone()}))
                    .unwrap();
            assert!(
                matches!(notif, Inbound::Notification(n) if n.params == params),
                "{params}"
            );
        }
        // An explicit null params is the same as absent.
        let notif: Inbound =
            serde_json::from_value(json!({"method": "event", "params": null})).unwrap();
        assert!(matches!(
            notif,
            Inbound::Notification(n) if n.params.is_null()
        ));
        // A response-shaped frame with a non-object error is
        // not a response at all; with a method beside it, it
        // reads as a notification instead of vanishing.
        assert!(serde_json::from_value::<Inbound>(json!({"id": 1, "error": "nope"})).is_err());
        let notif: Inbound = serde_json::from_value(
            json!({"id": 1, "method": "event", "error": "nope", "params": {}}),
        )
        .unwrap();
        assert!(matches!(notif, Inbound::Notification(_)));
    }
}
