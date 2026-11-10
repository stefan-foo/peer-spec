//! Display-only streaming text. No reply metadata is embedded in or removed from answers.

/// Trims unfinished trailing whitespace without interpreting the content.
pub(crate) fn text(text: &str) -> &str {
    text.trim_end()
}

#[cfg(test)]
mod tests {
    #[test]
    fn comments_and_partial_markup_stay() {
        for text in ["Café <", "Answer\n<!-- peer-spec\ntitle: literal\n-->"] {
            assert_eq!(super::text(text), text);
        }
    }
}
