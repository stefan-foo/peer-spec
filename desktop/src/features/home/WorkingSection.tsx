import { useEffect, useState } from "react";

import { Button, InlineNotice, useMinuteClock } from "../../components";
import type { DiscussionInboxRow } from "../../generated/bindings";
import { stopAgent } from "../../ipc/agentRuns";
import { describeFailure } from "../../ipc/host";
import { useRunWork } from "../agent/useRunWork";
import { currentActivity, workLineModel } from "../agent/workLineModel";
import { DiscussionRow } from "./DiscussionRow";
import { HomeSection } from "./HomeSection";
import { discussionLine } from "./homeModel";
import { useConversationRun } from "./useConversationRun";

/**
 * Working (REQ-096.1): the discussions whose agent is running now, each with the time it has worked
 * ("0:42", from the provider's reported steps), what it is doing now ("reading storage.rs") and
 * Stop for its own turn, as the composer offers it. Nothing is drawn while nothing runs.
 */
export function WorkingSection({
  items,
  onOpen,
}: {
  items: ReadonlyArray<DiscussionInboxRow>;
  onOpen: (item: DiscussionInboxRow) => void;
}) {
  const now = useMinuteClock();
  if (items.length === 0) return null;
  return (
    <HomeSection title="Working" count={items.length}>
      {items.map((item) => (
        <WorkingRow key={item.discussion.id} item={item} now={now} onOpen={onOpen} />
      ))}
    </HomeSection>
  );
}

function WorkingRow({
  item,
  now,
  onOpen,
}: {
  item: DiscussionInboxRow;
  now: Date;
  onOpen: (item: DiscussionInboxRow) => void;
}) {
  const { runId, failure, refresh } = useConversationRun(item.discussion.id);
  const work = useRunWork(runId);
  const [clock, setClock] = useState(Date.now);
  useEffect(() => {
    if (runId === null) return;
    const timer = window.setInterval(() => {
      setClock(Date.now());
    }, 1000);
    return () => {
      window.clearInterval(timer);
    };
  }, [runId]);
  const steps = work?.steps ?? null;
  // The clock runs from the first step the provider reported; nothing is shown before one.
  const elapsed = runId === null ? null : workLineModel("Running", steps, clock).elapsed;
  const activity = currentActivity(steps);
  const line = discussionLine(item, now);
  const shownLine =
    activity === null
      ? line
      : { ...line, caption: `${line.caption} · ${activity}`, spoken: `${line.spoken}, ${activity}` };
  const [stopping, setStopping] = useState(false);
  const [stopFailure, setStopFailure] = useState<string | null>(null);
  const stop = (id: string) => {
    setStopping(true);
    setStopFailure(null);
    stopAgent(id)
      .then(refresh, (error: unknown) => {
        setStopFailure(describeFailure(error));
      })
      .finally(() => {
        setStopping(false);
      });
  };
  const shownFailure = stopFailure ?? failure;
  return (
    <DiscussionRow
      line={shownLine}
      indicator={
        <span className="home-row-working">
          <span className="composer-progress" role="img" aria-label="Working" />
          {elapsed !== null && <span className="home-row-elapsed">{elapsed}</span>}
        </span>
      }
      onOpen={() => {
        onOpen(item);
      }}
      trailing={
        runId === null ? undefined : (
          <Button
            size="small"
            disabled={stopping}
            onClick={() => {
              stop(runId);
            }}
          >
            Stop
          </Button>
        )
      }
      below={shownFailure === null ? undefined : <InlineNotice>{shownFailure}</InlineNotice>}
    />
  );
}
