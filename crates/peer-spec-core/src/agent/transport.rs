//! Bounded JSONL transport owns its child, reader and process group; it never exposes a listener.
use crate::{Cancellation, WorkbenchError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

// A 4 MiB structured proposal may be escaped again in its JSON-RPC text field.
// Typed result and commentary budgets remain substantially smaller than this frame envelope.
const FRAME_LIMIT: u64 = 32 * 1024 * 1024;
// Cold provider setup can outlast 30 seconds. Keep the wait bounded and cancellable;
// a late response belongs to this request, never to an automatically retried launch.
const SETUP_TIMEOUT: Duration = Duration::from_secs(30);
const THREAD_SETUP_TIMEOUT: Duration = Duration::from_secs(300);
fn setup_timeout(method: &str) -> Duration {
    match method {
        "thread/start" | "thread/resume" => THREAD_SETUP_TIMEOUT,
        _ => SETUP_TIMEOUT,
    }
}
/// Typed envelope shared by pinned responses, notifications and server requests.
#[derive(Debug, Deserialize)]
pub(super) struct Frame {
    pub id: Option<Value>,
    pub method: Option<String>,
    #[serde(default)]
    pub params: Value,
    pub result: Option<Value>,
    pub error: Option<Value>,
}
/// Owned app-server lifecycle. Drop closes stdin, terminates its process group and reaps it.
pub(super) struct Transport {
    child: Child,
    input: Option<ChildStdin>,
    receiver: Receiver<Result<Frame, String>>,
    reader: Option<JoinHandle<()>>,
    next_id: u64,
    cancellation: Cancellation,
}
impl Transport {
    pub fn spawn(
        executable: &Path,
        cwd: &Path,
        scratch: &Path,
        overrides: &[(String, String)],
        cancellation: &Cancellation,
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
            .stderr(Stdio::null())
            .process_group(0);
        for (key, value) in overrides {
            command.arg("-c").arg(format!("{key}={value}"));
        }
        let mut child = command.spawn()?;
        let input = child
            .stdin
            .take()
            .ok_or_else(|| unavailable("Provider stdin unavailable."))?;
        let output = child
            .stdout
            .take()
            .ok_or_else(|| unavailable("Provider stdout unavailable."))?;
        let (sender, receiver) = mpsc::sync_channel(64);
        let reader = std::thread::Builder::new()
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
            })?;
        let mut transport = Self {
            child,
            input: Some(input),
            receiver,
            reader: Some(reader),
            next_id: 1,
            cancellation: cancellation.clone(),
        };
        transport.request("initialize", json!({"clientInfo":{"name":"peer_spec","version":"0.1"},"capabilities":{"experimentalApi":true}}))?;
        transport.send(&json!({"method":"initialized"}))?;
        Ok(transport)
    }
    pub fn send(&mut self, value: &impl Serialize) -> Result<(), WorkbenchError> {
        let input = self
            .input
            .as_mut()
            .ok_or_else(|| unavailable("Provider has stopped."))?;
        serde_json::to_writer(&mut *input, value)?;
        input.write_all(b"\n")?;
        input.flush()?;
        Ok(())
    }
    pub fn begin_request(&mut self, method: &str, params: Value) -> Result<u64, WorkbenchError> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"id":id,"method":method,"params":params}))?;
        Ok(id)
    }
    pub fn request(&mut self, method: &str, params: Value) -> Result<Value, WorkbenchError> {
        self.request_with_timeout(method, params, setup_timeout(method))
    }
    fn request_with_timeout(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, WorkbenchError> {
        self.request_checked_with_timeout(method, params, timeout, &|| Ok(()))
    }
    pub fn request_checked(
        &mut self,
        method: &str,
        params: Value,
        checkpoint: &dyn Fn() -> Result<(), WorkbenchError>,
    ) -> Result<Value, WorkbenchError> {
        self.request_checked_with_timeout(method, params, setup_timeout(method), checkpoint)
    }
    fn request_checked_with_timeout(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
        checkpoint: &dyn Fn() -> Result<(), WorkbenchError>,
    ) -> Result<Value, WorkbenchError> {
        checkpoint()?;
        let id = self.begin_request(method, params)?;
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            self.cancellation.check()?;
            checkpoint()?;
            if let Some(frame) = self.receive(Duration::from_millis(100))? {
                if frame.id == Some(json!(id)) && frame.method.is_none() {
                    if frame.error.is_some() {
                        return Err(unavailable(&format!(
                            "Codex rejected {method}. Recheck provider setup and conversation continuity."
                        )));
                    }
                    return frame
                        .result
                        .ok_or_else(|| unavailable("Provider response has no result."));
                }
                if frame.id.is_some() && frame.method.is_some() {
                    return Err(unavailable(
                        "Provider requested an unsupported operation during setup.",
                    ));
                }
            }
        }
        Err(unavailable(&format!(
            "Codex setup timed out waiting for {method} after {} seconds. The captured action remains retained.",
            timeout.as_secs()
        )))
    }
    pub fn receive(&self, wait: Duration) -> Result<Option<Frame>, WorkbenchError> {
        match self.receiver.recv_timeout(wait) {
            Ok(Ok(frame)) => Ok(Some(frame)),
            Ok(Err(message)) => Err(unavailable(&message)),
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                Err(unavailable("Codex exited before reporting completion."))
            }
        }
    }
    pub fn terminate(&mut self) {
        self.input.take();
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
    }
}
impl Drop for Transport {
    fn drop(&mut self) {
        if self.reader.is_some() {
            self.terminate();
        }
    }
}
pub(super) fn unavailable(message: &str) -> WorkbenchError {
    WorkbenchError::Unavailable(message.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    /// A disposable JSONL child delays setup responses without contacting a model service.
    struct DelayedProvider {
        directory: PathBuf,
    }
    impl DelayedProvider {
        fn new(delay_seconds: u64) -> Self {
            let directory =
                std::env::temp_dir().join(format!("peer-transport-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir(&directory).unwrap();
            let executable = directory.join("provider");
            std::fs::write(&executable, format!(
                "#!/bin/sh\nread -r request\nprintf '%s\\n' '{{\"id\":1,\"result\":{{}}}}'\nread -r initialized\nread -r request\nsleep {delay_seconds}\nprintf '%s\\n' '{{\"method\":\"startup/progress\",\"params\":{{}}}}' '{{\"id\":2,\"result\":{{\"ready\":true}}}}'\nread -r until_closed\n"
            )).unwrap();
            std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
            Self { directory }
        }
        fn spawn(&self, cancellation: &Cancellation) -> Transport {
            Transport::spawn(
                &self.directory.join("provider"),
                &self.directory,
                &self.directory,
                &[],
                cancellation,
            )
            .unwrap()
        }
    }
    impl Drop for DelayedProvider {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.directory).unwrap();
        }
    }

    #[test]
    fn deadlines_are_phase_specific_and_setup_timeout_names_each_phase() {
        assert_eq!(setup_timeout("initialize"), Duration::from_secs(30));
        assert_eq!(setup_timeout("config/read"), Duration::from_secs(30));
        for method in ["thread/start", "thread/resume"] {
            assert_eq!(setup_timeout(method), Duration::from_secs(300));
        }
        for method in ["initialize", "thread/start", "thread/resume"] {
            let provider = DelayedProvider::new(31);
            let mut transport = provider.spawn(&Cancellation::new());
            let error = transport
                .request_with_timeout(method, json!({}), Duration::from_millis(1))
                .unwrap_err();
            assert!(error.to_string().contains(method));
            assert_eq!(transport.next_id, 3, "timeout must not retry the RPC");
        }
    }

    #[test]
    fn durable_cancellation_checkpoint_interrupts_thread_setup() {
        let provider = DelayedProvider::new(31);
        let mut transport = provider.spawn(&Cancellation::new());
        let count = std::cell::Cell::new(0);
        let started = Instant::now();
        let error = transport
            .request_checked("thread/resume", json!({}), &|| {
                count.set(count.get() + 1);
                if count.get() > 2 {
                    {
                        let token = Cancellation::new();
                        token.cancel();
                        token.check()
                    }
                } else {
                    Ok(())
                }
            })
            .unwrap_err();
        assert!(error.to_string().contains("cancelled"));
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn setup_response_after_thirty_seconds_completes_without_resubmission() {
        let provider = DelayedProvider::new(31);
        let mut transport = provider.spawn(&Cancellation::new());
        assert_eq!(
            transport.request("thread/start", json!({})).unwrap(),
            json!({"ready":true})
        );
        assert_eq!(transport.next_id, 3);
    }

    #[test]
    fn stalled_setup_identifies_the_operation_and_remains_cancellable() {
        let provider = DelayedProvider::new(31);
        let cancellation = Cancellation::new();
        let mut transport = provider.spawn(&cancellation);
        let error = transport
            .request_with_timeout("skills/list", json!({}), Duration::from_secs(1))
            .unwrap_err();
        assert!(
            error.to_string().contains("skills/list after 1 seconds"),
            "{error}"
        );
        let cancel = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            cancellation.cancel();
        });
        let started = Instant::now();
        let error = transport.request("thread/start", json!({})).unwrap_err();
        assert!(error.to_string().contains("cancelled"), "{error}");
        assert!(started.elapsed() < Duration::from_secs(1));
        cancel.join().unwrap();
    }
}
