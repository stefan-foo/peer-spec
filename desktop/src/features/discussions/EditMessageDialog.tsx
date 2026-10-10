import { useState } from "react";

import { Button, InlineNotice, ModalDialog } from "../../components";
import type { Message } from "../../generated/bindings";
import { correctMessage } from "../../ipc/discussions";
import { describeFailure } from "../../ipc/host";

/**
 * The native Edit message sheet: the person's last comment in a text box, Cancel and Save. The core
 * decides whether the message can still be corrected and refuses one an agent already received;
 * its reason is shown here. Not dismissible while saving.
 */
export function EditMessageDialog({
  message,
  onSaved,
  onClose,
}: {
  message: Message;
  onSaved: () => void;
  onClose: () => void;
}) {
  const [body, setBody] = useState(message.body);
  const [failure, setFailure] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  const save = () => {
    setSaving(true);
    setFailure(null);
    correctMessage(message.id, message.version, body).then(
      () => {
        setSaving(false);
        onSaved();
      },
      (error: unknown) => {
        setSaving(false);
        setFailure(describeFailure(error));
      },
    );
  };

  const canSave = !saving && body.trim() !== "";

  return (
    <ModalDialog title="Edit comment" onCancel={onClose} busy={saving} className="edit-message-dialog">
      <div className="dialog-form">
        <textarea
          className="edit-message-text"
          aria-label="Message"
          autoComplete="off"
          value={body}
          autoFocus
          disabled={saving}
          onChange={(event) => {
            setBody(event.target.value);
          }}
          onKeyDown={(event) => {
            // Return adds a line here, so Ctrl or Cmd with Return saves (never while composing text).
            if (event.key === "Enter" && (event.ctrlKey || event.metaKey) && !event.nativeEvent.isComposing) {
              event.preventDefault();
              if (canSave) save();
            }
          }}
        />
        {failure !== null && <InlineNotice>{failure}</InlineNotice>}
        <div className="dialog-actions">
          <Button disabled={saving} onClick={onClose}>
            Cancel
          </Button>
          <Button variant="prominent" disabled={!canSave} onClick={save}>
            Save
          </Button>
        </div>
      </div>
    </ModalDialog>
  );
}
