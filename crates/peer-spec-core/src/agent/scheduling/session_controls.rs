//! Originating-session mode and stop commands. Rust owns withdrawal, stop deadlines and queue continuation.
use super::*;

pub(in crate::agent) fn require_ask_available(
    store: &Store,
    conversation: &str,
) -> Result<(), WorkbenchError> {
    let busy: bool = store.connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM editing_jobs WHERE conversation_id=?1 AND mode='SequentialSessions' AND (state IN('Queued','Running','WaitingForReview','NeedsResubmission','RecoveryRequired','NeedsClarification') OR session_stop_until IS NOT NULL))",
        [conversation], |r| r.get(0),
    )?;
    if busy {
        return Err(WorkbenchError::Conflict("This chat has scheduled editing work. Remove its queued job before sending in Ask, or start a new chat.".into()));
    }
    Ok(())
}

impl Workbench {
    /// Withdraws only this chat's waiting work after an explicit Ask submission decision.
    /// Dispatch races refuse the switch; siblings and unfulfilled prerequisite links are retained.
    pub fn dequeue_editing_session(
        &self,
        conversation: &str,
        revision: i64,
    ) -> Result<EditingActivity, WorkbenchError> {
        let spec = {
            let state = self.writer()?;
            let tx = state.store.connection.unchecked_transaction()?;
            let spec =
                crate::conversations::required_conversation(&tx, conversation)?.specification_id;
            let jobs = activity(&state, &spec, false)?.jobs;
            let jobs: Vec<_> = jobs
                .iter()
                .filter(|j| {
                    j.conversation_id == conversation && j.mode != EditingMode::ParallelSessions
                })
                .collect();
            if jobs.iter().any(|j| {
                j.run.status.is_active()
                    || matches!(
                        j.state,
                        EditingJobState::Running
                            | EditingJobState::WaitingForReview
                            | EditingJobState::RecoveryRequired
                            | EditingJobState::NeedsClarification
                    )
            }) {
                return Err(WorkbenchError::Conflict("Stop this chat's editing job and resolve any changes before sending in Ask, or start a new chat.".into()));
            }
            if tx.execute("UPDATE editing_specs SET revision=revision+1 WHERE specification_id=?1 AND revision=?2", params![spec, revision])? != 1 { return Err(stale()); }
            for job in jobs.iter().filter(|j| {
                matches!(
                    j.state,
                    EditingJobState::Queued | EditingJobState::NeedsResubmission
                ) || j.resume_available
            }) {
                let _lease = super::super::ownership::RunLease::acquire(
                    &state.store.directory,
                    &job.job_id,
                )?
                .ok_or_else(stale)?;
                tx.execute("UPDATE editing_jobs SET state='Skipped',session_stop_until=NULL,version=version+1,diagnostic='Removed from queue to send in Ask' WHERE id=?1", [&job.job_id])?;
                let mut run = job.run.clone();
                run.status = AgentRunStatus::Stopped;
                run.error = Some("Editing work removed to send in Ask.".into());
                persistence::save(&tx, &run)?;
            }
            require_ask_available(&state.store, conversation)?;
            settle_mode_transition(&state.store, &spec)?;
            tx.commit()?;
            publish_editing(&state, &spec)?;
            spec
        };
        self.wake_editing_queue(&spec)?;
        self.editing_activity(&spec)
    }

    /// Stops the exact queue-owned provider immediately, retaining a five-second explicit continuation window.
    /// Source operations already journalled must settle; cancellation alone never proves source rollback.
    pub fn stop_editing_session(
        &self,
        id: &str,
        version: i64,
    ) -> Result<EditingActivity, WorkbenchError> {
        let (spec, target) = {
            let state = self.writer()?;
            let tx = state.store.connection.unchecked_transaction()?;
            let (spec, target): (String, String) = tx.query_row("SELECT specification_id,COALESCE(reconciliation_run_id,id) FROM editing_jobs WHERE id=?1 AND version=?2 AND mode!='ParallelSessions' AND state IN('Running','NeedsClarification') AND session_stop_until IS NULL", params![id, version], |r| Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or_else(stale)?;
            let run = persistence::load(&tx, &target)?.ok_or_else(stale)?;
            if !run.status.is_active() {
                return Err(stale());
            }
            tx.execute("UPDATE editing_jobs SET session_stop_until=julianday('now')+5.0/86400.0,version=version+1 WHERE id=?1", [id])?;
            tx.execute(
                "UPDATE agent_reservations SET cancel_requested=1 WHERE run_id=?1",
                [&target],
            )?;
            tx.execute(
                "UPDATE editing_specs SET revision=revision+1 WHERE specification_id=?1",
                [&spec],
            )?;
            tx.commit()?;
            publish_editing(&state, &spec)?;
            (spec, target)
        };
        // Wake the dispatcher; cancellation is requested without waiting for the provider to exit.
        self.wake_editing_queue(&spec)?;
        self.stop_agent(&target)?;
        {
            let state = self.writer()?;
            settle_stops(&state, &spec)?;
        }
        self.editing_activity(&spec)
    }

    /// Continues a confirmed stopped job before its deadline as a new immutable run at the same position.
    /// Captured settings/input and prerequisite provenance remain unchanged; elapsed or uncertain work refuses.
    pub fn resume_editing_session(
        &self,
        id: &str,
        version: i64,
        new_id: &str,
    ) -> Result<EditingActivity, WorkbenchError> {
        crate::conversations::valid_id(new_id)?;
        let spec = {
            let state = self.writer()?;
            let tx = state.store.connection.unchecked_transaction()?;
            let (spec, conversation, mode, generation, ordinal, input, digest, requires): (String, String, String, i64, i64, String, String, Option<String>) = tx.query_row(
                "SELECT specification_id,conversation_id,mode,generation,ordinal,input,digest,requires_job_id FROM editing_jobs WHERE id=?1 AND version=?2 AND session_stop_until>julianday('now') AND state IN('Running','Cancelled')",
                params![id, version], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?)),
            ).optional()?.ok_or_else(stale)?;
            let _lease = super::super::ownership::RunLease::acquire(&state.store.directory, id)?
                .ok_or_else(stale)?;
            crate::review::require_no_reservation(&state.store.connection, &spec)?;
            crate::conversations::deletion::require_live(&tx, &conversation)?;
            if super::state::generation(&state, &spec)? != generation {
                return Err(stale());
            }
            let target: String = tx.query_row(
                "SELECT COALESCE(reconciliation_run_id,id) FROM editing_jobs WHERE id=?1",
                [id],
                |r| r.get(0),
            )?;
            let _target_lease = if target != id {
                Some(
                    super::super::ownership::RunLease::acquire(&state.store.directory, &target)?
                        .ok_or_else(stale)?,
                )
            } else {
                None
            };
            let stopped = persistence::load(&tx, &target)?.ok_or_else(stale)?;
            if stopped.status != AgentRunStatus::Stopped {
                return Err(stale());
            }
            let mut run = persistence::load(&tx, id)?.ok_or_else(stale)?;
            run.run_id = new_id.into();
            run.status = AgentRunStatus::Queued;
            run.capture = AgentCaptureState::Pending;
            run.provisional_text.clear();
            run.error = None;
            run.question_request = None;
            run.effective_model = None;
            run.effective_reasoning_effort = None;
            tx.execute(
                "INSERT INTO agent_runs(id,conversation_id,snapshot) VALUES(?1,?2,?3)",
                params![new_id, conversation, serde_json::to_string(&run)?],
            )?;
            tx.execute(
                "INSERT INTO agent_admissions(run_id,input,digest) VALUES(?1,?2,?3)",
                params![new_id, input, digest],
            )?;
            tx.execute("INSERT INTO editing_jobs(id,specification_id,conversation_id,mode,generation,ordinal,input,digest,requires_job_id,supersedes_job_id) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)", params![new_id,spec,conversation,mode,generation,ordinal,input,digest,requires,id])?;
            tx.execute("UPDATE editing_jobs SET state='Skipped',session_stop_until=NULL,version=version+1,diagnostic='Continued by an explicit session action' WHERE id=?1", [id])?;
            tx.execute("UPDATE editing_jobs SET requires_job_id=?2,version=version+1 WHERE requires_job_id=?1 AND state IN('Queued','NeedsResubmission')", params![id, new_id])?;
            tx.execute(
                "UPDATE editing_specs SET revision=revision+1 WHERE specification_id=?1",
                [&spec],
            )?;
            tx.commit()?;
            publish_editing(&state, &spec)?;
            spec
        };
        self.wake_editing_queue(&spec)?;
        self.editing_activity(&spec)
    }
}

/// Holds the queue until cancellation is confirmed, then skips only cancelled work after its deadline.
pub(super) fn settle_stops(state: &WriterSection<'_>, spec: &str) -> Result<bool, WorkbenchError> {
    if !state.store.connection.prepare("SELECT 1 FROM editing_jobs WHERE specification_id=?1 AND session_stop_until IS NOT NULL")?.exists([spec])? { return Ok(false); }
    let tx = state.store.connection.unchecked_transaction()?;
    let jobs: Vec<(String, String, bool)> = tx.prepare("SELECT id,COALESCE(reconciliation_run_id,id),session_stop_until<=julianday('now') FROM editing_jobs WHERE specification_id=?1 AND session_stop_until IS NOT NULL")?.query_map([spec], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?.collect::<Result<_,_>>()?;
    let mut holding = false;
    for (id, target, expired) in jobs {
        let run = persistence::load(&tx, &target)?.ok_or_else(stale)?;
        let lease = super::super::ownership::RunLease::acquire(&state.store.directory, &target)?;
        if run.status.is_active() || lease.is_none() {
            holding = true;
            continue;
        }
        let source_busy: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM source_reservations WHERE specification_id=?1)",
            [spec],
            |r| r.get(0),
        )?;
        if run.status == AgentRunStatus::Stopped && !source_busy {
            let status = if expired { "Skipped" } else { "Cancelled" };
            let changed = tx.execute("UPDATE editing_jobs SET state=?2,version=version+1,diagnostic='Stopped in chat; continue within five seconds or this job is skipped' WHERE id=?1 AND state!=?2", params![id,status])?;
            if expired {
                tx.execute(
                    "UPDATE editing_jobs SET session_stop_until=NULL WHERE id=?1",
                    [&id],
                )?;
            } else {
                holding = true;
            }
            if changed != 0 || expired {
                tx.execute(
                    "UPDATE editing_specs SET revision=revision+1 WHERE specification_id=?1",
                    [spec],
                )?;
            }
        } else {
            // Completion, failure and source recovery keep their normal settlement/review contracts.
            tx.execute(
                "UPDATE editing_jobs SET session_stop_until=NULL,version=version+1 WHERE id=?1",
                [&id],
            )?;
            tx.execute(
                "UPDATE editing_specs SET revision=revision+1 WHERE specification_id=?1",
                [spec],
            )?;
        }
    }
    tx.commit()?;
    publish_editing(state, spec)?;
    Ok(holding)
}
