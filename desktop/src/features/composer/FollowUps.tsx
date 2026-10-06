import { type ReactElement, useCallback, useEffect, useRef, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import type { FollowUp, FollowUpHoldReason } from "../../generated/bindings";
import { listFollowUps, removeFollowUp, sendFollowUpNow } from "../../ipc/followUps";
import { describeFailure } from "../../ipc/host";
import { instructionExcerpt } from "../editing/editingModel";
import { type PendingItem, type PendingItemAction, PendingItemList } from "../editing/PendingRequests";
import { failureWording } from "./submitFlow";

/** What the badge of a held follow-up says. */
export function holdLabel(reason: FollowUpHoldReason): string {
  switch (reason) {
    case "TurnStopped":
      return "Held: turn stopped";
    case "TurnFailed":
      return "Held: turn failed";
    case "QuestionPending":
      return "Held: Codex asked a question";
    case "Restarted":
      return "Held: app restarted";
    case "DeliveryRefused":
      return "Held: not sent";
  }
}

/**
 * A discussion's follow-ups as pending items above its composer (SPEC-008 D42): what waits for the
 * running turn to end, and what the core held (a stopped or failed turn, a question, a restart, a
 * refused delivery). **Edit** takes one back into the composer; **Steer now** sends a waiting one
 * into the running turn and **Send now** sends a held one (or any, when no turn runs); **Remove**
 * drops it. Renders nothing without follow-ups.
 */
export function FollowUpList({
  followUps,
  running,
  busy,
  onEdit,
  onSendNow,
  onRemove,
}: {
  followUps: readonly FollowUp[];
  /** The discussion's own turn is running, so Send now steers it. */
  running: boolean;
  busy: boolean;
  onEdit: (followUp: FollowUp) => void;
  onSendNow: (followUp: FollowUp) => void;
  onRemove: (followUp: FollowUp) => void;
}): ReactElement | null {
  const items: PendingItem[] = followUps.map((followUp) => {
    const excerpt = instructionExcerpt(followUp.body, 30);
    const held = followUp.state === "Waiting" ? null : followUp.state.Held;
    const steers = running && held === null;
    const actions: PendingItemAction[] = [
      {
        label: `Edit follow-up “${excerpt}”`,
        title: "Take this follow-up back into the composer",
        icon: "rename",
        onSelect: () => {
          onEdit(followUp);
        },
      },
      {
        label: steers ? `Steer now with follow-up “${excerpt}”` : `Send follow-up “${excerpt}” now`,
        title: steers ? "Send this follow-up into the running turn now" : "Send this follow-up now",
        text: steers ? "Steer now" : "Send now",
        onSelect: () => {
          onSendNow(followUp);
        },
      },
      {
        label: `Remove follow-up “${excerpt}”`,
        title: "Remove this follow-up; nothing is sent",
        icon: "close",
        onSelect: () => {
          onRemove(followUp);
        },
      },
    ];
    return {
      id: followUp.id,
      text: followUp.body,
      status: held === null ? `Queued · ${followUp.mode}` : holdLabel(held.reason),
      held: held !== null,
      ...(held?.detail === null || held?.detail === undefined ? {} : { statusDetail: held.detail }),
      actions,
    };
  });
  return <PendingItemList label="Follow-ups" items={items} busy={busy} />;
}

/** A discussion's follow-ups as last read, the actions on them and why one failed. */
export interface FollowUpsState {
  followUps: readonly FollowUp[];
  failure: string | null;
  busy: boolean;
  remove: (followUp: FollowUp) => void;
  sendNow: (followUp: FollowUp) => void;
  dismissFailure: () => void;
}

/**
 * Follows a discussion's follow-ups: reads them (`list_follow_ups`) and reads again on every
 * `FollowUpsChanged` notice for the discussion; nothing polls. Reads are coalesced as the run
 * reads are. Remove and Send now act at the displayed version; a refusal is shown and the list is
 * read again.
 */
export function useFollowUps(conversationId: string | null): FollowUpsState {
  const { cache, ready } = useWorkbenchData();
  const [state, setState] = useState<{ conversationId: string; followUps: FollowUp[] } | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const target = useRef<string | null>(null);
  const flight = useRef<{ again: boolean } | null>(null);

  const read = useCallback(async () => {
    if (flight.current !== null) {
      flight.current.again = true;
      return;
    }
    const mine = { again: false };
    const noticeArrived = (): boolean => mine.again;
    flight.current = mine;
    try {
      for (;;) {
        mine.again = false;
        const id = target.current;
        if (id === null) break;
        try {
          const list = await listFollowUps(id);
          if (target.current === id) setState({ conversationId: id, followUps: list.follow_ups });
        } catch (error: unknown) {
          if (target.current === id) setFailure(`Follow-ups could not be read: ${describeFailure(error)}`);
        }
        if (!noticeArrived()) break;
      }
    } finally {
      flight.current = null;
    }
  }, []);

  useEffect(() => {
    target.current = conversationId;
    if (!ready || conversationId === null) return;
    void read();
    const unsubscribe = cache.subscribe(entityKeys.followUps(conversationId), () => {
      void read();
    });
    return () => {
      unsubscribe();
      target.current = null;
    };
  }, [cache, ready, conversationId, read]);

  const act = useCallback(
    (action: () => Promise<unknown>, what: string) => {
      setBusy(true);
      setFailure(null);
      action().then(
        () => {
          setBusy(false);
        },
        (error: unknown) => {
          setBusy(false);
          setFailure(`${what}: ${failureWording(error)}`);
          void read();
        },
      );
    },
    [read],
  );

  const followUps =
    conversationId !== null && state?.conversationId === conversationId ? state.followUps : [];
  return {
    followUps,
    failure,
    busy,
    remove: (followUp) => {
      act(() => removeFollowUp(followUp.id, followUp.version), "The follow-up was not removed");
    },
    sendNow: (followUp) => {
      act(() => sendFollowUpNow(followUp.id, followUp.version), "The follow-up was not sent");
    },
    dismissFailure: () => {
      setFailure(null);
    },
  };
}
