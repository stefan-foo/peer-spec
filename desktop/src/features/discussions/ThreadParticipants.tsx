import type { CSSProperties, ReactElement } from "react";

import { initials } from "../collaboration/collaborationModel";
import { personColorOf } from "../collaboration/personColor";
import type { Participant } from "./discussionModel";

/**
 * The people who have written in a shared discussion, as overlapping avatars in the thread's bar
 * (REQ-113.5). Each takes the person's colour. Presence (SPEC-018 T3) belongs here: the avatar
 * gains a connected mark and its name a tooltip line, without changing the row's structure.
 */
export function ThreadParticipants({
  participants,
  pins,
}: {
  participants: ReadonlyArray<Participant>;
  /** Key pins by person identifier, for the person colours (see `personColorOf`). */
  pins: ReadonlyMap<string, string>;
}): ReactElement {
  return (
    <span className="thread-participants" role="group" aria-label="People in this discussion">
      {participants.map(({ person, name }) => (
        <span
          key={person.id}
          className="thread-participant"
          role="img"
          aria-label={name}
          title={name}
          style={{ "--person": `var(--person-${String(personColorOf(person, pins))})` } as CSSProperties}
        >
          <span aria-hidden="true">{initials(name)}</span>
        </span>
      ))}
    </span>
  );
}
