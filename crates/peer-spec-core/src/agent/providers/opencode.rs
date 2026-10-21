//! OpenCode, driven over ACP ([`super::acp`]). This module owns only what is OpenCode's own:
//! locating the native program, its version gate and model discovery, its isolated launch
//! ([`invocation`]: configuration, permissions and the `peer-spec` agent mode) and its
//! backend-specific reasoning-level preference. Authentication stays with the installed CLI.
//! Configuration is isolated from project/user plugins and MCP servers. Commands run unconfined
//! and follow the approval mode (asked, or allowed under full access); file permissions are
//! checked against the turn's captured paths.
mod invocation;

use super::acp::{client::Client, turn as acp_turn};
use super::check;
use crate::agent::{
    AgentConfiguration, AgentModel, AgentRun, InstallState, ProviderKind, ProviderProgram,
    ProviderStatus, SignInState, capture::Capture, output::FinalOutput, persistence,
    runner::Command, stop::StopCheckpoint, unavailable,
};
use crate::{Cancellation, CoreState, WorkbenchError, platform};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

/// The ACP contract verified against this installed OpenCode release. Version 2 uses a
/// different configuration/runtime and is refused until its isolation contract is verified.
const MINIMUM_VERSION: [u64; 3] = [1, 19, 3];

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
    }
    candidates.into_iter().find(|p| launchable(p))
}

fn launchable(path: &Path) -> bool {
    path.is_absolute()
        && path.is_file()
        && matches!(platform::native_program_refusal(path), Ok(None))
}

/// Checks version and lists the installed program's connected models without a model request.
/// A disabled provider starts nothing; failures stay visible and never substitute a model list.
pub(in crate::agent) fn discover(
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
        if parts[0] != 1 {
            return Err(unavailable(
                "This build supports OpenCode 1.19.3 and later 1.x releases. OpenCode 2 is not yet supported.",
            ));
        }
        let mut client = start(&executable, directory, cancellation)?;
        let session = client.new_session(directory, cancellation)?;
        let models = client.models(&session, preferred_efforts, cancellation)?;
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
        invocation::command(executable, directory)?,
        directory,
        directory,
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

/// Refuses disabled, missing, incompatible or unauthenticated providers before sending a prompt.
pub(in crate::agent) fn require_ready(
    program: &ProviderProgram,
    directory: &Path,
    cancellation: &Cancellation,
) -> Result<(PathBuf, Vec<AgentModel>), WorkbenchError> {
    let (status, models) = discover(program, directory, cancellation)?;
    match (status.state, status.executable_path) {
        (InstallState::Ready, Some(path)) => Ok((path.into(), models)),
        (state, _) => Err(unavailable(&format!(
            "OpenCode is not ready ({state:?}). Check OpenCode in Settings → Providers. No agent turn was started."
        ))),
    }
}

/// Runs one admitted OpenCode turn through the ACP turn driver with OpenCode's isolated launch,
/// its `peer-spec` agent mode and its Web access switch. Reconciliation is refused before the
/// program starts.
pub(in crate::agent) fn turn(
    state: &Arc<CoreState>,
    run: &mut AgentRun,
    configuration: &AgentConfiguration,
    capture: &Capture,
    stop: &StopCheckpoint,
    commands: &mpsc::Receiver<Command>,
) -> Result<FinalOutput, WorkbenchError> {
    stop.check()?;
    if capture.is_reconciliation()? {
        return Err(unavailable(
            "OpenCode cannot run reconciliation turns in Peer Spec yet. No agent turn was started.",
        ));
    }
    let settings = persistence::settings_at(state.directory())?;
    let (executable, models) =
        require_ready(&settings.opencode, &capture.scratch, stop.cancellation())?;
    let agent = acp_turn::Agent {
        kind: ProviderKind::OpenCode,
        command: invocation::command(&executable, &capture.scratch)?,
        models,
        mode: invocation::AGENT,
        web: settings.opencode_web,
    };
    acp_turn::turn(state, run, configuration, capture, stop, commands, agent)
}

#[cfg(test)]
mod tests;
