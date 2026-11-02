//! Update commands (SPEC-013 design §4): the update status, Check now, downloading, Later, the
//! automatic-check switch and installing. The host's [`Updates`] owns the updater; installing
//! runs after the interface's quit flow and releases the data directory as `release_and_quit`
//! does before the installer starts.

use peer_spec_core::preferences::UpdateChecksPreference;
use peer_spec_core::{Lane, WorkbenchError, WorkbenchFailure};
use serde::Serialize;
use tauri::{AppHandle, Manager, Runtime, State};

use super::{failure, submit, workbench};
use crate::state::LaunchedWorkbench;
use crate::updates::{UpdateStatus, Updates};

/// The update status, reading the automatic-check switch again.
#[tauri::command(rename_all = "snake_case")]
pub async fn update_status<R: Runtime>(
    app: AppHandle<R>,
    updates: State<'_, Updates>,
) -> Result<UpdateStatus, WorkbenchFailure> {
    Ok(updates.status(&app).await)
}

/// Check now (REQ-262.2): checks the feed once, whatever the switch says, and resolves with the
/// result. Makes no request in a build that cannot update.
#[tauri::command(rename_all = "snake_case")]
pub async fn check_for_updates<R: Runtime>(
    app: AppHandle<R>,
    updates: State<'_, Updates>,
) -> Result<UpdateStatus, WorkbenchFailure> {
    Ok(updates.check(&app).await)
}

/// Downloads and verifies the update the last check found; progress arrives as `update-status`
/// events. Resolves once it is ready or failed.
#[tauri::command(rename_all = "snake_case")]
pub async fn download_update<R: Runtime>(
    app: AppHandle<R>,
    updates: State<'_, Updates>,
) -> Result<UpdateStatus, WorkbenchFailure> {
    updates
        .download(&app)
        .await
        .map_err(|message| failure(WorkbenchError::InvalidInput(message)))
}

/// Later (D11): hides the title-bar notice of this version until the next launch.
#[tauri::command(rename_all = "snake_case")]
pub async fn postpone_update<R: Runtime>(
    app: AppHandle<R>,
    updates: State<'_, Updates>,
) -> Result<UpdateStatus, WorkbenchFailure> {
    Ok(updates.postpone(&app))
}

/// Saves whether Peer Spec checks for updates by itself (D8) on the mutation lane, then
/// announces the saved value.
#[tauri::command(rename_all = "snake_case")]
pub async fn set_automatic_update_checks<R: Runtime>(
    app: AppHandle<R>,
    launched: State<'_, LaunchedWorkbench>,
    updates: State<'_, Updates>,
    automatic: bool,
) -> Result<UpdateStatus, WorkbenchFailure> {
    let workbench = workbench(&launched)?;
    submit(Lane::Mutation, move |_| {
        workbench.save_update_checks(UpdateChecksPreference { automatic })
    })
    .await?;
    Ok(updates.remember_automatic_checks(&app, Some(automatic)))
}

/// Whether the installer of a released application started.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InstallOutcome {
    /// The installer runs and the application exits.
    Started,
    /// The data directory is released but the installer did not start: the application can
    /// only quit.
    NotStarted { message: String },
}

/// Installs the verified update after the quit flow (REQ-075.1, REQ-263): prepares the
/// installer, releases the data directory, starts the installer and exits. An error means the
/// installer could not be prepared or the release failed: the update stays ready and storage
/// stays open. [`InstallOutcome::NotStarted`] means storage is released and the update is marked
/// failed.
#[tauri::command(rename_all = "snake_case")]
pub async fn install_update<R: Runtime>(
    app: AppHandle<R>,
) -> Result<InstallOutcome, WorkbenchFailure> {
    let updates = app.state::<Updates>();
    let (update, bytes) = updates
        .begin_install(&app)
        .map_err(|message| failure(WorkbenchError::InvalidInput(message)))?;
    let prepared = match crate::updates::prepare_install(&update, &bytes) {
        Ok(prepared) => prepared,
        Err(message) => {
            updates.end_install(&app, update, bytes, None);
            return Err(failure(WorkbenchError::Unavailable(format!(
                "The update could not be prepared: {message}"
            ))));
        }
    };
    let releasing = app.clone();
    // The core's close joins workers within its own bound; it blocks, so it runs off the
    // runtime's threads.
    let released = tauri::async_runtime::spawn_blocking(move || {
        releasing.state::<LaunchedWorkbench>().release()
    })
    .await
    .map_err(|error| failure(WorkbenchError::Unavailable(error.to_string())))
    .and_then(|released| released);
    if let Err(error) = released {
        updates.end_install(&app, update, bytes, None);
        return Err(error);
    }
    match crate::updates::start_install(&app, prepared) {
        Ok(()) => Ok(InstallOutcome::Started),
        Err(message) => {
            crate::log::warning(
                "desktop.updates",
                format_args!("the update installer did not start: {message}"),
            );
            updates.end_install(&app, update, bytes, Some(message.clone()));
            Ok(InstallOutcome::NotStarted { message })
        }
    }
}

/// Opens the announced update's download link in the browser (Linux, D12). The link comes from
/// the pinned feed and passes the core's link check like any other followed link.
#[tauri::command(rename_all = "snake_case")]
pub async fn open_update_download(updates: State<'_, Updates>) -> Result<(), WorkbenchFailure> {
    let url = updates.download_url().ok_or_else(|| {
        failure(WorkbenchError::InvalidInput(
            "No update is available to download.".into(),
        ))
    })?;
    super::references::open_external_link(url).await
}
