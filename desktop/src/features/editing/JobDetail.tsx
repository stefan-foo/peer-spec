import { type ReactElement, useState } from "react";

import { Button, InlineNotice, PopUpButton } from "../../components";
import type { EditingJob } from "../../generated/bindings";
import { ProvisionalText } from "../agent/AgentRunArea";
import { QuestionForm } from "../agent/QuestionForm";
import { useQuestionSessions } from "../agent/QuestionSessions";
import { isActiveStatus } from "../agent/runPresentation";
import {
  canRevise,
  diagnosticSeverity,
  instructionExcerpt,
  jobStateLabel,
  modeName,
  prerequisiteChoices,
  runNowHelp,
  submittedTimes,
} from "./editingModel";
import { useRunNow } from "./RunNowDialog";
import { JobChanges } from "./JobChanges";
import type { EditingState } from "./useEditing";

/** No prerequisite, as the pop-up's value (an empty id cannot be a request's). */
const noPrerequisite = "";

/**
 * One request in detail (`agent.md` §2.5): its state, when and in which mode it was submitted, the
 * exact instruction, what it requires, the core's diagnostic, the streamed text, the changes it
 * retained, the questions its turn asked, and the actions the core offers for it: Run now (its
 * eligibility is the request's `can_run_now`), Stop, Remove, and revising it. The request and its
 * state are the core's; nothing here decides what may happen to it.
 */
export function JobDetail({
  job,
  editing,
  onGoToChat,
  onRevised,
}: {
  job: EditingJob;
  editing: EditingState;
  /** Opens the discussion the request was made in. */
  onGoToChat: (job: EditingJob) => void;
  /** The core took a revised request under `newId`; it replaces this one in the list. */
  onRevised: (newId: string) => void;
}): ReactElement {
  const { activity, actions, busy } = editing;
  const runNow = useRunNow(editing);
  const { sessions: questions, failure: questionFailure } = useQuestionSessions(job.run);
  const [revising, setRevising] = useState(false);
  const [instruction, setInstruction] = useState("");
  const [requires, setRequires] = useState(noPrerequisite);

  const jobs = activity?.jobs ?? [];
  const times = submittedTimes(job.submitted_at);
  const failure = job.diagnostic ?? job.run.error;
  const required = jobs.find((other) => other.job_id === job.requires_job_id) ?? null;
  const prerequisites = prerequisiteChoices(jobs, job);
  const active = isActiveStatus(job.run.status);
  const model = job.run.effective_model ?? job.run.requested_model;
  const effort = job.run.effective_reasoning_effort ?? job.run.requested_reasoning_effort;
  const mode = activity === null ? job.mode : activity.effective_mode;

  const startRevising = (): void => {
    setInstruction(job.instruction);
    setRequires(job.requires_job_id ?? noPrerequisite);
    setRevising(true);
  };
  const saveRevision = (): void => {
    if (actions === null || instruction.trim() === "") return;
    const newId = crypto.randomUUID();
    void actions
      .revise(job, instruction, requires === noPrerequisite ? null : requires, newId)
      .then((took) => {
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
      {job.run.provisional_text !== "" && <ProvisionalText text={job.run.provisional_text} />}
      {job.proposal_id !== null && (
        <JobChanges proposalId={job.proposal_id} conversationId={job.conversation_id} state={job.state} />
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
      {canRevise(job.state) && !revising && (
        <div>
          <Button size="small" disabled={busy} onClick={startRevising}>
            {job.state === "Queued" ? "Edit queued request" : "Revise and resubmit"}
          </Button>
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
          <label className="activity-field">
            <span>Requires saved result</span>
            <PopUpButton<string>
              label="Requires saved result"
              size="small"
              value={requires}
              disabled={busy}
              options={[
                { value: noPrerequisite, label: "No prerequisite" },
                ...prerequisites.map((prior) => ({
                  value: prior.job_id,
                  label: instructionExcerpt(prior.instruction),
                })),
              ]}
              onChange={setRequires}
            />
          </label>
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
        {job.state === "Queued" && job.mode === "SequentialSessions" && (
          <Button
            disabled={!job.can_run_now || busy}
            title={runNowHelp(job)}
            onClick={() => {
              runNow.request(job);
            }}
          >
            Run now
          </Button>
        )}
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
      {runNow.dialog}
    </div>
  );
}
