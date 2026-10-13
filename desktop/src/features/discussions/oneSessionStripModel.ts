import type { DiscussionSummary, EditingActivity, EditingJob, ProviderKind } from "../../generated/bindings";

/**
 * What the One session strip of the Discussions panel shows (SPEC-015 REQ-099.4–6), derived from
 * the specification's editing activity alone. The core reports neither what a running request
 * does (an answer or an edit) nor its target file, so neither is shown. The session's context use
 * is the context meter's own read (`features/usage`), not part of this status.
 */
export interface OneSessionStatus {
  /** The request the session works on, or `null` while none runs. */
  current: EditingJob | null;
  /** The queue is paused, so nothing starts until it resumes. */
  paused: boolean;
  /** The requests waiting for the session, in line order; each can be removed until the session reads it. */
  waiting: ReadonlyArray<EditingJob>;
}

/** The strip's status, or `null` while the specification does not run One session. */
export function oneSessionStatus(activity: EditingActivity | null): OneSessionStatus | null {
  if (activity?.effective_mode !== "SingleWorker") return null;
  const session = activity.jobs.filter((job) => job.mode === "SingleWorker");
  const waiting = session
    .filter((job) => job.state === "Queued")
    .sort(
      (a, b) =>
        (a.session_position ?? Number.MAX_SAFE_INTEGER) - (b.session_position ?? Number.MAX_SAFE_INTEGER) ||
        a.submission_order - b.submission_order,
    );
  return {
    current: session.find((job) => job.state === "Running") ?? null,
    paused: activity.paused,
    waiting,
  };
}

/** What a request is called in the strip: its discussion's title when the list holds it, else its first line. */
export function requestLabel(job: EditingJob, summaries: ReadonlyMap<string, DiscussionSummary>): string {
  const title = summaries.get(job.conversation_id)?.title.trim();
  if (title !== undefined && title !== "") return title;
  return (
    job.instruction
      .split("\n")
      .find((line) => line.trim() !== "")
      ?.trim() ?? "Untitled request"
  );
}

/** The strip's line: "One session · Working on “Naming” · 2 in line". */
export function oneSessionLine(
  status: OneSessionStatus,
  summaries: ReadonlyMap<string, DiscussionSummary>,
): string {
  const doing =
    status.current !== null
      ? `Working on “${requestLabel(status.current, summaries)}”`
      : status.paused
        ? "Paused"
        : "Ready";
  const line = status.waiting.length === 0 ? null : `${String(status.waiting.length)} in line`;
  return ["One session", doing, line].filter((part): part is string => part !== null).join(" · ");
}

/** The most session runs whose notices the strip's context meter follows. */
const meterRunLimit = 8;

/**
 * What the strip's context meter reads: any discussion of the specification names the shared
 * session in the core's `context_usage` (SPEC-012 U6), so the request the session works on or
 * waits for is used, else any other request of the session, else the list's first discussion.
 * `null` when the specification has no discussion at all, so no session context can exist.
 */
export function sessionMeterConversation(
  activity: EditingActivity,
  summaries: ReadonlyMap<string, DiscussionSummary>,
): string | null {
  const status = oneSessionStatus(activity);
  const job =
    status?.current ??
    status?.waiting[0] ??
    activity.jobs.find((candidate) => candidate.mode === "SingleWorker");
  return job?.conversation_id ?? summaries.keys().next().value ?? null;
}

/** The newest session runs, whose notices can change the shared session's context reading. */
export function sessionMeterRuns(activity: EditingActivity): string[] {
  return activity.jobs
    .filter((job) => job.mode === "SingleWorker")
    .sort((a, b) => b.submission_order - a.submission_order)
    .slice(0, meterRunLimit)
    .map((job) => job.run.run_id);
}

/** The provider of the session's newest request, for the limits shown before any run reported. */
export function sessionMeterProvider(activity: EditingActivity): ProviderKind | null {
  const newest = activity.jobs
    .filter((job) => job.mode === "SingleWorker")
    .sort((a, b) => b.submission_order - a.submission_order)[0];
  return newest === undefined ? null : (newest.run.effective_model ?? newest.run.requested_model).provider;
}
