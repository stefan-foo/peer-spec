//! The Claude Code provider (SPEC-010): Anthropic's headless CLI, installed and signed in by the
//! user, driven with newline-delimited JSON on stdio (E2). PeerSpec never bundles, installs,
//! updates or signs in to it (REQ-063.3, REQ-064).
//!
//! Increment 1 (E13) runs Ask and Request edit turns that return the shared structured output,
//! with read-only file tools, streaming, session resumption and Stop:
//!
//! - `executable`: finding the installation, its version and sign-in state;
//! - `models`: the curated model list, the fallback of discovery (E9, SPEC-021 REQ-140.2);
//! - `discovery`: the models and levels of the installed program (`initialize`, SPEC-021 D7);
//! - `model_cache`: discovered models by program identity (REQ-140.1);
//! - `invocation`: the versioned command line and environment of a turn (the contract);
//! - `stream`: decoding the output lines and verifying the session-start report;
//! - `usage`: the context usage and limit events of the user's runs (SPEC-012 D6);
//! - `turn_folder`: the context's stable scratch and turn context folder (SPEC-026 D10);
//! - `live`: the context's long-lived process, kept across turns (SPEC-026 D10);
//! - `turn`: one turn from checks to its completed output, with messages steered into it
//!   (SPEC-016 DD-13a), questions through the shared question form (its `AskUserQuestion` hook)
//!   and selected `$` skills as captured instructions in the user message.
//!
//! Not yet: prompt refinement and compaction.
//!
//! Dependency direction: uses the neutral `agent` modules (runs, captures, continuity, output,
//! policy) and the shared process owner; they reach Claude Code only through `ProviderKind`
//! dispatch.
pub(in crate::agent) mod compaction;
pub(in crate::agent) mod discovery;
pub(in crate::agent) mod executable;
pub(in crate::agent) mod invocation;
pub(in crate::agent) mod live;
pub(in crate::agent) mod model_cache;
pub(in crate::agent) mod models;
mod session_history;
mod stream;
pub(in crate::agent) mod turn;
use super::turn_folder;
mod usage;

#[cfg(test)]
mod tests;
