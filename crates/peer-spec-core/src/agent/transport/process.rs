//! Owns a provider process tree and bounded pipe readers from spawn through teardown.
//! JSON-RPC correlation and diagnostics remain in the parent transport.
use super::{Frame, unavailable};
use crate::WorkbenchError;
use crate::platform;
use serde::Serialize;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

// A 4 MiB structured proposal can be escaped again inside its JSON-RPC text field.
const FRAME_LIMIT: u64 = 32 * 1024 * 1024;

/// Owns the child immediately after spawn, including partially initialized pipe readers.
/// Drop closes stdin, terminates the exclusive process tree and joins both readers.
/// Explicit termination is idempotent and never signals a previously reaped process twice.
pub(super) struct ProviderProcess {
    pub(super) tree: platform::ProcessTree,
    input: Option<ChildStdin>,
    pub(super) receiver: Receiver<Result<Frame, String>>,
    reader: Option<JoinHandle<()>>,
    stderr_reader: Option<JoinHandle<()>>,
    pub(super) stderr_bytes: Arc<AtomicU64>,
    terminated: bool,
}

impl ProviderProcess {
    pub(super) fn spawn(
        executable: &Path,
        cwd: &Path,
        scratch: &Path,
        overrides: &[(String, String)],
    ) -> Result<Self, WorkbenchError> {
        let mut command = Command::new(executable);
        command
            .args(["app-server", "--stdio"])
            .current_dir(cwd)
            .env("TMPDIR", scratch)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // Provider diagnostics may contain private source or transcript bytes.
            // Product failures come from the bounded protocol, never an inherited log stream.
            .stderr(Stdio::piped());
        for (key, value) in overrides {
            command.arg("-c").arg(format!("{key}={value}"));
        }
        // Dispatch workers block SIGCHLD, and Rust workers inherit their caller's mask.
        // Codex needs child-exit delivery during thread setup. Change only the child mask.
        platform::unblock_child_exit_signal(&mut command);
        Self::from_tree(platform::ProcessTree::spawn(&mut command)?)
    }

    /// Takes ownership before inspecting pipes or starting readers, so setup errors reap the child.
    fn from_tree(tree: platform::ProcessTree) -> Result<Self, WorkbenchError> {
        let (sender, receiver) = mpsc::sync_channel(64);
        let mut process = Self {
            tree,
            input: None,
            receiver,
            reader: None,
            stderr_reader: None,
            stderr_bytes: Arc::new(AtomicU64::new(0)),
            terminated: false,
        };
        process.input = Some(
            process
                .tree
                .child_mut()
                .stdin
                .take()
                .ok_or_else(|| unavailable("Provider stdin unavailable."))?,
        );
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
                .name("peer-codex-stderr".into())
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
                .name("peer-codex-jsonl".into())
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
                            break;
                        }
                    }
                })?,
        );
        Ok(process)
    }

    pub(super) fn send(&mut self, value: &impl Serialize) -> Result<(), WorkbenchError> {
        let input = self
            .input
            .as_mut()
            .ok_or_else(|| unavailable("Provider has stopped."))?;
        serde_json::to_writer(&mut *input, value)?;
        input.write_all(b"\n")?;
        input.flush()?;
        Ok(())
    }

    pub fn terminate(&mut self) {
        if self.terminated {
            return;
        }
        self.input.take();
        // A partially initialized owner can still hold stdin in Child itself.
        self.tree.child_mut().stdin.take();
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            if matches!(self.tree.child_mut().try_wait(), Ok(Some(_))) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        // Only the tree this spawn created is terminated. No process ID supplied by provider
        // output or user text is accepted here.
        self.tree.kill();
        let _ = self.tree.child_mut().wait();
        // Drain the bounded reader queue while it observes EOF so a full queue cannot deadlock join.
        while self
            .reader
            .as_ref()
            .is_some_and(|reader| !reader.is_finished())
        {
            let _ = self.receiver.recv_timeout(Duration::from_millis(20));
        }
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
        if let Some(reader) = self.stderr_reader.take() {
            let _ = reader.join();
        }
        self.terminated = true;
    }
}

impl Drop for ProviderProcess {
    fn drop(&mut self) {
        self.terminate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::fixtures;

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

            let error = ProviderProcess::from_tree(tree).err().unwrap();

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
        let (sender, receiver) = mpsc::sync_channel(1);
        sender.send(Err("queued frame".into())).unwrap();
        assert!(matches!(
            sender.try_send(Err("next frame".into())),
            Err(mpsc::TrySendError::Full(_))
        ));
        let reader = std::thread::spawn(move || {
            // No consumer runs before terminate: this send cannot finish until teardown drains.
            sender.send(Err("next frame".into())).unwrap();
        });
        let mut process = ProviderProcess {
            input: tree.child_mut().stdin.take(),
            tree,
            receiver,
            reader: Some(reader),
            stderr_reader: None,
            stderr_bytes: Arc::new(AtomicU64::new(0)),
            terminated: false,
        };
        let (finished, completion) = mpsc::sync_channel(1);
        let worker = std::thread::spawn(move || {
            process.terminate();
            assert!(process.tree.child_mut().try_wait().unwrap().is_some());
            assert!(process.reader.is_none());
            assert!(process.stderr_reader.is_none());
            process.terminate();
            assert!(process.send(&serde_json::json!({"id":1})).is_err());
            finished.send(()).unwrap();
        });
        completion.recv_timeout(Duration::from_secs(5)).unwrap();
        worker.join().unwrap();
        // The owned child is gone after both termination calls.
        assert!(fixtures::process_is_gone(owned.0));
    }
}
