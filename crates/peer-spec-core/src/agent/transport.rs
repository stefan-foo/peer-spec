//! Bounded JSONL transport owns its child, reader and process group; it never exposes a listener.
use super::stop::StopCheckpoint;
use crate::WorkbenchError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::VecDeque;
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
/// Frames processed after a deadline passed before the deadline is enforced anyway. Larger than
/// the reader's queue, so every frame received before the deadline is processed first.
pub(super) const LATE_FRAME_BOUND: usize = 1024;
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
///
/// Every synchronous request observes the run's [`StopCheckpoint`] between receive waits, so a
/// stop (in-memory or durable) interrupts each setup phase that waits on this transport.
pub(super) struct Transport {
    process: ProviderProcess,
    next_id: u64,
    stop: StopCheckpoint,
    trace: super::diagnostics::StartupTrace,
    turn_submitted: bool,
    /// Frames already taken from the reader and returned by the next receives, in order.
    held: VecDeque<Frame>,
}
impl Transport {
    pub fn spawn(
        executable: &Path,
        cwd: &Path,
        scratch: &Path,
        overrides: &[(String, String)],
        stop: &StopCheckpoint,
        debug_diagnostics: bool,
    ) -> Result<Self, WorkbenchError> {
        stop.check()?;
        let mut trace = super::diagnostics::StartupTrace::new(scratch, debug_diagnostics)?;
        trace.record(
            "spawn_requested",
            json!({"executable":executable,"cwd":cwd,"scratch":scratch}),
        )?;
        let process = ProviderProcess::spawn(executable, cwd, scratch, overrides)?;
        let mut transport = Self {
            process,
            next_id: 1,
            stop: stop.clone(),
            trace,
            turn_submitted: false,
            held: VecDeque::new(),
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
    pub fn begin_request(&mut self, method: &str, params: Value) -> Result<u64, WorkbenchError> {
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
    /// Sends one setup request and waits for its response within the phase's deadline, observing
    /// the stop checkpoint between waits. Fails without retrying on rejection, timeout, stop or
    /// disconnect.
    pub fn request(&mut self, method: &str, params: Value) -> Result<Value, WorkbenchError> {
        self.request_with_timeout(method, params, setup_timeout(method))
    }
    /// [`Self::request`] with an explicit deadline.
    ///
    /// The deadline is judged only when no received provider frame is waiting (C-07): a response
    /// that arrived while this worker was busy is still processed after the deadline passed, and
    /// the request times out only once the frames already received are exhausted.
    fn request_with_timeout(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, WorkbenchError> {
        self.stop.check()?;
        let id = self.begin_request(method, params)?;
        self.await_response(id, method, Instant::now() + timeout, timeout)
    }
    /// Waits for the response to request `id`; see [`Self::request_with_timeout`].
    fn await_response(
        &mut self,
        id: u64,
        method: &str,
        deadline: Instant,
        timeout: Duration,
    ) -> Result<Value, WorkbenchError> {
        let mut next_progress = Instant::now() + Duration::from_secs(10);
        let mut drained_after_deadline = 0_usize;
        loop {
            let checkpoint_started = Instant::now();
            if let Err(error) = self.stop.check() {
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
            let now = Instant::now();
            if now >= next_progress {
                self.trace
                    .record("request_waiting", json!({"id":id,"method":method}))?;
                next_progress = now + Duration::from_secs(10);
            }
            // Past the deadline the wait is zero: only frames that already arrived are drained,
            // bounded so that a provider streaming unrelated frames cannot extend the deadline.
            let wait = deadline
                .saturating_duration_since(now)
                .min(Duration::from_millis(100));
            if wait.is_zero() {
                drained_after_deadline += 1;
                if drained_after_deadline > LATE_FRAME_BOUND {
                    break;
                }
            }
            let Some(frame) = self.receive(wait)? else {
                if Instant::now() >= deadline {
                    break;
                }
                continue;
            };
            if frame.id == Some(json!(id)) && frame.method.is_none() {
                if let Some(error) = frame.error.as_ref() {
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
        self.trace.record(
            "request_timeout",
            json!({"id":id,"method":method,"timeout_seconds":timeout.as_secs()}),
        )?;
        Err(unavailable(&format!(
            "Codex setup timed out waiting for {method} after {} seconds. The captured action remains retained.",
            timeout.as_secs()
        )))
    }
    /// Returns the next received frame, waiting at most `wait` (zero only takes a frame that has
    /// already arrived).
    pub fn receive(&mut self, wait: Duration) -> Result<Option<Frame>, WorkbenchError> {
        let received = match self.held.pop_front() {
            Some(frame) => Ok(Ok(frame)),
            None => self.process.receiver.recv_timeout(wait),
        };
        match received {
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
    /// Test support: waits until `count` frames have arrived and holds them, so a test can judge a
    /// deadline while those frames are already received but not yet processed.
    #[cfg(test)]
    pub(super) fn hold_received(&mut self, count: usize, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        while self.held.len() < count {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match self.process.receiver.recv_timeout(remaining) {
                Ok(Ok(frame)) => self.held.push_back(frame),
                Ok(Err(message)) => panic!("provider fixture failed: {message}"),
                Err(error) => panic!("provider fixture sent too few frames: {error}"),
            }
        }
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
    use crate::Cancellation;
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
            self.spawn_with(&cancellation.into())
        }
        fn spawn_with(&self, stop: &StopCheckpoint) -> Transport {
            Transport::spawn(
                &self.directory.join("provider"),
                &self.directory,
                &self.directory,
                &[],
                stop,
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
        assert!(error.to_string().contains("-32602"));
        assert!(!error.to_string().contains("SECRET"));
        transport.begin_request("thread/resume", json!({})).unwrap();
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
    fn durable_stop_interrupts_thread_setup_within_one_second() {
        let fixture = crate::review::test_support::ProposalFixture::new();
        let app = fixture.app();
        fixture.database().execute(
            "INSERT INTO agent_reservations(run_id,conversation_id,specification_id,owner_id) VALUES(?1,?2,?3,'fixture-owner')",
            rusqlite::params![fixture.run_id, fixture.conversation_id, fixture.specification_id],
        ).unwrap();
        let provider = DelayedProvider::new(31);
        let stop = StopCheckpoint::for_run(app.core.clone(), &fixture.run_id, &Cancellation::new());
        let mut transport = provider.spawn_with(&stop);
        let database = fixture.database();
        let requested = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            database
                .execute("UPDATE agent_reservations SET cancel_requested=1", [])
                .unwrap();
            Instant::now()
        });
        let error = transport.request("thread/resume", json!({})).unwrap_err();
        let observed = Instant::now();
        let requested = requested.join().unwrap();
        assert!(matches!(error, WorkbenchError::Cancelled(_)), "{error}");
        assert!(observed.duration_since(requested) <= Duration::from_secs(1));
        assert!(stop.cancellation().is_cancelled());
    }

    #[test]
    fn a_buffered_late_response_is_not_a_missed_deadline() {
        let provider = DelayedProvider::new(0);
        let mut transport = provider.spawn(&Cancellation::new());
        let id = transport.begin_request("config/read", json!({})).unwrap();
        // The response and a notification arrive while the worker is busy, after its deadline.
        transport.hold_received(2, Duration::from_secs(5));
        let deadline = Instant::now() - Duration::from_secs(1);
        assert_eq!(
            transport
                .await_response(id, "config/read", deadline, Duration::from_secs(30))
                .unwrap(),
            json!({"ready":true})
        );
        assert_eq!(
            transport.next_id, 3,
            "a late response must not cause a retry"
        );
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
