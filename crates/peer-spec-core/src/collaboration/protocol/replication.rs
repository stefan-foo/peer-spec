//! Replication messages of a connection group (SPEC-009 revision 2026-10-10, architecture §6):
//! the guest's [`Resume`] on the control path and the object path's [`ObjectRequest`] and
//! [`ObjectReply`].
//!
//! Event delivery is pull-based: after [`Resume`] the host streams committed records from the
//! guest's position in [`super::events::EventBatch`]es and continues live whenever it commits more.
//! Objects are fetched by digest; the host answers every requested digest in request order with
//! one [`ObjectReply`], followed for an available object by its chunks
//! ([`super::frame::ObjectChunk`]) with indices `0..ceil(size / CHUNK_SIZE)`.
//!
//! With `design`, the object path also carries a guest's design pictures to the host: the guest
//! sends an [`ObjectUpload`] followed by the object's chunks, and the host answers with one
//! [`UploadReply`] after checking the bytes (SPEC-024 design §13). The guest uploads one
//! command's pictures just before it sends that command, and only after the host kept each.
//!
//! Dependency direction: uses `scalar`, `strict_json` and `frame`.
use super::frame::FrameKind;
use super::scalar::{Sequence, Sha256Digest};
use super::{ControlMessage, DecodeError, strict_json};
use serde::{Deserialize, Serialize};

/// Most digests one [`ObjectRequest`] may name.
// Provisional until P0 freezes the field tables (SPEC-009 D5).
pub const MAX_OBJECT_REQUEST_DIGESTS: usize = 64;

/// Largest object served over the object path. Larger objects are reported unavailable; the
/// receiver refuses a reply that announces more.
// Provisional until P0 freezes the field tables (SPEC-009 D5).
pub const MAX_OBJECT_BYTES: u64 = 16 * 1024 * 1024;

/// Largest attachment object served over the object path, to a peer that negotiated
/// `attachments` only: the size of the largest file a message can carry
/// ([`crate::attachments::MAX_FILE_BYTES`]). Source objects stay within [`MAX_OBJECT_BYTES`]; the
/// host serves no object above that to a peer without the capability.
pub const MAX_ATTACHMENT_OBJECT_BYTES: u64 = 20 * 1024 * 1024;

/// Largest object a guest uploads (`design` only): a design picture is an image attachment, so at
/// most the attachment image bound (`attachments::MAX_IMAGE_BYTES`, kept equal by a test).
pub const MAX_UPLOAD_BYTES: u64 = 3 * 1024 * 1024 + 768 * 1024;

/// The guest's position in the host's event log, sent once as the first control message after
/// attach. Both fields are absent before the guest applied any record. The host answers a record
/// at `last_seq` whose digest differs from `last_hash` (or no such record) with
/// `HistoryMismatch`; otherwise it replays that exact checkpoint record once as confirmation,
/// then streams records from `last_seq + 1` (from 0 when absent). The replay is idempotent.
// Provisional until P0 freezes the field tables (SPEC-009 D5): field names and order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Resume {
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub last_seq: Option<Sequence>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub last_hash: Option<Sha256Digest>,
}

impl Resume {
    /// The resume point of `last_applied` (`None` before any record).
    pub fn from_applied(last_applied: Option<(Sequence, Sha256Digest)>) -> Self {
        Self {
            last_seq: last_applied.map(|(seq, _)| seq),
            last_hash: last_applied.map(|(_, hash)| hash),
        }
    }

    /// The applied position, if any; both fields are present together (checked on decode).
    pub fn applied(&self) -> Option<(Sequence, Sha256Digest)> {
        self.last_seq.zip(self.last_hash)
    }
}

impl ControlMessage for Resume {
    const KIND: FrameKind = FrameKind::Resume;

    fn check(&self) -> Result<(), DecodeError> {
        if self.last_seq.is_some() == self.last_hash.is_some() {
            Ok(())
        } else {
            Err(DecodeError::Inconsistent)
        }
    }
}

/// Objects the guest needs, by digest: 1 to [`MAX_OBJECT_REQUEST_DIGESTS`] digests.
// Provisional until P0 freezes the field tables (SPEC-009 D5): field names and order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectRequest {
    pub digests: Vec<Sha256Digest>,
}

impl ControlMessage for ObjectRequest {
    const KIND: FrameKind = FrameKind::ObjectRequest;

    fn check(&self) -> Result<(), DecodeError> {
        if self.digests.len() > MAX_OBJECT_REQUEST_DIGESTS {
            return Err(DecodeError::TooManyItems {
                limit: MAX_OBJECT_REQUEST_DIGESTS,
            });
        }
        if self.digests.is_empty() {
            return Err(DecodeError::Inconsistent);
        }
        Ok(())
    }
}

/// The host's answer for one requested digest. `size` present: exactly that many bytes follow
/// as chunks of this object. `size` absent: the object is unknown, not part of this session or
/// larger than its bound (`ObjectUnavailable`; no existence disclosure): [`MAX_OBJECT_BYTES`] for a
/// source object, [`MAX_ATTACHMENT_OBJECT_BYTES`] for an attachment, which only a peer that
/// negotiated `attachments` is sent. A decoder cannot tell the kinds apart, so it accepts the
/// larger bound; the receiver checks the size against what it requested.
// Provisional until P0 freezes the field tables (SPEC-009 D5): field names and order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectReply {
    pub object: Sha256Digest,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub size: Option<u64>,
}

impl ControlMessage for ObjectReply {
    const KIND: FrameKind = FrameKind::ObjectReply;

    fn check(&self) -> Result<(), DecodeError> {
        if self
            .size
            .is_some_and(|size| size > MAX_ATTACHMENT_OBJECT_BYTES)
        {
            Err(DecodeError::NumberOutOfRange)
        } else {
            Ok(())
        }
    }
}

/// A guest's offer of one object (`design` only): exactly `size` bytes follow as chunks of
/// `object`, indices `0..ceil(size / CHUNK_SIZE)`. The host answers with an [`UploadReply`].
// Provisional until P0 freezes the field tables (SPEC-009 D5): field names and order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectUpload {
    pub object: Sha256Digest,
    /// 1 to [`MAX_UPLOAD_BYTES`].
    pub size: u64,
}

impl ControlMessage for ObjectUpload {
    const KIND: FrameKind = FrameKind::ObjectUpload;

    fn check(&self) -> Result<(), DecodeError> {
        if (1..=MAX_UPLOAD_BYTES).contains(&self.size) {
            Ok(())
        } else {
            Err(DecodeError::NumberOutOfRange)
        }
    }
}

wire_names! {
    /// What the host did with an [`ObjectUpload`].
    // Provisional until P0 freezes the field tables (SPEC-009 D5).
    pub enum UploadOutcome {
        /// The bytes matched their digest and are a design picture: the host holds them for the
        /// member's next command that references them.
        Kept,
        /// Not a picture the host takes (or the member may not post): a command that references
        /// it cannot succeed.
        Refused,
        /// The member already holds a request's worth of pictures no command has used; nothing is
        /// kept. The guest reconnects, which forgets them, and uploads again.
        Busy,
    }
}

/// The host's answer to an [`ObjectUpload`]. A command that references a picture the member did
/// not upload in its current connection group, or whose upload a command already used, is
/// refused.
// Provisional until P0 freezes the field tables (SPEC-009 D5): field names and order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UploadReply {
    pub object: Sha256Digest,
    pub outcome: UploadOutcome,
}

impl ControlMessage for UploadReply {
    const KIND: FrameKind = FrameKind::UploadReply;
}

#[cfg(test)]
#[path = "replication_tests.rs"]
mod tests;
