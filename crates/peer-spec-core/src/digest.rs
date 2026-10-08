//! `digest-v2`: the one durable digest encoding for proposal groups, base revisions, preview
//! acceptance, review blocks, agent result receipts and anchor evidence (REQ-049.5, design §4.3).
//!
//! A digest is the lowercase hexadecimal SHA-256 of an explicit byte encoding that depends only on
//! the field values written here, never on serde or Rust type layout:
//!
//! ```text
//! encoding = "peer-spec-digest" 0x00 version(u8 = 2) text(domain) field*
//! field    = 0x01 text            -- UTF-8 string
//!          | 0x02                 -- absent optional value
//!          | 0x03 u64(value)      -- unsigned integer
//!          | 0x04 u64(count) field*  -- list of `count` items, each its own field sequence
//! text     = u64(byte length) bytes
//! u64      = 8 bytes, big-endian
//! ```
//!
//! Each caller names a domain (for example `proposal-group`), so equal field values for different
//! purposes never share a digest. The stored `digest_version` columns record [`DIGEST_VERSION`].
//! Raw content digests of file bytes (`files::digest`) are not encodings and are unaffected.
//!
//! Dependency direction: leaf module; used by review, agent output, anchors and the LAN protocol
//! codec (`collaboration::protocol`).
use sha2::{Digest, Sha256};

/// The encoding version recorded beside every stored digest. The baseline store holds only v2.
pub(crate) const DIGEST_VERSION: i64 = 2;

const TAG: &[u8] = b"peer-spec-digest\0";
const TEXT: u8 = 0x01;
const ABSENT: u8 = 0x02;
const NUMBER: u8 = 0x03;
const LIST: u8 = 0x04;

/// Builds one `digest-v2` encoding field by field, then hashes it with [`Self::finish`].
///
/// Callers append fields in a fixed documented order; reordering, adding or removing a field
/// changes every digest and therefore requires a new encoding version.
pub(crate) struct DigestEncoder {
    bytes: Vec<u8>,
}

impl DigestEncoder {
    /// Starts an encoding for `domain`.
    pub(crate) fn new(domain: &str) -> Self {
        let mut bytes = Vec::with_capacity(256);
        bytes.extend_from_slice(TAG);
        bytes.push(DIGEST_VERSION as u8);
        let mut encoder = Self { bytes };
        encoder.raw_text(domain);
        encoder
    }

    /// Appends a UTF-8 string.
    pub(crate) fn text(&mut self, value: &str) -> &mut Self {
        self.bytes.push(TEXT);
        self.raw_text(value);
        self
    }

    /// Appends an optional string; absence is encoded distinctly from the empty string.
    pub(crate) fn optional_text(&mut self, value: Option<&str>) -> &mut Self {
        match value {
            Some(value) => self.text(value),
            None => {
                self.bytes.push(ABSENT);
                self
            }
        }
    }

    /// Appends an unsigned integer.
    pub(crate) fn number(&mut self, value: u64) -> &mut Self {
        self.bytes.push(NUMBER);
        self.bytes.extend_from_slice(&value.to_be_bytes());
        self
    }

    /// Appends a list: its length, then each item's fields as written by `item`.
    pub(crate) fn list<T>(
        &mut self,
        items: &[T],
        mut item: impl FnMut(&mut Self, &T),
    ) -> &mut Self {
        self.bytes.push(LIST);
        self.bytes
            .extend_from_slice(&(items.len() as u64).to_be_bytes());
        for value in items {
            item(self, value);
        }
        self
    }

    /// Appends an optional list; absence is encoded distinctly from the empty list.
    pub(crate) fn optional_list<T>(
        &mut self,
        items: Option<&[T]>,
        item: impl FnMut(&mut Self, &T),
    ) -> &mut Self {
        match items {
            Some(items) => self.list(items, item),
            None => {
                self.bytes.push(ABSENT);
                self
            }
        }
    }

    /// Returns the lowercase hexadecimal SHA-256 of the encoding.
    pub(crate) fn finish(&self) -> String {
        self.finish_bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    /// Returns the raw SHA-256 of the encoding, for callers that keep digests as bytes.
    pub(crate) fn finish_bytes(&self) -> [u8; 32] {
        Sha256::digest(&self.bytes).into()
    }

    fn raw_text(&mut self, value: &str) {
        self.bytes
            .extend_from_slice(&(value.len() as u64).to_be_bytes());
        self.bytes.extend_from_slice(value.as_bytes());
    }

    #[cfg(test)]
    fn encoding(&self) -> &[u8] {
        &self.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The golden vector pins the byte encoding independently of serde and of this implementation:
    /// the expected bytes are spelled out here and the expected digest was computed from them
    /// with an external SHA-256 tool.
    #[test]
    fn golden_vector_is_stable_and_independent_of_serde_layout() {
        let mut encoder = DigestEncoder::new("golden");
        encoder
            .text("a")
            .optional_text(None)
            .number(7)
            .list(&["x", "yz"], |encoder, value| {
                encoder.text(value);
            });
        let mut expected = b"peer-spec-digest\0\x02".to_vec();
        expected.extend_from_slice(&6u64.to_be_bytes());
        expected.extend_from_slice(b"golden");
        expected.push(0x01);
        expected.extend_from_slice(&1u64.to_be_bytes());
        expected.extend_from_slice(b"a");
        expected.push(0x02);
        expected.push(0x03);
        expected.extend_from_slice(&7u64.to_be_bytes());
        expected.push(0x04);
        expected.extend_from_slice(&2u64.to_be_bytes());
        expected.push(0x01);
        expected.extend_from_slice(&1u64.to_be_bytes());
        expected.extend_from_slice(b"x");
        expected.push(0x01);
        expected.extend_from_slice(&2u64.to_be_bytes());
        expected.extend_from_slice(b"yz");
        assert_eq!(encoder.encoding(), expected.as_slice());
        assert_eq!(encoder.finish(), GOLDEN_DIGEST);
    }

    #[test]
    fn absent_empty_and_domain_are_distinct() {
        let digest = |domain: &str, value: Option<&str>| {
            let mut encoder = DigestEncoder::new(domain);
            encoder.optional_text(value);
            encoder.finish()
        };
        assert_ne!(digest("a", None), digest("a", Some("")));
        assert_ne!(digest("a", Some("x")), digest("b", Some("x")));
        // Length prefixes keep field boundaries: ("ab","c") differs from ("a","bc").
        let pair = |first: &str, second: &str| {
            let mut encoder = DigestEncoder::new("pair");
            encoder.text(first).text(second);
            encoder.finish()
        };
        assert_ne!(pair("ab", "c"), pair("a", "bc"));
    }

    const GOLDEN_DIGEST: &str = "168a9fcc8295284759908511e209064f77eb899d7e8787a28e57132b4f76f34d";
}
