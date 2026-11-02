import { type ReactElement, useState } from "react";

import { Button } from "../../components";
import { UpdateDialog } from "./UpdateDialog";
import { offeredUpdate, useUpdateStatus } from "./updateStatusStore";

import "./updates.css";

/**
 * The compact Update button of the main window's title bar (SPEC-013 D9, D11). It shows while the
 * updater carries an update that the person has not postponed with Later, and opens
 * {@link UpdateDialog}. Nothing shows where the host reports no status.
 */
export function UpdateTitleButton(): ReactElement | null {
  const status = useUpdateStatus();
  const [open, setOpen] = useState(false);
  const update = offeredUpdate(status);
  if (status === null || update === null) {
    // The update went away (postponed, installed or withdrawn): the next one opens a fresh dialog.
    if (open) setOpen(false);
    return null;
  }
  return (
    <>
      <Button
        size="small"
        aria-haspopup="dialog"
        onClick={() => {
          setOpen(true);
        }}
      >
        Update
      </Button>
      {open && (
        <UpdateDialog
          status={status}
          update={update}
          onClose={() => {
            setOpen(false);
          }}
        />
      )}
    </>
  );
}
