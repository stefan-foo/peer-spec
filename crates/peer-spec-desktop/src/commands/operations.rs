//! Cancellation of long operations the interface started under its own identifiers.

use peer_spec_core::{OperationId, WorkbenchFailure};
use tauri::State;

use super::{failure, workbench};
use crate::state::LaunchedWorkbench;

/// Cancels the long operation named `operation_id`. Always admitted (control lane); succeeds
/// without effect for an unknown or finished identifier. The cancelled command settles through its
/// own call, with the `cancelled` code.
#[tauri::command(rename_all = "snake_case")]
pub async fn cancel_operation(
    launched: State<'_, LaunchedWorkbench>,
    operation_id: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    let operation = OperationId::new(operation_id).map_err(failure)?;
    workbench.cancel_operation(operation).await.map_err(failure)
}
