//! Version history and local history (SPEC-024 design §26): listing a document's kept versions,
//! restoring one, and clearing the device's local history. The core owns every rule; a version
//! is shown through `register_design_view` with a `HistoryVersion` source.

use peer_spec_core::{
    HistoryScope, HistorySide, Lane, OwnChangeReceipt, VersionHistory, WorkbenchFailure,
};
use tauri::State;

use super::{submit, workbench};
use crate::state::LaunchedWorkbench;

/// The kept versions of a document of this device, newest first. Reads only.
#[tauri::command(rename_all = "snake_case")]
pub async fn version_history(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    relative_path: String,
) -> Result<VersionHistory, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.version_history(&specification_id, &relative_path)
    })
    .await
}

/// Writes one side of a kept version as a new own change; the file must still be at
/// `expected_revision`. The core refuses on a guest's replica and for a version no longer stored.
#[tauri::command(rename_all = "snake_case")]
pub async fn restore_version(
    launched: State<'_, LaunchedWorkbench>,
    specification_id: String,
    relative_path: String,
    entry_id: i64,
    side: HistorySide,
    expected_revision: String,
) -> Result<OwnChangeReceipt, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.restore_version(
            &specification_id,
            &relative_path,
            entry_id,
            side,
            &expected_revision,
        )
    })
    .await
}

/// Deletes the local history entries of `scope` after the interface's confirmation and returns
/// the number of bytes of stored copies that nothing else uses any more.
#[tauri::command(rename_all = "snake_case")]
pub async fn clear_local_history(
    launched: State<'_, LaunchedWorkbench>,
    scope: HistoryScope,
) -> Result<u64, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.clear_local_history(&scope)
    })
    .await
}

/// The size in bytes of the stored copies only local history keeps (Settings → Storage).
#[tauri::command(rename_all = "snake_case")]
pub async fn local_history_size(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<u64, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.local_history_size()).await
}

/// Undoes the person's own change `entry_id` (the interface's undo stack, REQ-239.2): writes its
/// before side as a new own change. Refused when the file changed since or the entry is no longer
/// in history, and on a guest's replica.
#[tauri::command(rename_all = "snake_case")]
pub async fn undo_own_change(
    launched: State<'_, LaunchedWorkbench>,
    entry_id: i64,
) -> Result<OwnChangeReceipt, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| workbench.undo_own_change(entry_id)).await
}

/// Redoes the undone own change `entry_id`: writes its after side again as a new own change, with
/// the refusals of [`undo_own_change`].
#[tauri::command(rename_all = "snake_case")]
pub async fn redo_own_change(
    launched: State<'_, LaunchedWorkbench>,
    entry_id: i64,
) -> Result<OwnChangeReceipt, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| workbench.redo_own_change(entry_id)).await
}
