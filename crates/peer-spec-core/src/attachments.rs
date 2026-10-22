//! Files a person attaches to a message: validation, the attachment records and which draft
//! revision, message or follow-up holds them.
//!
//! Bytes live in the content-addressed object store (`storage::ObjectStore`); a record names its
//! object by digest and is immutable. Holders reference records in order through link tables,
//! one per holder kind ([`Holder`]): each draft revision has its own list (adding or removing
//! one is a new draft revision), a posted message and a waiting follow-up keep the list they
//! were given. A record that no holder references any more is removed by the schema's triggers;
//! its object stays until the storage sweep finds no reference ([`REFERENCED_ATTACHMENTS`]).
//!
//! Validation happens here, in the core, whatever the interface checked before: images (PNG,
//! JPEG, GIF, WebP) are recognised by their magic bytes and their size read from their headers
//! (`image`), never from a name; limits are typed [`WorkbenchError::Limit`] refusals.
//!
//! Depends on `storage` (object paths) and `files` (digests); `conversations` and
//! `agent::follow_ups` call it inside their own transactions.
mod image;
mod name;

use crate::{Workbench, WorkbenchError};
use rusqlite::{Connection, params_from_iter, types::Value};
use std::path::PathBuf;

/// Schema 36 → 37: the attachment records, their three holder link tables and the triggers that
/// remove links with their holder and records with their last link. New tables and triggers
/// only; no existing row changes.
const SCHEMA: &str = "
CREATE TABLE attachments (
    id TEXT PRIMARY KEY,
    digest TEXT NOT NULL CHECK(length(digest)=64),
    name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 255),
    media_type TEXT NOT NULL,
    bytes INTEGER NOT NULL CHECK(bytes>0),
    width INTEGER CHECK(width IS NULL OR width>0),
    height INTEGER CHECK((width IS NULL)=(height IS NULL) AND (height IS NULL OR height>0)),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now'))
);
CREATE INDEX attachments_digest ON attachments(digest);
CREATE TABLE draft_attachments (
    draft_id TEXT NOT NULL,
    revision INTEGER NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal>=0),
    attachment_id TEXT NOT NULL REFERENCES attachments(id),
    PRIMARY KEY(draft_id,revision,ordinal),
    FOREIGN KEY(draft_id,revision) REFERENCES draft_versions(draft_id,revision)
);
CREATE INDEX draft_attachments_attachment ON draft_attachments(attachment_id);
CREATE TABLE message_attachments (
    message_id TEXT NOT NULL REFERENCES messages(id),
    ordinal INTEGER NOT NULL CHECK(ordinal>=0),
    attachment_id TEXT NOT NULL REFERENCES attachments(id),
    PRIMARY KEY(message_id,ordinal)
);
CREATE INDEX message_attachments_attachment ON message_attachments(attachment_id);
CREATE TABLE follow_up_attachments (
    follow_up_id TEXT NOT NULL REFERENCES discussion_follow_ups(id),
    ordinal INTEGER NOT NULL CHECK(ordinal>=0),
    attachment_id TEXT NOT NULL REFERENCES attachments(id),
    PRIMARY KEY(follow_up_id,ordinal)
);
CREATE INDEX follow_up_attachments_attachment ON follow_up_attachments(attachment_id);
-- Links go with their holder, whichever path removes it (clearing or deleting a draft, deleting
-- a discussion's messages, sending or removing a follow-up).
CREATE TRIGGER draft_version_attachments_deleted BEFORE DELETE ON draft_versions BEGIN
    DELETE FROM draft_attachments WHERE draft_id=OLD.draft_id AND revision=OLD.revision;
END;
CREATE TRIGGER message_attachments_deleted BEFORE DELETE ON messages BEGIN
    DELETE FROM message_attachments WHERE message_id=OLD.id;
END;
CREATE TRIGGER follow_up_attachments_deleted BEFORE DELETE ON discussion_follow_ups BEGIN
    DELETE FROM follow_up_attachments WHERE follow_up_id=OLD.id;
END;
-- A record goes with its last link; its object waits for the storage sweep.
CREATE TRIGGER draft_attachment_released AFTER DELETE ON draft_attachments BEGIN
    DELETE FROM attachments WHERE id=OLD.attachment_id
        AND NOT EXISTS(SELECT 1 FROM draft_attachments WHERE attachment_id=OLD.attachment_id)
        AND NOT EXISTS(SELECT 1 FROM message_attachments WHERE attachment_id=OLD.attachment_id)
        AND NOT EXISTS(SELECT 1 FROM follow_up_attachments WHERE attachment_id=OLD.attachment_id);
END;
CREATE TRIGGER message_attachment_released AFTER DELETE ON message_attachments BEGIN
    DELETE FROM attachments WHERE id=OLD.attachment_id
        AND NOT EXISTS(SELECT 1 FROM draft_attachments WHERE attachment_id=OLD.attachment_id)
        AND NOT EXISTS(SELECT 1 FROM message_attachments WHERE attachment_id=OLD.attachment_id)
        AND NOT EXISTS(SELECT 1 FROM follow_up_attachments WHERE attachment_id=OLD.attachment_id);
END;
CREATE TRIGGER follow_up_attachment_released AFTER DELETE ON follow_up_attachments BEGIN
    DELETE FROM attachments WHERE id=OLD.attachment_id
        AND NOT EXISTS(SELECT 1 FROM draft_attachments WHERE attachment_id=OLD.attachment_id)
        AND NOT EXISTS(SELECT 1 FROM message_attachments WHERE attachment_id=OLD.attachment_id)
        AND NOT EXISTS(SELECT 1 FROM follow_up_attachments WHERE attachment_id=OLD.attachment_id);
END;";

/// Schema 36 → 37 (composer attachments): [`SCHEMA`], inside the caller's upgrade transaction.
/// A schema 36 build refuses the upgraded store.
pub(crate) fn upgrade_to_37(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(SCHEMA)?;
    Ok(())
}

/// The largest image: what the providers accept inline.
pub const MAX_IMAGE_BYTES: u64 = 5 * 1024 * 1024;
/// The longest side of an image, in pixels.
pub const MAX_IMAGE_SIDE: u32 = 8000;
/// The largest attachment that is not an image.
pub const MAX_FILE_BYTES: u64 = 20 * 1024 * 1024;
/// The most attachments one draft, message or follow-up holds.
pub const MAX_ATTACHMENTS: usize = 10;
/// The most bytes the attachments of one draft, message or follow-up hold together.
pub const MAX_TOTAL_BYTES: u64 = 32 * 1024 * 1024;

/// The digests (column 0) and media types (column 1) of every attachment that a message, a
/// follow-up or the head revision of a draft references. The storage sweep keeps their objects;
/// [`Workbench::attachment_object`] serves only these. Superseded draft revisions protect nothing.
pub(crate) const REFERENCED_ATTACHMENTS: &str = "
    SELECT a.digest,a.media_type FROM attachments a
    WHERE EXISTS(SELECT 1 FROM message_attachments l WHERE l.attachment_id=a.id)
       OR EXISTS(SELECT 1 FROM follow_up_attachments l WHERE l.attachment_id=a.id)
       OR EXISTS(SELECT 1 FROM draft_attachments l
                 JOIN drafts d ON d.id=l.draft_id AND d.revision=l.revision
                 WHERE l.attachment_id=a.id)";

/// One attached file as a draft, message or follow-up lists it. Immutable: the same record (same
/// `id`) follows the file from the draft to the message it was posted with.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Attachment {
    pub id: String,
    /// The display file name, sanitized so it is also safe as a file name on every platform.
    pub name: String,
    /// Decided by the core from the bytes: `image/png`, `image/jpeg`, `image/gif`, `image/webp`,
    /// `application/pdf`, `text/plain` (UTF-8 without NUL) or `application/octet-stream`.
    pub media_type: String,
    pub bytes: u64,
    /// Pixel size of an image; `None` for any other file.
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// The SHA-256 of the bytes (64 hexadecimal digits): the object store key.
    pub digest: String,
}

impl Attachment {
    /// Whether the provider can be given this file as an image.
    pub fn is_image(&self) -> bool {
        self.width.is_some()
    }
}

/// Where the bytes of a referenced attachment are and how to serve them
/// ([`Workbench::attachment_object`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttachmentObject {
    pub media_type: String,
    /// The immutable object file; read it, never write or move it.
    pub path: PathBuf,
}

/// A file checked for attaching, before it has a record ([`inspect`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Candidate {
    pub(crate) name: String,
    pub(crate) media_type: &'static str,
    pub(crate) bytes: u64,
    pub(crate) size: Option<(u32, u32)>,
    pub(crate) digest: String,
}

/// Checks one file for attaching: a non-empty file within its size limit, an image whose header
/// is readable and whose sides are within [`MAX_IMAGE_SIDE`], and a name that is still a name
/// once sanitized. Errors: `Limit` for size, `InvalidInput` for an empty file, a damaged image
/// or a name with nothing left.
pub(crate) fn inspect(name: &str, bytes: &[u8]) -> Result<Candidate, WorkbenchError> {
    let name = name::sanitized(name)?;
    if bytes.is_empty() {
        return Err(WorkbenchError::InvalidInput(format!(
            "{name} is empty. Folders and empty files can't be attached."
        )));
    }
    let length = bytes.len() as u64;
    let (media_type, size) = match image::recognise(bytes) {
        Some(Ok(header)) => (header.media_type, Some((header.width, header.height))),
        Some(Err(())) => {
            return Err(WorkbenchError::InvalidInput(format!(
                "{name} looks like an image but its header can't be read."
            )));
        }
        None => (file_media_type(bytes), None),
    };
    match size {
        Some(_) if length > MAX_IMAGE_BYTES => {
            return Err(WorkbenchError::Limit(format!(
                "{name} is larger than 5 MB, the most an image can be."
            )));
        }
        Some((width, height)) if width > MAX_IMAGE_SIDE || height > MAX_IMAGE_SIDE => {
            return Err(WorkbenchError::Limit(format!(
                "{name} is {width} × {height} pixels; an image can be at most 8000 pixels a side."
            )));
        }
        None if length > MAX_FILE_BYTES => {
            return Err(WorkbenchError::Limit(format!(
                "{name} is larger than 20 MB, the most a file can be."
            )));
        }
        _ => {}
    }
    Ok(Candidate {
        name,
        media_type,
        bytes: length,
        size,
        digest: crate::files::digest(bytes),
    })
}

/// The media type of a file that is not a recognised image.
fn file_media_type(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"%PDF-") {
        "application/pdf"
    } else if !bytes.contains(&0) && std::str::from_utf8(bytes).is_ok() {
        "text/plain"
    } else {
        "application/octet-stream"
    }
}

/// Records a checked file inside the caller's transaction; the caller installed its object
/// first. The record has no holder yet: [`append`] it to one in the same transaction.
pub(crate) fn record(
    connection: &Connection,
    candidate: &Candidate,
) -> Result<Attachment, WorkbenchError> {
    let attachment = Attachment {
        id: uuid::Uuid::new_v4().to_string(),
        name: candidate.name.clone(),
        media_type: candidate.media_type.to_owned(),
        bytes: candidate.bytes,
        width: candidate.size.map(|(width, _)| width),
        height: candidate.size.map(|(_, height)| height),
        digest: candidate.digest.clone(),
    };
    insert(connection, &attachment)?;
    Ok(attachment)
}

fn insert(connection: &Connection, attachment: &Attachment) -> Result<(), WorkbenchError> {
    connection.execute(
        "INSERT INTO attachments(id,digest,name,media_type,bytes,width,height) VALUES(?1,?2,?3,?4,?5,?6,?7)",
        rusqlite::params![
            attachment.id,
            attachment.digest,
            attachment.name,
            attachment.media_type,
            attachment.bytes as i64,
            attachment.width,
            attachment.height
        ],
    )?;
    Ok(())
}

/// Whether `name` is what [`inspect`] would keep of it: a name another peer sends is accepted
/// only already sanitized.
pub(crate) fn is_sanitized_name(name: &str) -> bool {
    name::sanitized(name).is_ok_and(|sanitized| sanitized == name)
}

/// Makes the attachments of message `message` exactly `attachments`, inside the caller's
/// transaction: the records of a replica message, as the host listed them. Returns whether the
/// list changed; an identical list changes nothing, so a note received again is harmless.
/// Records the message no longer lists go with their last link (the triggers).
pub(crate) fn replace_message(
    connection: &Connection,
    message: &str,
    attachments: &[Attachment],
) -> Result<bool, WorkbenchError> {
    let holder = Holder::Message(message);
    if list(connection, holder)? == attachments {
        return Ok(false);
    }
    connection.execute(
        "DELETE FROM message_attachments WHERE message_id=?1",
        [message],
    )?;
    for attachment in attachments {
        insert(connection, attachment)?;
    }
    append(connection, holder, attachments)?;
    Ok(true)
}

/// What holds an ordered list of attachments.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Holder<'a> {
    /// One saved revision of a draft (`draft_versions`).
    Draft { draft_id: &'a str, revision: i64 },
    /// A posted message, whatever its version: corrections keep the attachments.
    Message(&'a str),
    /// A follow-up waiting for its discussion's turn.
    FollowUp(&'a str),
}

impl Holder<'_> {
    /// The link table, its key columns and the key values.
    fn link(&self) -> (&'static str, &'static [&'static str], Vec<Value>) {
        match *self {
            Self::Draft { draft_id, revision } => (
                "draft_attachments",
                &["draft_id", "revision"],
                vec![Value::Text(draft_id.to_owned()), Value::Integer(revision)],
            ),
            Self::Message(id) => (
                "message_attachments",
                &["message_id"],
                vec![Value::Text(id.to_owned())],
            ),
            Self::FollowUp(id) => (
                "follow_up_attachments",
                &["follow_up_id"],
                vec![Value::Text(id.to_owned())],
            ),
        }
    }
}

/// The attachments `holder` lists, in order; empty when it has none (or does not exist).
pub(crate) fn list(
    connection: &Connection,
    holder: Holder<'_>,
) -> Result<Vec<Attachment>, WorkbenchError> {
    let (table, keys, values) = holder.link();
    let condition = keys
        .iter()
        .enumerate()
        .map(|(index, key)| format!("l.{key}=?{}", index + 1))
        .collect::<Vec<_>>()
        .join(" AND ");
    let mut query = connection.prepare_cached(&format!(
        "SELECT a.id,a.name,a.media_type,a.bytes,a.width,a.height,a.digest
         FROM {table} l JOIN attachments a ON a.id=l.attachment_id
         WHERE {condition} ORDER BY l.ordinal"
    ))?;
    let rows = query
        .query_map(params_from_iter(values), |row| {
            Ok(Attachment {
                id: row.get(0)?,
                name: row.get(1)?,
                media_type: row.get(2)?,
                bytes: row.get::<_, i64>(3)? as u64,
                width: row.get(4)?,
                height: row.get(5)?,
                digest: row.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Decodes the JSON array of attachment objects that message reads build in SQL (fields as in
/// [`Attachment`]), so a page of messages reads its attachments in the same query.
pub(crate) fn from_json(text: &str) -> Result<Vec<Attachment>, serde_json::Error> {
    #[derive(serde::Deserialize)]
    struct Stored {
        id: String,
        name: String,
        media_type: String,
        bytes: u64,
        width: Option<u32>,
        height: Option<u32>,
        digest: String,
    }
    let stored: Vec<Stored> = serde_json::from_str(text)?;
    Ok(stored
        .into_iter()
        .map(|item| Attachment {
            id: item.id,
            name: item.name,
            media_type: item.media_type,
            bytes: item.bytes,
            width: item.width,
            height: item.height,
            digest: item.digest,
        })
        .collect())
}

/// Whether `existing` and `adding` together stay within [`MAX_ATTACHMENTS`] and
/// [`MAX_TOTAL_BYTES`].
pub(crate) fn fits(existing: &[Attachment], adding: &[Attachment]) -> bool {
    require_fits(existing, adding).is_ok()
}

fn require_fits(existing: &[Attachment], adding: &[Attachment]) -> Result<(), WorkbenchError> {
    if existing.len() + adding.len() > MAX_ATTACHMENTS {
        return Err(WorkbenchError::Limit(format!(
            "A message can have at most {MAX_ATTACHMENTS} attachments."
        )));
    }
    let total: u64 = existing.iter().chain(adding).map(|item| item.bytes).sum();
    if total > MAX_TOTAL_BYTES {
        return Err(WorkbenchError::Limit(
            "The attachments of a message can be at most 32 MB together.".into(),
        ));
    }
    Ok(())
}

/// Adds `adding` after what `holder` lists, inside the caller's transaction. Refuses with
/// `Limit` when the list would exceed [`MAX_ATTACHMENTS`] or [`MAX_TOTAL_BYTES`].
pub(crate) fn append(
    connection: &Connection,
    holder: Holder<'_>,
    adding: &[Attachment],
) -> Result<(), WorkbenchError> {
    if adding.is_empty() {
        return Ok(());
    }
    let existing = list(connection, holder)?;
    require_fits(&existing, adding)?;
    let (table, keys, values) = holder.link();
    let placeholders = (1..=keys.len() + 2)
        .map(|index| format!("?{index}"))
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        "INSERT INTO {table}({},ordinal,attachment_id) VALUES({placeholders})",
        keys.join(",")
    );
    for (ordinal, attachment) in (existing.len()..).zip(adding) {
        let mut row = values.clone();
        row.push(Value::Integer(ordinal as i64));
        row.push(Value::Text(attachment.id.clone()));
        connection.execute(&sql, params_from_iter(row))?;
    }
    Ok(())
}

/// Copies what `from` lists after what `to` lists, inside the caller's transaction, with
/// [`append`]'s limits.
pub(crate) fn copy(
    connection: &Connection,
    from: Holder<'_>,
    to: Holder<'_>,
) -> Result<(), WorkbenchError> {
    append(connection, to, &list(connection, from)?)
}

/// The refusal of Steer now for a follow-up with attachments: in this increment such a message
/// waits for the turn to end (the interface disables Steer now).
pub(crate) fn steer_refusal() -> WorkbenchError {
    WorkbenchError::Unavailable(
        "Messages with attachments can't be steered into a running turn yet. Send it after the turn ends."
            .into(),
    )
}

impl Workbench {
    /// Where to read the bytes of attachment `digest` and their media type, for the interface's
    /// attachment route. Served only while a message, a follow-up or a draft's current revision
    /// of this store references it; anything else, including an object other records keep, is
    /// `NotFound`. A malformed digest is `InvalidInput`.
    ///
    /// On a guest, the object of a replica message's attachment is fetched from the host the
    /// first time it is needed ([`crate::collaboration::replica::fetch_attachment`]): the call
    /// waits for the transfer for at most [`crate::collaboration::replica::ATTACHMENT_FETCH_TIMEOUT`],
    /// verifies the bytes against the digest and installs them in the object store, so the path
    /// returned always names a complete object. Errors of that fetch: `NotFound` when the host no
    /// longer serves the file, `Unavailable` when the host cannot be reached or does not answer
    /// in time (the interface answers 404 and 503 respectively and may ask again). Any other
    /// call only reads.
    pub fn attachment_object(&self, digest: &str) -> Result<AttachmentObject, WorkbenchError> {
        if digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(WorkbenchError::InvalidInput(
                "An attachment digest is 64 hexadecimal digits.".into(),
            ));
        }
        let media_type: Option<String> = {
            let reads = self.core.reads()?;
            rusqlite::OptionalExtension::optional(reads.query_row(
                &format!(
                    "SELECT media_type FROM ({REFERENCED_ATTACHMENTS}) WHERE digest=?1 LIMIT 1"
                ),
                [digest],
                |row| row.get(0),
            ))?
        };
        let media_type = media_type.ok_or_else(|| {
            WorkbenchError::NotFound("No message or draft has this attachment.".into())
        })?;
        let path = crate::storage::object_path(self.core.directory(), digest)?;
        if !path.is_file() {
            crate::collaboration::replica::fetch_attachment(&self.core, digest)?;
        }
        Ok(AttachmentObject { media_type, path })
    }
}

/// Why the composer cannot take attachments.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum AttachmentsUnavailableReason {
    /// A discussion visible to everyone in a specification this person joined: attachments
    /// would have to reach the host, which this increment does not send. A discussion visible
    /// only to this person takes attachments.
    JoinedSharedDiscussion,
}

/// Why attachments are unavailable in a discussion of `specification_id` with `visibility`;
/// `None` when they are available. Used by [`Workbench::add_draft_attachment`], which refuses
/// with [`attachments_refusal`], and by the composer state so the interface can disable the
/// paperclip ahead of time. A project discussion is never a replica's.
pub(crate) fn unavailable(
    connection: &Connection,
    specification_id: Option<&str>,
    visibility: crate::conversations::DiscussionVisibility,
) -> Result<Option<AttachmentsUnavailableReason>, WorkbenchError> {
    let Some(specification_id) = specification_id else {
        return Ok(None);
    };
    if !visibility.leaves_device() {
        return Ok(None);
    }
    Ok(matches!(
        crate::collaboration::replica::authority(connection, specification_id)?,
        crate::collaboration::replica::Authority::Replica { .. }
    )
    .then_some(AttachmentsUnavailableReason::JoinedSharedDiscussion))
}

/// The refusal for [`AttachmentsUnavailableReason`]: `Unavailable`, nothing was stored.
pub(crate) fn attachments_refusal(reason: AttachmentsUnavailableReason) -> WorkbenchError {
    match reason {
        AttachmentsUnavailableReason::JoinedSharedDiscussion => WorkbenchError::Unavailable(
            "Attachments can't be sent in a shared discussion you joined yet. Start a discussion visible only to you to attach files for your agent."
                .into(),
        ),
    }
}

#[cfg(test)]
mod tests;
