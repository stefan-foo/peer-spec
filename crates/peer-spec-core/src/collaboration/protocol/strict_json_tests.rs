//! Strict control JSON: every malformed input class of protocol §8 that is not frame-specific.
use super::*;
use serde_json::json;

fn decode_value(text: &[u8]) -> Result<Value, DecodeError> {
    decode(text)
}

#[test]
fn accepts_one_object_with_surrounding_whitespace() {
    assert_eq!(
        decode_value(b" \r\n\t{\"a\": [1, \"x\", true, null, {}]} \n").unwrap(),
        json!({"a": [1, "x", true, null, {}]})
    );
}

#[test]
fn refuses_invalid_utf8_and_lone_surrogates() {
    assert_eq!(
        decode_value(b"{\"a\":\"\xff\"}"),
        Err(DecodeError::InvalidUtf8)
    );
    assert_eq!(
        decode_value(b"{\"a\":\"\xc3\"}"),
        Err(DecodeError::InvalidUtf8)
    );
    assert_eq!(decode_value(br#"{"a":"\ud800"}"#), Err(DecodeError::Syntax));
}

#[test]
fn refuses_duplicate_keys_at_every_depth_and_after_unescaping() {
    for payload in [
        r#"{"a":1,"a":1}"#,
        "{\"a\":1,\"\\u0061\":2}",
        r#"{"x":{"b":true,"b":false}}"#,
        r#"{"x":[{"c":null,"c":null}]}"#,
    ] {
        assert_eq!(
            decode_value(payload.as_bytes()),
            Err(DecodeError::DuplicateKey),
            "{payload}"
        );
    }
    // Keys that differ only after a case or normalization change are distinct keys.
    assert!(decode_value(r#"{"a":1,"A":2,"é":3,"é":4}"#.as_bytes()).is_ok());
}

#[test]
fn bounds_nesting_at_the_exact_depth() {
    let nested = |depth: usize| {
        // The object is depth 1; each array adds one.
        format!(
            "{{\"a\":{}{}}}",
            "[".repeat(depth - 1),
            "]".repeat(depth - 1)
        )
    };
    assert!(decode_value(nested(MAX_JSON_DEPTH).as_bytes()).is_ok());
    assert_eq!(
        decode_value(nested(MAX_JSON_DEPTH + 1).as_bytes()),
        Err(DecodeError::TooDeep)
    );
    // Far beyond serde_json's own recursion limit still fails typed, without deep recursion.
    assert_eq!(
        decode_value(nested(100_000).as_bytes()),
        Err(DecodeError::TooDeep)
    );
}

#[test]
fn accepts_only_non_negative_integers_exact_in_every_peer() {
    assert!(decode_value(b"{\"n\":0}").is_ok());
    assert!(decode_value(b"{\"n\":9007199254740991}").is_ok());
    for payload in [
        "{\"n\":9007199254740992}",
        "{\"n\":18446744073709551615}",
        "{\"n\":18446744073709551616}",
        "{\"n\":-1}",
        "{\"n\":-0}",
        "{\"n\":1.0}",
        "{\"n\":1e3}",
        "{\"n\":0.5}",
    ] {
        assert_eq!(
            decode_value(payload.as_bytes()),
            Err(DecodeError::NumberOutOfRange),
            "{payload}"
        );
    }
    // Non-finite values do not exist in JSON; an overflowing float is refused by the parser.
    for payload in ["{\"n\":1e400}", "{\"n\":NaN}", "{\"n\":Infinity}"] {
        assert_eq!(
            decode_value(payload.as_bytes()),
            Err(DecodeError::Syntax),
            "{payload}"
        );
    }
}

#[test]
fn refuses_truncated_trailing_and_non_object_payloads() {
    for payload in [
        "",
        "{",
        "{\"a\":",
        "{\"a\":1",
        "{\"a\":1}x",
        "{\"a\":1}{}",
        "\u{feff}{}",
    ] {
        assert_eq!(
            decode_value(payload.as_bytes()),
            Err(DecodeError::Syntax),
            "{payload:?}"
        );
    }
    for payload in ["[]", "1", "\"x\"", "null"] {
        assert_eq!(
            decode_value(payload.as_bytes()),
            Err(DecodeError::Schema),
            "{payload}"
        );
    }
}

#[test]
fn canonical_serialization_sorts_keys_at_every_depth() {
    let mut inner = Map::new();
    inner.insert("z".into(), json!(1));
    inner.insert("a".into(), json!([{"y": 2, "b": 3}]));
    let mut outer = Map::new();
    outer.insert("é".into(), json!(null));
    outer.insert("b".into(), Value::Object(inner));
    outer.insert("B".into(), json!("x"));
    let mut bytes = Vec::new();
    canonical_object(&outer, &mut serde_json::Serializer::new(&mut bytes)).unwrap();
    assert_eq!(
        String::from_utf8(bytes).unwrap(),
        r#"{"B":"x","b":{"a":[{"b":3,"y":2}],"z":1},"é":null}"#
    );
}
