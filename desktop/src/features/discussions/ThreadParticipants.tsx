import type { CSSProperties, ReactElement } from "react";

import { initials } from "../collaboration/collaborationModel";
import { personColorOf } from "../collaboration/personColor";
import { presentPerson } from "../collaboration/presenceModel";
import { usePresence } from "../collaboration/usePresence";
import type { Participant } from "./discussionModel";

/**
 * The people who have written in a shared discussion, as overlapping avatars in the thread's bar
 * (REQ-113.5). Each takes the person's colour, and a person who is present in the specification now
 * has the connected mark ("‹Name› · connected"). It reads presence itself (SPEC-018 §7.7), so a
 * presence notice re-renders this row and not the thread.
 */
export function ThreadParticipants({
  participants,
  specificationId,
  ownPin,
}: {
  participants: ReadonlyArray<Participant>;
  specificationId: string | null;
  /** This device's own key pin, for the own person's colour (see `personColorOf`). */
  ownPin: string | null;
}): ReactElement {
  const presence = usePresence(specificationId);
  return (
    <span className="thread-participants" role="group" aria-label="People in this discussion">
      {participants.map(({ person, name }) => {
        const connected = presentPerson(presence, { isSelf: person.is_self, pin: person.pin }) !== null;
        const label = connected ? `${name} · connected` : name;
        return (
          <span
            key={person.id}
            className="thread-participant"
            role="img"
            aria-label={label}
            title={label}
            data-connected={connected || undefined}
            style={{ "--person": `var(--person-${String(personColorOf(person, ownPin))})` } as CSSProperties}
          >
            <span aria-hidden="true">{initials(name)}</span>
          </span>
        );
      })}
    </span>
  );
}
