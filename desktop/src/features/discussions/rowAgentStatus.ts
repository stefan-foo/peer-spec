import type { DiscussionSummary, EditingJob } from "../../generated/bindings";

/**
 * The agent status a Discussions panel row reads in words (SPEC-015 REQ-089.3, D3, D14). Every
 * word is derived from what the core already reports: the discussion's attention and group
 * (`discussion_summaries`) and its requests in the specification's editing activity (state, queue
 * position, prerequisite and the mode each was submitted in). Nothing is said that the data does not hold:
 * the core reports no elapsed time and no target file for a running request, so neither is shown.
 */

/** How a status line is coloured; `attention` and `review` carry the row's one dot. */
export type RowAgentStatusTone = "attention" | "review" | "working" | "error" | "quiet";

/** A row's agent status. */
export interface RowAgentStatus {
  text: string;
  tone: RowAgentStatusTone;
}

/** "1st", "2nd", "3rd", "4th", "11th", "21st". */
export function ordinal(value: number): string {
  const tens = value % 100;
  if (tens >= 11 && tens <= 13) return `${String(value)}th`;
  switch (value % 10) {
    case 1:
      return `${String(value)}st`;
    case 2:
      return `${String(value)}nd`;
    case 3:
      return `${String(value)}rd`;
    default:
      return `${String(value)}th`;
  }
}

/** Where a waiting request stands in its specification's queue, in the words of its mode. */
function waitingStatus(job: EditingJob): RowAgentStatus {
  if (job.mode === "SingleWorker") {
    return {
      text:
        job.queue_position === null
          ? "In session · in line"
          : `In session · ${ordinal(job.queue_position)} in line`,
      tone: "quiet",
    };
  }
  if (job.requires_job_id !== null) return { text: "Waits for an earlier edit", tone: "quiet" };
  if (job.queue_position === 1) return { text: "Edit queued · next", tone: "quiet" };
  return {
    text:
      job.queue_position === null ? "Edit queued" : `Edit queued · ${ordinal(job.queue_position)} in line`,
    tone: "quiet",
  };
}

/**
 * The status line of `summary`'s row, or `null` when the agent has nothing to say about it (the
 * row then shows the newest message). `jobs` are the specification's editing requests (any
 * discussion's; only this discussion's count). What needs
 * the person comes first, then a request that runs, then one that waits, then a run in progress
 * that is not an edit (an answer).
 */
export function rowAgentStatus(
  summary: DiscussionSummary,
  jobs: ReadonlyArray<EditingJob>,
): RowAgentStatus | null {
  if (summary.resolved) return null;
  switch (summary.attention) {
    case "Question":
      return { text: "Waiting for your answer", tone: "attention" };
    case "Review":
      return { text: "Changes to review", tone: "review" };
    case "RunFailed":
      return { text: "The agent’s last run failed", tone: "error" };
    case "QueuePaused":
      return { text: "Queue paused on this discussion", tone: "attention" };
    case null:
      break;
  }
  const own = jobs.filter((job) => job.conversation_id === summary.id);
  const running = own.find((job) => job.state === "Running");
  if (running !== undefined) {
    return { text: running.mode === "SingleWorker" ? "In session · editing" : "Editing", tone: "working" };
  }
  const waiting = own
    .filter((job) => job.state === "Queued")
    .sort(
      (a, b) => (a.queue_position ?? Number.MAX_SAFE_INTEGER) - (b.queue_position ?? Number.MAX_SAFE_INTEGER),
    )[0];
  if (waiting !== undefined) return waitingStatus(waiting);
  if (summary.group === "Working") return { text: "Answering", tone: "working" };
  return null;
}
