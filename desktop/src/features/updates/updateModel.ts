import type { AvailableUpdate, UpdateStage, UpdateState, UpdateStatus } from "../../generated/bindings";

/** The download's progress as a whole percent, or `null` while its total size is unknown. */
function downloadPercent(downloaded: number, total: number | null): number | null {
  if (total === null || total <= 0) return null;
  return Math.min(100, Math.floor((downloaded / total) * 100));
}

/** The one line that says where the updater is, for Settings. */
export function updateStateText(status: UpdateStatus): string {
  return stateText(status.state, status.current_version);
}

function stateText(state: UpdateState, currentVersion: string): string {
  switch (state.kind) {
    case "idle":
      return `Peer Spec ${currentVersion}`;
    case "checking":
      return "Checking for updates…";
    case "up_to_date":
      return "Peer Spec is up to date.";
    case "available":
      return `Peer Spec ${state.update.version} is available.`;
    case "downloading": {
      const percent = downloadPercent(state.downloaded, state.total);
      const progress = percent === null ? "" : ` ${String(percent)}%`;
      return `Downloading Peer Spec ${state.update.version}…${progress}`;
    }
    case "ready":
      return `Ready to install Peer Spec ${state.update.version}.`;
    case "installing":
      return `Installing Peer Spec ${state.update.version}…`;
    case "failed":
      return state.update === null
        ? `Peer Spec ${currentVersion}`
        : `Peer Spec ${state.update.version} is available.`;
  }
}

const failureTitles: Readonly<Record<UpdateStage, string>> = {
  check: "Could not check for updates",
  download: "Could not download the update",
  install: "Could not install the update",
};

/** The headline of the notice that shows a failed step. */
export function updateFailureTitle(stage: UpdateStage): string {
  return failureTitles[stage];
}

/** Why Check now and the automatic switch are unavailable in this build, or `null` when updates are supported. */
export function updatesUnavailableReason(status: UpdateStatus): string | null {
  switch (status.support.kind) {
    case "supported":
      return null;
    case "development_build":
      return "Updates are installed only in builds made by the installer.";
    case "no_feed":
      return "This build has no update source.";
  }
}

/** Whether this build hands the update over as a download link instead of installing it itself. */
export function usesDownloadLink(status: UpdateStatus): boolean {
  return status.support.kind === "supported" && status.support.method === "download";
}

/** The update's release notes, or `null` when it has none to show. */
export function updateNotes(update: AvailableUpdate): string | null {
  return update.notes === null || update.notes.trim() === "" ? null : update.notes;
}
