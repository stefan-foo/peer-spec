//! Catalog presentation: the project tree as the core orders, searches and projects it
//! (`peer_spec_core::catalog_view`).

use peer_spec_core::{CatalogPresentation, CatalogSort, CatalogVisibility, Lane, WorkbenchFailure};
use tauri::State;

use super::{submit, workbench};
use crate::state::LaunchedWorkbench;

/// The catalog ordered by `sort`, searched by `query` (blank for none) and projected by
/// `visibility`, with the archive of unavailable specifications beside it. Reads cached catalog
/// state only; it starts no scan.
#[tauri::command(rename_all = "snake_case")]
pub async fn catalog_view(
    launched: State<'_, LaunchedWorkbench>,
    sort: CatalogSort,
    query: String,
    visibility: CatalogVisibility,
) -> Result<CatalogPresentation, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.catalog_view(&sort, &query, visibility)
    })
    .await
}

/// The complete manual order to save after dragging `project_id` to the insertion gap
/// `destination` (0 to the number of opened projects, counted in the displayed order). The core
/// keeps the saved places of closed projects; the interface saves the result in the presentation
/// preferences.
#[tauri::command(rename_all = "snake_case")]
pub async fn moved_manual_order(
    launched: State<'_, LaunchedWorkbench>,
    sort: CatalogSort,
    project_id: String,
    destination: usize,
) -> Result<Vec<String>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.moved_manual_order(&sort, &project_id, destination)
    })
    .await
}
