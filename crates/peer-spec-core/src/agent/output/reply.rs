//! An agent's final Markdown reply (SPEC-026 D1, D15, D16): the answer, with an optional hidden
//! trailer at its very end that suggests replies and, when asked, a discussion title. A
//! malformed trailer is removed and reported, an invalid line of it is dropped and reported, and
//! neither is fatal; only a reply without text fails.
//! The rationale of a derived proposal is read from the answer ([`Reply::rationale`]).

/// The opening of the trailer; the rest of its line must be empty.
pub(in crate::agent) const TRAILER_START: &str = "<!-- peer-spec";
const TRAILER_END: &str = "-->";
/// The longest title the trailer may give, in characters.
const TITLE_LIMIT: usize = 80;
/// The longest suggested reply, in characters.
const REPLY_LIMIT: usize = 120;
/// At most this many suggested replies.
const REPLY_COUNT: usize = 3;
/// How many characters of a dropped line the note shows.
const DROPPED_LINE_SHOWN: usize = 40;

/// An agent's final Markdown reply with its optional trailer removed (D1, D15).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Reply {
    /// The trimmed Markdown the discussion shows; never empty.
    pub answer: String,
    /// The discussion title the trailer gave: one line of at most 80 characters.
    pub title: Option<String>,
    /// Up to three replies the person is likely to send next, one line of at most 120
    /// characters each.
    pub suggested_replies: Vec<String>,
    /// Why a trailer or some of its lines were ignored, recorded in the run's details; the
    /// answer and the valid lines are kept.
    pub trailer_issue: Option<String>,
}

/// Why a final message cannot be an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReplyError {
    /// No text remains once the trailer is removed. The turn fails without an answer; the files
    /// the agent changed are still offered as a change for review (REQ-149.3).
    Empty,
}

impl ReplyError {
    /// The run failure of a reply with this error ([`crate::TurnFailureKind::NoOutput`]);
    /// `changed` says whether the turn's changed files were offered for review, which only then
    /// is said.
    pub(crate) fn failure(self, changed: bool) -> crate::WorkbenchError {
        match self {
            Self::Empty => crate::agent::turn_failure(
                crate::TurnFailureKind::NoOutput,
                if changed {
                    "The agent's reply had no text, so no answer was posted. Files it changed are offered as a change for review."
                } else {
                    "The agent ended without answering."
                },
            ),
        }
    }
}

/// What a trailer's valid lines held, and the invalid lines that were dropped.
#[derive(Default)]
struct Trailer {
    title: Option<String>,
    replies: Vec<String>,
    /// Each dropped line with its reason.
    dropped: Vec<String>,
}

impl Reply {
    /// Splits `text` into the answer and its trailer (grammar in the design's "Reply contract").
    /// A `<!-- peer-spec` comment followed by more text is not a trailer and stays in the answer.
    pub(crate) fn parse(text: &str) -> Result<Self, ReplyError> {
        let (answer, trailer) = match text.rfind(TRAILER_START) {
            Some(start) => {
                let rest = &text[start + TRAILER_START.len()..];
                match rest.find(TRAILER_END) {
                    // Followed by more text: an ordinary comment inside the answer.
                    Some(end) if !rest[end + TRAILER_END.len()..].trim().is_empty() => (text, None),
                    Some(end) => (&text[..start], Some(trailer(&rest[..end]))),
                    None => (
                        &text[..start],
                        Some(Err("the trailer has no closing -->".to_owned())),
                    ),
                }
            }
            None => (text, None),
        };
        let answer = answer.trim();
        if answer.is_empty() {
            return Err(ReplyError::Empty);
        }
        let (fields, trailer_issue) = match trailer {
            None => (Trailer::default(), None),
            Some(Ok(fields)) => {
                let issue = (!fields.dropped.is_empty()).then(|| {
                    format!(
                        "The reply's trailer had lines that were ignored: {}.",
                        fields.dropped.join("; ")
                    )
                });
                (fields, issue)
            }
            Some(Err(issue)) => (
                Trailer::default(),
                Some(format!("The reply's trailer was ignored: {issue}.")),
            ),
        };
        Ok(Self {
            answer: answer.to_owned(),
            title: fields.title,
            suggested_replies: fields.replies,
            trailer_issue,
        })
    }

    /// The one-line rationale of the proposal derived from this turn (D1): the answer's first
    /// line when it is a plain sentence within [`crate::review::RATIONALE_LIMIT`], else the first
    /// paragraph's text without Markdown markers, cut at a word boundary with "…".
    pub(crate) fn rationale(&self) -> String {
        rationale(&self.answer)
    }
}

/// The fields of a trailer's body (the text between its opening and `-->`), or why the whole
/// trailer is ignored: its opening line holds more. A line that is not `key: value`, has an
/// unknown key or an empty or overlong value, gives a second title or a fourth reply is dropped
/// and named in [`Trailer::dropped`]; the valid lines are kept.
fn trailer(body: &str) -> Result<Trailer, String> {
    let Some(lines) = body
        .strip_prefix("\r\n")
        .or_else(|| body.strip_prefix('\n'))
    else {
        return Err("its opening line holds more than <!-- peer-spec".into());
    };
    let mut fields = Trailer::default();
    for line in lines.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let Some((key, value)) = line
            .split_once(':')
            .map(|(key, value)| (key.trim(), value.trim()))
        else {
            fields.ignore(line, "it is not key: value");
            continue;
        };
        if value.is_empty() {
            fields.ignore(line, "it has no value");
            continue;
        }
        match key {
            "title" if fields.title.is_some() => fields.ignore(line, "the title is given twice"),
            "title" if value.chars().count() > TITLE_LIMIT => {
                fields.ignore(line, &format!("longer than {TITLE_LIMIT} characters"));
            }
            "title" => fields.title = Some(value.to_owned()),
            "reply" if fields.replies.len() == REPLY_COUNT => {
                fields.ignore(line, &format!("more than {REPLY_COUNT} replies"));
            }
            "reply" if value.chars().count() > REPLY_LIMIT => {
                fields.ignore(line, &format!("longer than {REPLY_LIMIT} characters"));
            }
            "reply" => fields.replies.push(value.to_owned()),
            _ => fields.ignore(line, "the key is unknown"),
        }
    }
    Ok(fields)
}

impl Trailer {
    /// Records `line` as dropped for `reason`, shortened to keep the note readable.
    fn ignore(&mut self, line: &str, reason: &str) {
        let shown: String = line.chars().take(DROPPED_LINE_SHOWN).collect();
        let ellipsis = if shown.len() < line.len() { "…" } else { "" };
        self.dropped
            .push(format!("\"{shown}{ellipsis}\" ({reason})"));
    }
}

/// See [`Reply::rationale`]. `answer` is trimmed and not empty.
fn rationale(answer: &str) -> String {
    let limit = crate::review::RATIONALE_LIMIT;
    let first = answer.lines().next().unwrap_or_default().trim();
    if plain_sentence(first) && first.len() <= limit {
        return first.to_owned();
    }
    let answer = answer.replace("\r\n", "\n");
    let text = answer
        .split("\n\n")
        .map(paragraph_text)
        .find(|text| !text.is_empty())
        .unwrap_or_else(|| first.to_owned());
    shortened(&text, limit)
}

/// A line that reads as a sentence: not a heading, list item, quote, table row or fence, and
/// ending in `.`, `!` or `?`.
fn plain_sentence(line: &str) -> bool {
    let block = line.starts_with(['#', '>', '|', '-', '*', '+'])
        || line.starts_with("```")
        || line.starts_with("~~~")
        || ordered_item(line);
    !block && line.ends_with(['.', '!', '?'])
}

/// `1. text` or `1) text`.
fn ordered_item(line: &str) -> bool {
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    digits > 0 && line[digits..].starts_with(['.', ')'])
}

/// One paragraph's text on one line, without block markers and emphasis; a code block has none.
fn paragraph_text(paragraph: &str) -> String {
    if paragraph.trim_start().starts_with("```") || paragraph.trim_start().starts_with("~~~") {
        return String::new();
    }
    paragraph
        .lines()
        .map(str::trim)
        .map(|line| {
            let mut line = line.trim_start_matches(['#', '>', '|']).trim_start();
            if let Some(rest) = line
                .strip_prefix("- ")
                .or_else(|| line.strip_prefix("* "))
                .or_else(|| line.strip_prefix("+ "))
            {
                line = rest;
            } else if ordered_item(line) {
                let digits = line.chars().take_while(char::is_ascii_digit).count();
                line = line[digits + 1..].trim_start();
            }
            line.replace("**", "")
                .replace("__", "")
                .replace('`', "")
                .trim_end_matches('|')
                .trim()
                .to_owned()
        })
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// `text` within `limit` bytes, cut at a word boundary with "…" when it is longer.
fn shortened(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.to_owned();
    }
    let mut end = limit.saturating_sub('…'.len_utf8());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let cut = text[..end].rfind(char::is_whitespace).unwrap_or(end);
    format!("{}…", text[..cut].trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(text: &str) -> Reply {
        Reply::parse(text).unwrap()
    }

    /// D15: a complete trailer is removed and read; blank lines inside are allowed.
    #[test]
    fn a_trailer_at_the_end_is_removed_and_read() {
        let reply = parsed(
            "Tightened the retry rules.\n\nMore.\n<!-- peer-spec\ntitle: Retry rules review\n\nreply: Yes, make this change\nreply: Not now\n-->\n",
        );
        assert_eq!(reply.answer, "Tightened the retry rules.\n\nMore.");
        assert_eq!(reply.title.as_deref(), Some("Retry rules review"));
        assert_eq!(
            reply.suggested_replies,
            ["Yes, make this change", "Not now"]
        );
        assert_eq!(reply.trailer_issue, None);
        let windows = parsed("Done.\r\n<!-- peer-spec\r\nreply: Thanks\r\n-->");
        assert_eq!(windows.answer, "Done.");
        assert_eq!(windows.suggested_replies, ["Thanks"]);
        let plain = parsed("  Just an answer.  ");
        assert_eq!(plain.answer, "Just an answer.");
        assert!(plain.title.is_none() && plain.suggested_replies.is_empty());
    }

    /// D15: a trailer with a missing end or text on its opening line is removed whole and
    /// reported; the answer stays.
    #[test]
    fn a_malformed_trailer_is_removed_and_reported() {
        for trailer in [
            "<!-- peer-spec reply: inline\n-->",
            "<!-- peer-spec\nreply: never closed",
        ] {
            let reply = parsed(&format!("The answer.\n{trailer}"));
            assert_eq!(reply.answer, "The answer.", "{trailer}");
            assert!(reply.suggested_replies.is_empty() && reply.title.is_none());
            assert!(
                reply
                    .trailer_issue
                    .as_deref()
                    .is_some_and(|issue| issue.starts_with("The reply's trailer was ignored")),
                "{trailer}"
            );
        }
    }

    /// D15: an invalid line is dropped and named; the valid title and replies are kept.
    #[test]
    fn an_invalid_trailer_line_is_dropped_and_the_valid_lines_are_kept() {
        let long = "x".repeat(121);
        let text = format!(
            "The answer.\n<!-- peer-spec\nmood: happy\ntitle: First\ntitle: Second\nreply: a\nreply:\nreply: {long}\nnot a field\nreply: b\nreply: c\nreply: d\n-->"
        );
        let reply = parsed(&text);
        assert_eq!(reply.answer, "The answer.");
        assert_eq!(reply.title.as_deref(), Some("First"));
        assert_eq!(reply.suggested_replies, ["a", "b", "c"]);
        let issue = reply.trailer_issue.unwrap();
        for dropped in [
            "\"mood: happy\" (the key is unknown)",
            "\"title: Second\" (the title is given twice)",
            "\"reply:\" (it has no value)",
            "(longer than 120 characters)",
            "\"not a field\" (it is not key: value)",
            "\"reply: d\" (more than 3 replies)",
        ] {
            assert!(issue.contains(dropped), "{dropped} not in {issue}");
        }
        let long_title = parsed(&format!(
            "Done.\n<!-- peer-spec\ntitle: {}\n-->",
            "t".repeat(81)
        ));
        assert!(long_title.title.is_none());
        assert!(
            long_title
                .trailer_issue
                .unwrap()
                .contains("(longer than 80 characters)")
        );
    }

    /// A `<!-- peer-spec` comment that is not at the end is part of the answer.
    #[test]
    fn a_trailer_before_more_text_stays_in_the_answer() {
        let text = "Before.\n<!-- peer-spec\nreply: Yes\n-->\nAfter.";
        let reply = parsed(text);
        assert_eq!(reply.answer, text);
        assert!(reply.suggested_replies.is_empty() && reply.trailer_issue.is_none());
    }

    /// D1: a reply with no text besides its trailer is a typed failure.
    #[test]
    fn an_empty_reply_is_a_typed_failure() {
        for text in [
            "",
            "  \n",
            "<!-- peer-spec\nreply: Yes\n-->",
            "\n<!-- peer-spec\n",
        ] {
            assert_eq!(Reply::parse(text), Err(ReplyError::Empty), "{text:?}");
        }
    }

    /// D1: the rationale is the first line when it is a plain sentence, else the first
    /// paragraph's text without markers, shortened at a word boundary.
    #[test]
    fn the_rationale_follows_the_first_line_or_paragraph() {
        assert_eq!(
            parsed("Tightened the retry rules.\n\n- one\n- two").rationale(),
            "Tightened the retry rules."
        );
        assert_eq!(
            parsed("## Findings\n\nThe **retry** rule uses `max`.\nSecond line").rationale(),
            "Findings"
        );
        assert_eq!(
            parsed("- First item\n- Second item\n\nLater.").rationale(),
            "First item Second item"
        );
        assert_eq!(
            parsed("Changed the rules without a full stop").rationale(),
            "Changed the rules without a full stop"
        );
        assert_eq!(
            parsed("```\ncode\n```\n\nAfter the code.").rationale(),
            "After the code."
        );
        let long = format!("{} end", "word ".repeat(20_000));
        let rationale = parsed(&long).rationale();
        assert!(rationale.len() <= crate::review::RATIONALE_LIMIT);
        assert!(
            rationale.ends_with("word…"),
            "{}",
            &rationale[rationale.len() - 10..]
        );
    }
}
