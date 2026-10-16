import { type ReactElement, type ReactNode, useLayoutEffect, useRef } from "react";

import { Button, Icon, InfoButton, InlineNotice } from "../../components";
import type { AgentRun } from "../../generated/bindings";
import type { ComposerSession, ComposerSnapshot } from "../composer/composerSession";
import { QuestionForm } from "./QuestionForm";
import { useQuestionSessions } from "./QuestionSessions";
import { useDiscussionCreations } from "../review/creationStore";
import { RunFailure } from "./RunFailure";
import { RunInput } from "./RunInput";
import { runDetailsText } from "./RunDetails";
import {
  isActiveStatus,
  modelAndEffort,
  statusLabel,
  showsRunLine,
  suggestedNothing,
} from "./runPresentation";
import { useRunContainment, useRunOutcome } from "./useRunData";

import "./agent.css";
import { WorkspaceResult } from "./WorkspaceResult";

/** The tallest the streamed provisional answer grows before it scrolls (`agent.md` §5). */
const provisionalMaximumHeight = 150;

/**
 * The part of a discussion's composer that shows what Codex is doing for it (`agent.md` §5,
 * `conversations-review.md` §6, §8), in every presentation: the run's status line with its
 * details of containment, the streamed provisional answer, the run's error, the question
 * forms of a turn that waits for answers and the agent action Continue conversation retained.
 * Everything shown is the core's: the run's state and text, the enforcement record and its weakest
 * label, and the questions and their delivery arrive from the change feed (`RunChanged`) and are
 * never polled. A steered message is a follow-up, shown in the follow-up list.
 */
export function AgentRunArea({
  session,
  snapshot,
  run,
  readFailure,
  activityAction = null,
  retriedElsewhere = false,
}: {
  session: ComposerSession;
  snapshot: ComposerSnapshot;
  /** The discussion’s own newest run, followed by the composer. */
  run: AgentRun | null;
  /** Why the run could not be read. */
  readFailure: string | null;
  /** The receipt's Show activity action, alongside the run's instructions and details. */
  activityAction?: ReactNode;
  /** The run is a queued request, whose receipt already offers Retry. */
  retriedElsewhere?: boolean;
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
  const { pendingAction: pending, stopFailure, runFailureActionFailure } = snapshot;
  // A dismissed failure keeps its caption and details; only its notice goes.
  const failureDismissed =
    shown !== null && shown.run_id === snapshot.latestRunId && snapshot.latestRunFailureDismissed;
  const details = shown === null ? "" : runDetailsText(shown, containment, containmentFailure);
  // A completed answer speaks for itself; its model is in Run details. A running turn is the transcript's
  // "Cooking…" line, so the composer adds no second indicator for it.
  const states = shown !== null && shown.status !== "Completed" && shown.status !== "Running";
  const showRunLine = shown !== null && (active || showsRunLine(shown.status, weakest !== null));

  const nothing =
    shown === null &&
    readFailure === null &&
    pending === null &&
    stopFailure === null &&
    runFailureActionFailure === null &&
    activityAction === null;
  if (nothing) return null;

  const line = (instructions: ReactNode) =>
    (showRunLine || instructions !== null || activityAction !== null) && (
      <div className="agent-run-line" data-active={active || undefined}>
        {shown !== null && states && (
          <>
            {active && <span className="composer-progress" aria-hidden="true" />}
            {/* A run of another discussion is another element, so a switch is not announced as a change. */}
            <span key={shown.run_id} className="agent-run-status" role="status">
              {statusLabel(shown.status)}
            </span>
            {!active && <span className="agent-run-model">{modelAndEffort(shown)}</span>}
          </>
        )}
        <span className="agent-run-spacer" />
        {activityAction}
        {instructions}
        {shown !== null && (
          <InfoButton title="Run details" details={details} popoverClassName="agent-run-details-popover" />
        )}
      </div>
    );

  return (
    <div className="agent-run-area">
      {readFailure !== null && (
        <InlineNotice density="compact" title="Couldn’t read the agent run">
          {readFailure}
        </InlineNotice>
      )}
      {/* The run's line also holds "Instructions sent", which opens below it. */}
      {shown === null ? line(null) : <RunInput run={shown}>{line}</RunInput>}
      {shown !== null && (
        <>
          <WorkspaceResult run={shown} />
          {!active &&
            shown.provisional_text !== "" &&
            shown.status !== "Completed" &&
            shown.status !== "Failed" && <ProvisionalText text={shown.provisional_text} />}
          {!failureDismissed && (
            <RunFailure
              run={shown}
              actions={{
                onRetry: retriedElsewhere
                  ? null
                  : () => {
                      void session.retryFailedRun(shown.run_id);
                    },
                onDismiss: () => {
                  void session.dismissRunFailure(shown.run_id);
                },
                busy: snapshot.runFailureBusy || pending !== null,
              }}
            />
          )}
          {outcome !== null && suggestedNothing(outcome.intent, shown.status, outcome.proposal) && (
            <NothingSuggested run={shown} />
          )}
          {active && questionFailure !== null && (
            <InlineNotice density="compact" title="Couldn’t read the questions">
              {questionFailure}
            </InlineNotice>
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
      {runFailureActionFailure !== null && (
        <InlineNotice density="compact">{runFailureActionFailure}</InlineNotice>
      )}
      {stopFailure !== null && (
        <InlineNotice
          density="compact"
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
