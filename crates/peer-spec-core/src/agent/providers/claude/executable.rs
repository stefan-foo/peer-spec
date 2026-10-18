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
//! [`MINIMUM_VERSION`]; `claude auth status` gives the sign-in state and method (SPEC-021 D3).
//! Only its `loggedIn`, `authMethod`, `apiProvider` and `subscriptionType` fields are decoded: its
//! output also names the account, which is never decoded, stored, logged or shown (REQ-064.1,
//! REQ-068.3). Both run with the user's own environment and
//! configuration, without a shell, bounded by the shared check command and the caller's stop.
//!
//! Not yet: caching the checks by binary identity (REQ-069.1); every turn checks again, which
//! costs about half a second.
//!
//! Dependency direction: uses `platform` (program checks, user folders, process trees); used by
//! the Claude Code turn and the workbench's status read.
use super::super::check;
use super::models::TESTED_VERSION;
use crate::agent::{
    ClaudeCodeSettings, InstallState, ProviderKind, ProviderStatus, SignInMethod, SignInState,
    unavailable,
};
use crate::platform;
use crate::{Cancellation, WorkbenchError};
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// The oldest Claude Code this build runs: the version the invocation contract was tested with
/// (REQ-069.1). Older versions are refused until they are tested.
pub(in crate::agent) const MINIMUM_VERSION: &str = TESTED_VERSION;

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
) -> Result<ProviderStatus, WorkbenchError> {
    let provider = ProviderKind::ClaudeCode;
    if !settings.enabled {
        return Ok(ProviderStatus::disabled(provider));
    }
    let Some(executable) = resolve(settings).filter(|path| is_launchable(path)) else {
        return Ok(ProviderStatus::new(
            provider,
            true,
            settings.executable_path.clone(),
            None,
            InstallState::NotInstalled,
            not_read("no claude program was found"),
        ));
    };
    let (version, state, sign_in) = match check(&executable, cwd, cancellation) {
        Ok(checked) => checked,
        Err(error @ WorkbenchError::Cancelled(_)) => return Err(error),
        Err(error) => (
            None,
            InstallState::Unavailable {
                reason: error.to_string(),
            },
            not_read("the program could not be checked"),
        ),
    };
    Ok(ProviderStatus::new(
        provider,
        true,
        Some(executable.to_string_lossy().into_owned()),
        version,
        state,
        sign_in,
    ))
}

/// The unknown sign-in of a status whose sign-in was not read, because `why`.
fn not_read(why: &str) -> SignInState {
    SignInState::Unknown {
        reason: format!("Claude Code's sign-in was not read: {why}."),
    }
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
        (InstallState::Ready, Some(executable)) => Ok(PathBuf::from(executable)),
        (state, _) => Err(refusal(&state)),
    }
}

/// The turn refusal for a state other than [`InstallState::Ready`].
pub(in crate::agent) fn refusal(state: &InstallState) -> WorkbenchError {
    unavailable(&match state {
        InstallState::Disabled => {
            "Claude Code is turned off. Turn it on in Settings, or choose another model. No agent turn was started.".to_owned()
        }
        InstallState::NotInstalled => {
            "Claude Code is not installed, or the saved path is not the native claude program. Install Claude Code, or choose its executable in Settings. No agent turn was started.".to_owned()
        }
        InstallState::NotSignedIn => {
            "Claude Code is not signed in. Sign in through Claude Code itself (run claude auth login in a terminal), then try again. No agent turn was started.".to_owned()
        }
        InstallState::TooOld { minimum } => format!(
            "This Claude Code is older than {minimum}, the oldest version Peer Spec supports. Update Claude Code, then try again. No agent turn was started."
        ),
        InstallState::Unavailable { reason } => {
            format!("Claude Code could not be checked: {reason} No agent turn was started.")
        }
        InstallState::Ready => "Claude Code is ready.".to_owned(),
    })
}

/// Runs the version and sign-in checks of `executable`: its version, readiness and sign-in.
fn check(
    executable: &Path,
    cwd: &Path,
    cancellation: &Cancellation,
) -> Result<(Option<String>, InstallState, SignInState), WorkbenchError> {
    let (succeeded, output) = run(executable, &["--version"], cwd, cancellation)?;
    let version = succeeded
        .then(|| check::parse_version(&output))
        .flatten()
        .ok_or_else(|| unavailable("claude --version did not report a version."))?;
    if !at_least(&version, MINIMUM_VERSION) {
        return Ok((
            Some(version),
            InstallState::TooOld {
                minimum: MINIMUM_VERSION.into(),
            },
            not_read("this version is older than Peer Spec supports"),
        ));
    }
    // `auth status` exits 1 when signed out and still reports its JSON.
    let (_, output) = run(executable, &["auth", "status"], cwd, cancellation)?;
    let sign_in = parse_sign_in(&output)?;
    let state = match sign_in {
        SignInState::NotSignedIn => InstallState::NotSignedIn,
        _ => InstallState::Ready,
    };
    Ok((Some(version), state, sign_in))
}

/// `claude arguments` through the shared bounded check command, with Claude Code's telemetry
/// opt-outs.
fn run(
    executable: &Path,
    arguments: &[&str],
    cwd: &Path,
    cancellation: &Cancellation,
) -> Result<(bool, Vec<u8>), WorkbenchError> {
    check::run(
        "Claude Code",
        executable,
        arguments,
        cwd,
        cancellation,
        super::invocation::opt_out,
    )
}

/// Whether `version` is at least `minimum`. An unparsable version is not.
pub(in crate::agent) fn at_least(version: &str, minimum: &str) -> bool {
    matches!((check::version_parts(version), check::version_parts(minimum)), (Some(v), Some(m)) if v >= m)
}

/// The fields of `claude auth status` Peer Spec reads; every other field (the account's e-mail,
/// organisation and folders) is skipped by the decoder and never held.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SignIn {
    logged_in: bool,
    /// `none` when signed out; a report without it is refused.
    auth_method: String,
    /// The model platform (`firstParty`, `bedrock`, `vertex`, `foundry`, ...).
    #[serde(default)]
    api_provider: Option<String>,
    /// The plan of a Claude subscription (`pro`, `max`), when the program names it.
    #[serde(default)]
    subscription_type: Option<String>,
}

/// The sign-in an `auth status` report states, as Claude Code 2.1.296 names its methods:
/// `claude.ai` and `oauth_token` (a `claude setup-token` subscription token) are a subscription,
/// `api_key` and `api_key_helper` an API key (REQ-135.4), `third_party` the cloud platform of
/// `apiProvider`; any other method is shown verbatim. A report that is not that JSON is an error.
fn parse_sign_in(output: &[u8]) -> Result<SignInState, WorkbenchError> {
    let report: SignIn = serde_json::from_slice(output)
        .map_err(|_| unavailable("claude auth status did not report a sign-in state."))?;
    if !report.logged_in || report.auth_method == "none" {
        return Ok(SignInState::NotSignedIn);
    }
    let method = match report.auth_method.as_str() {
        "claude.ai" | "oauth_token" => SignInMethod::Subscription {
            plan: report.subscription_type.filter(|plan| !plan.is_empty()),
        },
        "api_key" | "api_key_helper" => SignInMethod::ApiKey,
        "third_party" => SignInMethod::CloudProvider {
            name: cloud_platform(report.api_provider.as_deref()),
        },
        other => SignInMethod::Other {
            label: other.to_owned(),
        },
    };
    Ok(SignInState::SignedIn {
        method,
        account: None,
    })
}

/// The name of the cloud platform Claude Code reports as `apiProvider`; an unknown one verbatim.
fn cloud_platform(api_provider: Option<&str>) -> String {
    match api_provider {
        Some("bedrock") => "Amazon Bedrock".into(),
        Some("vertex") => "Google Vertex AI".into(),
        Some("foundry") => "Microsoft Foundry".into(),
        Some(other) if !other.is_empty() => other.into(),
        _ => "Cloud provider".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_numerically_and_unparsable_ones_are_refused() {
        assert_eq!(
            check::parse_version(b"2.1.293 (Claude Code)\n").as_deref(),
            Some("2.1.293")
        );
        assert_eq!(check::parse_version(b"Claude Code\n"), None);
        assert!(at_least("2.1.293", "2.1.293"));
        assert!(at_least("2.10.0", "2.9.400"));
        assert!(!at_least("2.1.292", "2.1.293"));
        assert!(!at_least("two", "2.1.293"));
    }

    /// REQ-064.1, SPEC-021 D3: only the sign-in state and method are decoded (the account
    /// fields of the real report are skipped), each method maps to its kind, an unknown method is
    /// shown verbatim and an API key is never shown as a subscription (REQ-135.4).
    #[test]
    fn sign_in_reads_only_state_and_method() {
        let subscription = br#"{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty","email":"someone@example.com","orgId":"x","orgName":"y","subscriptionType":"max"}"#;
        let signed_in = |method| SignInState::SignedIn {
            method,
            account: None,
        };
        assert_eq!(
            parse_sign_in(subscription).unwrap(),
            signed_in(SignInMethod::Subscription {
                plan: Some("max".into())
            })
        );
        assert!(!format!("{:?}", parse_sign_in(subscription).unwrap()).contains("example.com"));
        for (method, expected) in [
            (
                r#""oauth_token""#,
                SignInMethod::Subscription { plan: None },
            ),
            (
                r#""api_key","apiKeySource":"ANTHROPIC_API_KEY""#,
                SignInMethod::ApiKey,
            ),
            (r#""api_key_helper""#, SignInMethod::ApiKey),
            (
                r#""third_party","apiProvider":"bedrock""#,
                SignInMethod::CloudProvider {
                    name: "Amazon Bedrock".into(),
                },
            ),
            (
                r#""third_party","apiProvider":"gateway""#,
                SignInMethod::CloudProvider {
                    name: "gateway".into(),
                },
            ),
            (
                r#""future_method""#,
                SignInMethod::Other {
                    label: "future_method".into(),
                },
            ),
        ] {
            let report = format!(r#"{{"loggedIn":true,"authMethod":{method}}}"#);
            assert_eq!(
                parse_sign_in(report.as_bytes()).unwrap(),
                signed_in(expected),
                "{method}"
            );
        }
        assert_eq!(
            parse_sign_in(br#"{"loggedIn":false,"authMethod":"none"}"#).unwrap(),
            SignInState::NotSignedIn
        );
        assert_eq!(
            parse_sign_in(br#"{"loggedIn":true,"authMethod":"none"}"#).unwrap(),
            SignInState::NotSignedIn
        );
        assert!(parse_sign_in(b"not json").is_err());
        assert!(parse_sign_in(br#"{"loggedIn":true}"#).is_err());
    }

    /// A descendant that inherited stdout and outlives the check cannot hold the detection: the
    /// output is read once the tree is ended.
    #[test]
    fn a_descendant_holding_stdout_cannot_hang_the_check() {
        use std::time::{Duration, Instant};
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
        assert_eq!(check::parse_version(&output).as_deref(), Some("2.1.296"));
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
