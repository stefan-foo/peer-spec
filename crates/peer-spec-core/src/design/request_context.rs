//! The agent's view of a design request (SPEC-024 design §9, REQ-181.5): the untrusted context
//! entry `peerspec_design_request`, frozen with the turn's capture when it is admitted and sent
//! with the turn of the message it belongs to.
//!
//! Each place carries its screen and revision, the element's landmarks and its full source range
//! and lines in that revision (REQ-182.4, from the source map of the retained revision), the box,
//! styles, role and name the frame reported and the person's words. The request's text (with the
//! tray note) is the triggering message itself. A request sent from a canvas also carries the
//! canvas map (REQ-231.5), frozen from the saved specification when the turn's capture is built
//! ([`DesignRequestContext::freeze_canvas_map`]).
//!
//! Pictures (REQ-184, D53) are the message's own attachments: the context freezes which
//! attachment shows which screen and the screens whose picture could not be taken. The turn copies
//! the files into its capture like any attachment; [`DesignRequestContext::entry`] then names each
//! copy by path with its screen and role, and says whether the turn also gave it to the model as
//! an image (`given_as_image`), which depends on the model the turn runs with.
//!
//! An agent context keeps the request between its turns, so a turn whose context holds it sends
//! only its message's pictures ([`DesignRequestContext::request_digest`],
//! [`DesignRequestContext::pictures_digest`]).
use super::requests::{
    DesignAction, DesignPlaceBox, DesignPlaceComponent, DesignPlaceTarget, DesignViewport,
    StoredBlocked, StoredRequestPlace, stored_request,
};
use super::source_map::SourceMap;
use crate::design_protocol::PlaceReason;
use crate::WorkbenchError;
use crate::agent::AgentActionIntent;
use crate::anchors::StandIn;
use crate::discussions::retained_source;
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Who computed a place's accessible role and name: the probe, from the element's markup.
const ACCESSIBILITY_SOURCE: &str = "Peer Spec";
/// What a close-up of a place shows, as the agent reads it (SPEC-034 D8; a pointed element's
/// close-up shows its component).
const CLOSE_UP_SHOWS: &str =
    "a close-up of the numbered place on the screen (for a pointed element, its whole component)";

/// The `peerspec_design_request` entry of a turn, frozen in its capture.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct DesignRequestContext {
    pub action: DesignAction,
    /// The design system's component a component action names (REQ-235.3). Captures frozen
    /// before component actions existed have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component: Option<String>,
    /// The canvas the request was sent from, relative to the specification.
    pub canvas: Option<String>,
    /// The canvas node a new screen goes beside or into (Add ▸ New screen…, REQ-237.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beside: Option<String>,
    /// The text map of `canvas` (REQ-231.5), frozen when the capture is built; `None` off a
    /// canvas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas_map: Option<String>,
    pub viewport: DesignViewport,
    pub places: Vec<PlaceContext>,
    /// What the frames of the request's screens blocked (REQ-173.5).
    pub blocked_requests: Vec<StoredBlocked>,
    /// The message's pictures in their order, each one of its attachments. Captures frozen
    /// before pictures existed have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<PictureContext>,
    /// The screens whose picture could not be taken, with the reason (REQ-183, SCN-487).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing_pictures: Vec<MissingPicture>,
    /// The `/design` command was sent in a project chat: the turn writes the specification its
    /// designs belong to ([`super::guide::project_design_guide`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub project: bool,
}

/// One picture of a design message as the context freezes it: which attachment it is and what
/// it shows. Its path is known only once a turn copies it ([`DesignRequestContext::entry`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PictureContext {
    /// The message attachment that holds the picture.
    pub attachment_id: String,
    /// The screen's design, relative to the specification.
    pub screen: String,
    /// The variation shown, for a Variations request.
    pub variant: Option<u8>,
    /// The point or area a close-up shows (SPEC-034 D8). Captures frozen before close-ups
    /// existed have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<u8>,
    pub role: PictureRole,
}

/// Why a design message carries a picture (`design_pictures.role`); also what the transcript
/// reads with each picture (`requests::MessageDesignPicture`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum PictureRole {
    /// Taken when the person sent the request: the screen as they saw it.
    Request,
    /// Taken by the removed look-again pass (SPEC-024 REQ-185, removed by SPEC-035 D6) of the
    /// agent's copy after its change. No new message gets one; Peer Spec messages stored before
    /// keep theirs.
    LookAgain,
}

impl PictureRole {
    fn from_stored(value: &str) -> Result<Self, WorkbenchError> {
        match value {
            "Request" => Ok(Self::Request),
            "LookAgain" => Ok(Self::LookAgain),
            _ => Err(WorkbenchError::RecoveryRequired(format!(
                "A design picture has the unknown role {value}."
            ))),
        }
    }

    /// What a picture of this role shows, as the agent reads it.
    fn shows(self) -> &'static str {
        match self {
            Self::Request => "the screen with numbered places and previews",
            Self::LookAgain => "the agent's copy of the screen after its change",
        }
    }
}

/// A screen of the request whose picture could not be taken.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MissingPicture {
    pub screen: String,
    pub variant: Option<u8>,
    /// The point or area whose close-up is missing; `None` for a whole screen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<u8>,
    pub reason: String,
}

/// The `peerspec_design_request` entry as the agent reads it: the frozen request, unless the
/// context already holds it, with the message's pictures named for this turn.
#[derive(Serialize)]
struct Entry<'a> {
    #[serde(flatten)]
    request: Option<RequestEntry<'a>>,
    images: Vec<ImageEntry<'a>>,
    /// "No picture of ‹screen›: ‹reason›", as the message says (SCN-487).
    missing_pictures: Vec<String>,
}

/// The request without the message's pictures: what an agent context keeps between the turns of
/// a request ([`DesignRequestContext::request_digest`]).
#[derive(Serialize)]
struct RequestEntry<'a> {
    action: DesignAction,
    #[serde(skip_serializing_if = "Option::is_none")]
    component: &'a Option<String>,
    canvas: &'a Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    beside: &'a Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    canvas_map: &'a Option<String>,
    viewport: &'a DesignViewport,
    places: &'a [PlaceContext],
    blocked_requests: &'a [StoredBlocked],
}

/// One picture as the agent reads it.
#[derive(Serialize)]
struct ImageEntry<'a> {
    /// The picture's copy in the turn's capture; `None` when this device does not hold the file.
    path: Option<PathBuf>,
    screen: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    variant: Option<u8>,
    /// The place a close-up shows; absent for a picture of the whole screen.
    #[serde(skip_serializing_if = "Option::is_none")]
    place: Option<u8>,
    role: PictureRole,
    shows: &'static str,
    /// Whether the turn gave the copy to the model as an image; otherwise only this path names
    /// it (REQ-184.2).
    given_as_image: bool,
}

impl DesignRequestContext {
    /// The design guide this turn receives (`peerspec_design_guide`, REQ-187.2): a project
    /// chat's `/design` guide, else the action's guide, with the canvas format for a request from a canvas that may change it
    /// ([`DesignAction::changes_canvas`]) and, for a new screen sent from one, where its node
    /// goes. Variations sent from a canvas vary a whole screen as new screens beside it (the
    /// request refuses other places there).
    pub(crate) fn guide(&self) -> super::guide::DesignGuide {
        if self.project {
            return super::guide::project_design_guide();
        }
        if self.canvas.is_some() && self.action == DesignAction::Variations {
            return super::guide::canvas_variations_guide();
        }
        let guide = super::guide::design_guide(self.action);
        match (&self.canvas, self.action) {
            (Some(_), DesignAction::NewScreen) => super::guide::new_screen_on_canvas(guide),
            (Some(_), action) if action.changes_canvas() => super::guide::with_canvas_format(guide),
            _ => guide,
        }
    }

    /// Whether the turn receives the `peerspec_design_request` entry: every request but a new
    /// screen asked off a canvas, which names no place and no canvas (Design a screen).
    pub(crate) fn has_entry(&self) -> bool {
        self.action != DesignAction::NewScreen || self.canvas.is_some()
    }

    /// Freezes the map of the request's canvas from the saved specification rooted at `root`
    /// (REQ-231.5); nothing for a request off a canvas. A canvas that cannot be read or parsed
    /// is described as such, so the agent knows the map is missing and why.
    pub(crate) fn freeze_canvas_map(
        &mut self,
        root: &std::fs::File,
        cancellation: &crate::Cancellation,
    ) -> Result<(), WorkbenchError> {
        let Some(canvas) = &self.canvas else {
            return Ok(());
        };
        let map = match crate::spec_path::SpecPath::parse(canvas).and_then(|path| {
            crate::files::read_verified_with_cancellation(
                root,
                &path,
                crate::files::TEXT_LIMIT,
                cancellation,
            )
        }) {
            Ok(bytes) => super::canvas::canvas_map_of(canvas, &bytes),
            Err(error @ WorkbenchError::Cancelled(_)) => return Err(error),
            Err(error) => format!("Canvas {canvas} could not be read: {error}"),
        };
        self.canvas_map = Some(map);
        Ok(())
    }

    /// Whether `attachment_id` is one of the request's pictures.
    pub(crate) fn is_picture(&self, attachment_id: &str) -> bool {
        self.pictures
            .iter()
            .any(|picture| picture.attachment_id == attachment_id)
    }

    /// The digest of the request without the message's pictures, which an agent context keeps
    /// between the request's turns: a later turn of the request does not send it again.
    pub(crate) fn request_digest(&self) -> Result<String, serde_json::Error> {
        Ok(crate::files::digest(&serde_json::to_vec(
            &self.request_entry(),
        )?))
    }

    /// The digest of the message's pictures (which attachment shows which screen) and of the
    /// screens it holds no picture of; `None` when it has neither.
    pub(crate) fn pictures_digest(&self) -> Result<Option<String>, serde_json::Error> {
        if self.pictures.is_empty() && self.missing_pictures.is_empty() {
            return Ok(None);
        }
        Ok(Some(crate::files::digest(&serde_json::to_vec(&(
            &self.pictures,
            &self.missing_pictures,
        ))?)))
    }

    /// The text of the `peerspec_design_request` entry: the request when `with_request`
    /// (otherwise the context holds it), then the message's pictures. `copy` is the path of a
    /// picture's copy in the turn's capture (`None` when the turn copied none); `as_images` is
    /// whether the turn gives the copied pictures to the model as images.
    pub(crate) fn entry(
        &self,
        copy: impl Fn(&PictureContext) -> Option<PathBuf>,
        as_images: bool,
        with_request: bool,
    ) -> Result<String, serde_json::Error> {
        let images = self
            .pictures
            .iter()
            .map(|picture| {
                let path = copy(picture);
                ImageEntry {
                    given_as_image: as_images && path.is_some(),
                    path,
                    screen: &picture.screen,
                    variant: picture.variant,
                    place: picture.place,
                    role: picture.role,
                    shows: match picture.place {
                        Some(_) => CLOSE_UP_SHOWS,
                        None => picture.role.shows(),
                    },
                }
            })
            .collect();
        serde_json::to_string(&Entry {
            request: with_request.then(|| self.request_entry()),
            images,
            missing_pictures: self
                .missing_pictures
                .iter()
                .map(|missing| match missing.place {
                    Some(place) => format!(
                        "No close-up of place {place} on {}: {}",
                        missing.screen, missing.reason
                    ),
                    None => format!("No picture of {}: {}", missing.screen, missing.reason),
                })
                .collect(),
        })
    }

    fn request_entry(&self) -> RequestEntry<'_> {
        RequestEntry {
            action: self.action,
            component: &self.component,
            canvas: &self.canvas,
            beside: &self.beside,
            canvas_map: &self.canvas_map,
            viewport: &self.viewport,
            places: &self.places,
            blocked_requests: &self.blocked_requests,
        }
    }
}

/// One place as the agent receives it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct PlaceContext {
    pub number: u8,
    /// `Element`, `Screen`, `Area` or `Point`.
    pub kind: String,
    pub words: String,
    pub screen: ScreenContext,
    /// The element, or the element under a point; `None` for a screen or an area.
    pub element: Option<ElementContext>,
    /// The element's full range in the screen's revision; `None` for a screen or an area.
    pub source: Option<SourceRangeContext>,
    /// The component around the element (design §6); absent for a screen, an area, a place
    /// kept without one and captures frozen before components existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component: Option<ComponentContext>,
    /// Where a point is, in CSS pixels of the request's viewport (SPEC-034 D8); absent for every
    /// other place. Captures frozen before points existed have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point: Option<PointContext>,
    /// The element's box as reported (for a point, the box of the element under it), or an
    /// area's region; `None` for a screen.
    #[serde(rename = "box")]
    pub bounds: Option<DesignPlaceBox>,
    pub styles: BTreeMap<String, String>,
    pub accessibility: AccessibilityContext,
}

/// A point a person pointed at, in CSS pixels of the viewport it was pointed at.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct PointContext {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct ScreenContext {
    /// The design, relative to the specification.
    pub file: String,
    /// The canvas node, on a canvas.
    pub node: Option<String>,
    /// The state shown (the address's fragment), on a canvas.
    pub state: Option<String>,
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct ElementContext {
    pub tag: String,
    /// `tag#id.class` steps from the root, the element's own step last.
    pub path: Vec<String>,
    pub text: String,
    pub stand_in: Option<StandIn>,
}

/// The nearest component around a pointed element as the agent receives it: what the page
/// showed of it, its full range in the screen's revision and where the element sits in it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct ComponentContext {
    /// The component's tag in the page.
    pub tag: String,
    pub role: String,
    /// Its accessible name, or its first heading or caption.
    pub name: String,
    /// How many child elements it has (a table: its rows).
    pub children: u32,
    #[serde(rename = "box")]
    pub bounds: DesignPlaceBox,
    /// The component's full range, or that of its nearest ancestor in the file when
    /// `source_note` says it has no place of its own.
    pub source: SourceRangeContext,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_note: Option<String>,
    /// The table cell the element is or is in, when the component is its table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell: Option<CellContext>,
    /// Which of the component's children holds the element, when it is not a cell or the
    /// component itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<ItemContext>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CellContext {
    pub row: u32,
    pub column: u32,
    pub row_header: String,
    pub column_header: String,
}

/// The element's child of the component: number `index` (from 1) of `of`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ItemContext {
    pub index: u32,
    pub of: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct SourceRangeContext {
    /// Byte offsets `[start, end)` of the whole element.
    pub bytes: [u64; 2],
    /// The first and last line it covers, from 1.
    pub lines: [u64; 2],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct AccessibilityContext {
    pub role: String,
    pub name: String,
    pub computed_by: String,
}

/// The context entry of the design request posted as `message_id`, reading the retained
/// revisions of its places from the data directory `directory`; `None` for a message without
/// one. A `/design` message has a context only on a turn of
/// `intent` [`AgentActionIntent::RequestEdit`]: an answer-only turn answers the message as written
/// and gets no guide that asks for design files.
pub(crate) fn request_context(
    connection: &Connection,
    directory: &Path,
    message_id: &str,
    intent: AgentActionIntent,
) -> Result<Option<DesignRequestContext>, WorkbenchError> {
    let Some(request) = stored_request(connection, message_id)? else {
        return match intent {
            AgentActionIntent::RequestEdit => command_context(connection, message_id),
            AgentActionIntent::Answer | AgentActionIntent::PrepareWorkerRequest => Ok(None),
        };
    };
    let places = request
        .places
        .iter()
        .map(|place| place_context(directory, place))
        .collect::<Result<_, _>>()?;
    let (pictures, missing_pictures) = message_pictures(connection, message_id)?;
    Ok(Some(DesignRequestContext {
        action: request.action,
        component: request.component,
        canvas: request.canvas_path,
        beside: request.beside,
        canvas_map: None,
        viewport: request.viewport,
        places,
        blocked_requests: request.blocked,
        pictures,
        missing_pictures,
        project: false,
    }))
}

/// Derives the placeless command context from the stored human message, including replies and
/// delivered follow-ups, in a specification or a project chat. Keeping the command in the message
/// makes it survive draft restoration, retries and restarts without another persisted mode or
/// schema change.
fn command_context(
    connection: &Connection,
    message_id: &str,
) -> Result<Option<DesignRequestContext>, WorkbenchError> {
    let message: Option<(String, bool)> = connection
        .query_row(
            "SELECT v.body, c.specification_id IS NULL FROM messages m
             JOIN message_versions v ON v.message_id=m.id AND v.version=m.version
             JOIN conversations c ON c.id=m.conversation_id
             WHERE m.id=?1 AND m.actor='local-human'",
            [message_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((_, project)) = message.filter(|(body, _)| super::guide::is_design_command(body))
    else {
        return Ok(None);
    };
    Ok(Some(DesignRequestContext {
        action: DesignAction::NewScreen,
        component: None,
        canvas: None,
        beside: None,
        canvas_map: None,
        viewport: DesignViewport {
            width: 0,
            height: 0,
            name: None,
        },
        places: Vec::new(),
        blocked_requests: Vec::new(),
        pictures: Vec::new(),
        missing_pictures: Vec::new(),
        project,
    }))
}

/// The pictures of `message_id` in their order (`design_pictures`, each resolved to the message
/// attachment it names) and the screens whose capture failed.
fn message_pictures(
    connection: &Connection,
    message_id: &str,
) -> Result<(Vec<PictureContext>, Vec<MissingPicture>), WorkbenchError> {
    let mut query = connection.prepare_cached(
        "SELECT p.role,p.screen_path,p.variant,p.attachment_ordinal,l.attachment_id,
                p.no_picture_reason,p.place
         FROM design_pictures p
         LEFT JOIN message_attachments l
           ON l.message_id=p.message_id AND l.ordinal=p.attachment_ordinal
         WHERE p.message_id=?1 ORDER BY p.ordinal",
    )?;
    let rows = query
        .query_map([message_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<u8>>(2)?,
                row.get::<_, Option<i64>>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<u8>>(6)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut pictures = Vec::new();
    let mut missing = Vec::new();
    for (role, screen, variant, ordinal, attachment_id, reason, place) in rows {
        match (ordinal, attachment_id, reason) {
            (Some(_), Some(attachment_id), None) => pictures.push(PictureContext {
                attachment_id,
                screen,
                variant,
                place,
                role: PictureRole::from_stored(&role)?,
            }),
            (None, None, Some(reason)) => missing.push(MissingPicture {
                screen,
                variant,
                place,
                reason,
            }),
            _ => {
                return Err(WorkbenchError::RecoveryRequired(format!(
                    "The picture of {screen} names no attachment of its message."
                )));
            }
        }
    }
    Ok((pictures, missing))
}

fn place_context(
    directory: &Path,
    place: &StoredRequestPlace,
) -> Result<PlaceContext, WorkbenchError> {
    let landmarks = place.anchor.element().ok_or_else(|| {
        WorkbenchError::RecoveryRequired("A design place has no element anchor.".into())
    })?;
    let point = match &place.target {
        DesignPlaceTarget::Point { point, .. } => Some(PointContext {
            x: point.x,
            y: point.y,
        }),
        _ => None,
    };
    let (kind, element, source, component, bounds) = match &place.target {
        DesignPlaceTarget::Element { stand_in, .. } | DesignPlaceTarget::Point { stand_in, .. } => {
            let mut own = landmarks.tag.clone();
            if let Some(id) = &landmarks.id {
                own.push('#');
                own.push_str(id);
            }
            for class in &landmarks.classes {
                own.push('.');
                own.push_str(class);
            }
            let mut path = landmarks.path.clone();
            path.push(own);
            let bytes = retained_source(directory, place.anchor.original_revision())?;
            let text = std::str::from_utf8(&bytes).map_err(|_| {
                WorkbenchError::RecoveryRequired("A retained design is not UTF-8.".into())
            })?;
            let map = SourceMap::parse(text)
                .map_err(|error| WorkbenchError::RecoveryRequired(error.to_string()))?;
            let component = place
                .details
                .component
                .as_ref()
                .map(|component| component_context(&map, component))
                .transpose()?;
            (
                if point.is_some() { "Point" } else { "Element" },
                Some(ElementContext {
                    tag: landmarks.tag.clone(),
                    path,
                    text: landmarks.text_excerpt.clone(),
                    stand_in: stand_in.clone(),
                }),
                Some(
                    range_at(
                        &map,
                        place.anchor.range().start(),
                        "A design place is not a start tag of its revision.",
                    )?
                    .1,
                ),
                component,
                place.details.bounds,
            )
        }
        DesignPlaceTarget::Screen => ("Screen", None, None, None, None),
        DesignPlaceTarget::Area { region } => (
            "Area",
            None,
            None,
            None,
            Some(DesignPlaceBox {
                x: region.x,
                y: region.y,
                width: region.width,
                height: region.height,
            }),
        ),
    };
    Ok(PlaceContext {
        number: place.number,
        kind: kind.to_owned(),
        words: place.words.clone(),
        screen: ScreenContext {
            file: place.screen_path.clone(),
            node: place.screen_node.clone(),
            state: None,
            revision: place.anchor.original_revision().to_owned(),
        },
        element,
        source,
        component,
        point,
        bounds,
        styles: place.details.styles.clone(),
        accessibility: AccessibilityContext {
            role: place.details.role.clone(),
            name: place.details.name.clone(),
            computed_by: ACCESSIBILITY_SOURCE.to_owned(),
        },
    })
}

/// The element whose start tag is at `offset` in `map` and its full range and lines; `missing`
/// is the error when there is none.
fn range_at<'m>(
    map: &'m SourceMap<'_>,
    offset: u64,
    missing: &str,
) -> Result<(&'m super::source_map::SourceElement, SourceRangeContext), WorkbenchError> {
    let element = usize::try_from(offset)
        .ok()
        .and_then(|offset| map.element_at(offset))
        .ok_or_else(|| WorkbenchError::RecoveryRequired(missing.into()))?;
    let range = element.full_range();
    let lines = map.lines(element);
    Ok((
        element,
        SourceRangeContext {
            bytes: [range.start as u64, range.end as u64],
            lines: [lines.first, lines.last],
        },
    ))
}

/// The component of a place as the agent reads it, its range resolved in the place's revision
/// `map`. A component without a place of its own (made by script or added by the browser) has
/// the range of its nearest ancestor in the file, which `source_note` says.
fn component_context(
    map: &SourceMap<'_>,
    component: &DesignPlaceComponent,
) -> Result<ComponentContext, WorkbenchError> {
    let (element, source) = range_at(
        map,
        component.offset,
        "A design place's component is not a start tag of its revision.",
    )?;
    let why = match component.reason {
        PlaceReason::Own => None,
        PlaceReason::ScriptMade => Some("was made by the design's script"),
        PlaceReason::BrowserAdded => Some("was added by the browser"),
    };
    Ok(ComponentContext {
        tag: component.tag.clone(),
        role: component.role.clone(),
        name: component.name.clone(),
        children: component.children,
        bounds: component.bounds,
        source,
        source_note: why.map(|why| {
            format!(
                "The <{}> component {why} and is not in the file: source is the range of its nearest ancestor in the file, <{}>.",
                component.tag,
                element.tag()
            )
        }),
        cell: component.cell.as_ref().map(|cell| CellContext {
            row: cell.row,
            column: cell.column,
            row_header: cell.row_header.clone(),
            column_header: cell.column_header.clone(),
        }),
        item: component.item.map(|index| ItemContext {
            index,
            of: component.children,
        }),
    })
}
