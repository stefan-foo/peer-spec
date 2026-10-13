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
    "state IN('Failed','Rejected','NeedsClarification')";

/// The SQL condition, for an `editing_jobs` row aliased `j` joined with its `editing_specs` row
/// aliased `e`, that the job holds its paused ordered queue: the queue is paused in an ordered
/// mode and the job is an ordered request in a state [`EditingJobState::holds_paused_queue`]
/// names, which is every state [`blocker`] reports. The state list and the predicate change together.
pub(crate) const HOLDS_PAUSED_QUEUE: &str = "e.paused=1 AND e.effective_mode!='ParallelSessions' AND j.mode!='ParallelSessions' AND j.state IN('Failed','Rejected','NeedsClarification','RecoveryRequired','NeedsResubmission')";

/// SQL condition for an editing job `j` that is waiting for dispatch or executing a request.
/// Review and held/terminal jobs are not working; active reconciliation is represented by its run.
pub(crate) const WORKING_JOB: &str = "j.state IN('Queued','Running')";

/// The SQL form of [`EditingJobState::revisable`]; the two lists change together.
pub(super) const REVISABLE: &str = "state IN('Queued','NeedsResubmission','Failed','Rejected','Cancelled','RecoveryRequired','NeedsClarification')";

/// The SQL form of [`EditingJobState::retryable`]; the two lists change together.
pub(super) const RETRYABLE: &str = "state IN('Failed','Rejected','Cancelled','NeedsClarification')";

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
    /// retries it (`retry_editing_job`), skips it (`resume_editing_queue` with
    /// `continue_after_failure`) or revises it. A stopped (Cancelled) job does not hold the queue:
    /// Stop and Quit interrupt one request without wedging the ones after it.
    pub fn holds_queue_until_skipped(self) -> bool {
        matches!(
            self,
            Self::Failed | Self::Rejected | Self::NeedsClarification
        )
    }

    /// The job holds a paused ordered queue until the person acts on it: it must be retried or
    /// skipped, needs source recovery or needs resubmission. These are the states of every
    /// [`QueueBlockerKind`]; the SQL form is [`HOLDS_PAUSED_QUEUE`].
    pub fn holds_paused_queue(self) -> bool {
        self.holds_queue_until_skipped()
            || matches!(self, Self::RecoveryRequired | Self::NeedsResubmission)
    }

    /// The states `revise_queued_edit` supersedes: waiting, or ended or held without a result.
    pub fn revisable(self) -> bool {
        matches!(
            self,
            Self::Queued
                | Self::NeedsResubmission
                | Self::Failed
                | Self::Rejected
                | Self::Cancelled
                | Self::RecoveryRequired
                | Self::NeedsClarification
        )
    }

    /// The job ended without a result and can run again with the same input
    /// (`retry_editing_job`): it failed, was rejected, was stopped or needs clarification.
    pub fn retryable(self) -> bool {
        matches!(
            self,
            Self::Failed | Self::Rejected | Self::Cancelled | Self::NeedsClarification
        )
    }

    /// The pause a settled or held job puts on its ordered queue: a failure, a rejection, a
    /// question for the person or a source recovery. Every other state lets the queue continue.
    pub(super) fn pause_reason(self) -> Option<QueuePauseReason> {
        match self {
            Self::Failed => Some(QueuePauseReason::RequestFailed),
            Self::Rejected => Some(QueuePauseReason::ResultRejected),
            Self::NeedsClarification => Some(QueuePauseReason::NeedsClarification),
            Self::RecoveryRequired => Some(QueuePauseReason::RecoveryRequired),
            _ => None,
        }
    }
}

/// Why an ordered queue is paused. The core writes the canonical text of each reason as the
/// queue's stored pause text and derives the reason back from it, so no schema column holds it;
/// [`QueuePauseReason::DispatchFailed`] is the one reason whose text is a diagnostic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum QueuePauseReason {
    /// The person pressed Pause.
    User,
    /// The app quit or restarted while the queue held unsettled work (SPEC-002 REQ-1.3); the
    /// queue waits for Resume.
    Restart,
    /// The queue could not be restored after restart; a recovery blocker says why.
    RestoreFailed,
    /// A request failed; Retry runs it again, Resume continues without it.
    RequestFailed,
    /// A request's result was rejected; Retry runs it again, Resume continues without it.
    ResultRejected,
    /// A request needs the person's answer before the queue continues.
    NeedsClarification,
    /// A source operation needs the person's recovery before the queue continues.
    RecoveryRequired,
    /// Waiting requests were admitted in another editing mode and need resubmission.
    NeedsResubmission,
    /// Dispatching the next request failed unexpectedly; the stored text is the diagnostic.
    DispatchFailed,
}

/// The stored text of a shutdown pause; it reads back as [`QueuePauseReason::Restart`].
pub(crate) const PAUSED_DURING_SHUTDOWN: &str = "Queue paused during shutdown";
/// The claim's pause text before reasons were typed, optionally followed by ": <state>".
const LEGACY_ATTENTION: &str = "Predecessor needs attention";

impl QueuePauseReason {
    /// The canonical stored text of this reason, or `None` for [`Self::DispatchFailed`], whose
    /// text is the failure's diagnostic.
    pub(super) fn stored_text(self) -> Option<&'static str> {
        Some(match self {
            Self::User => "Queue paused",
            Self::Restart => "Queue paused after restart",
            Self::RestoreFailed => "Queue activation failed after restart",
            Self::RequestFailed => "A request failed",
            Self::ResultRejected => "A request's result was rejected",
            Self::NeedsClarification => "A request needs clarification",
            Self::RecoveryRequired => "A request needs source recovery",
            Self::NeedsResubmission => {
                "Waiting request needs explicit resubmission for this editing mode"
            }
            Self::DispatchFailed => return None,
        })
    }

    /// The reason a stored pause text records. Texts written before reasons were typed map to
    /// the reason their writer meant; only the dispatcher's failure diagnostic is free text, so
    /// any other text is [`Self::DispatchFailed`].
    pub(super) fn from_stored(text: &str) -> Self {
        const TYPED: [QueuePauseReason; 8] = [
            QueuePauseReason::User,
            QueuePauseReason::Restart,
            QueuePauseReason::RestoreFailed,
            QueuePauseReason::RequestFailed,
            QueuePauseReason::ResultRejected,
            QueuePauseReason::NeedsClarification,
            QueuePauseReason::RecoveryRequired,
            QueuePauseReason::NeedsResubmission,
        ];
        if let Some(reason) = TYPED
            .into_iter()
            .find(|reason| reason.stored_text() == Some(text))
        {
            return reason;
        }
        if text == PAUSED_DURING_SHUTDOWN {
            return Self::Restart;
        }
        if text == "A required predecessor result is not fulfilled" {
            return Self::RequestFailed;
        }
        if let Some(rest) = text.strip_prefix(LEGACY_ATTENTION) {
            return match rest.trim_start_matches(':').trim() {
                "Rejected" => Self::ResultRejected,
                "NeedsClarification" => Self::NeedsClarification,
                "RecoveryRequired" => Self::RecoveryRequired,
                _ => Self::RequestFailed,
            };
        }
        Self::DispatchFailed
    }
}

/// Why a paused ordered queue does not continue, in the order the dispatcher checks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum QueueBlockerKind {
    /// Jobs ended Failed, Rejected or NeedsClarification. Retrying or skipping them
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
/// paused ordered queue. `stop_windows` lists the jobs whose session-stop deadline has not
/// passed. Reads only; starts nothing.
pub(super) fn annotate(
    connection: &rusqlite::Connection,
    specification_id: &str,
    effective_mode: EditingMode,
    mode_change_pending: bool,
    paused: bool,
    stop_windows: &HashSet<String>,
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
    Ok(annotate_jobs(
        effective_mode,
        mode_change_pending,
        paused,
        &run_now,
        stop_windows,
        jobs,
    ))
}

/// [`annotate`] without the database: `run_now` lists the jobs that satisfy [`RUN_NOW_ELIGIBLE`] in
/// a specification no source operation holds; `stop_windows` the jobs inside a session-stop
/// window. `jobs` lists the queue rows in queue order and then
/// any Parallel admission records, so the requests before a revisable job are exactly those a
/// revision may require.
fn annotate_jobs(
    effective_mode: EditingMode,
    mode_change_pending: bool,
    paused: bool,
    run_now: &HashSet<String>,
    stop_windows: &HashSet<String>,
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
    let active_session_request = jobs
        .iter()
        .any(|job| job.mode == EditingMode::SingleWorker && job.run.status.is_active());
    for (position, (index, _, _)) in waiting.iter().enumerate() {
        let swapped = |other: usize| {
            let mut candidate = order.clone();
            candidate.swap(position, other);
            respects_prerequisites(&candidate)
        };
        let job = &mut jobs[*index];
        job.queue_position = Some(position as u64 + 1);
        job.session_position = (job.mode == EditingMode::SingleWorker)
            .then_some(position as u64 + 1 + u64::from(active_session_request));
        job.can_move_earlier = ordered
            && effective_mode != EditingMode::SingleWorker
            && position > 0
            && swapped(position - 1);
        job.can_move_later = ordered
            && effective_mode != EditingMode::SingleWorker
            && position + 1 < order.len()
            && swapped(position + 1);
    }
    for index in 0..jobs.len() {
        let in_queue = ordered && jobs[index].mode != EditingMode::ParallelSessions;
        let can_revise = in_queue && jobs[index].state.revisable();
        let prerequisite_choices = if can_revise {
            jobs[..index]
                .iter()
                .filter(|earlier| {
                    !matches!(
                        earlier.state,
                        EditingJobState::Skipped | EditingJobState::Superseded
                    )
                })
                .map(|earlier| earlier.job_id.clone())
                .collect()
        } else {
            Vec::new()
        };
        let job = &mut jobs[index];
        if job.mode == EditingMode::SingleWorker && job.run.status.is_active() {
            job.session_position = Some(1);
        }
        job.needs_attention = job.state.needs_attention();
        job.can_run_now = run_now.contains(&job.job_id);
        job.can_revise = can_revise;
        job.can_retry =
            in_queue && job.mode == effective_mode && !mode_change_pending && job.state.retryable();
        // The eligibility `resume_editing_session` enforces, once settlement confirmed the stop.
        job.can_resume = stop_windows.contains(&job.job_id)
            && job.state == EditingJobState::Cancelled
            && job.run.status == AgentRunStatus::Stopped;
        job.prerequisite_choices = prerequisite_choices;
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
