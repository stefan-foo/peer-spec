import { type ReactElement, type RefObject, useCallback, useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";

import { Button, InlineNotice } from "../../components";
import { useAnchoredOverlay, useDismissOnOutsidePress } from "../../components/anchoredOverlay";
import type { PresenceStatus, ShareStatus } from "../../generated/bindings";
import { Avatar } from "./Avatar";
import { personMeta, visibleNearby } from "./joinRequestModel";
import { presentPerson } from "./presenceModel";
import { PendingRequests } from "./ShareSections";
import { type InviteCopy, useShareActions } from "./useShareActions";

import "./collaboration.css";

/**
 * The people popover of a shared specification (SPEC-018 REQ-111.2, .3, REQ-112.4), opened from the
 * Share button while people ask to join: the requests with the comparison code in the request itself
 * and Admit, Decline and a role; the people in the specification with their role and the file they
 * view; Copy invite link; Share settings, which opens the Share dialog; and "Visible nearby" while
 * the share is advertised. The actions are the Share dialog's ({@link useShareActions}). Escape, a
 * press outside or the Share button again closes it.
 */
export function PeoplePopover({
  specificationId,
  share,
  presence,
  hostName,
  anchor,
  reload,
  onClose,
  onSettings,
}: {
  specificationId: string;
  share: ShareStatus;
  presence: PresenceStatus | null;
  hostName: string;
  anchor: RefObject<HTMLElement | null>;
  reload: () => void;
  onClose: () => void;
  onSettings: () => void;
}): ReactElement {
  const actions = useShareActions(specificationId, reload);
  const popover = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const [copied, setCopied] = useState<InviteCopy | null>(null);
  const close = useCallback(() => {
    onClose();
  }, [onClose]);
  useDismissOnOutsidePress(true, popover, anchor, close);
  useAnchoredOverlay(true, popover, anchor, "end", 6);
  // Opened by an explicit action (the Share button, Review), so it takes the focus.
  useEffect(() => {
    popover.current?.focus();
  }, []);
  const self = presentPerson(presence, { isSelf: true, pin: null });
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
            <Avatar
              entry={{
                key: "self",
                pin: null,
                name: hostName,
                isSelf: true,
                connected: true,
                openFile: self?.open_file ?? null,
              }}
            />
            <span className="share-person-name">{hostName}</span>
            <span className="share-person-role">Owner</span>
          </li>
          {share.people.map((person) => {
            const present = presentPerson(presence, { isSelf: false, pin: person.pin });
            return (
              <li key={person.pin} className="share-person">
                <Avatar
                  entry={{
                    key: person.pin,
                    pin: person.pin,
                    name: person.label,
                    isSelf: false,
                    connected: present !== null,
                    openFile: present?.open_file ?? null,
                  }}
                />
                <span className="share-person-name">{person.label}</span>
                <span className="share-person-role">{personMeta(person, presence)}</span>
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
