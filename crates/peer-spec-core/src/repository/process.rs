//! Bounded local Git subprocesses; commands use argument arrays and never a shell.
//! This module resolves and version-checks the Git program, runs every command under the
//! options and environment that [`policy`] builds, and owns the classification of Git failures
//! ([`GitFailureKind`]) from exit status and diagnostics, because it is the only place that
//! runs Git.
use super::policy::{self, GitAccess, Invocation};
use crate::{Cancellation, GitFailureKind, WorkbenchError, platform};
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    sync::OnceLock,
    time::{Duration, Instant},
};

const OUTPUT_LIMIT: u64 = 4 * 1024 * 1024;
const TIME_LIMIT: Duration = Duration::from_secs(30);
/// The empty folder under the data directory that every invocation names as `core.hooksPath`.
const HOOKS_DIRECTORY: &str = "empty-git-hooks";

/// The resolved Git program, kept once its version was accepted. A missing or too old Git is
/// not cached, so installing or updating Git takes effect without a restart.
static PROGRAM: OnceLock<PathBuf> = OnceLock::new();

/// Owns Git's process tree until output is collected. Drop terminates surviving children and reaps Git.
struct GitChild(platform::ProcessTree);
impl Drop for GitChild {
    fn drop(&mut self) {
        // Only the tree this spawn created is terminated; wait reaps our direct child.
        self.0.kill();
        let _ = self.0.child_mut().wait();
    }
}

/// Local Git as Peer Spec runs it: the resolved, version-checked program and the empty
/// app-owned hooks folder. Holds no process; each operation opens one.
pub(super) struct Git {
    program: PathBuf,
    hooks: PathBuf,
}

impl Git {
    /// Resolves Git (once per process, at least [`policy::MINIMUM_VERSION`]) and prepares the
    /// empty hooks folder under `data_directory`.
    ///
    /// Errors: `Unavailable` when Git is missing or too old (the message names the minimum), or
    /// when the hooks folder is not an empty folder.
    pub(super) fn open(data_directory: &Path) -> Result<Self, WorkbenchError> {
        Ok(Self {
            program: program()?,
            hooks: empty_hooks(data_directory)?,
        })
    }

    /// Binds Git to one repository root for `access`. Reads the repository's own drivers and,
    /// for inspection, its configured protocols once, so later commands carry their resets.
    pub(super) fn at<'a>(
        &'a self,
        root: &'a Path,
        access: GitAccess,
        cancellation: &Cancellation,
    ) -> Result<RepositoryGit<'a>, WorkbenchError> {
        let drivers = policy::repository_drivers(&self.read_config(
            root,
            policy::DRIVER_QUERY,
            cancellation,
        )?)?;
        let protocols = match access {
            GitAccess::Inspection => policy::configured_protocols(&self.read_config(
                root,
                policy::PROTOCOL_QUERY,
                cancellation,
            )?)?,
            GitAccess::UserCommand => Vec::new(),
        };
        Ok(RepositoryGit {
            git: self,
            root,
            access,
            invocation: Invocation::new(access, &self.hooks, &drivers, &protocols),
        })
    }

    /// Runs a `git config --get-regexp` listing; no matching key is an empty listing. The read
    /// itself runs no driver and makes no connection.
    fn read_config(
        &self,
        root: &Path,
        query: &[&str],
        cancellation: &Cancellation,
    ) -> Result<Vec<u8>, WorkbenchError> {
        let mut command = command(
            &self.program,
            Some(root),
            &Invocation::base(&self.hooks),
            GitAccess::Inspection,
            &owned(query),
        );
        let (status, stdout, stderr) = execute(&mut command, cancellation, GitAccess::Inspection)?;
        if status.success() || (status.code() == Some(1) && stdout.is_empty() && stderr.is_empty())
        {
            return Ok(stdout);
        }
        Err(command_error(status, stderr))
    }
}

/// Git bound to one repository root and access, carrying that repository's policy.
pub(super) struct RepositoryGit<'a> {
    git: &'a Git,
    root: &'a Path,
    access: GitAccess,
    invocation: Invocation,
}

impl RepositoryGit<'_> {
    /// Runs one command and returns its output, or a classified failure. Cancelling or timing
    /// out a user command reports it as interrupted, because it may have changed files or refs.
    pub(super) fn run(
        &self,
        args: &[String],
        cancellation: &Cancellation,
    ) -> Result<Vec<u8>, WorkbenchError> {
        let (status, stdout, stderr) = self.execute(args, cancellation)?;
        if !status.success() {
            return Err(command_error(status, stderr));
        }
        Ok(stdout)
    }

    pub(super) fn text(
        &self,
        args: &[&str],
        cancellation: &Cancellation,
    ) -> Result<String, WorkbenchError> {
        decode(self.run(&owned(args), cancellation)?)
    }

    /// Like [`Self::text`], but a silent exit status 1 (`--quiet` lookups) is `None`.
    pub(super) fn optional_text(
        &self,
        args: &[&str],
        cancellation: &Cancellation,
    ) -> Result<Option<String>, WorkbenchError> {
        let (status, stdout, stderr) = self.execute(&owned(args), cancellation)?;
        if status.success() {
            return Ok(Some(decode(stdout)?));
        }
        if status.code() == Some(1) && stderr.is_empty() {
            return Ok(None);
        }
        Err(command_error(status, stderr))
    }

    fn execute(
        &self,
        args: &[String],
        cancellation: &Cancellation,
    ) -> Result<(ExitStatus, Vec<u8>, Vec<u8>), WorkbenchError> {
        let mut command = command(
            &self.git.program,
            Some(self.root),
            &self.invocation,
            self.access,
            args,
        );
        execute(&mut command, cancellation, self.access)
    }
}

fn owned(args: &[&str]) -> Vec<String> {
    args.iter().map(|s| (*s).into()).collect()
}

/// Finds Git on `PATH` (absolute entries only) and then in the platform's install locations,
/// and accepts it once its version is at least the minimum.
fn program() -> Result<PathBuf, WorkbenchError> {
    if let Some(program) = PROGRAM.get() {
        return Ok(program.clone());
    }
    let name = format!("git{}", std::env::consts::EXE_SUFFIX);
    let candidate = std::env::var_os("PATH")
        .iter()
        .flat_map(std::env::split_paths)
        .filter(|directory| directory.is_absolute())
        .map(|directory| directory.join(&name))
        .chain(platform::git_install_locations())
        .find(|candidate| candidate.is_file())
        .ok_or_else(|| {
            WorkbenchError::Unavailable(format!(
                "Git is not installed or not on PATH. Install Git {} or later.",
                policy::MINIMUM_VERSION
            ))
        })?;
    let mut command = command(
        &candidate,
        None,
        &Invocation::default(),
        GitAccess::Inspection,
        &owned(&["--version"]),
    );
    let (status, stdout, stderr) =
        execute(&mut command, &Cancellation::new(), GitAccess::Inspection)?;
    if !status.success() {
        return Err(command_error(status, stderr));
    }
    policy::require_supported_version(&decode(stdout)?)?;
    Ok(PROGRAM.get_or_init(|| candidate).clone())
}

/// The empty app-owned folder named as `core.hooksPath`, created when missing. A folder that
/// gained entries or was replaced by a link is refused rather than used or cleaned.
fn empty_hooks(data_directory: &Path) -> Result<PathBuf, WorkbenchError> {
    let directory = std::path::absolute(data_directory.join(HOOKS_DIRECTORY))?;
    match std::fs::create_dir(&directory) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    if !std::fs::symlink_metadata(&directory)?.is_dir()
        || std::fs::read_dir(&directory)?.next().is_some()
    {
        return Err(WorkbenchError::Unavailable(format!(
            "Peer Spec's Git hooks folder {} must be an empty folder. Remove it and try again.",
            directory.display()
        )));
    }
    Ok(directory)
}

/// Builds one Git command: policy options, then `-C root`, then the subcommand. The inherited
/// environment is replaced by the policy's allowlist and fixed values.
fn command(
    program: &Path,
    root: Option<&Path>,
    invocation: &Invocation,
    access: GitAccess,
    args: &[String],
) -> Command {
    let mut command = Command::new(program);
    command.args(&invocation.options);
    if let Some(root) = root {
        command.arg("-C").arg(root);
    }
    command
        .args(args)
        .env_clear()
        .envs(invocation.environment(access, std::env::vars_os()))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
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
    command: &mut Command,
    cancellation: &Cancellation,
    access: GitAccess,
) -> Result<(ExitStatus, Vec<u8>, Vec<u8>), WorkbenchError> {
    cancellation.check()?;
    let mut child = GitChild(
        platform::ProcessTree::spawn(command)
            .map_err(|e| WorkbenchError::Unavailable(format!("Could not start local Git. {e}")))?,
    );
    let stdout = child
        .0
        .child_mut()
        .stdout
        .take()
        .ok_or_else(|| WorkbenchError::Unavailable("Git stdout is unavailable.".into()))?;
    let stderr = child
        .0
        .child_mut()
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
            // A stopped user command may have changed the checkout or refs partway, so it is
            // reported as interrupted, never as a clean cancellation.
            return Err(if access == GitAccess::UserCommand {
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
        if let Some(status) = child.0.child_mut().try_wait()? {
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
