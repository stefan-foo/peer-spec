//! Update commands (SPEC-013 design §4): the update status, Check now, downloading, Later, the
//! automatic-check switch and installing. The host's [`Updates`] owns the updater; installing
//! runs after the interface's quit flow and releases the data directory as `release_and_quit`
//! does before the installer starts.

use peer_spec_core::{WorkbenchError, WorkbenchFailure};
use tauri::{AppHandle, Manager, Runtime, State};

use super::failure;
use crate::state::LaunchedWorkbench;
use crate::updates::{UpdateStatus, Updates};

/// The update status, reading the automatic-check switch again.
#[tauri::command(rename_all = "snake_case")]
pub async fn update_status<R: Runtime>(
    app: AppHandle<R>,
    updates: State<'_, Updates>,
) -> Result<UpdateStatus, WorkbenchFailure> {
    Ok(updates.status(&app))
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

/// Saves whether Peer Spec checks for updates by itself (D8).
#[tauri::command(rename_all = "snake_case")]
pub async fn set_automatic_update_checks<R: Runtime>(
    app: AppHandle<R>,
    updates: State<'_, Updates>,
    automatic: bool,
) -> Result<UpdateStatus, WorkbenchFailure> {
    updates.set_automatic_checks(&app, automatic)
}

/// Installs the verified update after the quit flow (REQ-075.1, REQ-263): releases the data
/// directory, starts the installer and exits. Settles only on failure. When the release fails,
/// the update stays ready and storage stays open; when the installer cannot start after the
/// release, the update is marked failed and the interface offers only to quit.
#[tauri::command(rename_all = "snake_case")]
pub async fn install_update<R: Runtime>(app: AppHandle<R>) -> Result<(), WorkbenchFailure> {
    let updates = app.state::<Updates>();
    let (update, bytes) = updates
        .begin_install(&app)
        .map_err(|message| failure(WorkbenchError::InvalidInput(message)))?;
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
    match install(&app, &update, &bytes) {
        Ok(()) => Ok(()),
        Err(message) => {
            crate::log::warning(
                "desktop.updates",
                format_args!("the update installer did not start: {message}"),
            );
            updates.end_install(&app, update, bytes, Some(message.clone()));
            Err(failure(WorkbenchError::Unavailable(format!(
                "The update installer could not start: {message}"
            ))))
        }
    }
}

/// Starts the platform's install of the released application and exits it.
#[cfg(target_os = "windows")]
fn install<R: Runtime>(
    app: &AppHandle<R>,
    update: &tauri_plugin_updater::Update,
    bytes: &[u8],
) -> Result<(), String> {
    crate::updates::start_installer(update, bytes).map_err(|error| error.to_string())?;
    app.exit(0);
    Ok(())
}

/// Replaces the application bundle (the plugin verifies the bytes again) and restarts.
/// Not validated (D12).
#[cfg(target_os = "macos")]
fn install<R: Runtime>(
    app: &AppHandle<R>,
    update: &tauri_plugin_updater::Update,
    bytes: &[u8],
) -> Result<(), String> {
    update.install(bytes).map_err(|error| error.to_string())?;
    app.restart();
}

/// Linux packages are not installed by Peer Spec (D12): `open_update_download` applies instead.
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn install<R: Runtime>(
    _app: &AppHandle<R>,
    _update: &tauri_plugin_updater::Update,
    _bytes: &[u8],
) -> Result<(), String> {
    Err("Peer Spec cannot install packages on this system; download the update instead.".into())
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
