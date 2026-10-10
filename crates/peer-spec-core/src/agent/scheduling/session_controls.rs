//! Originating-session mode and stop commands. Rust owns withdrawal, stop deadlines and queue continuation.
use super::commands::{Resubmission, Supersession};
use super::*;

/// The diagnostic of a job a chat withdrew to send in Ask.
const REMOVED_FOR_ASK: &str = "Removed from queue to send in Ask";

/// Refuses an Ask turn while the chat has unsettled Sequential work or a live stop window: Ask
/// shares the chat's personal context with its Sequential sessions. A Single worker job runs in
/// its own worker context, so it does not refuse Ask. Reads only.
///
/// # Errors
///
/// [`WorkbenchError::Conflict`] while such work exists; `dequeue_editing_session` withdraws it.
pub(in crate::agent) fn require_ask_available(
    store: &Store,
    conversation: &str,
) -> Result<(), WorkbenchError> {
    let busy: bool = store.connection.query_row(
        &format!("SELECT EXISTS(SELECT 1 FROM editing_jobs WHERE conversation_id=?1 AND mode='SequentialSessions' AND (state IN{UNSETTLED_STATES} OR session_stop_until IS NOT NULL))"),
        [conversation],
        |r| r.get(0),
    )?;
    if busy {
        return Err(WorkbenchError::Conflict("This chat has scheduled editing work. Remove its queued job before sending in Ask, or start a new chat.".into()));
    }
    Ok(())
}

impl Workbench {
    /// Withdraws only this chat's waiting Sequential work after an explicit Ask submission
    /// decision: waiting jobs become `Skipped` as by Remove, and a stopped job inside its
    /// continuation window becomes `Skipped` with its run's evidence unchanged. Siblings,
    /// Single worker jobs and unfulfilled prerequisite links are retained.
    ///
    /// # Errors
    ///
    /// [`WorkbenchError::Conflict`] when the queue is not at `revision` (stale), when the chat's
    /// Sequential job is executing or has changes to resolve, or when a dispatch claimed a job
    /// first.
    pub fn dequeue_editing_session(
        &self,
        conversation: &str,
        revision: i64,
    ) -> Result<EditingActivity, WorkbenchError> {
        let spec = {
            let state = self.writer()?;
            let tx = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let spec = crate::conversations::required_conversation(&tx, conversation)?
                .require_specification()?
                .to_owned();
            let jobs = activity(&state, &spec, false)?.jobs;
            let jobs: Vec<_> = jobs
                .iter()
                .filter(|j| {
                    j.conversation_id == conversation && j.mode == EditingMode::SequentialSessions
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
            for job in jobs {
                let waiting = matches!(
                    job.state,
                    EditingJobState::Queued | EditingJobState::NeedsResubmission
                );
                if !waiting && !job.can_resume {
                    continue;
                }
                // A dispatch that claimed the job holds its effective run's lease.
                let _lease = ownership::RunLease::acquire(&state.store.directory, &job.run.run_id)?
                    .ok_or_else(stale)?;
                if waiting {
                    withdraw_waiting_job(&tx, &job.job_id, REMOVED_FOR_ASK)?;
                } else {
                    withdraw_stopped_job(&tx, &job.job_id)?;
                }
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
    /// The dispatcher settles the stop ([`settle_stops`]) once cancellation is confirmed.
    ///
    /// # Errors
    ///
    /// [`WorkbenchError::Conflict`] when the job is not at `version`, is not a running or
    /// clarifying ordered job, is already stopping, or its effective run is no longer active
    /// (stale).
    pub fn stop_editing_session(
        &self,
        id: &str,
        version: i64,
    ) -> Result<EditingActivity, WorkbenchError> {
        let (spec, target) = {
            let state = self.writer()?;
            let tx = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let (spec, target): (String, String) = tx.query_row("SELECT specification_id,COALESCE(reconciliation_run_id,id) FROM editing_jobs WHERE id=?1 AND version=?2 AND mode!='ParallelSessions' AND state IN('Running','NeedsClarification') AND session_stop_until IS NULL", params![id, version], |r| Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or_else(stale)?;
            let run = persistence::load(&tx, &target)?.ok_or_else(stale)?;
            if !run.status.is_active() {
                return Err(stale());
            }
            tx.execute("UPDATE editing_jobs SET session_stop_until=julianday('now')+5.0/86400.0,version=version+1 WHERE id=?1", [id])?;
            // Requested in the same transaction as the deadline, so no stop window exists without it.
            tx.execute(
                "UPDATE agent_reservations SET cancel_requested=1 WHERE run_id=?1",
                [&target],
            )?;
            bump_revision(&tx, &spec)?;
            tx.commit()?;
            publish_editing(&state, &spec)?;
            (spec, target)
        };
        // Wake the dispatcher; cancellation is requested without waiting for the provider to exit.
        self.wake_editing_queue(&spec)?;
        self.stop_agent(&target)?;
        self.editing_activity(&spec)
    }

    /// Continues a confirmed stopped job before its deadline as a new immutable run at the same
    /// position (`EditingJob::can_resume`), through [`Workbench::resubmit`]: the captured
    /// settings, input, provider context and prerequisite provenance remain unchanged, and the
    /// stopped job becomes `Skipped`. Elapsed or uncertain work refuses.
    ///
    /// # Errors
    ///
    /// [`WorkbenchError::Conflict`] when the job is not at `version`, its continuation window
    /// elapsed, its effective run is not confirmed `Stopped`, a dispatch or provider still owns
    /// it, or the specification's generation changed (stale); a source operation or deletion of
    /// its discussion refuses it as for a revision.
    pub fn resume_editing_session(
        &self,
        id: &str,
        version: i64,
        new_id: &str,
    ) -> Result<EditingActivity, WorkbenchError> {
        crate::conversations::valid_id(new_id)?;
        let spec = {
            let state = self.writer()?;
            let tx = rusqlite::Transaction::new_unchecked(
                &state.store.connection,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            let (target, requires): (String, Option<String>) = tx
                .query_row(
                    "SELECT COALESCE(reconciliation_run_id,id),requires_job_id FROM editing_jobs WHERE id=?1 AND version=?2",
                    params![id, version],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?
                .ok_or_else(stale)?;
            // `resubmit` probes the job's own run; a reconciliation run is the one that stopped.
            let _target_lease = if target != id {
                Some(
                    ownership::RunLease::acquire(&state.store.directory, &target)?
                        .ok_or_else(stale)?,
                )
            } else {
                None
            };
            let stopped = persistence::load(&tx, &target)?.ok_or_else(stale)?;
            if stopped.status != AgentRunStatus::Stopped {
                return Err(stale());
            }
            let spec = Self::resubmit(
                &state,
                &tx,
                Resubmission {
                    id,
                    version,
                    queue_revision: None,
                    new_id,
                    instruction: None,
                    requires: requires.as_deref(),
                    superseded: "Continued by an explicit session action",
                    supersession: Supersession::SessionContinuation,
                },
            )?;
            tx.commit()?;
            persistence::publish_run(&state, id)?;
            persistence::publish_run(&state, new_id)?;
            publish_editing(&state, &spec)?;
            spec
        };
        self.wake_editing_queue(&spec)?;
        self.editing_activity(&spec)
    }
}

/// Withdraws a stopped job inside its continuation window: the job becomes `Skipped` and its
/// window closes. Its run already ended `Stopped`, so its evidence is left as recorded. Refuses
/// (as stale) a job whose window closed or that is no longer stopped. The caller commits and
/// publishes.
fn withdraw_stopped_job(tx: &rusqlite::Connection, job_id: &str) -> Result<(), WorkbenchError> {
    let changed = tx.execute(
        "UPDATE editing_jobs SET state='Skipped',session_stop_until=NULL,version=version+1,diagnostic=?2 WHERE id=?1 AND state='Cancelled' AND session_stop_until>julianday('now')",
        params![job_id, REMOVED_FOR_ASK],
    )?;
    if changed != 1 {
        return Err(stale());
    }
    Ok(())
}

/// Settles the explicit session stops of `spec`: a stop whose cancellation is confirmed becomes
/// `Cancelled` inside its continuation window and `Skipped` after it; a stop that ended any other
/// way (completion, failure, source recovery) only loses its window and keeps its normal
/// settlement. Commits and publishes `EditingChanged` only when a job changed.
///
/// Returns `true` while a stop holds the queue: its provider or lease is still owned, or a
/// confirmed stop is inside its continuation window.
pub(super) fn settle_stops(state: &WriterSection<'_>, spec: &str) -> Result<bool, WorkbenchError> {
    if !state.store.connection.prepare("SELECT 1 FROM editing_jobs WHERE specification_id=?1 AND session_stop_until IS NOT NULL")?.exists([spec])? { return Ok(false); }
    let tx = rusqlite::Transaction::new_unchecked(
        &state.store.connection,
        rusqlite::TransactionBehavior::Immediate,
    )?;
    let jobs: Vec<(String, String, bool)> = tx.prepare("SELECT id,COALESCE(reconciliation_run_id,id),session_stop_until<=julianday('now') FROM editing_jobs WHERE specification_id=?1 AND session_stop_until IS NOT NULL")?.query_map([spec], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?.collect::<Result<_,_>>()?;
    let source_busy: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM source_reservations WHERE specification_id=?1)",
        [spec],
        |r| r.get(0),
    )?;
    let mut holding = false;
    let mut changed = false;
    for (id, target, expired) in jobs {
        let run = persistence::load(&tx, &target)?.ok_or_else(stale)?;
        let lease = ownership::RunLease::acquire(&state.store.directory, &target)?;
        if run.status.is_active() || lease.is_none() {
            holding = true;
            continue;
        }
        if run.status == AgentRunStatus::Stopped && !source_busy {
            let status = if expired { "Skipped" } else { "Cancelled" };
            changed |= tx.execute("UPDATE editing_jobs SET state=?2,version=version+1,diagnostic='Stopped in chat; continue within five seconds or this job is skipped' WHERE id=?1 AND state!=?2", params![id,status])? != 0;
            if expired {
                tx.execute(
                    "UPDATE editing_jobs SET session_stop_until=NULL WHERE id=?1",
                    [&id],
                )?;
                changed = true;
            } else {
                holding = true;
            }
        } else {
            // Completion, failure and source recovery keep their normal settlement/review contracts.
            tx.execute(
                "UPDATE editing_jobs SET session_stop_until=NULL,version=version+1 WHERE id=?1",
                [&id],
            )?;
            changed = true;
        }
    }
    if changed {
        bump_revision(&tx, spec)?;
        tx.commit()?;
        publish_editing(state, spec)?;
    }
    Ok(holding)
}
