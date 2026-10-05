//! A project's specification locations (discovery roots): folder completion while typing and the
//! save, which the core validates and follows with a discovery scan.

use peer_spec_core::{CatalogSnapshot, Lane, WorkbenchFailure};
use tauri::State;

use super::{run_operation, submit, workbench};
use crate::state::LaunchedWorkbench;

/// The project-relative folders that complete `prefix` (separated by `/`, each ending in `/`).
/// Reads folders only: it saves no location and starts no scan.
#[tauri::command(rename_all = "snake_case")]
pub async fn complete_project_location(
    launched: State<'_, LaunchedWorkbench>,
    project_id: String,
    prefix: String,
) -> Result<Vec<String>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::External, move |cancellation| {
        workbench.complete_project_location(&project_id, &prefix, &cancellation)
    })
    .await
}

/// Saves `roots` as the project's specification locations and rediscovers its specifications.
/// Long and cancellable under `operation_id`; after a cancelled scan the saved locations remain,
/// so the interface rereads the catalog after any outcome.
#[tauri::command(rename_all = "snake_case")]
pub async fn set_project_roots(
    launched: State<'_, LaunchedWorkbench>,
    operation_id: String,
    project_id: String,
    roots: Vec<String>,
) -> Result<CatalogSnapshot, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    let job_workbench = workbench.clone();
    run_operation(
        &workbench,
        Lane::External,
        operation_id,
        move |cancellation| {
            job_workbench.set_project_roots_with_cancellation(&project_id, roots, &cancellation)
        },
    )
    .await
}
