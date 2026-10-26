import { useCallback, useEffect, useState } from "react";

import type { HistorySide, OwnChangeReceipt, VersionHistory } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { clearLocalHistory, restoreVersion, versionHistory } from "../../ipc/history";

/** The kept version a design is shown as: one side of a history entry. */
export interface ViewedVersion {
  entryId: number;
  side: HistorySide;
  /** When it was recorded (RFC 3339), or `null` for the oldest kept version, which has no time of its own. */
  recordedAt: string | null;
}

/**
 * The Version history of one shown design (SPEC-024 REQ-240): reads the kept versions while the
 * panel is open and again when the design's saved revision changes, holds the version being viewed
 * and restores or clears through the core. Closing the panel, or showing another design, returns to
 * the current version.
 */
export function useVersionHistory({
  specificationId,
  path,
  revision,
  open,
  onRestored,
}: {
  specificationId: string;
  path: string;
  /** The saved revision of the design, which an own change, an accepted change or a restore replaces. */
  revision: string;
  open: boolean;
  /** A restore was written as an own change (it goes on the design's undo stack). */
  onRestored: (receipt: OwnChangeReceipt) => void;
}) {
  const [loaded, setLoaded] = useState<{ key: string; history: VersionHistory } | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [viewed, setViewed] = useState<{ key: string; version: ViewedVersion } | null>(null);
  const [working, setWorking] = useState(false);
  const key = `${specificationId}\u0000${path}`;

  const load = useCallback(() => {
    versionHistory(specificationId, path).then(
      (history) => {
        setLoaded({ key, history });
      },
      (error: unknown) => {
        setFailure(describeFailure(error));
      },
    );
  }, [specificationId, path, key]);
  useEffect(() => {
    if (open) load();
  }, [open, load, revision]);

  // Closing the panel returns to the current version, also when it opens again.
  const [wasOpen, setWasOpen] = useState(open);
  if (wasOpen !== open) {
    setWasOpen(open);
    if (!open) setViewed(null);
  }
  const version = open && viewed?.key === key ? viewed.version : null;
  const select = useCallback(
    (next: ViewedVersion) => {
      setFailure(null);
      setViewed({ key, version: next });
    },
    [key],
  );
  const backToCurrent = useCallback(() => {
    setViewed(null);
  }, []);

  const restore = useCallback(() => {
    if (version === null) return;
    setFailure(null);
    setWorking(true);
    restoreVersion(specificationId, path, version.entryId, version.side, revision).then(
      (receipt) => {
        onRestored(receipt);
        setViewed(null);
        setWorking(false);
        load();
      },
      (error: unknown) => {
        setWorking(false);
        setFailure(describeFailure(error));
      },
    );
  }, [version, specificationId, path, revision, load, onRestored]);

  const clear = useCallback(() => {
    setFailure(null);
    clearLocalHistory({ Document: { specification_id: specificationId, relative_path: path } }).then(
      () => {
        setViewed(null);
        load();
      },
      (error: unknown) => {
        setFailure(describeFailure(error));
      },
    );
  }, [specificationId, path, load]);

  return {
    history: loaded?.key === key ? loaded.history : null,
    failure,
    dismissFailure: () => {
      setFailure(null);
    },
    version,
    working,
    select,
    backToCurrent,
    restore,
    clear,
  };
}
