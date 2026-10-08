//! The specification the calling window last showed, so a reopened window starts where it was
//! (REQ-076.2). A presentation preference of the window kept by the host
//! ([`crate::window_selection`]); the interface decides whether the specification can still be
//! shown. The window is the caller's, never named by the interface.

use peer_spec_core::{WorkbenchError, WorkbenchFailure};
use tauri::State;

use super::failure;
use crate::state::LaunchedWorkbench;
use crate::window_selection;

/// The specification id the calling window last showed, or `None` when it showed Home or nothing
/// is saved.
#[tauri::command(rename_all = "snake_case")]
pub fn last_selected_specification(
    launched: State<'_, LaunchedWorkbench>,
    window: tauri::Window,
) -> Option<String> {
    let data_directory = launched.opened_data_directory()?;
    window_selection::load(&data_directory, window.label())
}

/// Remembers the specification the calling window shows now, or Home when `specification_id` is
/// `None`. Does nothing while the workbench is refused: no state is written to a directory the
/// core did not open.
#[tauri::command(rename_all = "snake_case")]
pub fn save_last_selected_specification(
    launched: State<'_, LaunchedWorkbench>,
    window: tauri::Window,
    specification_id: Option<String>,
) -> Result<(), WorkbenchFailure> {
    if specification_id
        .as_deref()
        .is_some_and(|id| id.is_empty() || id.len() > window_selection::MAX_ID_LENGTH)
    {
        return Err(failure(WorkbenchError::InvalidInput(format!(
            "A specification id is not empty and at most {} bytes.",
            window_selection::MAX_ID_LENGTH
        ))));
    }
    let Some(data_directory) = launched.opened_data_directory() else {
        return Ok(());
    };
    // Cosmetic like the window geometry: a failed write loses a convenience, never the session.
    if let Err(error) =
        window_selection::save(&data_directory, window.label(), specification_id.as_deref())
    {
        crate::log::warning(
            "desktop.window",
            format_args!("could not save the window's specification: {error}"),
        );
    }
    Ok(())
}
