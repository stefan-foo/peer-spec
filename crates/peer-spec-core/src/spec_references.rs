//! `#` references to a specification's requirements, headings and files in message text (SPEC-018
//! design §10, REQ-121).
//!
//! A reference is a Markdown link whose words are what an older build shows and whose destination
//! names a stable target:
//!
//! - `[#REQ-012](peer-ref:requirement/REQ-012)`: the heading whose title starts with the
//!   requirement ID, in whichever Markdown document of the specification holds it, so it survives
//!   edits and moves that keep the ID;
//! - `[#Retries](peer-ref:heading/requirements.md#md-retries)`: a heading by its slug anchor
//!   (`heading_anchor` grammar), which survives edits that keep its title;
//! - `[#design.md](peer-ref:file/design.md)`: a file of the specification by path;
//! - `[#retries stop on a hard…](peer-ref:passage/design.md?text=…&before=…&after=…)`: a passage
//!   of a text document by its exact quoted source and a little of the source around it (D19). It
//!   is self-contained: it is found while the quoted text exists in the document, at the
//!   occurrence whose surroundings still match when one does (`anchors::locate_quote`).
//!
//! Paths, slugs and passage parts are percent-encoded as skill mention paths are
//! (`skill_mentions::encode_path`). A target that is gone resolves as [`Resolution::Missing`];
//! nothing is ever re-pointed.
//!
//! - [`encode`] builds a reference; [`decode`] finds the references of a body (real Markdown links
//!   outside block quotes; a link with the scheme but an invalid target is ordinary text, because
//!   received text must always render) and [`locate`] locates them for the composer.
//! - [`SpecificationText`] resolves targets against one specification's saved files: for the
//!   transcript ([`MessageReferences`]), for the agent's capture ([`capture`]) and for the
//!   completion list ([`SpecificationText::candidates`], ordered by [`rank`]).
//!
//! References resolve on each reader's device against that reader's copy of the specification, so
//! they show nothing the reader could not open. They never point into a discussion.
//! Dependency direction: this module reads specification files (`files`), the heading grammar
//! (`heading_anchor`) and the shared folding and ordering of `skill_mentions`; `reader` renders
//! references through it and `agent::capture` captures them.
use crate::catalog::folded;
use crate::heading_anchor::{self, HeadingAnchor};
use crate::skill_mentions::{encode_path, natural_order, percent_decode, token_match, tokens};
use crate::spec_path::SpecPath;
use crate::{Cancellation, DocumentKind, Workbench, WorkbenchError, files};
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;

#[cfg(test)]
mod tests;

const SCHEME: &str = "peer-ref:";
/// The longest requirement ID, in bytes.
const MAXIMUM_REQUIREMENT_ID_BYTES: usize = 64;
/// The longest words a chosen reference is written with, in characters (a heading title is cut).
const MAXIMUM_WORDS_CHARACTERS: usize = 80;
/// The most entries the completion list receives for one specification.
const MAXIMUM_CANDIDATES: usize = 2_000;
/// The most ranked entries one completion query returns.
const MAXIMUM_RANKED: usize = 50;
/// The longest passage a reference quotes, in bytes of source.
pub(crate) const MAXIMUM_PASSAGE_BYTES: usize = 4 * 1024;
/// The most source a passage reference keeps on each side of its quote, in bytes.
const PASSAGE_CONTEXT_BYTES: usize = 64;
/// The most words of a passage its chip shows.
const PASSAGE_LABEL_WORDS: usize = 5;
/// The most references of one message the agent receives; later ones are recorded as omitted.
pub(crate) const MAXIMUM_CAPTURED_REFERENCES: usize = 20;
/// The most referenced text one message gives the agent, in bytes; a longer text is cut and
/// marked as truncated.
pub(crate) const MAXIMUM_CAPTURED_TEXT_BYTES: usize = 256 * 1024;

/// What a reference points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum SpecReferenceKind {
    Requirement,
    Heading,
    File,
    Passage,
}

/// The stable target of a reference.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum SpecReferenceTarget {
    /// A requirement by ID (`REQ-012`), wherever its heading is.
    Requirement(String),
    /// A heading of one document by its title slug (without the `md-` prefix).
    Heading { path: SpecPath, slug: String },
    /// A file of the specification.
    File(SpecPath),
    /// A passage of a text document: its exact source and up to [`PASSAGE_CONTEXT_BYTES`] of the
    /// source before and after it when it was chosen.
    Passage {
        path: SpecPath,
        quote: String,
        before: String,
        after: String,
    },
}

impl SpecReferenceTarget {
    pub(crate) fn kind(&self) -> SpecReferenceKind {
        match self {
            Self::Requirement(_) => SpecReferenceKind::Requirement,
            Self::Heading { .. } => SpecReferenceKind::Heading,
            Self::File(_) => SpecReferenceKind::File,
            Self::Passage { .. } => SpecReferenceKind::Passage,
        }
    }

    /// The link destination that names this target.
    fn destination(&self) -> String {
        match self {
            Self::Requirement(id) => format!("{SCHEME}requirement/{id}"),
            Self::Heading { path, slug } => format!(
                "{SCHEME}heading/{}#{}",
                encode_path(path.as_str()),
                encode_path(&HeadingAnchor::Slug(slug.clone()).to_string())
            ),
            Self::File(path) => format!("{SCHEME}file/{}", encode_path(path.as_str())),
            Self::Passage {
                path,
                quote,
                before,
                after,
            } => format!(
                "{SCHEME}passage/{}?text={}&before={}&after={}",
                encode_path(path.as_str()),
                encode_path(quote),
                encode_path(before),
                encode_path(after)
            ),
        }
    }
}

/// One reference in a body. The byte range covers the complete Markdown link; `words` is the
/// link's text as written (what an older reader sees, and the chip's label).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SpecReference {
    pub range: Range<usize>,
    pub target: SpecReferenceTarget,
    pub words: String,
}

/// The canonical reference to `target`, written with `words` (cut to a bounded length; brackets,
/// backslashes, backticks, angle brackets and line breaks are dropped so the link stays one link).
pub(crate) fn encode(target: &SpecReferenceTarget, words: &str) -> String {
    let mut words: String = words
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '[' | ']' | '\\' | '`' | '<' | '>'))
        .collect();
    if words.chars().count() > MAXIMUM_WORDS_CHARACTERS {
        words = words.chars().take(MAXIMUM_WORDS_CHARACTERS - 1).collect();
        words.push('…');
    }
    format!("[{words}]({})", target.destination())
}

/// The target a link destination names, when it is a valid reference.
pub(crate) fn target(destination: &str) -> Option<SpecReferenceTarget> {
    let (kind, value) = destination.strip_prefix(SCHEME)?.split_once('/')?;
    let decoded = |value: &str| percent_decode(value)?.ok();
    match kind {
        "requirement" => {
            is_requirement_id(value).then(|| SpecReferenceTarget::Requirement(value.into()))
        }
        "heading" => {
            let (path, anchor) = value.rsplit_once('#')?;
            let path = SpecPath::parse(&decoded(path)?).ok()?;
            match HeadingAnchor::parse(&decoded(anchor)?).ok()? {
                HeadingAnchor::Slug(slug) => Some(SpecReferenceTarget::Heading { path, slug }),
                HeadingAnchor::Offset(_) => None,
            }
        }
        "file" => SpecPath::parse(&decoded(value)?)
            .ok()
            .map(SpecReferenceTarget::File),
        "passage" => {
            let (path, parts) = value.split_once('?')?;
            let mut parts = parts.split('&');
            let mut part = |name: &str| {
                let (key, value) = parts.next()?.split_once('=')?;
                if key == name { decoded(value) } else { None }
            };
            let (quote, before, after) = (part("text")?, part("before")?, part("after")?);
            let valid = parts.next().is_none()
                && !quote.trim().is_empty()
                && quote.len() <= MAXIMUM_PASSAGE_BYTES
                && before.len() <= PASSAGE_CONTEXT_BYTES
                && after.len() <= PASSAGE_CONTEXT_BYTES;
            if !valid {
                return None;
            }
            Some(SpecReferenceTarget::Passage {
                path: SpecPath::parse(&decoded(path)?).ok()?,
                quote,
                before,
                after,
            })
        }
        _ => None,
    }
}

/// The references of `body` in source order; see the module documentation for what counts.
pub(crate) fn decode(body: &str) -> Vec<SpecReference> {
    let mut result = Vec::new();
    let mut quoted = 0usize;
    // The words are the source between the link's first and last inner events, as for tokens.
    let mut current: Option<(Range<usize>, SpecReferenceTarget, Option<Range<usize>>)> = None;
    for (event, range) in Parser::new_ext(body, crate::reader::MESSAGE_MARKDOWN).into_offset_iter()
    {
        match event {
            Event::Start(Tag::BlockQuote(_)) => quoted += 1,
            Event::End(TagEnd::BlockQuote(_)) => quoted = quoted.saturating_sub(1),
            Event::Start(Tag::Link { dest_url, .. }) if quoted == 0 && current.is_none() => {
                if let Some(target) = target(&dest_url) {
                    current = Some((range, target, None));
                }
            }
            Event::End(TagEnd::Link) => {
                if let Some((mut source, target, words)) = current.take() {
                    source.end = range.end;
                    result.push(SpecReference {
                        range: source,
                        target,
                        words: words.map_or("", |words| &body[words]).to_owned(),
                    });
                }
            }
            _ => {
                if let Some((_, _, words)) = &mut current {
                    let span = words.get_or_insert_with(|| range.clone());
                    span.start = span.start.min(range.start);
                    span.end = span.end.max(range.end);
                }
            }
        }
    }
    result
}

/// One reference of a body as the composer receives it. The `utf8` offsets index the body's bytes
/// and the `utf16` offsets its UTF-16 code units; both cover the complete Markdown link.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(test, derive(serde::Deserialize))]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct LocatedSpecReference {
    pub kind: SpecReferenceKind,
    /// The link's words: the chip's label.
    pub label: String,
    /// The quoted source of a passage reference (the chip's tooltip); `None` for another kind.
    pub passage: Option<String>,
    pub start_utf8: u64,
    pub end_utf8: u64,
    pub start_utf16: u64,
    pub end_utf16: u64,
}

/// [`decode`] with each reference located in both byte and UTF-16 offsets of `body`. It reads no
/// file: the composer shows a chip for every reference, found or not.
pub fn locate(body: &str) -> Vec<LocatedSpecReference> {
    decode(body)
        .into_iter()
        .map(|reference| {
            let start_utf16 = body[..reference.range.start].encode_utf16().count();
            LocatedSpecReference {
                kind: reference.target.kind(),
                passage: match &reference.target {
                    SpecReferenceTarget::Passage { quote, .. } => Some(quote.clone()),
                    _ => None,
                },
                start_utf8: reference.range.start as u64,
                end_utf8: reference.range.end as u64,
                start_utf16: start_utf16 as u64,
                end_utf16: (start_utf16 + body[reference.range.clone()].encode_utf16().count())
                    as u64,
                label: reference.words,
            }
        })
        .collect()
}

/// A requirement ID: an ASCII letter first, then ASCII letters, digits, `-`, `_` or `.`, with at
/// least one `-` and a digit last (`REQ-012`, `SCN-361`, `NFR-1.2`).
fn is_requirement_id(value: &str) -> bool {
    value.len() <= MAXIMUM_REQUIREMENT_ID_BYTES
        && value.starts_with(|c: char| c.is_ascii_alphabetic())
        && value.ends_with(|c: char| c.is_ascii_digit())
        && value.contains('-')
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// The requirement ID a heading title starts with, and the rest of the title.
fn requirement_of(title: &str) -> Option<(&str, &str)> {
    let end = title
        .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')))
        .unwrap_or(title.len());
    let id = title[..end].trim_end_matches('.');
    is_requirement_id(id).then(|| {
        let rest = title[id.len()..].trim_start_matches(|c: char| {
            c.is_whitespace() || matches!(c, ':' | '.' | '-' | '–' | '—')
        });
        (id, rest)
    })
}

/// A heading of a Markdown document: its title as the reader's outline names it, the slug the
/// reader gives it and the byte range of its section (the heading up to the next heading of the
/// same or a higher level), in the source after a byte order mark.
struct DocumentHeading {
    level: u32,
    title: String,
    slug: String,
    section: Range<usize>,
}

/// The headings of `source` in order, with the same titles and unique slugs as the reader
/// (`reader::render_with_cancellation`).
fn headings(source: &str) -> Vec<DocumentHeading> {
    let mut result: Vec<DocumentHeading> = Vec::new();
    let mut used = HashSet::new();
    let mut current: Option<(u32, usize, String)> = None;
    for (event, range) in
        Parser::new_ext(source, crate::reader::DOCUMENT_MARKDOWN).into_offset_iter()
    {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                current = Some((level as u32, range.start, String::new()))
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some((level, start, title)) = current.take() {
                    let slug = heading_anchor::unique_slug(&title, &mut used);
                    result.push(DocumentHeading {
                        level,
                        title,
                        slug,
                        section: start..source.len(),
                    });
                }
            }
            Event::Text(text) | Event::Code(text) => {
                if let Some((_, _, title)) = &mut current {
                    title.push_str(&text);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some((_, _, title)) = &mut current {
                    title.push(' ');
                }
            }
            _ => {}
        }
    }
    for index in 0..result.len() {
        let level = result[index].level;
        if let Some(next) = result[index + 1..].iter().find(|next| next.level <= level) {
            result[index].section.end = next.section.start;
        }
    }
    result
}

/// What a reference's target is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Resolution {
    /// The target exists: the document to open, the heading anchor in it (`md-<slug>`) and the
    /// referenced text (`None` for a file that is not text).
    Found {
        path: SpecPath,
        anchor: Option<String>,
        text: Option<Rc<str>>,
    },
    /// The target is gone (REQ-121.2).
    Missing,
    /// The specification or one of its documents could not be read, so whether the target exists
    /// is unknown; the reason names what failed.
    Unreadable(String),
}

/// One specification's saved files as references read them: the inventory once, each text
/// document at most once (bounded by the text limit) and the headings of each Markdown document at
/// most once, never cached beyond one use.
pub(crate) struct SpecificationText {
    root: File,
    files: Vec<SpecPath>,
    sources: RefCell<HashMap<SpecPath, Result<Rc<str>, String>>>,
    headings: RefCell<HashMap<SpecPath, Rc<[DocumentHeading]>>>,
}

impl SpecificationText {
    /// Reads the inventory of the specification opened at `root`.
    pub(crate) fn open(root: File, cancellation: &Cancellation) -> Result<Self, WorkbenchError> {
        let files = files::inventory_with_cancellation(&root, cancellation)?
            .files
            .into_iter()
            .map(|file| file.relative)
            .collect();
        Ok(Self {
            root,
            files,
            sources: RefCell::new(HashMap::new()),
            headings: RefCell::new(HashMap::new()),
        })
    }

    /// The saved text of a text document (after a byte order mark), or why it could not be read.
    fn source(&self, path: &SpecPath, cancellation: &Cancellation) -> Result<Rc<str>, String> {
        if let Some(source) = self.sources.borrow().get(path) {
            return source.clone();
        }
        let read = files::read_verified_with_cancellation(
            &self.root,
            path,
            files::TEXT_LIMIT,
            cancellation,
        )
        .map_err(|error| format!("{} could not be read: {error}", path.as_str()))
        .and_then(|bytes| {
            String::from_utf8(bytes).map_err(|_| format!("{} is not UTF-8 text.", path.as_str()))
        })
        .map(|text| Rc::from(text.strip_prefix('\u{feff}').unwrap_or(&text)));
        self.sources.borrow_mut().insert(path.clone(), read.clone());
        read
    }

    /// The headings of `source`, the saved text of the Markdown document `path`; each document is
    /// parsed once however many references resolve against it.
    fn document_headings(&self, path: &SpecPath, source: &str) -> Rc<[DocumentHeading]> {
        if let Some(found) = self.headings.borrow().get(path) {
            return found.clone();
        }
        let parsed: Rc<[DocumentHeading]> = headings(source).into();
        self.headings
            .borrow_mut()
            .insert(path.clone(), parsed.clone());
        parsed
    }

    fn markdown(&self) -> impl Iterator<Item = &SpecPath> {
        self.files
            .iter()
            .filter(|path| matches!(files::kind(path.as_str()), DocumentKind::Markdown))
    }

    /// What `target` is now in this specification.
    pub(crate) fn resolve(
        &self,
        target: &SpecReferenceTarget,
        cancellation: &Cancellation,
    ) -> Resolution {
        let section =
            |path: &SpecPath, source: &Rc<str>, heading: &DocumentHeading| Resolution::Found {
                path: path.clone(),
                anchor: Some(HeadingAnchor::Slug(heading.slug.clone()).to_string()),
                text: Some(Rc::from(&source[heading.section.clone()])),
            };
        match target {
            SpecReferenceTarget::Requirement(id) => {
                let mut unreadable = None;
                for path in self.markdown() {
                    match self.source(path, cancellation) {
                        Ok(source) => {
                            let headings = self.document_headings(path, &source);
                            let found = headings.iter().find(|heading| {
                                requirement_of(&heading.title).is_some_and(|(found, _)| found == id)
                            });
                            if let Some(heading) = found {
                                return section(path, &source, heading);
                            }
                        }
                        Err(reason) => unreadable = Some(reason),
                    }
                }
                unreadable.map_or(Resolution::Missing, Resolution::Unreadable)
            }
            SpecReferenceTarget::Heading { path, slug } => {
                if !self.markdown().any(|known| known == path) {
                    return Resolution::Missing;
                }
                match self.source(path, cancellation) {
                    Ok(source) => self
                        .document_headings(path, &source)
                        .iter()
                        .find(|heading| &heading.slug == slug)
                        .map_or(Resolution::Missing, |heading| {
                            section(path, &source, heading)
                        }),
                    Err(reason) => Resolution::Unreadable(reason),
                }
            }
            SpecReferenceTarget::File(path) => {
                if !self.files.contains(path) {
                    return Resolution::Missing;
                }
                let text = match files::kind(path.as_str()) {
                    DocumentKind::Markdown | DocumentKind::SourceText => {
                        match self.source(path, cancellation) {
                            Ok(source) => Some(source),
                            Err(reason) => return Resolution::Unreadable(reason),
                        }
                    }
                    DocumentKind::Image
                    | DocumentKind::Design
                    | DocumentKind::Canvas
                    | DocumentKind::Unsupported => None,
                };
                Resolution::Found {
                    path: path.clone(),
                    anchor: None,
                    text,
                }
            }
            SpecReferenceTarget::Passage {
                path,
                quote,
                before,
                after,
            } => {
                let kind = files::kind(path.as_str());
                if !self.files.contains(path)
                    || !matches!(kind, DocumentKind::Markdown | DocumentKind::SourceText)
                {
                    return Resolution::Missing;
                }
                let source = match self.source(path, cancellation) {
                    Ok(source) => source,
                    Err(reason) => return Resolution::Unreadable(reason),
                };
                let Some(range) = crate::anchors::locate_quote(&source, quote, before, after)
                else {
                    return Resolution::Missing;
                };
                // The reader opens the passage at the innermost heading that holds it.
                let start = range.start() as usize;
                let anchor = if matches!(kind, DocumentKind::Markdown) {
                    self.document_headings(path, &source)
                        .iter()
                        .rev()
                        .find(|heading| heading.section.contains(&start))
                        .map(|heading| HeadingAnchor::Slug(heading.slug.clone()).to_string())
                } else {
                    None
                };
                Resolution::Found {
                    path: path.clone(),
                    anchor,
                    text: Some(Rc::from(quote.as_str())),
                }
            }
        }
    }

    /// What `#` offers in this specification, in document order: each requirement (the first
    /// heading with its ID), every other heading and every file. A document that cannot be read
    /// contributes its file entry only.
    pub(crate) fn candidates(
        &self,
        cancellation: &Cancellation,
    ) -> Result<Vec<ReferenceCandidate>, WorkbenchError> {
        let mut result = Vec::new();
        let mut requirements = HashSet::new();
        for path in self.markdown() {
            cancellation.check()?;
            let Ok(source) = self.source(path, cancellation) else {
                continue;
            };
            for heading in headings(&source) {
                let candidate = match requirement_of(&heading.title) {
                    Some((id, rest)) if requirements.insert(id.to_owned()) => {
                        ReferenceCandidate::new(
                            SpecReferenceTarget::Requirement(id.into()),
                            id,
                            rest,
                            path,
                        )
                    }
                    Some(_) => continue,
                    None => ReferenceCandidate::new(
                        SpecReferenceTarget::Heading {
                            path: path.clone(),
                            slug: heading.slug,
                        },
                        &heading.title,
                        "",
                        path,
                    ),
                };
                result.push(candidate);
            }
        }
        result.extend(self.files.iter().map(ReferenceCandidate::file));
        result.truncate(MAXIMUM_CANDIDATES);
        Ok(result)
    }
}

/// One entry of the `#` list, or a passage chosen in the reader: the canonical link to insert, its
/// label and what the row or the chip's tooltip shows.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ReferenceCandidate {
    pub kind: SpecReferenceKind,
    /// The canonical Markdown link.
    pub source: String,
    /// What the chip shows: `#` and the name.
    pub label: String,
    /// The requirement ID, heading title, file name or a passage's first words.
    pub name: String,
    /// The rest of a requirement's title or a passage's whole quoted source; empty otherwise.
    pub title: String,
    /// The specification-relative path of the document or file.
    pub path: String,
}

impl ReferenceCandidate {
    fn new(target: SpecReferenceTarget, name: &str, title: &str, path: &SpecPath) -> Self {
        let source = encode(&target, &format!("#{name}"));
        let label = decode(&source)
            .pop()
            .map_or_else(|| format!("#{name}"), |reference| reference.words);
        Self {
            kind: target.kind(),
            source,
            label,
            name: name.to_owned(),
            title: title.to_owned(),
            path: path.as_str().to_owned(),
        }
    }

    /// The reference to the whole file `path`, as the `#` list offers it.
    pub(crate) fn file(path: &SpecPath) -> Self {
        Self::new(
            SpecReferenceTarget::File(path.clone()),
            path.file_name(),
            "",
            path,
        )
    }
}

/// Orders `candidates` for the completion `query`, dropping those that do not match, and keeps the
/// best [`MAXIMUM_RANKED`].
///
/// Folding ignores case and diacritics. An empty query keeps every entry in document order, with
/// requirements first, then headings, then files. Matches fall into buckets, best first: the whole
/// name (0), a name prefix (1), the query's word prefixes in order within the name's words (2), the
/// query inside the name (3), and the query or all of its words inside the title and path (4).
/// Inside a bucket the smaller detail wins, then the kind (requirements, headings, files), then
/// the name in natural order, then the path.
pub fn rank<'a>(candidates: &'a [ReferenceCandidate], query: &str) -> Vec<&'a ReferenceCandidate> {
    let query = folded(query.trim_start_matches('#'));
    let kind_order = |kind: SpecReferenceKind| match kind {
        SpecReferenceKind::Requirement => 0u8,
        SpecReferenceKind::Heading => 1,
        SpecReferenceKind::File => 2,
        SpecReferenceKind::Passage => 3,
    };
    if query.is_empty() {
        let mut all: Vec<_> = candidates.iter().collect();
        all.sort_by_key(|candidate| kind_order(candidate.kind));
        all.truncate(MAXIMUM_RANKED);
        return all;
    }
    let query_tokens = tokens(&query);
    let mut matches: Vec<(u8, usize, String, &ReferenceCandidate)> = candidates
        .iter()
        .filter_map(|candidate| {
            let name = folded(&candidate.name);
            let (bucket, detail) = if name == query {
                (0, 0)
            } else if name.starts_with(&query) {
                (1, name.chars().count() - query.chars().count())
            } else if let Some(detail) = token_match(&query_tokens, &tokens(&name)) {
                (2, detail)
            } else if let Some(offset) = name.find(&query) {
                (3, name[..offset].chars().count())
            } else {
                let metadata = folded(&format!("{} {}", candidate.title, candidate.path));
                let found = metadata.contains(&query)
                    || (!query_tokens.is_empty()
                        && query_tokens.iter().all(|token| metadata.contains(token)));
                if !found {
                    return None;
                }
                (4, 0)
            };
            Some((bucket, detail, name, candidate))
        })
        .collect();
    matches.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then(left.1.cmp(&right.1))
            .then(kind_order(left.3.kind).cmp(&kind_order(right.3.kind)))
            .then_with(|| natural_order(&left.2, &right.2))
            .then_with(|| left.3.path.cmp(&right.3.path))
    });
    matches.truncate(MAXIMUM_RANKED);
    matches
        .into_iter()
        .map(|(_, _, _, candidate)| candidate)
        .collect()
}

/// The references of messages read now, for the transcript: the owning specification is opened
/// and inventoried only when a message holds a reference, at most once per read. A message of a
/// project discussion has no specification, so its references are missing.
pub(crate) struct MessageReferences {
    /// The specification's folder and recorded identity; `Err` when it is not available.
    specification: Option<Result<(PathBuf, String), String>>,
    text: OnceCell<Result<SpecificationText, String>>,
}

impl MessageReferences {
    /// For the messages of a discussion of `specification_id` (`None`: a project discussion),
    /// looked up in `catalog` with its identity read on `connection`. A lookup failure is kept and
    /// shown on each reference, never failing the read of the messages.
    pub(crate) fn new(
        catalog: &crate::CatalogSnapshot,
        connection: &rusqlite::Connection,
        specification_id: Option<&str>,
    ) -> Self {
        let specification = specification_id.map(|id| {
            crate::specification(catalog, id)
                .and_then(|row| {
                    crate::storage::spec_identity(connection, id)
                        .map(|identity| (PathBuf::from(row.path), identity))
                })
                .map_err(|error| error.to_string())
        });
        Self {
            specification,
            text: OnceCell::new(),
        }
    }

    /// For the messages of a project discussion: every reference is missing.
    #[cfg(test)]
    pub(crate) fn without_specification() -> Self {
        Self {
            specification: None,
            text: OnceCell::new(),
        }
    }

    /// What `target` is now; see [`SpecificationText::resolve`].
    pub(crate) fn resolve(&self, target: &SpecReferenceTarget) -> Resolution {
        let Some(specification) = &self.specification else {
            return Resolution::Missing;
        };
        let cancellation = Cancellation::new();
        let text = self.text.get_or_init(|| {
            let (path, identity) = specification.clone()?;
            files::open_root(&path, Some(&identity))
                .and_then(|root| SpecificationText::open(root, &cancellation))
                .map_err(|error| error.to_string())
        });
        match text {
            Ok(text) => text.resolve(target, &cancellation),
            Err(reason) => Resolution::Unreadable(reason.clone()),
        }
    }
}

/// A reference of the message an agent was asked with, as its capture records it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct CapturedReference {
    /// The link's words.
    pub words: String,
    /// The link's destination (`peer-ref:…`).
    pub target: String,
    #[serde(flatten)]
    pub status: CapturedReferenceStatus,
}

/// What a captured reference's target was when the agent was asked.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(crate) enum CapturedReferenceStatus {
    /// The target's document and text; `text` is `None` for a file that is not text, and
    /// `truncated` says the text was cut at [`MAXIMUM_CAPTURED_TEXT_BYTES`].
    Found {
        path: String,
        anchor: Option<String>,
        text: Option<String>,
        truncated: bool,
    },
    Missing,
    Unreadable {
        reason: String,
    },
    /// Beyond [`MAXIMUM_CAPTURED_REFERENCES`]; not resolved.
    Omitted,
}

/// The references of `body` with their targets' text from `specification` (`None` for a project
/// discussion, whose references are missing), within the capture limits: each distinct target
/// once, at most [`MAXIMUM_CAPTURED_REFERENCES`] resolved and at most
/// [`MAXIMUM_CAPTURED_TEXT_BYTES`] of text in all.
pub(crate) fn capture(
    body: &str,
    specification: Option<&SpecificationText>,
    cancellation: &Cancellation,
) -> Result<Vec<CapturedReference>, WorkbenchError> {
    let mut seen = HashSet::new();
    let mut budget = MAXIMUM_CAPTURED_TEXT_BYTES;
    let mut result = Vec::new();
    for reference in decode(body) {
        if !seen.insert(reference.target.clone()) {
            continue;
        }
        cancellation.check()?;
        let status = if result.len() >= MAXIMUM_CAPTURED_REFERENCES {
            CapturedReferenceStatus::Omitted
        } else {
            match specification.map(|text| text.resolve(&reference.target, cancellation)) {
                None | Some(Resolution::Missing) => CapturedReferenceStatus::Missing,
                Some(Resolution::Unreadable(reason)) => {
                    CapturedReferenceStatus::Unreadable { reason }
                }
                Some(Resolution::Found { path, anchor, text }) => {
                    let mut truncated = false;
                    let text = text.map(|text| {
                        let mut end = text.len().min(budget);
                        while !text.is_char_boundary(end) {
                            end -= 1;
                        }
                        truncated = end < text.len();
                        budget -= end;
                        text[..end].to_owned()
                    });
                    CapturedReferenceStatus::Found {
                        path: path.into_string(),
                        anchor,
                        text,
                        truncated,
                    }
                }
            }
        };
        result.push(CapturedReference {
            words: reference.words,
            target: reference.target.destination(),
            status,
        });
    }
    Ok(result)
}

/// The chip label of a passage: `#` and its first [`PASSAGE_LABEL_WORDS`] words (Markdown
/// emphasis and list or heading markers left out), with `…` when there are more.
fn passage_label(quote: &str) -> String {
    let words: Vec<&str> = quote
        .split_whitespace()
        .map(|word| word.trim_matches(|c: char| matches!(c, '*' | '_' | '~' | '`')))
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .collect();
    if words.is_empty() {
        return "#passage".into();
    }
    let shown = words[..words.len().min(PASSAGE_LABEL_WORDS)].join(" ");
    if words.len() > PASSAGE_LABEL_WORDS {
        format!("#{shown}…")
    } else {
        format!("#{shown}")
    }
}

/// The source of `text` before byte `start` and after byte `end`, each at most
/// [`PASSAGE_CONTEXT_BYTES`] and cut at character boundaries; a byte order mark is not context.
fn passage_context(text: &str, start: usize, end: usize) -> (String, String) {
    let mut before = start.saturating_sub(PASSAGE_CONTEXT_BYTES);
    while !text.is_char_boundary(before) {
        before += 1;
    }
    let mut after = (end + PASSAGE_CONTEXT_BYTES).min(text.len());
    while !text.is_char_boundary(after) {
        after -= 1;
    }
    (
        text[before..start]
            .trim_start_matches('\u{feff}')
            .to_owned(),
        text[end..after].to_owned(),
    )
}

impl ReferenceCandidate {
    /// The reference to the passage `range` of `text`, the saved source of `path`.
    fn passage(path: SpecPath, text: &str, range: Range<usize>) -> Self {
        let quote = text[range.clone()].to_owned();
        let (before, after) = passage_context(text, range.start, range.end);
        let target = SpecReferenceTarget::Passage {
            path: path.clone(),
            quote: quote.clone(),
            before,
            after,
        };
        let label = passage_label(&quote);
        Self {
            kind: SpecReferenceKind::Passage,
            source: encode(&target, &label),
            name: label.trim_start_matches('#').to_owned(),
            label,
            title: quote,
            path: path.into_string(),
        }
    }
}

impl Workbench {
    /// The reference to the `selection` of `relative_path` as the reader showed it at
    /// `expected_revision` (D19), for the person to put in a message. Reads the saved document,
    /// takes no lock and stores nothing.
    ///
    /// # Errors
    ///
    /// A conflict when the document changed since it was shown, and invalid input for a selection
    /// that is blank, outside the source or longer than [`MAXIMUM_PASSAGE_BYTES`].
    pub fn passage_reference(
        &self,
        specification_id: &str,
        relative_path: &str,
        expected_revision: &str,
        selection: crate::anchors::Utf16Range,
        cancellation: &Cancellation,
    ) -> Result<ReferenceCandidate, WorkbenchError> {
        let snapshot =
            self.source_snapshot_with_cancellation(specification_id, relative_path, cancellation)?;
        snapshot
            .require_revision(expected_revision)
            .map_err(crate::anchor_error)?;
        let range = crate::anchors::utf16_range_to_utf8(snapshot.source(), selection)
            .map_err(crate::anchor_error)?;
        let text = std::str::from_utf8(snapshot.source()).map_err(|_| {
            WorkbenchError::InvalidEncoding("The document is not UTF-8 text.".into())
        })?;
        let range = range.start() as usize..range.end() as usize;
        if text[range.clone()].trim().is_empty() {
            return Err(WorkbenchError::InvalidInput(
                "Select the text to reference.".into(),
            ));
        }
        if range.len() > MAXIMUM_PASSAGE_BYTES {
            return Err(WorkbenchError::InvalidInput(
                "Select a shorter passage to reference, at most 4 KB.".into(),
            ));
        }
        Ok(ReferenceCandidate::passage(
            SpecPath::parse(relative_path)?,
            text,
            range,
        ))
    }

    /// What `#` offers for `specification_id` (see [`SpecificationText::candidates`]): reads its
    /// inventory and Markdown documents, takes no lock and stores nothing.
    pub fn reference_candidates(
        &self,
        specification_id: &str,
        cancellation: &Cancellation,
    ) -> Result<Vec<ReferenceCandidate>, WorkbenchError> {
        let root = self.specification_root(specification_id)?;
        SpecificationText::open(root, cancellation)?.candidates(cancellation)
    }
}
