//! Opens a verified provider session; shared by discussion turns and prompt refinement (P-08,
//! REQ-054.4, design §5.1).
//!
//! The sequence is: discovery with the turn's integration switches (cached), model and effort
//! validation against the advertised list (a level the model no longer offers becomes its
//! default first, SPEC-021 REQ-137.2, so this holds without a cached discovery at admission), the
//! prompt-protocol contract (cached), for sandboxed sessions, the enforcement probe of the containment policy
//! with the shipped `peer-spec-probe` (cached, giving the enforcement matrix), the policy's
//! overrides with the extensions' MCP servers, the provider process with its `initialize`
//! handshake, and the integration settings read on that process (which must report exactly those
//! servers when the user's are off). Every phase observes one [`StopCheckpoint`].
//!
//! Callers keep their differences: a turn then resumes or starts a persistent thread under
//! continuity (`thread::open_thread`); a refinement starts an ephemeral thread without continuity.
//! Dependency direction: this module uses `policy`, `provider_cache` and `transport`; it knows
//! nothing about runs, captures or storage.
use super::{
    policy,
    provider_cache::{ProtocolContract, ProviderCache},
    transport::Transport,
};
use crate::WorkbenchError;
use crate::agent::policy::{ContainmentPolicy, IntegrationRecord, PropertyRecord};
use crate::agent::{
    AgentConfiguration, AgentModel, InputSupport, ModelRef, choice, extensions::McpServer,
    images_unreadable, probe, stop::StopCheckpoint,
};
use serde_json::Value;
use std::path::Path;

/// Where and how a session runs.
pub(in crate::agent) struct SessionTarget<'a> {
    pub configuration: &'a AgentConfiguration,
    /// The provider's working directory: the context's workspace when it has one, else the
    /// specification folder inside its repository or the selected registered project.
    pub working_directory: &'a Path,
    pub repository_root: &'a Path,
    /// The run's application-owned capture directory, readable by the provider.
    pub capture: &'a Path,
    /// The app-owned private specification copy, writable by the provider; absent for project
    /// discussions, historical creation staging and prompt refinement.
    pub workspace: Option<&'a Path>,
    /// A project discussion's `new-specification` folder (SPEC-026 D2), writable by the
    /// provider; `None` otherwise.
    pub new_specification: Option<&'a Path>,
    /// The selected user project, distinct from app-owned copies and permitted under temp.
    pub project_directory: Option<&'a Path>,
    /// The run's scratch, the provider's other writable directory.
    pub scratch: &'a Path,
    /// What the session needs of the installed Codex. Its `images` are the person's own images,
    /// which a model that cannot read images refuses.
    pub contract: ProtocolContract,
    /// Whether the turn carries a design request's pictures (SPEC-024 REQ-184): given as
    /// `localImage` items only when the model reads images, never a reason to refuse.
    pub design_pictures: bool,
    /// The containment policy of the session: the context's recorded version for a turn, the
    /// current version for a refinement.
    pub policy: &'a ContainmentPolicy,
    /// Whether the session's commands may open network connections: a turn's web setting; off
    /// for a refinement, which runs no command.
    pub network: bool,
    /// Who answers the session's approval requests: the person or Codex's reviewer for a turn,
    /// nobody (`never`) for a refinement.
    pub approvals: policy::Approvals,
    /// The execution profile verified on thread creation or resume.
    pub permissions: policy::Permissions,
    /// The extensions' MCP servers of the session (SPEC-031 §5): a turn's and Compact now's;
    /// none for a refinement.
    pub mcp_servers: &'a [McpServer],
}

/// A provider process that passed every setup check, ready for `thread/start` or
/// `thread/resume`.
pub(in crate::agent) struct OpenedSession {
    /// The configuration the session runs with: the target's, with the level the model offers.
    pub configuration: AgentConfiguration,
    pub transport: Transport,
    /// The exact `-c` overrides the process was started with (continuity records them).
    pub overrides: Vec<(String, String)>,
    /// The redacted integration settings the process reported (`config/read`).
    pub integration_settings: Value,
    /// Enforcement available in the turn, including whether exceptions can leave the sandbox.
    pub properties: Vec<PropertyRecord>,
    /// The integrations the process reported, for the run's containment record (D19).
    pub integrations: Vec<IntegrationRecord>,
    /// Whether the selected model reads images, from its `model/list` `inputModalities`;
    /// `Unknown` when the model is not listed with them.
    pub image_input: InputSupport,
}

/// Whether `model` reads images, as the discovered `models` list it (`inputModalities`);
/// `Unknown` for a model they do not list.
pub(in crate::agent) fn selected_image_input(
    models: &[AgentModel],
    model: &ModelRef,
) -> InputSupport {
    models
        .iter()
        .find(|listed| listed.is(model))
        .map_or(InputSupport::Unknown, |listed| listed.image_input)
}

/// Runs the setup sequence of the module documentation. Fails without starting a thread when a
/// check fails or `stop` observes a stop.
pub(in crate::agent) fn open(
    cache: &ProviderCache,
    target: &SessionTarget<'_>,
    stop: &StopCheckpoint,
) -> Result<OpenedSession, WorkbenchError> {
    let executable = Path::new(&target.configuration.executable_path);
    stop.check()?;
    let models = cache.discovery(
        target.configuration,
        target.working_directory,
        target.scratch,
        stop,
    )?;
    stop.check()?;
    let configuration = &choice::with_offered_effort(target.configuration.clone(), &models)?;
    let image_input = selected_image_input(&models, &configuration.model);
    if target.contract.images && image_input == InputSupport::Unsupported {
        return Err(images_unreadable("The selected Codex model"));
    }
    let contract = ProtocolContract {
        images: target.contract.images
            || (target.design_pictures && image_input == InputSupport::Supported),
        ..target.contract
    };
    cache.protocol(configuration, contract, target.scratch, stop)?;
    stop.check()?;
    let baseline = match target.permissions {
        policy::Permissions::Sandboxed => cache.runtime(
            configuration,
            target.policy,
            &probe::program()?,
            target.scratch,
            stop,
        )?,
        policy::Permissions::FullAccess => policy::matrix(target.policy, crate::platform::HOST_OS),
    };
    let properties = target.permissions.turn_matrix(baseline, target.approvals);
    stop.check()?;
    let mut overrides = policy::run_overrides(
        target.permissions,
        policy::base_overrides(target.approvals),
        target.capture,
        target.repository_root,
        target.workspace,
        target.new_specification,
        target.project_directory,
        target.scratch,
        configuration,
        &policy::process_policy(target.policy, crate::platform::HOST_OS),
        target.network,
    )?;
    policy::add_mcp_servers(
        &mut overrides,
        target.mcp_servers,
        configuration.mcp_servers_enabled,
    )?;
    let mut transport = Transport::spawn_with_environment(
        executable,
        target.working_directory,
        target.scratch,
        &overrides,
        &crate::agent::extensions::McpServer::token_environment(target.mcp_servers),
        stop,
        configuration.debug_diagnostics,
    )?;
    let settings = policy::verify_integrations(&mut transport, target.working_directory)?;
    policy::verify_disabled_integrations(
        configuration,
        &settings.integrations,
        target.mcp_servers.is_empty(),
    )?;
    policy::verify_mcp_servers(
        &settings.boundary["mcp_servers"],
        target.mcp_servers,
        configuration.mcp_servers_enabled,
    )?;
    Ok(OpenedSession {
        configuration: configuration.clone(),
        transport,
        overrides,
        integration_settings: settings.boundary,
        properties,
        integrations: settings.integrations,
        image_input,
    })
}
