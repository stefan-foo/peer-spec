//! Specification documents: the inventory of a specification and a rendered document. The core
//! verifies and renders the saved bytes; images are referenced by revision and served by the asset
//! protocol (`crate::content`), not returned here.

use peer_spec_core::{DocumentEntry, DocumentInventory, DocumentSnapshot, Lane, WorkbenchFailure};
use serde::Serialize;
use tauri::State;

use super::{submit, workbench};
use crate::state::LaunchedWorkbench;

/// Replaces only the calling window's displayed documents. No caller-supplied window identity.
#[tauri::command(rename_all = "snake_case")]
pub fn set_open_documents(
    launched: State<'_, LaunchedWorkbench>,
    window: tauri::Window,
    documents: Vec<peer_spec_core::OpenDocument>,
) -> Result<(), WorkbenchFailure> {
    workbench(&launched)?
        .set_open_documents_for_view(window.label(), documents)
        .map_err(super::failure)
}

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

/// The files of a specification's bounded inventory, in the core's order, with a warning naming
/// each entry the inventory skipped (unreadable, not Unicode, or no specification path), so the
/// interface can show what is missing (REQ-048.6).
#[tauri::command(rename_all = "snake_case")]
pub async fn document_inventory(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
) -> Result<DocumentInventory, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |cancellation| {
        workbench.document_inventory_with_cancellation(&specification_id, &cancellation)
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

/// A specification image shown as a document of its own: the digest of its bytes, which names the
/// image in the asset protocol (`crate::content`) so that a changed file is refused, not served.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct ImageDocument {
    /// Lowercase hex SHA-256 of the saved bytes.
    pub revision: String,
}

/// Verifies the saved image at `relative_path` against the specification's inventory and reports
/// its revision. The bytes are read and dropped here; the content frame loads them from the asset
/// protocol, which checks the same revision again.
#[tauri::command(rename_all = "snake_case")]
pub async fn describe_image(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    relative_path: String,
) -> Result<ImageDocument, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |cancellation| {
        workbench
            .read_asset_with_cancellation(&specification_id, &relative_path, &cancellation)
            .map(|asset| ImageDocument {
                revision: asset.revision,
            })
    })
    .await
}
