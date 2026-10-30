import { type ReactElement, useLayoutEffect, useRef } from "react";

import { Button, Icon, InlineNotice } from "../../components";
import type { AgentRun } from "../../generated/bindings";
import type { ComposerSession, ComposerSnapshot } from "../composer/composerSession";
import { QuestionForm } from "./QuestionForm";
import { CapacityRetryNotice } from "./CapacityRetryNotice";
import { useQuestionSessions } from "./QuestionSessions";
import { isActiveStatus, isProvisionalPlaceholder, statusLabel } from "./runPresentation";

import "./agent.css";
import { WorkspaceResult } from "./WorkspaceResult";

/** The tallest the streamed provisional answer grows before it scrolls (`agent.md` §5). */
const provisionalMaximumHeight = 150;

/** Live status, retained partial text, questions and actionable failures above the composer.
 * Completed answers and their instructions belong to their transcript message. `/compact` in
 * progress has the same status line ("Compacting…"); it leaves nothing once it ends.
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
  const { sessions: questions, failure: questionFailure } = useQuestionSessions(run);
  const { pendingAction: pending, stopFailure, runFailureActionFailure } = snapshot;
  const compacting = snapshot.compactionOperation !== null;
  // Only a turn in progress has a status line; an ended turn says nothing here ("Stopped", "Interrupted").
  // A starting or running turn is the transcript's work line ("Starting…", "Cooking…").
  const showRunLine = shown !== null && active && shown.status !== "Preparing" && shown.status !== "Running";

  const nothing =
    !compacting &&
    shown === null &&
    !questions.some((question) => question.getSnapshot().showsForm) &&
    questionFailure === null &&
    readFailure === null &&
    pending === null &&
    stopFailure === null &&
    runFailureActionFailure === null;
  if (nothing) return null;

  return (
    <div className="agent-run-area">
      {readFailure !== null && (
        <InlineNotice density="compact" title="Couldn’t read the agent run">
          {readFailure}
        </InlineNotice>
      )}
      {compacting && (
        <div className="agent-run-line" data-active>
          <span className="composer-progress" aria-hidden="true" />
          <span className="agent-run-status" role="status">
            Compacting…
          </span>
        </div>
      )}
      {shown?.capacity_retry != null && (
        <CapacityRetryNotice key={shown.run_id} runId={shown.run_id} retry={shown.capacity_retry} />
      )}
      {showRunLine && (
        <div className="agent-run-line" data-active>
          <span className="composer-progress" aria-hidden="true" />
          <span key={shown.run_id} className="agent-run-status" role="status">
            {statusLabel(shown.status, shown.question_request?.approval != null)}
          </span>
        </div>
      )}
      {shown !== null && (
        <>
          <WorkspaceResult run={shown} />
          {/* A stopped turn keeps its partial answer in its transcript line instead. */}
          {!active &&
            shown.status !== "Completed" &&
            shown.status !== "Failed" &&
            shown.status !== "Stopped" &&
            shown.provisional_text !== "" &&
            !isProvisionalPlaceholder(shown.provisional_text) && (
              <ProvisionalText text={shown.provisional_text} />
            )}
        </>
      )}
      {questionFailure !== null && (
        <InlineNotice density="compact" title="Couldn’t read the questions">
          {questionFailure}
        </InlineNotice>
      )}
      {questions.map((question) => (
        <QuestionForm
          key={question.key}
          session={question}
          stopDisabled={snapshot.stopping}
          onStop={() => {
            void session.stopRun();
          }}
        />
      ))}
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
