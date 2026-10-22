//! Claude Code's curated model list (SPEC-010 E9, REQ-065.1, REQ-069.3): the fallback when the
//! installed program's own list cannot be read (SPEC-021 D7, REQ-140.2; see `discovery`), and the
//! source of each listed model's default reasoning effort, which the program does not report.
//!
//! The entries are the full model identifiers Peer Spec tested with [`TESTED_VERSION`], so a
//! turn's `system/init` report can be compared with the admitted model exactly (REQ-065.5). The
//! reasoning efforts are the levels that version reported for each model
//! (`supportedEffortLevels`) on 2026-10-10.
use crate::agent::{AgentModel, AttachmentSupport, InputSupport, ProviderKind};

/// What every Claude Code model takes as attachments: images as base64 blocks of the user
/// message, other files by path.
pub(in crate::agent) fn images_supported() -> AttachmentSupport {
    AttachmentSupport::with_images(InputSupport::Supported)
}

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
            attachments: images_supported(),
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
