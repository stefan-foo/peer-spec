//! Application-level commands: what the interface shows about the running application.

use peer_spec_core::WorkbenchFailure;
use serde::Serialize;
use tauri::State;

use crate::INTERFACE_NAME;
use crate::state::LaunchedWorkbench;
use crate::web_engine::{self, WebEngineInfo};

/// What the interface shows about the running application.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct AppInfo {
    /// The application version from the package manifest.
    pub version: String,
    /// [`INTERFACE_NAME`], as recorded in the data-directory holder.
    pub interface: String,
    /// The web engine and its pinned version, for About and diagnostics (D31).
    pub web_engine: WebEngineInfo,
    /// The data directory the open workbench uses, shown in Settings.
    pub data_directory: String,
}

/// Returns the application version and interface name once the workbench is open, or the
/// failure that refused the workbench at launch.
#[tauri::command(rename_all = "snake_case")]
pub async fn app_info(launched: State<'_, LaunchedWorkbench>) -> Result<AppInfo, WorkbenchFailure> {
    let workbench = launched.workbench()?;
    Ok(AppInfo {
        data_directory: workbench.data_directory().to_string_lossy().into_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        interface: INTERFACE_NAME.to_owned(),
        web_engine: web_engine::info(),
    })
}
