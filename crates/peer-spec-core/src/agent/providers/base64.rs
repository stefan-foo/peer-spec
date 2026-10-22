//! Standard base64 (RFC 4648 §4, padded) for image blocks that carry their bytes inline (Claude
//! Code's stream-json user message, ACP prompt blocks); the codec is `crate::base64`.

/// The padded base64 text of `bytes`.
pub(in crate::agent) fn encode(bytes: &[u8]) -> String {
    crate::base64::encode(bytes, crate::base64::STANDARD, true)
}

#[cfg(test)]
mod tests {
    use super::encode;

    #[test]
    fn matches_the_rfc_4648_vectors() {
        for (plain, encoded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(encode(plain.as_bytes()), encoded, "{plain:?}");
        }
    }

    #[test]
    fn uses_the_standard_alphabet_for_high_bytes() {
        assert_eq!(encode(&[0xfb, 0xff, 0xbf]), "+/+/");
        assert_eq!(encode(&[0xff]), "/w==");
    }
}
