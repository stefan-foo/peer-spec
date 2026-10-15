import type { ReactElement } from "react";

import type { PersonRef } from "../../generated/bindings";
import { personStyle } from "../collaboration/Avatar";
import { avatarName, initials, personRefAvatar } from "../collaboration/collaborationModel";
import { presentPerson } from "../collaboration/presenceModel";
import { usePresence } from "../collaboration/usePresence";
import { useOwnKeyPin, useSavedDisplayName } from "../collaboration/useSharing";

/**
 * The people who have written in a shared discussion, as overlapping avatars in the thread's bar
 * (REQ-113.5). Each takes the person's colour, and a person who is present in the specification now
 * has the connected mark ("‹Name› · connected"). The person themselves shows under the name they gave
 * (their initials, "‹Name› (you)"), not as "You". It reads presence itself (SPEC-018 §7.7), so a
 * presence notice re-renders this row and not the thread.
 */
export function ThreadParticipants({
  participants,
  specificationId,
}: {
  participants: ReadonlyArray<PersonRef>;
  specificationId: string | null;
}): ReactElement {
  const presence = usePresence(specificationId);
  const selfName = useSavedDisplayName();
  const ownPin = useOwnKeyPin();
  return (
    <span className="thread-participants" role="group" aria-label="People in this discussion">
      {participants.map((person) => {
        const connected = presentPerson(presence, { isSelf: person.is_self, pin: person.pin }) !== null;
        const entry = personRefAvatar(person, person.pin, selfName, ownPin, connected, null);
        const who = avatarName(entry);
        const label = connected ? `${who} · connected` : who;
        return (
          <span
            key={person.id}
            className="thread-participant"
            role="img"
            aria-label={label}
            title={label}
            data-connected={connected || undefined}
            style={personStyle(entry.color)}
          >
            <span aria-hidden="true">{initials(entry.name)}</span>
          </span>
        );
      })}
    </span>
  );
}
