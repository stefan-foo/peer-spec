//! Agent runs of a discussion: a run's snapshot, Stop, the retained questions with their saved
//! answers and delivery, steering delivery, an explicit action on a posted comment, the result a
//! run published, Compact now, and the containment view Settings shows. The core owns every rule (run states,
//! the stop request, question drafts and their revision check, answer delivery, the steering
//! receipt, admission and its identity, the containment record and its weakest label); these
//! commands only forward its calls on the matching execution lane. Run and steering
//! changes arrive as `RunChanged` and `SteeringChanged` notices; nothing here polls or starts a
//! provider.

use peer_spec_core::agent::instructions::AgentRunInput;
use peer_spec_core::agent::{
    AgentAction, AgentActionIntent, AgentAnswer, AgentQuestionDraft, AgentRun, CompactionOutcome,
    ConversationRunWorkSteps, Enforcement, RunContainment, RunWorkStep,
};
use peer_spec_core::conversations::Message;
use peer_spec_core::review::ProposalSummary;
use peer_spec_core::{Lane, WorkbenchFailure};
use serde::Serialize;
use tauri::State;

use super::{run_operation, submit, workbench};
use crate::state::LaunchedWorkbench;

/// What contained one run's provider session as the core recorded it, with the label the run's
/// header shows: the weakest of the matrix and the integrations (REQ-053.8). The label is the
/// core's [`RunContainment::weakest_label`], never computed by the interface.
#[derive(Clone, Debug, Serialize, specta::Type)]
pub struct RunContainmentView {
    #[serde(flatten)]
    pub containment: RunContainment,
    /// `null` only for an empty record.
    pub weakest_label: Option<Enforcement>,
}

impl From<RunContainment> for RunContainmentView {
    fn from(containment: RunContainment) -> Self {
        Self {
            weakest_label: containment.weakest_label(),
            containment,
        }
    }
}

/// A run's durable snapshot: status, the requested and effective model, the streamed provisional
/// text, its error and any live question request.
#[tauri::command(rename_all = "snake_case")]
pub async fn agent_run(
    launched: State<'_, LaunchedWorkbench>,
    run_id: String,
) -> Result<AgentRun, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.agent_run(&run_id)).await
}

/// Bounded provider-reported work evidence; absent capture remains null. Reading starts nothing.
#[tauri::command(rename_all = "snake_case")]
pub async fn run_work_steps(
    launched: State<'_, LaunchedWorkbench>,
    run_id: String,
) -> Result<Option<Vec<RunWorkStep>>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.run_work_steps(&run_id)
    })
    .await
}

/// All local runs of a conversation with their status and optional bounded work capture.
#[tauri::command(rename_all = "snake_case")]
pub async fn conversation_work_steps(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
) -> Result<Vec<ConversationRunWorkSteps>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.conversation_work_steps(&conversation_id)
    })
    .await
}

/// The run's snapshot, or `null` when no run has this identity. An error is not absence.
#[tauri::command(rename_all = "snake_case")]
pub async fn find_agent_run(
    launched: State<'_, LaunchedWorkbench>,
    run_id: String,
) -> Result<Option<AgentRun>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.find_agent_run(&run_id)
    })
    .await
}

/// Requests a stop and returns at once on the control lane; the returned run may still be active
/// until its worker records the outcome, which arrives as a `RunChanged` notice.
#[tauri::command(rename_all = "snake_case")]
pub async fn stop_agent(
    launched: State<'_, LaunchedWorkbench>,
    run_id: String,
) -> Result<AgentRun, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Control, move |_| workbench.stop_agent(&run_id)).await
}

/// Runs the owned capacity retry now, consuming its pending countdown.
#[tauri::command(rename_all = "snake_case")]
pub async fn retry_capacity_run(
    launched: State<'_, LaunchedWorkbench>,
    run_id: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Control, move |_| workbench.retry_capacity_run(&run_id)).await
}

/// Dismisses the failure of the person's own failed or interrupted run, so its discussion no
/// longer needs them; the run stays in the history unchanged. A queued request's failed run
/// (any ordered mode, the Single worker's too) runs again and its queue resumes. Repeating it
/// changes nothing; the change arrives as `ConversationChanged`, editing and group notices.
#[tauri::command(rename_all = "snake_case")]
pub async fn dismiss_run_failure(
    launched: State<'_, LaunchedWorkbench>,
    run_id: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.dismiss_run_failure(&run_id)
    })
    .await
}

/// Retry on the discussion's failed run: the core runs its action again as the new run `run_id`,
/// resending the person's words, unless the discussion went on after it (a newer run exists).
/// Repeating the same identity returns the admitted run. The new run arrives as `RunChanged`.
#[tauri::command(rename_all = "snake_case")]
pub async fn retry_failed_run(
    launched: State<'_, LaunchedWorkbench>,
    failed_run_id: String,
    run_id: String,
) -> Result<AgentRun, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.retry_failed_run(&failed_run_id, &run_id)
    })
    .await
}

/// Starts a new agent session for a discussion whose agent context cannot continue (a failed run
/// with `context_refused`): its next turn opens a new context that reads the whole discussion
/// again. Messages, runs and proposals stay. Refused with `Conflict` while the discussion's own
/// turn is active.
#[tauri::command(rename_all = "snake_case")]
pub async fn reset_agent_context(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.reset_agent_context(&conversation_id)
    })
    .await
}

/// Compacts the person's own agent context of the discussion now, outside a turn (`/compact`), and
/// posts nothing. Refused with `Conflict` while the discussion's turn is active or when it has no
/// agent context yet, and `Unavailable` when its provider cannot compact now. Runs the provider on
/// the external lane, cancellable under `operation_id`.
#[tauri::command(rename_all = "snake_case")]
pub async fn compact_agent_context(
    launched: State<'_, LaunchedWorkbench>,
    operation_id: String,
    conversation_id: String,
) -> Result<CompactionOutcome, WorkbenchFailure> {
    run_operation(
        workbench(&launched)?,
        Lane::External,
        operation_id,
        move |workbench, cancellation| {
            workbench.compact_agent_context(&conversation_id, &cancellation)
        },
    )
    .await
}

/// The action a run was admitted for: its intent and the exact posted comment version.
#[tauri::command(rename_all = "snake_case")]
pub async fn agent_action(
    launched: State<'_, LaunchedWorkbench>,
    run_id: String,
) -> Result<AgentAction, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.agent_action(&run_id)).await
}

/// The suggestion this exact run published, or `null`: a completed answer without suggestions and
/// a run that has no result yet both return `null` (the run's status tells them apart).
#[tauri::command(rename_all = "snake_case")]
pub async fn agent_run_proposal(
    launched: State<'_, LaunchedWorkbench>,
    run_id: String,
) -> Result<Option<ProposalSummary>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.agent_run_proposal(&run_id)
    })
    .await
}

/// What the run's agent received for its turn (SPEC-020 REQ-132.3): the stable instructions, the
/// rendered prompt, each context entry by name and size (untrusted entries without their text)
/// and the output schema. `null` when the run sent no turn or ran before this was recorded; an
/// unknown run is an error. Reading starts nothing.
#[tauri::command(rename_all = "snake_case")]
pub async fn agent_run_input(
    launched: State<'_, LaunchedWorkbench>,
    run_id: String,
) -> Result<Option<AgentRunInput>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.agent_run_input(&run_id)
    })
    .await
}

/// The text of the context entry `name` of the run's recorded turn input, for an untrusted entry
/// shown on demand. A run without a record or an entry it did not send is an error.
#[tauri::command(rename_all = "snake_case")]
pub async fn agent_run_input_entry(
    launched: State<'_, LaunchedWorkbench>,
    run_id: String,
    name: String,
) -> Result<String, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.agent_run_input_entry(&run_id, &name)
    })
    .await
}

/// Admits an explicit action on the posted comment `trigger_message_id` of the displayed
/// discussion revision `expected_message_version`, under the interface-chosen `run_id` (a UUID).
/// Repeating the same identity returns the admitted run, so an uncertain call is retried as it
/// was; the core resolves the provider choice from the discussion's saved composer model, else
/// the Settings defaults. Refused for an untrusted project, an unavailable provider and a stale
/// revision.
#[tauri::command(rename_all = "snake_case")]
pub async fn begin_agent_action(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
    run_id: String,
    expected_message_version: i64,
    trigger_message_id: String,
    intent: AgentActionIntent,
    refinement_proposal_id: Option<String>,
) -> Result<AgentRun, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.begin_agent_action(
            &conversation_id,
            &run_id,
            expected_message_version,
            &trigger_message_id,
            intent,
            refinement_proposal_id.as_deref(),
        )
    })
    .await
}

/// The newest posted comment of a person in the discussion, independent of transcript paging; the
/// target of Continue conversation.
#[tauri::command(rename_all = "snake_case")]
pub async fn latest_human_message(
    launched: State<'_, LaunchedWorkbench>,
    conversation_id: String,
) -> Result<Option<Message>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.latest_human_message(&conversation_id)
    })
    .await
}

/// The retained question requests of a run with their saved answers, including asynchronous
/// requests that stay live while the agent continues. Reading never restarts a provider.
#[tauri::command(rename_all = "snake_case")]
pub async fn list_agent_question_drafts(
    launched: State<'_, LaunchedWorkbench>,
    run_id: String,
) -> Result<Vec<AgentQuestionDraft>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.list_agent_question_drafts(&run_id)
    })
    .await
}

/// One retained question request with its saved answers and delivery.
#[tauri::command(rename_all = "snake_case")]
pub async fn read_agent_question_draft(
    launched: State<'_, LaunchedWorkbench>,
    run_id: String,
    request_id: String,
) -> Result<AgentQuestionDraft, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.read_agent_question_draft(&run_id, &request_id)
    })
    .await
}

/// Saves incomplete answers when `expected_revision` is still the draft's head, independently of
/// provider liveness; the returned draft carries the new revision. Submitted answers are immutable.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_agent_question_draft(
    launched: State<'_, LaunchedWorkbench>,
    run_id: String,
    request_id: String,
    expected_revision: i64,
    answers: Vec<AgentAnswer>,
) -> Result<AgentQuestionDraft, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_agent_question_draft(&run_id, &request_id, expected_revision, answers)
    })
    .await
}

/// Sends the saved answers of `expected_draft_revision` to the provider (or posts them as a
/// comment for an asynchronous request whose turn ended). Complete, nonempty coverage is the
/// core's check; the interface never submits unsaved input.
#[tauri::command(rename_all = "snake_case")]
pub async fn answer_agent_questions(
    launched: State<'_, LaunchedWorkbench>,
    run_id: String,
    request_id: String,
    expected_draft_revision: i64,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.answer_agent_questions(&run_id, &request_id, expected_draft_revision)
    })
    .await
}

#[cfg(test)]
mod tests {
    use peer_spec_core::agent::{
        AgentActionIntent, AgentAnswer, ContainmentProperty, Enforcement, Integration,
        IntegrationRecord, IntegrationState, OperatingSystem, PropertyRecord, ProviderKind,
        ResidualRisk, RunContainment, ToolClass,
    };
    use serde_json::json;

    use super::RunContainmentView;

    /// A run's record is served as the core stored it, beside the core's own weakest label: the
    /// interface never computes which label is the weakest.
    #[test]
    fn the_containment_view_carries_the_cores_weakest_label_beside_the_record() {
        let record = RunContainment {
            provider: ProviderKind::Codex,
            operating_system: OperatingSystem::Windows,
            policy_version: 2,
            probe_version: 1,
            properties: vec![PropertyRecord {
                tool_class: ToolClass::ShellCommands,
                property: ContainmentProperty::NoNetwork,
                enforcement: Enforcement::Partial,
                residual_risk: Some(ResidualRisk::LoopbackReachable),
                probed: true,
            }],
            integrations: vec![IntegrationRecord {
                integration: Integration::McpServers,
                state: IntegrationState::Enabled,
                enforcement: Enforcement::NotSandboxed,
            }],
        };
        let expected = record.weakest_label();
        let view = serde_json::to_value(RunContainmentView::from(record)).unwrap();
        assert_eq!(expected, Some(Enforcement::NotSandboxed));
        assert_eq!(view["weakest_label"], json!("NotSandboxed"));
        assert_eq!(view["operating_system"], json!("Windows"));
        assert_eq!(view["policy_version"], json!(2));
        assert_eq!(
            view["properties"][0]["residual_risk"],
            json!("LoopbackReachable")
        );
        assert_eq!(view["integrations"][0]["state"], json!("Enabled"));
    }

    /// The interface sends saved answers and the action's intent as JSON in the core's wire format
    /// (D28): a misspelled or extra field is an error rather than a silent default.
    #[test]
    fn arguments_use_the_core_wire_format() {
        let answers: Vec<AgentAnswer> = serde_json::from_value(json!([
            {"question_id": "q", "answers": ["a", "b"]}
        ]))
        .unwrap();
        assert_eq!(answers[0].answers, ["a", "b"]);
        assert!(
            serde_json::from_value::<AgentAnswer>(
                json!({"question_id": "q", "answers": [], "x": 1})
            )
            .is_err()
        );
        let intent: AgentActionIntent = serde_json::from_value(json!("RequestEdit")).unwrap();
        assert_eq!(intent, AgentActionIntent::RequestEdit);
        assert!(serde_json::from_value::<AgentActionIntent>(json!("request_edit")).is_err());
    }
}
