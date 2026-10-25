//! The agent's view of a design request (SPEC-024 design §9, REQ-181.5): the untrusted context
//! entry `peerspec_design_request`, frozen with the turn's capture when it is admitted and sent
//! with the turn of the message it belongs to.
//!
//! Each place carries its screen and revision, the element's landmarks and its full source range
//! and lines in that revision (REQ-182.4, from the source map of the retained revision), the box,
//! styles, role and name the frame reported and the person's words. The request's text (with the
//! tray note) is the triggering message itself. Pictures and the canvas map join the entry in
//! later increments (SPEC-024 T4.4, T6.1).
use super::requests::{
    DesignAction, DesignPlaceBox, DesignPlaceTarget, DesignViewport, StoredBlocked,
    StoredRequestPlace, stored_request,
};
use super::source_map::SourceMap;
use crate::WorkbenchError;
use crate::anchors::StandIn;
use crate::discussions::retained_source;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// Who computed a place's accessible role and name: the probe, from the element's markup.
const ACCESSIBILITY_SOURCE: &str = "Peer Spec";

/// The `peerspec_design_request` entry of a turn, frozen in its capture.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct DesignRequestContext {
    pub action: DesignAction,
    /// The canvas the request was sent from, relative to the specification.
    pub canvas: Option<String>,
    pub viewport: DesignViewport,
    pub places: Vec<PlaceContext>,
    /// What the frames of the request's screens blocked (REQ-173.5).
    pub blocked_requests: Vec<StoredBlocked>,
}

/// One place as the agent receives it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct PlaceContext {
    pub number: u8,
    /// `Element`, `Screen` or `Area`.
    pub kind: String,
    pub words: String,
    pub screen: ScreenContext,
    /// `None` for a screen or an area.
    pub element: Option<ElementContext>,
    /// The element's full range in the screen's revision; `None` for a screen or an area.
    pub source: Option<SourceRangeContext>,
    /// The element's box as reported, or an area's region; `None` for a screen.
    #[serde(rename = "box")]
    pub bounds: Option<DesignPlaceBox>,
    pub styles: BTreeMap<String, String>,
    pub accessibility: AccessibilityContext,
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
/// one.
pub(crate) fn request_context(
    connection: &Connection,
    directory: &Path,
    message_id: &str,
) -> Result<Option<DesignRequestContext>, WorkbenchError> {
    let Some(request) = stored_request(connection, message_id)? else {
        return Ok(None);
    };
    let places = request
        .places
        .iter()
        .map(|place| place_context(directory, place))
        .collect::<Result<_, _>>()?;
    Ok(Some(DesignRequestContext {
        action: request.action,
        canvas: request.canvas_path,
        viewport: request.viewport,
        places,
        blocked_requests: request.blocked,
    }))
}

fn place_context(
    directory: &Path,
    place: &StoredRequestPlace,
) -> Result<PlaceContext, WorkbenchError> {
    let landmarks = place.anchor.element().ok_or_else(|| {
        WorkbenchError::RecoveryRequired("A design place has no element anchor.".into())
    })?;
    let (kind, element, source, bounds) = match &place.target {
        DesignPlaceTarget::Element { stand_in, .. } => {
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
            (
                "Element",
                Some(ElementContext {
                    tag: landmarks.tag.clone(),
                    path,
                    text: landmarks.text_excerpt.clone(),
                    stand_in: stand_in.clone(),
                }),
                Some(element_range(directory, place)?),
                place.details.bounds,
            )
        }
        DesignPlaceTarget::Screen => ("Screen", None, None, None),
        DesignPlaceTarget::Area { region } => (
            "Area",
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
        bounds,
        styles: place.details.styles.clone(),
        accessibility: AccessibilityContext {
            role: place.details.role.clone(),
            name: place.details.name.clone(),
            computed_by: ACCESSIBILITY_SOURCE.to_owned(),
        },
    })
}

/// The full range and lines of an element place in its retained revision.
fn element_range(
    directory: &Path,
    place: &StoredRequestPlace,
) -> Result<SourceRangeContext, WorkbenchError> {
    let bytes = retained_source(directory, place.anchor.original_revision())?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| WorkbenchError::RecoveryRequired("A retained design is not UTF-8.".into()))?;
    let map = SourceMap::parse(text)
        .map_err(|error| WorkbenchError::RecoveryRequired(error.to_string()))?;
    let element = usize::try_from(place.anchor.range().start())
        .ok()
        .and_then(|offset| map.element_at(offset))
        .ok_or_else(|| {
            WorkbenchError::RecoveryRequired(
                "A design place is not a start tag of its revision.".into(),
            )
        })?;
    let range = element.full_range();
    let lines = map.lines(element);
    Ok(SourceRangeContext {
        bytes: [range.start as u64, range.end as u64],
        lines: [lines.first, lines.last],
    })
}
