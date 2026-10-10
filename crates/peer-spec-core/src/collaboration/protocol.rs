//! The LAN control-protocol codec, version 1 (SPEC-009 `protocol.md` §3, §4, §7 and §8; D5).
//!
//! Turns bytes received from a peer into typed, bounded protocol values and back, without any
//! transport: the connection preface and frames ([`frame`]), strict control JSON
//! ([`strict_json`]), wire scalars ([`scalar`]), Hello and version negotiation ([`hello`]),
//! commands, receipts and the command-input digest ([`command`]), errors and heartbeat
//! ([`control`]), the hash-chained event log with its batches and checkpoints ([`events`]),
//! resume and object transfer ([`replication`]) and presence ([`presence`]).
//!
//! Every decoder checks a peer-declared size against its bound before allocating, never panics on
//! input and reports a typed error. Errors carry no peer text except bounded protocol names, so
//! they can be logged. Encoded bytes and digests depend only on field values, never on serde_json
//! features (`preserve_order`) or platform hashing, so golden vectors are identical on every
//! target.
//!
//! Status: not frozen. Field tables and kind numbers that `protocol.md` leaves open are marked
//! `Provisional until P0 freezes the field tables (SPEC-009 D5)` where they are defined.
//!
//! Dependency direction: leaf over `serde`, `serde_json`, `uuid` and `crate::digest`, except that
//! [`presence`] carries the shared `PresenceEntry` of `collaboration::share`.
use std::fmt;

/// Defines a closed set of wire names: a unit enum whose variant names are its exact JSON
/// strings, with strict (unknown-name-refusing) serde implementations.
macro_rules! wire_names {
    ($(#[$meta:meta])* $vis:vis enum $name:ident { $($(#[$variant_meta:meta])* $variant:ident,)+ }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        $vis enum $name {
            $($(#[$variant_meta])* $variant,)+
        }

        impl $name {
            /// Every value, in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            /// The exact wire name.
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => stringify!($variant),)+
                }
            }

            /// The value with this exact wire name, if it is one of this version's names.
            pub fn from_name(name: &str) -> Option<Self> {
                match name {
                    $(stringify!($variant) => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }

        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let name = String::deserialize(deserializer)?;
                Self::from_name(&name).ok_or_else(|| {
                    serde::de::Error::custom(concat!("unknown ", stringify!($name)))
                })
            }
        }
    };
}

// Lets the enrollment and connection-group message tables outside the codec define their wire
// names the same way.
pub(crate) use wire_names;

pub mod command;
pub mod control;
pub mod events;
pub mod frame;
pub mod hello;
pub mod presence;
pub mod replication;
pub mod scalar;
pub mod strict_json;

use control::ErrorCategory;
use frame::{Frame, FrameKind, FrameLimits};

/// Why a received payload was refused. Fatal for the message; the caller answers with
/// [`Self::category`] and decides whether the connection survives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    /// The payload is not UTF-8.
    InvalidUtf8,
    /// The payload is not one JSON value (syntax, truncation, lone surrogate, overflowing float).
    Syntax,
    /// The JSON does not match the message's field table: a missing, unknown or mistyped field,
    /// an unknown enum name or an invalid scalar.
    Schema,
    /// An object repeats a key, compared after unescaping.
    DuplicateKey,
    /// Containers nest deeper than [`strict_json::MAX_JSON_DEPTH`].
    TooDeep,
    /// A JSON number is negative, fractional, exponential or above
    /// [`strict_json::MAX_SAFE_INTEGER`].
    NumberOutOfRange,
    /// Fields contradict each other (for example a committed receipt without a sequence).
    Inconsistent,
    /// A list holds more items than its bound.
    TooManyItems { limit: usize },
    /// A Hello names a protocol major this build does not speak.
    UnsupportedMajor { major: u64 },
    /// The frame holds another message kind than the one requested.
    WrongKind {
        expected: FrameKind,
        actual: FrameKind,
    },
    /// An event batch's binary layout is broken: truncated, trailing bytes or an empty record.
    BatchMalformed,
    /// An event batch has no events.
    BatchEmpty,
    /// An event batch holds more events than negotiated.
    BatchTooManyEvents { count: usize, limit: u32 },
    /// An object chunk frame is shorter than its fixed header.
    ChunkTruncated,
    /// An object chunk carries no data or more than [`frame::CHUNK_SIZE`] bytes.
    ChunkSize { length: usize },
}

impl DecodeError {
    /// The stable failure category reported to the peer (protocol §4).
    pub fn category(self) -> ErrorCategory {
        match self {
            Self::UnsupportedMajor { .. } => ErrorCategory::IncompatibleProtocol,
            Self::TooManyItems { .. } | Self::BatchTooManyEvents { .. } => {
                ErrorCategory::LimitExceeded
            }
            _ => ErrorCategory::InvalidFrame,
        }
    }

    fn from_json(error: &serde_json::Error) -> Self {
        match error.classify() {
            serde_json::error::Category::Data => Self::Schema,
            _ => Self::Syntax,
        }
    }
}

impl fmt::Display for DecodeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUtf8 => formatter.write_str("payload is not UTF-8"),
            Self::Syntax => formatter.write_str("payload is not valid JSON"),
            Self::Schema => formatter.write_str("payload does not match the field table"),
            Self::DuplicateKey => formatter.write_str("duplicate JSON key"),
            Self::TooDeep => formatter.write_str("JSON nests too deeply"),
            Self::NumberOutOfRange => formatter.write_str("JSON number out of range"),
            Self::Inconsistent => formatter.write_str("fields contradict each other"),
            Self::TooManyItems { limit } => write!(formatter, "more than {limit} items"),
            Self::UnsupportedMajor { major } => {
                write!(formatter, "unsupported protocol major {major}")
            }
            Self::WrongKind { expected, actual } => {
                write!(
                    formatter,
                    "expected a {expected:?} frame, received {actual:?}"
                )
            }
            Self::BatchMalformed => formatter.write_str("malformed event batch"),
            Self::BatchEmpty => formatter.write_str("empty event batch"),
            Self::BatchTooManyEvents { count, limit } => {
                write!(formatter, "event batch holds {count} events, limit {limit}")
            }
            Self::ChunkTruncated => formatter.write_str("object chunk header truncated"),
            Self::ChunkSize { length } => write!(formatter, "object chunk of {length} bytes"),
        }
    }
}

impl std::error::Error for DecodeError {}

/// Why an outgoing message was not encoded. The output buffer is left as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodeError {
    /// The connection's current limits do not allow this kind.
    KindNotAllowed(FrameKind),
    /// The payload exceeds the kind's negotiated bound; send it as an object instead.
    TooLarge {
        kind: FrameKind,
        payload: usize,
        limit: u32,
    },
    /// The message breaks a rule its receiver enforces.
    Invalid(DecodeError),
    /// serde_json refused the value (not reachable for this module's types).
    Serialize,
}

impl fmt::Display for EncodeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::KindNotAllowed(kind) => write!(formatter, "{kind:?} frames are not allowed here"),
            Self::TooLarge {
                kind,
                payload,
                limit,
            } => write!(
                formatter,
                "{kind:?} payload of {payload} bytes exceeds {limit}"
            ),
            Self::Invalid(error) => write!(formatter, "invalid message: {error}"),
            Self::Serialize => formatter.write_str("message could not be serialized"),
        }
    }
}

impl std::error::Error for EncodeError {}

/// A JSON control message carried in frames of one [`FrameKind`].
///
/// Decoding applies [`strict_json`] and the type's cross-field rules; encoding applies the same
/// rules first, so this build never sends what it would refuse.
pub trait ControlMessage: serde::Serialize + serde::de::DeserializeOwned {
    /// The frame kind that carries this message.
    const KIND: FrameKind;

    /// Checks rules the field types cannot express.
    fn check(&self) -> Result<(), DecodeError> {
        Ok(())
    }

    /// Decodes and checks one payload of this kind.
    fn decode_payload(payload: &[u8]) -> Result<Self, DecodeError> {
        let message: Self = strict_json::decode(payload)?;
        message.check()?;
        Ok(message)
    }

    /// Decodes a frame, refusing frames of another kind.
    fn decode(frame: Frame<'_>) -> Result<Self, DecodeError> {
        if frame.kind != Self::KIND {
            return Err(DecodeError::WrongKind {
                expected: Self::KIND,
                actual: frame.kind,
            });
        }
        Self::decode_payload(frame.payload)
    }

    /// Appends this message as one frame to `out` within `limits`.
    fn encode(&self, limits: &FrameLimits, out: &mut Vec<u8>) -> Result<(), EncodeError> {
        self.check().map_err(EncodeError::Invalid)?;
        frame::encode_with(out, Self::KIND, limits, |buffer| {
            serde_json::to_writer(buffer, self).map_err(|_| EncodeError::Serialize)
        })
    }
}
