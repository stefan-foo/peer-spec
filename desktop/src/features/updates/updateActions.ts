import { requestQuitFlow } from "../../app/QuitFlowDialogs";
import type { UpdateState } from "../../generated/bindings";
import {
  checkForUpdates,
  downloadUpdate,
  openUpdateDownload,
  postponeUpdate,
  setAutomaticUpdateChecks,
} from "../../ipc/updates";
import { updateStatusStore } from "./updateStatusStore";

/**
 * What the person can ask of the updater. The host owns the state; each command answers the new
 * status, which the store takes. A rejected command rejects here, for the view that asked to show.
 */

/** Check now: resolves after the check. */
export async function checkNow(): Promise<void> {
  updateStatusStore.accept(await checkForUpdates());
}

/** Later: hides the title-bar button for the offered version until the next launch. */
export async function postpone(): Promise<void> {
  updateStatusStore.accept(await postponeUpdate());
}

/** Saves whether the host checks for updates by itself. */
export async function setAutomaticChecks(automatic: boolean): Promise<void> {
  updateStatusStore.accept(await setAutomaticUpdateChecks(automatic));
}

/** Download, for a build that cannot install itself: opens the installer's link in the browser. */
export async function openDownloadLink(): Promise<void> {
  await openUpdateDownload();
}

/**
 * Install and restart (SPEC-013 D10). The update downloads and verifies while the application
 * stays usable, then the quit flow runs with the purpose `update`; an update that is already ready
 * goes to the quit flow at once. It carries on if the view that asked has closed meanwhile, unless
 * the person chose Later for the version while it downloaded. A failed download is shown by the
 * status, and the quit flow is not started. Resolves whether the quit flow was requested.
 */
export async function installAndRestart(state: UpdateState): Promise<boolean> {
  if (state.kind !== "ready") {
    updateStatusStore.accept(await downloadUpdate());
    const status = updateStatusStore.getSnapshot();
    if (status?.state.kind !== "ready") return false;
    if (status.postponed_version === status.state.update.version) return false;
  }
  requestQuitFlow("update");
  return true;
}
