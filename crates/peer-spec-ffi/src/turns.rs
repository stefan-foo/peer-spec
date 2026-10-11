//! Turn lifecycle commands (SPEC-007 increment 4): the idempotent submission command, its receipt
//! query, shutdown preparation and closing. Mapping only; the core owns every rule.
use crate::agent::AgentRunStatus;
use crate::{Workbench, WorkbenchError, run};
use peer_spec_core::{Lane, agent as core};

/// Integration switches chosen for one turn.
#[derive(uniffi::Record)]
pub struct AgentIntegrations {
    pub mcp_servers_enabled: bool,
    pub plugins_enabled: bool,
    pub skills_enabled: bool,
}
/// The provider choice for one turn; absent integrations use the Settings switches.
#[derive(uniffi::Record)]
pub struct AgentChoice {
    pub model: crate::agent::ModelRef,
    pub reasoning_effort: String,
    pub integrations: Option<AgentIntegrations>,
}
impl From<AgentChoice> for core::AgentChoice {
    fn from(v: AgentChoice) -> Self {
        Self {
            model: v.model.into(),
            reasoning_effort: v.reasoning_effort,
            integrations: v.integrations.map(|i| core::AgentIntegrations {
                mcp_servers_enabled: i.mcp_servers_enabled,
                plugins_enabled: i.plugins_enabled,
                skills_enabled: i.skills_enabled,
            }),
        }
    }
}

/// What a submission does after posting.
#[derive(uniffi::Enum)]
pub enum SubmitMode {
    Post,
    Ask,
    Agent,
    Steer { allow_new_turn: bool },
}
impl From<SubmitMode> for core::SubmitMode {
    fn from(v: SubmitMode) -> Self {
        match v {
            SubmitMode::Post => Self::Post,
            SubmitMode::Ask => Self::Ask,
            SubmitMode::Agent => Self::Agent,
            SubmitMode::Steer { allow_new_turn } => Self::Steer { allow_new_turn },
        }
    }
}

/// One submission of a saved draft revision. `submission_id` (a UUID) identifies the submission
/// and what it starts; `content_digest` is the interface's digest of the submitted content.
#[derive(uniffi::Record)]
pub struct SubmitRequest {
    pub draft_id: String,
    pub draft_revision: i64,
    pub submission_id: String,
    pub content_digest: String,
    pub mode: SubmitMode,
    pub target_run: Option<String>,
    pub choice: Option<AgentChoice>,
    pub refinement_id: Option<String>,
}
impl From<SubmitRequest> for core::SubmitRequest {
    fn from(v: SubmitRequest) -> Self {
        Self {
            draft_id: v.draft_id,
            draft_revision: v.draft_revision,
            submission_id: v.submission_id,
            content_digest: v.content_digest,
            mode: v.mode.into(),
            target_run: v.target_run,
            choice: v.choice.map(Into::into),
            refinement_id: v.refinement_id,
        }
    }
}

/// Why a submission started a turn other than the one it asked for.
#[derive(uniffi::Enum)]
pub enum TurnStartReason {
    SteeringTargetEnded,
}

/// What a committed submission did besides posting.
#[derive(uniffi::Enum)]
pub enum SubmitAction {
    None,
    TurnStarted {
        run_id: String,
    },
    Steered {
        run_id: String,
    },
    StartedNewTurn {
        run_id: String,
        reason: TurnStartReason,
    },
    Queued {
        job_id: String,
        position: i64,
    },
    ReplacedQueued {
        job_id: String,
        position: i64,
    },
}
impl From<core::SubmitAction> for SubmitAction {
    fn from(v: core::SubmitAction) -> Self {
        match v {
            core::SubmitAction::None => Self::None,
            core::SubmitAction::TurnStarted { run_id } => Self::TurnStarted { run_id },
            core::SubmitAction::Steered { run_id } => Self::Steered { run_id },
            core::SubmitAction::StartedNewTurn { run_id, reason } => Self::StartedNewTurn {
                run_id,
                reason: match reason {
                    core::TurnStartReason::SteeringTargetEnded => {
                        TurnStartReason::SteeringTargetEnded
                    }
                },
            },
            core::SubmitAction::Queued { job_id, position } => Self::Queued { job_id, position },
            core::SubmitAction::ReplacedQueued { job_id, position } => {
                Self::ReplacedQueued { job_id, position }
            }
        }
    }
}

/// The durable outcome of one submission, returned again for an identical retry.
#[derive(uniffi::Record)]
pub struct SubmitReceipt {
    pub submission_id: String,
    pub draft_id: String,
    pub draft_revision: i64,
    pub conversation_id: String,
    pub message_id: String,
    pub action: SubmitAction,
}
impl From<core::SubmitReceipt> for SubmitReceipt {
    fn from(v: core::SubmitReceipt) -> Self {
        Self {
            submission_id: v.submission_id,
            draft_id: v.draft_id,
            draft_revision: v.draft_revision,
            conversation_id: v.conversation_id,
            message_id: v.message_id,
            action: v.action.into(),
        }
    }
}

/// A provider turn that holds a reservation.
#[derive(uniffi::Record)]
pub struct ShutdownRun {
    pub run_id: String,
    pub conversation_id: String,
    /// `None` for a run of a project discussion (SPEC-014 DD-16).
    pub specification_id: Option<String>,
    pub status: AgentRunStatus,
    pub editing_worker: bool,
    pub stop_requested: bool,
}
/// One specification's queue with work that quitting would pause.
#[derive(uniffi::Record)]
pub struct ShutdownQueue {
    pub specification_id: String,
    pub running_job_ids: Vec<String>,
    pub queued_job_ids: Vec<String>,
    pub paused: bool,
}
/// A source operation holding its specification's reservation.
#[derive(uniffi::Record)]
pub struct ShutdownSourceOperation {
    pub specification_id: String,
    pub operation_id: String,
}
/// A live composer whose content exists only in memory.
#[derive(uniffi::Record)]
pub struct ShutdownDraft {
    pub draft_id: String,
    pub specification_id: String,
    pub conversation_id: Option<String>,
}
/// A long operation running under an operation ID; `lane` is the lane's stable name.
#[derive(uniffi::Record)]
pub struct ShutdownOperation {
    pub operation_id: String,
    pub lane: String,
}
/// Everything in flight that quitting would stop or interrupt.
#[derive(uniffi::Record)]
pub struct ShutdownPreparation {
    pub running_turns: Vec<ShutdownRun>,
    pub editing_queues: Vec<ShutdownQueue>,
    pub git_checkouts: Vec<String>,
    pub source_operations: Vec<ShutdownSourceOperation>,
    pub unsaved_drafts: Vec<ShutdownDraft>,
    pub operations: Vec<ShutdownOperation>,
    pub submissions_in_flight: Vec<String>,
    pub refinements_in_flight: u64,
    /// Running turns or editing jobs exist: ask before stopping agents.
    pub requires_agent_stop: bool,
    pub is_idle: bool,
}
impl TryFrom<core::ShutdownPreparation> for ShutdownPreparation {
    type Error = WorkbenchError;
    /// Refuses a project composer among the unsaved drafts
    /// ([`crate::conversations::owning_specification`]); the native app never creates one.
    fn try_from(v: core::ShutdownPreparation) -> Result<Self, Self::Error> {
        let requires_agent_stop = v.requires_agent_stop();
        let is_idle = v.is_idle();
        Ok(Self {
            running_turns: v
                .running_turns
                .into_iter()
                .map(|r| ShutdownRun {
                    run_id: r.run_id,
                    conversation_id: r.conversation_id,
                    specification_id: r.specification_id,
                    status: r.status.into(),
                    editing_worker: r.editing_worker,
                    stop_requested: r.stop_requested,
                })
                .collect(),
            editing_queues: v
                .editing_queues
                .into_iter()
                .map(|q| ShutdownQueue {
                    specification_id: q.specification_id,
                    running_job_ids: q.running_job_ids,
                    queued_job_ids: q.queued_job_ids,
                    paused: q.paused,
                })
                .collect(),
            git_checkouts: v.git_checkouts,
            source_operations: v
                .source_operations
                .into_iter()
                .map(|s| ShutdownSourceOperation {
                    specification_id: s.specification_id,
                    operation_id: s.operation_id,
                })
                .collect(),
            unsaved_drafts: v
                .unsaved_drafts
                .into_iter()
                .map(|d| {
                    Ok(ShutdownDraft {
                        draft_id: d.draft_id,
                        specification_id: crate::conversations::owning_specification(
                            d.specification_id,
                        )?,
                        conversation_id: d.conversation_id,
                    })
                })
                .collect::<Result<_, WorkbenchError>>()?,
            operations: v
                .operations
                .into_iter()
                .map(|o| ShutdownOperation {
                    operation_id: o.operation_id,
                    lane: o.lane.name().to_owned(),
                })
                .collect(),
            submissions_in_flight: v.submissions_in_flight,
            refinements_in_flight: v.refinements_in_flight,
            requires_agent_stop,
            is_idle,
        })
    }
}

#[uniffi::export]
impl Workbench {
    /// Posts a saved draft revision and acts on it in one idempotent command (post, ask, request
    /// edits under the editing mode, or steer). Retry an uncertain call with the same
    /// `submission_id` and digest; after `OutcomeUnknown` call `submission_receipt` first.
    pub async fn submit_and_act(
        &self,
        request: SubmitRequest,
    ) -> Result<SubmitReceipt, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Mutation, move |_| {
            inner.submit_and_act(request.into())
        })
        .await?
        .into())
    }
    /// The stored receipt of a submission; `None` means nothing was posted under it.
    pub async fn submission_receipt(
        &self,
        submission_id: String,
    ) -> Result<Option<SubmitReceipt>, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| {
            inner.submission_receipt(&submission_id)
        })
        .await?
        .map(Into::into))
    }
    /// Lists what quitting would stop or interrupt, without changing anything.
    pub async fn prepare_shutdown(&self) -> Result<ShutdownPreparation, WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Control, move |_| inner.prepare_shutdown())
            .await?
            .try_into()
    }
    /// Stops agents and dispatchers, joins them within a bound and releases the data directory
    /// at once, even while this object is still referenced. Pending `wait_for_changes` calls
    /// resolve with `Closed`, as does every later call. Idempotent.
    pub async fn close(&self) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::External, move |_| inner.close()).await
    }
}
