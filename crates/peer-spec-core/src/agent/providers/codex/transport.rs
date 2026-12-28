//! Bounded JSONL transport owns its child, reader and process group; it never exposes a listener.
use crate::WorkbenchError;
use crate::agent::{AgentRun, stop::StopCheckpoint, unavailable};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashSet, VecDeque};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::json_process::JsonProcess;
// Thread hydration has a separate cold-start budget from initialization and metadata.
// A late response belongs to this request, never to an automatically retried launch.
const SETUP_TIMEOUT: Duration = Duration::from_secs(30);
const THREAD_SETUP_TIMEOUT: Duration = Duration::from_secs(300);
/// The account reads of Refresh limits are short metadata requests (SPEC-012 D5).
const LIMITS_READ_TIMEOUT: Duration = Duration::from_secs(15);
/// The enforcement probe's `command/exec` (`policy::run_probe`) bounds its command at 30 seconds,
/// and on Windows Codex first sets up its elevated sandbox for the probe's new folders (access
/// entries, the sandbox helper). That took 5 to 9 seconds on an idle machine and over 30 seconds
/// on a busy one (Codex 0.160.0), so the response may come after the command's own bound.
const COMMAND_EXEC_TIMEOUT: Duration = Duration::from_secs(120);
/// Frames processed after a deadline passed before the deadline is enforced anyway. Larger than
/// the reader's queue, so every frame received before the deadline is processed first.
pub(in crate::agent) const LATE_FRAME_BOUND: usize = 1024;
fn setup_timeout(method: &str) -> Duration {
    match method {
        "thread/start" | "thread/resume" | "thread/fork" => THREAD_SETUP_TIMEOUT,
        "account/read" | "account/rateLimits/read" => LIMITS_READ_TIMEOUT,
        "command/exec" => COMMAND_EXEC_TIMEOUT,
        _ => SETUP_TIMEOUT,
    }
}

/// Builds an independently launched app-server. A Codex desktop shell can inherit its Core
/// registration marker, but this child has no registered app identity. Keeping that marker makes
/// Codex refuse even sandboxed `command/exec` calls; the ordinary elevated sandbox and the
/// configured permission profile still apply when it is removed.
fn app_server_command(
    executable: &Path,
    overrides: &[(String, String)],
    environment: &[(&str, String)],
) -> Command {
    let mut command = Command::new(executable);
    command.args(["app-server", "--stdio"]);
    for (key, value) in overrides {
        command.arg("-c").arg(format!("{key}={value}"));
    }
    command.envs(environment.iter().map(|(name, value)| (name, value)));
    #[cfg(windows)]
    command.env_remove("CODEX_WINDOWS_REGISTERED_CORE");
    command
}
/// Typed envelope shared by provider responses, notifications and server requests.
#[derive(Debug, Deserialize)]
pub(in crate::agent) struct Frame {
    pub id: Option<Value>,
    pub method: Option<String>,
    #[serde(default)]
    pub params: Value,
    pub result: Option<Value>,
    pub error: Option<Value>,
}
/// The answer to a setup request ([`Transport::request_or_rejection`]).
pub(in crate::agent) enum SetupResponse {
    /// The request's result.
    Accepted(Value),
    /// The provider's JSON-RPC error answer: it refused the request before any result.
    Rejected(Value),
}
/// Correlates bounded JSON-RPC requests and owns one provider process through setup and turns.
/// Process teardown also runs when setup, tracing or initialization fails.
///
/// Every synchronous request observes the run's [`StopCheckpoint`] between receive waits, so a
/// stop (in-memory or durable) interrupts each setup phase that waits on this transport.
pub(in crate::agent) struct Transport {
    process: JsonProcess<Frame>,
    next_id: u64,
    stop: StopCheckpoint,
    trace: super::diagnostics::StartupTrace,
    turn_submitted: bool,
    /// Commands still awaiting exit evidence. None means the process may have
    /// independent work that cannot safely be kept alive after the turn.
    pending_commands: Option<HashSet<String>>,
    /// Frames already taken from the reader and returned by the next receives, in order.
    held: VecDeque<Frame>,
    /// The `userAgent` Codex reported when it initialized (`codex_cli_rs/0.130.0 (...)`).
    user_agent: Option<String>,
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
        Self::spawn_with_environment(
            executable,
            cwd,
            scratch,
            scratch,
            overrides,
            &[],
            stop,
            debug_diagnostics,
        )
    }

    /// [`Self::spawn`] with `environment` added to the app server's environment (a secret its
    /// configuration names, which must not be on its command line). The trace never records it.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_with_environment(
        executable: &Path,
        cwd: &Path,
        scratch: &Path,
        trace_directory: &Path,
        overrides: &[(String, String)],
        environment: &[(&str, String)],
        stop: &StopCheckpoint,
        debug_diagnostics: bool,
    ) -> Result<Self, WorkbenchError> {
        stop.check()?;
        let mut trace = super::diagnostics::StartupTrace::new(trace_directory, debug_diagnostics)?;
        trace.record(
            "spawn_requested",
            json!({"executable":executable,"cwd":cwd,"scratch":scratch}),
        )?;
        let command = app_server_command(executable, overrides, environment);
        let process = JsonProcess::spawn(command, cwd, scratch, "ChatGPT")?;
        let mut transport = Self {
            process,
            next_id: 1,
            stop: stop.clone(),
            trace,
            turn_submitted: false,
            pending_commands: Some(HashSet::new()),
            held: VecDeque::new(),
            user_agent: None,
        };
        transport.trace.record(
            "spawned",
            json!({"pid":transport.process.tree.child().id()}),
        )?;
        let initialized = transport.request("initialize", json!({"clientInfo":{"name":"peer_spec","version":"0.1"},"capabilities":{"experimentalApi":true}}))?;
        transport.user_agent = initialized
            .get("userAgent")
            .and_then(Value::as_str)
            .map(str::to_owned);
        transport.send(&json!({"method":"initialized"}))?;
        Ok(transport)
    }

    /// Release the run's stop reservation (which owns an Arc to the workbench)
    /// and its diagnostic file before the process returns to the workbench.
    pub(super) fn park(&mut self) {
        self.stop = StopCheckpoint::from(&crate::Cancellation::new());
        self.trace = super::diagnostics::StartupTrace::disabled();
    }

    /// Whether the provider process still runs, so a request can reach it.
    pub(super) fn running(&mut self) -> bool {
        matches!(self.process.tree.child_mut().try_wait(), Ok(None))
    }

    /// Late status notifications are harmless. Unexpected traffic, requests or
    /// a dead pipe require a fresh connection before another message is sent.
    pub(super) fn idle(&mut self) -> bool {
        if !self
            .pending_commands
            .as_ref()
            .is_some_and(HashSet::is_empty)
            || !self.held.is_empty()
            || !self.running()
        {
            return false;
        }
        for _ in 0..LATE_FRAME_BOUND {
            match self.process.receiver.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return true,
                Ok(Ok(frame)) if frame.id.is_none() => match frame.method.as_deref() {
                    Some("thread/status/changed") if frame.params["status"]["type"] == "idle" => {}
                    Some(
                        "account/rateLimits/updated"
                        | "thread/tokenUsage/updated"
                        | "thread/name/updated",
                    ) => {}
                    _ => return false,
                },
                _ => return false,
            }
        }
        false
    }

    /// A terminal answer alone does not prove an interactive shell or a
    /// delegated agent has stopped. Retire the tree if work may outlive it.
    fn observe_work(&mut self, method: &str, item: &Value) {
        let Some(pending) = &mut self.pending_commands else {
            return;
        };
        match item["type"].as_str() {
            Some("commandExecution") => {
                let id = item["id"]
                    .as_str()
                    .filter(|id| !id.is_empty() && id.len() <= 1024);
                match (method, id) {
                    ("item/started", Some(id)) if pending.len() < 1024 => {
                        pending.insert(id.to_owned());
                    }
                    ("item/completed", Some(id)) if item["exitCode"].is_number() => {
                        pending.remove(id);
                    }
                    _ => self.pending_commands = None,
                }
            }
            Some("collabAgentToolCall") => self.pending_commands = None,
            _ => {}
        }
    }

    /// Keep the connection's request sequence, but use this run's cancellation
    /// token and write diagnostics only into this run's private scratch.
    pub(super) fn begin_run(
        &mut self,
        stop: &StopCheckpoint,
        scratch: &Path,
        debug: bool,
    ) -> Result<(), WorkbenchError> {
        stop.check()?;
        self.stop = stop.clone();
        self.turn_submitted = false;
        self.trace = super::diagnostics::StartupTrace::new(scratch, debug)?;
        self.trace.record(
            "process_reused",
            json!({"pid":self.process.tree.child().id()}),
        )
    }
    /// The Codex version in the `userAgent` it reported when it initialized, if it reported one.
    pub fn version(&self) -> Option<String> {
        self.user_agent
            .as_deref()
            .and_then(super::executable::version_from_user_agent)
    }
    /// Writes one frame to the provider within the input deadline; a stop during the wait
    /// interrupts it (see [`JsonProcess::send`]).
    pub fn send(&mut self, value: &impl Serialize) -> Result<(), WorkbenchError> {
        self.process.send(value, self.stop.cancellation())
    }
    pub fn begin_request(&mut self, method: &str, params: Value) -> Result<u64, WorkbenchError> {
        let id = self.next_id;
        self.next_id += 1;
        if matches!(method, "thread/start" | "thread/resume" | "thread/fork") {
            let mut context = json!({"method":method});
            for key in [
                "cwd",
                "model",
                "threadId",
                "permissions",
                "approvalPolicy",
                "approvalsReviewer",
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
    /// disconnect. A short RPC timeout can be retried by the run owner. Exhausting the sandbox
    /// check or thread-opening budget requires a manual retry.
    pub fn request(&mut self, method: &str, params: Value) -> Result<Value, WorkbenchError> {
        self.request_with_timeout(method, params, setup_timeout(method))
    }
    /// [`Self::request`] that returns the provider's explicit rejection (a JSON-RPC error answer
    /// to the request) as [`SetupResponse::Rejected`] instead of an error, for a caller that
    /// continues differently then (a side chat's `thread/fork`, SPEC-033 REQ-255.4). A timeout,
    /// a stop or a disconnect stays an error: none of them is an explicit answer.
    pub fn request_or_rejection(
        &mut self,
        method: &str,
        params: Value,
    ) -> Result<SetupResponse, WorkbenchError> {
        self.stop.check()?;
        let id = self.begin_request(method, params)?;
        let timeout = setup_timeout(method);
        self.await_setup_response(id, method, Instant::now() + timeout, timeout)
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
        match self.await_setup_response(id, method, deadline, timeout)? {
            SetupResponse::Accepted(result) => Ok(result),
            SetupResponse::Rejected(error) => Err(rpc_rejection(method, &error)),
        }
    }
    /// [`Self::await_response`] with the provider's explicit rejection returned as such.
    fn await_setup_response(
        &mut self,
        id: u64,
        method: &str,
        deadline: Instant,
        timeout: Duration,
    ) -> Result<SetupResponse, WorkbenchError> {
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
                if let Some(error) = frame.error {
                    return Ok(SetupResponse::Rejected(error));
                }
                return frame
                    .result
                    .map(SetupResponse::Accepted)
                    .ok_or_else(|| unavailable("Provider response has no result."));
            }
            // A server request (an MCP server's elicitation while a thread resumes) is answered as
            // the turn loop answers it, and the wait for the pending response continues.
            if let (Some(request), Some(callback)) = (&frame.id, frame.method.as_deref()) {
                self.send(&super::approvals::refusal(request, callback))?;
            }
        }
        self.trace.record(
            "request_timeout",
            json!({"id":id,"method":method,"timeout_seconds":timeout.as_secs()}),
        )?;
        // Only the preflight probe uses command/exec. Replaying the run here can leave
        // the person waiting on a second Windows sandbox setup before any model call.
        if method == "command/exec" {
            return Err(WorkbenchError::ProviderSetupRequired(format!(
                "Codex timed out checking its sandbox ({method}) after {} seconds. No agent turn was started. Check the sandbox setup for the Codex installation selected in Settings → Providers, then retry.",
                timeout.as_secs()
            )));
        }
        if matches!(method, "thread/start" | "thread/resume" | "thread/fork") {
            // Nothing was sent to the agent yet, so another attempt cannot repeat work.
            return Err(crate::agent::turn_failure(
                crate::TurnFailureKind::Transient,
                &format!(
                    "Codex timed out opening the session ({method}) after {} seconds, before the new turn was sent. If this repeats, check the Codex installation in Settings → Providers.",
                    timeout.as_secs()
                ),
            ));
        }
        Err(crate::agent::turn_failure(
            crate::TurnFailureKind::Transient,
            &format!(
                "ChatGPT setup timed out waiting for {method} after {} seconds. The captured action remains retained.",
                timeout.as_secs()
            ),
        ))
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
                if let Some(method @ ("item/started" | "item/completed")) = frame.method.as_deref()
                {
                    self.observe_work(method, &frame.params["item"]);
                }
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
                let status = self.process.tree.child_mut().try_wait()?;
                let code = status.and_then(|status| status.code());
                let signal = status.and_then(|status| crate::platform::exit_signal(&status));
                self.trace.record(
                    "provider_disconnected",
                    json!({"exit_code":code,"signal":signal,"stderr_bytes":self.process.stderr_bytes.load(Ordering::Relaxed)}),
                )?;
                Err(unavailable(&format!(
                    "ChatGPT disconnected before reporting completion (exit code {code:?}, signal {signal:?}). Delivery may be uncertain; the action was not retried."
                )))
            }
        }
    }
    /// Tears the provider down within bounded waits (see [`JsonProcess::terminate`]) and
    /// traces any part of the teardown that had to be detached.
    pub fn terminate(&mut self) {
        self.process.terminate();
        let detached = std::mem::take(&mut self.process.teardown_incomplete);
        if !detached.is_empty() {
            // Teardown runs on failure paths too; a trace write error cannot change its outcome.
            let _ = self
                .trace
                .record("teardown_incomplete", json!({"detached": detached}));
        }
    }
    /// Test support: waits until `count` frames have arrived and holds them, so a test can judge a
    /// deadline while those frames are already received but not yet processed.
    #[cfg(test)]
    pub(in crate::agent) fn hold_received(&mut self, count: usize, timeout: Duration) {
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
pub(in crate::agent) fn rpc_rejection(method: &str, error: &Value) -> WorkbenchError {
    if method == "command/exec" && registered_core_refusal(error) {
        return unavailable(
            "Codex's Windows sandbox received a desktop-only registration for an independent agent process. Update or restart PeerSpec, then retry. No agent turn was started.",
        );
    }
    let code = error["code"].as_i64();
    let category = super::diagnostics::rpc_error_category(code);
    let guidance = error_guidance(error)
        .or_else(|| error_guidance(&error["data"]))
        .unwrap_or("");
    let code = code.map_or_else(String::new, |code| format!(" (RPC code {code})"));
    unavailable(format!("ChatGPT rejected {method}: {category}{code}. {guidance}").trim())
}

fn registered_core_refusal(error: &Value) -> bool {
    error["message"]
        .as_str()
        .is_some_and(|message| message.contains("registered Core launch requires an installed app"))
}

/// Only a generic internal rejection of the disposable command qualifies for another preflight.
/// Explicit setup and provider classifications retain their original guidance.
pub(super) fn probe_internal_failure(error: &Value) -> bool {
    error["code"].as_i64() == Some(-32603)
        && !registered_core_refusal(error)
        && error["codexErrorInfo"].is_null()
        && error["data"]["codexErrorInfo"].is_null()
}

/// Recognizes only a model-capacity refusal. Its bounded message belongs to the run's
/// user-facing evidence, never the diagnostics stream or arbitrary additional details.
pub(super) fn capacity_message(error: &Value) -> Option<String> {
    let message = error["message"].as_str()?;
    if message.is_empty()
        || message.len() > 8192
        || message
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return None;
    }
    let lower = message.to_ascii_lowercase();
    (lower.contains("model") && lower.contains("at capacity")).then(|| message.to_owned())
}

/// The guidance for a connection that ended without an HTTP status that says more.
pub(super) const CONNECTION_LOST: &str =
    "ChatGPT lost its connection before the turn completed. Check your connection, then try again.";

/// The connection categories of `codexErrorInfo` that carry the HTTP status of the failure.
const CONNECTION_CATEGORIES: [&str; 4] = [
    "httpConnectionFailed",
    "responseStreamConnectionFailed",
    "responseStreamDisconnected",
    "responseTooManyFailedAttempts",
];

/// Whether `error` (a turn error, or an RPC rejection's error with its `data`) says Codex could
/// not authenticate: an expired or missing sign-in, which every next turn repeats until the
/// person signs in again.
pub(super) fn authentication_failed(error: &Value) -> bool {
    [error, &error["data"]].into_iter().any(|error| {
        let info = &error["codexErrorInfo"];
        info.as_str() == Some("unauthorized")
            || CONNECTION_CATEGORIES
                .iter()
                .any(|category| info[*category]["httpStatusCode"].as_u64() == Some(401))
    })
}

/// Whether `error` says the request failed for a reason that may pass: the connection was lost,
/// or the service was overloaded, failing or rate limited. An exhausted allowance, a refused
/// access or request and an unknown category are not: the next attempt would fail the same way.
pub(super) fn may_pass(error: &Value) -> bool {
    let info = &error["codexErrorInfo"];
    if let Some(category) = info.as_str() {
        return matches!(
            category,
            "serverOverloaded" | "internalServerError" | "flexUnavailable" | "rateLimitExceeded"
        );
    }
    CONNECTION_CATEGORIES
        .iter()
        .filter_map(|category| info.get(category).and_then(Value::as_object))
        .any(
            |detail| match detail.get("httpStatusCode").and_then(Value::as_u64) {
                None => true,
                Some(status) => matches!(status, 408 | 429 | 500..=599),
            },
        )
}

/// Whether `error` names no category. Codex reports a stream it could not reconnect this way.
pub(super) fn uncategorized(error: &Value) -> bool {
    let info = &error["codexErrorInfo"];
    info.is_null() || info == "other"
}

/// A full native session cannot take the next discussion turn. The failed action may already
/// have executed, so keep it separate from pre-delivery refusals eligible for automatic retry.
pub(super) fn classified(
    run: &mut AgentRun,
    failure: WorkbenchError,
    error: &Value,
) -> WorkbenchError {
    if [error, &error["data"]]
        .into_iter()
        .any(|part| part["codexErrorInfo"] == "contextWindowExceeded")
    {
        run.context_refused = true;
    }
    if authentication_failed(error) {
        crate::agent::setup_failure(failure)
    } else {
        failure
    }
}

/// The guidance for a failed turn: [`error_guidance`], else a generic account and configuration hint.
pub(super) fn turn_failure_guidance(error: &Value) -> &'static str {
    error_guidance(error)
        .unwrap_or("Check the agent’s account and configuration before trying again.")
}

/// Names only documented error categories and HTTP statuses. Provider messages, additional
/// details, credentials and source never enter retained diagnostics through this projection.
pub(super) fn error_guidance(error: &Value) -> Option<&'static str> {
    let info = &error["codexErrorInfo"];
    if let Some(category) = info.as_str() {
        return match category {
            "unauthorized" => {
                Some("ChatGPT could not authenticate. Sign in to ChatGPT again, then retry.")
            }
            "usageLimitExceeded" | "sessionBudgetExceeded" => Some(
                "ChatGPT’s usage limit was reached. Check your account limits and retry when allowance is available.",
            ),
            "rateLimitExceeded" => Some("ChatGPT is rate limited. Wait before trying again."),
            "contextWindowExceeded" => Some("The agent context is full."),
            "serverOverloaded" | "internalServerError" | "flexUnavailable" => {
                Some("The ChatGPT service is temporarily unavailable. Try again later.")
            }
            "sandboxError" => {
                Some("ChatGPT’s sandbox could not run this turn. Check the agent setup in Settings.")
            }
            "badRequest" => {
                Some("ChatGPT refused the turn’s configuration. Check the model and agent settings.")
            }
            _ => None,
        };
    }
    for category in CONNECTION_CATEGORIES {
        if let Some(detail) = info.get(category).and_then(Value::as_object) {
            return Some(match detail.get("httpStatusCode").and_then(Value::as_u64) {
                Some(401) => "ChatGPT could not authenticate. Sign in to ChatGPT again, then retry.",
                Some(403) => {
                    "The ChatGPT service refused access. Check your account’s access to the selected model."
                }
                Some(429) => {
                    "ChatGPT is rate limited. Check your account limits and wait before trying again."
                }
                Some(500..=599) => "The ChatGPT service is temporarily unavailable. Try again later.",
                _ => CONNECTION_LOST,
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Cancellation;
    use crate::test_support::fake_provider;
    use std::path::PathBuf;

    #[cfg(windows)]
    #[test]
    fn an_independent_app_server_does_not_inherit_codex_desktop_registration() {
        let parent_marker = std::env::var_os("CODEX_WINDOWS_REGISTERED_CORE");
        let command = app_server_command(
            Path::new("codex.exe"),
            &[],
            &[
                ("CODEX_WINDOWS_REGISTERED_CORE", "1".into()),
                ("CODEX_WINDOWS_SANDBOX_PACKAGE_FAMILY", "package".into()),
                ("PEER_SPEC_TOOLS_TOKEN", "token".into()),
            ],
        );
        let environment: std::collections::BTreeMap<_, _> = command.get_envs().collect();
        assert_eq!(
            environment.get(std::ffi::OsStr::new("CODEX_WINDOWS_REGISTERED_CORE")),
            Some(&None)
        );
        for (name, value) in [
            ("CODEX_WINDOWS_SANDBOX_PACKAGE_FAMILY", "package"),
            ("PEER_SPEC_TOOLS_TOKEN", "token"),
        ] {
            assert_eq!(
                environment.get(std::ffi::OsStr::new(name)),
                Some(&Some(std::ffi::OsStr::new(value)))
            );
        }
        assert_eq!(
            std::env::var_os("CODEX_WINDOWS_REGISTERED_CORE"),
            parent_marker
        );
    }

    #[test]
    fn a_registered_core_preflight_refusal_names_the_startup_problem_without_raw_payload() {
        let error = json!({
            "code": -32603,
            "message": "exec failed: windows sandbox: registered Core launch requires an installed app",
            "data": {"detail": "SECRET"}
        });
        let message = rpc_rejection("command/exec", &error).to_string();
        assert!(message.contains("desktop-only registration"));
        assert!(message.contains("No agent turn was started"));
        assert!(!message.contains("SECRET"));
        assert!(
            !rpc_rejection("thread/start", &error)
                .to_string()
                .contains("No agent turn was started")
        );
    }

    #[cfg(windows)]
    #[test]
    fn the_spawned_app_server_has_no_inherited_desktop_registration() {
        const ROLE: &str = "PEER_SPEC_CODEX_ENV_FIXTURE";
        if std::env::var_os(ROLE).is_none() {
            let output = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "agent::providers::codex::transport::tests::the_spawned_app_server_has_no_inherited_desktop_registration",
                    "--nocapture",
                ])
                .env(ROLE, "parent")
                .env("CODEX_WINDOWS_REGISTERED_CORE", "1")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stdout)
            );
            return;
        }
        assert!(std::env::var_os("CODEX_WINDOWS_REGISTERED_CORE").is_some());
        let directory = std::env::temp_dir().join(format!("codex-env-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&directory).unwrap();
        let executable = fake_provider::install(
            &directory,
            "provider",
            &json!({"rules": [
                {"method":"initialize", "steps":[{"respond":{}}]},
                {"method":"fixture/environment", "steps":[{"respond_env_presence":[
                    "CODEX_WINDOWS_REGISTERED_CORE", ROLE
                ]}]}
            ]}),
        );
        let mut transport = Transport::spawn(
            &executable,
            &directory,
            &directory,
            &[],
            &StopCheckpoint::from(&Cancellation::new()),
            false,
        )
        .unwrap();
        assert_eq!(
            transport.request("fixture/environment", json!({})).unwrap(),
            json!({"CODEX_WINDOWS_REGISTERED_CORE": false, (ROLE): true})
        );
        drop(transport);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn capacity_message_retains_only_bounded_model_capacity_errors() {
        let message = "The model `gpt-fixture` is currently at capacity. Please try again later.";
        assert_eq!(
            capacity_message(&json!({"message":message})).as_deref(),
            Some(message)
        );
        for error in [
            json!({"message":"SECRET","codexErrorInfo":"serverOverloaded"}),
            json!({"message":"Rate limit exceeded for model fixture"}),
            json!({"message":format!("model at capacity {}", "x".repeat(8192))}),
            json!({"message":"model at capacity\u{1b}[2J"}),
        ] {
            assert_eq!(capacity_message(&error), None);
        }
    }

    #[test]
    fn codex_error_guidance_keeps_safe_categories_without_private_payloads() {
        let fixture = crate::review::test_support::ProposalFixture::new();
        let app = fixture.app();
        let mut run = app.agent_run(&fixture.run_id).unwrap();
        for (info, expected) in [
            (json!("unauthorized"), "Sign in to ChatGPT again"),
            (json!("usageLimitExceeded"), "usage limit was reached"),
            (json!("rateLimitExceeded"), "rate limited"),
            (json!("contextWindowExceeded"), "agent context is full"),
            (
                json!({"httpConnectionFailed":{"httpStatusCode":401}}),
                "Sign in to ChatGPT again",
            ),
            (
                json!({"responseStreamDisconnected":{"httpStatusCode":429}}),
                "rate limited",
            ),
            (
                json!({"responseStreamConnectionFailed":{"httpStatusCode":503}}),
                "temporarily unavailable",
            ),
            (
                json!({"responseTooManyFailedAttempts":{"httpStatusCode":null}}),
                "lost its connection",
            ),
        ] {
            let error =
                json!({"codexErrorInfo":info,"message":"SECRET","additionalDetails":"SECRET"});
            let guidance = error_guidance(&error).unwrap();
            assert!(guidance.contains(expected), "{guidance}");
            assert!(!guidance.contains("SECRET"));
            let rejected =
                rpc_rejection("turn/start", &json!({"code":-32000,"data":error})).to_string();
            assert!(rejected.contains(expected), "{rejected}");
            assert!(!rejected.contains("SECRET"));
        }
        for (error, signed_out) in [
            (json!({"codexErrorInfo":"unauthorized"}), true),
            (
                json!({"code":-32000,"data":{"codexErrorInfo":{"responseStreamConnectionFailed":{"httpStatusCode":401}}}}),
                true,
            ),
            (json!({"codexErrorInfo":"rateLimitExceeded"}), false),
            (
                json!({"codexErrorInfo":{"httpConnectionFailed":{"httpStatusCode":429}}}),
                false,
            ),
        ] {
            assert_eq!(authentication_failed(&error), signed_out, "{error}");
            let code = classified(&mut run, rpc_rejection("turn/start", &error), &error).code();
            assert_eq!(code == "turn_provider_setup", signed_out, "{error}: {code}");
        }
        assert!(!run.context_refused);
        let status = |status: Value| json!({"httpConnectionFailed":{"httpStatusCode":status}});
        for (info, passes) in [
            (json!("serverOverloaded"), true),
            (json!("internalServerError"), true),
            (json!("rateLimitExceeded"), true),
            (status(Value::Null), true),
            (status(json!(429)), true),
            (status(json!(503)), true),
            (status(json!(401)), false),
            (status(json!(403)), false),
            (json!("unauthorized"), false),
            (json!("usageLimitExceeded"), false),
            (json!("sessionBudgetExceeded"), false),
            (json!("contextWindowExceeded"), false),
            (json!("badRequest"), false),
            (json!("sandboxError"), false),
            (json!("other"), false),
            (Value::Null, false),
        ] {
            assert_eq!(may_pass(&json!({"codexErrorInfo":info})), passes, "{info}");
        }
        let overflow = json!({"code":-32000,"data":{"codexErrorInfo":"contextWindowExceeded"}});
        let failure = classified(&mut run, rpc_rejection("turn/start", &overflow), &overflow);
        assert!(run.context_refused);
        assert!(!crate::agent::RunFailureKind::of(&failure).retries_automatically());
        for error in [
            json!({"message":"unauthorized SECRET"}),
            json!({"codexErrorInfo":"unknown SECRET"}),
            json!({"codexErrorInfo":{"other":{"httpStatusCode":401,"token":"SECRET"}}}),
            json!({"codexErrorInfo":{"httpConnectionFailed":"SECRET"}}),
        ] {
            assert!(error_guidance(&error).is_none());
            assert!(
                !rpc_rejection("turn/start", &error)
                    .to_string()
                    .contains("SECRET")
            );
        }
    }

    /// A disposable JSONL child delays setup responses without contacting a model service.
    struct DelayedProvider {
        directory: PathBuf,
        executable: PathBuf,
    }
    impl DelayedProvider {
        /// Answers the first request (`initialize`), then the first request after
        /// `initialized` after `delay_seconds` with a progress notification and
        /// `{"ready":true}`. Later requests are read and never answered.
        fn new(delay_seconds: u64) -> Self {
            Self::with_requests(json!([
                {"sleep_ms": delay_seconds * 1000},
                {"emit": {"method": "startup/progress", "params": {}}},
                {"respond": {"ready": true}}
            ]))
        }
        /// Answers the first request, skips `initialized`, then runs `steps` for the next
        /// request, whatever its method.
        fn with_requests(steps: Value) -> Self {
            let directory =
                std::env::temp_dir().join(format!("peer-transport-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir(&directory).unwrap();
            let mut start = vec![
                json!({"read": "frame"}),
                json!({"respond": {}}),
                json!({"read": true}),
                json!({"read": "frame"}),
            ];
            start.extend(steps.as_array().unwrap().iter().cloned());
            let requests = directory.join("requests.jsonl");
            let executable = fake_provider::install(
                &directory,
                "provider",
                &json!({"start": start, "requests": requests, "default": []}),
            );
            Self {
                directory,
                executable,
            }
        }
        /// Every line the provider read, in order.
        fn requests(&self) -> Vec<Value> {
            std::fs::read_to_string(self.directory.join("requests.jsonl"))
                .unwrap()
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect()
        }
        fn spawn(&self, cancellation: &Cancellation) -> Transport {
            self.spawn_with(&cancellation.into())
        }
        fn spawn_with(&self, stop: &StopCheckpoint) -> Transport {
            Transport::spawn(
                &self.executable,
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
    fn a_terminal_answer_cannot_park_an_open_command_or_delegated_agent() {
        let provider = DelayedProvider::with_requests(json!([]));
        let mut transport = provider.spawn(&Cancellation::new());
        let mut item = json!({"type":"commandExecution","id":"shell"});
        transport.observe_work("item/started", &item);
        assert!(!transport.idle());
        item["exitCode"] = json!(0);
        transport.observe_work("item/completed", &item);
        assert!(transport.idle());
        transport.observe_work("item/started", &json!({"type":"collabAgentToolCall"}));
        assert!(!transport.idle());
    }

    #[test]
    fn a_late_request_or_a_dead_server_cannot_be_reused_for_another_turn() {
        let provider = DelayedProvider::with_requests(json!([
            {"respond": {"ready":true}},
            {"emit":{"method":"item/commandExecution/requestApproval","id":71,"params":{}}}
        ]));
        let mut transport = provider.spawn(&Cancellation::new());
        transport.request("thread/resume", json!({})).unwrap();
        transport.hold_received(1, Duration::from_secs(5));
        assert!(!transport.idle());
        transport.terminate();
        assert!(!transport.idle());
    }

    #[test]
    fn explicit_rejection_is_distinct_from_the_next_unacknowledged_request() {
        let provider = DelayedProvider::with_requests(
            json!([{"error": {"code": -32602, "message": "SECRET"}}]),
        );
        let mut transport = provider.spawn(&Cancellation::new());
        let error = transport.request("thread/resume", json!({})).unwrap_err();
        assert!(error.to_string().contains("-32602"));
        assert!(!error.to_string().contains("SECRET"));
        transport.begin_request("thread/resume", json!({})).unwrap();
    }

    #[test]
    fn a_server_request_during_setup_is_answered_and_the_wait_continues() {
        // An MCP server asks for a form while the thread resumes, then Codex sends another callback.
        let provider = DelayedProvider::with_requests(json!([
            {"emit": {"id": 50, "method": "mcpServer/elicitation/request", "params": {}}},
            {"emit": {"id": 51, "method": "fixture/unknownCallback", "params": {}}},
            {"read": true},
            {"read": true},
            {"respond": {"ready": true}}
        ]));
        let mut transport = provider.spawn(&Cancellation::new());
        assert_eq!(
            transport
                .request_with_timeout("thread/resume", json!({}), Duration::from_secs(10))
                .unwrap(),
            json!({"ready":true})
        );
        let requests = provider.requests();
        let answer = |id: u64| {
            requests
                .iter()
                .find(|frame| frame["id"] == id && frame.get("method").is_none())
                .unwrap_or_else(|| panic!("request {id} was not answered: {requests:?}"))
        };
        assert_eq!(answer(50)["result"], json!({"action":"decline"}));
        assert_eq!(answer(51)["error"]["code"], -32601);
        assert_eq!(transport.next_id, 3, "the setup request is not resent");
    }

    #[cfg(unix)] // Unix-only: Windows has no signal masks to inherit.
    #[test]
    fn provider_unblocks_child_exit_signal_without_changing_parent_mask() {
        use crate::platform::fixtures;
        // A dedicated thread contains the simulated Dispatch signal mask, even on panic.
        std::thread::spawn(|| {
            let provider = DelayedProvider::with_requests(json!([{"respond_signal_mask": true}]));
            // The blocked signals affect only this disposable test thread.
            fixtures::block_child_exit_and_user_signals();
            let mut transport = provider.spawn(&Cancellation::new());
            let result = transport.request("thread/start", json!({})).unwrap();
            assert_eq!(result["child_exit_blocked"], false);
            assert_eq!(result["user_signal_blocked"], true);
            assert_eq!(
                fixtures::child_exit_and_user_signals_blocked(),
                (true, true)
            );
        })
        .join()
        .unwrap();
    }

    #[test]
    fn deadlines_are_phase_specific_and_setup_timeout_names_each_phase() {
        assert_eq!(setup_timeout("initialize"), Duration::from_secs(30));
        assert_eq!(setup_timeout("config/read"), Duration::from_secs(30));
        assert_eq!(setup_timeout("account/read"), Duration::from_secs(15));
        assert_eq!(
            setup_timeout("account/rateLimits/read"),
            Duration::from_secs(15)
        );
        for method in ["thread/start", "thread/resume", "thread/fork"] {
            assert_eq!(setup_timeout(method), Duration::from_secs(300));
        }
        // The probe's command has its own 30-second bound; Codex's sandbox setup comes first.
        assert_eq!(setup_timeout("command/exec"), Duration::from_secs(120));
        for (method, kind) in [
            ("initialize", crate::agent::RunFailureKind::Transient),
            ("command/exec", crate::agent::RunFailureKind::ProviderSetup),
            ("thread/start", crate::agent::RunFailureKind::Transient),
            ("thread/resume", crate::agent::RunFailureKind::Transient),
            ("thread/fork", crate::agent::RunFailureKind::Transient),
        ] {
            let provider = DelayedProvider::new(31);
            let mut transport = provider.spawn(&Cancellation::new());
            let error = transport
                .request_with_timeout(method, json!({}), Duration::from_millis(1))
                .unwrap_err();
            assert!(error.to_string().contains(method));
            assert_eq!(crate::agent::RunFailureKind::of(&error), kind);
            assert_eq!(kind.retries_automatically(), method != "command/exec");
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
