import type { PresenceStatus } from "../../generated/bindings";
import { personAgentLabel } from "./discussionModel";
import type { Sharing } from "../collaboration/useSharing";

/**
 * Other people's agent turns and typing in one shared discussion (SPEC-018 REQ-117, REQ-119). The
 * core decides what is shared; this only words it. An agent turn that cooks is shown in the
 * transcript where its answer will appear ({@link peerAgentTurns}); waiting for its owner and
 * typing are grey lines under the transcript ({@link peerActivityLines}).
 */

/** One grey line under the transcript: who it is about (key pin) and its text. */
export interface PeerActivityLine {
  key: string;
  text: string;
}

/**
 * Another person's agent cooking in the discussion: whose agent ("Alex's agent") and when its
 * turn started, from the turn's age the owner's device reported (`elapsed_ms`) at the reading,
 * rounded to the second so later readings of the same turn give the same instant.
 */
export interface PeerAgentTurn {
  key: string;
  name: string;
  startedAt: number;
}

/** The name of a person this view cannot name: presence named someone before their admission arrived. */
const unnamed = "Another person";

/** Q4: "‹Name›'s agent is waiting for ‹Name›". */
export function waitingForOwnerText(name: string): string {
  return `${name}’s agent is waiting for ${name}`;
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

/** The people of `presence` other than this device's own, which shows its own agent and typing. */
function others(presence: PresenceStatus | null) {
  return (presence?.people ?? []).filter((person) => !person.is_self);
}

/**
 * The agent turns other people's agents cook in `conversationId` at a presence reading taken at
 * `readAt`; a turn waiting for its owner does not cook ({@link peerActivityLines} words it).
 */
export function peerAgentTurns(
  presence: PresenceStatus | null,
  readAt: number,
  conversationId: string,
  people: ReadonlyMap<string, string>,
): PeerAgentTurn[] {
  return others(presence).flatMap((person) => {
    const activity = person.activity;
    if (activity === null || activity.waiting_for_owner || !names(activity.discussion, conversationId))
      return [];
    return [
      {
        key: person.pin,
        name: personAgentLabel({ label: people.get(person.pin) ?? unnamed }),
        startedAt: Math.round((readAt - activity.elapsed_ms) / 1000) * 1000,
      },
    ];
  });
}

/**
 * The grey lines of `conversationId` from a presence reading: each other person's agent that waits
 * for its owner, then each person typing in it.
 */
export function peerActivityLines(
  presence: PresenceStatus | null,
  conversationId: string,
  people: ReadonlyMap<string, string>,
): PeerActivityLine[] {
  const name = (pin: string) => people.get(pin) ?? unnamed;
  const waiting = others(presence).flatMap((person) => {
    const activity = person.activity;
    return activity !== null && activity.waiting_for_owner && names(activity.discussion, conversationId)
      ? [{ key: `agent-${person.pin}`, text: waitingForOwnerText(name(person.pin)) }]
      : [];
  });
  const typing = others(presence).flatMap((person) =>
    person.typing !== null && names(person.typing.discussion, conversationId)
      ? [{ key: `typing-${person.pin}`, text: typingText(name(person.pin)) }]
      : [],
  );
  return [...waiting, ...typing];
}
