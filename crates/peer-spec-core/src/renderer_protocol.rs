//! The renderer/host protocol, defined once (REQ-071.2-3).
//!
//! Message names, payload schemas, limits and the scheme-neutral reference attributes shared by
//! the shared renderer (`renderer/`) and its hosts live here as Rust constants. [`document`] turns
//! them into the checked-in `renderer/protocol.json`, which the renderer and the Swift app read; a
//! test fails when the file differs from the constants. This module depends on nothing but
//! `serde_json` and is depended on by the document presentation (`reader`) and citation parsing
//! (`references`) that emit and bound the references.
//!
//! Regenerate the file after changing a constant with
//! `PEER_SPEC_UPDATE_RENDERER_PROTOCOL=1 ./scripts/test-core.sh -p peer-spec-core renderer_protocol`.
use serde_json::{Map, Value, json};

/// Incremented when a message, record or reference attribute changes incompatibly.
pub(crate) const PROTOCOL_VERSION: u64 = 1;

/// Image reference: the specification-relative path. Rendered as
/// `<img data-ps-asset="<path>" data-ps-asset-spec="<specification id>" data-ps-asset-revision="<sha-256>">`
/// with raw (not percent-encoded) values. The host maps it to a URL.
pub(crate) const ASSET_ATTRIBUTE: &str = "data-ps-asset";
pub(crate) const ASSET_SPECIFICATION_ATTRIBUTE: &str = "data-ps-asset-spec";
pub(crate) const ASSET_REVISION_ATTRIBUTE: &str = "data-ps-asset-revision";
/// Link to another document of the specification: the target inventory path and, optionally,
/// the heading anchor (`md-<slug>`). Renderer-internal `#anchor` links stay plain `href`s.
pub(crate) const DOCUMENT_ATTRIBUTE: &str = "data-ps-doc";
pub(crate) const DOCUMENT_FRAGMENT_ATTRIBUTE: &str = "data-ps-doc-fragment";
/// File citation in a message: the cited path and its first line.
pub(crate) const CITATION_ATTRIBUTE: &str = "data-ps-citation";
pub(crate) const CITATION_LINE_ATTRIBUTE: &str = "data-ps-citation-line";

/// Longest reference path (asset, document or citation) in bytes.
pub(crate) const MAXIMUM_REFERENCE_PATH_BYTES: u64 = 4_096;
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
/// Transitional alias of [`MAXIMUM_ANCHOR_SLUG_SCALARS`] under the name `renderer.js` still
/// reads. The limit never counted bytes in the renderer, and the core no longer does. Delete it
/// with the renderer's use of `maximumAnchorSlugBytes` when the native app adopts the grammar
/// (T5.6).
pub(crate) const MAXIMUM_ANCHOR_SLUG_BYTES: u64 = MAXIMUM_ANCHOR_SLUG_SCALARS;
/// Longest marker, inline-slot or diagram identifier in bytes.
pub(crate) const MAXIMUM_IDENTIFIER_BYTES: u64 = 512;
/// Largest source-span index (spans are counted in 16 bits).
pub(crate) const MAXIMUM_SPAN_INDEX: u64 = 65_535;
/// Largest UTF-8/UTF-16 offset inside one source span (the 2 MiB text limit).
pub(crate) const MAXIMUM_TEXT_OFFSET: u64 = 2_097_152;
/// Largest focused-placement sequence number: the largest integer a JavaScript number holds.
pub(crate) const MAXIMUM_PLACEMENT_SEQUENCE: u64 = 9_007_199_254_740_991;
/// Most inline slots in one `inlineSlots` report or `peerSpecSetInlineSlots` call.
pub(crate) const MAXIMUM_INLINE_SLOTS: u64 = 128;
/// Most diagram viewports in one `diagramViewports` report.
pub(crate) const MAXIMUM_DIAGRAM_VIEWPORTS: u64 = 128;
/// Largest absolute value of a reported coordinate or measurement, in CSS pixels.
pub(crate) const MAXIMUM_GEOMETRY_MAGNITUDE: u64 = 1_000_000;
/// Tallest native-owned inline slot, in CSS pixels.
pub(crate) const MAXIMUM_INLINE_SLOT_HEIGHT: u64 = 10_000;
/// Longest display-only inline-slot markup, in UTF-16 code units.
pub(crate) const MAXIMUM_INLINE_SLOT_MARKUP_CHARACTERS: u64 = 1_000_000;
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
pub(crate) const MAXIMUM_DIAGRAM_SCALE: u64 = 8;

/// The native diagnostic function the host calls on the renderer when it rejects a message.
const REJECTION_REPORT_FUNCTION: &str = "peerSpecReportRejectedMessage";

/// Every limit, in the order the file lists them (the file is keyed, so order is not significant).
const LIMITS: &[(&str, u64)] = &[
    ("maximumAnchorSlugBytes", MAXIMUM_ANCHOR_SLUG_BYTES),
    ("maximumAnchorSlugScalars", MAXIMUM_ANCHOR_SLUG_SCALARS),
    ("maximumDiagramCharacters", MAXIMUM_DIAGRAM_CHARACTERS),
    ("maximumDiagramScale", MAXIMUM_DIAGRAM_SCALE),
    ("maximumDiagramViewports", MAXIMUM_DIAGRAM_VIEWPORTS),
    ("maximumDiagrams", MAXIMUM_DIAGRAMS),
    ("maximumGeometryMagnitude", MAXIMUM_GEOMETRY_MAGNITUDE),
    ("maximumIdentifierBytes", MAXIMUM_IDENTIFIER_BYTES),
    ("maximumInlineSlotHeight", MAXIMUM_INLINE_SLOT_HEIGHT),
    (
        "maximumInlineSlotMarkupCharacters",
        MAXIMUM_INLINE_SLOT_MARKUP_CHARACTERS,
    ),
    ("maximumInlineSlots", MAXIMUM_INLINE_SLOTS),
    ("maximumPlacementSequence", MAXIMUM_PLACEMENT_SEQUENCE),
    ("maximumReferencePathBytes", MAXIMUM_REFERENCE_PATH_BYTES),
    ("maximumRepairErrorBytes", MAXIMUM_REPAIR_ERROR_BYTES),
    (
        "maximumRepairErrorCharacters",
        MAXIMUM_REPAIR_ERROR_CHARACTERS,
    ),
    ("maximumSpanIndex", MAXIMUM_SPAN_INDEX),
    ("maximumTextOffset", MAXIMUM_TEXT_OFFSET),
    ("minimumDiagramScale", MINIMUM_DIAGRAM_SCALE),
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
    /// An array of strings.
    Strings,
    /// An object described by the named record.
    Record(&'static str),
    /// An array of objects described by the named record.
    Records(&'static str),
    /// An object whose values are described by the named record, keyed by identifier.
    RecordsByIdentifier(&'static str),
}

impl Kind {
    fn describe(self) -> Value {
        match self {
            Kind::String => json!({ "type": "string" }),
            Kind::Integer => json!({ "type": "integer" }),
            Kind::Number => json!({ "type": "number" }),
            Kind::Fraction => json!({ "type": "fraction" }),
            Kind::Strings => json!({ "type": "array", "items": "string" }),
            Kind::Record(name) => json!({ "type": "record", "record": name }),
            Kind::Records(name) => json!({ "type": "array", "items": name }),
            Kind::RecordsByIdentifier(name) => json!({ "type": "map", "values": name }),
        }
    }
}

/// One payload field: its type, whether `null` is valid and the limit that bounds it.
struct Field {
    name: &'static str,
    kind: Kind,
    nullable: bool,
    /// Name of the entry in [`LIMITS`] that bounds this value: the largest absolute value of an
    /// integer or number, the longest string (or longest item of a string array) in bytes, or the
    /// most items of a record array.
    limit: Option<&'static str>,
}

impl Field {
    const fn new(name: &'static str, kind: Kind) -> Self {
        Self {
            name,
            kind,
            nullable: false,
            limit: None,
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
        name: "documentPlacement",
        fields: &[
            Field::new("x", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("y", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("width", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("height", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("documentX", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("documentY", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("documentWidth", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("documentHeight", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("scrollX", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("scrollY", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("viewportWidth", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("viewportHeight", Kind::Number).limited("maximumGeometryMagnitude"),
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
            Field::new("y", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("width", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("height", Kind::Number).limited("maximumGeometryMagnitude"),
        ],
    },
    Record {
        name: "diagramViewport",
        fields: &[
            Field::new("id", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("x", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("y", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("width", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("height", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("scale", Kind::Number).limited("maximumDiagramScale"),
        ],
    },
];

const MESSAGES: &[Message] = &[
    Message {
        name: "contentHeight",
        purpose: "The measured height of a message transcript, so the host can size its view.",
        fields: &[
            GENERATION,
            Field::new("height", Kind::Number).limited("maximumGeometryMagnitude"),
        ],
    },
    Message {
        name: "diagramViewports",
        purpose: "Viewport rectangles and zoom scales of the rendered diagrams, visible ones first.",
        fields: &[
            GENERATION,
            Field::new("viewportWidth", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("viewportHeight", Kind::Number).limited("maximumGeometryMagnitude"),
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
        name: "focusedDiscussionPlacement",
        purpose: "Where the focused discussion's source block is, for the native discussion card.",
        fields: &[
            GENERATION,
            Field::new("sequence", Kind::Integer).limited("maximumPlacementSequence"),
            Field::new("markerID", Kind::String).limited("maximumIdentifierBytes"),
            Field::new("markerIDs", Kind::Strings).limited("maximumIdentifierBytes"),
            Field::new("geometry", Kind::Record("viewportRectangle")).nullable(),
            Field::new("inlineGeometry", Kind::Record("documentPlacement")).nullable(),
        ],
    },
    Message {
        name: "inlineSlots",
        purpose: "Rectangles of the native-owned inline slots the renderer laid out.",
        fields: &[
            GENERATION,
            Field::new("viewportWidth", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("viewportHeight", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("slots", Kind::Records("inlineSlotRectangle")).limited("maximumInlineSlots"),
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
        name: "scrollOverview",
        purpose: "Scroll position, viewport and document height, with the discussion marker extents as fractions.",
        fields: &[
            GENERATION,
            Field::new("offset", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("viewport", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("height", Kind::Number).limited("maximumGeometryMagnitude"),
            Field::new("markers", Kind::RecordsByIdentifier("markerBounds")),
            Field::new("requestID", Kind::String).nullable(),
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
    Message {
        name: "startDiscussion",
        purpose: "The user asked to start a discussion on a source selection.",
        fields: &[
            GENERATION,
            Field::new("selection", Kind::Record("selection")),
            Field::new("geometry", Kind::Record("viewportRectangle")).nullable(),
        ],
    },
];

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
    let document = json!({
        "protocolVersion": PROTOCOL_VERSION,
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
            "document": {
                "attribute": DOCUMENT_ATTRIBUTE,
                "fragmentAttribute": DOCUMENT_FRAGMENT_ATTRIBUTE,
            },
            "citation": {
                "attribute": CITATION_ATTRIBUTE,
                "lineAttribute": CITATION_LINE_ATTRIBUTE,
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

    #[test]
    fn every_field_limit_names_a_declared_limit() {
        let declared: Vec<_> = LIMITS.iter().map(|(name, _)| *name).collect();
        let all_fields = RECORDS
            .iter()
            .flat_map(|record| record.fields)
            .chain(MESSAGES.iter().flat_map(|message| message.fields));
        for field in all_fields {
            if let Some(limit) = field.limit {
                assert!(declared.contains(&limit), "{} names {limit}", field.name);
            }
        }
    }

    #[test]
    fn every_record_reference_names_a_declared_record() {
        let records: Vec<_> = RECORDS.iter().map(|record| record.name).collect();
        let all_fields = RECORDS
            .iter()
            .flat_map(|record| record.fields)
            .chain(MESSAGES.iter().flat_map(|message| message.fields));
        for field in all_fields {
            if let Kind::Record(name) | Kind::Records(name) | Kind::RecordsByIdentifier(name) =
                field.kind
            {
                assert!(records.contains(&name), "{} names {name}", field.name);
            }
        }
    }

    #[test]
    fn the_host_message_names_are_the_nine_the_renderer_sends() {
        let names: Vec<_> = MESSAGES.iter().map(|message| message.name).collect();
        assert_eq!(
            names,
            [
                "contentHeight",
                "diagramViewports",
                "discussionMarker",
                "focusedDiscussionPlacement",
                "inlineSlots",
                "repairDiagram",
                "scrollOverview",
                "sourceSelection",
                "startDiscussion",
            ]
        );
    }
}
