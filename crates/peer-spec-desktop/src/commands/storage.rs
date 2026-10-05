//! Storage usage and explicit cleanup of the data directory. The core measures and removes; the
//! host only runs the long, cancellable operations the interface names.

use peer_spec_core::storage_maintenance::{StorageCleanupResult, StorageUsage};
use peer_spec_core::{Lane, WorkbenchFailure};
use tauri::State;

use super::{run_operation, workbench};
use crate::state::LaunchedWorkbench;

/// Measures the data directory only. Long and cancellable under `operation_id`.
#[tauri::command(rename_all = "snake_case")]
pub async fn storage_usage(
    launched: State<'_, LaunchedWorkbench>,
    operation_id: String,
) -> Result<StorageUsage, WorkbenchFailure> {
    run_operation(
        workbench(&launched)?,
        Lane::External,
        operation_id,
        move |workbench, cancellation| workbench.storage_usage(&cancellation),
    )
    .await
}

/// Removes disposable files after the interface's confirmation; saved history is kept. Long and
/// cancellable under `operation_id`; what was removed before a cancellation stays removed.
#[tauri::command(rename_all = "snake_case")]
pub async fn clear_temporary_storage(
    launched: State<'_, LaunchedWorkbench>,
    operation_id: String,
) -> Result<StorageCleanupResult, WorkbenchFailure> {
    run_operation(
        workbench(&launched)?,
        Lane::External,
        operation_id,
        move |workbench, cancellation| workbench.clear_temporary_storage(&cancellation),
    )
    .await
}
