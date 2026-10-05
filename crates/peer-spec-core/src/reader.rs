//! Saved Markdown presentation. Source bytes remain authoritative; HTML never grants file authority.
use crate::{Cancellation, domain::*, files};
use pulldown_cmark::{CowStr, Event, Options, Parser, Tag, TagEnd, html};
use std::collections::HashSet;
use std::fs::File;
use std::path::{Component, Path, PathBuf};
use unicode_normalization::UnicodeNormalization;
mod selection;

const MARKDOWN_ANCHOR_PREFIX: &str = "md-";
const MARKDOWN_SLUG_LIMIT: usize = 4_096;

/// Formats messages and inert file citations without reading files or granting asset access.
pub(crate) fn render_message(source: &str) -> String {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut literal_depth = 0;
    let mut wrappers = Vec::new();
    let events = Parser::new_ext(source, options).map(|event| match event {
        Event::Html(raw) | Event::InlineHtml(raw) => Event::Text(raw),
        Event::Start(Tag::CodeBlock(_)) => {
            literal_depth += 1;
            event
        }
        Event::End(TagEnd::CodeBlock) => {
            literal_depth -= 1;
            event
        }
        Event::Start(Tag::Link { dest_url, .. }) => {
            let href = (literal_depth == 0)
                .then(|| decode(&dest_url).ok().and_then(|url| citation_href(&url)))
                .flatten();
            wrappers.push(href.is_some());
            literal_depth += 1;
            Event::Html(
                href.map(|href| format!("<a href=\"{href}\">"))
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
            let body = citation_href(&text)
                .map(|href| format!("<a href=\"{href}\">{}</a>", escape(&text)))
                .unwrap_or_else(|| escape(&text));
            Event::Html(format!("<code>{body}</code>").into())
        }
        other => other,
    });
    let mut html = String::new();
    html::push_html(&mut html, events);
    html
}

fn citation_href(value: &str) -> Option<String> {
    let (path, line) = crate::references::parse(value)?;
    Some(format!(
        "peerspec-document:///citation/{}#L{line}",
        encode(path)
    ))
}

fn link_citations(text: &str) -> String {
    let mut output = String::new();
    for token in text.split_inclusive(char::is_whitespace) {
        let reference = token
            .trim()
            .trim_start_matches(['(', '[', '"', '\''])
            .trim_end_matches([',', ';', '.', ')', ']', '"', '\'']);
        if let Some(href) = citation_href(reference) {
            let start = token.find(reference).unwrap_or(0);
            output.push_str(&escape(&token[..start]));
            output.push_str(&format!("<a href=\"{href}\">{}</a>", escape(reference)));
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

fn markdown_slug(value: &str) -> String {
    let mut slug = String::new();
    let mut pending_separator = false;
    for character in value.nfc().flat_map(char::to_lowercase) {
        if character.is_whitespace() {
            pending_separator = !slug.is_empty();
            continue;
        }
        if !(character.is_alphanumeric() || character == '_' || character == '-') {
            continue;
        }
        if pending_separator && !slug.ends_with('-') && slug.len() < MARKDOWN_SLUG_LIMIT {
            slug.push('-');
        }
        pending_separator = false;
        if slug.len() + character.len_utf8() > MARKDOWN_SLUG_LIMIT {
            break;
        }
        slug.push(character);
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        "section".into()
    } else {
        slug
    }
}

fn unique_markdown_slug(title: &str, used: &mut HashSet<String>) -> String {
    let base = markdown_slug(title);
    if used.insert(base.clone()) {
        return base;
    }
    for occurrence in 2_u64.. {
        let suffix = format!("-{occurrence}");
        let mut end = base
            .len()
            .min(MARKDOWN_SLUG_LIMIT.saturating_sub(suffix.len()));
        while !base.is_char_boundary(end) {
            end -= 1;
        }
        let candidate = format!("{}{}", &base[..end], suffix);
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
    unreachable!("a finite document cannot exhaust unique heading suffixes")
}

fn fragment_anchor(fragment: &str) -> Result<String, WorkbenchError> {
    Ok(format!(
        "{MARKDOWN_ANCHOR_PREFIX}{}",
        markdown_slug(&decode(fragment)?)
    ))
}

fn resolve(document: &str, destination: &str) -> Result<PathBuf, WorkbenchError> {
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
    let mut result = Path::new(document)
        .parent()
        .unwrap_or_else(|| Path::new(""))
        .to_path_buf();
    for component in Path::new(&decoded).components() {
        match component {
            Component::Normal(name) => result.push(name),
            Component::CurDir => {}
            Component::ParentDir => {
                if !result.pop() {
                    return Err(WorkbenchError::InvalidInput(
                        "The resource escapes this specification.".into(),
                    ));
                }
            }
            _ => {
                return Err(WorkbenchError::InvalidInput(
                    "The resource is outside this specification.".into(),
                ));
            }
        }
    }
    files::relative_path(&files::path_string(&result)?)
}
/// The live-asset reference placed in rendered HTML for a specification image (REQ-052.1):
/// `peerspec-asset://<specification id>/<path>?revision=<content digest>`, where `<path>` is the
/// specification-relative path with each segment percent-encoded (unreserved characters kept) and
/// joined by `/`, and the revision is the lowercase SHA-256 of the bytes read while rendering.
/// The interface serves it with `read_asset(specification id, decoded path)` and treats a
/// returned revision that differs from the URL's as a changed image.
fn asset_reference(spec_id: &str, relative: &str, revision: &str) -> String {
    let path = relative
        .split('/')
        .map(encode)
        .collect::<Vec<_>>()
        .join("/");
    format!(
        "peerspec-asset://{}/{path}?revision={revision}",
        encode(spec_id)
    )
}

fn require_text_document(relative: &str) -> Result<DocumentKind, WorkbenchError> {
    let kind = files::kind(relative);
    if !matches!(kind, DocumentKind::Markdown | DocumentKind::SourceText) {
        return Err(WorkbenchError::InvalidInput(
            "This file is not a supported text document. Markdown and supported configuration text files are available."
                .into(),
        ));
    }
    Ok(kind)
}

/// The revision `render_with_cancellation` reports for the same saved bytes: one bounded,
/// identity-verified read and its digest. Excluded inventory names are refused as the inventory
/// would; nothing is rendered, no image is read and nothing is stored (REQ-050.7).
pub(crate) fn revision_with_cancellation(
    root: &File,
    relative: &str,
    cancellation: &Cancellation,
) -> Result<String, WorkbenchError> {
    cancellation.check()?;
    let path = files::relative_path(relative)?;
    require_text_document(relative)?;
    if path
        .components()
        .any(|c| matches!(c, Component::Normal(name) if name.to_str().is_none_or(files::skipped)))
    {
        return Err(WorkbenchError::Unavailable(
            "This document is outside the current inventory.".into(),
        ));
    }
    let bytes =
        files::read_verified_with_cancellation(root, &path, files::TEXT_LIMIT, cancellation)?;
    Ok(files::digest(&bytes))
}

/// Renders saved Markdown or source text. Reads only the document and its inventory images; it
/// takes no lock and stores nothing, so a read never retains objects (REQ-052.1).
pub(crate) fn render_with_cancellation(
    root: &File,
    spec_id: &str,
    relative: &str,
    cancellation: &Cancellation,
) -> Result<DocumentSnapshot, WorkbenchError> {
    cancellation.check()?;
    let path = files::relative_path(relative)?;
    let kind = require_text_document(relative)?;
    let inventory = files::inventory_with_cancellation(root, cancellation)?;
    if !inventory.iter().any(|f| f.relative == relative) {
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
    if matches!(kind, DocumentKind::SourceText) {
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
        });
    }
    let mut options = Options::empty();
    options.insert(
        Options::ENABLE_TABLES
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_FOOTNOTES,
    );
    let mut events = Vec::new();
    let mut outline = Vec::new();
    let mut heading: Option<OutlineEntry> = None;
    let mut heading_slugs = HashSet::new();
    let mut warnings = Vec::new();
    let mut source_spans: Vec<SourceSpan> = Vec::new();
    let mut code_span: Option<usize> = None;
    let mut image_depth = 0;
    // A UTF-8 BOM is encoding metadata, not Markdown text. Keep offsets in the original saved bytes.
    let parsed_source = source.strip_prefix('\u{feff}').unwrap_or(&source);
    let source_offset = source.len() - parsed_source.len();
    for (event, range) in Parser::new_ext(parsed_source, options).into_offset_iter() {
        let range = range.start + source_offset..range.end + source_offset;
        cancellation.check()?;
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
                let anchor = format!("h-{}", range.start);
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
                    let slug = unique_markdown_slug(&entry.title, &mut heading_slugs);
                    events.push(Event::Html(CowStr::from(format!(
                        "<span id=\"{MARKDOWN_ANCHOR_PREFIX}{}\"></span>",
                        escape(&slug)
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
                } else if image_depth > 0 {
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
                link_type,
                dest_url,
                title,
                id,
            }) => {
                image_depth += 1;
                let asset = (|| {
                    let target = resolve(relative, &dest_url)?;
                    let target_text = files::path_string(&target)?;
                    if !inventory.iter().any(|f| f.relative == target_text) {
                        return Err(WorkbenchError::Unavailable(
                            "Image is outside the approved inventory.".into(),
                        ));
                    }
                    files::mime(&target_text).ok_or_else(|| {
                        WorkbenchError::InvalidInput("This image format is not supported.".into())
                    })?;
                    let bytes = files::read_verified_with_cancellation(
                        root,
                        &target,
                        files::ASSET_LIMIT,
                        cancellation,
                    )?;
                    Ok(asset_reference(
                        spec_id,
                        &target_text,
                        &files::digest(&bytes),
                    ))
                })();
                match asset {
                    Ok(reference) => Event::Start(Tag::Image {
                        link_type,
                        dest_url: CowStr::from(reference),
                        title,
                        id,
                    }),
                    Err(error) => {
                        warnings.push(format!("Image {dest_url}: {error}"));
                        Event::Start(Tag::Image {
                            link_type,
                            dest_url: CowStr::from(""),
                            title: CowStr::from("Image unavailable; see source"),
                            id,
                        })
                    }
                }
            }
            Event::End(TagEnd::Image) => {
                image_depth -= 1;
                event
            }
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                id,
            }) => {
                let href = if dest_url.starts_with('#') {
                    let fragment = dest_url.strip_prefix('#').unwrap_or_default();
                    if fragment.is_empty() {
                        String::new()
                    } else {
                        format!("#{}", encode(&fragment_anchor(fragment)?))
                    }
                } else {
                    match resolve(relative, &dest_url) {
                        Ok(target) => {
                            let target = files::path_string(&target)?;
                            if inventory.iter().any(|f| f.relative == target) {
                                let fragment = dest_url
                                    .split_once('#')
                                    .and_then(|(_, fragment)| {
                                        (!fragment.is_empty()).then_some(fragment)
                                    })
                                    .map(fragment_anchor)
                                    .transpose()?
                                    .map(|anchor| format!("#{}", encode(&anchor)))
                                    .unwrap_or_default();
                                format!("peerspec-document:///{}{fragment}", encode(&target))
                            } else {
                                warnings.push(format!(
                                    "Link {dest_url}: target is outside the inventory."
                                ));
                                String::new()
                            }
                        }
                        Err(_) => {
                            warnings.push(format!("Link {dest_url}: external links are not opened by the contained reader."));
                            String::new()
                        }
                    }
                };
                Event::Start(Tag::Link {
                    link_type,
                    dest_url: CowStr::from(href),
                    title,
                    id,
                })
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
    })
}
