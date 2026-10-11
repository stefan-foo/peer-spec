//! Settings of the agent's wording: the comment prompt templates (`prompts.json`) and the prompt
//! refiner's instructions and model (`prompt-refinement.json`). The core owns validation, the file
//! formats, the sample rendering and the skill discovery; these commands only forward its calls on
//! the lane the native app's FFI uses. Reading, saving and previewing start no provider process;
//! `discover_refinement_skills` starts the provider's metadata discovery only, as a cancellable
//! operation under an interface-chosen identifier (`cancel_operation`).

use peer_spec_core::agent::prompts::{AgentPromptSettings, AgentPromptTemplates};
use peer_spec_core::agent::refinement::PromptRefinementSettings;
use peer_spec_core::agent::skills::SkillCatalog;
use peer_spec_core::conversations::DiscussionOwner;
use peer_spec_core::{Lane, WorkbenchFailure};
use tauri::State;

use super::{run_operation, submit, workbench};
use crate::state::LaunchedWorkbench;

/// The saved comment prompt templates, the built-in defaults and the configuration file's path.
/// Only an absent file selects the defaults; a damaged one is an error. Works without a provider.
#[tauri::command(rename_all = "snake_case")]
pub async fn agent_prompt_settings(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<AgentPromptSettings, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.agent_prompt_settings()
    })
    .await
}

/// Validates all three templates, then atomically replaces the saved ones.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_agent_prompt_templates(
    launched: State<'_, LaunchedWorkbench>,
    templates: AgentPromptTemplates,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_agent_prompt_templates(templates)
    })
    .await
}

/// Validates `template` and renders it with `comment` and example paths, as a submitted comment
/// would be; reads and changes no project or provider state.
#[tauri::command(rename_all = "snake_case")]
pub async fn preview_agent_prompt(
    launched: State<'_, LaunchedWorkbench>,
    template: String,
    comment: String,
) -> Result<String, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.preview_agent_prompt(template, comment)
    })
    .await
}

/// The saved refiner instructions and model (`null` until a model is chosen). Reads local
/// settings only; only an absent file selects the defaults.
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

/// Validates and atomically replaces the instructions and model together; refinements already
/// running keep the settings they captured.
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

/// The skills the refiner's instructions can mention: the personal ones, plus the project's of
/// the discussion `owner` when given. Starts the provider's metadata discovery only, never a
/// model turn. Cancellable under `operation_id`.
#[tauri::command(rename_all = "snake_case")]
pub async fn discover_refinement_skills(
    launched: State<'_, LaunchedWorkbench>,
    operation_id: String,
    owner: Option<DiscussionOwner>,
) -> Result<SkillCatalog, WorkbenchFailure> {
    run_operation(
        workbench(&launched)?,
        Lane::External,
        operation_id,
        move |workbench, cancellation| {
            workbench.discover_refinement_skills(owner.as_ref(), &cancellation)
        },
    )
    .await
}
