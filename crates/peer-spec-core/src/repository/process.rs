//! Bounded local Git subprocesses; commands use argument arrays and never a shell.
//! This module owns the classification of Git failures ([`GitFailureKind`]) from exit status
//! and diagnostics, because it is the only place that runs Git.
use crate::{Cancellation, GitFailureKind, WorkbenchError};
use std::{
    io::Read,
    os::unix::process::CommandExt,
    path::Path,
    process::{Child, Command, ExitStatus, Stdio},
    time::{Duration, Instant},
};

const OUTPUT_LIMIT: u64 = 4 * 1024 * 1024;
const TIME_LIMIT: Duration = Duration::from_secs(30);

/// Owns the process group until output is collected. Drop terminates surviving children and reaps Git.
struct GitChild(Child);
impl Drop for GitChild {
    fn drop(&mut self) {
        // SAFETY: Command creates a new process group with this child's PID. Negative PID targets
        // only that group; no descriptor ownership is transferred. wait reaps our direct child.
        unsafe {
            libc::kill(-(self.0.id() as i32), libc::SIGKILL);
        }
        let _ = self.0.wait();
    }
}

pub(super) fn run(
    root: &Path,
    args: &[String],
    cancellation: &Cancellation,
    mutation: bool,
) -> Result<Vec<u8>, WorkbenchError> {
    let (status, stdout, stderr) = execute(root, args, cancellation, mutation)?;
    if !status.success() {
        return Err(command_error(status, stderr));
    }
    Ok(stdout)
}

pub(super) fn text(
    root: &Path,
    args: &[&str],
    cancellation: &Cancellation,
) -> Result<String, WorkbenchError> {
    let output = run(
        root,
        &args.iter().map(|s| (*s).into()).collect::<Vec<_>>(),
        cancellation,
        false,
    )?;
    decode(output)
}

pub(super) fn optional_text(
    root: &Path,
    args: &[&str],
    cancellation: &Cancellation,
) -> Result<Option<String>, WorkbenchError> {
    let (status, stdout, stderr) = execute(
        root,
        &args.iter().map(|s| (*s).into()).collect::<Vec<_>>(),
        cancellation,
        false,
    )?;
    if status.success() {
        return Ok(Some(decode(stdout)?));
    }
    if status.code() == Some(1) && stderr.is_empty() {
        return Ok(None);
    }
    Err(command_error(status, stderr))
}

fn decode(bytes: Vec<u8>) -> Result<String, WorkbenchError> {
    let mut value = String::from_utf8(bytes)
        .map_err(|_| WorkbenchError::InvalidEncoding("Git returned invalid UTF-8.".into()))?;
    if value.ends_with('\n') {
        value.pop();
    }
    Ok(value)
}

fn command_error(status: ExitStatus, stderr: Vec<u8>) -> WorkbenchError {
    let detail = String::from_utf8_lossy(&stderr).trim().to_owned();
    WorkbenchError::GitFailed {
        kind: classify(status.code().is_none(), &detail),
        detail,
    }
}

/// Classifies a failed Git command. `signalled` means Git ended on a signal rather than an exit
/// code. Diagnostics are matched case-insensitively against Git's and its transports' stable
/// English messages; authentication is checked before network because an SSH authentication
/// failure also reports that the remote could not be read. Unknown diagnostics stay
/// [`GitFailureKind::Other`] rather than being guessed.
pub(super) fn classify(signalled: bool, diagnostics: &str) -> GitFailureKind {
    const AUTHENTICATION: &[&str] = &[
        "authentication failed",
        "permission denied (publickey",
        "permission denied, please try again",
        "could not read username",
        "could not read password",
        "terminal prompts disabled",
        "invalid username or password",
        "returned error: 401",
        "returned error: 403",
        "host key verification failed",
    ];
    const NETWORK: &[&str] = &[
        "could not resolve host",
        "could not resolve hostname",
        "unable to access 'http",
        "failed to connect",
        "couldn't connect",
        "unable to connect",
        "connection refused",
        "connection timed out",
        "connection reset",
        "operation timed out",
        "network is unreachable",
        "no route to host",
        "the remote end hung up unexpectedly",
    ];
    const CONFLICT: &[&str] = &[
        "would be overwritten",
        "conflict",
        "already exists",
        "already checked out",
        "is already used by worktree",
        "contains modified or untracked files",
        "uncommitted changes",
        "local changes",
        "needs merge",
        "non-fast-forward",
        "rejected",
        "not possible to fast-forward",
        "cannot lock ref",
        "another git process seems to be running",
        "index.lock",
    ];
    if signalled {
        return GitFailureKind::Interrupted;
    }
    let text = diagnostics.to_lowercase();
    let matches = |patterns: &[&str]| patterns.iter().any(|pattern| text.contains(pattern));
    if matches(AUTHENTICATION) {
        GitFailureKind::Authentication
    } else if matches(NETWORK) {
        GitFailureKind::Network
    } else if matches(CONFLICT) {
        GitFailureKind::Conflict
    } else {
        GitFailureKind::Other
    }
}

fn execute(
    root: &Path,
    args: &[String],
    cancellation: &Cancellation,
    mutation: bool,
) -> Result<(ExitStatus, Vec<u8>, Vec<u8>), WorkbenchError> {
    cancellation.check()?;
    let mut command = Command::new("/usr/bin/git");
    command
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
        ])
        .arg("-C")
        .arg(root)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    // Ambient Git overrides must not redirect a command away from the verified repository.
    for (key, _) in std::env::vars_os() {
        if key.as_encoded_bytes().starts_with(b"GIT_") {
            command.env_remove(key);
        }
    }
    // Failure classification reads Git's diagnostics, which must not be localized.
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("LC_ALL", "C");
    let mut child = GitChild(
        command
            .spawn()
            .map_err(|e| WorkbenchError::Unavailable(format!("Could not start local Git. {e}")))?,
    );
    let stdout = child
        .0
        .stdout
        .take()
        .ok_or_else(|| WorkbenchError::Unavailable("Git stdout is unavailable.".into()))?;
    let stderr = child
        .0
        .stderr
        .take()
        .ok_or_else(|| WorkbenchError::Unavailable("Git stderr is unavailable.".into()))?;
    let read = |pipe: Box<dyn Read + Send>| {
        let mut bytes = Vec::new();
        pipe.take(OUTPUT_LIMIT + 1)
            .read_to_end(&mut bytes)
            .map(|_| bytes)
    };
    let out = std::thread::spawn(move || read(Box::new(stdout)));
    let err = std::thread::spawn(move || read(Box::new(stderr)));
    let start = Instant::now();
    let status = loop {
        let cancelled = cancellation.check().is_err();
        if cancelled || start.elapsed() >= TIME_LIMIT {
            drop(child);
            let _ = out.join();
            let _ = err.join();
            // A stopped mutation may have changed the checkout or refs partway, so it is reported
            // as interrupted, never as a clean cancellation.
            return Err(if mutation {
                WorkbenchError::GitFailed {
                    kind: GitFailureKind::Interrupted,
                    detail: "Git was stopped before it finished. Refresh and inspect the current branch and worktrees before retrying.".into(),
                }
            } else if cancelled {
                Cancellation::cancelled()
            } else {
                WorkbenchError::GitFailed {
                    kind: GitFailureKind::Interrupted,
                    detail: "Git inspection exceeded 30 seconds.".into(),
                }
            });
        }
        if let Some(status) = child.0.try_wait()? {
            break status;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    drop(child);
    let stdout = out
        .join()
        .map_err(|_| WorkbenchError::Unavailable("Could not collect Git output.".into()))??;
    let stderr = err
        .join()
        .map_err(|_| WorkbenchError::Unavailable("Could not collect Git diagnostics.".into()))??;
    if stdout.len() as u64 > OUTPUT_LIMIT || stderr.len() as u64 > OUTPUT_LIMIT {
        return Err(WorkbenchError::Limit(
            "Git output exceeded 4 MiB. Narrow the repository before retrying.".into(),
        ));
    }
    Ok((status, stdout, stderr))
}
