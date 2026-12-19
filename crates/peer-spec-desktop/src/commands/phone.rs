//! Desktop-only controls for the owner's Android connection.
use crate::state::LaunchedWorkbench;
use peer_spec_core::collaboration::identity::KeyPin;
use peer_spec_core::phone_access::{PhoneAccess, PhoneAccessStatus};
use peer_spec_core::{WorkbenchError, WorkbenchFailure};
use std::net::Ipv4Addr;
use tauri::{AppHandle, Manager, Runtime};

/// Device admission and shutdown can wait for storage or for an in-flight phone request.
async fn on_host<R: Runtime, T: Send + 'static>(
    app: AppHandle<R>,
    action: impl FnOnce(&LaunchedWorkbench) -> Result<T, WorkbenchFailure> + Send + 'static,
) -> Result<T, WorkbenchFailure> {
    tauri::async_runtime::spawn_blocking(move || action(&app.state::<LaunchedWorkbench>()))
        .await
        .map_err(|error| super::failure(WorkbenchError::Unavailable(error.to_string())))?
}

#[tauri::command(rename_all = "snake_case")]
pub async fn phone_status<R: Runtime>(
    app: AppHandle<R>,
) -> Result<PhoneAccessStatus, WorkbenchFailure> {
    on_host(app, LaunchedWorkbench::phone_status).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn start_phone_access<R: Runtime>(
    app: AppHandle<R>,
    address: Option<Ipv4Addr>,
    phone_address: Option<Ipv4Addr>,
    remember: Option<bool>,
) -> Result<(), WorkbenchFailure> {
    on_host(app, move |host| {
        let address = match address {
            Some(address) => address,
            None => PhoneAccess::suggested_address(phone_address).map_err(super::failure)?,
        };
        host.start_phone_access(address, phone_address, remember.unwrap_or(false))
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn stop_phone_access<R: Runtime>(app: AppHandle<R>) -> Result<(), WorkbenchFailure> {
    on_host(app, |host| host.stop_phone_access()).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn open_phone_pairing<R: Runtime>(app: AppHandle<R>) -> Result<(), WorkbenchFailure> {
    on_host(app, |host| {
        host.phone_access
            .open_discovery_pairing()
            .map(|_| ())
            .map_err(super::failure)
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn invite_phone<R: Runtime>(app: AppHandle<R>) -> Result<String, WorkbenchFailure> {
    on_host(app, |host| {
        host.phone_access
            .create_invite()
            .map(|invite| invite.uri)
            .map_err(super::failure)
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn approve_phone<R: Runtime>(
    app: AppHandle<R>,
    pin: KeyPin,
    attempt_id: Option<String>,
) -> Result<(), WorkbenchFailure> {
    on_host(app, move |host| {
        host.phone_access
            .approve_with_attempt(pin, attempt_id.as_deref())
            .map(|_| ())
            .map_err(super::failure)
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn decline_phone<R: Runtime>(
    app: AppHandle<R>,
    pin: KeyPin,
    attempt_id: Option<String>,
) -> Result<(), WorkbenchFailure> {
    on_host(app, move |host| {
        host.phone_access
            .decline_with_attempt(pin, attempt_id.as_deref())
            .map(|_| ())
            .map_err(super::failure)
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn revoke_phone<R: Runtime>(
    app: AppHandle<R>,
    pin: KeyPin,
) -> Result<(), WorkbenchFailure> {
    on_host(app, move |host| {
        host.phone_access
            .revoke(host.workbench()?.as_ref(), pin)
            .map(|_| ())
            .map_err(super::failure)
    })
    .await
}
