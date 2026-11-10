//! Owns a contained process tree that speaks newline-delimited JSON (NDJSON) on stdio, its stdin
//! writer and bounded pipe readers from spawn through teardown. Shared by every provider that
//! runs as a child process (Codex's app-server, Claude Code's headless CLI); what the lines mean
//! (JSON-RPC correlation, stream decoding) and diagnostics stay with callers. Extension request
//! sessions reuse this transport; this module depends only on platform containment and errors.
//!
//! The provider builds its own [`Command`] (program and arguments); [`JsonProcess::spawn`]
//! adds what every provider gets: the working directory, `TMPDIR`/`TEMP`/`TMP` pointing at the
//! run's scratch, piped stdio and the child-exit signal mask.
//!
//! Every wait here is bounded (SPEC-008 T1.17, design §5.5): a write waits at most
//! [`INPUT_DEADLINE`], teardown waits at most [`EXIT_GRACE`] for a graceful exit and
//! [`TEARDOWN_DEADLINE`] for the killed child and each pipe thread. A thread still blocked after
//! that (a descendant that escaped the tree still holds a pipe) is detached with a diagnostic.
use crate::platform;
use crate::{Cancellation, WorkbenchError};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

fn unavailable(message: impl Into<String>) -> WorkbenchError {
    WorkbenchError::Unavailable(message.into())
}

// A 4 MiB structured proposal can be escaped again inside its JSON-RPC text field.
const FRAME_LIMIT: u64 = 32 * 1024 * 1024;
/// Longest wait for the provider to accept one frame on stdin. A provider that stops reading
/// fails the write instead of blocking the run worker, and with it stop.
const INPUT_DEADLINE: Duration = Duration::from_secs(5);
/// Time the provider gets to exit after stdin closes, before its tree is killed.
const EXIT_GRACE: Duration = Duration::from_secs(2);
/// Longest wait for the killed child to exit and for each pipe thread to finish.
const TEARDOWN_DEADLINE: Duration = Duration::from_secs(2);

/// Owns the child immediately after spawn, including partially initialized pipe threads.
/// Drop closes stdin, terminates the exclusive process tree and joins the pipe threads within
/// [`TEARDOWN_DEADLINE`]. Explicit termination is idempotent and never signals a previously
/// reaped process twice.
///
/// `F` is the provider's line type: each stdout line is decoded into it, and a line that does not
/// decode ends the stream with an error.
pub(crate) struct JsonProcess<F> {
    pub(crate) tree: platform::ProcessTree,
    input: Option<InputWriter>,
    pub(crate) receiver: Receiver<Result<F, String>>,
    reader: Option<JoinHandle<()>>,
    stderr_reader: Option<JoinHandle<()>>,
    pub(crate) stderr_bytes: Arc<AtomicU64>,
    terminated: bool,
    /// What teardown left behind: pipe threads detached after their deadline, or a child that
    /// did not exit after the kill. Empty after a complete teardown.
    pub(crate) teardown_incomplete: Vec<&'static str>,
}

impl<F: DeserializeOwned + Send + 'static> JsonProcess<F> {
    /// Starts `command` (the provider's program and arguments) in `cwd` with its temporary files
    /// in `scratch`. `provider` names the provider in the bounded input-deadline failure.
    pub(crate) fn spawn(
        mut command: Command,
        cwd: &Path,
        scratch: &Path,
        provider: &'static str,
    ) -> Result<Self, WorkbenchError> {
        command
            .current_dir(cwd)
            // Temporary files of the provider and its commands go to the run's scratch, the only
            // writable folder, under every OS's variable name (design §5.5).
            .env("TMPDIR", scratch)
            .env("TEMP", scratch)
            .env("TMP", scratch)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // Provider diagnostics may contain private source or transcript bytes.
            // Product failures come from the bounded protocol, never an inherited log stream.
            .stderr(Stdio::piped());
        // Dispatch workers block SIGCHLD, and Rust workers inherit their caller's mask.
        // Codex needs child-exit delivery during thread setup. Change only the child mask.
        platform::unblock_child_exit_signal(&mut command);
        Self::from_tree(platform::ProcessTree::spawn(&mut command)?, provider)
    }

    /// Takes ownership before inspecting pipes or starting readers, so setup errors reap the child.
    fn from_tree(
        tree: platform::ProcessTree,
        provider: &'static str,
    ) -> Result<Self, WorkbenchError> {
        let (sender, receiver) = mpsc::sync_channel(64);
        let mut process = Self {
            tree,
            input: None,
            receiver,
            reader: None,
            stderr_reader: None,
            stderr_bytes: Arc::new(AtomicU64::new(0)),
            terminated: false,
            teardown_incomplete: Vec::new(),
        };
        let input = process
            .tree
            .child_mut()
            .stdin
            .take()
            .ok_or_else(|| unavailable("Provider stdin unavailable."))?;
        let output = process
            .tree
            .child_mut()
            .stdout
            .take()
            .ok_or_else(|| unavailable("Provider stdout unavailable."))?;
        let mut stderr = process
            .tree
            .child_mut()
            .stderr
            .take()
            .ok_or_else(|| unavailable("Provider stderr unavailable."))?;
        let stderr_count = process.stderr_bytes.clone();
        // Count and discard bounded chunks: even debug mode never stores arbitrary stderr.
        process.stderr_reader = Some(
            std::thread::Builder::new()
                .name("peer-provider-stderr".into())
                .spawn(move || {
                    let mut buffer = [0u8; 8192];
                    while let Ok(count) = stderr.read(&mut buffer) {
                        if count == 0 {
                            break;
                        }
                        stderr_count.fetch_add(count as u64, Ordering::Relaxed);
                    }
                })?,
        );
        process.reader = Some(
            std::thread::Builder::new()
                .name("peer-provider-ndjson".into())
                .spawn(move || {
                    let mut output = BufReader::new(output);
                    loop {
                        let mut bytes = Vec::new();
                        let result = output
                            .by_ref()
                            .take(FRAME_LIMIT + 1)
                            .read_until(b'\n', &mut bytes);
                        let frame = match result {
                            Ok(0) => break,
                            Ok(_) if bytes.len() as u64 > FRAME_LIMIT => {
                                Err("Provider frame exceeded 32 MiB.".into())
                            }
                            Ok(_) => serde_json::from_slice(&bytes)
                                .map_err(|_| "Provider sent invalid JSONL.".into()),
                            Err(_) => Err("Provider output could not be read.".into()),
                        };
                        let failed = frame.is_err();
                        if sender.send(frame).is_err() || failed {
                            // No further frame is read: the rest is discarded, so the provider
                            // never blocks on a full pipe (teardown kills it before the join).
                            let _ = std::io::copy(&mut output, &mut std::io::sink());
                            break;
                        }
                    }
                })?,
        );
        process.input = Some(InputWriter::start(input, provider)?);
        Ok(process)
    }
}

impl<F> JsonProcess<F> {
    /// Stops queueing the provider's stdout frames: from now on its reader discards them, for a
    /// provider whose later output nobody reads (the OpenCode server after its address).
    pub(crate) fn discard_output(&mut self) {
        let (_, closed) = mpsc::sync_channel(0);
        self.receiver = closed;
    }

    /// Writes one JSONL frame and waits until the provider accepted it, at most
    /// [`INPUT_DEADLINE`]. Fails with [`WorkbenchError::Cancelled`] when `cancellation` is
    /// cancelled during the wait (a send that starts after cancellation, such as a best-effort
    /// interrupt, still gets the whole deadline). After a failed or unfinished write the stream
    /// may hold a partial frame, so every later send fails.
    pub(crate) fn send(
        &mut self,
        value: &impl Serialize,
        cancellation: &Cancellation,
    ) -> Result<(), WorkbenchError> {
        let mut frame = serde_json::to_vec(value)?;
        frame.push(b'\n');
        self.input
            .as_mut()
            .ok_or_else(|| unavailable("Provider has stopped."))?
            .write(frame, cancellation)
    }

    /// Closes stdin, gives the provider [`EXIT_GRACE`] to exit, kills its tree, then waits for
    /// the child and joins the pipe threads within [`TEARDOWN_DEADLINE`] each. Whatever is still
    /// running after its deadline is detached and named in [`Self::teardown_incomplete`].
    pub(crate) fn terminate(&mut self) {
        if self.terminated {
            return;
        }
        // The graceful step. A writer still blocked on a full pipe keeps stdin open until the
        // kill below breaks the pipe.
        let writer = self.input.take().map(InputWriter::close);
        // A partially initialized owner can still hold stdin in Child itself.
        self.tree.child_mut().stdin.take();
        self.wait_for_exit(EXIT_GRACE);
        // Only the tree this spawn created is terminated. No process ID supplied by provider
        // output or user text is accepted here.
        self.tree.kill();
        if !self.wait_for_exit(TEARDOWN_DEADLINE) {
            self.teardown_incomplete.push("provider process");
        }
        // Drain the bounded reader queue while it observes EOF so a full queue cannot deadlock join.
        let deadline = Instant::now() + TEARDOWN_DEADLINE;
        while self
            .reader
            .as_ref()
            .is_some_and(|reader| !reader.is_finished())
            && Instant::now() < deadline
        {
            // A reader that no longer queues (its consumer is gone) only needs time to see EOF.
            if let Err(mpsc::RecvTimeoutError::Disconnected) =
                self.receiver.recv_timeout(Duration::from_millis(20))
            {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        let threads = [
            ("stdout reader", self.reader.take()),
            ("stderr reader", self.stderr_reader.take()),
            ("stdin writer", writer),
        ];
        for (name, thread) in threads {
            if let Some(thread) = thread
                && !join_by(thread, deadline)
            {
                self.teardown_incomplete.push(name);
            }
        }
        if !self.teardown_incomplete.is_empty() {
            // No provider bytes or paths: only which part of the teardown did not finish.
            crate::diagnostics_log::warning(
                "agent.provider",
                format_args!(
                    "provider teardown detached {} after {} s; a process outside the provider's tree may still hold its pipes.",
                    self.teardown_incomplete.join(", "),
                    TEARDOWN_DEADLINE.as_secs()
                ),
            );
        }
        self.terminated = true;
    }

    /// Polls the direct child until it exits or `timeout` passes; whether it exited.
    fn wait_for_exit(&mut self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            match self.tree.child_mut().try_wait() {
                Ok(Some(_)) => return true,
                // An unwaitable child is treated as not exited; teardown still kills the tree.
                Ok(None) | Err(_) if Instant::now() >= deadline => return false,
                Ok(None) | Err(_) => std::thread::sleep(Duration::from_millis(20)),
            }
        }
    }
}

/// Joins `thread` if it finishes by `deadline`; otherwise detaches it. Whether it was joined.
fn join_by(thread: JoinHandle<()>, deadline: Instant) -> bool {
    while !thread.is_finished() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    if thread.is_finished() {
        // A panic in a pipe thread already ended its pipe; there is nothing left to report.
        let _ = thread.join();
        true
    } else {
        false
    }
}

/// Writes frames to the provider's stdin on its own thread, so a provider that stops reading
/// cannot block the run worker. Owns stdin: closing the writer closes stdin once the frame being
/// written (if any) is done.
struct InputWriter {
    frames: SyncSender<Vec<u8>>,
    written: Receiver<std::io::Result<()>>,
    thread: JoinHandle<()>,
    /// A write failed or missed its deadline; the stream may hold a partial frame.
    broken: bool,
    /// The provider's name in the input-deadline failure.
    provider: &'static str,
}

impl InputWriter {
    fn start(mut input: ChildStdin, provider: &'static str) -> Result<Self, WorkbenchError> {
        let (frames, pending) = mpsc::sync_channel::<Vec<u8>>(1);
        let (done, written) = mpsc::sync_channel(1);
        let thread = std::thread::Builder::new()
            .name("peer-provider-stdin".into())
            .spawn(move || {
                for frame in pending {
                    let result = input.write_all(&frame).and_then(|()| input.flush());
                    let failed = result.is_err();
                    if done.send(result).is_err() || failed {
                        break;
                    }
                }
            })?;
        Ok(Self {
            frames,
            written,
            thread,
            broken: false,
            provider,
        })
    }

    fn write(&mut self, frame: Vec<u8>, cancellation: &Cancellation) -> Result<(), WorkbenchError> {
        if self.broken || self.frames.send(frame).is_err() {
            self.broken = true;
            return Err(unavailable("Provider has stopped."));
        }
        let observe_cancellation = !cancellation.is_cancelled();
        let deadline = Instant::now() + INPUT_DEADLINE;
        loop {
            let wait = deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(50));
            match self.written.recv_timeout(wait) {
                Ok(Ok(())) => return Ok(()),
                Ok(Err(error)) => {
                    self.broken = true;
                    return Err(error.into());
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    self.broken = true;
                    return Err(unavailable("Provider has stopped."));
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if observe_cancellation && cancellation.is_cancelled() {
                        self.broken = true;
                        return Err(Cancellation::cancelled());
                    }
                    if Instant::now() >= deadline {
                        self.broken = true;
                        return Err(unavailable(&format!(
                            "{} did not read its input within {} seconds. Delivery is uncertain; the request was not retried.",
                            self.provider,
                            INPUT_DEADLINE.as_secs()
                        )));
                    }
                }
            }
        }
    }

    /// Stops accepting frames, which closes stdin after the current write, and returns the
    /// writer thread for a bounded join.
    fn close(self) -> JoinHandle<()> {
        drop(self.frames);
        self.thread
    }
}

impl<F> Drop for JsonProcess<F> {
    fn drop(&mut self) {
        self.terminate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::fixtures;
    use crate::test_support::fake_provider;
    use serde_json::json;
    use std::path::PathBuf;

    /// A disposable folder for one fake provider; removed when dropped.
    struct Folder(PathBuf);
    impl Folder {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("peer-process-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn spawn(&self, script: serde_json::Value) -> JsonProcess<serde_json::Value> {
            let executable = fake_provider::install(&self.0, "provider", &script);
            JsonProcess::spawn(
                std::process::Command::new(executable),
                &self.0,
                &self.0,
                "Codex",
            )
            .unwrap()
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            // Windows can refuse to delete an image for a moment after its process ended.
            for _ in 0..50 {
                if std::fs::remove_dir_all(&self.0).is_ok() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }

    fn wait_until(timeout: Duration, mut condition: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + timeout;
        while !condition() {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        true
    }

    /// The longest teardown: the exit grace, then the kill wait and the pipe-thread deadline.
    fn teardown_bound() -> Duration {
        EXIT_GRACE + TEARDOWN_DEADLINE * 2 + Duration::from_secs(1)
    }

    /// A live provider must not keep an app-owned run/dispatcher lease alive after its owner
    /// closes it. Assert the child is running on both sides of the reacquisition.
    #[test]
    fn a_provider_child_does_not_inherit_run_or_dispatcher_leases() {
        let folder = Folder::new();
        let ready = folder.0.join("ready");
        let run_id = uuid::Uuid::new_v4().to_string();
        let specification_id = uuid::Uuid::new_v4().to_string();
        let run = crate::agent::RunLease::acquire(&folder.0, &run_id)
            .unwrap()
            .unwrap();
        let dispatcher = crate::agent::RunLease::acquire(&folder.0, &specification_id)
            .unwrap()
            .unwrap();
        let mut process = folder.spawn(json!({"start": [{"touch": ready}, {"stall": true}]}));
        assert!(wait_until(Duration::from_secs(5), || ready.exists()));
        assert!(process.tree.child_mut().try_wait().unwrap().is_none());
        for id in [&run_id, &specification_id] {
            assert!(
                crate::agent::RunLease::acquire(&folder.0, id)
                    .unwrap()
                    .is_none()
            );
        }
        drop((run, dispatcher));
        for id in [&run_id, &specification_id] {
            assert!(
                crate::agent::RunLease::acquire(&folder.0, id)
                    .unwrap()
                    .is_some()
            );
        }
        assert!(process.tree.child_mut().try_wait().unwrap().is_none());
        process.terminate();
        assert!(process.teardown_incomplete.is_empty());
    }

    /// SCN-169: a descendant that inherited stdout keeps the pipe open after the provider exits.
    /// Teardown still ends the whole tree, joins the reader and finishes within its bound.
    #[test]
    fn a_descendant_holding_stdout_ends_with_the_tree_and_teardown_is_bounded() {
        let folder = Folder::new();
        let pid_file = folder.0.join("descendant");
        let mut process = folder.spawn(json!({"start": [
            {"hold_stdout": {"seconds": 60, "pid_file": pid_file}},
            {"exit": 0}
        ]}));
        assert!(wait_until(Duration::from_secs(10), || {
            std::fs::read_to_string(&pid_file).is_ok_and(|pid| !pid.is_empty())
                && matches!(process.tree.child_mut().try_wait(), Ok(Some(_)))
        }));
        let descendant: u32 = std::fs::read_to_string(&pid_file).unwrap().parse().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert!(
            !process.reader.as_ref().unwrap().is_finished(),
            "the descendant holds stdout open after the provider exited"
        );

        let started = Instant::now();
        process.terminate();

        assert!(
            started.elapsed() < teardown_bound(),
            "{:?}",
            started.elapsed()
        );
        assert!(
            process.teardown_incomplete.is_empty(),
            "{:?}",
            process.teardown_incomplete
        );
        assert!(process.reader.is_none());
        assert!(wait_until(Duration::from_secs(5), || {
            fixtures::process_is_gone(descendant)
        }));
    }

    /// A provider that never reads stdin cannot block its owner: a pending write ends at a stop
    /// or at the input deadline, every later write fails at once, and teardown stays bounded.
    #[test]
    fn a_provider_that_never_reads_stdin_does_not_block_stop_or_teardown() {
        // Larger than any pipe buffer, so the write cannot complete without a reader.
        let frame = json!({"padding": "x".repeat(1 << 20)});

        let folder = Folder::new();
        let mut process = folder.spawn(json!({"start": [{"stall": true}]}));
        let cancellation = Cancellation::new();
        let stop = cancellation.clone();
        let stopper = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            stop.cancel();
            Instant::now()
        });
        let error = process.send(&frame, &cancellation).unwrap_err();
        let observed = Instant::now();
        let requested = stopper.join().unwrap();
        assert!(matches!(error, WorkbenchError::Cancelled(_)), "{error}");
        assert!(observed.duration_since(requested) < Duration::from_millis(500));
        let started = Instant::now();
        assert!(
            process
                .send(&json!({"id": 1}), &Cancellation::new())
                .is_err()
        );
        assert!(started.elapsed() < Duration::from_millis(100));
        let started = Instant::now();
        process.terminate();
        assert!(
            started.elapsed() < teardown_bound(),
            "{:?}",
            started.elapsed()
        );
        assert!(
            process.teardown_incomplete.is_empty(),
            "{:?}",
            process.teardown_incomplete
        );

        let folder = Folder::new();
        let mut process = folder.spawn(json!({"start": [{"stall": true}]}));
        let started = Instant::now();
        let error = process.send(&frame, &Cancellation::new()).unwrap_err();
        assert!(
            error.to_string().contains("did not read its input"),
            "{error}"
        );
        assert!(started.elapsed() >= INPUT_DEADLINE);
        assert!(started.elapsed() < INPUT_DEADLINE + Duration::from_secs(1));
        process.terminate();
        assert!(
            process.teardown_incomplete.is_empty(),
            "{:?}",
            process.teardown_incomplete
        );
    }

    /// Ensures a failed assertion still reaps only the child created by this test.
    struct TestChild(u32);
    impl Drop for TestChild {
        fn drop(&mut self) {
            fixtures::reap_child_group(self.0);
        }
    }

    #[test]
    fn pipe_setup_failure_terminates_and_reaps_the_owned_child() {
        for missing in ["stdin", "stdout", "stderr"] {
            let mut command = crate::test_support::fake_provider::sleep_command(60);
            command.stdin(if missing == "stdin" {
                Stdio::null()
            } else {
                Stdio::piped()
            });
            command.stdout(if missing == "stdout" {
                Stdio::null()
            } else {
                Stdio::piped()
            });
            command.stderr(if missing == "stderr" {
                Stdio::null()
            } else {
                Stdio::piped()
            });
            let tree = platform::ProcessTree::spawn(&mut command).unwrap();
            let owned = TestChild(tree.child().id());

            let error = JsonProcess::<serde_json::Value>::from_tree(tree, "Codex")
                .err()
                .unwrap();

            assert!(error.to_string().contains(missing), "{error}");
            assert!(fixtures::process_is_gone(owned.0));
            // Teardown reaped this specific child.
            assert!(fixtures::child_is_reaped(owned.0));
        }
    }

    #[test]
    fn termination_drains_a_full_reader_queue_and_is_idempotent() {
        let mut command = crate::test_support::fake_provider::sleep_command(60);
        command.stdin(Stdio::piped());
        let mut tree = platform::ProcessTree::spawn(&mut command).unwrap();
        let owned = TestChild(tree.child().id());
        let (sender, receiver) = mpsc::sync_channel::<Result<serde_json::Value, String>>(1);
        sender.send(Err("queued frame".into())).unwrap();
        assert!(matches!(
            sender.try_send(Err("next frame".into())),
            Err(mpsc::TrySendError::Full(_))
        ));
        let reader = std::thread::spawn(move || {
            // No consumer runs before terminate: this send cannot finish until teardown drains.
            sender.send(Err("next frame".into())).unwrap();
        });
        let input = InputWriter::start(tree.child_mut().stdin.take().unwrap(), "Codex").unwrap();
        let mut process = JsonProcess {
            input: Some(input),
            tree,
            receiver,
            reader: Some(reader),
            stderr_reader: None,
            stderr_bytes: Arc::new(AtomicU64::new(0)),
            terminated: false,
            teardown_incomplete: Vec::new(),
        };
        let (finished, completion) = mpsc::sync_channel(1);
        let worker = std::thread::spawn(move || {
            process.terminate();
            assert!(process.tree.child_mut().try_wait().unwrap().is_some());
            assert!(process.reader.is_none());
            assert!(process.stderr_reader.is_none());
            process.terminate();
            assert!(
                process
                    .send(&serde_json::json!({"id":1}), &Cancellation::new())
                    .is_err()
            );
            finished.send(()).unwrap();
        });
        completion.recv_timeout(Duration::from_secs(5)).unwrap();
        worker.join().unwrap();
        // The owned child is gone after both termination calls.
        assert!(fixtures::process_is_gone(owned.0));
    }
}
