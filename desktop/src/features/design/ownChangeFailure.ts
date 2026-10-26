import { describeFailure, failureCode } from "../../ipc/host";

/**
 * What a person reads when the core refused an own change of a design or a canvas (SPEC-024
 * REQ-180.7, REQ-234.3, REQ-239.2), by the refusal's stable code; any other failure (a disk error) reads as the core
 * reported it.
 */
const refusals: Readonly<Record<string, string>> = {
  document_changed: "The design changed; try again",
  stand_in: "Made by the design’s script; ask the agent",
  holds_more_than_text: "Holds more than text; ask the agent",
  token_outside: "Defined outside this specification",
  not_for_guests: "Not available for guests",
  result_shown: "Keep or discard the result first",
  changed_since: "Changed since; use Version history",
  no_longer_in_history: "No longer in history",
  // Arranging a canvas (REQ-234.3).
  canvas_changed: "The canvas changed; try again",
  proposal_pending: "Keep or discard the agent’s change first",
};

/** A failed own change: the message to show, and whether the design changed on disk meanwhile. */
export interface OwnChangeFailure {
  message: string;
  /** The design is no longer at the revision on screen: it is read again. */
  designChanged: boolean;
}

export function ownChangeFailure(error: unknown): OwnChangeFailure {
  const code = failureCode(error);
  return {
    message: (code === undefined ? undefined : refusals[code]) ?? describeFailure(error),
    designChanged: code === "document_changed",
  };
}
