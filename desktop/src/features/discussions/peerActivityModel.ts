import type { PresenceStatus } from "../../generated/bindings";
import { workDuration } from "../agent/workLineModel";
import type { Sharing } from "../collaboration/useSharing";

/**
 * Other people's agent turns and typing in one shared discussion (SPEC-018 REQ-117, REQ-119), as
 * grey lines under the transcript where the answer will appear. The core decides what is shared;
 * this only words it.
 */

/**
 * One line: who it is about (key pin) and its text, or for an agent turn whose time counts on, the
 * turn (`counting`) whose text {@link countedText} words at each moment.
 */
export type PeerActivityLine = { key: string; text: string } | { key: string; counting: CountingTurn };

/** An agent turn that counts on locally: whose agent, and the turn's age at the reading. */
export interface CountingTurn {
  name: string;
  elapsedMs: number;
}

/** The name of a person this view cannot name: presence named someone before their admission arrived. */
const unnamed = "Another person";

/** "‹Name›'s agent is cooking… 12 s" (REQ-117.1). */
export function cookingText(name: string, elapsedMs: number): string {
  return `${name}'s agent is cooking… ${workDuration(elapsedMs)}`;
}

/** Q4: "‹Name›'s agent is waiting for ‹Name›". */
export function waitingForOwnerText(name: string): string {
  return `${name}'s agent is waiting for ${name}`;
}

/** "‹Name› is typing…" (REQ-119.3). */
export function typingText(name: string): string {
  return `${name} is typing…`;
}

/** The names of the people a shared or joined specification lists, by device key pin. */
export function peopleNames(sharing: Sharing | null): ReadonlyMap<string, string> {
  const names = new Map<string, string>();
  for (const person of sharing?.share?.people ?? []) names.set(person.pin, person.label);
  for (const entry of sharing?.replica?.people ?? []) {
    if (entry.pin !== null) names.set(entry.pin, entry.person.label);
  }
  return names;
}

/** Whether a wire discussion identity names `conversationId`; local identities may use capitals. */
function names(discussion: string, conversationId: string): boolean {
  return discussion === conversationId.toLowerCase();
}

/**
 * The lines of `conversationId` from a presence reading: each other person's agent turn in it (a
 * turn the agent works on counts on from its age at the reading), then each person typing in it.
 * This device's own person has none: your own agent shows its own working line.
 */
export function peerActivityLines(
  presence: PresenceStatus | null,
  conversationId: string,
  people: ReadonlyMap<string, string>,
): PeerActivityLine[] {
  const others = (presence?.people ?? []).filter((person) => !person.is_self);
  const name = (pin: string) => people.get(pin) ?? unnamed;
  const turns = others.flatMap((person) => {
    const activity = person.activity;
    if (activity === null || !names(activity.discussion, conversationId)) return [];
    const key = `agent-${person.pin}`;
    return [
      activity.waiting_for_owner
        ? { key, text: waitingForOwnerText(name(person.pin)) }
        : { key, counting: { name: name(person.pin), elapsedMs: activity.elapsed_ms } },
    ];
  });
  const typing = others.flatMap((person) =>
    person.typing !== null && names(person.typing.discussion, conversationId)
      ? [{ key: `typing-${person.pin}`, text: typingText(name(person.pin)) }]
      : [],
  );
  return [...turns, ...typing];
}

/** A counting turn's line at `now`, from a presence reading taken at `readAt`. */
export function countedText(turn: CountingTurn, readAt: number, now: number): string {
  return cookingText(turn.name, turn.elapsedMs + Math.max(0, now - readAt));
}
