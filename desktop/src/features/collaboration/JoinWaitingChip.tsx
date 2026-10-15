import type { ReactElement } from "react";

import { Button } from "../../components";
import { cancelPendingJoin, forgetJoin, usePendingJoin, waitingChipText } from "./pendingJoin";

import "./collaboration.css";

/**
 * The title bar's chip of a join in progress (SPEC-018 REQ-112.3): "Waiting for ‹Host› to admit you ·
 * ‹code›" with Cancel, so the Join dialog can close while the host decides. Once the host admits, the
 * joined specification opens and its "Shared by ‹Host›" control takes over; a failed join says so with
 * its reason in the tooltip and Dismiss. Nothing is drawn while no join is pending.
 */
export function JoinWaitingChip(): ReactElement | null {
  const pending = usePendingJoin();
  const chip = waitingChipText(pending);
  if (pending === null || chip === null) return null;
  const message = pending.view.kind === "failed" ? pending.view.message : chip.text;
  return (
    <span className="toolbar-group join-waiting">
      <span
        className="join-waiting-chip"
        role="status"
        data-failed={chip.failed || undefined}
        title={message}
      >
        <span className="join-waiting-dot" aria-hidden="true" />
        <span className="join-waiting-text">{chip.text}</span>
      </span>
      {chip.failed ? (
        <Button size="small" variant="borderless" onClick={forgetJoin}>
          Dismiss
        </Button>
      ) : (
        <Button
          size="small"
          variant="borderless"
          onClick={() => {
            cancelPendingJoin();
            forgetJoin();
          }}
        >
          Cancel
        </Button>
      )}
    </span>
  );
}
