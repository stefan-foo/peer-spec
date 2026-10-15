import { type ReactElement, type RefObject, useEffect, useId, useRef } from "react";
import { createPortal } from "react-dom";

import { Button } from "../../components";
import { useAnchoredOverlay, useDismissOnOutsidePress } from "../../components/anchoredOverlay";
import type { ReplicaStatus } from "../../generated/bindings";
import { Avatar } from "./Avatar";
import {
  avatarDetails,
  avatarName,
  canLeave,
  canReconnect,
  type GuestPerson,
  linkNote,
  replicaRoleLabel,
} from "./collaborationModel";

import "./collaboration.css";

/**
 * The joined specification's popover under its title-bar trigger: the host's full label and the
 * person's own role, what the link state means, the people in the specification with the file each
 * views, and Reconnect and Leave where the link state offers them. Escape, a press outside or the
 * trigger again closes it. The actions are the caller's; choosing one also closes the popover.
 */
export function GuestSharePopover({
  replica,
  people,
  busy,
  anchor,
  onReconnect,
  onLeave,
  onClose,
}: {
  replica: ReplicaStatus;
  /** The people in the specification in the avatar order, each with the checkout when the core reported it. */
  people: ReadonlyArray<GuestPerson>;
  busy: boolean;
  anchor: RefObject<HTMLElement | null>;
  onReconnect: () => void;
  onLeave: () => void;
  onClose: () => void;
}): ReactElement {
  const popover = useRef<HTMLDivElement>(null);
  const titleId = useId();
  useDismissOnOutsidePress(true, popover, anchor, onClose);
  useAnchoredOverlay(true, popover, anchor, "end", 6);
  // Opened by an explicit action (the trigger), so it takes the focus.
  useEffect(() => {
    popover.current?.focus();
  }, []);
  // Choosing an action ends the popover and returns the focus to the trigger; the caller runs the action.
  const choose = (action: () => void) => {
    action();
    onClose();
    anchor.current?.focus();
  };
  const reconnect = canReconnect(replica.link);
  const leave = canLeave(replica.link);
  return createPortal(
    <div
      ref={popover}
      className="people-popover guest-popover"
      role="dialog"
      aria-labelledby={titleId}
      data-tauri-drag-region="false"
      tabIndex={-1}
      onKeyDown={(event) => {
        if (event.key === "Escape" && !event.defaultPrevented) {
          event.preventDefault();
          event.stopPropagation();
          onClose();
          anchor.current?.focus();
        }
      }}
    >
      <div className="guest-popover-head">
        <span id={titleId} className="people-popover-title">
          Shared by {replica.host_label}
        </span>
        <span className="guest-popover-note">You are a {replica.role.toLowerCase()}</span>
        <span className="guest-popover-note">{linkNote(replica.link)}</span>
      </div>
      <section className="share-section" aria-label="In this specification">
        <h3 className="share-section-title">In this specification</h3>
        <ul className="share-people">
          {people.map((person) => (
            <li key={person.key} className="share-person">
              <Avatar entry={person} />
              <span className="share-person-name">
                {avatarName(person)}
                <span className="share-person-detail">{avatarDetails(person).join(" · ")}</span>
              </span>
              <span className="share-person-role">{replicaRoleLabel(person.role)}</span>
            </li>
          ))}
        </ul>
      </section>
      {(reconnect || leave) && (
        <div className="guest-popover-actions">
          {reconnect && (
            <Button
              size="small"
              disabled={busy}
              onClick={() => {
                choose(onReconnect);
              }}
            >
              Reconnect
            </Button>
          )}
          {leave && (
            <Button
              size="small"
              variant="destructive"
              disabled={busy}
              onClick={() => {
                choose(onLeave);
              }}
            >
              Leave
            </Button>
          )}
        </div>
      )}
    </div>,
    document.body,
  );
}
