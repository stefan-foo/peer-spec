//! The provider defaults the Settings Agent pages edit: the saved provider selection (default
//! model, executable path, integration switches, diagnostics) and the model choices of inline
//! discussions and diagram repair. Reading the saved selection and discovering models are
//! `composer.rs` commands, shared with the composers. The core validates every value and owns the
//! files; these commands only forward its calls on the lane the native app's FFI uses.

use peer_spec_core::agent::ModelRef;
use peer_spec_core::agent::{
    AgentConfiguration, AgentSwitches, ClaudeCodeCommands, ClaudeCodeSettings, CodexSettings,
    ContainmentStatus, ProviderState,
};
use peer_spec_core::conversations::{AgentTalkPolicy, AgentTalkSettings};
use peer_spec_core::preferences::{
    InlineChatDefaults, ModelDefault, ModelPickerState, ModelVisibility,
};
use peer_spec_core::{Lane, WorkbenchFailure};
use serde::Serialize;
use tauri::State;

use super::agent_runs::RunContainmentView;
use super::{run_operation, submit, workbench};
use crate::state::LaunchedWorkbench;

/// The protection new agent contexts get on this computer: the expected matrix as a run's record,
/// with the core's weakest label beside it, and what the provider reported.
#[derive(Clone, Debug, Serialize, specta::Type)]
pub struct ContainmentStatusView {
    pub expected: RunContainmentView,
    pub provider: ProviderState,
}

impl From<ContainmentStatus> for ContainmentStatusView {
    fn from(status: ContainmentStatus) -> Self {
        Self {
            expected: status.expected.into(),
            provider: status.provider,
        }
    }
}

/// The saved provider switches (MCP servers, plugins, skills, debug diagnostics). They exist
/// without a default model; nothing is discovered and no provider process starts.
#[tauri::command(rename_all = "snake_case")]
pub async fn agent_switches(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<AgentSwitches, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.agent_switches()).await
}

/// Saves the provider switches. They need no default model and no discovery; the saved model
/// selection is kept, new agent contexts use the switches and running ones keep theirs.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_agent_switches(
    launched: State<'_, LaunchedWorkbench>,
    switches: AgentSwitches,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_agent_switches(switches)
    })
    .await
}

/// "Let others talk to my agent" and the per-person overrides (SPEC-018 REQ-115.3).
#[tauri::command(rename_all = "snake_case")]
pub async fn agent_talk_settings(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<AgentTalkSettings, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.agent_talk_settings()).await
}

/// Saves "Let others talk to my agent"; requests already waiting stay waiting.
#[tauri::command(rename_all = "snake_case")]
pub async fn set_agent_talk_policy(
    launched: State<'_, LaunchedWorkbench>,
    policy: AgentTalkPolicy,
) -> Result<AgentTalkSettings, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.set_agent_talk_policy(policy)
    })
    .await
}

/// Saves one person's choice by device key pin (`null`: follow "Let others talk to my agent").
#[tauri::command(rename_all = "snake_case")]
pub async fn set_agent_talk_override(
    launched: State<'_, LaunchedWorkbench>,
    pin: String,
    policy: Option<AgentTalkPolicy>,
) -> Result<AgentTalkSettings, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.set_agent_talk_override(&pin, policy)
    })
    .await
}

/// Which models and reasoning levels the pickers offer; nothing is discovered.
#[tauri::command(rename_all = "snake_case")]
pub async fn model_visibility(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<ModelVisibility, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    workbench.latest_agent_setup().await;
    submit(Lane::Interactive, move |_| workbench.model_visibility()).await
}

/// Filtered picker choices and Advanced toggle eligibility, from settled provider metadata.
#[tauri::command(rename_all = "snake_case")]
pub async fn model_picker_state(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<ModelPickerState, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    workbench.latest_agent_setup().await;
    submit(Lane::Interactive, move |_| workbench.model_picker_state()).await
}

/// Changes one supported visibility toggle; the core repairs hidden defaults before publishing.
#[tauri::command(rename_all = "snake_case")]
pub async fn toggle_model_visibility(
    launched: State<'_, LaunchedWorkbench>,
    model: ModelRef,
    effort: Option<String>,
    shown: bool,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.toggle_model_visibility(model, effort, shown)
    })
    .await
}

/// Saves which models and reasoning levels the pickers offer; the core refuses hiding every one.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_model_visibility(
    launched: State<'_, LaunchedWorkbench>,
    visibility: ModelVisibility,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_model_visibility(visibility)
    })
    .await
}

/// The protection new agent contexts get, with what Codex reports about its sandbox and
/// integrations. Starts only Codex's metadata read, never a turn or the enforcement probe;
/// cancellable under `operation_id`.
#[tauri::command(rename_all = "snake_case")]
pub async fn containment_status(
    launched: State<'_, LaunchedWorkbench>,
    operation_id: String,
) -> Result<ContainmentStatusView, WorkbenchFailure> {
    run_operation(
        workbench(&launched)?,
        Lane::External,
        operation_id,
        move |workbench, cancellation| workbench.containment_status(&cancellation),
    )
    .await
    .map(ContainmentStatusView::from)
}

/// The saved Claude Code section (turned on, optional executable path). Reads the settings file
/// only; nothing starts.
#[tauri::command(rename_all = "snake_case")]
pub async fn claude_code_settings(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<ClaudeCodeSettings, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.claude_code_settings()).await
}

/// Saves the Claude Code section, keeping the Codex selection and the switches.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_claude_code_settings(
    launched: State<'_, LaunchedWorkbench>,
    settings: ClaudeCodeSettings,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_claude_code_settings(settings)
    })
    .await
}

/// The "Allow Claude Code to run commands" setting and whether this OS confines the commands
/// (SPEC-016). Reads the settings file only; nothing starts.
#[tauri::command(rename_all = "snake_case")]
pub async fn claude_code_commands(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<ClaudeCodeCommands, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.claude_code_commands()).await
}

/// Saves the Claude Code commands setting, keeping every other setting; the next Claude Code
/// turn uses it.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_claude_code_commands(
    launched: State<'_, LaunchedWorkbench>,
    enabled: bool,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_claude_code_commands(enabled)
    })
    .await
}

/// The saved Codex settings (turned on, optional executable path). Reads the settings file only;
/// nothing starts.
#[tauri::command(rename_all = "snake_case")]
pub async fn codex_settings(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<CodexSettings, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.codex_settings()).await
}

/// Saves the Codex settings, keeping the model selection, the switches and Claude Code's section.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_codex_settings(
    launched: State<'_, LaunchedWorkbench>,
    settings: CodexSettings,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_codex_settings(settings)
    })
    .await
}

/// Validates `configuration` against the models its provider advertises (for Codex, a real
/// discovery, which starts the provider's metadata process but never a turn) and saves it as the
/// personal provider selection. Running agents keep the selection they captured.
#[tauri::command(rename_all = "snake_case")]
pub async fn configure_agent(
    launched: State<'_, LaunchedWorkbench>,
    configuration: AgentConfiguration,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::External, move |_| {
        workbench.configure_agent(configuration)
    })
    .await
}

/// The current Discussions default, including a legacy provider selection; `null` requires setup.
#[tauri::command(rename_all = "snake_case")]
pub async fn inline_chat_defaults(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<Option<InlineChatDefaults>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.discussion_model_defaults()
    })
    .await
}

/// Saves the default model and reasoning effort of new inline discussions.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_inline_chat_defaults(
    launched: State<'_, LaunchedWorkbench>,
    defaults: InlineChatDefaults,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_inline_chat_defaults(defaults)
    })
    .await
}

/// Diagram repair's inheritance or explicit preference; starts no provider.
#[tauri::command(rename_all = "snake_case")]
pub async fn diagram_repair_defaults(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<ModelDefault, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.diagram_repair_defaults()
    })
    .await
}

/// Resolves diagram repair's explicit or inherited model immediately before an explicit repair.
/// Nothing starts; `None` means the person must configure a Discussions or repair model.
#[tauri::command(rename_all = "snake_case")]
pub async fn effective_diagram_repair_defaults(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<Option<InlineChatDefaults>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.effective_diagram_repair_defaults()
    })
    .await
}

/// Saves the model and reasoning effort of one-click diagram repair.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_diagram_repair_defaults(
    launched: State<'_, LaunchedWorkbench>,
    defaults: ModelDefault,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_diagram_repair_defaults(defaults)
    })
    .await
}
