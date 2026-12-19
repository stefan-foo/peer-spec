//! Keeps Claude Code's discovered models while its program and PeerSpec's discovery invocation
//! are unchanged (SPEC-021 D7, REQ-140.1), as `codex::provider_cache` does for Codex.
//!
//! **Key.** The program identity (`program_identity`: path, size, modification time, content
//! digest) and the configuration digest: the digest of the arguments and environment variables
//! discovery adds (`invocation::discovery_command`), which decide the list (the probe saw
//! `DISABLE_TELEMETRY` switch it), so a changed invocation is a new key. The rest of the
//! environment is the app's own and fixed while this in-memory cache lives; `--restricted` makes
//! the program ignore user, project and local settings files. A change PeerSpec cannot see (a
//! managed setting, another sign-in) takes effect when Refresh models or Check again discovers
//! anew ([`ClaudeModelCache::refresh`]).
//!
//! **What is kept.** Each discovery's outcome, the curated fallback with its reason included, so
//! turns use the list the provider's status reports until the next refresh; a turn on a model the
//! curated list lacks discovers again ([`ClaudeModelCache::models_offering`]). A cancelled
//! discovery keeps nothing.
//!
//! Ownership: part of the shared core state. The map lock is a leaf held only to read or insert
//! an entry, never across hashing or the discovery process; two concurrent misses may both
//! discover; model reads retain the newest observation when completions arrive out of order.
use super::discovery::{self, ClaudeModels};
use super::{executable, invocation};
use crate::agent::providers::model_reads::{self, ModelObservation};
use crate::agent::providers::program_identity::{ProgramDigests, ProgramIdentity};
use crate::agent::{
    AgentModel, ClaudeCodeSettings, InstallState, ModelRef, ModelSource, ProviderStatus,
};
use crate::{Cancellation, WorkbenchError};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};

/// Entries kept; a full map is cleared before the next insert.
const ENTRY_LIMIT: usize = 32;

/// Cached Claude Code model discoveries; see the module documentation.
#[derive(Default)]
pub(crate) struct ClaudeModelCache {
    digests: ProgramDigests,
    entries: Mutex<HashMap<CacheKey, ModelObservation<ClaudeModels>>>,
    /// Version output already verified for an unchanged executable. Authentication is not part
    /// of this cache and is still read by every turn.
    versions: Mutex<HashMap<ProgramIdentity, String>>,
    /// The program [`Self::known`] last resolved, so a lookup checks it with one metadata read
    /// instead of resolving the executable again. A leaf lock held only to read or replace it.
    known_program: Mutex<Option<KnownProgram>>,
}

/// What a discovery's outcome depends on.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct CacheKey {
    program: ProgramIdentity,
    configuration: &'static str,
}

/// The key of `program` under PeerSpec's discovery invocation.
fn key(program: ProgramIdentity) -> CacheKey {
    CacheKey {
        program,
        configuration: configuration_digest(),
    }
}

/// The program [`ClaudeModelCache::known`] resolved for a saved executable path.
#[derive(Clone)]
struct KnownProgram {
    /// The saved `executable_path` it was resolved from; `None` for detection.
    saved: Option<String>,
    executable: PathBuf,
    key: CacheKey,
}

/// Whether a lookup may answer from the cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::agent) enum Freshness {
    /// A cached outcome for the same key answers; a miss discovers.
    Cached,
    /// Discover again (Refresh models, Check again, launch discovery).
    Refresh,
}

impl ClaudeModelCache {
    /// Reuse the identity established at readiness, refusing a change before launch.
    pub(super) fn program(&self, executable: &Path) -> Result<ProgramIdentity, WorkbenchError> {
        self.digests.memoized(executable).ok_or_else(|| {
            crate::agent::unavailable("Claude Code changed after its readiness check. Try again.")
        })
    }

    /// Checks that Claude Code is ready while reusing only the version of the unchanged program.
    /// The sign-in status is queried on every call because authentication can change in place.
    pub(in crate::agent) fn require_ready(
        &self,
        settings: &ClaudeCodeSettings,
        cwd: &Path,
        cancellation: &Cancellation,
    ) -> Result<PathBuf, WorkbenchError> {
        let status = executable::status(settings, cwd, cancellation, self)?;
        match (status.state, status.executable_path) {
            (InstallState::Ready, Some(executable)) => Ok(PathBuf::from(executable)),
            (state, _) => Err(executable::refusal(&state)),
        }
    }

    /// Only cache a successful read of the same program we identified before
    /// spawning it. Never run a subprocess under the version map lock.
    pub(super) fn version(
        &self,
        executable: &Path,
        read: impl FnOnce() -> Result<String, WorkbenchError>,
    ) -> Result<String, WorkbenchError> {
        let identity = self.digests.identity(executable, "Claude Code")?;
        if let Some(version) = crate::execution::recover_lock(&self.versions).get(&identity) {
            return Ok(version.clone());
        }
        let version = read()?;
        if self.digests.memoized(executable).as_ref() != Some(&identity) {
            return Err(crate::agent::unavailable(
                "The Claude Code executable changed during the version check. Try again.",
            ));
        }
        let mut versions = crate::execution::recover_lock(&self.versions);
        if versions.len() >= ENTRY_LIMIT {
            versions.clear();
        }
        versions.insert(identity, version.clone());
        Ok(version)
    }

    /// The models of `executable`, discovering them in `cwd` (temporary files in `scratch`) unless
    /// `freshness` allows a cached outcome for the same key. Fails only on a stop or when the
    /// program cannot be identified.
    fn models(
        &self,
        catalog_read: Option<u64>,
        executable: &Path,
        cwd: &Path,
        scratch: &Path,
        freshness: Freshness,
        cancellation: &Cancellation,
    ) -> Result<ClaudeModels, WorkbenchError> {
        let read = catalog_read.unwrap_or_else(model_reads::next_read);
        let key = key(self.digests.identity(executable, "Claude Code")?);
        if freshness == Freshness::Cached
            && let Some(entry) = self.lock().get_mut(&key)
        {
            // A foreground status read republishes this list. A turn just consumes it.
            if catalog_read.is_some() {
                entry.read = entry.read.max(read);
            }
            return Ok(entry.models.clone());
        }
        let models = discovery::discover(executable, cwd, scratch, cancellation)?;
        Ok(model_reads::record(
            &mut self.lock(),
            ENTRY_LIMIT,
            key,
            read,
            models,
        ))
    }

    /// The models of `executable` for a turn or compaction on `model`: the cached outcome, or a
    /// new discovery when that outcome is the curated list of a failed discovery and lacks
    /// `model`, since only a discovery lists the program's aliases and variants.
    pub(in crate::agent) fn models_offering(
        &self,
        executable: &Path,
        cwd: &Path,
        scratch: &Path,
        model: &ModelRef,
        cancellation: &Cancellation,
    ) -> Result<ClaudeModels, WorkbenchError> {
        let models = self.models(
            None,
            executable,
            cwd,
            scratch,
            Freshness::Cached,
            cancellation,
        )?;
        if matches!(models.source, ModelSource::Curated { .. })
            && !models.models().iter().any(|listed| listed.is(model))
        {
            return self.models(
                None,
                executable,
                cwd,
                scratch,
                Freshness::Refresh,
                cancellation,
            );
        }
        Ok(models)
    }

    /// The cached outcome for the program `settings` resolve to, reading only its metadata (its
    /// digest must be memoized) and starting nothing; `None` when Claude Code is off or nothing is
    /// cached for that program. The program resolved last is checked with one metadata read and
    /// resolved again only when that read no longer matches or the saved path changed.
    pub(in crate::agent) fn known(&self, settings: &ClaudeCodeSettings) -> Option<ClaudeModels> {
        if !settings.enabled {
            return None;
        }
        let key = self.known_key(settings)?;
        self.lock().get(&key).map(|entry| entry.models.clone())
    }

    /// The key of the program `settings` resolve to; see [`Self::known`].
    fn known_key(&self, settings: &ClaudeCodeSettings) -> Option<CacheKey> {
        let last = crate::execution::recover_lock(&self.known_program).clone();
        if let Some(last) = last
            && last.saved == settings.executable_path
            && self.digests.memoized(&last.executable).as_ref() == Some(&last.key.program)
        {
            return Some(last.key);
        }
        let executable = executable::resolve(settings)?;
        let key = key(self.digests.memoized(&executable)?);
        *crate::execution::recover_lock(&self.known_program) = Some(KnownProgram {
            saved: settings.executable_path.clone(),
            executable,
            key: key.clone(),
        });
        Some(key)
    }

    /// Claude Code's models for a status read (`executable::status`) in `cwd`: discovered from
    /// its program when the status found one to ask (ready, or signed out), else the curated list
    /// with the reason; a turned-off Claude Code lists none. Returns the status with its
    /// [`ProviderStatus::model_source`] set, and the models.
    pub(in crate::agent) fn for_status(
        &self,
        read: u64,
        mut status: ProviderStatus,
        cwd: &Path,
        freshness: Freshness,
        cancellation: &Cancellation,
    ) -> Result<(ProviderStatus, Vec<AgentModel>), WorkbenchError> {
        let not_asked = |why: String| {
            ClaudeModels::curated(format!("Claude Code was not asked for its models: {why}"))
        };
        let models = match (&status.state, &status.executable_path) {
            (InstallState::Disabled, _) => return Ok((status, Vec::new())),
            (InstallState::Ready | InstallState::NotSignedIn, Some(path)) => self.models(
                Some(read),
                Path::new(path),
                cwd,
                cwd,
                freshness,
                cancellation,
            )?,
            (InstallState::TooOld { minimum }, _) => {
                not_asked(format!("it is older than {minimum}."))
            }
            (InstallState::Unavailable { reason }, _) => not_asked(reason.clone()),
            (InstallState::NotInstalled | InstallState::Ready | InstallState::NotSignedIn, _) => {
                not_asked("no claude program was found.".into())
            }
        };
        status.model_source = models.source.clone();
        Ok((status, models.models()))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<CacheKey, ModelObservation<ClaudeModels>>> {
        // Every entry is a completed discovery; a panic cannot leave one half-written.
        crate::execution::recover_lock(&self.entries)
    }
}

/// The digest of PeerSpec's discovery invocation ([`command_digest`]), computed once: its
/// arguments and added environment do not depend on the executable.
fn configuration_digest() -> &'static str {
    static DIGEST: OnceLock<String> = OnceLock::new();
    DIGEST.get_or_init(|| command_digest(&invocation::discovery_command(Path::new("claude"))))
}

/// The digest of the arguments and added environment of the discovery `command`; see the module
/// documentation.
fn command_digest(command: &Command) -> String {
    let arguments: Vec<String> = command
        .get_args()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let environment: Vec<(String, Option<String>)> = command
        .get_envs()
        .map(|(name, value)| {
            (
                name.to_string_lossy().into_owned(),
                value.map(|value| value.to_string_lossy().into_owned()),
            )
        })
        .collect();
    crate::files::digest(format!("{arguments:?}{environment:?}").as_bytes())
}

#[cfg(test)]
#[path = "model_cache_tests.rs"]
mod tests;
