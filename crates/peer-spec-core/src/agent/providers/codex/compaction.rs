//! Codex context compaction (`thread/compact/start`): a Single worker's context before its next
//! job ([`maintain`], which waits for the compaction before the job is submitted) and a
//! discussion's context at once, outside a turn ([`compact_context`], Compact now). Both wait
//! through [`compact`] for the request's own acknowledged item and turn.
use super::{
    boundary::Boundary,
    executable,
    opening::{self, SessionTarget},
    policy,
    provider_cache::ProtocolContract,
    thread,
    transport::{Frame, LATE_FRAME_BOUND, Transport},
};
use crate::agent::{
    AgentRun,
    capture::{Capture, SessionPlace},
    compaction::{CompactionOutcome, CompactionTarget},
    continuity, persistence,
    policy::ContainmentPolicy,
    runner::persist,
    stop::StopCheckpoint,
    unavailable,
};
use crate::preferences::InlineChatDefaults;
use crate::{CoreState, WorkbenchError};
use rusqlite::params;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long a compaction may take before its outcome counts as uncertain.
const COMPACTION_LIMIT: Duration = Duration::from_secs(120);

pub(in crate::agent) fn maintain(
    state: &Arc<CoreState>,
    run: &mut AgentRun,
    capture: &Capture,
    thread_id: &str,
    transport: &mut Transport,
    stop: &StopCheckpoint,
) -> Result<(), WorkbenchError> {
    if !capture.compact_requested()? {
        return Ok(());
    }
    state.provider_cache().protocol(
        &capture.configuration,
        ProtocolContract {
            compaction: true,
            ..ProtocolContract::default()
        },
        &capture.scratch,
        stop,
    )?;
    {
        let state = state
            .writer()
            .map_err(|_| unavailable("Workbench storage unavailable."))?;
        continuity::pending(&state.store.connection, run)?;
    }
    run.provisional_text = "Compacting worker context…".into();
    persist(state, run)?;
    match compact(transport, thread_id, stop) {
        Ok(()) => {
            let guard = state
                .writer()
                .map_err(|_| unavailable("Workbench storage unavailable."))?;
            continuity::clear_pending(&guard.store.connection, run)?;
            continuity::compacted(&guard.store.connection, &run.context_id)?;
            guard.store.connection.execute("INSERT INTO editing_context_events(specification_id,run_id,kind) VALUES(?1,?2,'Compacted')",params![run.specification_id,run.run_id])?;
            drop(guard);
            run.provisional_text.clear();
            persist(state, run)?;
            Ok(())
        }
        Err(Ended::Rejected(error)) => {
            // A rejected request changed nothing: the context is not fenced.
            let guard = state
                .writer()
                .map_err(|_| unavailable("Workbench storage unavailable."))?;
            continuity::clear_pending(&guard.store.connection, run)?;
            Err(worker_refusal(error))
        }
        Err(Ended::Failed(error)) => Err(worker_refusal(error)),
        Err(Ended::Uncertain) => Err(unavailable(
            "Worker compaction outcome is uncertain. The job was not submitted; its context requires explicit recovery or fresh context.",
        )),
    }
}

/// A failed worker compaction, which also kept its job from being submitted. A stop stays a stop.
fn worker_refusal(error: WorkbenchError) -> WorkbenchError {
    match error {
        WorkbenchError::Cancelled(_) => error,
        error => unavailable(&format!("{error} The editing job was not submitted.")),
    }
}

/// Compacts the discussion context `target` at once, outside a turn (Compact now). Opens a Codex
/// session at `place` under the context's containment policy as its next turn would
/// (`opening::open`), resumes its thread requiring the recorded boundary like a turn's
/// `thread/resume`, then compacts the thread. Nothing is bound or acknowledged; only that what
/// the context received may no longer be in it is recorded, before the request is sent, so even
/// an uncertain outcome makes the next turn state everything again.
///
/// Errors: Codex turned off or not ready and other setup failures, a context the provider cannot
/// resume (`ContextRefused`), a rejected or failed compaction and an outcome not known within
/// [`COMPACTION_LIMIT`] (`Unavailable`), a stop (`Cancelled`).
pub(in crate::agent) fn compact_context(
    state: &Arc<CoreState>,
    target: &CompactionTarget,
    place: &SessionPlace<'_>,
    stop: &StopCheckpoint,
) -> Result<CompactionOutcome, WorkbenchError> {
    let settings = persistence::settings_at(state.directory())?;
    executable::require_enabled(&settings.codex)?;
    let configuration = settings.configuration_for(&InlineChatDefaults {
        model: target.model.clone(),
        reasoning_effort: target.reasoning_effort.clone(),
    })?;
    let policy = ContainmentPolicy::for_version(target.policy_version, state.directory())?;
    let web = settings.codex_web;
    let approvals = policy::Approvals::for_turn(settings.codex_approvals);
    let opened = opening::open(
        state.provider_cache(),
        &SessionTarget {
            configuration: &configuration,
            working_directory: place.working_directory(),
            repository_root: &place.repository.root,
            capture: place.capture,
            workspace: place.workspace,
            new_specification: place.new_specification,
            scratch: place.scratch,
            contract: ProtocolContract {
                compaction: true,
                ..ProtocolContract::default()
            },
            policy: &policy,
            network: web,
            approvals,
        },
        stop,
    )?;
    let configuration = &opened.configuration;
    let mut transport = opened.transport;
    place.repository.verify()?;
    let requested = thread::requested_boundary(
        configuration,
        place,
        &opened.overrides,
        &opened.integration_settings,
        &policy,
    )?;
    let previous: Boundary =
        serde_json::from_value(target.boundary.clone()).map_err(|_| continuity::refused())?;
    previous.verify_requested(&requested)?;
    let mut params = thread::thread_params(configuration, place, web, approvals)?;
    params["threadId"] = json!(target.thread_id);
    params["excludeTurns"] = json!(true);
    stop.check()?;
    let response = transport.request("thread/resume", params)?;
    let resumed = Boundary::from_response(requested, &response, configuration, place, approvals)
        .map_err(|_| continuity::refused())?;
    if response["thread"]["id"].as_str() != Some(target.thread_id.as_str())
        || resumed.effective_boundary() != previous.effective_boundary()
    {
        return Err(continuity::refused());
    }
    stop.check()?;
    {
        let guard = state
            .writer()
            .map_err(|_| unavailable("Workbench storage is unavailable."))?;
        continuity::compacted(&guard.store.connection, &target.context_id)?;
    }
    match compact(&mut transport, &target.thread_id, stop) {
        Ok(()) => Ok(CompactionOutcome::Compacted),
        Err(Ended::Rejected(error) | Ended::Failed(error)) => Err(error),
        Err(Ended::Uncertain) => Err(unavailable(
            "Codex did not finish compacting within 120 seconds. The next turn states everything again.",
        )),
    }
}

/// How a compaction that did not succeed ended.
enum Ended {
    /// Codex refused the request: nothing was compacted.
    Rejected(WorkbenchError),
    /// The compaction failed or reported something unexpected, or a stop or a transport error
    /// ended the wait: it may have started.
    Failed(WorkbenchError),
    /// Nothing decided it within [`COMPACTION_LIMIT`].
    Uncertain,
}

/// Sends `thread/compact/start` for `thread_id` and waits, at most [`COMPACTION_LIMIT`], for its
/// acknowledgement, its compaction item and its turn ([`CompactionProgress`]). A request Codex
/// sends meanwhile is refused: compaction authorizes no interactive request.
fn compact(transport: &mut Transport, thread_id: &str, stop: &StopCheckpoint) -> Result<(), Ended> {
    let request = transport
        .begin_request("thread/compact/start", json!({"threadId":thread_id}))
        .map_err(Ended::Failed)?;
    let deadline = Instant::now() + COMPACTION_LIMIT;
    let mut progress = CompactionProgress::new(thread_id, request);
    let mut drained_after_deadline = 0_usize;
    loop {
        stop.check().map_err(Ended::Failed)?;
        // Frames that arrived before the deadline are processed before it is judged (C-07).
        let wait = deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_millis(100));
        if wait.is_zero() {
            drained_after_deadline += 1;
            if drained_after_deadline > LATE_FRAME_BOUND {
                return Err(Ended::Uncertain);
            }
        }
        let Some(frame) = transport.receive(wait).map_err(Ended::Failed)? else {
            if Instant::now() >= deadline {
                return Err(Ended::Uncertain);
            }
            continue;
        };
        let rejected =
            frame.id == Some(json!(request)) && frame.method.is_none() && frame.error.is_some();
        if frame.method.is_some() && frame.id.is_some() {
            transport.send(&json!({"id":frame.id,"error":{"code":-32601,"message":"Compaction does not authorize a new interactive request."}})).map_err(Ended::Failed)?;
        }
        match progress.observe(&frame) {
            Ok(true) => return Ok(()),
            Ok(false) => {}
            Err(error) if rejected => return Err(Ended::Rejected(error)),
            Err(error) => return Err(Ended::Failed(error)),
        }
    }
}

/// One acknowledged compaction requires a single correlated turn and a completed compaction item.
struct CompactionProgress {
    thread_id: String,
    request: u64,
    acknowledged: bool,
    turn: Option<String>,
    item: Option<String>,
    item_completed: bool,
    turn_completed: bool,
}
impl CompactionProgress {
    fn new(thread_id: &str, request: u64) -> Self {
        Self {
            thread_id: thread_id.into(),
            request,
            acknowledged: false,
            turn: None,
            item: None,
            item_completed: false,
            turn_completed: false,
        }
    }
    fn observe(&mut self, frame: &Frame) -> Result<bool, WorkbenchError> {
        if frame.id == Some(json!(self.request)) && frame.method.is_none() {
            if frame.error.is_some() {
                return Err(unavailable(
                    "Codex rejected the compaction.",
                ));
            }
            self.acknowledged = frame.result.as_ref().is_some_and(Value::is_object);
        } else if frame.params["threadId"].as_str() == Some(&self.thread_id) {
            match frame.method.as_deref() {
                Some("turn/started") => {
                    let id = frame.params["turn"]["id"]
                        .as_str()
                        .filter(|id| !id.is_empty())
                        .ok_or_else(|| unavailable("Compaction turn identity is missing."))?;
                    if self.turn.as_deref().is_some_and(|old| old != id) {
                        return Err(unavailable(
                            "Compaction reported competing turn identities.",
                        ));
                    }
                    self.turn = Some(id.into());
                }
                Some("item/started")
                    if frame.params["item"]["type"] == "contextCompaction"
                        && self.turn.is_some()
                        && self.turn.as_deref() == frame.params["turnId"].as_str() =>
                {
                    let id = frame.params["item"]["id"]
                        .as_str()
                        .filter(|id| !id.is_empty())
                        .ok_or_else(|| unavailable("Compaction item identity is missing."))?;
                    if self.item.as_deref().is_some_and(|old| old != id) {
                        return Err(unavailable(
                            "Compaction reported competing item identities.",
                        ));
                    }
                    self.item = Some(id.into());
                }
                Some("item/completed")
                    if frame.params["item"]["type"] == "contextCompaction"
                        && self.item.is_some()
                        && self.item.as_deref() == frame.params["item"]["id"].as_str()
                        && self.turn.as_deref() == frame.params["turnId"].as_str() =>
                {
                    self.item_completed = true
                }
                Some("turn/completed")
                    if self.turn.is_some()
                        && self.turn.as_deref() == frame.params["turn"]["id"].as_str() =>
                {
                    if frame.params["turn"]["status"] != "completed" {
                        return Err(unavailable(
                            "Codex did not complete the compaction.",
                        ));
                    }
                    self.turn_completed = true;
                }
                _ => {}
            }
        }
        Ok(self.acknowledged && self.item_completed && self.turn_completed)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::Cancellation;
    fn frame(method: &str, params: Value) -> Frame {
        serde_json::from_value(json!({"method":method,"params":params})).unwrap()
    }

    /// Compact now's wait against a scripted provider: `thread/compact/start` completes on its
    /// item and turn, while a request Codex sends meanwhile is refused; a rejected request is
    /// told apart from a failure, since it changed nothing.
    #[test]
    fn a_compaction_completes_on_its_item_and_turn_and_a_rejection_changed_nothing() {
        let root = crate::test_support::non_repository_temp_dir()
            .join(format!("peer-compaction-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let (thread, turn) = ("fixture-thread", "compact-turn");
        let item = json!({"id": "compaction", "type": "contextCompaction"});
        let provider = |name: &str, steps: Value| {
            crate::test_support::fake_provider::install(
                &root,
                name,
                &json!({"rules": [
                    {"method": "initialize", "steps": [{"respond": {}}]},
                    {"method": "thread/compact/start", "steps": steps}
                ]}),
            )
        };
        let completing = provider(
            "completing",
            json!([
                {"respond": {}},
                {"emit": {"id": 77, "method": "item/commandExecution/requestApproval", "params": {"threadId": thread}}},
                {"emit": {"method": "turn/started", "params": {"threadId": thread, "turn": {"id": turn}}}},
                {"emit": {"method": "item/started", "params": {"threadId": thread, "turnId": turn, "item": item}}},
                {"emit": {"method": "item/completed", "params": {"threadId": thread, "turnId": turn, "item": item}}},
                {"emit": {"method": "turn/completed", "params": {"threadId": thread, "turn": {"id": turn, "status": "completed"}}}}
            ]),
        );
        let rejecting = provider(
            "rejecting",
            json!([{"error": {"code": -1, "message": "no"}}]),
        );
        let cancellation = Cancellation::new();
        let stop = StopCheckpoint::from(&cancellation);
        let spawn = |executable: &std::path::Path| {
            Transport::spawn(executable, &root, &root, &[], &stop, false).unwrap()
        };
        assert!(compact(&mut spawn(&completing), thread, &stop).is_ok());
        assert!(matches!(
            compact(&mut spawn(&rejecting), thread, &stop),
            Err(Ended::Rejected(_))
        ));
        let mut stopped = spawn(&completing);
        cancellation.cancel();
        assert!(matches!(
            compact(&mut stopped, thread, &stop),
            Err(Ended::Failed(WorkbenchError::Cancelled(_)))
        ));
        let _ = std::fs::remove_dir_all(&root);
    }
    #[test]
    fn worker_compaction_requires_acknowledgement_and_matching_item_and_turn() {
        let mut progress = CompactionProgress::new("worker-thread", 9);
        assert!(
            !progress
                .observe(&serde_json::from_value(json!({"id":9,"result":{}})).unwrap())
                .unwrap()
        );
        assert!(
            !progress
                .observe(&frame(
                    "turn/started",
                    json!({"threadId":"worker-thread","turn":{"id":"compact-turn"}})
                ))
                .unwrap()
        );
        assert!(!progress.observe(&frame("item/started",json!({"threadId":"worker-thread","turnId":"compact-turn","item":{"id":"compact-item","type":"contextCompaction"}}))).unwrap());
        assert!(!progress.observe(&frame("item/completed",json!({"threadId":"worker-thread","turnId":"other-turn","item":{"id":"compact-item","type":"contextCompaction"}}))).unwrap());
        assert!(!progress.observe(&frame("turn/completed",json!({"threadId":"worker-thread","turn":{"id":"compact-turn","status":"completed"}}))).unwrap());
        assert!(progress.observe(&frame("item/completed",json!({"threadId":"worker-thread","turnId":"compact-turn","item":{"id":"compact-item","type":"contextCompaction"}}))).unwrap());
    }
    #[test]
    fn worker_compaction_cannot_complete_from_rejection_or_failed_turn() {
        let mut progress = CompactionProgress::new("worker-thread", 9);
        assert!(
            progress
                .observe(&serde_json::from_value(json!({"id":9,"error":{"code":-1}})).unwrap())
                .is_err()
        );
        assert!(
            !progress
                .observe(&frame(
                    "turn/started",
                    json!({"threadId":"worker-thread","turn":{"id":"compact-turn"}})
                ))
                .unwrap()
        );
        assert!(progress.observe(&frame("turn/completed",json!({"threadId":"worker-thread","turn":{"id":"compact-turn","status":"failed"}}))).is_err());
    }
}
