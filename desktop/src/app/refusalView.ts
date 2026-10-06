import type { DataDirectoryHolder, StoreRefusal, WorkbenchFailure } from "../generated/bindings";

/** What a startup refusal screen shows and offers. The reason comes from the core's typed refusal. */
export interface RefusalView {
  title: string;
  /** What happened and what to do about it. */
  explanation: string;
  /** Selectable monospaced lines: the data directory, and the reason or holder where there is one. */
  detail: string[];
  /** Another attempt can succeed once the user acts outside the application (quit the holder, fix permissions). */
  canRetry: boolean;
  /** The refusal is the earlier-development-store case that Start fresh resolves. */
  canStartFresh: boolean;
}

/** "Peer Spec Desktop (process 4242, started 5 Oct 2026, 14:02)", or an unknown application. */
export function describeHolder(holder: DataDirectoryHolder | null): string {
  if (holder === null) {
    return "Another application";
  }
  const started = new Date(holder.started_at);
  const when = Number.isNaN(started.getTime())
    ? holder.started_at
    : started.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
  return `${holder.interface} (process ${String(holder.process_id)}, started ${when})`;
}

function viewOf(refusal: StoreRefusal): RefusalView {
  if (refusal.InUse !== undefined) {
    const { path, holder } = refusal.InUse;
    return {
      title: "Data folder in use",
      explanation: `${describeHolder(holder)} is using this data folder. Only one application can use it at a time. Quit the other application, then retry.`,
      detail: [path],
      canRetry: true,
      canStartFresh: false,
    };
  }
  if (refusal.NotWritable !== undefined) {
    const { path, reason } = refusal.NotWritable;
    return {
      title: "Data folder not writable",
      explanation:
        "Peer Spec cannot write to this data folder and does not fall back to another one. Fix the folder’s permissions, then retry.",
      detail: [path, reason],
      canRetry: true,
      canStartFresh: false,
    };
  }
  if (refusal.NetworkFilesystem !== undefined) {
    return {
      title: "Data folder on a network share",
      explanation:
        "This data folder is on a network share, where Peer Spec cannot rely on file locking. Use a folder on a local disk.",
      detail: [refusal.NetworkFilesystem.path],
      canRetry: false,
      canStartFresh: false,
    };
  }
  if (refusal.CloudProviderRoot !== undefined) {
    return {
      title: "Data folder in a cloud-synced location",
      explanation:
        "This data folder is inside a cloud-storage folder such as OneDrive or iCloud Drive, which can sync or evict its files while Peer Spec uses them. Use a folder outside it.",
      detail: [refusal.CloudProviderRoot.path],
      canRetry: false,
      canStartFresh: false,
    };
  }
  if (refusal.NeedsFreshStart !== undefined) {
    return {
      title: "Earlier data cannot be opened",
      explanation:
        "This data folder was created by an earlier version of Peer Spec and cannot be opened by this one. Start fresh keeps it as an archive beside the current folder and creates a new data folder.",
      detail: [refusal.NeedsFreshStart.path],
      canRetry: false,
      canStartFresh: true,
    };
  }
  if (refusal.NotADataDirectory !== undefined) {
    return {
      title: "Folder is not a data folder",
      explanation:
        "This folder contains other files and no Peer Spec data, so Peer Spec will not use it. Choose an empty folder or an existing Peer Spec data folder. Its files were not changed.",
      detail: [refusal.NotADataDirectory.path],
      canRetry: false,
      canStartFresh: false,
    };
  }
  if (refusal.CreatedByNewerVersion !== undefined) {
    return {
      title: "Data created by a newer version",
      explanation:
        "This data folder was created by a newer version of Peer Spec. Open it with that version or a later one. Nothing in it has been changed.",
      detail: [refusal.CreatedByNewerVersion.path],
      canRetry: false,
      canStartFresh: false,
    };
  }
  return {
    title: "Unsupported SQLite library",
    explanation:
      "The SQLite library in this build differs from the reviewed one, so Peer Spec will not open its data with it.",
    detail: [refusal.SqliteMismatch.difference],
    canRetry: false,
    canStartFresh: false,
  };
}

/**
 * The screen for a failure that stopped the workbench from opening: the typed store refusal when
 * the core gave one, otherwise the core's message (for example an invalid launch option).
 */
export function refusalView(failure: WorkbenchFailure): RefusalView {
  if (failure.store_refusal !== null) {
    return viewOf(failure.store_refusal);
  }
  return {
    title: "Peer Spec could not start",
    explanation: failure.message,
    detail: [],
    canRetry: false,
    canStartFresh: false,
  };
}
