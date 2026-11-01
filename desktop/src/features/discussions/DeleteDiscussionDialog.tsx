import { useEffect, useState } from "react";

import { Button, InlineNotice, LoadingStatus, ModalDialog } from "../../components";
import type { DiscussionDeletionPreview } from "../../generated/bindings";
import { deleteDiscussion, previewDiscussionDeletion } from "../../ipc/discussions";
import { describeFailure } from "../../ipc/host";
import { displayTitle } from "./discussionModel";

function plural(count: number, noun: string): string {
  return `${String(count)} ${noun}${count === 1 ? "" : "s"}`;
}

/**
 * The exact scope of deleting a discussion (native alert): its messages and drafts go; source files
 * and the retained run, suggestion and source-operation history stay. The core's preview carries
 * the token its delete requires, so a discussion that changed since the preview is not deleted.
 */
export function DeleteDiscussionDialog({
  conversationId,
  onDeleted,
  onClose,
}: {
  conversationId: string;
  onDeleted: () => void;
  onClose: () => void;
}) {
  const [preview, setPreview] = useState<DiscussionDeletionPreview | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [deleting, setDeleting] = useState(false);

  useEffect(() => {
    let current = true;
    previewDiscussionDeletion(conversationId).then(
      (loaded) => {
        if (current) setPreview(loaded);
      },
      (error: unknown) => {
        if (current) setFailure(describeFailure(error));
      },
    );
    return () => {
      current = false;
    };
  }, [conversationId]);

  const confirm = () => {
    if (preview === null) return;
    setDeleting(true);
    setFailure(null);
    deleteDiscussion(conversationId, preview.revision_token).then(
      () => {
        setDeleting(false);
        onDeleted();
      },
      (error: unknown) => {
        setDeleting(false);
        setFailure(describeFailure(error));
      },
    );
  };

  const scope = preview?.scope === "Inline" ? "inline" : "global";
  return (
    <ModalDialog
      title={preview === null ? "Delete discussion?" : `Delete “${displayTitle(preview.title)}”?`}
      onCancel={onClose}
      busy={deleting}
      dismissOnOutsidePress
      className="delete-discussion-dialog"
    >
      <div className="dialog-form">
        {preview === null && failure === null && <LoadingStatus>Reading discussion…</LoadingStatus>}
        {preview !== null && (
          <p className="dialog-note">
            {`This ${scope} discussion’s ${plural(preview.message_count, "message")} and ${plural(preview.draft_count, "draft")} will be deleted. Source files stay unchanged. Retained history: ${plural(preview.retained_run_count, "agent run")}, ${plural(preview.retained_proposal_count, "suggestion")}, ${plural(preview.retained_source_operation_count, "source operation")}.`}
          </p>
        )}
        {preview !== null && preview.side_chats_kept > 0 && (
          <p className="dialog-note">
            {preview.side_chats_kept === 1
              ? "1 side chat stays. It keeps the quoted excerpt."
              : `${String(preview.side_chats_kept)} side chats stay. They keep the quoted excerpt.`}
          </p>
        )}
        {failure !== null && <InlineNotice>{failure}</InlineNotice>}
        <div className="dialog-actions">
          <Button autoFocus disabled={deleting} onClick={onClose}>
            Cancel
          </Button>
          <Button variant="destructive" disabled={preview === null || deleting} onClick={confirm}>
            Delete
          </Button>
        </div>
      </div>
    </ModalDialog>
  );
}
