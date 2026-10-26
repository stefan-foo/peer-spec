//! Project registration and discovery: add, refresh, rename and remove (close) projects, and the
//! project's settings (trust, design system). The core owns discovery, lifecycle generations and
//! the pending-work checks.

use std::path::PathBuf;

use peer_spec_core::{
    AddProjectResult, CatalogSnapshot, DesignSystem, Lane, ProjectTrust, WorkbenchError,
    WorkbenchFailure,
};
use tauri::State;

use super::{failure, run_operation, submit, workbench};
use crate::external_launch::ShellAction;
use crate::state::LaunchedWorkbench;

/// Registers the folder at `path` (absolute) under `label` with the user's trust answer (D39)
/// and discovers its specifications. Long and cancellable under `operation_id`; a cancelled scan
/// may still have registered the project, so the interface rereads the catalog after any outcome.
#[tauri::command(rename_all = "snake_case")]
pub async fn add_project(
    launched: State<'_, LaunchedWorkbench>,
    operation_id: String,
    path: String,
    label: String,
    trust: ProjectTrust,
) -> Result<AddProjectResult, WorkbenchFailure> {
    run_operation(
        workbench(&launched)?,
        Lane::External,
        operation_id,
        move |workbench, cancellation| {
            workbench.add_project_with_cancellation(&path, &label, trust, &cancellation)
        },
    )
    .await
}

/// Trusts a project or withdraws trust (D39). The core then admits or refuses agents and
/// network Git for it; work already running continues.
#[tauri::command(rename_all = "snake_case")]
pub async fn set_project_trust(
    launched: State<'_, LaunchedWorkbench>,
    project_id: String,
    trust: ProjectTrust,
) -> Result<CatalogSnapshot, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.set_project_trust(&project_id, trust)
    })
    .await
}

/// "Use as design system" with a specification of the project that holds designs, or "Stop using
/// as design system" with `null` (SPEC-024 D56, D67). The new setting arrives with the catalog
/// (and a `CatalogChanged` notice); no file changes.
#[tauri::command(rename_all = "snake_case")]
pub async fn set_design_system(
    launched: State<'_, LaunchedWorkbench>,
    project_id: String,
    specification_id: Option<String>,
) -> Result<CatalogSnapshot, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |cancellation| {
        workbench.set_design_system(&project_id, specification_id.as_deref(), &cancellation)
    })
    .await
}

/// The project's design system (design §23): its specification, files' revisions, components
/// with their gallery fragments and tokens, or `null` when the project has none. Reads files only.
#[tauri::command(rename_all = "snake_case")]
pub async fn design_system(
    launched: State<'_, LaunchedWorkbench>,
    project_id: String,
) -> Result<Option<DesignSystem>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |cancellation| {
        workbench.design_system(&project_id, &cancellation)
    })
    .await
}

/// Rediscovers one project's specifications. Long and cancellable under `operation_id`.
#[tauri::command(rename_all = "snake_case")]
pub async fn refresh_project(
    launched: State<'_, LaunchedWorkbench>,
    operation_id: String,
    project_id: String,
) -> Result<CatalogSnapshot, WorkbenchFailure> {
    run_operation(
        workbench(&launched)?,
        Lane::External,
        operation_id,
        move |workbench, cancellation| {
            workbench.refresh_project_with_cancellation(&project_id, &cancellation)
        },
    )
    .await
}

/// Saves the displayed project label against the lifecycle generation the interface displayed.
#[tauri::command(rename_all = "snake_case")]
pub async fn rename_project(
    launched: State<'_, LaunchedWorkbench>,
    project_id: String,
    label: String,
    expected_generation: u64,
) -> Result<CatalogSnapshot, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.rename_project(&project_id, &label, expected_generation)
    })
    .await
}

/// Closes a project: cancels its scans and hides its rows after the core's pending-operation
/// checks. Source files and local history are kept; adding the folder again reopens it.
#[tauri::command(rename_all = "snake_case")]
pub async fn remove_project(
    launched: State<'_, LaunchedWorkbench>,
    project_id: String,
    expected_generation: u64,
) -> Result<CatalogSnapshot, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.remove_project(&project_id, expected_generation)
    })
    .await
}

/// Saves an explicit specification name; the source folder is not renamed. The name then stays
/// fixed across folder renames and restarts.
#[tauri::command(rename_all = "snake_case")]
pub async fn rename_specification(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    title: String,
) -> Result<CatalogSnapshot, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.rename_specification(&specification_id, &title)
    })
    .await
}

/// Shows an opened project's folder in the file manager. Only a project the core lists can be
/// revealed, so the interface cannot name another path; the folder is the one the core stored.
#[tauri::command(rename_all = "snake_case")]
pub async fn reveal_project(
    launched: State<'_, LaunchedWorkbench>,
    project_id: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    let path = submit(Lane::Interactive, move |_| {
        let catalog = workbench.list_catalog()?;
        catalog
            .projects
            .into_iter()
            .find(|project| project.id == project_id)
            .map(|project| PathBuf::from(project.path))
            .ok_or_else(|| WorkbenchError::Unavailable("The project is no longer opened.".into()))
    })
    .await?;
    let action = ShellAction::Reveal(path.clone());
    // The shell call can wait on the file manager, so it runs off the async runtime's threads.
    tauri::async_runtime::spawn_blocking(move || {
        action.perform().map_err(|error| {
            WorkbenchError::Unavailable(format!(
                "{} could not be shown in the file manager: {error}",
                path.display()
            ))
        })
    })
    .await
    .map_err(|error| {
        failure(WorkbenchError::Unavailable(format!(
            "The project folder could not be shown: {error}"
        )))
    })?
    .map_err(failure)
}
