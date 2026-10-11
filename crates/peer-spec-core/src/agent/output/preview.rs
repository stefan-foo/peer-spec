//! Display-only extraction of the top-level answer from an incomplete provider JSON object.
//! Serde owns complete JSON decoding; only the unfinished answer string needs prefix handling.
use super::ANSWER_LIMIT;
use serde::de::IgnoredAny;

/// Returns decoded answer text without requiring the enclosing object or proposal to be complete.
/// Incomplete escapes wait for more input. Malformed prefixes and oversized answers stay private.
/// This does not validate a result and must never be used to publish messages or proposals.
pub(in crate::agent) fn answer(text: &str) -> Option<String> {
    let mut remaining = text.trim_start().strip_prefix('{')?.trim_start();
    loop {
        let mut keys = serde_json::Deserializer::from_str(remaining).into_iter::<String>();
        let key = keys.next()?.ok()?;
        remaining = remaining[keys.byte_offset()..]
            .trim_start()
            .strip_prefix(':')?
            .trim_start();
        if key == "answer" {
            return string_prefix(remaining);
        }

        // Skip whole values, including nested proposal strings, without allocating their contents.
        let mut values = serde_json::Deserializer::from_str(remaining).into_iter::<IgnoredAny>();
        values.next()?.ok()?;
        remaining = remaining[values.byte_offset()..]
            .trim_start()
            .strip_prefix(',')?
            .trim_start();
    }
}

fn string_prefix(text: &str) -> Option<String> {
    let mut remaining = text.strip_prefix('"')?;
    let mut answer = String::new();
    while let Some(character) = remaining.chars().next() {
        match character {
            '"' => return Some(answer),
            '\\' => {
                let bytes = remaining.as_bytes();
                let Some(escape) = bytes.get(1) else {
                    break;
                };
                let length = if *escape == b'u' {
                    let Some(hex) = remaining.get(2..6) else {
                        break;
                    };
                    let code = u16::from_str_radix(hex, 16).ok()?;
                    if (0xD800..=0xDBFF).contains(&code) {
                        12 // A high surrogate is shown only with its complete low surrogate.
                    } else {
                        6
                    }
                } else {
                    2
                };
                let Some(escaped) = remaining.get(..length) else {
                    break;
                };
                let decoded: String = serde_json::from_str(&format!("\"{escaped}\"")).ok()?;
                answer.push_str(&decoded);
                remaining = &remaining[length..];
            }
            character if character < '\u{20}' => return None,
            character => {
                answer.push(character);
                remaining = &remaining[character.len_utf8()..];
            }
        }
        if answer.len() > ANSWER_LIMIT {
            return None;
        }
    }
    Some(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_chunk_boundary_preserves_text_and_waits_for_complete_escapes() {
        let encoded = r#"{"answer":"Café: \"quoted\", C:\\tmp\n\t\b\f\r\/\u00e9 \uD83D\uDE80 🚀","proposal":null}"#;
        let expected = "Café: \"quoted\", C:\\tmp\n\t\u{8}\u{c}\r/é 🚀 🚀";
        let mut previous = String::new();
        for end in (0..=encoded.len()).filter(|end| encoded.is_char_boundary(*end)) {
            if let Some(preview) = answer(&encoded[..end]) {
                assert!(expected.starts_with(&preview), "{end}: {preview:?}");
                assert!(preview.starts_with(&previous), "{end}: preview regressed");
                previous = preview;
            }
        }
        assert_eq!(previous, expected);
        assert_eq!(
            answer(r#"{"answer":"Hello\uD83D\uDE"#),
            Some("Hello".into())
        );
        assert_eq!(answer(r#"{"answer":"Hello\"#), Some("Hello".into()));
    }

    #[test]
    fn extracts_only_top_level_answer_independent_of_field_order() {
        assert_eq!(
            answer(
                r#" { "proposal": {"answer":"private", "edits":[{"after_source":"secret"}]}, "answer": "Visible"#
            ),
            Some("Visible".into())
        );
        assert_eq!(answer(r#"{"proposal":{"answer":"private""#), None);
        assert_eq!(
            answer(r#"{"answer":"Visible","proposal":{"edits":["#),
            Some("Visible".into())
        );
        assert_eq!(answer(r#"{"answer":null,"proposal":null}"#), None);
        assert_eq!(answer(r#"{"answer":"bad\q"#), None);
        assert_eq!(answer(r#"{"answer":"bad\uDE80"#), None);
        assert_eq!(answer(r#"{"answer":"bad\uD83D\u0041"#), None);
        assert_eq!(answer("{\"answer\":\"bad\n"), None);
        assert_eq!(answer(r#"{"answer" "missing colon"}"#), None);
    }

    #[test]
    fn bounds_decoded_answer_even_without_a_closing_quote() {
        let mut encoded = format!("{{\"answer\":\"{}", "a".repeat(ANSWER_LIMIT));
        assert_eq!(answer(&encoded).unwrap().len(), ANSWER_LIMIT);
        encoded.push('é');
        assert_eq!(answer(&encoded), None);
    }
}
