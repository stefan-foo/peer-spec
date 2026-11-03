import type { ReactElement } from "react";

import { Button, ModalDialog } from "../../components";

/**
 * "Changes in the way": what a checkout would overwrite or leave behind, read before Git changes
 * anything. Cancel is the default; the alternative is a separate worktree that leaves these
 * changes where they are.
 */
export function CheckoutBlockedDialog({
  conflicting,
  outside,
  onCancel,
  onNewWorktree,
}: {
  /** Files with changes that the checkout would overwrite. */
  conflicting: readonly string[];
  /** There are changes outside the specification folders, which always stay in this worktree. */
  outside: boolean;
  onCancel: () => void;
  onNewWorktree: () => void;
}): ReactElement {
  return (
    <ModalDialog title="Changes in the way" onCancel={onCancel} className="worktree-deletion-dialog">
      <div className="repository-deletion-text">
        {outside && <p>Changes outside the specification folders must stay in this worktree.</p>}
        {conflicting.length > 0 && (
          <>
            <p>These files would be overwritten:</p>
            <ul className="repository-blocked-files">
              {conflicting.map((path) => (
                <li key={path}>{path}</li>
              ))}
            </ul>
          </>
        )}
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
