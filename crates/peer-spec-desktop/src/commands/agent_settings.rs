//! The provider defaults the Settings Agent pages edit: the saved provider selection (default
//! model, executable path, integration switches, diagnostics) and the model choices of inline
//! discussions and diagram repair. Reading the saved selection and discovering models are
//! `composer.rs` commands, shared with the composers. The core validates every value and owns the
//! files; these commands only forward its calls on the lane the native app's FFI uses.

use peer_spec_core::agent::AgentConfiguration;
use peer_spec_core::preferences::InlineChatDefaults;
use peer_spec_core::{Lane, WorkbenchFailure};
use tauri::State;

use super::{submit, workbench};
use crate::state::LaunchedWorkbench;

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

/// The saved default model and reasoning effort of new inline discussions; `null` when none is
/// saved.
#[tauri::command(rename_all = "snake_case")]
pub async fn inline_chat_defaults(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<Option<InlineChatDefaults>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.inline_chat_defaults()).await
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

/// The saved model and reasoning effort of one-click diagram repair; `null` leaves the action
/// unconfigured.
#[tauri::command(rename_all = "snake_case")]
pub async fn diagram_repair_defaults(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<Option<InlineChatDefaults>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.diagram_repair_defaults()
    })
    .await
}

/// Saves the model and reasoning effort of one-click diagram repair.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_diagram_repair_defaults(
    launched: State<'_, LaunchedWorkbench>,
    defaults: InlineChatDefaults,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_diagram_repair_defaults(defaults)
    })
    .await
}
