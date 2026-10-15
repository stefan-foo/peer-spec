import { type ReactElement, type RefObject, useCallback, useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";

import { Button, InlineNotice } from "../../components";
import { useAnchoredOverlay, useDismissOnOutsidePress } from "../../components/anchoredOverlay";
import type { CodeContextStatus, ShareStatus } from "../../generated/bindings";
import { Avatar } from "./Avatar";
import { personFor } from "./codeContextModel";
import { personAvatar, selfAvatar } from "./collaborationModel";
import { useJoinRequests } from "./JoinRequests";
import { personMeta, visibleNearby } from "./joinRequestModel";
import { presentPerson } from "./presenceModel";
import { type PersonCodeChoice, PersonCodeActions } from "./PersonCodeMenu";
import { hasPersonCode } from "./personCodeModel";
import { PendingRequests } from "./ShareSections";
import { type InviteCopy, useShareActions } from "./useShareActions";
import { usePresence } from "./usePresence";
import { useOwnKeyPin, useSavedDisplayName } from "./useSharing";

import "./collaboration.css";

/**
 * The people popover of a shared specification (SPEC-018 REQ-111.2, .3, REQ-112.4), opened from the
 * Share button while people ask to join: the requests with the comparison code in the request itself
 * and Admit, Decline and a role; the people in the specification with their role and the file they
 * view; Copy invite link; Share settings, which opens the Share dialog; and "Visible nearby" while
 * the share is advertised. The actions are the Share dialog's ({@link useShareActions}). A person
 * whose branch or commit is known has their code menu at the row's end ({@link PersonCodeActions}).
 * Escape, a press outside or the Share button again closes it.
 */
export function PeoplePopover({
  specificationId,
  share,
  context,
  anchor,
  reload,
  onClose,
  onSettings,
  onPersonCode,
}: {
  specificationId: string;
  share: ShareStatus;
  /** Everyone's code context, which the people's code menus act on; `null` while not known. */
  context: CodeContextStatus | null;
  anchor: RefObject<HTMLElement | null>;
  reload: () => void;
  onClose: () => void;
  onSettings: () => void;
  /** An entry of a person's code menu was chosen; the popover has closed. */
  onPersonCode: (choice: PersonCodeChoice) => void;
}): ReactElement {
  const actions = useShareActions(specificationId, reload);
  const presence = usePresence(specificationId);
  const selfName = useSavedDisplayName();
  const ownPin = useOwnKeyPin();
  const { peopleShown } = useJoinRequests();
  const popover = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const [copied, setCopied] = useState<InviteCopy | null>(null);
  // The person whose code menu is open (by key pin), from its button or a right-click on the row.
  const [menuFor, setMenuFor] = useState<string | null>(null);
  const close = useCallback(() => {
    onClose();
  }, [onClose]);
  useDismissOnOutsidePress(true, popover, anchor, close);
  useAnchoredOverlay(true, popover, anchor, "end", 6);
  // Opened by an explicit action (the Share button, Review), so it takes the focus.
  useEffect(() => {
    popover.current?.focus();
  }, []);
  // Admit and Decline remove their row with the focused button, which leaves the focus nowhere;
  // it returns to the popover so that Escape still closes it.
  useEffect(() => {
    if (document.activeElement === null || document.activeElement === document.body) {
      popover.current?.focus();
    }
  }, [share.pending]);
  // The requests are in the popover, so their toasts must not cover it.
  useEffect(() => peopleShown(specificationId), [peopleShown, specificationId]);
  const self = selfAvatar(
    selfName,
    ownPin,
    true,
    presentPerson(presence, { isSelf: true, pin: null })?.open_file ?? null,
  );
  return createPortal(
    <div
      ref={popover}
      className="people-popover"
      role="dialog"
      aria-labelledby={titleId}
      data-tauri-drag-region="false"
      tabIndex={-1}
      onKeyDown={(event) => {
        if (event.key === "Escape" && !event.defaultPrevented) {
          event.preventDefault();
          event.stopPropagation();
          close();
          anchor.current?.focus();
        }
      }}
    >
      <div className="people-popover-head">
        <span id={titleId} className="people-popover-title">
          People
        </span>
        <Button size="small" variant="borderless" onClick={onSettings}>
          Share settings…
        </Button>
      </div>
      <PendingRequests
        requests={share.pending}
        busy={actions.busy}
        onShowCode={actions.showCode}
        onAdmit={actions.admit}
        onDecline={actions.decline}
      />
      <section className="share-section" aria-label="In this specification">
        <h3 className="share-section-title">In this specification</h3>
        <ul className="share-people">
          <li className="share-person">
            <Avatar entry={self} />
            <span className="share-person-name">{self.name}</span>
            <span className="share-person-role">Owner</span>
            <span className="share-person-actions" />
          </li>
          {share.people.map((person) => {
            const present = presentPerson(presence, { isSelf: false, pin: person.pin });
            const code = personFor(context, { isSelf: false, pin: person.pin });
            return (
              <li
                key={person.pin}
                className="share-person"
                onContextMenu={(event) => {
                  if (code === null || !hasPersonCode(code)) return;
                  event.preventDefault();
                  setMenuFor(person.pin);
                }}
              >
                <Avatar entry={personAvatar(person, present !== null, present?.open_file ?? null)} />
                <span className="share-person-name">{person.label}</span>
                <span className="share-person-role">{personMeta(person, presence)}</span>
                <PersonCodeActions
                  specificationId={specificationId}
                  person={code}
                  name={person.label}
                  open={menuFor === person.pin}
                  onOpenChange={(open) => {
                    setMenuFor(open ? person.pin : null);
                  }}
                  onChoose={(choice) => {
                    close();
                    anchor.current?.focus();
                    onPersonCode(choice);
                  }}
                />
              </li>
            );
          })}
        </ul>
      </section>
      {actions.failure !== null && <InlineNotice>{actions.failure}</InlineNotice>}
      <div className="people-popover-foot">
        <Button
          size="small"
          disabled={actions.busy}
          onClick={() => {
            setCopied(null);
            void actions.copyInvite().then(setCopied);
          }}
        >
          Copy invite link
        </Button>
        <span className="share-invite-status" role="status">
          {copied === "copied" && "Copied"}
          {copied === "failed" && "Could not copy"}
        </span>
        {visibleNearby(share) && <span className="people-popover-chip">Visible nearby</span>}
      </div>
    </div>,
    document.body,
  );
}
