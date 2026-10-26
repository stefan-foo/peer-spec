//! Byte-exact element places in a design's HTML source (SPEC-024 design §5, ADR-001).
//!
//! [`SourceMap::parse`] tokenizes a design the way a browser's HTML tokenizer does, as far as
//! element places need: the data state, start and end tags with quoted and unquoted attribute
//! values, comments (including the abrupt `<!-->` and `--!>` forms), `<!DOCTYPE>` and other bogus
//! comments, CDATA sections in SVG and MathML, raw text (`script` with its escaped states,
//! `style`, `xmp`, `iframe`, `noembed`, `noframes`, `noscript`), escapable raw text (`textarea`,
//! `title`) and `plaintext`. It does **not** build the browser's tree: implied elements,
//! implied end tags and misnesting are left to the browser, whose tree carries each element's
//! start-tag offset through the served copy's `data-ps-at` attribute.
//!
//! Structure comes from a name stack: an end tag closes the nearest open element of that name;
//! elements it skips, and elements still open at the end, are *unclosed*. An unclosed element's
//! full range is its start tag alone (REQ-182.4) and the elements after it belong to its parent,
//! so every element's range contains its children's. An HTML tag that breaks out of SVG or
//! MathML content leaves the foreign elements above the nearest HTML element or integration
//! point unclosed, as the browser's tree builder pops them. Parents are resolved in one pass
//! after tokenizing, so parsing stays linear however deeply unclosed elements nest.
//!
//! The map borrows the revision's text; offsets are UTF-8 byte offsets of that text, including a
//! byte-order mark. It depends on `files` (the text limit), `anchors` (line numbers) and
//! `source_diff` (the line comparison behind [`changed_elements`]) only.

use crate::{anchors::SourceLines, files::TEXT_LIMIT};
use serde::Serialize;
use similar::DiffTag;
use std::time::{Duration, Instant};
use std::{collections::HashMap, fmt, ops::Range};

/// The attribute the served copy adds to every start tag, holding the tag's source offset.
pub const SERVED_OFFSET_ATTRIBUTE: &str = "data-ps-at";

/// The style the served copy adds right after the probe (D66): thin scrollbars on a transparent
/// track, so a design shown in a narrow frame loses little width to classic scrollbars and the
/// frame matches the app's quiet look. It sits at the start of the head, so a design's own
/// scrollbar rules win. It is added to the served copy only; the file on disk never carries it.
pub const FRAME_STYLE: &str =
    "<style>html{scrollbar-width:thin;scrollbar-color:rgba(128,128,128,.5) transparent}</style>";

/// The longest probe script URL accepted by [`ProbeScript::new`].
const PROBE_SOURCE_LIMIT: usize = 512;

/// Index of an element in its [`SourceMap`], in source order of the start tags.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ElementId(usize);

impl ElementId {
    /// The element's position among the map's elements.
    pub const fn index(self) -> usize {
        self.0
    }
}

/// The namespace an element is tokenized in; foreign elements honour `/>` and allow CDATA.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Namespace {
    Html,
    Svg,
    MathMl,
}

/// How an element's source ends.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ElementEnd {
    /// An HTML void element (`br`, `img`, …): the start tag is the whole element.
    Void,
    /// A foreign (SVG or MathML) element written `<tag … />`.
    SelfClosing,
    /// The matching end tag, from its `<` to after its `>`.
    EndTag(Range<usize>),
    /// No end tag closes it: an end tag of an ancestor did, or the source ended.
    Unclosed,
}

/// How an attribute value is delimited in the source.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AttributeQuote {
    Double,
    Single,
    Unquoted,
}

/// An attribute value's raw source (character references are not decoded).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AttributeValue {
    range: Range<usize>,
    quote: AttributeQuote,
}

impl AttributeValue {
    /// The value's bytes, without its quotes.
    pub fn range(&self) -> Range<usize> {
        self.range.clone()
    }
    pub const fn quote(&self) -> AttributeQuote {
        self.quote
    }
}

/// One attribute of a start tag as written, duplicates included.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceAttribute {
    /// ASCII-lowercased, as the browser stores it.
    name: String,
    name_range: Range<usize>,
    /// `None` for an attribute written without `=`.
    value: Option<AttributeValue>,
}

impl SourceAttribute {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn name_range(&self) -> Range<usize> {
        self.name_range.clone()
    }
    pub const fn value(&self) -> Option<&AttributeValue> {
        self.value.as_ref()
    }
    /// The attribute as written: from its name to the end of its value, the closing quote
    /// included.
    pub fn source_range(&self) -> Range<usize> {
        let end = match &self.value {
            None => self.name_range.end,
            Some(value) => match value.quote {
                AttributeQuote::Double | AttributeQuote::Single => value.range.end + 1,
                AttributeQuote::Unquoted => value.range.end,
            },
        };
        self.name_range.start..end
    }
}

/// One start tag of the source with its end and its place in the name-stack structure.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceElement {
    id: ElementId,
    /// ASCII-lowercased tag name.
    tag: String,
    namespace: Namespace,
    /// From the `<` to after the `>`.
    start_tag: Range<usize>,
    /// Where the tag name ends; the served copy inserts its attribute here.
    name_end: usize,
    end: ElementEnd,
    parent: Option<ElementId>,
    children: Vec<ElementId>,
    attributes: Vec<SourceAttribute>,
}

impl SourceElement {
    pub const fn id(&self) -> ElementId {
        self.id
    }
    pub fn tag(&self) -> &str {
        &self.tag
    }
    pub const fn namespace(&self) -> Namespace {
        self.namespace
    }
    /// The offset of the start tag's `<`: the element's place, as `data-ps-at` carries it.
    pub const fn offset(&self) -> usize {
        self.start_tag.start
    }
    pub fn start_tag(&self) -> Range<usize> {
        self.start_tag.clone()
    }
    /// Where the tag name ends inside the start tag.
    pub const fn name_end(&self) -> usize {
        self.name_end
    }
    pub const fn end(&self) -> &ElementEnd {
        &self.end
    }
    /// Start tag to matching end tag, or the start tag alone for void, self-closing and
    /// unclosed elements (REQ-182.4).
    pub fn full_range(&self) -> Range<usize> {
        match &self.end {
            ElementEnd::EndTag(end_tag) => self.start_tag.start..end_tag.end,
            ElementEnd::Void | ElementEnd::SelfClosing | ElementEnd::Unclosed => {
                self.start_tag.clone()
            }
        }
    }
    pub const fn parent(&self) -> Option<ElementId> {
        self.parent
    }
    /// Child elements in source order.
    pub fn children(&self) -> &[ElementId] {
        &self.children
    }
    /// Attributes in source order, duplicates included.
    pub fn attributes(&self) -> &[SourceAttribute] {
        &self.attributes
    }
    /// The first attribute named `name` (lowercase), the one the browser keeps.
    pub fn attribute(&self, name: &str) -> Option<&SourceAttribute> {
        self.attributes
            .iter()
            .find(|attribute| attribute.name == name)
    }
}

/// The probe `<script>` the served copy inserts; its URL is checked so the markup stays one
/// well-formed element whatever the caller passes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProbeScript {
    markup: String,
}

impl ProbeScript {
    /// A probe loaded from `src`, a root-relative URL path of ASCII letters, digits, `/`, `.`,
    /// `_` and `-` (at most 512 bytes).
    pub fn new(src: &str) -> Result<Self, SourceMapError> {
        let valid = src.starts_with('/')
            && src.len() <= PROBE_SOURCE_LIMIT
            && src
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"/._-".contains(&byte));
        if !valid {
            return Err(SourceMapError::InvalidProbeSource);
        }
        Ok(Self {
            markup: format!("<script src=\"{src}\"></script>"),
        })
    }
    pub fn markup(&self) -> &str {
        &self.markup
    }
}

/// Why a source map or served copy could not be made.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SourceMapError {
    /// The design is larger than the text limit.
    TooLarge { bytes: usize, limit: u64 },
    /// The probe URL is not a plain root-relative path.
    InvalidProbeSource,
}

impl fmt::Display for SourceMapError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { bytes, limit } => {
                write!(formatter, "design is {bytes} bytes; limit is {limit}")
            }
            Self::InvalidProbeSource => formatter.write_str("probe script URL is not a plain path"),
        }
    }
}

impl std::error::Error for SourceMapError {}

/// The elements of one design revision with their exact source ranges.
///
/// Immutable after [`SourceMap::parse`]; it borrows the revision's text, so offsets always refer
/// to the bytes it was made from.
#[derive(Clone, Debug)]
pub struct SourceMap<'a> {
    source: &'a str,
    /// In source order of their start tags; `ElementId(i)` is `elements[i]`.
    elements: Vec<SourceElement>,
    /// Elements without a parent, in source order.
    roots: Vec<ElementId>,
    /// Where the served copy inserts the probe script.
    probe_at: usize,
}

impl<'a> SourceMap<'a> {
    /// Tokenizes `source`, a design of at most the text limit (2 MiB).
    pub fn parse(source: &'a str) -> Result<Self, SourceMapError> {
        if source.len() as u64 > TEXT_LIMIT {
            return Err(SourceMapError::TooLarge {
                bytes: source.len(),
                limit: TEXT_LIMIT,
            });
        }
        Ok(Tokenizer::new(source).run())
    }

    pub const fn source(&self) -> &'a str {
        self.source
    }

    /// All elements in source order.
    pub fn elements(&self) -> &[SourceElement] {
        &self.elements
    }

    /// The element `id` names, or `None` for an id of another map.
    pub fn element(&self, id: ElementId) -> Option<&SourceElement> {
        self.elements.get(id.0)
    }

    /// Elements without a parent, in source order.
    pub fn roots(&self) -> &[ElementId] {
        &self.roots
    }

    /// The element whose start tag begins exactly at `offset`; any other offset (inside a tag,
    /// in text, a comment or raw text) is refused with `None` (REQ-189.2).
    pub fn element_at(&self, offset: usize) -> Option<&SourceElement> {
        self.elements
            .binary_search_by_key(&offset, SourceElement::offset)
            .ok()
            .map(|index| &self.elements[index])
    }

    /// The raw value of `element`'s first attribute named `name` (lowercase); an attribute
    /// written without a value gives `""`.
    pub fn attribute_value(&self, element: &SourceElement, name: &str) -> Option<&'a str> {
        let source = self.source;
        element.attribute(name).map(|attribute| {
            attribute
                .value
                .as_ref()
                .map_or("", |value| &source[value.range.clone()])
        })
    }

    /// Whether `element` holds only text in the file (REQ-180.1): it has an end tag, no child
    /// elements, is not a raw-text, escapable raw-text or `plaintext` element, and its content
    /// holds no other markup: no comment, doctype, CDATA or bogus comment (`<!`), processing
    /// instruction (`<?`) or stray end tag (`</`), which replacing the text would delete.
    pub fn holds_only_text(&self, element: &SourceElement) -> bool {
        const NOT_TEXT: &[&str] = &[
            "script",
            "style",
            "xmp",
            "iframe",
            "noembed",
            "noframes",
            "noscript",
            "textarea",
            "title",
            "plaintext",
        ];
        let ElementEnd::EndTag(end_tag) = &element.end else {
            return false;
        };
        let content = &self.source.as_bytes()[element.start_tag.end..end_tag.start];
        element.children.is_empty()
            && !NOT_TEXT.contains(&element.tag.as_str())
            && !content
                .windows(2)
                .any(|pair| pair[0] == b'<' && matches!(pair[1], b'!' | b'?' | b'/'))
    }

    /// The tags of the custom elements the source uses: HTML elements whose name holds a hyphen,
    /// sorted and once each (design §23: a screen uses a component when it writes its tag).
    pub fn custom_element_tags(&self) -> std::collections::BTreeSet<&str> {
        self.elements
            .iter()
            .filter(|element| element.namespace == Namespace::Html && element.tag.contains('-'))
            .map(SourceElement::tag)
            .collect()
    }

    /// The lines `element`'s full range covers.
    pub fn lines(&self, element: &SourceElement) -> SourceLines {
        let range = element.full_range();
        SourceLines::of(self.source, range.start, range.end)
    }

    /// The sibling element before `element` (same parent, or both roots).
    pub fn previous_sibling(&self, element: &SourceElement) -> Option<&SourceElement> {
        let siblings = self.siblings(element);
        let position = siblings.binary_search(&element.id).ok()?;
        position
            .checked_sub(1)
            .and_then(|previous| self.element(siblings[previous]))
    }

    /// The sibling element after `element` (same parent, or both roots).
    pub fn next_sibling(&self, element: &SourceElement) -> Option<&SourceElement> {
        let siblings = self.siblings(element);
        let position = siblings.binary_search(&element.id).ok()?;
        siblings
            .get(position + 1)
            .and_then(|next| self.element(*next))
    }

    fn siblings(&self, element: &SourceElement) -> &[ElementId] {
        match element.parent.and_then(|parent| self.element(parent)) {
            Some(parent) => &parent.children,
            None => &self.roots,
        }
    }

    /// Where the served copy inserts the probe: right after the first `<head>` start tag when
    /// only `html` precedes it, else before the first element, else at the end.
    pub const fn probe_offset(&self) -> usize {
        self.probe_at
    }

    /// The copy the design protocol serves (ADR-001): ` data-ps-at="<offset>"` right after every
    /// start tag's name, so it precedes (and wins over) any attribute of that name in the
    /// source, and at [`Self::probe_offset`] the probe script when `probe` is given, then
    /// [`FRAME_STYLE`]. Removing exactly those insertions gives the source back.
    pub fn served_copy(&self, probe: Option<&ProbeScript>) -> String {
        self.served_copy_omitting(probe, &[])
    }

    /// [`Self::served_copy`] without the source bytes of `omitted` (sorted, disjoint ranges of
    /// this source): an element whose start tag lies inside an omitted range gets no attribute,
    /// every other element keeps its own offset. The probe and [`FRAME_STYLE`] are always
    /// inserted. A variation view omits the other alternatives this way (design §19).
    pub fn served_copy_omitting(
        &self,
        probe: Option<&ProbeScript>,
        omitted: &[Range<usize>],
    ) -> String {
        let insertion = format!("{}{FRAME_STYLE}", probe.map_or("", ProbeScript::markup));
        let per_element = SERVED_OFFSET_ATTRIBUTE.len() + 16;
        let mut served = String::with_capacity(
            self.source.len() + self.elements.len() * per_element + insertion.len(),
        );
        let mut copy = OmittingCopy {
            source: self.source,
            omitted,
            next: 0,
        };
        // Name ends grow in source order, so one cursor answers every "inside an omitted
        // range?" question.
        let mut next_omitted = 0;
        let mut copied = 0;
        let mut inserted = false;
        for element in &self.elements {
            if !inserted && self.probe_at <= element.name_end {
                copy.append(&mut served, copied, self.probe_at);
                served.push_str(&insertion);
                copied = self.probe_at;
                inserted = true;
            }
            while omitted
                .get(next_omitted)
                .is_some_and(|range| range.end <= element.name_end)
            {
                next_omitted += 1;
            }
            if omitted
                .get(next_omitted)
                .is_some_and(|range| range.start < element.name_end)
            {
                continue;
            }
            copy.append(&mut served, copied, element.name_end);
            served.push(' ');
            served.push_str(SERVED_OFFSET_ATTRIBUTE);
            served.push_str("=\"");
            served.push_str(&element.offset().to_string());
            served.push('"');
            copied = element.name_end;
        }
        if !inserted {
            copy.append(&mut served, copied, self.probe_at);
            served.push_str(&insertion);
            copied = self.probe_at;
        }
        copy.append(&mut served, copied, self.source.len());
        served
    }

    /// The width in CSS pixels the design declares with `<meta name="viewport" content="width=…">`
    /// (D66, REQ-175.2): a plain number of digits. `device-width`, a missing or malformed
    /// value and a design with no viewport meta give `None`. As in a browser, the last viewport
    /// meta with a `content` attribute decides, and within it the last `width` entry.
    pub fn declared_viewport_width(&self) -> Option<u32> {
        let content = self
            .elements
            .iter()
            .filter(|element| element.namespace == Namespace::Html && element.tag == "meta")
            .filter(|element| {
                self.attribute_value(element, "name")
                    .is_some_and(|name| name.trim().eq_ignore_ascii_case("viewport"))
            })
            .filter_map(|element| self.attribute_value(element, "content"))
            .next_back()?;
        // `width = 393` and `width=393 initial-scale=1` are read as browsers read them.
        let normalized = content.split_whitespace().collect::<Vec<_>>().join(" ");
        let normalized = normalized.replace(" =", "=").replace("= ", "=");
        normalized
            .split([',', ';', ' '])
            .filter_map(|entry| entry.split_once('='))
            .filter(|(key, _)| key.eq_ignore_ascii_case("width"))
            .next_back()
            .and_then(|(_, value)| {
                (!value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()))
                    .then(|| value.parse().ok())
                    .flatten()
            })
    }

    /// The elements to outline for `regions`, changed byte ranges of this revision: an element
    /// whose full range lies inside a region while its parent's does not (an inserted or removed
    /// subtree is outlined once, at its top), and an element that overlaps a region partly while
    /// none of its children meets it (the innermost element holding an edit, or a start tag whose
    /// attributes changed). Start-tag offsets in source order, at most
    /// [`MAXIMUM_CHANGED_ELEMENTS`].
    ///
    /// The regions are disjoint; sorted, they are searched by binary search, so each element
    /// visits only the regions it meets, and each child test is a binary search among its
    /// children, whose ranges are disjoint and in source order too.
    fn touched_elements(&self, mut regions: Vec<Range<usize>>) -> Vec<u32> {
        regions.sort_unstable_by_key(|region| region.start);
        let meets = |range: &Range<usize>, region: &Range<usize>| {
            range.start < region.end && region.start < range.end
        };
        let inside = |range: &Range<usize>, region: &Range<usize>| {
            region.start <= range.start && range.end <= region.end
        };
        let child_meets = |element: &SourceElement, region: &Range<usize>| {
            let children = &element.children;
            let first = children
                .partition_point(|child| self.elements[child.0].full_range().end <= region.start);
            children
                .get(first)
                .is_some_and(|child| meets(&self.elements[child.0].full_range(), region))
        };
        self.elements
            .iter()
            .filter(|element| {
                let range = element.full_range();
                let first = regions.partition_point(|region| region.end <= range.start);
                regions[first..]
                    .iter()
                    .take_while(|region| region.start < range.end)
                    .any(|region| {
                        if inside(&range, region) {
                            !element
                                .parent
                                .and_then(|parent| self.element(parent))
                                .is_some_and(|parent| inside(&parent.full_range(), region))
                        } else {
                            !child_meets(element, region)
                        }
                    })
            })
            .take(MAXIMUM_CHANGED_ELEMENTS)
            // The source is at most the text limit, so every offset fits.
            .map(|element| u32::try_from(element.offset()).unwrap_or(u32::MAX))
            .collect()
    }
}

/// Appends a source to a served copy without the bytes of omitted ranges, keeping a cursor into
/// the sorted, disjoint `omitted` ranges: callers append in source order, so the whole copy
/// passes each range once.
struct OmittingCopy<'s, 'o> {
    source: &'s str,
    omitted: &'o [Range<usize>],
    /// The first omitted range that may still reach past the bytes appended so far.
    next: usize,
}

impl OmittingCopy<'_, '_> {
    /// Appends the source from `from` to `to` without the omitted bytes; `from` is never before
    /// the previous call's `to`.
    fn append(&mut self, served: &mut String, from: usize, to: usize) {
        let mut at = from;
        while let Some(range) = self.omitted.get(self.next) {
            if range.end <= at {
                self.next += 1;
                continue;
            }
            if range.start >= to {
                break;
            }
            if range.start > at {
                served.push_str(&self.source[at..range.start]);
            }
            at = range.end;
            if range.end > to {
                // The range reaches past `to`: the next call starts inside it.
                break;
            }
            self.next += 1;
        }
        if at < to {
            served.push_str(&self.source[at..to]);
        }
    }
}

/// Most elements [`changed_elements`] reports per side (design §5).
pub const MAXIMUM_CHANGED_ELEMENTS: usize = 200;
/// How long the line comparison behind [`changed_elements`] may search for the closest match;
/// past it the comparison gives broader changed regions, never a wrong one.
const CHANGED_ELEMENTS_BUDGET: Duration = Duration::from_millis(250);

/// The elements a change between two revisions of a design touched (design §5, REQ-186.2), as
/// start-tag offsets: `before` in the old revision (changed and removed elements, outlined in the
/// before view) and `after` in the new one (changed and added elements, outlined in the after
/// view). Each list is in source order and holds at most [`MAXIMUM_CHANGED_ELEMENTS`] offsets.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ChangedElements {
    pub before: Vec<u32>,
    pub after: Vec<u32>,
}

/// Compares two revisions of a design with the line comparison change cards show
/// ([`crate::source_diff`]) and maps its changed lines onto elements
/// ([`SourceMap::touched_elements`]): deleted and replaced lines of `before`, inserted and
/// replacing lines of `after`. A pure insertion touches nothing in `before` and a pure deletion
/// nothing in `after`; the parent of a removed element is outlined only when a line of its own
/// changed. Line granularity means elements sharing a changed line are outlined together. An
/// added design compares against an empty `before`, so its top-level elements are outlined.
pub fn changed_elements(before: &SourceMap<'_>, after: &SourceMap<'_>) -> ChangedElements {
    let comparison = crate::source_diff::line_diff_with_deadline(
        before.source,
        after.source,
        Instant::now() + CHANGED_ELEMENTS_BUDGET,
    );
    // Offsets come from the comparison's own lines, so each line ending it splits at (`\n`,
    // `\r\n` or a lone `\r`) ends a line here too.
    let before_lines = line_starts(comparison.iter_old_slices());
    let after_lines = line_starts(comparison.iter_new_slices());
    let mut removed = Vec::new();
    let mut added = Vec::new();
    for operation in comparison.ops() {
        let (tag, old, new) = operation.as_tag_tuple();
        if tag == DiffTag::Equal {
            continue;
        }
        if !old.is_empty() {
            removed.push(before_lines[old.start]..before_lines[old.end]);
        }
        if !new.is_empty() {
            added.push(after_lines[new.start]..after_lines[new.end]);
        }
    }
    ChangedElements {
        before: before.touched_elements(removed),
        after: after.touched_elements(added),
    }
}

/// The byte offset where each of `lines` starts, followed by their total length, so line range
/// `a..b` is bytes `starts[a]..starts[b]`. `lines` are the comparison's slices of one text,
/// which together make up the whole text.
fn line_starts<'t>(lines: impl Iterator<Item = &'t str>) -> Vec<usize> {
    let mut starts = Vec::with_capacity(lines.size_hint().0 + 1);
    let mut at = 0;
    starts.push(at);
    for line in lines {
        at += line.len();
        starts.push(at);
    }
    starts
}

/// What follows a start tag of an HTML element until its end tag.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Content {
    Markup,
    /// `style`, `xmp`, `iframe`, `noembed`, `noframes`, `noscript`; also `textarea` and `title`
    /// (escapable raw text: character references do not matter for places).
    RawText,
    /// `script`, whose end tag is not recognised inside its escaped `<!-- <script> -->` text.
    ScriptData,
    /// `plaintext`: the rest of the source is text.
    PlainText,
}

/// An element on the name stack.
#[derive(Clone, Copy, Debug)]
struct OpenElement {
    id: ElementId,
    /// The namespace its child elements start in (HTML in integration points).
    children_namespace: Namespace,
}

/// A tag's syntax as scanned, before it is interpreted as an element.
struct ScannedTag {
    name: Range<usize>,
    /// After the `>`.
    end: usize,
    self_closing: bool,
    attributes: Vec<SourceAttribute>,
}

/// One pass over the source, building the elements and their structure.
///
/// While tokenizing, each element's `parent` is its *raw* parent, the element open when its start
/// tag was read; [`Tokenizer::resolve_structure`] turns raw parents into final ones.
struct Tokenizer<'a> {
    source: &'a str,
    bytes: &'a [u8],
    elements: Vec<SourceElement>,
    open: Vec<OpenElement>,
    /// How many elements of each tag name are on `open`, so a stray end tag costs no stack scan.
    open_counts: HashMap<String, usize>,
    head: Option<ElementId>,
    only_html_so_far: bool,
}

impl<'a> Tokenizer<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source,
            bytes: source.as_bytes(),
            elements: Vec::new(),
            open: Vec::new(),
            open_counts: HashMap::new(),
            head: None,
            only_html_so_far: true,
        }
    }

    fn run(mut self) -> SourceMap<'a> {
        let mut position = 0;
        while let Some(less_than) = find_byte(self.bytes, b'<', position) {
            position = self.markup_at(less_than);
        }
        // Elements still open stay `Unclosed`.
        let roots = self.resolve_structure();
        let probe_at = match (self.head, self.elements.first()) {
            (Some(head), _) => self.elements[head.0].start_tag.end,
            (None, Some(first)) => first.offset(),
            (None, None) => self.source.len(),
        };
        SourceMap {
            source: self.source,
            elements: self.elements,
            roots,
            probe_at,
        }
    }

    /// Consumes the markup starting at the `<` at `at`; returns where scanning continues.
    fn markup_at(&mut self, at: usize) -> usize {
        match self.bytes.get(at + 1) {
            Some(b'!') => self.markup_declaration(at),
            Some(b'?') => bogus_comment_end(self.bytes, at + 1),
            Some(b'/') => self.end_tag_at(at),
            Some(byte) if byte.is_ascii_alphabetic() => self.start_tag_at(at),
            _ => at + 1,
        }
    }

    fn markup_declaration(&self, at: usize) -> usize {
        if starts_with(self.bytes, at, b"<!--") {
            comment_end(self.bytes, at + 4)
        } else if self.in_foreign_content() && starts_with(self.bytes, at, b"<![CDATA[") {
            find_sequence(self.bytes, b"]]>", at + 9).map_or(self.bytes.len(), |end| end + 3)
        } else {
            bogus_comment_end(self.bytes, at + 2)
        }
    }

    fn end_tag_at(&mut self, at: usize) -> usize {
        match self.bytes.get(at + 2) {
            Some(byte) if byte.is_ascii_alphabetic() => self.end_tag(at),
            // `</>` is dropped; `</` at the very end is text.
            Some(b'>') => at + 3,
            None => at + 2,
            Some(_) => bogus_comment_end(self.bytes, at + 2),
        }
    }

    /// Scans the end tag whose `<` is at `at` and closes its element; an end tag cut off by
    /// the end of the source is dropped, as the browser drops it.
    fn end_tag(&mut self, at: usize) -> usize {
        match scan_tag(self.source, at + 2) {
            Some(tag) => {
                let name = self.source[tag.name].to_ascii_lowercase();
                self.close(&name, at..tag.end);
                tag.end
            }
            None => self.bytes.len(),
        }
    }

    fn start_tag_at(&mut self, at: usize) -> usize {
        let Some(tag) = scan_tag(self.source, at + 1) else {
            return self.bytes.len();
        };
        let after = tag.end;
        let name = self.source[tag.name.clone()].to_ascii_lowercase();
        let end_tag = match self.open_element(at, name.clone(), tag) {
            Content::Markup => return after,
            Content::PlainText => return self.bytes.len(),
            Content::ScriptData => script_data_end(self.bytes, after),
            Content::RawText => raw_text_end(self.bytes, after, name.as_bytes()),
        };
        end_tag.map_or(self.bytes.len(), |at| self.end_tag(at))
    }

    /// Records the element of a scanned start tag and opens it unless it is void or a
    /// self-closing foreign element; returns what its content is tokenized as.
    fn open_element(&mut self, at: usize, name: String, tag: ScannedTag) -> Content {
        let context = self.children_namespace();
        let namespace = element_namespace(context, &name, &tag.attributes);
        if context != Namespace::Html && namespace == Namespace::Html {
            self.break_out_of_foreign_content();
        }
        let end = if namespace == Namespace::Html && is_void(&name) {
            ElementEnd::Void
        } else if namespace != Namespace::Html && tag.self_closing {
            ElementEnd::SelfClosing
        } else {
            ElementEnd::Unclosed
        };
        let id = ElementId(self.elements.len());
        if namespace == Namespace::Html && name == "head" && self.only_html_so_far {
            self.head = Some(id);
        }
        // Once a head is found, later elements no longer matter for the probe.
        self.only_html_so_far &= name == "html";
        let parent = self.open.last().map(|open| open.id);
        let opens = end == ElementEnd::Unclosed;
        let children_namespace = children_namespace(self.source, namespace, &name, &tag.attributes);
        let content = if opens && namespace == Namespace::Html {
            content_model(&name)
        } else {
            Content::Markup
        };
        self.elements.push(SourceElement {
            id,
            tag: name,
            namespace,
            start_tag: at..tag.end,
            name_end: tag.name.end,
            end,
            parent,
            children: Vec::new(),
            attributes: tag.attributes,
        });
        if opens {
            *self
                .open_counts
                .entry(self.elements[id.0].tag.clone())
                .or_default() += 1;
            self.open.push(OpenElement {
                id,
                children_namespace,
            });
        }
        content
    }

    /// Pops the elements above the nearest HTML element or integration point, leaving them
    /// unclosed, as the tree builder does for an HTML tag inside SVG or MathML content.
    fn break_out_of_foreign_content(&mut self) {
        while self.children_namespace() != Namespace::Html {
            self.pop_open();
        }
    }

    /// Takes the current element off the name stack; it stays `Unclosed` unless the caller
    /// records its end tag.
    fn pop_open(&mut self) -> Option<OpenElement> {
        let popped = self.open.pop()?;
        if let Some(count) = self.open_counts.get_mut(&self.elements[popped.id.0].tag) {
            *count -= 1;
        }
        Some(popped)
    }

    /// Closes the nearest open element named `name` with the end tag at `end_tag`, leaving the
    /// elements above it unclosed; a stray end tag changes nothing.
    ///
    /// A stray end tag returns at once, and every element the scan passes is popped, so all the
    /// scans of one parse together visit each element at most once.
    fn close(&mut self, name: &str, end_tag: Range<usize>) {
        if self.open_counts.get(name).is_none_or(|count| *count == 0) {
            return;
        }
        while let Some(open) = self.pop_open() {
            if self.elements[open.id.0].tag == name {
                self.elements[open.id.0].end = ElementEnd::EndTag(end_tag);
                return;
            }
        }
    }

    /// Replaces each element's raw parent with its final one, fills `children` and returns the
    /// roots. An unclosed element covers only its start tag, so its raw children belong to its
    /// own final parent and follow it as siblings. A raw parent precedes its child in source
    /// order, so one forward pass resolves every element and keeps children in source order.
    fn resolve_structure(&mut self) -> Vec<ElementId> {
        let mut roots = Vec::new();
        for index in 0..self.elements.len() {
            let parent = self.elements[index].parent.and_then(|raw| {
                let raw_parent = &self.elements[raw.0];
                if raw_parent.end == ElementEnd::Unclosed {
                    raw_parent.parent
                } else {
                    Some(raw)
                }
            });
            self.elements[index].parent = parent;
            let id = ElementId(index);
            match parent {
                Some(parent) => self.elements[parent.0].children.push(id),
                None => roots.push(id),
            }
        }
        roots
    }

    fn children_namespace(&self) -> Namespace {
        self.open
            .last()
            .map_or(Namespace::Html, |open| open.children_namespace)
    }

    /// CDATA sections exist only while the current element is SVG or MathML.
    fn in_foreign_content(&self) -> bool {
        self.open
            .last()
            .is_some_and(|open| self.elements[open.id.0].namespace != Namespace::Html)
    }
}

/// Scans a tag from its name at `name_start` (after `<` or `</`) to after its `>`; `None` when
/// the source ends inside the tag.
fn scan_tag(source: &str, name_start: usize) -> Option<ScannedTag> {
    let bytes = source.as_bytes();
    let length = bytes.len();
    let mut at = name_start;
    while at < length && !is_tag_whitespace(bytes[at]) && bytes[at] != b'/' && bytes[at] != b'>' {
        at += 1;
    }
    let name = name_start..at;
    let mut attributes = Vec::new();
    loop {
        // Before an attribute name: whitespace and stray `/` are skipped; `/>` self-closes.
        while at < length && (is_tag_whitespace(bytes[at]) || bytes[at] == b'/') {
            if bytes[at] == b'/' && bytes.get(at + 1) == Some(&b'>') {
                return Some(ScannedTag {
                    name,
                    end: at + 2,
                    self_closing: true,
                    attributes,
                });
            }
            at += 1;
        }
        match bytes.get(at) {
            None => return None,
            Some(b'>') => {
                return Some(ScannedTag {
                    name,
                    end: at + 1,
                    self_closing: false,
                    attributes,
                });
            }
            Some(_) => {}
        }
        // The first character of a name may be `=`.
        let name_range_start = at;
        at += 1;
        while at < length
            && !is_tag_whitespace(bytes[at])
            && !matches!(bytes[at], b'/' | b'>' | b'=')
        {
            at += 1;
        }
        let name_range = name_range_start..at;
        while at < length && is_tag_whitespace(bytes[at]) {
            at += 1;
        }
        let value = if bytes.get(at) == Some(&b'=') {
            at += 1;
            while at < length && is_tag_whitespace(bytes[at]) {
                at += 1;
            }
            match bytes.get(at) {
                None => return None,
                Some(&quote @ (b'"' | b'\'')) => {
                    let end = find_byte(bytes, quote, at + 1)?;
                    let range = at + 1..end;
                    at = end + 1;
                    Some(AttributeValue {
                        range,
                        quote: if quote == b'"' {
                            AttributeQuote::Double
                        } else {
                            AttributeQuote::Single
                        },
                    })
                }
                // `name=>` has an empty value.
                Some(b'>') => Some(AttributeValue {
                    range: at..at,
                    quote: AttributeQuote::Unquoted,
                }),
                Some(_) => {
                    let start = at;
                    while at < length && !is_tag_whitespace(bytes[at]) && bytes[at] != b'>' {
                        at += 1;
                    }
                    Some(AttributeValue {
                        range: start..at,
                        quote: AttributeQuote::Unquoted,
                    })
                }
            }
        } else {
            None
        };
        attributes.push(SourceAttribute {
            name: source[name_range.clone()].to_ascii_lowercase(),
            name_range,
            value,
        });
    }
}

/// The end of a comment whose `<!--` ends at `from`, after its `-->` or `--!>`.
pub(crate) fn comment_end(bytes: &[u8], from: usize) -> usize {
    // `<!-->` and `<!--->` are complete (empty) comments.
    if bytes.get(from) == Some(&b'>') {
        return from + 1;
    }
    if starts_with(bytes, from, b"->") {
        return from + 2;
    }
    let mut at = from;
    while let Some(dashes) = find_sequence(bytes, b"--", at) {
        let mut after = dashes + 2;
        while bytes.get(after) == Some(&b'-') {
            after += 1;
        }
        match bytes.get(after) {
            Some(b'>') => return after + 1,
            Some(b'!') if bytes.get(after + 1) == Some(&b'>') => return after + 2,
            None => return bytes.len(),
            Some(_) => at = after,
        }
    }
    bytes.len()
}

/// The end of a bogus comment or doctype: after the first `>` from `from`.
pub(crate) fn bogus_comment_end(bytes: &[u8], from: usize) -> usize {
    find_byte(bytes, b'>', from).map_or(bytes.len(), |end| end + 1)
}

/// The `<` of the first `</name` followed by whitespace, `/` or `>` from `from`.
fn raw_text_end(bytes: &[u8], from: usize, name: &[u8]) -> Option<usize> {
    let mut at = from;
    while let Some(candidate) = find_sequence(bytes, b"</", at) {
        if is_end_tag_named(bytes, candidate, name) {
            return Some(candidate);
        }
        at = candidate + 1;
    }
    None
}

/// The `<` of the `</script` that ends script data from `from`, following the tokenizer's
/// escaped (`<!--`) and double-escaped (`<!-- <script>`) states.
fn script_data_end(bytes: &[u8], from: usize) -> Option<usize> {
    #[derive(Clone, Copy, PartialEq)]
    enum State {
        Normal,
        Escaped,
        DoubleEscaped,
    }
    let mut state = State::Normal;
    let mut dashes = 0usize;
    let mut at = from;
    while let Some(&byte) = bytes.get(at) {
        match state {
            State::Normal => {
                if byte == b'<' {
                    if is_end_tag_named(bytes, at, b"script") {
                        return Some(at);
                    }
                    if starts_with(bytes, at, b"<!--") {
                        state = State::Escaped;
                        // The `--` of `<!--` counts, so `<!-->` returns at once.
                        dashes = 2;
                        at += 4;
                        continue;
                    }
                }
                at += 1;
            }
            State::Escaped | State::DoubleEscaped => {
                match byte {
                    b'-' => {
                        dashes += 1;
                        at += 1;
                        continue;
                    }
                    b'>' if dashes >= 2 => state = State::Normal,
                    b'<' if state == State::Escaped => {
                        if is_end_tag_named(bytes, at, b"script") {
                            return Some(at);
                        }
                        if is_start_tag_named(bytes, at, b"script") {
                            state = State::DoubleEscaped;
                            dashes = 0;
                            at += 1 + b"script".len();
                            continue;
                        }
                    }
                    b'<' if is_end_tag_named(bytes, at, b"script") => {
                        state = State::Escaped;
                        dashes = 0;
                        at += 2 + b"script".len();
                        continue;
                    }
                    _ => {}
                }
                dashes = 0;
                at += 1;
            }
        }
    }
    None
}

/// `</name` (ASCII case-insensitive) at `at`, followed by whitespace, `/` or `>`.
fn is_end_tag_named(bytes: &[u8], at: usize, name: &[u8]) -> bool {
    starts_with(bytes, at, b"</") && is_named(bytes, at + 2, name)
}

/// `<name` (ASCII case-insensitive) at `at`, followed by whitespace, `/` or `>`.
fn is_start_tag_named(bytes: &[u8], at: usize, name: &[u8]) -> bool {
    bytes.get(at) == Some(&b'<') && is_named(bytes, at + 1, name)
}

fn is_named(bytes: &[u8], at: usize, name: &[u8]) -> bool {
    bytes
        .get(at..at + name.len())
        .is_some_and(|candidate| candidate.eq_ignore_ascii_case(name))
        && bytes
            .get(at + name.len())
            .is_some_and(|&next| is_tag_whitespace(next) || next == b'/' || next == b'>')
}

/// The namespace of an element named `tag` that starts where children are in `context`.
fn element_namespace(context: Namespace, tag: &str, attributes: &[SourceAttribute]) -> Namespace {
    match context {
        Namespace::Html => match tag {
            "svg" => Namespace::Svg,
            "math" => Namespace::MathMl,
            _ => Namespace::Html,
        },
        Namespace::Svg | Namespace::MathMl => {
            // HTML tags that break out of foreign content (the tree builder's list).
            let font_breaks_out = tag == "font"
                && attributes
                    .iter()
                    .any(|attribute| matches!(attribute.name(), "color" | "face" | "size"));
            if font_breaks_out || BREAKOUT_TAGS.contains(&tag) {
                Namespace::Html
            } else if tag == "svg" {
                Namespace::Svg
            } else {
                context
            }
        }
    }
}

/// The namespace children of an element start in: HTML inside SVG and MathML integration points,
/// MathML `annotation-xml` with an HTML `encoding` among them.
fn children_namespace(
    source: &str,
    namespace: Namespace,
    tag: &str,
    attributes: &[SourceAttribute],
) -> Namespace {
    match namespace {
        Namespace::Html => Namespace::Html,
        Namespace::Svg if matches!(tag, "foreignobject" | "desc" | "title") => Namespace::Html,
        Namespace::MathMl if matches!(tag, "mi" | "mo" | "mn" | "ms" | "mtext") => Namespace::Html,
        Namespace::MathMl if tag == "annotation-xml" && has_html_encoding(source, attributes) => {
            Namespace::Html
        }
        foreign => foreign,
    }
}

/// Whether the first `encoding` attribute names HTML (`text/html` or `application/xhtml+xml`,
/// ASCII case-insensitive), which makes `annotation-xml` an HTML integration point. Attribute
/// values here are raw source; an encoding written with character references is not decoded.
fn has_html_encoding(source: &str, attributes: &[SourceAttribute]) -> bool {
    attributes
        .iter()
        .find(|attribute| attribute.name == "encoding")
        .and_then(|attribute| attribute.value.as_ref())
        .is_some_and(|value| {
            let encoding = &source[value.range.clone()];
            encoding.eq_ignore_ascii_case("text/html")
                || encoding.eq_ignore_ascii_case("application/xhtml+xml")
        })
}

fn content_model(tag: &str) -> Content {
    match tag {
        "script" => Content::ScriptData,
        "style" | "xmp" | "iframe" | "noembed" | "noframes" | "noscript" | "textarea" | "title" => {
            Content::RawText
        }
        "plaintext" => Content::PlainText,
        _ => Content::Markup,
    }
}

fn is_void(tag: &str) -> bool {
    matches!(
        tag,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "keygen"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

const BREAKOUT_TAGS: &[&str] = &[
    "b",
    "big",
    "blockquote",
    "body",
    "br",
    "center",
    "code",
    "dd",
    "div",
    "dl",
    "dt",
    "em",
    "embed",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "hr",
    "i",
    "img",
    "li",
    "listing",
    "menu",
    "meta",
    "nobr",
    "ol",
    "p",
    "pre",
    "ruby",
    "s",
    "small",
    "span",
    "strong",
    "strike",
    "sub",
    "sup",
    "table",
    "tt",
    "u",
    "ul",
    "var",
];

/// Whitespace inside tags; `\r` counts because the browser turns CRLF into LF first.
const fn is_tag_whitespace(byte: u8) -> bool {
    matches!(byte, b'\t' | b'\n' | b'\x0C' | b'\r' | b' ')
}

fn starts_with(bytes: &[u8], at: usize, prefix: &[u8]) -> bool {
    bytes.get(at..at + prefix.len()) == Some(prefix)
}

fn find_byte(bytes: &[u8], needle: u8, from: usize) -> Option<usize> {
    bytes
        .get(from..)?
        .iter()
        .position(|&byte| byte == needle)
        .map(|position| from + position)
}

fn find_sequence(bytes: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    bytes
        .get(from..)?
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|position| from + position)
}

#[cfg(test)]
#[path = "source_map_tests.rs"]
mod tests;
