//! The one grammar of heading anchors and slugs (REQ-047.6, F-15).
//!
//! A rendered document carries two kinds of heading anchor, both generated here and nowhere
//! else:
//!
//! - `h-<offset>` names a heading by the UTF-8 byte offset where it starts in the saved source,
//!   written as a canonical decimal number (no leading zeros) of at most
//!   [`MAXIMUM_TEXT_OFFSET`], the largest document;
//! - `md-<slug>` names it by its title. A slug is 1 to [`MAXIMUM_SLUG_SCALARS`] **Unicode scalar
//!   values**, each alphanumeric (`char::is_alphanumeric`: Alphabetic or Numeric), `_` or `-`.
//!
//! Limits count scalar values, not bytes, UTF-16 code units or grapheme clusters, so a slug of
//! emoji-free multi-byte letters, of letters with combining marks and of the largest title is the
//! same length for every consumer. Before this module the core cut slugs at 4,096 bytes, the Swift
//! outline request accepted 4,096 bytes of `CharacterSet.alphanumerics` (which includes combining
//! marks) and the renderer accepted 4,096 code points of `\p{L}\p{N}`; three grammars that
//! disagreed on marks, on ideographic numerals and on the unit.
//!
//! The renderer receives the same grammar through `renderer/protocol.json` (the prefixes, the
//! character class `[\p{Alphabetic}\p{N}_-]`, which is exactly `char::is_alphanumeric` plus the
//! two ASCII symbols, and [`MAXIMUM_SLUG_SCALARS`]); Swift validates through the core
//! (`validate_heading_anchor`). Both receive only anchors this module accepted.
use crate::{
    WorkbenchError,
    renderer_protocol::{
        ANCHOR_OFFSET_PREFIX, ANCHOR_SLUG_PREFIX, MAXIMUM_ANCHOR_SLUG_SCALARS, MAXIMUM_TEXT_OFFSET,
    },
};
use std::collections::HashSet;
use unicode_normalization::UnicodeNormalization;

/// The most scalar values in a slug (after the `md-` prefix).
pub const MAXIMUM_SLUG_SCALARS: usize = MAXIMUM_ANCHOR_SLUG_SCALARS as usize;

/// The slug of a title that has no alphanumeric character at all.
const EMPTY_TITLE_SLUG: &str = "section";

/// A validated heading anchor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HeadingAnchor {
    /// `h-<offset>`: the heading starts at this UTF-8 byte offset of the saved source.
    Offset(u64),
    /// `md-<slug>`: the heading is named by its title's slug.
    Slug(String),
}

impl HeadingAnchor {
    /// Parses and validates an anchor taken from an interface or a link.
    ///
    /// # Errors
    ///
    /// [`WorkbenchError::InvalidInput`] when the value is neither `h-<offset>` nor `md-<slug>`
    /// in the grammar above, or [`WorkbenchError::Limit`] when its slug has more than
    /// [`MAXIMUM_SLUG_SCALARS`] scalar values.
    pub fn parse(value: &str) -> Result<Self, WorkbenchError> {
        if let Some(offset) = value.strip_prefix(ANCHOR_OFFSET_PREFIX) {
            return parse_offset(offset).map(Self::Offset);
        }
        if let Some(slug) = value.strip_prefix(ANCHOR_SLUG_PREFIX) {
            return validate_slug(slug).map(|()| Self::Slug(slug.to_owned()));
        }
        Err(invalid(
            "A heading anchor starts with \"h-\" or \"md-\".".into(),
        ))
    }

    /// The anchor of the heading that starts at `offset` in the saved source.
    pub fn for_offset(offset: u64) -> Self {
        Self::Offset(offset)
    }

    /// The anchor of the slug a title or link fragment produces.
    pub fn for_title(title: &str) -> Self {
        Self::Slug(slug(title))
    }
}

impl std::fmt::Display for HeadingAnchor {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Offset(offset) => write!(formatter, "{ANCHOR_OFFSET_PREFIX}{offset}"),
            Self::Slug(slug) => write!(formatter, "{ANCHOR_SLUG_PREFIX}{slug}"),
        }
    }
}

/// Whether `character` may appear in a slug. The renderer's pattern is this rule.
pub fn is_slug_character(character: char) -> bool {
    character.is_alphanumeric() || character == '_' || character == '-'
}

/// The slug of a heading title: NFC-normalized, lowercased, whitespace runs joined by one `-`,
/// every other non-slug character dropped, cut at [`MAXIMUM_SLUG_SCALARS`] scalar values and
/// never ending in `-`. A title with no slug character yields `section`.
pub fn slug(title: &str) -> String {
    let mut slug = String::new();
    let mut scalars = 0;
    let mut pending_separator = false;
    for character in title.nfc().flat_map(char::to_lowercase) {
        if character.is_whitespace() {
            pending_separator = !slug.is_empty();
            continue;
        }
        if !is_slug_character(character) {
            continue;
        }
        if pending_separator && !slug.ends_with('-') && scalars < MAXIMUM_SLUG_SCALARS {
            slug.push('-');
            scalars += 1;
        }
        pending_separator = false;
        if scalars == MAXIMUM_SLUG_SCALARS {
            break;
        }
        slug.push(character);
        scalars += 1;
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        EMPTY_TITLE_SLUG.into()
    } else {
        slug
    }
}

/// The slug of `title`, made unique among the slugs already in `used` with `-2`, `-3`, ... and
/// recorded there. The suffix replaces the end of a slug that is already at the limit.
pub fn unique_slug(title: &str, used: &mut HashSet<String>) -> String {
    let base = slug(title);
    if used.insert(base.clone()) {
        return base;
    }
    for occurrence in 2_u64.. {
        let suffix = format!("-{occurrence}");
        let kept = MAXIMUM_SLUG_SCALARS.saturating_sub(suffix.len());
        let candidate: String = base.chars().take(kept).chain(suffix.chars()).collect();
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
    unreachable!("a finite document cannot exhaust unique heading suffixes")
}

fn parse_offset(digits: &str) -> Result<u64, WorkbenchError> {
    let canonical = !digits.is_empty()
        && digits.bytes().all(|byte| byte.is_ascii_digit())
        && (digits == "0" || !digits.starts_with('0'));
    // The longest valid offset has as many digits as the document limit, so a longer run is
    // refused before it is parsed.
    let longest = MAXIMUM_TEXT_OFFSET.to_string().len();
    let offset = if canonical && digits.len() <= longest {
        digits
            .parse::<u64>()
            .ok()
            .filter(|offset| *offset <= MAXIMUM_TEXT_OFFSET)
    } else {
        None
    };
    offset.ok_or_else(|| {
        invalid(format!(
            "A heading offset is a decimal number from 0 to {MAXIMUM_TEXT_OFFSET} without leading zeros."
        ))
    })
}

fn validate_slug(slug: &str) -> Result<(), WorkbenchError> {
    if slug.is_empty() {
        return Err(invalid("A heading slug cannot be empty.".into()));
    }
    // Counting stops one past the limit, so a hostile value is not walked to its end.
    if slug.chars().take(MAXIMUM_SLUG_SCALARS + 1).count() > MAXIMUM_SLUG_SCALARS {
        return Err(WorkbenchError::Limit(format!(
            "A heading slug has at most {MAXIMUM_SLUG_SCALARS} Unicode scalar values."
        )));
    }
    if let Some(character) = slug
        .chars()
        .find(|character| !is_slug_character(*character))
    {
        return Err(invalid(format!(
            "A heading slug cannot contain {character:?}."
        )));
    }
    Ok(())
}

fn invalid(message: String) -> WorkbenchError {
    WorkbenchError::InvalidInput(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_lowercase_join_words_and_drop_symbols() {
        assert_eq!(slug("Overview"), "overview");
        assert_eq!(slug("  More   Details! (v2) "), "more-details-v2");
        assert_eq!(
            slug("snake_case and kebab-case"),
            "snake_case-and-kebab-case"
        );
        assert_eq!(slug("!!!"), "section");
        assert_eq!(slug(""), "section");
        assert_eq!(slug("tail-"), "tail");
    }

    #[test]
    fn slugs_normalize_to_nfc_before_filtering() {
        // "e" + U+0301 composes to U+00E9, which is alphabetic; a lone mark would be dropped.
        assert_eq!(slug("Cafe\u{301}"), "caf\u{e9}");
        assert_eq!(slug("Caf\u{e9}"), "caf\u{e9}");
        // U+0301 after a digit has no composed form and is not alphanumeric.
        assert_eq!(slug("1\u{301}2"), "12");
        // Lowercasing U+0130 yields "i" + U+0307; the combining dot is dropped.
        assert_eq!(slug("\u{130}stanbul"), "istanbul");
    }

    #[test]
    fn slugs_keep_every_script_alphanumeric_and_drop_emoji() {
        assert_eq!(slug("日本語 の 見出し"), "日本語-の-見出し");
        assert_eq!(slug("Привет мир"), "привет-мир");
        assert_eq!(slug("Plan 🚀 B"), "plan-b");
        assert_eq!(slug("🚀"), "section");
        assert_eq!(slug("② ٣"), "②-٣");
    }

    #[test]
    fn slug_limit_counts_unicode_scalar_values() {
        // Two-byte, three-byte and four-byte scalars each count once.
        for letter in ['é', '日', '𝒜'] {
            let title: String = std::iter::repeat_n(letter, MAXIMUM_SLUG_SCALARS + 10).collect();
            let result = slug(&title);
            assert_eq!(result.chars().count(), MAXIMUM_SLUG_SCALARS, "{letter}");
            assert!(result.len() > MAXIMUM_SLUG_SCALARS || letter.len_utf8() == 1);
            assert!(
                HeadingAnchor::parse(&format!("md-{result}")).is_ok(),
                "{letter}"
            );
        }
        let exact: String = std::iter::repeat_n('日', MAXIMUM_SLUG_SCALARS).collect();
        assert_eq!(slug(&exact), exact);
    }

    #[test]
    fn a_separator_never_pushes_a_slug_past_the_limit() {
        let words = format!(
            "{} b",
            std::iter::repeat_n('a', MAXIMUM_SLUG_SCALARS).collect::<String>()
        );
        let result = slug(&words);
        assert_eq!(result.chars().count(), MAXIMUM_SLUG_SCALARS);
        assert!(!result.ends_with('-'));
        let almost = format!(
            "{} b",
            std::iter::repeat_n('a', MAXIMUM_SLUG_SCALARS - 1).collect::<String>()
        );
        let result = slug(&almost);
        assert_eq!(result.chars().count(), MAXIMUM_SLUG_SCALARS - 1);
    }

    #[test]
    fn repeated_titles_get_numbered_slugs_within_the_limit() {
        let mut used = HashSet::new();
        assert_eq!(unique_slug("Overview", &mut used), "overview");
        assert_eq!(unique_slug("Overview", &mut used), "overview-2");
        assert_eq!(unique_slug("overview", &mut used), "overview-3");
        let long: String = std::iter::repeat_n('日', MAXIMUM_SLUG_SCALARS + 1).collect();
        let first = unique_slug(&long, &mut used);
        let second = unique_slug(&long, &mut used);
        assert_eq!(first.chars().count(), MAXIMUM_SLUG_SCALARS);
        assert_eq!(second.chars().count(), MAXIMUM_SLUG_SCALARS);
        assert!(second.ends_with("-2"));
        assert_ne!(first, second);
        assert!(HeadingAnchor::parse(&format!("md-{second}")).is_ok());
    }

    #[test]
    fn every_generated_slug_is_a_valid_anchor() {
        for title in [
            "Overview",
            "Cafe\u{301} au lait",
            "日本語",
            "Plan 🚀 B",
            "!!!",
            "\u{130}",
            "e\u{301}\u{302}\u{303}",
            "ก็ ข้อ",
            "अनुच्छेद एक",
        ] {
            let anchor = HeadingAnchor::for_title(title);
            assert_eq!(
                HeadingAnchor::parse(&anchor.to_string()).unwrap(),
                anchor,
                "{title}"
            );
        }
    }

    #[test]
    fn offset_anchors_are_canonical_decimal_within_the_document_limit() {
        for valid in ["h-0", "h-1", "h-2097152", "h-123"] {
            assert!(matches!(
                HeadingAnchor::parse(valid),
                Ok(HeadingAnchor::Offset(_))
            ));
        }
        for invalid in [
            "h-",
            "h-01",
            "h-007",
            "h--1",
            "h-1.5",
            "h-+1",
            "h-1 ",
            "h-２",
            "h-2097153",
            "h-18446744073709551616",
            "h-123456789012345678901",
        ] {
            assert!(HeadingAnchor::parse(invalid).is_err(), "{invalid}");
        }
        assert_eq!(HeadingAnchor::for_offset(42).to_string(), "h-42");
    }

    #[test]
    fn slug_anchors_validate_characters_and_scalar_count() {
        assert_eq!(
            HeadingAnchor::parse("md-caf\u{e9}").unwrap(),
            HeadingAnchor::Slug("caf\u{e9}".into())
        );
        assert_eq!(
            HeadingAnchor::parse("md-日本語-2").unwrap(),
            HeadingAnchor::Slug("日本語-2".into())
        );
        for invalid in [
            "md-",
            "md-has space",
            "md-has.dot",
            "md-slash/inside",
            "md-emoji🚀",
            "md-e\u{301}",
            "md-quote\"",
            "md-<script>",
            "section",
            "",
            "MD-upper",
            "x-md-slug",
        ] {
            assert!(HeadingAnchor::parse(invalid).is_err(), "{invalid:?}");
        }
        let at_limit = format!("md-{}", "é".repeat(MAXIMUM_SLUG_SCALARS));
        assert!(HeadingAnchor::parse(&at_limit).is_ok());
        let over = format!("md-{}", "é".repeat(MAXIMUM_SLUG_SCALARS + 1));
        assert!(matches!(
            HeadingAnchor::parse(&over),
            Err(WorkbenchError::Limit(_))
        ));
        // 4,096 bytes of two-byte letters is 2,048 scalars: valid, though the old byte limit
        // would have cut it, and 4,097 four-byte scalars exceed the limit though they are
        // 16 KiB.
        assert!(HeadingAnchor::parse(&format!("md-{}", "é".repeat(2_048))).is_ok());
        assert!(
            HeadingAnchor::parse(&format!("md-{}", "𝒜".repeat(MAXIMUM_SLUG_SCALARS + 1))).is_err()
        );
    }

    #[test]
    fn display_round_trips_through_parse() {
        for anchor in ["h-0", "h-77", "md-overview", "md-caf\u{e9}-2"] {
            assert_eq!(HeadingAnchor::parse(anchor).unwrap().to_string(), anchor);
        }
    }
}
