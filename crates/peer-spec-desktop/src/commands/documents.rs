//! Specification documents: the inventory of a specification and a rendered document. The core
//! verifies and renders the saved bytes; images are referenced by revision and served by the asset
//! protocol (`crate::content`), not returned here.

use peer_spec_core::{DocumentEntry, DocumentSnapshot, Lane, WorkbenchFailure};
use tauri::State;

use super::{submit, workbench};
use crate::state::LaunchedWorkbench;

/// The files of a specification's bounded inventory, in the core's order.
#[tauri::command(rename_all = "snake_case")]
pub async fn list_documents(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
) -> Result<Vec<DocumentEntry>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |cancellation| {
        workbench.list_documents_with_cancellation(&specification_id, &cancellation)
    })
    .await
}

/// The saved document at `relative_path`, rendered: its source, markup for the renderer, revision,
/// outline and source map. Rendering stores nothing and starts no other work.
#[tauri::command(rename_all = "snake_case")]
pub async fn read_document(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    relative_path: String,
) -> Result<DocumentSnapshot, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |cancellation| {
        workbench.read_document_with_cancellation(&specification_id, &relative_path, &cancellation)
    })
    .await
}
