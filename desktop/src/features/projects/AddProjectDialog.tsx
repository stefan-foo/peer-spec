import { useId, useState } from "react";

import { Button, InlineNotice } from "../../components";
import type { AddProjectResult } from "../../generated/bindings";
import { describeFailure, failureCode } from "../../ipc/host";
import { addProject, cancelOperation, chooseProjectFolder, newOperationId } from "../../ipc/projects";
import { ModalDialog } from "./ModalDialog";

interface AddProjectDialogProps {
  onAdded: (result: AddProjectResult) => void;
  /** Called after a cancelled scan too: the core may have registered the project before it stopped. */
  onCatalogMayHaveChanged: () => void;
  onClose: () => void;
}

/**
 * Add project (the native Add Project sheet): the name to show and a folder chosen in the native
 * dialog, or typed as an absolute path. Choosing a folder fills a blank name with the folder's
 * name. While the core scans the folder, Cancel stops the scan and keeps the form and its input.
 */
export function AddProjectDialog({ onAdded, onCatalogMayHaveChanged, onClose }: AddProjectDialogProps) {
  const [path, setPath] = useState("");
  const [label, setLabel] = useState("");
  const [failure, setFailure] = useState<string | null>(null);
  const [operationId, setOperationId] = useState<string | null>(null);
  const [choosing, setChoosing] = useState(false);
  const folderId = useId();
  const adding = operationId !== null;
  const canAdd = !adding && path.trim() !== "" && label.trim() !== "";

  const choose = async () => {
    setChoosing(true);
    try {
      const chosen = await chooseProjectFolder();
      if (chosen !== null) {
        setPath(chosen.path);
        if (label.trim() === "" && chosen.name !== null) {
          setLabel(chosen.name);
        }
      }
    } catch (error: unknown) {
      setFailure(describeFailure(error));
    } finally {
      setChoosing(false);
    }
  };

  const add = async () => {
    if (!canAdd) {
      return;
    }
    const id = newOperationId();
    setOperationId(id);
    setFailure(null);
    try {
      onAdded(await addProject(id, path, label));
    } catch (error: unknown) {
      onCatalogMayHaveChanged();
      if (failureCode(error) !== "cancelled") {
        setFailure(describeFailure(error));
      }
    } finally {
      setOperationId(null);
    }
  };

  const cancel = () => {
    if (operationId === null) {
      onClose();
      return;
    }
    cancelOperation(operationId).catch((error: unknown) => {
      setFailure(`The scan could not be cancelled: ${describeFailure(error)}`);
    });
  };

  return (
    <ModalDialog title="Add project" onCancel={cancel} busy={adding} className="add-project-dialog">
      <form
        className="dialog-form"
        onSubmit={(event) => {
          event.preventDefault();
          void add();
        }}
        onKeyDown={(event) => {
          if (event.key === "Enter" && event.target instanceof HTMLInputElement) {
            event.preventDefault();
            void add();
          }
        }}
      >
        <label className="dialog-field">
          <span>Name</span>
          <input
            type="text"
            value={label}
            disabled={adding}
            autoFocus
            onChange={(event) => {
              setLabel(event.target.value);
            }}
          />
        </label>
        <div className="dialog-field">
          <label htmlFor={folderId}>Folder</label>
          <span className="dialog-field-row">
            <input
              id={folderId}
              type="text"
              value={path}
              placeholder="Choose a folder"
              spellCheck={false}
              disabled={adding}
              onChange={(event) => {
                setPath(event.target.value);
              }}
            />
            <Button disabled={adding || choosing} onClick={() => void choose()}>
              Choose…
            </Button>
          </span>
        </div>
        {failure !== null && <InlineNotice>{failure}</InlineNotice>}
        <div className="dialog-actions">
          {adding && (
            <span className="dialog-status" role="status">
              Scanning project…
            </span>
          )}
          <Button onClick={cancel}>Cancel</Button>
          <Button variant="prominent" disabled={!canAdd} onClick={() => void add()}>
            Add
          </Button>
        </div>
      </form>
    </ModalDialog>
  );
}
