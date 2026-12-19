//! Wire types for the explicit, owner-approved phone discovery pairing flow.
//!
//! This module owns only the small phone endpoint messages.  The cryptographic transcript is
//! deliberately reused from collaboration's pairing module; keeping these wire types separate
//! prevents the phone endpoint from accidentally accepting the broader collaboration envelope.

use crate::collaboration::pairing::{Nonce, NonceCommitment};
use crate::collaboration::protocol::scalar::WireUuid;
use serde::Deserialize;

/// The first message on a discovery pairing TLS connection.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PairBegin {
    #[serde(rename = "op")]
    pub(crate) _op: PairBeginOperation,
    pub(crate) commit: NonceCommitment,
}

/// The only operation accepted as a discovery pairing start.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PairBeginOperation {
    PairBeginV2,
}

/// The second message on the same discovery pairing TLS connection.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PairReveal {
    #[serde(rename = "op")]
    pub(crate) _op: PairRevealOperation,
    pub(crate) guest_nonce: Nonce,
}

/// The only operation accepted as the discovery pairing reveal.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PairRevealOperation {
    PairReveal,
}

/// A fresh pinned connection asks only for the state of its own pairing attempt.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PairStatus {
    #[serde(rename = "op")]
    pub(crate) _op: PairStatusOperation,
    pub(crate) session_id: WireUuid,
}

/// The only operation accepted for a discovery pairing status poll.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PairStatusOperation {
    PairStatus,
}

/// The owner-approved discovery attempt is promoted only after this message.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PairFinish {
    #[serde(rename = "op")]
    pub(crate) _op: PairFinishOperation,
    pub(crate) session_id: WireUuid,
    pub(crate) name: Option<String>,
}

/// The only operation accepted for finishing discovery pairing.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PairFinishOperation {
    PairFinish,
}

/// Cancels the current discovery attempt without changing an existing admission.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PairCancel {
    #[serde(rename = "op")]
    pub(crate) _op: PairCancelOperation,
    pub(crate) session_id: WireUuid,
}

/// The only operation accepted for cancelling discovery pairing.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PairCancelOperation {
    PairCancel,
}

/// Strictly parses a pairing-start request.
pub(crate) fn parse_begin(value: serde_json::Value) -> Result<PairBegin, serde_json::Error> {
    serde_json::from_value(value)
}

/// Strictly parses a pairing-reveal request.
pub(crate) fn parse_reveal(value: serde_json::Value) -> Result<PairReveal, serde_json::Error> {
    serde_json::from_value(value)
}

/// Strictly parses a pairing-status request.
pub(crate) fn parse_status(value: serde_json::Value) -> Result<PairStatus, serde_json::Error> {
    serde_json::from_value(value)
}

/// Strictly parses the owner-approved finish request.
pub(crate) fn parse_finish(value: serde_json::Value) -> Result<PairFinish, serde_json::Error> {
    serde_json::from_value(value)
}

/// Strictly parses the phone's cancellation request.
pub(crate) fn parse_cancel(value: serde_json::Value) -> Result<PairCancel, serde_json::Error> {
    serde_json::from_value(value)
}

/// Serializes the host's first pairing response.  The comparison code is intentionally absent.
pub(crate) fn begin_response(
    session_id: WireUuid,
    epoch: WireUuid,
    host_nonce: Nonce,
) -> serde_json::Value {
    serde_json::json!({
        "session_id": session_id,
        "epoch": epoch,
        "host_nonce": host_nonce,
        "accepts_finish_name": true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_requires_the_v2_begin_operation() {
        assert!(
            parse_begin(serde_json::json!({
                "op": "pair_begin_v2",
                "commit": "00".repeat(32),
            }))
            .is_ok()
        );
        assert!(
            parse_begin(serde_json::json!({
                "op": "pair_begin",
                "commit": "00".repeat(32),
            }))
            .is_err()
        );
    }

    #[test]
    fn finish_and_cancel_require_exact_session_ids() {
        let session = WireUuid(uuid::Uuid::nil());
        let finish = parse_finish(serde_json::json!({
            "op": "pair_finish",
            "session_id": session,
        }))
        .unwrap();
        assert_eq!(finish.session_id, session);
        assert!(
            parse_finish(serde_json::json!({
                "op": "pair_finish",
                "session_id": session,
                "extra": true,
            }))
            .is_err()
        );
        let cancel = parse_cancel(serde_json::json!({
            "op": "pair_cancel",
            "session_id": session,
        }))
        .unwrap();
        assert_eq!(cancel.session_id, session);
    }
}
