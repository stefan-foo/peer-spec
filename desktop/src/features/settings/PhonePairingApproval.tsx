import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Button, InlineNotice, ModalDialog } from "../../components";
import type { PendingPhone } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { approvePhone, declinePhone, phoneStatus } from "../../ipc/phone";
import { requestWindowAttention } from "../../ipc/window";
import "../collaboration/collaboration.css";
import "./phoneSettings.css";

export function phoneFingerprint(pin: string): string {
  return pin.slice(0, 16).match(/.{4}/g)?.join(" ") ?? "";
}

/** An explicitly opened pairing window survives navigating away from Settings. */
export function PhonePairingApproval({ onFinished }: { onFinished: () => void }) {
  const finished = useRef(onFinished);
  useEffect(() => {
    finished.current = onFinished;
  }, [onFinished]);
  const [pending, setPending] = useState<PendingPhone | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const acting = useRef(false);
  useEffect(() => {
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    async function poll() {
      try {
        const status = await phoneStatus();
        if (!active) return;
        const request = status.pending[0] ?? null;
        setPending(request);
        if (status.state === "Stopped" || (!request && !status.pairing_open)) {
          finished.current();
          return;
        }
      } catch (cause) {
        if (!active) return;
        setPending(null);
        setError(describeFailure(cause));
      }
      timer = setTimeout(() => void poll(), 1000);
    }
    void poll();
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, []);
  const attempt = pending?.attempt_id ?? pending?.pin;
  useEffect(() => {
    if (attempt && !document.hasFocus()) {
      void requestWindowAttention().catch((cause) => setError(describeFailure(cause)));
    }
  }, [attempt]);
  if (!pending) return null;
  const request = pending;
  async function decide(approve: boolean) {
    if (acting.current) return;
    acting.current = true;
    setBusy(true);
    setError(null);
    try {
      if (approve) await approvePhone(request.pin, request.attempt_id);
      else await declinePhone(request.pin, request.attempt_id);
      finished.current();
    } catch (cause) {
      setError(describeFailure(cause));
    } finally {
      acting.current = false;
      setBusy(false);
    }
  }
  return createPortal(
    <ModalDialog
      title="Pair this phone?"
      onCancel={() => void decide(false)}
      busy={busy}
      className="join-dialog"
    >
      <div className="share-body">
        <p>
          Check that <bdi>{pending.name}</bdi> shows the same{" "}
          {pending.comparison_code ? "code" : "fingerprint"}.
        </p>
        <p
          className={
            pending.comparison_code
              ? "share-code-digits join-code phone-approval-code"
              : "share-code-digits join-code"
          }
        >
          {pending.comparison_code ?? phoneFingerprint(pending.pin)}
        </p>
        {error && <InlineNotice>{error}</InlineNotice>}
      </div>
      <div className="dialog-actions">
        <Button autoFocus disabled={busy} onClick={() => void decide(false)}>
          Decline
        </Button>
        <Button variant="prominent" disabled={busy} onClick={() => void decide(true)}>
          {pending.comparison_code ? "Codes match" : "Approve phone"}
        </Button>
      </div>
    </ModalDialog>,
    document.body,
  );
}
