/**
 * `/compact`: the message box's one action command. Sent on its own, it compacts your agent's
 * context for the discussion now (`compact_agent_context`) instead of posting a message; in One
 * session it sets "Compact before next request" of the shared session instead. Unlike `/ask`,
 * `/chat` and `/agent` it is not an addressing command: it never sets To and is handled when the
 * draft is sent. `/summarize`, the name other agents use, is accepted when typed.
 */
import type { ContextUsage, EditingActivity } from "../../generated/bindings";
import { type Projection, replaceRange } from "./mentionProjection";

/** The command as the `/` list shows it. */
export const compactCommand = { name: "/compact", description: "Compact your agent's context" } as const;

const typedCompact = /^\/(?:compact|summarize)$/u;

/** Whether the draft is the compact command alone, ignoring the space around it. */
export function isCompactCommand(text: string): boolean {
  return typedCompact.test(text.trim());
}

/**
 * The `/compact` row chosen for the typed `start..end`: the command's text, ready to send. The space
 * after it closes the `/` list, so the next Enter sends.
 */
export function chooseCompact(projection: Projection, start: number, end: number): Projection {
  return replaceRange(projection, start, end, { text: `${compactCommand.name} `, mentions: [] });
}

/**
 * What the composer knows about the context `/compact` would compact: its compaction in progress,
 * the discussion's own turn, the specification's editing activity (One session compacts the
 * shared session's next request) and the discussion's context reading, `null` while not read.
 */
export interface CompactContext {
  conversationId: string | null;
  compacting: boolean;
  turnRunning: boolean;
  activity: EditingActivity | null;
  usage: ContextUsage | null;
}

/** Whether `/compact` sets the One session's next context instead of compacting now. */
export function compactsNextRequest(activity: EditingActivity | null): boolean {
  return activity?.effective_mode === "SingleWorker";
}

/**
 * Why `/compact` cannot be sent now (the `/` list greys it out with this reason), or `null`. A
 * reading not yet held offers it: the core decides and its refusal is shown.
 */
export function compactUnavailable(context: CompactContext): string | null {
  const { activity, usage } = context;
  if (compactsNextRequest(activity)) {
    return activity?.compact_context === "Available"
      ? null
      : "The agent's provider can't compact its context";
  }
  if (context.compacting) return "Your agent is compacting its context";
  if (context.turnRunning) return "Wait for the agent's turn to finish";
  if (context.conversationId === null || usage?.state === "NoContext") {
    return "Your agent has no context in this discussion yet";
  }
  const support = usage?.capabilities?.compact_now ?? "Available";
  return support === "Available" ? null : "Your agent's provider can't compact its context";
}
