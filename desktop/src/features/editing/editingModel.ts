import type {
  EditingActivity,
  EditingJob,
  EditingJobState,
  EditingMode,
  QueueBlocker,
} from "../../generated/bindings";

/**
 * The words and the pure presentation rules of a specification's editing activity (`agent.md` §2,
 * `EditingActivity.swift`). Which request may be revised, retried or removed, what pauses or blocks
 * the queue and whether it needs attention are the core's answers, carried by fields of the
 * snapshot; this file only names them and picks the requests a view shows.
 */

const modeNames: Readonly<Record<EditingMode, string>> = {
  ParallelSessions: "Separate sessions",
  SequentialSessions: "Separate sessions, edits in order",
  SingleWorker: "One session",
};

/**
 * The agent modes of a specification, in sentence case (SPEC-015 REQ-089.5, REQ-099): separate
 * sessions whose edits run at the same time, separate sessions whose edits run in order, or one
 * session for every question and edit (the core's Single worker).
 */
export const modeChoices: ReadonlyArray<{ value: EditingMode; label: string; description: string }> = [
  {
    value: "ParallelSessions",
    label: modeNames.ParallelSessions,
    description: "Edits at the same time; questions right away",
  },
  {
    value: "SequentialSessions",
    label: modeNames.SequentialSessions,
    description: "Questions still right away",
  },
  {
    value: "SingleWorker",
    label: modeNames.SingleWorker,
    description: "Questions and edits in order, shared context",
  },
];

/** The name of a mode, the same label the mode menus show. */
export function modeName(mode: EditingMode): string {
  return modeNames[mode];
}

/** What a mode does, as the Activity header words it. */
export function modeDescription(mode: EditingMode): string {
  switch (mode) {
    case "ParallelSessions":
      return "Agent edits run at the same time";
    case "SequentialSessions":
      return "Agent edits run one at a time, in order";
    case "SingleWorker":
      return "One session runs every question and edit in order";
  }
}

/** The explanation behind the Agent mode info icon. */
export const agentModeInfo = {
  title: "About agent modes",
  details:
    "Applies to this specification. With edits at the same time, each discussion’s agent edits independently. With edits in order, Agent requests queue and run one after another, each after the previous result is reviewed; a failed or rejected request pauses the queue until you retry it or resume. In both, Ask runs at once. One session sends every question and edit, in order, to one session that keeps its context, with replies in their origin discussions. Existing work keeps its submitted choices.",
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
      return "Stopped";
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
    case "Superseded":
      return "Replaced by a newer request";
  }
}

/** The severity a request's diagnostic is shown with. */
export function diagnosticSeverity(state: EditingJobState): "information" | "warning" | "error" {
  switch (state) {
    case "Skipped":
    case "Cancelled":
    case "Superseded":
      return "information";
    case "NeedsClarification":
    case "NeedsResubmission":
      return "warning";
    default:
      return "error";
  }
}

/** Words the core's typed blocker; `jobs` supplies only the state of a single blocking request. */
export function blockerDescription(blocker: QueueBlocker, jobs: readonly EditingJob[]): string {
  const count = blocker.job_ids.length;
  switch (blocker.kind) {
    case "NeedsAttention": {
      const only = count === 1 ? jobs.find((job) => job.job_id === blocker.job_ids[0]) : undefined;
      if (only === undefined) return `${String(count)} requests need attention`;
      switch (only.state) {
        case "Failed":
          return "A request failed";
        case "Rejected":
          return "A request’s result was rejected";
        case "NeedsClarification":
          return "A request needs your answer";
        default:
          return "A request needs attention";
      }
    }
    case "RecoveryRequired":
      return count === 1 ? "A request needs recovery" : `${String(count)} requests need recovery`;
    case "NeedsResubmission":
      return count === 1
        ? "A waiting request needs to be resubmitted"
        : `${String(count)} waiting requests need to be resubmitted`;
  }
}

/**
 * What a paused queue's indicator says and offers (decision 3, DESIGN.md 60): its title from the
 * core's typed pause reason, a line saying how to continue, the request to show and the one Retry
 * runs again (the first blocking request the core lets retry), and whether Resume continues without
 * the blocking requests (it skips them, as the core's `continue_after_failure`). `null` while the
 * queue runs or the specification runs its edits at the same time.
 */
export interface PauseSummary {
  title: string;
  detail: string;
  /** The request Show request selects: the first blocking request, if any. */
  showJobId: string | null;
  /** The request Retry runs again, if the core allows it. */
  retryJob: EditingJob | null;
  /** The first settled blocker Skip request removes while leaving the queue paused. */
  skipJob: EditingJob | null;
  /** Resume skips the ended requests that hold the queue. */
  resumeSkips: boolean;
}

export function pauseSummary(activity: EditingActivity | null): PauseSummary | null {
  if (activity === null || !activity.paused || activity.effective_mode === "ParallelSessions") return null;
  const blocker = activity.blocker;
  const blocking = blocker?.job_ids ?? [];
  const retryJob = activity.jobs.find((job) => blocking.includes(job.job_id) && job.can_retry) ?? null;
  const resumeSkips = blocker?.kind === "NeedsAttention";
  const title =
    blocker === null
      ? pausedTitle(activity)
      : `Queue paused: ${lowerFirst(blockerDescription(blocker, activity.jobs))}`;
  return {
    title,
    detail: pausedDetail(activity, retryJob !== null, resumeSkips),
    showJobId: blocking[0] ?? null,
    retryJob,
    skipJob: resumeSkips ? (activity.jobs.find((job) => job.job_id === blocking[0]) ?? null) : null,
    resumeSkips,
  };
}

function lowerFirst(text: string): string {
  return /^\d/.test(text) ? text : text.charAt(0).toLowerCase() + text.slice(1);
}

function pausedTitle(activity: EditingActivity): string {
  switch (activity.pause_reason) {
    case "Restart":
      return "Queue paused after restart";
    case "RestoreFailed":
      return "The queue could not be restored after restart";
    case "RequestFailed":
      return "Queue paused: a request failed";
    case "ResultRejected":
      return "Queue paused: a request’s result was rejected";
    case "NeedsClarification":
      return "Queue paused: a request needs your answer";
    case "RecoveryRequired":
      return "Queue paused: a change needs recovery";
    case "NeedsResubmission":
      return "Queue paused: waiting requests need to be resubmitted";
    case "DispatchFailed":
      return "Queue paused: the next request could not start";
    case "User":
    case null:
      return "Queue paused";
  }
}

function pausedDetail(activity: EditingActivity, canRetry: boolean, resumeSkips: boolean): string {
  if (canRetry) return "Retry the request, skip it, or skip and resume the queue.";
  if (resumeSkips) return "Skip the request, or skip and resume the queue.";
  if (activity.blocker?.kind === "RecoveryRequired") {
    return "Resolve the recovery on the specification, then resume.";
  }
  if (activity.blocker?.kind === "NeedsResubmission")
    return "Edit or remove the waiting requests, then resume.";
  if (activity.pause_reason === "DispatchFailed" && activity.reason !== null) {
    return `${activity.reason} Resume to try again.`;
  }
  return "Waiting requests start when you resume.";
}

/** The requests newest submission first, as the list shows them. */
export function newestFirst(jobs: readonly EditingJob[]): EditingJob[] {
  return [...jobs].sort((a, b) => b.submission_order - a.submission_order);
}

/**
 * This discussion's waiting requests in queue order: the pending items above its composer, which
 * run on their own when the agent is free and can be edited or removed before they start.
 */
export function pendingJobsOf(activity: EditingActivity | null, conversationId: string | null): EditingJob[] {
  if (activity === null || conversationId === null) return [];
  return activity.jobs
    .filter((job) => job.conversation_id === conversationId && job.queue_position !== null)
    .sort((a, b) => (a.queue_position ?? 0) - (b.queue_position ?? 0));
}

/**
 * The discussion's newest request that was not skipped and is no longer waiting: the one its
 * composer shows a status line for (waiting requests are pending items instead).
 */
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
  return newest === null || newest.queue_position !== null ? null : newest;
}

/**
 * Whether a discussion is affected by its paused queue, so its composer repeats the paused
 * indicator: it has a waiting request, or one of its requests holds the queue.
 */
export function pauseAffects(activity: EditingActivity | null, conversationId: string | null): boolean {
  if (activity === null || conversationId === null || pauseSummary(activity) === null) return false;
  const blocking = activity.blocker?.job_ids ?? [];
  return activity.jobs.some(
    (job) =>
      job.conversation_id === conversationId &&
      (job.queue_position !== null || blocking.includes(job.job_id)),
  );
}

/** The first characters of a request's instruction, for a pending item or a mention. */
export function instructionExcerpt(instruction: string, characters = 50): string {
  const collapsed = instruction.replace(/\s+/g, " ").trim();
  const letters = Array.from(collapsed);
  return letters.length <= characters ? collapsed : `${letters.slice(0, characters).join("")}…`;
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
