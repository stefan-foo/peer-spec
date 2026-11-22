//! Bounded one-shot processes: a command that runs once, may get a request on stdin, answers on
//! stdout and is ended with its whole process tree when it overruns its time or is cancelled.
//!
//! Callers build the command (program, arguments, working directory, environment) and word the
//! failures; this module owns the pipes, the limits and the waiting. Used by the providers'
//! installation checks (`agent::providers::check`) and by extension programs
//! (`plugins::program`). Dependency direction: uses `platform` (process trees) and the
//! cancellation token only.
use crate::platform;
use crate::{Cancellation, WorkbenchError};
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

/// How long an output may stay open after the command exited (a descendant that inherited it
/// holds it), and again after the tree was ended.
const OUTPUT_GRACE: Duration = Duration::from_secs(2);
/// How often a running command is polled for its exit, its cancellation and its deadline.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The bounds of one run.
pub(crate) struct Limits {
    /// The most stdout bytes that are kept.
    pub stdout: u64,
    /// What stdout beyond [`Self::stdout`] means.
    pub overflow: Overflow,
    /// The most stderr bytes kept; `None` discards stderr. Stderr beyond the limit is read and
    /// dropped, so a talkative program never blocks on it.
    pub stderr: Option<u64>,
    /// How long the command may run.
    pub timeout: Duration,
}

/// What a run does with stdout beyond its limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Overflow {
    /// Keep the first bytes up to the limit and drain the rest so the command can finish.
    Truncate,
    /// More output than the limit fails the run with [`Failure::OutputOverLimit`], as soon as it
    /// is seen.
    Refuse,
}

/// A command that ran to its exit within its bounds.
#[derive(Debug)]
pub(crate) struct Finished {
    /// Whether it exited with status 0.
    pub success: bool,
    pub stdout: Vec<u8>,
    /// At most [`Limits::stderr`] bytes; empty when stderr is discarded.
    pub stderr: Vec<u8>,
}

/// Why a run did not finish within its bounds. The process tree is ended in every case.
#[derive(Debug)]
pub(crate) enum Failure {
    /// The command could not be started.
    NotStarted(std::io::Error),
    /// A pipe of the started command was not available.
    PipeUnavailable,
    /// It ran longer than [`Limits::timeout`].
    TimedOut(Duration),
    /// Its stdout was longer than [`Limits::stdout`] under [`Overflow::Refuse`].
    OutputOverLimit,
    /// An output stayed open after the command exited and after its tree was ended.
    OutputDidNotEnd,
    /// It exited without reading the whole request written to its stdin.
    RequestNotRead(std::io::Error),
    /// Cancellation, or an error waiting for the command or starting a reader.
    Fault(WorkbenchError),
}

/// Runs `command` once without a shell. `stdin`, when given, is written to the command's stdin,
/// which is then closed; otherwise stdin is empty. The command's stdio settings are replaced.
/// Bounded by `limits` and `cancellation`: a command that overruns either is killed with its
/// process tree. After the command exited, each output must end within [`OUTPUT_GRACE`], else the
/// tree (a descendant still holding it) is ended and the output awaited once more.
pub(crate) fn run(
    command: &mut Command,
    stdin: Option<Vec<u8>>,
    limits: &Limits,
    cancellation: &Cancellation,
) -> Result<Finished, Failure> {
    cancellation.check().map_err(Failure::Fault)?;
    command
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(if limits.stderr.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
    let mut tree = platform::ProcessTree::spawn(command).map_err(Failure::NotStarted)?;
    let child = tree.child_mut();
    let stdout = child.stdout.take().ok_or(Failure::PipeUnavailable)?;
    let stdout_kept = match limits.overflow {
        Overflow::Truncate => limits.stdout,
        // One byte more tells an output at the limit from one over it.
        Overflow::Refuse => limits.stdout.saturating_add(1),
    };
    // The readers and the writer are never joined: a descendant that inherited a pipe may keep it
    // open after the command exited, so each is awaited only for a bounded time (see below).
    let output = spawn_reader(
        "peer-one-shot-stdout",
        stdout,
        stdout_kept,
        limits.overflow == Overflow::Truncate,
    )?;
    let errors = match limits.stderr {
        Some(limit) => {
            let stderr = child.stderr.take().ok_or(Failure::PipeUnavailable)?;
            Some(spawn_reader("peer-one-shot-stderr", stderr, limit, true)?)
        }
        None => None,
    };
    let written = match stdin {
        Some(bytes) => {
            let mut pipe = child.stdin.take().ok_or(Failure::PipeUnavailable)?;
            let (sender, written) = std::sync::mpsc::sync_channel(1);
            std::thread::Builder::new()
                .name("peer-one-shot-stdin".into())
                .spawn(move || {
                    // Dropping the pipe afterwards closes the command's stdin.
                    let result = pipe.write_all(&bytes).and_then(|()| pipe.flush());
                    drop(pipe);
                    // The receiver is gone when the run gave up waiting.
                    let _ = sender.send(result);
                })
                .map_err(|error| Failure::Fault(error.into()))?;
            Some(written)
        }
        None => None,
    };
    let deadline = Instant::now() + limits.timeout;
    let mut early_output = None;
    let outcome = loop {
        match tree.child_mut().try_wait() {
            Ok(Some(status)) => break Ok(status.success()),
            Ok(None) => {}
            Err(error) => break Err(Failure::Fault(error.into())),
        }
        if let Err(error) = cancellation.check() {
            break Err(Failure::Fault(error));
        }
        if limits.overflow == Overflow::Refuse && early_output.is_none() {
            match output.try_recv() {
                Ok(bytes) if bytes.len() as u64 > limits.stdout => {
                    break Err(Failure::OutputOverLimit);
                }
                Ok(bytes) => early_output = Some(bytes),
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => {}
            }
        }
        if Instant::now() >= deadline {
            break Err(Failure::TimedOut(limits.timeout));
        }
        std::thread::sleep(POLL_INTERVAL);
    };
    if outcome.is_err() {
        // Only the tree this spawn created is targeted.
        tree.kill();
        let _ = tree.child_mut().wait();
    }
    let success = outcome?;
    let stdout = match early_output {
        Some(bytes) => bytes,
        None => await_end(&output, &tree)?,
    };
    if limits.overflow == Overflow::Refuse && stdout.len() as u64 > limits.stdout {
        return Err(Failure::OutputOverLimit);
    }
    let stderr = match &errors {
        Some(errors) => await_end(errors, &tree)?,
        None => Vec::new(),
    };
    if let Some(written) = &written {
        await_end(written, &tree)?.map_err(Failure::RequestNotRead)?;
    }
    Ok(Finished {
        success,
        stdout,
        stderr,
    })
}

/// Reads at most `limit` bytes of `pipe` on a new thread and sends them once the pipe ends or the
/// limit is reached. With `drain`, the rest of the pipe is read and dropped before sending.
fn spawn_reader(
    name: &str,
    pipe: impl Read + Send + 'static,
    limit: u64,
    drain: bool,
) -> Result<Receiver<Vec<u8>>, Failure> {
    let (sender, output) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let mut pipe = pipe;
            let mut bytes = Vec::new();
            // A read error ends the output; what was read is the output, as when the pipe closes.
            let _ = (&mut pipe).take(limit).read_to_end(&mut bytes);
            if drain {
                let _ = std::io::copy(&mut pipe, &mut std::io::sink());
            }
            // The receiver is gone when the run gave up waiting.
            let _ = sender.send(bytes);
        })
        .map_err(|error| Failure::Fault(error.into()))?;
    Ok(output)
}

/// The value `receiver` gets once its pipe ended: awaited for [`OUTPUT_GRACE`], then once more
/// after ending the tree (which closes a pipe a descendant still holds).
fn await_end<T>(receiver: &Receiver<T>, tree: &platform::ProcessTree) -> Result<T, Failure> {
    match receiver.recv_timeout(OUTPUT_GRACE) {
        Ok(value) => Ok(value),
        Err(_) => {
            tree.kill();
            receiver
                .recv_timeout(OUTPUT_GRACE)
                .map_err(|_| Failure::OutputDidNotEnd)
        }
    }
}
