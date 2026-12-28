import { type ReactElement, useEffect, useState } from "react";

import { Button, InlineNotice } from "../../components";
import type { EditingJob } from "../../generated/bindings";
import { ProvisionalText } from "../agent/AgentRunArea";
import { CapacityRetryNotice } from "../agent/CapacityRetryNotice";
import { QuestionForm } from "../agent/QuestionForm";
import { useQuestionSessions } from "../agent/QuestionSessions";
import { isActiveStatus, isProvisionalPlaceholder } from "../agent/runPresentation";
import {
  diagnosticSeverity,
  instructionExcerpt,
  jobStateLabel,
  modeName,
  submittedTimes,
} from "./editingModel";
import { JobChanges } from "./JobChanges";
import type { EditingState } from "./useEditing";

/**
 * One request in detail (`agent.md` §2.5): its state, when and in which mode it was submitted, the
 * exact instruction, what it requires, the core's diagnostic, the streamed text, the changes it
 * retained, the questions its turn asked, and the actions the core offers for it: Retry
 * (`can_retry`), revising it (`can_revise`; the instruction only, its prerequisite is kept), Stop
 * and Remove. Run now and choosing a prerequisite are not offered in the desktop app (DESIGN.md
 * 60). The request and its state are the core's; nothing here decides what may happen to it.
 */
export function JobDetail({
  job,
  editing,
  onGoToChat,
  onRevised,
  onRevisingChange,
}: {
  job: EditingJob;
  editing: EditingState;
  /** Opens the discussion the request was made in. */
  onGoToChat: (job: EditingJob) => void;
  /** The core took a revised request under `newId`; it replaces this one in the list. */
  onRevised: (newId: string) => void;
  /** Whether a revised instruction is being written, a draft that a dismissal would lose. */
  onRevisingChange: (revising: boolean) => void;
}): ReactElement {
  const { activity, actions, busy } = editing;
  const { sessions: questions, failure: questionFailure } = useQuestionSessions(job.run);
  const [revising, setRevising] = useState(false);
  const [instruction, setInstruction] = useState("");
  useEffect(() => {
    onRevisingChange(revising);
    return () => {
      onRevisingChange(false);
    };
  }, [revising, onRevisingChange]);

  const jobs = activity?.jobs ?? [];
  const times = submittedTimes(job.submitted_at);
  // A stopped request has no error to show (it is a regular ending); never an empty notice.
  const failure = [job.diagnostic, job.run.error].find((text) => text != null && text.trim() !== "") ?? null;
  const required = jobs.find((other) => other.job_id === job.requires_job_id) ?? null;
  const active = isActiveStatus(job.run.status);
  const model = job.run.effective_model ?? job.run.requested_model;
  const effort = job.run.effective_reasoning_effort ?? job.run.requested_reasoning_effort;
  const mode = activity === null ? job.mode : activity.effective_mode;

  const startRevising = (): void => {
    setInstruction(job.instruction);
    setRevising(true);
  };
  const saveRevision = (): void => {
    if (actions === null || instruction.trim() === "") return;
    const newId = crypto.randomUUID();
    void actions.revise(job, instruction, job.requires_job_id, newId).then((took) => {
      if (took) {
        setRevising(false);
        onRevised(newId);
      }
    });
  };

  return (
    <div className="activity-detail-content">
      <div className="activity-detail-header">
        <h3 className="activity-detail-state">{jobStateLabel(job.state)}</h3>
        <Button
          size="small"
          title="Close Activity and show the discussion this request was made in"
          onClick={() => {
            onGoToChat(job);
          }}
        >
          Go to chat
        </Button>
      </div>
      <p className="activity-caption" title={times.full}>
        {times.text}
      </p>
      <p className="activity-caption">{`${modeName(job.mode)} · ${model.model_id} · ${effort}`}</p>
      <hr className="activity-rule" />
      <h4 className="activity-section-title">Submitted instruction</h4>
      <p className="activity-instruction">{job.instruction}</p>
      <hr className="activity-rule" />
      {job.requires_job_id !== null && (
        <p className="activity-caption">
          {required === null
            ? "Requires a saved result from an earlier request"
            : `Requires the saved result of “${instructionExcerpt(required.instruction)}”`}
        </p>
      )}
      {failure !== null && <InlineNotice severity={diagnosticSeverity(job.state)}>{failure}</InlineNotice>}
      {job.run.capacity_retry != null && (
        <CapacityRetryNotice
          key={`${job.run.run_id}-${String(job.run.retry_attempt)}`}
          runId={job.run.run_id}
          attempt={job.run.retry_attempt ?? 1}
          retry={job.run.capacity_retry}
        />
      )}
      {job.run.provisional_text !== "" && (active || !isProvisionalPlaceholder(job.run.provisional_text)) && (
        <ProvisionalText text={job.run.provisional_text} />
      )}
      {job.proposal_id !== null && (
        <JobChanges proposalId={job.proposal_id} conversationId={job.conversation_id} />
      )}
      {active && questionFailure !== null && (
        <InlineNotice title="Couldn’t read the questions">{questionFailure}</InlineNotice>
      )}
      {active &&
        questions.map((question) => (
          <QuestionForm
            key={question.key}
            session={question}
            stopDisabled={busy}
            onStop={() => {
              void actions?.stop(job);
            }}
          />
        ))}
      {(job.can_retry || job.can_revise) && !revising && (
        <div className="activity-actions">
          {job.can_retry && (
            <Button
              size="small"
              disabled={busy}
              title="Run the request again with the same instruction"
              onClick={() => {
                void actions?.retry(job);
              }}
            >
              Retry
            </Button>
          )}
          {job.can_revise && (
            <Button size="small" disabled={busy} onClick={startRevising}>
              {job.state === "Queued" ? "Edit queued request" : "Revise and resubmit"}
            </Button>
          )}
        </div>
      )}
      {revising && (
        <div className="activity-revise">
          <textarea
            className="activity-textarea"
            aria-label="Queued instruction"
            rows={5}
            value={instruction}
            onChange={(event) => {
              setInstruction(event.target.value);
            }}
          />
          <p className="activity-caption">{`Resubmit using ${modeName(mode)}`}</p>
          <div className="activity-actions">
            <Button disabled={instruction.trim() === "" || busy} onClick={saveRevision}>
              Save revised request
            </Button>
            <Button
              onClick={() => {
                setRevising(false);
              }}
            >
              Cancel
            </Button>
          </div>
        </div>
      )}
      {job.mode === "SingleWorker" && activity !== null && activity.context_events.length > 0 && (
        <details className="activity-source">
          <summary>Worker context history</summary>
          <ul className="activity-events">
            {activity.context_events.map((event, index) => (
              <li key={index}>{event}</li>
            ))}
          </ul>
        </details>
      )}
      <div className="activity-actions">
        {active && (
          <Button
            disabled={busy}
            onClick={() => {
              void actions?.stop(job);
            }}
          >
            Stop this job
          </Button>
        )}
        {job.queue_position !== null && (
          <Button
            disabled={busy}
            onClick={() => {
              void actions?.remove(job);
            }}
          >
            Remove
          </Button>
        )}
      </div>
    </div>
  );
}
