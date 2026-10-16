//! Stable product values; provider-private thread identifiers never enter native presentation.
use super::{ModelRef, ProviderKind};
use serde::{Deserialize, Serialize};

/// Explicit discussion actions separate answering from authoring immutable review suggestions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum AgentActionIntent {
    Answer,
    RequestEdit,
    /// Uses the personal session to prepare an explicit, reviewable worker handoff without source edits.
    PrepareWorkerRequest,
}

/// Retained action metadata names the exact posted human message version in an immutable capture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentAction {
    pub intent: AgentActionIntent,
    pub trigger_message_id: String,
    pub trigger_message_version: i64,
}

/// Explicit personal provider selection, persisted independently of discussion drafts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentConfiguration {
    /// The Codex executable, whichever provider the model belongs to; Claude Code's executable is
    /// in [`ClaudeCodeSettings`] (SPEC-010 E12).
    pub executable_path: String,
    /// The default model; its provider runs turns that do not choose another (D22).
    pub model: ModelRef,
    pub reasoning_effort: String,
    /// Allows configured direct MCP servers in provider sessions.
    #[serde(default = "enabled_by_default")]
    pub mcp_servers_enabled: bool,
    /// Allows installed Codex plugins and their bundled capabilities in provider sessions.
    #[serde(default = "enabled_by_default")]
    pub plugins_enabled: bool,
    /// Allows the Codex skills catalog and skill invocation in provider sessions.
    #[serde(default = "enabled_by_default")]
    pub skills_enabled: bool,
    /// Opt-in troubleshooting output for newly started provider processes.
    #[serde(default)]
    pub debug_diagnostics: bool,
}

impl AgentConfiguration {
    /// The model-independent switches of this selection.
    pub fn switches(&self) -> AgentSwitches {
        AgentSwitches {
            mcp_servers_enabled: self.mcp_servers_enabled,
            plugins_enabled: self.plugins_enabled,
            skills_enabled: self.skills_enabled,
            debug_diagnostics: self.debug_diagnostics,
        }
    }

    /// This selection with `switches` in place of its own.
    pub fn with_switches(self, switches: AgentSwitches) -> Self {
        Self {
            mcp_servers_enabled: switches.mcp_servers_enabled,
            plugins_enabled: switches.plugins_enabled,
            skills_enabled: switches.skills_enabled,
            debug_diagnostics: switches.debug_diagnostics,
            ..self
        }
    }
}

/// The provider switches of `settings.toml` that do not depend on a model: the integrations
/// provider sessions may use and the diagnostics output. They are saved on their own
/// ([`crate::Workbench::save_agent_switches`]), so they work before a default model is chosen.
/// Every provider spawn applies them (turns, refinement, discovery, skill listing); an
/// [`AgentConfiguration`] carries the same four values for the turns that use it.
///
/// [`Default`] is the state of a store that never saved them: integrations on, diagnostics off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentSwitches {
    /// Allows configured direct MCP servers in provider sessions.
    pub mcp_servers_enabled: bool,
    /// Allows installed Codex plugins and their bundled capabilities in provider sessions.
    pub plugins_enabled: bool,
    /// Allows the Codex skills catalog and skill invocation in provider sessions.
    pub skills_enabled: bool,
    /// Opt-in troubleshooting output for newly started provider processes.
    pub debug_diagnostics: bool,
}

impl Default for AgentSwitches {
    fn default() -> Self {
        Self {
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
            debug_diagnostics: false,
        }
    }
}

/// The Claude Code section of `settings.toml` (`[provider.claude]`, SPEC-010 E12). Codex keeps
/// its own fields in `[provider]`; a file without this section reads as [`Default`]: Claude Code
/// off, its executable found by detection.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ClaudeCodeSettings {
    /// Whether Claude Code's models are offered and its turns may start. A turned-off provider
    /// starts no process, detection or turn (REQ-063.1).
    pub enabled: bool,
    /// An absolute path to the native `claude` executable chosen by the user; `None` uses
    /// detection.
    pub executable_path: Option<String>,
}

/// The "Allow Claude Code to run commands" setting for Settings (SPEC-016 DD-08, changed
/// 2026-10-14): offered on every OS, on unless the user turns it off, applied from the next
/// Claude Code turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ClaudeCodeCommands {
    /// Whether Claude Code turns in a workspace get Bash besides Edit and Write.
    pub enabled: bool,
    /// Whether this OS has Claude Code's command sandbox, which confines the commands' writes to
    /// the workspace and temporary folders. `false` (Windows): commands run unconfined and can
    /// change anything the user can, including the repository, outside review.
    pub sandboxed: bool,
}

/// The Codex section of `settings.toml` (`[provider.codex]`, SPEC-010 E14). Every provider is
/// optional. A file without this section reads as [`Default`] (Codex on, executable found by
/// detection) except that a legacy `[provider]` `executable_path` stays the saved path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CodexSettings {
    /// Whether Codex's models are offered and its processes may start. A turned-off provider
    /// starts no process, discovery or proof (REQ-063.1).
    pub enabled: bool,
    /// An absolute path to the native `codex` executable chosen by the user; `None` uses
    /// detection. The `executable_path` of [`AgentConfiguration`] mirrors the resolved executable
    /// for older builds; resolution reads this field.
    pub executable_path: Option<String>,
}

impl Default for CodexSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            executable_path: None,
        }
    }
}

/// What Peer Spec found of one provider's installation (REQ-063.2). Reading it starts the
/// provider's version check (for Claude Code also its sign-in check) only while the provider is
/// turned on; only the sign-in state and method are read, never the account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ProviderStatus {
    pub provider: ProviderKind,
    /// Whether the provider is turned on in Settings.
    pub enabled: bool,
    /// The executable that was checked; `None` when it is turned off or none was found.
    pub executable_path: Option<String>,
    /// The version the executable reported.
    pub version: Option<String>,
    pub state: InstallState,
}

/// The availability of one provider for turns.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum InstallState {
    /// Turned off in Settings; nothing was started.
    Disabled,
    /// Installed, at least the minimum version and, where the provider has one, signed in.
    Ready,
    /// No native executable was found, or the saved path is not one.
    NotInstalled,
    /// The provider reports no sign-in; sign in through the provider itself.
    NotSignedIn,
    /// Older than the oldest version this Peer Spec supports.
    TooOld { minimum: String },
    /// Installed but could not be checked (the program failed or its report was not understood).
    Unavailable { reason: String },
}

/// Existing saved provider selections predate capability switches and must retain their behavior.
fn enabled_by_default() -> bool {
    true
}
/// One supported model of one provider and its exact advertised reasoning choices. Models of
/// every registered provider share one selector (SCN-235).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentModel {
    pub provider: ProviderKind,
    pub id: String,
    pub display_name: String,
    pub description: String,
    pub reasoning_efforts: Vec<String>,
    pub default_reasoning_effort: String,
}
impl AgentModel {
    /// Whether this entry describes `model`.
    pub fn is(&self, model: &ModelRef) -> bool {
        self.provider == model.provider && self.id == model.model_id
    }
}
/// Explicit setup result; absence or verification failure never starts a turn.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentSetup {
    pub executable_path: String,
    pub available: bool,
    pub diagnostic: Option<String>,
    pub models: Vec<AgentModel>,
    pub configuration: Option<AgentConfiguration>,
    /// The installation of every registered provider as this discovery found it; a turned-off
    /// provider is `Disabled` and was not started.
    pub providers: Vec<ProviderStatus>,
}
/// Durable execution state. Terminal states cannot accept clarification answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum AgentRunStatus {
    Preparing,
    Running,
    WaitingForAnswers,
    Completed,
    Stopped,
    Failed,
    Interrupted,
    Queued,
    Applying,
}
impl AgentRunStatus {
    pub fn is_active(self) -> bool {
        matches!(
            self,
            Self::Preparing | Self::Running | Self::WaitingForAnswers | Self::Applying
        )
    }

    /// The turn ended without a confirmed outcome for a reason other than the person's Stop: it
    /// failed, or its owner stopped before the outcome was confirmed (`Interrupted`). The SQL form
    /// is [`ENDED_WITHOUT_RESULT`](super::run_summaries::ENDED_WITHOUT_RESULT).
    pub fn ended_without_result(self) -> bool {
        matches!(self, Self::Failed | Self::Interrupted)
    }

    /// The turn ended and no answer will follow: it failed, was stopped or was interrupted.
    pub fn ended_without_answer(self) -> bool {
        self.ended_without_result() || self == Self::Stopped
    }
}
/// A provider option is untrusted text presented without executing it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentQuestionOption {
    pub label: String,
    pub description: String,
}
/// A bounded clarification question with its provider-owned identity.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentQuestion {
    pub id: String,
    pub header: String,
    pub question: String,
    pub options: Vec<AgentQuestionOption>,
    pub is_secret: bool,
    #[serde(default = "legacy_question_flag")]
    pub is_other: bool,
}
/// A live request belongs to exactly one originating run and provider turn.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentQuestionRequest {
    pub request_id: String,
    pub questions: Vec<AgentQuestion>,
    #[serde(default = "legacy_question_flag")]
    pub is_blocking: bool,
    /// Async message questions receive answers as explicit user messages, not RPC responses.
    #[serde(default)]
    pub is_async_message: bool,
}
/// Explicit submitted text; empty or stale answers are never inferred as consent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct AgentAnswer {
    pub question_id: String,
    pub answers: Vec<String>,
}
/// Distinguishes local admission from confirmed provider delivery or a posted-only response.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum AgentAnswerDelivery {
    Queued,
    Delivered,
    Uncertain,
    Posted,
}

/// Versioned local input for one immutable question request; submission is a separate operation.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentQuestionDraft {
    pub run_id: String,
    pub request: AgentQuestionRequest,
    pub revision: i64,
    pub answers: Vec<AgentAnswer>,
    pub submitted: bool,
    pub is_live: bool,
    pub delivery: Option<AgentAnswerDelivery>,
    pub answer_message_id: Option<String>,
}
/// Capture publication is separate from admission; Pending never supplies source evidence to a provider.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum AgentCaptureState {
    Pending,
    Ready { digest: String },
}
impl AgentCaptureState {
    /// Only published captures can supply a digest to source review or provider result verification.
    pub fn digest(&self) -> Result<&str, crate::WorkbenchError> {
        match self {
            Self::Ready { digest } => Ok(digest),
            Self::Pending => Err(crate::WorkbenchError::Conflict(
                "The run capture has not been published.".into(),
            )),
        }
    }
}
/// Native snapshot retains its originating identities through navigation and provider loss.
///
/// Exactly one of `specification_id` and `project_id` names the run's owner, the owner of its
/// discussion when it was admitted ([`Self::owner`]; SPEC-014 DD-01). Snapshots written before
/// project discussions have only a specification and read unchanged.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentRun {
    pub run_id: String,
    pub conversation_id: String,
    pub specification_id: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    pub captured_message_version: i64,
    pub context_id: String,
    pub status: AgentRunStatus,
    pub requested_model: ModelRef,
    pub requested_reasoning_effort: String,
    pub effective_model: Option<ModelRef>,
    pub effective_reasoning_effort: Option<String>,
    pub provisional_text: String,
    pub error: Option<String>,
    pub question_request: Option<AgentQuestionRequest>,
    pub capture: AgentCaptureState,
    /// Workspace files the turn's derived proposal left out, with the reason (SPEC-016
    /// REQ-101.2); set when the completed result is committed.
    #[serde(default)]
    pub excluded_files: Vec<super::workspace::ExcludedFile>,
    /// Workspace paths the synchronization before this turn discarded (REQ-102.2): unfinished
    /// edits of a stopped turn, an Ask turn's writes, stray writes. Set by turn preparation.
    #[serde(default)]
    pub discarded_files: Vec<String>,
    /// What happened to the context's workspace since its previous turn (REQ-102.7), and the
    /// `MayContainRejected` note of this turn's own proposal (REQ-102.6).
    #[serde(default)]
    pub workspace_notes: Vec<super::workspace::WorkspaceNote>,
}

impl AgentRun {
    /// The rejected proposal whose edits this run's proposal may still contain (REQ-102.6).
    pub fn may_contain_rejected(&self) -> Option<&str> {
        self.workspace_notes.iter().find_map(|note| match note {
            super::workspace::WorkspaceNote::MayContainRejected { proposal_id } => {
                Some(proposal_id.as_str())
            }
            _ => None,
        })
    }

    /// The specification or project the run belongs to. A snapshot naming neither or both is a
    /// damaged record (`RecoveryRequired`); no build writes one.
    pub fn owner(&self) -> Result<crate::conversations::DiscussionOwner, crate::WorkbenchError> {
        crate::conversations::DiscussionOwner::from_columns(
            self.specification_id.as_deref(),
            self.project_id.as_deref(),
        )
    }

    /// The run's specification, for specification-only paths (editing queues, workers, edit
    /// publication); a project run is refused with `Conflict`, never defaulted.
    pub(crate) fn require_specification(&self) -> Result<&str, crate::WorkbenchError> {
        self.specification_id
            .as_deref()
            .ok_or_else(crate::conversations::specification_required)
    }
}

/// Durable steering acknowledgement; queued or sending never implies model delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum AgentSteeringStatus {
    Queued,
    Sending,
    Delivered,
    Rejected,
    Uncertain,
}

/// Exact posted comment and delivery status for an explicit, idempotent steering request.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentSteering {
    pub request_id: String,
    pub run_id: String,
    pub message_id: String,
    pub message_version: i64,
    pub status: AgentSteeringStatus,
    pub detail: Option<String>,
}

/// Older retained questions were blocking and permitted free-form answers.
fn legacy_question_flag() -> bool {
    true
}
