import type { DesignDraft } from "../../generated/bindings";
import { submissionReceipt } from "../../ipc/composer";
import { sendDesignRequest } from "../../ipc/design";
import { submissionDigest } from "../composer/submissionDigest";
import { type SubmissionOutcome, submitOnce } from "../composer/submitFlow";
import type { PictureSending } from "./designPictures";

/**
 * The send of a design draft's kept places from the tray (design §14): one `send_design_request`
 * per draft revision, under an identity that is kept while the outcome is unknown so a second click
 * replays the first send instead of posting twice. The core sends an empty Describe as Polish (D32).
 * The identity is retired once the core recorded the request or refused it.
 */
export class KeptPlacesSend {
  private identity: { id: string; revision: number; digest: string } | null = null;

  /**
   * Sends `head` with the registered views `viewIds` (one per shown screen of its places), whose
   * blocked requests and loaded files go with it, and the pictures `pictures` takes.
   */
  async send(head: DesignDraft, viewIds: string[], pictures: PictureSending): Promise<SubmissionOutcome> {
    if (this.identity?.revision !== head.revision) {
      this.identity = {
        id: crypto.randomUUID(),
        revision: head.revision,
        digest: await submissionDigest(`design\u0000${head.id}\u0000${String(head.revision)}`, head.preferences.to, false),
      };
    }
    const { id, digest } = this.identity;
    const outcome = await submitOnce(
      {
        submissionReceipt,
        submitAndAct: (request) =>
          pictures(null, (clips) =>
            sendDesignRequest(
              {
            draft_id: request.draft_id,
            draft_revision: request.draft_revision,
            discussion_draft: null,
            current_place: null,
            action: "Describe",
            action_detail: null,
            view_ids: viewIds,
            submission_id: request.submission_id,
            content_digest: request.content_digest,
            to: request.to,
            answer_only: false,
            choice: null,
            refinement_id: null,
              },
              clips,
            ),
          ),
      },
      {
        draft_id: head.id,
        draft_revision: head.revision,
        submission_id: id,
        content_digest: digest,
        to: head.preferences.to,
        answer_only: false,
        choice: null,
        refinement_id: null,
      },
    );
    // A refusal rolled everything back and a commit is done: the identity is retired. An unknown outcome keeps it.
    if (outcome.kind !== "unconfirmed") this.identity = null;
    return outcome;
  }
}
