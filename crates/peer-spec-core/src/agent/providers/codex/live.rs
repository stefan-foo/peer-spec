//! A verified app-server belongs to exactly one discussion context. Named
//! filesystem profiles and MCP credentials are process-wide, so different
//! contexts never share a child. Only completed, acknowledged turns park one.
use super::{
    opening::SessionTarget,
    policy,
    provider_cache::{self, ProviderCache},
    transport::Transport,
};
use crate::agent::{
    AgentConfiguration,
    extensions::McpServer,
    providers::{
        context_process::{ContextProcess, ContextProcesses},
        program_identity::ProgramIdentity,
    },
};
use crate::{WorkbenchError, platform};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Bounded, exclusive live processes owned by the workbench.
pub(crate) type CodexProcesses = ContextProcesses<LiveProcess>;

/// Do not log this identity. An extension may have supplied a local MCP token.
/// Match actual launch arguments, including resolved deny rules and access, in
/// addition to the durable, deliberately less restrictive continuity boundary.
#[derive(PartialEq, Eq)]
pub(super) struct LaunchIdentity {
    program: ProgramIdentity,
    configuration: AgentConfiguration,
    config_digest: String,
    files: Vec<(PathBuf, Option<platform::PathStat>)>,
    cwd: PathBuf,
    scratch: PathBuf,
    capture: PathBuf,
    overrides: Vec<(String, String)>,
    servers: Vec<McpServer>,
    web: bool,
}

impl LaunchIdentity {
    /// A change of login or project configuration also needs a fresh process.
    /// Inspect only file identity, never open the account's authorization file.
    /// If the identity is unavailable, the ordinary cold path remains usable.
    pub(super) fn for_turn(
        cache: &ProviderCache,
        target: &SessionTarget<'_>,
        configuration: &AgentConfiguration,
        scratch: &Path,
        overrides: &[(String, String)],
    ) -> Result<Option<Self>, WorkbenchError> {
        let Some(home) = policy::codex_home() else {
            return Ok(None);
        };
        let mut paths = vec![
            home.join("auth.json"),
            home.join("AGENTS.md"),
            home.join("AGENTS.override.md"),
        ];
        for directory in target.working_directory.ancestors() {
            paths.push(directory.join(".codex/config.toml"));
            paths.push(directory.join("AGENTS.md"));
            paths.push(directory.join("AGENTS.override.md"));
            if directory == target.repository_root {
                break;
            }
        }
        let mut files = Vec::with_capacity(paths.len());
        for path in paths {
            let stat = match platform::path_stat(&path) {
                Ok(stat) => Some(stat),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(_) => return Ok(None),
            };
            files.push((path, stat));
        }
        Ok(Some(Self {
            program: cache.executable_identity(Path::new(&configuration.executable_path))?,
            configuration: configuration.clone(),
            config_digest: provider_cache::configuration_digest(&configuration.switches())?,
            files,
            cwd: target.working_directory.to_owned(),
            scratch: scratch.to_owned(),
            capture: target.capture.to_owned(),
            overrides: overrides.to_vec(),
            servers: target.mcp_servers.to_vec(),
            web: target.network,
        }))
    }
}

/// The exact binding verified before sending the last turn. The durable record
/// must still match, including the thread id and effective execution environment.
pub(super) struct Binding {
    pub thread_id: String,
    pub boundary: Value,
}

/// A settled turn transfers ownership here. No run worker or transcript is cached.
pub(crate) struct LiveProcess {
    pub(super) transport: Transport,
    pub(super) launch: LaunchIdentity,
    pub(super) binding: Binding,
    pub(super) integration_settings: Value,
}

impl ContextProcess for LiveProcess {
    const PROVIDER: &'static str = "Codex";

    fn usable(&mut self) -> bool {
        self.transport.idle()
    }
}
