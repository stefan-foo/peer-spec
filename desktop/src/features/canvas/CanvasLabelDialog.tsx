import { useState } from "react";

import { Button, ModalDialog } from "../../components";

/**
 * The sheet that names a section or labels a step (SPEC-024 REQ-234): one line, Cancel and Save
 * (Return saves). A section needs a name; a step's empty label removes it.
 */
export function CanvasLabelDialog({
  title,
  fieldLabel,
  initial,
  required,
  onSave,
  onCancel,
}: {
  title: string;
  fieldLabel: string;
  initial: string;
  /** An empty value cannot be saved (a section's name). */
  required: boolean;
  onSave: (value: string) => void;
  onCancel: () => void;
}) {
  const [value, setValue] = useState(initial);
  const trimmed = value.trim();
  const canSave = (!required || trimmed !== "") && trimmed !== initial.trim();
  const save = () => {
    if (canSave) onSave(trimmed);
  };
  return (
    <ModalDialog title={title} onCancel={onCancel} dismissOnOutsidePress>
      <form
        className="dialog-form"
        onSubmit={(event) => {
          event.preventDefault();
          save();
        }}
      >
        <label className="dialog-field">
          <span>{fieldLabel}</span>
          <input
            type="text"
            autoComplete="off"
            spellCheck={false}
            autoFocus
            value={value}
            onChange={(event) => {
              setValue(event.target.value);
            }}
          />
        </label>
        <div className="dialog-actions">
          <Button onClick={onCancel}>Cancel</Button>
          <Button variant="prominent" submit disabled={!canSave}>
            Save
          </Button>
        </div>
      </form>
    </ModalDialog>
  );
}
