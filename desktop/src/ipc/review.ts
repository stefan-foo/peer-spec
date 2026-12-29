import type {
  CreationPlan,
  CreationProposalDetail,
  CreationProposalSummary,
  OutstandingProposals,
  ProposalDetail,
  ProposalPresentation,
  ProposalRow,
  Revertibility,
  SpecificationRow,
  TurnUndo,
  UndoChoices,
} from "../generated/bindings";
import { call } from "./host";

/** Current versions and remaining affected paths, independent of discussion attention. */
export function outstandingProposals(specificationId: string): Promise<OutstandingProposals> {
  return call("outstanding_proposals", { specification_id: specificationId });
}

/** `list_proposals`: up to fifty suggestions of the discussion after `afterOrdinal` (0 for the first page). */
export function listProposals(conversationId: string, afterOrdinal: number): Promise<ProposalRow[]> {
  return call("list_proposals", { conversation_id: conversationId, after_ordinal: afterOrdinal });
}

/** `latest_proposal`: the discussion's newest suggestion, or `null`. */
export function latestProposal(conversationId: string): Promise<ProposalRow | null> {
  return call("latest_proposal", { conversation_id: conversationId });
}

/** `proposal_presentation`: the suggestion's evidence, the decisions it offers and its placement. */
export function proposalPresentation(proposalId: string): Promise<ProposalPresentation> {
  return call("proposal_presentation", { proposal_id: proposalId });
}

/** The displayed evidence a decision is bound to; the core refuses a decision on anything else. */
export interface DisplayedProposal {
  proposal_id: string;
  group_digest: string;
  expected_base_revision: string;
}

/** `accept_reviewed_proposal`: accepts every remaining change of the reviewed preview. */
export function acceptReviewedProposal(
  shown: DisplayedProposal,
  acceptanceDigest: string,
): Promise<ProposalDetail> {
  return call("accept_reviewed_proposal", { ...shown, acceptance_digest: acceptanceDigest });
}

/** `accept_proposal_block`: accepts one displayed block of the reviewed preview. */
export function acceptProposalBlock(
  shown: DisplayedProposal,
  acceptanceDigest: string,
  relativePath: string,
  blockId: string,
): Promise<ProposalDetail> {
  return call("accept_proposal_block", {
    ...shown,
    acceptance_digest: acceptanceDigest,
    relative_path: relativePath,
    block_id: blockId,
  });
}

/** `reject_proposal`: rejects without changing source files; accepted blocks stay. */
export function rejectProposal(shown: DisplayedProposal): Promise<ProposalDetail> {
  return call("reject_proposal", { ...shown });
}

/** `proposal_revertibility`: whether the applied suggestion can be reverted now, or why not. */
export function proposalRevertibility(proposalId: string): Promise<Revertibility> {
  return call("proposal_revertibility", { proposal_id: proposalId });
}

/**
 * `revert_proposal`: composes the inverse of an applied suggestion, publishes it and accepts it;
 * resolves with the accepted inverse. The core refuses with the revertibility reason when a file
 * changed after the suggestion was applied.
 */
export function revertProposal(proposalId: string): Promise<ProposalDetail> {
  return call("revert_proposal", { proposal_id: proposalId });
}

/**
 * `undo_turn_change`: undoes a change the agent made in place (SPEC-035), every file not undone
 * yet when `paths` is empty. Resolves `Changed` with the files edited since the turn,
 * or perhaps by another agent during it, untouched, until `choices` keeps or restores each.
 */
export function undoTurnChange(
  proposalId: string,
  paths: readonly string[],
  choices: UndoChoices,
): Promise<TurnUndo> {
  return call("undo_turn_change", { proposal_id: proposalId, paths, choices });
}

/** `list_creation_proposals`: every creation proposal of the discussion, decided ones included, in creation order. */
export function listCreationProposals(conversationId: string): Promise<CreationProposalSummary[]> {
  return call("list_creation_proposals", { conversation_id: conversationId });
}

/** `read_creation_proposal`: the proposed files (source and rendered Markdown) and the current plan. */
export function readCreationProposal(proposalId: string): Promise<CreationProposalDetail> {
  return call("read_creation_proposal", { proposal_id: proposalId });
}

/**
 * `preview_creation_proposal`: checks the destination again, with `folder` in place of the proposed
 * folder name, and returns the plan Create specification needs. Writes nothing.
 */
export function previewCreationProposal(proposalId: string, folder: string): Promise<CreationPlan> {
  return call("preview_creation_proposal", { proposal_id: proposalId, folder });
}

/** `reject_creation_proposal`: records the decision; nothing is written to the project. */
export function rejectCreationProposal(proposalId: string): Promise<void> {
  return call("reject_creation_proposal", { proposal_id: proposalId });
}

/**
 * `create_specification_from_proposal`: creates the reviewed folder and files from the plan of
 * an earlier preview of `folder`, registers the specification and moves the discussion into it.
 */
export function createSpecificationFromProposal(
  proposalId: string,
  folder: string,
  planId: string,
): Promise<SpecificationRow> {
  return call("create_specification_from_proposal", { proposal_id: proposalId, folder, plan_id: planId });
}
