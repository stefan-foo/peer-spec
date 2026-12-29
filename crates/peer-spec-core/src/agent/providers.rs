//! The provider seam (REQ-062.3, D22, design §5.6).
//!
//! Providers are a closed [`ProviderKind`] enum, not a trait: Codex, Claude Code (SPEC-010),
//! OpenCode, and a test-only fake that proves the rest of `agent` is provider-neutral. Every
//! place that needs provider-specific behavior matches on the kind; everything Codex speaks (its
//! JSON-RPC protocol, discovery and policy translation) lives in [`codex`], everything Claude Code
//! speaks (its headless stream-json CLI) in [`claude`], and OpenCode in [`opencode`] over the
//! provider-neutral Agent Client Protocol layer [`acp`]. All run as child processes owned by the
//! shared NDJSON [`process`] owner. Runs, answers, questions, steering, proposals, editing jobs
//! and worker-context maintenance use the neutral types of `agent`, so a provider adds a variant
//! and its module, not new interfaces.
//!
//! A model choice is a [`ModelRef`]: the provider and its model identifier. Before schema 12
//! models were bare Codex model strings; [`legacy_model`] reads those stored values explicitly.
pub(super) mod acp;
pub(super) mod antigravity;
pub(super) mod base64;
mod check;
pub(super) mod claude;
pub(super) mod codex;
pub(super) mod context_process;
#[cfg(test)]
pub(super) mod fake;
pub(super) mod model_reads;
pub(super) mod opencode;
pub(super) mod program_identity;
mod turn_folder;

use super::sign_in::AccountAdapter;
use super::{ApiKeySignIn, ProtectionCheck, ProviderProtection, SignInSupport};
use crate::platform;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A registered agent provider. Its wire, stored-settings and persisted form is its
/// [`id`](Self::id) (`"codex"`, `"claude"`; SPEC-021 REQ-143.2), which is also the prefix of a
/// provider message's stored author, so a later provider adds a variant, not a new shape. The
/// variant names that files written before that (`"Codex"`, `"ClaudeCode"`, `"OpenCode"`) hold
/// are still read (by the `Deserialize` impl below, since specta's formatter rejects
/// `#[serde(alias)]`); only the id is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ProviderKind {
    #[serde(rename = "codex")]
    Codex,
    /// Anthropic's Claude Code CLI, installed and signed in by the user (SPEC-010). Off until the
    /// user turns it on in Settings (E12).
    #[serde(rename = "claude")]
    ClaudeCode,
    /// The user's authenticated OpenCode CLI, driven over ACP. Commands require approval and
    /// run without an OS sandbox. Off until enabled in Settings.
    #[serde(rename = "opencode")]
    OpenCode,
    /// Google's own Antigravity CLI for answer-only sessions.
    #[serde(rename = "antigravity")]
    Antigravity,
    /// A scripted in-process provider for core tests (SCN-235, SCN-252). It cannot compact
    /// context. Never part of a release build.
    #[cfg(test)]
    #[serde(rename = "fake")]
    Fake,
}

impl<'de> Deserialize<'de> for ProviderKind {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Self::from_id(&name)
            .or_else(|| Self::from_earlier_variant_name(&name))
            .ok_or_else(|| {
                serde::de::Error::unknown_variant(
                    &name,
                    &["codex", "claude", "opencode", "antigravity"],
                )
            })
    }
}

/// Whether a provider can perform one worker-context maintenance action (REQ-062.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum Capability {
    /// The provider performs it and confirms it with a correlated success; an uncertain outcome
    /// blocks the request that needed it.
    Available,
    /// The provider cannot perform it; the action is refused before any provider starts.
    Unavailable,
}

/// How completely a provider reports one usage figure (SPEC-012 D2). A figure a provider does not
/// report stays unavailable; it is never zero, estimated or taken from a model table (R2.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum UsageSupport {
    /// The provider reports it whenever the figure exists.
    Reported,
    /// The provider reports it only sometimes, or only an approximation of it.
    Partial,
    NotReported,
}

/// Whether the interface may offer one usage action (SPEC-012 D2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum UsageActionSupport {
    Available,
    /// The interface shows the action disabled with the reason, or leaves it out.
    Unavailable {
        reason: UsageActionUnavailable,
    },
}

/// Why a usage action is unavailable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum UsageActionUnavailable {
    /// The provider offers no way to do it that PeerSpec may use (for example, Claude Code
    /// limits are read only from the user's own runs, SPEC-010 REQ-068.4).
    NotOfferedByProvider,
}

/// What one provider reports about context and account usage, and which usage actions the
/// interface may offer (SPEC-012 D2). The only place that says what each provider reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct UsageCapabilities {
    pub provider: ProviderKind,
    /// The last request's context footprint.
    pub context_footprint: UsageSupport,
    /// The context window the footprint is measured against.
    pub context_window: UsageSupport,
    /// Account-wide limit buckets and windows.
    pub account_limits: UsageSupport,
    /// The money a session cost, as the provider reports it (the `cost` ledger). Both reporting
    /// providers report a cumulative figure per provider session; `NotReported` shows nothing,
    /// never zero.
    pub cost: UsageSupport,
    /// Refresh limits: a model-free metadata read that starts the provider program.
    pub refresh_limits: UsageActionSupport,
    /// Compact now: compact a discussion's context at once, outside a turn (the composer's
    /// `/compact`, `Workbench::compact_agent_context`). For OpenCode it depends on how the
    /// context's session is driven, which a context reading judges ([`Self::compact_now`]).
    pub compact_now: UsageActionSupport,
}

impl ProviderKind {
    /// Every recognized provider identity, including those retained for past choices and runs.
    pub fn all() -> &'static [Self] {
        &[
            Self::Codex,
            Self::ClaudeCode,
            Self::OpenCode,
            Self::Antigravity,
            #[cfg(test)]
            Self::Fake,
        ]
    }

    /// The stable identifier used in stored message authors (`codex:<model>`, `claude:<model>`)
    /// and context bindings (SPEC-010 E11).
    pub fn id(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::ClaudeCode => "claude",
            Self::OpenCode => "opencode",
            Self::Antigravity => "antigravity",
            #[cfg(test)]
            Self::Fake => "fake",
        }
    }

    /// The registered provider with stored identifier `id`, if any.
    pub fn from_id(id: &str) -> Option<Self> {
        Self::all().iter().copied().find(|kind| kind.id() == id)
    }

    /// The providers this build offers for discovery, setup and new work.
    pub fn offered() -> impl Iterator<Item = Self> {
        Self::all()
            .iter()
            .copied()
            .filter(|provider| provider.unavailable_reason().is_none())
    }

    /// Why a recognized provider cannot be used, independently of the saved installation settings.
    pub(crate) fn unavailable_reason(self) -> Option<&'static str> {
        (self == Self::Antigravity).then_some("The direct Google Antigravity connection is unavailable in this build. Choose another provider.")
    }

    pub(crate) fn require_available(self) -> Result<(), crate::WorkbenchError> {
        match self.unavailable_reason() {
            Some(reason) => Err(super::unavailable(reason)),
            None => Ok(()),
        }
    }

    /// The provider that files written before SPEC-021 name by its variant (`"Codex"`,
    /// `"ClaudeCode"`, `"OpenCode"`). Only reading uses it; every writer uses [`id`](Self::id).
    fn from_earlier_variant_name(name: &str) -> Option<Self> {
        match name {
            "Codex" => Some(Self::Codex),
            "ClaudeCode" => Some(Self::ClaudeCode),
            "OpenCode" => Some(Self::OpenCode),
            _ => None,
        }
    }

    /// The name shown to people.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Codex => "ChatGPT",
            Self::ClaudeCode => "Claude Code",
            Self::OpenCode => "OpenCode",
            Self::Antigravity => "Google Antigravity",
            #[cfg(test)]
            Self::Fake => "Fake provider",
        }
    }

    /// Whether the native connection supports discussion answers only.
    pub(super) fn answers_only(self) -> bool {
        self == Self::Antigravity
    }

    pub(super) fn require_action(
        self,
        intent: super::AgentActionIntent,
        worker: bool,
    ) -> Result<(), crate::WorkbenchError> {
        self.require_available()?;
        if self.answers_only() && (intent != super::AgentActionIntent::Answer || worker) {
            return Err(crate::WorkbenchError::InvalidInput("Google Antigravity answers questions. For edits or worker sessions, select a Gemini model through OpenCode.".into()));
        }
        Ok(())
    }

    /// Why this provider cannot run a turn in `mode`, or `None` when it can. Auto review needs the
    /// provider's own reviewer, which Codex and Claude Code have and OpenCode does not.
    pub fn mode_unavailable(self, mode: super::AgentMode) -> Option<String> {
        if let Some(reason) = self.unavailable_reason() {
            return Some(reason.into());
        }
        if self.answers_only() && mode != super::AgentMode::Ask {
            return Some("Google Antigravity answers questions in Ask mode. For edits, choose a Gemini model through OpenCode.".into());
        }
        let has_reviewer = match self {
            Self::Codex | Self::ClaudeCode => true,
            Self::OpenCode | Self::Antigravity => false,
            #[cfg(test)]
            Self::Fake => false,
        };
        (mode == super::AgentMode::AutoReview && !has_reviewer).then(|| {
            format!(
                "{} has no automatic reviewer. Choose Ask or Full access.",
                self.display_name()
            )
        })
    }

    /// Compact before next request (worker-context maintenance). Fresh context needs no provider
    /// action and is always available. Only Codex compacts a worker context within its job's turn;
    /// Claude Code and OpenCode compact a discussion's context only at once ([`Self::usage`]).
    pub fn compact_context(self) -> Capability {
        match self {
            Self::Codex => Capability::Available,
            // No compaction proof has passed for Claude Code (REQ-067.9, SCN-255).
            Self::ClaudeCode | Self::OpenCode | Self::Antigravity => Capability::Unavailable,
            #[cfg(test)]
            Self::Fake => Capability::Unavailable,
        }
    }

    /// Compact now for a context of this provider bound with `boundary` (`None` before it is
    /// bound): as the usage table says ([`Self::usage`]), except an OpenCode context, which can
    /// compact on the 2.x server (contract 2 of its boundary) and not over ACP (OpenCode 1.x).
    /// The context reading and Compact now's admission (`compaction`) both judge it here.
    pub fn compact_now(self, boundary: Option<&Value>) -> UsageActionSupport {
        match self {
            Self::OpenCode if boundary.is_some_and(|boundary| boundary["contract"] == 2) => {
                UsageActionSupport::Available
            }
            _ => self.usage().compact_now,
        }
    }

    /// Whether a session of this provider takes a message into its running turn (Steer now,
    /// SPEC-016 DD-13a), judged per session from the `capabilities` its start reported: Codex
    /// sessions always do (`turn/steer`); a Claude Code session does when it reports message
    /// lifecycle events (`msg_lifecycle_v1`), its delivery evidence; OpenCode sessions always do
    /// (over ACP another `session/prompt` joins the running agent loop and its response is the
    /// evidence; on the 2.x server a `steer` prompt is confirmed by `session.inbox.delivered`).
    /// The core never interrupts a turn to deliver a message.
    pub(super) fn steer_turn(self, capabilities: &[String]) -> Capability {
        match self {
            Self::Codex | Self::OpenCode => Capability::Available,
            Self::ClaudeCode if capabilities.iter().any(|c| c == "msg_lifecycle_v1") => {
                Capability::Available
            }
            Self::ClaudeCode | Self::Antigravity => Capability::Unavailable,
            #[cfg(test)]
            Self::Fake => Capability::Unavailable,
        }
    }

    /// Whether this provider can fork a session (SPEC-033 REQ-255.1, ADR-001): copy it under a
    /// new identity and leave the original unchanged, for a side chat's first turn.
    ///
    /// - Codex: when its app-server's protocol schema lists `thread/fork`. `codex_fork` is what
    ///   this process learned about the installed program from its last protocol check
    ///   ([`codex::provider_cache::ProviderCache::advertised_forks`]); `None` when no turn checked
    ///   it yet. An unchecked program is not known to lack it, so a fork is planned, and the turn
    ///   that opens the session checks the schema again and starts from the transcript when
    ///   `thread/fork` is not listed.
    /// - Claude Code: `--resume <id> --fork-session`, verified with the installed Claude Code
    ///   (T0 probe, D18).
    /// - Fake: forks in tests (`fake::ForkMode`). OpenCode: no fork as PeerSpec drives it.
    pub(super) fn fork_session(self, codex_fork: Option<bool>) -> Capability {
        match self {
            Self::Codex if codex_fork == Some(false) => Capability::Unavailable,
            Self::Codex | Self::ClaudeCode => Capability::Available,
            Self::OpenCode | Self::Antigravity => Capability::Unavailable,
            #[cfg(test)]
            Self::Fake => Capability::Available,
        }
    }

    /// Whether this provider can copy a session up to an earlier answer, for the first turn of a
    /// forked discussion ([`super::fork_start`]).
    ///
    /// - Codex: `thread/fork` with `lastTurnId`, when the installed program's schema lists it (an
    ///   unchecked program is planned like in [`Self::fork_session`]).
    /// - Claude Code: `--resume <id> --fork-session --resume-session-at <answer>`.
    /// - OpenCode 1.x: its server's `POST /session/{id}/fork`; a 2.x turn starts from the
    ///   transcript.
    pub(super) fn fork_at_answer(self, codex: Option<codex::ForkSupport>) -> Capability {
        match self {
            Self::Codex if codex.is_some_and(|support| !support.at_turn) => Capability::Unavailable,
            Self::Codex | Self::ClaudeCode | Self::OpenCode => Capability::Available,
            Self::Antigravity => Capability::Unavailable,
            #[cfg(test)]
            Self::Fake => Capability::Available,
        }
    }

    /// Whether a turn of this provider takes a steered message while an approval card waits for
    /// the person: OpenCode accepts another prompt on the session then (over ACP, and on the 2.x
    /// server, whose inbox delivers it at the loop's next step). Codex and
    /// Claude Code are not known to, so their turns keep refusing messages until the approval is
    /// answered.
    pub(super) fn steers_during_approval(self) -> bool {
        matches!(self, Self::OpenCode)
    }

    /// Why a session of this provider without [`Self::steer_turn`] has Steer now disabled; the
    /// message waits for the next turn instead (SPEC-016 A12).
    pub(super) fn steering_unavailable_reason(self) -> String {
        format!(
            "This {} session can't take messages during a turn. The message will be sent after the turn.",
            self.display_name()
        )
    }

    /// What the provider reports about usage and which usage actions it allows (SPEC-012 D2).
    /// Codex reports its last request's footprint, sometimes its window, and its account limits
    /// through a metadata read; Claude Code reports an approximate footprint, sometimes its
    /// window, its session cost, and limits only in the user's own runs (REQ-068.4). OpenCode
    /// reports its session cost when its model has a price. Codex (`thread/compact/start`) and
    /// Claude Code (its `/compact` command) compact now; OpenCode only on its 2.x server, so its
    /// row says no and a context reading of a server context says yes ([`Self::compact_now`]).
    pub fn usage(self) -> UsageCapabilities {
        use UsageActionSupport::{Available, Unavailable};
        use UsageActionUnavailable::NotOfferedByProvider;
        match self {
            Self::Codex => UsageCapabilities {
                provider: self,
                context_footprint: UsageSupport::Reported,
                context_window: UsageSupport::Partial,
                account_limits: UsageSupport::Reported,
                cost: UsageSupport::NotReported,
                refresh_limits: UsageActionSupport::Available,
                compact_now: Available,
            },
            Self::ClaudeCode => UsageCapabilities {
                provider: self,
                context_footprint: UsageSupport::Partial,
                context_window: UsageSupport::Partial,
                account_limits: UsageSupport::Partial,
                cost: UsageSupport::Reported,
                refresh_limits: Unavailable {
                    reason: NotOfferedByProvider,
                },
                compact_now: Available,
            },
            Self::OpenCode | Self::Antigravity => UsageCapabilities {
                provider: self,
                context_footprint: UsageSupport::Partial,
                context_window: UsageSupport::Partial,
                account_limits: UsageSupport::NotReported,
                cost: UsageSupport::Partial,
                refresh_limits: Unavailable {
                    reason: NotOfferedByProvider,
                },
                compact_now: Unavailable {
                    reason: NotOfferedByProvider,
                },
            },
            #[cfg(test)]
            Self::Fake => UsageCapabilities {
                provider: self,
                context_footprint: UsageSupport::NotReported,
                context_window: UsageSupport::NotReported,
                account_limits: UsageSupport::NotReported,
                cost: UsageSupport::NotReported,
                refresh_limits: Unavailable {
                    reason: NotOfferedByProvider,
                },
                compact_now: Unavailable {
                    reason: NotOfferedByProvider,
                },
            },
        }
    }

    /// How PeerSpec signs this provider in and out in the app (SPEC-021 D3, REQ-135.2,
    /// `Workbench::sign_in_provider`): Codex through its app-server's own browser and API-key
    /// logins; `None` for a provider that offers no in-app login.
    pub(super) fn account_adapter(self) -> Option<AccountAdapter> {
        match self {
            Self::Codex => Some(AccountAdapter::Codex),
            Self::ClaudeCode | Self::OpenCode | Self::Antigravity => None,
            #[cfg(test)]
            Self::Fake => None,
        }
    }

    /// How a person signs in to this provider (SPEC-021 D3): in the app when it has an
    /// [account adapter](Self::account_adapter); Claude Code offers its own command to copy
    /// (REQ-135.3). With an API key: Codex takes a pasted key through its own key login; Claude
    /// Code signs in to an Anthropic Console account with its own command, which creates and
    /// stores the key itself, so no key passes through PeerSpec.
    pub fn sign_in_support(self) -> SignInSupport {
        SignInSupport {
            in_app: self.account_adapter().is_some(),
            command: match self {
                Self::ClaudeCode => Some("claude auth login".into()),
                Self::OpenCode => Some("opencode auth login".into()),
                Self::Codex | Self::Antigravity => None,
                #[cfg(test)]
                Self::Fake => None,
            },
            api_key: match self {
                Self::Codex => ApiKeySignIn::InApp,
                Self::Antigravity => ApiKeySignIn::NotOffered,
                Self::ClaudeCode => ApiKeySignIn::Command {
                    command: "claude auth login --console".into(),
                },
                Self::OpenCode => ApiKeySignIn::Command {
                    command: "opencode auth login".into(),
                },
                #[cfg(test)]
                Self::Fake => ApiKeySignIn::NotOffered,
            },
        }
    }

    /// What confines this provider's commands on this OS (SPEC-021 D10, REQ-142), from what the
    /// core enforces for sandboxed modes: Codex's sandbox is checked on request
    /// (`containment_status`) and unverified on Linux; Claude Code uses its sandbox where
    /// available. Native exceptions and Full access can run outside those sandboxes.
    pub fn protection(self) -> ProviderProtection {
        match self {
            Self::Codex => match platform::HOST_OS {
                platform::HostOs::Linux => ProviderProtection::Unsupported,
                platform::HostOs::Macos | platform::HostOs::Windows => {
                    ProviderProtection::Sandboxed {
                        check: ProtectionCheck::OnRequest,
                    }
                }
            },
            Self::ClaudeCode => match platform::command_sandbox() {
                Some(_) => ProviderProtection::Sandboxed {
                    check: ProtectionCheck::AtTurnStart,
                },
                None => ProviderProtection::Unconfined,
            },
            Self::OpenCode => ProviderProtection::Unconfined,
            Self::Antigravity => ProviderProtection::NoCommands,
            #[cfg(test)]
            Self::Fake => ProviderProtection::Unconfined,
        }
    }
}

/// How a turn's agent can change its workspace, as a Request edit turn's instructions state it
/// (SPEC-016 DD-07, A7). The provider's launch policy selects the command capabilities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EditingMeans {
    /// The provider's own file-editing tools only; it cannot delete or rename files.
    EditTools,
    /// Edit tools and normally sandboxed commands. A native approval can allow an exception.
    ConfinedCommands,
    /// Edit tools and commands that run with the user's account access.
    UnconfinedCommands,
}

/// One model of one provider: what a choice, a configuration, a run and a worker override name.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ModelRef {
    pub provider: ProviderKind,
    pub model_id: String,
}

impl ModelRef {
    /// A Codex model.
    pub fn codex(model_id: impl Into<String>) -> Self {
        Self {
            provider: ProviderKind::Codex,
            model_id: model_id.into(),
        }
    }

    /// The stored author of a message this model produced (`<provider>:<model>`).
    pub(crate) fn author(&self) -> String {
        format!("{}:{}", self.provider.id(), self.model_id)
    }
}

/// Reads a model stored before schema 12 at `pointer` of `value`: a bare string there was a Codex
/// model identifier, because Codex was the only provider, and becomes its [`ModelRef`]. A value in
/// the current form, or `null`, is left unchanged; anything else fails the read that follows.
///
/// Used where stored records cannot be rewritten by the schema 12 upgrade: immutable admissions
/// (their digest covers the stored text) and personal JSON files beside the database.
pub(crate) fn legacy_model(value: &mut Value, pointer: &str) {
    if let Some(slot) = value.pointer_mut(pointer)
        && let Some(model) = slot.as_str()
    {
        *slot = serde_json::json!({"provider": ProviderKind::Codex, "model_id": model});
    }
}

/// Schema 11 → 12: every mutable stored record that named a bare model string names its Codex
/// [`ModelRef`] instead, so later reads need no legacy path: run snapshots (requested and
/// effective model), the legacy settings row, the Single worker's recorded configuration and its
/// override in the editing options, and the composer choice of discussions and drafts. Records
/// that cannot be rewritten are read with [`legacy_model`].
///
/// The worker configuration is compared as text to decide whether the worker context rotates
/// (`scheduling::context`); `json_set` keeps the member order of serde's output, so an unchanged
/// configuration still matches.
pub(super) fn upgrade_to_12(
    connection: &rusqlite::Connection,
) -> Result<(), crate::WorkbenchError> {
    for (table, column, path) in [
        ("agent_runs", "snapshot", "$.requested_model"),
        ("agent_runs", "snapshot", "$.effective_model"),
        ("agent_settings", "configuration", "$.model"),
        ("editing_specs", "worker_configuration", "$.model"),
        ("editing_defaults", "options", "$.worker_model"),
        ("editing_specs", "options", "$.worker_model"),
        ("conversations", "composer_preferences", "$.model.model"),
        ("drafts", "composer_preferences", "$.model.model"),
    ] {
        connection.execute(
            &format!(
                "UPDATE {table} SET {column}=json_set({column},'{path}',json_object('provider','codex','model_id',json_extract({column},'{path}'))) WHERE json_type({column},'{path}')='text'"
            ),
            [],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn provider_ids_round_trip_and_unknown_ids_are_refused() {
        assert_eq!(ProviderKind::Codex.display_name(), "ChatGPT");
        assert_eq!(ProviderKind::Codex.id(), "codex");
        assert_eq!(
            serde_json::from_value::<ProviderKind>(json!("Codex")).unwrap(),
            ProviderKind::Codex
        );
        for kind in ProviderKind::all() {
            assert_eq!(ProviderKind::from_id(kind.id()), Some(*kind));
        }
        assert_eq!(ProviderKind::from_id("other"), None);
        assert_eq!(
            serde_json::from_value::<ProviderKind>(json!("antigravity")).unwrap(),
            ProviderKind::Antigravity
        );
        assert!(!ProviderKind::offered().any(|kind| kind == ProviderKind::Antigravity));
        assert_eq!(ProviderKind::from_id("Codex"), None);
        // SPEC-021 REQ-143.2: the wire form is the stored identifier. Files written before it hold
        // the variant names, which still read.
        for kind in ProviderKind::all() {
            assert_eq!(serde_json::to_value(kind).unwrap(), json!(kind.id()));
        }
        assert_eq!(
            serde_json::from_value::<ProviderKind>(json!("claude")).unwrap(),
            ProviderKind::ClaudeCode
        );
        assert_eq!(
            serde_json::from_value::<ProviderKind>(json!("ClaudeCode")).unwrap(),
            ProviderKind::ClaudeCode
        );
        assert!(serde_json::from_value::<ProviderKind>(json!("Claude")).is_err());
    }

    /// SPEC-012 D2: every provider answers; only Codex offers Refresh limits, Codex and Claude
    /// Code offer Compact now (OpenCode per context), and Claude Code reports nothing fully.
    #[test]
    fn usage_capabilities_follow_the_provider_table() {
        let codex = ProviderKind::Codex.usage();
        assert_eq!(codex.refresh_limits, UsageActionSupport::Available);
        assert_eq!(codex.account_limits, UsageSupport::Reported);
        assert_eq!(codex.cost, UsageSupport::NotReported);
        assert_eq!(
            ProviderKind::ClaudeCode.usage().cost,
            UsageSupport::Reported
        );
        assert_eq!(ProviderKind::OpenCode.usage().cost, UsageSupport::Partial);
        assert_eq!(codex.compact_now, UsageActionSupport::Available);
        assert_eq!(
            serde_json::to_value(ProviderKind::OpenCode.usage().compact_now).unwrap(),
            json!({"Unavailable": {"reason": "NotOfferedByProvider"}})
        );
        let claude = ProviderKind::ClaudeCode.usage();
        assert_eq!(
            claude.refresh_limits,
            UsageActionSupport::Unavailable {
                reason: UsageActionUnavailable::NotOfferedByProvider
            }
        );
        assert_eq!(claude.context_footprint, UsageSupport::Partial);
        assert_eq!(claude.compact_now, UsageActionSupport::Available);
        assert_eq!(
            ProviderKind::Fake.usage().context_footprint,
            UsageSupport::NotReported
        );
    }

    #[test]
    fn model_refs_have_one_wire_form_and_legacy_strings_are_codex() {
        let model = ModelRef::codex("gpt-5.1-codex");
        assert_eq!(
            serde_json::to_value(&model).unwrap(),
            json!({"provider": "codex", "model_id": "gpt-5.1-codex"})
        );
        assert!(serde_json::from_value::<ModelRef>(json!("gpt-5.1-codex")).is_err());
        let mut stored = json!({"configuration": {"model": "gpt-5.1-codex"}, "other": null});
        legacy_model(&mut stored, "/configuration/model");
        legacy_model(&mut stored, "/other");
        legacy_model(&mut stored, "/missing");
        assert_eq!(stored["configuration"]["model"], json!(model));
        assert_eq!(stored["other"], Value::Null);
        assert_eq!(model.author(), "codex:gpt-5.1-codex");
    }
}
