//! Maps renderer endpoints to exact saved source; transformed text is never located by guessing.
use crate::renderer_protocol::MAXIMUM_SPAN_INDEX;
use crate::{Workbench, anchors, domain::*};
use pulldown_cmark::Event;
use std::ops::Range;

pub(super) fn require_capacity(length: usize) -> Result<(), WorkbenchError> {
    // Span indexes are reported by the renderer within the protocol's 16-bit limit.
    if length > MAXIMUM_SPAN_INDEX as usize {
        return Err(WorkbenchError::Limit(
            "The document exceeds the 65,536 source-map location limit.".into(),
        ));
    }
    Ok(())
}

pub(super) fn mapped_text<'a>(
    spans: &mut Vec<SourceSpan>,
    range: Range<usize>,
    text: &str,
    code: bool,
) -> Result<Event<'a>, WorkbenchError> {
    require_capacity(spans.len())?;
    let index = spans.len();
    spans.push(SourceSpan {
        start_utf8: range.start as u64,
        end_utf8: range.end as u64,
        text: text.into(),
        kind: SourceSpanKind::Text,
    });
    let tag = if code { "code" } else { "span" };
    Ok(Event::Html(
        format!(
            "<{tag} data-ps-source=\"{index}\">{}</{tag}>",
            super::escape(text)
        )
        .into(),
    ))
}

impl Workbench {
    /// Rejects stale revisions, invented locations and partial selections in transformed text.
    /// The returned source range grants no persistence or provider authority.
    pub fn resolve_rendered_selection(
        &self,
        specification_id: &str,
        relative_path: &str,
        expected_revision: &str,
        selection: RenderedSelection,
    ) -> Result<DocumentSelection, WorkbenchError> {
        let snapshot = self.read_document(specification_id, relative_path)?;
        if snapshot.revision != expected_revision {
            return Err(WorkbenchError::Conflict(
                "The displayed document changed. Refresh before starting this discussion.".into(),
            ));
        }
        let start = snapshot
            .source_spans
            .get(selection.start_span as usize)
            .ok_or_else(invalid_location)?;
        let end = snapshot
            .source_spans
            .get(selection.end_span as usize)
            .ok_or_else(invalid_location)?;
        let (start_byte, end_byte, kind) = if start.kind == SourceSpanKind::Diagram {
            if selection.start_span != selection.end_span
                || selection.start_offset != 0
                || selection.end_offset != 0
            {
                return Err(invalid_location());
            }
            (start.start_utf8, start.end_utf8, SourceSpanKind::Diagram)
        } else {
            if end.kind != SourceSpanKind::Text || selection.start_span > selection.end_span {
                return Err(invalid_location());
            }
            (
                endpoint(&snapshot.source, start, selection.start_offset)?,
                endpoint(&snapshot.source, end, selection.end_offset)?,
                SourceSpanKind::Text,
            )
        };
        if start_byte >= end_byte
            || end_byte - start_byte > anchors::SOURCE_ANCHOR_SELECTION_BYTES as u64
        {
            return Err(WorkbenchError::InvalidInput(
                "Select a nonempty passage within the discussion size limit.".into(),
            ));
        }
        let prefix = snapshot
            .source
            .get(..start_byte as usize)
            .ok_or_else(invalid_location)?;
        let through_end = snapshot
            .source
            .get(..end_byte as usize)
            .ok_or_else(invalid_location)?;
        Ok(DocumentSelection {
            start_utf16: prefix.encode_utf16().count() as u64,
            end_utf16: through_end.encode_utf16().count() as u64,
            kind,
        })
    }
}

fn endpoint(source: &str, span: &SourceSpan, offset: u64) -> Result<u64, WorkbenchError> {
    let raw = source
        .get(span.start_utf8 as usize..span.end_utf8 as usize)
        .ok_or_else(invalid_location)?;
    let mapped = anchors::utf16_range_to_utf8(
        span.text.as_bytes(),
        anchors::Utf16Range::new(offset, offset),
    )
    .map_err(|error| WorkbenchError::InvalidInput(error.to_string()))?;
    if raw == span.text {
        return Ok(span.start_utf8 + mapped.start());
    }
    // Whole parser chunks map exactly even when Markdown escapes, entities or code delimiters
    // differ from the rendered text. A partial transformed chunk needs explicit Source selection.
    if offset == 0 {
        return Ok(span.start_utf8);
    }
    if mapped.start() == span.text.len() as u64 {
        return Ok(span.end_utf8);
    }
    Err(WorkbenchError::InvalidInput("This selection crosses transformed Markdown text. Select the complete word or use Source for an exact partial range.".into()))
}

fn invalid_location() -> WorkbenchError {
    WorkbenchError::InvalidInput(
        "The rendered selection is not a current source-map location.".into(),
    )
}
