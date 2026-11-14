//! Local Git subprocesses; commands use argument arrays and never a shell.
//! This module resolves and version-checks the Git program, runs every command under the
//! options and environment that [`policy`] builds, and owns the classification of Git failures
//! ([`GitFailureKind`]) from exit status and diagnostics, because it is the only place that
//! runs Git.
//!
//! Time and cancel (design §6, R-10): inspection and worktree deletion stop after
//! [`SHORT_LIMIT`]; fetch, switch and worktree creation have no fixed limit and run until they
//! finish or the user cancels them. A stop is graceful first (where the OS has a graceful
//! signal) and forceful after [`STOP_GRACE`]; a stopped user command then reports the Git lock
//! files it may have left ([`locks`]). Git's `--progress` lines on stderr are parsed into
//! [`OperationProgress`] samples for the caller and kept out of the diagnostics.
use super::locks;
use super::policy::{self, GitAccess, Invocation};
use crate::{Cancellation, GitFailureKind, OperationProgress, WorkbenchError, platform};
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    sync::{OnceLock, mpsc},
    time::{Duration, Instant},
};

const OUTPUT_LIMIT: u64 = 4 * 1024 * 1024;
/// The fixed limit of inspection and worktree deletion.
const SHORT_LIMIT: Duration = Duration::from_secs(30);
/// How long a gracefully stopped Git may take to exit before it is killed.
const STOP_GRACE: Duration = Duration::from_secs(5);
/// The shortest interval between two progress samples of the same phase; a new phase or a
/// finished phase is always reported.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(500);
/// The longest stderr segment between line or carriage-return breaks that is parsed as
/// progress; a longer one is kept as diagnostics.
const SEGMENT_LIMIT: usize = 64 * 1024;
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
    /// Runs local snapshot plumbing in an app-owned bare repository. Input is a verified,
    /// already-open file; user configuration, hooks and network transports cannot participate.
    pub(super) fn checkpoint(
        &self,
        directory: &Path,
        args: &[String],
        input: Option<std::fs::File>,
        index: Option<&Path>,
        cancellation: &Cancellation,
    ) -> Result<Vec<u8>, WorkbenchError> {
        let mut arguments = vec![
            "-c".into(),
            "core.fsync=loose-object,reference".into(),
            "-c".into(),
            "core.fsyncMethod=fsync".into(),
            "-c".into(),
            "gc.auto=0".into(),
            format!("--git-dir={}", directory.display()),
        ];
        arguments.extend_from_slice(args);
        let mut command = command(
            &self.program,
            None,
            &Invocation::base(&self.hooks),
            GitAccess::Inspection,
            &arguments,
        );
        command.env("GIT_CONFIG_NOSYSTEM", "1");
        // An empty path prevents loading a global config on every supported Git platform.
        command.env("GIT_CONFIG_GLOBAL", "");
        if let Some(input) = input {
            command.stdin(Stdio::from(input));
        }
        if let Some(index) = index {
            command.env("GIT_INDEX_FILE", index);
        }
        let (status, stdout, stderr) = execute_with_limit(
            &mut command,
            cancellation,
            GitAccess::Inspection,
            None,
            &mut |_| {},
            crate::files::ASSET_LIMIT,
        )?;
        if !status.success() {
            return Err(command_error(status, stderr, GitAccess::Inspection));
        }
        Ok(stdout)
    }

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
            GitAccess::UserCommand(_) => Vec::new(),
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
        let (status, stdout, stderr) = execute(
            &mut command,
            cancellation,
            GitAccess::Inspection,
            None,
            &mut |_| {},
        )?;
        if status.success() || (status.code() == Some(1) && stdout.is_empty() && stderr.is_empty())
        {
            return Ok(stdout);
        }
        Err(command_error(status, stderr, GitAccess::Inspection))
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
    /// Runs one command and returns its output, or a classified failure. A failed user command
    /// names its operation (R-09). Cancelling or timing out a user command reports it as
    /// interrupted, because it may have changed files or refs, together with any lock files
    /// left in the repository.
    pub(super) fn run(
        &self,
        args: &[String],
        cancellation: &Cancellation,
    ) -> Result<Vec<u8>, WorkbenchError> {
        self.run_reporting(args, &mut |_| {}, cancellation)
    }

    /// [`Self::run`], handing each sampled progress line to `progress` on the calling thread
    /// while Git runs. Only commands given `--progress` report any.
    pub(super) fn run_reporting(
        &self,
        args: &[String],
        progress: &mut dyn FnMut(OperationProgress),
        cancellation: &Cancellation,
    ) -> Result<Vec<u8>, WorkbenchError> {
        let (status, stdout, stderr) = self.execute(args, progress, cancellation)?;
        if !status.success() {
            return Err(command_error(status, stderr, self.access));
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
        let (status, stdout, stderr) = self.execute(&owned(args), &mut |_| {}, cancellation)?;
        if status.success() {
            return Ok(Some(decode(stdout)?));
        }
        if status.code() == Some(1) && stderr.is_empty() {
            return Ok(None);
        }
        Err(command_error(status, stderr, self.access))
    }

    fn execute(
        &self,
        args: &[String],
        progress: &mut dyn FnMut(OperationProgress),
        cancellation: &Cancellation,
    ) -> Result<(ExitStatus, Vec<u8>, Vec<u8>), WorkbenchError> {
        let mut command = command(
            &self.git.program,
            Some(self.root),
            &self.invocation,
            self.access,
            args,
        );
        execute(
            &mut command,
            cancellation,
            self.access,
            Some(self.root),
            progress,
        )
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
    let (status, stdout, stderr) = execute(
        &mut command,
        &Cancellation::new(),
        GitAccess::Inspection,
        None,
        &mut |_| {},
    )?;
    if !status.success() {
        return Err(command_error(status, stderr, GitAccess::Inspection));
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

/// A failed command's error; a user command's detail starts with its operation (R-09).
fn command_error(status: ExitStatus, stderr: Vec<u8>, access: GitAccess) -> WorkbenchError {
    let diagnostics = String::from_utf8_lossy(&stderr).trim().to_owned();
    let kind = classify(status.code().is_none(), &diagnostics);
    WorkbenchError::GitFailed {
        kind,
        detail: match access {
            GitAccess::Inspection => diagnostics,
            GitAccess::UserCommand(operation) => {
                format!("{} failed. {diagnostics}", operation.name())
            }
        },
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

/// The fixed time limit of a command, or `None` when only the user stops it.
fn time_limit(access: GitAccess) -> Option<Duration> {
    match access {
        GitAccess::UserCommand(operation) if operation.unlimited() => None,
        GitAccess::Inspection | GitAccess::UserCommand(_) => Some(short_limit()),
    }
}

#[cfg(not(test))]
fn short_limit() -> Duration {
    SHORT_LIMIT
}

/// [`SHORT_LIMIT`], or the calling test thread's shorter stand-in.
#[cfg(test)]
fn short_limit() -> Duration {
    SHORT_LIMIT_FOR_TESTS.with(|limit| limit.get().unwrap_or(SHORT_LIMIT))
}

// A test thread's stand-in for the 30 s limit, so a test can show that user commands outlast it
// without waiting 30 s (tests only).
#[cfg(test)]
thread_local! {
    pub(super) static SHORT_LIMIT_FOR_TESTS: std::cell::Cell<Option<Duration>> =
        const { std::cell::Cell::new(None) };
}

/// Runs `command` to completion, returning its exit status, stdout and the non-progress part of
/// its stderr. Progress samples go to `progress` on this thread while Git runs.
///
/// Cancellation or the access's time limit stops Git (see [`stop`]). A stopped inspection is a
/// clean cancellation or a time-limit failure. A stopped user command is
/// [`GitFailureKind::Interrupted`], naming its operation and any lock files left under `root`.
fn execute(
    command: &mut Command,
    cancellation: &Cancellation,
    access: GitAccess,
    root: Option<&Path>,
    progress: &mut dyn FnMut(OperationProgress),
) -> Result<(ExitStatus, Vec<u8>, Vec<u8>), WorkbenchError> {
    execute_with_limit(command, cancellation, access, root, progress, OUTPUT_LIMIT)
}

fn execute_with_limit(
    command: &mut Command,
    cancellation: &Cancellation,
    access: GitAccess,
    root: Option<&Path>,
    progress: &mut dyn FnMut(OperationProgress),
    output_limit: u64,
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
    let out = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout
            .take(output_limit + 1)
            .read_to_end(&mut bytes)
            .map(|_| bytes)
    });
    let (samples, received) = mpsc::channel();
    let err = std::thread::spawn(move || read_diagnostics(stderr, &samples));
    let limit = time_limit(access);
    let start = Instant::now();
    let mut sampler = ProgressSampler::default();
    let status = loop {
        for sample in received.try_iter() {
            if sampler.accept(&sample, Instant::now()) {
                progress(sample);
            }
        }
        let cancelled = cancellation.check().is_err();
        if cancelled || limit.is_some_and(|limit| start.elapsed() >= limit) {
            stop(child);
            let _ = out.join();
            let _ = err.join();
            return Err(interruption(access, cancelled, root));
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
    // Samples read after the last poll, including each phase's final line.
    for sample in received.try_iter() {
        if sampler.accept(&sample, Instant::now()) {
            progress(sample);
        }
    }
    if stdout.len() as u64 > output_limit || stderr.len() as u64 > OUTPUT_LIMIT {
        return Err(WorkbenchError::Limit(format!(
            "Git output exceeded its {} byte limit.",
            output_limit
        )));
    }
    Ok((status, stdout, stderr))
}

/// Stops Git: first the graceful request where the OS has one (SIGTERM to the group on Unix,
/// so Git removes its own lock files), waiting up to [`STOP_GRACE`] for it to exit; then the
/// forceful kill and reap of [`GitChild`]'s drop. The request is sent only while the child is
/// unreaped.
fn stop(mut child: GitChild) {
    if matches!(child.0.child_mut().try_wait(), Ok(None)) && child.0.request_exit() {
        let deadline = Instant::now() + STOP_GRACE;
        // A wait error leaves the forceful step of the drop to end Git.
        while Instant::now() < deadline && matches!(child.0.child_mut().try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// The error of a command stopped by cancellation (`cancelled`) or by its time limit.
fn interruption(access: GitAccess, cancelled: bool, root: Option<&Path>) -> WorkbenchError {
    let reason = if cancelled {
        "was cancelled".to_owned()
    } else {
        format!("exceeded {} seconds", short_limit().as_secs())
    };
    let operation = match access {
        GitAccess::Inspection if cancelled => return Cancellation::cancelled(),
        GitAccess::Inspection => {
            return WorkbenchError::GitFailed {
                kind: GitFailureKind::Interrupted,
                detail: format!("Git inspection {reason}."),
            };
        }
        GitAccess::UserCommand(operation) => operation,
    };
    // A stopped user command may have changed the checkout or refs partway, so it is reported
    // as interrupted, never as a clean cancellation.
    let mut detail = format!(
        "{} {reason}, and Git was stopped before it finished.",
        operation.name()
    );
    if let Some(root) = root {
        match locks::leftover(root) {
            Ok(found) => {
                if let Some(report) = locks::report(&found) {
                    detail.push(' ');
                    detail.push_str(&report);
                }
            }
            Err(error) => detail.push_str(&format!(
                " Git lock files could not be checked ({error}). Look for index.lock and .lock files under refs in the repository's Git folder before retrying."
            )),
        }
    }
    detail.push_str(" Refresh and inspect the current branch and worktrees before retrying.");
    WorkbenchError::GitFailed {
        kind: GitFailureKind::Interrupted,
        detail,
    }
}

/// Reads Git's stderr to its end: segments that parse as progress go to `samples`, the rest is
/// returned as diagnostics, one line per segment. Reading stops once the diagnostics exceed
/// [`OUTPUT_LIMIT`], which the caller reports.
fn read_diagnostics(
    mut pipe: impl Read,
    samples: &mpsc::Sender<OperationProgress>,
) -> std::io::Result<Vec<u8>> {
    let mut diagnostics = Vec::new();
    let mut segment = Vec::new();
    let mut buffer = [0u8; 8192];
    let finish = |segment: &mut Vec<u8>, diagnostics: &mut Vec<u8>| {
        if segment.is_empty() {
            return;
        }
        match std::str::from_utf8(segment).ok().and_then(parse_progress) {
            // The receiver is gone only once the command stopped, when no one reads samples.
            Some(sample) => drop(samples.send(sample)),
            None => {
                diagnostics.extend_from_slice(segment);
                diagnostics.push(b'\n');
            }
        }
        segment.clear();
    };
    loop {
        let read = pipe.read(&mut buffer)?;
        if read == 0 {
            finish(&mut segment, &mut diagnostics);
            return Ok(diagnostics);
        }
        for &byte in &buffer[..read] {
            if byte == b'\r' || byte == b'\n' {
                finish(&mut segment, &mut diagnostics);
            } else {
                segment.push(byte);
                if segment.len() > SEGMENT_LIMIT {
                    diagnostics.append(&mut segment);
                }
            }
        }
        if diagnostics.len() as u64 > OUTPUT_LIMIT {
            return Ok(diagnostics);
        }
    }
}

/// Parses one stderr segment of Git's progress format, optionally prefixed by `remote: `:
/// `<Phase>: <n>% (<done>/<total>)…` or `<Phase>: <done>…`. The phase holds letters and spaces
/// only, so diagnostics such as `fatal: …` or `error: …` are never taken for progress.
fn parse_progress(segment: &str) -> Option<OperationProgress> {
    let text = segment.strip_prefix("remote: ").unwrap_or(segment).trim();
    let (phase, rest) = text.split_once(": ")?;
    if phase.is_empty()
        || phase.len() > 80
        || !phase.chars().all(|c| c.is_ascii_alphabetic() || c == ' ')
    {
        return None;
    }
    let digits = |text: &str| -> Option<(u64, usize)> {
        let length = text.bytes().take_while(u8::is_ascii_digit).count();
        Some((text[..length].parse().ok()?, length))
    };
    let rest = rest.trim_start();
    let (first, length) = digits(rest)?;
    let after = &rest[length..];
    if let Some(counts) = after.strip_prefix("% (") {
        let (completed, length) = digits(counts)?;
        let totals = counts[length..].strip_prefix('/')?;
        let (total, length) = digits(totals)?;
        totals[length..].strip_prefix(')')?;
        return Some(OperationProgress {
            phase: phase.into(),
            completed,
            total: Some(total),
        });
    }
    (after.is_empty() || after.starts_with(',')).then(|| OperationProgress {
        phase: phase.into(),
        completed: first,
        total: None,
    })
}

/// Rate-limits progress samples so a fast Git cannot flood the change feed: a sample is kept
/// when its phase differs from the last kept one, when it finishes its phase, or when
/// [`PROGRESS_INTERVAL`] passed; an unchanged sample is never kept twice.
#[derive(Default)]
struct ProgressSampler {
    last: Option<(OperationProgress, Instant)>,
}

impl ProgressSampler {
    fn accept(&mut self, sample: &OperationProgress, now: Instant) -> bool {
        let keep = match &self.last {
            None => true,
            Some((last, _)) if last == sample => false,
            Some((last, at)) => {
                last.phase != sample.phase
                    || sample.total == Some(sample.completed)
                    || now.duration_since(*at) >= PROGRESS_INTERVAL
            }
        };
        if keep {
            self.last = Some((sample.clone(), now));
        }
        keep
    }
}

#[cfg(test)]
#[path = "process_tests.rs"]
mod tests;
