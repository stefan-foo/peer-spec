//! The hash-chained shared event log on the wire (protocol §4, §6): event records, event batches,
//! guest checkpoints and verification of the next record against a checkpoint.
//!
//! A record's identity is its exact encoded bytes. The host stores them and every peer hashes
//! them as received ([`event_record_digest`]), never re-serialized JSON, so later software cannot
//! change old hashes. An [`EventBatch`] therefore carries each record's bytes length-prefixed
//! rather than nested in a JSON array. [`verify_next`] accepts only the next contiguous sequence
//! with the matching previous hash and reports an unknown event kind as [`EventStep::Pause`],
//! which must not advance the checkpoint.
//!
//! Dependency direction: uses `scalar`, `strict_json`, `frame`, `hello` and `crate::digest`.
use super::frame::{self, Frame, FrameKind, FrameLimits};
use super::hello::{ProtocolVersion, ReceiveLimits};
use super::scalar::{Sequence, Sha256Digest, Text, WireUuid};
use super::{ControlMessage, DecodeError, EncodeError, strict_json};
use crate::digest::DigestEncoder;
use serde::de::{self, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};
use std::fmt;

wire_names! {
    /// Durable event kinds this build applies.
    // Provisional until P0 freezes the field tables (SPEC-009 D5): every name and its body.
    pub enum KnownEventKind {
        /// The first record of an authority epoch: binds session, epoch, host key and baseline.
        Genesis,
        MemberAdmitted,
        MemberRoleChanged,
        MemberRevoked,
        SessionEnded,
        DiscussionCreated,
        ConversationPublished,
        MessagePosted,
        MessageCorrected,
        DiscussionRenamed,
        DiscussionResolved,
        DiscussionReopened,
        DiscussionDeleted,
        AnswerPublished,
        ProposalPublished,
        ProposalRejected,
        ProposalAccepted,
        SourceRevisionPublished,
        RunStateChanged,
        /// A shared message's excerpt replies, in the batch of its `MessagePosted` (SPEC-033).
        ExcerptRepliesRecorded,
        /// A side chat's link to its parent message, in the batch of its first message
        /// (SPEC-033).
        SideChatLinked,
    }
}

/// Longest event kind name in UTF-8 bytes.
pub const EVENT_KIND_MAX_BYTES: usize = 64;

/// An event kind as received: one this build knows, or a later one it must not apply.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum EventKind {
    Known(KnownEventKind),
    Unknown(Text<EVENT_KIND_MAX_BYTES>),
}

impl Serialize for EventKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Known(kind) => kind.serialize(serializer),
            Self::Unknown(name) => name.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for EventKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = Text::<EVENT_KIND_MAX_BYTES>::deserialize(deserializer)?;
        Ok(match KnownEventKind::from_name(name.as_str()) {
            Some(kind) => Self::Known(kind),
            None => Self::Unknown(name),
        })
    }
}

/// Who caused an event: the host, an admitted member (from the authenticated transport, never a
/// payload claim) or an unattributed external file change.
// Provisional until P0 freezes the field tables (SPEC-009 D5): `"Host"`, `{"Member": "<uuid>"}`,
// `"External"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum Actor {
    Host,
    Member(WireUuid),
    External,
}

impl<'de> Deserialize<'de> for Actor {
    /// Accepts exactly the serialized forms; serde's derive would also accept `{"Host": null}`.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ActorVisitor;
        impl<'de> Visitor<'de> for ActorVisitor {
            type Value = Actor;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(r#""Host", "External" or {"Member": uuid}"#)
            }
            fn visit_str<E: de::Error>(self, name: &str) -> Result<Actor, E> {
                match name {
                    "Host" => Ok(Actor::Host),
                    "External" => Ok(Actor::External),
                    _ => Err(E::custom("unknown actor")),
                }
            }
            fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Actor, A::Error> {
                let member = match entries.next_key::<String>()?.as_deref() {
                    Some("Member") => entries.next_value::<WireUuid>()?,
                    _ => return Err(de::Error::custom("unknown actor")),
                };
                match entries.next_key::<String>()? {
                    None => Ok(Actor::Member(member)),
                    Some(_) => Err(de::Error::custom("unknown actor")),
                }
            }
        }
        deserializer.deserialize_any(ActorVisitor)
    }
}

/// One committed shared event. Records are durable: unknown fields are refused, and only an
/// unknown `kind` is tolerated (as a pause).
// Provisional until P0 freezes the field tables (SPEC-009 D5): field names and order, genesis at
// sequence 0 with an all-zero previous hash, host time as milliseconds since the Unix epoch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventRecord {
    pub v: ProtocolVersion,
    pub session: WireUuid,
    pub epoch: WireUuid,
    /// The host sequence, increasing by one per record from 0 (genesis).
    pub seq: Sequence,
    pub event_id: WireUuid,
    /// The digest of the previous record; [`Sha256Digest::ZERO`] for genesis.
    pub prev_hash: Sha256Digest,
    pub kind: EventKind,
    pub actor: Actor,
    /// Host commit time in milliseconds since the Unix epoch; display only, never ordering.
    pub recorded_at_ms: Sequence,
    /// Kind-specific body: identities, versions and object references; oversized content is an
    /// object reference.
    #[serde(serialize_with = "strict_json::canonical_object")]
    pub body: Map<String, Value>,
}

impl EventRecord {
    /// Decodes one record's exact bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        strict_json::decode(bytes)
    }

    /// Encodes the record. The host stores these bytes; they are the record's identity.
    pub fn encode(&self) -> Result<Vec<u8>, EncodeError> {
        serde_json::to_vec(self).map_err(|_| EncodeError::Serialize)
    }

    /// The record's chained digest ([`event_record_digest`]) over its encoded bytes.
    pub fn chain_digest(&self) -> Result<Sha256Digest, EncodeError> {
        let bytes = self.encode()?;
        let text = std::str::from_utf8(&bytes).map_err(|_| EncodeError::Serialize)?;
        Ok(event_record_digest(&self.prev_hash, text))
    }

    /// The body as the kind's typed body `T`.
    pub fn body_as<T: de::DeserializeOwned>(&self) -> Result<T, serde_json::Error> {
        serde_json::from_value(Value::Object(self.body.clone()))
    }
}

/// The chained digest of one record: `digest-v2` domain `lan-event-record-v1` over the previous
/// record's digest (lowercase hex text) and the record's exact bytes (text).
pub fn event_record_digest(prev_hash: &Sha256Digest, record: &str) -> Sha256Digest {
    let mut encoder = DigestEncoder::new("lan-event-record-v1");
    encoder.text(&prev_hash.to_string()).text(record);
    Sha256Digest(encoder.finish_bytes())
}

/// A guest's position in the log: the next sequence it may apply and the digest it must chain
/// to. Advances only by applying a verified record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChainPosition {
    pub next_seq: u64,
    pub prev_hash: Sha256Digest,
}

impl ChainPosition {
    /// Before the genesis record.
    pub const GENESIS: Self = Self {
        next_seq: 0,
        prev_hash: Sha256Digest::ZERO,
    };
}

/// The result of verifying the next record.
#[derive(Debug, Clone, PartialEq)]
pub enum EventStep {
    /// Apply `record` and its effects in one transaction that also stores `next`.
    Apply {
        record: Box<EventRecord>,
        hash: Sha256Digest,
        next: ChainPosition,
    },
    /// The record chains correctly but its kind is unknown: pause synchronization at the current
    /// position; do not apply it or advance the checkpoint.
    Pause {
        seq: u64,
        kind: Text<EVENT_KIND_MAX_BYTES>,
    },
}

/// Why a record cannot be applied at the current position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChainError {
    /// The record's bytes are invalid.
    Malformed(DecodeError),
    /// The record belongs to another session or epoch.
    ForeignSession,
    /// A record at or before the checkpoint: compare its digest with the stored one; identical
    /// bytes are a harmless duplicate, different bytes are `HistoryMismatch`.
    AlreadyApplied { seq: u64 },
    /// Records are missing before this one: request bounded catch-up, never apply speculatively.
    Gap { expected: u64, received: u64 },
    /// The record is at the next sequence but chains to another history (`HistoryMismatch`).
    PreviousHashMismatch { seq: u64 },
    /// The sequence space of the epoch is exhausted.
    SequenceExhausted,
}

impl fmt::Display for ChainError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed(error) => write!(formatter, "malformed event record: {error}"),
            Self::ForeignSession => formatter.write_str("event record of another session"),
            Self::AlreadyApplied { seq } => write!(formatter, "event {seq} already applied"),
            Self::Gap { expected, received } => {
                write!(formatter, "expected event {expected}, received {received}")
            }
            Self::PreviousHashMismatch { seq } => {
                write!(formatter, "event {seq} chains to another history")
            }
            Self::SequenceExhausted => formatter.write_str("event sequence exhausted"),
        }
    }
}

impl std::error::Error for ChainError {}

/// Verifies `bytes` as the next record of `session`/`epoch` after `position`.
pub fn verify_next(
    position: &ChainPosition,
    session: &WireUuid,
    epoch: &WireUuid,
    bytes: &[u8],
) -> Result<EventStep, ChainError> {
    let text =
        std::str::from_utf8(bytes).map_err(|_| ChainError::Malformed(DecodeError::InvalidUtf8))?;
    let record: EventRecord = strict_json::decode_str(text).map_err(ChainError::Malformed)?;
    if record.session != *session || record.epoch != *epoch {
        return Err(ChainError::ForeignSession);
    }
    let seq = record.seq.0;
    if seq < position.next_seq {
        return Err(ChainError::AlreadyApplied { seq });
    }
    if seq > position.next_seq {
        return Err(ChainError::Gap {
            expected: position.next_seq,
            received: seq,
        });
    }
    if record.prev_hash != position.prev_hash {
        return Err(ChainError::PreviousHashMismatch { seq });
    }
    if let EventKind::Unknown(kind) = &record.kind {
        return Ok(EventStep::Pause {
            seq,
            kind: kind.clone(),
        });
    }
    let hash = event_record_digest(&record.prev_hash, text);
    let next = ChainPosition {
        next_seq: seq.checked_add(1).ok_or(ChainError::SequenceExhausted)?,
        prev_hash: hash,
    };
    Ok(EventStep::Apply {
        record: Box::new(record),
        hash,
        next,
    })
}

/// A batch of exact record bytes, borrowed from its frame.
///
/// Payload: event count (u16, big-endian, at least 1 and at most the negotiated
/// `event_batch_events`), then per record its length (u32, big-endian, at least 1) and bytes.
// Provisional until P0 freezes the field tables (SPEC-009 D5): this binary layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EventBatch<'a> {
    count: usize,
    records: &'a [u8],
}

impl<'a> EventBatch<'a> {
    /// Checks the batch layout; records are decoded one by one with [`verify_next`].
    pub fn decode(frame: Frame<'a>, limits: &ReceiveLimits) -> Result<Self, DecodeError> {
        if frame.kind != FrameKind::EventBatch {
            return Err(DecodeError::WrongKind {
                expected: FrameKind::EventBatch,
                actual: frame.kind,
            });
        }
        let Some((count, records)) = frame.payload.split_first_chunk::<2>() else {
            return Err(DecodeError::BatchMalformed);
        };
        let count = usize::from(u16::from_be_bytes(*count));
        check_count(count, limits)?;
        let mut remaining = records;
        for _ in 0..count {
            remaining = split_record(remaining)
                .ok_or(DecodeError::BatchMalformed)?
                .1;
        }
        if !remaining.is_empty() {
            return Err(DecodeError::BatchMalformed);
        }
        Ok(Self { count, records })
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// The records' exact bytes in sequence order.
    pub fn records(&self) -> impl Iterator<Item = &'a [u8]> + 'a {
        let mut remaining = self.records;
        std::iter::from_fn(move || {
            let (record, rest) = split_record(remaining)?;
            remaining = rest;
            Some(record)
        })
    }

    /// Appends one batch frame holding `records` to `out`.
    pub fn encode(
        records: &[&[u8]],
        limits: &ReceiveLimits,
        frame_limits: &FrameLimits,
        out: &mut Vec<u8>,
    ) -> Result<(), EncodeError> {
        check_count(records.len(), limits).map_err(EncodeError::Invalid)?;
        let count = u16::try_from(records.len()).map_err(|_| {
            EncodeError::Invalid(DecodeError::BatchTooManyEvents {
                count: records.len(),
                limit: limits.event_batch_events,
            })
        })?;
        let lengths = records
            .iter()
            .map(|record| {
                u32::try_from(record.len())
                    .ok()
                    .filter(|length| *length > 0)
            })
            .collect::<Option<Vec<_>>>()
            .ok_or(EncodeError::Invalid(DecodeError::BatchMalformed))?;
        frame::encode_with(out, FrameKind::EventBatch, frame_limits, |buffer| {
            buffer.extend_from_slice(&count.to_be_bytes());
            for (record, length) in records.iter().zip(lengths) {
                buffer.extend_from_slice(&length.to_be_bytes());
                buffer.extend_from_slice(record);
            }
            Ok(())
        })
    }
}

fn check_count(count: usize, limits: &ReceiveLimits) -> Result<(), DecodeError> {
    if count == 0 {
        return Err(DecodeError::BatchEmpty);
    }
    if count > limits.event_batch_events as usize {
        return Err(DecodeError::BatchTooManyEvents {
            count,
            limit: limits.event_batch_events,
        });
    }
    Ok(())
}

/// Splits one length-prefixed, non-empty record off `input`.
fn split_record(input: &[u8]) -> Option<(&[u8], &[u8])> {
    let (length, rest) = input.split_first_chunk::<4>()?;
    let length = u32::from_be_bytes(*length) as usize;
    if length == 0 || length > rest.len() {
        return None;
    }
    Some(rest.split_at(length))
}

/// A guest's durable application point (`AppliedThrough`): the last applied sequence and its
/// record digest.
// Provisional until P0 freezes the field tables (SPEC-009 D5): field names and order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Checkpoint {
    pub session: WireUuid,
    pub epoch: WireUuid,
    pub seq: Sequence,
    pub hash: Sha256Digest,
}

impl ControlMessage for Checkpoint {
    const KIND: FrameKind = FrameKind::Checkpoint;
}

#[cfg(test)]
#[path = "events_tests.rs"]
mod tests;
