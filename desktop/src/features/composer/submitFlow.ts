import type { SubmitReceipt, SubmitRequest } from "../../generated/bindings";
import { describeFailure, failureCode } from "../../ipc/host";

/**
 * The submission of one draft revision (`submit_and_act`) and what to do with each way it can end.
 *
 * The core makes the command idempotent: the same `submission_id` and digest return the stored
 * receipt. The interface's part is never to send the same text under a new identity while the
 * outcome of the first is unknown: after a failure that may have taken effect it asks
 * `submission_receipt` first, and only a receipt (or its absence) decides.
 */
export interface SubmissionApi {
  submitAndAct: (request: SubmitRequest) => Promise<SubmitReceipt>;
  submissionReceipt: (submissionId: string) => Promise<SubmitReceipt | null>;
}

/** What one attempt established. */
export type SubmissionOutcome =
  // The core recorded the submission (this call's, or the earlier one found by its receipt).
  | { kind: "committed"; receipt: SubmitReceipt }
  // A typed refusal: the core rolled everything back, so nothing was posted and the identity is
  // retired. `code` lets the caller treat a conflict (the draft moved on) differently.
  | { kind: "refused"; code: string | undefined; message: string }
  // The outcome is not known (or the receipt belongs elsewhere). The identity must be kept, so a
  // later send can only replay what the core recorded.
  | { kind: "unconfirmed"; message: string };

/**
 * Codes of failures after which the command may still have taken effect (storage, I/O, an
 * uncertain outcome). Every other known code is a typed refusal that the core rolled back. A
 * failure without a code, such as a call that never reached the core, and a code this build does
 * not know are uncertain too, so an unknown newer core is never mistaken for a clean refusal.
 */
const refusalCodes: ReadonlySet<string> = new Set([
  "invalid_input",
  "unavailable",
  "conflict",
  "limit",
  "not_found",
  "store_refused",
  "not_admitted",
  "git_network",
  "git_authentication",
  "git_conflict",
  "git_interrupted",
  "git_failed",
  "mode_change_pending",
  "agent_capacity",
  "closed",
  "cancelled",
  "project_not_trusted",
  "provider_setup_required",
  "shared_discussion_required",
  "context_refused",
  "mixed_specifications",
]);

/** Whether a call that failed with `code` may still have taken effect (see {@link refusalCodes}). */
export function mayHaveTakenEffect(code: string | undefined): boolean {
  return code === undefined || !refusalCodes.has(code);
}

/** The wording of a failure: the core's message, with guidance for the codes that have a standard remedy. */
export function failureWording(error: unknown): string {
  const message = describeFailure(error);
  switch (failureCode(error)) {
    case "outcome_unknown":
      return `It is not known whether this finished. Check the current state before trying again. ${message}`;
    case "not_admitted":
      return "Peer Spec is busy right now. Try again in a moment.";
    case "closed":
      return "Peer Spec has closed its data folder. Restart Peer Spec to continue.";
    default:
      return message;
  }
}

/**
 * How a failed call that records something ended: a typed refusal that the core rolled back, or a
 * failure that may have taken effect ({@link mayHaveTakenEffect}), which the caller confirms before
 * anything else happens. `message` is the failure's wording ({@link failureWording}).
 */
export type FailureTriage =
  { kind: "refused"; code: string | undefined; message: string } | { kind: "uncertain"; message: string };

/** Classifies a failed call that records something (see {@link FailureTriage}). */
export function triageFailure(error: unknown): FailureTriage {
  const code = failureCode(error);
  const message = failureWording(error);
  return mayHaveTakenEffect(code) ? { kind: "uncertain", message } : { kind: "refused", code, message };
}

/**
 * Sends `request` once and settles it. A failure that may have taken effect is checked against the
 * core's receipt before anything else happens: no receipt means nothing was posted; a receipt of
 * this draft revision means it was.
 */
export async function submitOnce(api: SubmissionApi, request: SubmitRequest): Promise<SubmissionOutcome> {
  try {
    return { kind: "committed", receipt: await api.submitAndAct(request) };
  } catch (error: unknown) {
    const failure = triageFailure(error);
    if (failure.kind === "refused") return failure;
    const reason = failure.message;
    try {
      const receipt = await api.submissionReceipt(request.submission_id);
      if (receipt === null) {
        return {
          kind: "unconfirmed",
          message: `Message not confirmed: ${reason} Nothing was posted. Your draft is kept; send again to retry.`,
        };
      }
      if (receipt.draft_id !== request.draft_id || receipt.draft_revision !== request.draft_revision) {
        return {
          kind: "unconfirmed",
          message:
            "Message not confirmed: the recorded receipt belongs to another draft. Your draft is kept.",
        };
      }
      return { kind: "committed", receipt };
    } catch (checkError: unknown) {
      return {
        kind: "unconfirmed",
        message: `Message not confirmed: ${reason} Its outcome could not be checked: ${describeFailure(checkError)} Your draft is kept; send again to check it.`,
      };
    }
  }
}
