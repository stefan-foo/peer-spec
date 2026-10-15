import type { PresencePerson, PresenceStatus } from "../../generated/bindings";

/** Presence as interfaces match it (SPEC-018 §7.7); the core owns who is present. */

/**
 * Whether two presence readings say the same: the same version and the same people with the same
 * files and code. A reading equal to the held one keeps the held object, so its consumers do not
 * render again.
 */
export function samePresence(first: PresenceStatus | null, second: PresenceStatus | null): boolean {
  if (first === null || second === null) return first === second;
  return first.version === second.version && JSON.stringify(first.people) === JSON.stringify(second.people);
}

/**
 * The present entry of a person: this device's person (`isSelf`), else the person with the same
 * device key pin. Names are display only, so presence is never matched by name.
 */
export function presentPerson(
  presence: PresenceStatus | null,
  person: { isSelf: boolean; pin: string | null },
): PresencePerson | null {
  if (presence === null) return null;
  return (
    presence.people.find((present) =>
      person.isSelf ? present.is_self : !present.is_self && person.pin !== null && present.pin === person.pin,
    ) ?? null
  );
}
