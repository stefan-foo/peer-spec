import { type ReactElement, useCallback, useState } from "react";

import { Button, ModalDialog } from "../../components";
import type { DraftRegistry } from "./drafts";

/** What {@link useDirtyGuard} gives the dialog. */
export interface DirtyGuard {
  /** Closes at once when no draft is dirty; otherwise opens the Save / Discard / Cancel question. */
  requestClose: () => void;
  /** The question while it is open, else `null`; render it inside the dialog. */
  question: ReactElement | null;
}

/**
 * The guard on closing Settings with unsaved drafts. Save closes only when every draft saved; when
 * one failed it stays open and `onSaveFailed` names the page that holds the failure, so the dialog
 * can show it. Discard reverts every draft and closes.
 */
export function useDirtyGuard(
  registry: DraftRegistry,
  onClose: () => void,
  onSaveFailed: (pageId: string) => void,
): DirtyGuard {
  const [asking, setAsking] = useState(false);
  const [saving, setSaving] = useState(false);
  const { dirtyIds, saveAll, discardAll } = registry;

  const requestClose = useCallback((): void => {
    if (dirtyIds.size === 0) {
      onClose();
    } else {
      setAsking(true);
    }
  }, [dirtyIds, onClose]);

  const question = asking ? (
    <ModalDialog
      title="Save changes before closing?"
      busy={saving}
      onCancel={() => {
        setAsking(false);
      }}
    >
      <div className="dialog-form">
        <p className="dialog-note">Some settings have changes that are not saved.</p>
        <div className="dialog-actions">
          <Button
            disabled={saving}
            onClick={() => {
              setAsking(false);
            }}
          >
            Cancel
          </Button>
          <Button
            disabled={saving}
            onClick={() => {
              discardAll();
              setAsking(false);
              onClose();
            }}
          >
            Discard
          </Button>
          <Button
            variant="prominent"
            disabled={saving}
            onClick={() => {
              setSaving(true);
              void saveAll().then((failedPageId) => {
                setSaving(false);
                setAsking(false);
                if (failedPageId === null) {
                  onClose();
                } else {
                  onSaveFailed(failedPageId);
                }
              });
            }}
          >
            Save
          </Button>
        </div>
      </div>
    </ModalDialog>
  ) : null;

  return { requestClose, question };
}
