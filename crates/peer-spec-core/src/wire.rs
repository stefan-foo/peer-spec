//! The JSON format of values crossing an interface boundary that speaks JSON (the desktop
//! interface, SPEC-008 D28). The native interface maps types through the FFI and does not use it.
//!
//! The format is serde's default, which the core already persists and queries: field names as
//! written in Rust, enums externally tagged by variant name (a unit variant is a bare string).
//! Output `Option` fields are always present and `null` when empty. Inputs refuse unknown fields
//! and require every field; `null` is how an interface says none, so a misspelled or dropped field
//! is an error rather than a silent default. 64-bit counters (sequences, versions, generations,
//! ordinals) are JSON numbers; the core never lets them reach 2^53, where JavaScript numbers stop
//! being exact.
//!
//! Output-only types derive `Deserialize` only in tests, which pin each shape in `wire/tests.rs`.
use serde::{Deserialize, Deserializer};

#[cfg(test)]
mod tests;

/// Deserializes an `Option` field that must be present: an absent key is a missing-field error
/// and `null` is `None`. Use as `#[serde(deserialize_with = "required_option")]` without
/// `default`.
pub(crate) fn required_option<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(deserializer)
}
