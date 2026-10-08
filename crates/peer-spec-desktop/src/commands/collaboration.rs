//! Thin optional-capability commands. The core owns persistence, generation fencing and teardown.
use super::{submit, workbench};
use crate::state::LaunchedWorkbench;
use peer_spec_core::collaboration::lifecycle::CollaborationState;
use peer_spec_core::{Lane, WorkbenchFailure};
use tauri::State;

#[tauri::command(rename_all = "snake_case")]
pub async fn collaboration_state(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<CollaborationState, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| workbench.collaboration_state()).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_collaboration_enabled(
    launched: State<'_, LaunchedWorkbench>,
    enabled: bool,
) -> Result<CollaborationState, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Control, move |_| {
        workbench.set_collaboration_enabled(enabled)
    })
    .await
}
