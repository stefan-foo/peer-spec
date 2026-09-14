//! Typed native provider commands. Discovery and submission are explicit; snapshots are run-bound.
use crate::{Workbench, WorkbenchError, dispatch};
use peer_spec_core::{Cancellation, agent as core};

/// Explicit answer and suggested-change actions never authorize canonical source writes.
#[derive(uniffi::Enum)]
pub enum AgentActionIntent {
    Answer,
    RequestEdit,
}
impl From<AgentActionIntent> for core::AgentActionIntent {
    fn from(value: AgentActionIntent) -> Self {
        match value {
            AgentActionIntent::Answer => Self::Answer,
            AgentActionIntent::RequestEdit => Self::RequestEdit,
        }
    }
}
impl From<core::AgentActionIntent> for AgentActionIntent {
    fn from(value: core::AgentActionIntent) -> Self {
        match value {
            core::AgentActionIntent::Answer => Self::Answer,
            core::AgentActionIntent::RequestEdit => Self::RequestEdit,
        }
    }
}
/// The immutable posted comment version that triggered one explicit action.
#[derive(uniffi::Record)]
pub struct AgentAction {
    pub intent: AgentActionIntent,
    pub trigger_message_id: String,
    pub trigger_message_version: i64,
}
impl From<core::AgentAction> for AgentAction {
    fn from(value: core::AgentAction) -> Self {
        Self {
            intent: value.intent.into(),
            trigger_message_id: value.trigger_message_id,
            trigger_message_version: value.trigger_message_version,
        }
    }
}

/// Persisted personal choices captured independently for each submitted turn.
#[derive(uniffi::Record)]
pub struct AgentConfiguration {
    pub executable_path: String,
    pub model: String,
    pub reasoning_effort: String,
}
impl From<AgentConfiguration> for core::AgentConfiguration {
    fn from(v: AgentConfiguration) -> Self {
        Self {
            executable_path: v.executable_path,
            model: v.model,
            reasoning_effort: v.reasoning_effort,
        }
    }
}
impl From<core::AgentConfiguration> for AgentConfiguration {
    fn from(v: core::AgentConfiguration) -> Self {
        Self {
            executable_path: v.executable_path,
            model: v.model,
            reasoning_effort: v.reasoning_effort,
        }
    }
}
/// Actual advertised model choices, never a guessed hard-coded shortlist.
#[derive(uniffi::Record)]
pub struct AgentModel {
    pub id: String,
    pub display_name: String,
    pub description: String,
    pub reasoning_efforts: Vec<String>,
    pub default_reasoning_effort: String,
}
impl From<core::AgentModel> for AgentModel {
    fn from(v: core::AgentModel) -> Self {
        Self {
            id: v.id,
            display_name: v.display_name,
            description: v.description,
            reasoning_efforts: v.reasoning_efforts,
            default_reasoning_effort: v.default_reasoning_effort,
        }
    }
}
/// Setup response preserves unavailable diagnostics alongside saved choices.
#[derive(uniffi::Record)]
pub struct AgentSetup {
    pub executable_path: String,
    pub available: bool,
    pub diagnostic: Option<String>,
    pub models: Vec<AgentModel>,
    pub configuration: Option<AgentConfiguration>,
}
impl From<core::AgentSetup> for AgentSetup {
    fn from(v: core::AgentSetup) -> Self {
        Self {
            executable_path: v.executable_path,
            available: v.available,
            diagnostic: v.diagnostic,
            models: v.models.into_iter().map(Into::into).collect(),
            configuration: v.configuration.map(Into::into),
        }
    }
}
/// Admission is durable before source copying; only Ready names a published immutable capture.
#[derive(uniffi::Enum)]
pub enum AgentCaptureState {
    Pending,
    Ready { digest: String },
}
impl From<core::AgentCaptureState> for AgentCaptureState {
    fn from(value: core::AgentCaptureState) -> Self {
        match value {
            core::AgentCaptureState::Pending => Self::Pending,
            core::AgentCaptureState::Ready { digest } => Self::Ready { digest },
        }
    }
}
/// Terminal status never implies a source change or resolves a discussion.
#[derive(uniffi::Enum)]
pub enum AgentRunStatus {
    Preparing,
    Running,
    WaitingForAnswers,
    Completed,
    Stopped,
    Failed,
    Interrupted,
}
impl From<core::AgentRunStatus> for AgentRunStatus {
    fn from(v: core::AgentRunStatus) -> Self {
        match v {
            core::AgentRunStatus::Preparing => Self::Preparing,
            core::AgentRunStatus::Running => Self::Running,
            core::AgentRunStatus::WaitingForAnswers => Self::WaitingForAnswers,
            core::AgentRunStatus::Completed => Self::Completed,
            core::AgentRunStatus::Stopped => Self::Stopped,
            core::AgentRunStatus::Failed => Self::Failed,
            core::AgentRunStatus::Interrupted => Self::Interrupted,
        }
    }
}
/// Provider choice text has presentation authority only.
#[derive(uniffi::Record)]
pub struct AgentQuestionOption {
    pub label: String,
    pub description: String,
}
impl From<core::AgentQuestionOption> for AgentQuestionOption {
    fn from(v: core::AgentQuestionOption) -> Self {
        Self {
            label: v.label,
            description: v.description,
        }
    }
}
/// Bounded question in the originating conversation.
#[derive(uniffi::Record)]
pub struct AgentQuestion {
    pub id: String,
    pub header: String,
    pub question: String,
    pub options: Vec<AgentQuestionOption>,
    pub is_secret: bool,
}
impl From<core::AgentQuestion> for AgentQuestion {
    fn from(v: core::AgentQuestion) -> Self {
        Self {
            id: v.id,
            header: v.header,
            question: v.question,
            options: v.options.into_iter().map(Into::into).collect(),
            is_secret: v.is_secret,
        }
    }
}
/// An explicit answer can target only this still-live provider request identity.
#[derive(uniffi::Record)]
pub struct AgentQuestionRequest {
    pub request_id: String,
    pub questions: Vec<AgentQuestion>,
}
impl From<core::AgentQuestionRequest> for AgentQuestionRequest {
    fn from(v: core::AgentQuestionRequest) -> Self {
        Self {
            request_id: v.request_id,
            questions: v.questions.into_iter().map(Into::into).collect(),
        }
    }
}
/// Native answer input is validated for complete, nonempty current-question coverage.
#[derive(uniffi::Record)]
pub struct AgentAnswer {
    pub question_id: String,
    pub answers: Vec<String>,
}
impl From<AgentAnswer> for core::AgentAnswer {
    fn from(v: AgentAnswer) -> Self {
        Self {
            question_id: v.question_id,
            answers: v.answers,
        }
    }
}
impl From<core::AgentAnswer> for AgentAnswer {
    fn from(v: core::AgentAnswer) -> Self {
        Self {
            question_id: v.question_id,
            answers: v.answers,
        }
    }
}

/// Persistent local answers and immutable question metadata, retained independently of provider liveness.
#[derive(uniffi::Record)]
pub struct AgentQuestionDraft {
    pub run_id: String,
    pub request: AgentQuestionRequest,
    pub revision: i64,
    pub answers: Vec<AgentAnswer>,
    pub submitted: bool,
}
impl From<core::AgentQuestionDraft> for AgentQuestionDraft {
    fn from(v: core::AgentQuestionDraft) -> Self {
        Self {
            run_id: v.run_id,
            request: v.request.into(),
            revision: v.revision,
            answers: v.answers.into_iter().map(Into::into).collect(),
            submitted: v.submitted,
        }
    }
}
/// A durable run snapshot never follows the native current-selection binding.
#[derive(uniffi::Record)]
pub struct AgentRun {
    pub run_id: String,
    pub conversation_id: String,
    pub specification_id: String,
    pub captured_message_version: i64,
    pub context_id: String,
    pub status: AgentRunStatus,
    pub requested_model: String,
    pub requested_reasoning_effort: String,
    pub effective_model: Option<String>,
    pub effective_reasoning_effort: Option<String>,
    pub provisional_text: String,
    pub error: Option<String>,
    pub question_request: Option<AgentQuestionRequest>,
    pub capture: AgentCaptureState,
}
impl From<core::AgentRun> for AgentRun {
    fn from(v: core::AgentRun) -> Self {
        Self {
            run_id: v.run_id,
            conversation_id: v.conversation_id,
            specification_id: v.specification_id,
            captured_message_version: v.captured_message_version,
            context_id: v.context_id,
            status: v.status.into(),
            requested_model: v.requested_model,
            requested_reasoning_effort: v.requested_reasoning_effort,
            effective_model: v.effective_model,
            effective_reasoning_effort: v.effective_reasoning_effort,
            provisional_text: v.provisional_text,
            error: v.error,
            question_request: v.question_request.map(Into::into),
            capture: v.capture.into(),
        }
    }
}

#[uniffi::export]
impl Workbench {
    /// Restores the personal selection without model discovery or provider startup.
    pub async fn agent_configuration(&self) -> Result<Option<AgentConfiguration>, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(Cancellation::new(), move |_| {
            Ok(inner.agent_configuration()?)
        })?
        .await?
        .map(Into::into))
    }

    pub async fn discover_agent(&self) -> Result<AgentSetup, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(
            dispatch(Cancellation::new(), move |_| Ok(inner.discover_agent()?))?
                .await?
                .into(),
        )
    }
    pub async fn configure_agent(
        &self,
        configuration: AgentConfiguration,
    ) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        dispatch(Cancellation::new(), move |_| {
            Ok(inner.configure_agent(configuration.into())?)
        })?
        .await
    }
    pub async fn begin_ask(
        &self,
        conversation_id: String,
        run_id: String,
        expected_message_version: i64,
    ) -> Result<AgentRun, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(Cancellation::new(), move |_| {
            Ok(inner.begin_ask(&conversation_id, &run_id, expected_message_version)?)
        })?
        .await?
        .into())
    }
    /// Starts Ask with an explicit selected proposal; retries retain that same refinement identity.
    pub async fn begin_refining_ask(
        &self,
        conversation_id: String,
        run_id: String,
        expected_message_version: i64,
        proposal_id: String,
    ) -> Result<AgentRun, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(Cancellation::new(), move |_| {
            Ok(inner.begin_refining_ask(
                &conversation_id,
                &run_id,
                expected_message_version,
                &proposal_id,
            )?)
        })?
        .await?
        .into())
    }
    /// Admits an explicit action against the displayed posted discussion revision.
    pub async fn begin_agent_action(
        &self,
        conversation_id: String,
        run_id: String,
        expected_message_version: i64,
        trigger_message_id: String,
        intent: AgentActionIntent,
        refinement_proposal_id: Option<String>,
    ) -> Result<AgentRun, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(Cancellation::new(), move |_| {
            Ok(inner.begin_agent_action(
                &conversation_id,
                &run_id,
                expected_message_version,
                &trigger_message_id,
                intent.into(),
                refinement_proposal_id.as_deref(),
            )?)
        })?
        .await?
        .into())
    }
    /// Historical Ask has no explicit action metadata; reading never starts an agent.
    pub async fn agent_action(
        &self,
        run_id: String,
    ) -> Result<Option<AgentAction>, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(Cancellation::new(), move |_| {
            Ok(inner.agent_action(&run_id)?)
        })?
        .await?
        .map(Into::into))
    }
    /// Waits for current admission publication before returning an optional run; errors are not absence.
    pub async fn find_agent_run(&self, run_id: String) -> Result<Option<AgentRun>, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(Cancellation::new(), move |_| {
            Ok(inner.find_agent_run(&run_id)?)
        })?
        .await?
        .map(Into::into))
    }
    pub async fn agent_run(&self, run_id: String) -> Result<AgentRun, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(
            dispatch(Cancellation::new(), move |_| Ok(inner.agent_run(&run_id)?))?
                .await?
                .into(),
        )
    }
    pub async fn list_agent_runs(
        &self,
        conversation_id: String,
    ) -> Result<Vec<AgentRun>, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(Cancellation::new(), move |_| {
            Ok(inner.list_agent_runs(&conversation_id)?)
        })?
        .await?
        .into_iter()
        .map(Into::into)
        .collect())
    }
    pub async fn stop_agent(&self, run_id: String) -> Result<AgentRun, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(
            dispatch(Cancellation::new(), move |_| Ok(inner.stop_agent(&run_id)?))?
                .await?
                .into(),
        )
    }
    pub async fn stop_all_agents(&self) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        dispatch(Cancellation::new(), move |_| Ok(inner.stop_all_agents()?))?.await
    }
    pub async fn reset_agent_context(&self, conversation_id: String) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        dispatch(Cancellation::new(), move |_| {
            Ok(inner.reset_agent_context(&conversation_id)?)
        })?
        .await
    }
    pub async fn answer_agent_questions(
        &self,
        run_id: String,
        request_id: String,
        expected_draft_revision: i64,
    ) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        dispatch(Cancellation::new(), move |_| {
            Ok(inner.answer_agent_questions(&run_id, &request_id, expected_draft_revision)?)
        })?
        .await
    }

    pub async fn latest_agent_question_draft(
        &self,
        run_id: String,
    ) -> Result<Option<AgentQuestionDraft>, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(Cancellation::new(), move |_| {
            Ok(inner.latest_agent_question_draft(&run_id)?)
        })?
        .await?
        .map(Into::into))
    }

    pub async fn read_agent_question_draft(
        &self,
        run_id: String,
        request_id: String,
    ) -> Result<AgentQuestionDraft, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(Cancellation::new(), move |_| {
            Ok(inner.read_agent_question_draft(&run_id, &request_id)?)
        })?
        .await?
        .into())
    }

    pub async fn save_agent_question_draft(
        &self,
        run_id: String,
        request_id: String,
        expected_revision: i64,
        answers: Vec<AgentAnswer>,
    ) -> Result<AgentQuestionDraft, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(dispatch(Cancellation::new(), move |_| {
            Ok(inner.save_agent_question_draft(
                &run_id,
                &request_id,
                expected_revision,
                answers.into_iter().map(Into::into).collect(),
            )?)
        })?
        .await?
        .into())
    }
}
