//! Bounded local Git subprocesses; commands use argument arrays and never a shell.
use crate::{Cancellation, WorkbenchError};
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
        return Err(command_error(stderr));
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
    Err(command_error(stderr))
}

fn decode(bytes: Vec<u8>) -> Result<String, WorkbenchError> {
    let mut value = String::from_utf8(bytes)
        .map_err(|_| WorkbenchError::InvalidEncoding("Git returned invalid UTF-8.".into()))?;
    if value.ends_with('\n') {
        value.pop();
    }
    Ok(value)
}

fn command_error(stderr: Vec<u8>) -> WorkbenchError {
    let detail = String::from_utf8_lossy(&stderr);
    WorkbenchError::Conflict(format!("Git refused the operation. {}", detail.trim()))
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
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0");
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
        if cancellation.check().is_err() || start.elapsed() >= TIME_LIMIT {
            drop(child);
            let _ = out.join();
            let _ = err.join();
            return Err(if mutation {
                WorkbenchError::RecoveryRequired("Git checkout was interrupted. Refresh and inspect the current branch and worktrees before retrying.".into())
            } else {
                WorkbenchError::Unavailable(
                    "Git inspection was cancelled or exceeded 30 seconds.".into(),
                )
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
