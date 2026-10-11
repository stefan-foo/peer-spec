import { useEffect, useState } from "react";

import { useWorkbenchData } from "./workbenchData";

/**
 * A number that grows whenever any of the cache entries under `keys` becomes stale (a change
 * notice, a resynchronization or a mark of this window). Used as an effect dependency, it makes a
 * read run again for a change made anywhere; it is 0 until the first change.
 */
export function useEntityRevision(...keys: string[]): number {
  const { cache } = useWorkbenchData();
  const [revision, setRevision] = useState(0);
  const followed = keys.join("\n");
  useEffect(() => {
    const stops = followed.split("\n").map((key) =>
      cache.subscribe(key, () => {
        setRevision((count) => count + 1);
      }),
    );
    return () => {
      for (const stop of stops) stop();
    };
  }, [cache, followed]);
  return revision;
}
