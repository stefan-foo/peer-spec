import type { ReactElement } from "react";

import { Button, ModalDialog } from "../../components";

/**
 * "Changes in the way": the files Git would have to overwrite to check `branch` out, read before
 * Git changes anything. Each file opens its changes. Cancel is the default; the alternative is a
 * separate worktree that leaves these changes where they are.
 */
export function CheckoutBlockedDialog({
  branch,
  conflicting,
  onShowChanges,
  onCancel,
  onNewWorktree,
}: {
  branch: string;
  /** Uncommitted files that `branch` has differently. */
  conflicting: readonly string[];
  onShowChanges: (path: string) => void;
  onCancel: () => void;
  onNewWorktree: () => void;
}): ReactElement {
  return (
    <ModalDialog title="Changes in the way" onCancel={onCancel} className="worktree-deletion-dialog">
      <div className="repository-deletion-text">
        <p>
          Your uncommitted changes to these files would be overwritten by <strong>{branch}</strong>. Commit or
          undo them first.
        </p>
        <ul className="repository-blocked-files">
          {conflicting.map((path) => (
            <li key={path}>
              <button
                type="button"
                title={`Show what changed in ${path}`}
                onClick={() => {
                  onShowChanges(path);
                }}
              >
                {path}
              </button>
            </li>
          ))}
        </ul>
        <div className="dialog-actions">
          <Button autoFocus onClick={onCancel}>
            Cancel
          </Button>
          <Button variant="prominent" onClick={onNewWorktree}>
            Check out in new worktree…
          </Button>
        </div>
      </div>
    </ModalDialog>
  );
}
