import { useState } from "react";

import { Button, InlineNotice, useMinuteClock } from "../../components";
import type { DiscussionInboxRow } from "../../generated/bindings";
import { stopAgent } from "../../ipc/agentRuns";
import { describeFailure } from "../../ipc/host";
import { DiscussionRow } from "./DiscussionRow";
import { HomeSection } from "./HomeSection";
import { discussionLine } from "./homeModel";
import { useConversationRun } from "./useConversationRun";

/**
 * Working (REQ-096.1): the discussions whose agent is running now, each with Stop for its own
 * turn, as the composer offers it. Nothing is drawn while nothing runs.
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
      line={discussionLine(item, now)}
      indicator={<span className="composer-progress" role="img" aria-label="Working" />}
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
