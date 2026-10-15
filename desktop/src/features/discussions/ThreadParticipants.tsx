import { type CSSProperties, type ReactElement, useRef, useState } from "react";

import { initials } from "../collaboration/collaborationModel";
import { PersonCard } from "../collaboration/PersonCard";
import { personColorOf } from "../collaboration/personColor";
import { presentPerson } from "../collaboration/presenceModel";
import { usePresence } from "../collaboration/usePresence";
import type { Participant } from "./discussionModel";

/**
 * The people who have written in a shared discussion, as overlapping avatars in the thread's bar
 * (REQ-113.5). Each takes the person's colour, and a person who is present in the specification now
 * has the connected mark ("‹Name› · connected"). It reads presence itself (SPEC-018 §7.7), so a
 * presence notice re-renders this row and not the thread. Another person's avatar opens their card
 * (SPEC-018 REQ-115.4) when their device key is known; your own is not a control.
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
  const [card, setCard] = useState<string | null>(null);
  const anchor = useRef<HTMLElement | null>(null);
  const opened = participants.find(({ person }) => person.id === card)?.person;
  return (
    <span className="thread-participants" role="group" aria-label="People in this discussion">
      {participants.map(({ person, name }) => {
        const connected = presentPerson(presence, { isSelf: person.is_self, pin: person.pin }) !== null;
        const label = connected ? `${name} · connected` : name;
        const shared = {
          className: "thread-participant",
          title: label,
          "data-connected": connected || undefined,
          style: { "--person": `var(--person-${String(personColorOf(person, ownPin))})` } as CSSProperties,
        };
        if (person.is_self || person.pin === null) {
          return (
            <span key={person.id} role="img" aria-label={label} {...shared}>
              <span aria-hidden="true">{initials(name)}</span>
            </span>
          );
        }
        return (
          <button
            key={person.id}
            type="button"
            aria-label={label}
            aria-haspopup="dialog"
            aria-expanded={card === person.id}
            {...shared}
            onClick={(event) => {
              anchor.current = event.currentTarget;
              setCard(card === person.id ? null : person.id);
            }}
          >
            <span aria-hidden="true">{initials(name)}</span>
          </button>
        );
      })}
      {opened?.pin != null && (
        <PersonCard
          person={opened}
          pin={opened.pin}
          connected={presentPerson(presence, { isSelf: false, pin: opened.pin }) !== null}
          anchor={anchor}
          onClose={() => {
            setCard(null);
          }}
        />
      )}
    </span>
  );
}
