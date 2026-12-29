import { type ReactElement, useRef, useState } from "react";

import type { PersonRef } from "../../generated/bindings";
import { personStyle } from "../collaboration/Avatar";
import { avatarName, initials, inRowOrder, personRefAvatar } from "../collaboration/collaborationModel";
import { PersonCard } from "../collaboration/PersonCard";
import { presentPerson } from "../collaboration/presenceModel";
import { usePresence } from "../collaboration/usePresence";
import { secondAgentColor } from "../collaboration/personColor";
import { useOwnKeyPin, useSavedDisplayName } from "../collaboration/useSharing";
import { modelName, type NamedModel } from "./transcriptMarkup";

/** The discussion's second agent in the thread's bar, in the colour of its messages; it is there also when it says nothing. */
export function SecondAgentAvatar({
  model,
  names,
  ownPin,
}: {
  model: NamedModel;
  names: ReadonlyMap<string, string>;
  ownPin: string | null;
}): ReactElement {
  const name = modelName(model, names);
  const label = `${name} · second agent`;
  return (
    <span className="thread-participants">
      <span
        className="thread-participant"
        role="img"
        aria-label={label}
        title={label}
        style={personStyle(secondAgentColor(ownPin))}
      >
        <span aria-hidden="true">{initials(name).slice(0, 1)}</span>
      </span>
    </span>
  );
}

/**
 * The people who have written in a shared discussion, as overlapping avatars in the thread's bar
 * (REQ-113.5), in the title bar's order (`inRowOrder`: present now, then not, then the person
 * themselves). Each takes the person's colour; a person who is present in the specification now has
 * the connected mark ("‹Name› · connected") and one who is not is greyed. The person themselves shows under the name they gave
 * (their initials, "‹Name› (you)"), not as "You". It reads presence itself (SPEC-018 §7.7), so a
 * presence notice re-renders this row and not the thread. Another person's avatar opens their card
 * (SPEC-018 REQ-115.4) when their device key is known; your own is not a control.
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
  const [card, setCard] = useState<string | null>(null);
  const anchor = useRef<HTMLElement | null>(null);
  const opened = participants.find((person) => person.id === card);
  const entries = inRowOrder(
    participants.map((person) => {
      const connected = presentPerson(presence, { isSelf: person.is_self, pin: person.pin }) !== null;
      return { ...personRefAvatar(person, person.pin, selfName, ownPin, connected, null), person };
    }),
  );
  return (
    <span className="thread-participants" role="group" aria-label="People in this discussion">
      {entries.map((entry) => {
        const { person, connected } = entry;
        const who = avatarName(entry);
        const label = connected ? `${who} · connected` : who;
        const shared = {
          className: "thread-participant",
          title: label,
          "data-connected": connected,
          "data-self": person.is_self || undefined,
          style: personStyle(entry.color),
        };
        if (person.is_self || person.pin === null) {
          return (
            <span key={person.id} role="img" aria-label={label} {...shared}>
              <span aria-hidden="true">{initials(entry.name)}</span>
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
            <span aria-hidden="true">{initials(entry.name)}</span>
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
