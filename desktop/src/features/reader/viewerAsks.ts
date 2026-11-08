import { useEffect, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useEntityRevision } from "../../app/useEntityRevision";
import type { ViewerAsk } from "../../generated/bindings";
import { viewerAsks } from "../../ipc/plugins";
import {
  acceptReviewedProposal,
  proposalPresentation,
  rejectProposal,
  revertProposal,
  undoTurnChange,
} from "../../ipc/review";
import { decisionHelp } from "../review/reviewModel";
import type { ViewerDecisionRequest } from "./pluginViewerMessages";

/**
 * The open discussions the viewer of `pluginId` asked in on the document (`viewer_asks`), read
 * again whenever a discussion, a follow-up, a turn or a decision changes, or the document
 * does. `null` while nothing is followed (`pluginId` is `null`) or before the first read; a failed
 * read keeps the last list, so the viewer is never told its discussions vanished.
 */
export function useViewerAsks(
  specificationId: string,
  path: string,
  pluginId: string | null,
): ViewerAsk[] | null {
  const [state, setState] = useState<{ key: string; asks: ViewerAsk[] } | null>(null);
  const key = `${specificationId}\u0000${path}\u0000${pluginId ?? ""}`;
  const followed = state?.key === key ? state.asks : [];
  const changes = useEntityRevision(
    entityKeys.conversations,
    entityKeys.editing(specificationId),
    entityKeys.document(specificationId, path),
    ...followed.map((ask) => entityKeys.followUps(ask.conversation_id)),
  );
  useEffect(() => {
    if (pluginId === null) return;
    let active = true;
    viewerAsks(specificationId, path, pluginId).then(
      (asks) => {
        if (active) setState({ key, asks });
      },
      () => {
        // The next change reads again; the viewer keeps what it was told.
      },
    );
    return () => {
      active = false;
    };
  }, [specificationId, path, pluginId, key, changes]);
  return state?.key === key ? state.asks : null;
}

/**
 * Keep, Discard or Undo of the newest change of a viewer's discussion `ask`, when the core says the
 * decision is available (`ask.decisions`): Keep accepts the whole current preview and Discard
 * rejects it; Undo takes back a change applied in place, or reverts one kept after review, as the
 * core names it. Rejects with the reason a decision is not possible, worded for the person.
 */
export async function decideViewerAsk(
  ask: ViewerAsk,
  decision: ViewerDecisionRequest["decision"],
): Promise<void> {
  const { result, decisions } = ask;
  if (result === null) throw new Error("Your agent hasn’t changed anything in this discussion yet.");
  if (decision === "undo") {
    switch (decisions.undo) {
      case "undo_turn": {
        const undone = await undoTurnChange(result.proposal_id, [], { keep_mine: [], restore: [] });
        if (undone.kind === "Changed") {
          throw new Error(
            `${undone.files.join(", ")} changed after your agent’s turn. Open the discussion to choose Keep mine or Restore.`,
          );
        }
        return;
      }
      case "revert":
        await revertProposal(result.proposal_id);
        return;
      case null:
        throw new Error("There is no change to undo.");
    }
  }
  if (decision === "keep" && !decisions.keep) {
    throw new Error(
      result.other_files
        ? "This change touches other files too. Open the discussion to review it."
        : "No change waits for Keep or Discard.",
    );
  }
  if (decision === "discard" && !decisions.discard) throw new Error("No change waits for Keep or Discard.");
  const presentation = await proposalPresentation(result.proposal_id);
  const { summary, acceptance_digest: acceptance } = presentation.detail;
  const shown = {
    proposal_id: summary.proposal_id,
    group_digest: summary.group_digest,
    expected_base_revision: summary.base_revision,
  };
  if (decision === "discard") {
    if (presentation.decisions.reject !== "Available") {
      throw new Error(decisionHelp(presentation.decisions.reject, ""));
    }
    await rejectProposal(shown);
    return;
  }
  if (presentation.decisions.accept_all !== "Available" || acceptance === null) {
    throw new Error(
      presentation.decisions.accept_all !== "Available"
        ? decisionHelp(presentation.decisions.accept_all, "")
        : (presentation.detail.acceptance_diagnostic ??
            "This change can’t be kept now. Open the discussion to review it."),
    );
  }
  await acceptReviewedProposal(shown, acceptance);
}
