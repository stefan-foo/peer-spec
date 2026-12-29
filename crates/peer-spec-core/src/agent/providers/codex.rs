//! The Codex app-server provider (D22, design §5.6).
//!
//! Everything that speaks Codex lives here: the JSONL transport and its process tree
//! (`transport`), the `initialize` handshake and session opening (`opening`), discovery
//! (`model/list`, `config/read` and `skills/list`) with its cache (`provider_cache`), the runtime
//! containment proof (`command/exec`) and the translation of the containment policy into Codex
//! configuration (`policy`), prompt-protocol schema generation (`prompt_protocol`), thread and
//! turn methods (`thread`, `session`), compaction (`compaction`), context usage reports (`usage`),
//! the account limits read (`limits`, SPEC-012) and sign-in (`account`, SPEC-021), the output
//! item phases the turn loop routes, the continuity boundary fields (`boundary`) and Codex
//! executable resolution (`executable`, T1.25; the per-OS program lookup stays in `platform`).
//!
//! Dependency direction: this module uses the neutral `agent` modules (runs, captures, questions,
//! steering, continuity, output); they reach Codex only through [`ProviderKind`] dispatch.
//!
//! [`ProviderKind`]: super::ProviderKind
pub(in crate::agent) mod account;
mod approvals;
pub(in crate::agent) mod boundary;
pub(in crate::agent) mod compaction;
mod diagnostics;
pub(in crate::agent) mod executable;
pub(in crate::agent) mod limits;
pub(in crate::agent) mod live;
pub(in crate::agent) mod opening;
pub(in crate::agent) mod output_items;
pub(in crate::agent) mod policy;
pub(in crate::agent) mod prompt_protocol;
pub(in crate::agent) mod provider_cache;
pub(in crate::agent) mod refinement;
mod session;
mod skill_steering;
pub(in crate::agent) mod skills;
pub(in crate::agent) mod thread;
pub(in crate::agent) mod transport;
mod usage;
mod work_steps;
pub(in crate::agent) use prompt_protocol::ForkSupport;
