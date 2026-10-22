//! Explicit worker compaction waits for its own acknowledged item/turn lifecycle before submitting a job.
use super::{
    provider_cache::ProtocolContract,
    transport::{Frame, LATE_FRAME_BOUND, Transport},
};
use crate::agent::{
    AgentRun, capture::Capture, continuity, runner::persist, stop::StopCheckpoint, unavailable,
};
use crate::{CoreState, WorkbenchError};
use rusqlite::params;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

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
    let request = transport.begin_request("thread/compact/start", json!({"threadId":thread_id}))?;
    let deadline = Instant::now() + Duration::from_secs(120);
    let mut progress = CompactionProgress::new(thread_id, request);
    let mut drained_after_deadline = 0_usize;
    loop {
        stop.check()?;
        // Frames that arrived before the deadline are processed before it is judged (C-07).
        let wait = deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_millis(100));
        if wait.is_zero() {
            drained_after_deadline += 1;
            if drained_after_deadline > LATE_FRAME_BOUND {
                break;
            }
        }
        let Some(frame) = transport.receive(wait)? else {
            if Instant::now() >= deadline {
                break;
            }
            continue;
        };
        if frame.id == Some(json!(request)) && frame.method.is_none() && frame.error.is_some() {
            let guard = state
                .writer()
                .map_err(|_| unavailable("Workbench storage unavailable."))?;
            continuity::clear_pending(&guard.store.connection, run)?;
        }
        if frame.method.is_some() && frame.id.is_some() {
            transport.send(&json!({"id":frame.id,"error":{"code":-32601,"message":"Compaction does not authorize a new interactive request."}}))?;
        }
        if progress.observe(&frame)? {
            let guard = state
                .writer()
                .map_err(|_| unavailable("Workbench storage unavailable."))?;
            continuity::clear_pending(&guard.store.connection, run)?;
            continuity::compacted(&guard.store.connection, run)?;
            guard.store.connection.execute("INSERT INTO editing_context_events(specification_id,run_id,kind) VALUES(?1,?2,'Compacted')",params![run.specification_id,run.run_id])?;
            drop(guard);
            run.provisional_text.clear();
            persist(state, run)?;
            return Ok(());
        }
    }
    Err(unavailable(
        "Worker compaction outcome is uncertain. The job was not submitted; its context requires explicit recovery or fresh context.",
    ))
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
                    "The provider rejected worker compaction. The editing job was not submitted.",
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
                            "Worker compaction did not complete. The editing job was not submitted.",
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
    fn frame(method: &str, params: Value) -> Frame {
        serde_json::from_value(json!({"method":method,"params":params})).unwrap()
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
