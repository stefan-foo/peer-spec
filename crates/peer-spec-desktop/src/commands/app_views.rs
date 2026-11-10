//! Permission decisions for optional pictures of the Peer Spec window. Capture itself is native
//! host work; the interface can list and answer requests but cannot submit arbitrary image bytes.

use peer_spec_core::{AppViewDecision, Lane, PendingAppView, WorkbenchFailure};
use tauri::State;

use super::{submit, workbench};
use crate::state::LaunchedWorkbench;

/// Reads the live approvals for presentation without starting any capture.
#[tauri::command(rename_all = "snake_case")]
pub async fn pending_app_views(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<Vec<PendingAppView>, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(
        Lane::Interactive,
        move |_| Ok(workbench.pending_app_views()),
    )
    .await
}

/// Decides the exact named request; core refusal is returned if it is no longer live.
#[tauri::command(rename_all = "snake_case")]
pub async fn answer_app_view_permission(
    launched: State<'_, LaunchedWorkbench>,
    request_id: String,
    decision: AppViewDecision,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Control, move |_| {
        workbench.answer_app_view_permission(&request_id, decision)
    })
    .await
}
