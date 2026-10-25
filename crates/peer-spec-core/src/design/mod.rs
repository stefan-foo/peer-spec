//! Designs: HTML documents a specification shows as rendered pages (SPEC-024).
//!
//! This module owns the core's knowledge of a design's markup and of the frames that show it. It
//! reads design bytes that other modules verified (`files`, `reader`) and depends on them, on
//! `anchors` for line numbers and on `design_protocol` for frame messages; element anchors and
//! direct edits build on it, never the other way round.
//!
//! - [`source_map`]: byte-exact element places in the source and the served copy (ADR-001).
//! - [`views`]: registered views and the files the design protocol serves them (ADR-005).

pub(crate) mod requests;
// The views use the tokenizer and the served copy; the element accessors serve element anchors,
// direct edits and the rendered review (SPEC-024 T2.1, T3.2, T5.1).
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "element accessors are used from SPEC-024 T2.1")
)]
pub(crate) mod source_map;
pub(crate) mod views;
