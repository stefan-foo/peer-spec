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
import { type DiscussionLine, type JoinRequestLine, discussionLine, isProposalRow } from "./homeModel";
import { useConversationRun } from "./useConversationRun";

/**
 * Needs you (REQ-096.1): the people asking to join a specification this window shares (SPEC-018
 * REQ-111.5), each with Review, which shows the specification with its people popover; then the
 * discussions that wait for the person, in the core's order, each with the one action that
 * resolves it. A question is answered in the row itself with the agent's own question form; the
 * others open their discussion where it lives (a suggestion or proposal is reviewed there, a failed
 * run continues there). Nothing is drawn while nothing waits.
 */
export function NeedsYouSection({
  joinRequests,
  items,
  onOpen,
  onReviewJoin,
}: {
  joinRequests: ReadonlyArray<JoinRequestLine>;
  items: ReadonlyArray<DiscussionInboxRow>;
  onOpen: (item: DiscussionInboxRow) => void;
  onReviewJoin: (specificationId: string) => void;
}) {
  const now = useMinuteClock();
  if (items.length === 0 && joinRequests.length === 0) return null;
  return (
    <HomeSection title="Needs you" count={joinRequests.length + items.length}>
      {joinRequests.map((line) => (
        <JoinRequestRow key={line.key} line={line} onReview={onReviewJoin} />
      ))}
      {items.map((item) => (
        <ActionRow key={item.discussion.id} item={item} line={discussionLine(item, now)} onOpen={onOpen} />
      ))}
    </HomeSection>
  );
}

/** "‹Name› is asking to join", the specification, and Review. */
function JoinRequestRow({
  line,
  onReview,
}: {
  line: JoinRequestLine;
  onReview: (specificationId: string) => void;
}) {
  const review = () => {
    onReview(line.specificationId);
  };
  return (
    <li className="home-row">
      <div className="home-row-line">
        <span className="home-row-kind" data-attention="Join">
          Join
        </span>
        <button type="button" className="home-row-main" aria-label={line.spoken} onClick={review}>
          <span className="home-row-title" title={line.title}>
            {line.title}
          </span>
          {line.caption !== null && (
            <span className="home-row-caption" title={line.caption}>
              {line.caption}
            </span>
          )}
        </button>
        <Button size="small" variant="prominent" onClick={review}>
          Review
        </Button>
      </div>
    </li>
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
