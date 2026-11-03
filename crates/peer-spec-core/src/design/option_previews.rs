//! The design context of option previews (SPEC-035 T13): in a discussion that a design request
//! started, the previews of an agent's options block (`options_block`, SPEC-034 D10) show in the
//! design's own context instead of as unstyled snippets.
//!
//! The agent writes only the option's HTML fragment (with its own `<style>` when it needs one);
//! Peer Spec supplies the rest from the design the request's first place is on: the text of its
//! stylesheets in document order (its inline `<style>` elements and the local stylesheets it
//! links, read as its design view serves them), the classes of its `html` and `body`, and the
//! place's size in CSS pixels (its box as the frame measured it, else the request's viewport).
//! The renderer composes each preview's frame from this context: still `sandbox=""` without
//! scripts or network, so a linked font or image the stylesheets name does not load, and nothing
//! of the design but its styles and those classes is carried (no markup and no scripts).
//!
//! The context is bounded by `MAXIMUM_OPTION_CONTEXT_BYTES`: when the stylesheets make it larger,
//! it carries no styles at all (never a cut stylesheet), and the previews keep the size and
//! classes. It is read only for a discussion that holds an options block, when its transcript is
//! read; never stored.
//!
//! Dependency direction: uses `requests` (the stored places), `custom_properties` (the design and
//! its linked stylesheets, read as the tokens are), `source_map` and `renderer_protocol`; used by
//! `conversations` when it renders a transcript's messages.
use super::custom_properties::{LinkScope, links_stylesheet, read_design};
use super::requests::{DesignPlaceBox, DesignViewport};
use super::source_map::{ElementEnd, Namespace, SourceMap};
use crate::renderer_protocol::MAXIMUM_OPTION_CONTEXT_BYTES;
use crate::spec_path::SpecPath;
use crate::{Cancellation, Workbench, WorkbenchError};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

/// Longest `html` or `body` class list carried, in bytes; a longer one is left out.
const MAXIMUM_CLASS_BYTES: usize = 512;

/// The place a design discussion's option previews stand for: place 1 of the design request that
/// started the discussion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PreviewPlace {
    pub specification_id: String,
    /// The place's screen: an HTML design, relative to the specification.
    pub screen_path: String,
    /// The place's size in whole CSS pixels.
    pub width: u32,
    pub height: u32,
}

/// The part of a place's stored details (`design_places.details`) the size comes from.
#[derive(Deserialize)]
struct StoredSize {
    bounds: Option<DesignPlaceBox>,
    viewport: DesignViewport,
}

impl PreviewPlace {
    /// The size of a place with the measured box `bounds` in `viewport`: the box rounded to whole
    /// pixels when it is at least one pixel each way, else the viewport.
    fn size(bounds: Option<DesignPlaceBox>, viewport: &DesignViewport) -> (u32, u32) {
        let pixels =
            |value: f64| (value.round() >= 1.0).then(|| value.round().min(16_384.0) as u32);
        bounds
            .and_then(|bounds| Some((pixels(bounds.width)?, pixels(bounds.height)?)))
            .unwrap_or((viewport.width, viewport.height))
    }
}

/// Place 1 of the design request that started `conversation_id` (as
/// [`Workbench::design_request_places`] finds it), when the discussion has one and one of its
/// messages holds an options block; `None` otherwise, so a transcript without options reads no
/// design.
///
/// Errors: database errors; `RecoveryRequired` for stored details that are not valid.
pub(crate) fn preview_place(
    connection: &Connection,
    conversation_id: &str,
) -> Result<Option<PreviewPlace>, WorkbenchError> {
    let Some((specification_id, screen_path, details)) = connection
        .query_row(
            "SELECT p.specification_id,p.screen_path,p.details
             FROM design_requests r JOIN messages m ON m.id=r.message_id AND r.action<>'NewScreen'
             JOIN design_places p ON p.owner_kind='Message' AND p.owner_id=r.message_id AND p.number=1
             WHERE m.conversation_id=?1
               AND EXISTS(SELECT 1 FROM messages o
                   JOIN message_versions v ON v.message_id=o.id AND v.version=o.version
                   WHERE o.conversation_id=?1 AND instr(v.body,?2)>0)
             ORDER BY m.ordinal LIMIT 1",
            [conversation_id, crate::options_block::LANGUAGE],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?
    else {
        return Ok(None);
    };
    let stored: StoredSize = serde_json::from_str(&details).map_err(|error| {
        WorkbenchError::RecoveryRequired(format!("A stored design place is not valid: {error}."))
    })?;
    let (width, height) = PreviewPlace::size(stored.bounds, &stored.viewport);
    Ok(Some(PreviewPlace {
        specification_id,
        screen_path,
        width,
        height,
    }))
}

/// The design context of one discussion's option previews, as the options block's
/// `data-ps-option-context` carries it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OptionPreviewContext {
    /// The context's JSON (see `renderer_protocol::OPTION_CONTEXT_ATTRIBUTE`), at most
    /// `MAXIMUM_OPTION_CONTEXT_BYTES`.
    json: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ContextJson<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    styles: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    html_class: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    body_class: Option<&'a str>,
    width: u32,
    height: u32,
}

impl OptionPreviewContext {
    /// The context of `map`, a design's markup, for a place of `width` × `height` CSS pixels:
    /// the text of its `<style>` elements and of the stylesheets its `<link rel=stylesheet>`
    /// elements load (`stylesheet` reads one by its `href`; `None` for one that styles nothing),
    /// in document order, and the classes of its `html` and `body`. No other markup and no script
    /// of the design is carried. A `</` in the styles is written `<\/`, the same in CSS, so the
    /// text cannot close the `<style>` the renderer puts it in. Without the styles when they
    /// would make the context longer than `MAXIMUM_OPTION_CONTEXT_BYTES`.
    ///
    /// Errors: those of `stylesheet`.
    pub(crate) fn compose(
        map: &SourceMap<'_>,
        width: u32,
        height: u32,
        mut stylesheet: impl FnMut(&str) -> Result<Option<String>, WorkbenchError>,
    ) -> Result<Self, WorkbenchError> {
        let source = map.source();
        let mut sheets = Vec::new();
        let mut html_class = None;
        let mut body_class = None;
        for element in map.elements() {
            if element.namespace() != Namespace::Html {
                continue;
            }
            match element.tag() {
                "style" => {
                    if let ElementEnd::EndTag(end_tag) = element.end() {
                        sheets.push(source[element.start_tag().end..end_tag.start].to_owned());
                    }
                }
                "link" if links_stylesheet(map, element) => {
                    if let Some(href) = map.attribute_value(element, "href")
                        && let Some(text) = stylesheet(href)?
                    {
                        sheets.push(text);
                    }
                }
                "html" if html_class.is_none() => html_class = class_of(map, element),
                "body" if body_class.is_none() => body_class = class_of(map, element),
                _ => {}
            }
        }
        let styles = sheets.join("\n").replace("</", "<\\/");
        let context = |styles: Option<&str>| {
            serde_json::to_string(&ContextJson {
                styles,
                html_class: html_class.as_deref(),
                body_class: body_class.as_deref(),
                width,
                height,
            })
        };
        let limit = MAXIMUM_OPTION_CONTEXT_BYTES as usize;
        let mut json = context((!styles.trim().is_empty()).then_some(styles.as_str()))?;
        if json.len() > limit {
            json = context(None)?;
        }
        Ok(Self { json })
    }

    /// The context's JSON.
    #[cfg(test)]
    pub(crate) fn json(&self) -> &str {
        &self.json
    }

    /// The value of the options block's `data-ps-option-context`: the JSON as standard padded
    /// base64.
    pub(crate) fn encoded(&self) -> String {
        crate::base64::encode(self.json.as_bytes(), crate::base64::STANDARD, true)
    }
}

/// The trimmed `class` of `element`, when it has a nonempty one of at most
/// [`MAXIMUM_CLASS_BYTES`].
fn class_of(map: &SourceMap<'_>, element: &super::source_map::SourceElement) -> Option<String> {
    map.attribute_value(element, "class")
        .map(str::trim)
        .filter(|class| !class.is_empty() && class.len() <= MAXIMUM_CLASS_BYTES)
        .map(str::to_owned)
}

impl Workbench {
    /// The design context of the option previews in discussion `conversation_id`, read now: from
    /// the design of [`preview_place`] and its stylesheets ([`OptionPreviewContext::compose`]).
    /// `None` for a discussion without a design request or without options, and when the design
    /// is gone, unreadable or not a design the source map reads; the previews then show without
    /// it. Reads files and writes nothing.
    ///
    /// Errors: database and catalog errors, and read errors of the design's stylesheets other
    /// than a missing, oversized or non-text file.
    pub(crate) fn option_preview_context(
        &self,
        connection: &Connection,
        conversation_id: &str,
    ) -> Result<Option<OptionPreviewContext>, WorkbenchError> {
        let Some(place) = preview_place(connection, conversation_id)? else {
            return Ok(None);
        };
        let cancellation = Cancellation::new();
        let design = match read_design(
            &self.core,
            &place.specification_id,
            &place.screen_path,
            &cancellation,
        ) {
            Ok(design) => design,
            Err(
                WorkbenchError::NotFound(_)
                | WorkbenchError::Unavailable(_)
                | WorkbenchError::InvalidInput(_)
                | WorkbenchError::InvalidEncoding(_)
                | WorkbenchError::Limit(_),
            ) => return Ok(None),
            Err(error) => return Err(error),
        };
        let Ok(map) = SourceMap::parse(&design.text) else {
            return Ok(None);
        };
        let design_system = super::system::chosen(&self.core, &place.specification_id)?;
        let scope = LinkScope::open(
            &self.core,
            &place.specification_id,
            design_system.as_deref(),
        )?;
        let path: SpecPath = design.path;
        OptionPreviewContext::compose(&map, place.width, place.height, |href| {
            Ok(scope
                .stylesheet_text(&path, href, &cancellation)?
                .map(|(_, text)| text))
        })
        .map(Some)
    }
}

#[cfg(test)]
#[path = "option_previews_tests.rs"]
mod tests;
