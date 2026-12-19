//! Immutable source evidence and conservative relocation for discussions.
//!
//! This module consumes snapshots already verified by the core file reader. It
//! never reads the filesystem and never treats a UI/provider buffer as saved
//! source authority. An anchor keeps its original evidence; a later attachment
//! is a separate value and can be absent when correspondence is uncertain.
//!
//! Anchors address a Markdown passage, a complete Mermaid diagram or, on a design, an element's
//! start tag with landmarks (`element`, SPEC-024 design §7).
use crate::spec_path::SpecPath;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;
use std::str;
mod edited;
mod element;
mod relocation;
#[cfg(test)]
mod relocation_tests;

pub use element::{
    DesignPoint, ELEMENT_CLASS_LIMIT, ELEMENT_PATH_LIMIT, ELEMENT_TEXT_EXCERPT_CHARS,
    ElementLandmarks, ElementPlace, ElementScope, Region, StandIn, StandInReason,
};

pub(crate) use element::text_excerpt_of;
pub(crate) use relocation::locate_quote;

/// Maximum bytes retained on either side of an anchored selection.
pub const SOURCE_ANCHOR_CONTEXT_BYTES: usize = 256;
/// Maximum selected source retained in one anchor.
pub const SOURCE_ANCHOR_SELECTION_BYTES: usize = 256 * 1024;

/// A UTF-8 half-open byte range in the exact saved source bytes.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Utf8Range {
    start: u64,
    end: u64,
}
impl Utf8Range {
    /// Creates a range; source-boundary and ordering checks happen when it is used.
    pub const fn new(start: u64, end: u64) -> Self {
        Self { start, end }
    }
    /// Returns the first byte offset.
    pub const fn start(self) -> u64 {
        self.start
    }
    /// Returns the exclusive final byte offset.
    pub const fn end(self) -> u64 {
        self.end
    }
    /// Returns the byte length when the range is ordered.
    pub const fn len(self) -> Option<u64> {
        self.end.checked_sub(self.start)
    }
    /// Reports whether the ordered range selects no bytes.
    pub const fn is_empty(self) -> bool {
        self.start == self.end
    }
}

/// A UTF-16 half-open code-unit range as delivered by web selection APIs.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Utf16Range {
    start: u64,
    end: u64,
}
impl Utf16Range {
    /// Creates a UTF-16 range; source-boundary and ordering checks happen during mapping.
    pub const fn new(start: u64, end: u64) -> Self {
        Self { start, end }
    }
    /// Returns the first UTF-16 code-unit offset.
    pub const fn start(self) -> u64 {
        self.start
    }
    /// Returns the exclusive final UTF-16 code-unit offset.
    pub const fn end(self) -> u64 {
        self.end
    }
}

/// Converts a UTF-16 selection range to exact UTF-8 byte offsets.
///
/// The input must be the exact saved UTF-8 bytes. A range inside a non-BMP
/// character's surrogate pair or outside the source is rejected instead of
/// being rounded to a nearby character boundary.
pub fn utf16_range_to_utf8(source: &[u8], range: Utf16Range) -> Result<Utf8Range, AnchorError> {
    let text = str::from_utf8(source).map_err(|_| AnchorError::InvalidUtf8)?;
    if range.start > range.end {
        return Err(AnchorError::Utf16RangeReversed);
    }
    let start = utf16_offset_to_byte(text, range.start)?;
    let end = utf16_offset_to_byte(text, range.end)?;
    Ok(Utf8Range::new(start as u64, end as u64))
}

/// Converts an NSRange-style UTF-16 location and length to UTF-8 byte offsets.
pub fn utf16_selection_to_utf8(
    source: &[u8],
    location: u64,
    length: u64,
) -> Result<Utf8Range, AnchorError> {
    let end = location
        .checked_add(length)
        .ok_or(AnchorError::Utf16OutOfBounds)?;
    utf16_range_to_utf8(source, Utf16Range::new(location, end))
}

/// A saved source snapshot supplied by the core file reader.
///
/// Construction verifies the expected SHA-256 revision and UTF-8 validity. The
/// identity is present only when the owning Files operation verified the saved
/// file. External callers cannot promote arbitrary bytes to verified evidence.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SourceSnapshot {
    relative_path: String,
    revision: String,
    source: Vec<u8>,
    file_identity: Option<String>,
}
impl SourceSnapshot {
    fn checked(
        relative_path: &str,
        expected_revision: &str,
        source: &[u8],
        file_identity: Option<String>,
    ) -> Result<Self, AnchorError> {
        let relative_path = validate_relative_locator(relative_path)?;
        str::from_utf8(source).map_err(|_| AnchorError::InvalidUtf8)?;
        let revision = revision_digest(source);
        if revision != expected_revision {
            return Err(AnchorError::RevisionDigestMismatch {
                expected: expected_revision.to_owned(),
                actual: revision,
            });
        }
        Ok(Self {
            relative_path,
            revision,
            source: source.to_vec(),
            file_identity,
        })
    }

    /// Accepts verified evidence only from the core Files boundary.
    pub(crate) fn verified(
        relative_path: &str,
        expected_revision: &str,
        source: &[u8],
        file_identity: String,
    ) -> Result<Self, AnchorError> {
        Self::checked(
            relative_path,
            expected_revision,
            source,
            Some(file_identity),
        )
    }

    #[cfg(test)]
    fn unverified(
        relative_path: &str,
        expected_revision: &str,
        source: &[u8],
    ) -> Result<Self, AnchorError> {
        Self::checked(relative_path, expected_revision, source, None)
    }

    pub(crate) fn source(&self) -> &[u8] {
        &self.source
    }

    /// The verified file identity the snapshot was read under; `None` only in tests.
    pub(crate) fn file_identity(&self) -> Option<&str> {
        self.file_identity.as_deref()
    }

    pub(crate) fn require_revision(&self, expected: &str) -> Result<(), AnchorError> {
        if self.revision != expected {
            return Err(AnchorError::RevisionDigestMismatch {
                expected: expected.to_owned(),
                actual: self.revision.clone(),
            });
        }
        Ok(())
    }
}

/// Returns the lowercase SHA-256 digest used as a source revision identity.
pub(crate) fn revision_digest(source: &[u8]) -> String {
    Sha256::digest(source)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The source selected by a discussion: a passage, one complete diagram block or a design
/// element's start tag (with [`ElementLandmarks`]).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum AnchorKind {
    Passage,
    WholeDiagram,
    Element,
}

impl From<crate::domain::SourceSpanKind> for AnchorKind {
    /// The anchor a resolved rendered selection makes: a diagram span anchors the whole diagram,
    /// a text span a passage.
    fn from(kind: crate::domain::SourceSpanKind) -> Self {
        match kind {
            crate::domain::SourceSpanKind::Text => Self::Passage,
            crate::domain::SourceSpanKind::Diagram => Self::WholeDiagram,
        }
    }
}

/// Largest side of a rendered diagram a place names, in CSS pixels.
const MAXIMUM_DIAGRAM_SIDE: u32 = 65_536;

/// Where on a rendered Mermaid diagram a person pointed in Your agent mode (SPEC-034 D8): a point
/// or a box in fractions (0 to 1) of the diagram's drawn size at zoom 1, which `diagram_width` and
/// `diagram_height` give in CSS pixels. Kept with a whole-diagram anchor as evidence.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub enum DiagramPlace {
    Point {
        x: f64,
        y: f64,
        diagram_width: u32,
        diagram_height: u32,
    },
    Box {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        diagram_width: u32,
        diagram_height: u32,
    },
}

// Capture refuses non-finite fractions (and JSON has none), so equality is reflexive.
impl Eq for DiagramPlace {}

impl DiagramPlace {
    /// Checks that the place lies inside a diagram of a real size.
    fn validate(&self) -> Result<(), AnchorError> {
        let fraction = |value: f64| (0.0..=1.0).contains(&value);
        let side = |value: u32| (1..=MAXIMUM_DIAGRAM_SIDE).contains(&value);
        let valid = match *self {
            Self::Point {
                x,
                y,
                diagram_width,
                diagram_height,
            } => fraction(x) && fraction(y) && side(diagram_width) && side(diagram_height),
            Self::Box {
                x,
                y,
                width,
                height,
                diagram_width,
                diagram_height,
            } => {
                fraction(x)
                    && fraction(y)
                    && width > 0.0
                    && height > 0.0
                    && fraction(x + width)
                    && fraction(y + height)
                    && side(diagram_width)
                    && side(diagram_height)
            }
        };
        if valid {
            Ok(())
        } else {
            Err(AnchorError::InvalidDiagramPlace)
        }
    }

    /// Appends the place to an anchor's `digest-v2` encoding.
    fn digest(&self, encoder: &mut crate::digest::DigestEncoder) {
        match *self {
            Self::Point {
                x,
                y,
                diagram_width,
                diagram_height,
            } => {
                encoder
                    .text("Point")
                    .number(x.to_bits())
                    .number(y.to_bits())
                    .number(u64::from(diagram_width))
                    .number(u64::from(diagram_height));
            }
            Self::Box {
                x,
                y,
                width,
                height,
                diagram_width,
                diagram_height,
            } => {
                encoder
                    .text("Box")
                    .number(x.to_bits())
                    .number(y.to_bits())
                    .number(width.to_bits())
                    .number(height.to_bits())
                    .number(u64::from(diagram_width))
                    .number(u64::from(diagram_height));
            }
        }
    }
}

/// Bounded source immediately before and after the original selection.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SourceContext {
    before: String,
    after: String,
}
impl SourceContext {
    /// Returns the exact retained source immediately before the selection.
    pub fn before(&self) -> &str {
        &self.before
    }
    /// Returns the exact retained source immediately after the selection.
    pub fn after(&self) -> &str {
        &self.after
    }
}

/// Immutable original discussion evidence captured from one verified snapshot.
///
/// Resolution never mutates this value. If a later source cannot be verified as
/// the same evidence, callers retain this anchor and its original selection/context
/// while handling an explicit unattached result.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SourceAnchor {
    relative_path: String,
    original_revision: String,
    range: Utf8Range,
    kind: AnchorKind,
    selected_source: String,
    context: SourceContext,
    original_file_identity: String,
    /// Present exactly when `kind` is `Element`. Encoded as `null` otherwise, like every output
    /// `Option`; an encoding stored without the field reads as `None`.
    // Boxed so that passages and diagrams stay small.
    #[serde(default)]
    element: Option<Box<ElementLandmarks>>,
    /// The point or box a person pointed at on a whole diagram (SPEC-034 D8); `None` for the
    /// whole diagram and every other kind. An encoding stored without the field reads as `None`.
    #[serde(default)]
    diagram_place: Option<DiagramPlace>,
}
impl SourceAnchor {
    pub(crate) fn encode(&self) -> Result<String, crate::WorkbenchError> {
        Ok(serde_json::to_string(self)?)
    }

    /// `digest-v2` of the anchor's evidence, stored beside its encoding (`evidence_digest`,
    /// `digest_version` = 2): path, original revision, range, kind, selected source, context and
    /// original file identity, then for an element anchor its landmarks (scope, tag, id,
    /// classes, path, text excerpt, stand-in, region, point) and for a place on a diagram that
    /// place. Independent of the serde encoding (REQ-049.5).
    pub(crate) fn evidence_digest(&self) -> String {
        let mut encoder = crate::digest::DigestEncoder::new("source-anchor");
        encoder
            .text(&self.relative_path)
            .text(&self.original_revision)
            .number(self.range.start)
            .number(self.range.end)
            .text(match self.kind {
                AnchorKind::Passage => "Passage",
                AnchorKind::WholeDiagram => "WholeDiagram",
                AnchorKind::Element => "Element",
            })
            .text(&self.selected_source)
            .text(&self.context.before)
            .text(&self.context.after)
            .text(&self.original_file_identity);
        if let Some(landmarks) = &self.element {
            landmarks.digest(&mut encoder);
        }
        // Appended only when present, so anchors captured before diagram places keep their digest.
        if let Some(place) = &self.diagram_place {
            place.digest(&mut encoder);
        }
        encoder.finish()
    }

    /// Stored anchor fields are checked against their stored `evidence_digest` and then against
    /// retained original bytes before use.
    pub(crate) fn decode(
        encoded: &str,
        evidence_digest: &str,
        source: &[u8],
    ) -> Result<Self, crate::WorkbenchError> {
        let anchor: Self = serde_json::from_str(encoded)?;
        if anchor.evidence_digest() != evidence_digest {
            return Err(crate::WorkbenchError::RecoveryRequired(
                "Stored discussion evidence failed its digest check.".into(),
            ));
        }
        let snapshot = SourceSnapshot::verified(
            &anchor.relative_path,
            &anchor.original_revision,
            source,
            anchor.original_file_identity.clone(),
        )
        .map_err(crate::anchor_error)?;
        let checked = match &anchor.element {
            None => Self::capture(&snapshot, anchor.range, anchor.kind)
                .and_then(|checked| checked.on_diagram_place(anchor.diagram_place)),
            Some(landmarks) => Self::capture_element(&snapshot, landmarks.place(anchor.range)),
        }
        .map_err(crate::anchor_error)?;
        if checked != anchor {
            return Err(crate::WorkbenchError::RecoveryRequired(
                "Stored discussion evidence failed validation.".into(),
            ));
        }
        Ok(anchor)
    }

    /// Captures exact selection bytes and bounded context from a verified snapshot. Element
    /// anchors need their place and are captured with [`Self::capture_element`].
    pub(crate) fn capture(
        snapshot: &SourceSnapshot,
        range: Utf8Range,
        kind: AnchorKind,
    ) -> Result<Self, AnchorError> {
        if kind == AnchorKind::Element {
            return Err(AnchorError::ElementPlaceRequired);
        }
        Self::capture_source(snapshot, range, kind)
    }

    /// The source evidence of every kind: the range's exact bytes and bounded context.
    fn capture_source(
        snapshot: &SourceSnapshot,
        range: Utf8Range,
        kind: AnchorKind,
    ) -> Result<Self, AnchorError> {
        let file_identity = snapshot
            .file_identity
            .as_ref()
            .ok_or(AnchorError::UnverifiedSnapshot)?;
        let text = str::from_utf8(&snapshot.source).map_err(|_| AnchorError::InvalidUtf8)?;
        let (start, end) = checked_nonempty_range(text, range)?;
        let selected_source = text[start..end].to_owned();
        if selected_source.len() > SOURCE_ANCHOR_SELECTION_BYTES {
            return Err(AnchorError::SelectionTooLarge {
                bytes: selected_source.len(),
                limit: SOURCE_ANCHOR_SELECTION_BYTES,
            });
        }
        if kind == AnchorKind::WholeDiagram && !complete_mermaid_range(text, start, end) {
            return Err(AnchorError::IncompleteDiagram);
        }
        let context = source_context(text, start, end);
        Ok(Self {
            relative_path: snapshot.relative_path.clone(),
            original_revision: snapshot.revision.clone(),
            range,
            kind,
            selected_source,
            context,
            original_file_identity: file_identity.clone(),
            element: None,
            diagram_place: None,
        })
    }

    /// This whole-diagram anchor narrowed to `place` on the diagram (SPEC-034 D8); `None` keeps
    /// the whole diagram. Errors: a place on another kind of anchor, or one outside the diagram.
    pub(crate) fn on_diagram_place(self, place: Option<DiagramPlace>) -> Result<Self, AnchorError> {
        let Some(place) = place else {
            return Ok(self);
        };
        if self.kind != AnchorKind::WholeDiagram {
            return Err(AnchorError::InvalidDiagramPlace);
        }
        place.validate()?;
        Ok(Self {
            diagram_place: Some(place),
            ..self
        })
    }

    /// Captures a selection delivered as a checked UTF-16 WebKit range.
    pub(crate) fn capture_utf16(
        snapshot: &SourceSnapshot,
        range: Utf16Range,
        kind: AnchorKind,
    ) -> Result<Self, AnchorError> {
        Self::capture(
            snapshot,
            utf16_range_to_utf8(snapshot.source(), range)?,
            kind,
        )
    }

    /// Returns the original specification-relative file locator.
    pub fn relative_path(&self) -> &str {
        &self.relative_path
    }
    /// Returns the immutable revision digest from capture time.
    pub fn original_revision(&self) -> &str {
        &self.original_revision
    }
    /// Returns the exact original UTF-8 byte range.
    pub const fn range(&self) -> Utf8Range {
        self.range
    }
    /// Returns whether this anchor addresses a passage, complete diagram source or element.
    pub const fn kind(&self) -> AnchorKind {
        self.kind
    }
    /// Returns an element anchor's landmarks; `None` for passages and diagrams.
    pub fn element(&self) -> Option<&ElementLandmarks> {
        self.element.as_deref()
    }
    /// Returns the point or box on a whole diagram, when the anchor names one.
    pub fn diagram_place(&self) -> Option<DiagramPlace> {
        self.diagram_place
    }
    /// Returns the exact selected source retained as original evidence.
    pub fn selected_source(&self) -> &str {
        &self.selected_source
    }
    /// Returns bounded original source context.
    pub fn context(&self) -> &SourceContext {
        &self.context
    }

    pub(crate) fn original_file_identity(&self) -> &str {
        &self.original_file_identity
    }

    /// Resolves this anchor against a newly verified saved snapshot.
    ///
    /// Same-revision snapshots validate the original byte range directly.
    /// Changed revisions require unambiguous text or enclosing-block correspondence.
    #[cfg(test)]
    pub(crate) fn resolve(&self, current: &SourceSnapshot) -> AnchorResolution {
        self.resolve_current(current, None)
    }

    /// Same-path atomic saves may replace the filesystem object. A different
    /// path still requires the original identity. The caller verifies the spec
    /// root and current saved bytes; this grants no source-write authority.
    /// Retained original bytes enable diff-based disambiguation when available.
    pub(crate) fn resolve_current(
        &self,
        current: &SourceSnapshot,
        original_source: Option<&[u8]>,
    ) -> AnchorResolution {
        let Some(file_identity) = current.file_identity.as_ref() else {
            return AnchorResolution::Unattached(UnattachedReason::UnverifiedFileIdentity);
        };
        if file_identity != &self.original_file_identity
            && current.relative_path != self.relative_path
        {
            return AnchorResolution::Unattached(UnattachedReason::DifferentFileIdentity);
        }
        let text = match str::from_utf8(&current.source) {
            Ok(text) => text,
            Err(_) => return AnchorResolution::Unattached(UnattachedReason::InvalidCurrentSource),
        };
        if current.revision == self.original_revision {
            return match checked_nonempty_range(text, self.range) {
                Ok((start, end))
                    if &text.as_bytes()[start..end] == self.selected_source.as_bytes() =>
                {
                    AnchorResolution::Attached(AnchorAttachment {
                        relative_path: current.relative_path.clone(),
                        revision: current.revision.clone(),
                        range: self.range,
                        lines: SourceLines::of(text, start, end),
                        basis: AttachmentBasis::SameRevision,
                    })
                }
                _ => AnchorResolution::Unattached(UnattachedReason::OriginalRangeInvalid),
            };
        }

        match relocation::locate(self, original_source, text) {
            Err(reason) => AnchorResolution::Unattached(reason),
            Ok(range) => AnchorResolution::Attached(AnchorAttachment {
                relative_path: current.relative_path.clone(),
                revision: current.revision.clone(),
                range,
                lines: SourceLines::of(text, range.start as usize, range.end as usize),
                basis: AttachmentBasis::UniqueChangedRevision,
            }),
        }
    }
}

/// A conservative current attachment result that preserves the original anchor either way.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum AnchorResolution {
    Attached(AnchorAttachment),
    Unattached(UnattachedReason),
}

/// A separately returned current attachment; it never replaces original anchor evidence.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AnchorAttachment {
    relative_path: String,
    revision: String,
    range: Utf8Range,
    /// The lines `range` covers in this revision, for showing where the passage is.
    lines: SourceLines,
    basis: AttachmentBasis,
}
impl AnchorAttachment {
    /// The exact verified source revision in which this returned range is valid.
    pub fn revision(&self) -> &str {
        &self.revision
    }

    /// Returns the current verified relative file locator.
    pub fn relative_path(&self) -> &str {
        &self.relative_path
    }
    /// Returns the current verified UTF-8 byte range.
    pub const fn range(&self) -> Utf8Range {
        self.range
    }
    /// Returns the evidence basis used for this attachment.
    pub const fn basis(&self) -> AttachmentBasis {
        self.basis
    }
    /// Returns the lines the verified range covers.
    pub const fn lines(&self) -> SourceLines {
        self.lines
    }
}

/// The 1-based, inclusive lines a source range covers. A range that ends right after a line break
/// does not cover the following line.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SourceLines {
    pub first: u64,
    pub last: u64,
}
impl SourceLines {
    /// The lines of the non-empty byte range `start..end` of `text`, which the caller verified.
    pub(crate) fn of(text: &str, start: usize, end: usize) -> Self {
        let breaks = |slice: &[u8]| slice.iter().filter(|byte| **byte == b'\n').count() as u64;
        let bytes = text.as_bytes();
        let first = breaks(&bytes[..start]) + 1;
        // The last byte selected decides the last line, so a selection ending in its line break
        // stays on that line.
        let last = first + breaks(&bytes[start..end.saturating_sub(1).max(start)]);
        Self { first, last }
    }
}

/// Why a returned attachment refers to the current snapshot.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum AttachmentBasis {
    SameRevision,
    UniqueChangedRevision,
}

/// Explicit absence of a safe current attachment.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum UnattachedReason {
    UnverifiedFileIdentity,
    DifferentFileIdentity,
    InvalidCurrentSource,
    OriginalRangeInvalid,
    RemovedContent,
    DuplicateMatch { occurrences: usize },
    ContextMismatch,
    RelocationLimit,
}

/// Validation failures while constructing a source snapshot, range or anchor.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AnchorError {
    InvalidRelativeLocator,
    InvalidUtf8,
    RevisionDigestMismatch {
        expected: String,
        actual: String,
    },
    UnverifiedSnapshot,
    RangeReversed,
    RangeOutOfBounds,
    SplitUtf8Boundary,
    EmptySelection,
    SelectionTooLarge {
        bytes: usize,
        limit: usize,
    },
    Utf16RangeReversed,
    Utf16OutOfBounds,
    Utf16SurrogateBoundary,
    IncompleteDiagram,
    /// An element anchor was requested without its place.
    ElementPlaceRequired,
    /// The offset is not exactly the start of an element's start tag.
    NotAStartTag,
    /// The design has no element to anchor the whole design on.
    NoElement,
    /// The design is larger than its source map accepts.
    DesignTooLarge,
    /// An area's region is not finite and positive.
    InvalidRegion,
    /// A point is not inside its viewport.
    InvalidPoint,
    /// A place on a diagram is outside it, or not on a whole diagram.
    InvalidDiagramPlace,
    /// A stand-in's path or text excerpt is over its limit.
    StandInTooLarge,
}
impl fmt::Display for AnchorError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IncompleteDiagram => {
                formatter.write_str("select one complete fenced Mermaid block")
            }
            Self::InvalidRelativeLocator => {
                formatter.write_str("invalid specification-relative source locator")
            }
            Self::InvalidUtf8 => formatter.write_str("source is not valid UTF-8"),
            Self::RevisionDigestMismatch { expected, actual } => write!(
                formatter,
                "source revision digest mismatch: expected {expected}, got {actual}"
            ),
            Self::UnverifiedSnapshot => {
                formatter.write_str("source snapshot identity is unverified")
            }
            Self::RangeReversed => formatter.write_str("UTF-8 range is reversed"),
            Self::RangeOutOfBounds => formatter.write_str("UTF-8 range is outside the source"),
            Self::SplitUtf8Boundary => formatter.write_str("UTF-8 range splits a character"),
            Self::EmptySelection => formatter.write_str("source selection is empty"),
            Self::SelectionTooLarge { bytes, limit } => {
                write!(
                    formatter,
                    "source selection is {bytes} bytes; limit is {limit}"
                )
            }
            Self::Utf16RangeReversed => formatter.write_str("UTF-16 range is reversed"),
            Self::Utf16OutOfBounds => formatter.write_str("UTF-16 range is outside the source"),
            Self::Utf16SurrogateBoundary => {
                formatter.write_str("UTF-16 range splits a surrogate pair")
            }
            Self::ElementPlaceRequired => formatter.write_str("an element anchor needs its place"),
            Self::NotAStartTag => formatter.write_str("select an element of the design"),
            Self::NoElement => formatter.write_str("the design has no element"),
            Self::DesignTooLarge => formatter.write_str("the design is too large to anchor"),
            Self::InvalidRegion => formatter.write_str("the area's region is invalid"),
            Self::InvalidPoint => formatter.write_str("the point is outside its screen"),
            Self::InvalidDiagramPlace => {
                formatter.write_str("the point or box is not inside the diagram")
            }
            Self::StandInTooLarge => {
                formatter.write_str("the selected element's description is too long")
            }
        }
    }
}
impl std::error::Error for AnchorError {}

/// Parser offsets keep whole-diagram evidence aligned with the reader's fenced blocks.
fn complete_mermaid_range(text: &str, start: usize, end: usize) -> bool {
    use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag};
    Parser::new(text).into_offset_iter().any(|(event, range)| {
        if !matches!(event, Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(ref language))) if language.trim() == "mermaid")
            || range.start != start || range.end != end {
            return false;
        }
        let selected = text[start..end].trim_start();
        let Some(marker) = selected.chars().next() else { return false; };
        let opening_length = selected.chars().take_while(|ch| *ch == marker).count();
        selected.lines().last().is_some_and(|line| {
            let closing = line.trim();
            (marker == '`' || marker == '~') && opening_length >= 3
                && closing.len() >= opening_length && closing.chars().all(|ch| ch == marker)
        })
    })
}

/// The canonical specification path of an anchor's locator (SPEC-008 REQ-048.3).
fn validate_relative_locator(value: &str) -> Result<String, AnchorError> {
    SpecPath::parse(value)
        .map(SpecPath::into_string)
        .map_err(|_| AnchorError::InvalidRelativeLocator)
}

fn checked_nonempty_range(text: &str, range: Utf8Range) -> Result<(usize, usize), AnchorError> {
    if range.start > range.end {
        return Err(AnchorError::RangeReversed);
    }
    let start = usize::try_from(range.start).map_err(|_| AnchorError::RangeOutOfBounds)?;
    let end = usize::try_from(range.end).map_err(|_| AnchorError::RangeOutOfBounds)?;
    if end > text.len() {
        return Err(AnchorError::RangeOutOfBounds);
    }
    if !text.is_char_boundary(start) || !text.is_char_boundary(end) {
        return Err(AnchorError::SplitUtf8Boundary);
    }
    if start == end {
        return Err(AnchorError::EmptySelection);
    }
    Ok((start, end))
}

fn source_context(text: &str, start: usize, end: usize) -> SourceContext {
    let mut before_start = start.saturating_sub(SOURCE_ANCHOR_CONTEXT_BYTES);
    while before_start < start && !text.is_char_boundary(before_start) {
        before_start += 1;
    }
    let mut after_end = (end + SOURCE_ANCHOR_CONTEXT_BYTES).min(text.len());
    while after_end > end && !text.is_char_boundary(after_end) {
        after_end -= 1;
    }
    SourceContext {
        before: text[before_start..start].to_owned(),
        after: text[end..after_end].to_owned(),
    }
}

fn context_matches(text: &str, candidate: Utf8Range, context: &SourceContext) -> bool {
    let start = candidate.start as usize;
    let end = candidate.end as usize;
    let source = text.as_bytes();
    let before = context.before.as_bytes();
    let after = context.after.as_bytes();
    start >= before.len()
        && end
            .checked_add(after.len())
            .is_some_and(|limit| limit <= source.len())
        && &source[start - before.len()..start] == before
        && &source[end..end + after.len()] == after
}

fn utf16_offset_to_byte(text: &str, offset: u64) -> Result<usize, AnchorError> {
    let mut units = 0_u64;
    for (byte_index, character) in text.char_indices() {
        if offset == units {
            return Ok(byte_index);
        }
        let next = units
            .checked_add(character.len_utf16() as u64)
            .ok_or(AnchorError::Utf16OutOfBounds)?;
        if offset < next {
            return Err(if character.len_utf16() == 2 {
                AnchorError::Utf16SurrogateBoundary
            } else {
                AnchorError::Utf16OutOfBounds
            });
        }
        units = next;
    }
    if offset == units {
        Ok(text.len())
    } else {
        Err(AnchorError::Utf16OutOfBounds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verified(path: &str, source: &str, identity: &str) -> SourceSnapshot {
        SourceSnapshot::verified(
            path,
            &revision_digest(source.as_bytes()),
            source.as_bytes(),
            identity.to_owned(),
        )
        .unwrap()
    }

    /// SPEC-034 D8: a point or box on a whole diagram is evidence of the anchor, checked again
    /// when the stored anchor is decoded; a whole diagram's digest does not change.
    #[test]
    fn a_place_on_a_diagram_is_kept_as_checked_evidence() {
        let source = "Intro

```mermaid
graph TD
  A --> B
```
";
        let snapshot = verified("flow.md", source, "7:11");
        let block = pulldown_cmark::Parser::new(source)
            .into_offset_iter()
            .find_map(|(event, range)| {
                matches!(
                    event,
                    pulldown_cmark::Event::Start(pulldown_cmark::Tag::CodeBlock(_))
                )
                .then_some(range)
            })
            .unwrap();
        let range = Utf8Range::new(block.start as u64, block.end as u64);
        let whole = SourceAnchor::capture(&snapshot, range, AnchorKind::WholeDiagram).unwrap();
        let whole_digest = whole.evidence_digest();
        let point = DiagramPlace::Point {
            x: 0.25,
            y: 0.5,
            diagram_width: 640,
            diagram_height: 380,
        };
        let pointed = whole.clone().on_diagram_place(Some(point)).unwrap();
        assert_eq!(pointed.diagram_place(), Some(point));
        assert_ne!(pointed.evidence_digest(), whole_digest);
        assert_eq!(
            whole
                .clone()
                .on_diagram_place(None)
                .unwrap()
                .evidence_digest(),
            whole_digest
        );
        let decoded = SourceAnchor::decode(
            &pointed.encode().unwrap(),
            &pointed.evidence_digest(),
            source.as_bytes(),
        )
        .unwrap();
        assert_eq!(decoded, pointed);
        // An encoding stored before diagram places reads as the whole diagram.
        let mut stored: serde_json::Value = serde_json::from_str(&whole.encode().unwrap()).unwrap();
        stored.as_object_mut().unwrap().remove("diagram_place");
        let decoded =
            SourceAnchor::decode(&stored.to_string(), &whole_digest, source.as_bytes()).unwrap();
        assert_eq!(decoded.diagram_place(), None);

        let outside = DiagramPlace::Box {
            x: 0.75,
            y: 0.0,
            width: 0.5,
            height: 0.5,
            diagram_width: 640,
            diagram_height: 380,
        };
        assert_eq!(
            whole.clone().on_diagram_place(Some(outside)),
            Err(AnchorError::InvalidDiagramPlace)
        );
        let passage =
            SourceAnchor::capture(&snapshot, Utf8Range::new(0, 5), AnchorKind::Passage).unwrap();
        assert_eq!(
            passage.on_diagram_place(Some(point)),
            Err(AnchorError::InvalidDiagramPlace)
        );
    }

    #[test]
    fn maps_utf16_without_rounding_surrogate_or_utf8_boundaries() {
        let source = "a🚀é".as_bytes();

        assert_eq!(
            utf16_range_to_utf8(source, Utf16Range::new(1, 3)).unwrap(),
            Utf8Range::new(1, 5)
        );
        assert_eq!(
            utf16_range_to_utf8(source, Utf16Range::new(2, 3)),
            Err(AnchorError::Utf16SurrogateBoundary)
        );
        assert_eq!(
            utf16_range_to_utf8(source, Utf16Range::new(4, 5)),
            Err(AnchorError::Utf16OutOfBounds)
        );
    }

    #[test]
    fn retains_original_evidence_and_attaches_only_one_identity_checked_match() {
        let original_text = format!("{}selected{}", "a".repeat(300), "b".repeat(300));
        let original = verified("requirements.md", &original_text, "7:11");
        let start = original_text.find("selected").unwrap();
        let anchor = SourceAnchor::capture(
            &original,
            Utf8Range::new(start as u64, (start + "selected".len()) as u64),
            AnchorKind::Passage,
        )
        .unwrap();
        let changed_text = format!("x{}selected{}y", "a".repeat(299), "b".repeat(299));
        let changed = verified("renamed.md", &changed_text, "7:11");

        let AnchorResolution::Attached(attachment) =
            anchor.resolve_current(&changed, Some(original.source()))
        else {
            panic!("the unique identity-checked selection should remain attached")
        };
        assert_eq!(attachment.relative_path(), "renamed.md");
        assert_eq!(
            attachment.revision(),
            revision_digest(changed_text.as_bytes())
        );
        assert_eq!(attachment.basis(), AttachmentBasis::UniqueChangedRevision);
        assert_eq!(anchor.relative_path(), "requirements.md");
        assert_eq!(anchor.selected_source(), "selected");
    }

    #[test]
    fn refuses_unverified_renamed_identity_duplicate_and_removed_content() {
        let source = "before selected after";
        let original = verified("requirements.md", source, "7:11");
        let start = source.find("selected").unwrap();
        let anchor = SourceAnchor::capture(
            &original,
            Utf8Range::new(start as u64, (start + "selected".len()) as u64),
            AnchorKind::Passage,
        )
        .unwrap();

        let unverified = SourceSnapshot::unverified(
            "requirements.md",
            &revision_digest(source.as_bytes()),
            source.as_bytes(),
        )
        .unwrap();
        assert_eq!(
            anchor.resolve(&unverified),
            AnchorResolution::Unattached(UnattachedReason::UnverifiedFileIdentity)
        );
        assert_eq!(
            anchor.resolve(&verified("other.md", source, "8:12")),
            AnchorResolution::Unattached(UnattachedReason::DifferentFileIdentity)
        );
        assert_eq!(
            anchor.resolve(&verified(
                "requirements.md",
                "before selected after before selected after",
                "7:11"
            )),
            AnchorResolution::Unattached(UnattachedReason::DuplicateMatch { occurrences: 2 })
        );
        assert_eq!(
            anchor.resolve(&verified("requirements.md", "before removed after", "7:11")),
            AnchorResolution::Unattached(UnattachedReason::RemovedContent)
        );
        assert_eq!(
            SourceAnchor::capture(
                &unverified,
                Utf8Range::new(start as u64, (start + "selected".len()) as u64),
                AnchorKind::Passage,
            ),
            Err(AnchorError::UnverifiedSnapshot)
        );
    }
}
