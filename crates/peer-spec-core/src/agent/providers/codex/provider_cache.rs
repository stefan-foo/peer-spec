//! Reuses provider discovery and compatibility proofs while the provider executable and its
//! configuration are unchanged (REQ-054.4, SCN-210, design §5.1).
//!
//! Three results are cached, each only after it succeeded:
//!
//! - the advertised model list (`model/list` discovery), keyed by the executable identity, the
//!   configuration digest and the working directory the discovery ran in;
//! - the prompt-protocol contract checks (`generate-json-schema`), keyed by the executable identity
//!   and the contract variant;
//! - the enforcement probe's matrix (`command/exec`, T1.24), keyed by the executable identity, the
//!   configuration digest, the containment policy (its version and resolved rules), the probe
//!   version and the OS enforcement fingerprint (the OS release; DR-07). A changed policy
//!   version, probe or OS release reruns the probe.
//!
//! **Executable identity** is the configured path, size, modification time and a SHA-256 digest of
//! the file's contents. The digest is computed once per file-system identity (device, inode, size,
//! modification and change time) and memoized, so an unchanged executable is not re-read for each
//! turn while a replaced one (new inode or change time) is hashed again.
//!
//! **Configuration digest** covers what changes the provider's advertised capabilities: the
//! integration switches (MCP servers, plugins, skills; F-03), the skill read roots granted to
//! turns, the bytes of Codex's user configuration file (`$CODEX_HOME/config.toml`, else
//! `~/.codex/config.toml`). A discovery additionally records its working directory, so
//! project-level Codex configuration is distinguished by location (edits to a project
//! configuration file are not detected). The working directory is not part of the digest:
//! [`ProviderCache::known_models`] answers whether anything is known for the executable and
//! configuration; the composer falls back to it when its specification's directory has no entry
//! (it has no turn and counts Settings discovery). Model and reasoning effort are not part of any
//! key: they are validated against the cached model list for every turn.
//!
//! Continuity: integration settings are still read on every turn's own transport
//! (`config/read`, see `opening`), so the effective-settings digest that a continuity boundary
//! records comes from the same overrides as before this cache; discovery now uses those overrides
//! too, which can change only the advertised model list, never the boundary.
//!
//! Ownership: part of the shared core state. The map lock is a leaf held only to read or insert
//! entries, never across hashing, file reads or provider processes; two concurrent misses may both
//! run the same check, and either result is kept.
use super::{executable::verify_binary, policy, prompt_protocol};
use crate::WorkbenchError;
use crate::agent::{
    AgentConfiguration, AgentModel,
    policy::{ContainmentPolicy, PropertyRecord},
    stop::StopCheckpoint,
    unavailable,
};
use crate::platform;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Entries kept per result kind; a full map is cleared before the next insert.
const ENTRY_LIMIT: usize = 32;
/// Largest Codex user configuration file that is digested; a larger one is refused.
const CONFIGURATION_LIMIT: u64 = 4 * 1024 * 1024;

/// Cached provider checks; see the module documentation.
#[derive(Default)]
pub(crate) struct ProviderCache {
    state: Mutex<CacheState>,
}

#[derive(Default)]
struct CacheState {
    contents: HashMap<FileStat, String>,
    discoveries: HashMap<DiscoveryKey, Vec<AgentModel>>,
    protocols: HashSet<(ExecutableIdentity, ProtocolContract)>,
    probes: HashMap<ProbeKey, Vec<PropertyRecord>>,
}

/// What a passed enforcement probe depends on (DR-07).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ProbeKey {
    executable: ExecutableIdentity,
    configuration: String,
    policy_version: i64,
    /// The digest of the policy's resolved rules (catalog and allowlist).
    policy: String,
    probe_version: u32,
    /// The OS release ([`platform::operating_system_release`]).
    operating_system: String,
}

/// Which prompt-protocol contract a session needs before model-visible input is submitted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::agent) enum ProtocolContract {
    /// Separate prompt context only.
    Context,
    /// Separate prompt context plus explicit skill activation.
    Skills,
    /// Worker context compaction.
    Compaction,
}

/// The executable a cached result belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ExecutableIdentity {
    path: PathBuf,
    size: u64,
    modified_ns: i128,
    content: String,
}

/// One cached discovery: the executable, the configuration digest and where the discovery ran.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct DiscoveryKey {
    executable: ExecutableIdentity,
    configuration: String,
    cwd: PathBuf,
}

/// File-system identity used to memoize the content digest.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct FileStat {
    path: PathBuf,
    device: u64,
    inode: u128,
    size: u64,
    modified_ns: i128,
    changed_ns: i128,
}

impl ProviderCache {
    /// The models the configured executable advertises with `configuration`'s integration
    /// switches in `cwd`, discovering them only when no result for the same executable and
    /// configuration is cached.
    pub(in crate::agent) fn discovery(
        &self,
        configuration: &AgentConfiguration,
        cwd: &Path,
        scratch: &Path,
        stop: &StopCheckpoint,
    ) -> Result<Vec<AgentModel>, WorkbenchError> {
        let executable = Path::new(&configuration.executable_path);
        verify_binary(executable)?;
        let key = DiscoveryKey {
            executable: self.executable_identity(executable)?,
            configuration: configuration_digest(configuration)?,
            cwd: cwd.to_owned(),
        };
        if let Some(models) = self.lock().discoveries.get(&key) {
            return Ok(models.clone());
        }
        let discovery = policy::discover(
            executable,
            cwd,
            scratch,
            Some(configuration),
            stop,
            configuration.debug_diagnostics,
        )?;
        let mut state = self.lock();
        if state.discoveries.len() >= ENTRY_LIMIT {
            state.discoveries.clear();
        }
        state.discoveries.insert(key, discovery.models.clone());
        Ok(discovery.models)
    }

    /// The cached model list for `configuration` in `cwd`, without hashing the executable, reading
    /// more than its metadata and the Codex configuration file, or starting a process. `None` when
    /// nothing is cached for the current executable and configuration.
    pub(in crate::agent) fn advertised_models(
        &self,
        configuration: &AgentConfiguration,
        cwd: &Path,
    ) -> Option<Vec<AgentModel>> {
        let (executable, configuration) = self.cached_identity(configuration)?;
        let key = DiscoveryKey {
            executable,
            configuration,
            cwd: cwd.to_owned(),
        };
        self.lock().discoveries.get(&key).cloned()
    }

    /// The cached model list for the current executable and configuration from whichever working
    /// directory it was discovered in (a turn's or Settings'), without hashing the executable,
    /// reading more than its metadata and the Codex configuration file, or starting a process.
    /// `None` when nothing is cached. When several working directories were discovered, the one
    /// that sorts first answers, so the result is stable.
    pub(in crate::agent) fn known_models(
        &self,
        configuration: &AgentConfiguration,
    ) -> Option<Vec<AgentModel>> {
        let (executable, configuration) = self.cached_identity(configuration)?;
        let state = self.lock();
        state
            .discoveries
            .iter()
            .filter(|(key, _)| key.executable == executable && key.configuration == configuration)
            .min_by(|(left, _), (right, _)| left.cwd.cmp(&right.cwd))
            .map(|(_, models)| models.clone())
    }

    /// The executable identity (from an already memoized digest only) and the configuration
    /// digest, for the lookups that must not hash the executable or start a process.
    fn cached_identity(
        &self,
        configuration: &AgentConfiguration,
    ) -> Option<(ExecutableIdentity, String)> {
        let stat = file_stat(Path::new(&configuration.executable_path)).ok()?;
        let content = self.lock().contents.get(&stat).cloned()?;
        Some((
            ExecutableIdentity {
                path: stat.path,
                size: stat.size,
                modified_ns: stat.modified_ns,
                content,
            },
            configuration_digest(configuration).ok()?,
        ))
    }

    /// Verifies the prompt-protocol `contract` of the configured executable unless that check
    /// already passed for the same executable.
    pub(in crate::agent) fn protocol(
        &self,
        configuration: &AgentConfiguration,
        contract: ProtocolContract,
        scratch: &Path,
        stop: &StopCheckpoint,
    ) -> Result<(), WorkbenchError> {
        let executable = Path::new(&configuration.executable_path);
        let key = (self.executable_identity(executable)?, contract);
        if self.lock().protocols.contains(&key) {
            return Ok(());
        }
        let overrides = policy::spawn_overrides(configuration);
        match contract {
            ProtocolContract::Context => {
                prompt_protocol::verify(executable, scratch, &overrides, stop)
            }
            ProtocolContract::Skills => {
                prompt_protocol::verify_skills(executable, scratch, &overrides, stop)
            }
            ProtocolContract::Compaction => {
                prompt_protocol::verify_compaction(executable, scratch, &overrides, stop)
            }
        }?;
        let mut state = self.lock();
        if state.protocols.len() >= ENTRY_LIMIT {
            state.protocols.clear();
        }
        state.protocols.insert(key);
        Ok(())
    }

    /// The enforcement matrix of `containment`, running the probe (`probe` is its executable)
    /// unless it already passed for the same key (module documentation). A failed probe is not
    /// cached, so the next turn probes again.
    pub(in crate::agent) fn runtime(
        &self,
        configuration: &AgentConfiguration,
        containment: &ContainmentPolicy,
        probe: &Path,
        scratch: &Path,
        stop: &StopCheckpoint,
    ) -> Result<Vec<PropertyRecord>, WorkbenchError> {
        let executable = Path::new(&configuration.executable_path);
        verify_binary(executable)?;
        let key = ProbeKey {
            executable: self.executable_identity(executable)?,
            configuration: configuration_digest(configuration)?,
            policy_version: containment.version(),
            policy: crate::files::digest(format!("{containment:?}").as_bytes()),
            probe_version: peer_spec_probe::PROBE_VERSION,
            operating_system: platform::operating_system_release()?,
        };
        if let Some(matrix) = self.lock().probes.get(&key) {
            return Ok(matrix.clone());
        }
        let matrix =
            policy::verify_runtime(executable, probe, scratch, configuration, containment, stop)?;
        let mut state = self.lock();
        if state.probes.len() >= ENTRY_LIMIT {
            state.probes.clear();
        }
        state.probes.insert(key, matrix.clone());
        Ok(matrix)
    }

    /// Records a discovery that ran outside the cache (Settings), so the next turn with the same
    /// executable and configuration reuses it.
    pub(in crate::agent) fn record_discovery(
        &self,
        configuration: &AgentConfiguration,
        cwd: &Path,
        models: &[AgentModel],
    ) -> Result<(), WorkbenchError> {
        let key = DiscoveryKey {
            executable: self.executable_identity(Path::new(&configuration.executable_path))?,
            configuration: configuration_digest(configuration)?,
            cwd: cwd.to_owned(),
        };
        let mut state = self.lock();
        if state.discoveries.len() >= ENTRY_LIMIT {
            state.discoveries.clear();
        }
        state.discoveries.insert(key, models.to_vec());
        Ok(())
    }

    fn executable_identity(&self, path: &Path) -> Result<ExecutableIdentity, WorkbenchError> {
        let stat = file_stat(path)?;
        let memoized = self.lock().contents.get(&stat).cloned();
        let content = match memoized {
            Some(content) => content,
            None => {
                let content = content_digest(path)?;
                // The file changed while it was read: the digest belongs to neither identity.
                if file_stat(path)? != stat {
                    return Err(unavailable(
                        "The Codex executable changed while it was verified. Try again.",
                    ));
                }
                let mut state = self.lock();
                if state.contents.len() >= ENTRY_LIMIT {
                    state.contents.clear();
                }
                state.contents.insert(stat.clone(), content.clone());
                content
            }
        };
        Ok(ExecutableIdentity {
            path: stat.path,
            size: stat.size,
            modified_ns: stat.modified_ns,
            content,
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, CacheState> {
        // Every entry is a completed check result; a panic cannot leave one half-written.
        crate::execution::recover_lock(&self.state)
    }
}

/// Follows symbolic links: the identity is that of the file the provider process executes.
fn file_stat(path: &Path) -> Result<FileStat, WorkbenchError> {
    // Read without opening the file's data, so an execute-only executable is checked too.
    let stat = platform::path_stat(path)?;
    Ok(FileStat {
        path: path.to_owned(),
        device: stat.index.device,
        inode: stat.index.file,
        size: stat.size,
        modified_ns: stat.modified.as_nanoseconds(),
        changed_ns: stat.changed.as_nanoseconds(),
    })
}

fn content_digest(path: &Path) -> Result<String, WorkbenchError> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; 1024 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// See the module documentation.
fn configuration_digest(configuration: &AgentConfiguration) -> Result<String, WorkbenchError> {
    let value = serde_json::json!({
        "integrations": policy::integration_overrides(configuration),
        "skill_roots": if configuration.skills_enabled {
            policy::skill_read_roots(Some(configuration), Path::new("/"))?
        } else {
            Vec::new()
        },
        "codex_configuration": codex_configuration_digest()?,
    });
    Ok(crate::files::digest(&serde_json::to_vec(&value)?))
}

/// The digest of Codex's user configuration file, or `None` when it does not exist.
fn codex_configuration_digest() -> Result<Option<String>, WorkbenchError> {
    let Some(home) = policy::codex_home() else {
        return Ok(None);
    };
    let file = match std::fs::File::open(home.join("config.toml")) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let mut bytes = Vec::new();
    file.take(CONFIGURATION_LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > CONFIGURATION_LIMIT {
        return Err(WorkbenchError::Limit(
            "The Codex configuration file exceeds 4 MiB.".into(),
        ));
    }
    Ok(Some(crate::files::digest(&bytes)))
}

#[cfg(test)]
#[path = "provider_cache_tests.rs"]
mod tests;
