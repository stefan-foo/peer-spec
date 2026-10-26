//! The attachments of shared messages on the wire (`attachments` capability): the host's
//! [`AttachmentNotes`], the store queries on both sides and the guest's application of a note.
//!
//! Like [`super::share::AgentNotes`], notes are neither durable nor part of the hash-chained log:
//! `MessagePosted` records keep their exact bytes, so a peer without the capability sees plain
//! text and nothing else. The host sends the notes of the messages a batch posts right after that
//! batch, and every note of the session once when a capable member resumes, so a note lost with a
//! dropped connection still reaches it. A note replaces the attachment list of one message on the
//! guest; applying the same note again changes nothing. A note on a message the guest does not
//! hold yet is skipped, because the batch that carries the message is followed by its notes.
//!
//! The bytes are not sent here: a guest fetches an attachment's object by digest through the
//! object path when it first needs it (`replica::fetch`), and the host serves only digests of
//! messages the session disclosed ([`referenced_by_disclosed_message`]).
//!
//! Dependency direction: uses the codec and `crate::attachments`; used by `hosting` (reads) and
//! `replica` (writes).
use super::hosting::{local_message_of, wire_id};
use super::protocol::frame::FrameKind;
use super::protocol::scalar::{Sha256Digest, WireUuid};
use super::protocol::{ControlMessage, DecodeError, strict_json};
use crate::WorkbenchError;
use crate::attachments::{self, Attachment, HolderKind};
use rusqlite::{Connection, params_from_iter};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Most notes in one [`AttachmentNotes`] message; a longer list is sent as several messages.
/// A note holds at most [`attachments::MAX_ATTACHMENTS`] attachments of about 600 bytes, so a
/// full message stays below the minimum control frame bound.
pub const MAX_ATTACHMENT_NOTES: usize = 8;

/// One attached file as the host lists it for a message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireAttachment {
    /// The host's record identity: stable for the file, so a re-sent note changes nothing.
    pub id: WireUuid,
    /// The sanitized display name.
    pub name: String,
    pub media_type: String,
    pub bytes: u64,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub width: Option<u32>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub height: Option<u32>,
    pub digest: Sha256Digest,
}

impl WireAttachment {
    /// The rules a decoder checks: a sanitized name, a plain media type, a size within the file
    /// bound and either both pixel sides or neither.
    pub(crate) fn valid(&self) -> bool {
        attachments::is_sanitized_name(&self.name)
            && (1..=127).contains(&self.media_type.len())
            && self
                .media_type
                .bytes()
                .all(|byte| byte.is_ascii_graphic() && byte != b'"' && byte != b'\\')
            && (1..=attachments::MAX_FILE_BYTES).contains(&self.bytes)
            && self.width.is_some() == self.height.is_some()
            && self.width.is_none_or(|width| width > 0)
            && self.height.is_none_or(|height| height > 0)
    }

    /// The wire form of a stored record; `None` for an identity or digest that is not one.
    pub(crate) fn from_record(attachment: &Attachment) -> Option<Self> {
        Some(Self {
            id: WireUuid::parse(&attachment.id).ok()?,
            name: attachment.name.clone(),
            media_type: attachment.media_type.clone(),
            bytes: attachment.bytes,
            width: attachment.width,
            height: attachment.height,
            digest: Sha256Digest::parse(&attachment.digest).ok()?,
        })
    }

    pub(crate) fn into_record(self) -> Attachment {
        Attachment {
            id: self.id.to_string(),
            name: self.name,
            media_type: self.media_type,
            bytes: self.bytes,
            width: self.width,
            height: self.height,
            digest: self.digest.to_string(),
        }
    }
}

/// The attachments of one shared message, in order. Never empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttachmentNote {
    pub message: WireUuid,
    pub attachments: Vec<WireAttachment>,
}

/// A host-to-guest control message (`attachments` only) with the attachments of shared messages.
/// Not durable and not part of the hash-chained log (see the module documentation).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttachmentNotes {
    pub notes: Vec<AttachmentNote>,
}

impl ControlMessage for AttachmentNotes {
    const KIND: FrameKind = FrameKind::AttachmentNotes;

    fn check(&self) -> Result<(), DecodeError> {
        if self.notes.len() > MAX_ATTACHMENT_NOTES {
            return Err(DecodeError::TooManyItems {
                limit: MAX_ATTACHMENT_NOTES,
            });
        }
        let valid = self.notes.iter().all(|note| {
            (1..=attachments::MAX_ATTACHMENTS).contains(&note.attachments.len())
                && note.attachments.iter().all(WireAttachment::valid)
                && note
                    .attachments
                    .iter()
                    .map(|attachment| attachment.bytes)
                    .sum::<u64>()
                    <= attachments::MAX_TOTAL_BYTES
        });
        if valid {
            Ok(())
        } else {
            Err(DecodeError::Inconsistent)
        }
    }
}

/// The most message identities one statement of [`notes_for`] binds.
const LOOKUP_CHUNK: usize = 500;

/// The notes on `messages` (wire identities) as the host's store holds them, in the order of
/// `messages`; a message without attachments has no note. Only the link table is searched for the
/// messages, and the attachments of the ones found are read together.
pub(crate) fn notes_for(
    connection: &Connection,
    messages: &[WireUuid],
) -> Result<Vec<AttachmentNote>, WorkbenchError> {
    // The stored identity of a message may differ from its wire form in letter case.
    let mut stored: HashMap<WireUuid, String> = HashMap::new();
    for chunk in messages.chunks(LOOKUP_CHUNK) {
        let placeholders = vec!["?"; chunk.len()].join(",");
        let mut query = connection.prepare(&format!(
            "SELECT DISTINCT message_id FROM message_attachments
             WHERE lower(message_id) IN ({placeholders})"
        ))?;
        let found = query
            .query_map(
                params_from_iter(chunk.iter().map(WireUuid::to_string)),
                |row| row.get::<_, String>(0),
            )?
            .collect::<Result<Vec<_>, _>>()?;
        stored.extend(
            found
                .into_iter()
                .filter_map(|local| Some((wire_id(&local)?, local))),
        );
    }
    let identities: Vec<String> = stored.values().cloned().collect();
    let mut listed = attachments::list_many(connection, HolderKind::Message, &identities)?;
    Ok(messages
        .iter()
        .filter_map(|message| {
            let records = listed.remove(stored.get(message)?)?;
            let attachments: Vec<WireAttachment> = records
                .iter()
                .filter_map(WireAttachment::from_record)
                .collect();
            (!attachments.is_empty()).then_some(AttachmentNote {
                message: *message,
                attachments,
            })
        })
        .collect())
}

/// The wire identities of every message that lists attachments.
pub(crate) fn messages_with_attachments(
    connection: &Connection,
) -> Result<Vec<WireUuid>, WorkbenchError> {
    let mut query = connection.prepare("SELECT DISTINCT message_id FROM message_attachments")?;
    let ids = query
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ids.iter().filter_map(|id| wire_id(id)).collect())
}

/// Whether a message of `disclosed` (a predicate over message and conversation wire identities)
/// lists an attachment with `digest`: the host's authorization to serve that object to a guest.
pub(crate) fn referenced_by_disclosed_message(
    connection: &Connection,
    digest: &str,
    disclosed: impl Fn(WireUuid, WireUuid) -> bool,
) -> Result<bool, WorkbenchError> {
    let mut query = connection.prepare(
        "SELECT m.id,m.conversation_id FROM attachments a
         JOIN message_attachments l ON l.attachment_id=a.id
         JOIN messages m ON m.id=l.message_id
         WHERE a.digest=?1",
    )?;
    let holders = query
        .query_map([digest], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(holders.iter().any(|(message, conversation)| {
        match (wire_id(message), wire_id(conversation)) {
            (Some(message), Some(conversation)) => disclosed(message, conversation),
            _ => false,
        }
    }))
}

/// Makes the attachments of the replica message named by `note` the note's, inside the caller's
/// transaction. Returns the message's conversation when the list changed; `None` for a message
/// this replica does not hold in a discussion of `specification_id` (the replica's) or an
/// identical list.
pub(crate) fn apply_note(
    connection: &Connection,
    specification_id: &str,
    note: &AttachmentNote,
) -> Result<Option<String>, WorkbenchError> {
    let Some(message) = local_message_of(connection, specification_id, note.message)? else {
        return Ok(None);
    };
    let records: Vec<Attachment> = note
        .attachments
        .iter()
        .cloned()
        .map(WireAttachment::into_record)
        .collect();
    if !attachments::replace_message(connection, &message, &records)? {
        return Ok(None);
    }
    Ok(Some(connection.query_row(
        "SELECT conversation_id FROM messages WHERE id=?1",
        [&message],
        |row| row.get(0),
    )?))
}
