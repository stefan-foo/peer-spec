//! Queue presentation derived from the rules the scheduler enforces (REQ-047.1; design §6,
//! "Editing activity presentation").
//!
//! The native app used to re-derive these from the job list (`EditingActivity.swift`:
//! `orderedQueuedJobs`, the blocker set, `needsAttention`, `canRunNow`, `EditingQueueArrows.canMove`),
//! next to the commands that enforce the same rules (`reorder_editing_queue`,
//! `claim_parallel_dispatch`, `resume_editing_queue` and the dispatcher). Here the rules live once:
//! the commands and the presentation call the same predicate or the same function, so a control
//! is offered exactly when its command would be admitted by the rule it names. Commands still
//! revalidate under the writer (job versions, queue revision, capacity, source fences); the
//! presentation is advice, never authority.
use super::*;
use std::collections::HashSet;

/// The SQL form of [`EditingJobState::holds_queue_until_skipped`]; the two lists change together.
pub(super) const HOLDS_QUEUE_UNTIL_SKIPPED: &str =
    "state IN('Failed','Rejected','Cancelled','NeedsClarification')";

/// The jobs a person may start now, outside the queue (Run now), and the claim that starts one.
///
/// The job is a waiting Sequential request without a prerequisite whose run has not started,
/// in a Sequential specification whose selected mode has become effective, in the generation
/// that admitted it. [`claim_parallel_dispatch`](super::claim_parallel_dispatch) adds the job's
/// identity and version to this condition; [`annotate`] lists the matching jobs.
pub(super) const RUN_NOW_ELIGIBLE: &str = "FROM editing_jobs j JOIN agent_runs r ON r.id=j.id JOIN editing_specs e ON e.specification_id=j.specification_id WHERE j.mode='SequentialSessions' AND j.state='Queued' AND j.requires_job_id IS NULL AND json_extract(r.snapshot,'$.status')='Queued' AND e.effective_mode='SequentialSessions' AND e.selected_mode=e.effective_mode AND j.generation=e.generation";

impl EditingJobState {
    /// The job ended in a state the person has to look at: it failed, was rejected, needs
    /// recovery, needs resubmission or needs clarification.
    pub fn needs_attention(self) -> bool {
        matches!(
            self,
            Self::Failed
                | Self::Rejected
                | Self::RecoveryRequired
                | Self::NeedsResubmission
                | Self::NeedsClarification
        )
    }

    /// The job ended without a fulfilled result and holds the ordered queue until the person
    /// skips it (`resume_editing_queue` with `continue_after_failure`) or revises it.
    pub fn holds_queue_until_skipped(self) -> bool {
        matches!(
            self,
            Self::Failed | Self::Rejected | Self::Cancelled | Self::NeedsClarification
        )
    }
}

/// Why a paused ordered queue does not continue, in the order the dispatcher checks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum QueueBlockerKind {
    /// Jobs ended Failed, Rejected, Cancelled or NeedsClarification. Skipping them
    /// (`resume_editing_queue` with `continue_after_failure`) resumes the queue; requests that
    /// require a skipped result stay held.
    NeedsAttention,
    /// A job's source operation needs the user's resolution (RecoveryRequired); the queue cannot
    /// be skipped past it.
    RecoveryRequired,
    /// Waiting requests were admitted in another editing mode and need explicit resubmission.
    NeedsResubmission,
}

/// The jobs that hold a paused ordered queue, and why.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct QueueBlocker {
    pub job_ids: Vec<String>,
    pub kind: QueueBlockerKind,
}

/// A waiting job is one the ordered queue will run: Queued, in an ordered (not Parallel) mode.
fn is_waiting(job: &EditingJob) -> bool {
    job.state == EditingJobState::Queued && job.mode != EditingMode::ParallelSessions
}

/// Whether `order` places every job after its prerequisite. A job whose prerequisite is not in
/// `order` (settled, or another queue) is unconstrained. `reorder_editing_queue` refuses an
/// order for which this is false.
pub(super) fn respects_prerequisites(order: &[(&str, Option<&str>)]) -> bool {
    order.iter().enumerate().all(|(index, (_, requires))| {
        requires.is_none_or(|required| !order[index..].iter().any(|(id, _)| *id == required))
    })
}

/// Fills the presentation fields of `jobs`, listed in queue order, and returns the blocker of a
/// paused ordered queue. Reads only; starts nothing.
pub(super) fn annotate(
    connection: &rusqlite::Connection,
    specification_id: &str,
    effective_mode: EditingMode,
    paused: bool,
    jobs: &mut [EditingJob],
) -> Result<Option<QueueBlocker>, WorkbenchError> {
    let reserved: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM source_reservations WHERE specification_id=?1)",
        [specification_id],
        |row| row.get(0),
    )?;
    let run_now: HashSet<String> = if reserved {
        HashSet::new()
    } else {
        connection
            .prepare(&format!(
                "SELECT j.id {RUN_NOW_ELIGIBLE} AND j.specification_id=?1"
            ))?
            .query_map([specification_id], |row| row.get(0))?
            .collect::<Result<_, _>>()?
    };
    Ok(annotate_jobs(effective_mode, paused, &run_now, jobs))
}

/// [`annotate`] without the database: `run_now` lists the jobs that satisfy [`RUN_NOW_ELIGIBLE`] in
/// a specification no source operation holds.
fn annotate_jobs(
    effective_mode: EditingMode,
    paused: bool,
    run_now: &HashSet<String>,
    jobs: &mut [EditingJob],
) -> Option<QueueBlocker> {
    let ordered = effective_mode != EditingMode::ParallelSessions;
    let waiting: Vec<(usize, String, Option<String>)> = jobs
        .iter()
        .enumerate()
        .filter(|(_, job)| is_waiting(job))
        .map(|(index, job)| (index, job.job_id.clone(), job.requires_job_id.clone()))
        .collect();
    let order: Vec<(&str, Option<&str>)> = waiting
        .iter()
        .map(|(_, id, requires)| (id.as_str(), requires.as_deref()))
        .collect();
    for (position, (index, _, _)) in waiting.iter().enumerate() {
        let swapped = |other: usize| {
            let mut candidate = order.clone();
            candidate.swap(position, other);
            respects_prerequisites(&candidate)
        };
        let job = &mut jobs[*index];
        job.queue_position = Some(position as u64 + 1);
        job.can_move_earlier = ordered && position > 0 && swapped(position - 1);
        job.can_move_later = ordered && position + 1 < order.len() && swapped(position + 1);
    }
    for job in jobs.iter_mut() {
        job.needs_attention = job.state.needs_attention();
        job.can_run_now = run_now.contains(&job.job_id);
    }
    blocker(effective_mode, paused, jobs)
}

/// The jobs that hold a paused ordered queue, by the dispatcher's own barrier states: ended jobs
/// that must be skipped, then jobs needing recovery, then waiting requests of another mode.
/// Parallel sessions never block the queue, and an unpaused or Parallel specification has no
/// blocker.
fn blocker(mode: EditingMode, paused: bool, jobs: &[EditingJob]) -> Option<QueueBlocker> {
    if mode == EditingMode::ParallelSessions || !paused {
        return None;
    }
    let ids = |holds: fn(EditingJobState) -> bool| -> Vec<String> {
        jobs.iter()
            .filter(|job| job.mode != EditingMode::ParallelSessions && holds(job.state))
            .map(|job| job.job_id.clone())
            .collect()
    };
    [
        (
            QueueBlockerKind::NeedsAttention,
            ids(EditingJobState::holds_queue_until_skipped),
        ),
        (
            QueueBlockerKind::RecoveryRequired,
            ids(|state| state == EditingJobState::RecoveryRequired),
        ),
        (
            QueueBlockerKind::NeedsResubmission,
            ids(|state| state == EditingJobState::NeedsResubmission),
        ),
    ]
    .into_iter()
    .find(|(_, job_ids)| !job_ids.is_empty())
    .map(|(kind, job_ids)| QueueBlocker { job_ids, kind })
}

#[cfg(test)]
mod tests;
