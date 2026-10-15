import { type ReactElement, type RefObject, useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";

import { Button } from "../../components";
import { useAnchoredOverlay, useDismissOnOutsidePress } from "../../components/anchoredOverlay";
import type { CodeContextStatus, ReplicaStatus } from "../../generated/bindings";
import { Avatar } from "./Avatar";
import { personFor } from "./codeContextModel";
import {
  avatarDetails,
  avatarName,
  canLeave,
  canReconnect,
  type GuestPerson,
  linkLabel,
  replicaRoleLabel,
} from "./collaborationModel";
import { type PersonCodeChoice, PersonCodeActions } from "./PersonCodeMenu";
import { type CheckoutRead, hasPersonCode } from "./personCodeModel";

import "./collaboration.css";

/**
 * The joined specification's popover under its title-bar trigger: the host's full label with the
 * link state, the people in the specification with their role and the file each views, and
 * Reconnect and Leave where the link state offers them. Another person whose branch or commit is
 * known has their code menu at the row's end ({@link PersonCodeActions}), acting on the guest's
 * linked checkout; without one it offers Link your checkout…. Escape, a press outside or the
 * trigger again closes it. The actions are the caller's; choosing one also closes the popover.
 */
export function GuestSharePopover({
  replica,
  people,
  context,
  busy,
  anchor,
  onReconnect,
  onLeave,
  onPersonCode,
  onClose,
}: {
  replica: ReplicaStatus;
  /** The people in the specification in the avatar order, each with the checkout when the core reported it. */
  people: ReadonlyArray<GuestPerson>;
  /** Everyone's code context, which the people's code menus act on; `null` while not known. */
  context: CodeContextStatus | null;
  busy: boolean;
  anchor: RefObject<HTMLElement | null>;
  onReconnect: () => void;
  onLeave: () => void;
  /** An entry of a person's code menu was chosen; the popover has closed. */
  onPersonCode: (choice: PersonCodeChoice) => void;
  onClose: () => void;
}): ReactElement {
  const popover = useRef<HTMLDivElement>(null);
  const titleId = useId();
  // The person whose code menu is open (by key), from its button or a right-click on the row.
  const [menuFor, setMenuFor] = useState<string | null>(null);
  // Known without asking the core: no checkout can be linked, or none is linked yet.
  const known: CheckoutRead | undefined = !replica.host_shares_repository
    ? { kind: "noRepository" }
    : replica.linked_checkout === null
      ? { kind: "read", checkout: { Unavailable: { reason: "NoLinkedCheckout" } } }
      : undefined;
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
        <span className="guest-popover-state">{linkLabel(replica.link)}</span>
      </div>
      <section className="share-section" aria-label="In this specification">
        <h3 className="share-section-title">In this specification</h3>
        <ul className="share-people">
          {people.map((person) => {
            const code = person.isSelf ? null : personFor(context, person);
            return (
              <li
                key={person.key}
                className="share-person"
                onContextMenu={(event) => {
                  if (code === null || !hasPersonCode(code)) return;
                  event.preventDefault();
                  setMenuFor(person.key);
                }}
              >
                <Avatar entry={person} />
                <span className="share-person-name">
                  {avatarName(person)}
                  <span className="share-person-detail" title={person.code ?? undefined}>
                    {avatarDetails(person).join(" · ")}
                  </span>
                </span>
                <span className="share-person-role">{replicaRoleLabel(person.role)}</span>
                <PersonCodeActions
                  specificationId={replica.specification_id}
                  person={code}
                  name={person.name}
                  open={menuFor === person.key}
                  known={known}
                  onOpenChange={(open) => {
                    setMenuFor(open ? person.key : null);
                  }}
                  onChoose={(choice) => {
                    choose(() => {
                      onPersonCode(choice);
                    });
                  }}
                />
              </li>
            );
          })}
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
