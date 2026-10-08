//! Strict control JSON (protocol §3): UTF-8 only, one JSON value, no duplicate object keys, bounded
//! nesting and only non-negative integers that every peer represents exactly. Typed decoding then
//! applies each message's field table (`deny_unknown_fields` on durable types).
//!
//! serde_json keeps the last of duplicate keys and accepts any number, so [`decode`] first walks
//! the payload with a validating visitor that allocates nothing but the key set of the object
//! being walked, then deserializes the typed value from the same text. Encoding writes objects
//! with keys in byte order at every depth ([`canonical_object`]), so encoded bytes do not depend
//! on serde_json's `preserve_order` feature, which other workspace members enable.
//!
//! Dependency direction: leaf over serde and serde_json; used by every message module.
use super::DecodeError;
use serde::de::{self, DeserializeOwned, DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};
use std::borrow::Cow;
use std::cell::Cell;
use std::collections::HashSet;
use std::fmt;

/// Deepest container nesting accepted, counting the top-level object as 1.
// Provisional until P0 freezes the field tables (SPEC-009 D5).
pub const MAX_JSON_DEPTH: usize = 16;

/// Largest JSON number accepted: 2^53 - 1, exact in every peer's number type. Larger counters
/// are [`super::scalar::Sequence`] strings.
pub const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;

/// Decodes one strict control-JSON payload into `T`.
pub fn decode<T: DeserializeOwned>(payload: &[u8]) -> Result<T, DecodeError> {
    let text = std::str::from_utf8(payload).map_err(|_| DecodeError::InvalidUtf8)?;
    decode_str(text)
}

/// [`decode`] for a payload already known to be UTF-8.
pub fn decode_str<T: DeserializeOwned>(text: &str) -> Result<T, DecodeError> {
    check(text)?;
    // serde derives also accept a struct as a positional array; a payload is always an object.
    if !text
        .trim_start_matches([' ', '\t', '\n', '\r'])
        .starts_with('{')
    {
        return Err(DecodeError::Schema);
    }
    serde_json::from_str(text).map_err(|error| DecodeError::from_json(&error))
}

fn check(text: &str) -> Result<(), DecodeError> {
    let violation = Cell::new(None);
    let mut deserializer = serde_json::Deserializer::from_str(text);
    Checked {
        depth: 0,
        violation: &violation,
    }
    .deserialize(&mut deserializer)
    .and_then(|()| deserializer.end())
    .map_err(|error| {
        violation
            .take()
            .unwrap_or_else(|| DecodeError::from_json(&error))
    })
}

/// The validating walk. A violation is recorded in `violation` because serde errors carry only
/// text, then reported as the typed error.
#[derive(Clone, Copy)]
struct Checked<'a> {
    depth: usize,
    violation: &'a Cell<Option<DecodeError>>,
}

impl Checked<'_> {
    fn refuse<E: de::Error>(self, error: DecodeError) -> E {
        self.violation.set(Some(error));
        E::custom(error)
    }

    fn nested<E: de::Error>(self) -> Result<Self, E> {
        if self.depth >= MAX_JSON_DEPTH {
            return Err(self.refuse(DecodeError::TooDeep));
        }
        Ok(Self {
            depth: self.depth + 1,
            ..self
        })
    }
}

impl<'de> DeserializeSeed<'de> for Checked<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Checked<'_> {
    type Value = ();

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_unit<E: de::Error>(self) -> Result<(), E> {
        Ok(())
    }

    fn visit_bool<E: de::Error>(self, _: bool) -> Result<(), E> {
        Ok(())
    }

    fn visit_str<E: de::Error>(self, _: &str) -> Result<(), E> {
        Ok(())
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<(), E> {
        if value <= MAX_SAFE_INTEGER {
            Ok(())
        } else {
            Err(self.refuse(DecodeError::NumberOutOfRange))
        }
    }

    // serde_json reports negative integers here and fractions, exponents, `-0` and integers above
    // `u64::MAX` as floats.
    fn visit_i64<E: de::Error>(self, _: i64) -> Result<(), E> {
        Err(self.refuse(DecodeError::NumberOutOfRange))
    }

    fn visit_f64<E: de::Error>(self, _: f64) -> Result<(), E> {
        Err(self.refuse(DecodeError::NumberOutOfRange))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<(), A::Error> {
        let item = self.nested()?;
        while items.next_element_seed(item)?.is_some() {}
        Ok(())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<(), A::Error> {
        let value = self.nested()?;
        let mut keys = HashSet::new();
        while let Some(key) = entries.next_key_seed(Key)? {
            if !keys.insert(key) {
                return Err(self.refuse(DecodeError::DuplicateKey));
            }
            entries.next_value_seed(value)?;
        }
        Ok(())
    }
}

/// An object key, borrowed from the payload unless it contains escapes.
struct Key;

impl<'de> DeserializeSeed<'de> for Key {
    type Value = Cow<'de, str>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_str(self)
    }
}

impl<'de> Visitor<'de> for Key {
    type Value = Cow<'de, str>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an object key")
    }

    fn visit_borrowed_str<E: de::Error>(self, key: &'de str) -> Result<Self::Value, E> {
        Ok(Cow::Borrowed(key))
    }

    fn visit_str<E: de::Error>(self, key: &str) -> Result<Self::Value, E> {
        Ok(Cow::Owned(key.to_owned()))
    }

    fn visit_string<E: de::Error>(self, key: String) -> Result<Self::Value, E> {
        Ok(Cow::Owned(key))
    }
}

/// Deserializes an optional field that, when present, must hold a value: an absent key is `None`
/// and `null` is refused, so each value has one encoding. Use with `#[serde(default)]` and
/// `skip_serializing_if = "Option::is_none"`.
// Provisional until P0 freezes the field tables (SPEC-009 D5): absent optional fields are omitted,
// never `null`.
pub(crate) fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

/// Deserializes a nested struct field from a JSON object only; serde derives would also accept a
/// positional array.
pub(super) fn object<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let object = Map::deserialize(deserializer)?;
    T::deserialize(Value::Object(object)).map_err(de::Error::custom)
}

/// Serializes a JSON object with keys in byte order at every depth.
pub(super) fn canonical_object<S: Serializer>(
    object: &Map<String, Value>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    CanonicalObject(object).serialize(serializer)
}

/// [`canonical_object`] for an optional field skipped when `None`.
pub(super) fn canonical_optional_object<S: Serializer>(
    object: &Option<Map<String, Value>>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match object {
        Some(object) => canonical_object(object, serializer),
        None => serializer.serialize_none(),
    }
}

/// Object entries in byte order of their keys; the digest encoding uses the same order.
pub(super) fn sorted_entries(object: &Map<String, Value>) -> Vec<(&String, &Value)> {
    let mut entries: Vec<_> = object.iter().collect();
    entries.sort_unstable_by(|left, right| left.0.cmp(right.0));
    entries
}

struct CanonicalObject<'a>(&'a Map<String, Value>);

impl Serialize for CanonicalObject<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (key, value) in sorted_entries(self.0) {
            map.serialize_entry(key, &CanonicalValue(value))?;
        }
        map.end()
    }
}

struct CanonicalValue<'a>(&'a Value);

impl Serialize for CanonicalValue<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            Value::Object(object) => CanonicalObject(object).serialize(serializer),
            Value::Array(items) => serializer.collect_seq(items.iter().map(CanonicalValue)),
            scalar => scalar.serialize(serializer),
        }
    }
}

#[cfg(test)]
#[path = "strict_json_tests.rs"]
mod tests;
