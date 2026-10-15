import { type ReactElement, useEffect, useMemo, useState } from "react";

import { usePresenceReading } from "../collaboration/usePresence";
import type { Sharing } from "../collaboration/useSharing";
import { countsTime, peerActivityLines, peopleNames } from "./peerActivityModel";

/**
 * Other people's cooking and typing lines under a shared discussion's transcript (SPEC-018
 * REQ-117, REQ-119.3): grey, small, no icon (D12). It reads presence itself, so a presence notice
 * re-renders these lines and not the thread, and it ticks once a second only while a turn's time
 * counts. A line leaves when the core's presence drops it (the turn ended and its answer arrived,
 * the typing lease ran out, or the person left).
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
  const reading = usePresenceReading(specificationId);
  const presence = reading?.presence ?? null;
  const ticking = countsTime(presence, conversationId);
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    if (!ticking) return;
    const timer = window.setInterval(() => {
      setNow(Date.now());
    }, 1000);
    return () => {
      window.clearInterval(timer);
    };
  }, [ticking]);
  const people = useMemo(() => peopleNames(sharing), [sharing]);
  const lines = peerActivityLines(
    presence,
    conversationId,
    people,
    reading?.readAt ?? 0,
    Math.max(now, reading?.readAt ?? 0),
  );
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
