//! Ordinary agent answers. App metadata is supplied separately through a typed tool.

/// The answer plus optional app hints frozen at publication.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Reply {
    pub answer: String,
    pub title: Option<String>,
    pub suggested_replies: Vec<String>,
}

/// Why a final message cannot be an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReplyError {
    /// The reply has no text. The turn fails without an answer; the files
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

impl Reply {
    /// Preserves all answer content; no comments or structured metadata are parsed.
    pub(crate) fn parse(text: &str) -> Result<Self, ReplyError> {
        let answer = text.trim();
        if answer.is_empty() {
            return Err(ReplyError::Empty);
        }
        Ok(Self {
            answer: answer.to_owned(),
            title: None,
            suggested_replies: Vec::new(),
        })
    }
    pub(crate) fn rationale(&self) -> String {
        rationale(&self.answer)
    }
}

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
    #[test]
    fn ordinary_answers_and_comments_are_preserved() {
        for text in [
            "Plain text",
            "# Heading\nBody",
            "Answer.\n<!-- peer-spec\ntitle: literal comment\n-->",
            "Café <",
        ] {
            let reply = parsed(text);
            assert_eq!(reply.answer, text);
            assert!(reply.title.is_none() && reply.suggested_replies.is_empty());
        }
        for text in ["", " \n"] {
            assert_eq!(Reply::parse(text), Err(ReplyError::Empty));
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
