//! Typed native provider commands. Discovery and submission are explicit; snapshots are run-bound.
use crate::{Workbench, WorkbenchError, run};
use peer_spec_core::{Lane, agent as core};

/// Explicit answer and suggested-change actions never authorize canonical source writes.
#[derive(uniffi::Enum)]
pub enum AgentActionIntent {
    Answer,
    RequestEdit,
    PrepareWorkerRequest,
}
impl From<AgentActionIntent> for core::AgentActionIntent {
    fn from(value: AgentActionIntent) -> Self {
        match value {
            AgentActionIntent::Answer => Self::Answer,
            AgentActionIntent::RequestEdit => Self::RequestEdit,
            AgentActionIntent::PrepareWorkerRequest => Self::PrepareWorkerRequest,
        }
    }
}
impl From<core::AgentActionIntent> for AgentActionIntent {
    fn from(value: core::AgentActionIntent) -> Self {
        match value {
            core::AgentActionIntent::Answer => Self::Answer,
            core::AgentActionIntent::RequestEdit => Self::RequestEdit,
            core::AgentActionIntent::PrepareWorkerRequest => Self::PrepareWorkerRequest,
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

/// A registered agent provider (SPEC-008 D22): Codex and Claude Code (SPEC-010).
#[derive(uniffi::Enum, Clone, Copy)]
pub enum ProviderKind {
    Codex,
    ClaudeCode,
}
impl From<ProviderKind> for core::ProviderKind {
    fn from(value: ProviderKind) -> Self {
        match value {
            ProviderKind::Codex => Self::Codex,
            ProviderKind::ClaudeCode => Self::ClaudeCode,
        }
    }
}
impl From<core::ProviderKind> for ProviderKind {
    fn from(value: core::ProviderKind) -> Self {
        match value {
            core::ProviderKind::Codex => Self::Codex,
            core::ProviderKind::ClaudeCode => Self::ClaudeCode,
        }
    }
}
/// One model of one provider.
#[derive(uniffi::Record)]
pub struct ModelRef {
    pub provider: ProviderKind,
    pub model_id: String,
}
impl From<ModelRef> for core::ModelRef {
    fn from(v: ModelRef) -> Self {
        Self {
            provider: v.provider.into(),
            model_id: v.model_id,
        }
    }
}
impl From<core::ModelRef> for ModelRef {
    fn from(v: core::ModelRef) -> Self {
        Self {
            provider: v.provider.into(),
            model_id: v.model_id,
        }
    }
}
/// Whether a provider can perform a worker-context maintenance action.
#[derive(uniffi::Enum)]
pub enum Capability {
    Available,
    Unavailable,
}
impl From<core::Capability> for Capability {
    fn from(value: core::Capability) -> Self {
        match value {
            core::Capability::Available => Self::Available,
            core::Capability::Unavailable => Self::Unavailable,
        }
    }
}

/// Persisted personal choices captured independently for each submitted turn.
#[derive(uniffi::Record)]
pub struct AgentConfiguration {
    pub executable_path: String,
    pub model: ModelRef,
    pub reasoning_effort: String,
    pub mcp_servers_enabled: bool,
    pub plugins_enabled: bool,
    pub skills_enabled: bool,
    pub debug_diagnostics: bool,
}
impl From<AgentConfiguration> for core::AgentConfiguration {
    fn from(v: AgentConfiguration) -> Self {
        Self {
            executable_path: v.executable_path,
            model: v.model.into(),
            reasoning_effort: v.reasoning_effort,
            mcp_servers_enabled: v.mcp_servers_enabled,
            plugins_enabled: v.plugins_enabled,
            skills_enabled: v.skills_enabled,
            debug_diagnostics: v.debug_diagnostics,
        }
    }
}
impl From<core::AgentConfiguration> for AgentConfiguration {
    fn from(v: core::AgentConfiguration) -> Self {
        Self {
            executable_path: v.executable_path,
            model: v.model.into(),
            reasoning_effort: v.reasoning_effort,
            mcp_servers_enabled: v.mcp_servers_enabled,
            plugins_enabled: v.plugins_enabled,
            skills_enabled: v.skills_enabled,
            debug_diagnostics: v.debug_diagnostics,
        }
    }
}
/// Actual advertised model choices, never a guessed hard-coded shortlist.
#[derive(uniffi::Record)]
pub struct AgentModel {
    pub provider: ProviderKind,
    pub id: String,
    pub display_name: String,
    pub description: String,
    pub reasoning_efforts: Vec<String>,
    pub default_reasoning_effort: String,
}
impl From<core::AgentModel> for AgentModel {
    fn from(v: core::AgentModel) -> Self {
        Self {
            provider: v.provider.into(),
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
    pub providers: Vec<ProviderStatus>,
}
impl From<core::AgentSetup> for AgentSetup {
    fn from(v: core::AgentSetup) -> Self {
        Self {
            executable_path: v.executable_path,
            available: v.available,
            diagnostic: v.diagnostic,
            models: v.models.into_iter().map(Into::into).collect(),
            configuration: v.configuration.map(Into::into),
            providers: v.providers.into_iter().map(Into::into).collect(),
        }
    }
}

/// Installation state from the core; reading a snapshot never starts an agent turn.
#[derive(uniffi::Enum)]
pub enum InstallState {
    Disabled,
    Ready,
    NotInstalled,
    NotSignedIn,
    TooOld { minimum: String },
    Unavailable { reason: String },
}
impl From<core::InstallState> for InstallState {
    fn from(value: core::InstallState) -> Self {
        match value {
            core::InstallState::Disabled => Self::Disabled,
            core::InstallState::Ready => Self::Ready,
            core::InstallState::NotInstalled => Self::NotInstalled,
            core::InstallState::NotSignedIn => Self::NotSignedIn,
            core::InstallState::TooOld { minimum } => Self::TooOld { minimum },
            core::InstallState::Unavailable { reason } => Self::Unavailable { reason },
        }
    }
}

/// One provider's checked executable, version and availability, without account details.
#[derive(uniffi::Record)]
pub struct ProviderStatus {
    pub provider: ProviderKind,
    pub enabled: bool,
    pub executable_path: Option<String>,
    pub version: Option<String>,
    pub state: InstallState,
}
impl From<core::ProviderStatus> for ProviderStatus {
    fn from(value: core::ProviderStatus) -> Self {
        Self {
            provider: value.provider.into(),
            enabled: value.enabled,
            executable_path: value.executable_path,
            version: value.version,
            state: value.state.into(),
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
    Queued,
    Applying,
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
            core::AgentRunStatus::Queued => Self::Queued,
            core::AgentRunStatus::Applying => Self::Applying,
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
    pub is_other: bool,
}
impl From<core::AgentQuestion> for AgentQuestion {
    fn from(v: core::AgentQuestion) -> Self {
        Self {
            id: v.id,
            header: v.header,
            question: v.question,
            options: v.options.into_iter().map(Into::into).collect(),
            is_secret: v.is_secret,
            is_other: v.is_other,
        }
    }
}
/// An explicit answer can target only this still-live provider request identity.
#[derive(uniffi::Record)]
pub struct AgentQuestionRequest {
    pub request_id: String,
    pub questions: Vec<AgentQuestion>,
    pub is_blocking: bool,
    pub is_async_message: bool,
}
impl From<core::AgentQuestionRequest> for AgentQuestionRequest {
    fn from(v: core::AgentQuestionRequest) -> Self {
        Self {
            request_id: v.request_id,
            questions: v.questions.into_iter().map(Into::into).collect(),
            is_blocking: v.is_blocking,
            is_async_message: v.is_async_message,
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

/// Durable outcome of explicit question answer delivery.
#[derive(uniffi::Enum)]
pub enum AgentAnswerDelivery {
    Queued,
    Delivered,
    Uncertain,
    Posted,
}
impl From<core::AgentAnswerDelivery> for AgentAnswerDelivery {
    fn from(value: core::AgentAnswerDelivery) -> Self {
        match value {
            core::AgentAnswerDelivery::Queued => Self::Queued,
            core::AgentAnswerDelivery::Delivered => Self::Delivered,
            core::AgentAnswerDelivery::Uncertain => Self::Uncertain,
            core::AgentAnswerDelivery::Posted => Self::Posted,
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
    pub is_live: bool,
    pub delivery: Option<AgentAnswerDelivery>,
    pub answer_message_id: Option<String>,
}
impl From<core::AgentQuestionDraft> for AgentQuestionDraft {
    fn from(v: core::AgentQuestionDraft) -> Self {
        Self {
            run_id: v.run_id,
            request: v.request.into(),
            revision: v.revision,
            answers: v.answers.into_iter().map(Into::into).collect(),
            submitted: v.submitted,
            is_live: v.is_live,
            delivery: v.delivery.map(Into::into),
            answer_message_id: v.answer_message_id,
        }
    }
}
/// A durable run snapshot never follows the native current-selection binding.
#[derive(uniffi::Record)]
pub struct AgentRun {
    pub run_id: String,
    pub conversation_id: String,
    /// `None` for a run of a project discussion (SPEC-014 DD-16); the native app has none.
    pub specification_id: Option<String>,
    pub captured_message_version: i64,
    pub context_id: String,
    pub status: AgentRunStatus,
    pub requested_model: ModelRef,
    pub requested_reasoning_effort: String,
    pub effective_model: Option<ModelRef>,
    pub effective_reasoning_effort: Option<String>,
    pub provisional_text: String,
    pub error: Option<String>,
    pub question_request: Option<AgentQuestionRequest>,
    pub capture: AgentCaptureState,
}
/// A run snapshot with whether a specification's Single worker executes it; the discussion's own
/// (personal) runs are those where `is_worker_run` is false.
#[derive(uniffi::Record)]
pub struct AgentRunSummary {
    pub run: AgentRun,
    pub is_worker_run: bool,
}
impl From<core::AgentRunSummary> for AgentRunSummary {
    fn from(v: core::AgentRunSummary) -> Self {
        Self {
            run: v.run.into(),
            is_worker_run: v.is_worker_run,
        }
    }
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
            requested_model: v.requested_model.into(),
            requested_reasoning_effort: v.requested_reasoning_effort,
            effective_model: v.effective_model.map(Into::into),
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
        Ok(run(Lane::Interactive, move |_| inner.agent_configuration())
            .await?
            .map(Into::into))
    }

    /// The saved provider switches; they exist without a default model.
    pub async fn agent_switches(&self) -> Result<AgentSwitches, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| inner.agent_switches())
            .await?
            .into())
    }

    /// Saves the provider switches without a model or a discovery; publishes `SettingsChanged`.
    pub async fn save_agent_switches(&self, switches: AgentSwitches) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::External, move |_| {
            inner.save_agent_switches(switches.into())
        })
        .await
    }

    /// The protection new agent contexts get, with what the provider reports. Starts only
    /// Codex's metadata read, never a turn or the enforcement probe; cancellable.
    pub async fn containment_status(
        &self,
        operation_id: String,
    ) -> Result<ContainmentStatus, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(self
            .run_operation(Lane::External, operation_id, move |cancellation| {
                inner.containment_status(&cancellation)
            })
            .await?
            .into())
    }

    pub async fn discover_agent(&self, operation_id: String) -> Result<AgentSetup, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(self
            .run_operation(Lane::External, operation_id, move |cancellation| {
                inner.discover_agent_with_cancellation(&cancellation)
            })
            .await?
            .into())
    }
    pub async fn configure_agent(
        &self,
        configuration: AgentConfiguration,
    ) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::External, move |_| {
            inner.configure_agent(configuration.into())
        })
        .await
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
        Ok(run(Lane::Mutation, move |_| {
            inner.begin_agent_action(
                &conversation_id,
                &run_id,
                expected_message_version,
                &trigger_message_id,
                intent.into(),
                refinement_proposal_id.as_deref(),
            )
        })
        .await?
        .into())
    }
    /// Reading retained action attribution never starts an agent.
    pub async fn agent_action(&self, run_id: String) -> Result<AgentAction, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| inner.agent_action(&run_id))
            .await?
            .into())
    }
    /// Waits for current admission publication before returning an optional run; errors are not absence.
    pub async fn find_agent_run(&self, run_id: String) -> Result<Option<AgentRun>, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(
            run(Lane::Interactive, move |_| inner.find_agent_run(&run_id))
                .await?
                .map(Into::into),
        )
    }
    /// What contained the run's provider session; `None` before it opened (see the core).
    pub async fn agent_run_containment(
        &self,
        run_id: String,
    ) -> Result<Option<RunContainment>, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| {
            inner.agent_run_containment(&run_id)
        })
        .await?
        .map(Into::into))
    }
    pub async fn agent_run(&self, run_id: String) -> Result<AgentRun, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| inner.agent_run(&run_id))
            .await?
            .into())
    }
    pub async fn list_agent_runs(
        &self,
        conversation_id: String,
    ) -> Result<Vec<AgentRun>, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| {
            inner.list_agent_runs(&conversation_id)
        })
        .await?
        .into_iter()
        .map(Into::into)
        .collect())
    }
    /// The conversation's runs, newest first, each marked when the Single worker executes it.
    /// Replaces filtering `list_agent_runs` with the editing job list.
    pub async fn list_agent_run_summaries(
        &self,
        conversation_id: String,
    ) -> Result<Vec<AgentRunSummary>, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| {
            inner.list_agent_run_summaries(&conversation_id)
        })
        .await?
        .into_iter()
        .map(Into::into)
        .collect())
    }
    /// Requests a stop and returns at once; the returned run may still be active until its worker
    /// records the outcome (observe `RunChanged`).
    pub async fn stop_agent(&self, run_id: String) -> Result<AgentRun, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Control, move |_| inner.stop_agent(&run_id))
            .await?
            .into())
    }
    /// Stops every agent and pauses queues with unsettled work, returning at once; `close` joins
    /// the stopped workers within a bound.
    pub async fn stop_all_agents(&self) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Control, move |_| inner.stop_all_agents()).await
    }
    pub async fn reset_agent_context(&self, conversation_id: String) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Mutation, move |_| {
            inner.reset_agent_context(&conversation_id)
        })
        .await
    }
    pub async fn answer_agent_questions(
        &self,
        run_id: String,
        request_id: String,
        expected_draft_revision: i64,
    ) -> Result<(), WorkbenchError> {
        let inner = self.inner.clone();
        run(Lane::Mutation, move |_| {
            inner.answer_agent_questions(&run_id, &request_id, expected_draft_revision)
        })
        .await
    }

    pub async fn read_agent_question_draft(
        &self,
        run_id: String,
        request_id: String,
    ) -> Result<AgentQuestionDraft, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| {
            inner.read_agent_question_draft(&run_id, &request_id)
        })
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
        Ok(run(Lane::Mutation, move |_| {
            inner.save_agent_question_draft(
                &run_id,
                &request_id,
                expected_revision,
                answers.into_iter().map(Into::into).collect(),
            )
        })
        .await?
        .into())
    }
}

/// Delivery state of an explicitly steered posted comment; uncertainty never triggers a resend.
#[derive(uniffi::Enum)]
pub enum AgentSteeringStatus {
    Queued,
    Sending,
    Delivered,
    Rejected,
    Uncertain,
}
impl From<core::AgentSteeringStatus> for AgentSteeringStatus {
    fn from(v: core::AgentSteeringStatus) -> Self {
        match v {
            core::AgentSteeringStatus::Queued => Self::Queued,
            core::AgentSteeringStatus::Sending => Self::Sending,
            core::AgentSteeringStatus::Delivered => Self::Delivered,
            core::AgentSteeringStatus::Rejected => Self::Rejected,
            core::AgentSteeringStatus::Uncertain => Self::Uncertain,
        }
    }
}
/// Retained exact comment identity and provider acknowledgement for native presentation.
#[derive(uniffi::Record)]
pub struct AgentSteering {
    pub request_id: String,
    pub run_id: String,
    pub message_id: String,
    pub message_version: i64,
    pub status: AgentSteeringStatus,
    pub detail: Option<String>,
}
impl From<core::AgentSteering> for AgentSteering {
    fn from(v: core::AgentSteering) -> Self {
        Self {
            request_id: v.request_id,
            run_id: v.run_id,
            message_id: v.message_id,
            message_version: v.message_version,
            status: v.status.into(),
            detail: v.detail,
        }
    }
}
#[uniffi::export]
impl Workbench {
    pub async fn agent_steering(
        &self,
        request_id: String,
    ) -> Result<Option<AgentSteering>, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| {
            inner.agent_steering(&request_id)
        })
        .await?
        .map(Into::into))
    }
    /// Lists retained question dialogs, including independently live asynchronous requests.
    pub async fn list_agent_question_drafts(
        &self,
        run_id: String,
    ) -> Result<Vec<AgentQuestionDraft>, WorkbenchError> {
        let inner = self.inner.clone();
        Ok(run(Lane::Interactive, move |_| {
            inner.list_agent_question_drafts(&run_id)
        })
        .await?
        .into_iter()
        .map(Into::into)
        .collect())
    }
}

/// The containment policy version of an existing agent context and the newer version a new
/// context would get (D20).
#[derive(uniffi::Record)]
pub struct ContainmentPolicyNotice {
    pub context_version: i64,
    pub current_version: i64,
}
impl From<core::ContainmentPolicyNotice> for ContainmentPolicyNotice {
    fn from(value: core::ContainmentPolicyNotice) -> Self {
        Self {
            context_version: value.context_version,
            current_version: value.current_version,
        }
    }
}

/// A property of the containment policy.
#[derive(uniffi::Enum)]
pub enum ContainmentProperty {
    DeniedReads,
    ScratchOnlyWrites,
    WorkspaceOnlyWrites,
    NoNetwork,
    DisabledIntegrations,
}
impl From<core::ContainmentProperty> for ContainmentProperty {
    fn from(value: core::ContainmentProperty) -> Self {
        match value {
            core::ContainmentProperty::DeniedReads => Self::DeniedReads,
            core::ContainmentProperty::ScratchOnlyWrites => Self::ScratchOnlyWrites,
            core::ContainmentProperty::WorkspaceOnlyWrites => Self::WorkspaceOnlyWrites,
            core::ContainmentProperty::NoNetwork => Self::NoNetwork,
            core::ContainmentProperty::DisabledIntegrations => Self::DisabledIntegrations,
        }
    }
}

/// A class of provider tools with its own row in the enforcement matrix.
#[derive(uniffi::Enum)]
pub enum ToolClass {
    ShellCommands,
    FileTools,
    Integrations,
}
impl From<core::ToolClass> for ToolClass {
    fn from(value: core::ToolClass) -> Self {
        match value {
            core::ToolClass::ShellCommands => Self::ShellCommands,
            core::ToolClass::FileTools => Self::FileTools,
            core::ToolClass::Integrations => Self::Integrations,
        }
    }
}

/// The operating system a run's matrix applies to.
#[derive(uniffi::Enum)]
pub enum OperatingSystem {
    Macos,
    Linux,
    Windows,
}
impl From<core::OperatingSystem> for OperatingSystem {
    fn from(value: core::OperatingSystem) -> Self {
        match value {
            core::OperatingSystem::Macos => Self::Macos,
            core::OperatingSystem::Linux => Self::Linux,
            core::OperatingSystem::Windows => Self::Windows,
        }
    }
}

/// What enforces a property or an integration.
#[derive(uniffi::Enum)]
pub enum Enforcement {
    OsEnforced,
    ProviderEnforced,
    Partial,
    Unverified,
    NotSandboxed,
}
impl From<core::Enforcement> for Enforcement {
    fn from(value: core::Enforcement) -> Self {
        match value {
            core::Enforcement::OsEnforced => Self::OsEnforced,
            core::Enforcement::ProviderEnforced => Self::ProviderEnforced,
            core::Enforcement::Partial => Self::Partial,
            core::Enforcement::Unverified => Self::Unverified,
            core::Enforcement::NotSandboxed => Self::NotSandboxed,
        }
    }
}

/// The documented gap of a partial property.
#[derive(uniffi::Enum)]
pub enum ResidualRisk {
    LoopbackReachable,
}
impl From<core::ResidualRisk> for ResidualRisk {
    fn from(value: core::ResidualRisk) -> Self {
        match value {
            core::ResidualRisk::LoopbackReachable => Self::LoopbackReachable,
        }
    }
}

/// One row of a run's enforcement matrix: a property of one tool class and its label.
#[derive(uniffi::Record)]
pub struct PropertyRecord {
    pub tool_class: ToolClass,
    pub property: ContainmentProperty,
    pub enforcement: Enforcement,
    pub residual_risk: Option<ResidualRisk>,
    /// Whether the enforcement probe checked this row.
    pub probed: bool,
}
impl From<core::PropertyRecord> for PropertyRecord {
    fn from(value: core::PropertyRecord) -> Self {
        Self {
            tool_class: value.tool_class.into(),
            property: value.property.into(),
            enforcement: value.enforcement.into(),
            residual_risk: value.residual_risk.map(Into::into),
            probed: value.probed,
        }
    }
}

/// An integration that runs outside the command sandbox.
#[derive(uniffi::Enum)]
pub enum Integration {
    McpServers,
    Plugins,
    Apps,
    WebSearch,
    ImageGeneration,
}
impl From<core::Integration> for Integration {
    fn from(value: core::Integration) -> Self {
        match value {
            core::Integration::McpServers => Self::McpServers,
            core::Integration::Plugins => Self::Plugins,
            core::Integration::Apps => Self::Apps,
            core::Integration::WebSearch => Self::WebSearch,
            core::Integration::ImageGeneration => Self::ImageGeneration,
        }
    }
}

/// An integration's effective state as the provider reported it.
#[derive(uniffi::Enum)]
pub enum IntegrationState {
    Enabled,
    Disabled,
    NotReported,
}
impl From<core::IntegrationState> for IntegrationState {
    fn from(value: core::IntegrationState) -> Self {
        match value {
            core::IntegrationState::Enabled => Self::Enabled,
            core::IntegrationState::Disabled => Self::Disabled,
            core::IntegrationState::NotReported => Self::NotReported,
        }
    }
}

/// One integration of a run and its label.
#[derive(uniffi::Record)]
pub struct IntegrationRecord {
    pub integration: Integration,
    pub state: IntegrationState,
    pub enforcement: Enforcement,
}
impl From<core::IntegrationRecord> for IntegrationRecord {
    fn from(value: core::IntegrationRecord) -> Self {
        Self {
            integration: value.integration.into(),
            state: value.state.into(),
            enforcement: value.enforcement.into(),
        }
    }
}

/// What contained one run's provider session (D19, REQ-053.3, REQ-053.8).
#[derive(uniffi::Record)]
pub struct RunContainment {
    pub provider: ProviderKind,
    pub operating_system: OperatingSystem,
    pub policy_version: i64,
    pub probe_version: u32,
    /// The label the run header shows: the weakest of the matrix and the integrations.
    pub weakest_label: Option<Enforcement>,
    pub properties: Vec<PropertyRecord>,
    pub integrations: Vec<IntegrationRecord>,
}
impl From<core::RunContainment> for RunContainment {
    fn from(value: core::RunContainment) -> Self {
        Self {
            weakest_label: value.weakest_label().map(Into::into),
            provider: value.provider.into(),
            operating_system: value.operating_system.into(),
            policy_version: value.policy_version,
            probe_version: value.probe_version,
            properties: value.properties.into_iter().map(Into::into).collect(),
            integrations: value.integrations.into_iter().map(Into::into).collect(),
        }
    }
}

/// Whether the provider's own sandbox is set up for Peer Spec's policy.
#[derive(uniffi::Enum)]
pub enum SandboxState {
    Elevated,
    NotElevated,
    NotApplicable,
}

/// What the provider reported when the containment status was read.
#[derive(uniffi::Enum)]
pub enum ProviderState {
    /// The provider answered; its integrations are in `ContainmentStatus.expected`.
    Read {
        sandbox: SandboxState,
    },
    Unavailable {
        reason: String,
    },
}

/// The protection new agent contexts get on this computer (REQ-053.8): the expected matrix shaped
/// as a run's record, and what the provider reports. No turn and no probe ran.
#[derive(uniffi::Record)]
pub struct ContainmentStatus {
    pub expected: RunContainment,
    pub provider: ProviderState,
}
impl From<core::ContainmentStatus> for ContainmentStatus {
    fn from(value: core::ContainmentStatus) -> Self {
        Self {
            expected: value.expected.into(),
            provider: match value.provider {
                core::ProviderState::Read { sandbox } => ProviderState::Read {
                    sandbox: match sandbox {
                        core::SandboxState::Elevated => SandboxState::Elevated,
                        core::SandboxState::NotElevated => SandboxState::NotElevated,
                        core::SandboxState::NotApplicable => SandboxState::NotApplicable,
                    },
                },
                core::ProviderState::Unavailable { reason } => {
                    ProviderState::Unavailable { reason }
                }
            },
        }
    }
}

/// The provider switches that exist without a default model.
#[derive(uniffi::Record)]
pub struct AgentSwitches {
    pub mcp_servers_enabled: bool,
    pub plugins_enabled: bool,
    pub skills_enabled: bool,
    pub debug_diagnostics: bool,
}
impl From<AgentSwitches> for core::AgentSwitches {
    fn from(v: AgentSwitches) -> Self {
        Self {
            mcp_servers_enabled: v.mcp_servers_enabled,
            plugins_enabled: v.plugins_enabled,
            skills_enabled: v.skills_enabled,
            debug_diagnostics: v.debug_diagnostics,
        }
    }
}
impl From<core::AgentSwitches> for AgentSwitches {
    fn from(v: core::AgentSwitches) -> Self {
        Self {
            mcp_servers_enabled: v.mcp_servers_enabled,
            plugins_enabled: v.plugins_enabled,
            skills_enabled: v.skills_enabled,
            debug_diagnostics: v.debug_diagnostics,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The legacy setup availability describes Codex only; native clients must receive every installation.
    #[test]
    fn setup_preserves_claude_when_codex_is_disabled() {
        let setup = AgentSetup::from(core::AgentSetup {
            executable_path: String::new(),
            available: false,
            diagnostic: None,
            models: vec![],
            configuration: None,
            providers: vec![
                core::ProviderStatus {
                    provider: core::ProviderKind::Codex,
                    enabled: false,
                    executable_path: None,
                    version: None,
                    state: core::InstallState::Disabled,
                },
                core::ProviderStatus {
                    provider: core::ProviderKind::ClaudeCode,
                    enabled: true,
                    executable_path: Some("/native/claude".into()),
                    version: Some("2.1.293".into()),
                    state: core::InstallState::TooOld {
                        minimum: "2.1.294".into(),
                    },
                },
            ],
        });
        assert!(!setup.available);
        assert!(matches!(setup.providers[0].state, InstallState::Disabled));
        let claude = &setup.providers[1];
        assert!(matches!(claude.provider, ProviderKind::ClaudeCode));
        assert!(claude.enabled);
        assert_eq!(claude.executable_path.as_deref(), Some("/native/claude"));
        assert_eq!(claude.version.as_deref(), Some("2.1.293"));
        assert!(matches!(&claude.state, InstallState::TooOld { minimum } if minimum == "2.1.294"));
    }

    fn run(specification_id: Option<&str>, project_id: Option<&str>) -> core::AgentRun {
        core::AgentRun {
            run_id: "r".into(),
            conversation_id: "c".into(),
            specification_id: specification_id.map(str::to_owned),
            project_id: project_id.map(str::to_owned),
            captured_message_version: 1,
            context_id: "x".into(),
            status: core::AgentRunStatus::Running,
            requested_model: core::ModelRef::codex("model"),
            requested_reasoning_effort: "low".into(),
            effective_model: None,
            effective_reasoning_effort: None,
            provisional_text: String::new(),
            error: None,
            question_request: None,
            capture: core::AgentCaptureState::Pending,
            excluded_files: Vec::new(),
            discarded_files: Vec::new(),
            workspace_notes: Vec::new(),
        }
    }

    /// SPEC-014 DD-16: a run of a project discussion maps with no specification instead of
    /// failing; a specification's run keeps its specification.
    #[test]
    fn a_run_maps_its_optional_specification() {
        assert_eq!(
            AgentRun::from(run(Some("s"), None))
                .specification_id
                .as_deref(),
            Some("s")
        );
        assert_eq!(AgentRun::from(run(None, Some("p"))).specification_id, None);
    }
}
