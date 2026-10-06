import { type ReactElement, type ReactNode, useCallback, useState } from "react";

import { Button, ModalDialog } from "../../components";
import type { EditingJob } from "../../generated/bindings";
import type { EditingState } from "./useEditing";

/**
 * The warning before Run now starts a waiting Sequential request alongside other sessions (native
 * alert: "Run this request now?"). Cancel comes first and takes the focus, so Return and Escape
 * leave the queue as it is; the core checks the request, its prerequisites, capacity and the source
 * again when it starts.
 */
export function RunNowDialog({
  onCancel,
  onConfirm,
}: {
  onCancel: () => void;
  onConfirm: () => void;
}): ReactElement {
  return (
    <ModalDialog title="Run this request now?" onCancel={onCancel}>
      <div className="dialog-form">
        <p className="dialog-note">Runs alongside other sessions. Their changes may conflict.</p>
        <div className="dialog-actions">
          <Button onClick={onCancel}>Cancel</Button>
          <Button onClick={onConfirm}>Run now</Button>
        </div>
      </div>
    </ModalDialog>
  );
}

/**
 * Run now with its warning: `request` asks for a request the core offers Run now for
 * (`can_run_now`), `dialog` is the warning to render while one waits, and confirming starts the
 * request through the shared model. Nothing starts without the confirmation.
 */
export function useRunNow(editing: EditingState): {
  request: (job: EditingJob) => void;
  dialog: ReactNode;
} {
  const [pending, setPending] = useState<EditingJob | null>(null);
  const { actions, busy } = editing;
  const request = useCallback(
    (job: EditingJob) => {
      if (job.can_run_now && !busy) setPending(job);
    },
    [busy],
  );
  const dialog =
    pending === null ? null : (
      <RunNowDialog
        onCancel={() => {
          setPending(null);
        }}
        onConfirm={() => {
          setPending(null);
          void actions?.runNow(pending);
        }}
      />
    );
  return { request, dialog };
}
