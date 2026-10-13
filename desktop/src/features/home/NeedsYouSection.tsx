import { useState } from "react";

import { Button, InlineNotice, useMinuteClock } from "../../components";
import type { DiscussionInboxRow } from "../../generated/bindings";
import { stopAgent } from "../../ipc/agentRuns";
import { describeFailure } from "../../ipc/host";
import { QuestionForm } from "../agent/QuestionForm";
import { useQuestionSessions } from "../agent/QuestionSessions";
import { useAgentRun } from "../agent/useRunData";
import { DiscussionRow } from "./DiscussionRow";
import { HomeSection } from "./HomeSection";
import { type DiscussionLine, discussionLine, isProposalRow } from "./homeModel";
import { useConversationRun } from "./useConversationRun";

/**
 * Needs you (REQ-096.1): the discussions that wait for the person, in the core's order, each with
 * the one action that resolves it. A question is answered in the row itself with the agent's
 * own question form; the others open their discussion where it lives (a suggestion or proposal is
 * reviewed there, a failed run continues there). Nothing is drawn while nothing waits.
 */
export function NeedsYouSection({
  items,
  onOpen,
}: {
  items: ReadonlyArray<DiscussionInboxRow>;
  onOpen: (item: DiscussionInboxRow) => void;
}) {
  const now = useMinuteClock();
  if (items.length === 0) return null;
  return (
    <HomeSection title="Needs you" count={items.length}>
      {items.map((item) => (
        <ActionRow key={item.discussion.id} item={item} line={discussionLine(item, now)} onOpen={onOpen} />
      ))}
    </HomeSection>
  );
}

/**
 * A discussion row with the one action that resolves what it needs: Answer (the question form in
 * the row), Review, Review proposal (a creation proposal) or Open. A discussion that needs
 * nothing has only the row itself, which opens it.
 */
export function ActionRow({
  item,
  line,
  onOpen,
}: {
  item: DiscussionInboxRow;
  line: DiscussionLine;
  onOpen: (item: DiscussionInboxRow) => void;
}) {
  const [answering, setAnswering] = useState(false);
  const open = () => {
    onOpen(item);
  };
  const label = isProposalRow(item) ? "Review proposal" : line.action;
  return (
    <DiscussionRow
      line={line}
      onOpen={open}
      trailing={
        line.attention === null ? undefined : line.action === "Answer" ? (
          <Button
            size="small"
            variant="prominent"
            aria-expanded={answering}
            onClick={() => {
              setAnswering(!answering);
            }}
          >
            {answering ? "Hide" : "Answer"}
          </Button>
        ) : (
          <Button size="small" variant={line.action === "Review" ? "prominent" : "bordered"} onClick={open}>
            {label}
          </Button>
        )
      }
      below={answering ? <InlineQuestion conversationId={item.discussion.id} /> : undefined}
    />
  );
}

/** The question of a discussion's turn in progress, answered where Home lists it. */
function InlineQuestion({ conversationId }: { conversationId: string }) {
  const { runId, failure } = useConversationRun(conversationId);
  const { run, failure: runFailure } = useAgentRun(runId);
  const { sessions, failure: questionFailure } = useQuestionSessions(run);
  const [stopping, setStopping] = useState(false);
  const [stopFailure, setStopFailure] = useState<string | null>(null);
  const shownFailure = failure ?? runFailure ?? questionFailure ?? stopFailure;
  return (
    <div className="home-row-answer">
      {shownFailure !== null && <InlineNotice>{shownFailure}</InlineNotice>}
      {sessions.map((session) => (
        <QuestionForm
          key={session.key}
          session={session}
          stopDisabled={stopping || runId === null}
          onStop={() => {
            if (runId === null) return;
            setStopping(true);
            stopAgent(runId)
              .catch((error: unknown) => {
                setStopFailure(describeFailure(error));
              })
              .finally(() => {
                setStopping(false);
              });
          }}
        />
      ))}
    </div>
  );
}
