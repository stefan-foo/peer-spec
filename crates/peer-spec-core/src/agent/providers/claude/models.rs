//! Claude Code's curated model allowlist (SPEC-010 E9, REQ-065.1, REQ-069.3).
//!
//! Claude Code has no discovery Peer Spec relies on: its `initialize` control response lists the
//! short picker list with aliases and a synthetic `default`. Peer Spec therefore ships the full
//! model identifiers it tested with [`TESTED_VERSION`], so a turn's `system/init` report can be
//! compared with the admitted model exactly (REQ-065.5). The reasoning efforts are the levels
//! that version reported for each model (`supportedEffortLevels`) on 2026-10-10.
use crate::agent::{AgentModel, ProviderKind};

/// The Claude Code version invocation contract 2 was proven with (SPEC-016 T7); the allowlist
/// was read from 2.1.293. Older versions lack what contract 2 relies on (a command tool named by
/// `--tools` kept under `--restricted`).
pub(in crate::agent) const TESTED_VERSION: &str = "2.1.296";

/// The effort levels every listed model reported.
const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// `(model id, display name, description, default effort)` of each listed model, in selector
/// order.
const LISTED: [(&str, &str, &str, &str); 3] = [
    (
        "claude-opus-5-5",
        "Claude Opus 5.5",
        "Claude Code, most capable",
        "high",
    ),
    (
        "claude-sonnet-5-5",
        "Claude Sonnet 5.5",
        "Claude Code, balanced",
        "high",
    ),
    (
        "claude-haiku-5-5",
        "Claude Haiku 5.5",
        "Claude Code, fastest",
        "medium",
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
        })
        .collect()
}
