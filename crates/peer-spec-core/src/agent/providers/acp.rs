//! The Agent Client Protocol (ACP): JSON-RPC 2.0 over an agent program's stdio. PeerSpec is the
//! client; the agent program serves `initialize`, `session/new|load`, `session/set_config_option`,
//! `session/prompt` and `session/cancel`, streams `session/update` notifications and asks the
//! client through `session/request_permission`.
//!
//! This module owns the provider-neutral ACP mechanics: the bounded [`client`], the turn driver
//! ([`turn`]: session setup, streamed text, work steps, usage, permission routing, approvals,
//! steering and Stop) and the [`file_authority`] that checks file tools against a turn's paths.
//! A provider that speaks ACP ([`super::opencode`] and [`super::antigravity`]) supplies what differs: its
//! [`ProviderKind`](crate::agent::ProviderKind) for messages and records, its isolated launch
//! command, its session mode and its reasoning-level preference.
//!
//! Dependency direction: `providers::opencode` → `providers::acp` → the neutral `agent` modules
//! (runner, steering, approvals, questions, continuity, persistence). Nothing here names a
//! provider.
pub(super) mod client;
pub(in crate::agent) mod file_authority;
pub(super) mod turn;

#[cfg(test)]
pub(super) mod fixture;
#[cfg(test)]
mod tests;
