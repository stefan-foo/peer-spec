//! The bounded one-shot command of an installation check (`<provider> --version`, `claude auth
//! status`), shared by the providers' status reads.
//!
//! Dependency direction: uses `bounded_process` (the generic one-shot runner); used by
//! `claude::executable` and `codex::executable`.
use crate::agent::unavailable;
use crate::bounded_process::{self, Failure, Limits, Overflow};
use crate::{Cancellation, WorkbenchError};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

/// How long one check command may take.
const TIMEOUT: Duration = Duration::from_secs(30);
/// Largest check output retained for parsing.
const OUTPUT_LIMIT: u64 = 64 * 1024;

/// Runs `executable arguments` in `cwd` without a shell and returns whether it succeeded and its
/// stdout (at most [`OUTPUT_LIMIT`]). Stderr is discarded. `provider` names the program in
/// failures; `configure` adjusts the command (the user's own environment is otherwise kept).
/// Bounded by [`TIMEOUT`] and `cancellation` through [`bounded_process::run`]: a command that
/// overruns either is killed with its process tree, and a descendant that keeps stdout open after
/// the command exited is ended too.
pub(super) fn run(
    provider: &str,
    executable: &Path,
    arguments: &[&str],
    cwd: &Path,
    cancellation: &Cancellation,
    configure: impl FnOnce(&mut Command),
) -> Result<(bool, Vec<u8>), WorkbenchError> {
    let mut command = Command::new(executable);
    command.args(arguments).current_dir(cwd);
    configure(&mut command);
    let limits = Limits {
        stdout: OUTPUT_LIMIT,
        overflow: Overflow::Truncate,
        stderr: None,
        timeout: TIMEOUT,
    };
    match bounded_process::run(&mut command, None, &limits, cancellation) {
        Ok(finished) => Ok((finished.success, finished.stdout)),
        Err(Failure::NotStarted(_)) => {
            Err(unavailable(&format!("{provider} could not be started.")))
        }
        Err(Failure::PipeUnavailable) => {
            Err(unavailable(&format!("{provider} output is unavailable.")))
        }
        Err(Failure::TimedOut(timeout)) => Err(unavailable(&format!(
            "{provider} did not answer within {} seconds.",
            timeout.as_secs()
        ))),
        Err(Failure::OutputDidNotEnd) => Err(unavailable(&format!(
            "{provider} output did not end after the check finished."
        ))),
        // A check writes no request and truncates its output, so neither failure occurs.
        Err(Failure::RequestNotRead(_) | Failure::OutputOverLimit) => {
            Err(unavailable(&format!("{provider} output is unavailable.")))
        }
        Err(Failure::Fault(error)) => Err(error),
    }
}

/// The version at the start of a `--version` report: its first word that is `major.minor.patch`
/// (an optional pre-release or build suffix kept). `claude` reports `2.1.293 (Claude Code)` and
/// `codex` reports `codex-cli 0.130.0`.
pub(super) fn parse_version(output: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(output).ok()?;
    // OpenCode 2 reports `opencode v2.1.4`.
    text.split_whitespace()
        .map(|word| word.strip_prefix('v').unwrap_or(word))
        .find(|word| version_parts(word).is_some())
        .map(str::to_owned)
}

/// `major.minor.patch` of `version`, ignoring a pre-release or build suffix.
pub(super) fn version_parts(version: &str) -> Option<[u64; 3]> {
    let core = version.split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|part| part.parse::<u64>().ok());
    let parsed = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verbose_version_check_finishes_and_keeps_only_the_output_prefix() {
        let folder = std::env::temp_dir().join(format!("peer-version-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&folder).unwrap();
        let report = format!("provider 1.2.3 {}", "x".repeat(2 * 1024 * 1024));
        let executable = crate::test_support::fake_provider::install(
            &folder,
            "provider",
            &serde_json::json!({ "version": report }),
        );
        let result = run(
            "provider",
            &executable,
            &["--version"],
            &folder,
            &Cancellation::new(),
            |_| {},
        );
        std::fs::remove_dir_all(folder).unwrap();
        let (success, bytes) = result.unwrap();
        assert!(success);
        assert_eq!(bytes.len() as u64, OUTPUT_LIMIT);
        assert_eq!(parse_version(&bytes).as_deref(), Some("1.2.3"));
    }

    #[test]
    fn versions_are_read_from_either_provider_report() {
        assert_eq!(
            parse_version(b"2.1.293 (Claude Code)\n").as_deref(),
            Some("2.1.293")
        );
        assert_eq!(
            parse_version(b"codex-cli 0.130.0\n").as_deref(),
            Some("0.130.0")
        );
        assert_eq!(
            parse_version(b"opencode v2.1.4\n").as_deref(),
            Some("2.1.4")
        );
        assert_eq!(parse_version(b"Claude Code\n"), None);
    }
}
