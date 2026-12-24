//! Claude Code's curated model list (SPEC-010 E9, REQ-065.1, REQ-069.3): the fallback when the
//! installed program's own list cannot be read (SPEC-021 D7, REQ-140.2; see `discovery`), and the
//! source of each listed model's default reasoning effort, which the program does not report.
//!
//! The entries are full model identifiers, so a turn's `system/init` report can be compared with
//! the admitted model exactly (REQ-065.5): the models Claude Code 2.1.358 lists, then the ones
//! 2.1.306 lists in their place, which older programs run and saved choices name. Both versions
//! report the same reasoning efforts for every model (`supportedEffortLevels`).
use crate::agent::{AgentModel, InputSupport, ProviderKind};

/// The Claude Code version invocation contract 2 was proven with (SPEC-016 T7).
/// Older versions lack what contract 2 relies on (a command tool named by `--tools` kept under
/// `--restricted`).
pub(in crate::agent) const TESTED_VERSION: &str = "2.1.296";

/// The effort levels every listed model reported.
const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// `(model id, display name, description, default effort)` of each listed model, in selector
/// order.
const LISTED: [(&str, &str, &str, &str); 7] = [
    (
        "claude-opus-5-6",
        "Claude Opus 5.6",
        "Claude Code, complex and everyday work",
        "high",
    ),
    (
        "claude-fable-5-2",
        "Claude Fable 5.2",
        "Claude Code, most capable",
        "high",
    ),
    (
        "claude-sonnet-5-6",
        "Claude Sonnet 5.6",
        "Claude Code, balanced",
        "high",
    ),
    (
        "claude-haiku-5-5",
        "Claude Haiku 5.5",
        "Claude Code, fastest",
        "medium",
    ),
    (
        "claude-opus-5-5",
        "Claude Opus 5.5",
        "Claude Code, previous Opus",
        "high",
    ),
    (
        "claude-fable-5-1",
        "Claude Fable 5.1",
        "Claude Code, previous Fable",
        "high",
    ),
    (
        "claude-sonnet-5-5",
        "Claude Sonnet 5.5",
        "Claude Code, previous Sonnet",
        "high",
    ),
];

/// The listed models for the shared selector.
pub(in crate::agent) fn models() -> Vec<AgentModel> {
    LISTED
        .iter()
        .map(|(id, name, description, effort)| AgentModel {
            provider: ProviderKind::ClaudeCode,
            id: (*id).into(),
            display_name: (*name).into(),
            description: (*description).into(),
            reasoning_efforts: EFFORTS.iter().map(|effort| (*effort).into()).collect(),
            default_reasoning_effort: (*effort).into(),
            image_input: InputSupport::Supported,
            resolved_id: None,
        })
        .collect()
}

/// The curated default reasoning effort of the model with the full identifier `model`; `None`
/// for a model the curated list does not hold.
pub(in crate::agent) fn default_effort(model: &str) -> Option<&'static str> {
    LISTED
        .iter()
        .find(|(id, ..)| *id == model)
        .map(|(.., effort)| *effort)
}
