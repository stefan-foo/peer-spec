//! Antigravity answers with captured text and inline images in an app-owned workspace.
//! Google owns authentication. The selected native agent has no tools, and Peer Spec
//! declines every incoming ACP operation. Discovery never sends a prompt or opens sign-in.
use super::{
    acp::{client::Client, turn as acp_turn},
    check,
};
use crate::agent::{
    AgentActionIntent, AgentConfiguration, AgentMode, AgentModel, AgentRun, InstallState,
    ProviderKind, ProviderProgram, ProviderStatus, SignInMethod, SignInState,
    capture::{self, Capture},
    output::FinalOutput,
    persistence,
    policy::{
        ContainmentPolicy, Enforcement, Integration, IntegrationRecord, IntegrationState,
        PropertyRecord, RunContainment, ToolClass,
    },
    runner::Command,
    stop::StopCheckpoint,
    unavailable,
};
use crate::{Cancellation, CoreState, WorkbenchError, files, platform};
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process,
    sync::{Arc, mpsc},
};

const PROVIDER: ProviderKind = ProviderKind::Antigravity;
const MINIMUM: [u64; 3] = [1, 5, 14];
const ANSWER_AGENT: &str = "peer-spec-answer";
const PERSONA: &[u8] = b"---\nname: peer-spec-answer\ndescription: Answer from context supplied by Peer Spec.\nmainAgent: true\nsubagent: false\ntools: []\nmcpServers: []\nskills: []\nplugins: []\ncommandExecutionPolicy: 'off'\n---\nAnswer from the supplied text and images. You have no tools.\n";

pub(in crate::agent) fn resolve(program: &ProviderProgram) -> Option<PathBuf> {
    if let Some(path) = &program.executable_path {
        return Some(PathBuf::from(path));
    }
    let name = format!("agy{}", std::env::consts::EXE_SUFFIX);
    let mut candidates = Vec::new();
    if let Some(search) = std::env::var_os("PATH") {
        candidates.extend(
            std::env::split_paths(&search)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(&name)),
        );
    }
    if let Some(home) = platform::user_folders().home {
        candidates.push(home.join(".local/bin").join(&name));
    }
    candidates.into_iter().find(|p| launchable(p))
}

fn launchable(path: &Path) -> bool {
    path.is_absolute()
        && path.is_file()
        && matches!(platform::native_program_refusal(path), Ok(None))
}

fn no_preference(_: &str) -> &'static [&'static str] {
    &[]
}

/// Verifies the identity and version on the same ACP process that will answer. Asking for
/// --version separately would unpack a second copy of the CLI's native runtime.
pub(in crate::agent) fn runtime_version(
    initialized: &Value,
) -> Result<(&str, [u64; 3]), WorkbenchError> {
    let invalid = || {
        unavailable("Select the native Antigravity CLI 1.5.14 or later in Settings → Providers.")
    };
    if initialized["agentInfo"]["name"] != "Antigravity ACP Server" {
        return Err(invalid());
    }
    let version = initialized["agentInfo"]["version"]
        .as_str()
        .filter(|v| v.len() <= 64)
        .ok_or_else(invalid)?;
    Ok((version, check::version_parts(version).ok_or_else(invalid)?))
}
pub(in crate::agent) fn require_version(parts: [u64; 3]) -> Result<(), WorkbenchError> {
    if parts >= MINIMUM && parts[0] == 1 {
        Ok(())
    } else {
        Err(unavailable(
            "This build supports Antigravity CLI 1.5.14 and later 1.x releases.",
        ))
    }
}

/// Cached OAuth is owned by the CLI. When a key is present, bind its advertised noninteractive
/// method before opening a session, so the CLI cannot silently bill a different account.
pub(in crate::agent) fn authenticate(
    client: &mut Client,
    initialized: &Value,
    method: Option<&str>,
    cancellation: &Cancellation,
) -> Result<(), WorkbenchError> {
    if let Some(method) = method {
        if !initialized["authMethods"]
            .as_array()
            .is_some_and(|methods| methods.iter().any(|offered| offered["id"] == method))
        {
            return Err(unavailable(
                "Antigravity does not offer the selected authentication method.",
            ));
        }
        client.request("authenticate", json!({"methodId":method}), cancellation)?;
    }
    Ok(())
}

pub(in crate::agent) fn discover(
    state: &CoreState,
    program: &ProviderProgram,
    scratch: &Path,
    cancellation: &Cancellation,
) -> Result<(ProviderStatus, Vec<AgentModel>), WorkbenchError> {
    if !program.enabled {
        return Ok((ProviderStatus::disabled(PROVIDER), Vec::new()));
    }
    let mut status = ProviderStatus::new(
        PROVIDER,
        true,
        program.executable_path.clone(),
        None,
        InstallState::NotInstalled,
        SignInState::Unknown {
            reason: "Antigravity has not reported its sign-in.".into(),
        },
    );
    let Some(executable) = resolve(program).filter(|p| launchable(p)) else {
        return Ok((status, Vec::new()));
    };
    status.executable_path = Some(executable.to_string_lossy().into_owned());
    let result = (|| {
        let profile = Profile::prepare(state.directory(), scratch)?;
        let (mut client, initialized) = Client::start(
            PROVIDER,
            profile.command(&executable),
            &profile.workspace,
            &profile.scratch.0,
            cancellation,
        )?;
        let (version, parts) = runtime_version(&initialized)?;
        status.version = Some(version.to_owned());
        if parts < MINIMUM {
            status.state = InstallState::TooOld {
                minimum: "1.5.14".into(),
            };
            return Ok(Vec::new());
        }
        require_version(parts)?;
        authenticate(
            &mut client,
            &initialized,
            profile.auth_method(),
            cancellation,
        )?;
        let session = client.new_session(&profile.workspace, &[], cancellation)?;
        let models = client.models(&session, no_preference, cancellation)?;
        if models.is_empty() {
            return Err(unavailable(
                "Antigravity did not offer any models for this account. Check the account in Antigravity, then choose Check again.",
            ));
        }
        status.sign_in = SignInState::SignedIn {
            method: if profile.auth_method().is_some() {
                SignInMethod::ApiKey
            } else {
                SignInMethod::Other {
                    label: "Antigravity".into(),
                }
            },
        };
        status.state = InstallState::Ready;
        Ok(models)
    })();
    match result {
        Ok(models) => Ok((status, models)),
        Err(e @ WorkbenchError::Cancelled(_)) => Err(e),
        Err(WorkbenchError::TurnFailed {
            kind: crate::TurnFailureKind::ProviderSetup,
            ..
        }) => {
            status.state = InstallState::NotSignedIn;
            status.sign_in = SignInState::NotSignedIn;
            Ok((status, Vec::new()))
        }
        Err(e) => {
            status.state = InstallState::Unavailable {
                reason: e.to_string(),
            };
            Ok((status, Vec::new()))
        }
    }
}

pub(in crate::agent) fn turn(
    state: &Arc<CoreState>,
    run: &mut AgentRun,
    configuration: &AgentConfiguration,
    capture: &Capture,
    stop: &StopCheckpoint,
    commands: &mpsc::Receiver<Command>,
) -> Result<FinalOutput, WorkbenchError> {
    stop.check()?;
    let action = capture::stored_identity(&*state.reads()?, run)?.action;
    if action.intent != AgentActionIntent::Answer || capture.access.mode() != AgentMode::Ask {
        return Err(unavailable(
            "Antigravity can answer questions in Ask mode. Choose another provider to edit or use another permission mode.",
        ));
    }
    if capture.extensions.requires_command_tools() {
        return Err(unavailable(
            "This extension needs tools. Choose another provider for this message.",
        ));
    }
    if capture.requires_attachment_tools()? {
        return Err(unavailable(
            "Antigravity can read attached images and pasted text. Choose another provider to open this attachment.",
        ));
    }
    let program = persistence::settings_at(state.directory())?.antigravity;
    if !program.enabled {
        return Err(crate::agent::setup_failure(unavailable(
            "Turn on Antigravity in Settings → Providers.",
        )));
    }
    let executable = resolve(&program).filter(|p| launchable(p)).ok_or_else(|| {
        crate::agent::setup_failure(unavailable(
            "Select the installed Antigravity CLI in Settings → Providers.",
        ))
    })?;
    let profile = Profile::prepare(state.directory(), &capture.scratch)?;
    let agent = acp_turn::Agent {
        kind: PROVIDER,
        command: profile.command(&executable),
        preference: no_preference,
        session: acp_turn::Session::Answers {
            directory: profile.workspace.clone(),
            scratch: profile.scratch.0.clone(),
            auth_method: profile.auth_method(),
        },
        web: false,
    };
    acp_turn::turn(state, run, configuration, capture, stop, commands, agent)
}

pub(in crate::agent) fn containment(policy: &ContainmentPolicy) -> RunContainment {
    let mut properties = Vec::new();
    for property in policy.properties() {
        for tool_class in [ToolClass::ShellCommands, ToolClass::FileTools] {
            properties.push(PropertyRecord {
                tool_class,
                property,
                enforcement: Enforcement::ProviderEnforced,
                residual_risk: None,
                probed: false,
            });
        }
    }
    RunContainment::new(
        PROVIDER,
        policy,
        properties,
        [
            Integration::McpServers,
            Integration::Plugins,
            Integration::WebSearch,
        ]
        .map(|integration| IntegrationRecord::new(integration, IntegrationState::Disabled))
        .to_vec(),
        false,
    )
}

/// These directories are created under the workbench's private store; no personal
/// customization or project instruction is imported into the native profile.
struct Profile {
    home: PathBuf,
    gemini: PathBuf,
    workspace: PathBuf,
    scratch: RuntimeScratch,
    api_key: Option<OsString>,
}
/// The CLI unpacks its runtime in TEMP. Its provider process tree is reaped before this drops.
struct RuntimeScratch(PathBuf);
impl Drop for RuntimeScratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Open every app-owned child without following links. Concurrent discovery and turn startup
/// may create the same profile directory.
fn private_child(parent: &fs::File, name: &str) -> Result<fs::File, WorkbenchError> {
    match files::open_child(parent, name, true) {
        Ok(child) => return Ok(child),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    match platform::create_child_directory(
        parent,
        name.as_ref(),
        platform::AccessMode::OWNER_ONLY_DIRECTORY,
    ) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    Ok(files::open_child(parent, name, true)?)
}

impl Profile {
    fn prepare(data: &Path, scratch: &Path) -> Result<Self, WorkbenchError> {
        let root = files::open_root(data, None)?;
        let directory = private_child(&root, "antigravity")?;
        let api_key = std::env::var_os("GEMINI_API_KEY").filter(|key| !key.is_empty());
        let account = if api_key.is_some() {
            "api-key"
        } else {
            "google"
        };
        let account_root = private_child(&directory, account)?;
        let base = platform::canonicalize(data)?
            .join("antigravity")
            .join(account);
        let handle = private_child(&account_root, "home")?;
        let home = base.join("home");
        let gemini = home.join(".gemini");
        let gemini_dir = private_child(&handle, ".gemini")?;
        let cli = private_child(&gemini_dir, "antigravity-cli")?;
        let agents = private_child(&private_child(&gemini_dir, "config")?, "agents")?;
        files::replace_file(&agents, "peer-spec-answer.md", PERSONA)?;
        let mut settings = json!({"toolPermission":"strict","allowNonWorkspaceAccess":false,
            "permissions":{"deny":["read_file(*)","write_file(*)","command(*)","unsandboxed(*)","read_url(*)","execute_url(*)","mcp(*)"]},
            "auth":{"type":if api_key.is_some(){"gemini-api-key"}else{"oauth-personal"}}});
        if api_key.is_some() {
            settings["modelProvider"] = json!("gemini");
        }
        files::replace_file(&cli, "settings.json", &serde_json::to_vec(&settings)?)?;
        let workspace = base.join("workspace");
        let _held = private_child(&account_root, "workspace")?;
        if fs::read_dir(&workspace)?.next().transpose()?.is_some() {
            return Err(unavailable(
                "Antigravity's private workspace is no longer empty. A session cannot start safely.",
            ));
        }
        let scratch = platform::canonicalize(scratch)?;
        let parent = files::open_root(&scratch, None)?;
        let name = format!("agy-{}", uuid::Uuid::new_v4());
        platform::create_child_directory(
            &parent,
            name.as_ref(),
            platform::AccessMode::OWNER_ONLY_DIRECTORY,
        )?;
        Ok(Self {
            home,
            gemini,
            workspace,
            scratch: RuntimeScratch(scratch.join(name)),
            api_key,
        })
    }
    fn auth_method(&self) -> Option<&'static str> {
        self.api_key.as_ref().map(|_| "gemini-api-key")
    }
    fn command(&self, executable: &Path) -> process::Command {
        let mut command = process::Command::new(executable);
        command.env_clear();
        for key in [
            "PATH",
            "SystemRoot",
            "WINDIR",
            "LANG",
            "LC_ALL",
            "DBUS_SESSION_BUS_ADDRESS",
            "XDG_RUNTIME_DIR",
        ] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        command
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home)
            .env("APPDATA", &self.home)
            .env("LOCALAPPDATA", &self.home)
            .env("XDG_CONFIG_HOME", &self.home)
            .env("XDG_DATA_HOME", &self.home)
            .env("GEMINI_HOME", &self.gemini)
            .env("AGY_CLI_DISABLE_AUTO_UPDATE", "1")
            .env("TEMP", &self.scratch.0)
            .env("TMP", &self.scratch.0)
            .env("TMPDIR", &self.scratch.0);
        if let Some(key) = &self.api_key {
            command.env("GEMINI_API_KEY", key);
        }
        command
            .args([
                "acp",
                "--disable-telemetry",
                "--agent",
                ANSWER_AGENT,
                "--gemini-dir",
            ])
            .arg(&self.gemini)
            .args([
                "--app-data-dir",
                "antigravity-cli",
                "--include-default-customizations=false",
            ]);
        command
    }
}

#[cfg(test)]
mod tests;
