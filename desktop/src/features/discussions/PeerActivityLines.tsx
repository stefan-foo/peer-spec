import { type ReactElement, useMemo } from "react";

import { usePresence } from "../collaboration/usePresence";
import type { Sharing } from "../collaboration/useSharing";
import { peerActivityLines, peopleNames } from "./peerActivityModel";

/**
 * Other people's typing, and their agents waiting for them, under a shared discussion's transcript
 * (SPEC-018 REQ-117, REQ-119.3): grey, small, no icon (D12). An agent that cooks shows in the
 * transcript instead. It reads presence itself, so a presence notice re-renders these lines and not
 * the thread. A line leaves when the core's presence drops it (the typing lease ran out, the turn
 * moved on, or the person left).
 */
export function PeerActivityLines({
  specificationId,
  conversationId,
  sharing,
}: {
  specificationId: string | null;
  conversationId: string;
  sharing: Sharing | null;
}): ReactElement | null {
  const presence = usePresence(specificationId);
  const people = useMemo(() => peopleNames(sharing), [sharing]);
  const lines = peerActivityLines(presence, conversationId, people);
  if (lines.length === 0) return null;
  return (
    <div className="discussion-peer-activity" role="status">
      {lines.map((line) => (
        <p key={line.key} className="discussion-peer-activity-line">
          {line.text}
        </p>
      ))}
    </div>
  );
}
