//! Finite execution, configuration and source-outcome values exposed by the core.
use super::*;
/// Per-specification execution policy; changes activate after existing editing work settles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum EditingMode {
    #[default]
    ParallelSessions,
    SequentialSessions,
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
}
impl EditingJobState {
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
    /// The job's state needs the person's attention ([`EditingJobState::needs_attention`]).
    pub needs_attention: bool,
    /// Run now is admissible by the claim rule: a waiting Sequential request without a
    /// prerequisite in a Sequential specification, with no source operation holding it. Capacity
    /// and source fences are checked again when it starts.
    pub can_run_now: bool,
    /// Swapping with the previous or next waiting job keeps every prerequisite before its
    /// dependent, which `reorder_editing_queue` enforces.
    pub can_move_earlier: bool,
    pub can_move_later: bool,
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
    pub reason: Option<String>,
    pub mode_change_pending: bool,
    pub options: EditingOptions,
    pub uses_app_default: bool,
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
