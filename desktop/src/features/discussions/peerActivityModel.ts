import type { PresenceStatus } from "../../generated/bindings";
import { workDuration } from "../agent/workLineModel";
import type { Sharing } from "../collaboration/useSharing";

/**
 * Other people's agent turns and typing in one shared discussion (SPEC-018 REQ-117, REQ-119), as
 * grey lines under the transcript where the answer will appear. The core decides what is shared;
 * this only words it.
 */

/** One line: who it is about (key pin) and its text. */
export interface PeerActivityLine {
  key: string;
  text: string;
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
 * The lines of `conversationId` from a presence reading taken at `readAt`, at `now`: each other
 * person's agent turn in it (counting on from its age at the reading), then each person typing in
 * it. This device's own person has none: your own agent shows its own working line.
 */
export function peerActivityLines(
  presence: PresenceStatus | null,
  conversationId: string,
  people: ReadonlyMap<string, string>,
  readAt: number,
  now: number,
): PeerActivityLine[] {
  const others = (presence?.people ?? []).filter((person) => !person.is_self);
  const name = (pin: string) => people.get(pin) ?? unnamed;
  const turns = others.flatMap((person) => {
    const activity = person.activity;
    if (activity === null || !names(activity.discussion, conversationId)) return [];
    const text = activity.waiting_for_owner
      ? waitingForOwnerText(name(person.pin))
      : cookingText(name(person.pin), activity.elapsed_ms + Math.max(0, now - readAt));
    return [{ key: `agent-${person.pin}`, text }];
  });
  const typing = others.flatMap((person) =>
    person.typing !== null && names(person.typing.discussion, conversationId)
      ? [{ key: `typing-${person.pin}`, text: typingText(name(person.pin)) }]
      : [],
  );
  return [...turns, ...typing];
}

/** Whether any line counts time, so the view ticks once a second only then. */
export function countsTime(presence: PresenceStatus | null, conversationId: string): boolean {
  return (presence?.people ?? []).some(
    (person) =>
      !person.is_self &&
      person.activity !== null &&
      !person.activity.waiting_for_owner &&
      names(person.activity.discussion, conversationId),
  );
}
