import type { ReactElement } from "react";

import { Button, InlineNotice, ModalDialog } from "../../components";
import type { AvailableUpdate, UpdateStatus } from "../../generated/bindings";
import { UpdateInstallButton } from "./UpdateInstallButton";
import { UpdateNotes } from "./UpdateNotes";
import { UpdateStateNotices } from "./UpdateStateNotices";
import { postpone } from "./updateActions";
import { updateNotes } from "./updateModel";
import { useUpdateAction } from "./useUpdateAction";

/**
 * The title-bar button's dialog (SPEC-013 D9, D11): the update's version and notes, Later and
 * Install and restart (Download where the build cannot install itself). Install and restart starts
 * the download; the dialog may be closed meanwhile, the download goes on and the title bar keeps
 * showing the button. Later hides the button for this version until the next launch.
 */
export function UpdateDialog({
  status,
  update,
  onClose,
}: {
  status: UpdateStatus;
  update: AvailableUpdate;
  onClose: () => void;
}): ReactElement {
  const action = useUpdateAction();
  const notes = updateNotes(update);
  return (
    <ModalDialog
      title={`Peer Spec ${update.version} is available`}
      onCancel={onClose}
      className="update-dialog"
    >
      <div className="dialog-form">
        {notes !== null && <UpdateNotes notes={notes} />}
        <UpdateStateNotices state={status.state} />
        {action.failure !== null && <InlineNotice>{action.failure}</InlineNotice>}
        <div className="dialog-actions">
          <Button
            disabled={action.busy}
            onClick={() => {
              action.run(async () => {
                await postpone();
                onClose();
              });
            }}
          >
            Later
          </Button>
          <UpdateInstallButton status={status} action={action} autoFocus onQuitFlowRequested={onClose} />
        </div>
      </div>
    </ModalDialog>
  );
}
