import type { ReactElement } from "react";

import { Button, ModalDialog } from "../../components";
import type { RepositorySnapshot } from "../../generated/bindings";

interface WorktreeDeletionDialogProps {
  /** The worktree the core inspected and will remove (`preview_repository_worktree_deletion`). */
  target: RepositorySnapshot;
  onConfirm: () => void;
  onCancel: () => void;
}

/**
 * "Delete worktree?" (the native alert): the exact folder the core will remove and what is kept.
 * Deleting is destructive and cannot be undone, so Cancel is the default button and Escape
 * cancels; the delete itself runs from the Git popover, where its progress and Cancel show.
 */
export function WorktreeDeletionDialog({
  target,
  onConfirm,
  onCancel,
}: WorktreeDeletionDialogProps): ReactElement {
  return (
    <ModalDialog
      title="Delete worktree?"
      onCancel={onCancel}
      dismissOnOutsidePress
      className="worktree-deletion-dialog"
    >
      <div className="dialog-form">
        <div className="repository-deletion-text">
          <p className="repository-deletion-lead">Permanently remove this worktree folder?</p>
          <p className="repository-deletion-path" title={target.root}>
            {target.root}
          </p>
          <p className="dialog-note">
            Its Git branch and Peer Spec discussion history will be kept. The project will close.
          </p>
        </div>
        <div className="dialog-actions">
          <Button autoFocus onClick={onCancel}>
            Cancel
          </Button>
          <Button variant="destructive" onClick={onConfirm}>
            Delete worktree
          </Button>
        </div>
      </div>
    </ModalDialog>
  );
}
