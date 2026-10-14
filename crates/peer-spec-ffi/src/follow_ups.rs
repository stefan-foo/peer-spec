//! Native follow-up boundary. The core owns draft transfer, delivery order and idempotent receipts.
use crate::conversations::Draft;
use crate::turns::{AgentChoice, SubmitAction, SubmitReceipt};
use crate::{Workbench, WorkbenchError, run};
use peer_spec_core::{Lane, agent as core};

/// The action a queued message performs when delivered.
#[derive(uniffi::Enum)]
pub enum FollowUpMode {
    Ask,
    Agent,
}
impl From<FollowUpMode> for core::FollowUpMode {
    fn from(value: FollowUpMode) -> Self {
        match value {
            FollowUpMode::Ask => Self::Ask,
            FollowUpMode::Agent => Self::Agent,
        }
    }
}
impl From<core::FollowUpMode> for FollowUpMode {
    fn from(value: core::FollowUpMode) -> Self {
        match value {
            core::FollowUpMode::Ask => Self::Ask,
            core::FollowUpMode::Agent => Self::Agent,
        }
    }
}

/// Why only an explicit Send may deliver a retained follow-up.
#[derive(uniffi::Enum)]
pub enum FollowUpHoldReason {
    TurnStopped,
    TurnFailed,
    QuestionPending,
    Restarted,
    DeliveryRefused,
}
impl From<core::FollowUpHoldReason> for FollowUpHoldReason {
    fn from(value: core::FollowUpHoldReason) -> Self {
        match value {
            core::FollowUpHoldReason::TurnStopped => Self::TurnStopped,
            core::FollowUpHoldReason::TurnFailed => Self::TurnFailed,
            core::FollowUpHoldReason::QuestionPending => Self::QuestionPending,
            core::FollowUpHoldReason::Restarted => Self::Restarted,
            core::FollowUpHoldReason::DeliveryRefused => Self::DeliveryRefused,
        }
    }
}

/// Waiting follows a completed turn automatically; Held requires a person to send it.
#[derive(uniffi::Enum)]
pub enum FollowUpState {
    Waiting,
    /// Steer now handed it to the running turn; it cannot be changed meanwhile.
    Sending,
    Held {
        reason: FollowUpHoldReason,
        detail: Option<String>,
    },
}
impl From<core::FollowUpState> for FollowUpState {
    fn from(value: core::FollowUpState) -> Self {
        match value {
            core::FollowUpState::Waiting => Self::Waiting,
            core::FollowUpState::Sending => Self::Sending,
            core::FollowUpState::Held { reason, detail } => Self::Held {
                reason: reason.into(),
                detail,
            },
        }
    }
}

/// One retained message in a discussion's delivery order, with its command version.
#[derive(uniffi::Record)]
pub struct FollowUp {
    pub id: String,
    pub conversation_id: String,
    pub position: i64,
    pub body: String,
    pub mode: FollowUpMode,
    pub choice: Option<AgentChoice>,
    pub created_at: String,
    pub version: i64,
    pub state: FollowUpState,
}
impl From<core::FollowUp> for FollowUp {
    fn from(value: core::FollowUp) -> Self {
        Self {
            id: value.id,
            conversation_id: value.conversation_id,
            position: value.position,
            body: value.body,
            mode: value.mode.into(),
            choice: value.choice.map(|choice| AgentChoice {
                model: choice.model.into(),
                reasoning_effort: choice.reasoning_effort,
                integrations: choice.integrations.map(|integrations| {
                    crate::turns::AgentIntegrations {
                        mcp_servers_enabled: integrations.mcp_servers_enabled,
                        plugins_enabled: integrations.plugins_enabled,
                        skills_enabled: integrations.skills_enabled,
                    }
                }),
            }),
            created_at: value.created_at,
            version: value.version,
            state: value.state.into(),
        }
    }
}

/// Read-only follow-ups at the version announced by the change feed.
#[derive(uniffi::Record)]
pub struct FollowUpList {
    pub conversation_id: String,
    pub version: i64,
    pub follow_ups: Vec<FollowUp>,
    /// Why the running turn takes no messages (Steer now is disabled).
    pub steer_unavailable: Option<String>,
}
impl From<core::FollowUpList> for FollowUpList {
    fn from(value: core::FollowUpList) -> Self {
        Self {
            conversation_id: value.conversation_id,
            version: value.version,
            follow_ups: value.follow_ups.into_iter().map(Into::into).collect(),
            steer_unavailable: value.steer_unavailable,
        }
    }
}

/// Idempotent transfer of an exact saved draft into the discussion's follow-ups.
#[derive(uniffi::Record)]
pub struct FollowUpRequest {
    pub draft_id: String,
    pub draft_revision: i64,
    pub submission_id: String,
    pub content_digest: String,
    pub mode: FollowUpMode,
    pub choice: Option<AgentChoice>,
    /// Steer now: hand the text to the running turn at once instead of after it.
    pub steer: bool,
}
impl From<FollowUpRequest> for core::FollowUpRequest {
    fn from(value: FollowUpRequest) -> Self {
        Self {
            draft_id: value.draft_id,
            draft_revision: value.draft_revision,
            submission_id: value.submission_id,
            content_digest: value.content_digest,
            mode: value.mode.into(),
            choice: value.choice.map(Into::into),
            steer: value.steer,
        }
    }
}

/// Durable result: queued (possibly appended), or posted immediately if no turn remains.
#[derive(uniffi::Enum)]
pub enum FollowUpReceipt {
    Queued {
        submission_id: String,
        draft_id: String,
        draft_revision: i64,
        conversation_id: String,
        follow_up_id: String,
        appended: bool,
    },
    Submitted {
        receipt: SubmitReceipt,
    },
}
impl From<core::FollowUpReceipt> for FollowUpReceipt {
    fn from(value: core::FollowUpReceipt) -> Self {
        match value {
            core::FollowUpReceipt::Queued {
                submission_id,
                draft_id,
                draft_revision,
                conversation_id,
                follow_up_id,
                appended,
            } => Self::Queued {
                submission_id,
                draft_id,
                draft_revision,
                conversation_id,
                follow_up_id,
                appended,
            },
            core::FollowUpReceipt::Submitted { receipt } => Self::Submitted {
                receipt: receipt.into(),
            },
        }
    }
}

/// A committed Send now, identifying the posted message and the resulting core action.
#[derive(uniffi::Record)]
pub struct FollowUpDelivery {
    pub follow_up_id: String,
    pub conversation_id: String,
    pub message_id: String,
    pub submission_id: String,
    pub action: SubmitAction,
}
impl From<core::FollowUpDelivery> for FollowUpDelivery {
    fn from(value: core::FollowUpDelivery) -> Self {
        Self {
            follow_up_id: value.follow_up_id,
            conversation_id: value.conversation_id,
            message_id: value.message_id,
            submission_id: value.submission_id,
            action: value.action.into(),
        }
    }
}

#[uniffi::export]
impl Workbench {
    /// Keeps the draft revision, or submits it immediately. Identical retry identities replay the receipt.
    pub async fn queue_follow_up(
        &self,
        request: FollowUpRequest,
    ) -> Result<FollowUpReceipt, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Mutation, move |_| {
            inner.queue_follow_up(request.into())
        })
        .await?
        .into())
    }

    /// Reads only; never dispatches work.
    pub async fn list_follow_ups(
        &self,
        conversation_id: String,
    ) -> Result<FollowUpList, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| {
            inner.list_follow_ups(&conversation_id)
        })
        .await?
        .into())
    }

    /// Atomically appends the selected follow-up after the exact saved reply-draft revision.
    pub async fn edit_follow_up(
        &self,
        follow_up_id: String,
        expected_version: i64,
        draft_id: String,
        expected_draft_revision: i64,
    ) -> Result<Draft, WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Mutation, move |_| {
            inner.edit_follow_up(
                &follow_up_id,
                expected_version,
                &draft_id,
                expected_draft_revision,
            )
        })
        .await?
        .try_into()
    }

    /// Removes the displayed version without posting its text.
    pub async fn remove_follow_up(
        &self,
        follow_up_id: String,
        expected_version: i64,
    ) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Mutation, move |_| {
            inner.remove_follow_up(&follow_up_id, expected_version)
        })
        .await
    }

    /// Posts this version and steers the active turn, or starts its requested action if that turn ended.
    pub async fn send_follow_up_now(
        &self,
        follow_up_id: String,
        expected_version: i64,
    ) -> Result<FollowUpDelivery, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Mutation, move |_| {
            inner.send_follow_up_now(&follow_up_id, expected_version)
        })
        .await?
        .into())
    }
}
