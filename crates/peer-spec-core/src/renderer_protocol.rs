//! The renderer/host protocol, defined once (REQ-071.2-3).
//!
//! Message names, payload schemas, limits and the scheme-neutral reference attributes shared by
//! the shared renderer (`renderer/`) and its hosts live here as Rust constants. [`document`] turns
//! them into the checked-in `renderer/protocol.json`, which the renderer and its host read; a
//! test fails when the file differs from the constants. This module depends on nothing but
//! `serde`, `serde_json` and the heading-anchor grammar (`heading_anchor`, which takes its constants
//! from here), and is depended on by the document presentation (`reader`) and citation parsing
//! (`references`) that emit and bound the references.
//!
//! Both directions are described. Renderer-to-host messages (`messages`) are what the renderer
//! posts through `peerSpecHost.post`. Host-to-renderer calls (`hostMessages`) are the renderer
//! functions a host invokes; the host runs the renderer in a sandboxed frame (the Tauri desktop
//! app, SPEC-008 design §7.3) and sends them as `call` envelopes (`frame`) through `postMessage`. [`check_frame_message`] is the host-side validation
//! of every envelope such a frame posts (S-10).
//!
//! Regenerate the file after changing a constant with
//! `PEER_SPEC_UPDATE_RENDERER_PROTOCOL=1 ./scripts/test-core.sh -p peer-spec-core renderer_protocol`.
use crate::heading_anchor::HeadingAnchor;
use serde::Serialize;
use serde_json::{Map, Value, json};

/// Incremented when a message, record or reference attribute changes incompatibly.
pub(crate) const PROTOCOL_VERSION: u64 = 1;

/// Image reference: the specification-relative path. Rendered as
/// `<img data-ps-asset="<path>" data-ps-asset-spec="<specification id>" data-ps-asset-revision="<sha-256>">`
/// with raw (not percent-encoded) values. The host maps it to a URL.
pub(crate) const ASSET_ATTRIBUTE: &str = "data-ps-asset";
pub(crate) const ASSET_SPECIFICATION_ATTRIBUTE: &str = "data-ps-asset-spec";
pub(crate) const ASSET_REVISION_ATTRIBUTE: &str = "data-ps-asset-revision";
/// A message attachment (composer attachments): the SHA-256 of its bytes (64 lowercase hex digits),
/// carried by the `img` of an image (`<img data-ps-attachment="<digest>">`, which the host maps to
/// the URL its asset protocol serves the attachment from) and by the `span` of a file chip, which
/// has no picture. Only attachments a message or draft of the store references are served.
pub(crate) const ATTACHMENT_ATTRIBUTE: &str = "data-ps-attachment";
/// Pixel size of that image, `<width>x<height>` (each one to five digits, no leading zero), so the
/// renderer can reserve the tile's space before the bytes arrive without the sanitizer admitting
/// `width` and `height` on every image.
pub(crate) const ATTACHMENT_SIZE_ATTRIBUTE: &str = "data-ps-attachment-size";
/// Link to another document of the specification: the target inventory path and, optionally,
/// the heading anchor (`md-<slug>`). Renderer-internal `#anchor` links stay plain `href`s.
pub(crate) const DOCUMENT_ATTRIBUTE: &str = "data-ps-doc";
pub(crate) const DOCUMENT_FRAGMENT_ATTRIBUTE: &str = "data-ps-doc-fragment";
/// Link to a web page or mail address outside the specification: the URL itself, which
/// [`checked_external_url`] accepted. The host opens it in the system's default application.
pub(crate) const EXTERNAL_ATTRIBUTE: &str = "data-ps-external";
/// File citation in a message, or a document link to a file outside the specification: the
/// cited path and its first line.
pub(crate) const CITATION_ATTRIBUTE: &str = "data-ps-citation";
pub(crate) const CITATION_LINE_ATTRIBUTE: &str = "data-ps-citation-line";
/// Agent or person token in a message (SPEC-018 design §4.1): `agent` or `person`, and the key
/// pin it names (64 lowercase hex digits). Rendered on a `span` holding the label for the reader.
pub(crate) const PEER_TOKEN_ATTRIBUTE: &str = "data-ps-peer";
pub(crate) const PEER_TOKEN_PIN_ATTRIBUTE: &str = "data-ps-peer-pin";
/// Quote card of an excerpt reply in a discussion transcript (SPEC-033): the id of the message the
/// excerpt came from, on the card's `div`. A card whose source was withdrawn carries none. The
/// renderer scrolls to that message in the same transcript and highlights the excerpt.
pub(crate) const SOURCE_MESSAGE_ATTRIBUTE: &str = "data-ps-source-message";
/// Link to a side chat below its parent message (SPEC-033): the side chat's conversation id, on
/// the link's `span`. The renderer makes a button of it that posts `openSideChat`.
pub(crate) const SIDE_CHAT_ATTRIBUTE: &str = "data-ps-side-chat";
/// Options block of an agent answer (SPEC-034 D10, `options_block`): `single` or `multiple` on
/// the block's `div`; each card's `div` carries its 0-based position and, for a preview, the
/// preview's HTML as standard padded base64. The renderer makes the cards and shows a preview
/// only in a nested frame with `sandbox=""` (no scripts, an opaque origin).
pub(crate) const OPTIONS_ATTRIBUTE: &str = "data-ps-options";
pub(crate) const OPTION_ATTRIBUTE: &str = "data-ps-option";
pub(crate) const OPTION_PREVIEW_ATTRIBUTE: &str = "data-ps-option-preview";
/// The design context of an options block's previews in a design discussion (SPEC-035 T13,
/// `design::option_previews`), on the block's `div`: standard padded base64 of a JSON object with
/// the design's stylesheet text (`styles`, absent when over the limit), the classes of its `html`
/// and `body` (`htmlClass`, `bodyClass`) and the place's size in CSS pixels (`width`, `height`).
/// The renderer composes each preview's sandboxed frame from it.
pub(crate) const OPTION_CONTEXT_ATTRIBUTE: &str = "data-ps-option-context";

/// Longest reference path (asset, document or citation) in bytes.
pub(crate) const MAXIMUM_REFERENCE_PATH_BYTES: u64 = 4_096;
/// Longest external link (web page or mail address) in bytes.
pub(crate) const MAXIMUM_EXTERNAL_URL_BYTES: u64 = 2_048;
/// Heading anchors (`crate::heading_anchor` owns the grammar): `h-<offset>` names a heading by
/// the UTF-8 byte offset where it starts, `md-<slug>` by the slug of its title.
pub(crate) const ANCHOR_OFFSET_PREFIX: &str = "h-";
pub(crate) const ANCHOR_SLUG_PREFIX: &str = "md-";
/// What one slug character is, as a JavaScript `u`-flag character class. It is exactly Rust's
/// `char::is_alphanumeric` (Alphabetic or Numeric) plus `_` and `-`.
pub(crate) const ANCHOR_SLUG_CHARACTERS: &str = "[\\p{Alphabetic}\\p{N}_-]";
/// Longest heading-anchor slug in Unicode scalar values, after the `md-` prefix. A JavaScript
/// `u`-flag quantifier counts the same unit.
pub(crate) const MAXIMUM_ANCHOR_SLUG_SCALARS: u64 = 4_096;
/// Longest excerpt of a message that a person replies to or starts a side chat from, in characters:
/// the core's limit for a stored excerpt (`conversations::excerpt_replies`).
pub(crate) const MAXIMUM_EXCERPT_CHARACTERS: u64 = 4_000;
/// Longest marker, inline-slot or diagram identifier in bytes.
pub(crate) const MAXIMUM_IDENTIFIER_BYTES: u64 = 512;
/// Largest source-span index (spans are counted in 16 bits).
pub(crate) const MAXIMUM_SPAN_INDEX: u64 = 65_535;
/// Largest UTF-8/UTF-16 offset inside one source span (the 2 MiB text limit).
pub(crate) const MAXIMUM_TEXT_OFFSET: u64 = 2_097_152;
/// Largest focused-placement sequence number: the largest integer a JavaScript number holds.
pub(crate) const MAXIMUM_PLACEMENT_SEQUENCE: u64 = 9_007_199_254_740_991;
/// Longest text a `copyCode` request carries, in UTF-8 bytes: the 2 MiB text limit, which no
/// rendered code block exceeds.
pub(crate) const MAXIMUM_COPY_TEXT_BYTES: u64 = MAXIMUM_TEXT_OFFSET;
/// Most inline slots in one `inlineSlots` report or `peerSpecSetInlineSlots` call.
pub(crate) const MAXIMUM_INLINE_SLOTS: u64 = 128;
/// Most diagram viewports in one `diagramViewports` report.
pub(crate) const MAXIMUM_DIAGRAM_VIEWPORTS: u64 = 128;
/// Largest absolute value of local geometry, in CSS pixels.
pub(crate) const MAXIMUM_GEOMETRY_MAGNITUDE: u64 = 1_000_000;
/// CSSOM exposes scrollHeight as a signed long. A document-sized frame spans this range.
pub(crate) const MAXIMUM_DOCUMENT_HEIGHT: u64 = i32::MAX as u64;
/// Tallest native-owned inline slot, in CSS pixels.
pub(crate) const MAXIMUM_INLINE_SLOT_HEIGHT: u64 = 10_000;
/// Longest display-only inline-slot markup, in UTF-16 code units.
pub(crate) const MAXIMUM_INLINE_SLOT_MARKUP_CHARACTERS: u64 = 1_000_000;
/// Longest display-only agent work update, in UTF-16 code units.
pub(crate) const MAXIMUM_DISCUSSION_WORK_MARKUP_CHARACTERS: u64 = 1_000_000;
/// The renderer truncates a diagram error to this many UTF-16 code units before reporting it.
pub(crate) const MAXIMUM_REPAIR_ERROR_CHARACTERS: u64 = 1_024;
/// The host refuses a diagram error longer than this many UTF-8 bytes.
pub(crate) const MAXIMUM_REPAIR_ERROR_BYTES: u64 = 4_096;
/// Mermaid diagrams rendered per document; later ones stay as source.
pub(crate) const MAXIMUM_DIAGRAMS: u64 = 20;
/// Longest Mermaid definition rendered, in UTF-16 code units.
pub(crate) const MAXIMUM_DIAGRAM_CHARACTERS: u64 = 100_000;
/// Smallest and largest diagram zoom scale.
pub(crate) const MINIMUM_DIAGRAM_SCALE: u64 = 1;
/// The reading text size range of `setPresentation`, in CSS pixels (REQ-094.3); the same range as
/// the saved `reader_size` preference.
pub(crate) const MINIMUM_READER_SIZE: u64 = 12;
pub(crate) const MAXIMUM_READER_SIZE: u64 = 22;
pub(crate) const MAXIMUM_DIAGRAM_SCALE: u64 = 8;
/// A sandboxed frame truncates diagnostic text it reports (a blocked load's directive or URL, a
/// failed call's error) to this many UTF-16 code units.
pub(crate) const MAXIMUM_DIAGNOSTIC_CHARACTERS: u64 = 1_024;
/// The host refuses frame diagnostic text longer than this many UTF-8 bytes.
pub(crate) const MAXIMUM_DIAGNOSTIC_BYTES: u64 = 4_096;
/// A heading anchor in UTF-8 bytes: the `md-` prefix and the longest slug of 4-byte scalars.
pub(crate) const MAXIMUM_ANCHOR_BYTES: u64 = 3 + 4 * MAXIMUM_ANCHOR_SLUG_SCALARS;
/// Longest find query the interface sends, in UTF-8 bytes.
pub(crate) const MAXIMUM_FIND_QUERY_BYTES: u64 = 1_024;
/// Most discussion pins in one `peerSpecSetDiscussionPins` call.
pub(crate) const MAXIMUM_DISCUSSION_PINS: u64 = 1_024;
/// Longest discussion title a pin names, in UTF-8 bytes: the core's title limit.
pub(crate) const MAXIMUM_DISCUSSION_TITLE_BYTES: u64 = 512;
/// Highest person colour index a pin names: the host's `--person-0` to `--person-7` palette.
pub(crate) const MAXIMUM_PERSON_COLOR: u64 = 7;
/// Most options of an options block, and of one `chooseOptions` choice.
pub(crate) const MAXIMUM_OPTIONS: u64 = 4;
/// Longest preview of one option, in UTF-8 bytes before base64.
pub(crate) const MAXIMUM_OPTION_PREVIEW_BYTES: u64 = 16_384;
/// Longest design context of an options block's previews, in UTF-8 bytes of its JSON before
/// base64.
pub(crate) const MAXIMUM_OPTION_CONTEXT_BYTES: u64 = 65_536;

/// The native diagnostic function the host calls on the renderer when it rejects a message.
const REJECTION_REPORT_FUNCTION: &str = "peerSpecReportRejectedMessage";

/// The key every frame envelope carries, with [`PROTOCOL_VERSION`] as its value.
pub const FRAME_VERSION_KEY: &str = "peerSpecProtocol";

/// Every limit, in the order the file lists them (the file is keyed, so order is not significant).
const LIMITS: &[(&str, u64)] = &[
    ("maximumAnchorBytes", MAXIMUM_ANCHOR_BYTES),
    ("maximumAnchorSlugScalars", MAXIMUM_ANCHOR_SLUG_SCALARS),
    ("maximumCitationLine", u32::MAX as u64),
    ("maximumCopyTextBytes", MAXIMUM_COPY_TEXT_BYTES),
    ("maximumDiagnosticBytes", MAXIMUM_DIAGNOSTIC_BYTES),
    ("maximumDiagnosticCharacters", MAXIMUM_DIAGNOSTIC_CHARACTERS),
    ("maximumDiagramCharacters", MAXIMUM_DIAGRAM_CHARACTERS),
    ("maximumDiagramScale", MAXIMUM_DIAGRAM_SCALE),
    ("maximumDiagramViewports", MAXIMUM_DIAGRAM_VIEWPORTS),
    ("maximumDiagrams", MAXIMUM_DIAGRAMS),
    ("maximumDiscussionPins", MAXIMUM_DISCUSSION_PINS),
    (
        "maximumDiscussionWorkMarkupCharacters",
        MAXIMUM_DISCUSSION_WORK_MARKUP_CHARACTERS,
    ),
    (
        "maximumDiscussionTitleBytes",
        MAXIMUM_DISCUSSION_TITLE_BYTES,
    ),
    ("maximumExcerptCharacters", MAXIMUM_EXCERPT_CHARACTERS),
    ("maximumExternalUrlBytes", MAXIMUM_EXTERNAL_URL_BYTES),
    ("maximumFindQueryBytes", MAXIMUM_FIND_QUERY_BYTES),
    ("maximumGeometryMagnitude", MAXIMUM_GEOMETRY_MAGNITUDE),
    ("maximumDocumentHeight", MAXIMUM_DOCUMENT_HEIGHT),
    ("maximumIdentifierBytes", MAXIMUM_IDENTIFIER_BYTES),
    ("maximumInlineSlotHeight", MAXIMUM_INLINE_SLOT_HEIGHT),
    (
        "maximumInlineSlotMarkupCharacters",
        MAXIMUM_INLINE_SLOT_MARKUP_CHARACTERS,
    ),
    ("maximumInlineSlots", MAXIMUM_INLINE_SLOTS),
    ("maximumOptionContextBytes", MAXIMUM_OPTION_CONTEXT_BYTES),
    ("maximumOptionPreviewBytes", MAXIMUM_OPTION_PREVIEW_BYTES),
    ("maximumOptions", MAXIMUM_OPTIONS),
    ("maximumPersonColor", MAXIMUM_PERSON_COLOR),
    ("maximumPlacementSequence", MAXIMUM_PLACEMENT_SEQUENCE),
    ("maximumReaderSize", MAXIMUM_READER_SIZE),
    ("maximumReferencePathBytes", MAXIMUM_REFERENCE_PATH_BYTES),
    ("maximumRepairErrorBytes", MAXIMUM_REPAIR_ERROR_BYTES),
    (
        "maximumRepairErrorCharacters",
        MAXIMUM_REPAIR_ERROR_CHARACTERS,
    ),
    ("maximumSpanIndex", MAXIMUM_SPAN_INDEX),
    ("maximumTextOffset", MAXIMUM_TEXT_OFFSET),
    ("minimumDiagramScale", MINIMUM_DIAGRAM_SCALE),
    ("minimumReaderSize", MINIMUM_READER_SIZE),
];

/// The JSON type of one payload field.
#[derive(Clone, Copy)]
enum Kind {
    String,
    /// A non-negative whole number.
    Integer,
    /// A finite number.
    Number,
    /// A finite number in 0...1 (a viewport fraction).
    Fraction,
    /// `true` or `false`.
    Boolean,
    /// An array of strings.
    Strings,
    /// An array of non-negative whole numbers; the limit bounds the count.
    Integers,
    /// An object described by the named record.
    Record(&'static str),
    /// An array of objects described by the named record.
    Records(&'static str),
    /// An object whose values are described by the named record, keyed by identifier.
    RecordsByIdentifier(&'static str),
    /// An object whose values are non-negative whole numbers, keyed by identifier.
    IntegersByIdentifier,
    /// Any JSON value; its own schema, if any, is described elsewhere.
    Json,
}

impl Kind {
    fn describe(self) -> Value {
        match self {
            Kind::String => json!({ "type": "string" }),
            Kind::Integer => json!({ "type": "integer" }),
            Kind::Number => json!({ "type": "number" }),
            Kind::Fraction => json!({ "type": "fraction" }),
            Kind::Boolean => json!({ "type": "boolean" }),
            Kind::Strings => json!({ "type": "array", "items": "string" }),
            Kind::Integers => json!({ "type": "array", "items": "integer" }),
            Kind::Record(name) => json!({ "type": "record", "record": name }),
            Kind::Records(name) => json!({ "type": "array", "items": name }),
            Kind::RecordsByIdentifier(name) => json!({ "type": "map", "values": name }),
            Kind::IntegersByIdentifier => json!({ "type": "map", "values": "integer" }),
            Kind::Json => json!({ "type": "json" }),
        }
    }
}

/// One payload field: its type, whether `null` is valid and the limit that bounds it.
struct Field {
    name: &'static str,
    kind: Kind,
    nullable: bool,
    /// Name of the entry in [`LIMITS`] that bounds this value: the largest absolute value of an
    /// integer or number, the longest string (or longest item of a string array) in bytes (in
    /// characters when `characters`), or the most items of a record array.
    limit: Option<&'static str>,
    /// A number must not be negative (a length or a document offset).
    non_negative: bool,
    /// A string limit counts characters (Unicode scalar values) instead of bytes.
    characters: bool,
}

impl Field {
    const fn new(name: &'static str, kind: Kind) -> Self {
        Self {
            name,
            kind,
            nullable: false,
            limit: None,
            non_negative: false,
            characters: false,
        }
    }
    const fn nullable(mut self) -> Self {
        self.nullable = true;
        self
    }
    const fn limited(mut self, limit: &'static str) -> Self {
        self.limit = Some(limit);
        self
    }
    const fn non_negative(mut self) -> Self {
        self.non_negative = true;
        self
    }
    /// A string limit counted in characters (Unicode scalar values) instead of bytes.
    const fn characters(mut self, limit: &'static str) -> Self {
        self.limit = Some(limit);
        self.characters = true;
        self
    }
    fn describe(&self) -> Value {
        let mut description = self.kind.describe();
        let object = description
            .as_object_mut()
            .expect("kinds describe themselves as objects");
        if self.nullable {
            object.insert("nullable".into(), Value::Bool(true));
        }
        if let Some(limit) = self.limit {
            object.insert("limit".into(), Value::String(limit.into()));
        }
        if self.characters {
            object.insert("limitIn".into(), json!("characters"));
        }
        if self.non_negative {
            object.insert("minimum".into(), json!(0));
        }
        description
    }
}

/// An object shape reused by several messages.
struct Record {
    name: &'static str,
    fields: &'static [Field],
}

/// A renderer-to-host message. Every payload carries the renderer `generation` it was produced
/// for, which the host compares with its own before acting.
struct Message {
    name: &'static str,
    purpose: &'static str,
    fields: &'static [Field],
}

const GENERATION: Field = Field::new("generation", Kind::String);

const RECORDS: &[Record] = &[
    Record {
        name: "selection",
        fields: &[
            Field::new("startSpan", Kind::Integer).limited("maximumSpanIndex"),
            Field::new("startOffset", Kind::Integer).limited("maximumTextOffset"),
            Field::new("endSpan", Kind::Integer).limited("maximumSpanIndex"),
            Field::new("endOffset", Kind::Integer).limited("maximumTextOffset"),
        ],
    },
    Record {
        name: "viewportRectangle",
        fields: &[
            Field::new("x", Kind::Fraction),
            Field::new("y", Kind::Fraction),
            Field::new("width", Kind::Fraction),
            Field::new("height", Kind::Fraction),
        ],
    },
    Record {
        name: "diagramPlace",
        fields: &[
            Field::new("x", Kind::Fraction),
            Field::new("y", Kind::Fraction),
            Field::new("width", Kind::Fraction).nullable(),
            Field::new("height", Kind::Fraction).nullable(),
            Field::new("diagramWidth", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("diagramHeight", Kind::Number).limited("maximumGeometryMagnitude"),
        ],
    },
    Record {
        name: "documentPlacement",
        fields: &[
            Field::new("x", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("y", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("width", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("height", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("documentX", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("documentY", Kind::Number).limited("maximumDocumentHeight"),
            Field::new("documentWidth", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("documentHeight", Kind::Number).limited("maximumDocumentHeight"),
            Field::new("scrollX", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("scrollY", Kind::Number).limited("maximumDocumentHeight"),
            Field::new("viewportWidth", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("viewportHeight", Kind::Number).limited("maximumDocumentHeight"),
        ],
    },
    Record {
        name: "markerBounds",
        fields: &[
            Field::new("start", Kind::Fraction),
            Field::new("end", Kind::Fraction),
        ],
    },
    Record {
        name: "inlineSlotRectangle",
        fields: &[
            Field::new("id", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("x", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("y", Kind::Number).limited("maximumDocumentHeight"),
            Field::new("width", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("height", Kind::Number).limited("maximumGeometryMagnitude"),
        ],
    },
    Record {
        name: "diagramViewport",
        fields: &[
            Field::new("id", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("x", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("y", Kind::Number).limited("maximumDocumentHeight"),
            Field::new("width", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("height", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("scale", Kind::Number).limited("maximumDiagramScale"),
        ],
    },
    Record {
        name: "scrollPoint",
        fields: &[
            Field::new("x", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("y", Kind::Number).limited("maximumDocumentHeight"),
        ],
    },
    Record {
        name: "discussionPin",
        fields: &[
            Field::new("markerID", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("range", Kind::Record("selection")),
            Field::new("label", Kind::String).limited("maximumDiscussionTitleBytes"),
            Field::new("initials", Kind::String)
                .limited("maximumIdentifierBytes")
                .nullable(),
            Field::new("color", Kind::Integer)
                .limited("maximumPersonColor")
                .nullable(),
            Field::new("state", Kind::String),
        ],
    },
    Record {
        name: "openDiscussionPin",
        fields: &[
            Field::new("x", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("y", Kind::Number).limited("maximumDocumentHeight"),
            Field::new("width", Kind::Number)
                .limited("maximumGeometryMagnitude")
                .non_negative(),
            Field::new("height", Kind::Number)
                .limited("maximumGeometryMagnitude")
                .non_negative(),
            Field::new("columnRight", Kind::Number).limited("maximumGeometryMagnitude"),
        ],
    },
    Record {
        name: "inlineSlot",
        fields: &[
            Field::new("id", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("spanIndex", Kind::Integer).limited("maximumSpanIndex"),
            Field::new("height", Kind::Number).limited("maximumInlineSlotHeight"),
            Field::new("markup", Kind::String).nullable(),
        ],
    },
];

const MESSAGES: &[Message] = &[
    Message {
        name: "commentTarget",
        purpose: "In pointer mode (setPointerMode) the person chose a target, or pressed C or A with text selected: a word, a selection, the smallest source-mapped element, or a whole diagram (one span, zero offsets), with the mode to open the composer in (`chat` for Chat, `own_agent` for your agent: the composer's To). In your agent mode a click on a diagram names the point and a drag the box it was pointed at (`diagramPlace`: fractions of the diagram's drawn size at zoom 1, which diagramWidth and diagramHeight give in CSS pixels; width and height null for a point); null for the whole diagram and every other kind (SPEC-034 D8).",
        fields: &[
            GENERATION,
            Field::new("mode", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("kind", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("selection", Kind::Record("selection")),
            Field::new("geometry", Kind::Record("viewportRectangle")).nullable(),
            Field::new("diagramPlace", Kind::Record("diagramPlace")).nullable(),
        ],
    },
    Message {
        name: "contentHeight",
        purpose: "The measured height of a message transcript, so the host can size its view.",
        fields: &[
            GENERATION,
            Field::new("height", Kind::Number)
                .limited("maximumDocumentHeight")
                .non_negative(),
        ],
    },
    Message {
        name: "copyCode",
        purpose: "The person chose Copy on a rendered code block. The host writes the text to the clipboard and answers with copyFinished for the same copyID.",
        fields: &[
            GENERATION,
            Field::new("copyID", Kind::Integer).limited("maximumPlacementSequence"),
            Field::new("text", Kind::String).limited("maximumCopyTextBytes"),
        ],
    },
    Message {
        name: "copyMessage",
        purpose: "The person chose Copy on a message of a discussion transcript (the `id` of its `article`, `message-<message id>`). The renderer has only the message's markup, so the host copies the message's text as its author wrote it and answers with copyFinished for the same copyID.",
        fields: &[
            GENERATION,
            Field::new("copyID", Kind::Integer).limited("maximumPlacementSequence"),
            Field::new("messageID", Kind::String).limited("maximumIdentifierBytes"),
        ],
    },
    Message {
        name: "cycleFocus",
        purpose: "F6 or Shift+F6 in the Tauri frame asks the shell to focus the next or previous region. The shell owns region order; the macOS shim does not post it.",
        fields: &[GENERATION, Field::new("backward", Kind::Boolean)],
    },
    Message {
        name: "diagramViewports",
        purpose: "Viewport rectangles and zoom scales of the rendered diagrams, visible ones first.",
        fields: &[
            GENERATION,
            Field::new("viewportWidth", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("viewportHeight", Kind::Number).limited("maximumDocumentHeight"),
            Field::new("diagrams", Kind::Records("diagramViewport"))
                .limited("maximumDiagramViewports"),
        ],
    },
    Message {
        name: "discussionMarker",
        purpose: "The user chose a discussion marker; markerIDs lists every marker on that block.",
        fields: &[
            GENERATION,
            Field::new("markerID", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("markerIDs", Kind::Strings).limited("maximumIdentifierBytes"),
            Field::new("geometry", Kind::Record("viewportRectangle")).nullable(),
        ],
    },
    Message {
        name: "documentHeight",
        purpose: "The rendered document's height in CSS pixels, for a host that owns scrolling and sizes the frame to it, sent when the layout changes (never because the host scrolled); scrollTo, when not null, asks the host to scroll to that document offset, smoothly or at once. A higher sequence is newer. Posted by the Tauri host's shim only.",
        fields: &[
            GENERATION,
            Field::new("sequence", Kind::Integer).limited("maximumPlacementSequence"),
            Field::new("height", Kind::Number)
                .limited("maximumDocumentHeight")
                .non_negative(),
            Field::new("scrollTo", Kind::Number)
                .nullable()
                .limited("maximumDocumentHeight")
                .non_negative(),
            Field::new("smooth", Kind::Boolean),
        ],
    },
    Message {
        name: "escape",
        purpose: "Unhandled Escape in the Tauri frame asks the host to return an open discussion to its list. The host owns navigation; the macOS shim does not post it.",
        fields: &[GENERATION],
    },
    Message {
        name: "focusedDiscussionPlacement",
        purpose: "Where the focused discussion's source block is, for the native discussion card. While the host asked for the discussion tether (setDiscussionTether), `pin` is the pin that holds the focused discussion in frame client coordinates, with the right edge of the reading column (`columnRight`); otherwise, and while that pin is not drawn, it is null. Posted again whenever the pins move while the tether is on.",
        fields: &[
            GENERATION,
            Field::new("sequence", Kind::Integer).limited("maximumPlacementSequence"),
            Field::new("markerID", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("markerIDs", Kind::Strings).limited("maximumIdentifierBytes"),
            Field::new("geometry", Kind::Record("viewportRectangle")).nullable(),
            Field::new("inlineGeometry", Kind::Record("documentPlacement")).nullable(),
            Field::new("pin", Kind::Record("openDiscussionPin")).nullable(),
        ],
    },
    Message {
        name: "forkFromMessage",
        purpose: "The person chose Fork from here beside Copy on an agent's transcript message. The host starts a new discussion with a copy of every message up to that one, and opens it.",
        fields: &[
            GENERATION,
            Field::new("messageID", Kind::String).limited("maximumIdentifierBytes"),
        ],
    },
    Message {
        name: "inlineSlots",
        purpose: "Rectangles of the native-owned inline slots the renderer laid out.",
        fields: &[
            GENERATION,
            Field::new("viewportWidth", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("viewportHeight", Kind::Number).limited("maximumDocumentHeight"),
            Field::new("slots", Kind::Records("inlineSlotRectangle")).limited("maximumInlineSlots"),
        ],
    },
    Message {
        name: "linkMenu",
        purpose: "The user asked for the menu of a link (right click, context-menu key or Shift+F10): what the link opens (`kind` document, citation or external; `target` is the document or cited path, or the URL; `fragment` is a document link's heading anchor; `line` a citation's first line) and where, as fractions of the frame's viewport. The host shows the menu; the frame opens nothing. Posted by the Tauri host's shim only.",
        fields: &[
            GENERATION,
            Field::new("kind", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("target", Kind::String).limited("maximumReferencePathBytes"),
            Field::new("fragment", Kind::String)
                .nullable()
                .limited("maximumAnchorBytes"),
            Field::new("line", Kind::Integer)
                .nullable()
                .limited("maximumCitationLine"),
            Field::new("x", Kind::Fraction),
            Field::new("y", Kind::Fraction),
        ],
    },
    Message {
        name: "messageSelection",
        purpose: "The person's text selection changed in a discussion transcript. It lies in the body of one posted message (`messageID`, the id of its `article` without `message-`), outside the message's reported activity (the agent's commentary counts as its text), quote cards and side-chat links; `excerpt` is its text with white space runs collapsed, or null with `tooLong` true when it has more than `maximumExcerptCharacters` characters; `geometry` is where the selection is. `messageID`, `excerpt` and `geometry` are null and `tooLong` is false when no such selection exists (it was cleared, collapsed or reaches outside one message body). The host decides whether to offer a reply.",
        fields: &[
            GENERATION,
            Field::new("messageID", Kind::String)
                .nullable()
                .limited("maximumIdentifierBytes"),
            Field::new("excerpt", Kind::String)
                .nullable()
                .characters("maximumExcerptCharacters"),
            Field::new("tooLong", Kind::Boolean),
            Field::new("geometry", Kind::Record("viewportRectangle")).nullable(),
        ],
    },
    Message {
        name: "openDocumentLink",
        purpose: "The user followed a link to another document of the specification; the host opens it, never the frame.",
        fields: &[
            GENERATION,
            Field::new("path", Kind::String).limited("maximumReferencePathBytes"),
            Field::new("fragment", Kind::String)
                .nullable()
                .limited("maximumAnchorBytes"),
        ],
    },
    Message {
        name: "openExternalLink",
        purpose: "The user followed a link to a web page or mail address; the host opens it in the system's default application after checking it again, never the frame. Posted by the Tauri host's shim only.",
        fields: &[
            GENERATION,
            Field::new("url", Kind::String).limited("maximumExternalUrlBytes"),
        ],
    },
    Message {
        name: "openFileCitation",
        purpose: "The user followed a file citation in a message; the host resolves it against the discussion owner before opening or revealing it.",
        fields: &[
            GENERATION,
            Field::new("path", Kind::String).limited("maximumReferencePathBytes"),
            Field::new("line", Kind::Integer).limited("maximumCitationLine"),
        ],
    },
    Message {
        name: "openForkSource",
        purpose: "The person chose the link to the discussion the shown one was forked from, after the copied messages. The host knows that discussion.",
        fields: &[GENERATION],
    },
    Message {
        name: "openSideChat",
        purpose: "The person chose a side-chat link below a message of a discussion transcript (the `span` carrying `data-ps-side-chat`, whose value is `conversationID`). The host shows that side chat beside its parent, or refuses when the discussion no longer lists it.",
        fields: &[
            GENERATION,
            Field::new("conversationID", Kind::String).limited("maximumIdentifierBytes"),
        ],
    },
    Message {
        name: "pointerModeRequest",
        purpose: "C, A or Escape pressed in the frame with nothing selected: the pointer mode the person asked for (`chat`, `own_agent`, or null to leave it). The host owns the mode and answers with setPointerMode.",
        fields: &[
            GENERATION,
            Field::new("mode", Kind::String)
                .nullable()
                .limited("maximumIdentifierBytes"),
        ],
    },
    Message {
        name: "repairDiagram",
        purpose: "The user asked the agent to fix a diagram that failed to render.",
        fields: &[
            GENERATION,
            Field::new("sourceSpan", Kind::Integer).limited("maximumSpanIndex"),
            Field::new("error", Kind::String).limited("maximumRepairErrorBytes"),
        ],
    },
    Message {
        name: "showInstructions",
        purpose: "The person opened Instructions sent beside Copy on their own agent's transcript message. The host checks that the message belongs to the current discussion and their own agent, then opens its recorded input read-only.",
        fields: &[
            GENERATION,
            Field::new("messageID", Kind::String).limited("maximumIdentifierBytes"),
        ],
    },
    Message {
        name: "sendSuggestedReply",
        purpose: "The person chose a suggested reply under their own agent's latest answer (the buttons the renderer makes of `.discussion-suggested-replies` in `message-<message id>`; `index` is the reply's position in that list). The host sends that reply text to the agent as the person's message, or refuses when the answer is no longer the discussion's latest message.",
        fields: &[
            GENERATION,
            Field::new("messageID", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("index", Kind::Integer).limited("maximumSpanIndex"),
        ],
    },
    Message {
        name: "chooseOptions",
        purpose: "The person chose options of the options block in their own agent's latest answer (`div[data-ps-options]` in `message-<message id>`; `indices` are the chosen cards' `data-ps-option` positions, one for a single-choice block). The host sends the choice to the agent as the person's message, or refuses when the answer is no longer the discussion's latest message.",
        fields: &[
            GENERATION,
            Field::new("messageID", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("indices", Kind::Integers).limited("maximumOptions"),
        ],
    },
    Message {
        name: "chooseOtherOption",
        purpose: "The person chose \"Something else…\" under the options block of their own agent's latest answer (`message-<message id>`). The host moves the focus to the discussion's composer.",
        fields: &[
            GENERATION,
            Field::new("messageID", Kind::String).limited("maximumIdentifierBytes"),
        ],
    },
    Message {
        name: "openAttachment",
        purpose: "The person chose an attachment of a message in a discussion transcript (an image's `img` or a file chip's `span` carrying `data-ps-attachment`, in `message-<message id>`), or the picture an agent looked at in that message's settled work steps (the `img` carrying `data-ps-attachment` in a `li.work-look`); `digest` is that attribute's value: the SHA-256 of the bytes, 64 lowercase hexadecimal digits. The host opens it: the preview for an image, the default application for another file.",
        fields: &[
            GENERATION,
            Field::new("messageID", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("digest", Kind::String).limited("maximumIdentifierBytes"),
        ],
    },
    Message {
        name: "runFailureAction",
        purpose: "The person chose Retry, Start new session, Open settings or Dismiss in the failed state of their own agent's turn in a discussion transcript (the work element `work-<run id>`, which the host emitted with those actions). The host acts on that run: Retry runs its action again, Start new session ends the discussion's agent context so its next turn reads the whole discussion again, Dismiss acknowledges the failure, Open settings opens Settings.",
        fields: &[
            GENERATION,
            Field::new("runID", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("action", Kind::String),
        ],
    },
    Message {
        name: "scrollOverview",
        purpose: "Scroll position, viewport and document height, with the discussion marker extents as fractions.",
        fields: &[
            GENERATION,
            Field::new("offset", Kind::Number)
                .limited("maximumDocumentHeight")
                .non_negative(),
            Field::new("viewport", Kind::Number)
                .limited("maximumDocumentHeight")
                .non_negative(),
            Field::new("height", Kind::Number)
                .limited("maximumDocumentHeight")
                .non_negative(),
            Field::new("markers", Kind::RecordsByIdentifier("markerBounds")),
            Field::new("requestID", Kind::String).nullable(),
        ],
    },
    Message {
        name: "shortcut",
        purpose: "A key press with Ctrl or Cmd in the Tauri frame, which the frame does not handle itself (copy and select all stay in the frame), so the shell can run its keyboard shortcut (next file, find, zoom). Keys inside the opaque frame do not reach the shell; the shell owns the keymap. The macOS shim does not post it.",
        fields: &[
            GENERATION,
            Field::new("key", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("code", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("shift", Kind::Boolean),
            Field::new("alt", Kind::Boolean),
            Field::new("control", Kind::Boolean),
            Field::new("meta", Kind::Boolean),
        ],
    },
    Message {
        name: "sourceSelection",
        purpose: "The reader's source selection changed; null clears it.",
        fields: &[
            GENERATION,
            Field::new("selection", Kind::Record("selection")).nullable(),
            Field::new("geometry", Kind::Record("viewportRectangle")).nullable(),
        ],
    },
];

/// A host-to-renderer call: a renderer function and its arguments, in call order. The frame host
/// sends a `call` envelope naming the message.
/// The renderer function validates its arguments itself.
struct HostMessage {
    name: &'static str,
    function: &'static str,
    purpose: &'static str,
    arguments: &'static [Field],
}

const GENERATION_ID: Field = Field::new("generationID", Kind::String);
const MARKER_ID: Field = Field::new("markerID", Kind::String).limited("maximumIdentifierBytes");

const HOST_MESSAGES: &[HostMessage] = &[
    HostMessage {
        name: "clearFind",
        function: "peerSpecClearFind",
        purpose: "Removes the find highlights from the document. Defined by the Tauri host's shim only.",
        arguments: &[],
    },
    HostMessage {
        name: "copyFinished",
        function: "peerSpecCopyFinished",
        purpose: "Tells the renderer whether the text of a copyCode or copyMessage request reached the clipboard, so its Copy control says Copied, or that copying failed, for a moment.",
        arguments: &[
            Field::new("copyID", Kind::Integer).limited("maximumPlacementSequence"),
            Field::new("copied", Kind::Boolean),
        ],
    },
    HostMessage {
        name: "findInDocument",
        function: "peerSpecFindInDocument",
        purpose: "Highlights every match of a query and selects the first, next or previous one (step `first`, `next` or `previous`); returns the match count and the current match, counted from 1. Defined by the Tauri host's shim only.",
        arguments: &[
            Field::new("query", Kind::String).limited("maximumFindQueryBytes"),
            Field::new("step", Kind::String),
        ],
    },
    HostMessage {
        name: "focusDiscussion",
        function: "peerSpecFocusDiscussion",
        purpose: "Focuses a discussion marker (null clears it), optionally revealing its block.",
        arguments: &[
            MARKER_ID.nullable(),
            GENERATION_ID,
            Field::new("reveal", Kind::Boolean),
            Field::new("reserveScrollSpace", Kind::Boolean),
        ],
    },
    HostMessage {
        name: "render",
        function: "peerSpecRender",
        purpose: "Renders core document markup for a new generation, with its discussion markers by span.",
        arguments: &[
            Field::new("markup", Kind::String),
            GENERATION_ID,
            Field::new("discussionMarkers", Kind::IntegersByIdentifier),
            Field::new("preservePosition", Kind::Boolean),
            Field::new("savedPosition", Kind::Record("scrollPoint")).nullable(),
        ],
    },
    HostMessage {
        name: "reportRejectedMessage",
        function: REJECTION_REPORT_FUNCTION,
        purpose: "Writes a message rejection by the host to the renderer console (S-10).",
        arguments: &[
            Field::new("name", Kind::String),
            Field::new("reason", Kind::String),
        ],
    },
    HostMessage {
        name: "resetDiagram",
        function: "peerSpecResetDiagram",
        purpose: "Returns a diagram to its fitted size.",
        arguments: &[
            Field::new("diagramID", Kind::String).limited("maximumIdentifierBytes"),
            GENERATION_ID,
        ],
    },
    HostMessage {
        name: "revealAnchor",
        function: "peerSpecRevealAnchor",
        purpose: "Scrolls a heading anchor into view.",
        arguments: &[Field::new("anchor", Kind::String)],
    },
    HostMessage {
        name: "revealMessage",
        function: "peerSpecRevealMessage",
        purpose: "Shows a posted message of the discussion transcript (`messageID`) a third of the way down the view and briefly highlights the first match of `excerpt` in its body, or the whole message when `excerpt` is null or no longer found there, with the tint of revealSpan; returns false when the transcript has no such message.",
        arguments: &[
            Field::new("messageID", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("excerpt", Kind::String)
                .nullable()
                .characters("maximumExcerptCharacters"),
        ],
    },
    HostMessage {
        name: "revealSpan",
        function: "peerSpecRevealSpan",
        purpose: "Shows the passage of a source span (a line a link or citation names) a third of the way down the view, briefly highlighted; returns false when the generation is stale or the span has no element.",
        arguments: &[
            Field::new("spanIndex", Kind::Integer).limited("maximumSpanIndex"),
            GENERATION_ID,
        ],
    },
    HostMessage {
        name: "scrollOverview",
        function: "peerSpecScrollOverview",
        purpose: "Scrolls to a fraction of the document for the overview scroller.",
        arguments: &[
            Field::new("value", Kind::Fraction),
            GENERATION_ID,
            Field::new("requestID", Kind::String).nullable(),
        ],
    },
    HostMessage {
        name: "setDiscussionMarkers",
        function: "peerSpecSetDiscussionMarkers",
        purpose: "Replaces the discussion markers by span without rendering again.",
        arguments: &[
            Field::new("markers", Kind::IntegersByIdentifier),
            GENERATION_ID,
        ],
    },
    HostMessage {
        name: "setDiscussionPins",
        function: "peerSpecSetDiscussionPins",
        purpose: "Replaces the pins of anchored discussions (SPEC-015 REQ-090.6): each discussion's passage as renderer endpoints (a whole diagram is one span with zero offsets), tinted and underlined, with a pin at its end that shows the starter's initials (null: a discussion glyph) in the starter's person colour (`color`, 0 to 7, the host's `--person-*` palette; null: neutral) and is labelled with the title. `state` is `needsYou`, `review`, `open` or `draft`; the open thread (setFocusedDiscussion) is tinted strongly. Pins at one place stack with a count; choosing one posts discussionMarker. Once called, the block markers of setDiscussionMarkers are not drawn.",
        arguments: &[
            Field::new("pins", Kind::Records("discussionPin")).limited("maximumDiscussionPins"),
            GENERATION_ID,
        ],
    },
    HostMessage {
        name: "setDiscussionTether",
        function: "peerSpecSetDiscussionTether",
        purpose: "Turns the open pin's geometry in focusedDiscussionPlacement (`pin`) on or off, for a host that connects the open discussion's pin to its thread. Off when the renderer loads; while off the renderer measures nothing for it.",
        arguments: &[Field::new("enabled", Kind::Boolean)],
    },
    HostMessage {
        name: "setDiscussionWork",
        function: "peerSpecSetDiscussionWork",
        purpose: "Updates one own running turn's clock, reported steps and visible interim text in place. Folded steps are retained until opened; stale generations and missing or settled turns are refused.",
        arguments: &[
            Field::new("runID", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("markup", Kind::String).limited("maximumDiscussionWorkMarkupCharacters"),
            GENERATION_ID,
        ],
    },
    HostMessage {
        name: "setFocusedDiscussion",
        function: "peerSpecSetFocusedDiscussion",
        purpose: "Marks a discussion marker as focused without scrolling; null clears it.",
        arguments: &[MARKER_ID.nullable()],
    },
    HostMessage {
        name: "setInlineSlots",
        function: "peerSpecSetInlineSlots",
        purpose: "Lays out host-owned inline slots after source spans.",
        arguments: &[
            Field::new("slots", Kind::Records("inlineSlot")).limited("maximumInlineSlots"),
            GENERATION_ID,
        ],
    },
    HostMessage {
        name: "setMagnification",
        function: "peerSpecSetMagnification",
        purpose: "Magnifies the document by a factor (1 is actual size). Defined by the Tauri host's shim only.",
        arguments: &[Field::new("factor", Kind::Number)],
    },
    HostMessage {
        name: "setOverviewScrolling",
        function: "peerSpecSetOverviewScrolling",
        purpose: "Turns overview scroll reports on or off, with each marker's last span.",
        arguments: &[
            Field::new("enabled", Kind::Boolean),
            Field::new("endSpans", Kind::IntegersByIdentifier),
        ],
    },
    HostMessage {
        name: "setPointerMode",
        function: "peerSpecSetPointerMode",
        purpose: "Enters the Chat or your agent pointer mode (`chat`, `own_agent`) or leaves it (null). In pointer mode the frame boxes the word, element or diagram under the pointer and posts commentTarget for a click, a drag or Enter; arrow keys move the target between elements. Kept across renders until the host changes it.",
        arguments: &[Field::new("mode", Kind::String).nullable()],
    },
    HostMessage {
        name: "setPresentation",
        function: "peerSpecSetPresentation",
        purpose: "Sets the appearance (`light` or `dark`), the font stacks and the reading presentation of the host's theme: the text size in pixels (`minimumReaderSize` to `maximumReaderSize`), the line width (`narrow`, `medium`, `wide`, `full` for no maximum, or `fluid`, the clamped fluid column of the project pages, which a discussion frame uses) or an optional custom `widthPercent` (30 to 100, null selects the preset), and the line spacing (`compact` or `comfortable`), which apply to documents and discussion messages (REQ-094.3). A document frame is given the document line width and a discussion frame the discussion width. `fontFamily` is the reading font's stack. Defined by the Tauri host's shim only.",
        arguments: &[
            Field::new("appearance", Kind::String),
            Field::new("fontFamily", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("monospaceFamily", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("fontSize", Kind::Number)
                .limited("maximumReaderSize")
                .non_negative(),
            Field::new("measure", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("lineSpacing", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("widthPercent", Kind::Integer)
                .nullable()
                .non_negative(),
        ],
    },
    HostMessage {
        name: "setReaderViewport",
        function: "peerSpecSetReaderViewport",
        purpose: "Tells a frame whose host owns scrolling which part of the document is visible: the offset of its top and its height, in document CSS pixels, with the sequence of the last documentHeight scroll request the host applied (the frame keeps its own offset until the host applied its latest request). Sent when that changes. Defined by the Tauri host's shim only.",
        arguments: &[
            Field::new("y", Kind::Number)
                .limited("maximumDocumentHeight")
                .non_negative(),
            Field::new("height", Kind::Number)
                .limited("maximumGeometryMagnitude")
                .non_negative(),
            Field::new("scrollSequence", Kind::Integer).limited("maximumPlacementSequence"),
        ],
    },
    HostMessage {
        name: "zoomDiagram",
        function: "peerSpecZoomDiagram",
        purpose: "Zooms a diagram by a factor around an anchor point in its viewport.",
        arguments: &[
            Field::new("diagramID", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("factor", Kind::Number),
            Field::new("anchorX", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("anchorY", Kind::Number).limited("maximumGeometryMagnitude"),
            GENERATION_ID,
        ],
    },
];

/// One kind of frame envelope: `{ "peerSpecProtocol": <version>, "kind": <kind>, <fields> }`.
struct Envelope {
    kind: &'static str,
    purpose: &'static str,
    fields: &'static [Field],
}

/// Envelopes a sandboxed renderer frame posts to its host window.
const FRAME_TO_HOST: &[Envelope] = &[
    Envelope {
        kind: "message",
        purpose: "A renderer-to-host message (`messages`) and its payload.",
        fields: &[
            Field::new("name", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("payload", Kind::Json),
        ],
    },
    Envelope {
        kind: "ready",
        purpose: "The frame's scripts loaded. bridge names every Tauri bridge global the frame can see; it must be empty (SPEC-008 D37).",
        fields: &[Field::new("bridge", Kind::Strings).limited("maximumIdentifierBytes")],
    },
    Envelope {
        kind: "result",
        purpose: "The outcome of the host call with the same id: the function's return value, or its error.",
        fields: &[
            Field::new("id", Kind::Integer).limited("maximumPlacementSequence"),
            Field::new("ok", Kind::Boolean),
            Field::new("value", Kind::Json).nullable(),
            Field::new("error", Kind::String)
                .nullable()
                .limited("maximumDiagnosticBytes"),
        ],
    },
    Envelope {
        kind: "violation",
        purpose: "The frame's content security policy blocked a load or script (SCN-236).",
        fields: &[
            Field::new("directive", Kind::String).limited("maximumDiagnosticBytes"),
            Field::new("blockedURI", Kind::String).limited("maximumDiagnosticBytes"),
        ],
    },
];

/// Envelopes a host window posts to its sandboxed renderer frame.
const HOST_TO_FRAME: &[Envelope] = &[Envelope {
    kind: "call",
    purpose: "Calls a host message (`hostMessages`) with its arguments by name; the frame answers with a result of the same id.",
    fields: &[
        Field::new("id", Kind::Integer).limited("maximumPlacementSequence"),
        Field::new("name", Kind::String),
        Field::new("arguments", Kind::Json),
    ],
}];

fn fields_array(fields: &[Field]) -> Value {
    Value::Array(
        fields
            .iter()
            .map(|field| {
                let mut description = field.describe();
                description
                    .as_object_mut()
                    .expect("fields describe themselves as objects")
                    .insert("name".into(), Value::String(field.name.into()));
                description
            })
            .collect(),
    )
}

fn envelopes_object(envelopes: &[Envelope]) -> Value {
    Value::Object(
        envelopes
            .iter()
            .map(|envelope| {
                (
                    envelope.kind.to_owned(),
                    json!({ "purpose": envelope.purpose, "fields": fields_object(envelope.fields) }),
                )
            })
            .collect(),
    )
}

fn fields_object(fields: &[Field]) -> Value {
    Value::Object(
        fields
            .iter()
            .map(|field| (field.name.to_owned(), field.describe()))
            .collect::<Map<_, _>>(),
    )
}

/// The checked-in `renderer/protocol.json` content: pretty-printed JSON with sorted keys and a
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
    let messages: Map<_, _> = MESSAGES
        .iter()
        .map(|message| {
            (
                message.name.to_owned(),
                json!({ "purpose": message.purpose, "fields": fields_object(message.fields) }),
            )
        })
        .collect();
    let host_messages: Map<_, _> = HOST_MESSAGES
        .iter()
        .map(|message| {
            (
                message.name.to_owned(),
                json!({
                    "purpose": message.purpose,
                    "function": message.function,
                    "arguments": fields_array(message.arguments),
                }),
            )
        })
        .collect();
    let document = json!({
        "protocolVersion": PROTOCOL_VERSION,
        "hostMessages": host_messages,
        "frame": {
            "versionKey": FRAME_VERSION_KEY,
            "toHost": envelopes_object(FRAME_TO_HOST),
            "toRenderer": envelopes_object(HOST_TO_FRAME),
        },
        "references": {
            "anchor": {
                "offsetPrefix": ANCHOR_OFFSET_PREFIX,
                "slugPrefix": ANCHOR_SLUG_PREFIX,
                "slugCharacters": ANCHOR_SLUG_CHARACTERS,
            },
            "asset": {
                "attribute": ASSET_ATTRIBUTE,
                "specificationAttribute": ASSET_SPECIFICATION_ATTRIBUTE,
                "revisionAttribute": ASSET_REVISION_ATTRIBUTE,
            },
            "attachment": {
                "attribute": ATTACHMENT_ATTRIBUTE,
                "sizeAttribute": ATTACHMENT_SIZE_ATTRIBUTE,
            },
            "document": {
                "attribute": DOCUMENT_ATTRIBUTE,
                "fragmentAttribute": DOCUMENT_FRAGMENT_ATTRIBUTE,
            },
            "citation": {
                "attribute": CITATION_ATTRIBUTE,
                "lineAttribute": CITATION_LINE_ATTRIBUTE,
            },
            "external": {
                "attribute": EXTERNAL_ATTRIBUTE,
            },
            "peerToken": {
                "attribute": PEER_TOKEN_ATTRIBUTE,
                "pinAttribute": PEER_TOKEN_PIN_ATTRIBUTE,
            },
            "sideChat": {
                "attribute": SIDE_CHAT_ATTRIBUTE,
            },
            "options": {
                "attribute": OPTIONS_ATTRIBUTE,
                "optionAttribute": OPTION_ATTRIBUTE,
                "contextAttribute": OPTION_CONTEXT_ATTRIBUTE,
                "previewAttribute": OPTION_PREVIEW_ATTRIBUTE,
            },
            "sourceMessage": {
                "attribute": SOURCE_MESSAGE_ATTRIBUTE,
            },
        },
        "diagnostics": { "rejectedMessageFunction": REJECTION_REPORT_FUNCTION },
        "limits": limits,
        "records": records,
        "messages": messages,
    });
    let mut text = serde_json::to_string_pretty(&document)
        .expect("a document built from constants always serializes");
    text.push('\n');
    text
}

/// What a host makes of one envelope its sandboxed renderer frame posted (S-10).
///
/// Produced by [`check_frame_message`]. Only [`FrameMessage::RendererMessage`] and
/// [`FrameMessage::CallResult`] carry content the host acts on; it reads that content from the
/// envelope it checked. Every rejection names its reason, which the host reports instead of
/// dropping the message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum FrameMessage {
    /// The frame's scripts loaded and it sees no Tauri bridge.
    Ready,
    /// The outcome of the host call `id`.
    CallResult { id: u64, ok: bool },
    /// A renderer message of the current generation whose payload matches its schema and limits.
    RendererMessage { name: String },
    /// The frame's content security policy blocked something (SCN-236).
    Violation {
        directive: String,
        blocked_uri: String,
    },
    /// A well-formed renderer message for an earlier generation: superseded, not invalid.
    Superseded { name: String },
    /// The envelope breaks the protocol; `name` is the renderer message or envelope kind when known.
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

/// Validates an envelope a sandboxed renderer frame posted, for a host showing renderer
/// `generation`: the protocol version, the envelope kind and fields, and for a renderer message its
/// name, generation, payload schema and limits. Unknown and missing fields are rejected. The host
/// checks that the envelope came from its content frame before calling this; this function sees
/// only the data.
pub fn check_frame_message(envelope: &Value, generation: &str) -> FrameMessage {
    let Some(object) = envelope.as_object() else {
        return rejected(None, "it is not an object");
    };
    if object.get(FRAME_VERSION_KEY) != Some(&json!(PROTOCOL_VERSION)) {
        return rejected(
            None,
            format!("it does not carry {FRAME_VERSION_KEY} {PROTOCOL_VERSION}"),
        );
    }
    let Some(kind) = object.get("kind").and_then(Value::as_str) else {
        return rejected(None, "it has no kind");
    };
    let Some(definition) = FRAME_TO_HOST.iter().find(|envelope| envelope.kind == kind) else {
        return rejected(
            None,
            format!("its kind {kind:?} is not one a frame may post"),
        );
    };
    if let Err(reason) = check_fields(object, definition.fields, &[FRAME_VERSION_KEY, "kind"]) {
        return rejected(Some(kind), reason);
    }
    let text = |field: &str| object[field].as_str().unwrap_or_default().to_owned();
    match kind {
        "ready" => {
            let bridge: Vec<&str> = object["bridge"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            if bridge.is_empty() {
                FrameMessage::Ready
            } else {
                rejected(
                    Some(kind),
                    format!(
                        "the content frame can reach the Tauri bridge ({})",
                        bridge.join(", ")
                    ),
                )
            }
        }
        "result" => FrameMessage::CallResult {
            id: object["id"].as_u64().unwrap_or_default(),
            ok: object["ok"].as_bool().unwrap_or_default(),
        },
        "violation" => FrameMessage::Violation {
            directive: text("directive"),
            blocked_uri: text("blockedURI"),
        },
        _ => check_renderer_message(&text("name"), &object["payload"], generation),
    }
}

fn check_renderer_message(name: &str, payload: &Value, generation: &str) -> FrameMessage {
    let Some(message) = MESSAGES.iter().find(|message| message.name == name) else {
        return rejected(Some(name), "it is not defined in the renderer protocol");
    };
    let Some(payload) = payload.as_object() else {
        return rejected(Some(name), "its payload is not an object");
    };
    match payload.get("generation").and_then(Value::as_str) {
        None => rejected(Some(name), "its payload has no generation"),
        Some(sent) if sent != generation => FrameMessage::Superseded {
            name: name.to_owned(),
        },
        Some(_) => match check_fields(payload, message.fields, &[])
            .and_then(|()| check_meaning(name, payload))
        {
            Ok(()) => FrameMessage::RendererMessage {
                name: name.to_owned(),
            },
            Err(reason) => rejected(Some(name), reason),
        },
    }
}

/// Rules a message must meet beyond its fields' types and limits. A document link names a path
/// and, optionally, a heading anchor of the one anchor grammar; the host still resolves the path
/// against the specification's inventory. A comment target and a pointer-mode request name a
/// known mode and target kind.
fn check_meaning(name: &str, payload: &Map<String, Value>) -> Result<(), String> {
    match name {
        "openDocumentLink" => check_document_link(payload),
        "copyMessage" if payload["messageID"].as_str().unwrap_or_default().is_empty() => {
            Err("messageID is empty".into())
        }
        "openExternalLink" => {
            checked_external_url(payload["url"].as_str().unwrap_or_default()).map(|_| ())
        }
        "linkMenu" => check_link_menu(payload),
        "messageSelection" => check_message_selection(payload),
        "openSideChat"
            if payload["conversationID"]
                .as_str()
                .unwrap_or_default()
                .is_empty() =>
        {
            Err("conversationID is empty".into())
        }
        "openFileCitation" => {
            let path = payload["path"].as_str().unwrap_or_default();
            if path.is_empty() || path.chars().any(char::is_control) {
                return Err("path is empty or holds a control character".into());
            }
            if payload["line"].as_u64() == Some(0) {
                return Err("line must be positive".into());
            }
            Ok(())
        }
        "commentTarget" => {
            one_of("mode", &payload["mode"], POINTER_MODES)?;
            one_of("kind", &payload["kind"], COMMENT_TARGET_KINDS)?;
            let place = &payload["diagramPlace"];
            if place.is_null() {
                return Ok(());
            }
            if payload["kind"] != "diagram" {
                return Err("diagramPlace names a place on a diagram only".into());
            }
            if place["width"].is_null() != place["height"].is_null() {
                return Err("diagramPlace has a width and a height, or neither".into());
            }
            Ok(())
        }
        "showInstructions" | "forkFromMessage"
            if payload["messageID"].as_str().unwrap_or_default().is_empty() =>
        {
            Err("messageID is empty".into())
        }
        "openAttachment" => {
            if payload["messageID"].as_str().unwrap_or_default().is_empty() {
                return Err("messageID is empty".into());
            }
            let digest = payload["digest"].as_str().unwrap_or_default();
            if digest.len() != 64
                || !digest
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            {
                return Err("digest must be 64 lowercase hexadecimal digits".into());
            }
            Ok(())
        }
        "chooseOptions" => {
            if payload["messageID"].as_str().unwrap_or_default().is_empty() {
                return Err("messageID is empty".into());
            }
            let mut indices: Vec<u64> = payload["indices"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_u64)
                .collect();
            if indices.is_empty() || indices.iter().any(|index| *index >= MAXIMUM_OPTIONS) {
                return Err(format!(
                    "indices must name 1 to {MAXIMUM_OPTIONS} options below {MAXIMUM_OPTIONS}"
                ));
            }
            let count = indices.len();
            indices.sort_unstable();
            indices.dedup();
            if indices.len() != count {
                return Err("indices name an option twice".into());
            }
            Ok(())
        }
        "chooseOtherOption" if payload["messageID"].as_str().unwrap_or_default().is_empty() => {
            Err("messageID is empty".into())
        }
        "sendSuggestedReply" => {
            if payload["messageID"].as_str().unwrap_or_default().is_empty() {
                return Err("messageID is empty".into());
            }
            if payload["index"].as_u64().is_none() {
                return Err("index must be a non-negative integer".into());
            }
            Ok(())
        }
        "runFailureAction" => {
            if payload["runID"].as_str().unwrap_or_default().is_empty() {
                return Err("runID is empty".into());
            }
            one_of("action", &payload["action"], RUN_FAILURE_ACTIONS)
        }
        "pointerModeRequest" if !payload["mode"].is_null() => {
            one_of("mode", &payload["mode"], POINTER_MODES)
        }
        _ => Ok(()),
    }
}

/// The pointer modes of `setPointerMode`, `pointerModeRequest` and `commentTarget` (REQ-090).
const POINTER_MODES: &[&str] = &["chat", "own_agent"];
/// What a `commentTarget` names: a word, a dragged selection, the smallest source-mapped element,
/// or a whole diagram.
const COMMENT_TARGET_KINDS: &[&str] = &["word", "selection", "element", "diagram"];
/// What a `runFailureAction` asks for.
const RUN_FAILURE_ACTIONS: &[&str] = &["retry", "newSession", "openSettings", "dismiss"];

fn one_of(field: &str, value: &Value, allowed: &[&str]) -> Result<(), String> {
    match value.as_str() {
        Some(text) if allowed.contains(&text) => Ok(()),
        _ => Err(format!("{field} is not one of {}", allowed.join(", "))),
    }
}

fn check_document_link(payload: &Map<String, Value>) -> Result<(), String> {
    let path = payload["path"].as_str().unwrap_or_default();
    if path.is_empty() || path.chars().any(char::is_control) {
        return Err("path is empty or holds a control character".into());
    }
    match payload["fragment"].as_str() {
        Some(fragment) => HeadingAnchor::parse(fragment)
            .map(|_| ())
            .map_err(|error| format!("fragment is not a heading anchor: {error}")),
        None => Ok(()),
    }
}

/// A message selection names a message with a non-empty excerpt, or with `tooLong` and no excerpt,
/// or is the clearing message that names no message and nothing else.
fn check_message_selection(payload: &Map<String, Value>) -> Result<(), String> {
    let too_long = payload["tooLong"].as_bool().unwrap_or_default();
    if payload["messageID"].is_null() {
        return if payload["excerpt"].is_null() && !too_long && payload["geometry"].is_null() {
            Ok(())
        } else {
            Err("a selection without a message carries no excerpt, geometry or tooLong".into())
        };
    }
    if payload["messageID"].as_str().unwrap_or_default().is_empty() {
        return Err("messageID is empty".into());
    }
    match (payload["excerpt"].as_str(), too_long) {
        (Some(excerpt), false) if !excerpt.trim().is_empty() => Ok(()),
        (None, true) => Ok(()),
        _ => Err("a selection carries either a non-empty excerpt or tooLong".into()),
    }
}

/// A link menu names what its link opens, in the terms of the message that follows the link.
fn check_link_menu(payload: &Map<String, Value>) -> Result<(), String> {
    one_of("kind", &payload["kind"], LINK_MENU_KINDS)?;
    let target = payload["target"].as_str().unwrap_or_default();
    match payload["kind"].as_str() {
        Some("external") => checked_external_url(target).map(|_| ()),
        Some("document") => check_document_link(&Map::from_iter([
            ("path".to_owned(), json!(target)),
            ("fragment".to_owned(), payload["fragment"].clone()),
        ])),
        _ => {
            if target.is_empty() || target.chars().any(char::is_control) {
                return Err("target is empty or holds a control character".into());
            }
            if payload["line"].as_u64().is_none_or(|line| line == 0) {
                return Err("line must be positive".into());
            }
            Ok(())
        }
    }
}

/// What a `linkMenu` can open: a document of the specification, a file citation or an external link.
const LINK_MENU_KINDS: &[&str] = &["document", "citation", "external"];

/// The external link `value` names, or why it is refused. Only web pages (`http`, `https`) and mail
/// addresses (`mailto`) are external links; any other scheme (`file`, `javascript`, `data`, an
/// application's own) stays inert. The scheme is compared without regard to case. A web link names
/// a host and no user information (`https://trusted.example@other.example` would read as the
/// first host and open the second), and no link holds white space, a control character or a
/// backslash. This is the one grammar: the renderer checks the same rules before it keeps the
/// reference (`renderer/renderer.js`), and the host checks again before it opens anything.
pub fn checked_external_url(value: &str) -> Result<&str, String> {
    if value.is_empty() || value.len() as u64 > MAXIMUM_EXTERNAL_URL_BYTES {
        return Err(format!(
            "the link is empty or longer than {MAXIMUM_EXTERNAL_URL_BYTES} bytes"
        ));
    }
    if value
        .chars()
        .any(|character| character.is_whitespace() || character.is_control() || character == '\\')
    {
        return Err("the link holds white space, a control character or a backslash".into());
    }
    let (scheme, rest) = value
        .split_once(':')
        .ok_or_else(|| "the link has no scheme".to_owned())?;
    if scheme.eq_ignore_ascii_case("mailto") {
        return if rest.is_empty() || rest.starts_with(['?', '#']) {
            Err("the mail link names no address".into())
        } else {
            Ok(value)
        };
    }
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")) {
        return Err(format!(
            "the scheme {scheme:?} is not http, https or mailto"
        ));
    }
    let authority = rest
        .strip_prefix("//")
        .ok_or_else(|| "the web link has no host".to_owned())?
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return Err("the web link names no host, or carries user information".into());
    }
    Ok(value)
}

fn limit(name: &str) -> u64 {
    LIMITS
        .iter()
        .find(|(limit, _)| *limit == name)
        .map(|(_, value)| *value)
        .expect("field limits name declared limits (checked by a test)")
}

/// Checks that `object` has exactly `fields` (plus the `envelope` keys) and that each value fits
/// its field.
fn check_fields(
    object: &Map<String, Value>,
    fields: &[Field],
    envelope: &[&str],
) -> Result<(), String> {
    if let Some(unknown) = object
        .keys()
        .find(|key| !envelope.contains(&key.as_str()) && !fields.iter().any(|f| f.name == *key))
    {
        return Err(format!("it has the unknown field {unknown:?}"));
    }
    for field in fields {
        let value = object
            .get(field.name)
            .ok_or_else(|| format!("{} is missing", field.name))?;
        check_value(field, value)?;
    }
    Ok(())
}

fn check_value(field: &Field, value: &Value) -> Result<(), String> {
    let name = field.name;
    if value.is_null() {
        return if field.nullable {
            Ok(())
        } else {
            Err(format!("{name} is null"))
        };
    }
    let bound = field.limit.map(limit);
    let within = |amount: u64, what: &str| match bound {
        Some(maximum) if amount > maximum => {
            Err(format!("{name} {what} {amount}, more than {maximum}"))
        }
        _ => Ok(()),
    };
    match field.kind {
        Kind::String => {
            let text = value
                .as_str()
                .ok_or_else(|| format!("{name} is not a string"))?;
            if field.characters {
                within(text.chars().count() as u64, "has a character count of")
            } else {
                within(text.len() as u64, "has a length of")
            }
        }
        Kind::Integer => {
            let number = whole_number(value).ok_or_else(|| {
                format!("{name} is not a whole number from 0 to {MAXIMUM_PLACEMENT_SEQUENCE}")
            })?;
            within(number, "is")
        }
        Kind::Number => {
            let number = value
                .as_f64()
                .ok_or_else(|| format!("{name} is not a number"))?;
            match bound {
                _ if field.non_negative && number < 0.0 => {
                    Err(format!("{name} is {number}, less than 0"))
                }
                Some(maximum) if number.abs() > maximum as f64 => {
                    Err(format!("{name} is {number}, beyond {maximum}"))
                }
                _ => Ok(()),
            }
        }
        Kind::Fraction => match value.as_f64() {
            Some(number) if (0.0..=1.0).contains(&number) => Ok(()),
            _ => Err(format!("{name} is not a number from 0 to 1")),
        },
        Kind::Boolean => value
            .is_boolean()
            .then_some(())
            .ok_or_else(|| format!("{name} is not a boolean")),
        Kind::Strings => {
            let items = value
                .as_array()
                .ok_or_else(|| format!("{name} is not an array"))?;
            for item in items {
                let text = item
                    .as_str()
                    .ok_or_else(|| format!("{name} has an item that is not a string"))?;
                within(text.len() as u64, "has an item with a length of")?;
            }
            Ok(())
        }
        Kind::Integers => {
            let items = value
                .as_array()
                .ok_or_else(|| format!("{name} is not an array"))?;
            within(items.len() as u64, "has a count of")?;
            if items.iter().all(|item| whole_number(item).is_some()) {
                Ok(())
            } else {
                Err(format!("{name} has an item that is not a whole number"))
            }
        }
        Kind::Record(record) => check_record(name, record, value),
        Kind::Records(record) => {
            let items = value
                .as_array()
                .ok_or_else(|| format!("{name} is not an array"))?;
            within(items.len() as u64, "has a count of")?;
            items
                .iter()
                .try_for_each(|item| check_record(name, record, item))
        }
        Kind::RecordsByIdentifier(record) => value
            .as_object()
            .ok_or_else(|| format!("{name} is not an object"))?
            .values()
            .try_for_each(|item| check_record(name, record, item)),
        Kind::IntegersByIdentifier => {
            let entries = value
                .as_object()
                .ok_or_else(|| format!("{name} is not an object"))?;
            if entries.values().all(|item| whole_number(item).is_some()) {
                Ok(())
            } else {
                Err(format!("{name} has a value that is not a whole number"))
            }
        }
        Kind::Json => Ok(()),
    }
}

fn check_record(field: &str, record: &str, value: &Value) -> Result<(), String> {
    let fields = RECORDS
        .iter()
        .find(|candidate| candidate.name == record)
        .expect("record kinds name declared records (checked by a test)")
        .fields;
    let object = value
        .as_object()
        .ok_or_else(|| format!("{field} is not an object"))?;
    check_fields(object, fields, &[]).map_err(|reason| format!("{field}: {reason}"))
}

/// A JSON number that is a whole number a JavaScript number holds exactly.
fn whole_number(value: &Value) -> Option<u64> {
    if let Some(number) = value.as_u64() {
        return (number <= MAXIMUM_PLACEMENT_SEQUENCE).then_some(number);
    }
    let number = value.as_f64()?;
    (number >= 0.0 && number.fract() == 0.0 && number <= MAXIMUM_PLACEMENT_SEQUENCE as f64)
        .then_some(number as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const UPDATE_VARIABLE: &str = "PEER_SPEC_UPDATE_RENDERER_PROTOCOL";

    fn checked_in_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../renderer/protocol.json")
    }

    /// Fails with the expected content when `renderer/protocol.json` differs from the constants.
    /// With `PEER_SPEC_UPDATE_RENDERER_PROTOCOL=1` it rewrites the file instead.
    #[test]
    fn checked_in_protocol_matches_the_constants() {
        let expected = document();
        let path = checked_in_path();
        if std::env::var_os(UPDATE_VARIABLE).is_some() {
            std::fs::write(&path, &expected).expect("renderer/protocol.json is writable");
            return;
        }
        let actual = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(
            actual == expected,
            "renderer/protocol.json differs from the constants in renderer_protocol.rs. Regenerate it with \
             `{UPDATE_VARIABLE}=1 ./scripts/test-core.sh -p peer-spec-core renderer_protocol`. Expected content:\n{expected}"
        );
    }

    /// Every field of every record, message, host message and envelope.
    fn all_fields() -> impl Iterator<Item = &'static Field> {
        RECORDS
            .iter()
            .flat_map(|record| record.fields)
            .chain(MESSAGES.iter().flat_map(|message| message.fields))
            .chain(HOST_MESSAGES.iter().flat_map(|message| message.arguments))
            .chain(
                FRAME_TO_HOST
                    .iter()
                    .chain(HOST_TO_FRAME)
                    .flat_map(|envelope| envelope.fields),
            )
    }

    #[test]
    fn every_field_limit_names_a_declared_limit() {
        let declared: Vec<_> = LIMITS.iter().map(|(name, _)| *name).collect();
        for field in all_fields() {
            if let Some(limit) = field.limit {
                assert!(declared.contains(&limit), "{} names {limit}", field.name);
            }
        }
    }

    /// The other direction of the drift check: every host message names a function one of the
    /// shared renderer's scripts defines, so a renamed renderer function fails here, not at run time.
    #[test]
    fn every_host_message_calls_a_renderer_function() {
        let renderer = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../renderer");
        // `hosts/tauri.js` defines the functions only the Tauri host's shim implements.
        let scripts: String = [
            "renderer.js",
            "diagram-viewport.js",
            "host-bridge.js",
            "hosts/tauri.js",
        ]
        .iter()
        .map(|name| std::fs::read_to_string(renderer.join(name)).expect("renderer script"))
        .collect();
        for message in HOST_MESSAGES {
            let function = message.function;
            // host-bridge.js defines the rejection report under the name protocol.json gives it.
            let definition = if function == REJECTION_REPORT_FUNCTION {
                "window[protocol.diagnostics.rejectedMessageFunction] =".to_owned()
            } else {
                format!("window.{function} =")
            };
            assert!(
                scripts.contains(&definition),
                "{} calls {function}, which no renderer script defines",
                message.name
            );
        }
    }

    fn message(payload: Value) -> Value {
        json!({ "peerSpecProtocol": 1, "kind": "message", "name": "contentHeight", "payload": payload })
    }

    #[test]
    fn a_frame_message_of_the_current_generation_is_accepted() {
        assert_eq!(
            check_frame_message(&message(json!({ "generation": "3", "height": 120.5 })), "3"),
            FrameMessage::RendererMessage {
                name: "contentHeight".into()
            }
        );
        assert_eq!(
            check_frame_message(
                &json!({ "peerSpecProtocol": 1, "kind": "ready", "bridge": [] }),
                "3"
            ),
            FrameMessage::Ready
        );
    }

    #[test]
    fn an_earlier_generation_is_superseded_not_rejected() {
        assert_eq!(
            check_frame_message(&message(json!({ "generation": "2", "height": 120 })), "3"),
            FrameMessage::Superseded {
                name: "contentHeight".into()
            }
        );
    }

    #[test]
    fn frame_envelopes_that_break_the_protocol_are_rejected_with_a_reason() {
        let rejection = |envelope: Value| match check_frame_message(&envelope, "3") {
            FrameMessage::Rejected { name, reason } => (name, reason),
            other => panic!("{envelope} was not rejected: {other:?}"),
        };
        // Out of the protocol's limits.
        let (name, reason) = rejection(message(
            json!({ "generation": "3", "height": MAXIMUM_DOCUMENT_HEIGHT + 1 }),
        ));
        assert_eq!(name.as_deref(), Some("contentHeight"));
        assert!(reason.contains("height"), "{reason}");
        // A field the schema does not name.
        let (_, reason) = rejection(message(
            json!({ "generation": "3", "height": 1, "script": "x" }),
        ));
        assert!(reason.contains("\"script\""), "{reason}");
        // A message name the renderer never sends.
        let (name, _) = rejection(json!({
            "peerSpecProtocol": 1, "kind": "message", "name": "invoke", "payload": { "generation": "3" }
        }));
        assert_eq!(name.as_deref(), Some("invoke"));
        // Another protocol version, and a kind only the host may post.
        rejection(json!({ "peerSpecProtocol": 2, "kind": "ready", "bridge": [] }));
        rejection(
            json!({ "peerSpecProtocol": 1, "kind": "call", "id": 1, "name": "render", "arguments": {} }),
        );
        // A nested record checked against its own schema.
        let (_, reason) = rejection(json!({
            "peerSpecProtocol": 1, "kind": "message", "name": "inlineSlots",
            "payload": { "generation": "3", "viewportWidth": 10, "viewportHeight": 10,
                         "slots": [{ "id": "a", "x": 0, "y": 0, "width": -1 }] }
        }));
        assert!(
            reason.contains("slots") && reason.contains("height"),
            "{reason}"
        );
        // A frame that can see the Tauri bridge (D37).
        let (_, reason) = rejection(json!({
            "peerSpecProtocol": 1, "kind": "ready", "bridge": ["__TAURI_INTERNALS__"]
        }));
        assert!(reason.contains("__TAURI_INTERNALS__"), "{reason}");
    }

    #[test]
    fn a_document_link_is_checked_for_its_path_and_its_heading_anchor() {
        let link = |path: &str, fragment: Value| {
            check_frame_message(
                &json!({ "peerSpecProtocol": 1, "kind": "message", "name": "openDocumentLink",
                         "payload": { "generation": "3", "path": path, "fragment": fragment } }),
                "3",
            )
        };
        let accepted = FrameMessage::RendererMessage {
            name: "openDocumentLink".into(),
        };
        assert_eq!(link("design.md", json!(null)), accepted);
        assert_eq!(link("docs/Über.md", json!("md-ziele")), accepted);
        assert_eq!(link("design.md", json!("h-120")), accepted);
        for (path, fragment) in [
            ("", json!(null)),
            ("design\n.md", json!(null)),
            ("design.md", json!("ziele")),
            ("design.md", json!("md-has space")),
            ("design.md", json!("h-007")),
        ] {
            assert!(
                matches!(link(path, fragment.clone()), FrameMessage::Rejected { .. }),
                "{path:?} {fragment}"
            );
        }
    }

    /// Only web pages and mail addresses are external links; anything that could run code, reach
    /// a local file or hide the real host behind user information stays inert.
    #[test]
    fn only_web_and_mail_links_without_user_information_are_external_links() {
        for accepted in [
            "https://example.com",
            "HTTP://Example.com/a/b?c=d#e",
            "https://example.com:8443/x",
            "mailto:someone@example.com?subject=Hi",
            "MAILTO:someone@example.com",
        ] {
            assert_eq!(checked_external_url(accepted), Ok(accepted), "{accepted}");
        }
        let too_long = format!("https://example.com/{}", "a".repeat(2_048));
        for refused in [
            "",
            "example.com",
            "javascript:alert(1)",
            "file:///C:/Windows/notepad.exe",
            "data:text/html,x",
            "vscode://open?file=x",
            "https:example.com",
            "https://",
            "https:///path",
            "https://trusted.example@evil.example/",
            "https://example.com/a b",
            "https://example.com/a\nb",
            "https://example.com\\evil",
            "mailto:",
            "mailto:?subject=x",
            too_long.as_str(),
        ] {
            assert!(checked_external_url(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn an_external_link_and_a_link_menu_are_checked_for_what_they_open() {
        let post = |name: &str, payload: Value| {
            check_frame_message(
                &json!({ "peerSpecProtocol": 1, "kind": "message", "name": name, "payload": payload }),
                "3",
            )
        };
        let accepted = |name: &str| FrameMessage::RendererMessage { name: name.into() };
        assert_eq!(
            post(
                "openExternalLink",
                json!({ "generation": "3", "url": "https://example.com/a" })
            ),
            accepted("openExternalLink")
        );
        assert!(matches!(
            post(
                "openExternalLink",
                json!({ "generation": "3", "url": "javascript:alert(1)" })
            ),
            FrameMessage::Rejected { .. }
        ));
        let menu = |kind: &str, target: &str, fragment: Value, line: Value| {
            post(
                "linkMenu",
                json!({ "generation": "3", "kind": kind, "target": target, "fragment": fragment,
                        "line": line, "x": 0.25, "y": 0.5 }),
            )
        };
        assert_eq!(
            menu("document", "design.md", json!("md-goals"), json!(null)),
            accepted("linkMenu")
        );
        assert_eq!(
            menu("citation", "../src/lib.rs", json!(null), json!(1)),
            accepted("linkMenu")
        );
        assert_eq!(
            menu("external", "mailto:a@example.com", json!(null), json!(null)),
            accepted("linkMenu")
        );
        for (kind, target, fragment, line) in [
            ("other", "design.md", json!(null), json!(null)),
            ("document", "", json!(null), json!(null)),
            ("document", "design.md", json!("goals"), json!(null)),
            ("citation", "../src/lib.rs", json!(null), json!(null)),
            ("citation", "../src/lib.rs", json!(null), json!(0)),
            ("external", "file:///etc/passwd", json!(null), json!(null)),
        ] {
            assert!(
                matches!(
                    menu(kind, target, fragment, line),
                    FrameMessage::Rejected { .. }
                ),
                "{kind} {target}"
            );
        }
    }

    #[test]
    fn a_file_citation_requires_a_bounded_path_positive_line_and_current_generation() {
        let citation = |path: &str, line: Value, generation: &str| {
            check_frame_message(
                &json!({ "peerSpecProtocol": 1, "kind": "message", "name": "openFileCitation",
                         "payload": { "generation": generation, "path": path, "line": line } }),
                "3",
            )
        };
        assert!(matches!(
            citation("src/Über.rs", json!(42), "3"),
            FrameMessage::RendererMessage { .. }
        ));
        assert!(matches!(
            citation("src/a.rs", json!(42), "2"),
            FrameMessage::Superseded { .. }
        ));
        for (path, line) in [
            ("", json!(1)),
            ("src/a\n.rs", json!(1)),
            ("src/a.rs", json!(0)),
            ("src/a.rs", json!(-1)),
            ("src/a.rs", json!(1.5)),
            ("src/a.rs", json!(u64::from(u32::MAX) + 1)),
        ] {
            assert!(matches!(
                citation(path, line, "3"),
                FrameMessage::Rejected { .. }
            ));
        }
        assert!(matches!(
            citation(&"a".repeat(4097), json!(1), "3"),
            FrameMessage::Rejected { .. }
        ));
    }

    #[test]
    fn a_comment_target_names_a_known_mode_and_kind() {
        let target = |mode: &str, kind: &str| {
            check_frame_message(
                &json!({ "peerSpecProtocol": 1, "kind": "message", "name": "commentTarget",
                    "payload": { "generation": "3", "mode": mode, "kind": kind,
                        "selection": { "startSpan": 2, "startOffset": 4, "endSpan": 2, "endOffset": 9 },
                        "geometry": null, "diagramPlace": null } }),
                "3",
            )
        };
        assert!(matches!(
            target("own_agent", "word"),
            FrameMessage::RendererMessage { .. }
        ));
        assert!(matches!(
            target("own_agent", "diagram"),
            FrameMessage::RendererMessage { .. }
        ));
        // Edit is no pointer mode (SPEC-020 D3).
        assert!(matches!(
            target("edit", "word"),
            FrameMessage::Rejected { .. }
        ));
        assert!(matches!(
            target("agent", "word"),
            FrameMessage::Rejected { .. }
        ));
        assert!(matches!(
            target("chat", "block"),
            FrameMessage::Rejected { .. }
        ));
        let request = |mode: Value| {
            check_frame_message(
                &json!({ "peerSpecProtocol": 1, "kind": "message", "name": "pointerModeRequest",
                    "payload": { "generation": "3", "mode": mode } }),
                "3",
            )
        };
        assert!(matches!(
            request(json!("chat")),
            FrameMessage::RendererMessage { .. }
        ));
        assert!(matches!(
            request(json!(null)),
            FrameMessage::RendererMessage { .. }
        ));
        assert!(matches!(
            request(json!("pointer")),
            FrameMessage::Rejected { .. }
        ));
    }

    #[test]
    fn a_focused_placement_carries_the_open_pin_only_as_a_checked_rectangle() {
        let placement = |pin: Value| {
            check_frame_message(
                &json!({ "peerSpecProtocol": 1, "kind": "message", "name": "focusedDiscussionPlacement",
                    "payload": { "generation": "3", "sequence": 1, "markerID": "a", "markerIDs": ["a"],
                                 "geometry": null, "inlineGeometry": null, "pin": pin } }),
                "3",
            )
        };
        let pin = json!({ "x": 410.5, "y": 1200, "width": 20, "height": 20, "columnRight": 620 });
        assert!(matches!(
            placement(json!(null)),
            FrameMessage::RendererMessage { .. }
        ));
        assert!(matches!(
            placement(pin.clone()),
            FrameMessage::RendererMessage { .. }
        ));
        let mut negative = pin.clone();
        negative["width"] = json!(-1);
        assert!(matches!(placement(negative), FrameMessage::Rejected { .. }));
        let mut incomplete = pin;
        incomplete.as_object_mut().unwrap().remove("columnRight");
        assert!(matches!(
            placement(incomplete),
            FrameMessage::Rejected { .. }
        ));
    }

    #[test]
    fn a_tall_document_keeps_its_full_scroll_range() {
        let overview = |offset: u64, viewport: u64, height: u64| {
            check_frame_message(
                &json!({ "peerSpecProtocol": 1, "kind": "message", "name": "scrollOverview",
                    "payload": { "generation": "3", "offset": offset, "viewport": viewport,
                        "height": height, "markers": { "note": { "start": 0.95, "end": 1.0 } },
                        "requestID": null } }),
                "3",
            )
        };
        let height = 1_226_327;
        assert!(matches!(
            overview(height - 800, 800, height),
            FrameMessage::RendererMessage { .. }
        ));
        assert!(matches!(
            overview(0, height, height),
            FrameMessage::RendererMessage { .. }
        ));
        assert!(matches!(
            overview(0, 800, MAXIMUM_DOCUMENT_HEIGHT + 1),
            FrameMessage::Rejected { .. }
        ));
    }

    #[test]
    fn a_negative_document_height_is_rejected() {
        let report = |height: f64| {
            check_frame_message(
                &json!({ "peerSpecProtocol": 1, "kind": "message", "name": "documentHeight",
                    "payload": { "generation": "3", "sequence": 1, "height": height, "scrollTo": null, "smooth": false } }),
                "3",
            )
        };
        assert!(matches!(report(0.0), FrameMessage::RendererMessage { .. }));
        assert!(matches!(report(-1.0), FrameMessage::Rejected { .. }));
    }

    #[test]
    fn every_record_reference_names_a_declared_record() {
        let records: Vec<_> = RECORDS.iter().map(|record| record.name).collect();
        for field in all_fields() {
            if let Kind::Record(name) | Kind::Records(name) | Kind::RecordsByIdentifier(name) =
                field.kind
            {
                assert!(records.contains(&name), "{} names {name}", field.name);
            }
        }
    }

    /// The renderer accepts exactly the text sizes the saved reading preference allows.
    #[test]
    fn the_reader_size_limits_are_the_preference_range() {
        assert_eq!(
            (MINIMUM_READER_SIZE, MAXIMUM_READER_SIZE),
            (
                u64::from(*crate::preferences::READER_SIZE.start()),
                u64::from(*crate::preferences::READER_SIZE.end())
            )
        );
    }

    #[test]
    fn the_message_names_are_those_the_renderer_and_the_tauri_shim_send() {
        let names: Vec<_> = MESSAGES.iter().map(|message| message.name).collect();
        assert_eq!(
            names,
            [
                "commentTarget",
                "contentHeight",
                "copyCode",
                "copyMessage",
                "cycleFocus",
                "diagramViewports",
                "discussionMarker",
                "documentHeight",
                "escape",
                "focusedDiscussionPlacement",
                "forkFromMessage",
                "inlineSlots",
                "linkMenu",
                "messageSelection",
                "openDocumentLink",
                "openExternalLink",
                "openFileCitation",
                "openForkSource",
                "openSideChat",
                "pointerModeRequest",
                "repairDiagram",
                "showInstructions",
                "sendSuggestedReply",
                "chooseOptions",
                "chooseOtherOption",
                "openAttachment",
                "runFailureAction",
                "scrollOverview",
                "shortcut",
                "sourceSelection",
            ]
        );
    }

    #[test]
    fn a_copy_request_names_its_copy_and_bounded_text_or_a_message() {
        let check = |name: &str, payload: Value| {
            check_frame_message(
                &json!({ "peerSpecProtocol": 1, "kind": "message", "name": name, "payload": payload }),
                "3",
            )
        };
        assert!(matches!(
            check(
                "copyCode",
                json!({ "generation": "3", "copyID": 1, "text": "let x = 1;" })
            ),
            FrameMessage::RendererMessage { .. }
        ));
        assert!(matches!(
            check(
                "copyMessage",
                json!({ "generation": "3", "copyID": 2, "messageID": "m-1" })
            ),
            FrameMessage::RendererMessage { .. }
        ));
        let too_long = "x".repeat(MAXIMUM_COPY_TEXT_BYTES as usize + 1);
        for (name, payload) in [
            (
                "copyCode",
                json!({ "generation": "3", "copyID": 1, "text": too_long }),
            ),
            (
                "copyCode",
                json!({ "generation": "3", "copyID": -1, "text": "x" }),
            ),
            ("copyCode", json!({ "generation": "3", "text": "x" })),
            (
                "copyMessage",
                json!({ "generation": "3", "copyID": 1, "messageID": "" }),
            ),
            (
                "copyMessage",
                json!({ "generation": "3", "copyID": 1, "messageID": null }),
            ),
        ] {
            assert!(
                matches!(check(name, payload.clone()), FrameMessage::Rejected { .. }),
                "{name} {payload}"
            );
        }
        assert!(matches!(
            check(
                "copyMessage",
                json!({ "generation": "2", "copyID": 1, "messageID": "m-1" })
            ),
            FrameMessage::Superseded { .. }
        ));
    }

    #[test]
    fn message_controls_name_a_current_bounded_message() {
        for name in ["showInstructions", "forkFromMessage"] {
            message_control_names_a_current_bounded_message(name);
        }
    }

    fn message_control_names_a_current_bounded_message(name: &str) {
        let check = |payload: Value| {
            check_frame_message(
                &json!({ "peerSpecProtocol": 1, "kind": "message", "name": name, "payload": payload }),
                "3",
            )
        };
        assert!(matches!(
            check(json!({ "generation": "3", "messageID": "m-1" })),
            FrameMessage::RendererMessage { .. }
        ));
        for message in [json!(""), json!(null), json!("x".repeat(1025))] {
            assert!(matches!(
                check(json!({ "generation": "3", "messageID": message })),
                FrameMessage::Rejected { .. }
            ));
        }
        assert!(matches!(
            check(json!({ "generation": "2", "messageID": "m-1" })),
            FrameMessage::Superseded { .. }
        ));
    }

    /// SPEC-034 D10: a choice names its answer and one to four distinct options in range.
    #[test]
    fn an_option_choice_names_its_message_and_distinct_options_in_range() {
        let check = |name: &str, payload: Value| {
            check_frame_message(
                &json!({ "peerSpecProtocol": 1, "kind": "message", "name": name, "payload": payload }),
                "3",
            )
        };
        for (name, payload) in [
            (
                "chooseOptions",
                json!({ "generation": "3", "messageID": "m-1", "indices": [0, 3] }),
            ),
            (
                "chooseOtherOption",
                json!({ "generation": "3", "messageID": "m-1" }),
            ),
        ] {
            assert!(
                matches!(
                    check(name, payload.clone()),
                    FrameMessage::RendererMessage { .. }
                ),
                "{payload}"
            );
        }
        for (name, payload) in [
            (
                "chooseOptions",
                json!({ "generation": "3", "messageID": "m-1", "indices": [] }),
            ),
            (
                "chooseOptions",
                json!({ "generation": "3", "messageID": "m-1", "indices": [1, 1] }),
            ),
            (
                "chooseOptions",
                json!({ "generation": "3", "messageID": "m-1", "indices": [4] }),
            ),
            (
                "chooseOptions",
                json!({ "generation": "3", "messageID": "m-1", "indices": [0, 1, 2, 3, 0] }),
            ),
            (
                "chooseOptions",
                json!({ "generation": "3", "messageID": "m-1", "indices": [-1] }),
            ),
            (
                "chooseOptions",
                json!({ "generation": "3", "messageID": "", "indices": [0] }),
            ),
            (
                "chooseOtherOption",
                json!({ "generation": "3", "messageID": "" }),
            ),
        ] {
            assert!(
                matches!(check(name, payload.clone()), FrameMessage::Rejected { .. }),
                "{payload}"
            );
        }
    }

    #[test]
    fn a_suggested_reply_names_its_message_and_a_bounded_position() {
        let check = |payload: Value| {
            check_frame_message(
                &json!({ "peerSpecProtocol": 1, "kind": "message", "name": "sendSuggestedReply", "payload": payload }),
                "3",
            )
        };
        assert!(matches!(
            check(json!({ "generation": "3", "messageID": "m-1", "index": 2 })),
            FrameMessage::RendererMessage { .. }
        ));
        for payload in [
            json!({ "generation": "3", "messageID": "", "index": 0 }),
            json!({ "generation": "3", "messageID": "m-1", "index": -1 }),
            json!({ "generation": "3", "messageID": "m-1" }),
        ] {
            assert!(
                matches!(check(payload.clone()), FrameMessage::Rejected { .. }),
                "{payload}"
            );
        }
        assert!(matches!(
            check(json!({ "generation": "2", "messageID": "m-1", "index": 0 })),
            FrameMessage::Superseded { .. }
        ));
    }

    #[test]
    fn opening_an_attachment_names_its_message_and_a_digest() {
        let digest = "ab".repeat(32);
        let check = |payload: Value| {
            check_frame_message(
                &json!({ "peerSpecProtocol": 1, "kind": "message", "name": "openAttachment", "payload": payload }),
                "3",
            )
        };
        assert!(matches!(
            check(json!({ "generation": "3", "messageID": "m-1", "digest": digest })),
            FrameMessage::RendererMessage { .. }
        ));
        for payload in [
            json!({ "generation": "3", "messageID": "", "digest": digest }),
            json!({ "generation": "3", "messageID": "m-1", "digest": "AB".repeat(32) }),
            json!({ "generation": "3", "messageID": "m-1", "digest": "ab".repeat(31) }),
            json!({ "generation": "3", "messageID": "m-1", "index": 0 }),
            json!({ "generation": "3", "messageID": "m-1" }),
        ] {
            assert!(
                matches!(check(payload.clone()), FrameMessage::Rejected { .. }),
                "{payload}"
            );
        }
        assert!(matches!(
            check(json!({ "generation": "2", "messageID": "m-1", "digest": digest })),
            FrameMessage::Superseded { .. }
        ));
    }

    #[test]
    fn a_message_selection_is_a_bounded_excerpt_of_one_message_or_the_clearing_message() {
        let check = |payload: Value| {
            check_frame_message(
                &json!({ "peerSpecProtocol": 1, "kind": "message", "name": "messageSelection", "payload": payload }),
                "3",
            )
        };
        let geometry = json!({ "x": 0.1, "y": 0.2, "width": 0.3, "height": 0.05 });
        let selected = |message: Value, excerpt: Value, too_long: bool, geometry: &Value| {
            json!({ "generation": "3", "messageID": message, "excerpt": excerpt,
                    "tooLong": too_long, "geometry": geometry })
        };
        // Four thousand 4-byte characters are within the limit, which counts characters.
        let longest = "\u{1D538}".repeat(MAXIMUM_EXCERPT_CHARACTERS as usize);
        for payload in [
            selected(json!("m-1"), json!("a quoted sentence"), false, &geometry),
            selected(
                json!("m-1"),
                json!("a quoted sentence"),
                false,
                &json!(null),
            ),
            selected(json!("m-1"), json!(longest), false, &geometry),
            selected(json!("m-1"), json!(null), true, &geometry),
            selected(json!(null), json!(null), false, &json!(null)),
        ] {
            assert!(
                matches!(check(payload.clone()), FrameMessage::RendererMessage { .. }),
                "{payload}"
            );
        }
        let too_many = "x".repeat(MAXIMUM_EXCERPT_CHARACTERS as usize + 1);
        for payload in [
            selected(json!("m-1"), json!(too_many), false, &geometry),
            selected(json!(""), json!("text"), false, &geometry),
            selected(json!("m-1"), json!("   "), false, &geometry),
            selected(json!("m-1"), json!(null), false, &geometry),
            selected(json!("m-1"), json!("text"), true, &geometry),
            selected(json!(null), json!("text"), false, &json!(null)),
            selected(json!(null), json!(null), true, &json!(null)),
            selected(json!(null), json!(null), false, &geometry),
            json!({ "generation": "3", "messageID": "m-1", "excerpt": "text", "tooLong": false }),
        ] {
            assert!(
                matches!(check(payload.clone()), FrameMessage::Rejected { .. }),
                "{payload}"
            );
        }
        let mut earlier = selected(json!(null), json!(null), false, &json!(null));
        earlier["generation"] = json!("2");
        assert!(matches!(check(earlier), FrameMessage::Superseded { .. }));
    }

    #[test]
    fn opening_a_side_chat_names_its_conversation() {
        let check = |payload: Value| {
            check_frame_message(
                &json!({ "peerSpecProtocol": 1, "kind": "message", "name": "openSideChat", "payload": payload }),
                "3",
            )
        };
        assert!(matches!(
            check(json!({ "generation": "3", "conversationID": "c-1" })),
            FrameMessage::RendererMessage { .. }
        ));
        for payload in [
            json!({ "generation": "3", "conversationID": "" }),
            json!({ "generation": "3", "conversationID": null }),
            json!({ "generation": "3", "conversationID": "x".repeat(513) }),
            json!({ "generation": "3" }),
        ] {
            assert!(
                matches!(check(payload.clone()), FrameMessage::Rejected { .. }),
                "{payload}"
            );
        }
        assert!(matches!(
            check(json!({ "generation": "2", "conversationID": "c-1" })),
            FrameMessage::Superseded { .. }
        ));
    }

    #[test]
    fn a_run_failure_action_names_its_run_and_a_known_action() {
        let check = |payload: Value| {
            check_frame_message(
                &json!({ "peerSpecProtocol": 1, "kind": "message", "name": "runFailureAction", "payload": payload }),
                "3",
            )
        };
        for action in RUN_FAILURE_ACTIONS {
            assert!(matches!(
                check(json!({ "generation": "3", "runID": "r-1", "action": action })),
                FrameMessage::RendererMessage { .. }
            ));
        }
        for payload in [
            json!({ "generation": "3", "runID": "", "action": "retry" }),
            json!({ "generation": "3", "runID": "r-1", "action": "delete" }),
            json!({ "generation": "3", "runID": "r-1" }),
            json!({ "generation": "3", "action": "dismiss" }),
        ] {
            assert!(
                matches!(check(payload.clone()), FrameMessage::Rejected { .. }),
                "{payload}"
            );
        }
        assert!(matches!(
            check(json!({ "generation": "2", "runID": "r-1", "action": "retry" })),
            FrameMessage::Superseded { .. }
        ));
    }

    #[test]
    fn escape_requires_the_current_generation() {
        let check = |payload: Value| {
            check_frame_message(
                &json!({ "peerSpecProtocol": 1, "kind": "message", "name": "escape", "payload": payload }),
                "3",
            )
        };
        assert!(matches!(
            check(json!({ "generation": "3" })),
            FrameMessage::RendererMessage { .. }
        ));
        assert!(matches!(
            check(json!({ "generation": "2" })),
            FrameMessage::Superseded { .. }
        ));
        assert!(matches!(check(json!({})), FrameMessage::Rejected { .. }));
    }

    #[test]
    fn focus_cycling_requires_a_boolean_direction_and_current_generation() {
        let check = |backward: Value, generation: &str| {
            check_frame_message(
                &json!({ "peerSpecProtocol": 1, "kind": "message", "name": "cycleFocus",
                "payload": { "generation": generation, "backward": backward } }),
                "3",
            )
        };
        for backward in [json!(true), json!(false)] {
            assert!(matches!(
                check(backward, "3"),
                FrameMessage::RendererMessage { .. }
            ));
        }
        assert!(matches!(
            check(json!("next"), "3"),
            FrameMessage::Rejected { .. }
        ));
        assert!(matches!(
            check(json!(false), "2"),
            FrameMessage::Superseded { .. }
        ));
    }

    #[test]
    fn a_shortcut_needs_its_key_and_every_modifier() {
        let check = |payload: Value| {
            check_frame_message(
                &json!({ "peerSpecProtocol": 1, "kind": "message", "name": "shortcut", "payload": payload }),
                "3",
            )
        };
        let press = json!({ "generation": "3", "key": "Tab", "code": "Tab",
            "shift": false, "alt": false, "control": true, "meta": false });
        assert!(matches!(
            check(press.clone()),
            FrameMessage::RendererMessage { .. }
        ));
        let mut without_modifier = press.clone();
        without_modifier.as_object_mut().unwrap().remove("control");
        assert!(matches!(
            check(without_modifier),
            FrameMessage::Rejected { .. }
        ));
        let mut stale = press;
        stale["generation"] = json!("2");
        assert!(matches!(check(stale), FrameMessage::Superseded { .. }));
    }
}
