//! Connection groups (SPEC-009 protocol §3): the attach messages of the data listener and the
//! group token.
//!
//! After admission a guest opens three connections to the data listener: control, objects and
//! presence. Each sends one [`GroupAttach`] after Hello. The control attach names no token; the
//! host answers with a fresh random [`GroupToken`] bound to the member, session and epoch. The
//! object and presence attaches present that token over a connection authenticated with the same
//! device key within the attach window (60 seconds). The host answers each accepted attach with
//! [`GroupAccepted`] and refuses anything else with an `ErrorMessage` before closing.
//!
//! Dependency direction: uses the codec (`protocol`) and `zeroize`; used by the host session and
//! the guest join.
use super::protocol::frame::FrameKind;
use super::protocol::scalar::{Sha256Digest, WireUuid};
use super::protocol::{ControlMessage, DecodeError, strict_json, wire_names};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::time::Duration;
use zeroize::Zeroize;

/// How long a group token admits object and presence attaches after the control attach.
pub const GROUP_ATTACH_WINDOW: Duration = Duration::from_secs(60);

wire_names! {
    /// Which connection of a group an attach opens.
    // Provisional until P0 freezes the field tables (SPEC-009 D5).
    pub enum GroupPath {
        Control,
        Objects,
        Presence,
    }
}

/// A random 256-bit connection-group token. Redacted in `Debug`, wiped on drop. Possession alone
/// grants nothing: the host accepts it only over a connection authenticated with the member's
/// device key.
#[derive(Clone, PartialEq, Eq)]
pub struct GroupToken(pub(crate) [u8; 32]);

impl GroupToken {
    /// A token from the system random generator; `None` when the generator fails.
    pub fn random() -> Option<Self> {
        let mut bytes = [0; 32];
        SystemRandom::new().fill(&mut bytes).ok()?;
        Some(Self(bytes))
    }
}

impl Drop for GroupToken {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl fmt::Debug for GroupToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("GroupToken(..)")
    }
}

// The 32 bytes travel in the codec's lowercase-hex digest form.
// Provisional until P0 freezes the field tables (SPEC-009 D5).
impl Serialize for GroupToken {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Sha256Digest(self.0).serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for GroupToken {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Sha256Digest::deserialize(deserializer).map(|digest| Self(digest.0))
    }
}

/// The first frame after Hello on a data connection.
///
/// A control attach carries no token; an object or presence attach carries the group token.
// Provisional until P0 freezes the field tables (SPEC-009 D5): field names and order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupAttach {
    pub session: WireUuid,
    pub epoch: WireUuid,
    pub path: GroupPath,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub token: Option<GroupToken>,
}

impl ControlMessage for GroupAttach {
    const KIND: FrameKind = FrameKind::GroupAttach;

    fn check(&self) -> Result<(), DecodeError> {
        if (self.path == GroupPath::Control) == self.token.is_some() {
            Err(DecodeError::Inconsistent)
        } else {
            Ok(())
        }
    }
}

/// The host's acceptance of an attach. The token is present exactly for the control attach.
// Provisional until P0 freezes the field tables (SPEC-009 D5): field names and order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupAccepted {
    /// The authenticated member, from the host's records.
    pub member: WireUuid,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub token: Option<GroupToken>,
}

impl ControlMessage for GroupAccepted {
    const KIND: FrameKind = FrameKind::GroupAccepted;
}

#[cfg(test)]
#[path = "group_tests.rs"]
mod tests;
