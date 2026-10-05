import { useState } from "react";

import type { ProjectRow } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { renameProject } from "../../ipc/projects";
import { ModalDialog } from "./ModalDialog";

interface RenameProjectDialogProps {
  project: ProjectRow;
  onRenamed: () => void;
  onClose: () => void;
}

/** Edits only the project's displayed name; the core rechecks the displayed generation. */
export function RenameProjectDialog({ project, onRenamed, onClose }: RenameProjectDialogProps) {
  const [label, setLabel] = useState(project.label);
  const [failure, setFailure] = useState<string | null>(null);
  const [renaming, setRenaming] = useState(false);

  const rename = async () => {
    setRenaming(true);
    setFailure(null);
    try {
      await renameProject(project.id, label, project.catalog_generation);
      onRenamed();
    } catch (error: unknown) {
      setFailure(describeFailure(error));
    } finally {
      setRenaming(false);
    }
  };

  return (
    <ModalDialog title="Rename project" onCancel={onClose} busy={renaming}>
      <form
        className="dialog-form"
        onSubmit={(event) => {
          event.preventDefault();
          void rename();
        }}
      >
        <label className="dialog-field">
          <span>Name</span>
          <input
            type="text"
            value={label}
            disabled={renaming}
            autoFocus
            onChange={(event) => {
              setLabel(event.target.value);
            }}
          />
        </label>
        {failure !== null && (
          <p className="dialog-failure" role="alert">
            {failure}
          </p>
        )}
        <div className="dialog-actions">
          <button type="button" disabled={renaming} onClick={onClose}>
            Cancel
          </button>
          <button type="submit" className="dialog-default-action" disabled={renaming || label.trim() === ""}>
            Rename
          </button>
        </div>
      </form>
    </ModalDialog>
  );
}
