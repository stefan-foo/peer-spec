import type { EditingActivity, EditingJob } from "../../generated/bindings";

/** Human-readable, one-based place; the position itself always comes from the core. */
export function ordinal(position: number): string {
  const remainder = position % 100;
  const suffix =
    remainder >= 11 && remainder <= 13
      ? "th"
      : position % 10 === 1
        ? "st"
        : position % 10 === 2
          ? "nd"
          : position % 10 === 3
            ? "rd"
            : "th";
  return `${String(position)}${suffix}`;
}

/** The row's One session place, absent outside the core's reported session order. */
export function sessionJobLabel(job: EditingJob): string | null {
  if (job.session_position === null) return null;
  return job.state === "Queued"
    ? `In session · ${ordinal(job.session_position)} in line`
    : "In session · working";
}

/** Destination of a queued draft, or the next place after the reported session's tail. */
export function sessionDestination(
  activity: EditingActivity | null,
  conversationId: string | null,
  hasDraftText = false,
): string | null {
  if (activity === null || activity.effective_mode !== "SingleWorker") return null;
  const waiting = hasDraftText
    ? undefined
    : activity.jobs.find(
        (job) =>
          job.conversation_id === conversationId && job.state === "Queued" && job.session_position !== null,
      );
  const positions = activity.jobs.flatMap((job) =>
    job.session_position === null ? [] : [job.session_position],
  );
  const position = waiting?.session_position ?? (positions.length === 0 ? null : Math.max(...positions) + 1);
  return position === null ? "One session" : `One session · ${ordinal(position)} in line`;
}
