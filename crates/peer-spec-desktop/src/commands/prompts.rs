//! Settings of the agent's wording: the instructions sent ahead of every message to the agent
//! (`prompts.json`, SPEC-035 D11) and the prompt refiner's model (`prompt-refinement.json`). The
//! core owns validation and the file formats; these commands only forward its calls on the
//! matching execution lane. Reading and saving start no provider process.

use peer_spec_core::agent::refinement::PromptRefinementSettings;
use peer_spec_core::{Lane, WorkbenchFailure};
use tauri::State;

use super::{submit, workbench};
use crate::state::LaunchedWorkbench;

/// The saved instructions; empty when none are saved. A damaged file is an error. Works without
/// a provider.
#[tauri::command(rename_all = "snake_case")]
pub async fn agent_instructions(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<String, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.agent_instructions()).await
}

/// Validates the instructions, then atomically replaces the saved ones. They apply from the next
/// message to the agent.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_agent_instructions(
    launched: State<'_, LaunchedWorkbench>,
    instructions: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_agent_instructions(instructions)
    })
    .await
}

/// The saved inherit/explicit model choice of the refiner. Reads local settings only; only an
/// absent file selects the defaults.
#[tauri::command(rename_all = "snake_case")]
pub async fn prompt_refinement_settings(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<PromptRefinementSettings, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.prompt_refinement_settings()
    })
    .await
}

/// Validates and atomically replaces the refiner's model; refinements already running keep the
/// settings they captured.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_prompt_refinement_settings(
    launched: State<'_, LaunchedWorkbench>,
    settings: PromptRefinementSettings,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_prompt_refinement_settings(settings)
    })
    .await
}
