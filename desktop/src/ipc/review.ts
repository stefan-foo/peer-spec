import type {
  OutstandingProposals,
  ProposalDetail,
  ProposalPresentation,
  ProposalRow,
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
