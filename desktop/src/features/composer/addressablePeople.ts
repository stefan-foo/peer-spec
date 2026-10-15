import type { Message, PersonRef, ReplicaStatus } from "../../generated/bindings";

/**
 * The people a shared discussion's `@` list offers (REQ-114.3): everyone who wrote in it, then the
 * other members a joined specification reports, each once and never yourself. A host's share
 * reports its members by key pin only (`SharePerson` has no person identity), so on the host the
 * list holds the people who already wrote.
 */
export function addressablePeople(
  messages: ReadonlyArray<Pick<Message, "person">>,
  replica: Pick<ReplicaStatus, "people"> | null,
): PersonRef[] {
  const seen = new Set<string>();
  const people: PersonRef[] = [];
  for (const person of [
    ...messages.map((message) => message.person),
    ...(replica?.people ?? []).map((entry) => entry.person),
  ]) {
    if (person.is_self || seen.has(person.id)) continue;
    seen.add(person.id);
    people.push(person);
  }
  return people;
}
