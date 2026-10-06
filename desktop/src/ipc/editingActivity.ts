import type {
  AgentRun,
  EditingActivity,
  EditingMode,
  EditingOptions,
  ProposalDetail,
} from "../generated/bindings";
import { call } from "./host";

/** `editing_activity`: the specification's mode, queue and effective options. Starts no provider. */
export function editingActivity(specificationId: string): Promise<EditingActivity> {
  return call("editing_activity", { specification_id: specificationId });
}

/** `editing_dispatch_failure`: why the dispatcher stopped without recording a pause, or `null`. */
export function editingDispatchFailure(specificationId: string): Promise<string | null> {
  return call("editing_dispatch_failure", { specification_id: specificationId });
}

/** `save_specification_editing_options`: the specification's own options, or `null` for the app defaults. */
export function saveSpecificationEditingOptions(
  specificationId: string,
  options: EditingOptions | null,
  revision: number,
): Promise<EditingActivity> {
  return call("save_specification_editing_options", { specification_id: specificationId, options, revision });
}

/** `select_editing_mode`: the core applies the mode when existing editing work settles. */
export function selectEditingMode(
  specificationId: string,
  mode: EditingMode,
  revision: number,
): Promise<EditingActivity> {
  return call("select_editing_mode", { specification_id: specificationId, mode, revision });
}

/** `pause_editing_queue`. */
export function pauseEditingQueue(specificationId: string, revision: number): Promise<EditingActivity> {
  return call("pause_editing_queue", { specification_id: specificationId, revision });
}

/** `resume_editing_queue`; `continueAfterFailure` first skips the ended requests that hold the queue. */
export function resumeEditingQueue(
  specificationId: string,
  revision: number,
  continueAfterFailure: boolean,
): Promise<EditingActivity> {
  return call("resume_editing_queue", {
    specification_id: specificationId,
    revision,
    continue_after_failure: continueAfterFailure,
  });
}

/** `reorder_editing_queue`: the waiting requests in the new order. */
export function reorderEditingQueue(
  specificationId: string,
  revision: number,
  jobIds: readonly string[],
): Promise<EditingActivity> {
  return call("reorder_editing_queue", { specification_id: specificationId, revision, job_ids: [...jobIds] });
}

/** `cancel_queued_edit`: removes a waiting request; its comment stays in the discussion. */
export function cancelQueuedEdit(jobId: string, version: number): Promise<null> {
  return call("cancel_queued_edit", { job_id: jobId, version });
}

/** `run_queued_edit_now`: starts one eligible waiting Sequential request alongside other sessions. */
export function runQueuedEditNow(jobId: string, version: number): Promise<AgentRun> {
  return call("run_queued_edit_now", { job_id: jobId, version });
}

/** `next_worker_context`: Fresh or Compact for the next submitted worker request. */
export function nextWorkerContext(
  specificationId: string,
  revision: number,
  compact: boolean,
): Promise<EditingActivity> {
  return call("next_worker_context", { specification_id: specificationId, revision, compact });
}

/** `revise_queued_edit`: supersedes an unsettled request with a revised one under `newId`. */
export function reviseQueuedEdit(
  jobId: string,
  version: number,
  queueRevision: number,
  newId: string,
  instruction: string,
  requires: string | null,
): Promise<EditingActivity> {
  return call("revise_queued_edit", {
    job_id: jobId,
    version,
    queue_revision: queueRevision,
    new_id: newId,
    instruction,
    requires,
  });
}

/** `preview_proposal`: the retained changes of a proposal against the current files. */
export function previewProposal(proposalId: string): Promise<ProposalDetail> {
  return call("preview_proposal", { proposal_id: proposalId });
}
