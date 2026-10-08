//! Specification creation, repair of a moved folder, and per-project sidebar visibility. The core
//! plans and validates every destination, identity and path; these commands only forward.

use peer_spec_core::repository::ProjectSpecificationSelection;
use peer_spec_core::{CreationPlan, Lane, SpecificationRow, WorkbenchFailure};
use tauri::State;

use super::{submit, workbench};
use crate::state::LaunchedWorkbench;

/// Creates the reviewed manifest and atomically registers its specification and discussion move.
#[tauri::command(rename_all = "snake_case")]
pub async fn create_specification_from_proposal(
    launched: State<'_, LaunchedWorkbench>,
    proposal_id: String,
    folder: String,
    plan_id: String,
) -> Result<SpecificationRow, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |cancellation| {
        cancellation.check()?;
        workbench.create_specification_from_proposal(&proposal_id, &folder, &plan_id)
    })
    .await
}

/// Retained first source history for a proposed specification, or explicit absence.
#[tauri::command(rename_all = "snake_case")]
pub async fn specification_origin(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
) -> Result<Option<peer_spec_core::SpecificationOrigin>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.specification_origin(&specification_id)
    })
    .await
}

/// Plans a new specification folder `folder` under the project's location `root`: the exact
/// destination and the parent folders to create. Writes nothing; `create_specification` needs the
/// returned plan.
#[tauri::command(rename_all = "snake_case")]
pub async fn preview_creation(
    launched: State<'_, LaunchedWorkbench>,
    project_id: String,
    root: String,
    folder: String,
) -> Result<CreationPlan, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |cancellation| {
        cancellation.check()?;
        workbench.preview_creation(&project_id, &root, &folder)
    })
    .await
}

/// Creates the specification that the earlier preview `plan_id` described. Creation is canonical
/// once started, so cancellation is checked only before it begins.
#[tauri::command(rename_all = "snake_case")]
pub async fn create_specification(
    launched: State<'_, LaunchedWorkbench>,
    project_id: String,
    root: String,
    title: String,
    folder: String,
    plan_id: String,
) -> Result<SpecificationRow, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |cancellation| {
        cancellation.check()?;
        workbench.create_specification(&project_id, &root, &title, &folder, &plan_id)
    })
    .await
}

/// Points a specification at the folder `path` (absolute); the core accepts it only when the
/// folder keeps the registered filesystem identity.
#[tauri::command(rename_all = "snake_case")]
pub async fn repair_specification(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    path: String,
) -> Result<SpecificationRow, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.repair_specification(&specification_id, &path)
    })
    .await
}

/// The explicit sidebar subsets saved per project; a project without a record shows everything.
#[tauri::command(rename_all = "snake_case")]
pub async fn project_specification_selections(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<Vec<ProjectSpecificationSelection>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.project_specification_selections()
    })
    .await
}

/// Saves the project's visible specifications by relative path; `null` shows all of them again
/// and an empty list hides all. Hidden specifications keep their source, drafts and history.
#[tauri::command(rename_all = "snake_case")]
pub async fn save_project_specification_selection(
    launched: State<'_, LaunchedWorkbench>,
    project_id: String,
    relative_paths: Option<Vec<String>>,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_project_specification_selection(&project_id, relative_paths)
    })
    .await
}
