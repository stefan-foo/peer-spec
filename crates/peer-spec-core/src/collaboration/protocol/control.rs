//! Error and heartbeat messages (protocol §4, §6) and the stable failure categories.
//!
//! Dependency direction: uses `scalar` and `strict_json`; `command` reuses [`ErrorCategory`].
use super::frame::FrameKind;
use super::scalar::{Text, WireUuid};
use super::{ControlMessage, strict_json};
use serde::{Deserialize, Serialize};

wire_names! {
    /// Stable failure categories (protocol §4). Retired names are never reused.
    pub enum ErrorCategory {
        FeatureDisabled,
        NotAdmitted,
        Revoked,
        RoleDenied,
        SessionEnded,
        IncompatibleProtocol,
        OperationConflict,
        StaleReview,
        SourceReserved,
        RecoveryRequired,
        HistoryMismatch,
        AuthorityContinuityLost,
        ReceiptUnavailable,
        InvalidFrame,
        ObjectUnavailable,
        IntegrityFailed,
        LimitExceeded,
        StorageUnavailable,
        ReachabilityFailed,
        /// A message tagged another person's agent in a discussion where its owner has not
        /// introduced it (SPEC-018 REQ-115.1; `agent-requests` only).
        AgentNotIntroduced,
    }
}

impl ErrorCategory {
    /// Whether a failed command with this category is transient: the host answers it without
    /// storing a receipt (its storage is unavailable, a source operation must recover first, or
    /// the source is reserved), so the same operation may succeed when it is sent again. Every
    /// other failure of a command is definitive. The host stores no receipt for a transient
    /// category and a guest keeps such a command queued and sends it again under the same
    /// operation; this is the one place that decides which categories are transient.
    pub fn is_transient(self) -> bool {
        matches!(
            self,
            Self::StorageUnavailable | Self::RecoveryRequired | Self::SourceReserved
        )
    }
}

wire_names! {
    /// What the receiver of an error may do next (protocol §4).
    // Provisional until P0 freezes the field tables (SPEC-009 D5).
    pub enum Retry {
        /// The same request may be sent again explicitly.
        Safe,
        /// Retrying blindly is unsafe; reconcile state (look up the operation, resume) first.
        Reconcile,
    }
}

/// Largest error detail in UTF-8 bytes.
// Provisional until P0 freezes the field tables (SPEC-009 D5).
pub const ERROR_DETAIL_MAX_BYTES: usize = 512;

/// A failure report. Details are bounded and must contain no secret, private path or content.
// Provisional until P0 freezes the field tables (SPEC-009 D5): field names and order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ErrorMessage {
    pub category: ErrorCategory,
    pub retry: Retry,
    /// The operation this error answers, when it answers one.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub op: Option<WireUuid>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub detail: Option<Text<ERROR_DETAIL_MAX_BYTES>>,
}

impl ControlMessage for ErrorMessage {
    const KIND: FrameKind = FrameKind::Error;
}

/// Control liveness, sent every 2 seconds while connected (protocol §6). Empty object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Heartbeat {}

impl ControlMessage for Heartbeat {
    const KIND: FrameKind = FrameKind::Heartbeat;
}
