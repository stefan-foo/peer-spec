//! Diagnostics export (SPEC-008 T5.6, REQ-058.6). The core builds, redacts and writes the bundle;
//! the host adds only the facts it alone knows (its version, web engine and renderer sandbox
//! state) and, on a click, shows the bundle in the file manager ([`ShellAction`]). Neither command starts an agent, a provider process or a network call.

use std::path::PathBuf;

use peer_spec_core::{
    DiagnosticsExport, HostDiagnosticFacts, Lane, WorkbenchError, WorkbenchFailure,
};
use tauri::State;

use super::{failure, submit, workbench};
use crate::external_launch::ShellAction;
use crate::state::LaunchedWorkbench;
use crate::{INTERFACE_NAME, web_engine};

/// Writes a diagnostics bundle under the data directory and returns where it is. It runs on the
/// interactive lane, not the external one, so it does not wait behind Git.
#[tauri::command(rename_all = "snake_case")]
pub async fn export_diagnostics(
    launched: State<'_, LaunchedWorkbench>,
) -> Result<DiagnosticsExport, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Interactive, move |_| {
        workbench.export_diagnostics(&HostDiagnosticFacts {
            application_version: env!("CARGO_PKG_VERSION").to_owned(),
            interface: INTERFACE_NAME.to_owned(),
            web_engine: web_engine::describe(),
            renderer_sandbox: web_engine::renderer_sandbox().to_owned(),
        })
    })
    .await
}

/// Shows a bundle [`export_diagnostics`] wrote in the platform file manager. The core refuses any
/// other path, so the interface cannot reveal an arbitrary file.
#[tauri::command(rename_all = "snake_case")]
pub async fn reveal_diagnostics_export(
    launched: State<'_, LaunchedWorkbench>,
    path: String,
) -> Result<(), WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    let bundle: PathBuf = submit(Lane::Interactive, move |_| {
        workbench.diagnostics_export_path(&path)
    })
    .await?;
    // The shell call can wait on the file manager, so it runs off the async runtime's threads.
    tauri::async_runtime::spawn_blocking(move || {
        ShellAction::Reveal(bundle.clone())
            .perform()
            .map_err(|error| {
                WorkbenchError::Unavailable(format!(
                    "{} could not be shown in the file manager: {error}",
                    bundle.display()
                ))
            })
    })
    .await
    .map_err(|error| {
        failure(WorkbenchError::Unavailable(format!(
            "The diagnostics bundle could not be shown: {error}"
        )))
    })?
    .map_err(failure)
}
