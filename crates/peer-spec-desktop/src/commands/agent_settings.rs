//! The provider settings the Settings pages edit: the default model, the shared switches, each
//! provider's own section (Codex: executable and integration switches; Claude Code: executable and
//! commands), Check again, sign-in and sign-out per provider, and the model choices of inline
//! discussions and diagram repair. Reading the saved selection and discovering models are
//! `composer.rs` commands, shared with the composers. The core validates every value and owns the
//! files; these commands only forward its calls on the lane the native app's FFI uses.

use peer_spec_core::agent::ModelRef;
use peer_spec_core::agent::{
    AgentSwitches, ClaudeCodeCommands, ClaudeCodeSettings, CodexSettings, ContainmentStatus,
    ProviderKind, ProviderState, ProviderStatus,
};
use peer_spec_core::conversations::{AgentTalkPolicy, AgentTalkSettings};
use peer_spec_core::preferences::{
    InlineChatDefaults, ModelDefault, ModelPickerState, ModelVisibility,
};
use peer_spec_core::renderer_protocol::checked_external_url;
use peer_spec_core::{Lane, WorkbenchError, WorkbenchFailure};
use serde::Serialize;
use tauri::State;

use super::agent_runs::RunContainmentView;
use super::{run_operation, submit, workbench};
use crate::external_launch::ShellAction;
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

/// The saved shared provider switches (`[provider]`: debug diagnostics). They exist without a
/// default model; nothing is discovered and no provider process starts. Codex's integration
/// switches are part of `codex_settings`.
#[tauri::command(rename_all = "snake_case")]
pub async fn agent_switches(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<AgentSwitches, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.agent_switches()).await
}

/// Saves the shared provider switches, keeping every other setting. They need no default model
/// and no discovery; newly started provider processes use them.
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

/// The protection new agent contexts of `provider` get, with what the provider reports about its
/// sandbox and integrations; only for a provider whose protection is checked on request. Starts
/// only the provider's metadata read, never a turn or the enforcement probe; cancellable under
/// `operation_id`.
#[tauri::command(rename_all = "snake_case")]
pub async fn containment_status(
    launched: State<'_, LaunchedWorkbench>,
    provider: ProviderKind,
    operation_id: String,
) -> Result<ContainmentStatusView, WorkbenchFailure> {
    run_operation(
        workbench(&launched)?,
        Lane::External,
        operation_id,
        move |workbench, cancellation| workbench.containment_status(provider, &cancellation),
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

/// Saves the Claude Code section, keeping every other setting.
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

/// The saved Codex settings (turned on, optional executable path, integration switches). Reads
/// the settings file only; nothing starts.
#[tauri::command(rename_all = "snake_case")]
pub async fn codex_settings(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<CodexSettings, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.codex_settings()).await
}

/// Saves the Codex settings, keeping every other setting; new agent contexts use its integration
/// switches and running ones keep theirs.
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

/// Validates the default model and reasoning effort against the models its provider advertises
/// (for Codex, a real discovery with the saved executable and switches, which starts the
/// provider's metadata process but never a turn) and saves them. Running agents keep the
/// selection they captured.
#[tauri::command(rename_all = "snake_case")]
pub async fn configure_agent(
    launched: State<'_, LaunchedWorkbench>,
    defaults: InlineChatDefaults,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::External, move |_| workbench.configure_agent(defaults)).await
}

/// Check again (SPEC-021 REQ-134.3): reads one provider's program, version, sign-in and models
/// again and returns its status. Starts only that provider's checks, never a turn, and nothing
/// while it is turned off; the latest setup windows adopt keeps the other providers' facts.
/// Cancellable under `operation_id`.
#[tauri::command(rename_all = "snake_case")]
pub async fn check_provider(
    launched: State<'_, LaunchedWorkbench>,
    provider: ProviderKind,
    operation_id: String,
) -> Result<ProviderStatus, WorkbenchFailure> {
    run_operation(
        workbench(&launched)?,
        Lane::External,
        operation_id,
        move |workbench, cancellation| workbench.check_provider(provider, &cancellation),
    )
    .await
}

/// The refresh of a window's return to the foreground (SPEC-021 REQ-135.3): reads one provider's
/// program, version and sign-in again like `check_provider`, but keeps the models a discovery of
/// the same program already listed. Cancellable under `operation_id`.
#[tauri::command(rename_all = "snake_case")]
pub async fn refresh_sign_in(
    launched: State<'_, LaunchedWorkbench>,
    provider: ProviderKind,
    operation_id: String,
) -> Result<ProviderStatus, WorkbenchFailure> {
    run_operation(
        workbench(&launched)?,
        Lane::External,
        operation_id,
        move |workbench, cancellation| workbench.refresh_sign_in(provider, &cancellation),
    )
    .await
}

/// Sign in (SPEC-021 REQ-135.2, SCN-402): starts the provider's own browser login, opens its page
/// in the default browser and waits until the provider reports the sign-in finished, then returns
/// the provider's status read again (with its plan). Only a provider whose status says `in_app`
/// signs in here; others are refused with their own command. The wait is bounded by the
/// provider's login timeout and ends with `Cancelled` after a cancel of `operation_id`, which also
/// cancels the login in the provider. At most one sign-in runs at a time.
#[tauri::command(rename_all = "snake_case")]
pub async fn sign_in_provider(
    launched: State<'_, LaunchedWorkbench>,
    provider: ProviderKind,
    operation_id: String,
) -> Result<ProviderStatus, WorkbenchFailure> {
    run_operation(
        workbench(&launched)?,
        Lane::External,
        operation_id,
        move |workbench, cancellation| {
            workbench.sign_in_provider(provider, &mut open_sign_in_page, &cancellation)
        },
    )
    .await
}

/// Sign out: the provider's own program removes its stored sign-in; returns the provider's
/// status read again. Refused like `sign_in_provider`. Cancellable under `operation_id`.
#[tauri::command(rename_all = "snake_case")]
pub async fn sign_out_provider(
    launched: State<'_, LaunchedWorkbench>,
    provider: ProviderKind,
    operation_id: String,
) -> Result<ProviderStatus, WorkbenchFailure> {
    run_operation(
        workbench(&launched)?,
        Lane::External,
        operation_id,
        move |workbench, cancellation| workbench.sign_out_provider(provider, &cancellation),
    )
    .await
}

/// Opens a provider's sign-in page in the default browser, as a followed web link is opened. The
/// page's address carries the login's state, so it is never put in an error or a log.
fn open_sign_in_page(url: &str) -> Result<(), WorkbenchError> {
    let url = checked_external_url(url).map_err(|reason| {
        WorkbenchError::Unavailable(format!("The sign-in page cannot be opened: {reason}."))
    })?;
    ShellAction::OpenUrl(url.to_owned())
        .perform()
        .map_err(|error| {
            WorkbenchError::Unavailable(format!(
                "The sign-in page could not be opened in the browser: {error}"
            ))
        })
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
