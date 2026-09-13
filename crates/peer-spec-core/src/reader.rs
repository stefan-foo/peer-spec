//! Saved Markdown presentation. Source bytes remain authoritative; HTML never grants file authority.
use crate::{Cancellation, domain::*, files, storage::Store};
use pulldown_cmark::{CowStr, Event, Options, Parser, Tag, TagEnd, html};
use std::collections::HashSet;
use std::fs::File;
use std::path::{Component, Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

const MARKDOWN_ANCHOR_PREFIX: &str = "md-";
const MARKDOWN_SLUG_LIMIT: usize = 4_096;

/// Formats bounded stored message text without consulting files or granting link/asset access.
pub(crate) fn render_message(source: &str) -> String {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let events = Parser::new_ext(source, options).map(|event| match event {
        Event::Html(raw) | Event::InlineHtml(raw) => Event::Text(raw),
        Event::Start(Tag::Link { .. }) | Event::Start(Tag::Image { .. }) => {
            Event::Html("<span>".into())
        }
        Event::End(TagEnd::Link) | Event::End(TagEnd::Image) => Event::Html("</span>".into()),
        other => other,
    });
    let mut html = String::new();
    html::push_html(&mut html, events);
    html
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
pub(crate) fn render_with_cancellation(
    store: &Store,
    root: &File,
    spec_id: &str,
    relative: &str,
    cancellation: &Cancellation,
) -> Result<DocumentSnapshot, WorkbenchError> {
    cancellation.check()?;
    let path = files::relative_path(relative)?;
    if !matches!(files::kind(relative), DocumentKind::Markdown) {
        return Err(WorkbenchError::InvalidInput("This file is not supported Markdown. Open its supported asset view or use an external editor.".into()));
    }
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
            "Only UTF-8 Markdown is supported; the original file was not changed.".into(),
        )
    })?;
    cancellation.check()?;
    store.install_object(&revision, &bytes)?;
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
    // A UTF-8 BOM is encoding metadata, not Markdown text. Keep offsets in the original saved bytes.
    let parsed_source = source.strip_prefix('\u{feff}').unwrap_or(&source);
    let source_offset = source.len() - parsed_source.len();
    for (event, range) in Parser::new_ext(parsed_source, options).into_offset_iter() {
        let range = range.start + source_offset..range.end + source_offset;
        cancellation.check()?;
        let event = match event {
            Event::Html(raw) | Event::InlineHtml(raw) => Event::Text(raw),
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
                event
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
                let asset = (|| {
                    let target = resolve(relative, &dest_url)?;
                    let target_text = files::path_string(&target)?;
                    if !inventory.iter().any(|f| f.relative == target_text) {
                        return Err(WorkbenchError::Unavailable(
                            "Image is outside the approved inventory.".into(),
                        ));
                    }
                    let mime = files::mime(&target_text).ok_or_else(|| {
                        WorkbenchError::InvalidInput("This image format is not supported.".into())
                    })?;
                    let bytes = files::read_verified_with_cancellation(
                        root,
                        &target,
                        files::ASSET_LIMIT,
                        cancellation,
                    )?;
                    store.retain_asset(&bytes, mime)
                })();
                match asset {
                    Ok(resource) => Event::Start(Tag::Image {
                        link_type,
                        dest_url: CowStr::from(format!("peerspec-asset://{resource}")),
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
    })
}
