//! Linux-only implementation. The rest of the Linux platform layer arrives with SPEC-008 T1.6;
//! for now this holds only:
//! - `browser`: the default web browser from `xdg-settings` and its desktop entry (SPEC-024 D27).
mod browser;

pub(crate) use browser::open_in_default_web_browser;
