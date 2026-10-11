import type { ReactElement } from "react";

import { Button, InlineNotice } from "../../components";

/** Props of {@link DraftFooter}. */
export interface DraftFooterProps {
  dirty: boolean;
  saving: boolean;
  /** Why the last save failed; shown above the buttons until the next edit, save or revert. */
  failure: string | null;
  onRevert: () => void;
  onSave: () => void;
}

/**
 * The footer of a page with a text draft: an unsaved-changes dot with its words (so the state never
 * depends on color), Revert and Save. Both buttons are unavailable while there is nothing to save
 * or a save is running, and stay focusable (`aria-disabled`) so focus is not lost when Save is
 * pressed.
 */
export function DraftFooter({ dirty, saving, failure, onRevert, onSave }: DraftFooterProps): ReactElement {
  const available = dirty && !saving;
  return (
    <footer className="settings-footer">
      {failure !== null && <InlineNotice>{failure}</InlineNotice>}
      <div className="settings-footer-bar">
        <span className="settings-footer-state" role="status">
          {dirty && (
            <>
              <span className="settings-dirty-dot" aria-hidden="true" />
              Unsaved changes
            </>
          )}
        </span>
        <Button
          aria-disabled={!available}
          onClick={() => {
            if (available) onRevert();
          }}
        >
          Revert
        </Button>
        <Button
          variant="prominent"
          aria-disabled={!available}
          onClick={() => {
            if (available) onSave();
          }}
        >
          {saving ? "Saving…" : "Save"}
        </Button>
      </div>
    </footer>
  );
}
