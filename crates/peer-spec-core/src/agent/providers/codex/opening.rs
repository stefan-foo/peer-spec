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
    live::{Binding, LaunchIdentity, LiveProcess},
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
    /// Whether the session may start agents of its own; the second agent's may not.
    pub subagents: bool,
}

/// A provider process that passed every setup check, ready for `thread/start` or
/// `thread/resume`.
pub(in crate::agent) struct OpenedSession {
    /// Present only for a reusable discussion process.
    pub(super) launch: Option<LaunchIdentity>,
    /// A previously verified thread still attached to this connection.
    pub(super) attached: Option<Binding>,
    /// The configuration the session runs with: the target's, with the level the model offers.
    pub configuration: AgentConfiguration,
    pub transport: Transport,
    /// The `-c` overrides the process was started with (continuity records them), without the
    /// person's MCP servers that [`policy::start`] switched off: `integration_settings` has these.
    pub overrides: Vec<(String, String)>,
    /// The redacted integration settings the process reported (`config/read`).
    pub integration_settings: Value,
    /// [`policy::IntegrationSettings::tool_approvals`].
    pub(super) tool_approvals: Option<Vec<policy::ToolApproval>>,
    /// Enforcement available in the turn, including whether exceptions can leave the sandbox.
    pub properties: Vec<PropertyRecord>,
    /// The integrations the process reported, for the run's containment record (D19).
    pub integrations: Vec<IntegrationRecord>,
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
    open_session(cache, target, stop, None)
}

/// Stable temporary directory and optional process of this context. Setup
/// probes and diagnostics always use the individual run's scratch.
pub(super) struct Discussion<'a> {
    pub scratch: &'a Path,
    pub idle: Option<LiveProcess>,
}

pub(super) fn open_session(
    cache: &ProviderCache,
    target: &SessionTarget<'_>,
    stop: &StopCheckpoint,
    discussion: Option<Discussion<'_>>,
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
        return Err(images_unreadable("The selected ChatGPT model"));
    }
    cache.protocol(configuration, target.contract, target.scratch, stop)?;
    stop.check()?;
    let baseline = match target.permissions {
        policy::Permissions::Sandboxed | policy::Permissions::ReadOnly => cache.runtime(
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
    let scratch = discussion
        .as_ref()
        .map_or(target.scratch, |session| session.scratch);
    let mut overrides = policy::run_overrides(
        target.permissions,
        policy::base_overrides(target.approvals),
        target.capture,
        target.repository_root,
        target.workspace,
        target.new_specification,
        target.project_directory,
        scratch,
        configuration,
        &policy::process_policy(target.policy, crate::platform::HOST_OS),
        target.network,
    )?;
    policy::add_mcp_servers(
        &mut overrides,
        target.mcp_servers,
        configuration.mcp_servers_enabled,
    )?;
    if !target.subagents {
        policy::switch_subagents_off(&mut overrides);
    }
    let launch = if discussion.is_some() {
        LaunchIdentity::for_turn(cache, target, configuration, scratch, &overrides)?
    } else {
        None
    };
    let idle = discussion
        .and_then(|session| session.idle)
        .filter(|live| Some(&live.launch) == launch.as_ref());
    // Recheck the actual server's configuration before any model-visible input.
    // A disconnected idle process can be replaced here without replaying a turn.
    let mut reused = None;
    if let Some(mut live) = idle {
        live.transport
            .begin_run(stop, target.scratch, configuration.debug_diagnostics)?;
        match policy::verify_integrations(&mut live.transport, target.working_directory) {
            Ok(settings) if settings.boundary == live.integration_settings => {
                reused = Some((live.transport, settings, Some(live.binding)));
            }
            Ok(_) => {}
            Err(error) if live.transport.idle() => return Err(error),
            Err(_) => stop.check()?,
        }
    }
    let (transport, settings, attached) = if let Some(session) = reused {
        session
    } else {
        let (transport, settings) = policy::start(
            &overrides,
            target.mcp_servers,
            configuration.mcp_servers_enabled,
            target.working_directory,
            |overrides| {
                Transport::spawn_with_environment(
                    executable,
                    target.working_directory,
                    scratch,
                    target.scratch,
                    overrides,
                    &McpServer::token_environment(target.mcp_servers),
                    stop,
                    configuration.debug_diagnostics,
                )
            },
        )?;
        (transport, policy::integration_settings(&settings), None)
    };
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
    if !target.subagents {
        policy::verify_subagents_off(&settings.boundary["features"])?;
    }
    Ok(OpenedSession {
        launch,
        attached,
        configuration: configuration.clone(),
        transport,
        overrides,
        integration_settings: settings.boundary,
        tool_approvals: settings.tool_approvals,
        properties,
        integrations: settings.integrations,
    })
}
