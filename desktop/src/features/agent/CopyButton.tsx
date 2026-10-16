import { type ReactElement, useEffect, useRef, useState } from "react";

import { Button } from "../../components";
import { writeClipboardText } from "../../ipc/clipboard";
import { describeFailure } from "../../ipc/host";

/** How long the outcome of copying stays beside the button. */
const copyStatusMilliseconds = 2000;

/**
 * A Copy button for text the page shows read-only. `read` resolves to the text at the moment of
 * copying, so a caller can load text that was not yet shown. The outcome ("Copied", or why copying
 * failed) is announced beside the button for a moment.
 */
export function CopyButton({ read }: { read: () => string | Promise<string> }): ReactElement {
  const [status, setStatus] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const timer = useRef<number | undefined>(undefined);
  useEffect(
    () => () => {
      window.clearTimeout(timer.current);
    },
    [],
  );

  const copy = async (): Promise<void> => {
    setBusy(true);
    let outcome = "Copied";
    try {
      await writeClipboardText(await read());
    } catch (error: unknown) {
      outcome = `Could not copy: ${describeFailure(error)}`;
    }
    setBusy(false);
    setStatus(outcome);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      setStatus(null);
    }, copyStatusMilliseconds);
  };

  return (
    <span className="agent-input-copy">
      <Button
        size="small"
        disabled={busy}
        onClick={() => {
          void copy();
        }}
      >
        Copy
      </Button>
      <span className="agent-input-copy-status" role="status">
        {status}
      </span>
    </span>
  );
}
