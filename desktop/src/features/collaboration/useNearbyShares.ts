import { useEffect, useState } from "react";

import type { NearbyShare } from "../../generated/bindings";
import { nearbyShares, startNearbyBrowse, stopNearbyBrowse } from "../../ipc/collaboration";
import { describeFailure } from "../../ipc/host";

/** How often the nearby list is read while a view shows it. */
const nearbyPollMilliseconds = 1000;

/**
 * The shares found nearby, polled about once a second while `active` and the view is shown. The
 * search starts when the view appears and stops when it goes away; nothing is searched otherwise.
 * The core keeps one search, so the Join dialog and Home's "Shared with you" follow the same one.
 */
export function useNearbyShares(active: boolean): { shares: NearbyShare[]; failure: string | null } {
  const [shares, setShares] = useState<NearbyShare[]>([]);
  const [failure, setFailure] = useState<string | null>(null);
  useEffect(() => {
    if (!active) return;
    let current = true;
    let timer: number | undefined;
    const poll = () => {
      nearbyShares().then(
        (found) => {
          if (!current) return;
          setShares(found);
          timer = window.setTimeout(poll, nearbyPollMilliseconds);
        },
        (error: unknown) => {
          if (current) setFailure(describeFailure(error));
        },
      );
    };
    startNearbyBrowse().then(
      () => {
        if (current) poll();
      },
      (error: unknown) => {
        if (current) setFailure(describeFailure(error));
      },
    );
    return () => {
      current = false;
      window.clearTimeout(timer);
      void stopNearbyBrowse().catch(() => undefined);
    };
  }, [active]);
  return { shares, failure };
}
