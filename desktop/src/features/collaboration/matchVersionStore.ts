import { useSyncExternalStore } from "react";

import type { LocalCode, PersonContext } from "../../generated/bindings";
import type { MatchRoute } from "./matchVersionModel";

/** A chosen way onto another person's version, with this device's code as it was when chosen. */
export interface MatchRequest {
  specificationId: string;
  person: PersonContext;
  route: MatchRoute;
  /** This device's own code context. */
  you: PersonContext;
  local: LocalCode;
}

/** How to go back after a match: switch the checkout back to its branch, or use the previous checkout again. */
export type MatchBack =
  { kind: "switch"; projectId: string; reference: string; branch: string } | { kind: "relink"; root: string };

/** What the notice says once this device is on another person's version. */
export interface MatchConfirmation {
  specificationId: string;
  text: string;
  back: MatchBack | null;
  /** The project of the worktree it is in, for Show worktree; `null` when it is the current checkout. */
  worktreeProjectId: string | null;
}

/** What the flow runs: a way onto another person's version, or back to the branch it switched from. */
export type MatchJob =
  | { kind: "match"; request: MatchRequest }
  | { kind: "back"; specificationId: string; back: MatchBack & { kind: "switch" } };

/** What the window's match flow is doing. */
interface MatchState {
  /** The running flow; `null` when none runs. */
  job: MatchJob | null;
  confirmation: MatchConfirmation | null;
  /** Counts started flows, so a flow started again (an alternative way) runs afresh. */
  serial: number;
}

let state: MatchState = { job: null, confirmation: null, serial: 0 };
const listeners = new Set<() => void>();

function update(next: Partial<MatchState>): void {
  state = { ...state, ...next };
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/**
 * The window's one match flow (SPEC-009 D16). A person's code menu in the title bar and the
 * "Different code" notice both start it here; the notice, which sits under the title bar of the
 * shown specification, runs it and shows its confirmation, so one flow runs at a time and its
 * confirmation stays where the warning was.
 */
export const matchVersion = {
  start: (request: MatchRequest): void => {
    update({ job: { kind: "match", request }, confirmation: null, serial: state.serial + 1 });
  },
  switchBack: (specificationId: string, back: MatchBack & { kind: "switch" }): void => {
    update({ job: { kind: "back", specificationId, back }, confirmation: null, serial: state.serial + 1 });
  },
  /** The flow ended; `confirmation` when this device is on their version now. */
  finish: (confirmation: MatchConfirmation | null): void => {
    update({ job: null, confirmation });
  },
  dismiss: (): void => {
    update({ confirmation: null });
  },
};

/** The window's match flow as a component reads it. */
export function useMatchVersion(): MatchState {
  return useSyncExternalStore(subscribe, () => state);
}
