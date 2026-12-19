//! Saved Markdown presentation. Source bytes remain authoritative; HTML never grants file authority.
use crate::collaboration::identity::KeyPin;
use crate::design::option_previews::OptionPreviewContext;
use crate::heading_anchor::{self, HeadingAnchor};
use crate::peer_tokens::PeerTokenReader;
use crate::platform::NameCase;
use crate::renderer_protocol::{
    ASSET_ATTRIBUTE, ASSET_REVISION_ATTRIBUTE, ASSET_SPECIFICATION_ATTRIBUTE, CITATION_ATTRIBUTE,
    CITATION_LINE_ATTRIBUTE, DOCUMENT_ATTRIBUTE, DOCUMENT_FRAGMENT_ATTRIBUTE, EXTERNAL_ATTRIBUTE,
    PEER_TOKEN_ATTRIBUTE, PEER_TOKEN_PIN_ATTRIBUTE, checked_external_url,
};
use crate::spec_path::SpecPath;
use crate::spec_references::{MessageReferences, Resolution, SpecReferenceTarget};
use crate::{Cancellation, domain::*, files};
use pulldown_cmark::{CowStr, Event, Options, Parser, Tag, TagEnd, html};
use std::collections::HashSet;
use std::fs::File;

mod selection;

/// The Markdown extensions of messages; the token codec (`peer_tokens`) parses with the same ones.
pub(crate) const MESSAGE_MARKDOWN: Options = Options::ENABLE_TABLES
    .union(Options::ENABLE_STRIKETHROUGH)
    .union(Options::ENABLE_TASKLISTS);

/// The Markdown extensions of specification documents.
pub(crate) const DOCUMENT_MARKDOWN: Options = MESSAGE_MARKDOWN.union(Options::ENABLE_FOOTNOTES);

/// Formats Markdown that is not a discussion message (proposed specification files) with inert
/// file citations, without reading files or granting asset access. A token link there is plain
/// text, like any other link that is not a citation.
///
/// A citation is emitted as `<a data-ps-citation="<path>" data-ps-citation-line="<line>">`; the
/// host maps it to a URL (see [`crate::renderer_protocol`]).
pub(crate) fn render_message(source: &str) -> String {
    render(source, MESSAGE_MARKDOWN, None)
}

/// [`render_message`] for an agent's thought or earlier message in its reported work (SPEC-034
/// D5): the same inert rendering without task-list checkboxes, since a work row holds display-only
/// text and no controls.
pub(crate) fn render_work_text(source: &str) -> String {
    render(
        source,
        Options::ENABLE_TABLES.union(Options::ENABLE_STRIKETHROUGH),
        None,
    )
}

/// [`render_message`] for a discussion message read on this device: each agent or person token
/// (`peer_tokens`) outside code and quotes becomes
/// `<span class="peer-token" data-ps-peer="agent|person" data-ps-peer-pin="<pin>">` holding its
/// label for this reader; a token that names the reader as a person also has the class
/// `is-reader`. Each specification reference (`spec_references`) becomes a chip holding its words:
/// `<a class="peer-ref" data-ps-doc="<path>" data-ps-doc-fragment="md-<slug>">` (the fragment only
/// for a requirement or heading, and for a passage the heading that holds it) when its target
/// exists, which opens like a document link, `<span class="peer-ref is-missing">` when it is gone
/// (REQ-121.2) and `<span class="peer-ref is-unreadable">` when the specification could not be
/// read, each with a tooltip that says so. A passage's tooltip is its quoted text (D19).
///
/// The message's first options block outside quotes (`options_block`, SPEC-034 D10) becomes its
/// cards or page card, with the options in `chosen` (0-based) marked as the person's choice; an
/// invalid or later options block stays a code block that says why. `previews` is the design
/// context of a design discussion its previews show in (`design::option_previews`).
pub(crate) fn render_discussion_message(
    source: &str,
    tokens: &PeerTokenReader,
    references: &MessageReferences,
    chosen: Option<&[u32]>,
    previews: Option<&OptionPreviewContext>,
) -> String {
    render(
        source,
        MESSAGE_MARKDOWN,
        Some((tokens, references, (chosen, previews))),
    )
}

/// The readers of a discussion message: its tokens, its references and, for its options block,
/// the options chosen from it and the design context of its previews.
type MessageReading<'a> = (
    &'a PeerTokenReader,
    &'a MessageReferences,
    (Option<&'a [u32]>, Option<&'a OptionPreviewContext>),
);

fn render(source: &str, extensions: Options, readers: Option<MessageReading<'_>>) -> String {
    let mut literal_depth = 0;
    let mut quoted = 0usize;
    let mut wrappers = Vec::new();
    // Inside a token or reference: its words are replaced by its label, then its element closes.
    let mut replaced: Option<&'static str> = None;
    // Inside an options block: its source so far; and whether the message already had one.
    let mut options_source: Option<String> = None;
    let mut options_seen = false;
    let parser = Parser::new_ext(source, extensions).into_offset_iter();
    let events = parser.map(|(event, range)| {
        if let Some((_, references, (chosen, previews))) = readers
            && options_source.is_some()
        {
            match event {
                Event::End(TagEnd::CodeBlock) => {
                    let block = options_source.take().unwrap_or_default();
                    let first = !options_seen;
                    options_seen = true;
                    return Event::Html(
                        crate::options_block::markup(&block, first, references, chosen, previews)
                            .into(),
                    );
                }
                Event::Text(text) => {
                    if let Some(block) = options_source.as_mut() {
                        block.push_str(&text);
                    }
                }
                _ => {}
            }
            return Event::Html(CowStr::Borrowed(""));
        }
        if let Event::Start(Tag::CodeBlock(pulldown_cmark::CodeBlockKind::Fenced(info))) = &event
            && quoted == 0
            && readers.is_some()
            && crate::options_block::names_block(info)
        {
            options_source = Some(String::new());
            return Event::Html(CowStr::Borrowed(""));
        }
        if let Some(closing) = replaced {
            if matches!(event, Event::End(TagEnd::Link)) {
                replaced = None;
                return Event::Html(closing.into());
            }
            return Event::Html(CowStr::Borrowed(""));
        }
        if let Event::Start(Tag::Link { dest_url, .. }) = &event
            && literal_depth == 0
            && quoted == 0
            && let Some((tokens, references, _)) = readers
        {
            if let Some(label) = crate::extension_commands::canonical_label(dest_url) {
                replaced = Some("</span>");
                return Event::Html(
                    format!(
                        "<span class=\"peer-command\" title=\"Extension command\">{}",
                        escape(&label)
                    )
                    .into(),
                );
            }
            if let Some(pin) = crate::peer_tokens::target(dest_url) {
                replaced = Some("</span>");
                return Event::Html(token_element(tokens, &pin, &source[range]).into());
            }
            if let Some(target) = crate::spec_references::target(dest_url) {
                let (element, closing) = reference_element(references, &target, &source[range]);
                replaced = Some(closing);
                return Event::Html(element.into());
            }
        }
        match event {
            Event::Html(raw) | Event::InlineHtml(raw) => Event::Text(raw),
            Event::Start(Tag::BlockQuote(_)) => {
                quoted += 1;
                event
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                quoted = quoted.saturating_sub(1);
                event
            }
            Event::Start(Tag::CodeBlock(_)) => {
                literal_depth += 1;
                event
            }
            Event::End(TagEnd::CodeBlock) => {
                literal_depth -= 1;
                event
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                let attributes = (literal_depth == 0)
                    .then(|| {
                        decode(&dest_url)
                            .ok()
                            .and_then(|url| message_link_attributes(&url))
                    })
                    .flatten();
                wrappers.push(attributes.is_some());
                literal_depth += 1;
                Event::Html(
                    attributes
                        .map(|attributes| format!("<a {attributes}>"))
                        .unwrap_or_else(|| "<span>".into())
                        .into(),
                )
            }
            Event::Start(Tag::Image { .. }) => {
                wrappers.push(false);
                literal_depth += 1;
                Event::Html("<span>".into())
            }
            Event::End(TagEnd::Link) | Event::End(TagEnd::Image) => {
                literal_depth -= 1;
                Event::Html(
                    if wrappers.pop() == Some(true) {
                        "</a>"
                    } else {
                        "</span>"
                    }
                    .into(),
                )
            }
            Event::Text(text) if literal_depth == 0 => Event::Html(link_citations(&text).into()),
            Event::Code(text) if literal_depth == 0 => {
                let body = citation_attributes(&text)
                    .map(|attributes| format!("<a {attributes}>{}</a>", escape(&text)))
                    .unwrap_or_else(|| escape(&text));
                Event::Html(format!("<code>{body}</code>").into())
            }
            other => other,
        }
    });
    let mut html = String::new();
    html::push_html(&mut html, events);
    html
}

/// The opening element of a token and its label for this reader; `link` is the token's source.
fn token_element(tokens: &PeerTokenReader, pin: &KeyPin, link: &str) -> String {
    let shown = tokens.presentation(pin, link_words(link));
    let class = if shown.names_reader {
        "peer-token is-reader"
    } else {
        "peer-token"
    };
    format!(
        "<span class=\"{class}\" {PEER_TOKEN_ATTRIBUTE}=\"person\" {PEER_TOKEN_PIN_ATTRIBUTE}=\"{pin}\">{}",
        escape(&shown.label)
    )
}

/// The opening element of a reference chip and its closing tag; `link` is the reference's source.
fn reference_element(
    references: &MessageReferences,
    target: &SpecReferenceTarget,
    link: &str,
) -> (String, &'static str) {
    let words = escape(link_words(link));
    let passage = match target {
        SpecReferenceTarget::Passage { quote, .. } => Some(quote.as_str()),
        _ => None,
    };
    match references.resolve(target) {
        Resolution::Found { path, anchor, .. } => {
            let title =
                escape(&passage.map_or_else(|| format!("Open {}", path.as_str()), str::to_owned));
            let path = escape(path.as_str());
            let fragment = anchor
                .map(|anchor| format!(" {DOCUMENT_FRAGMENT_ATTRIBUTE}=\"{}\"", escape(&anchor)))
                .unwrap_or_default();
            (
                format!(
                    "<a class=\"peer-ref\" {DOCUMENT_ATTRIBUTE}=\"{path}\"{fragment} title=\"{title}\">{words}"
                ),
                "</a>",
            )
        }
        Resolution::Missing => {
            let title = escape(&passage.map_or_else(
                || "This is no longer in the specification".to_owned(),
                |quote| format!("This passage is no longer in the specification: {quote}"),
            ));
            (
                format!("<span class=\"peer-ref is-missing\" title=\"{title}\">{words}"),
                "</span>",
            )
        }
        Resolution::Unreadable(reason) => (
            format!(
                "<span class=\"peer-ref is-unreadable\" title=\"{}\">{words}",
                escape(&format!("Couldn’t check this reference: {reason}"))
            ),
            "</span>",
        ),
    }
}

/// The words of an inline link `[words](destination)`; another link form has none.
fn link_words(link: &str) -> &str {
    link.strip_prefix('[')
        .and_then(|rest| rest.rfind("](").map(|end| &rest[..end]))
        .unwrap_or("")
}

/// Only an explicit Markdown link can cite a whole file. Use the same first-line
/// convention as document links, without turning plain filenames or URLs into links.
fn message_link_attributes(destination: &str) -> Option<String> {
    if destination.starts_with("//") || destination.contains('?') || destination.ends_with('/') {
        return None;
    }
    if destination.contains([':', '#']) {
        return citation_attributes(destination);
    }
    citation_attributes(&format!("{destination}#L1"))
}

/// The scheme-neutral attributes of a citation: its raw path and first line.
fn citation_attributes(value: &str) -> Option<String> {
    let (path, line) = crate::references::parse(value)?;
    Some(format!(
        "{CITATION_ATTRIBUTE}=\"{}\" {CITATION_LINE_ATTRIBUTE}=\"{line}\"",
        escape(path)
    ))
}

fn link_citations(text: &str) -> String {
    let mut output = String::new();
    for token in text.split_inclusive(char::is_whitespace) {
        let reference = token
            .trim()
            .trim_start_matches(['(', '[', '"', '\''])
            .trim_end_matches([',', ';', '.', ')', ']', '"', '\'']);
        if let Some(attributes) = citation_attributes(reference) {
            let start = token.find(reference).unwrap_or(0);
            output.push_str(&escape(&token[..start]));
            output.push_str(&format!("<a {attributes}>{}</a>", escape(reference)));
            output.push_str(&escape(&token[start + reference.len()..]));
        } else {
            output.push_str(&escape(token));
        }
    }
    output
}

pub(crate) fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

fn decode(value: &str) -> Result<String, WorkbenchError> {
    let mut decoded = Vec::new();
    let bytes = value.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return Err(WorkbenchError::InvalidInput(
                    "Malformed resource URL.".into(),
                ));
            }
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3])
                .map_err(|_| WorkbenchError::InvalidInput("Malformed resource URL.".into()))?;
            decoded.push(
                u8::from_str_radix(hex, 16)
                    .map_err(|_| WorkbenchError::InvalidInput("Malformed resource URL.".into()))?,
            );
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded)
        .map_err(|_| WorkbenchError::InvalidEncoding("A resource URL is not Unicode.".into()))
}

/// The heading anchor (`md-<slug>`) a link fragment names, in the shared grammar.
fn fragment_anchor(fragment: &str) -> Result<String, WorkbenchError> {
    Ok(HeadingAnchor::for_title(&decode(fragment)?).to_string())
}

/// The specification path a relative link or image destination in `document` names. Schemes,
/// absolute destinations, backslashes and escapes from the specification are refused.
fn resolve(document: &SpecPath, destination: &str) -> Result<SpecPath, WorkbenchError> {
    if destination.contains(':') || destination.starts_with('/') || destination.contains('\\') {
        return Err(WorkbenchError::InvalidInput(
            "Only specification-relative resources are supported.".into(),
        ));
    }
    let raw = destination.split('#').next().unwrap_or(destination);
    let decoded = decode(raw)?;
    if decoded.contains('\0') || decoded.contains('\\') {
        return Err(WorkbenchError::InvalidInput("Invalid resource URL.".into()));
    }
    SpecPath::resolve(document.parent().as_ref(), &decoded)
}

/// The inventory entry a resolved destination names. An exact entry always matches. When the
/// specification folder compares names case-insensitively, a destination spelled with other
/// letter case matches the one entry whose names fold to the same text; entries that collide
/// under folding (possible only in case-sensitive subfolders) match only exactly.
fn inventory_entry<'a>(
    inventory: &'a [files::InventoryFile],
    target: &SpecPath,
    case: NameCase,
) -> Option<&'a SpecPath> {
    if let Some(entry) = inventory.iter().find(|entry| &entry.relative == target) {
        return Some(&entry.relative);
    }
    let mut matches = inventory
        .iter()
        .filter(|entry| entry.relative.same_entry(target, case));
    match (matches.next(), matches.next()) {
        (Some(entry), None) => Some(&entry.relative),
        _ => None,
    }
}
/// The live-asset reference placed in rendered HTML for a specification image (REQ-052.1,
/// REQ-071.2): the attributes `data-ps-asset="<specification-relative path>"`,
/// `data-ps-asset-spec="<specification id>"` and `data-ps-asset-revision="<revision>"`, with
/// HTML-escaped raw values. The revision is the lowercase SHA-256 of the bytes read while
/// rendering. The host's shim maps the reference to a URL, serves it with
/// `read_asset(specification id, path)` and treats a returned revision that differs from the
/// reference's as a changed image.
fn asset_attributes(spec_id: &str, relative: &str, revision: &str) -> String {
    format!(
        "{ASSET_ATTRIBUTE}=\"{}\" {ASSET_SPECIFICATION_ATTRIBUTE}=\"{}\" {ASSET_REVISION_ATTRIBUTE}=\"{revision}\"",
        escape(relative),
        escape(spec_id)
    )
}

/// The reference placed in rendered HTML for a link to another inventory document (REQ-071.2):
/// `<a data-ps-doc="<path>" [data-ps-doc-fragment="<heading anchor>"] [title="…"]>`. The host's
/// shim maps it to a URL; `#anchor` links inside the document stay plain `href`s.
fn document_link_opening(path: &str, fragment: Option<&str>, title: &str) -> String {
    let mut opening = format!("<a {DOCUMENT_ATTRIBUTE}=\"{}\"", escape(path));
    if let Some(fragment) = fragment {
        opening.push_str(&format!(
            " {DOCUMENT_FRAGMENT_ATTRIBUTE}=\"{}\"",
            escape(fragment)
        ));
    }
    if !title.is_empty() {
        opening.push_str(&format!(" title=\"{}\"", escape(title)));
    }
    opening.push('>');
    opening
}

/// `<a <attributes> [title="…"]>`: the opening of a link that carries a reference in place of a URL.
fn reference_link_opening(attributes: &str, title: &str) -> String {
    if title.is_empty() {
        format!("<a {attributes}>")
    } else {
        format!("<a {attributes} title=\"{}\">", escape(title))
    }
}

/// The path, from the specification folder, of a file outside the specification that a relative
/// link destination in `document` names (`../src/App.java`, `../../README.md#install`), or `None`
/// when the destination stays inside the specification, is not relative, or does not form a
/// citable path (a name without an extension, a scheme, a backslash, a drive letter).
///
/// The link renders as a file citation of its first line, so the host asks the core to resolve it
/// (`resolve_reference`): the core alone checks that the file is a regular file inside the
/// originating repository and how it may be opened. Nothing here reads the file system.
fn outside_file_locator(document: &SpecPath, destination: &str) -> Option<String> {
    if destination.contains([':', '\\']) || destination.starts_with('/') {
        return None;
    }
    let raw = destination.split('#').next().unwrap_or(destination);
    let decoded = decode(raw).ok()?;
    if decoded.contains(['\0', '\\']) {
        return None;
    }
    // The names from the specification folder, with the steps above it kept as leading "..".
    let mut names: Vec<String> = document.parent().map_or_else(Vec::new, |folder| {
        folder.names().map(str::to_owned).collect()
    });
    for name in decoded.split('/') {
        match name {
            "" | "." => {}
            ".." if names.last().is_some_and(|last| last != "..") => {
                names.pop();
            }
            ".." => names.push("..".to_owned()),
            name => names.push(name.to_owned()),
        }
    }
    if names.first().is_none_or(|first| first != "..") {
        return None;
    }
    let path = names.join("/");
    crate::references::parse(&format!("{path}#L1")).map(|_| path)
}

/// An image whose reference is known at its start event and whose alternative text is complete only
/// at its end event.
struct PendingImage {
    attributes: String,
    title: String,
    alt: String,
    /// Images nested in the alternative text; only their text counts.
    nesting: usize,
}

impl PendingImage {
    fn markup(&self) -> String {
        let title = if self.title.is_empty() {
            String::new()
        } else {
            format!(" title=\"{}\"", escape(&self.title))
        };
        let separator = if self.attributes.is_empty() { "" } else { " " };
        format!(
            "<img {}{separator}alt=\"{}\"{title}>",
            self.attributes,
            escape(&self.alt)
        )
    }
}

/// Where a Markdown link points after it is resolved against the specification inventory.
enum LinkTarget {
    /// An in-page anchor or, when the destination is refused, an empty `href`.
    Href(String),
    Document {
        path: String,
        fragment: Option<String>,
    },
    /// A web page or mail address, opened in the system's default application.
    External(String),
    /// A file outside the specification, as a specification-folder-relative path the core
    /// resolves when the link is followed.
    OutsideFile(String),
}

/// Refuses a document whose resolved `kind` is not text.
fn require_text_document(kind: DocumentKind) -> Result<DocumentKind, WorkbenchError> {
    if !kind.is_text() {
        return Err(WorkbenchError::InvalidInput(
            "This file is not a supported text document. Markdown, supported configuration text and design files are available."
                .into(),
        ));
    }
    Ok(kind)
}

/// The revision `render_with_cancellation` reports for the same saved bytes: one bounded,
/// identity-verified read and its digest. Excluded inventory names are refused as the inventory
/// would; nothing is rendered, no image is read and nothing is stored (REQ-050.7). `kind` is the
/// document's kind as the caller resolved it (an extension may claim a file as source text).
pub(crate) fn revision_with_cancellation(
    root: &File,
    relative: &str,
    kind: DocumentKind,
    cancellation: &Cancellation,
) -> Result<String, WorkbenchError> {
    cancellation.check()?;
    let path = SpecPath::parse(relative)?;
    require_text_document(kind)?;
    if path.names().any(files::skipped) {
        return Err(WorkbenchError::Unavailable(
            "This document is outside the current inventory.".into(),
        ));
    }
    let bytes =
        files::read_verified_with_cancellation(root, &path, files::TEXT_LIMIT, cancellation)?;
    Ok(files::digest(&bytes))
}

/// Renders saved Markdown or source text. Reads only the document and its inventory images; it
/// takes no lock and stores nothing, so a read never retains objects (REQ-052.1). `kind` is the
/// document's kind as the caller resolved it; the snapshot names no viewer, which the caller
/// attaches.
pub(crate) fn render_with_cancellation(
    root: &File,
    spec_id: &str,
    relative: &str,
    kind: DocumentKind,
    cancellation: &Cancellation,
) -> Result<DocumentSnapshot, WorkbenchError> {
    cancellation.check()?;
    let path = SpecPath::parse(relative)?;
    let relative = path.as_str();
    let kind = require_text_document(kind)?;
    // Skipped entries only matter to `list_documents`; links and images resolve against what
    // the walk could read.
    let inventory = files::inventory_with_cancellation(root, cancellation)?.files;
    if !inventory.iter().any(|f| f.relative == path) {
        return Err(WorkbenchError::Unavailable(
            "This document is outside the current inventory.".into(),
        ));
    }
    let bytes =
        files::read_verified_with_cancellation(root, &path, files::TEXT_LIMIT, cancellation)?;
    let revision = files::digest(&bytes);
    let source = String::from_utf8(bytes.clone()).map_err(|_| {
        WorkbenchError::InvalidEncoding(
            "Only UTF-8 source text is supported; the original file was not changed.".into(),
        )
    })?;
    cancellation.check()?;
    if matches!(
        kind,
        DocumentKind::SourceText | DocumentKind::Design | DocumentKind::Canvas
    ) {
        if source.contains('\0') {
            return Err(WorkbenchError::InvalidEncoding(
                "The file contains binary null bytes and cannot be opened as source text.".into(),
            ));
        }
        return Ok(DocumentSnapshot {
            specification_id: spec_id.into(),
            relative_path: relative.into(),
            html: format!("<pre><code>{}</code></pre>", escape(&source)),
            source,
            revision,
            outline: Vec::new(),
            source_spans: Vec::new(),
            viewer: None,
        });
    }
    let mut events = Vec::new();
    let mut outline = Vec::new();
    let mut heading: Option<OutlineEntry> = None;
    let mut heading_slugs = HashSet::new();
    let mut warnings = Vec::new();
    let mut source_spans: Vec<SourceSpan> = Vec::new();
    let mut code_span: Option<usize> = None;
    let mut image: Option<PendingImage> = None;
    let case = files::name_case(root)?;
    // A UTF-8 BOM is encoding metadata, not Markdown text. Keep offsets in the original saved bytes.
    let parsed_source = source.strip_prefix('\u{feff}').unwrap_or(&source);
    let source_offset = source.len() - parsed_source.len();
    for (event, range) in Parser::new_ext(parsed_source, DOCUMENT_MARKDOWN).into_offset_iter() {
        let range = range.start + source_offset..range.end + source_offset;
        cancellation.check()?;
        // Inside an image only its text survives, as the alternative text.
        if let Some(pending) = &mut image {
            match event {
                Event::Start(Tag::Image { .. }) => pending.nesting += 1,
                Event::End(TagEnd::Image) if pending.nesting > 0 => pending.nesting -= 1,
                Event::End(TagEnd::Image) => {
                    events.push(Event::Html(pending.markup().into()));
                    image = None;
                }
                Event::Text(ref text) | Event::Code(ref text) => {
                    pending.alt.push_str(text);
                    if let Some(entry) = &mut heading {
                        entry.title.push_str(text)
                    }
                }
                Event::SoftBreak | Event::HardBreak => {
                    pending.alt.push(' ');
                    if let Some(entry) = &mut heading {
                        entry.title.push(' ')
                    }
                }
                _ => {}
            }
            continue;
        }
        let event = match event {
            Event::Html(raw) | Event::InlineHtml(raw) => {
                selection::mapped_text(&mut source_spans, range, &raw, false)?
            }
            Event::Start(Tag::CodeBlock(ref block)) => {
                let language = match block {
                    pulldown_cmark::CodeBlockKind::Fenced(info) => {
                        info.split_whitespace().next().unwrap_or("")
                    }
                    pulldown_cmark::CodeBlockKind::Indented => "",
                };
                let index = source_spans.len();
                selection::require_capacity(index)?;
                source_spans.push(SourceSpan {
                    start_utf8: range.start as u64,
                    end_utf8: range.end as u64,
                    text: String::new(),
                    kind: if language == "mermaid" {
                        SourceSpanKind::Diagram
                    } else {
                        SourceSpanKind::Text
                    },
                });
                code_span = Some(index);
                Event::Html(
                    format!(
                        "<pre data-ps-source=\"{index}\"><code class=\"language-{}\">",
                        escape(language)
                    )
                    .into(),
                )
            }
            Event::End(TagEnd::CodeBlock) => {
                code_span = None;
                Event::Html("</code></pre>\n".into())
            }
            Event::Start(Tag::Heading {
                level,
                id: _,
                classes,
                attrs,
            }) => {
                let anchor = HeadingAnchor::for_offset(range.start as u64).to_string();
                heading = Some(OutlineEntry {
                    title: String::new(),
                    level: level as u32,
                    anchor: anchor.clone(),
                    start_utf8: range.start as u64,
                    end_utf8: range.end as u64,
                });
                Event::Start(Tag::Heading {
                    level,
                    id: Some(CowStr::from(anchor)),
                    classes,
                    attrs,
                })
            }
            Event::End(TagEnd::Heading(level)) => {
                if let Some(mut entry) = heading.take() {
                    entry.end_utf8 = range.end as u64;
                    let slug = heading_anchor::unique_slug(&entry.title, &mut heading_slugs);
                    events.push(Event::Html(CowStr::from(format!(
                        "<span id=\"{}\"></span>",
                        escape(&HeadingAnchor::Slug(slug).to_string())
                    ))));
                    outline.push(entry)
                }
                Event::End(TagEnd::Heading(level))
            }
            Event::Text(ref text) | Event::Code(ref text) => {
                if let Some(entry) = &mut heading {
                    entry.title.push_str(text)
                }
                if let Some(index) = code_span {
                    let span = &mut source_spans[index];
                    if span.kind == SourceSpanKind::Text {
                        if span.text.is_empty() {
                            span.start_utf8 = range.start as u64;
                        }
                        span.end_utf8 = range.end as u64;
                    }
                    span.text.push_str(text);
                    event
                } else {
                    selection::mapped_text(
                        &mut source_spans,
                        range,
                        text,
                        matches!(event, Event::Code(_)),
                    )?
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some(entry) = &mut heading {
                    entry.title.push(' ')
                }
                event
            }
            Event::Start(Tag::Image {
                dest_url, title, ..
            }) => {
                let asset = (|| -> Result<String, WorkbenchError> {
                    let target = resolve(&path, &dest_url)?;
                    let target = inventory_entry(&inventory, &target, case).ok_or_else(|| {
                        WorkbenchError::Unavailable(
                            "Image is outside the approved inventory.".into(),
                        )
                    })?;
                    files::mime(target.as_str()).ok_or_else(|| {
                        WorkbenchError::InvalidInput("This image format is not supported.".into())
                    })?;
                    let bytes = files::read_verified_with_cancellation(
                        root,
                        target,
                        files::ASSET_LIMIT,
                        cancellation,
                    )?;
                    Ok(asset_attributes(
                        spec_id,
                        target.as_str(),
                        &files::digest(&bytes),
                    ))
                })();
                image = Some(match asset {
                    Ok(attributes) => PendingImage {
                        attributes,
                        title: title.into_string(),
                        alt: String::new(),
                        nesting: 0,
                    },
                    Err(error) => {
                        warnings.push(format!("Image {dest_url}: {error}"));
                        PendingImage {
                            attributes: String::new(),
                            title: "Image unavailable; see source".into(),
                            alt: String::new(),
                            nesting: 0,
                        }
                    }
                });
                continue;
            }
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                id,
            }) => {
                let target = if dest_url.starts_with('#') {
                    let fragment = dest_url.strip_prefix('#').unwrap_or_default();
                    LinkTarget::Href(if fragment.is_empty() {
                        String::new()
                    } else {
                        format!("#{}", encode(&fragment_anchor(fragment)?))
                    })
                } else if let Ok(url) = checked_external_url(&dest_url) {
                    LinkTarget::External(url.to_owned())
                } else if let Some(path) = outside_file_locator(&path, &dest_url) {
                    LinkTarget::OutsideFile(path)
                } else {
                    match resolve(&path, &dest_url) {
                        Ok(target) => {
                            if let Some(target) = inventory_entry(&inventory, &target, case) {
                                let fragment = dest_url
                                    .split_once('#')
                                    .and_then(|(_, fragment)| {
                                        (!fragment.is_empty()).then_some(fragment)
                                    })
                                    .map(fragment_anchor)
                                    .transpose()?;
                                LinkTarget::Document {
                                    path: target.to_string(),
                                    fragment,
                                }
                            } else {
                                warnings.push(format!(
                                    "Link {dest_url}: target is outside the inventory."
                                ));
                                LinkTarget::Href(String::new())
                            }
                        }
                        Err(_) => {
                            warnings.push(format!(
                                "Link {dest_url}: this kind of link is not opened by the reader."
                            ));
                            LinkTarget::Href(String::new())
                        }
                    }
                };
                match target {
                    LinkTarget::Href(href) => Event::Start(Tag::Link {
                        link_type,
                        dest_url: CowStr::from(href),
                        title,
                        id,
                    }),
                    LinkTarget::Document { path, fragment } => Event::Html(
                        document_link_opening(&path, fragment.as_deref(), &title).into(),
                    ),
                    LinkTarget::External(url) => Event::Html(
                        reference_link_opening(
                            &format!("{EXTERNAL_ATTRIBUTE}=\"{}\"", escape(&url)),
                            &title,
                        )
                        .into(),
                    ),
                    LinkTarget::OutsideFile(path) => Event::Html(
                        reference_link_opening(
                            &format!(
                                "{CITATION_ATTRIBUTE}=\"{}\" {CITATION_LINE_ATTRIBUTE}=\"1\"",
                                escape(&path)
                            ),
                            &title,
                        )
                        .into(),
                    ),
                }
            }
            other => other,
        };
        events.push(event);
    }
    let mut markup = String::new();
    html::push_html(&mut markup, events.into_iter());
    for warning in warnings {
        markup.push_str(&format!(
            "<aside role=\"note\">{}</aside>",
            escape(&warning)
        ))
    }
    Ok(DocumentSnapshot {
        specification_id: spec_id.to_owned(),
        relative_path: relative.to_owned(),
        source,
        html: markup,
        revision,
        outline,
        source_spans,
        viewer: None,
    })
}

#[cfg(test)]
mod tests {
    use super::{inventory_entry, outside_file_locator, render_message, render_with_cancellation};
    use crate::platform::NameCase;
    use crate::spec_path::SpecPath;
    use crate::{Cancellation, files};

    #[test]
    fn extension_commands_are_highlighted_in_messages_but_inert_in_code_and_quotes() {
        let connection = rusqlite::Connection::open_in_memory().unwrap();
        connection
            .execute_batch("CREATE TABLE people(id TEXT, label TEXT, is_self INTEGER, pin TEXT);")
            .unwrap();
        let directory =
            std::env::temp_dir().join(format!("peer-command-reader-{}", uuid::Uuid::new_v4()));
        let tokens = crate::peer_tokens::PeerTokenReader::load(&connection, &directory).unwrap();
        let references = crate::spec_references::MessageReferences::without_specification();
        let command = "[/event-demo:design](peer-command:event-demo/design)";
        let source = format!(
            "{command}\n\n`{command}`\n\n> {command}\n\n[wrong](peer-command:not/valid/path)"
        );
        let html = super::render_discussion_message(&source, &tokens, &references, None, None);
        assert_eq!(html.matches("class=\"peer-command\"").count(), 1, "{html}");
        assert!(html.contains(">/event-demo:design</span>"), "{html}");
        assert!(
            !html.contains("href="),
            "command display never navigates: {html}"
        );
        assert!(html.contains("<code>"), "{html}");
    }

    /// SCN-175 and the one path rule: links and images resolve to `/`-separated inventory paths
    /// on every OS, a backslash never separates, and letter case follows the folder's rule.
    #[test]
    fn links_and_images_follow_one_path_rule_and_the_folder_case_rule() {
        let root = std::env::temp_dir().join(format!("peer-reader-paths-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("docs").join("guide")).unwrap();
        std::fs::create_dir_all(root.join("images")).unwrap();
        std::fs::write(
            root.join("docs").join("guide").join("README.md"),
            "[Exact](../../other.md) [Case](../../OTHER.MD) [Escaped](..%5C..%5Cother.md) \
             [Out](../../../other.md) ![Image](../../images/./a.png)\n",
        )
        .unwrap();
        std::fs::write(root.join("other.md"), "# Other\n").unwrap();
        std::fs::write(root.join("images").join("a.png"), "raster").unwrap();
        let directory = files::open_root(&root, None).unwrap();
        let case = files::name_case(&directory).unwrap();
        let html = render_with_cancellation(
            &directory,
            "spec",
            "docs/guide/README.md",
            crate::DocumentKind::Markdown,
            &Cancellation::new(),
        )
        .unwrap()
        .html;
        let expected_links = match case {
            NameCase::Insensitive => 2,
            NameCase::Sensitive => 1,
        };
        assert_eq!(
            html.matches("data-ps-doc=\"other.md\"").count(),
            expected_links,
            "{html}"
        );
        assert_eq!(
            html.matches("data-ps-doc=").count(),
            expected_links,
            "{html}"
        );
        assert!(html.contains("data-ps-asset=\"images/a.png\""), "{html}");
        drop(directory);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A design reads as exact source text with a revision; null bytes, invalid UTF-8 and more
    /// than the text limit are refused, as for configuration text.
    #[test]
    fn a_design_reads_as_source_text_within_the_text_limits() {
        let root =
            std::env::temp_dir().join(format!("peer-reader-design-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let page = "<!doctype html>\r\n<p>Café</p>\r\n";
        std::fs::write(root.join("page.html"), page).unwrap();
        std::fs::write(root.join("nul.htm"), b"<p>\0</p>").unwrap();
        std::fs::write(root.join("latin.html"), [b'<', 0xff, b'>']).unwrap();
        std::fs::write(
            root.join("large.html"),
            vec![b'a'; files::TEXT_LIMIT as usize + 1],
        )
        .unwrap();
        let directory = files::open_root(&root, None).unwrap();
        let read = |name: &str| {
            render_with_cancellation(
                &directory,
                "spec",
                name,
                crate::DocumentKind::Design,
                &Cancellation::new(),
            )
        };
        let snapshot = read("page.html").unwrap();
        assert_eq!(snapshot.source, page);
        assert_eq!(snapshot.revision, files::digest(page.as_bytes()));
        assert!(snapshot.html.contains("&lt;p&gt;Café"), "{}", snapshot.html);
        assert!(matches!(
            read("nul.htm"),
            Err(crate::WorkbenchError::InvalidEncoding(_))
        ));
        assert!(matches!(
            read("latin.html"),
            Err(crate::WorkbenchError::InvalidEncoding(_))
        ));
        assert!(read("large.html").is_err());
        drop(directory);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Only a relative destination that leaves the specification becomes a file locator, written
    /// from the specification folder; it never names a scheme, a backslash or an uncitable name.
    #[test]
    fn only_destinations_that_leave_the_specification_are_file_locators() {
        let locator = |document: &str, destination: &str| {
            outside_file_locator(&SpecPath::parse(document).unwrap(), destination)
        };
        assert_eq!(
            locator("README.md", "../src/App.java"),
            Some("../src/App.java".into())
        );
        assert_eq!(
            locator("docs/guide/README.md", "../../../src/./a/../App.java#L10"),
            Some("../src/App.java".into())
        );
        assert_eq!(
            locator("docs/README.md", "../../../x/y%20z.rs"),
            Some("../../x/y z.rs".into())
        );
        for (document, destination) in [
            ("docs/README.md", "../other.md"),
            ("README.md", "docs/App.java"),
            ("README.md", "../Makefile"),
            ("README.md", "/etc/hosts.conf"),
            ("README.md", "..\\src\\App.java"),
            ("README.md", "..%5Csrc%5CApp.java"),
            ("README.md", "../C:/App.java"),
            ("README.md", "../src/%00.java"),
            ("README.md", "file:///../App.java"),
        ] {
            assert_eq!(locator(document, destination), None, "{destination}");
        }
    }

    /// Entries that differ only in letter case collide in a case-insensitive comparison, so a
    /// differently cased destination matches neither; an exact spelling still matches.
    #[test]
    fn colliding_entries_match_only_exactly() {
        let file =
            std::env::temp_dir().join(format!("peer-reader-collision-{}", uuid::Uuid::new_v4()));
        std::fs::write(&file, "x").unwrap();
        let metadata = std::fs::metadata(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        let inventory =
            ["Readme.md", "README.md", "notes/Other.md"].map(|path| files::InventoryFile {
                relative: SpecPath::parse(path).unwrap(),
                metadata: metadata.clone(),
            });
        let target = |path: &str| SpecPath::parse(path).unwrap();
        let found = |path: &str, case| {
            inventory_entry(&inventory, &target(path), case).map(SpecPath::as_str)
        };
        assert_eq!(found("README.md", NameCase::Insensitive), Some("README.md"));
        assert_eq!(found("readme.md", NameCase::Insensitive), None);
        assert_eq!(
            found("NOTES/other.MD", NameCase::Insensitive),
            Some("notes/Other.md")
        );
        assert_eq!(found("NOTES/other.MD", NameCase::Sensitive), None);
    }

    #[test]
    fn message_citations_are_scheme_neutral_references() {
        let html = render_message(
            "see tasks.md:93, `src/app.rs:2` and [x](notes/a&b.md#L7) but not https://example.com or `plain`",
        );
        assert!(
            html.contains(
                "<a data-ps-citation=\"tasks.md\" data-ps-citation-line=\"93\">tasks.md:93</a>"
            ),
            "{html}"
        );
        assert!(
            html.contains(
                "<code><a data-ps-citation=\"src/app.rs\" data-ps-citation-line=\"2\">src/app.rs:2</a></code>"
            ),
            "{html}"
        );
        assert!(
            html.contains("<a data-ps-citation=\"notes/a&amp;b.md\" data-ps-citation-line=\"7\">"),
            "{html}"
        );
        assert!(!html.contains("peerspec-"), "{html}");
        assert!(!html.contains("href"), "{html}");
        assert_eq!(html.matches("data-ps-citation=").count(), 3, "{html}");
    }

    #[test]
    fn whole_file_message_links_keep_their_labels_and_open_at_the_start() {
        let html = render_message(
            "[Design](design.md) [Other](notes/a%20b.md) [line](tasks.md#L9) \
             [web](https://example.com/a.md) [bad](design.md#L0) [heading](design.md#intro) \
             [remote](//example.com/a.md) [query](design.md?x=1) [dir](folder.md/) plain.md",
        );
        assert!(
            html.contains(r#"<a data-ps-citation="design.md" data-ps-citation-line="1">Design</a>"#),
            "{html}"
        );
        assert!(
            html.contains(r#"data-ps-citation="notes/a b.md" data-ps-citation-line="1">Other</a>"#),
            "{html}"
        );
        assert!(
            html.contains(r#"data-ps-citation-line="9">line</a>"#),
            "{html}"
        );
        assert_eq!(html.matches("data-ps-citation=").count(), 3, "{html}");
    }

    #[test]
    fn message_images_and_raw_html_never_become_references() {
        let html = render_message("![x](a.png:3) <a href=\"y.rs:1\">z</a>");
        assert!(!html.contains("<img"), "{html}");
        assert!(!html.contains("data-ps-citation"), "{html}");
        assert!(!html.contains("<a "), "{html}");
    }
}
