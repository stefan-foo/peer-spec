import { type ReactElement, useId, useLayoutEffect, useRef, useState } from "react";

import { Button, Icon, InlineNotice } from "../../components";
import type { AgentRun } from "../../generated/bindings";
import type { ComposerSession, ComposerSnapshot } from "../composer/composerSession";
import { QuestionForm } from "./QuestionForm";
import { useQuestionSessions } from "./QuestionSessions";
import { EnforcementTag } from "./ContainmentMatrix";
import { useDiscussionCreations } from "../review/creationStore";
import { RunDetails } from "./RunDetails";
import {
  isActiveStatus,
  modelAndEffort,
  statusLabel,
  steeringExcerptCharacters,
  showsRunLine,
  steeringLabel,
  suggestedNothing,
} from "./runPresentation";
import { useRunContainment, useRunOutcome } from "./useRunData";

import "./agent.css";
import { WorkLine } from "./WorkLine";

/** The tallest the streamed provisional answer grows before it scrolls (`agent.md` §5). */
const provisionalMaximumHeight = 150;

/**
 * The part of a discussion's composer that shows what Codex is doing for it (`agent.md` §5,
 * `conversations-review.md` §6, §8), in every presentation: the run's status line with its
 * containment label and details, the streamed provisional answer, the run's error, the question
 * forms of a turn that waits for answers, the agent action Continue conversation retained, and the
 * delivery of a steering comment. Everything shown is the core's: the run's state and text, the
 * enforcement record and its weakest label, the questions and their delivery, and the steering
 * evidence arrive from the change feed (`RunChanged`, `SteeringChanged`) and are never polled.
 */
export function AgentRunArea({
  session,
  snapshot,
  run,
  readFailure,
}: {
  session: ComposerSession;
  snapshot: ComposerSnapshot;
  /** The discussion’s own newest run, followed by the composer. */
  run: AgentRun | null;
  /** Why the run could not be read. */
  readFailure: string | null;
}): ReactElement | null {
  // In the specification's Single worker mode the worker's runs are shown by the activity, so a
  // personal run is shown only while it is active or has failed.
  const singleWorker = snapshot.state?.editing_action === "SubmitWork";
  const active = run !== null && isActiveStatus(run.status);
  const shown = run !== null && (!singleWorker || active || run.error !== null) ? run : null;
  const runId = shown?.run_id ?? null;
  const status = shown?.status ?? null;
  const { containment, failure: containmentFailure } = useRunContainment(runId, status);
  const weakest = containment?.weakest_label ?? null;
  const { outcome } = useRunOutcome(runId, status);
  const { sessions: questions, failure: questionFailure } = useQuestionSessions(shown);
  const [detailsFor, setDetailsFor] = useState<string | null>(null);
  const detailsId = useId();
  const { pendingAction: pending, steering, stopFailure } = snapshot;

  const nothing =
    shown === null && readFailure === null && pending === null && steering === null && stopFailure === null;
  if (nothing) return null;

  return (
    <div className="agent-run-area">
      {readFailure !== null && <InlineNotice title="Couldn’t read the agent run">{readFailure}</InlineNotice>}
      {shown !== null && (
        <>
          <WorkLine run={shown} />
          {showsRunLine(shown.status, weakest !== null) && (
            <div className="agent-run-line" title={modelAndEffort(shown)}>
              {active && <span className="composer-progress" aria-hidden="true" />}
              {/* A run of another discussion is another element, so a switch is not announced as a change. */}
              <span key={shown.run_id} className="agent-run-status" role="status">
                {statusLabel(shown.status)}
              </span>
              {!active && <span className="agent-run-model">{modelAndEffort(shown)}</span>}
              {weakest !== null && (
                <span className="agent-run-containment">
                  Containment
                  <EnforcementTag enforcement={weakest} />
                </span>
              )}
              <span className="agent-run-spacer" />
              <Button
                size="small"
                variant="borderless"
                aria-expanded={detailsFor === shown.run_id}
                aria-controls={detailsFor === shown.run_id ? detailsId : undefined}
                title="The model, the enforcement matrix and its weakest label for this run"
                onClick={() => {
                  setDetailsFor(detailsFor === shown.run_id ? null : shown.run_id);
                }}
              >
                Run details
              </Button>
            </div>
          )}
          {detailsFor === shown.run_id && (
            <div id={detailsId}>
              <RunDetails run={shown} containment={containment} failure={containmentFailure} />
            </div>
          )}
          {shown.provisional_text !== "" && shown.status !== "Completed" && (
            <ProvisionalText text={shown.provisional_text} />
          )}
          {shown.error !== null && <InlineNotice>{shown.error}</InlineNotice>}
          {outcome !== null && suggestedNothing(outcome.intent, shown.status, outcome.proposal) && (
            <NothingSuggested run={shown} />
          )}
          {active && questionFailure !== null && (
            <InlineNotice title="Couldn’t read the questions">{questionFailure}</InlineNotice>
          )}
          {active &&
            questions.map((question) => (
              <QuestionForm
                key={question.key}
                session={question}
                stopDisabled={snapshot.stopping}
                onStop={() => {
                  void session.stopRun();
                }}
              />
            ))}
        </>
      )}
      {stopFailure !== null && (
        <InlineNotice
          title="The agent has not stopped"
          onDismiss={() => {
            session.dismissStopFailure();
          }}
        >
          {stopFailure}
        </InlineNotice>
      )}
      {pending !== null && (
        <div className="agent-pending">
          <InlineNotice severity={pending.notice?.severity ?? "information"}>
            {pending.notice?.text ?? "Agent action pending"}
          </InlineNotice>
          <div className="agent-pending-actions">
            <Button
              size="small"
              variant="borderless"
              disabled={pending.admitting}
              title="Retry the retained agent action without posting another comment"
              onClick={() => {
                session.retryAgentAction();
              }}
            >
              <Icon name="refresh" size={12} />
              Retry agent action
            </Button>
            {pending.mayRetire && !pending.admitting && (
              <Button
                size="small"
                variant="borderless"
                title="Discard this retained action and capture a newer one explicitly"
                onClick={() => {
                  session.retireAgentAction();
                }}
              >
                <Icon name="close" size={12} />
                Retire agent action
              </Button>
            )}
          </div>
        </div>
      )}
      {steering !== null && <SteeringLines session={session} steering={steering} />}
    </div>
  );
}

/**
 * The streamed answer so far, in a scroll box of at most 150 px: selectable, a keyboard-reachable
 * region named for assistive technology, and following the end of the text while the reader has
 * not scrolled up. The text is not announced as it streams; the status line announces the state.
 */
export function ProvisionalText({ text }: { text: string }): ReactElement {
  const box = useRef<HTMLDivElement>(null);
  const following = useRef(true);
  useLayoutEffect(() => {
    const element = box.current;
    if (element !== null && following.current) element.scrollTop = element.scrollHeight;
  }, [text]);
  return (
    <div
      ref={box}
      className="agent-run-provisional"
      role="region"
      aria-label="Agent provisional response"
      tabIndex={0}
      style={{ maxHeight: provisionalMaximumHeight }}
      onScroll={(event) => {
        const element = event.currentTarget;
        // Within a line of the end counts as following it.
        following.current = element.scrollHeight - element.scrollTop - element.clientHeight < 24;
      }}
    >
      {text}
    </div>
  );
}

/** The steering comment and where its delivery stands (`conversations-review.md` §6). */
function SteeringLines({
  session,
  steering,
}: {
  session: ComposerSession;
  steering: NonNullable<ComposerSnapshot["steering"]>;
}): ReactElement {
  const { comment, status, failure, following } = steering;
  const detail = status?.detail ?? null;
  const excerpt =
    comment === null ? null : Array.from(comment.body).slice(0, steeringExcerptCharacters).join("");
  return (
    <div className="agent-steering">
      {comment !== null && (
        <p className="agent-steering-comment">{`Steering comment #${String(comment.ordinal)}: ${excerpt ?? ""}`}</p>
      )}
      <div role="status" className="agent-steering-status">
        {status !== null && <p>{`Steering: ${steeringLabel(status.status)}`}</p>}
        {detail !== null && <p>{detail}</p>}
        {status === null && failure === null && <p>Steering: checking delivery…</p>}
      </div>
      {failure !== null && <InlineNotice>{failure}</InlineNotice>}
      <div className="agent-pending-actions">
        {following ? (
          <Button
            size="small"
            title="Check the same request; never resend uncertain input"
            onClick={() => {
              session.requestSteering();
            }}
          >
            Check steering delivery
          </Button>
        ) : (
          <Button
            size="small"
            variant="borderless"
            title="Remove these lines; the comment stays in the discussion"
            onClick={() => {
              session.dismissSteering();
            }}
          >
            Dismiss
          </Button>
        )}
      </div>
    </div>
  );
}

/**
 * The caption of a completed Request edit run that suggested no change. A project discussion's
 * Agent turn proposes a specification instead (its card is the result), so the caption waits for
 * the discussion's creation proposals and stays away when one came from this run.
 */
function NothingSuggested({ run }: { run: AgentRun }): ReactElement | null {
  const { rows, loaded } = useDiscussionCreations(run.conversation_id);
  if (!loaded || rows.some((row) => row.run_id === run.run_id)) return null;
  return (
    <p className="agent-run-caption">
      <Icon name="information" size={12} />
      No changes were suggested
    </p>
  );
}
