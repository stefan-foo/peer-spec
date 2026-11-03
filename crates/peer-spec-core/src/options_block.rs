//! Options blocks in agent answers (SPEC-034 D10).
//!
//! An agent offers the person a choice by writing one fenced code block of the language
//! [`LANGUAGE`] in its answer. The block holds one JSON object in either of two forms:
//!
//! - **Cards**: 2 to 4 options, each a title with an optional line of text (`description`) and an
//!   optional preview (a small HTML fragment the renderer shows in a sandboxed frame without
//!   scripts). Only `options` and each `title` are required; `multiple: true` lets the person
//!   choose several (one by default).
//!
//!   ```json
//!   {"question": "Which send button?", "options": [
//!     {"title": "Solid", "description": "Filled with the accent colour.", "preview": "<button>Send</button>"},
//!     {"title": "Outline"}]}
//!   ```
//!
//! - **Page**: a larger set the agent wrote as an HTML page of the specification; the card opens
//!   it in the design view. Only `page` is required; the title defaults to the file name.
//!
//!   ```json
//!   {"page": "proposals/buttons.html", "title": "Eight button styles"}
//!   ```
//!
//! This module owns the grammar, its bounds and the typed reasons a block is refused, the markup
//! that presents a valid block (the discussion message renderer in `reader` calls it; an invalid
//! block stays a visible code block that says why) and the message a choice posts
//! (`agent::submission`). Only the first options block of a message is presented. In a design
//! discussion the cards carry the design context their previews show in
//! (`design::option_previews`, SPEC-035 T13). It depends on `spec_path` and `files` (the page
//! path), `spec_references` (whether the page exists) and `renderer_protocol` (the attributes and
//! limits the renderer checks again).
use crate::design::option_previews::OptionPreviewContext;
use crate::domain::{DocumentKind, WorkbenchError};
use crate::reader::{MESSAGE_MARKDOWN, escape};
use crate::renderer_protocol::{
    DOCUMENT_ATTRIBUTE, MAXIMUM_OPTION_PREVIEW_BYTES, MAXIMUM_OPTIONS, OPTION_ATTRIBUTE,
    OPTION_CONTEXT_ATTRIBUTE, OPTION_PREVIEW_ATTRIBUTE, OPTIONS_ATTRIBUTE,
};
use crate::spec_path::SpecPath;
use crate::spec_references::{MessageReferences, Resolution, SpecReferenceTarget};
use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag, TagEnd};
use serde::Deserialize;
use std::fmt;

/// The info string (first word) of a fenced code block that holds an options block.
pub(crate) const LANGUAGE: &str = "peer-spec-options";
/// Fewest options of a cards block.
const MINIMUM_OPTIONS: usize = 2;
/// Longest question, in characters.
const MAXIMUM_QUESTION_CHARACTERS: usize = 200;
/// Longest option or page title, in characters.
const MAXIMUM_TITLE_CHARACTERS: usize = 60;
/// Longest option or page description (one line), in characters.
const MAXIMUM_DESCRIPTION_CHARACTERS: usize = 160;

/// A valid options block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum OptionsBlock {
    /// Options the person chooses from in the transcript.
    Cards {
        question: Option<String>,
        /// Whether the person may choose several.
        multiple: bool,
        options: Vec<OptionCard>,
    },
    /// An HTML page of the specification that holds a larger set.
    Page {
        question: Option<String>,
        page: OptionsPage,
    },
}

/// One option of a cards block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OptionCard {
    pub title: String,
    /// One line.
    pub description: Option<String>,
    /// An HTML fragment; untrusted agent output that only a sandboxed frame without scripts shows.
    pub preview: Option<String>,
}

/// The page of a page block: a design document of the specification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OptionsPage {
    pub path: SpecPath,
    /// The agent's title, else the file name.
    pub title: String,
    /// One line.
    pub description: Option<String>,
}

/// Why a fenced options block is not presented; it then stays a code block that says why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum OptionsBlockError {
    /// Not one JSON object of the block's fields (serde's reason).
    Malformed(String),
    /// Neither or both of `options` and `page`, or a field of the other form.
    Form,
    /// A cards block with fewer than 2 or more than 4 options.
    OptionCount(usize),
    /// A text field is empty or only white space; `option` is its 1-based option.
    Blank {
        field: &'static str,
        option: Option<usize>,
    },
    /// A text field is longer than its limit (characters, or bytes for a preview).
    TooLong {
        field: &'static str,
        option: Option<usize>,
        limit: usize,
    },
    /// A one-line field holds a line break.
    LineBreak {
        field: &'static str,
        option: Option<usize>,
    },
    /// The page is not a relative path inside the specification.
    PagePath,
    /// The page is not an HTML file.
    PageKind,
    /// A later options block of a message that already has one.
    NotFirst,
}

impl fmt::Display for OptionsBlockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let place = |option: &Option<usize>| {
            option.map_or_else(String::new, |option| format!(" of option {option}"))
        };
        match self {
            Self::Malformed(reason) => write!(f, "the block is not valid options JSON ({reason})"),
            Self::Form => f.write_str("the block needs either options or a page, not both"),
            Self::OptionCount(count) => write!(
                f,
                "the block has {count} options; it needs {MINIMUM_OPTIONS} to {MAXIMUM_OPTIONS}"
            ),
            Self::Blank { field, option } => write!(f, "the {field}{} is empty", place(option)),
            Self::TooLong {
                field,
                option,
                limit,
            } => write!(f, "the {field}{} is longer than {limit}", place(option)),
            Self::LineBreak { field, option } => {
                write!(f, "the {field}{} is more than one line", place(option))
            }
            Self::PagePath => f.write_str("the page is not a relative path in the specification"),
            Self::PageKind => f.write_str("the page is not an HTML file"),
            Self::NotFirst => f.write_str("a message shows only its first options block"),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBlock {
    question: Option<String>,
    multiple: Option<bool>,
    options: Option<Vec<RawOption>>,
    page: Option<String>,
    title: Option<String>,
    description: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOption {
    title: String,
    description: Option<String>,
    preview: Option<String>,
}

/// Whether a fenced code block's info string names an options block.
pub(crate) fn names_block(info: &str) -> bool {
    info.split_whitespace().next() == Some(LANGUAGE)
}

/// Parses and checks the JSON `source` of one options block.
pub(crate) fn parse(source: &str) -> Result<OptionsBlock, OptionsBlockError> {
    let raw: RawBlock = serde_json::from_str(source)
        .map_err(|error| OptionsBlockError::Malformed(error.to_string()))?;
    let question = raw
        .question
        .as_deref()
        .map(|question| line("question", None, question, MAXIMUM_QUESTION_CHARACTERS))
        .transpose()?;
    match (raw.options, raw.page) {
        (Some(options), None) if raw.title.is_none() && raw.description.is_none() => {
            if !(MINIMUM_OPTIONS..=MAXIMUM_OPTIONS as usize).contains(&options.len()) {
                return Err(OptionsBlockError::OptionCount(options.len()));
            }
            let options = options
                .into_iter()
                .enumerate()
                .map(|(index, option)| card(index + 1, option))
                .collect::<Result<_, _>>()?;
            Ok(OptionsBlock::Cards {
                question,
                multiple: raw.multiple.unwrap_or(false),
                options,
            })
        }
        (None, Some(page)) if raw.multiple.is_none() => {
            let path = page_path(&page)?;
            let title = match raw.title.as_deref() {
                Some(title) => line("title", None, title, MAXIMUM_TITLE_CHARACTERS)?,
                None => path.file_name().to_owned(),
            };
            let description = raw
                .description
                .as_deref()
                .map(|text| line("description", None, text, MAXIMUM_DESCRIPTION_CHARACTERS))
                .transpose()?;
            Ok(OptionsBlock::Page {
                question,
                page: OptionsPage {
                    path,
                    title,
                    description,
                },
            })
        }
        _ => Err(OptionsBlockError::Form),
    }
}

fn card(option: usize, raw: RawOption) -> Result<OptionCard, OptionsBlockError> {
    let preview = raw
        .preview
        .map(|preview| {
            if preview.trim().is_empty() {
                Err(OptionsBlockError::Blank {
                    field: "preview",
                    option: Some(option),
                })
            } else if preview.len() > MAXIMUM_OPTION_PREVIEW_BYTES as usize {
                Err(OptionsBlockError::TooLong {
                    field: "preview",
                    option: Some(option),
                    limit: MAXIMUM_OPTION_PREVIEW_BYTES as usize,
                })
            } else {
                Ok(preview)
            }
        })
        .transpose()?;
    Ok(OptionCard {
        title: line("title", Some(option), &raw.title, MAXIMUM_TITLE_CHARACTERS)?,
        description: raw
            .description
            .as_deref()
            .map(|text| {
                line(
                    "description",
                    Some(option),
                    text,
                    MAXIMUM_DESCRIPTION_CHARACTERS,
                )
            })
            .transpose()?,
        preview,
    })
}

/// A one-line text field, trimmed: not blank, without a line break and at most `limit` characters.
fn line(
    field: &'static str,
    option: Option<usize>,
    value: &str,
    limit: usize,
) -> Result<String, OptionsBlockError> {
    let value = value.trim();
    if value.is_empty() {
        return Err(OptionsBlockError::Blank { field, option });
    }
    if value.contains(['\n', '\r']) {
        return Err(OptionsBlockError::LineBreak { field, option });
    }
    if value.chars().count() > limit {
        return Err(OptionsBlockError::TooLong {
            field,
            option,
            limit,
        });
    }
    Ok(value.to_owned())
}

/// The specification path of a page: relative, without a scheme, query or fragment, and HTML.
fn page_path(value: &str) -> Result<SpecPath, OptionsBlockError> {
    if value.contains([':', '#', '?']) {
        return Err(OptionsBlockError::PagePath);
    }
    let path = SpecPath::parse(value).map_err(|_| OptionsBlockError::PagePath)?;
    if crate::files::kind(path.as_str()) != DocumentKind::Design {
        return Err(OptionsBlockError::PageKind);
    }
    Ok(path)
}

/// The first options block of a message body as the transcript presents it: the first fenced
/// block of [`LANGUAGE`] outside block quotes. `None` when the body has none.
pub(crate) fn first_in(body: &str) -> Option<Result<OptionsBlock, OptionsBlockError>> {
    let mut quoted = 0usize;
    let mut source: Option<String> = None;
    for event in Parser::new_ext(body, MESSAGE_MARKDOWN) {
        match event {
            Event::Start(Tag::BlockQuote(_)) => quoted += 1,
            Event::End(TagEnd::BlockQuote(_)) => quoted = quoted.saturating_sub(1),
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info)))
                if quoted == 0 && names_block(&info) =>
            {
                source = Some(String::new());
            }
            Event::Text(text) => {
                if let Some(source) = source.as_mut() {
                    source.push_str(&text);
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some(source) = source.take() {
                    return Some(parse(&source));
                }
            }
            _ => {}
        }
    }
    // An unclosed fence runs to the end of the message.
    source.map(|source| parse(&source))
}

/// The markup of an options block's `source` in a discussion message: the block's cards or page
/// card when it is valid and `first` (the message's first options block), otherwise the code
/// block itself with the reason in its tooltip. `chosen` holds the 0-based options the person
/// chose from this message, when they did.
///
/// A cards block is `<div class="peer-options" data-ps-options="single|multiple">` (with
/// `is-answered` once chosen) holding an optional `p.peer-options-question` and
/// `div.peer-options-cards` of `div.peer-option[data-ps-option="<index>"]` (with `is-chosen`), each
/// with `strong.peer-option-title`, `span.peer-option-description` when it has one and, for a preview, its HTML as
/// standard padded base64 in `data-ps-option-preview`, which keeps it inert text until the
/// renderer puts it in a sandboxed frame. With `previews`, the design context of a design
/// discussion, a cards block that has a preview also carries it in `data-ps-option-context`.
/// A page block is a `div.peer-options.is-page` holding a document link
/// (`a.peer-options-page[data-ps-doc]`) when the page exists, else a `span.peer-options-page`
/// marked `is-missing` or `is-unreadable` with a tooltip.
pub(crate) fn markup(
    source: &str,
    first: bool,
    references: &MessageReferences,
    chosen: Option<&[u32]>,
    previews: Option<&OptionPreviewContext>,
) -> String {
    let block = if first {
        parse(source)
    } else {
        Err(OptionsBlockError::NotFirst)
    };
    match block {
        Ok(block) => block.markup(references, chosen, previews),
        Err(error) => format!(
            "<div class=\"peer-options-invalid\" title=\"{}\"><pre><code class=\"language-{LANGUAGE}\">{}</code></pre></div>",
            escape(&format!("Options not shown: {error}.")),
            escape(source)
        ),
    }
}

/// What choosing from a cards block posts: the chosen options in ascending order and the
/// person's message that names them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OptionsChoice {
    pub chosen: Vec<u32>,
    pub text: String,
}

impl OptionsBlock {
    fn markup(
        &self,
        references: &MessageReferences,
        chosen: Option<&[u32]>,
        previews: Option<&OptionPreviewContext>,
    ) -> String {
        let question = |question: &Option<String>| {
            question.as_deref().map_or_else(String::new, |question| {
                format!(
                    "<p class=\"peer-options-question\">{}</p>",
                    escape(question)
                )
            })
        };
        let words = |title: &str, description: &Option<String>| {
            let description = description.as_deref().map_or_else(String::new, |text| {
                format!(
                    "<span class=\"peer-option-description\">{}</span>",
                    escape(text)
                )
            });
            format!(
                "<strong class=\"peer-option-title\">{}</strong>{description}",
                escape(title)
            )
        };
        match self {
            Self::Cards {
                question: asked,
                multiple,
                options,
            } => {
                let cards: String = options
                    .iter()
                    .enumerate()
                    .map(|(index, option)| {
                        let is_chosen = chosen.is_some_and(|chosen| {
                            u32::try_from(index).is_ok_and(|index| chosen.contains(&index))
                        });
                        let preview = option.preview.as_deref().map_or_else(String::new, |html| {
                            format!(
                                " {OPTION_PREVIEW_ATTRIBUTE}=\"{}\"",
                                crate::base64::encode(html.as_bytes(), crate::base64::STANDARD, true)
                            )
                        });
                        format!(
                            "<div class=\"peer-option{}\" {OPTION_ATTRIBUTE}=\"{index}\"{preview}>{}</div>",
                            if is_chosen { " is-chosen" } else { "" },
                            words(&option.title, &option.description)
                        )
                    })
                    .collect();
                let context = previews
                    .filter(|_| options.iter().any(|option| option.preview.is_some()))
                    .map_or_else(String::new, |context| {
                        format!(" {OPTION_CONTEXT_ATTRIBUTE}=\"{}\"", context.encoded())
                    });
                format!(
                    "<div class=\"peer-options{}\" {OPTIONS_ATTRIBUTE}=\"{}\"{context}>{}<div class=\"peer-options-cards\">{cards}</div></div>",
                    if chosen.is_some() { " is-answered" } else { "" },
                    if *multiple { "multiple" } else { "single" },
                    question(asked)
                )
            }
            Self::Page {
                question: asked,
                page,
            } => {
                let path = page.path.as_str();
                let card = match references.resolve(&SpecReferenceTarget::File(page.path.clone())) {
                    Resolution::Found { .. } => format!(
                        "<a class=\"peer-options-page\" {DOCUMENT_ATTRIBUTE}=\"{}\" title=\"{}\">{}</a>",
                        escape(path),
                        escape(&format!("Open {path} in the design view")),
                        words(&page.title, &page.description)
                    ),
                    Resolution::Missing => format!(
                        "<span class=\"peer-options-page is-missing\" title=\"{}\">{}</span>",
                        escape(&format!("{path} is not in the specification yet")),
                        words(&page.title, &page.description)
                    ),
                    Resolution::Unreadable(reason) => format!(
                        "<span class=\"peer-options-page is-unreadable\" title=\"{}\">{}</span>",
                        escape(&format!("Couldn’t check this page: {reason}")),
                        words(&page.title, &page.description)
                    ),
                };
                format!(
                    "<div class=\"peer-options is-page\">{}{card}</div>",
                    question(asked)
                )
            }
        }
    }

    /// The person's message for choosing the 0-based options `chosen` of this cards block: one
    /// option as `Option 2 — Outline`, several as a list of those lines in ascending order. An
    /// option with a preview is followed by its HTML in a fenced `html` block (inside its list
    /// item for several), so the agent applies exactly what the person chose (SPEC-035 T13).
    ///
    /// Errors: `InvalidInput` for a page block, no option, an option named twice or out of range,
    /// or several options of a single-choice block.
    pub(crate) fn choose(&self, chosen: &[u32]) -> Result<OptionsChoice, WorkbenchError> {
        let Self::Cards {
            multiple, options, ..
        } = self
        else {
            return Err(WorkbenchError::InvalidInput(
                "This answer links a page of options; open it to choose.".into(),
            ));
        };
        let mut sorted = chosen.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        if sorted.is_empty() || sorted.len() != chosen.len() {
            return Err(WorkbenchError::InvalidInput(
                "Choose each option at most once, and at least one.".into(),
            ));
        }
        if sorted.len() > 1 && !multiple {
            return Err(WorkbenchError::InvalidInput(
                "This answer asks for one option.".into(),
            ));
        }
        let picked = sorted
            .iter()
            .map(|index| {
                options
                    .get(*index as usize)
                    .map(|option| {
                        (
                            format!("Option {} — {}", index + 1, option.title),
                            option.preview.as_deref().map(fenced_html),
                        )
                    })
                    .ok_or_else(|| {
                        WorkbenchError::InvalidInput("This answer has no such option.".into())
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let text = if let [(line, preview)] = picked.as_slice() {
            match preview {
                Some(preview) => format!("{line}\n\n{preview}"),
                None => line.clone(),
            }
        } else {
            picked
                .iter()
                .map(|(line, preview)| match preview {
                    Some(preview) => format!("- {line}\n\n{}", indented(preview, "  ")),
                    None => format!("- {line}"),
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        Ok(OptionsChoice {
            chosen: sorted,
            text,
        })
    }
}

/// `html` as a fenced `html` code block whose fence is longer than any run of backticks in it.
fn fenced_html(html: &str) -> String {
    let longest = html
        .split(|character| character != '`')
        .map(str::len)
        .max()
        .unwrap_or(0);
    let fence = "`".repeat((longest + 1).max(3));
    format!(
        "{fence}html\n{}\n{fence}",
        html.trim_end_matches(['\n', '\r'])
    )
}

/// `text` with each nonempty line indented by `indent`.
fn indented(text: &str, indent: &str) -> String {
    text.lines()
        .map(|line| {
            if line.is_empty() {
                String::new()
            } else {
                format!("{indent}{line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
#[path = "options_block_tests.rs"]
mod tests;
