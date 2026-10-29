import { useCallback, useState } from "react";

import { Button, InlineNotice, ModalDialog } from "../../components";
import type { DiscussionOwner, ReferenceTarget } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { openReference } from "../../ipc/references";
import { detectPlatform, fileManagerLabel } from "../../theme/platform";

import "./fileReference.css";

interface OutsideReference {
  owner: DiscussionOwner;
  reference: string;
  target: Extract<ReferenceTarget, { OutsideRepository: unknown }>["OutsideRepository"];
}

/** Opens clicked citations and holds an outside destination for a separate, explicit choice. */
export function useFileReference() {
  const [outside, setOutside] = useState<OutsideReference | null>(null);
  const open = useCallback(async (owner: DiscussionOwner, reference: string) => {
    const target = await openReference(owner, reference);
    if ("OutsideRepository" in target) {
      setOutside({ owner, reference, target: target.OutsideRepository });
    }
    return target;
  }, []);

  return {
    openReference: open,
    confirmation:
      outside === null ? null : (
        <OutsideReferenceDialog
          request={outside}
          onClose={() => {
            setOutside(null);
          }}
        />
      ),
  };
}

/** Confirms only this citation and displayed path; failures keep the choice visible for retry. */
function OutsideReferenceDialog({ request, onClose }: { request: OutsideReference; onClose: () => void }) {
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const action = request.target.reveal_only
    ? fileManagerLabel(detectPlatform(navigator.userAgent))
    : "Open in native app";
  const confirm = () => {
    setBusy(true);
    setFailure(null);
    openReference(request.owner, request.reference, request.target.path).then(
      () => {
        onClose();
      },
      (error: unknown) => {
        setBusy(false);
        setFailure(describeFailure(error));
      },
    );
  };

  return (
    <ModalDialog title="File outside this repository" onCancel={onClose} busy={busy} dismissOnOutsidePress>
      <div className="dialog-form">
        <p className="dialog-note">This file is outside the originating repository.</p>
        <p className="file-reference-path">{request.target.path}</p>
        {failure !== null && <InlineNotice>{failure}</InlineNotice>}
        <div className="dialog-actions">
          <Button disabled={busy} onClick={onClose}>
            Cancel
          </Button>
          <Button variant="prominent" disabled={busy} onClick={confirm}>
            {action}
          </Button>
        </div>
      </div>
    </ModalDialog>
  );
}
