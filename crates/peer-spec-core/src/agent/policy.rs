//! Provider-neutral execution policy: the containment policy version every agent context records.
//! Codex executable resolution is `providers::codex::executable`; the translation of the policy
//! into Codex configuration, discovery and the disposable sandbox proof are
//! `providers::codex::policy`.

/// The containment policy version a new agent context records (D20). Version 1 is the initial
/// policy, under which every context created before schema 12 ran; an existing context keeps
/// resuming under the version it recorded.
pub(super) const CONTAINMENT_POLICY_VERSION: i64 = 1;
