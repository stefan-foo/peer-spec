//! Startup commands: what the interface can do while the workbench is refused (the typed refusal
//! screens) and when it asks to quit. The refusal itself reaches the interface as the failure of
//! `app_info`; the reasons come from the core's typed [`peer_spec_core::StoreRefusal`].

use peer_spec_core::{WorkbenchError, WorkbenchFailure};
use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime};

use super::failure;
use crate::design_capture::Looks;
use crate::state::LaunchedWorkbench;

/// A Start fresh that archived the earlier data directory and opened a new one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct FreshStarted {
    /// Where the earlier data directory was archived, beside the new one. Nothing was deleted.
    pub archived_directory: String,
}

/// Opens the workbench again after a refusal the user can resolve, for example after quitting the
/// process that held the data directory. Fails with the core's new refusal when it still applies.
#[tauri::command(rename_all = "snake_case")]
pub async fn retry_open(app: AppHandle) -> Result<(), WorkbenchFailure> {
    tauri::async_runtime::spawn_blocking(move || {
        let launched = app.state::<LaunchedWorkbench>();
        launched.retry_open()?;
        launched.discover_provider();
        app.state::<Looks>().start(&app);
        app.state::<crate::design_capture::AppViews>().start(&app);
        Ok(())
    })
    .await
    .map_err(|error| failure(WorkbenchError::Unavailable(error.to_string())))?
}

/// Start fresh for a data directory from an earlier development version: the core archives it
/// beside itself and opens a new one (REQ-051.5). The interface asks the user to confirm first; the
/// host refuses the call unless this launch was refused for exactly that reason.
#[tauri::command(rename_all = "snake_case")]
pub async fn start_fresh(app: AppHandle) -> Result<FreshStarted, WorkbenchFailure> {
    tauri::async_runtime::spawn_blocking(move || {
        let launched = app.state::<LaunchedWorkbench>();
        let archived = launched.start_fresh();
        if archived.is_ok() {
            launched.discover_provider();
            app.state::<Looks>().start(&app);
            app.state::<crate::design_capture::AppViews>().start(&app);
        }
        archived
            .and_then(|archived| {
                archived.into_os_string().into_string().map_err(|_| {
                    failure(WorkbenchError::InvalidInput(
                        "The archive path is not valid Unicode.".into(),
                    ))
                })
            })
            .map(|archived_directory| FreshStarted { archived_directory })
    })
    .await
    .map_err(|error| failure(WorkbenchError::Unavailable(error.to_string())))?
}

/// Quits the application, for the refusal screens' Quit action (the window has no other way to
/// close on every OS).
#[tauri::command(rename_all = "snake_case")]
pub fn quit_application<R: Runtime>(app: AppHandle<R>) {
    app.exit(0);
}
