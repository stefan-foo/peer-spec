import type { DiscussionSummary, EditingJob } from "../../generated/bindings";
import { ordinal } from "../editing/oneSessionModel";

/**
 * The agent status a Discussions panel row shows (SPEC-015 REQ-089.3, D3, D14). Every
 * word is derived from what the core already reports: the discussion's attention and group
 * (`discussion_summaries`) and its requests in the specification's editing activity (state, queue
 * position, prerequisite and the mode each was submitted in). Nothing is said that the data does not hold:
 * the core reports no elapsed time and no target file for a running request, so neither is shown.
 */

/**
 * How a status is marked at the start of the row: a dot when it needs the person (`attention`,
 * `review`, `error`), a spinner while an agent works (`working`), a ring while a request waits
 * (`queued`).
 */
export type RowAgentStatusTone = "attention" | "review" | "working" | "error" | "queued";

/** A row's agent status: a short label where the time sits, and its full wording. */
export interface RowAgentStatus {
  /** The label ("Working", "Answering", "Queued · next", "Review"). */
  label: string;
  /** What the label means in a sentence, for the tooltip and assistive technology. */
  description: string;
  tone: RowAgentStatusTone;
}

/** Where a waiting request stands in its specification's queue. */
function waitingStatus(job: EditingJob): RowAgentStatus {
  const queued = (label: string, description: string): RowAgentStatus => ({
    label,
    description,
    tone: "queued",
  });
  if (job.mode === "SingleWorker" && job.session_position !== null)
    return queued(
      `Queued · ${ordinal(job.session_position)}`,
      `In one session, ${ordinal(job.session_position)} in line`,
    );
  if (job.requires_job_id !== null) return queued("Queued", "Waits for an earlier request");
  if (job.queue_position === 1) return queued("Queued · next", "Next in line");
  if (job.queue_position === null) return queued("Queued", "Waiting in line");
  return queued(`Queued · ${ordinal(job.queue_position)}`, `${ordinal(job.queue_position)} in line`);
}

/**
 * The status of `summary`'s row, or `null` when the agent has nothing to say about it (the row then
 * shows its time). `jobs` are the specification's editing requests (any discussion's; only this
 * discussion's count). What needs the person comes first, then a request that runs, then one that
 * waits, then a run in progress that is not a request. A running request says "Working": whether
 * it answers or edits is the agent's to decide. A run without a request is an Ask, so it answers.
 * A design request says what its agent's result is (SPEC-024 REQ-229.4): "Cooking" while a turn or its
 * look-again pass runs, "Ready" while the result waits on the design.
 */
export function rowAgentStatus(
  summary: DiscussionSummary,
  jobs: ReadonlyArray<EditingJob>,
): RowAgentStatus | null {
  if (summary.resolved) return null;
  switch (summary.attention) {
    case "Question":
      return { label: "Question", description: "Waiting for your answer", tone: "attention" };
    case "AgentRequest":
      return { label: "Approval", description: "Waiting for your approval", tone: "attention" };
    case "Review":
      return summary.design_request?.state === "Ready"
        ? { label: "Ready", description: "Your agent’s result is ready on the design", tone: "review" }
        : { label: "Review", description: "Changes to review", tone: "review" };
    case "RunFailed":
      return { label: "Failed", description: "The agent’s last run failed", tone: "error" };
    case "QueuePaused":
      return { label: "Paused", description: "Queue paused on this discussion", tone: "attention" };
    case null:
      break;
  }
  if (summary.design_request?.state === "Cooking") {
    return { label: "Cooking", description: "Your agent is cooking", tone: "working" };
  }
  const own = jobs.filter((job) => job.conversation_id === summary.id);
  const running = own.find((job) => job.state === "Running");
  if (running !== undefined) {
    return {
      label: "Working",
      description:
        running.mode === "SingleWorker" ? "The agent is working in one session" : "The agent is working",
      tone: "working",
    };
  }
  const waiting = own
    .filter((job) => job.state === "Queued")
    .sort(
      (a, b) => (a.queue_position ?? Number.MAX_SAFE_INTEGER) - (b.queue_position ?? Number.MAX_SAFE_INTEGER),
    )[0];
  if (waiting !== undefined) return waitingStatus(waiting);
  if (summary.group === "Working")
    return { label: "Answering", description: "The agent is answering", tone: "working" };
  return null;
}
