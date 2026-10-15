import { type ReactElement, useMemo } from "react";

import { useSecondClock } from "../../components";
import { usePresenceReading } from "../collaboration/usePresence";
import type { Sharing } from "../collaboration/useSharing";
import { type CountingTurn, countedText, peerActivityLines, peopleNames } from "./peerActivityModel";

/**
 * Other people's cooking and typing lines under a shared discussion's transcript (SPEC-018
 * REQ-117, REQ-119.3): grey, small, no icon (D12). It reads presence itself, so a presence notice
 * re-renders these lines and not the thread; only a line whose turn's time counts follows the
 * second clock. A line leaves when the core's presence drops it (the turn ended and its answer
 * arrived, the typing lease ran out, or the person left).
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
  const people = useMemo(() => peopleNames(sharing), [sharing]);
  const lines = peerActivityLines(reading?.presence ?? null, conversationId, people);
  if (lines.length === 0) return null;
  const readAt = reading?.readAt ?? 0;
  return (
    <div className="discussion-peer-activity" role="status">
      {lines.map((line) => (
        <p key={line.key} className="discussion-peer-activity-line">
          {"counting" in line ? <CountingLine turn={line.counting} readAt={readAt} /> : line.text}
        </p>
      ))}
    </div>
  );
}

/** A turn's cooking line, counted on each second from the reading taken at `readAt`. */
function CountingLine({ turn, readAt }: { turn: CountingTurn; readAt: number }): ReactElement {
  const now = useSecondClock();
  return <>{countedText(turn, readAt, now.getTime())}</>;
}
