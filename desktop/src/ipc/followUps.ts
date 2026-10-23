import type {
  Draft,
  FollowUpAsked,
  FollowUpDelivery,
  FollowUpList,
  FollowUpReceipt,
  FollowUpRequest,
} from "../generated/bindings";
import { call } from "./host";

/**
 * `queue_follow_up`: keeps a saved reply-draft revision as a follow-up of the discussion's running
 * turn, or submits it now when nothing runs or waits; idempotent by `submission_id`.
 */
export function queueFollowUp(request: FollowUpRequest): Promise<FollowUpReceipt> {
  return call("queue_follow_up", { request });
}

/** `list_follow_ups`: a discussion's follow-ups in delivery order, at the version notices name. */
export function listFollowUps(conversationId: string): Promise<FollowUpList> {
  return call("list_follow_ups", { conversation_id: conversationId });
}

/** `edit_follow_up`: takes a follow-up back into the discussion's reply draft; returns the saved draft. */
export function editFollowUp(
  followUpId: string,
  expectedVersion: number,
  draftId: string,
  expectedDraftRevision: number,
): Promise<Draft> {
  return call("edit_follow_up", {
    follow_up_id: followUpId,
    expected_version: expectedVersion,
    draft_id: draftId,
    expected_draft_revision: expectedDraftRevision,
  });
}

/** `remove_follow_up`: removes a follow-up at its displayed version; nothing is posted. */
export function removeFollowUp(followUpId: string, expectedVersion: number): Promise<null> {
  return call("remove_follow_up", { follow_up_id: followUpId, expected_version: expectedVersion });
}

/** `send_follow_up_now`: steers the running turn with a follow-up, else posts and acts on it now. */
export function sendFollowUpNow(followUpId: string, expectedVersion: number): Promise<FollowUpDelivery> {
  return call("send_follow_up_now", { follow_up_id: followUpId, expected_version: expectedVersion });
}

/**
 * `ask_follow_up_now`: asks your agent with a follow-up now: it leaves the queue and runs as an ask
 * beside the running turn, or waits as an ask while another ask of the discussion is in progress.
 */
export function askFollowUpNow(followUpId: string, expectedVersion: number): Promise<FollowUpAsked> {
  return call("ask_follow_up_now", { follow_up_id: followUpId, expected_version: expectedVersion });
}
