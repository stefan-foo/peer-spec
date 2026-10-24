//! The bounded one-shot command of an installation check (`<provider> --version`, `claude auth
//! status`), shared by the providers' status reads.
//!
//! Dependency direction: uses `platform` (process trees); used by `claude::executable` and
//! `codex::executable`.
use crate::agent::unavailable;
use crate::platform;
use crate::{Cancellation, WorkbenchError};
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long one check command may take.
const TIMEOUT: Duration = Duration::from_secs(30);
/// Largest check output that is read.
const OUTPUT_LIMIT: u64 = 64 * 1024;
/// How long the output may stay open after the command exited (a descendant that inherited
/// stdout holds it), and again after the tree was ended.
const OUTPUT_GRACE: Duration = Duration::from_secs(2);

/// Runs `executable arguments` in `cwd` without a shell and returns whether it succeeded and its
/// stdout (at most [`OUTPUT_LIMIT`]). Stderr is discarded. `provider` names the program in
/// failures; `configure` adjusts the command (the user's own environment is otherwise kept).
/// Bounded by [`TIMEOUT`] and `cancellation`; a command that overruns either is killed with its
/// process tree. After the command exited, its output must end within [`OUTPUT_GRACE`], else the
/// tree (a descendant still holding stdout) is ended and the output awaited once more.
pub(super) fn run(
    provider: &str,
    executable: &Path,
    arguments: &[&str],
    cwd: &Path,
    cancellation: &Cancellation,
    configure: impl FnOnce(&mut Command),
) -> Result<(bool, Vec<u8>), WorkbenchError> {
    cancellation.check()?;
    let mut command = Command::new(executable);
    command
        .args(arguments)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    configure(&mut command);
    let mut tree = platform::ProcessTree::spawn(&mut command)
        .map_err(|_| unavailable(&format!("{provider} could not be started.")))?;
    let stdout = tree
        .child_mut()
        .stdout
        .take()
        .ok_or_else(|| unavailable(&format!("{provider} output is unavailable.")))?;
    // The reader is never joined: a descendant that inherited stdout may keep it open after the
    // command exited, so its output is awaited only for a bounded time (see below).
    let (sender, output) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("peer-provider-check".into())
        .spawn(move || {
            let mut bytes = Vec::new();
            let _ = stdout.take(OUTPUT_LIMIT).read_to_end(&mut bytes);
            // The receiver is gone when the check gave up waiting.
            let _ = sender.send(bytes);
        })?;
    let deadline = Instant::now() + TIMEOUT;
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
                "{provider} did not answer within {} seconds.",
                TIMEOUT.as_secs()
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
                unavailable(&format!(
                    "{provider} output did not end after the check finished."
                ))
            })?
        }
    };
    Ok((succeeded, output))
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
