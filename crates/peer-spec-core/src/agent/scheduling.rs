//! Durable specification editing queues. Submission owns input; dispatch owns fresh source and provider capacity.
//! Mode selections preserve existing work; presentation never infers approval or replays uncertain turns.
use super::{
    AgentActionIntent, AgentCaptureState, AgentChoice, AgentConfiguration, AgentRun,
    AgentRunStatus, Capability, CapturedRequest, ModelRef, TurnPreparation, capture, continuity,
    ownership, persistence,
};
use crate::{
    Cancellation, ChangeKind, SettingsArea, Workbench, WorkbenchError, WriterSection,
    storage::Store,
};
pub(super) use commands::{Enqueued, QueuedRequest, choose_next_context};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

mod commands;
mod context;
mod dispatch;
mod presentation;
mod session_controls;
mod state;
mod types;
pub(super) use context::{worker_context, worker_context_compacted};
pub(crate) use dispatch::{QueueWakeups, SchedulingRuntime};
pub(crate) use presentation::{HOLDS_PAUSED_QUEUE, PAUSED_DURING_SHUTDOWN, WORKING_JOB};
pub use presentation::{QueueBlocker, QueueBlockerKind, QueuePauseReason};
pub(crate) use state::{
    SCHEMA, activate, publish_editing, require_source_authority, settle_mode_transition,
    upgrade_to_14, upgrade_to_18, upgrade_to_27, upgrade_to_47,
};
use state::{activity, settlement, source_receipt};
pub(super) use state::{
    generation, options, options_at, origin_job_receipts, require_available, require_dispatch,
    require_editing_admission, worker_cannot_compact,
};
pub use types::*;
fn encoded<T: Serialize>(value: &T) -> Result<String, WorkbenchError> {
    Ok(serde_json::to_string(value)?.trim_matches('"').to_owned())
}
fn decoded<T: serde::de::DeserializeOwned>(value: String) -> Result<T, WorkbenchError> {
    Ok(serde_json::from_value(serde_json::Value::String(value))?)
}
fn stale() -> WorkbenchError {
    WorkbenchError::Conflict(
        "Editing activity changed. Refresh and retry the displayed version.".into(),
    )
}
/// Advances the specification's queue revision so clients comparing it observe the change.
fn bump_revision(connection: &rusqlite::Connection, id: &str) -> Result<(), WorkbenchError> {
    connection.execute(
        "UPDATE editing_specs SET revision=revision+1 WHERE specification_id=?1",
        [id],
    )?;
    Ok(())
}
/// SQL condition: the job `j`, waiting for review, has a revision that has not run to its end
/// yet (SPEC-016 REQ-102.8). Such a job does not hold the queue: its revision runs at its place.
const REVISION_PENDING: &str = "EXISTS(SELECT 1 FROM editing_jobs r WHERE r.supersedes_job_id=j.id AND r.state IN('Queued','Running','NeedsResubmission'))";

/// After a revision job published its proposal, in the output commit transaction of its completed
/// or stopped turn (SPEC-016 DD-04): the job it revises, still waiting for review, becomes `Superseded`, and waiting jobs
/// that require it now require the revision, as for a revised or retried request. A revision
/// that publishes nothing never comes here, so its job keeps waiting (SCN-332). Any other run
/// changes nothing.
pub(super) fn settle_superseded(
    tx: &rusqlite::Connection,
    revision_id: &str,
) -> Result<(), WorkbenchError> {
    let superseded: Option<(String, String)> = tx
        .query_row(
            "UPDATE editing_jobs SET state='Superseded',version=version+1
             WHERE id=(SELECT supersedes_job_id FROM editing_jobs WHERE id=?1)
               AND state='WaitingForReview'
             RETURNING id,specification_id",
            [revision_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    if let Some((superseded, specification_id)) = superseded {
        tx.execute(
            "UPDATE editing_jobs SET requires_job_id=?2,version=version+1
             WHERE requires_job_id=?1 AND state IN('Queued','NeedsResubmission')",
            params![superseded, revision_id],
        )?;
        bump_revision(tx, &specification_id)?;
    }
    Ok(())
}
/// The diagnostic of a waiting job whose trigger message the person took back to edit
/// (`take_back_queued_edit`): its run evidence names a message that no longer exists.
const TAKEN_BACK: &str = "Taken back to edit";
/// Withdraws a waiting job before it started: the job becomes `Skipped` with `diagnostic` and
/// its queued run `Stopped`, and the queue revision advances. A withdrawn job never holds the
/// queue. Refuses (as stale) a job that is no longer waiting. The caller commits and publishes.
fn withdraw_waiting_job(
    tx: &rusqlite::Connection,
    job_id: &str,
    diagnostic: &str,
) -> Result<String, WorkbenchError> {
    withdraw_unstarted_job(tx, job_id, diagnostic, false)
}

/// A dispatcher may also withdraw its claimed job while the provider run is still Queued.
/// User-facing queue operations only withdraw jobs that the dispatcher has yet to claim.
pub(super) fn withdraw_unstarted_job(
    tx: &rusqlite::Connection,
    job_id: &str,
    diagnostic: &str,
    claimed: bool,
) -> Result<String, WorkbenchError> {
    let specification_id: String = tx
        .query_row(
            "UPDATE editing_jobs SET state='Skipped',diagnostic=?2,version=version+1 WHERE id=?1
             AND ((NOT ?3 AND state IN('Queued','NeedsResubmission')) OR (?3 AND state='Running' AND
                  EXISTS(SELECT 1 FROM agent_runs WHERE id=?1 AND json_extract(snapshot,'$.status')='Queued')))
             RETURNING specification_id",
            params![job_id, diagnostic, claimed],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(stale)?;
    let mut run = persistence::load(tx, job_id)?.ok_or_else(stale)?;
    if run.status == AgentRunStatus::Queued {
        run.status = AgentRunStatus::Stopped;
        run.error = Some(format!("{diagnostic}."));
        persistence::save(tx, &run)?;
    }
    bump_revision(tx, &specification_id)?;
    Ok(specification_id)
}
/// Pauses the specification's queue with the stored text of `reason` and advances its revision.
/// A failed dispatch, whose text is its diagnostic, is recorded by the dispatcher itself.
fn pause_queue(
    connection: &rusqlite::Connection,
    id: &str,
    reason: QueuePauseReason,
) -> Result<(), WorkbenchError> {
    let text = reason.stored_text().ok_or_else(|| {
        WorkbenchError::InvalidInput("A dispatch failure is paused with its diagnostic.".into())
    })?;
    connection.execute(
        "UPDATE editing_specs SET paused=1,reason=?2,revision=revision+1 WHERE specification_id=?1",
        params![id, text],
    )?;
    Ok(())
}

/// Skips the specification's ended requests that hold its queue until skipped, as Resume with
/// `continue_after_failure` does. The caller unpauses the queue in the same transaction.
fn skip_held_requests(tx: &rusqlite::Connection, id: &str) -> Result<(), WorkbenchError> {
    tx.execute(
        &format!(
            "UPDATE editing_jobs SET state='Skipped',version=version+1 WHERE specification_id=?1 AND {}",
            presentation::HOLDS_QUEUE_UNTIL_SKIPPED
        ),
        [id],
    )?;
    Ok(())
}

/// A person's new message in `conversation_id` continues its specification's queue when the
/// queue waits only on what such a message answers, inside the caller's transaction: a request
/// that failed (and the queue it paused: its message stays in the discussion, so the new turn
/// carries it), the discussion's own unanswered question, a restart or a dispatch that could not
/// start. Those requests become `Skipped`, as Resume skips them. A pause the person chose, a
/// request needing recovery or resubmission, and another discussion's question keep the queue
/// paused. The caller's publish of the queued run wakes the queue.
pub(super) fn continue_for_new_message(
    tx: &rusqlite::Connection,
    conversation_id: &str,
) -> Result<(), WorkbenchError> {
    let paused: Option<(String, Option<String>)> = tx
        .query_row(
            "SELECT e.specification_id,e.reason FROM editing_specs e JOIN conversations c
             ON c.specification_id=e.specification_id WHERE c.id=?1 AND e.paused=1
             AND e.effective_mode!='ParallelSessions'",
            [conversation_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((specification_id, reason)) = paused else {
        return Ok(());
    };
    let reason = reason.as_deref().map(QueuePauseReason::from_stored);
    if !matches!(
        reason,
        Some(
            QueuePauseReason::RequestFailed
                | QueuePauseReason::NeedsClarification
                | QueuePauseReason::Restart
                | QueuePauseReason::DispatchFailed
        )
    ) {
        return Ok(());
    }
    let held: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM editing_jobs WHERE specification_id=?1 AND mode!='ParallelSessions'
         AND (state IN('RecoveryRequired','NeedsResubmission')
              OR (state='NeedsClarification' AND conversation_id!=?2)))",
        params![specification_id, conversation_id],
        |row| row.get(0),
    )?;
    if held {
        return Ok(());
    }
    skip_held_requests(tx, &specification_id)?;
    tx.execute(
        "UPDATE editing_specs SET paused=0,reason=NULL,revision=revision+1 WHERE specification_id=?1",
        [&specification_id],
    )?;
    Ok(())
}

#[cfg(test)]
mod one_session_tests;
#[cfg(test)]
mod tests;
