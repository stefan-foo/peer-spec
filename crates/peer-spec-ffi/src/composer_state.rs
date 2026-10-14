//! What one discussion's composer offers and why a send is unavailable. Mapping only: the core
//! owns the rules (`core::agent::composer`, from the discovery cache and the editing state); the
//! interface maps each typed reason to text. Reading it never starts a provider process.
use crate::conversations::DiscussionComposerMode;
use crate::scheduling::EditingMode;
use crate::{Workbench, WorkbenchError, run};
use peer_spec_core::{Lane, agent as core, conversations as core_conversations};

/// What the editing composer mode does with a submission.
#[derive(uniffi::Enum)]
pub enum EditingAction {
    /// Starts an agent turn (or queues one): "Agent".
    Agent,
    /// Hands the draft to the specification's worker: "Submit work".
    SubmitWork,
}
impl From<core::EditingAction> for EditingAction {
    fn from(value: core::EditingAction) -> Self {
        match value {
            core::EditingAction::Agent => Self::Agent,
            core::EditingAction::SubmitWork => Self::SubmitWork,
        }
    }
}

/// The model and reasoning effort the composer's next submission would use.
#[derive(uniffi::Record)]
pub struct ComposerSelection {
    pub model: crate::agent::ModelRef,
    pub reasoning_effort: String,
}

/// Why the composer cannot send now.
#[derive(uniffi::Enum)]
pub enum SendUnavailableReason {
    /// No provider settings are saved.
    ProviderNotConfigured,
    /// The configured executable cannot be used.
    ProviderUnavailable { detail: String },
    /// The selection names no model.
    ModelMissing,
    /// The selected model is not among the advertised models.
    ModelNotAdvertised { model: String },
    /// The model does not support the selected reasoning effort.
    EffortUnsupported { model: String, effort: String },
    /// The selected editing mode is not effective yet and this discussion has no waiting request to
    /// update. Ask remains available.
    ModeChangePending { selected_mode: EditingMode },
}
impl From<core::SendUnavailableReason> for SendUnavailableReason {
    fn from(value: core::SendUnavailableReason) -> Self {
        use core::SendUnavailableReason as Core;
        match value {
            Core::ProviderNotConfigured => Self::ProviderNotConfigured,
            Core::ProviderUnavailable { detail } => Self::ProviderUnavailable { detail },
            Core::ModelMissing => Self::ModelMissing,
            Core::ModelNotAdvertised { model } => Self::ModelNotAdvertised { model },
            Core::EffortUnsupported { model, effort } => Self::EffortUnsupported { model, effort },
            Core::ModeChangePending { selected_mode } => Self::ModeChangePending {
                selected_mode: selected_mode.into(),
            },
        }
    }
}

/// The composer of one discussion: its next submission and whether it can be sent.
#[derive(uniffi::Record)]
pub struct ComposerState {
    /// The persisted composer mode that the rest of this state assumes.
    pub mode: DiscussionComposerMode,
    pub editing_action: EditingAction,
    /// An Agent submission is queued rather than started.
    pub next_submission_queued: bool,
    /// This discussion's waiting request, which a queued submission updates in place.
    pub waiting_job_id: Option<String>,
    /// The choice the next submission would use; absent while no provider is configured.
    pub selection: Option<ComposerSelection>,
    pub send_unavailable: Option<SendUnavailableReason>,
    /// The discussion's turn in progress that a sent message waits for and Steer now reaches.
    pub turn_run_id: Option<String>,
}
impl From<core::ComposerState> for ComposerState {
    fn from(value: core::ComposerState) -> Self {
        Self {
            mode: match value.mode {
                core_conversations::DiscussionComposerMode::Comment => {
                    DiscussionComposerMode::Comment
                }
                core_conversations::DiscussionComposerMode::Ask => DiscussionComposerMode::Ask,
                core_conversations::DiscussionComposerMode::Agent => DiscussionComposerMode::Agent,
            },
            editing_action: value.editing_action.into(),
            next_submission_queued: value.next_submission_queued,
            waiting_job_id: value.waiting_job_id,
            selection: value.selection.map(|selection| ComposerSelection {
                model: selection.model.into(),
                reasoning_effort: selection.reasoning_effort,
            }),
            send_unavailable: value.send_unavailable.map(Into::into),
            turn_run_id: value.turn_run_id,
        }
    }
}

#[uniffi::export]
impl Workbench {
    /// Reads the composer of one discussion from the saved provider settings, the discovery cache
    /// and the specification's editing state. Never starts a provider process or a discovery.
    pub async fn composer_state(
        &self,
        conversation_id: String,
    ) -> Result<ComposerState, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| {
            inner.composer_state(&conversation_id)
        })
        .await?
        .into())
    }

    /// Reads the composer of an unposted chat from its draft: the same rules as `composer_state`
    /// for the draft's saved composer mode and its specification, so the label, queue and
    /// provider notices are known before the first post. Never starts a provider process.
    pub async fn composer_state_for_draft(
        &self,
        draft_id: String,
    ) -> Result<ComposerState, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| {
            inner.composer_state_for_draft(&draft_id)
        })
        .await?
        .into())
    }
}
