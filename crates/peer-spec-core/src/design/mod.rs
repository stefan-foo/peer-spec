//! Designs: HTML documents a specification shows as rendered pages (SPEC-024).
//!
//! This module owns the core's knowledge of a design's markup. It reads design bytes that other
//! modules verified (`files`, `reader`) and depends only on them and on `anchors` for line
//! numbers; the design protocol, element anchors and direct edits build on it, never the other
//! way round.
//!
//! - [`source_map`]: byte-exact element places in the source and the served copy (ADR-001).

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "served by the design protocol from SPEC-024 T1.3")
)]
pub(crate) mod source_map;
