//! Pairing messages of the enrollment listener (SPEC-009 protocol §2.4–§2.7, D6, D9).
//!
//! One enrollment connection carries, after the `PSP1` preface and Hello, exactly this exchange:
//!
//! 1. guest → host [`PairRequest`]: operation, session, display name, the invitation secret when
//!    joining by invitation (absent for a discovery or manual join), and the commitment to the
//!    guest nonce;
//! 2. host → guest [`PairOffer`] (authoritative mode, epoch, host nonce, host display name,
//!    whether the key is a known person) or [`PairDenied`] with a typed [`DenyReason`];
//! 3. guest → host [`PairReveal`] with the guest nonce, checked against the commitment;
//! 4. Secured first-time pairing only: guest → host [`PairCodeShown`] once the guest app shows
//!    the comparison code;
//! 5. host → guest [`PairStatus`] while the request waits for the host person, then one
//!    [`AdmissionResult`]: `Admitted`, `Declined` or `Expired`.
//!
//! Every message is strict control JSON with unknown fields refused, in frames of at most
//! [`PAIRING_MAX_PAYLOAD`] bytes on the [`ConnectionPath::Enrollment`] path, which allows no
//! content kind. The comparison code itself is never a field of any message.
//!
//! Dependency direction: uses the codec (`protocol`), `pairing` nonces and modes, `invitation`
//! secrets and `trust` roles. Used by the host session and the guest join.
//!
//! [`PAIRING_MAX_PAYLOAD`]: super::protocol::frame::PAIRING_MAX_PAYLOAD
//! [`ConnectionPath::Enrollment`]: super::protocol::frame::ConnectionPath::Enrollment
use super::invitation::InvitationSecret;
use super::pairing::{JoinMode, Nonce, NonceCommitment};
use super::protocol::frame::FrameKind;
use super::protocol::scalar::{Sequence, Text, WireUuid};
use super::protocol::{ControlMessage, DecodeError, strict_json, wire_names};
use super::trust::{MAX_LABEL_BYTES, MemberRole};
use serde::{Deserialize, Serialize};

/// A display name: a label of 1 to [`MAX_LABEL_BYTES`] UTF-8 bytes that is not only whitespace.
pub type DisplayName = Text<MAX_LABEL_BYTES>;

fn check_name(name: &DisplayName) -> Result<(), DecodeError> {
    if name.as_str().trim().is_empty() {
        Err(DecodeError::Schema)
    } else {
        Ok(())
    }
}

/// The guest's request to pair with one session.
// Provisional until P0 freezes the field tables (SPEC-009 D5): field names and order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairRequest {
    /// The pairing operation: a retry with the same operation and key returns the same result.
    pub op: WireUuid,
    pub session: WireUuid,
    /// The label the person chose. Never an identifier, never trusted.
    pub name: DisplayName,
    /// The invitation secret when joining by invitation; absent for a discovery or manual join.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub invitation: Option<InvitationSecret>,
    /// `C = SHA-256(lp("peerspec/1 pairing commit") || n_g)`.
    pub commitment: NonceCommitment,
}

impl ControlMessage for PairRequest {
    const KIND: FrameKind = FrameKind::PairRequest;

    fn check(&self) -> Result<(), DecodeError> {
        check_name(&self.name)
    }
}

/// The host's answer to an acceptable request.
// Provisional until P0 freezes the field tables (SPEC-009 D5): field names and order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairOffer {
    /// The session's authoritative mode, hashed into the comparison code.
    pub mode: JoinMode,
    pub epoch: WireUuid,
    /// The host nonce `n_h`.
    pub nonce: Nonce,
    /// The host's display name, a label.
    pub host: DisplayName,
    /// The guest's key is a known person's: admitted directly after the reveal (D9).
    pub known: bool,
}

impl ControlMessage for PairOffer {
    const KIND: FrameKind = FrameKind::PairOffer;

    fn check(&self) -> Result<(), DecodeError> {
        check_name(&self.host)
    }
}

wire_names! {
    /// Why the host refused a pairing request before any offer. Retired names are never reused.
    // Provisional until P0 freezes the field tables (SPEC-009 D5).
    pub enum DenyReason {
        /// The request names a session this listener does not serve.
        UnknownSession,
        /// The session has ended (Stop sharing).
        SessionEnded,
        /// No open invitation has this secret.
        InvitationUnknown,
        /// The invitation expired.
        InvitationExpired,
        /// The invitation was consumed by an Admit or Decline.
        InvitationConsumed,
        /// The operation or the invitation is bound to another device key.
        OperationConflict,
        /// The session already has the most pending requests.
        PendingLimit,
        /// The name is a known person's label but the key is another device's (D9).
        NameConflict,
        /// The operation admitted this key, but its membership was revoked since.
        Revoked,
    }
}

/// The host's refusal of a request; the connection ends after it.
// Provisional until P0 freezes the field tables (SPEC-009 D5): field names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairDenied {
    pub reason: DenyReason,
}

impl ControlMessage for PairDenied {
    const KIND: FrameKind = FrameKind::PairDenied;
}

/// The guest's nonce `n_g`, revealed after the offer.
// Provisional until P0 freezes the field tables (SPEC-009 D5): field names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairReveal {
    pub nonce: Nonce,
}

impl ControlMessage for PairReveal {
    const KIND: FrameKind = FrameKind::PairReveal;
}

/// The guest app shows the comparison code. Empty object; it carries no part of the code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairCodeShown {}

impl ControlMessage for PairCodeShown {
    const KIND: FrameKind = FrameKind::PairCodeShown;
}

wire_names! {
    /// The state a [`PairStatus`] reports.
    // Provisional until P0 freezes the field tables (SPEC-009 D5).
    pub enum PairState {
        /// The request waits for the host person's Admit or Decline.
        Pending,
    }
}

/// Pairing status while the guest waits; only status, never content, is available before
/// admission.
// Provisional until P0 freezes the field tables (SPEC-009 D5): field names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairStatus {
    pub state: PairState,
}

impl ControlMessage for PairStatus {
    const KIND: FrameKind = FrameKind::PairStatus;
}

wire_names! {
    /// The outcome an [`AdmissionResult`] reports.
    // Provisional until P0 freezes the field tables (SPEC-009 D5).
    pub enum AdmissionState {
        /// The device is a member; the fields of [`Admission`] are present.
        Admitted,
        /// The host declined; nothing is remembered.
        Declined,
        /// The pairing connection's lifetime passed without a decision.
        Expired,
    }
}

/// The membership an `Admitted` result grants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Admission {
    pub member: WireUuid,
    pub role: MemberRole,
    pub session: WireUuid,
    pub epoch: WireUuid,
    pub membership_version: Sequence,
    /// The data listener's port on the address the guest reached the enrollment listener at.
    pub data_port: u16,
}

/// The final pairing message. `Admitted` carries every membership field and the data port;
/// `Declined` and `Expired` carry none.
// Provisional until P0 freezes the field tables (SPEC-009 D5): field names, the flat optional
// layout and `data_port` (the protocol names no way to learn the data listener's port).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdmissionResult {
    pub state: AdmissionState,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub member: Option<WireUuid>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub role: Option<MemberRole>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub session: Option<WireUuid>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub epoch: Option<WireUuid>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub membership_version: Option<Sequence>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub data_port: Option<u16>,
}

impl AdmissionResult {
    /// An `Admitted` result for `admission`.
    pub fn admitted(admission: Admission) -> Self {
        Self {
            state: AdmissionState::Admitted,
            member: Some(admission.member),
            role: Some(admission.role),
            session: Some(admission.session),
            epoch: Some(admission.epoch),
            membership_version: Some(admission.membership_version),
            data_port: Some(admission.data_port),
        }
    }

    /// A `Declined` or `Expired` result.
    pub fn refused(state: AdmissionState) -> Self {
        Self {
            state,
            member: None,
            role: None,
            session: None,
            epoch: None,
            membership_version: None,
            data_port: None,
        }
    }

    /// The membership of an `Admitted` result.
    pub fn admission(&self) -> Option<Admission> {
        Some(Admission {
            member: self.member?,
            role: self.role?,
            session: self.session?,
            epoch: self.epoch?,
            membership_version: self.membership_version?,
            data_port: self.data_port?,
        })
    }
}

impl ControlMessage for AdmissionResult {
    const KIND: FrameKind = FrameKind::AdmissionResult;

    fn check(&self) -> Result<(), DecodeError> {
        let consistent = match self.state {
            AdmissionState::Admitted => self.admission().is_some() && self.data_port != Some(0),
            AdmissionState::Declined | AdmissionState::Expired => {
                *self == Self::refused(self.state)
            }
        };
        if consistent {
            Ok(())
        } else {
            Err(DecodeError::Inconsistent)
        }
    }
}

#[cfg(test)]
#[path = "enrollment_tests.rs"]
mod tests;
