//! Display-only preview of a streaming reply (SPEC-026 D13, D15): the streamed Markdown without
//! the hidden trailer, complete or still arriving. This never validates or publishes a result.
use super::reply::TRAILER_START;

/// `text` without a trailing `<!-- peer-spec` trailer, complete or partial, including an
/// unfinished `<!-- peer-spec` opening at its very end, so the trailer never shows while it
/// streams. A trailer followed by more text is part of the answer and stays.
pub(crate) fn without_trailer(text: &str) -> &str {
    if let Some(start) = text.rfind(TRAILER_START) {
        let rest = &text[start + TRAILER_START.len()..];
        let followed = rest
            .find("-->")
            .is_some_and(|end| !rest[end + 3..].trim().is_empty());
        if !followed {
            return text[..start].trim_end();
        }
        return text;
    }
    let partial = (1..TRAILER_START.len())
        .rev()
        .find(|length| text.ends_with(&TRAILER_START[..*length]))
        .unwrap_or(0);
    text[..text.len() - partial].trim_end()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// REQ-155.1: every streamed prefix of an answer with a trailer previews as the answer only.
    #[test]
    fn every_prefix_hides_the_trailer() {
        let answer = "## Findings\n\n- one\n- two";
        let full = format!("{answer}\n<!-- peer-spec\nreply: Yes, make this change\n-->\n");
        for end in (answer.len()..=full.len()).filter(|end| full.is_char_boundary(*end)) {
            assert_eq!(without_trailer(&full[..end]), answer, "{end}");
        }
        assert_eq!(without_trailer("Plain text"), "Plain text");
        assert_eq!(without_trailer("a < b"), "a < b");
    }

    #[test]
    fn a_comment_followed_by_text_stays() {
        let text = "Before\n<!-- peer-spec\nreply: Yes\n-->\nAfter";
        assert_eq!(without_trailer(text), text);
    }
}
