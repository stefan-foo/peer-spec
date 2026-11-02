import type { ReactElement } from "react";

import { Button, InlineNotice, ModalDialog } from "../../components";
import type { AvailableUpdate, UpdateStatus } from "../../generated/bindings";
import { UpdateNotes } from "./UpdateNotes";
import { UpdateProgress } from "./UpdateProgress";
import { installAndRestart, openDownloadLink, postpone } from "./updateActions";
import { updateFailureTitle, updateNotes } from "./updateModel";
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
  const state = status.state;
  const downloads = status.support.kind === "supported" && status.support.method === "download";
  const notes = updateNotes(update);
  return (
    <ModalDialog
      title={`Peer Spec ${update.version} is available`}
      onCancel={onClose}
      className="update-dialog"
    >
      <div className="dialog-form">
        {notes !== null && <UpdateNotes notes={notes} />}
        <UpdateProgress state={state} />
        {state.kind === "failed" && (
          <InlineNotice title={updateFailureTitle(state.stage)}>{state.message}</InlineNotice>
        )}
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
          <Button
            variant="prominent"
            autoFocus
            disabled={state.kind === "downloading" || state.kind === "installing" || action.busy}
            onClick={() => {
              if (downloads) {
                action.run(openDownloadLink);
                return;
              }
              action.run(async () => {
                if (await installAndRestart(state)) onClose();
              });
            }}
          >
            {downloads ? "Download" : "Install and restart"}
          </Button>
        </div>
      </div>
    </ModalDialog>
  );
}
