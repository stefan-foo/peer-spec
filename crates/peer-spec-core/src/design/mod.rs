//! Designs: HTML documents a specification shows as rendered pages (SPEC-024).
//!
//! This module owns the core's knowledge of a design's markup and of the frames that show it. It
//! reads design bytes that other modules verified (`files`, `reader`) and depends on them, on
//! `anchors` for line numbers and element anchors and on `design_protocol` for frame messages;
//! `agent` reads its request context and guide, never the other way round.
//!
//! - [`source_map`]: byte-exact element places in the source and the served copy (ADR-001).
//! - [`views`]: registered views and the files the design protocol serves them (ADR-005).
//! - [`requests`]: design drafts and sent design requests (ADR-003).
//! - [`review`]: the designs a proposal contains and the elements to outline (REQ-186).
//! - [`results`]: an agent's pending proposal shown in place on the screens it changes, Try
//!   again and the requests' states (REQ-229).
//! - [`variations`]: a result's three alternatives, the one a view shows and Keep this
//!   (REQ-230).
//! - [`custom_properties`] and [`edit`]: a design's tokens and the person's direct edits
//!   (REQ-180), written as own changes.
//! - [`request_context`] and [`guide`]: what an agent turn receives about a design request.
//! - [`look_again`]: the look-again pass after an agent changed a requested design (REQ-185).
//! - [`option_previews`]: the design context an agent's option previews show in, in a design
//!   discussion (SPEC-035 T13).
//! - [`canvas`]: `.canvas` files arranging designs as screens, and their map for agents
//!   (REQ-231).
//! - [`arrange`]: the person's arrangement edits of a canvas, written as own changes (REQ-234).
//! - [`pictures`]: the cache of canvas screens' pictures, shown for screens that are not live
//!   (REQ-232.3).
//! - [`system`]: the project's design system, its components and tokens, and their use on a
//!   canvas (REQ-235).

pub(crate) mod arrange;
pub(crate) mod canvas;
pub(crate) mod custom_properties;
pub(crate) mod edit;
pub(crate) mod guide;
pub(crate) mod look_again;
pub(crate) mod option_previews;
pub(crate) mod pictures;
pub(crate) mod request_context;
pub(crate) mod requests;
pub(crate) mod results;
pub(crate) mod review;
// The views use the tokenizer and the served copy; the element accessors serve element anchors,
// direct edits and the rendered review (SPEC-024 T2.1, T3.2, T5.1).
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "element accessors are used from SPEC-024 T2.1")
)]
pub(crate) mod source_map;
pub(crate) mod system;
pub(crate) mod variations;
pub(crate) mod views;
