//! Element anchors on designs (SPEC-024 design §7, REQ-182): the landmarks captured with an
//! element's start tag and the landmark step of relocation.
//!
//! An element anchor's range and quote are the element's start tag, so capture and the
//! exact-quote and unchanged-region steps of `relocation` are shared with passages. The core
//! derives every landmark from the revision's [`SourceMap`], never from the frame; only a
//! stand-in (the element the frame showed when it has no place of its own) and an area's region
//! come from the interface. Depends on `design::source_map`; nothing in `design` depends on this.
use super::{AnchorError, AnchorKind, SourceAnchor, UnattachedReason, Utf8Range, relocation};
use crate::design::source_map::{
    ElementEnd, SourceElement, SourceMap, bogus_comment_end, comment_end,
};
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::time::{Duration, Instant};

/// Most classes kept as landmarks, in source order without duplicates.
pub const ELEMENT_CLASS_LIMIT: usize = 16;
/// Most path steps kept, the innermost ones.
pub const ELEMENT_PATH_LIMIT: usize = 32;
/// Most characters of a text excerpt, after whitespace is collapsed.
pub const ELEMENT_TEXT_EXCERPT_CHARS: usize = 200;
/// Longest `tag#id.class` step of a stand-in's path, in bytes: the design protocol's longest tag
/// (64), `#`, id (256), `.` and class list (512) of a reported path step.
pub const STAND_IN_STEP_BYTES: usize = 64 + 1 + 256 + 1 + 512;

/// Landmark relocation gives up on larger designs rather than compare unboundedly.
const MAX_ELEMENTS: usize = 4096;
const BUDGET: Duration = Duration::from_millis(50);
/// Elements whose content is never shown as text, so it is no part of an excerpt.
const HIDDEN_CONTENT: [&str; 4] = ["script", "style", "template", "noscript"];

/// What an element anchor stands for.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ElementScope {
    /// A selected element.
    Element,
    /// The design as a whole: a request without an element (D28) or an area (D58), anchored on
    /// the document's first start tag.
    WholeDesign,
}

/// Landmarks that identify an element when its start tag's text moved or changed (D22), kept
/// with the anchor as immutable evidence and covered by its digest.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ElementLandmarks {
    pub scope: ElementScope,
    /// ASCII-lowercased tag name.
    pub tag: String,
    /// The `id` attribute as written; an empty `id` is none.
    pub id: Option<String>,
    /// At most [`ELEMENT_CLASS_LIMIT`] classes, in source order without duplicates.
    pub classes: Vec<String>,
    /// `tag#id.class` steps from the root to the element's parent, at most the innermost
    /// [`ELEMENT_PATH_LIMIT`]. The element's own tag, id and classes are separate landmarks, so
    /// the path still matches when they change.
    pub path: Vec<String>,
    /// The element's shown source text, whitespace collapsed, at most
    /// [`ELEMENT_TEXT_EXCERPT_CHARS`] characters; empty for void and unclosed elements.
    pub text_excerpt: String,
    /// Set when the selected element has no place of its own; this anchor is its nearest
    /// source element.
    pub stand_in: Option<StandIn>,
    /// The region of an area on this screen; whole-design anchors only.
    pub region: Option<Region>,
    /// The point a person pointed at on this element (SPEC-034 D8); element anchors only. An
    /// encoding stored before points existed has none.
    #[serde(default)]
    pub point: Option<DesignPoint>,
}

/// The element the frame showed when it has no source place of its own (design §5): this anchor
/// is on its nearest ancestor with a unique place.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct StandIn {
    pub reason: StandInReason,
    /// `tag#id.class` steps as the frame reported them, at most [`ELEMENT_PATH_LIMIT`] of at most
    /// [`STAND_IN_STEP_BYTES`] each.
    pub path: Vec<String>,
    /// At most [`ELEMENT_TEXT_EXCERPT_CHARS`] characters.
    pub text_excerpt: String,
}

/// Why a selected element has no place of its own.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum StandInReason {
    /// Created or cloned by the design's script.
    ScriptMade,
    /// An `html`, `head`, `body` or `tbody` element the browser implied.
    BrowserAdded,
}

/// An area's region on one screen, in CSS pixels of the viewport it was drawn at.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct Region {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub viewport_width: u32,
    pub viewport_height: u32,
}

// Capture refuses non-finite coordinates (and JSON has none), so equality is reflexive.
impl Eq for Region {}

impl Region {
    fn validate(&self) -> Result<(), AnchorError> {
        let finite = [self.x, self.y, self.width, self.height]
            .iter()
            .all(|value| value.is_finite());
        if finite
            && self.width > 0.0
            && self.height > 0.0
            && self.viewport_width > 0
            && self.viewport_height > 0
        {
            Ok(())
        } else {
            Err(AnchorError::InvalidRegion)
        }
    }
}

/// A point a person pointed at on one screen (SPEC-034 D8), in CSS pixels of the viewport it was
/// pointed at, which it lies inside.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct DesignPoint {
    pub x: f64,
    pub y: f64,
    pub viewport_width: u32,
    pub viewport_height: u32,
}

// Capture refuses non-finite coordinates (and JSON has none), so equality is reflexive.
impl Eq for DesignPoint {}

impl DesignPoint {
    fn validate(&self) -> Result<(), AnchorError> {
        if self.viewport_width > 0
            && self.viewport_height > 0
            && (0.0..=f64::from(self.viewport_width)).contains(&self.x)
            && (0.0..=f64::from(self.viewport_height)).contains(&self.y)
        {
            Ok(())
        } else {
            Err(AnchorError::InvalidPoint)
        }
    }
}

impl StandIn {
    fn validate(&self) -> Result<(), AnchorError> {
        if self.path.len() <= ELEMENT_PATH_LIMIT
            && self
                .path
                .iter()
                .all(|step| step.len() <= STAND_IN_STEP_BYTES)
            && self.text_excerpt.chars().count() <= ELEMENT_TEXT_EXCERPT_CHARS
        {
            Ok(())
        } else {
            Err(AnchorError::StandInTooLarge)
        }
    }
}

/// What the interface selected on a design; the core derives the anchor's range and landmarks.
#[derive(Clone, Debug, PartialEq)]
pub enum ElementPlace {
    /// The element whose start tag begins at `offset` (its `data-ps-at`); `point` is set for a
    /// point a person pointed at on it.
    Element {
        offset: u64,
        stand_in: Option<StandIn>,
        point: Option<DesignPoint>,
    },
    /// The whole design; `region` is set for an area drawn on this screen.
    WholeDesign { region: Option<Region> },
}

impl ElementLandmarks {
    /// The place these landmarks were captured for, with the anchor's start-tag `range`.
    pub(super) fn place(&self, range: Utf8Range) -> ElementPlace {
        match self.scope {
            ElementScope::Element => ElementPlace::Element {
                offset: range.start(),
                stand_in: self.stand_in.clone(),
                point: self.point,
            },
            ElementScope::WholeDesign => ElementPlace::WholeDesign {
                region: self.region,
            },
        }
    }

    /// Appends the landmarks to an anchor's `digest-v2` encoding, in field order.
    pub(super) fn digest(&self, encoder: &mut crate::digest::DigestEncoder) {
        encoder
            .text(match self.scope {
                ElementScope::Element => "Element",
                ElementScope::WholeDesign => "WholeDesign",
            })
            .text(&self.tag)
            .optional_text(self.id.as_deref())
            .list(&self.classes, |encoder, class| {
                encoder.text(class);
            })
            .list(&self.path, |encoder, step| {
                encoder.text(step);
            })
            .text(&self.text_excerpt)
            .optional_list(
                self.stand_in.as_ref().map(std::slice::from_ref),
                |encoder, stand_in| {
                    encoder
                        .text(match stand_in.reason {
                            StandInReason::ScriptMade => "ScriptMade",
                            StandInReason::BrowserAdded => "BrowserAdded",
                        })
                        .list(&stand_in.path, |encoder, step| {
                            encoder.text(step);
                        })
                        .text(&stand_in.text_excerpt);
                },
            )
            .optional_list(
                self.region.as_ref().map(std::slice::from_ref),
                |encoder, region| {
                    encoder
                        .number(region.x.to_bits())
                        .number(region.y.to_bits())
                        .number(region.width.to_bits())
                        .number(region.height.to_bits())
                        .number(u64::from(region.viewport_width))
                        .number(u64::from(region.viewport_height));
                },
            );
        // Appended only when present, so anchors captured before points existed keep their digest.
        if let Some(point) = &self.point {
            encoder
                .number(point.x.to_bits())
                .number(point.y.to_bits())
                .number(u64::from(point.viewport_width))
                .number(u64::from(point.viewport_height));
        }
    }
}

impl SourceAnchor {
    /// Captures an element anchor on a design (REQ-182.1): the start tag of the element at the
    /// place's offset, or of the document's first element for the whole design, with its quote,
    /// context and source-derived landmarks.
    ///
    /// Errors: an offset that is not exactly a start tag (REQ-189.2), a design without elements,
    /// an invalid region or oversized stand-in, and every error of a source capture.
    pub(crate) fn capture_element(
        snapshot: &super::SourceSnapshot,
        place: ElementPlace,
    ) -> Result<Self, AnchorError> {
        let text = std::str::from_utf8(snapshot.source()).map_err(|_| AnchorError::InvalidUtf8)?;
        let map = SourceMap::parse(text).map_err(|_| AnchorError::DesignTooLarge)?;
        let (element, scope, stand_in, region, point) = match place {
            ElementPlace::Element {
                offset,
                stand_in,
                point,
            } => {
                if let Some(stand_in) = &stand_in {
                    stand_in.validate()?;
                }
                if let Some(point) = &point {
                    point.validate()?;
                }
                let element = usize::try_from(offset)
                    .ok()
                    .and_then(|offset| map.element_at(offset))
                    .ok_or(AnchorError::NotAStartTag)?;
                (element, ElementScope::Element, stand_in, None, point)
            }
            ElementPlace::WholeDesign { region } => {
                if let Some(region) = &region {
                    region.validate()?;
                }
                let element = map.elements().first().ok_or(AnchorError::NoElement)?;
                (element, ElementScope::WholeDesign, None, region, None)
            }
        };
        let mut anchor =
            Self::capture_source(snapshot, range_of(element.start_tag()), AnchorKind::Element)?;
        anchor.element = Some(Box::new(ElementLandmarks {
            scope,
            tag: element.tag().to_owned(),
            id: id_of(&map, element),
            classes: classes_of(&map, element),
            path: path_of(&map, element),
            text_excerpt: text_excerpt_of(&map, element),
            stand_in,
            region,
            point,
        }));
        Ok(anchor)
    }
}

/// Relocates an element anchor in a changed revision (REQ-182.2). A whole-design anchor follows
/// the first start tag. An element anchor takes the exact quote with context or the
/// unchanged-region mapping when that lands exactly on a start tag, else the one element its
/// landmarks single out; equal candidates are never chosen between. `original` is the anchor's
/// own revision, when retained.
pub(super) fn locate(
    anchor: &SourceAnchor,
    landmarks: &ElementLandmarks,
    original: Option<&[u8]>,
    current: &str,
) -> Result<Utf8Range, UnattachedReason> {
    let deadline = Instant::now() + BUDGET;
    let map = SourceMap::parse(current).map_err(|_| UnattachedReason::RelocationLimit)?;
    if landmarks.scope == ElementScope::WholeDesign {
        return map
            .elements()
            .first()
            .map(|element| range_of(element.start_tag()))
            .ok_or(UnattachedReason::RemovedContent);
    }
    // A quote found in a comment, script or attribute value is not the element.
    let quoted = relocation::locate_exact(anchor, original, current)
        .ok()
        .filter(|range| {
            usize::try_from(range.start())
                .ok()
                .and_then(|start| map.element_at(start))
                .is_some_and(|element| range_of(element.start_tag()) == *range)
        });
    match quoted {
        Some(range) => Ok(range),
        None => {
            let original = original
                .map(std::str::from_utf8)
                .transpose()
                .map_err(|_| UnattachedReason::OriginalRangeInvalid)?
                .map(SourceMap::parse)
                .transpose()
                .map_err(|_| UnattachedReason::RelocationLimit)?;
            locate_by_landmarks(&map, original.as_ref(), landmarks, deadline)
        }
    }
}

/// One landmark step: whether an element of `map` with the anchor's tag matches the landmarks.
type LandmarkStep = fn(&SourceMap<'_>, &SourceElement, &ElementLandmarks) -> bool;

/// The landmark steps in order: the same id; the same class set and text; the same path and text.
const LANDMARK_STEPS: [LandmarkStep; 3] = [
    |map, element, landmarks| landmarks.id.is_some() && id_of(map, element) == landmarks.id,
    |map, element, landmarks| {
        class_set(classes_of(map, element)) == class_set(landmarks.classes.clone())
            && text_excerpt_of(map, element) == landmarks.text_excerpt
    },
    |map, element, landmarks| {
        path_of(map, element) == landmarks.path
            && text_excerpt_of(map, element) == landmarks.text_excerpt
    },
];

/// The one element with the same tag and id, else with the same tag, class set and text, else
/// with the same path and text. A step counts only when it singles out one element in the
/// current revision and, when the anchor's own revision is retained, singled out one there too:
/// a deleted element must not re-attach to a look-alike (two `<img class="avatar">`). A step
/// with several candidates passes to the next; when no step is unique the anchor is unattached.
fn locate_by_landmarks(
    map: &SourceMap<'_>,
    original: Option<&SourceMap<'_>>,
    landmarks: &ElementLandmarks,
    deadline: Instant,
) -> Result<Utf8Range, UnattachedReason> {
    let too_large = |map: &SourceMap<'_>| map.elements().len() > MAX_ELEMENTS;
    if too_large(map) || original.is_some_and(too_large) {
        return Err(UnattachedReason::RelocationLimit);
    }
    let mut ambiguous = None;
    for step in LANDMARK_STEPS {
        let found = matching(map, landmarks, step, deadline)?;
        let original_matches = match original {
            Some(original) => matching(original, landmarks, step, deadline)?.len(),
            None => 1,
        };
        match found.as_slice() {
            [only] if original_matches == 1 => return Ok(range_of(only.start_tag())),
            [] => {}
            [_] => {
                ambiguous.get_or_insert(original_matches);
            }
            several => {
                ambiguous.get_or_insert(several.len());
            }
        }
    }
    Err(
        ambiguous.map_or(UnattachedReason::RemovedContent, |occurrences| {
            UnattachedReason::DuplicateMatch { occurrences }
        }),
    )
}

/// The elements of `map` with the anchor's tag that `step` accepts, within the deadline.
fn matching<'m>(
    map: &'m SourceMap<'_>,
    landmarks: &ElementLandmarks,
    step: LandmarkStep,
    deadline: Instant,
) -> Result<Vec<&'m SourceElement>, UnattachedReason> {
    let mut found = Vec::new();
    for element in map
        .elements()
        .iter()
        .filter(|element| element.tag() == landmarks.tag)
    {
        if Instant::now() >= deadline {
            return Err(UnattachedReason::RelocationLimit);
        }
        if step(map, element, landmarks) {
            found.push(element);
        }
    }
    Ok(found)
}

fn class_set(mut classes: Vec<String>) -> Vec<String> {
    classes.sort_unstable();
    classes
}

fn range_of(range: Range<usize>) -> Utf8Range {
    Utf8Range::new(range.start as u64, range.end as u64)
}

fn id_of(map: &SourceMap<'_>, element: &SourceElement) -> Option<String> {
    map.attribute_value(element, "id")
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
}

fn classes_of(map: &SourceMap<'_>, element: &SourceElement) -> Vec<String> {
    let mut classes: Vec<String> = Vec::new();
    for class in map
        .attribute_value(element, "class")
        .unwrap_or_default()
        .split_ascii_whitespace()
    {
        if classes.len() == ELEMENT_CLASS_LIMIT {
            break;
        }
        if !classes.iter().any(|kept| kept == class) {
            classes.push(class.to_owned());
        }
    }
    classes
}

fn path_of(map: &SourceMap<'_>, element: &SourceElement) -> Vec<String> {
    let mut steps = Vec::new();
    let mut next = element.parent().and_then(|parent| map.element(parent));
    while let Some(current) = next {
        if steps.len() == ELEMENT_PATH_LIMIT {
            break;
        }
        let mut step = current.tag().to_owned();
        if let Some(id) = id_of(map, current) {
            step.push('#');
            step.push_str(&id);
        }
        for class in classes_of(map, current) {
            step.push('.');
            step.push_str(&class);
        }
        steps.push(step);
        next = current.parent().and_then(|parent| map.element(parent));
    }
    steps.reverse();
    steps
}

/// The text between the element's start and end tags without markup, comments or the content
/// of [`HIDDEN_CONTENT`] elements; character references stay as written.
pub(crate) fn text_excerpt_of(map: &SourceMap<'_>, element: &SourceElement) -> String {
    let ElementEnd::EndTag(end_tag) = element.end() else {
        return String::new();
    };
    let source = map.source();
    let content_end = end_tag.start;
    let mut excerpt = Excerpt::default();
    let mut at = element.start_tag().end;
    for descendant in map.elements()[element.id().index() + 1..]
        .iter()
        .take_while(|descendant| descendant.offset() < content_end)
    {
        // Elements inside a hidden element were skipped with it.
        if descendant.offset() < at {
            continue;
        }
        excerpt.push_markup(&source[at..descendant.offset()]);
        if excerpt.is_full() {
            return excerpt.text;
        }
        at = if HIDDEN_CONTENT.contains(&descendant.tag()) {
            descendant.full_range().end
        } else {
            descendant.start_tag().end
        };
    }
    if at < content_end {
        excerpt.push_markup(&source[at..content_end]);
    }
    excerpt.text
}

/// Text collected with whitespace collapsed, up to [`ELEMENT_TEXT_EXCERPT_CHARS`] characters.
#[derive(Default)]
struct Excerpt {
    text: String,
    chars: usize,
    space_pending: bool,
}

impl Excerpt {
    fn is_full(&self) -> bool {
        self.chars == ELEMENT_TEXT_EXCERPT_CHARS
    }

    /// Adds source between elements, skipping end tags, comments and other `<!`/`<?` markup the
    /// way the source map's tokenizer does.
    fn push_markup(&mut self, markup: &str) {
        let mut rest = markup;
        while !rest.is_empty() && !self.is_full() {
            let skip_to = if rest.starts_with("<!--") {
                Some(comment_end(rest.as_bytes(), 4))
            } else if rest.starts_with("<!")
                || rest.starts_with("<?")
                || (rest.starts_with("</")
                    && rest[2..].starts_with(|character: char| character.is_ascii_alphabetic()))
            {
                Some(bogus_comment_end(rest.as_bytes(), 2))
            } else {
                None
            };
            match skip_to {
                Some(end) => rest = &rest[end..],
                None => {
                    let Some(character) = rest.chars().next() else {
                        break;
                    };
                    self.push_char(character);
                    rest = &rest[character.len_utf8()..];
                }
            }
        }
    }

    fn push_char(&mut self, character: char) {
        if character.is_whitespace() {
            self.space_pending = !self.text.is_empty();
            return;
        }
        if self.space_pending {
            self.space_pending = false;
            self.text.push(' ');
            self.chars += 1;
            if self.is_full() {
                return;
            }
        }
        self.text.push(character);
        self.chars += 1;
    }
}

#[cfg(test)]
#[path = "element_tests.rs"]
mod tests;
