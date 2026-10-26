//! Connection preface and frames (protocol §3).
//!
//! A connection starts with the 4-byte preface `PSP1`. Each frame is a 4-byte unsigned big-endian
//! length, a 1-byte [`FrameKind`] and that kind's payload; the length counts the kind byte and the
//! payload, not itself. [`FrameDecoder`] checks a declared length against the connection's
//! [`FrameLimits`] as soon as the length bytes arrive, before buffering the payload, and never
//! holds more than one maximal frame, so peer-declared sizes cannot drive allocation. Results do
//! not depend on how TCP splits or coalesces reads.
//!
//! Object chunks travel as a fixed binary header and raw bytes ([`ObjectChunk`]), never JSON.
//!
//! Dependency direction: uses the negotiated limits from `hello` and digests from `scalar`.
use super::hello::Negotiated;
use super::scalar::Sha256Digest;
use super::{DecodeError, EncodeError};
use std::fmt;

/// The preface every connection sends before its first frame.
pub const PREFACE: [u8; 4] = *b"PSP1";

/// Length field and kind byte.
const HEADER_BYTES: usize = 5;

/// Largest Hello payload; Hello precedes negotiation, so its bound is fixed. Equal to the
/// enrollment frame bound of protocol §7.
// Provisional until P0 freezes the field tables (SPEC-009 D5).
pub const HELLO_MAX_PAYLOAD: u32 = 16 * 1024;

/// Largest payload of a pairing frame on the enrollment listener and of a connection-group
/// binding frame (protocol §2.4, §3, §7).
// Provisional until P0 freezes the field tables (SPEC-009 D5): the binding bound.
pub const PAIRING_MAX_PAYLOAD: u32 = 16 * 1024;

/// Bytes of file data in a full object chunk (protocol §5, §7).
pub const CHUNK_SIZE: usize = 64 * 1024;

/// Fixed object chunk header: object SHA-256 (32 bytes) and chunk index (u32, big-endian).
// Provisional until P0 freezes the field tables (SPEC-009 D5).
pub const CHUNK_HEADER_BYTES: usize = 36;

const CHUNK_MAX_PAYLOAD: u32 = (CHUNK_HEADER_BYTES + CHUNK_SIZE) as u32;

/// Largest command payload on the control path. A `PublishProposal` carries the complete
/// `after_source` text of every file its agent changed, so commands (guest to host) get a fixed
/// bound above the negotiated control bound; every other control kind, including the host's event
/// batches, stays within the negotiated `control_frame_bytes`. Both peers apply it, so the host's
/// decoder buffers at most one such frame per control connection.
// Provisional until P0 freezes the field tables (SPEC-009 D5).
pub const COMMAND_MAX_PAYLOAD: u32 = 4 * 1024 * 1024;

/// The kind byte of a frame. Retired values are never reused.
// Provisional until P0 freezes the field tables (SPEC-009 D5): every number below.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum FrameKind {
    /// [`super::hello::Hello`], the first frame on every connection.
    Hello = 0x01,
    /// [`super::command::CommandEnvelope`].
    Command = 0x02,
    /// [`super::command::Receipt`].
    Receipt = 0x03,
    /// [`super::control::ErrorMessage`].
    Error = 0x04,
    /// [`super::events::EventBatch`]: binary list of exact event record bytes.
    EventBatch = 0x05,
    /// [`super::events::Checkpoint`].
    Checkpoint = 0x06,
    /// [`super::control::Heartbeat`].
    Heartbeat = 0x07,
    /// `GroupAttach` (`collaboration::group`): binds a data connection to a connection group.
    GroupAttach = 0x08,
    /// `GroupAccepted` (`collaboration::group`): the host's answer to an attach.
    GroupAccepted = 0x09,
    /// [`super::replication::Resume`]: the guest's first control message after attach.
    Resume = 0x0a,
    /// `AgentNotes` (`collaboration::share`, `agent-requests` capability only): the host's
    /// non-durable notes on shared messages, host to guest.
    AgentNotes = 0x0b,
    /// `AttachmentNotes` (`collaboration::attachment_notes`, `attachments` capability only): the
    /// host's non-durable notes on the attachments of shared messages, host to guest.
    AttachmentNotes = 0x0c,
    /// `DesignNotes` (`collaboration::design_notes`, `design` capability only): the host's
    /// non-durable notes on the design requests of shared messages, host to guest.
    DesignNotes = 0x0d,
    /// [`ObjectChunk`]: binary header and raw bytes.
    ObjectChunk = 0x10,
    /// [`super::replication::ObjectRequest`].
    ObjectRequest = 0x11,
    /// [`super::replication::ObjectReply`]: precedes an object's chunks, or reports it unavailable.
    ObjectReply = 0x12,
    /// [`super::replication::ObjectUpload`] (`design` only): a guest offers one design picture,
    /// followed by its chunks.
    ObjectUpload = 0x13,
    /// [`super::replication::UploadReply`] (`design` only): the host kept or refused an upload.
    UploadReply = 0x14,
    /// `PairRequest` (`collaboration::enrollment`).
    PairRequest = 0x20,
    /// `PairOffer` (`collaboration::enrollment`).
    PairOffer = 0x21,
    /// `PairDenied` (`collaboration::enrollment`).
    PairDenied = 0x22,
    /// `PairReveal` (`collaboration::enrollment`).
    PairReveal = 0x23,
    /// `PairCodeShown` (`collaboration::enrollment`).
    PairCodeShown = 0x24,
    /// `PairStatus` (`collaboration::enrollment`).
    PairStatus = 0x25,
    /// `AdmissionResult` (`collaboration::enrollment`).
    AdmissionResult = 0x26,
    /// [`super::presence::PresenceUpdate`].
    PresenceUpdate = 0x30,
    /// [`super::presence::PresenceState`].
    PresenceState = 0x31,
}

impl FrameKind {
    /// The kind for a received byte, if this version defines it.
    pub const fn from_byte(byte: u8) -> Option<Self> {
        Some(match byte {
            0x01 => Self::Hello,
            0x02 => Self::Command,
            0x03 => Self::Receipt,
            0x04 => Self::Error,
            0x05 => Self::EventBatch,
            0x06 => Self::Checkpoint,
            0x07 => Self::Heartbeat,
            0x08 => Self::GroupAttach,
            0x09 => Self::GroupAccepted,
            0x0a => Self::Resume,
            0x0b => Self::AgentNotes,
            0x0c => Self::AttachmentNotes,
            0x0d => Self::DesignNotes,
            0x10 => Self::ObjectChunk,
            0x11 => Self::ObjectRequest,
            0x12 => Self::ObjectReply,
            0x13 => Self::ObjectUpload,
            0x14 => Self::UploadReply,
            0x20 => Self::PairRequest,
            0x21 => Self::PairOffer,
            0x22 => Self::PairDenied,
            0x23 => Self::PairReveal,
            0x24 => Self::PairCodeShown,
            0x25 => Self::PairStatus,
            0x26 => Self::AdmissionResult,
            0x30 => Self::PresenceUpdate,
            0x31 => Self::PresenceState,
            _ => return None,
        })
    }

    pub const fn byte(self) -> u8 {
        self as u8
    }
}

/// Which connection of a member's group a decoder or encoder serves, and its phase.
// Provisional until P0 freezes the field tables (SPEC-009 D5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionPath {
    /// Before Hello negotiation on any connection: only Hello.
    Handshake,
    /// An enrollment-listener connection after Hello: pairing messages, errors and heartbeats
    /// only, each at most [`PAIRING_MAX_PAYLOAD`]. No content kind is allowed, so an
    /// unadmitted device has no content path (protocol §2.2).
    Enrollment,
    /// A data-listener connection after Hello and before it joins a connection group: the
    /// attach exchange and errors only (protocol §3).
    Binding,
    /// The control connection after negotiation: resume, commands, receipts, event batches,
    /// checkpoints, errors and heartbeats. Commands may reach [`COMMAND_MAX_PAYLOAD`].
    Control,
    /// The object connection after negotiation: requests, replies, chunks, errors and heartbeats;
    /// with `design` also a guest's uploads and the host's answers.
    Objects,
    /// The presence connection after negotiation: presence updates and states, errors and
    /// heartbeats within the negotiated presence bound.
    Presence,
}

/// Which frame kinds a connection accepts and the largest payload of each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameLimits {
    path: ConnectionPath,
    control_payload: u32,
}

impl FrameLimits {
    /// Limits before negotiation: Hello only.
    pub const fn handshake() -> Self {
        Self {
            path: ConnectionPath::Handshake,
            control_payload: 0,
        }
    }

    /// Limits of an enrollment connection after Hello.
    pub const fn enrollment() -> Self {
        Self {
            path: ConnectionPath::Enrollment,
            control_payload: PAIRING_MAX_PAYLOAD,
        }
    }

    /// Limits of a data connection after Hello, before it joins a group.
    pub const fn binding() -> Self {
        Self {
            path: ConnectionPath::Binding,
            control_payload: PAIRING_MAX_PAYLOAD,
        }
    }

    /// Limits for `path` after negotiation. The presence path takes the negotiated presence
    /// bound; every other path the control bound.
    pub fn negotiated(path: ConnectionPath, negotiated: &Negotiated) -> Self {
        let control_payload = match path {
            ConnectionPath::Presence => negotiated.limits.presence_frame_bytes,
            _ => negotiated.limits.control_frame_bytes,
        };
        Self {
            path,
            control_payload,
        }
    }

    /// The largest payload of `kind` on this connection, or `None` when the kind is not allowed.
    pub fn max_payload(&self, kind: FrameKind) -> Option<u32> {
        use FrameKind::*;
        match (self.path, kind) {
            (ConnectionPath::Handshake, Hello) => Some(HELLO_MAX_PAYLOAD),
            (
                ConnectionPath::Enrollment,
                PairRequest | PairOffer | PairDenied | PairReveal | PairCodeShown | PairStatus
                | AdmissionResult | Error | Heartbeat,
            )
            | (ConnectionPath::Binding, GroupAttach | GroupAccepted | Error)
            | (ConnectionPath::Presence, Error | Heartbeat | PresenceUpdate | PresenceState) => {
                Some(self.control_payload)
            }
            (ConnectionPath::Control, Command) => Some(COMMAND_MAX_PAYLOAD),
            (
                ConnectionPath::Control,
                Resume | Receipt | Error | EventBatch | Checkpoint | Heartbeat | AgentNotes
                | AttachmentNotes | DesignNotes,
            )
            | (
                ConnectionPath::Objects,
                Error | Heartbeat | ObjectRequest | ObjectReply | ObjectUpload | UploadReply,
            ) => {
                Some(self.control_payload)
            }
            (ConnectionPath::Objects, ObjectChunk) => Some(CHUNK_MAX_PAYLOAD),
            _ => None,
        }
    }

    /// The largest payload of any allowed kind.
    fn largest_payload(&self) -> u32 {
        match self.path {
            ConnectionPath::Handshake => HELLO_MAX_PAYLOAD,
            ConnectionPath::Enrollment | ConnectionPath::Binding | ConnectionPath::Presence => {
                self.control_payload
            }
            ConnectionPath::Control => self.control_payload.max(COMMAND_MAX_PAYLOAD),
            ConnectionPath::Objects => self.control_payload.max(CHUNK_MAX_PAYLOAD),
        }
    }
}

/// Why the byte stream was refused. Every frame error is fatal for the connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    /// The stream does not start with [`PREFACE`].
    BadPreface,
    /// A length of zero leaves no room for the kind byte.
    Empty,
    /// The kind byte is not defined by this version.
    UnknownKind(u8),
    /// The kind is defined but not allowed on this connection or in this phase.
    KindNotAllowed(FrameKind),
    /// The declared payload exceeds the bound; `kind` is `None` when refused before the kind byte
    /// arrived, against the largest bound of the connection.
    TooLarge {
        kind: Option<FrameKind>,
        payload: u32,
        limit: u32,
    },
    /// The stream ended inside the preface or a frame.
    Truncated { buffered: usize },
}

impl FrameError {
    /// The stable failure category reported to the peer (protocol §4).
    pub fn category(self) -> super::control::ErrorCategory {
        match self {
            Self::TooLarge { .. } => super::control::ErrorCategory::LimitExceeded,
            _ => super::control::ErrorCategory::InvalidFrame,
        }
    }
}

impl fmt::Display for FrameError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadPreface => formatter.write_str("stream does not start with the preface"),
            Self::Empty => formatter.write_str("frame length is zero"),
            Self::UnknownKind(byte) => write!(formatter, "unknown frame kind {byte:#04x}"),
            Self::KindNotAllowed(kind) => write!(formatter, "{kind:?} frames are not allowed here"),
            Self::TooLarge {
                kind,
                payload,
                limit,
            } => write!(
                formatter,
                "{kind:?} payload of {payload} bytes exceeds {limit}"
            ),
            Self::Truncated { buffered } => {
                write!(
                    formatter,
                    "stream ended with {buffered} bytes of an incomplete frame"
                )
            }
        }
    }
}

impl std::error::Error for FrameError {}

/// One decoded frame, borrowing its payload from the decoder's buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame<'a> {
    pub kind: FrameKind,
    pub payload: &'a [u8],
}

/// Incremental decoder for one connection's received byte stream.
///
/// Feed bytes with [`Self::fill`] and take frames with [`Self::next_frame`] until it returns
/// `None`; `fill` accepts at most one maximal frame of unread bytes, so a caller keeps the rest of
/// its read and offers it again after draining frames. The first error is sticky: the connection
/// must be closed.
#[derive(Debug)]
pub struct FrameDecoder {
    buffer: Vec<u8>,
    /// Start of unread bytes in `buffer`.
    start: usize,
    preface_pending: bool,
    limits: FrameLimits,
    failure: Option<FrameError>,
}

impl FrameDecoder {
    /// A decoder that expects the preface, then frames within `limits`.
    pub fn new(limits: FrameLimits) -> Self {
        Self {
            buffer: Vec::new(),
            start: 0,
            preface_pending: true,
            limits,
            failure: None,
        }
    }

    /// Applies new limits (after Hello negotiation) to every frame not yet returned.
    pub fn set_limits(&mut self, limits: FrameLimits) {
        self.limits = limits;
    }

    /// Buffers a prefix of `input` and returns how many bytes it took. Takes nothing after an
    /// error or while one maximal frame is already buffered.
    pub fn fill(&mut self, input: &[u8]) -> usize {
        if self.failure.is_some() {
            return 0;
        }
        if self.start > 0 {
            self.buffer.drain(..self.start);
            self.start = 0;
        }
        let capacity = PREFACE.len() + HEADER_BYTES + self.limits.largest_payload() as usize;
        let taken = input.len().min(capacity.saturating_sub(self.buffer.len()));
        self.buffer.extend_from_slice(&input[..taken]);
        taken
    }

    /// Returns the next complete frame, `None` when more bytes are needed, or the first error.
    pub fn next_frame(&mut self) -> Result<Option<Frame<'_>>, FrameError> {
        if let Some(error) = self.failure {
            return Err(error);
        }
        if self.preface_pending {
            let unread = &self.buffer[self.start..];
            let compared = unread.len().min(PREFACE.len());
            if unread[..compared] != PREFACE[..compared] {
                return Err(self.fail(FrameError::BadPreface));
            }
            if compared < PREFACE.len() {
                return Ok(None);
            }
            self.preface_pending = false;
            self.start += PREFACE.len();
        }
        let header = match frame_header(&self.buffer[self.start..], &self.limits) {
            Ok(Some(header)) => header,
            Ok(None) => return Ok(None),
            Err(error) => return Err(self.fail(error)),
        };
        let (kind, total) = header;
        let payload_start = self.start + HEADER_BYTES;
        self.start += total;
        Ok(Some(Frame {
            kind,
            payload: &self.buffer[payload_start..self.start],
        }))
    }

    /// Reports how the stream ended: `Truncated` when it stopped inside the preface or a frame.
    pub fn finish(&self) -> Result<(), FrameError> {
        if let Some(error) = self.failure {
            return Err(error);
        }
        match self.buffer.len() - self.start {
            0 => Ok(()),
            buffered => Err(FrameError::Truncated { buffered }),
        }
    }

    fn fail(&mut self, error: FrameError) -> FrameError {
        self.failure = Some(error);
        error
    }
}

/// Reads the header at the start of `input`: the kind and total frame size once the whole frame
/// is present, `None` while it is incomplete. Bounds are checked as soon as their bytes arrive.
fn frame_header(
    input: &[u8],
    limits: &FrameLimits,
) -> Result<Option<(FrameKind, usize)>, FrameError> {
    let &[a, b, c, d, ref rest @ ..] = input else {
        return Ok(None);
    };
    let payload = u32::from_be_bytes([a, b, c, d])
        .checked_sub(1)
        .ok_or(FrameError::Empty)?;
    let largest = limits.largest_payload();
    if payload > largest {
        return Err(FrameError::TooLarge {
            kind: None,
            payload,
            limit: largest,
        });
    }
    let Some(&kind_byte) = rest.first() else {
        return Ok(None);
    };
    let kind = FrameKind::from_byte(kind_byte).ok_or(FrameError::UnknownKind(kind_byte))?;
    let limit = limits
        .max_payload(kind)
        .ok_or(FrameError::KindNotAllowed(kind))?;
    if payload > limit {
        return Err(FrameError::TooLarge {
            kind: Some(kind),
            payload,
            limit,
        });
    }
    let total = HEADER_BYTES + payload as usize;
    Ok((input.len() >= total).then_some((kind, total)))
}

/// Appends the connection preface to `out`.
pub fn encode_preface(out: &mut Vec<u8>) {
    out.extend_from_slice(&PREFACE);
}

/// Appends one frame of `kind` holding `payload` to `out`.
#[cfg(test)]
pub(crate) fn encode_frame(
    out: &mut Vec<u8>,
    kind: FrameKind,
    payload: &[u8],
    limits: &FrameLimits,
) -> Result<(), EncodeError> {
    encode_with(out, kind, limits, |buffer| {
        buffer.extend_from_slice(payload);
        Ok(())
    })
}

/// Appends one frame whose payload `write` appends, then fills in the length. On any error `out`
/// is restored to its previous length.
pub(super) fn encode_with(
    out: &mut Vec<u8>,
    kind: FrameKind,
    limits: &FrameLimits,
    write: impl FnOnce(&mut Vec<u8>) -> Result<(), EncodeError>,
) -> Result<(), EncodeError> {
    let limit = limits
        .max_payload(kind)
        .ok_or(EncodeError::KindNotAllowed(kind))?;
    let start = out.len();
    out.extend_from_slice(&[0, 0, 0, 0, kind.byte()]);
    let written = write(out).and_then(|()| {
        let payload = out.len() - start - HEADER_BYTES;
        match u32::try_from(payload) {
            Ok(length) if length <= limit => Ok(length),
            _ => Err(EncodeError::TooLarge {
                kind,
                payload,
                limit,
            }),
        }
    });
    match written {
        Ok(payload) => {
            // `payload <= limit < u32::MAX`, so the length including the kind byte fits.
            out[start..start + 4].copy_from_slice(&(payload + 1).to_be_bytes());
            Ok(())
        }
        Err(error) => {
            out.truncate(start);
            Err(error)
        }
    }
}

/// One object chunk: a fixed header naming the object and chunk, followed by raw file bytes.
/// Verification against the transfer descriptor is the receiver's next step, not the codec's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObjectChunk<'a> {
    /// SHA-256 of the complete object.
    pub object: Sha256Digest,
    /// Zero-based chunk index; the chunk starts at byte `index * CHUNK_SIZE`.
    pub index: u32,
    /// 1 to [`CHUNK_SIZE`] bytes.
    pub data: &'a [u8],
}

impl<'a> ObjectChunk<'a> {
    /// Decodes an [`FrameKind::ObjectChunk`] frame without copying its data.
    pub fn decode(frame: Frame<'a>) -> Result<Self, DecodeError> {
        if frame.kind != FrameKind::ObjectChunk {
            return Err(DecodeError::WrongKind {
                expected: FrameKind::ObjectChunk,
                actual: frame.kind,
            });
        }
        let Some((object, rest)) = frame.payload.split_first_chunk::<32>() else {
            return Err(DecodeError::ChunkTruncated);
        };
        let Some((index, data)) = rest.split_first_chunk::<4>() else {
            return Err(DecodeError::ChunkTruncated);
        };
        check_chunk_size(data.len())?;
        Ok(Self {
            object: Sha256Digest(*object),
            index: u32::from_be_bytes(*index),
            data,
        })
    }

    /// Appends this chunk as one frame to `out`.
    pub fn encode(&self, limits: &FrameLimits, out: &mut Vec<u8>) -> Result<(), EncodeError> {
        check_chunk_size(self.data.len()).map_err(EncodeError::Invalid)?;
        encode_with(out, FrameKind::ObjectChunk, limits, |buffer| {
            buffer.extend_from_slice(&self.object.0);
            buffer.extend_from_slice(&self.index.to_be_bytes());
            buffer.extend_from_slice(self.data);
            Ok(())
        })
    }
}

fn check_chunk_size(length: usize) -> Result<(), DecodeError> {
    if (1..=CHUNK_SIZE).contains(&length) {
        Ok(())
    } else {
        Err(DecodeError::ChunkSize { length })
    }
}

#[cfg(test)]
#[path = "frame_tests.rs"]
mod tests;
