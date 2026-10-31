import type { Draft, EditingActivity, EditingMode, EditingOptions } from "../generated/bindings";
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

/**
 * `save_specification_automatic_edit_approval`: the specification's own "Auto-accept edits", or
 * `null` to follow the app's edit approval again; the specification's other options are unchanged.
 */
export function saveSpecificationAutomaticEditApproval(
  specificationId: string,
  value: boolean | null,
  revision: number,
): Promise<EditingActivity> {
  return call("save_specification_automatic_edit_approval", {
    specification_id: specificationId,
    value,
    revision,
  });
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

/**
 * `next_worker_context`: the context One session gives its next request: compacted (`compact`,
 * where the worker's provider can compact) or fresh. Starts no provider.
 */
export function nextWorkerContext(
  specificationId: string,
  revision: number,
  compact: boolean,
): Promise<EditingActivity> {
  return call("next_worker_context", { specification_id: specificationId, revision, compact });
}

/**
 * `cancel_queued_edit`: removes waiting input, or skips one settled blocker and keeps its queue
 * paused. Posted messages and original run history stay.
 */
export function cancelQueuedEdit(jobId: string, version: number): Promise<null> {
  return call("cancel_queued_edit", { job_id: jobId, version });
}

/**
 * `take_back_queued_edit`: takes a waiting request back to edit. The core withdraws it, removes
 * its posted message and puts the text and attachments into the reply draft `draftId`, and
 * returns the saved draft.
 */
export function takeBackQueuedEdit(
  jobId: string,
  version: number,
  draftId: string,
  expectedDraftRevision: number,
): Promise<Draft> {
  return call("take_back_queued_edit", {
    job_id: jobId,
    version,
    draft_id: draftId,
    expected_draft_revision: expectedDraftRevision,
  });
}

/**
 * `retry_editing_job`: runs a request that ended without a result again under `newId`, at the same
 * place; the core resumes the queue when nothing else holds it.
 */
export function retryEditingJob(jobId: string, version: number, newId: string): Promise<EditingActivity> {
  return call("retry_editing_job", { job_id: jobId, version, new_id: newId });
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
