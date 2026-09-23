//! Owns a provider process group and bounded pipe readers from spawn through teardown.
//! JSON-RPC correlation and diagnostics remain in the parent transport.
use super::{Frame, unavailable};
use crate::WorkbenchError;
use serde::Serialize;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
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
/// Drop closes stdin, terminates the exclusive process group and joins both readers.
/// Explicit termination is idempotent and never signals a previously reaped process twice.
pub(super) struct ProviderProcess {
    pub(super) child: Child,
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
            .stderr(Stdio::piped())
            .process_group(0);
        for (key, value) in overrides {
            command.arg("-c").arg(format!("{key}={value}"));
        }
        // Dispatch workers block SIGCHLD, and Rust workers inherit their caller's mask.
        // Codex needs child-exit delivery during thread setup. Change only the child mask.
        // SAFETY: pre_exec runs after fork; these signal operations are async-signal-safe,
        // use initialized stack storage, and do not allocate or acquire application locks.
        unsafe {
            command.pre_exec(|| {
                let mut signals = std::mem::zeroed();
                if libc::sigemptyset(&mut signals) != 0
                    || libc::sigaddset(&mut signals, libc::SIGCHLD) != 0
                    || libc::sigprocmask(libc::SIG_UNBLOCK, &signals, std::ptr::null_mut()) != 0
                {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        Self::from_child(command.spawn()?)
    }

    /// Takes ownership before inspecting pipes or starting readers, so setup errors reap the child.
    fn from_child(child: Child) -> Result<Self, WorkbenchError> {
        let (sender, receiver) = mpsc::sync_channel(64);
        let mut process = Self {
            child,
            input: None,
            receiver,
            reader: None,
            stderr_reader: None,
            stderr_bytes: Arc::new(AtomicU64::new(0)),
            terminated: false,
        };
        process.input = Some(
            process
                .child
                .stdin
                .take()
                .ok_or_else(|| unavailable("Provider stdin unavailable."))?,
        );
        let output = process
            .child
            .stdout
            .take()
            .ok_or_else(|| unavailable("Provider stdout unavailable."))?;
        let mut stderr = process
            .child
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
        self.child.stdin.take();
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        // SAFETY: process_group(0) creates an exclusive group with the spawned child's PID.
        // No process ID supplied by provider output or user text is accepted here.
        unsafe {
            libc::kill(-(self.child.id() as i32), libc::SIGKILL);
        }
        let _ = self.child.wait();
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

    /// Ensures a failed assertion still reaps only the child created by this test.
    struct TestChild(i32);
    impl Drop for TestChild {
        fn drop(&mut self) {
            // SAFETY: waitpid verifies this is still our unreaped child before signalling its group.
            unsafe {
                if libc::waitpid(self.0, std::ptr::null_mut(), libc::WNOHANG) == 0 {
                    libc::kill(-self.0, libc::SIGKILL);
                    libc::waitpid(self.0, std::ptr::null_mut(), 0);
                }
            }
        }
    }

    #[test]
    fn pipe_setup_failure_terminates_and_reaps_the_owned_child() {
        for missing in ["stdin", "stdout", "stderr"] {
            let mut command = Command::new("/bin/sleep");
            command.arg("60").process_group(0);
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
            let child = command.spawn().unwrap();
            let owned = TestChild(child.id() as i32);

            let error = ProviderProcess::from_child(child).err().unwrap();

            assert!(error.to_string().contains(missing), "{error}");
            // SAFETY: signal 0 queries existence without sending a signal to the owned PID.
            assert_eq!(unsafe { libc::kill(owned.0, 0) }, -1);
            assert_eq!(
                std::io::Error::last_os_error().raw_os_error(),
                Some(libc::ESRCH)
            );
            // SAFETY: WNOHANG checks whether teardown reaped this specific child.
            assert_eq!(
                unsafe { libc::waitpid(owned.0, std::ptr::null_mut(), libc::WNOHANG) },
                -1
            );
            assert_eq!(
                std::io::Error::last_os_error().raw_os_error(),
                Some(libc::ECHILD)
            );
        }
    }

    #[test]
    fn termination_drains_a_full_reader_queue_and_is_idempotent() {
        let mut child = Command::new("/bin/sleep")
            .arg("60")
            .stdin(Stdio::piped())
            .process_group(0)
            .spawn()
            .unwrap();
        let owned = TestChild(child.id() as i32);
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
            input: child.stdin.take(),
            child,
            receiver,
            reader: Some(reader),
            stderr_reader: None,
            stderr_bytes: Arc::new(AtomicU64::new(0)),
            terminated: false,
        };
        let (finished, completion) = mpsc::sync_channel(1);
        let worker = std::thread::spawn(move || {
            process.terminate();
            assert!(process.child.try_wait().unwrap().is_some());
            assert!(process.reader.is_none());
            assert!(process.stderr_reader.is_none());
            process.terminate();
            assert!(process.send(&serde_json::json!({"id":1})).is_err());
            finished.send(()).unwrap();
        });
        completion.recv_timeout(Duration::from_secs(5)).unwrap();
        worker.join().unwrap();
        // SAFETY: signal 0 verifies the owned child is gone after both termination calls.
        assert_eq!(unsafe { libc::kill(owned.0, 0) }, -1);
    }
}
