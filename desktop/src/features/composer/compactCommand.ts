/**
 * `/compact`: the message box's one action command. Sent on its own, it compacts your agent's
 * context for the discussion now (`compact_agent_context`) instead of posting a message; in One
 * session the core sets "Compact before next request" of the shared session instead. The core
 * decides what it does and why it is unavailable; the composer only words it. Unlike `/ask`,
 * `/chat` and `/agent` it is not an addressing command: it never sets To and is handled when the
 * draft is sent. `/summarize`, the name other agents use, is accepted when typed.
 */
import type { CompactCommand } from "../../generated/bindings";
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
 * Why `/compact` cannot be sent now, as the core decided it (`ComposerState.compact_command`): the
 * `/` list greys it out with this text. `null` when it can be sent, or while the core's answer is
 * not read yet (the core then decides and its refusal is shown).
 */
export function compactUnavailableText(command: CompactCommand | null): string | null {
  if (command === null || typeof command === "string") return null;
  const { reason } = command.Unavailable;
  if (typeof reason !== "string") return "Your agent's provider can't compact its context";
  switch (reason) {
    case "NoContext":
      return "Your agent has no context in this discussion yet";
    case "TurnRunning":
      return "Wait for the agent's turn to finish";
    case "Compacting":
      return "Your agent is compacting its context";
    case "ContextCannotContinue":
      return "Your agent's context can't continue; your next message starts a new one";
  }
}
