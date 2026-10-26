//! Direct edits of a design (SPEC-024 REQ-180, D44, D45, D58, design §25).
//!
//! [`apply_design_edit`] turns one [`DesignEdit`] into exact byte edits of the revision on
//! screen and writes them as the person's own change through
//! [`crate::own_changes::write_own_change`]: an element's text content, one declaration of its
//! `style` attribute (the attribute added when missing), a token's value in its declaration, or
//! the element's whole source range (Remove, Duplicate). No other byte of the file changes.
//! Size and Move are cut (D58).
//!
//! Refusals (REQ-180.7), with nothing written: a design no longer at the revision on screen
//! (`DocumentChanged`), an element that is a stand-in (`StandIn`), Text on an element holding
//! more than text (`HoldsMoreThanText`), a token declared outside the specification and the
//! design system (`TokenOutside`), a guest (`NotForGuests`) and a design whose agent result is on
//! screen (`ResultShown`, D51, checked by `own_changes`). Malformed input (an offset that is not a start tag, a value
//! that could break out of its declaration, an undeclared token) is `InvalidInput`.
//!
//! Dependency direction: uses `source_map`, `custom_properties`, `anchors` (text excerpts for
//! summaries) and `own_changes`; called by the Workbench only.

use super::custom_properties::{self, DesignTokens, TokenSource};
use super::source_map::{AttributeQuote, ElementEnd, SourceElement, SourceMap};
use crate::anchors::{StandInReason, text_excerpt_of};
use crate::own_changes::{OwnChangeKind, OwnChangeReceipt, OwnChangeRecord, write_own_change};
use crate::wire::required_option;
use crate::{Cancellation, CoreState, OwnChangeRefusal, Workbench, WorkbenchError, local_history};
use serde::{Deserialize, Serialize};
use std::ops::Range;

/// The longest value a Style or Token edit writes, in characters (design §25).
pub(crate) const MAXIMUM_VALUE_CHARS: usize = 200;

/// How many characters of a text an edit summary quotes.
const SUMMARY_QUOTE_CHARS: usize = 60;

/// An element a direct edit names: its start tag's offset in the revision on screen (its
/// `data-ps-at`) and, when the selected element has no place of its own, why (REQ-179.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DesignEditElement {
    pub offset: u64,
    /// Set for a stand-in, which is refused (`StandIn`).
    #[serde(deserialize_with = "required_option")]
    #[cfg_attr(feature = "specta", specta(type = Option<StandInReason>))]
    pub stand_in: Option<StandInReason>,
}

/// A CSS property of the properties panel (D45, without width and height, D58).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum StyleProperty {
    FontFamily,
    FontSize,
    FontWeight,
    LineHeight,
    Color,
    BackgroundColor,
    Padding,
    Margin,
    Gap,
    BorderRadius,
}

impl StyleProperty {
    /// The property's CSS name, as written into a `style` attribute.
    pub const fn css_name(self) -> &'static str {
        match self {
            Self::FontFamily => "font-family",
            Self::FontSize => "font-size",
            Self::FontWeight => "font-weight",
            Self::LineHeight => "line-height",
            Self::Color => "color",
            Self::BackgroundColor => "background-color",
            Self::Padding => "padding",
            Self::Margin => "margin",
            Self::Gap => "gap",
            Self::BorderRadius => "border-radius",
        }
    }
}

/// One direct edit of a design (design §25). `Size` and `Move` are cut (D58).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum DesignEdit {
    /// New text for an element that holds only text; written with `&`, `<` and `>` escaped and
    /// U+00A0 as `&nbsp;`.
    Text {
        element: DesignEditElement,
        text: String,
    },
    /// One property for every selected element (at most 24): a value of at most 200
    /// characters, or `var(--token)` of a token the design declares.
    Style {
        elements: Vec<DesignEditElement>,
        property: StyleProperty,
        value: String,
    },
    Remove {
        element: DesignEditElement,
    },
    /// A copy of the element's whole source range right after it.
    Duplicate {
        element: DesignEditElement,
    },
    /// A new value for the token `name` (with its `--`) where it is declared.
    Token {
        name: String,
        value: String,
    },
}

/// One replacement of a byte range of a text.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Splice {
    range: Range<usize>,
    text: String,
}

/// `text` with `splices` applied; the splices do not overlap.
fn spliced(text: &str, mut splices: Vec<Splice>) -> String {
    splices.sort_by_key(|splice| std::cmp::Reverse(splice.range.start));
    let mut result = text.to_owned();
    for splice in splices {
        result.replace_range(splice.range, &splice.text);
    }
    result
}

/// The file an edit writes, its bytes after the edit and the summary local history keeps.
struct PlannedWrite {
    specification_id: String,
    relative_path: String,
    expected_revision: String,
    after: String,
    summary: String,
}

/// Applies `edit` to the design `relative_path` of `specification_id` at `expected_revision`
/// and writes it as an own change; `design_system` is the project's design-system
/// specification, when one is chosen (design §23). A Token edit of a stylesheet writes that
/// stylesheet (in the design system's specification for its `tokens.css`).
///
/// Errors: the refusals of the module documentation and of [`write_own_change`];
/// `InvalidInput` for malformed edits; read errors of the design and its stylesheets.
pub(crate) fn apply_design_edit(
    core: &CoreState,
    specification_id: &str,
    relative_path: &str,
    expected_revision: &str,
    edit: &DesignEdit,
    design_system: Option<&str>,
) -> Result<OwnChangeReceipt, WorkbenchError> {
    if local_history::is_guest_replica(&*core.reads()?, specification_id)? {
        return Err(refused(OwnChangeRefusal::NotForGuests, relative_path));
    }
    let cancellation = Cancellation::new();
    let design =
        custom_properties::read_design(core, specification_id, relative_path, &cancellation)?;
    if design.revision != expected_revision {
        return Err(refused(OwnChangeRefusal::DocumentChanged, relative_path));
    }
    let map =
        SourceMap::parse(&design.text).map_err(|error| WorkbenchError::Limit(error.to_string()))?;
    let needs_tokens = match edit {
        DesignEdit::Style { value, .. } => value.contains("var("),
        DesignEdit::Token { .. } => true,
        DesignEdit::Text { .. } | DesignEdit::Remove { .. } | DesignEdit::Duplicate { .. } => false,
    };
    let tokens = needs_tokens
        .then(|| {
            DesignTokens::read(
                core,
                specification_id,
                &design.path,
                &map,
                design_system,
                &cancellation,
            )
        })
        .transpose()?;
    let in_design = |after: String, summary: String| PlannedWrite {
        specification_id: specification_id.to_owned(),
        relative_path: design.path.as_str().to_owned(),
        expected_revision: design.revision.clone(),
        after,
        summary,
    };
    let planned = match edit {
        DesignEdit::Text { element, text } => {
            let element = element_of(&map, element)?;
            let (splice, summary) = text_edit(&map, element, text)?;
            in_design(spliced(&design.text, vec![splice]), summary)
        }
        DesignEdit::Style {
            elements,
            property,
            value,
        } => {
            let (splices, summary) = style_edit(&map, elements, *property, value, tokens.as_ref())?;
            in_design(spliced(&design.text, splices), summary)
        }
        DesignEdit::Remove { element } => {
            let element = element_of(&map, element)?;
            in_design(
                spliced(&design.text, vec![remove_edit(&map, element)?]),
                summary_of("Removed", &map, element),
            )
        }
        DesignEdit::Duplicate { element } => {
            let element = element_of(&map, element)?;
            in_design(
                spliced(&design.text, vec![duplicate_edit(&map, element)?]),
                summary_of("Duplicated", &map, element),
            )
        }
        DesignEdit::Token { name, value } => {
            let tokens = tokens.as_ref().ok_or_else(|| {
                WorkbenchError::InvalidInput("The design's tokens were not read.".into())
            })?;
            token_edit(specification_id, &design, tokens, name, value)?
        }
    };
    write_own_change(
        core,
        &planned.specification_id,
        &planned.relative_path,
        &planned.expected_revision,
        planned.after.as_bytes(),
        OwnChangeRecord {
            kind: OwnChangeKind::OwnChange,
            summary: local_history::bounded_summary(&planned.summary),
            undoes: None,
        },
    )
}

fn refused(refusal: OwnChangeRefusal, detail: &str) -> WorkbenchError {
    WorkbenchError::OwnChangeRefused {
        refusal,
        detail: detail.to_owned(),
    }
}

/// The element `target` names: a start tag of the revision on screen that is not a stand-in.
fn element_of<'m>(
    map: &'m SourceMap<'_>,
    target: &DesignEditElement,
) -> Result<&'m SourceElement, WorkbenchError> {
    if target.stand_in.is_some() {
        return Err(refused(
            OwnChangeRefusal::StandIn,
            &target.offset.to_string(),
        ));
    }
    usize::try_from(target.offset)
        .ok()
        .and_then(|offset| map.element_at(offset))
        .ok_or_else(|| {
            WorkbenchError::InvalidInput(format!(
                "{} is not a start tag of the design on screen.",
                target.offset
            ))
        })
}

/// Replaces the text between `element`'s tags, keeping the whitespace around it.
///
/// `text` is the element's new text as the reader sees it, so the whole text is written anew:
/// character references of the old source other than the ones [`escaped_text`] writes (`&amp;`,
/// `&lt;`, `&gt;`, `&nbsp;`) become the literal characters they stood for.
fn text_edit(
    map: &SourceMap<'_>,
    element: &SourceElement,
    text: &str,
) -> Result<(Splice, String), WorkbenchError> {
    let ElementEnd::EndTag(end_tag) = element.end() else {
        return Err(refused(OwnChangeRefusal::HoldsMoreThanText, element.tag()));
    };
    if !map.holds_only_text(element) {
        return Err(refused(OwnChangeRefusal::HoldsMoreThanText, element.tag()));
    }
    if text.contains('\0') {
        return Err(WorkbenchError::InvalidInput(
            "A text holds no null characters.".into(),
        ));
    }
    let source = map.source();
    let content = element.start_tag().end..end_tag.start;
    let slice = &source[content.clone()];
    let leading = slice.len() - slice.trim_start().len();
    let trailing = slice.len() - slice.trim_end().len();
    let inner = if leading == slice.len() {
        content.end..content.end
    } else {
        content.start + leading..content.end - trailing
    };
    let summary = format!(
        "Text “{}” → “{}”",
        quoted(&text_excerpt_of(map, element)),
        quoted(text)
    );
    Ok((
        Splice {
            range: inner,
            text: escaped_text(text),
        },
        summary,
    ))
}

/// Text as HTML source: `&`, `<` and `>` escaped and U+00A0 as `&nbsp;` (REQ-180.1).
fn escaped_text(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '\u{a0}' => escaped.push_str("&nbsp;"),
            other => escaped.push(other),
        }
    }
    escaped
}

/// Sets `property` in the `style` attribute of every element `targets` names.
fn style_edit(
    map: &SourceMap<'_>,
    targets: &[DesignEditElement],
    property: StyleProperty,
    value: &str,
    tokens: Option<&DesignTokens>,
) -> Result<(Vec<Splice>, String), WorkbenchError> {
    if targets.is_empty() || targets.len() > super::requests::MAXIMUM_PLACES {
        return Err(WorkbenchError::InvalidInput(format!(
            "A style edit names 1 to {} elements.",
            super::requests::MAXIMUM_PLACES
        )));
    }
    let value = checked_value(value, tokens)?;
    let mut offsets = Vec::with_capacity(targets.len());
    let mut splices = Vec::with_capacity(targets.len());
    for target in targets {
        let element = element_of(map, target)?;
        if offsets.contains(&element.offset()) {
            return Err(WorkbenchError::InvalidInput(
                "A style edit names each element once.".into(),
            ));
        }
        offsets.push(element.offset());
        splices.push(style_splice(map, element, property.css_name(), value)?);
    }
    let shown = value
        .strip_prefix("var(")
        .and_then(|rest| rest.strip_suffix(')'))
        .unwrap_or(value);
    let mut summary = format!("{} → {shown}", property.css_name());
    if targets.len() > 1 {
        summary.push_str(&format!(" on {} elements", targets.len()));
    }
    Ok((splices, summary))
}

/// The splice that sets `property: value` in `element`'s `style` attribute: the last declaration
/// of the property is replaced, else one is appended; a missing attribute is added after the tag
/// name, an unquoted one is rewritten quoted.
fn style_splice(
    map: &SourceMap<'_>,
    element: &SourceElement,
    property: &str,
    value: &str,
) -> Result<Splice, WorkbenchError> {
    let source = map.source();
    let Some(attribute) = element.attribute("style") else {
        let value = in_quotes(value, b'"')?;
        return Ok(Splice {
            range: element.name_end()..element.name_end(),
            text: format!(" style=\"{property}: {value}\""),
        });
    };
    let Some(attribute_value) = attribute.value() else {
        let value = in_quotes(value, b'"')?;
        return Ok(Splice {
            range: attribute.name_range(),
            text: format!("style=\"{property}: {value}\""),
        });
    };
    let range = attribute_value.range();
    let raw = &source[range.clone()];
    let declarations = custom_properties::declarations(raw, 0..raw.len());
    let existing = declarations
        .iter()
        .rev()
        .find(|declaration| raw[declaration.name.clone()].eq_ignore_ascii_case(property));
    let quote = match attribute_value.quote() {
        AttributeQuote::Double => Some(b'"'),
        AttributeQuote::Single => Some(b'\''),
        AttributeQuote::Unquoted => None,
    };
    let rewrite = |value: &str| -> String {
        match existing {
            Some(declaration) => {
                let mut rewritten = raw.to_owned();
                rewritten.replace_range(declaration.value.clone(), value);
                rewritten
            }
            None => {
                let head = raw.trim_end();
                let separator = match head.chars().last() {
                    None => "",
                    Some(';') => " ",
                    Some(_) => "; ",
                };
                format!("{head}{separator}{property}: {value}{}", &raw[head.len()..])
            }
        }
    };
    match quote {
        Some(quote) => Ok(Splice {
            range,
            text: rewrite(&in_quotes(value, quote)?),
        }),
        None => {
            // An unquoted value is rewritten in a quote it does not use; the new value is fitted
            // to that quote.
            let quote = b"\"'"
                .iter()
                .copied()
                .find(|quote| !raw.as_bytes().contains(quote))
                .ok_or_else(|| {
                    WorkbenchError::InvalidInput(
                        "The style attribute cannot be quoted around this value.".into(),
                    )
                })?;
            let text = rewrite(&in_quotes(value, quote)?);
            Ok(Splice {
                range,
                text: format!("{0}{text}{0}", char::from(quote)),
            })
        }
    }
}

/// `value` as text inside an attribute delimited by `quote`: `&` escaped, and its quotes turned
/// into the other quote (a font family with spaces, design §25). A value with both quotes cannot
/// be written.
fn in_quotes(value: &str, quote: u8) -> Result<String, WorkbenchError> {
    let has_double = value.contains('"');
    let has_single = value.contains('\'');
    if has_double && has_single {
        return Err(WorkbenchError::InvalidInput(
            "A style value uses one kind of quote.".into(),
        ));
    }
    let value = value.replace('&', "&amp;");
    Ok(match quote {
        b'"' => value.replace('"', "'"),
        _ => value.replace('\'', "\""),
    })
}

/// A Style or Token value as written: at most 200 characters without `;`, `{`, `}`, `<`, `\`,
/// comments, control characters or unbalanced quotes, or exactly `var(--token)` of a token the
/// design declares.
fn checked_value<'v>(
    value: &'v str,
    tokens: Option<&DesignTokens>,
) -> Result<&'v str, WorkbenchError> {
    let value = value.trim();
    let invalid = |reason: &str| WorkbenchError::InvalidInput(format!("The value {reason}."));
    if value.is_empty() {
        return Err(invalid("is empty"));
    }
    if value.chars().count() > MAXIMUM_VALUE_CHARS {
        return Err(invalid("has more than 200 characters"));
    }
    if value.contains([';', '{', '}', '<', '\\']) || value.contains("/*") {
        return Err(invalid("holds ;, {, }, <, \\ or a comment"));
    }
    if value.chars().any(char::is_control) {
        return Err(invalid("holds a control character"));
    }
    let mut open_quote = None;
    for character in value.chars() {
        match (open_quote, character) {
            (None, '"' | '\'') => open_quote = Some(character),
            (Some(quote), character) if character == quote => open_quote = None,
            _ => {}
        }
    }
    if open_quote.is_some() {
        return Err(invalid("has an unclosed quote"));
    }
    if value.contains("var(") {
        let declared = value
            .strip_prefix("var(")
            .and_then(|rest| rest.strip_suffix(')'))
            .filter(|name| name.starts_with("--"))
            .is_some_and(|name| tokens.is_some_and(|tokens| tokens.token(name).is_some()));
        if !declared {
            return Err(invalid("names a token the design does not declare"));
        }
    }
    Ok(value)
}

/// Deletes `element`'s whole range and, when it is alone on its lines, their indentation and
/// line break.
fn remove_edit(map: &SourceMap<'_>, element: &SourceElement) -> Result<Splice, WorkbenchError> {
    let range = whole_range(element)?;
    let source = map.source();
    let range = match alone_on_lines(source, &range) {
        Some(lines) => {
            if lines.end < source.len() {
                // The line break after the element's last line.
                lines.start..lines.end + 1
            } else {
                // The last line of the file: take the line break before it instead.
                let before = source[..lines.start]
                    .strip_suffix('\n')
                    .map(|head| head.strip_suffix('\r').unwrap_or(head).len());
                before.unwrap_or(lines.start)..lines.end
            }
        }
        None => range,
    };
    Ok(Splice {
        range,
        text: String::new(),
    })
}

/// Inserts a copy of `element`'s whole range after it: on its own line with the same
/// indentation when the element is alone on its lines, else right after it.
fn duplicate_edit(map: &SourceMap<'_>, element: &SourceElement) -> Result<Splice, WorkbenchError> {
    let range = whole_range(element)?;
    let source = map.source();
    let copy = &source[range.clone()];
    let text = match alone_on_lines(source, &range) {
        Some(lines) => {
            let indentation = &source[lines.start..range.start];
            // The line break that ends the element's line, or on the last line the one before.
            let crlf = if lines.end < source.len() {
                source[..lines.end].ends_with('\r')
            } else {
                source[..lines.start].ends_with("\r\n")
            };
            let line_break = if crlf { "\r\n" } else { "\n" };
            format!("{line_break}{indentation}{copy}")
        }
        None => copy.to_owned(),
    };
    Ok(Splice {
        range: range.end..range.end,
        text,
    })
}

/// An element's full range for Remove and Duplicate; an unclosed element's range is its start
/// tag alone, which would split its content from it, so it is refused.
fn whole_range(element: &SourceElement) -> Result<Range<usize>, WorkbenchError> {
    if *element.end() == ElementEnd::Unclosed {
        return Err(WorkbenchError::InvalidInput(
            "The element has no end tag in the file; ask the agent.".into(),
        ));
    }
    Ok(element.full_range())
}

/// When `range` is alone on its lines (only spaces and tabs before it on its first line and
/// after it on its last), those lines from the first one's start to the last one's line break
/// (excluded; `\r` included).
fn alone_on_lines(source: &str, range: &Range<usize>) -> Option<Range<usize>> {
    let start = source[..range.start].rfind('\n').map_or(0, |at| at + 1);
    let end = source[range.end..]
        .find('\n')
        .map_or(source.len(), |at| range.end + at);
    let blank = |text: &str| {
        text.chars()
            .all(|character| matches!(character, ' ' | '\t' | '\r'))
    };
    (blank(&source[start..range.start]) && blank(&source[range.end..end])).then_some(start..end)
}

/// "‹verb› ‹tag› “‹text›”" for Remove and Duplicate.
fn summary_of(verb: &str, map: &SourceMap<'_>, element: &SourceElement) -> String {
    let excerpt = text_excerpt_of(map, element);
    if excerpt.is_empty() {
        format!("{verb} {}", element.tag())
    } else {
        format!("{verb} {} “{}”", element.tag(), quoted(&excerpt))
    }
}

/// At most [`SUMMARY_QUOTE_CHARS`] characters of `text`, whitespace collapsed.
fn quoted(text: &str) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= SUMMARY_QUOTE_CHARS {
        return collapsed;
    }
    let mut cut: String = collapsed.chars().take(SUMMARY_QUOTE_CHARS - 1).collect();
    cut.push('…');
    cut
}

/// Plans a new value for the token `name` in the file that declares it.
fn token_edit(
    specification_id: &str,
    design: &custom_properties::ReadDesign,
    tokens: &DesignTokens,
    name: &str,
    value: &str,
) -> Result<PlannedWrite, WorkbenchError> {
    let token = tokens.token(name).ok_or_else(|| {
        WorkbenchError::InvalidInput(format!("The design declares no token {name}."))
    })?;
    let value = checked_value(value, Some(tokens))?;
    let summary = format!("{name} → {value}");
    let splice = Splice {
        range: token.value.clone(),
        text: value.to_owned(),
    };
    let (specification_id, relative_path) = match token.source {
        TokenSource::Design => {
            return Ok(PlannedWrite {
                specification_id: specification_id.to_owned(),
                relative_path: design.path.as_str().to_owned(),
                expected_revision: design.revision.clone(),
                after: spliced(&design.text, vec![splice]),
                summary,
            });
        }
        TokenSource::Specification { relative_path } => (specification_id, relative_path),
        TokenSource::DesignSystem {
            specification_id,
            relative_path,
        } => (specification_id.as_str(), relative_path),
        TokenSource::Outside { project_path } => {
            return Err(refused(OwnChangeRefusal::TokenOutside, project_path));
        }
    };
    let file = token.file.ok_or_else(|| {
        WorkbenchError::InvalidInput("The token's stylesheet was not read.".into())
    })?;
    Ok(PlannedWrite {
        specification_id: specification_id.to_owned(),
        relative_path: relative_path.clone(),
        expected_revision: file.revision.clone(),
        after: spliced(&file.text, vec![splice]),
        summary,
    })
}

impl Workbench {
    /// Applies a direct edit to the design `relative_path` at `expected_revision` and writes it
    /// at once as the person's own change, recorded in local history (REQ-180, D44). Returns the
    /// history entry and the written file's new revision; the change notice names the written
    /// file, which for a Token edit may be a stylesheet.
    ///
    /// A Token edit of the project's design system's `tokens.css` is an own change of the
    /// design-system specification (design §23); a token declared in any other specification is
    /// refused as `TokenOutside`.
    ///
    /// Errors: [`WorkbenchError::OwnChangeRefused`] with `DocumentChanged`, `StandIn`,
    /// `HoldsMoreThanText`, `TokenOutside`, `NotForGuests` or the other refusals of an own
    /// change; `InvalidInput` for a malformed edit; nothing is written on any error.
    pub fn apply_design_edit(
        &self,
        specification_id: &str,
        relative_path: &str,
        expected_revision: &str,
        edit: &DesignEdit,
    ) -> Result<OwnChangeReceipt, WorkbenchError> {
        let design_system = super::system::chosen(&self.core, specification_id)?;
        apply_design_edit(
            &self.core,
            specification_id,
            relative_path,
            expected_revision,
            edit,
            design_system.as_deref(),
        )
    }
}

#[cfg(test)]
#[path = "edit_tests.rs"]
mod tests;
