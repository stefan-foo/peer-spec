import { useId, useRef, useState } from "react";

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
 * Add project: a folder chosen in the native dialog (or typed as an absolute path) and the name to
 * show. While the core scans the folder, Cancel stops the scan and keeps the form and its input.
 */
export function AddProjectDialog({ onAdded, onCatalogMayHaveChanged, onClose }: AddProjectDialogProps) {
  const [path, setPath] = useState("");
  const [label, setLabel] = useState("");
  const [failure, setFailure] = useState<string | null>(null);
  const [operationId, setOperationId] = useState<string | null>(null);
  const [choosing, setChoosing] = useState(false);
  const nameRef = useRef<HTMLInputElement>(null);
  const folderId = useId();
  const adding = operationId !== null;

  const choose = async () => {
    setChoosing(true);
    try {
      const chosen = await chooseProjectFolder();
      if (chosen !== null) {
        setPath(chosen.path);
        if (label.trim() === "" && chosen.name !== null) {
          setLabel(chosen.name);
        }
        nameRef.current?.focus();
      }
    } catch (error: unknown) {
      setFailure(describeFailure(error));
    } finally {
      setChoosing(false);
    }
  };

  const add = async () => {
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
    <ModalDialog title="Add project" onCancel={cancel} busy={adding}>
      <form
        className="dialog-form"
        onSubmit={(event) => {
          event.preventDefault();
          void add();
        }}
      >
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
            <button type="button" disabled={adding || choosing} onClick={() => void choose()}>
              Choose…
            </button>
          </span>
        </div>
        <label className="dialog-field">
          <span>Name</span>
          <input
            ref={nameRef}
            type="text"
            value={label}
            disabled={adding}
            onChange={(event) => {
              setLabel(event.target.value);
            }}
          />
        </label>
        {adding && (
          <p className="dialog-status" role="status">
            Looking for specifications…
          </p>
        )}
        {failure !== null && (
          <p className="dialog-failure" role="alert">
            {failure}
          </p>
        )}
        <div className="dialog-actions">
          <button type="button" onClick={cancel}>
            Cancel
          </button>
          <button
            type="submit"
            className="dialog-default-action"
            disabled={adding || path.trim() === "" || label.trim() === ""}
          >
            Add
          </button>
        </div>
      </form>
    </ModalDialog>
  );
}
