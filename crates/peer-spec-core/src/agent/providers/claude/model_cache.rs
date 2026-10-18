//! Keeps Claude Code's discovered models while its program and Peer Spec's discovery invocation
//! are unchanged (SPEC-021 D7, REQ-140.1), as `codex::provider_cache` does for Codex.
//!
//! **Key.** The program identity (`program_identity`: path, size, modification time, content
//! digest) and the configuration digest: the digest of the arguments and environment variables
//! discovery adds (`invocation::discovery_command`), which decide the list (the probe saw
//! `DISABLE_TELEMETRY` switch it), so a changed invocation is a new key. The rest of the
//! environment is the app's own and fixed while this in-memory cache lives; `--restricted` makes
//! the program ignore user, project and local settings files. A change Peer Spec cannot see (a
//! managed setting, another sign-in) takes effect when Refresh models or Check again discovers
//! anew ([`ClaudeModelCache::refresh`]).
//!
//! **What is kept.** Each discovery's outcome, the curated fallback with its reason included, so
//! turns use the list the provider's status reports until the next refresh. A cancelled discovery
//! keeps nothing.
//!
//! Ownership: part of the shared core state. The map lock is a leaf held only to read or insert
//! an entry, never across hashing or the discovery process; two concurrent misses may both
//! discover, and either result is kept.
use super::discovery::{self, ClaudeModels};
use super::{executable, invocation};
use crate::agent::providers::program_identity::{ProgramDigests, ProgramIdentity};
use crate::agent::{AgentModel, ClaudeCodeSettings, InstallState, ProviderStatus};
use crate::{Cancellation, WorkbenchError};
use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;

/// Entries kept; a full map is cleared before the next insert.
const ENTRY_LIMIT: usize = 32;

/// Cached Claude Code model discoveries; see the module documentation.
#[derive(Default)]
pub(crate) struct ClaudeModelCache {
    digests: ProgramDigests,
    entries: Mutex<HashMap<CacheKey, ClaudeModels>>,
}

/// What a discovery's outcome depends on.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct CacheKey {
    program: ProgramIdentity,
    configuration: String,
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
    /// The models of `executable`, discovering them in `cwd` (temporary files in `scratch`) unless
    /// `freshness` allows a cached outcome for the same key. Fails only on a stop or when the
    /// program cannot be identified.
    pub(in crate::agent) fn models(
        &self,
        executable: &Path,
        cwd: &Path,
        scratch: &Path,
        freshness: Freshness,
        cancellation: &Cancellation,
    ) -> Result<ClaudeModels, WorkbenchError> {
        let key = CacheKey {
            program: self.digests.identity(executable, "Claude Code")?,
            configuration: configuration_digest(&invocation::discovery_command(executable)),
        };
        if freshness == Freshness::Cached
            && let Some(models) = self.lock().get(&key)
        {
            return Ok(models.clone());
        }
        let models = discovery::discover(executable, cwd, scratch, cancellation)?;
        let mut entries = self.lock();
        if entries.len() >= ENTRY_LIMIT {
            entries.clear();
        }
        entries.insert(key, models.clone());
        Ok(models)
    }

    /// The cached outcome for the program `settings` resolve to, reading only its metadata (its
    /// digest must be memoized) and starting nothing; `None` when Claude Code is off or nothing is
    /// cached for that program.
    pub(in crate::agent) fn known(&self, settings: &ClaudeCodeSettings) -> Option<ClaudeModels> {
        if !settings.enabled {
            return None;
        }
        let executable = executable::resolve(settings)?;
        let key = CacheKey {
            program: self.digests.memoized(&executable)?,
            configuration: configuration_digest(&invocation::discovery_command(&executable)),
        };
        self.lock().get(&key).cloned()
    }

    /// Claude Code's models for a status read (`executable::status`) in `cwd`: discovered from
    /// its program when the status found one to ask (ready, or signed out), else the curated list
    /// with the reason; a turned-off Claude Code lists none. Returns the status with its
    /// [`ProviderStatus::model_source`] set, and the models.
    pub(in crate::agent) fn for_status(
        &self,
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
            (InstallState::Ready | InstallState::NotSignedIn, Some(path)) => {
                self.models(Path::new(path), cwd, cwd, freshness, cancellation)?
            }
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

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<CacheKey, ClaudeModels>> {
        // Every entry is a completed discovery; a panic cannot leave one half-written.
        crate::execution::recover_lock(&self.entries)
    }
}

/// The digest of the arguments and added environment of the discovery `command`; see the module
/// documentation.
fn configuration_digest(command: &Command) -> String {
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
