import { useState } from "react";

import { Button, InlineNotice } from "../../components";
import { describeFailure } from "../../ipc/host";
import { ModalDialog } from "./ModalDialog";

interface RenameDialogProps {
  /** "Rename project" or "Rename specification". */
  title: string;
  initialName: string;
  /** Saves the name through the core, which validates it. */
  rename: (name: string) => Promise<unknown>;
  onRenamed: () => void;
  onClose: () => void;
}

/** The native Rename sheets: one Name field, Cancel and Rename (disabled while blank or saving). */
export function RenameDialog({ title, initialName, rename, onRenamed, onClose }: RenameDialogProps) {
  const [name, setName] = useState(initialName);
  const [failure, setFailure] = useState<string | null>(null);
  const [renaming, setRenaming] = useState(false);

  const submit = async () => {
    setRenaming(true);
    setFailure(null);
    try {
      await rename(name);
      onRenamed();
    } catch (error: unknown) {
      setFailure(describeFailure(error));
    } finally {
      setRenaming(false);
    }
  };

  return (
    <ModalDialog title={title} onCancel={onClose} busy={renaming}>
      <form
        className="dialog-form"
        onSubmit={(event) => {
          event.preventDefault();
          void submit();
        }}
      >
        <label className="dialog-field">
          <span>Name</span>
          <input
            type="text"
            value={name}
            disabled={renaming}
            autoFocus
            onChange={(event) => {
              setName(event.target.value);
            }}
          />
        </label>
        {failure !== null && <InlineNotice>{failure}</InlineNotice>}
        <div className="dialog-actions">
          <Button disabled={renaming} onClick={onClose}>
            Cancel
          </Button>
          <Button
            variant="prominent"
            disabled={renaming || name.trim() === ""}
            onClick={() => {
              void submit();
            }}
          >
            Rename
          </Button>
        </div>
      </form>
    </ModalDialog>
  );
}
