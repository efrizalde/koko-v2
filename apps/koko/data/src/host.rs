//! Host work Exact 2 exposed as `exact_data::{time,storage}`.
//!
//! Exact 3 removed that crate: the runner clock rides on
//! [`Store::clock_ms`] and storage is a bounded protocol payload
//! (`Request::storage`, LLP 1027.001 D2) answered by
//! `Outcome::Storage` bytes. The payload envelope is
//! `{"version":1,"op":...,"args":{...}}` (logic/abi tests at the
//! framework pin); the reply envelope is the same JSON shape the
//! Exact 2 helper returned (a `base64` field for file reads).
//! That reply shape is unverified against a live Exact 3 host.
//!
//! Clipboard writes cannot move here yet: the seam at the pin
//! has no clipboard request, and both contract spellings
//! (`copyText`, `@exact/clipboard` `writeText`) count as a
//! clipboard writer that Linux admission refuses alongside
//! `rust.module`. Copy therefore stays in the contract; see
//! docs/linux-gesture-transfer.md for the verified details
//! and the upstream change that unblocks it.

use exact_data_seam::{Outcome, Request, Store};
use serde_json::{Value as Json, json};

/// Runner clock, unix ms (zero in a bake with no runner).
pub fn unix_ms(store: &Store) -> f64 {
    store.clock_ms()
}

/// Runner clock used for elapsed spans. Exact 3 exposes one
/// clock; differences are what callers read.
pub fn monotonic_ms(store: &Store) -> f64 {
    store.clock_ms()
}

/// One portable storage operation as a host request.
pub fn storage_request(op: &str, args: Json) -> Request {
    let payload = json!({ "version": 1, "op": op, "args": args });
    Request::storage(payload.to_string().into_bytes())
}

/// The JSON result of a storage operation, or why there is none.
pub fn storage_response(outcome: Outcome) -> Result<Json, String> {
    match outcome {
        Outcome::Storage(bytes) => {
            serde_json::from_slice(&bytes).map_err(|e| format!("storage reply: {e}"))
        }
        other => Err(other.summary()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_response_parses_the_reply_envelope() {
        let outcome = Outcome::Storage(br#"{"base64":"e30=","ok":true}"#.to_vec());
        let value = storage_response(outcome).expect("valid storage reply");
        assert_eq!(value["base64"], "e30=");
        assert_eq!(value["ok"], true);
    }

    #[test]
    fn storage_response_names_malformed_replies() {
        for bytes in [b"not json".to_vec(), Vec::new(), b"{\"base64\":".to_vec()] {
            let err = storage_response(Outcome::Storage(bytes))
                .expect_err("malformed storage reply must not parse");
            assert!(err.starts_with("storage reply:"), "{err}");
        }
    }

    #[test]
    fn storage_response_rejects_non_storage_outcomes() {
        let closed = Outcome::Closed {
            code: 1006,
            reason: "gone".to_string(),
            was_clean: false,
        };
        let err = storage_response(closed).expect_err("closed is not a storage reply");
        assert!(!err.is_empty());
        assert!(!err.starts_with("storage reply:"), "{err}");
    }

    #[test]
    fn storage_response_scalar_replies_parse_as_values() {
        // Callers probe fields with `get`, so a scalar reply is a
        // value with no fields, not a parse failure.
        for (bytes, expected) in [
            (b"42".as_slice(), json!(42)),
            (b"null".as_slice(), json!(null)),
            (br#""text""#.as_slice(), json!("text")),
            (b"[]".as_slice(), json!([])),
        ] {
            let value = storage_response(Outcome::Storage(bytes.to_vec()))
                .expect("scalar storage reply parses");
            assert_eq!(value, expected);
            assert!(value.get("base64").is_none());
        }
    }
}
