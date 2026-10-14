//! Typed native commands for independently configured specification editing activity.
use crate::agent::AgentRun;
use crate::{Workbench, WorkbenchError, run};
use peer_spec_core::{Lane, agent::scheduling as core};

/// Saved specification execution selection; changes activate after existing work settles.
#[derive(uniffi::Enum)]
pub enum EditingMode {
    ParallelSessions,
    SequentialSessions,
    SingleWorker,
}
impl From<EditingMode> for core::EditingMode {
    fn from(value: EditingMode) -> Self {
        match value {
            EditingMode::ParallelSessions => Self::ParallelSessions,
            EditingMode::SequentialSessions => Self::SequentialSessions,
            EditingMode::SingleWorker => Self::SingleWorker,
        }
    }
}
impl From<core::EditingMode> for EditingMode {
    fn from(value: core::EditingMode) -> Self {
        match value {
            core::EditingMode::ParallelSessions => Self::ParallelSessions,
            core::EditingMode::SequentialSessions => Self::SequentialSessions,
            core::EditingMode::SingleWorker => Self::SingleWorker,
        }
    }
}
/// Additional captured conflict authority, independent of automatic approval.
#[derive(uniffi::Enum)]
pub enum ConflictPolicy {
    CurrentBehavior,
    CleanMerge,
    ReconcileOverlap,
}
impl From<ConflictPolicy> for core::ConflictPolicy {
    fn from(value: ConflictPolicy) -> Self {
        match value {
            ConflictPolicy::CurrentBehavior => Self::CurrentBehavior,
            ConflictPolicy::CleanMerge => Self::CleanMerge,
            ConflictPolicy::ReconcileOverlap => Self::ReconcileOverlap,
        }
    }
}
impl From<core::ConflictPolicy> for ConflictPolicy {
    fn from(value: core::ConflictPolicy) -> Self {
        match value {
            core::ConflictPolicy::CurrentBehavior => Self::CurrentBehavior,
            core::ConflictPolicy::CleanMerge => Self::CleanMerge,
            core::ConflictPolicy::ReconcileOverlap => Self::ReconcileOverlap,
        }
    }
}
/// Durable job/source outcome; terminal provider state alone does not imply application.
#[derive(uniffi::Enum)]
pub enum EditingJobState {
    Queued,
    Running,
    WaitingForReview,
    Applied,
    AlreadySatisfied,
    NoChanges,
    Failed,
    Cancelled,
    Rejected,
    RecoveryRequired,
    NeedsResubmission,
    Skipped,
    NeedsClarification,
    Superseded,
}
impl From<EditingJobState> for core::EditingJobState {
    fn from(value: EditingJobState) -> Self {
        match value {
            EditingJobState::Queued => Self::Queued,
            EditingJobState::Running => Self::Running,
            EditingJobState::WaitingForReview => Self::WaitingForReview,
            EditingJobState::Applied => Self::Applied,
            EditingJobState::AlreadySatisfied => Self::AlreadySatisfied,
            EditingJobState::NoChanges => Self::NoChanges,
            EditingJobState::Failed => Self::Failed,
            EditingJobState::Cancelled => Self::Cancelled,
            EditingJobState::Rejected => Self::Rejected,
            EditingJobState::RecoveryRequired => Self::RecoveryRequired,
            EditingJobState::NeedsResubmission => Self::NeedsResubmission,
            EditingJobState::Skipped => Self::Skipped,
            EditingJobState::NeedsClarification => Self::NeedsClarification,
            EditingJobState::Superseded => Self::Superseded,
        }
    }
}
impl From<core::EditingJobState> for EditingJobState {
    fn from(value: core::EditingJobState) -> Self {
        match value {
            core::EditingJobState::Queued => Self::Queued,
            core::EditingJobState::Running => Self::Running,
            core::EditingJobState::WaitingForReview => Self::WaitingForReview,
            core::EditingJobState::Applied => Self::Applied,
            core::EditingJobState::AlreadySatisfied => Self::AlreadySatisfied,
            core::EditingJobState::NoChanges => Self::NoChanges,
            core::EditingJobState::Failed => Self::Failed,
            core::EditingJobState::Cancelled => Self::Cancelled,
            core::EditingJobState::Rejected => Self::Rejected,
            core::EditingJobState::RecoveryRequired => Self::RecoveryRequired,
            core::EditingJobState::NeedsResubmission => Self::NeedsResubmission,
            core::EditingJobState::Skipped => Self::Skipped,
            core::EditingJobState::NeedsClarification => Self::NeedsClarification,
            core::EditingJobState::Superseded => Self::Superseded,
        }
    }
}
/// Defaults/overrides for subsequent submissions; existing jobs retain their captured settings.
#[derive(uniffi::Record)]
pub struct EditingOptions {
    pub default_mode: EditingMode,
    pub conflict_policy: ConflictPolicy,
    pub fresh_context: bool,
    pub worker_model: Option<crate::agent::ModelRef>,
    pub worker_reasoning: Option<String>,
    pub idle_context_minutes: Option<u32>,
}
impl From<EditingOptions> for core::EditingOptions {
    fn from(v: EditingOptions) -> Self {
        Self {
            default_mode: v.default_mode.into(),
            conflict_policy: v.conflict_policy.into(),
            fresh_context: v.fresh_context,
            worker_model: v.worker_model.map(Into::into),
            worker_reasoning: v.worker_reasoning,
            idle_context_minutes: v.idle_context_minutes,
        }
    }
}
impl From<core::EditingOptions> for EditingOptions {
    fn from(v: core::EditingOptions) -> Self {
        Self {
            default_mode: v.default_mode.into(),
            conflict_policy: v.conflict_policy.into(),
            fresh_context: v.fresh_context,
            worker_model: v.worker_model.map(Into::into),
            worker_reasoning: v.worker_reasoning,
            idle_context_minutes: v.idle_context_minutes,
        }
    }
}
/// Origin-bound instruction and inspectable provider/source evidence.
#[derive(uniffi::Record)]
pub struct EditingJob {
    pub job_id: String,
    pub conversation_id: String,
    pub instruction: String,
    /// Durable admission time; absent when an older request's triggering discussion was deleted.
    pub submitted_at: Option<String>,
    /// Immutable admission order, independent of mutable execution order.
    pub submission_order: i64,
    pub mode: EditingMode,
    pub version: i64,
    pub state: EditingJobState,
    pub requires_job_id: Option<String>,
    pub diagnostic: Option<String>,
    pub run: AgentRun,
    pub proposal_id: Option<String>,
    /// One-based place among the waiting jobs of the ordered queue; absent for other jobs.
    pub queue_position: Option<u64>,
    pub needs_attention: bool,
    /// Run now is admissible by the core's claim rule (capacity and source fences are checked again).
    pub can_run_now: bool,
    /// Swapping with the previous or next waiting job keeps every prerequisite first.
    pub can_move_earlier: bool,
    pub can_move_later: bool,
    /// `resume_editing_session` admits this job: its stop is confirmed and its continuation
    /// window has not passed.
    pub can_resume: bool,
    /// `revise_queued_edit` admits this job.
    pub can_revise: bool,
    /// `retry_editing_job` admits this job: it ended without a result in the ordered mode.
    pub can_retry: bool,
    /// The earlier requests a revision may require, in queue order; empty unless `can_revise`.
    pub prerequisite_choices: Vec<String>,
}
impl From<core::EditingJob> for EditingJob {
    fn from(v: core::EditingJob) -> Self {
        Self {
            job_id: v.job_id,
            conversation_id: v.conversation_id,
            instruction: v.instruction,
            submitted_at: v.submitted_at,
            submission_order: v.submission_order,
            mode: v.mode.into(),
            version: v.version,
            state: v.state.into(),
            requires_job_id: v.requires_job_id,
            diagnostic: v.diagnostic,
            run: v.run.into(),
            proposal_id: v.proposal_id,
            queue_position: v.queue_position,
            needs_attention: v.needs_attention,
            can_run_now: v.can_run_now,
            can_move_earlier: v.can_move_earlier,
            can_move_later: v.can_move_later,
            can_resume: v.can_resume,
            can_revise: v.can_revise,
            can_retry: v.can_retry,
            prerequisite_choices: v.prerequisite_choices,
        }
    }
}
/// Why an ordered queue is paused.
#[derive(uniffi::Enum)]
pub enum QueuePauseReason {
    User,
    /// The app quit or restarted with unsettled work; the queue waits for Resume.
    Restart,
    /// The queue could not be restored after restart.
    RestoreFailed,
    RequestFailed,
    ResultRejected,
    NeedsClarification,
    RecoveryRequired,
    NeedsResubmission,
    /// Dispatch failed unexpectedly; `EditingActivity.reason` holds the diagnostic.
    DispatchFailed,
}
impl From<core::QueuePauseReason> for QueuePauseReason {
    fn from(value: core::QueuePauseReason) -> Self {
        match value {
            core::QueuePauseReason::User => Self::User,
            core::QueuePauseReason::Restart => Self::Restart,
            core::QueuePauseReason::RestoreFailed => Self::RestoreFailed,
            core::QueuePauseReason::RequestFailed => Self::RequestFailed,
            core::QueuePauseReason::ResultRejected => Self::ResultRejected,
            core::QueuePauseReason::NeedsClarification => Self::NeedsClarification,
            core::QueuePauseReason::RecoveryRequired => Self::RecoveryRequired,
            core::QueuePauseReason::NeedsResubmission => Self::NeedsResubmission,
            core::QueuePauseReason::DispatchFailed => Self::DispatchFailed,
        }
    }
}
/// Why a paused ordered queue does not continue.
#[derive(uniffi::Enum)]
pub enum QueueBlockerKind {
    /// Failed, Rejected or NeedsClarification jobs; retrying or skipping them resumes the queue.
    NeedsAttention,
    /// A source operation needs the user's resolution; it cannot be skipped.
    RecoveryRequired,
    /// Waiting requests of another editing mode need explicit resubmission.
    NeedsResubmission,
}
impl From<core::QueueBlockerKind> for QueueBlockerKind {
    fn from(value: core::QueueBlockerKind) -> Self {
        match value {
            core::QueueBlockerKind::NeedsAttention => Self::NeedsAttention,
            core::QueueBlockerKind::RecoveryRequired => Self::RecoveryRequired,
            core::QueueBlockerKind::NeedsResubmission => Self::NeedsResubmission,
        }
    }
}
/// The jobs that hold a paused ordered queue, and why.
#[derive(uniffi::Record)]
pub struct QueueBlocker {
    pub job_ids: Vec<String>,
    pub kind: QueueBlockerKind,
}
impl From<core::QueueBlocker> for QueueBlocker {
    fn from(value: core::QueueBlocker) -> Self {
        Self {
            job_ids: value.job_ids,
            kind: value.kind.into(),
        }
    }
}
/// Read-only activity snapshot; reading it never dispatches work.
#[derive(uniffi::Record)]
pub struct EditingActivity {
    pub specification_id: String,
    pub effective_mode: EditingMode,
    pub selected_mode: EditingMode,
    pub generation: i64,
    pub revision: i64,
    pub paused: bool,
    /// The stored pause text (the diagnostic of a failed dispatch).
    pub reason: Option<String>,
    /// Why the queue is paused; absent while it runs.
    pub pause_reason: Option<QueuePauseReason>,
    /// A request needs attention, or the queue is paused for a reason other than Pause.
    pub needs_attention: bool,
    pub mode_change_pending: bool,
    pub options: EditingOptions,
    pub uses_app_default: bool,
    /// Effective specification approval, before a discussion override.
    pub automatically_apply_edits: bool,
    /// The specification's own approval; None follows the app's edit preference.
    pub automatically_apply_edits_override: Option<bool>,
    pub jobs: Vec<EditingJob>,
    /// Why a paused ordered queue does not continue; absent otherwise.
    pub blocker: Option<QueueBlocker>,
    pub context_events: Vec<String>,
    pub next_context_action: Option<String>,
    /// Whether the worker's provider can compact its context; absent while no provider is
    /// configured. Fresh context is always available.
    pub compact_context: Option<crate::agent::Capability>,
}
impl From<core::EditingActivity> for EditingActivity {
    fn from(v: core::EditingActivity) -> Self {
        Self {
            specification_id: v.specification_id,
            effective_mode: v.effective_mode.into(),
            selected_mode: v.selected_mode.into(),
            generation: v.generation,
            revision: v.revision,
            paused: v.paused,
            reason: v.reason,
            pause_reason: v.pause_reason.map(Into::into),
            needs_attention: v.needs_attention,
            mode_change_pending: v.mode_change_pending,
            options: v.options.into(),
            uses_app_default: v.uses_app_default,
            automatically_apply_edits: v.automatically_apply_edits,
            automatically_apply_edits_override: v.automatically_apply_edits_override,
            jobs: v.jobs.into_iter().map(Into::into).collect(),
            blocker: v.blocker.map(Into::into),
            context_events: v.context_events,
            next_context_action: v.next_context_action,
            compact_context: v.compact_context.map(Into::into),
        }
    }
}
#[uniffi::export]
impl Workbench {
    /// Why the specification's queue dispatcher stopped without recording a pause, if it did since
    /// the queue was last resumed; a `RecoveryChanged` notice announces it. Reads memory only.
    pub fn editing_dispatch_failure(&self, specification_id: String) -> Option<String> {
        self.inner.editing_dispatch_failure(&specification_id)
    }
    /// Withdraws this chat's waiting Sequential work (and a stopped job inside its continuation
    /// window) after an explicit Ask decision; siblings and Single worker jobs are retained.
    ///
    /// # Errors
    ///
    /// `Conflict` when the queue is not at `revision`, the chat's Sequential job is executing or
    /// has changes to resolve, or a dispatch claimed a job first.
    pub async fn dequeue_editing_session(
        &self,
        conversation_id: String,
        revision: i64,
    ) -> Result<EditingActivity, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Mutation, move |_| {
            inner.dequeue_editing_session(&conversation_id, revision)
        })
        .await?
        .into())
    }
    /// Stops queue-owned execution with a five-second continuation window.
    ///
    /// # Errors
    ///
    /// `Conflict` when the job is not at `version`, is not a running or clarifying ordered job,
    /// is already stopping, or its run is no longer active.
    pub async fn stop_editing_session(
        &self,
        job_id: String,
        version: i64,
    ) -> Result<EditingActivity, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Mutation, move |_| {
            inner.stop_editing_session(&job_id, version)
        })
        .await?
        .into())
    }
    /// Continues the exact stopped job under `new_run_id` at the same queue position, with its
    /// captured input and provider context (`EditingJob::can_resume`).
    ///
    /// # Errors
    ///
    /// `Conflict` when the job is not at `version`, its window elapsed, its stop is not confirmed,
    /// a provider still owns it or the generation changed; a source operation or deletion of its
    /// discussion refuses it as for a revision.
    pub async fn resume_editing_session(
        &self,
        job_id: String,
        version: i64,
        new_run_id: String,
    ) -> Result<EditingActivity, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Mutation, move |_| {
            inner.resume_editing_session(&job_id, version, &new_run_id)
        })
        .await?
        .into())
    }
    pub async fn editing_options(&self) -> Result<EditingOptions, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| inner.editing_options())
            .await?
            .into())
    }
    pub async fn save_editing_options(
        &self,
        options: EditingOptions,
    ) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Mutation, move |_| {
            inner.save_editing_options(options.into())
        })
        .await
    }
    pub async fn save_specification_editing_options(
        &self,
        specification_id: String,
        options: Option<EditingOptions>,
        revision: i64,
    ) -> Result<EditingActivity, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Mutation, move |_| {
            inner.save_specification_editing_options(
                &specification_id,
                options.map(Into::into),
                revision,
            )
        })
        .await?
        .into())
    }
    /// Saves the specification's own "Auto-accept edits", or None to follow the app preference.
    pub async fn save_specification_automatic_edit_approval(
        &self,
        specification_id: String,
        value: Option<bool>,
        revision: i64,
    ) -> Result<EditingActivity, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Mutation, move |_| {
            inner.save_specification_automatic_edit_approval(&specification_id, value, revision)
        })
        .await?
        .into())
    }
    /// Reads queue freshness without reconstructing history or changing scheduling state.
    pub async fn editing_queue_revision(
        &self,
        specification_id: String,
    ) -> Result<i64, WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Interactive, move |_| {
            inner.editing_queue_revision(&specification_id)
        })
        .await
    }
    pub async fn editing_activity(
        &self,
        specification_id: String,
    ) -> Result<EditingActivity, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| {
            inner.editing_activity(&specification_id)
        })
        .await?
        .into())
    }
    pub async fn select_editing_mode(
        &self,
        specification_id: String,
        mode: EditingMode,
        revision: i64,
    ) -> Result<EditingActivity, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Mutation, move |_| {
            inner.select_editing_mode(&specification_id, mode.into(), revision)
        })
        .await?
        .into())
    }
    pub async fn pause_editing_queue(
        &self,
        specification_id: String,
        revision: i64,
    ) -> Result<EditingActivity, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Mutation, move |_| {
            inner.pause_editing_queue(&specification_id, revision)
        })
        .await?
        .into())
    }
    pub async fn resume_editing_queue(
        &self,
        specification_id: String,
        revision: i64,
        continue_after_failure: bool,
    ) -> Result<EditingActivity, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Mutation, move |_| {
            inner.resume_editing_queue(&specification_id, revision, continue_after_failure)
        })
        .await?
        .into())
    }
    pub async fn reorder_editing_queue(
        &self,
        specification_id: String,
        revision: i64,
        job_ids: Vec<String>,
    ) -> Result<EditingActivity, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Mutation, move |_| {
            inner.reorder_editing_queue(&specification_id, revision, job_ids)
        })
        .await?
        .into())
    }
    pub async fn cancel_queued_edit(
        &self,
        job_id: String,
        version: i64,
    ) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Control, move |_| {
            inner.cancel_queued_edit(&job_id, version)
        })
        .await
    }
    /// Runs a request that ended without a result again under `new_id` (same input, same queue
    /// position) and resumes the queue when nothing else holds it and it was not paused by Pause.
    pub async fn retry_editing_job(
        &self,
        job_id: String,
        version: i64,
        new_id: String,
    ) -> Result<EditingActivity, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Mutation, move |_| {
            inner.retry_editing_job(&job_id, version, &new_id)
        })
        .await?
        .into())
    }
    /// Explicitly starts one eligible Sequential request in parallel, retaining its captured input.
    /// Stale versions, dependencies, pending mode changes and provider/source limits remain checked.
    pub async fn run_queued_edit_now(
        &self,
        job_id: String,
        version: i64,
    ) -> Result<AgentRun, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Mutation, move |_| {
            inner.run_queued_edit_now(&job_id, version)
        })
        .await?
        .into())
    }
    /// Schedules a context action for the next explicit submission; no provider starts here.
    pub async fn next_worker_context(
        &self,
        specification_id: String,
        revision: i64,
        compact: bool,
    ) -> Result<EditingActivity, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Mutation, move |_| {
            inner.next_worker_context(&specification_id, revision, compact)
        })
        .await?
        .into())
    }
    /// Supersedes waiting input atomically and preserves its attribution and original version.
    pub async fn revise_queued_edit(
        &self,
        job_id: String,
        version: i64,
        queue_revision: i64,
        new_id: String,
        instruction: String,
        requires: Option<String>,
    ) -> Result<EditingActivity, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Mutation, move |_| {
            inner.revise_queued_edit(
                &job_id,
                version,
                queue_revision,
                &new_id,
                &instruction,
                requires.as_deref(),
            )
        })
        .await?
        .into())
    }
}
