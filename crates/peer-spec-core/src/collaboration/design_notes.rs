//! The design requests of shared messages on the wire (`design` capability, SPEC-024 design §13):
//! the request a guest sends with its message, the host's [`DesignNotes`], the store queries on
//! both sides and the guest's application of a note.
//!
//! A design request is a message with rows beside it: its action and view facts
//! (`design_requests`), its numbered places with their anchor evidence (`design_places`) and the
//! screen and role of each picture (`design_pictures`); the pictures themselves are the message's
//! attachments ([`super::attachment_notes`]). Like attachment notes, design notes are neither
//! durable nor part of the hash-chained log: `MessagePosted` records keep their exact bytes, so a
//! peer without the capability sees a plain message with its attachments. The host sends the
//! notes of the messages a batch posts right after that batch's attachment notes, and every note
//! of the session once when a capable member resumes. A note replaces the request of one message
//! on the guest; applying the same note again changes nothing. A note on a message the guest does
//! not hold yet, or whose pictures' attachments it does not list yet, is skipped: the batch that
//! carries the message is followed by its attachment notes and then its design notes.
//!
//! A guest sends its request in the `design` field of `CreateDiscussion` or `PostMessage`
//! ([`DesignPost`]) together with the attachments that hold its pictures. It uploads each picture
//! over the object path first ([`super::protocol::replication::ObjectUpload`]); the host checks the
//! upload, and refuses a command that references a picture this member did not upload.
//!
//! Places carry the reported details as JSON text: they hold fractional and negative numbers,
//! which strict control JSON does not carry. View facts that only hold on the sender's device (the
//! files its view loaded) are not sent; a received request records none.
//!
//! Dependency direction: uses the codec, `crate::attachments` and `crate::design::requests` (place
//! and picture rules); used by `hosting` (reads and the guest's commands) and `replica` (writes
//! and the outbox).
use super::attachment_notes::WireAttachment;
use super::hosting::{local_message_of, wire_id};
use super::protocol::command::CommandEnvelope;
use super::protocol::frame::FrameKind;
use super::protocol::scalar::{Sha256Digest, WireUuid};
use super::protocol::{ControlMessage, DecodeError, strict_json, wire_names};
use crate::attachments::{self, Attachment, Holder};
use crate::design::requests::{self as design, MAXIMUM_PLACES, MAXIMUM_WORDS_BYTES};
use crate::spec_path::SpecPath;
use crate::{WorkbenchError, files};
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Most notes in one [`DesignNotes`] message. A request with many places is large (each place's
/// words allow 4 KiB), so every note travels alone.
pub const MAX_DESIGN_NOTES: usize = 1;
/// Most pictures one shared message lists (`design_pictures.ordinal`): a message's attachment
/// limit. This is deliberately more than a person's request may capture
/// ([`design::MAXIMUM_PICTURES`], which a guest's upload and the host's recording enforce): the
/// notes also carry the host's look-again messages, whose variation result has pictures of three
/// screens in three alternatives each.
const MAXIMUM_PICTURES: usize = attachments::MAX_ATTACHMENTS;
/// Most blocked requests one request lists (REQ-173.5).
const MAXIMUM_BLOCKED: usize = 50;
/// Most bytes of a path, a canvas node, a size or action detail, or a blocked entry's field.
const MAXIMUM_TEXT_BYTES: usize = 1024;
/// Most bytes of a place's anchor evidence or reported details.
const MAXIMUM_EVIDENCE_BYTES: usize = 16 * 1024;

wire_names! {
    /// What a design request asks (`design_requests.action`).
    pub enum WireDesignAction {
        Describe,
        Polish,
        Variations,
        ComponentEdit,
        ComponentUse,
        AddStates,
        FillContent,
        CheckSizes,
        NewScreen,
    }
}

wire_names! {
    /// What a place is on its screen (`design_places.kind`).
    pub enum WirePlaceKind {
        Element,
        Screen,
        Area,
        Point,
    }
}

wire_names! {
    /// Why a design message carries a picture (`design_pictures.role`).
    pub enum WirePictureRole {
        Request,
        LookAgain,
    }
}

/// One numbered place of a shared request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireDesignPlace {
    /// 1 to 24, in order.
    pub number: u8,
    pub kind: WirePlaceKind,
    /// The design, relative to the shared specification's folder.
    pub screen_path: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub screen_node: Option<String>,
    /// The design revision the anchor holds.
    pub source_revision: String,
    /// The anchor evidence (`SourceAnchor` JSON text), as `SharedAnchor` carries it.
    pub evidence: String,
    pub words: String,
    /// What the frame reported when the place was picked (`DesignPlaceDetails` JSON text).
    pub details: String,
}

/// One picture of a shared request: the attachment that holds it, or why there is none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireDesignPicture {
    /// 1 to 10, in order.
    pub ordinal: u8,
    pub role: WirePictureRole,
    pub screen_path: String,
    /// 1 to 3, for a variant of a Variations request.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub variant: Option<u8>,
    /// The point or area a close-up shows (SPEC-034 D8); absent for a whole screen.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub place: Option<u8>,
    /// The message attachment that holds the picture (its record identity).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub attachment: Option<WireUuid>,
    /// Why the capture failed; present exactly when `attachment` is absent.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub no_picture_reason: Option<String>,
}

/// A request the sender's view blocked, as the agent context lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireBlocked {
    pub kind: String,
    pub url: String,
    pub reason: String,
}

/// The design request of one shared message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireDesignRequest {
    /// Place 1's design; empty for a request for a new screen.
    pub relative_path: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub canvas_path: Option<String>,
    pub action: WireDesignAction,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub action_detail: Option<String>,
    pub viewport_width: u32,
    pub viewport_height: u32,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "strict_json::present"
    )]
    pub size_name: Option<String>,
    pub look_again: bool,
    pub blocked: Vec<WireBlocked>,
    pub places: Vec<WireDesignPlace>,
    pub pictures: Vec<WireDesignPicture>,
}

fn bounded(text: &str) -> bool {
    text.len() <= MAXIMUM_TEXT_BYTES
}

impl WireDesignRequest {
    /// The structural rules a decoder checks; the place and picture rules of the design module
    /// apply when the request is recorded ([`record`]).
    fn valid(&self) -> bool {
        let new_screen = self.action == WireDesignAction::NewScreen;
        let places_valid = if new_screen {
            self.places.is_empty() && self.relative_path.is_empty()
        } else {
            (1..=MAXIMUM_PLACES).contains(&self.places.len())
        };
        places_valid
            && bounded(&self.relative_path)
            && self.canvas_path.as_deref().is_none_or(bounded)
            && self.action_detail.as_deref().is_none_or(bounded)
            && self.size_name.as_deref().is_none_or(bounded)
            && self.blocked.len() <= MAXIMUM_BLOCKED
            && self
                .blocked
                .iter()
                .all(|entry| bounded(&entry.kind) && bounded(&entry.url) && bounded(&entry.reason))
            && self.places.iter().zip(1..).all(|(place, number)| {
                place.number == number
                    && bounded(&place.screen_path)
                    && place.screen_node.as_deref().is_none_or(bounded)
                    && bounded(&place.source_revision)
                    && place.evidence.len() <= MAXIMUM_EVIDENCE_BYTES
                    && place.details.len() <= MAXIMUM_EVIDENCE_BYTES
                    && place.words.len() <= MAXIMUM_WORDS_BYTES
            })
            && self.pictures.len() <= MAXIMUM_PICTURES
            && self.pictures.iter().zip(1..).all(|(picture, ordinal)| {
                picture.ordinal == ordinal
                    && bounded(&picture.screen_path)
                    && picture
                        .variant
                        .is_none_or(|variant| (1..=3).contains(&variant))
                    && picture.attachment.is_some() != picture.no_picture_reason.is_some()
                    && picture.no_picture_reason.as_deref().is_none_or(bounded)
            })
    }

    /// The attachments the pictures name, in picture order.
    fn attachments(&self) -> impl Iterator<Item = WireUuid> + '_ {
        self.pictures
            .iter()
            .filter_map(|picture| picture.attachment)
    }
}

/// The design request of one shared message, as the host lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesignNote {
    pub message: WireUuid,
    pub request: WireDesignRequest,
}

/// A host-to-guest control message (`design` only) with the design requests of shared messages.
/// Not durable and not part of the hash-chained log (see the module documentation).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesignNotes {
    pub notes: Vec<DesignNote>,
}

impl ControlMessage for DesignNotes {
    const KIND: FrameKind = FrameKind::DesignNotes;

    fn check(&self) -> Result<(), DecodeError> {
        if self.notes.len() > MAX_DESIGN_NOTES {
            return Err(DecodeError::TooManyItems {
                limit: MAX_DESIGN_NOTES,
            });
        }
        if self.notes.iter().all(|note| note.request.valid()) {
            Ok(())
        } else {
            Err(DecodeError::Inconsistent)
        }
    }
}

/// The `design` field of a guest's `CreateDiscussion` or `PostMessage`: its request and the
/// attachments that hold the request's pictures, each uploaded before the command is sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesignPost {
    pub request: WireDesignRequest,
    /// Exactly the attachments the pictures name, in picture order.
    pub attachments: Vec<WireAttachment>,
}

impl DesignPost {
    /// Whether the request is well formed and its attachments are exactly the pictures', at
    /// most a message's attachments.
    pub(crate) fn valid(&self) -> bool {
        self.request.valid()
            && self.attachments.len() <= attachments::MAX_ATTACHMENTS
            && self.attachments.iter().all(WireAttachment::valid)
            && self
                .request
                .attachments()
                .eq(self.attachments.iter().map(|attachment| attachment.id))
    }
}

/// The picture objects `command`'s design request references: what the guest uploads before it
/// sends the command. Empty for a command without a design request.
pub fn uploads_of(command: &CommandEnvelope) -> Vec<Sha256Digest> {
    let Some(design) = command.input.get("design") else {
        return Vec::new();
    };
    let Ok(post) = serde_json::from_value::<DesignPost>(design.clone()) else {
        return Vec::new();
    };
    let mut digests = Vec::new();
    for attachment in post.attachments {
        if !digests.contains(&attachment.digest) {
            digests.push(attachment.digest);
        }
    }
    digests
}

/// The design request recorded with the local message `message_id`, in its wire form; `None` for a
/// message without one. A picture's attachment is named by the record at its ordinal.
pub(crate) fn request_of(
    connection: &Connection,
    message_id: &str,
) -> Result<Option<WireDesignRequest>, WorkbenchError> {
    type Row = (
        String,
        Option<String>,
        String,
        Option<String>,
        u32,
        u32,
        Option<String>,
        String,
        bool,
    );
    let row: Option<Row> = connection
        .query_row(
            "SELECT relative_path,canvas_path,action,action_detail,viewport_width,viewport_height,
                    size_name,blocked,look_again
             FROM design_requests WHERE message_id=?1",
            [message_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                    row.get(8)?,
                ))
            },
        )
        .optional()?;
    let Some((
        relative_path,
        canvas_path,
        action,
        action_detail,
        viewport_width,
        viewport_height,
        size_name,
        blocked,
        look_again,
    )) = row
    else {
        return Ok(None);
    };
    let damaged = |what: &str| WorkbenchError::RecoveryRequired(format!("A stored design {what}."));
    let action =
        WireDesignAction::from_name(&action).ok_or_else(|| damaged("action is unknown"))?;
    let blocked: Vec<design::StoredBlocked> = serde_json::from_str(&blocked)?;
    let mut places_query = connection.prepare_cached(
        "SELECT number,kind,screen_path,screen_node,source_revision,evidence,words,details
         FROM design_places WHERE owner_kind='Message' AND owner_id=?1 ORDER BY number",
    )?;
    let places = places_query
        .query_map([message_id], |row| {
            Ok((
                row.get::<_, u8>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(
            |(
                number,
                kind,
                screen_path,
                screen_node,
                source_revision,
                evidence,
                words,
                details,
            )| {
                Ok(WireDesignPlace {
                    number,
                    kind: WirePlaceKind::from_name(&kind)
                        .ok_or_else(|| damaged("place kind is unknown"))?,
                    screen_path,
                    screen_node,
                    source_revision,
                    evidence,
                    words,
                    details: design::shared_details(&details)?,
                })
            },
        )
        .collect::<Result<Vec<_>, WorkbenchError>>()?;
    let mut pictures_query = connection.prepare_cached(
        "SELECT g.ordinal,g.role,g.screen_path,g.variant,l.attachment_id,g.no_picture_reason,
                g.place
         FROM design_pictures g
         LEFT JOIN message_attachments l ON l.message_id=g.message_id AND l.ordinal=g.attachment_ordinal
         WHERE g.message_id=?1 ORDER BY g.ordinal",
    )?;
    let pictures = pictures_query
        .query_map([message_id], |row| {
            Ok((
                row.get::<_, u8>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<u8>>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<u8>>(6)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(
            |(ordinal, role, screen_path, variant, attachment, no_picture_reason, place)| {
                let attachment = match (attachment, &no_picture_reason) {
                    (Some(id), None) => {
                        Some(WireUuid::parse(&id).map_err(|_| damaged("picture has no UUID"))?)
                    }
                    (None, Some(_)) => None,
                    _ => return Err(damaged("picture lost its attachment")),
                };
                Ok(WireDesignPicture {
                    ordinal,
                    role: WirePictureRole::from_name(&role)
                        .ok_or_else(|| damaged("picture role is unknown"))?,
                    screen_path,
                    variant,
                    place,
                    attachment,
                    no_picture_reason,
                })
            },
        )
        .collect::<Result<Vec<_>, WorkbenchError>>()?;
    Ok(Some(WireDesignRequest {
        relative_path,
        canvas_path,
        action,
        action_detail,
        viewport_width,
        viewport_height,
        size_name,
        look_again,
        blocked: blocked
            .into_iter()
            .map(|entry| WireBlocked {
                kind: entry.kind,
                url: entry.url,
                reason: entry.reason,
            })
            .collect(),
        places,
        pictures,
    }))
}

/// The `design` field the guest sends with its local message `message_id`: its request and the
/// attachments that hold the pictures; `None` for a message without a design request.
pub(crate) fn post_of(
    connection: &Connection,
    message_id: &str,
) -> Result<Option<DesignPost>, WorkbenchError> {
    let Some(request) = request_of(connection, message_id)? else {
        return Ok(None);
    };
    let listed = attachments::list(connection, Holder::Message(message_id))?;
    let attachments = request
        .attachments()
        .map(|id| {
            listed
                .iter()
                .find(|attachment| WireUuid::parse(&attachment.id).ok() == Some(id))
                .and_then(WireAttachment::from_record)
                .ok_or_else(|| {
                    WorkbenchError::RecoveryRequired(
                        "A design picture's attachment is not listed with its message.".into(),
                    )
                })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Some(DesignPost {
        request,
        attachments,
    }))
}

/// The most message identities one statement of [`notes_for`] binds.
const LOOKUP_CHUNK: usize = 500;

/// The notes on `messages` (wire identities) as the host's store holds them, in the order of
/// `messages`; a message without a design request has no note.
pub(crate) fn notes_for(
    connection: &Connection,
    messages: &[WireUuid],
) -> Result<Vec<DesignNote>, WorkbenchError> {
    let mut held: Vec<(WireUuid, String)> = Vec::new();
    for chunk in messages.chunks(LOOKUP_CHUNK) {
        let placeholders = vec!["?"; chunk.len()].join(",");
        let mut query = connection.prepare(&format!(
            "SELECT message_id FROM design_requests WHERE lower(message_id) IN ({placeholders})"
        ))?;
        let found = query
            .query_map(
                params_from_iter(chunk.iter().map(WireUuid::to_string)),
                |row| row.get::<_, String>(0),
            )?
            .collect::<Result<Vec<_>, _>>()?;
        held.extend(
            found
                .into_iter()
                .filter_map(|local| Some((wire_id(&local)?, local))),
        );
    }
    let mut notes = Vec::new();
    for message in messages {
        let Some((_, local)) = held.iter().find(|(wire, _)| wire == message) else {
            continue;
        };
        if let Some(request) = request_of(connection, local)? {
            notes.push(DesignNote {
                message: *message,
                request,
            });
        }
    }
    Ok(notes)
}

/// The wire identities of every message with a design request.
pub(crate) fn messages_with_design_requests(
    connection: &Connection,
) -> Result<Vec<WireUuid>, WorkbenchError> {
    let mut query = connection.prepare("SELECT message_id FROM design_requests")?;
    let ids = query
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ids.iter().filter_map(|id| wire_id(id)).collect())
}

/// Makes `request` the design request of the local message `message_id` of `specification_id`,
/// inside the caller's transaction, replacing whatever it had: its `design_requests` row, its
/// places and its picture rows. Every place must pass the design module's rules and every picture
/// must name an attachment the message lists. Returns whether anything changed; recording the
/// same request again changes nothing.
///
/// Errors: `InvalidInput` for a request that breaks a rule, as nothing is written.
pub(crate) fn record(
    connection: &Connection,
    message_id: &str,
    specification_id: &str,
    request: &WireDesignRequest,
) -> Result<bool, WorkbenchError> {
    let invalid = |what: &str| WorkbenchError::InvalidInput(format!("A shared design {what}."));
    if !request.valid() {
        return Err(invalid("request is malformed"));
    }
    if request_of(connection, message_id)?.as_ref() == Some(request) {
        return Ok(false);
    }
    let places = request
        .places
        .iter()
        .map(|place| {
            design::shared_place(
                place.kind.as_str(),
                &place.screen_path,
                place.screen_node.as_deref(),
                &place.source_revision,
                &place.evidence,
                &place.details,
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let listed = attachments::list(connection, Holder::Message(message_id))?;
    let mut ordinals = Vec::with_capacity(request.pictures.len());
    let mut named: HashSet<WireUuid> = HashSet::new();
    for picture in &request.pictures {
        // A look-again picture names its screen without a place: it is held to the same path
        // rules as a place's screen.
        if SpecPath::parse(&picture.screen_path).is_err()
            || !matches!(
                files::kind(&picture.screen_path),
                crate::DocumentKind::Design
            )
        {
            return Err(invalid("picture is not of an HTML design"));
        }
        let on_a_place = request
            .places
            .iter()
            .any(|place| place.screen_path == picture.screen_path);
        if picture.role == WirePictureRole::Request && !on_a_place {
            return Err(invalid("picture is of a screen none of its places is on"));
        }
        if let Some(number) = picture.place {
            let shown = picture.role == WirePictureRole::Request
                && picture.variant.is_none()
                && request.places.iter().any(|place| {
                    place.number == number
                        && place.screen_path == picture.screen_path
                        && matches!(place.kind, WirePlaceKind::Point | WirePlaceKind::Area)
                });
            if !shown {
                return Err(invalid("close-up is not of a point or area on its screen"));
            }
        }
        let ordinal = match picture.attachment {
            None => None,
            Some(id) => {
                if !named.insert(id) {
                    return Err(invalid("picture shares its attachment"));
                }
                let position = listed
                    .iter()
                    .position(|attachment: &Attachment| {
                        WireUuid::parse(&attachment.id).ok() == Some(id)
                    })
                    .ok_or_else(|| {
                        invalid("picture names an attachment its message does not list")
                    })?;
                Some(position as i64)
            }
        };
        ordinals.push(ordinal);
    }
    forget_message(connection, message_id)?;
    connection.execute(
        "INSERT INTO design_requests(message_id,relative_path,canvas_path,action,action_detail,
             viewport_width,viewport_height,size_name,blocked,loaded_paths,look_again)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,'[]',?10)",
        params![
            message_id,
            request.relative_path,
            request.canvas_path,
            request.action.as_str(),
            request.action_detail,
            request.viewport_width,
            request.viewport_height,
            request.size_name,
            serde_json::to_string(
                &request
                    .blocked
                    .iter()
                    .map(|entry| design::StoredBlocked {
                        kind: entry.kind.clone(),
                        url: entry.url.clone(),
                        reason: entry.reason.clone(),
                    })
                    .collect::<Vec<_>>()
            )?,
            request.look_again,
        ],
    )?;
    for (place, (evidence_digest, details)) in request.places.iter().zip(places) {
        connection.execute(
            "INSERT INTO design_places(owner_kind,owner_id,number,kind,specification_id,screen_path,
                 screen_node,source_revision,evidence,evidence_digest,words,details)
             VALUES('Message',?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![
                message_id,
                place.number,
                place.kind.as_str(),
                specification_id,
                place.screen_path,
                place.screen_node,
                place.source_revision,
                place.evidence,
                evidence_digest,
                place.words,
                details,
            ],
        )?;
    }
    for (picture, ordinal) in request.pictures.iter().zip(ordinals) {
        connection.execute(
            "INSERT INTO design_pictures(message_id,ordinal,role,screen_path,variant,
                 attachment_ordinal,no_picture_reason,place)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                message_id,
                picture.ordinal,
                picture.role.as_str(),
                picture.screen_path,
                picture.variant,
                ordinal,
                picture.no_picture_reason,
                picture.place,
            ],
        )?;
    }
    Ok(true)
}

/// Deletes the design request rows of one message, inside the caller's transaction.
fn forget_message(connection: &Connection, message_id: &str) -> Result<(), WorkbenchError> {
    for sql in [
        "DELETE FROM design_requests WHERE message_id=?1",
        "DELETE FROM design_places WHERE owner_kind='Message' AND owner_id=?1",
        "DELETE FROM design_pictures WHERE message_id=?1",
    ] {
        connection.execute(sql, [message_id])?;
    }
    Ok(())
}

/// Makes the design request of the replica message named by `note` the note's, inside the
/// caller's transaction, with the places on `specification_id` (the replica's). Returns the
/// message's conversation when the request changed; `None` for a message this replica does not
/// hold in a discussion of `specification_id`, one whose pictures' attachments it does not list
/// yet, or an identical request.
pub(crate) fn apply_note(
    connection: &Connection,
    specification_id: &str,
    note: &DesignNote,
) -> Result<Option<String>, WorkbenchError> {
    let Some(message) = local_message_of(connection, specification_id, note.message)? else {
        return Ok(None);
    };
    let listed = attachments::list(connection, Holder::Message(&message))?;
    let held = note.request.attachments().all(|id| {
        listed
            .iter()
            .any(|attachment| WireUuid::parse(&attachment.id).ok() == Some(id))
    });
    if !held || !record(connection, &message, specification_id, &note.request)? {
        return Ok(None);
    }
    Ok(Some(connection.query_row(
        "SELECT conversation_id FROM messages WHERE id=?1",
        [&message],
        |row| row.get(0),
    )?))
}
