//! Design views (SPEC-024 design §4, §6): the interface registers a view before its design frame
//! loads, ends it when the frame closes, and hands every envelope the frame posts to
//! [`check_design_message`] after checking that it came from that frame's window. Views belong to
//! the calling window; no command takes a window identity from the interface.

use peer_spec_core::design_protocol::DesignMessage;
use peer_spec_core::{DesignView, DesignViewAccounting, DesignViewRequest, Lane, WorkbenchFailure};
use tauri::State;

use super::{submit, workbench};
use crate::content::DESIGN_SCHEME;
use crate::state::LaunchedWorkbench;

/// Registers a view of a design for the calling window's frames and returns the URL to load.
/// The core reads the design once to check its revision; nothing is written.
#[tauri::command(rename_all = "snake_case")]
pub async fn register_design_view(
    launched: State<'_, LaunchedWorkbench>,
    window: tauri::Window,
    request: DesignViewRequest,
) -> Result<DesignView, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    let window = window.label().to_owned();
    let origin = crate::content::origin_of(DESIGN_SCHEME);
    submit(Lane::Interactive, move |cancellation| {
        workbench.register_design_view(&window, &origin, request, &cancellation)
    })
    .await
}

/// Ends the calling window's view `view_id` when its frame closes; ending it again changes
/// nothing.
#[tauri::command(rename_all = "snake_case")]
pub fn end_design_view(
    launched: State<'_, LaunchedWorkbench>,
    window: tauri::Window,
    view_id: String,
) -> Result<(), WorkbenchFailure> {
    workbench(&launched)?.end_design_view(window.label(), &view_id);
    Ok(())
}

/// What the calling window's view `view_id` blocked and loaded so far, for the design bar's
/// blocked-requests control (REQ-173.5). Reads the view's in-memory lists only.
#[tauri::command(rename_all = "snake_case")]
pub fn design_view_accounting(
    launched: State<'_, LaunchedWorkbench>,
    window: tauri::Window,
    view_id: String,
) -> Result<DesignViewAccounting, WorkbenchFailure> {
    workbench(&launched)?
        .design_view_accounting(window.label(), &view_id)
        .map_err(super::failure)
}

/// The core's verdict on an envelope the frame of view `view_id` posted. `tool_active` is the
/// interface's own tool state, never the frame's. Touches no files.
#[tauri::command(rename_all = "snake_case")]
pub fn check_design_message(
    launched: State<'_, LaunchedWorkbench>,
    window: tauri::Window,
    view_id: String,
    message: serde_json::Value,
    tool_active: bool,
) -> Result<DesignMessage, WorkbenchFailure> {
    workbench(&launched)?
        .check_design_message(window.label(), &view_id, &message, tool_active)
        .map_err(super::failure)
}
