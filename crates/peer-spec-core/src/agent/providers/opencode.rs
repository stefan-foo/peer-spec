//! OpenCode. The installed version chooses the transport: OpenCode 1.x (`opencode-ai`) is driven
//! over ACP ([`super::acp`]) with its isolated launch ([`invocation`]: configuration, permissions
//! and the `peer-spec` agent mode); OpenCode 2.x (`@opencode/cli`) is driven over its HTTP server
//! and event stream ([`server`]), which also carries question forms and early steer
//! acknowledgement. This module owns what is OpenCode's own: locating the native program, its
//! version gate and model discovery, and its backend-specific reasoning-level preference.
//! Authentication stays with the installed CLI. Configuration is isolated from project/user
//! plugins and MCP servers. Commands run unconfined and follow the approval mode (asked, or
//! allowed under full access); file permissions are checked against the turn's captured paths.
mod invocation;
mod server;

pub(crate) use server::OpenCodeServers;

use super::acp::{client::Client, turn as acp_turn};
use super::check;
use crate::agent::{
    AgentConfiguration, AgentModel, AgentRun, InstallState, ProviderKind, ProviderProgram,
    ProviderStatus, SignInState,
    capture::{Capture, SessionPlace},
    compaction::{CompactionOutcome, CompactionTarget},
    fork_start,
    output::FinalOutput,
    persistence,
    runner::Command,
    side_chat_start::{SideChatStart, TranscriptReason},
    stop::StopCheckpoint,
    unavailable, workspace,
};
use crate::{Cancellation, CoreState, WorkbenchError, platform};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

/// The ACP contract verified against this installed OpenCode release; later 1.x releases keep it.
const MINIMUM_VERSION: [u64; 3] = [1, 19, 3];
/// The major version driven over the HTTP server ([`server`]), verified against 2.1.4.
const SERVER_MAJOR: u64 = 2;

/// How a ready OpenCode is driven, chosen by its reported major version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Transport {
    /// OpenCode 1.x: `opencode acp`.
    Acp,
    /// OpenCode 2.x: `opencode serve` and its event stream.
    Server,
}

/// OpenCode 1.x retains one ACP workspace session per compatible discussion.
pub(crate) type OpenCodeProcesses = acp_turn::WorkspaceProcesses;

/// The transport of `version`, or `None` for a major version this build does not drive.
fn transport(version: [u64; 3]) -> Option<Transport> {
    match version[0] {
        1 => Some(Transport::Acp),
        SERVER_MAJOR => Some(Transport::Server),
        _ => None,
    }
}

/// Resolves the saved native program, then OpenCode's installer directory, PATH and package links.
pub(in crate::agent) fn resolve(program: &ProviderProgram) -> Option<PathBuf> {
    if let Some(path) = &program.executable_path {
        return Some(PathBuf::from(path));
    }
    let folders = platform::user_folders();
    let name = format!("opencode{}", std::env::consts::EXE_SUFFIX);
    let mut candidates = Vec::new();
    if let Some(home) = folders.home {
        candidates.push(home.join(".opencode/bin").join(&name));
        candidates.push(home.join(".local/bin").join(&name));
    }
    if let Some(path) = std::env::var_os("PATH") {
        candidates.extend(
            std::env::split_paths(&path)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(&name)),
        );
    }
    if platform::HOST_OS == platform::HostOs::Macos {
        candidates
            .extend(["/opt/homebrew/bin", "/usr/local/bin"].map(|p| Path::new(p).join(&name)));
    }
    if let Some(local) = folders.local_app_data {
        candidates.push(local.join("Microsoft/WinGet/Links").join(&name));
    }
    // npm's global install puts only a script shim on PATH; its package holds the native program.
    if let Some(roaming) = folders.roaming_app_data {
        candidates.push(roaming.join("npm/node_modules/opencode-ai/bin").join(&name));
        candidates.push(
            roaming
                .join("npm/node_modules/@opencode/cli/bin")
                .join(&name),
        );
    }
    candidates.into_iter().find(|p| launchable(p))
}

fn launchable(path: &Path) -> bool {
    path.is_absolute()
        && path.is_file()
        && matches!(platform::native_program_refusal(path), Ok(None))
}

/// Checks version and lists the installed program's connected models without a model request:
/// over ACP for 1.x, from the shared server (started on first use) for 2.x. A disabled provider
/// starts nothing; failures stay visible and never substitute a model list.
pub(in crate::agent) fn discover(
    state: &CoreState,
    program: &ProviderProgram,
    directory: &Path,
    cancellation: &Cancellation,
) -> Result<(ProviderStatus, Vec<AgentModel>), WorkbenchError> {
    let kind = ProviderKind::OpenCode;
    if !program.enabled {
        return Ok((ProviderStatus::disabled(kind), Vec::new()));
    }
    let mut status = ProviderStatus::new(kind, true, program.executable_path.clone(), None,
        InstallState::NotInstalled, SignInState::Unknown { reason: "OpenCode manages authentication for each model backend. Run opencode auth login to connect one.".into() });
    let Some(executable) = resolve(program).filter(|p| launchable(p)) else {
        return Ok((status, Vec::new()));
    };
    status.executable_path = Some(executable.to_string_lossy().into_owned());
    let result = (|| {
        let (success, bytes) = check::run(
            "OpenCode",
            &executable,
            &["--version"],
            directory,
            cancellation,
            |_| {},
        )?;
        let version = success
            .then(|| check::parse_version(&bytes))
            .flatten()
            .ok_or_else(|| unavailable("OpenCode did not report its version."))?;
        status.version = Some(version.clone());
        let parts = check::version_parts(&version)
            .ok_or_else(|| unavailable("OpenCode reported an invalid version."))?;
        if parts < MINIMUM_VERSION {
            status.state = InstallState::TooOld {
                minimum: "1.19.3".into(),
            };
            return Ok(Vec::new());
        }
        let models = match transport(parts) {
            Some(Transport::Acp) => {
                let mut client = start(&executable, directory, cancellation)?;
                let session = client.new_session(directory, &[], cancellation)?;
                client.models(&session, preferred_efforts, cancellation)?
            }
            Some(Transport::Server) => {
                let lease = checkout(state, &executable, cancellation)?;
                server::catalog::models(&lease.server, None, cancellation)?
                    .into_iter()
                    .map(|entry| entry.model)
                    .collect()
            }
            None => {
                return Err(unavailable(
                    "This build supports OpenCode 1.19.3 and later 1.x releases, and OpenCode 2.",
                ));
            }
        };
        status.state = if models.is_empty() {
            InstallState::NotSignedIn
        } else {
            InstallState::Ready
        };
        if models.is_empty() {
            status.sign_in = SignInState::NotSignedIn;
        }
        Ok(models)
    })();
    match result {
        Ok(models) => Ok((status, models)),
        Err(error @ WorkbenchError::Cancelled(_)) => Err(error),
        Err(error) => {
            status.state = InstallState::Unavailable {
                reason: error.to_string(),
            };
            Ok((status, Vec::new()))
        }
    }
}

/// Starts a metadata client: the isolated launch with `directory` as working and scratch folder.
fn start(
    executable: &Path,
    directory: &Path,
    cancellation: &Cancellation,
) -> Result<Client, WorkbenchError> {
    Client::start(
        ProviderKind::OpenCode,
        invocation::command(executable, directory, &[])?,
        directory,
        directory,
        cancellation,
    )
    .map(|(client, _)| client)
}

/// The shared 2.x server of `executable`, started on first use.
fn checkout(
    state: &CoreState,
    executable: &Path,
    cancellation: &Cancellation,
) -> Result<server::Lease, WorkbenchError> {
    state.opencode_servers().checkout(
        executable,
        &server::directory(state.directory())?,
        cancellation,
    )
}

/// ACP adds a no-override sentinel to every effort selector; the generic layer offers concrete
/// levels. Anthropic and Google prefer High; OpenAI and OpenCode prefer Medium, then High. Other
/// backends keep their reported concrete selection, else their first advertised level.
fn preferred_efforts(model: &str) -> &'static [&'static str] {
    let backend = model.split('/').next().unwrap_or(model);
    if backend == "anthropic" || backend.starts_with("google") {
        &["high"]
    } else if matches!(backend, "openai" | "opencode") {
        &["medium", "high"]
    } else {
        &[]
    }
}

/// Refuses a disabled, missing or incompatible OpenCode before a turn starts, and chooses its
/// transport. The version comes from the program's memoized identity
/// ([`OpenCodeServers::version`]), so a turn starts no extra process to ask it, and models are not
/// listed here: the turn's own session (ACP) or the shared server (2.x) lists them, and a list
/// without any model refuses the turn as not signed in before any prompt. Refusals are
/// provider-setup failures of the turn ([`crate::agent::setup_failure`]).
fn require_ready(
    state: &CoreState,
    program: &ProviderProgram,
    directory: &Path,
    cancellation: &Cancellation,
) -> Result<(PathBuf, Transport), WorkbenchError> {
    let not_ready = |reason: &str| {
        crate::agent::setup_failure(unavailable(&format!(
            "OpenCode is not ready: {reason} Check OpenCode in Settings → Providers. No agent turn was started."
        )))
    };
    if !program.enabled {
        return Err(not_ready("it is turned off."));
    }
    let executable = resolve(program)
        .filter(|path| launchable(path))
        .ok_or_else(|| {
            not_ready("it is not installed, or its saved path is not the native program.")
        })?;
    let version = state.opencode_servers().version(&executable, || {
        let (success, bytes) = check::run(
            "OpenCode",
            &executable,
            &["--version"],
            directory,
            cancellation,
            |_| {},
        )?;
        success
            .then(|| check::parse_version(&bytes))
            .flatten()
            .ok_or_else(|| unavailable("OpenCode did not report its version."))
    })?;
    let parts = check::version_parts(&version)
        .ok_or_else(|| not_ready("it reported an invalid version."))?;
    if parts < MINIMUM_VERSION {
        return Err(not_ready("it is older than 1.19.3."));
    }
    let transport = transport(parts).ok_or_else(|| {
        not_ready("this build supports OpenCode 1.19.3 and later 1.x releases, and OpenCode 2.")
    })?;
    Ok((executable, transport))
}

/// Runs one admitted OpenCode turn with its Web access switch: 1.x through the ACP turn driver
/// with OpenCode's isolated launch and its `peer-spec` agent mode, 2.x on the shared server
/// ([`server::turn`]).
pub(in crate::agent) fn turn(
    state: &Arc<CoreState>,
    run: &mut AgentRun,
    configuration: &AgentConfiguration,
    capture: &Capture,
    stop: &StopCheckpoint,
    commands: &mpsc::Receiver<Command>,
) -> Result<FinalOutput, WorkbenchError> {
    stop.check()?;
    let settings = persistence::settings_at(state.directory())?;
    let (executable, transport) = require_ready(
        state,
        &settings.opencode,
        &capture.scratch,
        stop.cancellation(),
    )?;
    if transport == Transport::Server {
        // How OpenCode 2 copies a session up to a message is not verified.
        if capture.planned_fork().is_some() {
            capture.settle_side_chat_start(SideChatStart::Transcript {
                reason: TranscriptReason::NotSupported,
            })?;
        }
        if capture.extensions.requires_command_tools() {
            return Err(unavailable(
                "This extension needs agent tools, which PeerSpec cannot provide to OpenCode 2 yet. Choose ChatGPT, Claude Code or OpenCode 1 for this message. No prompt was sent.",
            ));
        }
        let lease = checkout(state, &executable, stop.cancellation())?;
        let models = server::catalog::models(
            &lease.server,
            Some(&configuration.model.model_id),
            stop.cancellation(),
        )?;
        // A server that lists no model has no connected backend: it is not signed in.
        if models.is_empty() {
            return Err(crate::agent::turn_failure(
                crate::TurnFailureKind::ProviderSetup,
                "OpenCode has no connected model backend. Sign in to one (opencode auth login), then check OpenCode in Settings → Providers. No prompt was sent.",
            ));
        }
        let agent = server::turn::Agent {
            lease,
            models,
            web: settings.opencode_web,
        };
        return server::turn::turn(state, run, configuration, capture, stop, commands, agent);
    }
    let mcp_servers = capture.place().mcp_servers()?;
    let forked = fork_session(state, run, capture, &executable, stop.cancellation())?;
    let stable_scratch =
        workspace::context_directory(state.directory(), &run.context_id)?.join("opencode-turn");
    std::fs::create_dir_all(&stable_scratch)?;
    let agent = acp_turn::Agent {
        kind: ProviderKind::OpenCode,
        command: invocation::command(&executable, &capture.scratch, &mcp_servers)?,
        preference: preferred_efforts,
        session: acp_turn::Session::Workspace {
            mode: invocation::AGENT,
            program: state.opencode_servers().program(&executable)?,
            scratch: stable_scratch,
            processes: state.opencode_processes(),
            forked,
        },
        web: settings.opencode_web,
    };
    acp_turn::turn(state, run, configuration, capture, stop, commands, agent)
}

/// Compact now for an OpenCode context (`compaction`): on the 2.x server through its
/// `session.compact` route ([`server::compaction`]). OpenCode 1.x over ACP offers no compaction
/// PeerSpec uses, and such a context is refused before the program starts
/// (`ProviderKind::compact_now`); a context whose OpenCode is now 1.x is refused here.
pub(in crate::agent) fn compact_context(
    state: &Arc<CoreState>,
    target: &CompactionTarget,
    place: &SessionPlace<'_>,
    stop: &StopCheckpoint,
) -> Result<CompactionOutcome, WorkbenchError> {
    let settings = persistence::settings_at(state.directory())?;
    let (executable, transport) = require_ready(
        state,
        &settings.opencode,
        place.scratch,
        stop.cancellation(),
    )?;
    if transport != Transport::Server {
        return Err(unavailable(
            "This OpenCode version cannot compact its context in PeerSpec.",
        ));
    }
    let lease = checkout(state, &executable, stop.cancellation())?;
    server::compaction::compact(state, target, place, lease, stop)
}

/// The copy of the session a fork's first turn continues, when admission planned one; the turn
/// settles the fork once it loaded the copy. A copy that cannot be made is a transcript start in
/// the same turn.
fn fork_session(
    state: &Arc<CoreState>,
    run: &AgentRun,
    capture: &Capture,
    executable: &Path,
    cancellation: &Cancellation,
) -> Result<Option<String>, WorkbenchError> {
    let Some(fork) = capture.planned_fork() else {
        return Ok(None);
    };
    let copied = match &fork.after_run {
        None => None,
        Some(run_id) => {
            let password = format!(
                "{}{}",
                uuid::Uuid::new_v4().simple(),
                uuid::Uuid::new_v4().simple()
            );
            let mut command = invocation::serve_command(executable, &capture.scratch, &password)?;
            command.current_dir(capture.working_directory());
            let copied = server::session_fork::copy(
                command,
                &password,
                &fork.parent_thread_id,
                run_id,
                || fork_start::later_runs(&*state.reads()?, run_id),
                cancellation,
            );
            cancellation.check()?;
            copied
                .inspect_err(|error| {
                    crate::diagnostics_log::warning(
                        "agent.fork",
                        format_args!(
                            "run {} starts from the transcript ({}).",
                            run.run_id,
                            error.code()
                        ),
                    );
                })
                .ok()
        }
    };
    if copied.is_none() {
        capture.settle_side_chat_start(SideChatStart::Transcript {
            reason: TranscriptReason::Rejected,
        })?;
    }
    Ok(copied)
}

#[cfg(test)]
mod tests;
