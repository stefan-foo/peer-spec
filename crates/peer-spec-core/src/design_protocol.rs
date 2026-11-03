//! The design frame/host protocol (SPEC-024 design §6, ADR-005), defined once.
//!
//! A design frame runs the design's own scripts beside the probe (`renderer/design/probe.js`), so
//! everything it posts may be forged. This module holds the closed list of messages a design
//! frame may post, their payload schemas and limits, and [`parse_frame_message`], the first half
//! of the host-side check: it validates an envelope as data and classifies keys. The second half,
//! which needs the view the message came from (its revision, its project and its blocked list),
//! is [`crate::Workbench::check_design_message`] in `design::views`.
//!
//! The list is separate from the shared renderer's (`renderer_protocol`), so the renderer's
//! packaged-scripts-only frame keeps its own policy and messages. [`document`] turns the
//! constants into the checked-in `renderer/design/protocol.json`, which the probe is served
//! with; a test fails when the file differs. Regenerate it with
//! `PEER_SPEC_UPDATE_DESIGN_PROTOCOL=1 pwsh scripts/test-core.ps1 -p peer-spec-core -- design_protocol`
//! (macOS: `PEER_SPEC_UPDATE_DESIGN_PROTOCOL=1 ./scripts/test-core.sh -p peer-spec-core design_protocol`).
//!
//! Keys (D50): the frame forwards Esc, F6, F11 and the single-character primary-modifier
//! shortcuts it does not keep, and tool keys only while a tool is active; the host accepts only
//! those (an allow-list). Keys that write (Delete, Backspace, Ctrl/Cmd+D, Alt+Up/Down,
//! Ctrl/Cmd+Z, Ctrl/Cmd+Shift+Z, Ctrl+Y) are dropped here whatever the frame claims, so a design
//! can never make the app write by sending keys.
//!
//! Places (REQ-179, REQ-189.2): `hover`, `pick` and `boxes` name elements by the source offset the
//! served copy put in `data-ps-at`. This module bounds them; the view checks that every offset is
//! a start tag of the revision it serves and adds what the source says about the element.
//!
//! Steps (REQ-232.1): a canvas screen's frame gets the CSS selectors of the steps that start from
//! it (`setSteps`) and reports where each matching element is (`stepBoxes`); the interface draws
//! the step from that box, or from the node's side when the selector matches nothing. In Play
//! (REQ-233, `setTool play`) a click on such an element posts `stepClicked` with its step and any
//! other click posts `missed`; both are accepted only while the interface holds a tool, and the
//! interface follows only a step that leaves the screen it shows.
//!
//! The host's own messages to the frame (`setTool`, `setPlaces`, `selectRelative`, `select`,
//! `measure`, `preview`, `applyTweaks`, `revertPreviews`, `scrollTo`, `setSteps`) are listed in the generated document
//! too, so the probe and the interface share one list; the host builds them from its own state,
//! the probe validates them against the document, and the core never parses them. Previews only
//! change what the frame shows; a direct edit is written by the core (design §25).
//!
//! Depends on `serde`, `serde_json`, the renderer protocol's external-link grammar, the text
//! limit of `files` and the direct edits' property list and token limit (`design::edit`,
//! `design::custom_properties`) only.
use crate::design::edit::StyleProperty;
use crate::design::requests::{DesignPlaceBox, DesignPlaceCell, DesignPlaceComponent};
use crate::files::TEXT_LIMIT;
use crate::renderer_protocol::{FRAME_VERSION_KEY, checked_external_url};
use serde::Serialize;
use serde_json::{Map, Value, json};

/// Incremented when a message or record changes incompatibly.
pub(crate) const PROTOCOL_VERSION: u64 = 1;

/// The one envelope kind a design frame posts.
const MESSAGE_KIND: &str = "message";

/// A view id: 128 random bits as lowercase hexadecimal.
pub(crate) const VIEW_ID_LENGTH: usize = 32;
/// Longest URL a `blocked` entry or a `link` carries, in UTF-8 bytes.
pub(crate) const MAXIMUM_URL_BYTES: u64 = 2_048;
/// Most entries in one `blocked` report, and most a view lists (design §16).
pub(crate) const MAXIMUM_BLOCKED_ENTRIES: u64 = 50;
/// Longest violated directive or resource kind, in UTF-8 bytes.
pub(crate) const MAXIMUM_DIRECTIVE_BYTES: u64 = 64;
/// Longest `KeyboardEvent.key` or `code`, in UTF-8 bytes.
pub(crate) const MAXIMUM_KEY_BYTES: u64 = 32;
/// Largest reported document width or height, in CSS pixels.
pub(crate) const MAXIMUM_GEOMETRY_MAGNITUDE: u64 = 1_000_000;
/// Longest message name, in UTF-8 bytes.
const MAXIMUM_NAME_BYTES: u64 = 64;
/// Most places one request, `setPlaces` and `boxes` carry (design §16): the request limit, so
/// the interface reads it from the generated document (`limits.maximumPlaces`).
pub(crate) const MAXIMUM_PLACES: u64 = crate::design::requests::MAXIMUM_PLACES as u64;
/// Most steps of a picked element's own path, from the root (design §6).
const MAXIMUM_PATH_STEPS: u64 = 32;
/// Longest tag name of a path step, in UTF-8 bytes.
const MAXIMUM_TAG_BYTES: u64 = 64;
/// Longest `id` of a path step, in UTF-8 bytes.
const MAXIMUM_IDENTIFIER_BYTES: u64 = 256;
/// Longest class list of a path step (classes separated by spaces), in UTF-8 bytes.
const MAXIMUM_CLASSES_BYTES: u64 = 512;
/// Longest text excerpt or accessible name, in characters.
const MAXIMUM_EXCERPT_CHARACTERS: u64 = 200;
/// Longest accessible role, in UTF-8 bytes.
const MAXIMUM_ROLE_BYTES: u64 = 32;
/// Longest computed style value, in UTF-8 bytes (as long as a value a direct edit may write).
const MAXIMUM_STYLE_VALUE_BYTES: u64 = 200;
/// Longest whole text of a picked element without child elements, in characters: the text field
/// starts from it (REQ-180.1); a longer text is not sent.
const MAXIMUM_CONTENT_CHARACTERS: u64 = 10_000;
/// Most child elements, and the largest position or row and column, a component reports.
const MAXIMUM_CHILDREN: u64 = 100_000;
/// Longest custom property name a tweak previews, with its `--`, in UTF-8 bytes.
const MAXIMUM_TOKEN_NAME_BYTES: u64 = 128;
/// Most steps one `setSteps` names and one `stepBoxes` reports (design §6).
const MAXIMUM_STEPS: u64 = 64;
/// Longest CSS selector of a step's start element, in UTF-8 bytes (design §6).
const MAXIMUM_SELECTOR_BYTES: u64 = 512;
/// Most tokens one `applyTweaks` previews: as many as Tweaks lists (design §5).
const MAXIMUM_TWEAKS: u64 = crate::design::custom_properties::MAXIMUM_CUSTOM_PROPERTIES as u64;
/// The CSS properties a `preview` may set: those of the properties panel (D45, D58).
const STYLE_PROPERTIES: &[&str] = &[
    StyleProperty::FontFamily.css_name(),
    StyleProperty::FontSize.css_name(),
    StyleProperty::FontWeight.css_name(),
    StyleProperty::LineHeight.css_name(),
    StyleProperty::Color.css_name(),
    StyleProperty::BackgroundColor.css_name(),
    StyleProperty::Padding.css_name(),
    StyleProperty::Margin.css_name(),
    StyleProperty::Gap.css_name(),
    StyleProperty::BorderRadius.css_name(),
];

/// The path, below a view's prefix, the probe is served at.
pub(crate) const PROBE_PATH: &str = "__peerspec/probe.js";

const LIMITS: &[(&str, u64)] = &[
    ("maximumBlockedEntries", MAXIMUM_BLOCKED_ENTRIES),
    ("maximumChildren", MAXIMUM_CHILDREN),
    ("maximumClassesBytes", MAXIMUM_CLASSES_BYTES),
    ("maximumContentCharacters", MAXIMUM_CONTENT_CHARACTERS),
    ("maximumDirectiveBytes", MAXIMUM_DIRECTIVE_BYTES),
    ("maximumExcerptCharacters", MAXIMUM_EXCERPT_CHARACTERS),
    ("maximumGeometryMagnitude", MAXIMUM_GEOMETRY_MAGNITUDE),
    ("maximumIdentifierBytes", MAXIMUM_IDENTIFIER_BYTES),
    ("maximumKeyBytes", MAXIMUM_KEY_BYTES),
    ("maximumNameBytes", MAXIMUM_NAME_BYTES),
    // A design is at most the text limit, so no start tag lies beyond it.
    ("maximumOffset", TEXT_LIMIT),
    ("maximumPathSteps", MAXIMUM_PATH_STEPS),
    ("maximumPlaces", MAXIMUM_PLACES),
    ("maximumRoleBytes", MAXIMUM_ROLE_BYTES),
    ("maximumSelectorBytes", MAXIMUM_SELECTOR_BYTES),
    ("maximumSteps", MAXIMUM_STEPS),
    ("maximumStyleValueBytes", MAXIMUM_STYLE_VALUE_BYTES),
    ("maximumTagBytes", MAXIMUM_TAG_BYTES),
    ("maximumTokenNameBytes", MAXIMUM_TOKEN_NAME_BYTES),
    ("maximumTweaks", MAXIMUM_TWEAKS),
    ("maximumUrlBytes", MAXIMUM_URL_BYTES),
    ("viewIDLength", VIEW_ID_LENGTH as u64),
];

/// What a `blocked` entry names, from the violated directive (`securitypolicyviolation`).
pub(crate) const BLOCKED_KINDS: &[&str] = &[
    "script",
    "style",
    "font",
    "image",
    "media",
    "connection",
    "frame",
    "form",
    "worker",
    "other",
];
/// What a clicked link points at, as the probe sees it: a fragment of this design, a path on the
/// design origin, or anything else.
pub(crate) const LINK_KINDS: &[&str] = &["fragment", "design", "other"];
/// Keys forwarded only while a tool is active and no text is being edited in the design
/// (design §6; `d` and `h` went with Sketch and Hand, D58; `a` chooses pointing as `r` does,
/// SPEC-034 D8).
pub(crate) const TOOL_KEYS: &[&str] = &["v", "r", "a", "p", "[", "]", "Enter"];
/// The Ctrl or Cmd shortcuts the frame keeps for its own text (select all, copy, paste, cut,
/// undo, redo); the probe does not forward them without Shift or Alt.
const FRAME_EDITING_KEYS: &[&str] = &["a", "c", "v", "x", "y", "z"];
/// The Ctrl or Cmd shortcuts, as (Shift held, key), that quit the app or open a dialog: Quit,
/// Add specification…, Settings…, Add project…, Join shared specification… and Rename project….
/// A design's scripts can forge forwarded keys, so these are dropped.
const DIALOG_SHORTCUTS: &[(bool, &str)] = &[
    (false, "q"),
    (false, "n"),
    (false, ","),
    (true, "o"),
    (true, "j"),
    (true, "r"),
];
/// Why a picked element is placed where it is (REQ-179.4): its own start tag, or the nearest
/// ancestor with one because script made it (or cloned it) or the browser implied it.
const PLACE_REASONS: &[&str] = &["own", "scriptMade", "browserAdded"];
/// The elements a browser adds when the markup leaves them out (`browserAdded`).
const IMPLIED_TAGS: &[&str] = &["html", "head", "body", "tbody"];
/// The tools the host sets in the frame (design §6; Sketch and Hand are cut, D58). `select` is a
/// canvas's Select and a design's Point, which also draws areas (`drag`).
const TOOLS: &[&str] = &["none", "select", "play"];
/// Where `selectRelative` moves from the selected element: to its nearest ancestor with a place
/// of its own, or to its first descendant with one (`[` and `]`, REQ-179.1).
const RELATIVES: &[&str] = &["parent", "child"];

/// The JSON type of one payload field.
#[derive(Clone, Copy)]
enum Kind {
    String,
    /// A finite number.
    Number,
    /// A finite whole number.
    Integer,
    Boolean,
    /// An object described by the named record.
    Record(&'static str),
    /// An array of objects described by the named record.
    Records(&'static str),
    /// An array of whole numbers (host messages only).
    Integers,
}

/// One payload field: its type, the limit that bounds it and, for a string, its allowed values.
struct Field {
    name: &'static str,
    kind: Kind,
    /// Name of the entry in [`LIMITS`]: the longest string in bytes (in characters when
    /// `characters`; exactly this many for `viewIDLength`), the largest absolute number, or the
    /// most items.
    limit: Option<&'static str>,
    characters: bool,
    non_negative: bool,
    nullable: bool,
    one_of: Option<&'static [&'static str]>,
}

impl Field {
    const fn new(name: &'static str, kind: Kind) -> Self {
        Self {
            name,
            kind,
            limit: None,
            characters: false,
            non_negative: false,
            nullable: false,
            one_of: None,
        }
    }
    const fn limited(mut self, limit: &'static str) -> Self {
        self.limit = Some(limit);
        self
    }
    /// A string limit counted in characters (Unicode scalar values) instead of bytes.
    const fn characters(mut self, limit: &'static str) -> Self {
        self.limit = Some(limit);
        self.characters = true;
        self
    }
    const fn non_negative(mut self) -> Self {
        self.non_negative = true;
        self
    }
    /// The field may be `null`; it is still required.
    const fn nullable(mut self) -> Self {
        self.nullable = true;
        self
    }
    const fn one_of(mut self, values: &'static [&'static str]) -> Self {
        self.one_of = Some(values);
        self
    }
    /// A source offset: a whole number from 0 to the text limit.
    const fn offset(name: &'static str) -> Self {
        Self::new(name, Kind::Integer)
            .limited("maximumOffset")
            .non_negative()
    }
    fn describe(&self) -> Value {
        let mut description = match self.kind {
            Kind::String => json!({ "type": "string" }),
            Kind::Number => json!({ "type": "number" }),
            Kind::Integer => json!({ "type": "integer" }),
            Kind::Boolean => json!({ "type": "boolean" }),
            Kind::Record(record) => json!({ "type": "record", "record": record }),
            Kind::Records(record) => json!({ "type": "array", "items": record }),
            Kind::Integers => json!({ "type": "array", "items": "integer" }),
        };
        let object = description
            .as_object_mut()
            .expect("kinds describe themselves as objects");
        if let Some(limit) = self.limit {
            object.insert("limit".into(), json!(limit));
        }
        if self.characters {
            object.insert("limitIn".into(), json!("characters"));
        }
        if self.non_negative {
            object.insert("minimum".into(), json!(0));
        }
        if self.nullable {
            object.insert("nullable".into(), json!(true));
        }
        if let Some(values) = self.one_of {
            object.insert("values".into(), json!(values));
        }
        description
    }
}

struct Record {
    name: &'static str,
    fields: &'static [Field],
}

struct Message {
    name: &'static str,
    purpose: &'static str,
    fields: &'static [Field],
}

/// The computed styles a pick carries (D15's list plus D45's properties, without the width and
/// height D58 took out of the panel; D15 keeps them), named as `CSSStyleDeclaration` properties.
const COMPUTED_STYLES: &[Field] = &[
    Field::new("fontFamily", Kind::String).limited("maximumStyleValueBytes"),
    Field::new("fontSize", Kind::String).limited("maximumStyleValueBytes"),
    Field::new("fontWeight", Kind::String).limited("maximumStyleValueBytes"),
    Field::new("lineHeight", Kind::String).limited("maximumStyleValueBytes"),
    Field::new("color", Kind::String).limited("maximumStyleValueBytes"),
    Field::new("backgroundColor", Kind::String).limited("maximumStyleValueBytes"),
    Field::new("display", Kind::String).limited("maximumStyleValueBytes"),
    Field::new("width", Kind::String).limited("maximumStyleValueBytes"),
    Field::new("height", Kind::String).limited("maximumStyleValueBytes"),
    Field::new("margin", Kind::String).limited("maximumStyleValueBytes"),
    Field::new("padding", Kind::String).limited("maximumStyleValueBytes"),
    Field::new("gap", Kind::String).limited("maximumStyleValueBytes"),
    Field::new("borderRadius", Kind::String).limited("maximumStyleValueBytes"),
];

/// A box in the frame's viewport, in CSS pixels (`getBoundingClientRect`).
const BOUNDS: &[Field] = &[
    Field::new("x", Kind::Number).limited("maximumGeometryMagnitude"),
    Field::new("y", Kind::Number).limited("maximumGeometryMagnitude"),
    Field::new("width", Kind::Number)
        .limited("maximumGeometryMagnitude")
        .non_negative(),
    Field::new("height", Kind::Number)
        .limited("maximumGeometryMagnitude")
        .non_negative(),
];

const RECORDS: &[Record] = &[
    Record {
        name: "blockedRequest",
        fields: &[
            Field::new("kind", Kind::String)
                .limited("maximumDirectiveBytes")
                .one_of(BLOCKED_KINDS),
            Field::new("url", Kind::String).limited("maximumUrlBytes"),
            Field::new("directive", Kind::String).limited("maximumDirectiveBytes"),
        ],
    },
    Record {
        name: "bounds",
        fields: BOUNDS,
    },
    Record {
        name: "component",
        fields: &[
            Field::offset("offset"),
            Field::new("reason", Kind::String)
                .limited("maximumNameBytes")
                .one_of(PLACE_REASONS),
            Field::new("tag", Kind::String).limited("maximumTagBytes"),
            Field::new("role", Kind::String).limited("maximumRoleBytes"),
            Field::new("name", Kind::String).characters("maximumExcerptCharacters"),
            Field::new("children", Kind::Integer)
                .limited("maximumChildren")
                .non_negative(),
            Field::new("bounds", Kind::Record("bounds")),
            Field::new("item", Kind::Integer)
                .limited("maximumChildren")
                .non_negative()
                .nullable(),
            Field::new("cell", Kind::Record("cell")).nullable(),
        ],
    },
    Record {
        name: "cell",
        fields: &[
            Field::new("row", Kind::Integer)
                .limited("maximumChildren")
                .non_negative(),
            Field::new("column", Kind::Integer)
                .limited("maximumChildren")
                .non_negative(),
            Field::new("rowHeader", Kind::String).characters("maximumExcerptCharacters"),
            Field::new("columnHeader", Kind::String).characters("maximumExcerptCharacters"),
        ],
    },
    Record {
        name: "pathStep",
        fields: &[
            Field::new("tag", Kind::String).limited("maximumTagBytes"),
            Field::new("id", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("classes", Kind::String).limited("maximumClassesBytes"),
        ],
    },
    Record {
        name: "computedStyles",
        fields: COMPUTED_STYLES,
    },
    Record {
        name: "placeBounds",
        fields: &[
            Field::offset("offset"),
            Field::new("bounds", Kind::Record("bounds")).nullable(),
            Field::new("visible", Kind::Boolean),
            Field::new("styles", Kind::Record("computedStyles")).nullable(),
        ],
    },
    Record {
        name: "stepBounds",
        fields: &[
            Field::new("step", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("bounds", Kind::Record("bounds")).nullable(),
        ],
    },
    Record {
        name: "stepSelector",
        fields: &[
            Field::new("step", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("selector", Kind::String).limited("maximumSelectorBytes"),
        ],
    },
    Record {
        name: "stylePreview",
        fields: &[
            Field::offset("offset"),
            Field::new("property", Kind::String)
                .limited("maximumNameBytes")
                .one_of(STYLE_PROPERTIES),
            Field::new("value", Kind::String).limited("maximumStyleValueBytes"),
        ],
    },
    Record {
        name: "tweak",
        fields: &[
            Field::new("name", Kind::String).limited("maximumTokenNameBytes"),
            Field::new("value", Kind::String).limited("maximumStyleValueBytes"),
        ],
    },
];

const MESSAGES: &[Message] = &[
    Message {
        name: "ready",
        purpose: "The design loaded in its view: the view id the probe was served for, the document's size in CSS pixels, and whether its fonts finished loading. Sent again when the fonts finish.",
        fields: &[
            Field::new("viewID", Kind::String).limited("viewIDLength"),
            Field::new("width", Kind::Number)
                .limited("maximumGeometryMagnitude")
                .non_negative(),
            Field::new("height", Kind::Number)
                .limited("maximumGeometryMagnitude")
                .non_negative(),
            Field::new("fontsReady", Kind::Boolean),
        ],
    },
    Message {
        name: "blocked",
        purpose: "Loads the frame's content security policy refused (securitypolicyviolation), in the order they happened. The host adds them to the view's blocked list.",
        fields: &[
            Field::new("entries", Kind::Records("blockedRequest")).limited("maximumBlockedEntries")
        ],
    },
    Message {
        name: "key",
        purpose: "A key the frame does not keep: Esc, F6, F11, a Ctrl or Cmd shortcut, or a tool key while a tool is active. Keys that write are dropped by the host (D50).",
        fields: &[
            Field::new("key", Kind::String).limited("maximumKeyBytes"),
            Field::new("code", Kind::String).limited("maximumKeyBytes"),
            Field::new("shift", Kind::Boolean),
            Field::new("alt", Kind::Boolean),
            Field::new("control", Kind::Boolean),
            Field::new("meta", Kind::Boolean),
        ],
    },
    Message {
        name: "link",
        purpose: "A link the probe kept from navigating the frame: a design path on the design origin (with its fragment), or any other URL. The host decides what it opens.",
        fields: &[
            Field::new("url", Kind::String).limited("maximumUrlBytes"),
            Field::new("kind", Kind::String)
                .limited("maximumNameBytes")
                .one_of(LINK_KINDS),
        ],
    },
    Message {
        name: "hover",
        purpose: "With Select, the element under the pointer changed or moved: the offset of its place (itself or its nearest ancestor with a place of its own) and that place's box, with the element's nearest component (null without one), or all null over nothing (the document's background).",
        fields: &[
            Field::offset("offset").nullable(),
            Field::new("bounds", Kind::Record("bounds")).nullable(),
            Field::new("component", Kind::Record("component")).nullable(),
        ],
    },
    Message {
        name: "pick",
        purpose: "With Select, a click on an element: the offset of its place and why it is placed there, the clicked element's own path from the root (the last step is the element) and text excerpt, its whole text when it has no child elements (null otherwise, or when longer than the limit), the place's box, the clicked element's computed styles, accessible role and name (computed from markup), its nearest component (the closest ancestor-or-self that is a table, form, list, landmark, widget role or repeated structure and covers at most 60% of the viewport, with the element's row and column or position in it; null without one), whether Shift was held, and whether the click is the second of a double-click (which opens the text field).",
        fields: &[
            Field::offset("offset"),
            Field::new("reason", Kind::String)
                .limited("maximumNameBytes")
                .one_of(PLACE_REASONS),
            Field::new("path", Kind::Records("pathStep")).limited("maximumPathSteps"),
            Field::new("text", Kind::String).characters("maximumExcerptCharacters"),
            Field::new("content", Kind::String)
                .characters("maximumContentCharacters")
                .nullable(),
            Field::new("bounds", Kind::Record("bounds")),
            Field::new("styles", Kind::Record("computedStyles")),
            Field::new("role", Kind::String).limited("maximumRoleBytes"),
            Field::new("name", Kind::String).characters("maximumExcerptCharacters"),
            Field::new("component", Kind::Record("component")).nullable(),
            Field::new("shift", Kind::Boolean),
            Field::new("double", Kind::Boolean),
        ],
    },
    Message {
        name: "drag",
        purpose: "With Select, the person pressed and moved at least 4 CSS pixels: the rectangle from the press to the pointer, inside the viewport, in CSS pixels, at most once per animation frame while dragging (done false) and once when released (done true, with whether Shift was held). A drag the browser cancelled, or whose release the frame never saw, ends with done and cancelled true (the rectangle all zero). The click that ends a drag picks nothing; the host draws the rectangle, keeps the released one as an area and forgets a cancelled one.",
        fields: &[
            Field::new("x", Kind::Number)
                .limited("maximumGeometryMagnitude")
                .non_negative(),
            Field::new("y", Kind::Number)
                .limited("maximumGeometryMagnitude")
                .non_negative(),
            Field::new("width", Kind::Number)
                .limited("maximumGeometryMagnitude")
                .non_negative(),
            Field::new("height", Kind::Number)
                .limited("maximumGeometryMagnitude")
                .non_negative(),
            Field::new("done", Kind::Boolean),
            Field::new("cancelled", Kind::Boolean),
            Field::new("shift", Kind::Boolean),
        ],
    },
    Message {
        name: "clear",
        purpose: "With Select, a click on empty space (the document's background, or an element with no place): the host clears the selection unless Shift was held.",
        fields: &[Field::new("shift", Kind::Boolean)],
    },
    Message {
        name: "boxes",
        purpose: "The boxes of the places the host set (setPlaces), by their offsets, after a resize, scroll or change of the document, or when measured. bounds is null when no element carries the offset; visible is false when it is not drawn (hidden or empty); styles are the element's computed styles now (null without an element), which the properties panel shows.",
        fields: &[Field::new("places", Kind::Records("placeBounds")).limited("maximumPlaces")],
    },
    Message {
        name: "scroll",
        purpose: "The document's scroll position changed, in CSS pixels (review scroll sync, REQ-186.1). Reported only after the host's first scrollTo, at most once per animation frame, and not for the position a scrollTo itself set.",
        fields: &[
            Field::new("x", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("y", Kind::Number).limited("maximumGeometryMagnitude"),
        ],
    },
    Message {
        name: "stepBoxes",
        purpose: "The boxes of the elements the steps the host set (setSteps) start from, by step, after the steps were set, a resize, scroll or change of the document, or when measured. bounds is null when the selector matches no element (or is not a valid selector); the host then draws the step from the screen's side, marked start element not found.",
        fields: &[Field::new("steps", Kind::Records("stepBounds")).limited("maximumSteps")],
    },
    Message {
        name: "stepClicked",
        purpose: "In Play, a click on an element that matches the selector of a step the host set (setSteps), or inside it: the step's id. The host shows the step's target screen only when the step leaves the screen it shows.",
        fields: &[Field::new("step", Kind::String).limited("maximumIdentifierBytes")],
    },
    Message {
        name: "missed",
        purpose: "In Play, a click on nothing that starts a step: the host briefly outlines the elements that do.",
        fields: &[],
    },
];

/// What the host posts into a design frame, in the same envelope. The probe acts only on
/// messages whose source is its parent window.
const HOST_MESSAGES: &[Message] = &[
    Message {
        name: "setTool",
        purpose: "The tool the design bar holds. With a tool other than none the design's own handlers do not receive the clicks and keys the tool uses; select reports hover, pick and clear; play reports stepClicked and missed.",
        fields: &[Field::new("tool", Kind::String)
            .limited("maximumNameBytes")
            .one_of(TOOLS)],
    },
    Message {
        name: "setPlaces",
        purpose: "The offsets whose boxes the probe reports in boxes (numbers and outlines are drawn by the host); an empty list stops the reports.",
        fields: &[Field::new("offsets", Kind::Integers).limited("maximumPlaces")],
    },
    Message {
        name: "selectRelative",
        purpose: "The selection moved to the parent or first child of the element at offset (`[` and `]`): the probe answers with a pick of that element, which the host checks like any pick, or with nothing when there is none.",
        fields: &[
            Field::offset("offset"),
            Field::new("direction", Kind::String)
                .limited("maximumNameBytes")
                .one_of(RELATIVES),
        ],
    },
    Message {
        name: "select",
        purpose: "After an own change reloaded the design, the selection is restored on the element at offset: the probe answers with a pick of the one element that carries it (shift and double false), which the host checks like any pick, or with nothing.",
        fields: &[Field::offset("offset")],
    },
    Message {
        name: "measure",
        purpose: "Report ready and boxes now.",
        fields: &[],
    },
    Message {
        name: "preview",
        purpose: "While a value of the properties panel is being changed, show it on the elements at the offsets as an inline style, replacing the previous preview; nothing is written.",
        fields: &[Field::new("previews", Kind::Records("stylePreview")).limited("maximumPlaces")],
    },
    Message {
        name: "applyTweaks",
        purpose: "While a token of Tweaks is being changed, show the values on the root element, replacing the previous tweak preview; nothing is written.",
        fields: &[Field::new("tweaks", Kind::Records("tweak")).limited("maximumTweaks")],
    },
    Message {
        name: "revertPreviews",
        purpose: "Remove every previewed style and tweak, restoring the inline styles the design had.",
        fields: &[],
    },
    Message {
        name: "scrollTo",
        purpose: "Scroll the document to x, y in CSS pixels at once (the other side of a rendered review scrolled); from then on the probe reports scroll.",
        fields: &[
            Field::new("x", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("y", Kind::Number).limited("maximumGeometryMagnitude"),
        ],
    },
    Message {
        name: "setSteps",
        purpose: "The steps of a canvas that start from this screen, each with the CSS selector of its start element (peerspec.from); the probe answers with stepBoxes and reports them again when the layout changes. An empty list stops the reports.",
        fields: &[Field::new("steps", Kind::Records("stepSelector")).limited("maximumSteps")],
    },
];

fn fields_object(fields: &[Field]) -> Value {
    Value::Object(
        fields
            .iter()
            .map(|field| (field.name.to_owned(), field.describe()))
            .collect(),
    )
}

/// The checked-in `renderer/design/protocol.json`: pretty-printed JSON with sorted keys and a
/// final newline.
pub fn document() -> String {
    let limits: Map<_, _> = LIMITS
        .iter()
        .map(|(name, value)| ((*name).to_owned(), json!(value)))
        .collect();
    let records: Map<_, _> = RECORDS
        .iter()
        .map(|record| (record.name.to_owned(), fields_object(record.fields)))
        .collect();
    let describe = |messages: &[Message]| -> Map<_, _> {
        messages
            .iter()
            .map(|message| {
                (
                    message.name.to_owned(),
                    json!({ "purpose": message.purpose, "fields": fields_object(message.fields) }),
                )
            })
            .collect()
    };
    let messages = describe(MESSAGES);
    let host_messages = describe(HOST_MESSAGES);
    let document = json!({
        "protocolVersion": PROTOCOL_VERSION,
        "frame": {
            "versionKey": FRAME_VERSION_KEY,
            "toHost": {
                MESSAGE_KIND: {
                    "purpose": "A design-frame message (`messages`) and its payload.",
                    "fields": {
                        "name": { "type": "string", "limit": "maximumNameBytes" },
                        "payload": { "type": "record" },
                    },
                },
            },
        },
        "probe": {
            "path": PROBE_PATH,
            "offsetAttribute": crate::design::source_map::SERVED_OFFSET_ATTRIBUTE,
        },
        "keys": { "tool": TOOL_KEYS },
        "impliedTags": IMPLIED_TAGS,
        "limits": limits,
        "records": records,
        "messages": messages,
        "hostMessages": host_messages,
    });
    let mut text = serde_json::to_string_pretty(&document)
        .expect("a document built from constants always serializes");
    text.push('\n');
    text
}

/// What the host makes of one envelope a design frame posted (REQ-189.1).
///
/// Produced by [`crate::Workbench::check_design_message`]. Every variant is view state only: no
/// message starts a capture, a request, a navigation of the app, a file access or a write.
/// [`DesignMessage::Dropped`] and [`DesignMessage::Rejected`] name their reason, which the
/// interface may report on the console but never acts on.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DesignMessage {
    /// The design loaded; its document size in CSS pixels.
    Ready {
        width: f64,
        height: f64,
        fonts_ready: bool,
    },
    /// Policy refusals were added to the view's blocked list: how many the list now holds (at
    /// most 50) and how many were counted in all.
    Blocked { listed: u32, count: u32 },
    /// A forwarded key the interface may treat as pressed in the app; never a key that writes.
    Key {
        key: String,
        code: String,
        shift: bool,
        alt: bool,
        control: bool,
        meta: bool,
    },
    /// A link click, resolved against the view.
    Link { link: DesignLink },
    /// With Select or Point, the place under the pointer (a start tag of the revision) and its
    /// box with its nearest component (whose offset is a start tag too), or nothing under the
    /// pointer.
    Hover {
        offset: Option<u32>,
        bounds: Option<DesignBounds>,
        component: Option<DesignPlaceComponent>,
    },
    /// With Select, a click on an element (REQ-179.1, .4, .5).
    Pick { pick: Box<DesignPick> },
    /// With Select, a click on empty space: clear the selection unless `shift`.
    Clear { shift: bool },
    /// With Select, an area being drawn by dragging (`done` false) or drawn (`done` true, with
    /// whether Shift was held), in the viewport's CSS pixels; `cancelled` (with `done`) ends a
    /// drag without an area. Accepted only while a tool is active.
    Drag {
        area: DesignBounds,
        done: bool,
        cancelled: bool,
        shift: bool,
    },
    /// The boxes of the places the host set, each offset a start tag of the revision.
    Boxes { places: Vec<PlaceBounds> },
    /// The document scrolled to `x`, `y` (CSS pixels); a rendered review scrolls the other side
    /// with it.
    Scroll { x: f64, y: f64 },
    /// Where the start elements of the steps the host set are, by step (REQ-232.1).
    StepBoxes { steps: Vec<StepBounds> },
    /// In Play, a click on the start element of step `step` (REQ-233.2). The id is the frame's
    /// word: the interface follows it only when it names a step leaving the screen it shows.
    StepClicked { step: String },
    /// In Play, a click on nothing that starts a step: outline the elements that do (REQ-233.2).
    Missed {},
    /// A well-formed message the host never acts on: a key that writes (D50).
    Dropped { name: String, reason: String },
    /// The envelope breaks the protocol; `name` is the message name when known.
    Rejected {
        name: Option<String>,
        reason: String,
    },
}

/// Where a clicked link in a design points (REQ-173.6).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DesignLink {
    /// A fragment of the design itself, without its `#`.
    Fragment { fragment: String },
    /// Another design of the same specification, by its specification-relative path, with the
    /// fragment (state) it names. The interface opens it in the reader.
    Design {
        relative_path: String,
        fragment: Option<String>,
    },
    /// A web page (`http` or `https`) that the external-link check accepted: shown with Open in
    /// browser.
    External { url: String },
    /// Anything else (another file of the project, another scheme): its target is shown, nothing
    /// opens.
    NotOpenable { url: String },
}

/// A box in the frame's viewport, in CSS pixels; the interface scales it by the frame's zoom.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DesignBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Why a picked element's place is where it is (REQ-179.4, D22); also why a component's place
/// is where it is ([`DesignPlaceComponent`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum PlaceReason {
    /// The clicked element's own start tag.
    Own,
    /// The nearest ancestor with a place: the clicked element was created or cloned by script
    /// (no `data-ps-at`, or one that several elements carry).
    ScriptMade,
    /// The nearest ancestor with a place: the browser implied the clicked element (`html`,
    /// `head`, `body` or `tbody` written nowhere in the file).
    BrowserAdded,
}

/// One step of a picked element's own path from the root: its tag, `id` and classes as the
/// frame reported them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PathStep {
    pub tag: String,
    pub id: Option<String>,
    pub classes: Vec<String>,
}

/// The clicked element's computed styles (D15 with D45's properties), as the frame computed them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ComputedStyles {
    pub font_family: String,
    pub font_size: String,
    pub font_weight: String,
    pub line_height: String,
    pub color: String,
    pub background_color: String,
    pub display: String,
    pub width: String,
    pub height: String,
    pub margin: String,
    pub padding: String,
    pub gap: String,
    pub border_radius: String,
}

/// A checked pick: the place (checked against the revision, with what the source says about it)
/// and the clicked element as the frame described it. Everything but `offset`, `tag` and
/// `text_only` comes from the frame and may be wrong in a hostile design (design §6, D50); it is
/// shown and sent as reported, never used to decide a write.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DesignPick {
    /// The start tag of the place in the revision on screen.
    pub offset: u32,
    /// The place's tag name in the source (lowercase).
    pub tag: String,
    pub reason: PlaceReason,
    /// The place holds only text in the source (no child elements, not raw text such as
    /// `script`, `style`, `title` or `textarea`), so its text can be edited in place (REQ-180.1).
    pub text_only: bool,
    /// From the root; the last step is the clicked element.
    pub path: Vec<PathStep>,
    /// The clicked element's text, whitespace collapsed, at most 200 characters.
    pub text: String,
    /// The clicked element's whole text as the frame decoded it, when it has no child elements
    /// and at most 10 000 characters; the text field over the element starts from it.
    pub content: Option<String>,
    /// The place's box.
    pub bounds: DesignBounds,
    pub styles: ComputedStyles,
    /// The accessible role computed from markup; empty for none.
    pub role: String,
    /// The accessible name computed from markup, at most 200 characters.
    pub name: String,
    /// The clicked element's nearest component; its offset is a start tag of the revision.
    pub component: Option<DesignPlaceComponent>,
    pub shift: bool,
    /// The click is the second of a double-click: the text field opens (REQ-180.1).
    pub double: bool,
}

/// The box of one place the host set (`setPlaces`), by its offset.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PlaceBounds {
    pub offset: u32,
    /// `None` when no element in the document carries the offset.
    pub bounds: Option<DesignBounds>,
    /// False when the element is not drawn at this size (hidden or empty), REQ-179.3.
    pub visible: bool,
    /// The element's computed styles now, which the properties panel shows (REQ-180.2); `None`
    /// when no element carries the offset. Reported by the frame, never used to decide a write.
    pub styles: Option<ComputedStyles>,
}

/// The box of the element one step starts from, as the frame measured it (`stepBoxes`).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct StepBounds {
    /// The step id the host set it with.
    pub step: String,
    /// `None` when the selector matches no element: the step starts from the node's side
    /// ("start element not found").
    pub bounds: Option<DesignBounds>,
}

/// A pick as the frame reported it, before the view checks its offset.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ReportedPick {
    pub(crate) offset: u32,
    pub(crate) reason: PlaceReason,
    pub(crate) path: Vec<PathStep>,
    pub(crate) text: String,
    pub(crate) content: Option<String>,
    pub(crate) bounds: DesignBounds,
    pub(crate) styles: ComputedStyles,
    pub(crate) role: String,
    pub(crate) name: String,
    pub(crate) component: Option<DesignPlaceComponent>,
    pub(crate) shift: bool,
    pub(crate) double: bool,
}

impl ReportedPick {
    /// The checked pick for a place whose source tag is `tag`, refused with a reason when the
    /// place reason does not fit: an own place must have the clicked element's tag, and a
    /// browser-added element must be one the browser implies.
    pub(crate) fn checked(self, tag: &str, text_only: bool) -> Result<DesignPick, String> {
        let clicked = self
            .path
            .last()
            .map(|step| step.tag.as_str())
            .unwrap_or_default();
        match self.reason {
            PlaceReason::Own if !clicked.eq_ignore_ascii_case(tag) => {
                return Err(format!(
                    "it names its own place, but the clicked {clicked} is not the {tag} at that offset"
                ));
            }
            PlaceReason::BrowserAdded
                if !IMPLIED_TAGS
                    .iter()
                    .any(|implied| clicked.eq_ignore_ascii_case(implied)) =>
            {
                return Err(format!("a browser does not add {clicked} elements"));
            }
            _ => {}
        }
        Ok(DesignPick {
            offset: self.offset,
            tag: tag.to_owned(),
            reason: self.reason,
            text_only,
            path: self.path,
            text: self.text,
            content: self.content,
            bounds: self.bounds,
            styles: self.styles,
            role: self.role,
            name: self.name,
            component: self.component,
            shift: self.shift,
            double: self.double,
        })
    }
}

/// A key press as the frame reported it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct KeyPress {
    pub(crate) key: String,
    pub(crate) code: String,
    pub(crate) shift: bool,
    pub(crate) alt: bool,
    pub(crate) control: bool,
    pub(crate) meta: bool,
}

/// One `blocked` entry as the frame reported it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReportedBlock {
    pub(crate) kind: String,
    pub(crate) url: String,
    pub(crate) directive: String,
}

/// An envelope that passed the data checks, before the view resolves it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum FrameMessage {
    Ready {
        view_id: String,
        width: f64,
        height: f64,
        fonts_ready: bool,
    },
    Blocked(Vec<ReportedBlock>),
    Key(KeyPress),
    /// A link of kind `fragment` (the URL is `#…`), `design` (a path on the design origin) or
    /// `other`.
    Link {
        url: String,
        kind: String,
    },
    Hover {
        offset: Option<u32>,
        bounds: Option<DesignBounds>,
        component: Option<DesignPlaceComponent>,
    },
    Pick(Box<ReportedPick>),
    Clear {
        shift: bool,
    },
    Drag {
        area: DesignBounds,
        done: bool,
        cancelled: bool,
        shift: bool,
    },
    Boxes(Vec<PlaceBounds>),
    Scroll {
        x: f64,
        y: f64,
    },
    StepBoxes(Vec<StepBounds>),
    StepClicked(String),
    Missed,
    /// A message the host refuses to act on, with its name and reason.
    Dropped {
        name: String,
        reason: String,
    },
    Rejected {
        name: Option<String>,
        reason: String,
    },
}

fn rejected(name: Option<&str>, reason: impl Into<String>) -> FrameMessage {
    FrameMessage::Rejected {
        name: name.map(str::to_owned),
        reason: reason.into(),
    }
}

/// Validates an envelope a design frame posted as data: the protocol version, the envelope, the
/// message name, its payload's fields, types and limits, and for a key whether it may be
/// forwarded at all. `tool_active` is the interface's own state (never the frame's): tool keys,
/// `stepClicked` and `missed` pass only while it holds a tool. Unknown and missing fields are rejected.
pub(crate) fn parse_frame_message(envelope: &Value, tool_active: bool) -> FrameMessage {
    let Some(object) = envelope.as_object() else {
        return rejected(None, "it is not an object");
    };
    if object.get(FRAME_VERSION_KEY) != Some(&json!(PROTOCOL_VERSION)) {
        return rejected(
            None,
            format!("it does not carry {FRAME_VERSION_KEY} {PROTOCOL_VERSION}"),
        );
    }
    if object.get("kind").and_then(Value::as_str) != Some(MESSAGE_KIND) {
        return rejected(None, format!("its kind is not {MESSAGE_KIND:?}"));
    }
    if let Some(unknown) = object
        .keys()
        .find(|key| ![FRAME_VERSION_KEY, "kind", "name", "payload"].contains(&key.as_str()))
    {
        return rejected(None, unknown_field_reason(unknown));
    }
    let Some(name) = object.get("name").and_then(Value::as_str) else {
        return rejected(None, "it has no name");
    };
    if name.len() as u64 > MAXIMUM_NAME_BYTES {
        return rejected(None, "its name is too long");
    }
    let Some(message) = MESSAGES.iter().find(|message| message.name == name) else {
        return rejected(Some(name), "it is not defined in the design protocol");
    };
    let Some(payload) = object.get("payload").and_then(Value::as_object) else {
        return rejected(Some(name), "its payload is not an object");
    };
    if let Err(reason) = check_fields(payload, message.fields) {
        return rejected(Some(name), reason);
    }
    let text = |field: &str| payload[field].as_str().unwrap_or_default().to_owned();
    let flag = |field: &str| payload[field].as_bool().unwrap_or_default();
    let number = |field: &str| payload[field].as_f64().unwrap_or_default();
    match name {
        "ready" => FrameMessage::Ready {
            view_id: text("viewID"),
            width: number("width"),
            height: number("height"),
            fonts_ready: flag("fontsReady"),
        },
        "blocked" => FrameMessage::Blocked(
            payload["entries"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|entry| ReportedBlock {
                    kind: entry["kind"].as_str().unwrap_or_default().to_owned(),
                    url: entry["url"].as_str().unwrap_or_default().to_owned(),
                    directive: entry["directive"].as_str().unwrap_or_default().to_owned(),
                })
                .collect(),
        ),
        "key" => classify_key(
            KeyPress {
                key: text("key"),
                code: text("code"),
                shift: flag("shift"),
                alt: flag("alt"),
                control: flag("control"),
                meta: flag("meta"),
            },
            tool_active,
        ),
        "link" => FrameMessage::Link {
            url: text("url"),
            kind: text("kind"),
        },
        "hover" => {
            let offset = whole_number(&payload["offset"]).map(offset_of);
            let bounds = bounds_of(&payload["bounds"]);
            if offset.is_some() != bounds.is_some() {
                return rejected(
                    Some(name),
                    "offset and bounds are not both given or both null",
                );
            }
            let component = match component_of(&payload["component"]) {
                Ok(component) => component,
                Err(reason) => return rejected(Some(name), reason),
            };
            if offset.is_none() && component.is_some() {
                return rejected(Some(name), "a component is given without an element");
            }
            FrameMessage::Hover {
                offset,
                bounds,
                component,
            }
        }
        "pick" => {
            let role = text("role");
            if !is_role_name(&role) {
                return rejected(Some(name), "role is not a role name");
            }
            let component = match component_of(&payload["component"]) {
                Ok(component) => component,
                Err(reason) => return rejected(Some(name), reason),
            };
            let path: Vec<PathStep> = records(payload, "path").map(path_step_of).collect();
            if path.is_empty() {
                return rejected(Some(name), "path has no steps");
            }
            let reason = place_reason_of(&payload["reason"]);
            FrameMessage::Pick(Box::new(ReportedPick {
                offset: offset_of(whole_number(&payload["offset"]).unwrap_or_default()),
                reason,
                path,
                text: text("text"),
                content: payload["content"].as_str().map(str::to_owned),
                bounds: bounds_of(&payload["bounds"]).unwrap_or(ZERO_BOUNDS),
                styles: styles_of(&payload["styles"]),
                role,
                name: text("name"),
                component,
                shift: flag("shift"),
                double: flag("double"),
            }))
        }
        "clear" => FrameMessage::Clear {
            shift: flag("shift"),
        },
        "boxes" => FrameMessage::Boxes(
            records(payload, "places")
                .map(|entry| PlaceBounds {
                    offset: offset_of(whole_number(&entry["offset"]).unwrap_or_default()),
                    bounds: bounds_of(&entry["bounds"]),
                    visible: entry["visible"].as_bool().unwrap_or_default(),
                    styles: entry["styles"]
                        .is_object()
                        .then(|| styles_of(&entry["styles"])),
                })
                .collect(),
        ),
        "scroll" => FrameMessage::Scroll {
            x: number("x"),
            y: number("y"),
        },
        "stepBoxes" => FrameMessage::StepBoxes(
            records(payload, "steps")
                .map(|entry| StepBounds {
                    step: entry["step"].as_str().unwrap_or_default().to_owned(),
                    bounds: bounds_of(&entry["bounds"]),
                })
                .collect(),
        ),
        "drag" if !tool_active => rejected(Some(name), "it is sent only while a tool is active"),
        "drag" => FrameMessage::Drag {
            area: DesignBounds {
                x: number("x"),
                y: number("y"),
                width: number("width"),
                height: number("height"),
            },
            done: flag("done"),
            cancelled: flag("cancelled"),
            shift: flag("shift"),
        },
        "stepClicked" | "missed" if !tool_active => {
            rejected(Some(name), "it is sent only while a tool is active")
        }
        "stepClicked" => FrameMessage::StepClicked(text("step")),
        "missed" => FrameMessage::Missed,
        // Every message of `MESSAGES` is parsed above.
        _ => rejected(Some(name), "it is not defined in the design protocol"),
    }
}

// The readers below run after `check_fields` accepted the payload, so every field they read is
// present with its type and within its limit; their fallbacks are never taken.

const ZERO_BOUNDS: DesignBounds = DesignBounds {
    x: 0.0,
    y: 0.0,
    width: 0.0,
    height: 0.0,
};

/// A JSON number that is a non-negative whole number, however it is spelled (`12`, `12.0`).
fn whole_number(value: &Value) -> Option<u64> {
    value
        .as_f64()
        .filter(|number| number.is_finite() && number.fract() == 0.0 && *number >= 0.0)
        .map(|number| number as u64)
}

/// An offset within the text limit, which fits `u32`.
fn offset_of(offset: u64) -> u32 {
    u32::try_from(offset).unwrap_or(u32::MAX)
}

fn bounds_of(value: &Value) -> Option<DesignBounds> {
    let number = |field: &str| value[field].as_f64().unwrap_or_default();
    value.is_object().then(|| DesignBounds {
        x: number("x"),
        y: number("y"),
        width: number("width"),
        height: number("height"),
    })
}

/// Whether `role` is spelled as a role name: lowercase letters and hyphens.
fn is_role_name(role: &str) -> bool {
    role.bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte == b'-')
}

fn place_reason_of(value: &Value) -> PlaceReason {
    match value.as_str() {
        Some("own") => PlaceReason::Own,
        Some("scriptMade") => PlaceReason::ScriptMade,
        _ => PlaceReason::BrowserAdded,
    }
}

/// A reported component (a `component` record or null); refused when its role is not a role name.
/// `check_fields` accepted the record, so a missing or mistyped field is refused, never defaulted.
fn component_of(value: &Value) -> Result<Option<DesignPlaceComponent>, &'static str> {
    if value.is_null() {
        return Ok(None);
    }
    let text = |value: &Value| value.as_str().map(str::to_owned);
    let count = |value: &Value| whole_number(value).and_then(|number| u32::try_from(number).ok());
    let malformed = "the component record is malformed";
    let role = text(&value["role"]).ok_or(malformed)?;
    if !is_role_name(&role) {
        return Err("the component's role is not a role name");
    }
    let bounds = bounds_of(&value["bounds"]).ok_or(malformed)?;
    let item = &value["item"];
    let cell = &value["cell"];
    Ok(Some(DesignPlaceComponent {
        offset: whole_number(&value["offset"]).ok_or(malformed)?,
        reason: place_reason_of(&value["reason"]),
        tag: text(&value["tag"]).ok_or(malformed)?,
        role,
        name: text(&value["name"]).ok_or(malformed)?,
        children: count(&value["children"]).ok_or(malformed)?,
        bounds: DesignPlaceBox {
            x: bounds.x,
            y: bounds.y,
            width: bounds.width,
            height: bounds.height,
        },
        item: if item.is_null() {
            None
        } else {
            Some(count(item).ok_or(malformed)?)
        },
        cell: if cell.is_null() {
            None
        } else {
            Some(DesignPlaceCell {
                row: count(&cell["row"]).ok_or(malformed)?,
                column: count(&cell["column"]).ok_or(malformed)?,
                row_header: text(&cell["rowHeader"]).ok_or(malformed)?,
                column_header: text(&cell["columnHeader"]).ok_or(malformed)?,
            })
        },
    }))
}

fn records<'a>(payload: &'a Map<String, Value>, field: &str) -> impl Iterator<Item = &'a Value> {
    payload[field].as_array().into_iter().flatten()
}

fn path_step_of(step: &Value) -> PathStep {
    let text = |field: &str| step[field].as_str().unwrap_or_default();
    PathStep {
        tag: text("tag").to_owned(),
        id: Some(text("id"))
            .filter(|id| !id.is_empty())
            .map(str::to_owned),
        classes: text("classes")
            .split_ascii_whitespace()
            .map(str::to_owned)
            .collect(),
    }
}

fn styles_of(styles: &Value) -> ComputedStyles {
    let text = |field: &str| styles[field].as_str().unwrap_or_default().to_owned();
    ComputedStyles {
        font_family: text("fontFamily"),
        font_size: text("fontSize"),
        font_weight: text("fontWeight"),
        line_height: text("lineHeight"),
        color: text("color"),
        background_color: text("backgroundColor"),
        display: text("display"),
        width: text("width"),
        height: text("height"),
        margin: text("margin"),
        padding: text("padding"),
        gap: text("gap"),
        border_radius: text("borderRadius"),
    }
}

/// Whether `key` may reach the app (design §6, D50). A key that writes is dropped whatever its
/// other modifiers. Otherwise only what the probe forwards passes (an allow-list): Esc and F11
/// without modifiers, F6 without Ctrl, Cmd or Alt, a single-character Ctrl or Cmd shortcut other
/// than the editing keys the frame keeps (select all, copy, paste, cut, undo, redo; with Shift or
/// Alt they pass), and the unmodified tool keys while a tool is active. Anything else is rejected.
fn classify_key(key: KeyPress, tool_active: bool) -> FrameMessage {
    let primary = key.control || key.meta;
    let letter = key.key.to_ascii_lowercase();
    let writes = matches!(key.key.as_str(), "Delete" | "Backspace")
        || (primary && matches!(letter.as_str(), "d" | "z" | "y"))
        || (key.alt && matches!(key.key.as_str(), "ArrowUp" | "ArrowDown"));
    if writes {
        return FrameMessage::Dropped {
            name: "key".into(),
            reason: format!(
                "{} changes files and acts only with the keyboard focus in the app",
                key.key
            ),
        };
    }
    if primary && DIALOG_SHORTCUTS.contains(&(key.shift, letter.as_str())) {
        return FrameMessage::Dropped {
            name: "key".into(),
            reason: format!(
                "{} quits or opens a dialog and acts only with the keyboard focus in the app",
                key.key
            ),
        };
    }
    let unmodified = !key.shift && !key.alt && !primary;
    // `KeyboardEvent.key.length` counts UTF-16 units, as the probe checks it.
    let single_character = key.key.encode_utf16().count() == 1;
    let forwarded = match key.key.as_str() {
        "Escape" | "F11" => unmodified,
        "F6" => !key.alt && !primary,
        _ if primary => {
            single_character
                && (key.shift || key.alt || !FRAME_EDITING_KEYS.contains(&letter.as_str()))
        }
        tool if TOOL_KEYS.contains(&tool) && unmodified => {
            if !tool_active {
                return rejected(
                    Some("key"),
                    "tool keys are forwarded only while a tool is active",
                );
            }
            true
        }
        _ => false,
    };
    if forwarded {
        FrameMessage::Key(key)
    } else {
        rejected(
            Some("key"),
            format!("{} is not a key the frame forwards", key.key),
        )
    }
}

/// The external link a design's `other` link may open: `http` or `https` only (REQ-173.6),
/// through the one external-link grammar.
pub(crate) fn web_link(url: &str) -> Option<&str> {
    let accepted = checked_external_url(url).ok()?;
    let scheme = accepted.split_once(':')?.0;
    (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        .then_some(accepted)
}

fn limit(name: &str) -> u64 {
    LIMITS
        .iter()
        .find(|(limit, _)| *limit == name)
        .map(|(_, value)| *value)
        .expect("field limits name declared limits (checked by a test)")
}

fn check_fields(object: &Map<String, Value>, fields: &[Field]) -> Result<(), String> {
    if let Some(unknown) = object
        .keys()
        .find(|key| !fields.iter().any(|field| field.name == *key))
    {
        return Err(unknown_field_reason(unknown));
    }
    for field in fields {
        let value = object
            .get(field.name)
            .ok_or_else(|| format!("{} is missing", field.name))?;
        check_value(field, value)?;
    }
    Ok(())
}

/// The reason for an unknown field, its name cut to the longest message name: a design's script
/// chooses the name, and the reason travels to the interface and its console.
fn unknown_field_reason(name: &str) -> String {
    let mut end = name.len().min(MAXIMUM_NAME_BYTES as usize);
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    let cut = if end < name.len() { "…" } else { "" };
    format!("it has the unknown field {:?}{cut}", &name[..end])
}

fn record_fields(record: &str) -> &'static [Field] {
    RECORDS
        .iter()
        .find(|candidate| candidate.name == record)
        .expect("record kinds name declared records (checked by a test)")
        .fields
}

fn check_value(field: &Field, value: &Value) -> Result<(), String> {
    let name = field.name;
    if field.nullable && value.is_null() {
        return Ok(());
    }
    let bound = field.limit.map(limit);
    match field.kind {
        Kind::String => {
            let text = value
                .as_str()
                .ok_or_else(|| format!("{name} is not a string"))?;
            let (length, unit) = if field.characters {
                (text.chars().count() as u64, "characters")
            } else {
                (text.len() as u64, "bytes")
            };
            match (field.limit, bound) {
                (Some("viewIDLength"), Some(exact)) if length != exact => {
                    return Err(format!("{name} is not {exact} bytes long"));
                }
                (_, Some(maximum)) if length > maximum => {
                    return Err(format!("{name} is {length} {unit}, more than {maximum}"));
                }
                _ => {}
            }
            if let Some(values) = field.one_of
                && !values.contains(&text)
            {
                return Err(format!("{name} is not one of {}", values.join(", ")));
            }
            Ok(())
        }
        Kind::Number | Kind::Integer => {
            let number = value
                .as_f64()
                .filter(|number| number.is_finite())
                .ok_or_else(|| format!("{name} is not a finite number"))?;
            if matches!(field.kind, Kind::Integer) && number.fract() != 0.0 {
                return Err(format!("{name} is {number}, not a whole number"));
            }
            if field.non_negative && number < 0.0 {
                return Err(format!("{name} is {number}, less than 0"));
            }
            match bound {
                Some(maximum) if number.abs() > maximum as f64 => {
                    Err(format!("{name} is {number}, beyond {maximum}"))
                }
                _ => Ok(()),
            }
        }
        Kind::Boolean => value
            .is_boolean()
            .then_some(())
            .ok_or_else(|| format!("{name} is not a boolean")),
        Kind::Record(record) => {
            let object = value
                .as_object()
                .ok_or_else(|| format!("{name} is not an object"))?;
            check_fields(object, record_fields(record))
                .map_err(|reason| format!("{name}: {reason}"))
        }
        Kind::Records(record) => {
            let items = bounded_items(name, value, bound)?;
            let fields = record_fields(record);
            items.iter().try_for_each(|item| {
                let object = item
                    .as_object()
                    .ok_or_else(|| format!("{name} has an item that is not an object"))?;
                check_fields(object, fields).map_err(|reason| format!("{name}: {reason}"))
            })
        }
        Kind::Integers => {
            let items = bounded_items(name, value, bound)?;
            items
                .iter()
                .all(|item| whole_number(item).is_some())
                .then_some(())
                .ok_or_else(|| format!("{name} has an item that is not a whole number"))
        }
    }
}

fn bounded_items<'a>(
    name: &str,
    value: &'a Value,
    bound: Option<u64>,
) -> Result<&'a Vec<Value>, String> {
    let items = value
        .as_array()
        .ok_or_else(|| format!("{name} is not an array"))?;
    match bound {
        Some(maximum) if items.len() as u64 > maximum => Err(format!(
            "{name} has {} items, more than {maximum}",
            items.len()
        )),
        _ => Ok(items),
    }
}

#[cfg(test)]
#[path = "design_protocol_tests.rs"]
mod tests;
