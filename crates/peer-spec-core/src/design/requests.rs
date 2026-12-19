//! Design drafts and sent design requests (SPEC-024 design §8, ADR-003).
//!
//! A design draft is the unsent work on one design or canvas (one per specification and path on
//! this device): the kept places with their words, the tray note, the recipient and the size. It
//! outlives the transient inline discussion drafts, Done, restarts and
//! document switches (REQ-178.3), and opening a design writes nothing. A sent request belongs to
//! the posted message: its action and view facts (`design_requests`), its numbered places
//! (`design_places`, also held by drafts), the screen and role of each picture
//! (`design_pictures`; the bytes are the message's attachments).
//!
//! Every place holds an element anchor (`anchors::element`) captured by the core from the saved
//! design at the place's `source_revision`, whose object is retained like discussion evidence;
//! the interface supplies only the start-tag offset, a stand-in and an area's region. Sending
//! ([`Workbench::submit_design_request`]) posts one discussion through the shared submission path
//! (`agent::submission`), anchored on place 1 (or the whole design), in one writer transaction.
//!
//! Rows go with their owner explicitly: [`forget_discussion`] inside the discussion's deletion
//! transaction, and `design_pictures` with each message by trigger, as the attachment links do.
//! Depends on `storage`, `anchors`, `conversations`, `discussions` and the views' accounting;
//! `agent` calls [`request_context`](super::request_context) for the turn context.
use super::views::{BlockedReason, DesignViewAccounting};
use crate::agent::{AgentChoice, SubmitReceipt};
use crate::anchors::{
    AnchorKind, DesignPoint, ElementPlace, ElementScope, Region, SourceAnchor, StandIn,
};
use crate::conversations::{
    ComposerPreferences, ComposerRecipient, DiscussionOwner, DiscussionScope, DiscussionVisibility,
    Submission,
};
use crate::design_protocol::PlaceReason;
use crate::discussions::{
    CurrentAnchorSource, DiscussionAnchor, attach_discussion, retained_source,
};
use crate::spec_path::SpecPath;
use crate::wire::required_option;
use crate::{Cancellation, Workbench, WorkbenchError, WriterSection, files};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// Most places one request holds (REQ-179.1).
pub const MAXIMUM_PLACES: usize = 24;
/// Most bytes of a place's words.
pub const MAXIMUM_WORDS_BYTES: usize = 4 * 1024;
/// Most computed styles a place keeps.
const MAXIMUM_STYLES: usize = 32;
/// Most characters of a style name or value, a role, a name or a size name.
const MAXIMUM_DETAIL_CHARS: usize = 256;
/// The views' list limits (REQ-173.5, REQ-185.1), kept for the request as a whole.
const MAXIMUM_BLOCKED: usize = 50;
const MAXIMUM_LOADED_PATHS: usize = 256;
/// Most views one request names: one per screen with a place.
const MAXIMUM_VIEWS: usize = MAXIMUM_PLACES;
/// The message of a Polish request sent with an empty field (D32).
pub const POLISH_WORDING: &str =
    "Polish this: keep the content and behaviour, use the design's own tokens";
/// What a Variations request asks (REQ-230.1), followed by the field's words when there are any.
pub const VARIATIONS_WORDING: &str = "Show three variations of this";
/// What the strip's More actions ask (D37), each followed by the field's words when there are any.
pub const ADD_STATES_WORDING: &str = "Add the empty, loading and error states";
pub const FILL_CONTENT_WORDING: &str = "Fill this with realistic content";
pub const CHECK_SIZES_WORDING: &str = "Check this at other sizes";

/// Schema 41 → 42: the design tables and the trigger that removes a message's picture rows with
/// it. New tables and a trigger only; no existing row changes. Cut actions and place kinds (D58,
/// D61, D65) are not in the checks; bringing one back needs an upgrade that widens them. Frozen at
/// schema 42: [`upgrade_to_48`] drops the look-again columns and `design_checks` again.
const SCHEMA: &str = "
CREATE TABLE design_drafts (
    id TEXT PRIMARY KEY,
    specification_id TEXT NOT NULL,
    relative_path TEXT NOT NULL,
    revision INTEGER NOT NULL,
    body TEXT NOT NULL,
    preferences TEXT NOT NULL,
    visibility TEXT NOT NULL CHECK(visibility IN ('everyone','only_me')),
    viewport_width INTEGER NOT NULL,
    viewport_height INTEGER NOT NULL,
    size_name TEXT,
    look_again INTEGER NOT NULL CHECK(look_again IN (0,1)),
    UNIQUE(specification_id,relative_path)
);
CREATE TABLE design_requests (
    message_id TEXT PRIMARY KEY,
    relative_path TEXT NOT NULL,
    canvas_path TEXT,
    action TEXT NOT NULL CHECK(action IN ('Describe','Polish','Variations','ComponentEdit',
        'ComponentUse','AddStates','FillContent','CheckSizes','NewScreen')),
    action_detail TEXT,
    viewport_width INTEGER NOT NULL,
    viewport_height INTEGER NOT NULL,
    size_name TEXT,
    blocked TEXT NOT NULL,
    loaded_paths TEXT NOT NULL,
    look_again INTEGER NOT NULL CHECK(look_again IN (0,1))
);
-- Places of a draft (owner_kind 'Draft', owner_id design_drafts.id) or of a sent request
-- ('Message', owner_id messages.id).
CREATE TABLE design_places (
    owner_kind TEXT NOT NULL CHECK(owner_kind IN ('Draft','Message')),
    owner_id TEXT NOT NULL,
    number INTEGER NOT NULL CHECK(number BETWEEN 1 AND 24),
    kind TEXT NOT NULL CHECK(kind IN ('Element','Screen','Area')),
    specification_id TEXT NOT NULL,
    screen_path TEXT NOT NULL,
    screen_node TEXT,
    source_revision TEXT NOT NULL,
    evidence TEXT NOT NULL,
    evidence_digest TEXT NOT NULL,
    words TEXT NOT NULL,
    details TEXT NOT NULL,
    PRIMARY KEY(owner_kind,owner_id,number)
);
-- No foreign key to the attachment link, so deletion order does not matter.
CREATE TABLE design_pictures (
    message_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL CHECK(ordinal BETWEEN 1 AND 10),
    role TEXT NOT NULL CHECK(role IN ('Request','LookAgain')),
    screen_path TEXT NOT NULL,
    variant INTEGER CHECK(variant BETWEEN 1 AND 3),
    attachment_ordinal INTEGER,
    no_picture_reason TEXT,
    CHECK((attachment_ordinal IS NULL)=(no_picture_reason IS NOT NULL)),
    PRIMARY KEY(message_id,ordinal)
);
CREATE TRIGGER design_pictures_deleted BEFORE DELETE ON messages BEGIN
    DELETE FROM design_pictures WHERE message_id=OLD.id;
END;
CREATE TABLE design_checks (
    run_id TEXT PRIMARY KEY,
    message_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('Check','Turn')),
    state TEXT NOT NULL CHECK(state IN ('Pending','Posted','Skipped','Started')),
    reason TEXT,
    posted_message_id TEXT
);";

/// Schema 41 → 42 (design requests): [`SCHEMA`], inside the caller's upgrade transaction. A
/// schema 41 build refuses the upgraded store.
pub(crate) fn upgrade_to_42(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(SCHEMA)?;
    Ok(())
}

/// Schema 45 → 46 (SPEC-034 D8): a design place may be a point, and a request's picture may be a
/// close-up of one of its places. `design_places` is rebuilt so its kind check admits `Point`
/// (every row is copied unchanged); `design_pictures` gains a nullable `place` column, which no
/// existing picture has. A schema 45 build refuses the upgraded store.
pub(crate) fn upgrade_to_46(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "CREATE TABLE design_places_v46 (
            owner_kind TEXT NOT NULL CHECK(owner_kind IN ('Draft','Message')),
            owner_id TEXT NOT NULL,
            number INTEGER NOT NULL CHECK(number BETWEEN 1 AND 24),
            kind TEXT NOT NULL CHECK(kind IN ('Element','Screen','Area','Point')),
            specification_id TEXT NOT NULL,
            screen_path TEXT NOT NULL,
            screen_node TEXT,
            source_revision TEXT NOT NULL,
            evidence TEXT NOT NULL,
            evidence_digest TEXT NOT NULL,
            words TEXT NOT NULL,
            details TEXT NOT NULL,
            PRIMARY KEY(owner_kind,owner_id,number)
         );
         INSERT INTO design_places_v46 SELECT * FROM design_places;
         ALTER TABLE design_pictures ADD COLUMN place INTEGER CHECK(place BETWEEN 1 AND 24);",
    )?;
    crate::storage::rebuild_table(connection, "design_places", "design_places_v46")
}

/// Schema 47 → 48 (SPEC-035 D6, D7): the look-again pass is gone, so its state of runs
/// (`design_checks`, with its primary key index) and the look-again switch of drafts and sent
/// requests (`look_again`) are dropped; every other value of those rows is kept and no table is
/// rebuilt. PeerSpec messages it posted keep their pictures (`design_pictures` role
/// `LookAgain`). A schema 47 build refuses the upgraded store.
pub(crate) fn upgrade_to_48(connection: &Connection) -> Result<(), WorkbenchError> {
    connection.execute_batch(
        "DROP TABLE design_checks;
         ALTER TABLE design_drafts DROP COLUMN look_again;
         ALTER TABLE design_requests DROP COLUMN look_again;",
    )?;
    Ok(())
}

/// Deletes the design requests and places of a discussion's messages, inside the
/// discussion's deletion transaction and before its messages go (their picture rows go with each
/// message by trigger). Design drafts belong to a design, not a discussion, and are kept.
pub(crate) fn forget_discussion(
    connection: &Connection,
    conversation_id: &str,
) -> Result<(), WorkbenchError> {
    for sql in [
        "DELETE FROM design_requests WHERE message_id IN (SELECT id FROM messages WHERE conversation_id=?1)",
        "DELETE FROM design_places WHERE owner_kind='Message'
            AND owner_id IN (SELECT id FROM messages WHERE conversation_id=?1)",
    ] {
        connection.execute(sql, [conversation_id])?;
    }
    Ok(())
}

/// What a design request asks of the agent (REQ-181.1): exactly the actions of design §8, stored
/// by variant name in `design_requests.action` and named so in the agent context. The selection
/// dialog sends all but `NewScreen`, which only Design a screen sends (REQ-187.1); the component
/// actions name a component of the design system.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DesignAction {
    /// Do what each place's words say. A request with nothing written is sent as Polish (D32),
    /// so the interface sends Describe unless the person chose Polish.
    Describe,
    /// Polish the selection (D32); only a request with nothing written.
    Polish,
    /// Three alternatives of the selection (REQ-230).
    Variations,
    ComponentEdit,
    ComponentUse,
    /// More ▸ Add states: the empty, loading and error states (D37).
    AddStates,
    /// More ▸ Fill with realistic content (D37).
    FillContent,
    /// More ▸ Check at other sizes (D37).
    CheckSizes,
    /// Design a screen: a placeless request for a new design (REQ-187.1).
    NewScreen,
}

impl DesignAction {
    /// What a strip action asks by itself (D37), posted as the message when nothing is written
    /// and before the words otherwise; `None` for actions the words alone express.
    fn wording(self) -> Option<&'static str> {
        match self {
            Self::Variations => Some(VARIATIONS_WORDING),
            Self::AddStates => Some(ADD_STATES_WORDING),
            Self::FillContent => Some(FILL_CONTENT_WORDING),
            Self::CheckSizes => Some(CHECK_SIZES_WORDING),
            Self::Describe
            | Self::Polish
            | Self::ComponentEdit
            | Self::ComponentUse
            | Self::NewScreen => None,
        }
    }

    /// Whether a request of this action sent from a canvas may change that canvas, so its turn
    /// needs the canvas format (REQ-187.2): a new screen, alternatives and new states go on it as
    /// screens, and a person's words may add, arrange or connect screens. The other actions
    /// change screens or the design system; the canvas map they receive reads without the format.
    pub(crate) fn changes_canvas(self) -> bool {
        match self {
            Self::Describe | Self::Variations | Self::AddStates | Self::NewScreen => true,
            Self::Polish
            | Self::ComponentEdit
            | Self::ComponentUse
            | Self::FillContent
            | Self::CheckSizes => false,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Describe => "Describe",
            Self::Polish => "Polish",
            Self::Variations => "Variations",
            Self::ComponentEdit => "ComponentEdit",
            Self::ComponentUse => "ComponentUse",
            Self::AddStates => "AddStates",
            Self::FillContent => "FillContent",
            Self::CheckSizes => "CheckSizes",
            Self::NewScreen => "NewScreen",
        }
    }

    pub(crate) fn from_stored(text: &str) -> Result<Self, WorkbenchError> {
        serde_json::from_value(serde_json::Value::String(text.to_owned())).map_err(|_| {
            WorkbenchError::RecoveryRequired(format!("Unknown stored design action {text}."))
        })
    }
}

/// Where a place is on its screen. The core captures the anchor from the saved design: an
/// element's start tag, or the document's first start tag for the whole screen and an area.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DesignPlaceTarget {
    /// The element whose start tag begins at `offset` (its `data-ps-at`) in the place's revision.
    Element {
        offset: u64,
        /// The clicked element when it has no place of its own (REQ-179.4).
        #[serde(deserialize_with = "required_option")]
        #[cfg_attr(feature = "specta", specta(type = Option<StandIn>))]
        stand_in: Option<StandIn>,
    },
    /// The screen as a whole (D28).
    Screen,
    /// An area drawn on the screen.
    Area { region: Region },
    /// A point a person pointed at (SPEC-034 D8), anchored on the element under it like
    /// [`Self::Element`].
    Point {
        offset: u64,
        #[serde(deserialize_with = "required_option")]
        #[cfg_attr(feature = "specta", specta(type = Option<StandIn>))]
        stand_in: Option<StandIn>,
        point: DesignPoint,
    },
}

impl DesignPlaceTarget {
    fn kind(&self) -> &'static str {
        match self {
            Self::Element { .. } => "Element",
            Self::Screen => "Screen",
            Self::Area { .. } => "Area",
            Self::Point { .. } => "Point",
        }
    }

    fn element_place(&self) -> ElementPlace {
        match self {
            Self::Element { offset, stand_in } => ElementPlace::Element {
                offset: *offset,
                stand_in: stand_in.clone(),
                point: None,
            },
            Self::Point {
                offset,
                stand_in,
                point,
            } => ElementPlace::Element {
                offset: *offset,
                stand_in: stand_in.clone(),
                point: Some(*point),
            },
            Self::Screen => ElementPlace::WholeDesign { region: None },
            Self::Area { region } => ElementPlace::WholeDesign {
                region: Some(*region),
            },
        }
    }

    /// Whether `anchor` was captured for this target.
    pub(crate) fn selects(&self, anchor: &SourceAnchor) -> bool {
        Self::of_anchor(self.kind(), anchor).is_ok_and(|target| target == *self)
    }

    /// Captures this target's anchor from the verified `snapshot` of its design.
    pub(crate) fn capture(
        &self,
        snapshot: &crate::anchors::SourceSnapshot,
    ) -> Result<SourceAnchor, crate::anchors::AnchorError> {
        SourceAnchor::capture_element(snapshot, self.element_place())
    }

    /// The target an anchor captured for a place of `kind` stands for.
    fn of_anchor(kind: &str, anchor: &SourceAnchor) -> Result<Self, WorkbenchError> {
        let landmarks = anchor.element().ok_or_else(|| {
            WorkbenchError::RecoveryRequired("A stored design place has no element anchor.".into())
        })?;
        match (kind, landmarks.scope, landmarks.region, landmarks.point) {
            ("Element", ElementScope::Element, None, None) => Ok(Self::Element {
                offset: anchor.range().start(),
                stand_in: landmarks.stand_in.clone(),
            }),
            ("Point", ElementScope::Element, None, Some(point)) => Ok(Self::Point {
                offset: anchor.range().start(),
                stand_in: landmarks.stand_in.clone(),
                point,
            }),
            ("Screen", ElementScope::WholeDesign, None, None) => Ok(Self::Screen),
            ("Area", ElementScope::WholeDesign, Some(region), None) => Ok(Self::Area { region }),
            _ => Err(WorkbenchError::RecoveryRequired(
                "A stored design place does not match its anchor.".into(),
            )),
        }
    }
}

/// The viewport a design was shown at: its CSS size and the device size's name, if one was
/// chosen (REQ-174).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DesignViewport {
    pub width: u32,
    pub height: u32,
    #[serde(deserialize_with = "required_option")]
    #[cfg_attr(feature = "specta", specta(type = Option<String>))]
    pub name: Option<String>,
}

impl DesignViewport {
    fn validate(&self) -> Result<(), WorkbenchError> {
        if !(1..=16_384).contains(&self.width) || !(1..=16_384).contains(&self.height) {
            return Err(WorkbenchError::InvalidInput(
                "A design viewport is 1 to 16384 CSS pixels in each direction.".into(),
            ));
        }
        if let Some(name) = &self.name {
            bounded_text("A size name", name)?;
        }
        Ok(())
    }
}

/// A place's box in CSS pixels of its viewport, as the frame measured it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DesignPlaceBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// What the frame reported about a place when it was picked (REQ-179.5): shown and sent to the
/// agent as reported, never used to decide a write (D50).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DesignPlaceDetails {
    #[serde(deserialize_with = "required_option")]
    #[cfg_attr(feature = "specta", specta(type = Option<DesignPlaceBox>))]
    pub bounds: Option<DesignPlaceBox>,
    pub viewport: DesignViewport,
    /// Computed styles by CSS property name (`font-size`, `color`, …), at most 32.
    pub styles: BTreeMap<String, String>,
    /// The accessible role computed from markup; empty for none.
    pub role: String,
    /// The accessible name computed from markup.
    pub name: String,
    /// The nearest component around an element place (a point's element included); `None` for
    /// a screen or an area, and for places kept before components were reported, whose details
    /// have no such field.
    #[serde(default)]
    pub component: Option<DesignPlaceComponent>,
}

/// The nearest component around a pointed element (design §6), as the probe found it in the
/// live page: the closest ancestor-or-self that is a meaningful unit (a table, form, list,
/// landmark, widget role or repeated structure) below the size cutoff, with where the element
/// sits in it. Reported by the frame and sent to the agent as reported, never used to decide a
/// write; only `offset` is checked, as a start tag of the place's revision, and it follows the
/// place when a changed design relocates it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DesignPlaceComponent {
    /// The start tag of the component's place: its own, or its nearest ancestor's with one when
    /// `reason` says it has none (made by script or added by the browser).
    pub offset: u64,
    pub reason: PlaceReason,
    /// The component's tag name in the page (lowercase).
    pub tag: String,
    /// Its accessible role computed from markup; empty for none.
    pub role: String,
    /// Its accessible name, or the text of its first heading or caption; may be empty.
    pub name: String,
    /// How many child elements it has (a table: its rows).
    pub children: u32,
    pub bounds: DesignPlaceBox,
    /// The position, from 1, of the component's child that holds the element among its
    /// children; `None` when the element is the component itself or a table cell.
    #[serde(deserialize_with = "required_option")]
    #[cfg_attr(feature = "specta", specta(type = Option<u32>))]
    pub item: Option<u32>,
    /// The table cell the element is (or is in), when the component is its table.
    #[serde(deserialize_with = "required_option")]
    #[cfg_attr(feature = "specta", specta(type = Option<DesignPlaceCell>))]
    pub cell: Option<DesignPlaceCell>,
}

/// A table cell's row and column (from 1) and the header texts of both; empty without one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DesignPlaceCell {
    pub row: u32,
    pub column: u32,
    pub row_header: String,
    pub column_header: String,
}

impl DesignPlaceComponent {
    fn validate(&self) -> Result<(), WorkbenchError> {
        validate_box(&self.bounds)?;
        bounded_text("A component's tag", &self.tag)?;
        bounded_text("A component's role", &self.role)?;
        bounded_text("A component's name", &self.name)?;
        if let Some(cell) = &self.cell {
            bounded_text("A row header", &cell.row_header)?;
            bounded_text("A column header", &cell.column_header)?;
        }
        Ok(())
    }
}

fn validate_box(bounds: &DesignPlaceBox) -> Result<(), WorkbenchError> {
    if [bounds.x, bounds.y, bounds.width, bounds.height]
        .iter()
        .all(|value| value.is_finite())
    {
        return Ok(());
    }
    Err(WorkbenchError::InvalidInput(
        "A place's box has a coordinate that is not a number.".into(),
    ))
}

impl DesignPlaceDetails {
    fn validate(&self) -> Result<(), WorkbenchError> {
        self.viewport.validate()?;
        if let Some(bounds) = &self.bounds {
            validate_box(bounds)?;
        }
        if let Some(component) = &self.component {
            component.validate()?;
        }
        if self.styles.len() > MAXIMUM_STYLES {
            return Err(WorkbenchError::Limit(format!(
                "A place keeps at most {MAXIMUM_STYLES} styles."
            )));
        }
        for (name, value) in &self.styles {
            bounded_text("A style name", name)?;
            bounded_text("A style value", value)?;
        }
        bounded_text("An accessible role", &self.role)?;
        bounded_text("An accessible name", &self.name)
    }
}

/// `design_places.details`: the reported details and whether relocation lost the place.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredDetails {
    bounds: Option<DesignPlaceBox>,
    viewport: DesignViewport,
    styles: BTreeMap<String, String>,
    role: String,
    name: String,
    /// Absent in places stored before components were reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    component: Option<DesignPlaceComponent>,
    not_found: bool,
}

impl StoredDetails {
    fn of(details: &DesignPlaceDetails, not_found: bool) -> Self {
        Self {
            bounds: details.bounds,
            viewport: details.viewport.clone(),
            styles: details.styles.clone(),
            role: details.role.clone(),
            name: details.name.clone(),
            component: details.component.clone(),
            not_found,
        }
    }

    fn split(self) -> (DesignPlaceDetails, bool) {
        (
            DesignPlaceDetails {
                bounds: self.bounds,
                viewport: self.viewport,
                styles: self.styles,
                role: self.role,
                name: self.name,
                component: self.component,
            },
            self.not_found,
        )
    }
}

/// A place the interface sends: in a draft (with its words) or the selection open in the dialog.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DesignPlaceInput {
    pub target: DesignPlaceTarget,
    /// The screen's specification; all places of a request share one (D52).
    pub specification_id: String,
    /// The design, relative to its specification's folder.
    pub screen_path: String,
    /// The canvas node, when picked on a canvas.
    #[serde(deserialize_with = "required_option")]
    #[cfg_attr(feature = "specta", specta(type = Option<String>))]
    pub screen_node: Option<String>,
    /// The revision on screen when the place was picked; the target is checked against it.
    pub source_revision: String,
    /// At most 4 KiB. The dialog's open selection carries none: its words are the field's text.
    pub words: String,
    pub details: DesignPlaceDetails,
}

impl DesignPlaceInput {
    fn validate(&self) -> Result<(), WorkbenchError> {
        if !matches!(files::kind(&self.screen_path), crate::DocumentKind::Design) {
            return Err(WorkbenchError::InvalidInput(
                "A place is on an HTML design.".into(),
            ));
        }
        if let Some(node) = &self.screen_node {
            bounded_text("A canvas node", node)?;
        }
        if self.words.len() > MAXIMUM_WORDS_BYTES {
            return Err(WorkbenchError::Limit("A place's words allow 4 KiB.".into()));
        }
        self.details.validate()
    }
}

/// One numbered place of a design draft or request.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DesignPlace {
    /// 1 to 24, in the order the places were kept.
    pub number: u8,
    /// The target in `source_revision`.
    pub target: DesignPlaceTarget,
    pub specification_id: String,
    pub screen_path: String,
    pub screen_node: Option<String>,
    /// The revision the place's anchor holds.
    pub source_revision: String,
    pub words: String,
    pub details: DesignPlaceDetails,
    /// The design changed and the place could not be found in it (REQ-178.4): shown as "Not
    /// found"; the draft cannot be sent until it is removed or picked again.
    pub not_found: bool,
}

/// The whole value of a design draft that [`Workbench::save_design_draft`] stores.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DesignDraftInput {
    /// The tray's note for the whole request; may be empty.
    pub body: String,
    /// The recipient, model and approval the request goes with.
    pub preferences: ComposerPreferences,
    /// Who reads the discussion the request starts.
    pub visibility: DiscussionVisibility,
    pub viewport: DesignViewport,
    /// The kept places in order, at most 24; numbered from 1.
    pub places: Vec<DesignPlaceInput>,
}

/// The unsent request on one design or canvas (REQ-178.3).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DesignDraft {
    pub id: String,
    pub specification_id: String,
    /// The design or canvas, relative to the specification's folder.
    pub relative_path: String,
    /// Bumped by every change; the compare-and-set token of the next change.
    pub revision: i64,
    pub body: String,
    pub preferences: ComposerPreferences,
    pub visibility: DiscussionVisibility,
    pub viewport: DesignViewport,
    pub places: Vec<DesignPlace>,
}

/// A saved draft revision the interface names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DraftRevision {
    pub draft_id: String,
    pub revision: i64,
}

/// One send of a design request (design §8): the design draft at `draft_revision` with the
/// selection open in the dialog, as one discussion. Identity, recipient, choice and refinement
/// follow [`crate::agent::SubmitRequest`]: the same `submission_id` and `content_digest` (the
/// interface computes it over the design draft revision, the dialog's draft revision and the
/// action) return the stored receipt.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DesignSubmitRequest {
    pub draft_id: String,
    pub draft_revision: i64,
    /// The selection dialog's inline draft and the revision its field's text was saved as;
    /// `None` when the dialog has none (an empty field): the core then makes one.
    #[serde(deserialize_with = "required_option")]
    #[cfg_attr(feature = "specta", specta(type = Option<DraftRevision>))]
    pub discussion_draft: Option<DraftRevision>,
    /// The selection open in the dialog, sent as the last place with the field's text as its
    /// words (its own `words` must be empty); `None` for the tray's Send.
    #[serde(deserialize_with = "required_option")]
    #[cfg_attr(feature = "specta", specta(type = Option<DesignPlaceInput>))]
    pub current_place: Option<DesignPlaceInput>,
    pub action: DesignAction,
    /// The component name of a component action; `None` otherwise.
    #[serde(deserialize_with = "required_option")]
    #[cfg_attr(feature = "specta", specta(type = Option<String>))]
    pub action_detail: Option<String>,
    /// The calling window's registered views of the request's screens, whose blocked requests
    /// and loaded files go with the request.
    pub view_ids: Vec<String>,
    pub submission_id: String,
    pub content_digest: String,
    pub to: ComposerRecipient,
    pub answer_only: bool,
    #[serde(deserialize_with = "required_option")]
    #[cfg_attr(feature = "specta", specta(type = Option<AgentChoice>))]
    pub choice: Option<AgentChoice>,
    #[serde(deserialize_with = "required_option")]
    #[cfg_attr(feature = "specta", specta(type = Option<String>))]
    pub refinement_id: Option<String>,
}

/// Most screens one request has pictures of (REQ-183.1).
pub const MAXIMUM_PICTURES: usize = 8;
/// The longest edge of a design picture, in pixels (REQ-183.1); the byte limit is the attachment
/// image limit, [`crate::attachments::MAX_IMAGE_BYTES`].
pub const MAXIMUM_PICTURE_EDGE: u32 = 2576;
/// Most characters of the reason a capture failed.
const MAXIMUM_NO_PICTURE_REASON_CHARS: usize = 256;

/// A picture the host took of one screen of a design request (REQ-183, D53). The host hands it to
/// [`Workbench::submit_design_request`] in process, so the bytes never cross the interface's JSON
/// channel; the core checks them as it checks any attachment and decides their media type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapturedPicture {
    /// The screen, as the request's places name it (relative to their specification's folder).
    pub screen_path: String,
    /// The variant shown (1–3) for a Variations request; `None` for every other action.
    pub variant: Option<u8>,
    /// The number of the element, point or area this picture is a close-up of (SPEC-034 D8);
    /// `None` for
    /// the picture of the whole screen.
    pub place: Option<u8>,
    pub result: CaptureResult,
}

/// What capturing one screen gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureResult {
    /// A PNG or JPEG image of the screen with its numbered places.
    Captured(Vec<u8>),
    /// No picture; the reason is recorded and shown with the message (REQ-183.4).
    Failed(String),
}

/// A captured picture checked for attaching to a design request, before the transaction that
/// attaches it.
pub(super) struct PreparedPicture {
    /// The screen as its place names it.
    screen_path: String,
    variant: Option<u8>,
    /// The point or area a close-up shows; `None` for a whole screen.
    place: Option<u8>,
    content: PreparedContent,
}

impl PreparedPicture {
    /// Checks the capture `result` of `screen_path` (and `variant`), the `number`th picture of
    /// its message: an image through [`inspect_picture`], a failure with a reason of at most
    /// [`MAXIMUM_NO_PICTURE_REASON_CHARS`] characters. Errors: `Limit` for an oversized image or
    /// reason; `InvalidInput` for a picture that is not a PNG or JPEG or a blank reason.
    pub(super) fn check(
        number: usize,
        screen_path: String,
        variant: Option<u8>,
        result: CaptureResult,
    ) -> Result<Self, WorkbenchError> {
        let content = match result {
            CaptureResult::Captured(bytes) => PreparedContent::Captured {
                candidate: inspect_picture(number, &screen_path, &bytes)?,
                bytes,
            },
            CaptureResult::Failed(reason) => {
                let reason = reason.trim();
                if reason.is_empty() {
                    return Err(WorkbenchError::InvalidInput(
                        "A failed picture says why.".into(),
                    ));
                }
                if reason.chars().count() > MAXIMUM_NO_PICTURE_REASON_CHARS {
                    return Err(WorkbenchError::Limit(format!(
                        "Why a picture failed is at most {MAXIMUM_NO_PICTURE_REASON_CHARS} characters."
                    )));
                }
                PreparedContent::Failed(reason.to_owned())
            }
        };
        Ok(Self {
            screen_path,
            variant,
            place: None,
            content,
        })
    }

    /// Installs the image's bytes in the content-addressed object store, before the transaction
    /// that records it; a failed capture has none.
    pub(super) fn install(
        &self,
        objects: &crate::storage::ObjectStore,
    ) -> Result<(), WorkbenchError> {
        if let PreparedContent::Captured { candidate, bytes } = &self.content {
            objects.install(&candidate.digest, bytes)?;
        }
        Ok(())
    }
}

enum PreparedContent {
    /// A checked image and its bytes, which are installed before the transaction.
    Captured {
        candidate: crate::attachments::Candidate,
        bytes: Vec<u8>,
    },
    Failed(String),
}

/// Checks the pictures of a request whose places are `places` (REQ-183): at most
/// [`MAXIMUM_PICTURES`], each of a screen a place is on, once per screen, variant and close-up, a
/// variant only for Variations, a close-up only of an element, point or area on that screen
/// (SPEC-034 D8; an element's close-up shows its component),
/// a failure with a reason, and each image through
/// [`crate::attachments::inspect`] as a PNG or JPEG of at most [`MAXIMUM_PICTURE_EDGE`] pixels a
/// side, named `screen-‹n›.png` (or `.jpg`) by its order. Errors: `Limit` for too many pictures,
/// an oversized image or reason; `InvalidInput` for anything else.
fn prepare_pictures(
    pictures: Vec<CapturedPicture>,
    places: &[StoredPlace],
    action: DesignAction,
) -> Result<Vec<PreparedPicture>, WorkbenchError> {
    if pictures.len() > MAXIMUM_PICTURES {
        return Err(WorkbenchError::Limit(format!(
            "A request has pictures of at most {MAXIMUM_PICTURES} screens."
        )));
    }
    let mut prepared: Vec<PreparedPicture> = Vec::with_capacity(pictures.len());
    for (index, picture) in pictures.into_iter().enumerate() {
        let requested = SpecPath::parse(&picture.screen_path).map_err(|_| {
            WorkbenchError::InvalidInput("A picture names a screen of the request.".into())
        })?;
        let screen_path = places
            .iter()
            .find(|place| SpecPath::parse(&place.screen_path).is_ok_and(|path| path == requested))
            .map(|place| place.screen_path.clone())
            .ok_or_else(|| {
                WorkbenchError::InvalidInput(
                    "A picture is of a screen none of the request's places is on.".into(),
                )
            })?;
        match picture.variant {
            None => {}
            Some(_) if action != DesignAction::Variations => {
                return Err(WorkbenchError::InvalidInput(
                    "Only a Variations request has pictures of variants.".into(),
                ));
            }
            Some(1..=3) => {}
            Some(_) => {
                return Err(WorkbenchError::InvalidInput(
                    "A picture shows variant 1, 2 or 3.".into(),
                ));
            }
        }
        if let Some(number) = picture.place {
            let shown = places.iter().any(|place| {
                place.number == number
                    && place.screen_path == screen_path
                    && !matches!(place.target, DesignPlaceTarget::Screen)
            });
            if !shown || picture.variant.is_some() {
                return Err(WorkbenchError::InvalidInput(
                    "A close-up is of an element, point or area of the request on its screen."
                        .into(),
                ));
            }
        }
        if prepared.iter().any(|earlier| {
            earlier.screen_path == screen_path
                && earlier.variant == picture.variant
                && earlier.place == picture.place
        }) {
            return Err(WorkbenchError::InvalidInput(format!(
                "{screen_path} has more than one picture."
            )));
        }
        prepared.push(PreparedPicture {
            place: picture.place,
            ..PreparedPicture::check(index + 1, screen_path, picture.variant, picture.result)?
        });
    }
    Ok(prepared)
}

/// Checks picture `number` of `screen_path` as an attachment that must be a PNG or JPEG image
/// within [`MAXIMUM_PICTURE_EDGE`]. The host checks a guest's uploaded picture with it too
/// (`collaboration::hosting`).
pub(crate) fn inspect_picture(
    number: usize,
    screen_path: &str,
    bytes: &[u8],
) -> Result<crate::attachments::Candidate, WorkbenchError> {
    let mut candidate = crate::attachments::inspect(&format!("screen-{number}.png"), bytes)?;
    match candidate.media_type {
        "image/png" => {}
        "image/jpeg" => candidate.name = format!("screen-{number}.jpg"),
        _ => {
            return Err(WorkbenchError::InvalidInput(format!(
                "The picture of {screen_path} is not a PNG or JPEG image."
            )));
        }
    }
    if let Some((width, height)) = candidate.size
        && width.max(height) > MAXIMUM_PICTURE_EDGE
    {
        return Err(WorkbenchError::Limit(format!(
            "The picture of {screen_path} is {width} × {height} pixels; a picture's longest side is at most {MAXIMUM_PICTURE_EDGE} pixels."
        )));
    }
    Ok(candidate)
}

/// Attaches the `pictures` of the posted message `message_id` after its own attachments and
/// records each picture's screen, `role` and order in `design_pictures`, failed captures with
/// their reason (D53), inside the transaction that posted it. Pictures are taken in a shared
/// discussion a guest joined too: the replica's outbox uploads a request's pictures to the host
/// with the message (`collaboration::design_notes`), while the dialog's own files stay refused
/// there ([`crate::attachments::unavailable`]). Errors: `Limit` when the message's attachments
/// would exceed [`crate::attachments::MAX_ATTACHMENTS`] or
/// [`crate::attachments::MAX_TOTAL_BYTES`]. The objects are installed.
pub(super) fn attach_pictures(
    transaction: &Connection,
    message_id: &str,
    role: super::request_context::PictureRole,
    pictures: &[PreparedPicture],
) -> Result<(), WorkbenchError> {
    if pictures.is_empty() {
        return Ok(());
    }
    let role = match role {
        super::request_context::PictureRole::Request => "Request",
        super::request_context::PictureRole::LookAgain => "LookAgain",
    };
    let holder = crate::attachments::Holder::Message(message_id);
    let mut next_ordinal = crate::attachments::list(transaction, holder)?.len() as i64;
    let mut attachments = Vec::new();
    for (ordinal, picture) in (1_i64..).zip(pictures) {
        let (attachment_ordinal, reason) = match &picture.content {
            PreparedContent::Captured { candidate, .. } => {
                attachments.push(crate::attachments::record(transaction, candidate)?);
                next_ordinal += 1;
                (Some(next_ordinal - 1), None)
            }
            PreparedContent::Failed(reason) => (None, Some(reason.as_str())),
        };
        transaction.execute(
            "INSERT INTO design_pictures(message_id,ordinal,role,screen_path,variant,
                 attachment_ordinal,no_picture_reason,place)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                message_id,
                ordinal,
                role,
                picture.screen_path,
                picture.variant,
                attachment_ordinal,
                reason,
                picture.place
            ],
        )?;
    }
    crate::attachments::append(transaction, holder, &attachments)
}

/// One picture of a design message as its transcript shows it (design §8 "Reading", REQ-183.3,
/// REQ-183.4): the screen it is of and either the message attachment that holds it or why it is
/// missing. Read from `design_pictures` with the message, in picture order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct MessageDesignPicture {
    /// The screen, relative to its specification's folder, as the request's places name it.
    pub screen_path: String,
    /// The variant shown (1–3) for a Variations request; `None` otherwise.
    pub variant: Option<u8>,
    /// The point or area of the request a close-up shows (SPEC-034 D8); `None` for a screen.
    pub place: Option<u8>,
    pub role: super::request_context::PictureRole,
    pub content: DesignPictureContent,
}

/// Whether a design picture was taken.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DesignPictureContent {
    /// The message attachment (its `id`) that holds the picture.
    Attached { attachment_id: String },
    /// The capture failed; `reason` says why (REQ-183.4).
    Missing { reason: String },
}

/// One `design_pictures` row as the message read builds it in SQL (`conversations::MESSAGE_COLUMNS`).
#[derive(Deserialize)]
struct PictureColumns {
    screen_path: String,
    variant: Option<u8>,
    place: Option<u8>,
    role: super::request_context::PictureRole,
    attachment_id: Option<String>,
    no_picture_reason: Option<String>,
}

/// Decodes the JSON array of a message's design pictures that message reads build in SQL. A row
/// with neither an attachment nor a reason cannot be stored (`design_pictures`' check), so it is a
/// damaged store and refused as invalid data.
pub(crate) fn message_pictures_from_json(
    listed: &str,
) -> Result<Vec<MessageDesignPicture>, serde_json::Error> {
    serde_json::from_str::<Vec<PictureColumns>>(listed)?
        .into_iter()
        .map(|row| {
            let content = match (row.attachment_id, row.no_picture_reason) {
                (Some(attachment_id), None) => DesignPictureContent::Attached { attachment_id },
                (None, Some(reason)) => DesignPictureContent::Missing { reason },
                _ => {
                    return Err(serde::de::Error::custom(
                        "a design picture has both or neither an attachment and a reason",
                    ));
                }
            };
            Ok(MessageDesignPicture {
                screen_path: row.screen_path,
                variant: row.variant,
                place: row.place,
                role: row.role,
                content,
            })
        })
        .collect()
}

/// What a discussion list row says of a design request's discussion (REQ-181.6): it is listed at
/// place 1's element with "‹n› places", or as "Whole design" when place 1 has no element.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DesignRequestListing {
    pub places: u32,
    pub whole_design: bool,
    /// Cooking, ready on the design, kept or discarded (REQ-229.4); `None` before the agent
    /// took it up or when it answered without a change.
    pub state: Option<super::results::DesignRequestState>,
}

/// The places of a posted design request, each located in its design's current saved revision
/// (REQ-181.6: the open discussion's numbers).
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ShownDesignRequest {
    pub message_id: String,
    pub action: DesignAction,
    pub viewport: DesignViewport,
    pub places: Vec<ShownDesignPlace>,
}

/// One place of a posted request with its current attachment.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ShownDesignPlace {
    pub number: u8,
    pub target: DesignPlaceTarget,
    pub specification_id: String,
    pub screen_path: String,
    pub screen_node: Option<String>,
    pub words: String,
    pub details: DesignPlaceDetails,
    /// The original evidence and where it is in the current saved design.
    pub anchor: DiscussionAnchor,
}

/// A place as stored, with its verified-digest anchor.
#[derive(Clone)]
struct StoredPlace {
    number: u8,
    specification_id: String,
    screen_path: String,
    screen_node: Option<String>,
    target: DesignPlaceTarget,
    anchor: SourceAnchor,
    words: String,
    details: DesignPlaceDetails,
    not_found: bool,
}

impl StoredPlace {
    fn public(&self) -> DesignPlace {
        DesignPlace {
            number: self.number,
            target: self.target.clone(),
            specification_id: self.specification_id.clone(),
            screen_path: self.screen_path.clone(),
            screen_node: self.screen_node.clone(),
            source_revision: self.anchor.original_revision().to_owned(),
            words: self.words.clone(),
            details: self.details.clone(),
            not_found: self.not_found,
        }
    }

    /// Whether `input` names this place: the same screen, revision and target.
    fn is(&self, input: &DesignPlaceInput) -> bool {
        self.specification_id == input.specification_id
            && self.screen_path == input.screen_path
            && self.anchor.original_revision() == input.source_revision
            && self.target == input.target
    }

    fn insert(&self, connection: &Connection, owner: Owner<'_>) -> Result<(), WorkbenchError> {
        let (owner_kind, owner_id) = owner.columns();
        connection.execute(
            "INSERT INTO design_places(owner_kind,owner_id,number,kind,specification_id,screen_path,
                 screen_node,source_revision,evidence,evidence_digest,words,details)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
            params![
                owner_kind,
                owner_id,
                self.number,
                self.target.kind(),
                self.specification_id,
                self.screen_path,
                self.screen_node,
                self.anchor.original_revision(),
                self.anchor.encode()?,
                self.anchor.evidence_digest(),
                self.words,
                serde_json::to_string(&StoredDetails::of(&self.details, self.not_found))?,
            ],
        )?;
        Ok(())
    }

    /// The text a place stands for in a numbered list when it has no words.
    fn label(&self) -> String {
        match &self.target {
            DesignPlaceTarget::Screen => "the whole screen".into(),
            DesignPlaceTarget::Area { .. } => "the area".into(),
            DesignPlaceTarget::Point { .. } | DesignPlaceTarget::Element { .. } => {
                match self.anchor.element() {
                    Some(landmarks) if !landmarks.text_excerpt.is_empty() => {
                        let excerpt: String = landmarks.text_excerpt.chars().take(60).collect();
                        format!("{} “{excerpt}”", landmarks.tag)
                    }
                    Some(landmarks) => landmarks.tag.clone(),
                    None => "the element".into(),
                }
            }
        }
    }
}

/// Who holds a set of places.
#[derive(Clone, Copy)]
enum Owner<'a> {
    Draft(&'a str),
    Message(&'a str),
}

impl<'a> Owner<'a> {
    fn columns(self) -> (&'static str, &'a str) {
        match self {
            Self::Draft(id) => ("Draft", id),
            Self::Message(id) => ("Message", id),
        }
    }
}

/// The places of `owner` in number order, each anchor checked against its stored digest.
fn load_places(
    connection: &Connection,
    owner: Owner<'_>,
) -> Result<Vec<StoredPlace>, WorkbenchError> {
    let (owner_kind, owner_id) = owner.columns();
    let mut query = connection.prepare(
        "SELECT number,kind,specification_id,screen_path,screen_node,source_revision,evidence,
                evidence_digest,words,details
         FROM design_places WHERE owner_kind=?1 AND owner_id=?2 ORDER BY number",
    )?;
    let rows = query
        .query_map(params![owner_kind, owner_id], |row| {
            Ok((
                row.get::<_, u8>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, String>(9)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(
            |(
                number,
                kind,
                specification_id,
                screen_path,
                screen_node,
                revision,
                evidence,
                digest,
                words,
                details,
            )| {
                let anchor: SourceAnchor = serde_json::from_str(&evidence)?;
                if anchor.evidence_digest() != digest || anchor.original_revision() != revision {
                    return Err(WorkbenchError::RecoveryRequired(
                        "A stored design place failed its digest check.".into(),
                    ));
                }
                let (details, not_found) = serde_json::from_str::<StoredDetails>(&details)?.split();
                Ok(StoredPlace {
                    number,
                    target: DesignPlaceTarget::of_anchor(&kind, &anchor)?,
                    specification_id,
                    screen_path,
                    screen_node,
                    anchor,
                    words,
                    details,
                    not_found,
                })
            },
        )
        .collect()
}

/// A design draft row without its places.
struct DraftRow {
    id: String,
    specification_id: String,
    relative_path: String,
    revision: i64,
    body: String,
    preferences: ComposerPreferences,
    visibility: DiscussionVisibility,
    viewport: DesignViewport,
}

const DRAFT_COLUMNS: &str =
    "id,specification_id,relative_path,revision,body,preferences,visibility,
    viewport_width,viewport_height,size_name";

fn draft_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<DraftRow> {
    Ok(DraftRow {
        id: row.get(0)?,
        specification_id: row.get(1)?,
        relative_path: row.get(2)?,
        revision: row.get(3)?,
        body: row.get(4)?,
        preferences: row.get(5)?,
        visibility: row.get(6)?,
        viewport: DesignViewport {
            width: row.get(7)?,
            height: row.get(8)?,
            name: row.get(9)?,
        },
    })
}

fn draft_by_path(
    connection: &Connection,
    specification_id: &str,
    relative_path: &str,
) -> Result<Option<DraftRow>, WorkbenchError> {
    Ok(connection
        .query_row(
            &format!(
                "SELECT {DRAFT_COLUMNS} FROM design_drafts WHERE specification_id=?1 AND relative_path=?2"
            ),
            params![specification_id, relative_path],
            draft_row,
        )
        .optional()?)
}

fn draft_by_id(connection: &Connection, draft_id: &str) -> Result<DraftRow, WorkbenchError> {
    connection
        .query_row(
            &format!("SELECT {DRAFT_COLUMNS} FROM design_drafts WHERE id=?1"),
            [draft_id],
            draft_row,
        )
        .optional()?
        .ok_or_else(|| WorkbenchError::NotFound("The design draft no longer exists.".into()))
}

/// The draft `row` with its places.
fn full_draft(connection: &Connection, row: DraftRow) -> Result<DesignDraft, WorkbenchError> {
    let places = load_places(connection, Owner::Draft(&row.id))?
        .iter()
        .map(StoredPlace::public)
        .collect();
    Ok(DesignDraft {
        id: row.id,
        specification_id: row.specification_id,
        relative_path: row.relative_path,
        revision: row.revision,
        body: row.body,
        preferences: row.preferences,
        visibility: row.visibility,
        viewport: row.viewport,
        places,
    })
}

/// The source map of the design `bytes`; a design that is not UTF-8 or cannot be mapped is
/// refused with `refusal` (the person's input, or a retained revision that needs recovery).
pub(super) fn parse_map(
    bytes: &[u8],
    refusal: fn(String) -> WorkbenchError,
) -> Result<super::source_map::SourceMap<'_>, WorkbenchError> {
    let text = std::str::from_utf8(bytes).map_err(|_| refusal("A design is not UTF-8.".into()))?;
    super::source_map::SourceMap::parse(text).map_err(|error| refusal(error.to_string()))
}

/// Checks that a component's offset is a start tag of its place's design `source`, as the view
/// checked it when the frame reported it.
fn check_component_offset(source: &[u8], offset: u64) -> Result<(), WorkbenchError> {
    let map = parse_map(source, WorkbenchError::InvalidInput)?;
    usize::try_from(offset)
        .ok()
        .and_then(|offset| map.element_at(offset))
        .map(|_| ())
        .ok_or_else(|| {
            WorkbenchError::InvalidInput(
                "A place's component is not a start tag of its design.".into(),
            )
        })
}

/// Where the component at `component` in `before` is in `after`, for a place whose element moved
/// from `before_element` to `after_element`: as many source parents above the element as before.
/// `None` when the component did not hold the element in `before` or the element has fewer
/// ancestors in `after`. Errors: a design that is not UTF-8 or cannot be mapped.
fn relocated_component(
    before: &[u8],
    after: &[u8],
    before_element: u64,
    after_element: u64,
    component: u64,
) -> Result<Option<u64>, WorkbenchError> {
    use super::source_map::SourceMap;
    let (before, after) = (
        parse_map(before, WorkbenchError::RecoveryRequired)?,
        parse_map(after, WorkbenchError::RecoveryRequired)?,
    );
    let element_at = |map: &SourceMap<'_>, offset: u64| {
        usize::try_from(offset)
            .ok()
            .and_then(|offset| map.element_at(offset))
            .map(super::source_map::SourceElement::id)
    };
    let (Some(mut from), Some(mut to)) = (
        element_at(&before, before_element),
        element_at(&after, after_element),
    ) else {
        return Ok(None);
    };
    let mut levels = 0_usize;
    loop {
        let Some(element) = before.element(from) else {
            return Ok(None);
        };
        if element.offset() as u64 == component {
            break;
        }
        let Some(parent) = element.parent() else {
            return Ok(None);
        };
        from = parent;
        levels += 1;
    }
    for _ in 0..levels {
        let Some(parent) = after
            .element(to)
            .and_then(super::source_map::SourceElement::parent)
        else {
            return Ok(None);
        };
        to = parent;
    }
    Ok(after.element(to).map(|element| element.offset() as u64))
}

fn stale_design_draft() -> WorkbenchError {
    WorkbenchError::Conflict("The design draft changed. Reload it and try again.".into())
}

fn bounded_text(what: &str, text: &str) -> Result<(), WorkbenchError> {
    if text.chars().count() > MAXIMUM_DETAIL_CHARS {
        return Err(WorkbenchError::Limit(format!(
            "{what} allows {MAXIMUM_DETAIL_CHARS} characters."
        )));
    }
    Ok(())
}

/// What the composer of a selection dialog reads of a design's draft
/// ([`Workbench::design_composer_state`]).
pub(crate) struct DraftComposerFacts {
    pub preferences: ComposerPreferences,
    pub visibility: DiscussionVisibility,
    pub has_places: bool,
}

/// The composer facts of the design draft of `relative_path`, if it has one.
pub(crate) fn draft_composer_facts(
    connection: &Connection,
    specification_id: &str,
    relative_path: &str,
) -> Result<Option<DraftComposerFacts>, WorkbenchError> {
    let Some(row) = draft_by_path(connection, specification_id, relative_path)? else {
        return Ok(None);
    };
    let has_places = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM design_places WHERE owner_kind='Draft' AND owner_id=?1)",
        [&row.id],
        |r| r.get(0),
    )?;
    Ok(Some(DraftComposerFacts {
        preferences: row.preferences,
        visibility: row.visibility,
        has_places,
    }))
}

/// The SQL of a discussion list row's [`DesignRequestListing`] columns over discussion `c` and its
/// first message `fm`: `design_places` (NULL without a request), `design_whole` (place 1 has no
/// element) and `design_state` ([`super::results::LISTING_STATE`]).
pub(crate) static LISTING_COLUMNS: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    format!(
        "
    (SELECT COUNT(*) FROM design_places dp WHERE dp.owner_kind='Message' AND dp.owner_id=fm.id
        AND EXISTS(SELECT 1 FROM design_requests dr WHERE dr.message_id=fm.id)) AS design_places,
    (SELECT dp.kind!='Element' FROM design_places dp
        WHERE dp.owner_kind='Message' AND dp.owner_id=fm.id AND dp.number=1) AS design_whole,
    {}",
        *super::results::LISTING_STATE
    )
});

/// The listing of a row read with [`LISTING_COLUMNS`].
pub(crate) fn listing(row: &rusqlite::Row<'_>) -> rusqlite::Result<Option<DesignRequestListing>> {
    let places: Option<u32> = row.get("design_places")?;
    let whole: Option<bool> = row.get("design_whole")?;
    let state: Option<String> = row.get("design_state")?;
    Ok(match (places, whole) {
        (Some(places), Some(whole_design)) if places > 0 => Some(DesignRequestListing {
            places,
            whole_design,
            state: state
                .as_deref()
                .and_then(super::results::DesignRequestState::from_stored),
        }),
        _ => None,
    })
}

/// Place 1 of a sent design request, as [`first_place`] reads it.
pub(crate) struct FirstPlace {
    pub screen_path: String,
    pub target: DesignPlaceTarget,
    /// Verified against its stored digest.
    pub anchor: SourceAnchor,
}

/// Place 1 of the sent design request `message_id`; `None` for a request without places (Design
/// a screen…). Errors: `RecoveryRequired` for a stored place that fails its digest check.
pub(crate) fn first_place(
    connection: &Connection,
    message_id: &str,
) -> Result<Option<FirstPlace>, WorkbenchError> {
    Ok(load_places(connection, Owner::Message(message_id))?
        .into_iter()
        .next()
        .map(|place| FirstPlace {
            screen_path: place.screen_path,
            target: place.target,
            anchor: place.anchor,
        }))
}

/// A place captured from the saved design before the writer is taken; its source object is
/// installed.
struct CapturedPlace {
    input: DesignPlaceInput,
    anchor: SourceAnchor,
}

impl Workbench {
    /// The design draft of `relative_path`, or `None` when it has none. Opening a design calls
    /// this and writes nothing (REQ-178.3).
    ///
    /// Errors: those of [`Self::design_draft_path`].
    pub fn open_design_draft(
        &self,
        specification_id: &str,
        relative_path: &str,
    ) -> Result<Option<DesignDraft>, WorkbenchError> {
        let path = self.design_draft_path(specification_id, relative_path)?;
        let reads = self.core.reads()?;
        crate::storage::spec_identity(&reads, specification_id)?;
        draft_by_path(&reads, specification_id, path.as_str())?
            .map(|row| full_draft(&reads, row))
            .transpose()
    }

    /// The canonical path design drafts of `relative_path` are keyed on: a design or a canvas of
    /// the specification's inventory, as a view of it is registered (`register_design_view`), so
    /// one design or canvas has one draft however its path is spelled. A canvas's draft holds
    /// places on its screens (REQ-232.5).
    ///
    /// Errors: `InvalidInput` for a path that is not a plain specification-relative path of an
    /// HTML design or a canvas, `Unavailable` for a file outside the inventory, and the
    /// specification's errors.
    fn design_draft_path(
        &self,
        specification_id: &str,
        relative_path: &str,
    ) -> Result<SpecPath, WorkbenchError> {
        let path = SpecPath::parse(relative_path)?;
        if !matches!(
            files::kind(path.as_str()),
            crate::DocumentKind::Design | crate::DocumentKind::Canvas
        ) {
            return Err(WorkbenchError::InvalidInput(
                "A design draft belongs to an HTML design or a canvas.".into(),
            ));
        }
        let root = self.core.specification_root(specification_id)?;
        if files::inventory_entry(&root, &path, &Cancellation::new())?.is_none() {
            return Err(WorkbenchError::Unavailable(
                "The design is outside this specification inventory.".into(),
            ));
        }
        Ok(path)
    }

    /// Saves the whole design draft of `relative_path`: the first save (`expected_revision`
    /// `None`) creates it, later saves replace it at `expected_revision` and bump the revision.
    /// A place kept from the stored draft (same screen, revision and target) keeps its evidence
    /// and its "Not found" state; a new place is captured from the saved design, which must
    /// still be at the place's `source_revision`, and its target must be a start tag of it
    /// (REQ-189.2).
    ///
    /// Errors: `Conflict` for a stale revision, an existing draft on a first save, or a design
    /// that changed since the place was picked; `InvalidInput` for a target that is not a start
    /// tag or an invalid value; `Limit` for more than 24 places or oversized text; those of
    /// [`Self::design_draft_path`].
    pub fn save_design_draft(
        &self,
        specification_id: &str,
        relative_path: &str,
        expected_revision: Option<i64>,
        input: DesignDraftInput,
    ) -> Result<DesignDraft, WorkbenchError> {
        let path = self.design_draft_path(specification_id, relative_path)?;
        let relative_path = path.as_str();
        if input.places.len() > MAXIMUM_PLACES {
            return Err(WorkbenchError::Limit(format!(
                "A request holds at most {MAXIMUM_PLACES} places."
            )));
        }
        input.preferences.validate()?;
        input.viewport.validate()?;
        if input.body.len() > 64 * 1024 {
            return Err(WorkbenchError::Limit(
                "A request's note allows 64 KiB.".into(),
            ));
        }
        for place in &input.places {
            place.validate()?;
        }
        let stored = {
            let reads = self.core.reads()?;
            crate::storage::spec_identity(&reads, specification_id)?;
            match draft_by_path(&reads, specification_id, relative_path)? {
                Some(row) => load_places(&reads, Owner::Draft(&row.id))?,
                None => Vec::new(),
            }
        };
        let mut snapshots = Snapshots::default();
        let mut places = Vec::with_capacity(input.places.len());
        for (index, place) in input.places.iter().enumerate() {
            let kept = stored.iter().find(|stored| stored.is(place));
            let (anchor, not_found) = match kept {
                Some(kept) => (kept.anchor.clone(), kept.not_found),
                None => (self.capture_place(&mut snapshots, place)?.anchor, false),
            };
            places.push(StoredPlace {
                number: index as u8 + 1,
                specification_id: place.specification_id.clone(),
                screen_path: place.screen_path.clone(),
                screen_node: place.screen_node.clone(),
                target: place.target.clone(),
                anchor,
                words: place.words.clone(),
                details: place.details.clone(),
                not_found,
            });
        }
        let state = self.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let current = draft_by_path(&transaction, specification_id, relative_path)?;
        let (draft_id, revision) = match (current, expected_revision) {
            (None, None) => (uuid::Uuid::new_v4().to_string(), 1),
            (Some(current), Some(expected)) if current.revision == expected => (
                current.id,
                expected.checked_add(1).ok_or_else(|| {
                    WorkbenchError::Limit("The local version counter is exhausted.".into())
                })?,
            ),
            _ => return Err(stale_design_draft()),
        };
        transaction.execute(
            "INSERT INTO design_drafts(id,specification_id,relative_path,revision,body,preferences,
                 visibility,viewport_width,viewport_height,size_name)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
             ON CONFLICT(id) DO UPDATE SET revision=excluded.revision,body=excluded.body,
                 preferences=excluded.preferences,visibility=excluded.visibility,
                 viewport_width=excluded.viewport_width,viewport_height=excluded.viewport_height,
                 size_name=excluded.size_name",
            params![
                draft_id,
                specification_id,
                relative_path,
                revision,
                input.body,
                input.preferences.encoded()?,
                input.visibility.as_str(),
                input.viewport.width,
                input.viewport.height,
                input.viewport.name,
            ],
        )?;
        transaction.execute(
            "DELETE FROM design_places WHERE owner_kind='Draft' AND owner_id=?1",
            [&draft_id],
        )?;
        for place in &places {
            place.insert(&transaction, Owner::Draft(&draft_id))?;
        }
        let saved = full_draft(&transaction, draft_by_id(&transaction, &draft_id)?)?;
        transaction.commit()?;
        Ok(saved)
    }

    /// Relocates the places of the draft `draft_id` on one screen to its saved revision
    /// `new_source_revision` with the element anchors' relocation (design §7): a found place
    /// takes the new revision, a place that cannot be found is marked "Not found" and keeps its
    /// evidence (REQ-178.4). Bumps the revision.
    ///
    /// Errors: `Conflict` for a stale revision or a design no longer at `new_source_revision`.
    pub fn relocate_design_draft(
        &self,
        draft_id: &str,
        expected_revision: i64,
        specification_id: &str,
        screen_path: &str,
        new_source_revision: &str,
    ) -> Result<DesignDraft, WorkbenchError> {
        crate::conversations::valid_id(draft_id)?;
        let stored = {
            let reads = self.core.reads()?;
            let row = draft_by_id(&reads, draft_id)?;
            if row.revision != expected_revision {
                return Err(stale_design_draft());
            }
            load_places(&reads, Owner::Draft(draft_id))?
        };
        // A shown result's after side counts as the design on screen (REQ-229.3).
        let snapshot = self.design_snapshot_at(
            specification_id,
            screen_path,
            new_source_revision,
            &Cancellation::new(),
        )?;
        snapshot
            .require_revision(new_source_revision)
            .map_err(crate::anchor_error)?;
        let mut relocated = stored.clone();
        for place in relocated.iter_mut().filter(|place| {
            place.specification_id == specification_id
                && place.screen_path == screen_path
                && place.anchor.original_revision() != new_source_revision
        }) {
            let source = retained_source(self.core.directory(), place.anchor.original_revision())?;
            let checked = SourceAnchor::decode(
                &place.anchor.encode()?,
                &place.anchor.evidence_digest(),
                &source,
            )?;
            match checked.resolve_current(&snapshot, Some(&source)) {
                crate::anchors::AnchorResolution::Attached(attachment) => {
                    if let Some(component) = &mut place.details.component {
                        let before = place.anchor.range().start();
                        match relocated_component(
                            &source,
                            snapshot.source(),
                            before,
                            attachment.range().start(),
                            component.offset,
                        )? {
                            Some(offset) => component.offset = offset,
                            // The component no longer holds the element as it did: the place
                            // keeps its element without it.
                            None => place.details.component = None,
                        }
                    }
                    let target = match &place.target {
                        DesignPlaceTarget::Element { stand_in, .. } => DesignPlaceTarget::Element {
                            offset: attachment.range().start(),
                            stand_in: stand_in.clone(),
                        },
                        // The point stays where it was pointed at on the screen.
                        DesignPlaceTarget::Point {
                            stand_in, point, ..
                        } => DesignPlaceTarget::Point {
                            offset: attachment.range().start(),
                            stand_in: stand_in.clone(),
                            point: *point,
                        },
                        other => other.clone(),
                    };
                    place.anchor = target.capture(&snapshot).map_err(crate::anchor_error)?;
                    place.target = target;
                    place.not_found = false;
                }
                crate::anchors::AnchorResolution::Unattached(_) => place.not_found = true,
            }
        }
        if relocated
            .iter()
            .any(|place| place.anchor.original_revision() == new_source_revision)
        {
            self.core
                .objects()
                .install(new_source_revision, snapshot.source())?;
        }
        let state = self.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let row = draft_by_id(&transaction, draft_id)?;
        if row.revision != expected_revision {
            return Err(stale_design_draft());
        }
        transaction.execute(
            "UPDATE design_drafts SET revision=revision+1 WHERE id=?1",
            [draft_id],
        )?;
        transaction.execute(
            "DELETE FROM design_places WHERE owner_kind='Draft' AND owner_id=?1",
            [draft_id],
        )?;
        for place in &relocated {
            place.insert(&transaction, Owner::Draft(draft_id))?;
        }
        let saved = full_draft(&transaction, draft_by_id(&transaction, draft_id)?)?;
        transaction.commit()?;
        Ok(saved)
    }

    /// Discards the design draft `draft_id` at `expected_revision` with its places (the tray's
    /// Clear, after the interface's confirmation). Errors: `Conflict` for a stale revision.
    pub fn clear_design_draft(
        &self,
        draft_id: &str,
        expected_revision: i64,
    ) -> Result<(), WorkbenchError> {
        crate::conversations::valid_id(draft_id)?;
        let state = self.writer()?;
        let transaction = rusqlite::Transaction::new_unchecked(
            &state.store.connection,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        if draft_by_id(&transaction, draft_id)?.revision != expected_revision {
            return Err(stale_design_draft());
        }
        delete_draft(&transaction, draft_id)?;
        transaction.commit()?;
        Ok(())
    }

    /// Sends a design request (design §8, REQ-181): the design draft at `draft_revision` with
    /// the dialog's open selection becomes one discussion on place 1's specification, anchored
    /// on place 1's element (or the whole design), whose first message is the request's text
    /// (REQ-181.3), and the recipient acts as [`Self::submit_and_act`] would. A Describe request
    /// with nothing written is sent as Polish (D32). In one writer
    /// transaction the dialog's inline draft is taken (or one is made for an empty field), the
    /// message posted, the places moved to it with the blocked requests and loaded files of
    /// `view_ids` (views of `window`), the design draft deleted and the turn admitted. The same
    /// identity and digest return the stored receipt, also after the draft is gone.
    ///
    /// `pictures` are the host's captures of the request's screens (REQ-183, D53): each image is
    /// checked as an attachment (PNG or JPEG, [`MAXIMUM_PICTURE_EDGE`]), attached to the message
    /// after the dialog's own attachments and recorded in `design_pictures` with its screen;
    /// a failed capture is recorded with its reason and the request is still sent. A replayed
    /// identity returns its receipt and drops `pictures`.
    ///
    /// Errors: `MixedSpecifications` for places of two specifications, `Conflict` for a stale
    /// design or inline draft, a "Not found" place or a design changed since the open selection
    /// was picked, `InvalidInput` for Polish with words written, for Variations on several
    /// places or on an element or area of a canvas screen, for a view whose design is
    /// none of the places' screens or for a picture that is not a PNG or JPEG of one of them,
    /// `Limit` for an oversized picture or when the pictures and the dialog's attachments exceed
    /// the message's attachment limits, `Unavailable` for an action not built yet, `NotFound` for
    /// an ended view; and every refusal of
    /// [`Self::submit_and_act`]. No row changes on any refusal; the open selection's design
    /// revision and the pictures may already be installed in the object store, which is
    /// content-addressed and swept of objects nothing references.
    pub fn submit_design_request(
        &self,
        window: &str,
        request: DesignSubmitRequest,
        pictures: Vec<CapturedPicture>,
    ) -> Result<SubmitReceipt, WorkbenchError> {
        let action = crate::agent::submission::SubmissionAction {
            submission_id: &request.submission_id,
            content_digest: &request.content_digest,
            to: &request.to,
            answer_only: request.answer_only,
            choice: request.choice.as_ref(),
            refinement_id: request.refinement_id.as_deref(),
        };
        action.validate()?;
        crate::conversations::valid_id(&request.draft_id)?;
        match (request.action, request.action_detail.as_deref()) {
            (
                DesignAction::Describe
                | DesignAction::Polish
                | DesignAction::Variations
                | DesignAction::AddStates
                | DesignAction::FillContent
                | DesignAction::CheckSizes,
                None,
            ) => {}
            (
                DesignAction::Describe
                | DesignAction::Polish
                | DesignAction::Variations
                | DesignAction::AddStates
                | DesignAction::FillContent
                | DesignAction::CheckSizes,
                Some(_),
            ) => {
                return Err(WorkbenchError::InvalidInput(
                    "Only a component action names a component.".into(),
                ));
            }
            (DesignAction::ComponentEdit | DesignAction::ComponentUse, Some(component))
                if super::system::is_custom_element_name(component) => {}
            (DesignAction::ComponentEdit | DesignAction::ComponentUse, _) => {
                return Err(WorkbenchError::InvalidInput(
                    "A component action names a component of the design system.".into(),
                ));
            }
            (DesignAction::NewScreen, _) => {
                return Err(WorkbenchError::InvalidInput(
                    "A new screen is requested with Design a screen.".into(),
                ));
            }
        }
        if request.view_ids.len() > MAXIMUM_VIEWS {
            return Err(WorkbenchError::Limit(
                "A request names at most one view per place.".into(),
            ));
        }
        if let Some(place) = &request.current_place {
            place.validate()?;
            if !place.words.is_empty() {
                return Err(WorkbenchError::InvalidInput(
                    "The open selection's words are the dialog's text.".into(),
                ));
            }
        }
        if let Some(receipt) =
            self.submission_replay(&request.submission_id, &request.content_digest)?
        {
            return Ok(receipt);
        }
        let (row, kept) = {
            let reads = self.core.reads()?;
            let row = draft_by_id(&reads, &request.draft_id)?;
            let places = load_places(&reads, Owner::Draft(&row.id))?;
            (row, places)
        };
        if row.revision != request.draft_revision {
            return Err(stale_design_draft());
        }
        let current = request
            .current_place
            .as_ref()
            .map(|place| self.capture_place(&mut Snapshots::default(), place))
            .transpose()?;
        let mut places = kept;
        if let Some(current) = &current {
            places.push(StoredPlace {
                number: places.len() as u8 + 1,
                specification_id: current.input.specification_id.clone(),
                screen_path: current.input.screen_path.clone(),
                screen_node: current.input.screen_node.clone(),
                target: current.input.target.clone(),
                anchor: current.anchor.clone(),
                words: String::new(),
                details: current.input.details.clone(),
                not_found: false,
            });
        }
        let specification_id = request_specification(&places)?;
        if request.action == DesignAction::Variations {
            check_variations_place(&row.relative_path, &places)?;
        }
        self.check_component_action(&request, &specification_id)?;
        let accounting = request
            .view_ids
            .iter()
            .map(|view_id| {
                let (view_specification, screen, accounting) =
                    self.design_view_screen(window, view_id)?;
                let shows_a_place = places.iter().any(|place| {
                    place.specification_id == view_specification
                        && SpecPath::parse(&place.screen_path).is_ok_and(|path| path == screen)
                });
                if shows_a_place {
                    Ok(accounting)
                } else {
                    Err(WorkbenchError::InvalidInput(
                        "A request's views show the designs of its places.".into(),
                    ))
                }
            })
            .collect::<Result<Vec<_>, _>>()?;
        let (blocked, loaded_paths) = merged_accounting(&accounting);
        let pictures = prepare_pictures(pictures, &places, request.action)?;
        for picture in &pictures {
            picture.install(self.core.objects())?;
        }
        let owner = DiscussionOwner::specification(&specification_id);
        let mut built = DesignRequestDraft {
            request: &request,
            action: request.action,
            row,
            places,
            specification_id,
            blocked,
            loaded_paths,
            pictures,
        };
        self.submit_built(action, &owner, &mut built)
    }

    /// Refuses a component action (REQ-235.3, D52) unless its component is one the project's
    /// design system registers and, for Edit, the request's places are in the design system's
    /// specification. Other actions pass. Reads the design system's files.
    fn check_component_action(
        &self,
        request: &DesignSubmitRequest,
        specification_id: &str,
    ) -> Result<(), WorkbenchError> {
        let Some(component) = request.action_detail.as_deref() else {
            return Ok(());
        };
        let Some(system) = super::system::chosen(&self.core, specification_id)? else {
            return Err(WorkbenchError::InvalidInput(
                "This project has no design system.".into(),
            ));
        };
        if request.action == DesignAction::ComponentEdit && system != specification_id {
            return Err(WorkbenchError::InvalidInput(
                "A component is edited in the design system's specification.".into(),
            ));
        }
        let registered =
            super::system::read_design_system(&self.core, &system, &Cancellation::new())?
                .components
                .iter()
                .any(|known| known.tag == component);
        if registered {
            Ok(())
        } else {
            Err(WorkbenchError::InvalidInput(format!(
                "The design system has no component {component}."
            )))
        }
    }

    /// The places of the design request that started `conversation_id`, each located in its
    /// design's current saved revision; `None` for a discussion without one. Reads only.
    pub fn design_request_places(
        &self,
        conversation_id: &str,
    ) -> Result<Option<ShownDesignRequest>, WorkbenchError> {
        crate::conversations::valid_id(conversation_id)?;
        let (message_id, action, viewport, places) = {
            let reads = self.core.reads()?;
            crate::conversations::required_conversation(&reads, conversation_id)?;
            let Some((message_id, action, width, height, name)) = reads
                .query_row(
                    "SELECT r.message_id,r.action,r.viewport_width,r.viewport_height,r.size_name
                     FROM design_requests r JOIN messages m ON m.id=r.message_id AND r.action<>'NewScreen'
                     WHERE m.conversation_id=?1 ORDER BY m.ordinal LIMIT 1",
                    [conversation_id],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                        ))
                    },
                )
                .optional()?
            else {
                return Ok(None);
            };
            let places = load_places(&reads, Owner::Message(&message_id))?;
            (
                message_id,
                DesignAction::from_stored(&action)?,
                DesignViewport {
                    width,
                    height,
                    name,
                },
                places,
            )
        };
        let mut current: HashMap<(String, String), CurrentAnchorSource> = HashMap::new();
        let mut shown = Vec::with_capacity(places.len());
        for place in places {
            let key = (place.specification_id.clone(), place.screen_path.clone());
            if !current.contains_key(&key) {
                let source = self.current_anchor_source(&key.0, &key.1)?;
                current.insert(key.clone(), source);
            }
            let source = retained_source(self.core.directory(), place.anchor.original_revision())?;
            let anchor = SourceAnchor::decode(
                &place.anchor.encode()?,
                &place.anchor.evidence_digest(),
                &source,
            )?;
            shown.push(ShownDesignPlace {
                number: place.number,
                target: place.target,
                specification_id: place.specification_id,
                screen_path: place.screen_path,
                screen_node: place.screen_node,
                words: place.words,
                details: place.details,
                anchor: attach_discussion(anchor.clone(), &anchor, &source, 1, &current[&key]),
            });
        }
        Ok(Some(ShownDesignRequest {
            message_id,
            action,
            viewport,
            places: shown,
        }))
    }

    /// Captures the anchor of `place` from its saved design (or the shown result's after side,
    /// REQ-229.3), which must be at the place's revision, and installs the revision's object so
    /// the anchor can be stored.
    fn capture_place(
        &self,
        snapshots: &mut Snapshots,
        place: &DesignPlaceInput,
    ) -> Result<CapturedPlace, WorkbenchError> {
        let key = (place.specification_id.clone(), place.screen_path.clone());
        if !snapshots.0.contains_key(&key) {
            let snapshot = self.design_snapshot_at(
                &place.specification_id,
                &place.screen_path,
                &place.source_revision,
                &Cancellation::new(),
            )?;
            snapshots.0.insert(key.clone(), (snapshot, false));
        }
        let (snapshot, installed) = snapshots.0.get_mut(&key).ok_or_else(|| {
            WorkbenchError::RecoveryRequired("A captured design was not kept.".into())
        })?;
        snapshot
            .require_revision(&place.source_revision)
            .map_err(crate::anchor_error)?;
        let anchor = place
            .target
            .capture(snapshot)
            .map_err(crate::anchor_error)?;
        if let Some(component) = &place.details.component {
            check_component_offset(snapshot.source(), component.offset)?;
        }
        if !*installed {
            self.core
                .objects()
                .install(&place.source_revision, snapshot.source())?;
            *installed = true;
        }
        Ok(CapturedPlace {
            input: place.clone(),
            anchor,
        })
    }
}

/// The saved designs read while places are captured, each with whether its object is installed.
#[derive(Default)]
struct Snapshots(HashMap<(String, String), (crate::anchors::SourceSnapshot, bool)>);

/// Variations vary one place (REQ-230): a screen holds one set of alternatives and Keep this keeps
/// one. A canvas shows no alternatives inside its screens, so a request sent from the canvas
/// draft `draft_path` varies a whole screen, as new screens beside it. Errors: `InvalidInput`
/// for several places, or for an element or area of a canvas screen.
fn check_variations_place(draft_path: &str, places: &[StoredPlace]) -> Result<(), WorkbenchError> {
    if places.len() > 1 {
        return Err(WorkbenchError::InvalidInput(
            "Variations work on one place at a time.".into(),
        ));
    }
    if matches!(files::kind(draft_path), crate::DocumentKind::Canvas)
        && places
            .iter()
            .any(|place| !matches!(place.target, DesignPlaceTarget::Screen))
    {
        return Err(WorkbenchError::InvalidInput(
            "Open the design file for Variations.".into(),
        ));
    }
    Ok(())
}

/// The one specification all `places` are on (D52). Errors: `InvalidInput` without places or
/// with more than 24, `MixedSpecifications` for two specifications, `Conflict` for a place
/// that was not found (REQ-178.4).
fn request_specification(places: &[StoredPlace]) -> Result<String, WorkbenchError> {
    let first = places
        .first()
        .ok_or_else(|| WorkbenchError::InvalidInput("A design request needs a place.".into()))?;
    if places.len() > MAXIMUM_PLACES {
        return Err(WorkbenchError::Limit(format!(
            "A request holds at most {MAXIMUM_PLACES} places."
        )));
    }
    if places
        .iter()
        .any(|place| place.specification_id != first.specification_id)
    {
        return Err(WorkbenchError::MixedSpecifications(
            "These places are in different specifications. Send them separately.".into(),
        ));
    }
    if places.iter().any(|place| place.not_found) {
        return Err(WorkbenchError::Conflict(
            "A place was not found in the changed design. Remove it or pick it again.".into(),
        ));
    }
    Ok(first.specification_id.clone())
}

/// Checks a place of a design request another device sent (`collaboration::design_notes`) by the
/// rules a local place follows: a place on an HTML design, a bounded canvas node, an element
/// anchor captured for `kind` that names `source_revision`, and valid reported `details`
/// (`DesignPlaceDetails` JSON). Returns the anchor's evidence digest and the details as
/// `design_places.details` stores them. The evidence is verified against its retained source when
/// it is read, as for local places. Errors: `InvalidInput` (or `Limit`) for a place that breaks a
/// rule.
pub(crate) fn shared_place(
    kind: &str,
    screen_path: &str,
    screen_node: Option<&str>,
    source_revision: &str,
    evidence: &str,
    details: &str,
) -> Result<(String, String), WorkbenchError> {
    let invalid =
        |what: &str| WorkbenchError::InvalidInput(format!("A shared design place {what}."));
    if SpecPath::parse(screen_path).is_err()
        || !matches!(files::kind(screen_path), crate::DocumentKind::Design)
    {
        return Err(invalid("is not on an HTML design"));
    }
    if let Some(node) = screen_node {
        bounded_text("A canvas node", node)?;
    }
    let anchor: SourceAnchor =
        serde_json::from_str(evidence).map_err(|_| invalid("has no valid anchor evidence"))?;
    if anchor.original_revision() != source_revision {
        return Err(invalid("names another revision than its anchor"));
    }
    DesignPlaceTarget::of_anchor(kind, &anchor)
        .map_err(|_| invalid("does not match its anchor"))?;
    let details: DesignPlaceDetails =
        serde_json::from_str(details).map_err(|_| invalid("has no valid details"))?;
    details.validate()?;
    Ok((
        anchor.evidence_digest(),
        serde_json::to_string(&StoredDetails::of(&details, false))?,
    ))
}

/// The reported details of a stored place (`design_places.details`) as another device receives
/// them: `DesignPlaceDetails` JSON, without this device's relocation state.
pub(crate) fn shared_details(stored: &str) -> Result<String, WorkbenchError> {
    let (details, _not_found) = serde_json::from_str::<StoredDetails>(stored)?.split();
    Ok(serde_json::to_string(&details)?)
}

/// One entry of `design_requests.blocked`, flat for the agent context.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StoredBlocked {
    pub kind: String,
    pub url: String,
    pub reason: String,
}

/// The blocked requests and loaded files of a request's views, each listed once, within the
/// views' own limits.
fn merged_accounting(views: &[DesignViewAccounting]) -> (Vec<StoredBlocked>, Vec<String>) {
    let mut blocked = Vec::new();
    let mut loaded = Vec::new();
    for view in views {
        for entry in &view.blocked {
            let stored = StoredBlocked {
                kind: variant_name(&entry.kind),
                url: entry.url.clone(),
                reason: match &entry.reason {
                    BlockedReason::Policy { directive } => directive.clone(),
                    other => variant_name(other),
                },
            };
            if blocked.len() < MAXIMUM_BLOCKED && !blocked.contains(&stored) {
                blocked.push(stored);
            }
        }
        for path in &view.loaded_paths {
            if loaded.len() < MAXIMUM_LOADED_PATHS && !loaded.contains(path) {
                loaded.push(path.clone());
            }
        }
    }
    (blocked, loaded)
}

/// The serde name of a unit variant.
fn variant_name(value: &impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(name)) => name,
        _ => String::new(),
    }
}

/// The message of a request (REQ-181.3, D28, D32): the words of a single place (then the note);
/// otherwise the numbered places with their words, then the note; D32's wording when nothing is
/// written. `None` when the request has no text at all.
fn request_message(places: &[StoredPlace], note: &str) -> Option<String> {
    let note = note.trim();
    let written = places.iter().any(|place| !place.words.trim().is_empty());
    if !written && note.is_empty() {
        return None;
    }
    let mut message = match places {
        [single] if written => single.words.trim().to_owned(),
        _ => places
            .iter()
            .map(|place| {
                let words = place.words.trim();
                if words.is_empty() {
                    format!("{}. {}", place.number, place.label())
                } else {
                    format!("{}. {words}", place.number)
                }
            })
            .collect::<Vec<_>>()
            .join("\n"),
    };
    if !note.is_empty() {
        message.push_str("\n\n");
        message.push_str(note);
    }
    Some(message)
}

fn delete_draft(connection: &Connection, draft_id: &str) -> Result<(), WorkbenchError> {
    connection.execute(
        "DELETE FROM design_places WHERE owner_kind='Draft' AND owner_id=?1",
        [draft_id],
    )?;
    connection.execute("DELETE FROM design_drafts WHERE id=?1", [draft_id])?;
    Ok(())
}

/// The draft a design request posts, built inside the submission's transaction (design §8
/// steps 1–2) and the rows it records with the message (step 4).
struct DesignRequestDraft<'a> {
    request: &'a DesignSubmitRequest,
    /// The action recorded with the message: the request's, or Polish for a Describe request
    /// with nothing written (D32); settled when the draft is built.
    action: DesignAction,
    row: DraftRow,
    /// The kept places and the open selection last, numbered; the open selection's words are
    /// filled in from the dialog's draft when it is built.
    places: Vec<StoredPlace>,
    specification_id: String,
    blocked: Vec<StoredBlocked>,
    loaded_paths: Vec<String>,
    /// The checked pictures, attached to the message after the dialog's attachments.
    pictures: Vec<PreparedPicture>,
}

impl crate::agent::submission::BuiltDraft for DesignRequestDraft<'_> {
    fn build(
        &mut self,
        state: &WriterSection<'_>,
        transaction: &Connection,
    ) -> Result<(String, i64), WorkbenchError> {
        if draft_by_id(transaction, &self.row.id)?.revision != self.request.draft_revision {
            return Err(stale_design_draft());
        }
        // The dialog's draft: a saved one is taken, a live (empty) one or none is made durable.
        let taken = match &self.request.discussion_draft {
            None => None,
            Some(named) => {
                crate::conversations::valid_id(&named.draft_id)?;
                let live = state.transient_drafts.get(&named.draft_id);
                let durable = crate::conversations::load_draft(transaction, &named.draft_id)?;
                let head = match (&durable, live) {
                    (Some(durable), _) => durable.revision,
                    (None, Some(live)) => live.draft.revision,
                    (None, None) => {
                        return Err(WorkbenchError::NotFound(
                            "The dialog's draft no longer exists.".into(),
                        ));
                    }
                };
                if head != named.revision {
                    return Err(WorkbenchError::Conflict(
                        "The draft changed after this text was prepared. Submit its current text."
                            .into(),
                    ));
                }
                let draft = durable
                    .clone()
                    .or_else(|| live.map(|live| live.draft.clone()))
                    .ok_or_else(|| {
                        WorkbenchError::NotFound("The dialog's draft is gone.".into())
                    })?;
                if draft.scope != DiscussionScope::Inline
                    || draft.conversation_id.is_some()
                    || draft.specification_id.as_deref() != Some(&self.specification_id)
                {
                    return Err(WorkbenchError::InvalidInput(
                        "The dialog's draft is not an unposted discussion of this specification."
                            .into(),
                    ));
                }
                Some((draft, durable.is_some()))
            }
        };
        let words = taken
            .as_ref()
            .map(|(draft, _)| draft.body.clone())
            .unwrap_or_default();
        match (self.request.current_place.is_some(), self.places.last_mut()) {
            (true, Some(open)) => open.words = words,
            _ if !words.trim().is_empty() => {
                return Err(WorkbenchError::InvalidInput(
                    "The dialog's text needs its open selection.".into(),
                ));
            }
            _ => {}
        }
        if self
            .places
            .iter()
            .any(|place| place.words.len() > MAXIMUM_WORDS_BYTES)
        {
            return Err(WorkbenchError::Limit("A place's words allow 4 KiB.".into()));
        }
        // The core owns D32: nothing written is a Polish request, whatever the interface sent.
        let action = self.request.action;
        let (body, action) = match (
            request_message(&self.places, &self.row.body),
            action,
            action.wording(),
        ) {
            (None, DesignAction::Polish | DesignAction::Describe, _) => {
                (POLISH_WORDING.to_owned(), DesignAction::Polish)
            }
            (Some(message), DesignAction::Describe, _) => (message, DesignAction::Describe),
            // Variations (REQ-230.1) and the More actions (D37) say what they ask, followed by the
            // field's words when written.
            (None, action, Some(wording)) => (wording.to_owned(), action),
            (Some(message), action, Some(wording)) => (format!("{wording}: {message}"), action),
            // Use here says what it asks by itself (D37); Edit needs the change in words.
            (None, DesignAction::ComponentUse, _) => {
                let component = self.request.action_detail.as_deref().ok_or_else(|| {
                    WorkbenchError::InvalidInput("Use here names a component.".into())
                })?;
                (format!("Use {component} here"), DesignAction::ComponentUse)
            }
            (None, DesignAction::ComponentEdit, _) => {
                return Err(WorkbenchError::InvalidInput(
                    "Say what to change in the component.".into(),
                ));
            }
            (
                Some(message),
                action @ (DesignAction::ComponentEdit | DesignAction::ComponentUse),
                _,
            ) => (message, action),
            (None, _, _) => {
                return Err(WorkbenchError::InvalidInput(
                    "Say what to change, or send the empty request as Polish.".into(),
                ));
            }
            (Some(_), _, _) => {
                return Err(WorkbenchError::InvalidInput(
                    "Polish is sent with nothing written.".into(),
                ));
            }
        };
        self.action = action;
        let first = self.places.first().ok_or_else(|| {
            WorkbenchError::InvalidInput("A design request needs a place.".into())
        })?;
        let (draft_id, revision) = match taken {
            // The dialog's words are the whole request: its saved revision is posted as is.
            Some((draft, true)) if draft.body == body => {
                transaction.execute(
                    "DELETE FROM discussion_anchors WHERE draft_id=?1",
                    [&draft.id],
                )?;
                (draft.id, draft.revision)
            }
            // The request's text (the numbered list, the note) becomes the draft's next revision.
            Some((draft, true)) => {
                let revision = draft.revision.checked_add(1).ok_or_else(|| {
                    WorkbenchError::Limit("The local version counter is exhausted.".into())
                })?;
                transaction.execute(
                    "INSERT INTO draft_versions(draft_id,revision,title,body) VALUES(?1,?2,?3,?4)",
                    params![draft.id, revision, draft.title, body],
                )?;
                crate::attachments::copy(
                    transaction,
                    crate::attachments::Holder::Draft {
                        draft_id: &draft.id,
                        revision: draft.revision,
                    },
                    crate::attachments::Holder::Draft {
                        draft_id: &draft.id,
                        revision,
                    },
                    None,
                )?;
                transaction.execute(
                    "UPDATE drafts SET revision=?2 WHERE id=?1",
                    params![draft.id, revision],
                )?;
                transaction.execute(
                    "DELETE FROM discussion_anchors WHERE draft_id=?1",
                    [&draft.id],
                )?;
                (draft.id, revision)
            }
            Some((draft, false)) => {
                materialise(
                    transaction,
                    &draft.id,
                    &draft.composer_preferences,
                    draft.visibility,
                    &self.specification_id,
                    &body,
                )?;
                (draft.id, 1)
            }
            None => {
                let draft_id = uuid::Uuid::new_v4().to_string();
                materialise(
                    transaction,
                    &draft_id,
                    &self.row.preferences,
                    self.row.visibility,
                    &self.specification_id,
                    &body,
                )?;
                (draft_id, 1)
            }
        };
        // The discussion's anchor is place 1 (a whole-design anchor for a screen or an area),
        // with the columns and digest an inline draft's first save writes.
        if first.anchor.kind() != AnchorKind::Element {
            return Err(WorkbenchError::RecoveryRequired(
                "A design place has no element anchor.".into(),
            ));
        }
        transaction.execute(
            "INSERT INTO discussion_anchors(draft_id,source_revision,original_evidence,evidence_digest,digest_version)
             VALUES(?1,?2,?3,?4,2)",
            params![
                draft_id,
                first.anchor.original_revision(),
                first.anchor.encode()?,
                first.anchor.evidence_digest()
            ],
        )?;
        Ok((draft_id, revision))
    }

    fn posted(
        &mut self,
        transaction: &Connection,
        posted: &Submission,
    ) -> Result<(), WorkbenchError> {
        let first = self.places.first().ok_or_else(|| {
            WorkbenchError::InvalidInput("A design request needs a place.".into())
        })?;
        transaction.execute(
            "INSERT INTO design_requests(message_id,relative_path,canvas_path,action,action_detail,
                 viewport_width,viewport_height,size_name,blocked,loaded_paths)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![
                posted.message_id,
                first.screen_path,
                // A request sent from a canvas's draft names the canvas, whose map the agent
                // context freezes (REQ-231.5).
                matches!(
                    files::kind(&self.row.relative_path),
                    crate::DocumentKind::Canvas
                )
                .then_some(self.row.relative_path.as_str()),
                self.action.as_str(),
                self.request.action_detail,
                self.row.viewport.width,
                self.row.viewport.height,
                self.row.viewport.name,
                serde_json::to_string(&self.blocked)?,
                serde_json::to_string(&self.loaded_paths)?,
            ],
        )?;
        for place in &self.places {
            place.insert(transaction, Owner::Message(&posted.message_id))?;
        }
        attach_pictures(
            transaction,
            &posted.message_id,
            super::request_context::PictureRole::Request,
            &self.pictures,
        )?;
        delete_draft(transaction, &self.row.id)
    }
}

/// Most bytes of the canvas node a new screen goes beside.
const MAXIMUM_NODE_ID_BYTES: usize = 256;

/// Where Add ▸ New screen… on a canvas asks for the new screen (REQ-237.2): the canvas, whose
/// proposal adds the screen's node too, and the node it goes beside or into.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ScreenOnCanvas {
    /// The canvas, relative to the specification.
    pub canvas_path: String,
    /// The selected screen the new one goes next to, or the selected section it goes into;
    /// `None` puts it in free space.
    #[serde(deserialize_with = "required_option")]
    #[cfg_attr(feature = "specta", specta(type = Option<String>))]
    pub beside: Option<String>,
}

impl ScreenOnCanvas {
    /// The canvas path, checked: a `.canvas` file and a node id of 1–256 bytes.
    fn validate(&self) -> Result<SpecPath, WorkbenchError> {
        let path = SpecPath::parse(&self.canvas_path)?;
        if !matches!(files::kind(path.as_str()), crate::DocumentKind::Canvas) {
            return Err(WorkbenchError::InvalidInput(
                "A new screen is added to a .canvas file.".into(),
            ));
        }
        if self
            .beside
            .as_deref()
            .is_some_and(|node| node.is_empty() || node.len() > MAXIMUM_NODE_ID_BYTES)
        {
            return Err(WorkbenchError::InvalidInput(
                "The canvas node a new screen goes beside is not valid.".into(),
            ));
        }
        Ok(path)
    }
}

/// Records that the posted message `posted` asks for a new screen (**Design a screen**, REQ-187.1):
/// a `NewScreen` request with no places, no design and no view, inside the submission's
/// transaction, so the admitted turn receives the design guide (REQ-187.2). The request has no
/// `relative_path` (no design exists yet) and shows as no design discussion in listings. Sent
/// from a canvas (Add ▸ New screen…, REQ-237.2), it records the canvas as `canvas_path` and the
/// node the screen goes beside as `action_detail`, so the turn receives the canvas map and format.
///
/// Errors: `InvalidInput` unless the message starts a discussion of a specification (it is the
/// discussion's only message), or for a canvas target that is not a `.canvas` path or names an
/// invalid node.
pub(crate) fn record_screen_request(
    transaction: &Connection,
    posted: &Submission,
    canvas: Option<&ScreenOnCanvas>,
) -> Result<(), WorkbenchError> {
    let canvas_path = canvas.map(ScreenOnCanvas::validate).transpose()?;
    let (specification, earlier): (Option<String>, i64) = transaction.query_row(
        "SELECT c.specification_id,
                (SELECT COUNT(*) FROM messages m WHERE m.conversation_id=c.id AND m.id<>?2)
         FROM conversations c WHERE c.id=?1",
        params![posted.conversation_id, posted.message_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if specification.is_none() {
        return Err(WorkbenchError::InvalidInput(
            "A screen is designed in a specification, not a project discussion.".into(),
        ));
    }
    if earlier > 0 {
        return Err(WorkbenchError::InvalidInput(
            "A screen is requested with the first message of a new discussion.".into(),
        ));
    }
    transaction.execute(
        "INSERT INTO design_requests(message_id,relative_path,canvas_path,action,action_detail,
             viewport_width,viewport_height,size_name,blocked,loaded_paths)
         VALUES(?1,'',?2,?3,?4,0,0,NULL,'[]','[]')",
        params![
            posted.message_id,
            canvas_path.as_ref().map(SpecPath::as_str),
            DesignAction::NewScreen.as_str(),
            canvas.and_then(|canvas| canvas.beside.as_deref()),
        ],
    )?;
    Ok(())
}

/// Saves a new unposted inline draft `draft_id` of `specification_id` holding `body` as its
/// first revision, inside the caller's transaction; the caller adds its anchor.
fn materialise(
    transaction: &Connection,
    draft_id: &str,
    preferences: &ComposerPreferences,
    visibility: DiscussionVisibility,
    specification_id: &str,
    body: &str,
) -> Result<(), WorkbenchError> {
    crate::conversations::deletion::require_draft_identity(transaction, draft_id)?;
    transaction.execute(
        "INSERT INTO drafts(id,specification_id,project_id,revision,scope,composer_preferences,visibility)
         VALUES(?1,?2,NULL,1,?3,?4,?5)",
        params![
            draft_id,
            specification_id,
            DiscussionScope::Inline.as_str(),
            preferences.encoded()?,
            visibility.as_str()
        ],
    )?;
    transaction.execute(
        "INSERT INTO draft_versions(draft_id,revision,title,body) VALUES(?1,1,'',?2)",
        params![draft_id, body],
    )?;
    Ok(())
}

/// The stored facts of the design request `message_id` that the agent context is made from
/// ([`super::request_context`]); `None` for a message without one.
pub(crate) struct StoredRequest {
    pub action: DesignAction,
    /// The component a component action names (`action_detail`).
    pub component: Option<String>,
    /// The canvas node a new screen goes beside (`action_detail` of `NewScreen`, REQ-237.2).
    pub beside: Option<String>,
    pub canvas_path: Option<String>,
    pub viewport: DesignViewport,
    pub blocked: Vec<StoredBlocked>,
    pub places: Vec<StoredRequestPlace>,
}

/// One place of a stored request, with its verified anchor.
pub(crate) struct StoredRequestPlace {
    pub number: u8,
    pub target: DesignPlaceTarget,
    pub screen_path: String,
    pub screen_node: Option<String>,
    pub anchor: SourceAnchor,
    pub words: String,
    pub details: DesignPlaceDetails,
}

/// Reads the design request of `message_id` for its turn context; `None` for a message
/// without one.
pub(crate) fn stored_request(
    connection: &Connection,
    message_id: &str,
) -> Result<Option<StoredRequest>, WorkbenchError> {
    let Some((action, canvas_path, width, height, name, blocked, detail)) = connection
        .query_row(
            "SELECT action,canvas_path,viewport_width,viewport_height,size_name,blocked,action_detail
             FROM design_requests WHERE message_id=?1",
            [message_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, Option<String>>(6)?,
                ))
            },
        )
        .optional()?
    else {
        return Ok(None);
    };
    let places = load_places(connection, Owner::Message(message_id))?
        .into_iter()
        .map(|place| StoredRequestPlace {
            number: place.number,
            target: place.target,
            screen_path: place.screen_path,
            screen_node: place.screen_node,
            anchor: place.anchor,
            words: place.words,
            details: place.details,
        })
        .collect();
    let action = DesignAction::from_stored(&action)?;
    // `action_detail` names a component for a component action and, for a new screen sent from a
    // canvas, the node it goes beside.
    let (component, beside) = match action {
        DesignAction::NewScreen => (None, detail),
        _ => (detail, None),
    };
    Ok(Some(StoredRequest {
        action,
        component,
        beside,
        canvas_path,
        viewport: DesignViewport {
            width,
            height,
            name,
        },
        blocked: serde_json::from_str(&blocked)?,
        places,
    }))
}

#[cfg(test)]
#[path = "requests_tests.rs"]
mod tests;
