//! Compact now for an OpenCode 2.x context: the server's `session.compact` route
//! (`POST /api/session/{id}/compact`, OpenCode 2.1.4), which admits a compaction into the
//! session's inbox and returns at once. The compaction runs in the session's agent loop with the
//! session's model; `session.compaction.started` names the admitted input, the session's next
//! `session.compaction.ended` is its outcome and `session.compaction.failed` its failure. The event stream is subscribed first, as a turn's is,
//! because events are live only. A stop, the deadline, silence or a closed stream interrupts the
//! session.
use super::http::{SILENCE_LIMIT, StreamItem};
use super::turn::{
    await_connected, boundary, interrupt_session, message_id, resume_session, segment,
};
use super::{Lease, launch};
use crate::agent::{
    ProviderKind,
    capture::SessionPlace,
    compaction::{
        COMPACTION_LIMIT, CompactionOutcome, CompactionTarget, mark_compacted, timed_out,
    },
    continuity,
    policy::ContainmentPolicy,
    stop::StopCheckpoint,
    unavailable,
};
use crate::{CoreState, WorkbenchError};
use serde_json::{Value, json};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Compacts the OpenCode context `target` at `place` on the server of `lease` (see the module
/// documentation). What the context received is recorded as unknown before the request is sent,
/// so even an uncertain outcome makes the next turn state everything again.
///
/// Errors: a context bound under other paths or policy, or a session the server no longer knows
/// (`ContextRefused`); a refused request, a failed compaction, an ended stream or an outcome not
/// known within [`COMPACTION_LIMIT`] (`Unavailable`); a stop (`Cancelled`). A stop and an
/// unknown outcome interrupt the session.
pub(in crate::agent) fn compact(
    state: &CoreState,
    target: &CompactionTarget,
    place: &SessionPlace<'_>,
    lease: Lease,
    stop: &StopCheckpoint,
) -> Result<CompactionOutcome, WorkbenchError> {
    let policy = ContainmentPolicy::for_version(target.policy_version, state.directory())?;
    // The session keeps the paths and policy its turns bound.
    if boundary(&policy, place) != target.boundary {
        return Err(continuity::refused());
    }
    let http = lease.server.http();
    let events = http.events()?;
    await_connected(&events, stop)?;
    let session = segment(&target.thread_id)?;
    resume_session(&http, session)?;
    // The session keeps Peer Spec's agent, so a compaction runs under its rules.
    http.post(
        &format!("/api/session/{session}/agent"),
        &json!({"agent":launch::AGENT}),
        "the session's setup",
    )?;
    stop.check()?;
    mark_compacted(state, target)?;
    let input = message_id();
    http.post(
        &format!("/api/session/{session}/compact"),
        &json!({"id":input}),
        "the compaction",
    )?;
    let deadline = Instant::now() + COMPACTION_LIMIT;
    let mut last_item = Instant::now();
    let mut progress = Progress {
        session: &target.thread_id,
        input: &input,
        started: false,
    };
    // A stop, the deadline, silence or a closed stream interrupts the session, so the server does
    // not go on compacting a context Peer Spec no longer waits for.
    let failure = loop {
        if let Err(stopped) = stop.check() {
            break stopped;
        }
        if Instant::now() >= deadline {
            break timed_out(ProviderKind::OpenCode);
        }
        match events.receiver.recv_timeout(Duration::from_millis(50)) {
            Ok(Ok(StreamItem::Event(event))) => {
                last_item = Instant::now();
                if let Some(outcome) = progress.observe(&event)? {
                    return Ok(outcome);
                }
            }
            Ok(Ok(StreamItem::Heartbeat | StreamItem::Connected)) => last_item = Instant::now(),
            Ok(Err(_)) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                break unavailable(
                    "OpenCode closed its event stream before it finished compacting.",
                );
            }
            Err(mpsc::RecvTimeoutError::Timeout) if last_item.elapsed() >= SILENCE_LIMIT => {
                break unavailable("OpenCode stopped sending events while compacting.");
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    };
    interrupt_session(&http, session);
    Err(failure)
}

/// The progress of the admitted compaction `input` in `session`: `session.compaction.started`
/// names its input, and the session's next `session.compaction.ended` is its outcome;
/// `session.compaction.failed` naming it (or following its start) is its failure. OpenCode's own
/// automatic compaction and other sessions' events decide nothing.
struct Progress<'a> {
    session: &'a str,
    input: &'a str,
    started: bool,
}

impl Progress<'_> {
    fn observe(&mut self, event: &Value) -> Result<Option<CompactionOutcome>, WorkbenchError> {
        let data = &event["data"];
        if data["sessionID"].as_str() != Some(self.session) {
            return Ok(None);
        }
        let named = data["inputID"].as_str() == Some(self.input);
        match event["type"].as_str() {
            Some("session.compaction.started") if named => self.started = true,
            Some("session.compaction.ended") if self.started => {
                return Ok(Some(CompactionOutcome::Compacted));
            }
            Some("session.compaction.failed")
                if named || (self.started && data["inputID"].is_null()) =>
            {
                let reason = data["error"]["type"]
                    .as_str()
                    .filter(|reason| {
                        reason.len() <= 64
                            && reason
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                    })
                    .unwrap_or("unknown");
                return Err(unavailable(&format!(
                    "OpenCode could not compact the context ({reason})."
                )));
            }
            _ => {}
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only the admitted compaction decides: OpenCode's automatic compaction, an end before the
    /// admitted start and another session's events do not, and a failure is refused with its
    /// schema tag only.
    #[test]
    fn only_the_admitted_compaction_decides_the_outcome() {
        let event = |kind: &str, data: Value| json!({"type": kind, "data": data});
        let mut progress = Progress {
            session: "ses_1",
            input: "msg_1",
            started: false,
        };
        let ended = event(
            "session.compaction.ended",
            json!({"sessionID": "ses_1", "reason": "manual"}),
        );
        assert_eq!(progress.observe(&ended).unwrap(), None);
        for ignored in [
            event(
                "session.compaction.started",
                json!({"sessionID": "ses_1", "reason": "auto"}),
            ),
            event(
                "session.compaction.started",
                json!({"sessionID": "ses_2", "inputID": "msg_1"}),
            ),
            event(
                "session.compaction.failed",
                json!({"sessionID": "ses_1", "inputID": "msg_2", "error": {"type": "x"}}),
            ),
        ] {
            assert_eq!(progress.observe(&ignored).unwrap(), None);
        }
        let started = event(
            "session.compaction.started",
            json!({"sessionID": "ses_1", "reason": "manual", "inputID": "msg_1"}),
        );
        assert_eq!(progress.observe(&started).unwrap(), None);
        assert_eq!(
            progress.observe(&ended).unwrap(),
            Some(CompactionOutcome::Compacted)
        );
        let failed = progress
            .observe(&event(
                "session.compaction.failed",
                json!({"sessionID": "ses_1", "inputID": "msg_1",
                    "error": {"type": "ProviderAuthError", "message": "secret detail"}}),
            ))
            .unwrap_err()
            .to_string();
        assert!(failed.contains("ProviderAuthError") && !failed.contains("secret"));
    }
}
