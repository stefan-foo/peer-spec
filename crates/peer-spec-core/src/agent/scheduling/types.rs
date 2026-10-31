//! Finite execution, configuration and source-outcome values exposed by the core.
use super::*;
/// Per-specification execution policy; changes activate after existing editing work settles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum EditingMode {
    #[default]
    ParallelSessions,
    SequentialSessions,
    /// One persistent specification session for every Ask and Edit, in submission order.
    SingleWorker,
}
/// Additional captured authority, independent of edit approval and execution order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ConflictPolicy {
    #[default]
    CurrentBehavior,
    CleanMerge,
    ReconcileOverlap,
}
/// Defaults for subsequently submitted jobs; specification overrides replace this explicit snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct EditingOptions {
    pub default_mode: EditingMode,
    pub conflict_policy: ConflictPolicy,
    pub fresh_context: bool,
    /// The Single worker's model override; with `worker_reasoning`, or neither.
    pub worker_model: Option<ModelRef>,
    pub worker_reasoning: Option<String>,
    #[serde(default)]
    pub idle_context_minutes: Option<u32>,
}
impl Default for EditingOptions {
    fn default() -> Self {
        Self {
            default_mode: EditingMode::ParallelSessions,
            conflict_policy: ConflictPolicy::CurrentBehavior,
            fresh_context: false,
            worker_model: None,
            worker_reasoning: None,
            idle_context_minutes: None,
        }
    }
}
impl EditingOptions {
    pub(super) fn validate(&self) -> Result<(), WorkbenchError> {
        if self.idle_context_minutes == Some(0)
            || self.idle_context_minutes.is_some_and(|v| v > 10080)
        {
            return Err(WorkbenchError::InvalidInput(
                "Worker inactivity must be between one minute and seven days, or disabled.".into(),
            ));
        }
        if self
            .worker_model
            .as_ref()
            .is_some_and(|model| model.model_id.trim().is_empty())
            || self
                .worker_reasoning
                .as_ref()
                .is_some_and(|s| s.trim().is_empty())
            || self.worker_model.is_some() != self.worker_reasoning.is_some()
        {
            return Err(WorkbenchError::InvalidInput(
                "Worker override requires a model and reasoning effort together.".into(),
            ));
        }
        Ok(())
    }
}
/// Scheduling and source settlement remain distinct; review and recovery never imply provider activity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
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
    /// Settled: a revision of this job's request published a newer proposal, which replaces the
    /// one this job was waiting on (SPEC-016 DD-04).
    Superseded,
}
/// The SQL form of [`EditingJobState::unsettled`], for `state IN` conditions; the two lists change
/// together (`tests::the_unsettled_sql_list_matches_the_predicate`). Restart and shutdown pauses,
/// the admission limits and every other "unsettled work exists" question use this one list.
pub(crate) const UNSETTLED_STATES: &str = "('Queued','Running','WaitingForReview','NeedsResubmission','RecoveryRequired','NeedsClarification')";
impl EditingJobState {
    /// The job still owes a result: it waits, runs, waits for review, recovery, resubmission or an
    /// answer. Its SQL form is [`UNSETTLED_STATES`].
    pub fn unsettled(self) -> bool {
        matches!(
            self,
            Self::Queued
                | Self::Running
                | Self::WaitingForReview
                | Self::NeedsResubmission
                | Self::RecoveryRequired
                | Self::NeedsClarification
        )
    }
    pub(super) fn fulfilled(self) -> bool {
        matches!(self, Self::Applied | Self::AlreadySatisfied)
    }
}
/// Durable originating-chat receipt; provider completion and the actual source result are inspectable separately.
#[derive(Clone, Debug, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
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
    /// One-based place among the waiting jobs of the ordered queue (Queued, not Parallel), in queue
    /// order, including a paused queue; absent for any other job.
    pub queue_position: Option<u64>,
    /// One-based place in One session, counting an active request before waiting requests.
    pub session_position: Option<u64>,
    /// The job's state needs the person's attention ([`EditingJobState::needs_attention`]).
    pub needs_attention: bool,
    /// `revise_queued_edit` admits this job: an ordered job of an ordered specification in a
    /// revisable state ([`EditingJobState::revisable`]).
    pub can_revise: bool,
    /// `retry_editing_job` admits this job: an ordered job of the specification's effective mode
    /// that ended without a result ([`EditingJobState::retryable`]), with no mode change pending.
    pub can_retry: bool,
    /// The earlier requests whose saved result a revision of this job may require, in queue
    /// order; empty unless `can_revise`. `revise_queued_edit` refuses any other prerequisite.
    pub prerequisite_choices: Vec<String>,
    /// Run now is admissible by the claim rule: a waiting Sequential request without a
    /// prerequisite in a Sequential specification, with no source operation holding it. Capacity
    /// and source fences are checked again when it starts.
    pub can_run_now: bool,
    /// Swapping with the previous or next waiting job keeps every prerequisite before its
    /// dependent.
    pub can_move_earlier: bool,
    pub can_move_later: bool,
    /// A stopped ordered job whose run is confirmed `Stopped`, inside its continuation window.
    pub can_resume: bool,
    /// `take_back_queued_edit` may take this waiting request back to edit, judged from its
    /// trigger: the person's own message in a discussion nobody else may hold, still unanswered
    /// (`conversations::retraction`). The command also refuses a message another run uses.
    pub can_take_back: bool,
}
/// Current and saved policy plus an ordered, attributable view of this specification's editing work.
#[derive(Clone, Debug, serde::Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct EditingActivity {
    pub specification_id: String,
    pub effective_mode: EditingMode,
    pub selected_mode: EditingMode,
    pub generation: i64,
    pub revision: i64,
    pub paused: bool,
    /// The stored pause text: the canonical text of `pause_reason`, or the diagnostic of a failed
    /// dispatch. Kept for interfaces that show it as written.
    pub reason: Option<String>,
    /// Why the queue is paused; absent while it runs, or for a pause without a recorded reason.
    pub pause_reason: Option<QueuePauseReason>,
    /// The toolbar's warning: a request needs attention, or the queue is paused for a reason
    /// other than the person's own Pause (a failure, a rejection, a restart or recovery).
    pub needs_attention: bool,
    pub mode_change_pending: bool,
    pub options: EditingOptions,
    pub uses_app_default: bool,
    /// Effective specification approval before any discussion override; resolved by the core.
    pub automatically_apply_edits: bool,
    /// The specification's own "Auto-accept edits", or `None` while it follows the app's agent edit
    /// preference. Independent of [`Self::options`]: setting it never pins the other options.
    pub automatically_apply_edits_override: Option<bool>,
    pub jobs: Vec<EditingJob>,
    /// Why a paused ordered queue does not continue; absent when the queue runs, is empty of
    /// blocking jobs or the specification runs Parallel sessions.
    pub blocker: Option<QueueBlocker>,
    pub context_events: Vec<String>,
    pub next_context_action: Option<String>,
    /// Whether the worker's provider can compact its context ("Compact before next request"):
    /// the provider of the worker override, else of the Settings default model; absent while no
    /// provider is configured. Fresh context needs no provider action and is always available
    /// (REQ-062.3, SCN-252).
    pub compact_context: Option<Capability>,
}
