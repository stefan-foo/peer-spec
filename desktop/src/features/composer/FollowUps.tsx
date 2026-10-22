import { type ReactElement, useCallback, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useCoalescedRead } from "../../app/useCoalescedRead";
import { pluralize } from "../../components";
import type {
  FollowUp,
  FollowUpHoldReason,
  FollowUpList as FollowUpListModel,
} from "../../generated/bindings";
import { listFollowUps, removeFollowUp, sendFollowUpNow } from "../../ipc/followUps";
import { describeFailure, failureCode } from "../../ipc/host";
import { instructionExcerpt } from "../editing/editingModel";
import { type PendingItem, type PendingItemAction, PendingItemList } from "../editing/PendingRequests";
import { failureWording } from "./submitFlow";

/** What the badge of a held follow-up says. */
function holdLabel(reason: FollowUpHoldReason): string {
  switch (reason) {
    case "TurnStopped":
      return "Held: turn stopped";
    case "TurnFailed":
      return "Held: turn failed";
    case "QuestionPending":
      return "Held: the agent asked a question";
    case "Restarted":
      return "Held: app restarted";
    case "DeliveryRefused":
      return "Held: not sent";
  }
}

/** What a follow-up shows of its attachments: their number, or nothing without any. */
function attachmentSummary(followUp: FollowUp): string | null {
  const { length } = followUp.attachments;
  return length === 0 ? null : pluralize(length, "file");
}

/**
 * A discussion's follow-ups as pending items above its composer (SPEC-008 D42): what waits for the
 * running turn to end, what Steer is sending into it (SPEC-016 DD-13a), and what the core held
 * (a stopped or failed turn, a question, a restart, a refused delivery). **Edit** takes one back
 * into the composer; **Steer** sends one into the running turn at its next step and
 * **Send now** sends one when no turn runs; **Remove** drops it. A row being sent
 * cannot be changed until the agent takes it (it then leaves the list as a posted message) or it
 * returns. Renders nothing without follow-ups.
 */
export function FollowUpList({
  followUps,
  running,
  steerUnavailable,
  busy,
  onEdit,
  onSendNow,
  onRemove,
}: {
  followUps: readonly FollowUp[];
  /** The discussion's own turn is running, so every row's action steers it. */
  running: boolean;
  /** Why the running turn takes no messages (or is stopping): Steer is disabled with this as its tooltip. */
  steerUnavailable: string | null;
  busy: boolean;
  onEdit: (followUp: FollowUp) => void;
  onSendNow: (followUp: FollowUp) => void;
  onRemove: (followUp: FollowUp) => void;
}): ReactElement | null {
  const items: PendingItem[] = followUps.map((followUp) => {
    // A follow-up of only attachments is named by its files.
    const text =
      followUp.body.trim() === "" ? followUp.attachments.map((item) => item.name).join(", ") : followUp.body;
    const excerpt = instructionExcerpt(text, 30);
    const attachments = attachmentSummary(followUp);
    const sending = followUp.state === "Sending";
    const held = typeof followUp.state === "object" ? followUp.state.Held : null;
    // While the turn runs every row, waiting or held, can only steer it (DD-13a).
    const steers = running;
    // The core does not hand attachments to a running turn; they go with the message when the turn ends.
    const attachmentsHold = steers && attachments !== null;
    const sendingTitle = "Being sent into the running turn";
    const actions: PendingItemAction[] = [
      {
        label: `Edit follow-up “${excerpt}”`,
        title: sending ? sendingTitle : "Take this follow-up back into the composer",
        kind: "icon",
        icon: "rename",
        disabled: sending,
        onSelect: () => {
          onEdit(followUp);
        },
      },
      {
        label: steers ? `Steer with follow-up “${excerpt}”` : `Send follow-up “${excerpt}” now`,
        title: sending
          ? sendingTitle
          : steers
            ? attachmentsHold
              ? "Attachments can’t steer a running turn; this follow-up is sent when the turn ends"
              : (steerUnavailable ?? "Steer the running turn with this follow-up at its next step")
            : "Send this follow-up now",
        kind: "text",
        text: steers ? "Steer" : "Send now",
        disabled: sending || attachmentsHold || (steers && steerUnavailable !== null),
        onSelect: () => {
          onSendNow(followUp);
        },
      },
      {
        label: `Remove follow-up “${excerpt}”`,
        title: sending ? sendingTitle : "Remove this follow-up; nothing is sent",
        kind: "icon",
        icon: "close",
        disabled: sending,
        onSelect: () => {
          onRemove(followUp);
        },
      },
    ];
    const status = sending ? "Sending" : held === null ? `Queued · ${followUp.mode}` : holdLabel(held.reason);
    return {
      id: followUp.id,
      text,
      status: attachments === null ? status : `${status} · ${attachments}`,
      ...(held === null ? {} : { badge: { detail: held.detail } }),
      actions,
    };
  });
  return <PendingItemList label="Follow-ups" items={items} busy={busy} />;
}

/** A discussion's follow-ups as last read, the actions on them and why one failed. */
export interface FollowUpsState {
  followUps: readonly FollowUp[];
  /** Why the discussion's running turn takes no messages, as the core reported with the list. */
  steerUnavailable: string | null;
  failure: string | null;
  /** How the failure is shown: a Steer the turn could not take yet is a notice, not an error. */
  failureSeverity: "error" | "information";
  busy: boolean;
  remove: (followUp: FollowUp) => void;
  sendNow: (followUp: FollowUp) => void;
  dismissFailure: () => void;
}

/**
 * Follows a discussion's follow-ups: reads them (`list_follow_ups`) and reads again on every
 * `FollowUpsChanged` notice for the discussion; nothing polls. Reads are coalesced
 * (`useCoalescedRead`). Remove and Send now act at the displayed version; a refusal is shown and the list is
 * read again.
 */
export function useFollowUps(conversationId: string | null): FollowUpsState {
  const [state, setState] = useState<{ conversationId: string; list: FollowUpListModel } | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [failureSeverity, setFailureSeverity] = useState<"error" | "information">("error");
  const [busy, setBusy] = useState(false);
  const read = useCoalescedRead(conversationId, entityKeys.followUps, async (id, isCurrent) => {
    try {
      const list = await listFollowUps(id);
      if (isCurrent()) setState({ conversationId: id, list });
    } catch (error: unknown) {
      if (isCurrent()) setFailure(`Follow-ups could not be read: ${describeFailure(error)}`);
    }
  });

  const act = useCallback(
    (action: () => Promise<unknown>, what: string, refusalIsNotice: boolean) => {
      setBusy(true);
      setFailure(null);
      action().then(
        () => {
          setBusy(false);
        },
        (error: unknown) => {
          setBusy(false);
          setFailureSeverity(refusalIsNotice && failureCode(error) === "conflict" ? "information" : "error");
          setFailure(`${what}: ${failureWording(error)}`);
          read();
        },
      );
    },
    [read],
  );

  const list = conversationId !== null && state?.conversationId === conversationId ? state.list : null;
  return {
    followUps: list?.follow_ups ?? [],
    steerUnavailable: list?.steer_unavailable ?? null,
    failure,
    failureSeverity,
    busy,
    remove: (followUp) => {
      act(() => removeFollowUp(followUp.id, followUp.version), "The follow-up was not removed", false);
    },
    sendNow: (followUp) => {
      act(() => sendFollowUpNow(followUp.id, followUp.version), "The follow-up was not sent", true);
    },
    dismissFailure: () => {
      setFailure(null);
    },
  };
}
