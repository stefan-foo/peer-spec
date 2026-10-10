//! Finds and checks the user's Claude Code installation (SPEC-010 REQ-063.2, REQ-064, REQ-069).
//!
//! **Order.** Without a shell, the first of these that the OS starts directly as a native program
//! wins: the saved path, the native installer's `~/.local/bin/claude`, the absolute `PATH`
//! entries, then fixed package-manager links (macOS Homebrew, Windows WinGet). The name is
//! `claude` plus the OS's executable suffix, so on Windows only `claude.exe`: launcher scripts
//! (`.cmd`, `.bat`, `.ps1`, npm's shims) are never run, as for Codex. A saved path is used as is
//! and reported as not installed when it is not a native program.
//!
//! **Checks.** `claude --version` gives the version, which must be at least
//! [`MINIMUM_VERSION`]; `claude auth status` gives the sign-in state. Only its `loggedIn` and
//! `authMethod` fields are decoded: its output also names the account, which is never stored,
//! logged or shown (REQ-064.1, REQ-068.3). Both run with the user's own environment and
//! configuration, without a shell, bounded by [`CHECK_TIMEOUT`] and the caller's stop.
//!
//! Not yet: caching the checks by binary identity (REQ-069.1); every turn checks again, which
//! costs about half a second.
//!
//! Dependency direction: uses `platform` (program checks, user folders, process trees); used by
//! the Claude Code turn and the workbench's status read.
use super::models::TESTED_VERSION;
use crate::agent::{ClaudeCodeSettings, ClaudeCodeState, ClaudeCodeStatus, unavailable};
use crate::platform;
use crate::{Cancellation, WorkbenchError};
use serde::Deserialize;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The oldest Claude Code this build runs: the version the invocation contract was tested with
/// (REQ-069.1). Older versions are refused until they are tested.
pub(in crate::agent) const MINIMUM_VERSION: &str = TESTED_VERSION;
/// How long `--version` or `auth status` may take.
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
/// Largest check output that is read.
const OUTPUT_LIMIT: u64 = 64 * 1024;
/// How long the output may stay open after the check exited (a descendant that inherited stdout
/// holds it), and again after the tree was ended.
const OUTPUT_GRACE: Duration = Duration::from_secs(2);

/// The executable for `settings`: the saved path, else the first launchable candidate of the
/// module documentation; `None` when nothing is found.
pub(in crate::agent) fn resolve(settings: &ClaudeCodeSettings) -> Option<PathBuf> {
    if let Some(saved) = &settings.executable_path {
        return Some(PathBuf::from(saved));
    }
    candidates(
        &platform::user_folders(),
        std::env::var_os("PATH").as_deref(),
    )
    .into_iter()
    .find(|candidate| is_launchable(candidate))
}

/// Every candidate path in resolution order, whether or not it exists. Relative `PATH` entries
/// are ignored.
fn candidates(folders: &platform::UserFolders, path: Option<&std::ffi::OsStr>) -> Vec<PathBuf> {
    let program = format!("claude{}", std::env::consts::EXE_SUFFIX);
    let mut candidates: Vec<PathBuf> = folders
        .home
        .iter()
        .map(|home| home.join(".local").join("bin").join(&program))
        .collect();
    candidates.extend(
        path.into_iter()
            .flat_map(std::env::split_paths)
            .filter(|directory| directory.is_absolute())
            .map(|directory| directory.join(&program)),
    );
    match platform::HOST_OS {
        platform::HostOs::Macos => candidates.extend(
            ["/opt/homebrew/bin", "/usr/local/bin"]
                .iter()
                .map(|directory| Path::new(directory).join(&program)),
        ),
        platform::HostOs::Windows => {
            candidates.extend(folders.local_app_data.iter().map(|local| {
                local
                    .join("Microsoft")
                    .join("WinGet")
                    .join("Links")
                    .join(&program)
            }))
        }
        platform::HostOs::Linux => {}
    }
    candidates
}

/// Whether `path` is a regular file the OS starts directly as a native program.
fn is_launchable(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|metadata| metadata.is_file())
        && matches!(platform::native_program_refusal(path), Ok(None))
}

/// What a status read reports for `settings`; nothing starts while Claude Code is turned off.
/// `cwd` is where the checks run.
pub(in crate::agent) fn status(
    settings: &ClaudeCodeSettings,
    cwd: &Path,
    cancellation: &Cancellation,
) -> Result<ClaudeCodeStatus, WorkbenchError> {
    if !settings.enabled {
        return Ok(ClaudeCodeStatus {
            executable_path: None,
            version: None,
            state: ClaudeCodeState::Disabled,
        });
    }
    let Some(executable) = resolve(settings).filter(|path| is_launchable(path)) else {
        return Ok(ClaudeCodeStatus {
            executable_path: settings.executable_path.clone(),
            version: None,
            state: ClaudeCodeState::NotInstalled,
        });
    };
    let (version, state) = match check(&executable, cwd, cancellation) {
        Ok(checked) => checked,
        Err(error @ WorkbenchError::Cancelled(_)) => return Err(error),
        Err(error) => (
            None,
            ClaudeCodeState::Unavailable {
                reason: error.to_string(),
            },
        ),
    };
    Ok(ClaudeCodeStatus {
        executable_path: Some(executable.to_string_lossy().into_owned()),
        version,
        state,
    })
}

/// The executable a turn starts, after every check passed, or the refusal that names why it
/// cannot (REQ-064.2, REQ-069.2).
pub(in crate::agent) fn require_ready(
    settings: &ClaudeCodeSettings,
    cwd: &Path,
    cancellation: &Cancellation,
) -> Result<PathBuf, WorkbenchError> {
    let status = status(settings, cwd, cancellation)?;
    match (status.state, status.executable_path) {
        (ClaudeCodeState::Ready, Some(executable)) => Ok(PathBuf::from(executable)),
        (state, _) => Err(refusal(&state)),
    }
}

/// The turn refusal for a state other than [`ClaudeCodeState::Ready`].
pub(in crate::agent) fn refusal(state: &ClaudeCodeState) -> WorkbenchError {
    unavailable(&match state {
        ClaudeCodeState::Disabled => {
            "Claude Code is turned off. Turn it on in Settings, or choose another model. No agent turn was started.".to_owned()
        }
        ClaudeCodeState::NotInstalled => {
            "Claude Code is not installed, or the saved path is not the native claude program. Install Claude Code, or choose its executable in Settings. No agent turn was started.".to_owned()
        }
        ClaudeCodeState::NotSignedIn => {
            "Claude Code is not signed in. Sign in through Claude Code itself (run claude and use /login), then try again. No agent turn was started.".to_owned()
        }
        ClaudeCodeState::TooOld { minimum } => format!(
            "This Claude Code is older than {minimum}, the oldest version Peer Spec supports. Update Claude Code, then try again. No agent turn was started."
        ),
        ClaudeCodeState::Unavailable { reason } => {
            format!("Claude Code could not be checked: {reason} No agent turn was started.")
        }
        ClaudeCodeState::Ready => "Claude Code is ready.".to_owned(),
    })
}

/// Runs the version and sign-in checks of `executable`.
fn check(
    executable: &Path,
    cwd: &Path,
    cancellation: &Cancellation,
) -> Result<(Option<String>, ClaudeCodeState), WorkbenchError> {
    let (succeeded, output) = run(executable, &["--version"], cwd, cancellation)?;
    let version = succeeded
        .then(|| parse_version(&output))
        .flatten()
        .ok_or_else(|| unavailable("claude --version did not report a version."))?;
    if !at_least(&version, MINIMUM_VERSION) {
        return Ok((
            Some(version),
            ClaudeCodeState::TooOld {
                minimum: MINIMUM_VERSION.into(),
            },
        ));
    }
    // `auth status` exits 1 when signed out and still reports its JSON.
    let (_, output) = run(executable, &["auth", "status"], cwd, cancellation)?;
    let state = match parse_sign_in(&output)? {
        true => ClaudeCodeState::Ready,
        false => ClaudeCodeState::NotSignedIn,
    };
    Ok((Some(version), state))
}

/// The version at the start of `claude --version` output (`2.1.293 (Claude Code)`).
fn parse_version(output: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(output).ok()?;
    let version = text.split_whitespace().next()?;
    version_parts(version).map(|_| version.to_owned())
}

/// `major.minor.patch` of `version`, ignoring a pre-release or build suffix.
fn version_parts(version: &str) -> Option<[u64; 3]> {
    let core = version.split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|part| part.parse::<u64>().ok());
    let parsed = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(parsed)
}

/// Whether `version` is at least `minimum`. An unparsable version is not.
pub(in crate::agent) fn at_least(version: &str, minimum: &str) -> bool {
    matches!((version_parts(version), version_parts(minimum)), (Some(v), Some(m)) if v >= m)
}

/// The two fields of `claude auth status` Peer Spec reads; every other field (the account) is
/// skipped by the decoder and never held.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SignIn {
    logged_in: bool,
    /// `none` when signed out; a report without it is refused.
    auth_method: String,
}

/// Whether the `auth status` report says signed in. A report that is not that JSON is an error.
fn parse_sign_in(output: &[u8]) -> Result<bool, WorkbenchError> {
    let report: SignIn = serde_json::from_slice(output)
        .map_err(|_| unavailable("claude auth status did not report a sign-in state."))?;
    Ok(report.logged_in && report.auth_method != "none")
}

/// Runs `executable arguments` in `cwd` without a shell and returns whether it succeeded and its
/// stdout (at most [`OUTPUT_LIMIT`]). Stderr is discarded. Bounded by [`CHECK_TIMEOUT`] and
/// `cancellation`; after the check exited, its output must end within [`OUTPUT_GRACE`], else the
/// process tree (a descendant still holding stdout) is ended and the output awaited once more.
fn run(
    executable: &Path,
    arguments: &[&str],
    cwd: &Path,
    cancellation: &Cancellation,
) -> Result<(bool, Vec<u8>), WorkbenchError> {
    cancellation.check()?;
    let mut command = Command::new(executable);
    command
        .args(arguments)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    super::invocation::opt_out(&mut command);
    let mut tree = platform::ProcessTree::spawn(&mut command)
        .map_err(|_| unavailable("Claude Code could not be started."))?;
    let stdout = tree
        .child_mut()
        .stdout
        .take()
        .ok_or_else(|| unavailable("Claude Code output is unavailable."))?;
    // The reader is never joined: a descendant that inherited stdout may keep it open after the
    // check exited, so its output is awaited only for a bounded time (see below).
    let (sender, output) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("peer-claude-check".into())
        .spawn(move || {
            let mut bytes = Vec::new();
            let _ = stdout.take(OUTPUT_LIMIT).read_to_end(&mut bytes);
            // The receiver is gone when the check gave up waiting.
            let _ = sender.send(bytes);
        })?;
    let deadline = Instant::now() + CHECK_TIMEOUT;
    let outcome = loop {
        match tree.child_mut().try_wait() {
            Ok(Some(status)) => break Ok(status.success()),
            Ok(None) => {}
            Err(error) => break Err(error.into()),
        }
        if let Err(error) = cancellation.check() {
            break Err(error);
        }
        if Instant::now() >= deadline {
            break Err(unavailable(&format!(
                "Claude Code did not answer within {} seconds.",
                CHECK_TIMEOUT.as_secs()
            )));
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    if outcome.is_err() {
        // Only the tree this spawn created is targeted.
        tree.kill();
        let _ = tree.child_mut().wait();
    }
    let succeeded = outcome?;
    let output = match output.recv_timeout(OUTPUT_GRACE) {
        Ok(output) => output,
        Err(_) => {
            // A descendant still holds stdout: end the tree, which closes it.
            tree.kill();
            output.recv_timeout(OUTPUT_GRACE).map_err(|_| {
                unavailable("Claude Code output did not end after the check finished.")
            })?
        }
    };
    Ok((succeeded, output))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_numerically_and_unparsable_ones_are_refused() {
        assert_eq!(
            parse_version(b"2.1.293 (Claude Code)\n").as_deref(),
            Some("2.1.293")
        );
        assert_eq!(parse_version(b"Claude Code\n"), None);
        assert!(at_least("2.1.293", "2.1.293"));
        assert!(at_least("2.10.0", "2.9.400"));
        assert!(!at_least("2.1.292", "2.1.293"));
        assert!(!at_least("two", "2.1.293"));
    }

    /// REQ-064.1: only the sign-in state and method are decoded; the account fields of the real
    /// report are skipped.
    #[test]
    fn sign_in_reads_only_state_and_method() {
        let report = br#"{"loggedIn":true,"authMethod":"claude.ai","email":"someone@example.com","orgId":"x"}"#;
        assert!(parse_sign_in(report).unwrap());
        assert!(!parse_sign_in(br#"{"loggedIn":false,"authMethod":"none"}"#).unwrap());
        assert!(parse_sign_in(b"not json").is_err());
    }

    /// A descendant that inherited stdout and outlives the check cannot hold the detection: the
    /// output is read once the tree is ended.
    #[test]
    fn a_descendant_holding_stdout_cannot_hang_the_check() {
        let folder = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-claude-check-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let executable = crate::test_support::fake_provider::install_claude(
            &folder,
            &serde_json::json!({"hold_output_seconds": 60}),
        );
        let started = Instant::now();
        let (succeeded, output) =
            run(&executable, &["--version"], &folder, &Cancellation::new()).unwrap();
        assert!(started.elapsed() < Duration::from_secs(20));
        assert!(succeeded);
        assert_eq!(parse_version(&output).as_deref(), Some("2.1.293"));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn candidates_never_name_launcher_scripts() {
        let folders = platform::UserFolders {
            home: Some(std::env::temp_dir().join("home")),
            roaming_app_data: None,
            local_app_data: Some(std::env::temp_dir().join("local")),
        };
        let path = std::env::join_paths([std::env::temp_dir().join("bin")]).unwrap();
        let candidates = candidates(&folders, Some(&path));
        assert!(candidates.len() >= 2);
        for candidate in candidates {
            let name = candidate
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            assert_eq!(name, format!("claude{}", std::env::consts::EXE_SUFFIX));
        }
    }
}
