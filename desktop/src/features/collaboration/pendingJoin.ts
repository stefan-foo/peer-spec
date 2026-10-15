import { useEffect, useRef } from "react";

import { ValueStore, useStoreValue } from "../../app/valueStore";
import type { JoinId } from "../../generated/bindings";
import { cancelJoin, joinStatus } from "../../ipc/collaboration";
import { describeFailure } from "../../ipc/host";
import { type JoinView, joinSettled, joinView } from "./collaborationModel";

/**
 * The join this window started and where it is (SPEC-018 REQ-112.3). It outlives the Join dialog:
 * after Join the dialog may close, and the title bar's waiting chip shows the join until the host
 * admits or declines. The core owns the join; this only remembers which one the window follows and
 * its last reported status.
 */
export interface PendingJoin {
  id: JoinId;
  /** The host's name when the person chose a nearby listing; none for an invitation link. */
  hostName: string | null;
  view: JoinView;
}

/** The window's one pending join, or `null`. One store per window (each window is its own document). */
export const pendingJoinStore = new ValueStore<PendingJoin | null>(null);

/** How often a join in progress is read. */
const joinPollMilliseconds = 500;

/** Starts following `id`: the dialog and the chip show it from now on. */
export function followJoin(id: JoinId, hostName: string | null): void {
  pendingJoinStore.set({ id, hostName, view: { kind: "connecting" } });
}

/** Forgets the followed join (Back after a failure, Dismiss, or the join completed). */
export function forgetJoin(): void {
  pendingJoinStore.set(null);
}

/** Cancels the followed join in the core ("Cancel", "Codes differ"); the next status reports it. */
export function cancelPendingJoin(): void {
  const pending = pendingJoinStore.get();
  if (pending === null) return;
  cancelJoin(pending.id).catch((error: unknown) => {
    setView(pending.id, { kind: "failed", message: describeFailure(error), cancelled: false });
  });
}

function setView(id: JoinId, view: JoinView): void {
  pendingJoinStore.update((held) => (held === null || held.id !== id ? held : { ...held, view }));
}

/** The window's pending join; renders again when it changes. */
export function usePendingJoin(): PendingJoin | null {
  return useStoreValue(pendingJoinStore, (value) => value);
}

/**
 * Follows the window's pending join with `join_status` until it settles, wherever it is shown. Mount
 * it once per window. Joined is reported once through `onJoined` (the window opens the joined
 * specification) and the join is forgotten; a failed or cancelled join stays until the person goes
 * back or dismisses it.
 */
export function usePendingJoinFollower(onJoined: (specificationId: string) => void): void {
  const pending = usePendingJoin();
  const latestJoined = useRef(onJoined);
  useEffect(() => {
    latestJoined.current = onJoined;
  });
  const id = pending !== null && !joinSettled(pending.view) ? pending.id : null;
  useEffect(() => {
    if (id === null) return;
    let current = true;
    let timer: number | undefined;
    const poll = () => {
      joinStatus(id).then(
        (status) => {
          if (!current) return;
          const next = joinView(status);
          setView(id, next);
          if (next.kind === "joined") {
            latestJoined.current(next.specificationId);
            forgetJoin();
            return;
          }
          if (!joinSettled(next)) timer = window.setTimeout(poll, joinPollMilliseconds);
        },
        (error: unknown) => {
          if (current) setView(id, { kind: "failed", message: describeFailure(error), cancelled: false });
        },
      );
    };
    poll();
    return () => {
      current = false;
      window.clearTimeout(timer);
    };
  }, [id]);
}

/**
 * The title-bar chip's wording of a pending join: "Waiting for ‹Host›" and the `code` to compare while a
 * Secured host compares it, "Connecting to ‹Host›…" before, "Joining…" once admitted, and the failure;
 * `title` says it in full ("Waiting for ‹Host› to admit you · ‹code›"). `null` when nothing is shown
 * (no join, joined, or cancelled).
 */
export function waitingChipText(
  pending: PendingJoin | null,
): { text: string; code: string | null; title: string; failed: boolean } | null {
  if (pending === null) return null;
  const host = pending.hostName ?? "the host";
  const { view } = pending;
  switch (view.kind) {
    case "connecting": {
      const text = `Connecting to ${host}…`;
      return { text, code: null, title: text, failed: false };
    }
    case "compare":
      return {
        text: `Waiting for ${host}`,
        code: view.code,
        title: `Waiting for ${host} to admit you · ${view.code}`,
        failed: false,
      };
    case "waiting": {
      const text = `Joining ${pending.hostName === null ? "the" : `${host}'s`} specification…`;
      return { text, code: null, title: text, failed: false };
    }
    case "joined":
      return null;
    case "failed":
      return view.cancelled
        ? null
        : { text: "Could not join", code: null, title: view.message, failed: true };
  }
}
