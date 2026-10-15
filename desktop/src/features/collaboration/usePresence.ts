import { useCallback, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useCoalescedRead } from "../../app/useCoalescedRead";
import type { PresenceStatus } from "../../generated/bindings";
import { presenceStatus } from "../../ipc/collaboration";
import { hasHost } from "../../ipc/host";
import { samePresence } from "./presenceModel";

/**
 * Who is present in `specificationId` now (SPEC-018 §7.7), from the core's memory
 * (`presence_status`), read again on each `PresenceChanged` notice of it. `null` while it is not
 * shared now, the link is not connected, or the reading failed: presence is advisory, so a failed
 * reading shows nobody as present. The presence consumers (avatars, the people lists, the code
 * context, the thread's participants) read it; nothing else re-renders on a presence notice.
 */
export function usePresence(specificationId: string | null): PresenceStatus | null {
  const [reading, setReading] = useState<{ id: string; presence: PresenceStatus | null } | null>(null);
  const read = useCallback(async (id: string, isCurrent: () => boolean) => {
    let presence: PresenceStatus | null = null;
    try {
      presence = await presenceStatus(id);
    } catch {
      presence = null;
    }
    if (!isCurrent()) return;
    setReading((held) =>
      held !== null && held.id === id && samePresence(held.presence, presence) ? held : { id, presence },
    );
  }, []);
  useCoalescedRead(hasHost() ? specificationId : null, entityKeys.presence, read);
  return reading !== null && reading.id === specificationId ? reading.presence : null;
}
