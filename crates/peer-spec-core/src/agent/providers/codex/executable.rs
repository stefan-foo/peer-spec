//! Provider executable resolution (SPEC-008 design §5.5, REQ-053.5, SCN-168, T1.25).
//!
//! **Order.** Without a shell, the first of these that the OS starts directly as a native
//! program wins: the saved path, `CODEX_INSTALL_DIR`, the OS's official installer locations,
//! `PATH` (absolute entries; the name is `codex` plus the OS's executable suffix, so on Windows
//! only `codex.exe`), fixed package-manager executables, then the npm package layout, where the
//! native binary is found through `@openai/codex/package.json` `optionalDependencies` at
//! `vendor/<target triple>/bin/`. The OS facts come from [`platform::codex_locations`] and list
//! only layouts proven on that OS (T0.7). Launcher scripts (`.cmd`, `.bat`, `.ps1`, npm's
//! extensionless shim on Windows) are never run or read. The binary is launched in place, beside
//! its helpers.
//!
//! **Saved path.** A saved path that exists is used as is. A missing one is kept (and reported by
//! [`verify_binary`]) unless the OS knows how its installation moved: a relocated app bundle, or a
//! version-stamped package that an update replaced, which is searched again.
//!
//! **Identity.** The executable's identity (path, size, modification time, SHA-256) is recorded
//! with every cached provider check by `provider_cache`, so a replaced executable is checked
//! again.
//!
//! **Configuration.** The order is fixed: a newer installation further down the list is not
//! preferred. When the resolved Codex cannot load the user's Codex configuration (for example one
//! a newer Codex wrote), discovery, and so every turn, is refused with update guidance
//! ([`configuration_refusal`]).
//!
//! Dependency direction: uses `platform` for OS facts and process trees; used by `policy`,
//! `provider_cache`, `composer`, `skills` and the workbench's discovery.
use crate::WorkbenchError;
use crate::agent::{CodexSettings, stop::StopCheckpoint, unavailable};
use crate::platform::{self, CodexLocations, CodexRelocation, ProgramRefusal};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Largest npm package manifest that is read; a larger one is not a proven layout.
const MANIFEST_LIMIT: u64 = 1024 * 1024;
/// How long one `features list` run of the configuration check may take.
const FEATURES_TIMEOUT: Duration = Duration::from_secs(30);

/// The executable resolution finds without a saved path. Fails only when the OS's installation
/// list cannot be read.
pub(in crate::agent) fn default_executable() -> Result<PathBuf, WorkbenchError> {
    configured_executable(None)
}

/// The executable for the saved path `saved`, resolved as the module documentation describes.
/// When nothing is found it is the saved path, else the OS's expected location, else an empty
/// path; [`verify_binary`] reports either with installation guidance.
pub(in crate::agent) fn configured_executable(
    saved: Option<&Path>,
) -> Result<PathBuf, WorkbenchError> {
    let found = select(
        saved,
        saved.and_then(platform::codex_relocation),
        installed_candidates,
        is_launchable,
    )?;
    Ok(found.or_else(platform::codex_fallback).unwrap_or_default())
}

/// Refuses every start of Codex (turn, refinement, discovery, skills, proof) while it is turned
/// off in Settings (SPEC-010 E14); the typed [`WorkbenchError::Unavailable`] names what resolves it.
pub(in crate::agent) fn require_enabled(settings: &CodexSettings) -> Result<(), WorkbenchError> {
    if settings.enabled {
        return Ok(());
    }
    Err(unavailable(DISABLED_MESSAGE))
}

/// The refusal text of a turned-off Codex.
pub(in crate::agent) const DISABLED_MESSAGE: &str = "ChatGPT is turned off. Turn it on in Settings, or choose another model. No agent turn was started.";

/// The version in the `userAgent` Codex reports when it initializes (`codex_cli_rs/0.130.0
/// (Windows 10.0; x86_64)`): its first `major.minor.patch` word. `None` when there is none; the
/// version is informative, and whether Codex works is decided by what it answers.
pub(in crate::agent) fn version_from_user_agent(user_agent: &str) -> Option<String> {
    user_agent
        .split(|c: char| c.is_whitespace() || c == '/')
        .find(|word| super::super::check::version_parts(word).is_some())
        .map(str::to_owned)
}

/// The refusal text of a Codex path that names no installed program.
pub(in crate::agent) const NOT_INSTALLED_MESSAGE: &str = "Choose an installed absolute Codex executable path, or install Codex (the Codex app, or `npm install -g @openai/codex`).";

/// Refuses a path that is not an installed native program the OS starts directly.
pub(in crate::agent) fn verify_binary(executable: &Path) -> Result<(), WorkbenchError> {
    if !executable.is_absolute() || !executable.is_file() {
        return Err(unavailable(NOT_INSTALLED_MESSAGE));
    }
    match platform::native_program_refusal(executable)? {
        None => Ok(()),
        Some(ProgramRefusal::NotExecutable) => Err(unavailable(
            "The Codex path is not a program PeerSpec starts directly. Launcher scripts such as .cmd, .bat and .ps1 are never run; choose the native Codex executable.",
        )),
        Some(ProgramRefusal::ForeignFormat) => Err(unavailable(
            "The Codex path is not a native executable for this computer. Choose the native Codex executable.",
        )),
    }
}

/// Diagnoses a failed provider start: whether `executable` fails only because of the user's Codex
/// configuration. It runs `features list` (local, no model) with the user's environment; when that
/// fails, once more with `CODEX_HOME` set to a disposable directory holding an empty
/// `config.toml`. Only a failure with the user's configuration and a success without it returns
/// the refusal; any other outcome (including a timeout or a build without `features`) is
/// inconclusive and returns `None`, so the caller keeps its own error.
pub(in crate::agent) fn configuration_refusal(
    executable: &Path,
    scratch: &Path,
    stop: &StopCheckpoint,
) -> Result<Option<WorkbenchError>, WorkbenchError> {
    if features_list(executable, scratch, None, stop)? != Outcome::Failed {
        return Ok(None);
    }
    let home = scratch.join(format!("codex-home-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&home)?;
    let baseline = std::fs::write(home.join("config.toml"), b"")
        .map_err(WorkbenchError::from)
        .and_then(|()| features_list(executable, scratch, Some(&home), stop));
    let cleanup = std::fs::remove_dir_all(&home);
    let baseline = baseline?;
    cleanup?;
    Ok((baseline == Outcome::Succeeded).then(|| {
        unavailable(&format!(
            "The Codex at {} cannot load your Codex configuration (config.toml), which a newer Codex may have written. Update Codex, or choose a newer Codex executable in Settings. No agent turn was started.",
            executable.display()
        ))
    }))
}

/// How one run of the configuration check ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Succeeded,
    Failed,
    /// The run did not finish within [`FEATURES_TIMEOUT`].
    TimedOut,
    /// The program could not be started.
    NotStarted,
}

/// Runs `executable features list` in `cwd`, with `CODEX_HOME` overridden when given. Output is
/// discarded: provider diagnostics may contain private configuration.
fn features_list(
    executable: &Path,
    cwd: &Path,
    codex_home: Option<&Path>,
    stop: &StopCheckpoint,
) -> Result<Outcome, WorkbenchError> {
    stop.check()?;
    let mut command = Command::new(executable);
    command
        .args(["features", "list"])
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(home) = codex_home {
        command.env("CODEX_HOME", home);
    }
    // A program that cannot start here is inconclusive: the caller's own start error says more.
    let Ok(mut tree) = platform::ProcessTree::spawn(&mut command) else {
        return Ok(Outcome::NotStarted);
    };
    let deadline = Instant::now() + FEATURES_TIMEOUT;
    let outcome = loop {
        match tree.child_mut().try_wait() {
            Ok(Some(status)) if status.success() => break Ok(Outcome::Succeeded),
            Ok(Some(_)) => break Ok(Outcome::Failed),
            Ok(None) => {}
            Err(error) => break Err(error.into()),
        }
        if let Err(error) = stop.check() {
            break Err(error);
        }
        if Instant::now() >= deadline {
            break Ok(Outcome::TimedOut);
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    if !matches!(outcome, Ok(Outcome::Succeeded | Outcome::Failed)) {
        // Only the tree this spawn created is targeted.
        tree.kill();
        let _ = tree.child_mut().wait();
    }
    outcome
}

/// The saved path, its relocation, or the first launchable candidate (see the module
/// documentation); the saved path when nothing is found; `None` without one.
fn select(
    saved: Option<&Path>,
    relocation: Option<CodexRelocation>,
    candidates: impl FnOnce() -> Result<Vec<PathBuf>, WorkbenchError>,
    launchable: impl Fn(&Path) -> bool,
) -> Result<Option<PathBuf>, WorkbenchError> {
    if let Some(saved) = saved {
        if relocation.is_none() || saved.exists() {
            return Ok(Some(saved.to_owned()));
        }
        if let Some(CodexRelocation::To(relocated)) = &relocation
            && launchable(relocated)
        {
            return Ok(Some(relocated.clone()));
        }
    }
    Ok(candidates()?
        .into_iter()
        .find(|candidate| launchable(candidate))
        .or_else(|| saved.map(Path::to_owned)))
}

/// The candidates of this process's environment and OS, in resolution order.
fn installed_candidates() -> Result<Vec<PathBuf>, WorkbenchError> {
    let locations = platform::codex_locations().map_err(|error| {
        unavailable(&format!(
            "The installed Codex app packages could not be listed: {error}"
        ))
    })?;
    Ok(candidates(
        std::env::var_os("CODEX_INSTALL_DIR").as_deref(),
        std::env::var_os("PATH").as_deref(),
        locations,
    ))
}

/// Every candidate path in resolution order, whether or not it exists. Relative
/// `CODEX_INSTALL_DIR` and `PATH` entries are ignored.
fn candidates(
    install_dir: Option<&OsStr>,
    path: Option<&OsStr>,
    locations: CodexLocations,
) -> Vec<PathBuf> {
    let program = format!("codex{}", std::env::consts::EXE_SUFFIX);
    let mut candidates: Vec<PathBuf> = install_dir
        .map(Path::new)
        .filter(|directory| directory.is_absolute())
        .map(|directory| directory.join(&program))
        .into_iter()
        .collect();
    candidates.extend(locations.official);
    candidates.extend(
        path.into_iter()
            .flat_map(std::env::split_paths)
            .filter(|directory| directory.is_absolute())
            .map(|directory| directory.join(&program)),
    );
    candidates.extend(locations.packages);
    for root in &locations.npm_module_roots {
        candidates.extend(npm_layout(root, &program));
    }
    candidates
}

/// The `optionalDependencies` of the `@openai/codex` npm package manifest.
#[derive(Deserialize)]
struct NpmManifest {
    #[serde(rename = "optionalDependencies", default)]
    optional_dependencies: BTreeMap<String, serde_json::Value>,
}

/// The native binaries the `@openai/codex` package under the npm `node_modules` directory
/// `module_root` names: each optional platform package, nested in the package or hoisted beside
/// it, at `vendor/<target triple>/bin/<program>`. A missing, unreadable, oversized or malformed
/// manifest is not a proven layout and yields no candidate. Launcher shims are never read.
fn npm_layout(module_root: &Path, program: &str) -> Vec<PathBuf> {
    let package = module_root.join("@openai").join("codex");
    let Some(manifest) = std::fs::File::open(package.join("package.json"))
        .and_then(|file| {
            let mut bytes = Vec::new();
            file.take(MANIFEST_LIMIT + 1).read_to_end(&mut bytes)?;
            Ok(bytes)
        })
        .ok()
        .filter(|bytes| bytes.len() as u64 <= MANIFEST_LIMIT)
        .and_then(|bytes| serde_json::from_slice::<NpmManifest>(&bytes).ok())
    else {
        return Vec::new();
    };
    manifest
        .optional_dependencies
        .keys()
        .filter_map(|alias| package_directory(alias))
        .map(|alias| {
            let nested = package.join("node_modules").join(&alias);
            let directory = if nested.join("package.json").is_file() {
                nested
            } else {
                module_root.join(&alias)
            };
            directory
                .join("vendor")
                .join(platform::NATIVE_TARGET_TRIPLE)
                .join("bin")
                .join(program)
        })
        .collect()
}

/// The relative directory of an npm package name (`name` or `@scope/name`); `None` for anything
/// else, so a manifest cannot name a path outside `node_modules`.
fn package_directory(name: &str) -> Option<PathBuf> {
    let segments: Vec<&str> = name.split('/').collect();
    let valid = |segment: &str| {
        !segment.is_empty()
            && !segment.starts_with('.')
            && segment
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "-._".contains(character))
    };
    match segments.as_slice() {
        [name] if valid(name) => Some(PathBuf::from(name)),
        [scope, name] if scope.strip_prefix('@').is_some_and(valid) && valid(name) => {
            Some(Path::new(scope).join(name))
        }
        _ => None,
    }
}

/// Whether `path` is a regular file the OS starts directly as a native program. A candidate whose
/// header cannot be read is skipped; a saved path is checked by [`verify_binary`] instead.
fn is_launchable(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|metadata| metadata.is_file())
        && matches!(platform::native_program_refusal(path), Ok(None))
}

#[cfg(test)]
#[path = "executable_tests.rs"]
mod tests;
