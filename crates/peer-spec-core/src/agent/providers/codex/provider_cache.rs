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
//! **Executable identity** is the program identity of `providers::program_identity`: path, size,
//! modification time and a memoized content digest.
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
//! run the same check; model reads retain the newest observation when completions arrive out of order.
use super::{executable::verify_binary, policy, prompt_protocol, prompt_protocol::ForkSupport};
use crate::WorkbenchError;
use crate::agent::providers::model_reads::{self, ModelObservation};
use crate::agent::providers::program_identity::{ProgramDigests, ProgramIdentity};
use crate::agent::{
    AgentConfiguration, AgentModel, SessionSwitches,
    policy::{ContainmentPolicy, PropertyRecord},
    stop::StopCheckpoint,
};
use crate::platform;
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
    digests: ProgramDigests,
}

#[derive(Default)]
struct CacheState {
    discoveries: HashMap<DiscoveryKey, ModelObservation<Vec<AgentModel>>>,
    protocols: HashSet<(ProgramIdentity, ProtocolContract)>,
    /// What each checked program's protocol schema lists of `thread/fork` (SPEC-033), recorded
    /// by every passed protocol check.
    forks: HashMap<ProgramIdentity, ForkSupport>,
    probes: HashMap<ProbeKey, Vec<PropertyRecord>>,
}

/// What a passed enforcement probe depends on (DR-07).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct ProbeKey {
    executable: ProgramIdentity,
    configuration: String,
    policy_version: i64,
    /// The digest of the policy's resolved rules (the credential catalog's denied reads).
    policy: String,
    probe_version: u32,
    /// The OS release ([`platform::operating_system_release`]).
    operating_system: String,
}

/// What a session needs of the installed Codex before model-visible input is submitted, besides
/// the separate prompt context every session needs (the default: nothing more). A passed check is
/// cached per program and contract.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(in crate::agent) struct ProtocolContract {
    /// Explicit skill activation.
    pub skills: bool,
    /// `localImage` input items.
    pub images: bool,
    /// `localImage` items accepted by `turn/steer`, independently of initial-turn support.
    pub steering_images: bool,
    /// Worker context compaction.
    pub compaction: bool,
}

/// One cached discovery: the executable, the configuration digest and where the discovery ran.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct DiscoveryKey {
    executable: ProgramIdentity,
    configuration: String,
    cwd: PathBuf,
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
        let read = model_reads::next_read();
        let executable = Path::new(&configuration.executable_path);
        verify_binary(executable)?;
        let key = DiscoveryKey {
            executable: self.executable_identity(executable)?,
            configuration: configuration_digest(&configuration.switches())?,
            cwd: cwd.to_owned(),
        };
        if let Some(models) = self.lock().discoveries.get(&key) {
            return Ok(models.models.clone());
        }
        let discovery =
            policy::discover(executable, cwd, scratch, &configuration.switches(), stop)?;
        Ok(model_reads::record(
            &mut self.lock().discoveries,
            ENTRY_LIMIT,
            key,
            read,
            discovery.models,
        ))
    }

    /// The cached model list for `configuration` in `cwd`, without hashing the executable, reading
    /// more than its metadata and the Codex configuration file, or starting a process. `None` when
    /// nothing is cached for the current executable and configuration.
    pub(in crate::agent) fn advertised_models(
        &self,
        executable: &Path,
        switches: &SessionSwitches,
        cwd: &Path,
    ) -> Option<Vec<AgentModel>> {
        let (executable, configuration) = self.cached_identity(executable, switches)?;
        let key = DiscoveryKey {
            executable,
            configuration,
            cwd: cwd.to_owned(),
        };
        self.lock()
            .discoveries
            .get(&key)
            .map(|entry| entry.models.clone())
    }

    /// The cached model list for the current executable and configuration from whichever working
    /// directory it was discovered in (a turn's or Settings'), without hashing the executable,
    /// reading more than its metadata and the Codex configuration file, or starting a process.
    /// `None` when nothing is cached. When several working directories were discovered, the one
    /// that sorts first answers, so the result is stable.
    pub(in crate::agent) fn known_models(
        &self,
        executable: &Path,
        switches: &SessionSwitches,
    ) -> Option<Vec<AgentModel>> {
        let (executable, configuration) = self.cached_identity(executable, switches)?;
        let state = self.lock();
        state
            .discoveries
            .iter()
            .filter(|(key, _)| key.executable == executable && key.configuration == configuration)
            .min_by(|(left, _), (right, _)| left.cwd.cmp(&right.cwd))
            .map(|(_, entry)| entry.models.clone())
    }

    /// The executable identity (from an already memoized digest only) and the configuration
    /// digest, for the lookups that must not hash the executable or start a process.
    fn cached_identity(
        &self,
        executable: &Path,
        switches: &SessionSwitches,
    ) -> Option<(ProgramIdentity, String)> {
        Some((
            self.digests.memoized(executable)?,
            configuration_digest(switches).ok()?,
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
        let overrides = policy::spawn_overrides(&configuration.switches());
        let forks = prompt_protocol::verify(executable, scratch, &overrides, stop, contract)?;
        let mut state = self.lock();
        // `forks` holds one entry per program of `protocols`, so it never outgrows it.
        if state.protocols.len() >= ENTRY_LIMIT {
            state.protocols.clear();
            state.forks.clear();
        }
        state.forks.insert(key.0.clone(), forks);
        state.protocols.insert(key);
        Ok(())
    }

    /// What the configured program's protocol schema lists of `thread/fork`, as its last passed
    /// protocol check in this process found (SPEC-033 REQ-255.1); `None` when none ran for it
    /// yet. Reads only memoized identities: it never hashes the executable or starts a process,
    /// so admission may ask it under the writer.
    pub(in crate::agent) fn advertised_forks(
        &self,
        configuration: &AgentConfiguration,
    ) -> Option<ForkSupport> {
        let executable = self
            .digests
            .memoized(Path::new(&configuration.executable_path))?;
        self.lock().forks.get(&executable).copied()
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
            configuration: configuration_digest(&configuration.switches())?,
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
        read: u64,
        configuration: &AgentConfiguration,
        cwd: &Path,
        models: Vec<AgentModel>,
    ) -> Result<Vec<AgentModel>, WorkbenchError> {
        let key = DiscoveryKey {
            executable: self.executable_identity(Path::new(&configuration.executable_path))?,
            configuration: configuration_digest(&configuration.switches())?,
            cwd: cwd.to_owned(),
        };
        Ok(model_reads::record(
            &mut self.lock().discoveries,
            ENTRY_LIMIT,
            key,
            read,
            models,
        ))
    }

    pub(super) fn executable_identity(&self, path: &Path) -> Result<ProgramIdentity, WorkbenchError> {
        self.digests.identity(path, "Codex")
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, CacheState> {
        // Every entry is a completed check result; a panic cannot leave one half-written.
        crate::execution::recover_lock(&self.state)
    }
}

/// See the module documentation.
pub(super) fn configuration_digest(switches: &SessionSwitches) -> Result<String, WorkbenchError> {
    let value = serde_json::json!({
        "integrations": policy::integration_overrides(switches),
        "skill_roots": if switches.skills_enabled {
            policy::skill_read_roots(switches, Path::new("/"))?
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
