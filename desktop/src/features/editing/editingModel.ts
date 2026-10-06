import type {
  EditingActivity,
  EditingJob,
  EditingJobState,
  EditingMode,
  QueueBlocker,
} from "../../generated/bindings";

/**
 * The words and the pure presentation rules of a specification's editing activity (`agent.md` §2,
 * `EditingActivity.swift`). Which request may move, run now or be removed, what blocks a paused
 * queue and whether Compact is available are the core's answers, carried by fields of the
 * snapshot; this file only names them and arranges the list the commands act on.
 */

/** The agent modes in the native order, with the name the pop-ups and the header use. */
export const modeChoices: ReadonlyArray<{ value: EditingMode; label: string }> = [
  { value: "ParallelSessions", label: "Parallel" },
  { value: "SequentialSessions", label: "Sequential" },
  { value: "SingleWorker", label: "Single worker" },
];

/** The short name of a mode. */
export function modeName(mode: EditingMode): string {
  return modeChoices.find((choice) => choice.value === mode)?.label ?? mode;
}

/** What a mode does, as the Activity header words it. */
export function modeDescription(mode: EditingMode): string {
  switch (mode) {
    case "ParallelSessions":
      return "Agent sessions run in parallel";
    case "SequentialSessions":
      return "Agent sessions run in sequence";
    case "SingleWorker":
      return "A single worker runs submitted requests";
  }
}

/** The explanation behind the Agent mode info icon (Swift's text). */
export const agentModeInfo = {
  title: "About agent modes",
  details:
    "Applies to this specification. Parallel lets sessions run independently; Sequential orders their edits; Single worker receives drafts explicitly sent with Submit work. Existing work keeps its submitted choices.",
};

/** The state of a request as a person reads it. */
export function jobStateLabel(state: EditingJobState): string {
  switch (state) {
    case "Queued":
      return "Queued";
    case "Running":
      return "Running";
    case "WaitingForReview":
      return "Waiting for review";
    case "Applied":
      return "Applied";
    case "AlreadySatisfied":
      return "Already satisfied";
    case "NoChanges":
      return "No changes";
    case "Failed":
      return "Failed";
    case "Cancelled":
      return "Cancelled";
    case "Rejected":
      return "Rejected";
    case "RecoveryRequired":
      return "Recovery required";
    case "NeedsResubmission":
      return "Needs resubmission";
    case "Skipped":
      return "Skipped";
    case "NeedsClarification":
      return "Needs clarification";
  }
}

/** The severity a request's diagnostic is shown with. */
export function diagnosticSeverity(state: EditingJobState): "information" | "warning" | "error" {
  switch (state) {
    case "Skipped":
      return "information";
    case "NeedsClarification":
    case "NeedsResubmission":
      return "warning";
    default:
      return "error";
  }
}

/** The states a request can still be revised from (Edit queued request, Revise and resubmit). */
export function canRevise(state: EditingJobState): boolean {
  switch (state) {
    case "Queued":
    case "NeedsResubmission":
    case "Failed":
    case "Cancelled":
    case "Rejected":
    case "RecoveryRequired":
    case "NeedsClarification":
      return true;
    default:
      return false;
  }
}

/** Words the core's typed blocker; `jobs` supplies only the state of a single blocking request. */
export function blockerDescription(blocker: QueueBlocker, jobs: readonly EditingJob[]): string {
  const count = blocker.job_ids.length;
  switch (blocker.kind) {
    case "NeedsAttention": {
      const only = count === 1 ? jobs.find((job) => job.job_id === blocker.job_ids[0]) : undefined;
      if (only === undefined) return `${String(count)} requests block the queue`;
      switch (only.state) {
        case "Failed":
          return "A failed request blocks the queue";
        case "Rejected":
          return "A rejected request blocks the queue";
        case "Cancelled":
          return "A cancelled request blocks the queue";
        case "NeedsClarification":
          return "A request needs your answer before the queue can continue";
        default:
          return "A request blocks the queue";
      }
    }
    case "RecoveryRequired":
      return count === 1
        ? "A request needs recovery before the queue can continue"
        : `${String(count)} requests need recovery before the queue can continue`;
    case "NeedsResubmission":
      return count === 1
        ? "A waiting request needs to be resubmitted before the queue can continue"
        : `${String(count)} waiting requests need to be resubmitted before the queue can continue`;
  }
}

/** The button that skips the requests holding the queue. */
export function skipLabel(blocker: QueueBlocker): string {
  return blocker.job_ids.length === 1
    ? "Skip and resume"
    : `Skip ${String(blocker.job_ids.length)} and resume`;
}

/** The requests newest submission first, as the list shows them. */
export function newestFirst(jobs: readonly EditingJob[]): EditingJob[] {
  return [...jobs].sort((a, b) => b.submission_order - a.submission_order);
}

/** The ids of the waiting requests in the core's queue order: the basis of every reorder command. */
export function queueOrder(jobs: readonly EditingJob[]): string[] {
  return jobs
    .flatMap((job) => (job.queue_position === null ? [] : [{ id: job.job_id, position: job.queue_position }]))
    .sort((a, b) => a.position - b.position)
    .map((entry) => entry.id);
}

/** The queue order after moving `jobId` by `offset` places, or `null` when it cannot move there. */
export function movedBy(order: readonly string[], jobId: string, offset: -1 | 1): string[] | null {
  const index = order.indexOf(jobId);
  const target = index + offset;
  if (index < 0 || target < 0 || target >= order.length) return null;
  const next = [...order];
  const moved = next[index];
  const other = next[target];
  if (moved === undefined || other === undefined) return null;
  next[index] = other;
  next[target] = moved;
  return next;
}

/** The queue order after dropping `dragged` just before `target`, or `null` when that changes nothing. */
export function movedBefore(order: readonly string[], dragged: string, target: string): string[] | null {
  if (dragged === target || !order.includes(dragged) || !order.includes(target)) return null;
  const next = order.filter((id) => id !== dragged);
  next.splice(next.indexOf(target), 0, dragged);
  return next.every((id, index) => id === order[index]) ? null : next;
}

/** This discussion's waiting request, which is the one that holds a place in the queue. */
export function waitingJobOf(
  activity: EditingActivity | null,
  conversationId: string | null,
): EditingJob | null {
  if (activity === null || conversationId === null) return null;
  return (
    activity.jobs.find((job) => job.conversation_id === conversationId && job.queue_position !== null) ?? null
  );
}

/** The discussion's newest request that was not skipped: the one its composer shows a receipt for. */
export function receiptJobOf(
  activity: EditingActivity | null,
  conversationId: string | null,
): EditingJob | null {
  if (activity === null || conversationId === null) return null;
  let newest: EditingJob | null = null;
  for (const job of activity.jobs) {
    if (job.conversation_id !== conversationId || job.state === "Skipped") continue;
    if (newest === null || job.submission_order > newest.submission_order) newest = job;
  }
  return newest;
}

/** The earlier requests a request may require a saved result from, in queue order. */
export function prerequisiteChoices(jobs: readonly EditingJob[], job: EditingJob): EditingJob[] {
  const own = jobs.findIndex((candidate) => candidate.job_id === job.job_id);
  return jobs.slice(0, own < 0 ? 0 : own).filter((candidate) => candidate.state !== "Skipped");
}

/** The first characters of a request's instruction, for a pop-up entry or a mention. */
export function instructionExcerpt(instruction: string, characters = 50): string {
  const collapsed = instruction.replace(/\s+/g, " ").trim();
  const letters = Array.from(collapsed);
  return letters.length <= characters ? collapsed : `${letters.slice(0, characters).join("")}…`;
}

/** The tooltip of Run now: what it does, or why a request with a prerequisite stays in the queue. */
export function runNowHelp(job: EditingJob): string {
  return job.requires_job_id === null
    ? "Run this queued request alongside other sessions"
    : "Requests with a required result must stay in the queue";
}

/** The local date and time of a request's submission, and the fallback when the core has none. */
export function submittedTimes(submittedAt: string | null): { text: string; full: string } {
  if (submittedAt === null) return { text: "Time unavailable", full: "Time unavailable" };
  const instant = new Date(submittedAt);
  if (Number.isNaN(instant.getTime())) return { text: "Time unavailable", full: "Time unavailable" };
  return {
    text: instant.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" }),
    full: instant.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "long" }),
  };
}

/** What the next worker request does with its context, as the header says it. */
export function nextContextLabel(action: string): string {
  return action === "Compact" ? "Compaction" : "Fresh context";
}

/**
 * The worker context actions for the next submitted request: Fresh context is always offered, and
 * Compact only while the core says the worker's provider can compact (`compact_context`); it is
 * shown disabled, never hidden, when the provider cannot (REQ-062.3, SCN-252). While no provider is
 * configured the core says nothing and refuses nothing here, so Compact stays selectable.
 */
export function workerContextChoices(
  activity: Pick<EditingActivity, "next_context_action" | "compact_context">,
): ReadonlyArray<{ compact: boolean; label: string; checked: boolean; disabled: boolean }> {
  return [
    {
      compact: false,
      label: "Fresh context for next request",
      checked: activity.next_context_action === "Fresh",
      disabled: false,
    },
    {
      compact: true,
      label: "Compact before next request",
      checked: activity.next_context_action === "Compact",
      disabled: activity.compact_context === "Unavailable",
    },
  ];
}
