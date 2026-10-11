import type { DiscussionSummary, EditingActivity, EditingJob } from "../../generated/bindings";

/**
 * What the One session strip of the Discussions panel shows (SPEC-015 REQ-099.4–6), derived from
 * the specification's editing activity alone. The core reports neither what a running request
 * does (an answer or an edit) nor its target file, nor the session's context use, so none of them
 * is shown.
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
