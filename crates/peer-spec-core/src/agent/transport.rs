//! Bounded JSONL transport owns its child, reader and process group; it never exposes a listener.
use crate::{Cancellation, WorkbenchError};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::{Duration, Instant};

mod process;
use process::ProviderProcess;
// Thread hydration has a separate cold-start budget from initialization and metadata.
// A late response belongs to this request, never to an automatically retried launch.
const SETUP_TIMEOUT: Duration = Duration::from_secs(30);
const THREAD_SETUP_TIMEOUT: Duration = Duration::from_secs(300);
fn setup_timeout(method: &str) -> Duration {
    match method {
        "thread/start" | "thread/resume" => THREAD_SETUP_TIMEOUT,
        _ => SETUP_TIMEOUT,
    }
}
/// Typed envelope shared by provider responses, notifications and server requests.
#[derive(Debug, Deserialize)]
pub(super) struct Frame {
    pub id: Option<Value>,
    pub method: Option<String>,
    #[serde(default)]
    pub params: Value,
    pub result: Option<Value>,
    pub error: Option<Value>,
}
/// Correlates bounded JSON-RPC requests and owns one provider process through setup and turns.
/// Process teardown also runs when setup, tracing or initialization fails.
pub(super) struct Transport {
    process: ProviderProcess,
    next_id: u64,
    cancellation: Cancellation,
    trace: super::diagnostics::StartupTrace,
    turn_submitted: bool,
    last_request_rejected: bool,
}
impl Transport {
    pub fn spawn(
        executable: &Path,
        cwd: &Path,
        scratch: &Path,
        overrides: &[(String, String)],
        cancellation: &Cancellation,
        debug_diagnostics: bool,
    ) -> Result<Self, WorkbenchError> {
        let mut trace = super::diagnostics::StartupTrace::new(scratch, debug_diagnostics)?;
        trace.record(
            "spawn_requested",
            json!({"executable":executable,"cwd":cwd,"scratch":scratch}),
        )?;
        let process = ProviderProcess::spawn(executable, cwd, scratch, overrides)?;
        let mut transport = Self {
            process,
            next_id: 1,
            cancellation: cancellation.clone(),
            trace,
            turn_submitted: false,
            last_request_rejected: false,
        };
        transport
            .trace
            .record("spawned", json!({"pid":transport.process.child.id()}))?;
        transport.request("initialize", json!({"clientInfo":{"name":"peer_spec","version":"0.1"},"capabilities":{"experimentalApi":true}}))?;
        transport.send(&json!({"method":"initialized"}))?;
        Ok(transport)
    }
    pub fn send(&mut self, value: &impl Serialize) -> Result<(), WorkbenchError> {
        self.process.send(value)
    }
    /// True only when the last synchronous request received an explicit JSON-RPC rejection.
    /// A send error, timeout, cancellation or disconnect never establishes rejected delivery.
    pub fn last_request_rejected(&self) -> bool {
        self.last_request_rejected
    }
    pub fn begin_request(&mut self, method: &str, params: Value) -> Result<u64, WorkbenchError> {
        self.last_request_rejected = false;
        let id = self.next_id;
        self.next_id += 1;
        if matches!(method, "thread/start" | "thread/resume") {
            let mut context = json!({"method":method});
            for key in [
                "cwd",
                "model",
                "threadId",
                "permissions",
                "approvalPolicy",
                "runtimeWorkspaceRoots",
                "ephemeral",
            ] {
                if let Some(value) = params.get(key) {
                    context[key] = value.clone();
                }
            }
            self.trace.record("thread_context", context)?;
        }
        self.trace
            .record("request_sending", json!({"id":id,"method":method}))?;
        self.send(&json!({"id":id,"method":method,"params":params}))?;
        self.trace
            .record("request_sent", json!({"id":id,"method":method}))?;
        if method == "turn/start" {
            self.turn_submitted = true;
        }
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
        let mut next_progress = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            let checkpoint_started = Instant::now();
            if let Err(error) = self.cancellation.check().and_then(|_| checkpoint()) {
                self.trace
                    .record("request_interrupted", json!({"id":id,"method":method}))?;
                return Err(error);
            }
            let checkpoint_ms = checkpoint_started.elapsed().as_millis();
            if checkpoint_ms >= 100 {
                self.trace.record(
                    "slow_cancellation_checkpoint",
                    json!({"id":id,"method":method,"duration_ms":checkpoint_ms}),
                )?;
            }
            if Instant::now() >= next_progress {
                self.trace
                    .record("request_waiting", json!({"id":id,"method":method}))?;
                next_progress = Instant::now() + Duration::from_secs(10);
            }
            if let Some(frame) = self.receive(Duration::from_millis(100))? {
                if frame.id == Some(json!(id)) && frame.method.is_none() {
                    if let Some(error) = frame.error.as_ref() {
                        self.last_request_rejected = true;
                        return Err(rpc_rejection(method, error));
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
        self.trace.record(
            "request_timeout",
            json!({"id":id,"method":method,"timeout_seconds":timeout.as_secs()}),
        )?;
        Err(unavailable(&format!(
            "Codex setup timed out waiting for {method} after {} seconds. The captured action remains retained.",
            timeout.as_secs()
        )))
    }
    pub fn receive(&mut self, wait: Duration) -> Result<Option<Frame>, WorkbenchError> {
        match self.process.receiver.recv_timeout(wait) {
            Ok(Ok(frame)) => {
                // Deltas and tool output are high-volume and irrelevant to startup diagnosis.
                if !self.turn_submitted
                    || frame.method.is_none()
                    || frame.method.as_deref() == Some("turn/completed")
                {
                    self.trace
                        .record("received", super::diagnostics::frame_detail(&frame))?;
                }
                Ok(Some(frame))
            }
            Ok(Err(message)) => {
                self.trace.record("transport_read_failed", json!({}))?;
                Err(unavailable(&message))
            }
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                let status = self.process.child.try_wait()?;
                let code = status.and_then(|status| status.code());
                let signal = status.and_then(|status| status.signal());
                self.trace.record(
                    "provider_disconnected",
                    json!({"exit_code":code,"signal":signal,"stderr_bytes":self.process.stderr_bytes.load(Ordering::Relaxed)}),
                )?;
                Err(unavailable(&format!(
                    "Codex disconnected before reporting completion (exit code {code:?}, signal {signal:?}). Delivery may be uncertain; the action was not retried."
                )))
            }
        }
    }
    pub fn terminate(&mut self) {
        self.process.terminate();
    }
}
/// Describes an explicit provider rejection using safe protocol metadata, never arbitrary payload text.
/// Unlike a timeout/disconnect, this response establishes that the RPC was rejected.
pub(super) fn rpc_rejection(method: &str, error: &Value) -> WorkbenchError {
    let code = error["code"].as_i64();
    let category = super::diagnostics::rpc_error_category(code);
    unavailable(&format!(
        "Codex rejected {method}: {category} (RPC code {code:?}). The request was not retried."
    ))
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
                false,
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
    fn explicit_rejection_is_distinct_from_the_next_unacknowledged_request() {
        let provider = DelayedProvider::new(0);
        std::fs::write(
            provider.directory.join("provider"),
            r#"#!/bin/sh
read -r request
printf '%s\n' '{"id":1,"result":{}}'
read -r initialized
read -r request
printf '%s\n' '{"id":2,"error":{"code":-32602,"message":"SECRET"}}'
read -r request
read -r until_closed
"#,
        )
        .unwrap();
        let mut transport = provider.spawn(&Cancellation::new());
        let error = transport.request("thread/resume", json!({})).unwrap_err();
        assert!(transport.last_request_rejected());
        assert!(error.to_string().contains("-32602"));
        assert!(!error.to_string().contains("SECRET"));
        transport.begin_request("thread/resume", json!({})).unwrap();
        assert!(!transport.last_request_rejected());
    }

    #[test]
    fn provider_unblocks_child_exit_signal_without_changing_parent_mask() {
        // A dedicated thread contains the simulated Dispatch signal mask, even on panic.
        std::thread::spawn(|| {
            let provider = DelayedProvider::new(0);
            std::fs::write(
                provider.directory.join("provider"),
                r#"#!/opt/homebrew/bin/python3
import json, signal, sys
for line in sys.stdin:
    request = json.loads(line)
    if 'id' in request:
        mask = signal.pthread_sigmask(signal.SIG_BLOCK, [])
        print(json.dumps({'id': request['id'], 'result': {
            'child_exit_blocked': signal.SIGCHLD in mask,
            'user_signal_blocked': signal.SIGUSR1 in mask}}), flush=True)
"#,
            )
            .unwrap();
            // SAFETY: these initialized signal sets affect only this disposable test thread.
            unsafe {
                let mut mask = std::mem::zeroed();
                assert_eq!(libc::sigemptyset(&mut mask), 0);
                assert_eq!(libc::sigaddset(&mut mask, libc::SIGCHLD), 0);
                assert_eq!(libc::sigaddset(&mut mask, libc::SIGUSR1), 0);
                assert_eq!(
                    libc::pthread_sigmask(libc::SIG_BLOCK, &mask, std::ptr::null_mut()),
                    0
                );
            }
            let mut transport = provider.spawn(&Cancellation::new());
            let result = transport.request("thread/start", json!({})).unwrap();
            assert_eq!(result["child_exit_blocked"], false);
            assert_eq!(result["user_signal_blocked"], true);
            // SAFETY: querying the calling thread's mask writes to a valid signal set.
            unsafe {
                let mut mask = std::mem::zeroed();
                assert_eq!(
                    libc::pthread_sigmask(libc::SIG_BLOCK, std::ptr::null(), &mut mask),
                    0
                );
                assert_eq!(libc::sigismember(&mask, libc::SIGCHLD), 1);
                assert_eq!(libc::sigismember(&mask, libc::SIGUSR1), 1);
            }
        })
        .join()
        .unwrap();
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
