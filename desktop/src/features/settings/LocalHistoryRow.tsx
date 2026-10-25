import { type ReactElement, useCallback, useEffect, useRef, useState } from "react";

import { Button, formatBytes, InlineNotice, ModalDialog } from "../../components";
import { clearLocalHistory, localHistorySize } from "../../ipc/history";
import { describeFailure, hasHost } from "../../ipc/host";
import { SettingsRow } from "./SettingsRow";

const info = {
  title: "About local history",
  details:
    "Peer Spec keeps the versions of designs on this device only, so you can view or restore an earlier one: the last 5 days with changes and up to 100 versions per document. Clearing removes those versions. Files, discussions and change cards stay.",
};

/**
 * The Local history row of Settings → Storage (SPEC-024 REQ-240.5): what the versions kept for
 * Version history take on this device, and Clear history…, which removes them for every document
 * after a confirmation.
 */
export function LocalHistoryRow(): ReactElement {
  const [size, setSize] = useState<number | null>(null);
  const [confirming, setConfirming] = useState(false);
  const [working, setWorking] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const mounted = useRef(true);

  const measure = useCallback(() => {
    localHistorySize().then(
      (bytes) => {
        if (mounted.current) setSize(bytes);
      },
      (error: unknown) => {
        if (mounted.current) setFailure(describeFailure(error));
      },
    );
  }, []);
  useEffect(() => {
    mounted.current = true;
    if (hasHost()) measure();
    return () => {
      mounted.current = false;
    };
  }, [measure]);

  const clear = useCallback(() => {
    setConfirming(false);
    setFailure(null);
    setWorking(true);
    clearLocalHistory("All").then(
      () => {
        if (!mounted.current) return;
        setWorking(false);
        measure();
      },
      (error: unknown) => {
        if (!mounted.current) return;
        setWorking(false);
        setFailure(describeFailure(error));
      },
    );
  }, [measure]);

  return (
    <>
      <SettingsRow
        label="Version history"
        info={info}
        {...(size === null ? {} : { description: `${formatBytes(size)} kept on this device` })}
      >
        {/* aria-disabled, not disabled: focus stays on the button while the history is cleared. */}
        <Button
          aria-disabled={working}
          onClick={() => {
            if (!working) setConfirming(true);
          }}
        >
          Clear history…
        </Button>
      </SettingsRow>
      {failure !== null && <InlineNotice>{failure}</InlineNotice>}
      {confirming && (
        <ModalDialog
          title="Clear local history?"
          onCancel={() => {
            setConfirming(false);
          }}
          dismissOnOutsidePress
        >
          <div className="dialog-form">
            <p className="dialog-note">
              Remove every kept version of every document on this device. Files, discussions and change cards
              stay; Undo and Redo then stop reaching the cleared versions.
            </p>
            <div className="dialog-actions">
              <Button
                onClick={() => {
                  setConfirming(false);
                }}
              >
                Cancel
              </Button>
              <Button variant="prominent" onClick={clear}>
                Clear history
              </Button>
            </div>
          </div>
        </ModalDialog>
      )}
    </>
  );
}
