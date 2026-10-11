//! Wire scalars of the control protocol (protocol §3): unsigned 64-bit sequences as canonical
//! decimal strings, canonical lowercase UUIDs, lowercase-hex SHA-256 digests and text bounded by
//! UTF-8 byte length. Each type accepts exactly one textual form, so equal values always have
//! equal wire bytes, and JSON numbers are refused where a string is required.
//!
//! Dependency direction: leaf; used by every message module.
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::marker::PhantomData;

/// Why a scalar was refused. Carries no input text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScalarError {
    /// Not a canonical decimal `u64`: empty, signed, leading zero, fraction, exponent or overflow.
    Sequence,
    /// Not a canonical lowercase hyphenated UUID.
    Uuid,
    /// Not 64 lowercase hexadecimal digits.
    Digest,
    /// Longer than its bound in UTF-8 bytes.
    TextTooLong { limit: usize },
    /// Not a protocol name (`[a-z0-9-]`, 1 to 64 bytes).
    Name,
}

impl fmt::Display for ScalarError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sequence => formatter.write_str("not a canonical decimal u64"),
            Self::Uuid => formatter.write_str("not a canonical lowercase UUID"),
            Self::Digest => formatter.write_str("not a lowercase hex SHA-256 digest"),
            Self::TextTooLong { limit } => write!(formatter, "text longer than {limit} bytes"),
            Self::Name => formatter.write_str("not a protocol name"),
        }
    }
}

impl std::error::Error for ScalarError {}

/// Deserializes a string-only scalar through its canonical parser.
pub(super) fn deserialize_parsed<'de, D, T>(
    deserializer: D,
    parse: fn(&str) -> Result<T, ScalarError>,
) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
{
    struct Parsed<T>(fn(&str) -> Result<T, ScalarError>, PhantomData<T>);
    impl<T> Visitor<'_> for Parsed<T> {
        type Value = T;
        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a canonical string")
        }
        fn visit_str<E: de::Error>(self, value: &str) -> Result<T, E> {
            (self.0)(value).map_err(E::custom)
        }
    }
    deserializer.deserialize_str(Parsed(parse, PhantomData))
}

/// An unsigned 64-bit protocol counter (host sequence, membership or domain version, host time),
/// written as a canonical decimal string so JavaScript peers lose no precision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Sequence(pub u64);

impl Sequence {
    /// Parses the canonical form: ASCII digits only, no sign, no leading zero except `"0"`, at
    /// most `u64::MAX`.
    pub fn parse(text: &str) -> Result<Self, ScalarError> {
        let canonical = match text.as_bytes() {
            [] => false,
            [b'0'] => true,
            [b'0', ..] => false,
            digits => digits.len() <= 20 && digits.iter().all(u8::is_ascii_digit),
        };
        if !canonical {
            return Err(ScalarError::Sequence);
        }
        text.parse().map(Self).map_err(|_| ScalarError::Sequence)
    }
}

impl fmt::Display for Sequence {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.0)
    }
}

impl Serialize for Sequence {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Sequence {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_parsed(deserializer, Self::parse)
    }
}

/// A protocol identifier (session, epoch, operation, member, event) in canonical lowercase
/// hyphenated UUID form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WireUuid(pub uuid::Uuid);

impl WireUuid {
    /// Parses exactly `xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx` with lowercase hex digits.
    pub fn parse(text: &str) -> Result<Self, ScalarError> {
        let bytes = text.as_bytes();
        let canonical = bytes.len() == 36
            && bytes.iter().enumerate().all(|(index, byte)| match index {
                8 | 13 | 18 | 23 => *byte == b'-',
                _ => matches!(byte, b'0'..=b'9' | b'a'..=b'f'),
            });
        if !canonical {
            return Err(ScalarError::Uuid);
        }
        uuid::Uuid::try_parse(text)
            .map(Self)
            .map_err(|_| ScalarError::Uuid)
    }
}

impl fmt::Display for WireUuid {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0.hyphenated(), formatter)
    }
}

impl Serialize for WireUuid {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for WireUuid {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_parsed(deserializer, Self::parse)
    }
}

/// A SHA-256 digest, written as 64 lowercase hex digits. The algorithm and the encoding it
/// covers are fixed by protocol major 1 and the digest's domain; no algorithm tag is sent.
// Provisional until P0 freezes the field tables (SPEC-009 D5): bare hex without an algorithm tag.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Sha256Digest(pub [u8; 32]);

const HEX: &[u8; 16] = b"0123456789abcdef";

impl Sha256Digest {
    /// All zero bytes: the previous-record hash of the genesis event.
    pub const ZERO: Self = Self([0; 32]);

    /// Parses exactly 64 lowercase hex digits.
    pub fn parse(text: &str) -> Result<Self, ScalarError> {
        fn nibble(byte: u8) -> Option<u8> {
            match byte {
                b'0'..=b'9' => Some(byte - b'0'),
                b'a'..=b'f' => Some(byte - b'a' + 10),
                _ => None,
            }
        }
        let bytes = text.as_bytes();
        if bytes.len() != 64 {
            return Err(ScalarError::Digest);
        }
        let mut digest = [0; 32];
        for (target, [high, low]) in digest.iter_mut().zip(bytes.as_chunks::<2>().0) {
            let (Some(high), Some(low)) = (nibble(*high), nibble(*low)) else {
                return Err(ScalarError::Digest);
            };
            *target = (high << 4) | low;
        }
        Ok(Self(digest))
    }
}

impl fmt::Display for Sha256Digest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut text = [0; 64];
        for ([high, low], byte) in text.as_chunks_mut::<2>().0.iter_mut().zip(self.0) {
            *high = HEX[usize::from(byte >> 4)];
            *low = HEX[usize::from(byte & 0x0f)];
        }
        formatter.write_str(std::str::from_utf8(&text).map_err(|_| fmt::Error)?)
    }
}

impl fmt::Debug for Sha256Digest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Sha256Digest({self})")
    }
}

impl Serialize for Sha256Digest {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Sha256Digest {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_parsed(deserializer, Self::parse)
    }
}

/// UTF-8 text of at most `MAX` bytes (not characters).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Text<const MAX: usize>(String);

impl<const MAX: usize> Text<MAX> {
    /// Wraps `value` if it fits the bound.
    pub fn new(value: impl Into<String>) -> Result<Self, ScalarError> {
        let value = value.into();
        if value.len() > MAX {
            return Err(ScalarError::TextTooLong { limit: MAX });
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<const MAX: usize> Serialize for Text<MAX> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de, const MAX: usize> Deserialize<'de> for Text<MAX> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(String::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

#[cfg(test)]
#[path = "scalar_tests.rs"]
mod tests;
