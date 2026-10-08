//! Canonical forms and 64-bit boundaries of the wire scalars.
use super::*;

#[test]
fn sequences_accept_only_canonical_decimal_u64() {
    assert_eq!(Sequence::parse("0"), Ok(Sequence(0)));
    assert_eq!(Sequence::parse("1042"), Ok(Sequence(1042)));
    assert_eq!(
        Sequence::parse("18446744073709551615"),
        Ok(Sequence(u64::MAX))
    );
    for refused in [
        "",
        "00",
        "01",
        "-1",
        "+1",
        "-0",
        "1.0",
        "1e3",
        " 1",
        "1 ",
        "0x10",
        "18446744073709551616",
        "99999999999999999999",
        "100000000000000000000",
        "١",
    ] {
        assert_eq!(
            Sequence::parse(refused),
            Err(ScalarError::Sequence),
            "{refused:?}"
        );
    }
}

#[test]
fn sequences_round_trip_as_strings_and_refuse_json_numbers() {
    let max = Sequence(u64::MAX);
    assert_eq!(
        serde_json::to_string(&max).unwrap(),
        "\"18446744073709551615\""
    );
    assert_eq!(
        serde_json::from_str::<Sequence>("\"18446744073709551615\"").unwrap(),
        max
    );
    assert!(serde_json::from_str::<Sequence>("7").is_err());
    assert!(serde_json::from_str::<Sequence>("\"18446744073709551616\"").is_err());
}

#[test]
fn uuids_accept_only_canonical_lowercase_hyphenated_form() {
    let canonical = "0f8fad5b-d9cb-469f-a165-70867728950e";
    let parsed = WireUuid::parse(canonical).unwrap();
    assert_eq!(parsed.to_string(), canonical);
    assert_eq!(
        serde_json::to_string(&parsed).unwrap(),
        format!("\"{canonical}\"")
    );
    for refused in [
        "0F8FAD5B-D9CB-469F-A165-70867728950E",
        "0f8fad5bd9cb469fa16570867728950e",
        "{0f8fad5b-d9cb-469f-a165-70867728950e}",
        "urn:uuid:0f8fad5b-d9cb-469f-a165-70867728950e",
        "0f8fad5b-d9cb-469f-a165-70867728950",
        "0f8fad5b-d9cb-469f-a165-70867728950e0",
        "0f8fad5b+d9cb-469f-a165-70867728950e",
        "0f8fad5b-d9cb-469f-a165-70867728950g",
        "",
    ] {
        assert_eq!(
            WireUuid::parse(refused),
            Err(ScalarError::Uuid),
            "{refused:?}"
        );
    }
}

#[test]
fn digests_accept_only_64_lowercase_hex_digits() {
    let text = "00ff10a0b1c2d3e4f5061728394a5b6c7d8e9fa0b1c2d3e4f5061728394a5b6c";
    let digest = Sha256Digest::parse(text).unwrap();
    assert_eq!(digest.0[0], 0x00);
    assert_eq!(digest.0[1], 0xff);
    assert_eq!(digest.0[31], 0x6c);
    assert_eq!(digest.to_string(), text);
    assert_eq!(Sha256Digest::ZERO.to_string(), "0".repeat(64));
    for refused in [
        text.to_uppercase(),
        text[..63].to_owned(),
        format!("{text}0"),
        format!("sha256:{}", &text[7..]),
        format!("{}g", &text[..63]),
        String::new(),
    ] {
        assert_eq!(
            Sha256Digest::parse(&refused),
            Err(ScalarError::Digest),
            "{refused:?}"
        );
    }
}

#[test]
fn text_bounds_count_utf8_bytes_at_the_exact_limit() {
    assert!(Text::<4>::new("abcd").is_ok());
    assert_eq!(
        Text::<4>::new("abcde"),
        Err(ScalarError::TextTooLong { limit: 4 })
    );
    // Two characters, four bytes: at the limit. Three characters, five bytes: over it.
    assert!(Text::<4>::new("éé").is_ok());
    assert!(Text::<4>::new("éé!").is_err());
    assert!(serde_json::from_str::<Text<4>>("\"\\u00e9\\u00e9!\"").is_err());
    assert!(serde_json::from_str::<Text<4>>("\"\\u00e9\\u00e9\"").is_ok());
}
