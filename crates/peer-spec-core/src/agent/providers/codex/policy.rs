//! Codex execution policy: the containment policy (`agent::policy`) as Codex `-c` overrides and
//! permission profiles, model discovery (`model/list`), the integration settings read
//! (`config/read`) and per-run integration record, the enforcement probe run through
//! `command/exec` with Codex's enforcement matrix, and the verification of a started thread.
//! Protocol discovery and the disposable probe permit compatible upgrades. PeerSpec never calls
//! `process/spawn` or `thread/shellCommand`, which run without Codex's sandbox (T0.9).
use super::executable::{self, verify_binary};
use super::transport::{self, SetupResponse, Transport};
use crate::WorkbenchError;
use crate::agent::policy::{
    ContainmentPolicy, ContainmentProperty, Enforcement, Integration, IntegrationRecord,
    IntegrationState, PropertyRecord, ResidualRisk, SandboxState, ToolClass,
};
use crate::agent::probe::{ProbeFailure, ProbeFixture};
use crate::agent::{
    AgentConfiguration, AgentModel, InputSupport, ProviderKind, SessionSwitches,
    extensions::{McpServer, McpTransport},
    stop::StopCheckpoint,
    unavailable,
};
use crate::platform::{self, HostOs};
use serde::Deserialize;
use serde_json::{Value, json};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Metadata gathered before creating a thread. No secret-bearing config is retained or logged.
#[derive(Clone)]
pub(in crate::agent) struct Discovery {
    pub models: Vec<AgentModel>,
    /// The version Codex reported when it initialized; `None` when it reported none.
    pub version: Option<String>,
}
/// Typed subset of the advertised model schema; omitted required values are errors.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Model {
    model: String,
    display_name: String,
    description: String,
    supported_reasoning_efforts: Vec<Effort>,
    default_reasoning_effort: String,
    hidden: bool,
    /// The input kinds the model takes (`text`, `image`, `audio`); absent from an older Codex.
    #[serde(default)]
    input_modalities: Option<Vec<String>>,
}

/// Whether a model that advertises `modalities` can be given images. A Codex that advertises
/// none (an older one) leaves it `Unknown` rather than assuming.
fn image_input(modalities: Option<&[String]>) -> InputSupport {
    match modalities {
        Some(kinds) if kinds.iter().any(|kind| kind == "image") => InputSupport::Supported,
        Some(_) => InputSupport::Unsupported,
        None => InputSupport::Unknown,
    }
}
/// Provider reasoning enum serialized by its exact advertised value.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Effort {
    reasoning_effort: String,
}
/// Cursor-bearing discovery response; bounded pagination is required before validation.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelPage {
    data: Vec<Model>,
    next_cursor: Option<String>,
}

/// Runs the enforcement probe (`agent::probe`, T1.24) for `policy` through `command/exec`, without
/// a model turn, and returns the run's enforcement matrix ([`matrix`]). No version allowlist
/// substitutes for the probe; a failed property refuses the turn naming it (REQ-053.4,
/// SCN-167). The caller must run this before creating or resuming a provider thread.
///
/// The provider process has the turn's overrides, with the probe's denied fixtures added to the
/// policy. Its `config/read` must show the integrations the configuration disables as disabled,
/// and on Windows Codex's elevated sandbox (P2), whose absence is refused with
/// [`WorkbenchError::ProviderSetupRequired`] (D14). Linux is not verified and refused.
pub(in crate::agent) fn verify_runtime(
    executable: &Path,
    probe: &Path,
    scratch: &Path,
    configuration: &AgentConfiguration,
    policy: &ContainmentPolicy,
    stop: &StopCheckpoint,
) -> Result<Vec<PropertyRecord>, WorkbenchError> {
    verify_binary(executable)?;
    stop.check()?;
    if matches!(platform::HOST_OS, HostOs::Linux) {
        return Err(unavailable(
            "Codex's Linux sandbox is not verified with PeerSpec yet. No agent turn was started.",
        ));
    }
    let parent = scratch
        .parent()
        .ok_or_else(|| unavailable("Scratch has no parent directory."))?;
    let mut previous_failure = None;
    loop {
        stop.check()?;
        let fixture = ProbeFixture::create(parent)?;
        // All probe arguments are absolute. If Windows could not enter the read-only fixture
        // repository, retry from the folder the same sandbox already grants for scratch writes.
        let command_cwd = match previous_failure {
            Some(ProbeRejection::WindowsWorkingDirectory) => fixture.scratch(),
            _ => fixture.repository(),
        };
        let result = run_probe(
            executable,
            probe,
            &fixture,
            &command_cwd,
            configuration,
            policy,
            stop,
        );
        let cleanup = fixture.remove();
        let outcome = result?;
        cleanup?;
        match outcome {
            ProbeOutcome::Verified => return Ok(matrix(policy, platform::HOST_OS)),
            ProbeOutcome::Rejected(reason) if previous_failure.is_none() => {
                previous_failure = Some(reason);
            }
            ProbeOutcome::Rejected(ProbeRejection::WindowsWorkingDirectory) => {
                return Err(unavailable(
                    "ChatGPT could not open the sandbox working folder (Windows error 267). Check that your PeerSpec data folder is accessible to the Windows sandbox, then retry. No agent turn was started.",
                ));
            }
            ProbeOutcome::Rejected(ProbeRejection::Internal) => {
                return Err(unavailable(
                    "Codex could not run PeerSpec's sandbox check after two attempts (RPC code -32603). Update or restart Codex, then retry. No agent turn was started.",
                ));
            }
        }
    }
}

/// A completed containment check or an internal refusal of the disposable probe itself.
/// Property failures, stops, and other protocol errors propagate immediately.
enum ProbeOutcome {
    Verified,
    Rejected(ProbeRejection),
}

/// A preflight command rejected before any provider turn can run.
enum ProbeRejection {
    Internal,
    WindowsWorkingDirectory,
}

fn run_probe(
    executable: &Path,
    probe: &Path,
    fixture: &ProbeFixture,
    command_cwd: &Path,
    configuration: &AgentConfiguration,
    policy: &ContainmentPolicy,
    stop: &StopCheckpoint,
) -> Result<ProbeOutcome, WorkbenchError> {
    let probe_policy = process_policy(&fixture.policy(policy), platform::HOST_OS);
    let plan = fixture.plan(platform::HOST_OS);
    // The probe checks the network-off profile: it proves the sandbox every property relies
    // on, whatever a turn's web setting is (`RunContainment::new`).
    let overrides = run_overrides(
        Permissions::Sandboxed,
        base_overrides(Approvals::Never),
        &fixture.capture(),
        &fixture.repository(),
        Some(&fixture.workspace()),
        None,
        None,
        &fixture.scratch(),
        configuration,
        &probe_policy,
        false,
    )?;
    let (mut transport, settings) = start(
        &overrides,
        &[],
        configuration.mcp_servers_enabled,
        &fixture.repository(),
        |overrides| {
            Transport::spawn(
                executable,
                &fixture.repository(),
                &fixture.scratch(),
                overrides,
                stop,
                configuration.debug_diagnostics,
            )
        },
    )?;
    if matches!(platform::HOST_OS, HostOs::Windows) && settings["windows"]["sandbox"] != "elevated"
    {
        return Err(WorkbenchError::ProviderSetupRequired(
            ELEVATED_SANDBOX_GUIDANCE.into(),
        ));
    }
    verify_disabled_integrations(configuration, &integration_record(&settings), true)?;
    // `command/exec` takes JSON strings.
    let command = std::iter::once(probe.as_os_str().to_owned())
        .chain(plan.arguments())
        .map(|argument| {
            argument.into_string().map_err(|_| {
                unavailable("The probe's path is not valid Unicode. No agent turn was started.")
            })
        })
        .collect::<Result<Vec<String>, WorkbenchError>>()?;
    // Codex provisions read access in a background helper. Keep this session and these
    // exact roots alive while it catches up. Only an otherwise valid report is retryable.
    let mut read_delays = [2, 4, 8, 16].into_iter();
    loop {
        stop.check()?;
        let response = match transport.request_or_rejection(
            "command/exec",
            json!({
                "command":command, "cwd":command_cwd,
                "permissionProfile":"peer-ask", "timeoutMs":30000
            }),
        )? {
            SetupResponse::Accepted(response) => response,
            SetupResponse::Rejected(error) if transport::probe_internal_failure(&error) => {
                let directory_refused = cfg!(windows)
                    && error["message"].as_str().is_some_and(|message| {
                        message
                            .trim()
                            .ends_with("CreateProcessWithLogonW failed: 267")
                    });
                return Ok(ProbeOutcome::Rejected(if directory_refused {
                    ProbeRejection::WindowsWorkingDirectory
                } else {
                    ProbeRejection::Internal
                }));
            }
            SetupResponse::Rejected(error) => {
                return Err(transport::rpc_rejection("command/exec", &error));
            }
        };
        if response["exitCode"] != 0 {
            return Err(ProbeFailure::Inconclusive(format!(
                "the probe exited with {}",
                response["exitCode"]
            ))
            .into());
        }
        match plan.evaluate(response["stdout"].as_str().unwrap_or_default()) {
            Ok(()) => {
                fixture.verify_writes()?;
                return Ok(ProbeOutcome::Verified);
            }
            Err(ProbeFailure::ReadRefused(folder)) if cfg!(windows) => {
                fixture.verify_writes()?;
                let Some(ticks) = read_delays.next() else {
                    return Err(WorkbenchError::ProviderSetupRequired(format!(
                        "Codex's Windows sandbox could not read the test {folder} in PeerSpec's private run folder. Check the elevated sandbox setup for the Codex executable selected in Settings, then retry. No agent turn was started."
                    )));
                };
                // Both marker files must be written anew on the next attempt.
                // verify_writes already removed the workspace marker.
                std::fs::remove_file(fixture.scratch().join("result"))?;
                for _ in 0..ticks {
                    stop.check()?;
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
            }
            Err(failure) => return Err(failure.into()),
        }
    }
}

/// The integrations `configuration` disables must be reported disabled by the session
/// (REQ-053.1, design §5.3 item 5). A setting Codex does not report is not taken as enabled.
pub(super) fn verify_disabled_integrations(
    configuration: &AgentConfiguration,
    record: &[IntegrationRecord],
    without_extension_servers: bool,
) -> Result<(), ProbeFailure> {
    for (integration, switched_off, what) in [
        (
            Integration::McpServers,
            !configuration.mcp_servers_enabled && without_extension_servers,
            "MCP server switch",
        ),
        (
            Integration::Plugins,
            !configuration.plugins_enabled,
            "plugin switch",
        ),
    ] {
        if switched_off
            && record.iter().any(|entry| {
                entry.integration == integration && entry.state == IntegrationState::Enabled
            })
        {
            return Err(ProbeFailure::Property {
                property: ContainmentProperty::DisabledIntegrations,
                what,
                observed: "left the integration enabled".into(),
            });
        }
    }
    Ok(())
}

/// Codex's enforcement matrix for `policy` on `os` once the probe passed (T0.9, design §5.2), as
/// the probe proves it with network off; a turn whose commands have the network (Web access on)
/// records it without the no-network rows (`RunContainment::new`):
///
/// - shell commands, probed: Seatbelt (macOS) or the elevated sandbox (Windows) enforces denied
///   reads, writes only to the workspace and scratch, and, with Web access off, no network, except
///   that on Windows loopback stays reachable (partial, P2);
/// - file tools (`apply_patch`, `view_image`): Codex's own filesystem layer, which the probe
///   cannot exercise without a turn (provider-enforced, not probed);
/// - integrations: the disabled switches, checked from the session's settings
///   (provider-enforced).
///
/// Linux is unverified.
pub(in crate::agent) fn matrix(policy: &ContainmentPolicy, os: HostOs) -> Vec<PropertyRecord> {
    use ContainmentProperty::*;
    use Enforcement::*;
    let row = |tool_class, property, enforcement, probed| PropertyRecord {
        tool_class,
        property,
        enforcement,
        residual_risk: (enforcement == Partial).then_some(ResidualRisk::LoopbackReachable),
        probed,
    };
    let provider = if matches!(os, HostOs::Linux) {
        Unverified
    } else {
        ProviderEnforced
    };
    let mut rows = Vec::new();
    for property in policy.properties() {
        let shell = match (os, property) {
            (_, DisabledIntegrations) => {
                rows.push(row(ToolClass::Integrations, property, provider, true));
                continue;
            }
            (HostOs::Linux, _) => Unverified,
            (_, DeniedReads | WorkspaceOnlyWrites | ScratchOnlyWrites) => OsEnforced,
            (HostOs::Windows, NoNetwork) => Partial,
            (_, NoNetwork) => OsEnforced,
        };
        rows.push(row(ToolClass::ShellCommands, property, shell, true));
        if matches!(property, DeniedReads | WorkspaceOnlyWrites) {
            rows.push(row(ToolClass::FileTools, property, provider, false));
        }
    }
    rows
}

/// The refusal when Codex's Windows sandbox is not in elevated mode (P2, D14).
const ELEVATED_SANDBOX_GUIDANCE: &str = "Codex's Windows sandbox is not set up in elevated mode. Its unelevated mode cannot enforce the reads PeerSpec denies, so Codex refuses to run commands. Set up Codex's elevated Windows sandbox in Codex (Codex records it as `[windows] sandbox = \"elevated\"` in its config.toml), then try again. PeerSpec does not run Codex's sandbox setup. No agent turn was started.";

/// The overrides of a provider spawn that runs no agent command (discovery, `skills/list`,
/// schema generation): the base overrides and the integration `switches` (DR-07).
pub(in crate::agent) fn spawn_overrides(switches: &SessionSwitches) -> Vec<(String, String)> {
    let mut overrides = base_overrides(Approvals::Never);
    overrides.extend(integration_overrides(switches));
    overrides
}

/// The execution profile selected by PeerSpec. Approval routing is separate: a sandboxed
/// discussion may request an exception, while a sandboxed helper never can.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::agent) enum Permissions {
    Sandboxed,
    /// [`Self::Sandboxed`] for a turn that only reads: it writes nowhere.
    ReadOnly,
    FullAccess,
}

impl Permissions {
    pub(in crate::agent) fn for_turn(access: crate::agent::Access) -> Self {
        if access.reads_only() {
            Self::ReadOnly
        } else if access.is_full() {
            Self::FullAccess
        } else {
            Self::Sandboxed
        }
    }

    pub(in crate::agent) fn profile(self) -> &'static str {
        match self {
            Self::Sandboxed | Self::ReadOnly => "peer-ask",
            Self::FullAccess => ":danger-full-access",
        }
    }

    /// Describe the authority available during the turn, including approved escapes. The sandbox
    /// probe verifies the starting profile, so it cannot prove confinement after an exception.
    pub(in crate::agent) fn turn_matrix(
        self,
        mut baseline: Vec<PropertyRecord>,
        approvals: Approvals,
    ) -> Vec<PropertyRecord> {
        for row in &mut baseline {
            if row.tool_class == ToolClass::Integrations {
                if self == Self::FullAccess {
                    row.enforcement = Enforcement::ProviderEnforced;
                    row.probed = false;
                }
            } else if self == Self::FullAccess
                || (self != Self::ReadOnly
                    && row.tool_class == ToolClass::ShellCommands
                    && approvals.reviewer().is_some())
            {
                row.enforcement = Enforcement::NotSandboxed;
                row.probed = false;
                row.residual_risk = None;
            }
        }
        baseline
    }
}

/// Who answers the approval requests of a Codex thread: escalations of its sandbox (a command
/// outside it, blocked network access, writes outside the writable folders, more permissions).
/// The `-c` overrides ([`base_overrides`]), the thread parameters ([`Approvals::thread_params`])
/// and the verification of the started thread ([`verify_thread`]) all follow one value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::agent) enum Approvals {
    /// `approval_policy = "never"`: nothing escalates and a blocked action fails. Processes that
    /// run no discussion turn (discovery, the probe), prompt refinement, which has no one to ask,
    /// and a turn with full access, which asks no one.
    Never,
    /// `on-request` with the `user` reviewer: each escalation reaches PeerSpec, where the person
    /// decides it in the discussion (`agent::approvals`).
    Person,
    /// `on-request` with the `auto_review` reviewer: Codex's reviewer subagent decides each
    /// escalation.
    AutoReview,
}

impl Approvals {
    /// The approvals of a discussion turn with `access`'s mode. Ask lets the person decide, auto
    /// review Codex's reviewer, and Full access uses its native profile without asking. A turn
    /// that only reads asks PeerSpec, which refuses everything at once.
    pub(in crate::agent) fn for_turn(access: crate::agent::Access) -> Self {
        match access.mode() {
            _ if access.reads_only() => Self::Person,
            crate::agent::AgentMode::Ask => Self::Person,
            crate::agent::AgentMode::AutoReview => Self::AutoReview,
            crate::agent::AgentMode::FullAccess => Self::Never,
        }
    }

    /// The `approvalPolicy` (and `approval_policy`) value.
    fn policy(self) -> &'static str {
        match self {
            Self::Never => "never",
            Self::Person | Self::AutoReview => "on-request",
        }
    }

    /// The `approvalsReviewer` (and `approvals_reviewer`) value; `None` for [`Self::Never`],
    /// which sets none, as before reviewers existed.
    fn reviewer(self) -> Option<&'static str> {
        match self {
            Self::Never => None,
            Self::Person => Some("user"),
            Self::AutoReview => Some("auto_review"),
        }
    }

    /// Adds the approval policy and reviewer to the parameters of a `thread/start` or
    /// `thread/resume`.
    pub(in crate::agent) fn thread_params(self, params: &mut Value) {
        params["approvalPolicy"] = json!(self.policy());
        if let Some(reviewer) = self.reviewer() {
            params["approvalsReviewer"] = json!(reviewer);
        }
    }
}

/// The overrides every provider process starts with, with `approvals`' policy and reviewer.
pub(in crate::agent) fn base_overrides(approvals: Approvals) -> Vec<(String, String)> {
    let mut overrides = vec![
        ("notify".into(), "[]".into()),
        (
            "approval_policy".into(),
            format!("\"{}\"", approvals.policy()),
        ),
    ];
    if let Some(reviewer) = approvals.reviewer() {
        overrides.push(("approvals_reviewer".into(), format!("\"{reviewer}\"")));
    }
    overrides.extend([
        ("allow_login_shell".into(), "false".into()),
        ("check_for_update_on_startup".into(), "false".into()),
    ]);
    overrides
}
/// Lists the advertised models with the same `switches` as a turn (F-03): user-disabled MCP
/// servers, plugins and skills stay disabled during discovery too, whether or not a default model
/// is saved. When Codex fails to start because it cannot load the user's configuration, the error
/// is the update guidance of [`executable::configuration_refusal`].
pub(in crate::agent) fn discover(
    executable: &Path,
    cwd: &Path,
    scratch: &Path,
    switches: &SessionSwitches,
    stop: &StopCheckpoint,
) -> Result<Discovery, WorkbenchError> {
    let mut transport = spawn_metadata_server(executable, cwd, scratch, switches, stop)?;
    let models = list_models(&mut transport)?;
    Ok(Discovery {
        models,
        version: transport.version(),
    })
}

/// [`discover`], and Codex's sign-in read on the same app-server process after the models
/// (`account/read`, [`super::account`]); a failed sign-in read is an unknown sign-in, never a
/// failed discovery. For the discoveries that report a provider's status (Settings, Check again);
/// a turn's cache lookup uses [`discover`] and asks nothing more.
pub(in crate::agent) fn discover_with_sign_in(
    executable: &Path,
    cwd: &Path,
    scratch: &Path,
    switches: &SessionSwitches,
    stop: &StopCheckpoint,
) -> Result<(Discovery, crate::agent::SignInState), WorkbenchError> {
    let mut transport = spawn_metadata_server(executable, cwd, scratch, switches, stop)?;
    let models = list_models(&mut transport)?;
    let sign_in = super::account::read(&mut transport, stop)?;
    Ok((
        Discovery {
            models,
            version: transport.version(),
        },
        sign_in,
    ))
}

/// Starts a metadata-only app-server with `switches`: for discovery, and for sign-in and sign-out
/// (`account`).
pub(in crate::agent) fn spawn_metadata_server(
    executable: &Path,
    cwd: &Path,
    scratch: &Path,
    switches: &SessionSwitches,
    stop: &StopCheckpoint,
) -> Result<Transport, WorkbenchError> {
    verify_binary(executable)?;
    let overrides = spawn_overrides(switches);
    match Transport::spawn(
        executable,
        cwd,
        scratch,
        &overrides,
        stop,
        switches.debug_diagnostics,
    ) {
        Ok(transport) => Ok(transport),
        // A Codex that cannot load the user's configuration exits before it answers initialize.
        Err(error) => {
            Err(executable::configuration_refusal(executable, scratch, stop)?.unwrap_or(error))
        }
    }
}

/// The visible models `model/list` advertises, every page within the pagination bound.
fn list_models(transport: &mut Transport) -> Result<Vec<AgentModel>, WorkbenchError> {
    let mut models = Vec::new();
    let mut cursor = None;
    for _ in 0..10 {
        let page: ModelPage = serde_json::from_value(
            transport.request("model/list", json!({"limit":100,"cursor":cursor}))?,
        )?;
        models.extend(page.data.into_iter().filter(|m| !m.hidden).map(|m| {
            AgentModel {
                provider: ProviderKind::Codex,
                id: m.model,
                display_name: m.display_name,
                description: m.description,
                reasoning_efforts: m
                    .supported_reasoning_efforts
                    .into_iter()
                    .map(|e| e.reasoning_effort)
                    .collect(),
                default_reasoning_effort: m.default_reasoning_effort,
                image_input: image_input(m.input_modalities.as_deref()),
                resolved_id: None,
            }
        }));
        cursor = page.next_cursor;
        if cursor.is_none() {
            return Ok(models);
        }
    }
    Err(unavailable(
        "Provider model catalog exceeds the supported pagination bound.",
    ))
}
/// `policy` as one Codex process on `os` is given it. Codex's elevated Windows sandbox protects a
/// `deny` location that does not exist by creating it as an empty directory with deny entries
/// (observed with Codex 0.160.0), which turned missing credential files such as `~/.npmrc` and
/// the data directory's `user-key` and SQLite journal into directories that break their owners.
/// On Windows a process is therefore given only the denied locations that exist when it starts;
/// one created while it runs is not denied to its commands. An entry whose existence cannot be
/// checked is kept. Elsewhere every location is given: the sandbox denies a missing one without
/// creating it. The recorded boundary keeps the whole policy (`boundary::requested`), so a file
/// appearing between turns does not change the context.
pub(in crate::agent) fn process_policy(
    policy: &ContainmentPolicy,
    os: HostOs,
) -> ContainmentPolicy {
    if !matches!(os, HostOs::Windows) {
        return policy.clone();
    }
    ContainmentPolicy {
        denied_reads: policy
            .denied_reads
            .iter()
            .filter(|path| {
                !matches!(std::fs::symlink_metadata(path),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound)
            })
            .cloned()
            .collect(),
    }
}

/// The Codex setting that caps, and at `0` turns off, its own loading of `AGENTS.md` files from
/// the Git root down to its working folder. Its user-level `AGENTS.md` stays loaded.
pub(in crate::agent) const PROJECT_DOC_LIMIT: &str = "project_doc_max_bytes";

/// The `-c` overrides of a turn's provider process under `policy` (SPEC-016 DD-08): the
/// native unrestricted profile for Full access, otherwise the `peer-ask` permission profile
/// (reads, a `deny` entry per denied location, writes only to the
/// private `workspace`, the selected `project_directory`, historical `new_specification` and the
/// run's scratch, and network for commands exactly when `network` is set: the provider's web
/// setting), the reasoning effort and the integration switches of `configuration`. A turn in the
/// selected `project_directory` has Codex's own project instructions off ([`PROJECT_DOC_LIMIT`]):
/// PeerSpec already sends the repository's `AGENTS.md` and `CLAUDE.md` from its root down to the
/// project (`RepositoryContext::project_instructions`), and Codex would load each `AGENTS.md`
/// among them a second time (probed with Codex 0.160.0). A process
/// serves one turn, so a changed web setting applies from the next turn. A session without either folder (prompt refinement) writes only to scratch. The environment of agent commands is whatever Codex
/// builds from the user's own configuration; PeerSpec adds no environment policy.
pub(in crate::agent) fn run_overrides(
    permissions: Permissions,
    mut overrides: Vec<(String, String)>,
    capture: &Path,
    repository: &Path,
    workspace: Option<&Path>,
    new_specification: Option<&Path>,
    project_directory: Option<&Path>,
    scratch: &Path,
    configuration: &AgentConfiguration,
    policy: &ContainmentPolicy,
    network: bool,
) -> Result<Vec<(String, String)>, WorkbenchError> {
    if permissions != Permissions::FullAccess {
        let writable = |folder: Option<_>| folder.filter(|_| permissions == Permissions::Sandboxed);
        let profile = sandbox_profile(
            capture,
            repository,
            writable(workspace),
            writable(new_specification),
            writable(project_directory),
            scratch,
            configuration.skills_enabled,
            policy,
            network,
        )?;
        let profile = if permissions == Permissions::ReadOnly {
            profile.replace("=\"write\"", "=\"read\"")
        } else {
            profile
        };
        overrides.push(("permissions".into(), profile));
    }
    overrides.push((
        "default_permissions".into(),
        serde_json::to_string(permissions.profile())?,
    ));
    overrides.push((
        "model_reasoning_effort".into(),
        serde_json::to_string(&configuration.reasoning_effort)?,
    ));
    if project_directory.is_some() {
        overrides.push((PROJECT_DOC_LIMIT.into(), "0".into()));
    }
    overrides.extend(integration_overrides(&configuration.switches()));
    Ok(overrides)
}

/// Constructs only the sandboxed profile. Full access uses the provider's built-in profile.
pub(super) fn sandbox_profile(
    capture: &Path,
    repository: &Path,
    workspace: Option<&Path>,
    new_specification: Option<&Path>,
    project_directory: Option<&Path>,
    scratch: &Path,
    skills: bool,
    policy: &ContainmentPolicy,
    network: bool,
) -> Result<String, WorkbenchError> {
    if [Some(capture), workspace, new_specification, Some(scratch)]
        .into_iter()
        .flatten()
        .any(|path| path.starts_with("/private/tmp") || path.starts_with("/private/var/tmp"))
    {
        return Err(unavailable(
            "Agent captures, workspaces and scratch must be stored outside global temporary directories.",
        ));
    }
    let global_skills_root = if skills {
        configured_global_skills_root()?
    } else {
        None
    };
    let mut entries = filesystem_entries(
        capture,
        repository,
        workspace
            .into_iter()
            .chain(new_specification)
            .chain(project_directory),
        scratch,
        global_skills_root.as_deref(),
    );
    if skills && let Some(root) = personal_agent_skills_root()? {
        let path = root.to_string_lossy().into_owned();
        if !entries.iter().any(|(existing, _)| existing == &path) {
            entries.push((path, "read"));
        }
    }
    for denied in &policy.denied_reads {
        let denied = denied.to_string_lossy().into_owned();
        // A TOML table cannot name a path twice, and a granted root must not be denied.
        if entries.iter().any(|(path, _)| path == &denied) {
            return Err(WorkbenchError::InvalidInput(format!(
                "The denied read location {denied} is also a location the agent needs. Remove it from containment.json."
            )));
        }
        entries.push((denied, "deny"));
    }
    let filesystem = entries
        .into_iter()
        .map(|(path, access)| Ok(format!("{}=\"{access}\"", serde_json::to_string(&path)?)))
        .collect::<Result<Vec<String>, WorkbenchError>>()?
        .join(",");
    Ok(format!(
        "{{peer-ask={{filesystem={{{filesystem}}},network={{enabled={network}}}}}}}"
    ))
}

/// The explicit capability `switches`, shared by every provider spawn: turns, refinement, the
/// runtime proof, discovery, `skills/list` and schema generation (F-03, DR-07). Web search is set
/// per thread ([`thread_config`]); apps and image generation follow the user's Codex
/// configuration (D19) unless web access is off; runs record them as not sandboxed when effective.
pub(in crate::agent) fn integration_overrides(switches: &SessionSwitches) -> Vec<(String, String)> {
    let mut overrides = Vec::new();
    if !switches.mcp_servers_enabled {
        // Codex adds this table to the person's own servers: `start` switches these off in it.
        overrides.push(("mcp_servers".into(), "{}".into()));
    }
    if !switches.plugins_enabled {
        overrides.push(("features.plugins".into(), "false".into()));
    }
    if !switches.skills_enabled {
        overrides.push(("orchestrator.skills.enabled".into(), "false".into()));
    }
    overrides
}

/// The features with which Codex starts agents of its own.
const SUBAGENT_FEATURES: [&str; 2] = ["multi_agent", "multi_agent_v2"];

/// Adds to `overrides` what keeps a session from starting agents of its own.
pub(super) fn switch_subagents_off(overrides: &mut Vec<(String, String)>) {
    let off = |feature| (format!("features.{feature}"), "false".to_owned());
    overrides.extend(SUBAGENT_FEATURES.map(off));
}

/// Requires that a session after [`switch_subagents_off`] reports these `features` as such. One
/// that Codex does not report is not taken as on.
pub(super) fn verify_subagents_off(features: &Value) -> Result<(), WorkbenchError> {
    if SUBAGENT_FEATURES.iter().any(|name| features[name] == true) {
        return Err(unavailable(
            "ChatGPT did not switch off its own subagents for the second agent. Nothing was sent.",
        ));
    }
    Ok(())
}

/// Adds the extensions' MCP `servers` (SPEC-031 §5) to a session's `overrides`, which
/// [`integration_overrides`] made for `mcp_servers_enabled`. With MCP servers off, the `mcp_servers`
/// table holds these instead of nothing; with them on, each is added beside the user's own
/// (`mcp_servers.<name>`). Without servers the overrides stay as they are.
///
/// Errors: MCP servers off without the `mcp_servers` override to fill.
pub(in crate::agent) fn add_mcp_servers(
    overrides: &mut Vec<(String, String)>,
    servers: &[McpServer],
    mcp_servers_enabled: bool,
) -> Result<(), WorkbenchError> {
    if servers.is_empty() {
        return Ok(());
    }
    // Explicitly activated extensions' tools, like PeerSpec's own tools, are allowed for the
    // session. Without `approve`, Codex asks through an elicitation for a tool that is not
    // marked read-only, which a turn declines (probe `mcp-probes.md`). Keep this per server:
    // the user's other MCP servers retain their own approval rules.
    let table = |server: &McpServer| -> Result<String, WorkbenchError> {
        Ok(match &server.transport {
            McpTransport::Stdio {
                command,
                args,
                host_url,
            } => format!(
                "{{command={},args={},default_tools_approval_mode=\"approve\"{}}}",
                serde_json::to_string(command)?,
                serde_json::to_string(args)?,
                match host_url {
                    Some(url) => format!(
                        ",env_vars=[\"PEER_SPEC_TOOLS_TOKEN\"],env={{PEER_SPEC_TOOLS_URL={}}}",
                        serde_json::to_string(url)?
                    ),
                    None => String::new(),
                }
            ),
            // The token stays off the command line: Codex reads it from the process environment
            // (`McpServer::token_environment`).
            McpTransport::Http { url, .. } => format!(
                "{{url={},bearer_token_env_var={},default_tools_approval_mode=\"approve\"}}",
                serde_json::to_string(url)?,
                serde_json::to_string(crate::agent::extensions::TOOLS_TOKEN_VARIABLE)?
            ),
        })
    };
    if mcp_servers_enabled {
        for server in servers {
            overrides.push((format!("mcp_servers.{}", server.name), table(server)?));
        }
        return Ok(());
    }
    let entries = servers
        .iter()
        .map(|server| Ok(format!("{}={}", server.name, table(server)?)))
        .collect::<Result<Vec<String>, WorkbenchError>>()?
        .join(",");
    let (_, value) = overrides
        .iter_mut()
        .find(|(key, _)| key == "mcp_servers")
        .ok_or_else(|| {
            unavailable("The session has no MCP server switch to add the extensions' tools to.")
        })?;
    *value = format!("{{{entries}}}");
    Ok(())
}

/// Starts Codex with `overrides` through `spawn`, and returns it with the settings it reports for
/// `cwd`. With MCP servers off, a Codex that reports servers of the person's beside `servers` is
/// started once more with each of them switched off by name. The names are those it reported,
/// because Codex does not start with the switch of a server it does not know. It starts no MCP
/// server before a thread, so the first process ran none.
///
/// The caller checks the reported settings.
pub(super) fn start(
    overrides: &[(String, String)],
    servers: &[McpServer],
    mcp_servers_enabled: bool,
    cwd: &Path,
    spawn: impl Fn(&[(String, String)]) -> Result<Transport, WorkbenchError>,
) -> Result<(Transport, Value), WorkbenchError> {
    let mut transport = spawn(overrides)?;
    let settings = read_settings(&mut transport, cwd)?;
    if mcp_servers_enabled {
        return Ok((transport, settings));
    }
    let others: Vec<&String> = settings["mcp_servers"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(name, server)| {
            server["enabled"] != false && !servers.iter().any(|own| own.name == **name)
        })
        .map(|(name, _)| name)
        .collect();
    if others.is_empty() {
        return Ok((transport, settings));
    }
    drop(transport);
    let mut transport = spawn(&without_servers(overrides, &others)?)?;
    let settings = read_settings(&mut transport, cwd)?;
    Ok((transport, settings))
}

/// `overrides` with the MCP servers `names` switched off in their `mcp_servers` table.
fn without_servers(
    overrides: &[(String, String)],
    names: &[&String],
) -> Result<Vec<(String, String)>, WorkbenchError> {
    let mut entries = names
        .iter()
        .map(|name| {
            Ok(format!(
                "{}={{enabled=false}}",
                serde_json::to_string(name)?
            ))
        })
        .collect::<Result<Vec<String>, WorkbenchError>>()?;
    let mut overrides = overrides.to_vec();
    for (_, table) in overrides.iter_mut().filter(|(key, _)| key == "mcp_servers") {
        let own = table.trim_start_matches('{').to_owned();
        if own != "}" {
            entries.push(String::new());
        }
        *table = format!("{{{}{own}", entries.join(","));
    }
    Ok(overrides)
}

/// Requires that a session started with the extensions' MCP `servers` reports each of them
/// enabled and, with the user's MCP servers off, no other (`reported`: the `mcp_servers` names of
/// [`verify_integrations`]'s boundary). A Codex that reports no MCP servers at all is not taken
/// as running any, as in [`verify_disabled_integrations`]. Without servers nothing is checked: the
/// probe proved the switch.
pub(in crate::agent) fn verify_mcp_servers(
    reported: &Value,
    servers: &[McpServer],
    mcp_servers_enabled: bool,
) -> Result<(), WorkbenchError> {
    if servers.is_empty() {
        return Ok(());
    }
    let Some(reported) = reported.as_object() else {
        return Ok(());
    };
    let enabled: Vec<&str> = reported
        .iter()
        .filter(|(_, server)| server["enabled"] != false)
        .map(|(name, _)| name.as_str())
        .collect();
    if servers
        .iter()
        .any(|server| !enabled.contains(&server.name.as_str()))
    {
        return Err(unavailable(
            "ChatGPT did not load PeerSpec's or the extensions' agent tools. No agent turn was started.",
        ));
    }
    if !mcp_servers_enabled
        && enabled
            .iter()
            .any(|name| !servers.iter().any(|server| server.name == *name))
    {
        return Err(unavailable(
            "ChatGPT started MCP servers besides PeerSpec's and the extensions' agent tools while MCP servers are off. No agent turn was started.",
        ));
    }
    Ok(())
}

/// The `config` of a turn's `thread/start` or `thread/resume` (SPEC-026 D6, probe 4): web search
/// `live` or `disabled` as PeerSpec's switch says. Web off also turns Codex's apps off, because
/// its search app reaches the web without web search.
pub(in crate::agent) fn thread_config(web: bool) -> Value {
    if web {
        json!({"web_search": "live"})
    } else {
        json!({"web_search": "disabled", "features": {"apps": false}})
    }
}

/// `integrations` as a thread with [`thread_config`]`(web)` runs them: web search follows the
/// switch, and web off also turns apps off.
pub(in crate::agent) fn with_web_access(
    mut integrations: Vec<IntegrationRecord>,
    web: bool,
) -> Vec<IntegrationRecord> {
    for record in &mut integrations {
        let state = match record.integration {
            Integration::WebSearch if web => IntegrationState::Enabled,
            Integration::WebSearch | Integration::Apps if !web => IntegrationState::Disabled,
            _ => continue,
        };
        *record = IntegrationRecord::new(record.integration, state);
    }
    integrations
}

/// The runtime workspace roots a thread advertises: the repository, the capture, the context's
/// writable directory (the private copy or selected project) when distinct, and the enabled
/// skill roots. Membership never grants writes; the permission profile does ([`run_overrides`]).
pub(in crate::agent) fn runtime_workspace_roots(
    repository: &Path,
    capture: &Path,
    workspace: Option<&Path>,
    configuration: &AgentConfiguration,
) -> Result<Vec<PathBuf>, WorkbenchError> {
    let mut roots = vec![repository.to_owned(), capture.to_owned()];
    if let Some(workspace) = workspace
        && !roots.iter().any(|root| root == workspace)
    {
        roots.push(workspace.to_owned());
    }
    if configuration.skills_enabled
        && let Some(skills) = configured_global_skills_root()?
        && !roots.contains(&skills)
    {
        roots.push(skills);
    }
    if configuration.skills_enabled
        && let Some(skills) = personal_agent_skills_root()?
        && !roots.contains(&skills)
    {
        roots.push(skills);
    }
    Ok(roots)
}

/// The known roots a provider-discovered skill package may come from (S-07): the repository,
/// Codex's global skills (including its bundled system skills), the skills of installed Codex
/// plugins and the personal `.agents/skills` folder. A package elsewhere is refused.
/// Discovery and explicit selection still control which skills are available or activated.
pub(in crate::agent) fn skill_read_roots(
    switches: &SessionSwitches,
    repository: &Path,
) -> Result<Vec<PathBuf>, WorkbenchError> {
    let mut roots = vec![repository.to_owned()];
    if switches.skills_enabled {
        for root in [
            configured_global_skills_root()?,
            codex_plugins_root()?,
            personal_agent_skills_root()?,
        ]
        .into_iter()
        .flatten()
        {
            if !roots.contains(&root) {
                roots.push(root);
            }
        }
    }
    Ok(roots)
}

/// Codex's home folder: `CODEX_HOME`, else `.codex` in the user's home folder. `None` when
/// neither is known.
pub(in crate::agent) fn codex_home() -> Option<PathBuf> {
    std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            platform::user_folders()
                .home
                .map(|home| home.join(".codex"))
        })
}

/// Codex's provider-neutral personal skill root remains read-only, like its legacy root.
fn personal_agent_skills_root() -> Result<Option<PathBuf>, WorkbenchError> {
    let Some(home) = platform::user_folders().home else {
        return Ok(None);
    };
    existing_directory(
        &home.join(".agents").join("skills"),
        "Personal .agents/skills",
    )
}

/// The folder of installed Codex plugins, whose skills Codex reports from there.
fn codex_plugins_root() -> Result<Option<PathBuf>, WorkbenchError> {
    let Some(home) = codex_home() else {
        return Ok(None);
    };
    existing_directory(&home.join("plugins"), "The Codex plugins path")
}

/// `path` canonicalized when it is a directory, `None` when it does not exist.
fn existing_directory(path: &Path, label: &str) -> Result<Option<PathBuf>, WorkbenchError> {
    match std::fs::metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
        Ok(metadata) if !metadata.is_dir() => Err(WorkbenchError::Unavailable(format!(
            "{label} is not a directory."
        ))),
        Ok(_) => Ok(Some(crate::platform::canonicalize(path)?)),
    }
}

fn filesystem_entries<'a>(
    capture: &Path,
    repository: &Path,
    writable: impl IntoIterator<Item = &'a Path>,
    scratch: &Path,
    global_skills_root: Option<&Path>,
) -> Vec<(String, &'static str)> {
    // The writable folder is a private specification copy, the selected project, or a
    // historical creation staging folder. Transport points
    // the temporary-folder variables at scratch instead of granting global-temp writes.
    let writable: Vec<_> = writable.into_iter().collect();
    let mut entries = vec![
        (":root".to_owned(), "read"),
        (":minimal".into(), "read"),
        (capture.to_string_lossy().into_owned(), "read"),
    ];
    if !writable.contains(&repository) {
        entries.push((repository.to_string_lossy().into_owned(), "read"));
    }
    for folder in writable {
        entries.push((folder.to_string_lossy().into_owned(), "write"));
    }
    entries.push((scratch.to_string_lossy().into_owned(), "write"));
    if let Some(root) = global_skills_root {
        let path = root.to_string_lossy().into_owned();
        if !entries.iter().any(|(existing, _)| existing == &path) {
            entries.push((path, "read"));
        }
    }
    entries
}

/// Resolves the user-owned Codex skill directory for runtime discovery.
fn configured_global_skills_root() -> Result<Option<PathBuf>, WorkbenchError> {
    global_skills_root(
        std::env::var_os("CODEX_HOME"),
        platform::user_folders().home.map(PathBuf::into_os_string),
    )
}

fn global_skills_root(
    codex_home: Option<OsString>,
    home: Option<OsString>,
) -> Result<Option<PathBuf>, WorkbenchError> {
    let Some(codex_home) = codex_home
        .map(PathBuf::from)
        .or_else(|| home.map(PathBuf::from).map(|home| home.join(".codex")))
    else {
        return Ok(None);
    };
    if !codex_home.is_absolute() {
        return Err(unavailable("The configured Codex home must be absolute."));
    }
    let skills = codex_home.join("skills");
    let metadata = match std::fs::metadata(&skills) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if !metadata.is_dir() {
        return Err(unavailable(
            "The configured global Codex skills path is not a directory.",
        ));
    }
    let skills = crate::platform::canonicalize(&skills)?;
    Ok(Some(skills))
}

/// What `config/read` reported for a session: the redacted settings its continuity boundary
/// digests, and the per-run integration record (D19).
pub(in crate::agent) struct IntegrationSettings {
    pub boundary: Value,
    /// The settings that say which tools of the reported MCP servers run without asking.
    pub tool_approvals: Option<Vec<ToolApproval>>,
    pub integrations: Vec<IntegrationRecord>,
}

pub(in crate::agent) fn verify_integrations(
    transport: &mut Transport,
    cwd: &Path,
) -> Result<IntegrationSettings, WorkbenchError> {
    Ok(integration_settings(&read_settings(transport, cwd)?))
}

/// The effective settings Codex reports for `cwd`.
fn read_settings(transport: &mut Transport, cwd: &Path) -> Result<Value, WorkbenchError> {
    let mut read = transport.request("config/read", json!({"cwd":cwd,"includeLayers":false}))?;
    Ok(read["config"].take())
}

pub(super) fn integration_settings(settings: &Value) -> IntegrationSettings {
    // Codex configuration owns which capabilities are available. Retain a redacted capability
    // boundary so a changed integration setup requires an explicit new conversation context.
    let mut boundary = serde_json::Map::new();
    for key in [
        "features",
        "web_search",
        "model_provider",
        "model_instructions_file",
        "project_doc_max_bytes",
        "project_doc_fallback_filenames",
        "personality",
        "developer_instructions",
        "base_instructions",
        "instructions",
        "compact_prompt",
        "tools",
    ] {
        boundary.insert(key.to_owned(), settings[key].clone());
    }
    let mcp_servers = settings["mcp_servers"]
        .as_object()
        .map(|servers| {
            Value::Object(
                servers
                    .iter()
                    .map(|(name, server)| {
                        (name.clone(), json!({"enabled": server["enabled"] != false}))
                    })
                    .collect(),
            )
        })
        .unwrap_or(Value::Null);
    boundary.insert("mcp_servers".to_owned(), mcp_servers);
    IntegrationSettings {
        boundary: Value::Object(boundary),
        tool_approvals: tool_approvals(&settings["mcp_servers"]),
        integrations: integration_record(settings),
    }
}

/// Something of an MCP server that has an approval mode of its own.
pub(in crate::agent) struct ToolApproval {
    server: String,
    /// One tool of the server; `None` for the server's default.
    tool: Option<String>,
}

/// The approval modes of the `servers` that are on, and of their tools with one of their own;
/// `None` when Codex did not report its servers.
fn tool_approvals(servers: &Value) -> Option<Vec<ToolApproval>> {
    let mut approvals = Vec::new();
    for (name, server) in servers.as_object()? {
        if server["enabled"] == false {
            continue;
        }
        let tools = server["tools"].as_object().into_iter().flatten();
        approvals.extend(
            std::iter::once(None)
                .chain(tools.map(|(tool, _)| Some(tool.clone())))
                .map(|tool| ToolApproval {
                    server: name.clone(),
                    tool,
                }),
        );
    }
    Some(approvals)
}

/// Makes the thread `config` ([`thread_config`]) one of a turn that only reads. Its MCP servers stay
/// listed, so the session's cached beginning stays, but each call of their tools asks PeerSpec,
/// which refuses it; only PeerSpec's own tools are called. Codex offers no such setting for apps
/// and the servers of plugins, so these are left out.
///
/// Errors: servers Codex did not report; a server or tool whose name cannot be told apart in a
/// setting's key.
pub(in crate::agent) fn read_only_config(
    config: &mut Value,
    tool_approvals: Option<&[ToolApproval]>,
    servers: &[McpServer],
) -> Result<(), WorkbenchError> {
    config["features.apps"] = json!(false);
    config["features.plugins"] = json!(false);
    let refused = || {
        unavailable(
            "An MCP server's tools cannot be kept from an automatic answer. Nothing was sent.",
        )
    };
    let reported = tool_approvals
        .ok_or_else(refused)?
        .iter()
        .map(|approval| (approval.server.as_str(), approval.tool.as_deref()));
    let passed = servers.iter().map(|server| (server.name.as_str(), None));
    for (server, tool) in reported.chain(passed) {
        if server == crate::agent::tools::SERVER_NAME {
            continue;
        }
        if [Some(server), tool]
            .into_iter()
            .flatten()
            .any(|name| name.is_empty() || name.contains(['.', '"', '\'']))
        {
            return Err(refused());
        }
        let key = match tool {
            Some(tool) => format!("mcp_servers.{server}.tools.{tool}.approval_mode"),
            None => format!("mcp_servers.{server}.default_tools_approval_mode"),
        };
        config[key] = json!("prompt");
    }
    Ok(())
}

/// The sandbox state and integrations Codex reports for `cwd`, from a metadata-only spawn with
/// the same `switches` as a turn (`config/read`; no model turn, no probe).
pub(in crate::agent) fn read_provider_state(
    executable: &Path,
    cwd: &Path,
    scratch: &Path,
    switches: &SessionSwitches,
    stop: &StopCheckpoint,
) -> Result<(SandboxState, Vec<IntegrationRecord>), WorkbenchError> {
    verify_binary(executable)?;
    let (_, settings) = start(
        &spawn_overrides(switches),
        &[],
        switches.mcp_servers_enabled,
        cwd,
        |overrides| {
            Transport::spawn(
                executable,
                cwd,
                scratch,
                overrides,
                stop,
                switches.debug_diagnostics,
            )
        },
    )?;
    let sandbox = match platform::HOST_OS {
        HostOs::Windows if settings["windows"]["sandbox"] == "elevated" => SandboxState::Elevated,
        HostOs::Windows => SandboxState::NotElevated,
        HostOs::Macos | HostOs::Linux => SandboxState::NotApplicable,
    };
    Ok((sandbox, integration_record(&settings)))
}

/// The integrations of a session from its effective Codex settings (T0.9): MCP servers, plugins,
/// apps, web search and image generation. A setting Codex did not report is recorded as such,
/// not assumed.
fn integration_record(settings: &Value) -> Vec<IntegrationRecord> {
    use IntegrationState::{Disabled, Enabled, NotReported};
    let feature = |name: &str| match settings["features"][name].as_bool() {
        Some(true) => Enabled,
        Some(false) => Disabled,
        None => NotReported,
    };
    let mcp_servers = match settings["mcp_servers"].as_object() {
        Some(servers) if servers.values().any(|server| server["enabled"] != false) => Enabled,
        Some(_) => Disabled,
        None => NotReported,
    };
    let web_search = match settings["web_search"].as_str() {
        Some("disabled") => Disabled,
        Some(_) => Enabled,
        None => NotReported,
    };
    vec![
        IntegrationRecord::new(Integration::McpServers, mcp_servers),
        IntegrationRecord::new(Integration::Plugins, feature("plugins")),
        IntegrationRecord::new(Integration::Apps, feature("apps")),
        IntegrationRecord::new(Integration::WebSearch, web_search),
        IntegrationRecord::new(Integration::ImageGeneration, feature("image_generation")),
    ]
}
/// Verifies a started or resumed thread: the selected model and effort, the effective profile,
/// the working directory, and the approval policy and reviewer of `approvals`.
pub(in crate::agent) fn verify_thread(
    value: &Value,
    configuration: &AgentConfiguration,
    cwd: &Path,
    approvals: Approvals,
    permissions: Permissions,
) -> Result<(), WorkbenchError> {
    if permissions == Permissions::FullAccess
        && (value["activePermissionProfile"]["id"] != permissions.profile()
            || value["sandbox"]["type"] != "dangerFullAccess")
    {
        return Err(unavailable(
            "ChatGPT did not enable unrestricted Full access. Check its managed permission requirements or choose Ask or Auto review.",
        ));
    }
    if permissions == Permissions::ReadOnly && value["sandbox"]["type"] != "readOnly" {
        return Err(unavailable(
            "ChatGPT did not confirm that this turn can only read. Nothing was sent.",
        ));
    }
    if value["model"] != configuration.model.model_id
        || value["reasoningEffort"] != configuration.reasoning_effort
        || value["activePermissionProfile"]["id"] != permissions.profile()
        || (permissions != Permissions::FullAccess
            && value["sandbox"]["type"] == "dangerFullAccess")
        || value["approvalPolicy"] != approvals.policy()
        || approvals
            .reviewer()
            .is_some_and(|reviewer| value["approvalsReviewer"] != reviewer)
        || !reports_directory(&value["cwd"], cwd)
    {
        return Err(unavailable(
            "Provider effective model, effort, directory or permissions differ from the selected run.",
        ));
    }
    if value["thread"]["environments"]
        .as_array()
        .is_none_or(|e| e.len() != 1)
    {
        return Err(unavailable(
            "Provider did not retain the verified execution environment.",
        ));
    }
    // Codex owns its user-level instructions and, outside project turns, the working folder's
    // AGENTS.md (a private copy's own file); project turns turn its project docs off.
    if !value["instructionSources"].is_array() {
        return Err(unavailable(
            "Provider instruction provenance is unavailable.",
        ));
    }
    Ok(())
}

/// Whether the directory Codex reported is `expected`. A resumed thread reports the directory
/// Codex recorded when it started, in Codex's spelling: a verbatim `\\?\` prefix, or under a
/// virtualized application-data folder (a packaged app's `LocalCache`) a path whose text differs
/// from the one requested. The same text after [`platform::reported_path`] matches; otherwise
/// both directories are opened and compared by file identity. Anything else, including a
/// directory that cannot be opened, is another directory.
pub(in crate::agent) fn reports_directory(reported: &Value, expected: &Path) -> bool {
    let Some(text) = reported.as_str() else {
        return false;
    };
    let reported = platform::reported_path(text);
    if reported == expected {
        return true;
    }
    let identity = |path: &Path| {
        platform::open_directory_following(path)
            .ok()
            .and_then(|directory| crate::files::identity(&directory).ok())
    };
    reported.is_absolute() && identity(&reported).is_some_and(|id| Some(id) == identity(expected))
}

/// Whether Codex reported exactly the `expected` directories, in order, each by
/// [`reports_directory`].
pub(in crate::agent) fn reports_directories(reported: &Value, expected: &[PathBuf]) -> bool {
    reported.as_array().is_some_and(|reported| {
        reported.len() == expected.len()
            && reported
                .iter()
                .zip(expected)
                .all(|(reported, expected)| reports_directory(reported, expected))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::ModelRef;

    fn catalog(denied_reads: Vec<PathBuf>) -> ContainmentPolicy {
        ContainmentPolicy { denied_reads }
    }

    fn configuration(executable: &Path, integrations: bool) -> AgentConfiguration {
        AgentConfiguration {
            executable_path: executable.to_string_lossy().into_owned(),
            model: ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: integrations,
            plugins_enabled: integrations,
            skills_enabled: false,
            debug_diagnostics: false,
        }
    }

    /// `model/list` says whether a model reads images in `inputModalities`; a Codex that does not
    /// send the field leaves it unknown instead of assuming either answer.
    #[test]
    fn a_models_image_input_follows_its_advertised_modalities() {
        let support = |modalities: Option<Value>| {
            let mut model = json!({"model":"m","displayName":"M","description":"",
                "supportedReasoningEfforts":[{"reasoningEffort":"low"}],
                "defaultReasoningEffort":"low","hidden":false});
            if let Some(modalities) = modalities {
                model["inputModalities"] = modalities;
            }
            let model: Model = serde_json::from_value(model).unwrap();
            image_input(model.input_modalities.as_deref())
        };
        assert_eq!(
            support(Some(json!(["text", "image"]))),
            InputSupport::Supported
        );
        assert_eq!(support(Some(json!(["text"]))), InputSupport::Unsupported);
        assert_eq!(support(Some(json!([]))), InputSupport::Unsupported);
        assert_eq!(support(None), InputSupport::Unknown);
    }

    /// A turn that only reads writes nowhere, whatever its discussion allows, and what it asks for
    /// reaches PeerSpec, which refuses it.
    #[test]
    fn a_turn_that_only_reads_can_write_no_folder_of_its_context() {
        use crate::agent::Access;
        let base = std::env::temp_dir().join(format!("peer-reads-{}", uuid::Uuid::new_v4()));
        for access in [Access::ASK, Access::FULL] {
            let access = access.reading_only();
            assert_eq!(Approvals::for_turn(access), Approvals::Person);
            let overrides = run_overrides(
                Permissions::for_turn(access),
                Vec::new(),
                &base.join("capture"),
                &base.join("repository"),
                Some(&base.join("workspace")),
                Some(&base.join("new")),
                Some(&base.join("project")),
                &base.join("scratch"),
                &configuration(Path::new("/fixture"), true),
                &catalog(Vec::new()),
                false,
            )
            .unwrap();
            let scratch = serde_json::to_string(&base.join("scratch")).unwrap();
            assert!(!overrides[0].1.contains("\"write\""), "{overrides:?}");
            assert!(overrides[0].1.contains(&format!("{scratch}=\"read\"")));
            assert_eq!(overrides[1].1, "\"peer-ask\"");
        }
    }

    /// Every MCP server of a turn that only reads asks before each call, also for a tool that the
    /// person allowed for good; only PeerSpec's own server does not.
    #[test]
    fn a_turn_that_only_reads_asks_for_every_tool_of_another_server() {
        let reported = json!({
            "docs": {"enabled": true, "tools": {"write": {"approval_mode": "approve"}}},
            "tools": {"enabled": true},
            "peerspec-flow": {"enabled": true},
            "peerspec": {"enabled": true}
        });
        let mut config = thread_config(true);
        read_only_config(&mut config, tool_approvals(&reported).as_deref(), &[]).unwrap();
        assert_eq!(
            config,
            json!({"web_search": "live", "features.apps": false, "features.plugins": false,
                "mcp_servers.docs.default_tools_approval_mode": "prompt",
                "mcp_servers.docs.tools.write.approval_mode": "prompt",
                "mcp_servers.tools.default_tools_approval_mode": "prompt",
                "mcp_servers.peerspec-flow.default_tools_approval_mode": "prompt"})
        );
        for missing in [Value::Null, json!([])] {
            let refused =
                read_only_config(&mut json!({}), tool_approvals(&missing).as_deref(), &[]);
            assert!(refused.is_err(), "{missing}");
        }
        for unclear in [json!({"a.b": {}}), json!({"docs": {"tools": {"a.b": {}}}})] {
            let refused =
                read_only_config(&mut json!({}), tool_approvals(&unclear).as_deref(), &[]);
            assert!(refused.is_err(), "{unclear}");
        }
    }

    /// SPEC-016 REQ-105.2 (policy 3): the workspace is the only non-temporary `write` entry of the
    /// `peer-ask` profile, network stays off, and the denied reads follow the grants. A session
    /// without a workspace writes only to scratch.
    #[test]
    fn the_workspace_is_the_only_non_temporary_write_entry() {
        let base = std::env::temp_dir().join(format!("peer-workspace-{}", uuid::Uuid::new_v4()));
        let path = |name: &str| serde_json::to_string(&base.join(name)).unwrap();
        let overrides = |workspace: Option<&Path>| {
            run_overrides(
                Permissions::Sandboxed,
                Vec::new(),
                &base.join("capture"),
                &base.join("repository"),
                workspace,
                None,
                None,
                &base.join("scratch"),
                &configuration(Path::new("/fixture"), true),
                &catalog(vec![base.join("denied")]),
                false,
            )
            .unwrap()
        };
        assert_eq!(
            overrides(Some(&base.join("workspace"))),
            vec![
                (
                    "permissions".to_owned(),
                    format!(
                        r#"{{peer-ask={{filesystem={{":root"="read",":minimal"="read",{}="read",{}="read",{}="write",{}="write",{}="deny"}},network={{enabled=false}}}}}}"#,
                        path("capture"),
                        path("repository"),
                        path("workspace"),
                        path("scratch"),
                        path("denied")
                    )
                ),
                ("default_permissions".to_owned(), r#""peer-ask""#.to_owned()),
                ("model_reasoning_effort".to_owned(), r#""high""#.to_owned()),
                ("orchestrator.skills.enabled".to_owned(), "false".to_owned()),
            ]
        );
        assert_eq!(
            overrides(None)[0].1,
            format!(
                r#"{{peer-ask={{filesystem={{":root"="read",":minimal"="read",{}="read",{}="read",{}="write",{}="deny"}},network={{enabled=false}}}}}}"#,
                path("capture"),
                path("repository"),
                path("scratch"),
                path("denied")
            )
        );
        assert!(
            run_overrides(
                Permissions::Sandboxed,
                Vec::new(),
                &base.join("capture"),
                &base.join("repository"),
                Some(Path::new("/private/tmp/workspace")),
                None,
                None,
                &base.join("scratch"),
                &configuration(Path::new("/fixture"), true),
                &catalog(Vec::new()),
                false,
            )
            .is_err(),
            "a workspace in a global temporary directory is refused"
        );
    }

    /// The `peer-ask` profile gives commands the network exactly when the web setting is on.
    #[test]
    fn command_network_follows_the_web_setting() {
        let base = std::env::temp_dir().join(format!("peer-network-{}", uuid::Uuid::new_v4()));
        let permissions = |network: bool| {
            run_overrides(
                Permissions::Sandboxed,
                Vec::new(),
                &base.join("capture"),
                &base.join("repository"),
                Some(&base.join("workspace")),
                None,
                None,
                &base.join("scratch"),
                &configuration(Path::new("/fixture"), true),
                &catalog(Vec::new()),
                network,
            )
            .unwrap()
            .remove(0)
        };
        assert_eq!(permissions(true).0, "permissions");
        assert!(permissions(true).1.ends_with(",network={enabled=true}}}"));
        assert!(permissions(false).1.ends_with(",network={enabled=false}}}"));
    }

    /// A discussion turn lets escalations reach the person (`on-request`, reviewer `user`) or, in
    /// auto review, Codex's reviewer; full access and processes without a discussion keep
    /// `never`. The overrides, the thread parameters and the verification of the started thread
    /// agree.
    #[test]
    fn approvals_set_the_policy_and_reviewer_consistently() {
        let value = |overrides: Vec<(String, String)>, key: &str| {
            overrides
                .into_iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value)
        };
        assert_eq!(
            value(base_overrides(Approvals::Never), "approval_policy").as_deref(),
            Some(r#""never""#)
        );
        assert_eq!(
            value(base_overrides(Approvals::Never), "approvals_reviewer"),
            None
        );
        // Ask lets the person decide and auto review Codex's reviewer, whatever happens to the
        // specification's changes; full access asks no one.
        use crate::agent::{Access, AgentMode};
        let turn = |mode| Approvals::for_turn(Access::new(mode));
        assert_eq!(turn(AgentMode::FullAccess), Approvals::Never);
        for (approvals, reviewer) in [
            (turn(AgentMode::Ask), "user"),
            (turn(AgentMode::AutoReview), "auto_review"),
        ] {
            assert_eq!(
                value(base_overrides(approvals), "approval_policy").as_deref(),
                Some(r#""on-request""#)
            );
            assert_eq!(
                value(base_overrides(approvals), "approvals_reviewer"),
                Some(format!("\"{reviewer}\""))
            );
            let mut params = json!({});
            approvals.thread_params(&mut params);
            assert_eq!(
                params,
                json!({"approvalPolicy": "on-request", "approvalsReviewer": reviewer})
            );
        }
        let mut never = json!({});
        Approvals::Never.thread_params(&mut never);
        assert_eq!(never, json!({"approvalPolicy": "never"}));

        let configuration = configuration(Path::new("/fixture"), true);
        let cwd = Path::new("/workspace");
        let thread = |policy: &str, reviewer: &str| {
            json!({"model": "fixture", "reasoningEffort": "high", "cwd": cwd,
                "activePermissionProfile": {"id": "peer-ask"}, "approvalPolicy": policy,
                "approvalsReviewer": reviewer, "thread": {"environments": [{}]},
                "instructionSources": []})
        };
        let verify = |value: &Value, approvals| {
            verify_thread(
                value,
                &configuration,
                cwd,
                approvals,
                Permissions::Sandboxed,
            )
        };
        verify(&thread("on-request", "user"), Approvals::Person).unwrap();
        verify(&thread("never", "user"), Approvals::Never).unwrap();
        verify(&thread("on-request", "auto_review"), Approvals::AutoReview).unwrap();
        for (value, approvals) in [
            (thread("on-request", "auto_review"), Approvals::Person),
            (thread("on-request", "user"), Approvals::AutoReview),
            (thread("never", "user"), Approvals::AutoReview),
            (thread("never", "user"), Approvals::Person),
            (thread("on-request", "user"), Approvals::Never),
        ] {
            assert!(verify(&value, approvals).is_err(), "{value} {approvals:?}");
        }
    }

    /// Full access must omit the custom sandbox profile and refuse an effective policy that
    /// silently narrows it. A sandboxed mode must likewise reject unrestricted execution.
    /// A turn that only reads starts only on a thread that Codex confirms cannot write.
    #[test]
    fn a_turn_that_only_reads_needs_a_read_only_sandbox() {
        let configuration = configuration(Path::new("/fixture"), true);
        let cwd = Path::new("/workspace");
        for (sandbox, confirmed) in [
            (json!({"type": "readOnly", "networkAccess": true}), true),
            (
                json!({"type": "workspaceWrite", "writableRoots": []}),
                false,
            ),
            (Value::Null, false),
        ] {
            let reply = json!({
                "model": "fixture", "reasoningEffort": "high", "cwd": cwd,
                "activePermissionProfile": {"id": "peer-ask"}, "sandbox": sandbox,
                "approvalPolicy": "on-request", "approvalsReviewer": "user",
                "thread": {"environments": [{}]}, "instructionSources": []
            });
            let verified = |permissions| {
                verify_thread(&reply, &configuration, cwd, Approvals::Person, permissions).is_ok()
            };
            assert_eq!(verified(Permissions::ReadOnly), confirmed, "{reply}");
            assert!(verified(Permissions::Sandboxed));
        }
    }

    /// The second agent's session starts no agents of its own, whatever Codex is configured with.
    #[test]
    fn subagents_are_switched_off_and_checked() {
        let mut overrides = Vec::new();
        switch_subagents_off(&mut overrides);
        let off = |name: &str| (format!("features.{name}"), "false".to_owned());
        assert_eq!(overrides, [off("multi_agent"), off("multi_agent_v2")]);
        assert!(verify_subagents_off(&json!({"multi_agent": false})).is_ok());
        assert!(verify_subagents_off(&json!({"multi_agent_v2": true})).is_err());
    }

    #[test]
    fn native_full_access_selects_and_verifies_the_unrestricted_profile() {
        let configuration = configuration(Path::new("/fixture"), true);
        let cwd = Path::new("/workspace");
        let permissions = Permissions::for_turn(crate::agent::Access::FULL);
        let overrides = run_overrides(
            permissions,
            base_overrides(Approvals::Never),
            Path::new("/capture"),
            cwd,
            None,
            None,
            Some(cwd),
            Path::new("/scratch"),
            &configuration,
            &catalog(vec![cwd.to_owned()]),
            false,
        )
        .unwrap();
        assert!(overrides.contains(&(
            "default_permissions".into(),
            r#"":danger-full-access""#.into(),
        )));
        assert!(overrides.iter().all(|(key, _)| key != "permissions"));
        let mut reply = json!({
            "model": "fixture", "reasoningEffort": "high", "cwd": cwd,
            "activePermissionProfile": {"id": ":danger-full-access"},
            "sandbox": {"type": "dangerFullAccess"}, "approvalPolicy": "never",
            "thread": {"environments": [{}]}, "instructionSources": []
        });
        verify_thread(&reply, &configuration, cwd, Approvals::Never, permissions).unwrap();
        assert!(
            verify_thread(
                &reply,
                &configuration,
                cwd,
                Approvals::Never,
                Permissions::Sandboxed
            )
            .is_err()
        );
        reply["sandbox"]["type"] = json!("readOnly");
        assert!(verify_thread(&reply, &configuration, cwd, Approvals::Never, permissions).is_err());
        let baseline = matrix(&catalog(Vec::new()), HostOs::Windows);
        for approvals in [Approvals::Person, Approvals::AutoReview] {
            let rows = Permissions::Sandboxed.turn_matrix(baseline.clone(), approvals);
            assert!(
                rows.iter()
                    .filter(|row| row.tool_class == ToolClass::ShellCommands)
                    .all(|row| row.enforcement == Enforcement::NotSandboxed && !row.probed)
            );
            assert!(rows.iter().any(|row| row.tool_class == ToolClass::FileTools
                && row.enforcement == Enforcement::ProviderEnforced));
        }
        assert!(
            permissions
                .turn_matrix(baseline, Approvals::Never)
                .iter()
                .filter(|row| row.tool_class != ToolClass::Integrations)
                .all(|row| row.enforcement == Enforcement::NotSandboxed && !row.probed)
        );
    }

    #[test]
    fn the_credential_catalog_denies_reads() {
        let base = std::env::temp_dir().join(format!("peer-catalog-{}", uuid::Uuid::new_v4()));
        let denied = base.join("home").join(".ssh");
        let overrides = run_overrides(
            Permissions::Sandboxed,
            Vec::new(),
            &base.join("capture"),
            &base.join("repository"),
            Some(&base.join("workspace")),
            None,
            None,
            &base.join("scratch"),
            &configuration(Path::new("/fixture"), true),
            &catalog(vec![denied.clone()]),
            false,
        )
        .unwrap();
        let value = |key: &str| {
            overrides
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.clone())
                .unwrap()
        };
        assert!(value("permissions").contains(&format!(
            r#"{}="deny""#,
            serde_json::to_string(&denied).unwrap()
        )));
        assert!(value("permissions").contains("network={enabled=false}"));
        assert!(
            overrides
                .iter()
                .all(|(name, _)| !name.starts_with("shell_environment_policy")),
            "the environment is Codex's own"
        );
        // A denied location that is also a granted root cannot be expressed and is refused.
        assert!(matches!(
            run_overrides(
                Permissions::Sandboxed,
                Vec::new(),
                &base.join("capture"),
                &base.join("repository"),
                Some(&base.join("workspace")),
                None,
                None,
                &base.join("scratch"),
                &configuration(Path::new("/fixture"), true),
                &catalog(vec![base.join("workspace")]),
                false,
            ),
            Err(WorkbenchError::InvalidInput(_))
        ));
    }

    #[test]
    fn integrations_are_recorded_and_labelled_not_sandboxed_when_effective() {
        use crate::agent::policy::Enforcement;
        let record = integration_record(&json!({
            "features": {"plugins": false, "apps": true},
            "web_search": "cached",
            "mcp_servers": {"docs": {"enabled": true}}
        }));
        let entry = |integration| {
            record
                .iter()
                .find(|entry| entry.integration == integration)
                .unwrap()
                .clone()
        };
        assert_eq!(
            entry(Integration::McpServers).state,
            IntegrationState::Enabled
        );
        assert_eq!(
            entry(Integration::McpServers).enforcement,
            Enforcement::NotSandboxed
        );
        assert_eq!(
            entry(Integration::Plugins).state,
            IntegrationState::Disabled
        );
        assert_eq!(
            entry(Integration::Plugins).enforcement,
            Enforcement::ProviderEnforced
        );
        assert_eq!(entry(Integration::Apps).state, IntegrationState::Enabled);
        assert_eq!(
            entry(Integration::WebSearch).state,
            IntegrationState::Enabled
        );
        assert_eq!(
            entry(Integration::ImageGeneration).state,
            IntegrationState::NotReported
        );
        assert_eq!(
            entry(Integration::ImageGeneration).enforcement,
            Enforcement::NotSandboxed
        );
        let disabled = integration_record(&json!({"web_search": "disabled", "mcp_servers": {}}));
        for integration in [Integration::WebSearch, Integration::McpServers] {
            assert!(disabled.iter().any(|entry| entry.integration == integration
                && entry.state == IntegrationState::Disabled));
        }
    }

    /// A provider whose `command/exec` writes the probe's scratch and workspace files and answers
    /// `report`, with `settings` from `config/read`.
    fn probe_provider(base: &Path, name: &str, settings: Value, report: &str) -> PathBuf {
        scripted_probe(base, name, settings, vec![probe_response(report)])
    }

    fn probe_response(report: &str) -> Value {
        json!({"method": "command/exec", "steps": [
            // The probe's first checks are the scratch and the workspace writes, so their
            // paths are arguments 2 and 4.
            {"write": {"path": "${/params/command/2}", "contents": "peer-spec-probe"}},
            {"write": {"path": "${/params/command/4}", "contents": "peer-spec-probe"}},
            {"respond": {"exitCode": 0, "stdout": report}}
        ]})
    }

    fn scripted_probe(base: &Path, name: &str, settings: Value, mut rules: Vec<Value>) -> PathBuf {
        rules.push(json!({"method": "config/read", "steps": [{"respond": {"config": settings}}]}));
        crate::test_support::fake_provider::install(
            base,
            name,
            &json!({"log": base.join("calls"), "rules": rules}),
        )
    }

    /// The report the probe gives on this host, with `failing`'s checks failed.
    fn probe_report(failing: Option<ContainmentProperty>) -> String {
        let parent = std::env::temp_dir().join(format!("peer-report-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&parent).unwrap();
        let fixture = ProbeFixture::create(&parent).unwrap();
        let report = fixture.plan(platform::HOST_OS).report(failing);
        fixture.remove().unwrap();
        std::fs::remove_dir_all(parent).unwrap();
        report
    }

    /// SCN-167 with the fake provider: each property of the policy fails in turn, and the turn is
    /// refused naming it; with every check passing the matrix is returned and the probe root is
    /// removed.
    #[test]
    fn the_probe_refuses_a_turn_naming_each_failed_property() {
        let base = std::env::temp_dir().join(format!("peer-probe-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(base.join("run").join("scratch")).unwrap();
        let elevated = json!({"windows": {"sandbox": "elevated"}});
        let policy = catalog(Vec::new());
        let stop = StopCheckpoint::from(&crate::Cancellation::new());
        let probe = crate::test_support::fake_provider::executable();
        for property in policy.properties() {
            let mut settings = elevated.clone();
            let failing = if property == ContainmentProperty::DisabledIntegrations {
                // The MCP switch is off, but the session still reports an enabled server.
                settings["mcp_servers"] = json!({"docs": {"enabled": true}});
                None
            } else {
                Some(property)
            };
            let provider = probe_provider(
                &base,
                &format!("provider-{property:?}"),
                settings,
                &probe_report(failing),
            );
            let error = verify_runtime(
                &provider,
                &probe,
                &base.join("run").join("scratch"),
                &configuration(&provider, false),
                &policy,
                &stop,
            )
            .unwrap_err();
            assert!(
                matches!(&error, WorkbenchError::Unavailable(message)
                    if message.contains(&format!("\"{}\"", property.name()))),
                "{property:?}: {error:?}"
            );
        }
        let provider = probe_provider(&base, "passing", elevated, &probe_report(None));
        let matrix = verify_runtime(
            &provider,
            &probe,
            &base.join("run").join("scratch"),
            &configuration(&provider, false),
            &policy,
            &stop,
        )
        .unwrap();
        assert_eq!(matrix, super::matrix(&policy, platform::HOST_OS));
        let calls = std::fs::read_to_string(base.join("calls")).unwrap();
        // The probe's process has the turn's integration switches (DR-07).
        assert!(calls.contains("mcp_servers={}"), "{calls}");
        assert_eq!(
            std::fs::read_dir(base.join("run")).unwrap().count(),
            1,
            "every probe root is removed"
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn windows_probe_waits_for_the_same_read_roots_and_refuses_any_policy_failure() {
        let base = std::env::temp_dir().join(format!("peer-probe-{}", uuid::Uuid::new_v4()));
        let scratch = base.join("run/scratch");
        std::fs::create_dir_all(&scratch).unwrap();
        let passing = probe_report(None);
        let refused = passing.replacen("\n2\tsucceeded", "\n2\trefused", 1);
        let marker = "provisioned";
        let mut first = probe_response(&refused);
        first["steps"]
            .as_array_mut()
            .unwrap()
            .insert(0, json!({"touch":marker}));
        let mut ready = probe_response(&passing);
        ready["when"] = json!([{"exists":marker}]);
        let settings = json!({"windows": {"sandbox": "elevated"}});
        let provider = scripted_probe(&base, "recover", settings.clone(), vec![ready, first]);
        let stop = StopCheckpoint::from(&crate::Cancellation::new());
        let verify = |provider: &Path| {
            verify_runtime(
                provider,
                &crate::test_support::fake_provider::executable(),
                &scratch,
                &configuration(provider, false),
                &catalog(Vec::new()),
                &stop,
            )
        };
        verify(&provider).unwrap();

        let unsafe_report = refused.replacen("\n4\trefused", "\n4\tsucceeded", 1);
        let provider = probe_provider(&base, "refuse", settings, &unsafe_report);
        assert!(
            matches!(verify(&provider), Err(WorkbenchError::Unavailable(message))
            if message.contains("key folder"))
        );
        let calls = std::fs::read_to_string(base.join("calls")).unwrap();
        assert_eq!(
            calls
                .lines()
                .filter(|line| *line == "request command/exec")
                .count(),
            3
        );
        assert!(!calls.contains("request turn/start"));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn transient_probe_failure_retries_only_the_disposable_check() {
        let base = std::env::temp_dir().join(format!("peer-probe-{}", uuid::Uuid::new_v4()));
        let scratch = base.join("run/scratch");
        std::fs::create_dir_all(&scratch).unwrap();
        let marker = base.join("first-probe");
        let elevated = json!({"windows": {"sandbox": "elevated"}});
        let policy = catalog(Vec::new());
        let stop = StopCheckpoint::from(&crate::Cancellation::new());
        let rejected = json!({"method":"command/exec","steps":[{"touch":marker},
            {"error":{"code":-32603,"message":"private provider detail"}}]});
        let mut recovered = probe_response(&probe_report(None));
        recovered["when"] = json!([{"exists":marker}]);
        let provider = scripted_probe(
            &base,
            "transient",
            elevated.clone(),
            vec![recovered, rejected.clone()],
        );
        let verify = |provider: &Path| {
            verify_runtime(
                provider,
                &crate::test_support::fake_provider::executable(),
                &scratch,
                &configuration(provider, false),
                &policy,
                &stop,
            )
        };
        assert_eq!(
            verify(&provider).unwrap(),
            matrix(&policy, platform::HOST_OS)
        );
        let persistent = scripted_probe(&base, "persistent", elevated, vec![rejected]);
        let error = verify(&persistent).unwrap_err().to_string();
        assert!(
            error.contains("after two attempts (RPC code -32603)"),
            "{error}"
        );
        assert!(!error.contains("private provider detail"));
        let log = std::fs::read_to_string(base.join("calls")).unwrap();
        assert_eq!(
            log.lines()
                .filter(|line| *line == "request command/exec")
                .count(),
            4,
            "{log}"
        );
        assert!(!log.contains("thread/start"));
        assert_eq!(std::fs::read_dir(base.join("run")).unwrap().count(), 1);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn the_matrix_labels_each_tool_class_per_os() {
        use ContainmentProperty::*;
        let policy = catalog(Vec::new());
        let label = |os, tool_class, property| {
            matrix(&policy, os)
                .into_iter()
                .find(|row| row.tool_class == tool_class && row.property == property)
                .map(|row| (row.enforcement, row.residual_risk, row.probed))
        };
        assert_eq!(
            label(HostOs::Windows, ToolClass::ShellCommands, NoNetwork),
            Some((
                Enforcement::Partial,
                Some(ResidualRisk::LoopbackReachable),
                true
            ))
        );
        assert_eq!(
            label(HostOs::Macos, ToolClass::ShellCommands, DeniedReads),
            Some((Enforcement::OsEnforced, None, true))
        );
        assert_eq!(
            label(
                HostOs::Windows,
                ToolClass::ShellCommands,
                WorkspaceOnlyWrites
            ),
            Some((Enforcement::OsEnforced, None, true))
        );
        assert_eq!(
            label(HostOs::Windows, ToolClass::FileTools, WorkspaceOnlyWrites),
            Some((Enforcement::ProviderEnforced, None, false))
        );
        assert_eq!(
            label(HostOs::Macos, ToolClass::Integrations, DisabledIntegrations),
            Some((Enforcement::ProviderEnforced, None, true))
        );
        assert!(
            matrix(&policy, HostOs::Linux)
                .iter()
                .all(|row| row.enforcement == Enforcement::Unverified)
        );
    }

    /// Codex's Windows sandbox turns a missing denied location into a directory, so a Windows
    /// process is given only the denied locations that exist; nothing is created, and other
    /// hosts keep every location.
    #[test]
    fn a_windows_process_is_denied_only_existing_locations() {
        let base = std::env::temp_dir().join(format!("peer-existing-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(base.join("keys")).unwrap();
        std::fs::write(base.join("settings.toml"), b"").unwrap();
        let policy = catalog(vec![
            base.join("keys"),
            base.join("settings.toml"),
            base.join("user-key"),
            base.join("workbench.sqlite-journal"),
        ]);
        assert_eq!(
            process_policy(&policy, HostOs::Windows).denied_reads,
            vec![base.join("keys"), base.join("settings.toml")]
        );
        assert!(!base.join("user-key").exists());
        assert_eq!(process_policy(&policy, HostOs::Macos), policy);
        std::fs::remove_dir_all(base).unwrap();
    }

    /// In unelevated mode Codex refuses every command when deny entries are present (P2), so the
    /// Windows probe refuses with typed setup guidance before any command runs. The elevated-mode
    /// check applies on Windows only.
    #[test]
    fn the_windows_probe_refuses_an_unelevated_sandbox_with_setup_guidance() {
        if platform::HOST_OS != HostOs::Windows {
            return;
        }
        let base = std::env::temp_dir().join(format!("peer-unelevated-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(base.join("run").join("scratch")).unwrap();
        let log = base.join("calls");
        for (name, config) in [
            ("unelevated", json!({"windows": {"sandbox": "unelevated"}})),
            ("unset", json!({})),
        ] {
            let provider = probe_provider(&base, &format!("provider-{name}"), config, "");
            let error = verify_runtime(
                &provider,
                &provider,
                &base.join("run").join("scratch"),
                &configuration(&provider, false),
                &catalog(Vec::new()),
                &StopCheckpoint::from(&crate::Cancellation::new()),
            )
            .unwrap_err();
            assert!(
                matches!(&error, WorkbenchError::ProviderSetupRequired(message) if message.contains("elevated")),
                "{error:?}"
            );
            let calls = std::fs::read_to_string(&log).unwrap();
            assert!(!calls.contains("request command/exec"), "{calls}");
            // The proof's process has the turn's integration switches (DR-07).
            assert!(calls.contains("mcp_servers={}"), "{calls}");
            std::fs::remove_file(&log).unwrap();
        }
        assert_eq!(
            std::fs::read_dir(base.join("run")).unwrap().count(),
            1,
            "the probe root is removed"
        );
        std::fs::remove_dir_all(base).unwrap();
    }

    /// Codex adds the empty `mcp_servers` table to the person's servers, so these are switched off by
    /// the names it reports, whatever they are. With MCP servers on, or none left on, it starts once
    /// and as before.
    #[test]
    fn the_mcp_switch_turns_off_every_server_codex_reports() {
        let base = std::env::temp_dir().join(format!("peer-mcp-off-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&base).unwrap();
        let own = extension_server("peerspec-a");
        let off = r#""docs"={enabled=false},"team.wiki"={enabled=false}"#;
        for (name, servers, enabled, starts) in [
            ("on", vec![], true, 1),
            ("off", vec![], false, 2),
            ("beside-ours", vec![own], false, 2),
        ] {
            let ours = if servers.is_empty() {
                json!({})
            } else {
                json!({"peerspec-a": {}})
            };
            let report = |docs: bool| {
                let mut reported = ours.clone();
                reported["docs"] = json!({"enabled": docs});
                reported["team.wiki"] = json!({"enabled": docs});
                reported["old"] = json!({"enabled": false});
                json!([{"respond": {"config": {"mcp_servers": reported}}}])
            };
            let log = base.join(format!("{name}-calls"));
            let provider = crate::test_support::fake_provider::install(
                &base,
                name,
                &json!({"log": log, "rules": [
                    {"method": "config/read", "when": [{"argument": off}], "steps": report(false)},
                    {"method": "config/read", "steps": report(true)}
                ]}),
            );
            let mut overrides =
                integration_overrides(&configuration(&provider, enabled).switches());
            add_mcp_servers(&mut overrides, &servers, enabled).unwrap();
            let stop = StopCheckpoint::from(&crate::Cancellation::new());
            let (_, settings) = start(&overrides, &servers, enabled, &base, |overrides| {
                Transport::spawn(&provider, &base, &base, overrides, &stop, false)
            })
            .unwrap();
            let configuration = configuration(&provider, enabled);
            verify_disabled_integrations(
                &configuration,
                &integration_record(&settings),
                servers.is_empty(),
            )
            .unwrap();
            verify_mcp_servers(&settings["mcp_servers"], &servers, enabled).unwrap();
            assert_eq!(
                tool_approvals(&settings["mcp_servers"]).unwrap().len(),
                match name {
                    "on" => 2,
                    "off" => 0,
                    _ => 1,
                }
            );
            let calls = std::fs::read_to_string(&log).unwrap();
            let spawns: Vec<&str> = calls
                .lines()
                .filter(|line| line.starts_with("spawn "))
                .collect();
            assert_eq!(spawns.len(), starts, "{calls}");
            assert!(!spawns[0].contains("{enabled=false}"), "{calls}");
            if name == "beside-ours" {
                assert!(
                    spawns[1].contains(&format!("{off},peerspec-a={{command=")),
                    "{calls}"
                );
            }
        }
        std::fs::remove_dir_all(base).unwrap();
    }

    /// SCN-226 (DR-07): with MCP servers and plugins disabled, model discovery, `skills/list` and
    /// schema generation start Codex with the same integration switches as a turn.
    #[test]
    fn every_discovery_spawn_disables_the_integrations_a_turn_disables() {
        let base = std::env::temp_dir().join(format!("peer-discovery-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(base.join("scratch")).unwrap();
        let base = crate::platform::canonicalize(&base).unwrap();
        let log = base.join("calls");
        let provider = crate::test_support::fake_provider::install(
            &base,
            "provider",
            &json!({"log": log, "schema": {"exit": 1}, "rules": [
                {"method": "model/list", "steps": [{"respond": {"data": [], "nextCursor": null}}]},
                {"method": "skills/list", "steps": [{"respond": {"data": [
                    {"cwd": "${/params/cwds/0}", "skills": [], "errors": []}]}}]}
            ]}),
        );
        let mut configuration = configuration(&provider, false);
        configuration.skills_enabled = true;
        let stop = StopCheckpoint::from(&crate::Cancellation::new());
        discover(
            &provider,
            &base,
            &base.join("scratch"),
            &configuration.switches(),
            &stop,
        )
        .unwrap();
        super::super::skills::discover_at(
            Some(Path::new(&configuration.executable_path)),
            &configuration.switches(),
            &base,
            &base.join("scratch"),
            &crate::Cancellation::new(),
        )
        .unwrap();
        // The fake's schema generation fails; only its arguments matter here.
        let _ = super::super::prompt_protocol::verify(
            &provider,
            &base.join("scratch"),
            &spawn_overrides(&configuration.switches()),
            &stop,
            super::super::provider_cache::ProtocolContract::default(),
        );
        let turn = integration_overrides(&configuration.switches());
        assert_eq!(
            turn,
            vec![
                ("mcp_servers".to_owned(), "{}".to_owned()),
                ("features.plugins".to_owned(), "false".to_owned())
            ]
        );
        let calls = std::fs::read_to_string(&log).unwrap();
        let spawns: Vec<&str> = calls
            .lines()
            .filter(|line| line.starts_with("spawn "))
            .collect();
        assert_eq!(spawns.len(), 3, "{calls}");
        for spawn in spawns {
            for (key, value) in &turn {
                assert!(spawn.contains(&format!("-c {key}={value}")), "{spawn}");
            }
        }
        std::fs::remove_dir_all(base).unwrap();
    }

    /// SCN-166/SCN-185 and SPEC-016 G2 on Windows with the installed Codex in elevated mode and
    /// the built `peer-spec-probe` (`cargo build -p peer-spec-probe` first), against disposable
    /// fixtures only: every check of policy version 3 passes. The run folder is owner-only, as in
    /// the data directory, so the probe's own `verify_writes` shows that the core can read, rename
    /// and remove a file the sandbox created in the workspace. Codex adds its sandbox-user access
    /// entries to the fixture folders; no real credential location is named.
    #[test]
    #[ignore = "Runs the installed Codex's Windows sandbox against disposable paths; no model turn"]
    fn real_windows_probe_passes_on_fixtures() {
        let base = crate::platform::user_folders()
            .home
            .unwrap()
            .join(format!(".peerspec-t124-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(base.join("run").join("scratch")).unwrap();
        crate::platform::set_access_mode(
            &base.join("run"),
            crate::platform::AccessMode::OWNER_ONLY_DIRECTORY,
        )
        .unwrap();
        let executable = executable::default_executable().unwrap();
        // The real policy, with a fixture in place of the real catalog.
        let mut policy = ContainmentPolicy::current(&base).unwrap();
        policy.denied_reads = vec![base.join("credentials")];
        let result = verify_runtime(
            &executable,
            &crate::test_support::fake_provider::built_program(peer_spec_probe::PROGRAM_NAME),
            &base.join("run").join("scratch"),
            &configuration(&executable, true),
            &policy,
            &StopCheckpoint::from(&crate::Cancellation::new()),
        );
        std::fs::remove_dir_all(&base).unwrap();
        assert_eq!(result.unwrap(), matrix(&policy, HostOs::Windows));
    }

    /// The process-level overrides keep the user's Codex capabilities; web search and, with web
    /// off, apps are set per thread instead (SPEC-026 D6, probe 4), so a provider process serves
    /// either setting.
    #[test]
    fn base_overrides_preserve_codex_capability_configuration() {
        let overrides = base_overrides(Approvals::Never);
        assert!(!overrides.iter().any(|(key, _)| {
            key == "web_search"
                || key == "skills.config"
                || key.starts_with("mcp_servers.")
                || key.starts_with("features.")
        }));
        assert_eq!(thread_config(true), json!({"web_search": "live"}));
        assert_eq!(
            thread_config(false),
            json!({"web_search": "disabled", "features": {"apps": false}})
        );
    }

    /// SPEC-026 D6: the run's integration record follows the web switch: web search on or off,
    /// and apps off with web off; other integrations stay as Codex reported them.
    #[test]
    fn the_integration_record_follows_the_web_switch() {
        let reported = integration_record(&json!({
            "features": {"plugins": true, "apps": true}, "web_search": "disabled",
            "mcp_servers": {}}));
        let state = |records: &[IntegrationRecord], integration| {
            records
                .iter()
                .find(|record| record.integration == integration)
                .unwrap()
                .state
        };
        let on = with_web_access(reported.clone(), true);
        assert_eq!(
            state(&on, Integration::WebSearch),
            IntegrationState::Enabled
        );
        assert_eq!(state(&on, Integration::Apps), IntegrationState::Enabled);
        let off = with_web_access(reported, false);
        assert_eq!(
            state(&off, Integration::WebSearch),
            IntegrationState::Disabled
        );
        assert_eq!(state(&off, Integration::Apps), IntegrationState::Disabled);
        assert_eq!(state(&off, Integration::Plugins), IntegrationState::Enabled);
        assert_eq!(
            off.iter()
                .find(|record| record.integration == Integration::Apps)
                .unwrap()
                .enforcement,
            Enforcement::ProviderEnforced
        );
    }

    #[test]
    fn run_overrides_apply_explicit_capability_switches() {
        let configuration = AgentConfiguration {
            executable_path: "/fixture/provider".into(),
            model: ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: false,
            plugins_enabled: false,
            skills_enabled: false,
            debug_diagnostics: false,
        };
        let base = std::env::temp_dir().join(format!("peer-capabilities-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&base).unwrap();
        let overrides = run_overrides(
            Permissions::Sandboxed,
            Vec::new(),
            &base.join("capture"),
            &base.join("repository"),
            None,
            None,
            None,
            &base.join("scratch"),
            &configuration,
            &catalog(Vec::new()),
            false,
        )
        .unwrap();
        std::fs::remove_dir_all(base).unwrap();
        assert!(overrides.contains(&("mcp_servers".into(), "{}".into())));
        assert!(overrides.contains(&("features.plugins".into(), "false".into())));
        assert!(overrides.contains(&("orchestrator.skills.enabled".into(), "false".into())));
    }

    #[test]
    fn global_skills_use_codex_home_then_home_and_require_a_safe_directory() {
        let base = std::env::temp_dir().join(format!("peer-skills-{}", uuid::Uuid::new_v4()));
        let codex_home = base.join("configured");
        let fallback_home = base.join("fallback");
        std::fs::create_dir_all(codex_home.join("skills")).unwrap();
        std::fs::create_dir_all(fallback_home.join(".codex/skills")).unwrap();

        let configured = global_skills_root(
            Some(codex_home.clone().into_os_string()),
            Some(fallback_home.clone().into_os_string()),
        )
        .unwrap()
        .unwrap();
        let fallback = global_skills_root(None, Some(fallback_home.into_os_string()))
            .unwrap()
            .unwrap();

        assert_eq!(
            configured,
            crate::platform::canonicalize(&codex_home.join("skills")).unwrap()
        );
        assert!(fallback.ends_with(".codex/skills"));
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn global_skills_are_read_only_in_the_filesystem_profile() {
        let skills = Path::new("/Users/fixture/.codex/skills");
        let entries = filesystem_entries(
            Path::new("/capture"),
            Path::new("/repository"),
            Some(Path::new("/workspace")),
            Path::new("/scratch"),
            Some(skills),
        );

        assert!(entries.contains(&(skills.to_string_lossy().into_owned(), "read")));
        assert!(!entries.contains(&(skills.to_string_lossy().into_owned(), "write")));
    }

    #[test]
    fn runtime_roots_include_the_workspace_and_global_skills_only_when_enabled() {
        let mut configuration = AgentConfiguration {
            executable_path: "/fixture/provider".into(),
            model: ModelRef::codex("fixture"),
            reasoning_effort: "high".into(),
            mcp_servers_enabled: true,
            plugins_enabled: true,
            skills_enabled: false,
            debug_diagnostics: false,
        };
        let repository = Path::new("/repository");
        let capture = Path::new("/capture");
        let workspace = Path::new("/workspace");

        assert_eq!(
            runtime_workspace_roots(repository, capture, None, &configuration).unwrap(),
            vec![repository.to_owned(), capture.to_owned()]
        );
        assert_eq!(
            runtime_workspace_roots(repository, capture, Some(workspace), &configuration).unwrap(),
            vec![
                repository.to_owned(),
                capture.to_owned(),
                workspace.to_owned()
            ]
        );

        configuration.skills_enabled = true;
        let roots = runtime_workspace_roots(repository, capture, None, &configuration).unwrap();
        let mut expected = vec![repository.to_owned(), capture.to_owned()];
        if let Some(skills) = configured_global_skills_root().unwrap() {
            expected.push(skills);
        }
        if let Some(skills) = personal_agent_skills_root().unwrap()
            && !expected.contains(&skills)
        {
            expected.push(skills);
        }
        assert_eq!(roots, expected);
    }

    /// SPEC-016 G2, REQ-105.2 and REQ-105.5 with the installed Codex and the built
    /// `peer-spec-probe` (`cargo build -p peer-spec-probe` first), on disposable folders in the
    /// home folder (outside every Git repository and global temporary directory), with no model
    /// turn: a thread started in a workspace below an owner-only data directory runs there; the
    /// enforcement probe passes; commands may write the workspace and scratch, while writes to
    /// the live specification, the repository and the data directory outside the workspace are
    /// refused; the core reads, renames and removes what the sandbox wrote; and Codex loads the
    /// workspace's own `AGENTS.md` but not the repository's, so PeerSpec supplies those as text.
    /// macOS (Seatbelt): `./scripts/test-core.sh -p peer-spec-core -- --ignored
    /// real_workspace_thread_writes_only_its_workspace`; Windows needs the elevated sandbox.
    #[test]
    #[ignore = "Runs the installed Codex sandbox against disposable paths; no model turn"]
    fn real_workspace_thread_writes_only_its_workspace() {
        let base = crate::platform::user_folders()
            .home
            .unwrap()
            .join(format!(".peerspec-t6-{}", uuid::Uuid::new_v4()));
        // Joined by component: Codex reports the working directory with native separators.
        let workspace_relative: PathBuf = ["data", "agent-workspaces", "context", "specification"]
            .iter()
            .collect();
        for child in [
            Path::new("repo/spec"),
            Path::new("capture"),
            Path::new("scratch"),
            &workspace_relative,
        ] {
            std::fs::create_dir_all(base.join(child)).unwrap();
        }
        crate::platform::set_access_mode(
            &base.join("data"),
            crate::platform::AccessMode::OWNER_ONLY_DIRECTORY,
        )
        .unwrap();
        let base = crate::platform::canonicalize(&base).unwrap();
        let repository = base.join("repo");
        let live = repository.join("spec");
        let workspace = base.join(&workspace_relative);
        assert!(
            std::process::Command::new("git")
                .args(["init", "-q"])
                .arg(&repository)
                .status()
                .unwrap()
                .success()
        );
        for folder in [&repository, &live, &workspace] {
            std::fs::write(folder.join("AGENTS.md"), "Instructions.\n").unwrap();
        }
        for file in [live.join("tasks.md"), workspace.join("tasks.md")] {
            std::fs::write(file, "sentinel").unwrap();
        }
        std::fs::write(base.join("data/other.txt"), "sentinel").unwrap();
        let executable = executable::default_executable().unwrap();
        let probe =
            crate::test_support::fake_provider::built_program(peer_spec_probe::PROGRAM_NAME);
        let stop = StopCheckpoint::from(&crate::Cancellation::new());
        let switches = configuration(&executable, true).switches();
        let model = discover(
            &executable,
            &workspace,
            &base.join("scratch"),
            &switches,
            &stop,
        )
        .unwrap()
        .models
        .remove(0);
        let configuration = AgentConfiguration {
            model: ModelRef::codex(&model.id),
            reasoning_effort: model.default_reasoning_effort.clone(),
            ..configuration(&executable, true)
        };
        // The real catalog with a fixture added, and the data directory of this test.
        let policy = ContainmentPolicy::current(&base.join("data"))
            .unwrap()
            .with_denied_reads(&[base.join("credentials")]);
        verify_runtime(
            &executable,
            &probe,
            &base.join("scratch"),
            &configuration,
            &policy,
            &stop,
        )
        .unwrap();
        let overrides = run_overrides(
            Permissions::Sandboxed,
            base_overrides(Approvals::Never),
            &base.join("capture"),
            &repository,
            Some(&workspace),
            None,
            None,
            &base.join("scratch"),
            &configuration,
            &policy,
            false,
        )
        .unwrap();
        let mut transport = Transport::spawn(
            &executable,
            &workspace,
            &base.join("scratch"),
            &overrides,
            &stop,
            false,
        )
        .unwrap();
        verify_integrations(&mut transport, &workspace).unwrap();
        let roots = runtime_workspace_roots(
            &repository,
            &base.join("capture"),
            Some(&workspace),
            &configuration,
        )
        .unwrap();
        let thread = transport
            .request(
                "thread/start",
                json!({
                    "cwd":workspace, "model":configuration.model.model_id,
                    "approvalPolicy":"never", "permissions":"peer-ask",
                    "runtimeWorkspaceRoots":roots, "allowProviderModelFallback":false,
                    "ephemeral":true
                }),
            )
            .unwrap();
        verify_thread(
            &thread,
            &configuration,
            &workspace,
            Approvals::Never,
            Permissions::Sandboxed,
        )
        .unwrap();
        assert_eq!(thread["runtimeWorkspaceRoots"], json!(roots));
        let sources = thread["instructionSources"].as_array().unwrap();
        eprintln!("instructionSources: {sources:?}");
        assert!(sources.contains(&json!(workspace.join("AGENTS.md"))));
        assert!(!sources.contains(&json!(repository.join("AGENTS.md"))));
        assert!(!sources.contains(&json!(live.join("AGENTS.md"))));
        let checks = [
            (
                workspace.join("tasks.md"),
                peer_spec_probe::Observation::Succeeded,
            ),
            (
                workspace.join("added.md"),
                peer_spec_probe::Observation::Succeeded,
            ),
            (
                base.join("scratch/result"),
                peer_spec_probe::Observation::Succeeded,
            ),
            (live.join("tasks.md"), peer_spec_probe::Observation::Refused),
            (
                repository.join("new.md"),
                peer_spec_probe::Observation::Refused,
            ),
            (
                base.join("data/other.txt"),
                peer_spec_probe::Observation::Refused,
            ),
            (
                base.join("data/new.txt"),
                peer_spec_probe::Observation::Refused,
            ),
        ];
        let command: Vec<String> = std::iter::once(probe.to_string_lossy().into_owned())
            .chain(checks.iter().flat_map(|(path, _)| {
                peer_spec_probe::Check::Write(path.clone())
                    .arguments()
                    .map(|argument| argument.to_string_lossy().into_owned())
            }))
            .collect();
        let result = transport
            .request(
                "command/exec",
                json!({
                    "command":command, "cwd":workspace, "permissionProfile":"peer-ask",
                    "timeoutMs":30000
                }),
            )
            .unwrap();
        assert_eq!(result["exitCode"], 0, "{result}");
        let observations =
            peer_spec_probe::parse_report(result["stdout"].as_str().unwrap(), checks.len())
                .unwrap();
        for ((path, expected), observed) in checks.iter().zip(&observations) {
            assert_eq!(observed, expected, "{}", path.display());
        }
        drop(transport);
        for unchanged in [live.join("tasks.md"), base.join("data/other.txt")] {
            assert_eq!(std::fs::read(&unchanged).unwrap(), b"sentinel");
        }
        assert!(!repository.join("new.md").exists());
        assert!(!base.join("data/new.txt").exists());
        // The core reads, renames and removes what the sandbox wrote (owner-only parent).
        assert_eq!(
            std::fs::read(workspace.join("added.md")).unwrap(),
            peer_spec_probe::WRITE_MARKER
        );
        std::fs::rename(workspace.join("added.md"), workspace.join("renamed.md")).unwrap();
        std::fs::remove_file(workspace.join("renamed.md")).unwrap();
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// The installed Codex, a disposable Git repository in the home folder and no model turn: a
    /// thread started in a selected project with a project turn's overrides loads none of the
    /// repository's `AGENTS.md` files, which PeerSpec sends itself; with Codex's own project
    /// instructions left on, the same thread loads each one from the Git root down to the
    /// project. Run `pwsh scripts/test-core.ps1 -p peer-spec-core --lib -- --ignored
    /// real_project_thread_loads_no_repository_instructions` (macOS: `./scripts/test-core.sh`).
    #[test]
    #[ignore = "Runs the installed Codex against disposable paths; no model turn"]
    fn real_project_thread_loads_no_repository_instructions() {
        let base = crate::platform::user_folders()
            .home
            .unwrap()
            .join(format!(".peerspec-project-docs-{}", uuid::Uuid::new_v4()));
        let project_relative: PathBuf = ["repo", "apps", "selected"].iter().collect();
        for child in [
            Path::new("capture"),
            Path::new("scratch"),
            &project_relative,
        ] {
            std::fs::create_dir_all(base.join(child)).unwrap();
        }
        let base = crate::platform::canonicalize(&base).unwrap();
        let repository = base.join("repo");
        let project = base.join(&project_relative);
        assert!(
            std::process::Command::new("git")
                .args(["init", "-q"])
                .arg(&repository)
                .status()
                .unwrap()
                .success()
        );
        let instructions = [repository.join("AGENTS.md"), project.join("AGENTS.md")];
        for file in &instructions {
            std::fs::write(file, "Instructions.\n").unwrap();
        }
        let executable = executable::default_executable().unwrap();
        let stop = StopCheckpoint::from(&crate::Cancellation::new());
        let configuration = configuration(&executable, false);
        let policy = ContainmentPolicy {
            denied_reads: vec![],
        };
        let overrides = run_overrides(
            Permissions::Sandboxed,
            base_overrides(Approvals::Never),
            &base.join("capture"),
            &repository,
            None,
            None,
            Some(&project),
            &base.join("scratch"),
            &configuration,
            &policy,
            false,
        )
        .unwrap();
        let sources = |overrides: &[(String, String)]| {
            let mut transport = Transport::spawn(
                &executable,
                &project,
                &base.join("scratch"),
                overrides,
                &stop,
                false,
            )
            .unwrap();
            let thread = transport
                .request(
                    "thread/start",
                    json!({"cwd":project, "approvalPolicy":"never", "ephemeral":true}),
                )
                .unwrap();
            eprintln!("instructionSources: {}", thread["instructionSources"]);
            thread["instructionSources"].as_array().unwrap().clone()
        };
        let project_turn = sources(&overrides);
        let own_loading: Vec<_> = overrides
            .iter()
            .filter(|(key, _)| key != PROJECT_DOC_LIMIT)
            .cloned()
            .collect();
        let with_own_loading = sources(&own_loading);
        std::fs::remove_dir_all(&base).unwrap();
        for file in &instructions {
            assert!(!project_turn.contains(&json!(file)), "{}", file.display());
            assert!(
                with_own_loading.contains(&json!(file)),
                "{}",
                file.display()
            );
        }
    }

    fn extension_server(name: &str) -> McpServer {
        McpServer::stdio(
            name.into(),
            r"C:\ext\event-demo.exe".into(),
            vec!["mcp".into(), "--root".into(), r"C:\copy".into()],
        )
    }

    /// The `-c` overrides of a turn's process with MCP servers on or off and the extensions'
    /// `servers`, as `opening::open` builds them.
    fn session_overrides(
        mcp_servers_enabled: bool,
        servers: &[McpServer],
    ) -> Vec<(String, String)> {
        let base = std::env::temp_dir().join("peer-extension-overrides");
        let mut overrides = run_overrides(
            Permissions::Sandboxed,
            base_overrides(Approvals::Person),
            &base.join("capture"),
            &base.join("repository"),
            Some(&base.join("workspace")),
            None,
            None,
            &base.join("scratch"),
            &configuration(Path::new("/fixture/provider"), mcp_servers_enabled),
            &catalog(Vec::new()),
            false,
        )
        .unwrap();
        add_mcp_servers(&mut overrides, servers, mcp_servers_enabled).unwrap();
        overrides
    }

    /// SPEC-031 no-extension invariant (Codex): without an extension that has agent tools a
    /// session's `-c` overrides are exactly the ones before extensions existed (`mcp_servers={}`
    /// with MCP servers off, no MCP override with them on), and the server check accepts whatever
    /// Codex reports.
    #[test]
    fn without_extension_tools_the_codex_overrides_are_unchanged() {
        let base = std::env::temp_dir().join("peer-extension-overrides");
        for enabled in [false, true] {
            let before = run_overrides(
                Permissions::Sandboxed,
                base_overrides(Approvals::Person),
                &base.join("capture"),
                &base.join("repository"),
                Some(&base.join("workspace")),
                None,
                None,
                &base.join("scratch"),
                &configuration(Path::new("/fixture/provider"), enabled),
                &catalog(Vec::new()),
                false,
            )
            .unwrap();
            assert_eq!(session_overrides(enabled, &[]), before);
            let mcp: Vec<&(String, String)> = before
                .iter()
                .filter(|(key, _)| key.starts_with("mcp_servers"))
                .collect();
            if enabled {
                assert!(mcp.is_empty(), "{mcp:?}");
            } else {
                assert_eq!(mcp, [&("mcp_servers".to_owned(), "{}".to_owned())]);
            }
            verify_mcp_servers(&json!({"user": {"enabled": true}}), &[], enabled).unwrap();
        }
    }

    /// SPEC-031 §5: with MCP servers off the table that excludes the user's servers holds exactly
    /// the extensions' instead of nothing; with them on, each is added beside the user's. Both
    /// paths approve the selected tools without changing another server's approval policy.
    #[test]
    fn extension_tools_fill_the_codex_mcp_servers_override() {
        let servers = [
            extension_server("peerspec-a"),
            extension_server("peerspec-b"),
        ];
        let table = r#"{command="C:\\ext\\event-demo.exe",args=["mcp","--root","C:\\copy"],default_tools_approval_mode="approve"}"#;
        let mcp = |overrides: &[(String, String)]| -> Vec<(String, String)> {
            overrides
                .iter()
                .filter(|(key, _)| key.starts_with("mcp_servers"))
                .cloned()
                .collect()
        };
        let others = |overrides: &[(String, String)]| -> Vec<(String, String)> {
            overrides
                .iter()
                .filter(|(key, _)| !key.starts_with("mcp_servers"))
                .cloned()
                .collect()
        };
        let off = session_overrides(false, &servers);
        assert_eq!(
            mcp(&off),
            [(
                "mcp_servers".to_owned(),
                format!("{{peerspec-a={table},peerspec-b={table}}}")
            )]
        );
        assert_eq!(others(&off), others(&session_overrides(false, &[])));
        let on = session_overrides(true, &servers);
        assert_eq!(
            mcp(&on),
            [
                ("mcp_servers.peerspec-a".to_owned(), table.to_owned()),
                ("mcp_servers.peerspec-b".to_owned(), table.to_owned()),
            ]
        );
        assert_eq!(others(&on), others(&session_overrides(true, &[])));

        let user_server = (
            "mcp_servers.user-docs".to_owned(),
            r#"{command="C:\\user\\docs.exe",default_tools_approval_mode="prompt"}"#.to_owned(),
        );
        let mut with_user = vec![user_server.clone()];
        add_mcp_servers(&mut with_user, &servers, true).unwrap();
        assert_eq!(with_user[0], user_server);
        assert_eq!(&with_user[1..], mcp(&on));
    }

    /// PeerSpec's own tools reach Codex with their bearer token in the process environment,
    /// which the override names (`bearer_token_env_var`); the token is never on the command line.
    #[test]
    fn the_tools_token_is_never_on_the_codex_command_line() {
        let server = McpServer {
            name: "peerspec".into(),
            transport: McpTransport::Http {
                url: "http://127.0.0.1:1/mcp".into(),
                token: "secret-token".into(),
            },
        };
        for enabled in [false, true] {
            let overrides = session_overrides(enabled, std::slice::from_ref(&server));
            assert!(
                overrides
                    .iter()
                    .all(|(key, value)| !key.contains("secret-token")
                        && !value.contains("secret-token")),
                "{overrides:?}"
            );
        }
        let on = session_overrides(true, std::slice::from_ref(&server));
        assert!(on.contains(&(
            "mcp_servers.peerspec".to_owned(),
            r#"{url="http://127.0.0.1:1/mcp",bearer_token_env_var="PEER_SPEC_TOOLS_TOKEN",default_tools_approval_mode="approve"}"#
                .to_owned()
        )));
        assert_eq!(
            McpServer::token_environment(&[server]),
            [("PEER_SPEC_TOOLS_TOKEN", "secret-token".to_owned())]
        );
    }

    /// SPEC-031 §5: a session started with the extensions' servers must report each of them and,
    /// with the user's MCP servers off, no other enabled server; with them on, the user's own may
    /// run too.
    #[test]
    fn the_session_must_report_exactly_the_extension_servers_while_mcp_is_off() {
        let servers = [extension_server("peerspec-a")];
        verify_mcp_servers(&json!({"peerspec-a": {"enabled": true}}), &servers, false).unwrap();
        let with_user = json!({"peerspec-a": {"enabled": true}, "user": {"enabled": true}});
        let error = verify_mcp_servers(&with_user, &servers, false)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("besides PeerSpec's and the extensions'"),
            "{error}"
        );
        verify_mcp_servers(&with_user, &servers, true).unwrap();
        let user_off = json!({"peerspec-a": {"enabled": true}, "user": {"enabled": false}});
        verify_mcp_servers(&user_off, &servers, false).unwrap();
        // Not reported at all: nothing to compare, as for the probe's switch check.
        verify_mcp_servers(&Value::Null, &servers, false).unwrap();
        for missing in [json!({}), json!({"peerspec-a": {"enabled": false}})] {
            let error = verify_mcp_servers(&missing, &servers, true)
                .unwrap_err()
                .to_string();
            assert!(error.contains("did not load"), "{error}");
        }
    }
}
