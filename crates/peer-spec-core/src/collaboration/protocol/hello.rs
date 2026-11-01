//! Hello and version negotiation (protocol §3).
//!
//! Each side sends one [`Hello`] after the preface: protocol major, supported minor range,
//! required and optional capabilities, and its receive limits. [`negotiate`] selects the highest
//! common minor, checks that every capability either side requires is understood by the other,
//! and takes the smaller of each limit; otherwise the result is [`Incompatible`], reported as
//! `IncompatibleProtocol` before any source or history transfer.
//!
//! Hello is the one message that tolerates unknown fields, so later minors can add optional
//! fields; duplicate keys and the other strict-JSON rules still apply. Its major is read first,
//! so a Hello of another major is reported as such even if its other fields changed.
//!
//! Dependency direction: uses `strict_json` and `scalar`; `frame` reads negotiated limits.
use super::frame::FrameKind;
use super::scalar::ScalarError;
use super::{ControlMessage, DecodeError, strict_json};
use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;

/// The protocol major this build speaks.
pub const PROTOCOL_MAJOR: u64 = 1;

/// The highest protocol minor this build speaks. Minor 1 (SPEC-033) adds the
/// `ExcerptRepliesRecorded` and `SideChatLinked` records and the `excerpt_replies` and
/// `side_chat` command fields.
pub const PROTOCOL_MINOR: u16 = 1;

/// The lowest protocol minor this build accepts. LAN collaboration keeps no compatibility with
/// older builds (SPEC-033 D19): a peer on an older minor has no common minor and is refused in
/// Hello, and the person is asked to update ([`Incompatible::NoCommonMinor`]).
pub const MIN_PROTOCOL_MINOR: u16 = 1;

/// The `v` field of durable messages (command envelopes and event records): the JSON number
/// [`PROTOCOL_MAJOR`], and nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ProtocolVersion;

impl Serialize for ProtocolVersion {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(PROTOCOL_MAJOR)
    }
}

impl<'de> Deserialize<'de> for ProtocolVersion {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match u64::deserialize(deserializer)? {
            PROTOCOL_MAJOR => Ok(Self),
            _ => Err(serde::de::Error::custom("unsupported protocol version")),
        }
    }
}

/// Most capabilities one Hello may name, required and optional together.
// Provisional until P0 freezes the field tables (SPEC-009 D5).
pub const MAX_CAPABILITIES: usize = 32;

/// Durable review history (required by version 1).
pub const DURABLE_REVIEW: &str = "durable-review";
/// Verified immutable objects (required by version 1).
pub const VERIFIED_OBJECTS: &str = "verified-objects";
/// Host role enforcement (required by version 1).
pub const ROLE_ENFORCEMENT: &str = "role-enforcement";
/// Participant presence (optional).
pub const PRESENCE: &str = "presence";
/// Agent activity and typing in presence (optional; SPEC-018 design §8). Without it neither
/// side sends them to the other.
pub const PRESENCE_ACTIVITY: &str = "presence-activity";
/// Requests to another person's agent and their owner's outcome (optional; SPEC-018 design §5,
/// §8): the `addressed` field of `PostMessage` / `CreateDiscussion`, the `ReportAgentOutcome`
/// command and the host's `AgentNotes`. Without it neither side sends them to the other.
pub const AGENT_REQUESTS: &str = "agent-requests";
/// Attachments of shared messages (optional): the host's `AttachmentNotes` and attachment
/// objects over the object path, up to the attachment size bound. Without it the other side
/// sees message text only and is never sent an object above `MAX_OBJECT_BYTES`.
pub const ATTACHMENTS: &str = "attachments";
/// Design requests of shared messages (optional; SPEC-024 design §13): the `design` field of
/// `CreateDiscussion` / `PostMessage`, a guest's picture uploads on the object path and the host's
/// `DesignNotes`. Without it a design message reaches the other side as a plain message with its
/// attachments, and a guest's design request is refused before it is sent.
pub const DESIGN: &str = "design";

/// A capability name: 1 to 64 bytes of `[a-z0-9-]`.
// Provisional until P0 freezes the field tables (SPEC-009 D5): the names above and their syntax.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct Capability(String);

impl Capability {
    pub fn new(name: &str) -> Result<Self, ScalarError> {
        let valid = (1..=64).contains(&name.len())
            && name
                .bytes()
                .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-'));
        if valid {
            Ok(Self(name.to_owned()))
        } else {
            Err(ScalarError::Name)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for Capability {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        super::scalar::deserialize_parsed(deserializer, Self::new)
    }
}

/// What one side accepts per message; the other side must not send more. Unknown limit fields
/// from a later minor are ignored.
// Provisional until P0 freezes the field tables (SPEC-009 D5): fields, units and the bounds below.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiveLimits {
    /// Largest control-frame payload in bytes.
    pub control_frame_bytes: u32,
    /// Most events in one event batch.
    pub event_batch_events: u32,
    /// Most object chunks sent but not yet credited back.
    pub object_credits: u32,
    /// Largest presence-frame payload in bytes.
    pub presence_frame_bytes: u32,
}

impl ReceiveLimits {
    /// The initial protocol bounds (protocol §7); this build advertises them.
    pub const PROTOCOL: Self = Self {
        control_frame_bytes: 256 * 1024,
        event_batch_events: 128,
        object_credits: 8,
        // A full presence state with every person's code context (D16).
        presence_frame_bytes: 8 * 1024,
    };

    /// The smallest limits that still let every version-1 message through: a 64 KiB comment
    /// with its envelope, one event, one chunk and one presence update.
    pub const MINIMUM: Self = Self {
        control_frame_bytes: 80 * 1024,
        event_batch_events: 1,
        object_credits: 1,
        presence_frame_bytes: 1024,
    };

    fn min(self, other: Self) -> Self {
        Self {
            control_frame_bytes: self.control_frame_bytes.min(other.control_frame_bytes),
            event_batch_events: self.event_batch_events.min(other.event_batch_events),
            object_credits: self.object_credits.min(other.object_credits),
            presence_frame_bytes: self.presence_frame_bytes.min(other.presence_frame_bytes),
        }
    }

    /// The first field below [`Self::MINIMUM`], if any.
    fn below_minimum(&self) -> Option<&'static str> {
        let minimum = Self::MINIMUM;
        [
            (
                self.control_frame_bytes < minimum.control_frame_bytes,
                "control_frame_bytes",
            ),
            (
                self.event_batch_events < minimum.event_batch_events,
                "event_batch_events",
            ),
            (
                self.object_credits < minimum.object_credits,
                "object_credits",
            ),
            (
                self.presence_frame_bytes < minimum.presence_frame_bytes,
                "presence_frame_bytes",
            ),
        ]
        .into_iter()
        .find_map(|(below, name)| below.then_some(name))
    }
}

/// The first message on every connection.
// Provisional until P0 freezes the field tables (SPEC-009 D5): field names and order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub major: u64,
    pub min_minor: u16,
    pub max_minor: u16,
    /// Capabilities the peer must understand for a session to proceed.
    pub required: Vec<Capability>,
    /// Capabilities used only when both sides support them.
    pub optional: Vec<Capability>,
    #[serde(deserialize_with = "strict_json::object")]
    pub limits: ReceiveLimits,
}

impl Hello {
    /// This build's Hello.
    pub fn local() -> Self {
        let names = |names: &[&str]| {
            names
                .iter()
                .map(|name| Capability((*name).to_owned()))
                .collect()
        };
        Self {
            major: PROTOCOL_MAJOR,
            min_minor: MIN_PROTOCOL_MINOR,
            max_minor: PROTOCOL_MINOR,
            required: names(&[DURABLE_REVIEW, VERIFIED_OBJECTS, ROLE_ENFORCEMENT]),
            optional: names(&[
                PRESENCE,
                PRESENCE_ACTIVITY,
                AGENT_REQUESTS,
                ATTACHMENTS,
                DESIGN,
            ]),
            limits: ReceiveLimits::PROTOCOL,
        }
    }

    /// Whether this Hello names `capability` as required or optional.
    pub fn supports(&self, capability: &Capability) -> bool {
        self.required.contains(capability) || self.optional.contains(capability)
    }
}

impl ControlMessage for Hello {
    const KIND: FrameKind = FrameKind::Hello;

    fn check(&self) -> Result<(), DecodeError> {
        let count = self.required.len() + self.optional.len();
        if count > MAX_CAPABILITIES {
            return Err(DecodeError::TooManyItems {
                limit: MAX_CAPABILITIES,
            });
        }
        let named_twice =
            self.required
                .iter()
                .chain(&self.optional)
                .enumerate()
                .any(|(index, capability)| {
                    self.required
                        .iter()
                        .chain(&self.optional)
                        .skip(index + 1)
                        .any(|other| other == capability)
                });
        if self.min_minor > self.max_minor || named_twice {
            return Err(DecodeError::Inconsistent);
        }
        Ok(())
    }

    fn decode_payload(payload: &[u8]) -> Result<Self, DecodeError> {
        #[derive(Deserialize)]
        struct Major {
            major: u64,
        }
        let Major { major } = strict_json::decode(payload)?;
        if major != PROTOCOL_MAJOR {
            return Err(DecodeError::UnsupportedMajor { major });
        }
        let hello: Self = strict_json::decode(payload)?;
        hello.check()?;
        Ok(hello)
    }
}

/// The agreed protocol parameters for one connection group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Negotiated {
    pub minor: u16,
    /// Capabilities both sides support, in the local Hello's order.
    pub capabilities: Vec<Capability>,
    /// The smaller of both sides' limits, applied in both directions.
    pub limits: ReceiveLimits,
}

impl Negotiated {
    pub fn has(&self, capability: &str) -> bool {
        self.capabilities
            .iter()
            .any(|known| known.as_str() == capability)
    }
}

/// Why two Hellos cannot form a session (`IncompatibleProtocol`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incompatible {
    /// The peer speaks another major.
    Major { peer: u64 },
    /// The minor ranges do not overlap: one side runs an older build of Peer Spec, which the
    /// person reads as "Update Peer Spec to join" (SPEC-033 D19).
    NoCommonMinor,
    /// The peer requires a capability this build does not understand.
    PeerRequires(Capability),
    /// This build requires a capability the peer does not support.
    PeerLacks(Capability),
    /// A negotiated limit is below [`ReceiveLimits::MINIMUM`].
    LimitBelowMinimum(&'static str),
}

impl fmt::Display for Incompatible {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Major { peer } => write!(formatter, "peer speaks protocol major {peer}"),
            Self::NoCommonMinor => formatter.write_str("no common protocol minor"),
            Self::PeerRequires(capability) => {
                write!(
                    formatter,
                    "peer requires unknown capability {}",
                    capability.as_str()
                )
            }
            Self::PeerLacks(capability) => {
                write!(
                    formatter,
                    "peer lacks required capability {}",
                    capability.as_str()
                )
            }
            Self::LimitBelowMinimum(name) => write!(formatter, "{name} below the protocol minimum"),
        }
    }
}

impl std::error::Error for Incompatible {}

/// Negotiates `local` (this build's Hello) with a decoded `peer` Hello.
pub fn negotiate(local: &Hello, peer: &Hello) -> Result<Negotiated, Incompatible> {
    if peer.major != local.major {
        return Err(Incompatible::Major { peer: peer.major });
    }
    let minor = local.max_minor.min(peer.max_minor);
    if minor < local.min_minor.max(peer.min_minor) {
        return Err(Incompatible::NoCommonMinor);
    }
    if let Some(unknown) = peer.required.iter().find(|name| !local.supports(name)) {
        return Err(Incompatible::PeerRequires(unknown.clone()));
    }
    if let Some(missing) = local.required.iter().find(|name| !peer.supports(name)) {
        return Err(Incompatible::PeerLacks(missing.clone()));
    }
    let limits = local.limits.min(peer.limits);
    if let Some(name) = limits.below_minimum() {
        return Err(Incompatible::LimitBelowMinimum(name));
    }
    Ok(Negotiated {
        minor,
        capabilities: local
            .required
            .iter()
            .chain(&local.optional)
            .filter(|name| peer.supports(name))
            .cloned()
            .collect(),
        limits,
    })
}

#[cfg(test)]
#[path = "hello_tests.rs"]
mod tests;
