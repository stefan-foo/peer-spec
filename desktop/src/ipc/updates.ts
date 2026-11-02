import { listen } from "@tauri-apps/api/event";

import type { InstallOutcome, UpdateStatus } from "../generated/bindings";
import { call, hasHost } from "./host";

/**
 * The updater's commands and event (SPEC-013, `crates/peer-spec-desktop/src/commands/updates.rs`).
 * The host owns the schedule, the download and the installer start; the interface asks and shows
 * the status the host reports. Every command answers the new status, and the host also emits it as
 * the `update-status` event after each change.
 */
const UPDATE_STATUS_EVENT = "update-status";

/** `update_status`: the current status. Changes nothing. */
export function updateStatus(): Promise<UpdateStatus> {
  return call("update_status");
}

/** `check_for_updates`: Check now; resolves after the check. */
export function checkForUpdates(): Promise<UpdateStatus> {
  return call("check_for_updates");
}

/** `download_update`: downloads and verifies the update in the status; resolves when it is ready or failed. */
export function downloadUpdate(): Promise<UpdateStatus> {
  return call("download_update");
}

/** `postpone_update`: Later; hides the title-bar button for that version until the next launch. */
export function postponeUpdate(): Promise<UpdateStatus> {
  return call("postpone_update");
}

/** `set_automatic_update_checks`: saves whether the host checks for updates by itself. */
export function setAutomaticUpdateChecks(automatic: boolean): Promise<UpdateStatus> {
  return call("set_automatic_update_checks", { automatic });
}

/**
 * `install_update`: prepares the installer, releases the data directory, starts the installer and
 * exits. Rejects when the installer could not be prepared or the release failed (the data directory
 * stays open); resolves `not_started` when the installer did not start after the release.
 */
export function installUpdate(): Promise<InstallOutcome> {
  return call("install_update");
}

/** `open_update_download`: opens the installer's link in the browser, where the app cannot install itself. */
export function openUpdateDownload(): Promise<null> {
  return call("open_update_download");
}

/**
 * Calls `handler` with the status after each change the host reports. Resolves to the function
 * that stops listening; outside the host (a plain browser during development) there are no
 * updates and it does nothing.
 */
export async function listenUpdateStatus(handler: (status: UpdateStatus) => void): Promise<() => void> {
  if (!hasHost()) {
    return () => undefined;
  }
  return listen<UpdateStatus>(UPDATE_STATUS_EVENT, (event) => {
    handler(event.payload);
  });
}
