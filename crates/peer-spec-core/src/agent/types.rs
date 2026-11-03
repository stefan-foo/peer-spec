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

/// The resolved provider configuration of one turn: the model, reasoning effort, Codex executable
/// and session switches an admission freezes in its input (REQ-054.2), and the Settings default
/// read back with the same resolution. It is not the settings file's shape: `settings.toml` keeps
/// the default model in `[provider]` and Codex's executable and integration switches in
/// `[provider.codex]` ([`CodexSettings`]); a turn resolves them into this value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentConfiguration {
    /// The resolved Codex executable, whichever provider the model belongs to; Claude Code's
    /// executable is in [`ClaudeCodeSettings`] (SPEC-010 E12).
    pub executable_path: String,
    /// The model; its provider runs the turn (D22).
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
    /// The session switches this configuration applies to provider spawns.
    pub(crate) fn switches(&self) -> SessionSwitches {
        SessionSwitches {
            mcp_servers_enabled: self.mcp_servers_enabled,
            plugins_enabled: self.plugins_enabled,
            skills_enabled: self.skills_enabled,
            debug_diagnostics: self.debug_diagnostics,
        }
    }
}

/// The switches every provider spawn applies (turns, refinement, discovery, skill listing),
/// resolved from Codex's integration switches ([`CodexSettings`]) and the shared diagnostics
/// switch ([`AgentSwitches`]), or taken from a turn's frozen [`AgentConfiguration`]. Settings
/// shows them and saves one at a time ([`crate::Workbench::save_session_switch`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SessionSwitches {
    /// Allows configured direct MCP servers in provider sessions.
    pub mcp_servers_enabled: bool,
    /// Allows installed Codex plugins and their bundled capabilities in provider sessions.
    pub plugins_enabled: bool,
    /// Allows the Codex skills catalog and skill invocation in provider sessions.
    pub skills_enabled: bool,
    /// Opt-in troubleshooting output for newly started provider processes.
    pub debug_diagnostics: bool,
}

impl SessionSwitches {
    /// The switches of `codex`'s section with the shared `switches`.
    pub(crate) fn resolve(codex: &CodexSettings, switches: AgentSwitches) -> Self {
        Self {
            mcp_servers_enabled: codex.mcp_servers_enabled,
            plugins_enabled: codex.plugins_enabled,
            skills_enabled: codex.skills_enabled,
            debug_diagnostics: switches.debug_diagnostics,
        }
    }
}

#[cfg(test)]
impl Default for SessionSwitches {
    /// The switches of a store without settings: integrations on, diagnostics off.
    fn default() -> Self {
        Self::resolve(&CodexSettings::default(), AgentSwitches::default())
    }
}

/// One of the [`SessionSwitches`], named as its field, so Settings saves a switch without
/// knowing which section of `settings.toml` holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum SessionSwitch {
    McpServersEnabled,
    PluginsEnabled,
    SkillsEnabled,
    DebugDiagnostics,
}

/// The part of every provider's section that says whether it runs and which program
/// (SPEC-021 REQ-139.2), read and saved on its own ([`crate::Workbench::save_provider_program`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ProviderProgram {
    /// Whether the provider's models are offered and its processes may start (REQ-063.1).
    pub enabled: bool,
    /// An absolute path to the provider's native executable chosen by the person; `None` uses
    /// detection.
    pub executable_path: Option<String>,
}

/// The switches of `settings.toml`'s `[provider]` section that belong to no single provider and
/// need no default model; saved a switch at a time ([`crate::Workbench::save_session_switch`]).
/// Provider-specific switches live in that provider's section (Codex's in [`CodexSettings`]).
///
/// [`Default`] is the state of a store without settings: diagnostics off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentSwitches {
    /// Opt-in troubleshooting output for newly started provider processes.
    pub debug_diagnostics: bool,
}

/// The Claude Code section of `settings.toml` (`[provider.claude]`, SPEC-010 E12). A store
/// without a settings file reads as [`Default`]: Claude Code off, its executable found by
/// detection.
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

/// Who answers an agent's requests outside its provider's rules (commands that need the network
/// or run where no sandbox confines them, writes outside the working folder, tools no rule
/// allows). Each provider has a default mode (`[provider.*] mode` in `settings.toml`, default
/// [`Self::Ask`]); a discussion may override it (`ComposerPreferences::mode`).
///
/// At every mode the agent reads anywhere except the credential paths and Peer Spec's store, and
/// Peer Spec's own and the extensions' tools never ask.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum AgentMode {
    /// The person answers each request with an approval card, unless the discussion allows
    /// unconfined commands (`ComposerPreferences::commands_allowed`).
    #[default]
    Ask,
    /// The provider's own reviewer answers: Codex's `auto_review` approvals reviewer, Claude
    /// Code's auto mode. A provider without one does not offer it
    /// ([`ProviderKind::mode_unavailable`]).
    AutoReview,
    /// Nobody is asked: Peer Spec allows what reaches it, and an action the provider's sandbox
    /// blocks fails with the agent told. Specification changes are always applied directly.
    FullAccess,
}

impl AgentMode {
    /// The name shown to people.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Ask => "Ask",
            Self::AutoReview => "Auto review",
            Self::FullAccess => "Full access",
        }
    }
}

/// A provider's default mode for Settings: the saved mode and the modes the provider offers, in
/// menu order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ProviderModes {
    pub mode: AgentMode,
    pub offered: Vec<AgentMode>,
}

impl ProviderModes {
    /// `provider`'s modes with `mode` saved.
    pub(in crate::agent) fn new(provider: ProviderKind, mode: AgentMode) -> Self {
        Self {
            mode,
            offered: [AgentMode::Ask, AgentMode::AutoReview, AgentMode::FullAccess]
                .into_iter()
                .filter(|offered| provider.mode_unavailable(*offered).is_none())
                .collect(),
        }
    }
}

/// What happens to an agent's changes of a specification's folder. The default for new
/// discussions is `[agent] specification_changes` in `settings.toml` ([`Self::Review`] in a fresh
/// store); a discussion may override it (`ComposerPreferences::specification_changes`). It means
/// nothing outside a specification: a project discussion changes its project directly.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum SpecificationChanges {
    /// The agent edits the context's private copy, whose change becomes a proposal the person
    /// accepts or rejects.
    #[default]
    Review,
    /// The agent edits the specification's files in place, and each turn's change is recorded
    /// for Undo (SPEC-035 D5, `agent::in_place`).
    ApplyDirectly,
}

/// The effective pair a turn runs with: its [`AgentMode`] and its [`SpecificationChanges`],
/// resolved from the discussion's overrides and the defaults when the turn is admitted and kept
/// for its whole run (frozen in its admission input), so a change applies from the next turn.
/// Full access always applies specification changes directly ([`Self::new`]).
///
/// Stored in a capture as `{"mode": ..., "specification_changes": ...}`. A capture admitted
/// before the two choices were separate holds one level (`"review_changes"`,
/// `"edit_automatically"` or `"full_access"`), read as the same pair.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize)]
pub struct Access {
    mode: AgentMode,
    specification_changes: SpecificationChanges,
}

impl Access {
    /// The pair of `mode` and `specification_changes`; full access applies specification changes
    /// directly whatever was chosen.
    pub fn new(mode: AgentMode, specification_changes: SpecificationChanges) -> Self {
        Self {
            mode,
            specification_changes: if mode == AgentMode::FullAccess {
                SpecificationChanges::ApplyDirectly
            } else {
                specification_changes
            },
        }
    }

    pub fn mode(self) -> AgentMode {
        self.mode
    }

    pub fn specification_changes(self) -> SpecificationChanges {
        self.specification_changes
    }

    /// Whether the agent edits the real files (D5): specification changes are applied directly.
    /// Two kinds of turn still edit a copy then: a specification's editing worker, whose change
    /// is applied when the turn ends, and design variations, which wait for Keep this.
    pub fn edits_in_place(self) -> bool {
        self.specification_changes == SpecificationChanges::ApplyDirectly
    }

    /// Whether requests outside the provider's rules run without anyone asked.
    pub fn is_full(self) -> bool {
        self.mode == AgentMode::FullAccess
    }

    /// The access of a turn started by another person's request (their message approved by the
    /// owner, or taken without asking): the mode becomes Ask, so another person never runs
    /// commands on this device without its approval cards, nor lets a reviewer decide them;
    /// specification changes stay.
    pub(crate) fn for_another_persons_request(self) -> Self {
        Self {
            mode: AgentMode::Ask,
            ..self
        }
    }
}

/// SPEC-035's three levels as pairs, which tests name.
#[cfg(test)]
impl Access {
    /// Ask, reviewing specification changes.
    pub(crate) const REVIEW: Self = Self {
        mode: AgentMode::Ask,
        specification_changes: SpecificationChanges::Review,
    };
    /// Ask, applying specification changes directly.
    pub(crate) const APPLY_DIRECTLY: Self = Self {
        mode: AgentMode::Ask,
        specification_changes: SpecificationChanges::ApplyDirectly,
    };
    /// Full access, which applies specification changes directly.
    pub(crate) const FULL: Self = Self {
        mode: AgentMode::FullAccess,
        specification_changes: SpecificationChanges::ApplyDirectly,
    };
}

impl<'de> Deserialize<'de> for Access {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        /// A capture's access: the pair, or the one level of a capture admitted before the pair.
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Stored {
            Pair {
                mode: AgentMode,
                specification_changes: SpecificationChanges,
            },
            Level(Level),
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "snake_case")]
        enum Level {
            ReviewChanges,
            EditAutomatically,
            FullAccess,
        }
        Ok(match Stored::deserialize(deserializer)? {
            Stored::Pair {
                mode,
                specification_changes,
            } => Self::new(mode, specification_changes),
            Stored::Level(Level::ReviewChanges) => Self::default(),
            Stored::Level(Level::EditAutomatically) => {
                Self::new(AgentMode::Ask, SpecificationChanges::ApplyDirectly)
            }
            Stored::Level(Level::FullAccess) => {
                Self::new(AgentMode::FullAccess, SpecificationChanges::ApplyDirectly)
            }
        })
    }
}

/// The Codex section of `settings.toml` (`[provider.codex]`, SPEC-010 E14, SPEC-021 REQ-139.2):
/// whether Codex is on, its executable and its integration switches. A store without a settings
/// file reads as [`Default`]: Codex on, executable found by detection, integrations on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CodexSettings {
    /// Whether Codex's models are offered and its processes may start. A turned-off provider
    /// starts no process, discovery or proof (REQ-063.1).
    pub enabled: bool,
    /// An absolute path to the native `codex` executable chosen by the user; `None` uses
    /// detection. Every reader resolves it by the one executable rule.
    pub executable_path: Option<String>,
    /// Allows configured direct MCP servers in Codex sessions.
    pub mcp_servers_enabled: bool,
    /// Allows installed Codex plugins and their bundled capabilities in Codex sessions.
    pub plugins_enabled: bool,
    /// Allows the Codex skills catalog and skill invocation in Codex sessions.
    pub skills_enabled: bool,
}

impl Default for CodexSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            executable_path: None,
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: true,
        }
    }
}

/// What Peer Spec found of one provider's installation (REQ-063.2, SPEC-021 REQ-139.1): one shape
/// for every provider, so an interface decides by these fields, not by the provider's name.
/// Reading it starts the provider's checks only while the provider is turned on; only the sign-in
/// state and method are read, never a credential or the account's address.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ProviderStatus {
    pub provider: ProviderKind,
    /// The provider's name as people read it ([`ProviderKind::display_name`]).
    pub display_name: &'static str,
    /// Whether the provider is turned on in Settings.
    pub enabled: bool,
    /// The executable that was checked; `None` when it is turned off or none was found.
    pub executable_path: Option<String>,
    /// The version the executable reported.
    pub version: Option<String>,
    /// The readiness verdict for turns.
    pub state: InstallState,
    /// What the provider's program reported about its sign-in; `Unknown` when it was not read.
    pub sign_in: SignInState,
    /// How a person signs in to this provider; the same for every status of the provider.
    pub sign_in_support: SignInSupport,
    /// What confines this provider's commands on this computer; known without starting anything.
    pub protection: ProviderProtection,
    /// Where the models this status's discovery listed came from (SPEC-021 REQ-140.2): Codex
    /// lists only what its program advertises; Claude Code falls back to Peer Spec's curated list
    /// when its program's list cannot be read, and says why.
    pub model_source: ModelSource,
}

/// Where a provider's listed models came from (SPEC-021 D7, REQ-140.2), so the Models page and the
/// provider's details can say so without knowing the provider.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ModelSource {
    /// Read from the installed program.
    Program,
    /// Peer Spec's curated list, because the program's own list could not be read; `reason` is
    /// the failure, for the provider's details.
    Curated { reason: String },
}

impl ProviderStatus {
    /// The status of `provider` with its static facts ([`SignInSupport`], [`ProviderProtection`]).
    /// Its models count as the program's ([`ModelSource::Program`]); a provider whose discovery
    /// fell back to a curated list replaces [`Self::model_source`].
    pub(crate) fn new(
        provider: ProviderKind,
        enabled: bool,
        executable_path: Option<String>,
        version: Option<String>,
        state: InstallState,
        sign_in: SignInState,
    ) -> Self {
        Self {
            provider,
            display_name: provider.display_name(),
            enabled,
            executable_path,
            version,
            state,
            sign_in,
            sign_in_support: provider.sign_in_support(),
            protection: provider.protection(),
            model_source: ModelSource::Program,
        }
    }

    /// A provider turned off in Settings: nothing was resolved, started or asked.
    pub(crate) fn disabled(provider: ProviderKind) -> Self {
        Self::new(
            provider,
            false,
            None,
            None,
            InstallState::Disabled,
            SignInState::Unknown {
                reason: format!(
                    "{} is turned off, so its sign-in was not read.",
                    provider.display_name()
                ),
            },
        )
    }

    /// A turned-on provider whose program at `executable_path` answered with `version` and
    /// `sign_in`: `NotSignedIn` when it definitely reports no sign-in, else `Ready` (an unread
    /// sign-in does not block it).
    pub(crate) fn answered(
        provider: ProviderKind,
        executable_path: String,
        version: Option<String>,
        sign_in: SignInState,
    ) -> Self {
        let state = match sign_in {
            SignInState::NotSignedIn => InstallState::NotSignedIn,
            _ => InstallState::Ready,
        };
        Self::new(
            provider,
            true,
            Some(executable_path),
            version,
            state,
            sign_in,
        )
    }
}

/// The availability of one provider for turns.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum InstallState {
    /// Turned off in Settings; nothing was started.
    Disabled,
    /// Installed, at least the minimum version and not reported as signed out.
    Ready,
    /// No native executable was found, or the saved path is not one.
    NotInstalled,
    /// The provider definitely reports no sign-in; sign in through the provider itself. An
    /// unread or unrecognised sign-in never produces this verdict.
    NotSignedIn,
    /// Older than the oldest version this Peer Spec supports.
    TooOld { minimum: String },
    /// Installed but could not be checked (the program failed or its report was not understood).
    Unavailable { reason: String },
}

/// What a provider's own program reports about its sign-in (SPEC-021 D3, D8). Peer Spec never
/// reads or holds the stored credential.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum SignInState {
    /// The program reports a sign-in with `method`; the account itself is never read.
    SignedIn { method: SignInMethod },
    /// The program reports that it is not signed in.
    NotSignedIn,
    /// The program needs no sign-in for its configured model provider (Codex reporting
    /// `requiresOpenaiAuth: false`).
    NotRequired,
    /// Not read (the provider is off, not installed or too old), the program did not answer, or
    /// its answer was not understood. Never shown as signed in.
    Unknown { reason: String },
}

/// How a provider's program is signed in, as it reports it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum SignInMethod {
    /// A subscription account (ChatGPT plan, Claude subscription); `plan` is the plan the program
    /// names, when it names one (`plus`, `max`).
    Subscription { plan: Option<String> },
    /// An API key, so usage bills an API account (REQ-135.4).
    ApiKey,
    /// A cloud platform's credentials (Amazon Bedrock, Google Vertex AI, ...).
    CloudProvider { name: String },
    /// A method Peer Spec does not recognise, with the program's own label shown verbatim.
    Other { label: String },
}

/// How a person signs in to a provider, so an interface needs no provider names (REQ-139.1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SignInSupport {
    /// Peer Spec can start the program's own sign-in and sign-out (Codex's app-server login,
    /// REQ-135.2).
    pub in_app: bool,
    /// The command a person runs in a terminal to sign in, offered with Copy (Claude Code,
    /// REQ-135.3); `None` when none is offered.
    pub command: Option<String>,
    /// How a person signs in with an API key of their own API account instead.
    pub api_key: ApiKeySignIn,
}

/// How a person signs in to a provider with an API key, so usage bills their own API account
/// (REQ-135.4). The provider's own program stores the key; Peer Spec never keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ApiKeySignIn {
    /// The person pastes a key and Peer Spec passes it once to the program's own key login, which
    /// stores it (Codex: `account/login/start` with `apiKey`, `Workbench::sign_in_with_api_key`).
    InApp,
    /// The program's own command signs in with an API account and stores the key it creates;
    /// offered with Copy (Claude Code's Console login).
    Command { command: String },
    /// The provider offers no API-key sign-in.
    NotOffered,
}

/// What confines a provider's commands on this computer (SPEC-021 D10, REQ-142). Known from the
/// provider and the OS without starting anything; it claims only protection the core enforces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ProviderProtection {
    /// Commands run in the provider's own OS sandbox, which Peer Spec requires: a turn whose
    /// sandbox is unavailable is refused.
    Sandboxed { check: ProtectionCheck },
    /// The provider has no command sandbox on this OS: commands its turns run are unconfined.
    /// Whether its turns may run commands at all is that provider's own option.
    Unconfined,
    /// Peer Spec refuses this provider's turns on this OS because its sandbox is not verified
    /// here (Codex on Linux).
    Unsupported,
}

/// How the sandbox of a [`ProviderProtection::Sandboxed`] provider is verified.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ProtectionCheck {
    /// The person can ask: `containment_status` reads the provider's sandbox state without a turn
    /// (Codex, REQ-053.8). Opening Settings starts nothing (REQ-057.5).
    OnRequest,
    /// Verified when a turn starts; a turn whose sandbox is unavailable is refused (Claude Code's
    /// `failIfUnavailable` on macOS).
    AtTurnStart,
}

/// Existing saved provider selections predate capability switches and must retain their behavior.
fn enabled_by_default() -> bool {
    true
}
/// One supported model of one provider and its exact advertised reasoning choices. Models of
/// every registered provider share one selector (SCN-235).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentModel {
    pub provider: ProviderKind,
    pub id: String,
    pub display_name: String,
    pub description: String,
    pub reasoning_efforts: Vec<String>,
    pub default_reasoning_effort: String,
    /// Whether the model can look at an image itself: Codex says so in `model/list`
    /// (`inputModalities`), every Claude Code model can, OpenCode says so in the ACP
    /// `initialize` result (`agentCapabilities.promptCapabilities.image`). Any other file
    /// attachment is read by every provider through its path. The interface disables Send while an
    /// image is pending and this is `Unsupported`; the core refuses such a turn as well, so a
    /// stale answer never loses an image silently.
    pub image_input: InputSupport,
    /// The full model identifier `id` resolves to when it is an alias: Claude Code lists `sonnet`
    /// and resolves it to `claude-sonnet-5-5`. A choice saved under the full identifier (from the
    /// curated list, or an earlier discovery) names the same model, so [`AgentModel::is`] accepts
    /// both; `None` when `id` is the identifier itself.
    #[serde(default)]
    pub resolved_id: Option<String>,
}

/// Whether a provider or model accepts one kind of input. `Unknown` is a state of its own: the
/// provider did not say (or has not been asked), so neither yes nor no is assumed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum InputSupport {
    Supported,
    Unsupported,
    Unknown,
}

impl AgentModel {
    /// Whether this entry describes `model`: under its identifier or the full one it resolves to.
    pub fn is(&self, model: &ModelRef) -> bool {
        self.provider == model.provider
            && (self.id == model.model_id || self.resolved_id.as_deref() == Some(&model.model_id))
    }
}
/// Explicit setup result; absence or verification failure never starts a turn.
#[derive(Clone, Debug, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentSetup {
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
    /// Set when the provider asks the person to approve an action outside what the turn allows
    /// (`agent::approvals`). The request then holds exactly one question, `approval`, offering
    /// the options `Allow` and `Deny`; it is answered like any other question.
    #[serde(default)]
    pub approval: Option<AgentApprovalRequest>,
}
/// What an approval request asks the person to allow (`agent::approvals`). Every text is the
/// provider's own, untrusted and bounded to 4 KiB: a longer text is cut and ends with `…`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentApprovalRequest {
    pub kind: AgentApprovalKind,
    /// The command line a command would run; `None` when the provider named none.
    pub command: Option<String>,
    /// The provider tool's name (Claude Code's tool, for example `WebFetch` or `Edit`).
    pub tool: Option<String>,
    /// A compact JSON summary of the tool input or of the requested permissions.
    pub input: Option<String>,
    /// The working directory the action would run in.
    pub cwd: Option<String>,
    /// The files or folders the action would touch, at most 32.
    pub paths: Vec<String>,
    /// The network host the action would reach.
    pub network_host: Option<String>,
    /// Why the provider asks, in its own words.
    pub reason: Option<String>,
}
/// The kind of action an [`AgentApprovalRequest`] asks about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum AgentApprovalKind {
    /// Run a command outside the sandbox or with more access than the turn has.
    Command,
    /// Write files the turn may not write.
    FileChange,
    /// Reach a network host the turn may not reach.
    NetworkAccess,
    /// Grant the turn additional filesystem or network permissions.
    Permissions,
    /// Use a provider tool the turn's rules do not allow.
    ProviderTool,
}
/// Explicit submitted text; empty or stale answers are never inferred as consent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct AgentAnswer {
    pub question_id: String,
    pub answers: Vec<String>,
}
/// One immutable question and the person's submitted answers, ordered as the provider asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AgentQuestionAnswer {
    pub header: String,
    pub question: String,
    pub answers: Vec<String>,
}

/// The structured question answers behind one posted human message. Derived from the retained
/// request and submission receipt; the message's original text remains the agent's input.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PostedQuestionAnswers {
    pub message_id: String,
    pub questions: Vec<AgentQuestionAnswer>,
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
    /// Submitted answers were definitely not delivered and still need continuation admission.
    #[serde(default)]
    pub continuation_pending: bool,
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
    /// `provisional_text` without a reply trailer, rendered as the posted message is (D13). Set
    /// only when a run is read for presentation (`agent_run`, `find_agent_run`); never stored in
    /// the snapshot, and `None` while there is no text to show.
    #[serde(default)]
    pub provisional_html: Option<String>,
    pub error: Option<String>,
    /// Why the run failed, set with `error` when a failure is recorded; `None` for every other
    /// outcome and in snapshots written before failure kinds.
    #[serde(default)]
    pub failure_kind: Option<RunFailureKind>,
    /// The one automatic retry of the run's action, counting down: a confirmed Codex capacity
    /// refusal, or a turn that failed for a passing reason before any output
    /// ([`RunFailureKind::retries_automatically`]).
    #[serde(default)]
    pub capacity_retry: Option<CapacityRetry>,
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
    /// Why the reply's trailer was ignored (SPEC-026 D15); the answer was kept. Set when the
    /// completed result is committed.
    #[serde(default)]
    pub trailer_issue: Option<String>,
    /// Whether the run failed because the discussion's agent context cannot continue
    /// ([`crate::WorkbenchError::ContextRefused`]). The next admission in the discussion (the
    /// automatic retry, a follow-up, or [`crate::Workbench::reset_agent_context`]) replaces the
    /// context with a new one. Set when the failure is recorded.
    #[serde(default)]
    pub context_refused: bool,
    /// The automatic fix this run makes because validators found problems in the change of the
    /// turn before it (SPEC-031 D44), frozen at admission; `None` for every other run and in
    /// snapshots written before automatic fixes.
    #[serde(default)]
    pub correction: Option<RunCorrection>,
}

/// Why a run failed, as the interface and the core's follow-up decisions read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum RunFailureKind {
    /// The provider was not ready (turned off, not installed, too old, not signed in, its
    /// sandbox not set up); its settings are the way on.
    ProviderSetup,
    /// The discussion's agent context cannot continue ([`AgentRun::context_refused`]); a new
    /// agent context is the way on.
    ContextRefused,
    /// The provider or its connection failed for a reason that may pass.
    Transient,
    /// The agent ended the turn without answering.
    NoOutput,
    /// Any other failure.
    Other,
}

impl RunFailureKind {
    /// The kind of a run that failed with `error`.
    pub(crate) fn of(error: &crate::WorkbenchError) -> Self {
        use crate::{TurnFailureKind, WorkbenchError};
        match error {
            WorkbenchError::ContextRefused(_) => Self::ContextRefused,
            WorkbenchError::ProviderSetupRequired(_)
            | WorkbenchError::TurnFailed {
                kind: TurnFailureKind::ProviderSetup,
                ..
            } => Self::ProviderSetup,
            WorkbenchError::TurnFailed {
                kind: TurnFailureKind::Transient,
                ..
            } => Self::Transient,
            WorkbenchError::TurnFailed {
                kind: TurnFailureKind::NoOutput,
                ..
            } => Self::NoOutput,
            _ => Self::Other,
        }
    }

    /// Whether the core retries the run's action once on its own when it failed before any
    /// output: a passing failure, a turn that did nothing, or a context that cannot continue (the
    /// retry's admission replaces that context with a new one that reads the whole discussion,
    /// as Start new session would), never one that would fail again.
    pub(crate) fn retries_automatically(self) -> bool {
        matches!(
            self,
            Self::Transient | Self::NoOutput | Self::ContextRefused
        )
    }

    /// Whether the first waiting follow-up is delivered on its own after a run that failed this
    /// way: a passing failure, a turn that did not answer, or a refused context (the follow-up's
    /// turn opens a new one). A failure the next turn would repeat (setup) or whose reason is
    /// unknown keeps the follow-ups held for the person.
    pub(crate) fn delivers_follow_up(self) -> bool {
        matches!(
            self,
            Self::Transient | Self::NoOutput | Self::ContextRefused
        )
    }
}

/// The owned run worker's visible countdown; navigation never starts or resets it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CapacityRetry {
    /// Why the turn is retried: Codex's exact, bounded capacity message, or the failure of the
    /// attempt before it, presented as plain text.
    pub message: String,
    pub remaining_seconds: u32,
}

/// Which automatic fix a run makes ("Fixing problems (attempt 2 of 3)", SPEC-031 D44).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RunCorrection {
    /// 1 for the first fix after the person's own turn.
    pub attempt: u32,
    /// The most automatic fixes one message of the person gets.
    pub limit: u32,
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
