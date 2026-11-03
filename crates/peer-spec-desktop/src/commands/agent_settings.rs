//! The provider settings the Settings pages edit: the default model, the session switches (one at
//! a time), each provider's program (turned on, executable) and default mode, the default
//! specification changes, Check again, sign-in and sign-out per provider, and the model choices of inline discussions and
//! diagram repair. Reading the saved selection and discovering models are
//! `composer.rs` commands, shared with the composers. The core validates every value and owns the
//! files; these commands only forward its calls on the matching execution lane.

use peer_spec_core::agent::{
    AgentMode, ContainmentStatus, ProviderKind, ProviderModes, ProviderProgram, ProviderState,
    ProviderStatus, SessionSwitch, SessionSwitches, SpecificationChanges,
};
use peer_spec_core::agent::{ApiKey, ModelRef};
use peer_spec_core::conversations::{AgentTalkPolicy, AgentTalkSettings};
use peer_spec_core::preferences::{
    DefaultModels, InlineChatDefaults, ModelDefault, ModelPickerState,
};
use peer_spec_core::renderer_protocol::checked_external_url;
use peer_spec_core::{Lane, WorkbenchError, WorkbenchFailure};
use serde::Serialize;
use tauri::State;

use super::agent_runs::RunContainmentView;
use super::{failure, run_operation, submit, workbench};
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

/// The switches newly started provider processes apply (Codex's integrations and the shared
/// diagnostics switch). They exist without a default model; nothing is discovered or started.
#[tauri::command(rename_all = "snake_case")]
pub async fn session_switches(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<SessionSwitches, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.session_switches()).await
}

/// Saves one switch, keeping every other setting, and returns the switches as saved. It needs no
/// default model and no discovery; newly started provider processes use it.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_session_switch(
    launched: State<'_, LaunchedWorkbench>,
    switch: SessionSwitch,
    enabled: bool,
) -> Result<SessionSwitches, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_session_switch(switch, enabled)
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

/// Shows or hides every listed model of `provider` (the Models table's group toggle) in one write;
/// the core refuses hiding the last shown models and repairs hidden defaults.
#[tauri::command(rename_all = "snake_case")]
pub async fn set_provider_models_shown(
    launched: State<'_, LaunchedWorkbench>,
    provider: ProviderKind,
    shown: bool,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.set_provider_models_shown(provider, shown)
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

/// `provider`'s saved program settings (turned on, optional executable path). Reads the settings
/// file only; nothing starts.
#[tauri::command(rename_all = "snake_case")]
pub async fn provider_program(
    launched: State<'_, LaunchedWorkbench>,
    provider: ProviderKind,
) -> Result<ProviderProgram, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.provider_program(provider)
    })
    .await
}

/// Saves whether `provider` is on and its executable, keeping every other setting; returns what
/// was saved.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_provider_program(
    launched: State<'_, LaunchedWorkbench>,
    provider: ProviderKind,
    program: ProviderProgram,
) -> Result<ProviderProgram, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_provider_program(provider, program)
    })
    .await
}

/// `provider`'s default mode (`[provider.*] mode`) and the modes it offers. Reads the settings
/// file only.
#[tauri::command(rename_all = "snake_case")]
pub async fn provider_mode(
    launched: State<'_, LaunchedWorkbench>,
    provider: ProviderKind,
) -> Result<ProviderModes, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.provider_mode(provider)
    })
    .await
}

/// Saves `provider`'s default mode, keeping every other setting; the core refuses a mode the
/// provider does not offer.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_provider_mode(
    launched: State<'_, LaunchedWorkbench>,
    provider: ProviderKind,
    mode: AgentMode,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_provider_mode(provider, mode)
    })
    .await
}

/// The specification changes of discussions that do not choose their own
/// (`[agent] specification_changes`). Reads the settings file only.
#[tauri::command(rename_all = "snake_case")]
pub async fn default_specification_changes(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<SpecificationChanges, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.default_specification_changes()
    })
    .await
}

/// Saves the default specification changes, keeping every other setting; each discussion keeps
/// its own choice.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_default_specification_changes(
    launched: State<'_, LaunchedWorkbench>,
    specification_changes: SpecificationChanges,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_default_specification_changes(specification_changes)
    })
    .await
}

/// Whether `provider`'s turns may use the web (SPEC-026 D6). Reads the settings file only.
#[tauri::command(rename_all = "snake_case")]
pub async fn provider_web_access(
    launched: State<'_, LaunchedWorkbench>,
    provider: ProviderKind,
) -> Result<bool, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.provider_web_access(provider)
    })
    .await
}

/// Saves whether `provider`'s turns may use the web, keeping every other setting; the next turn
/// uses it.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_provider_web_access(
    launched: State<'_, LaunchedWorkbench>,
    provider: ProviderKind,
    enabled: bool,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_provider_web_access(provider, enabled)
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

/// Use API key: passes the pasted `api_key` once to the provider's own key login, which stores it,
/// and returns the provider's status read again. Peer Spec keeps nothing of the key, and no error
/// quotes it. Only a provider whose status offers in-app API-key sign-in signs in here; others are
/// refused with their own command. Cancellable under `operation_id`.
#[tauri::command(rename_all = "snake_case")]
pub async fn sign_in_with_api_key(
    launched: State<'_, LaunchedWorkbench>,
    provider: ProviderKind,
    api_key: String,
    operation_id: String,
) -> Result<ProviderStatus, WorkbenchFailure> {
    let key = ApiKey::new(api_key).map_err(failure)?;
    run_operation(
        workbench(&launched)?,
        Lane::External,
        operation_id,
        move |workbench, cancellation| workbench.sign_in_with_api_key(provider, key, &cancellation),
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

/// The Settings default models table: the Discussions, prompt refiner and diagram repair choices,
/// each with the reasoning level its model offers (SPEC-021 REQ-137.2). Starts no provider.
#[tauri::command(rename_all = "snake_case")]
pub async fn default_models(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<DefaultModels, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.default_models()).await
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
