import { type ReactElement, useCallback, useEffect, useRef, useState } from "react";

import { useSettingsChanged } from "../../app/useSettingsChanged";
import { Button, InfoButton, InlineNotice } from "../../components";
import type { ContainmentStatusView, ProviderKind } from "../../generated/bindings";
import { containmentStatus } from "../../ipc/agentSettings";
import { describeFailure, failureCode } from "../../ipc/host";
import { cancelOperation, newOperationId } from "../../ipc/projects";
import { GuardedButton } from "./GuardedButton";
import { ContainmentMatrix, EnforcementTag } from "../agent/ContainmentMatrix";
import { operatingSystemLabel } from "../agent/runPresentation";
import "../agent/agent.css";

const info = {
  title: "About protection",
  details:
    "What new agent contexts get on this computer, from the core: the policy version and the label each protection is expected to have. Before every session Peer Spec checks these rules with a short test inside Codex’s sandbox and refuses the turn naming any that fails; a run’s details show what that check verified. Checking here asks Codex for its sandbox and integration settings only. It starts no agent turn and no test.",
};

/** What the page knows about the last check. */
type Check =
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "ready"; status: ContainmentStatusView; stale: boolean }
  | { kind: "failed"; message: string };

/**
 * The protection of new agent contexts for a provider whose sandbox the core can read on request
 * (`ProtectionCheck::OnRequest`, Codex; REQ-053.8, SPEC-021 REQ-142.1): the weakest expected
 * label, the policy version and, behind a disclosure, the matrix and the integrations Codex
 * reports. It is the body of the Protection block of that provider's details. Opening Settings
 * starts nothing; the core's `containment_status` runs when the person presses Check, and only
 * asks Codex for its settings (REQ-057.5). `refusal` says why Check is unavailable (the provider is
 * off). Every label and the weakest one are the core's.
 */
export function ProtectionStatus({
  provider,
  refusal,
}: {
  provider: ProviderKind;
  refusal: string | null;
}): ReactElement {
  const [check, setCheck] = useState<Check>({ kind: "idle" });
  const operation = useRef<string | null>(null);
  // Whether the settings changed while a check was running, which makes its result old on arrival.
  const changedDuringCheck = useRef(false);

  // The integrations the status lists follow the switches, so a change makes the result old.
  useSettingsChanged("Agent", () => {
    if (operation.current !== null) changedDuringCheck.current = true;
    setCheck((current) => (current.kind === "ready" ? { ...current, stale: true } : current));
  });

  // A check still running when the page goes is cancelled, so the provider child ends with it.
  useEffect(
    () => () => {
      if (operation.current !== null) void cancelOperation(operation.current).catch(() => undefined);
    },
    [],
  );

  const start = useCallback((): void => {
    if (operation.current !== null) return;
    const operationId = newOperationId();
    operation.current = operationId;
    changedDuringCheck.current = false;
    setCheck({ kind: "checking" });
    containmentStatus(provider, operationId).then(
      (status) => {
        operation.current = null;
        setCheck({ kind: "ready", status, stale: changedDuringCheck.current });
      },
      (error: unknown) => {
        operation.current = null;
        setCheck(
          failureCode(error) === "cancelled"
            ? { kind: "idle" }
            : { kind: "failed", message: describeFailure(error) },
        );
      },
    );
  }, [provider]);

  const cancel = useCallback((): void => {
    if (operation.current !== null) void cancelOperation(operation.current).catch(() => undefined);
  }, []);

  return (
    <>
      <div className="settings-protection-line">
        <span>Sandbox for new agent contexts</span>
        <InfoButton title={info.title} details={info.details} />
        {check.kind === "ready" && check.status.expected.weakest_label !== null && (
          <>
            {/* Without Codex's answer the label is the matrix's alone, not a verified result. */}
            {!("Unavailable" in check.status.provider) && (
              <EnforcementTag enforcement={check.status.expected.weakest_label} />
            )}
            <span className="settings-secondary">
              {`Policy ${String(check.status.expected.policy_version)} on ${operatingSystemLabel(check.status.expected.operating_system)}`}
            </span>
          </>
        )}
        {check.kind === "checking" && <span className="settings-secondary">Checking…</span>}
        <span className="settings-spacer" />
        {check.kind === "checking" && <Button onClick={cancel}>Cancel</Button>}
        <GuardedButton disabled={check.kind === "checking"} refusal={refusal} onClick={start}>
          Check protection
        </GuardedButton>
      </div>
      {check.kind === "failed" && (
        <InlineNotice title="Protection could not be read">{check.message}</InlineNotice>
      )}
      {check.kind === "ready" && <ProtectionResult status={check.status} stale={check.stale} />}
    </>
  );
}

function ProtectionResult({
  status,
  stale,
}: {
  status: ContainmentStatusView;
  stale: boolean;
}): ReactElement {
  const { provider } = status;
  return (
    <>
      {stale && (
        <p className="settings-caption">Settings changed since this check. Check again to update it.</p>
      )}
      {"Unavailable" in provider && (
        <InlineNotice severity="warning" title="Codex could not be asked">
          {`${provider.Unavailable.reason} The labels below are the ones expected on this computer.`}
        </InlineNotice>
      )}
      {"Read" in provider && provider.Read.sandbox === "NotElevated" && (
        <InlineNotice severity="warning" title="Codex’s Windows sandbox is not set up in elevated mode">
          Agent turns are refused until you set up the elevated sandbox in Codex. Peer Spec does not run that
          setup.
        </InlineNotice>
      )}
      {"Read" in provider && provider.Read.sandbox === "Elevated" && (
        <p className="settings-caption">Codex’s elevated Windows sandbox is set up.</p>
      )}
      <details className="settings-details">
        <summary>Details</summary>
        <div className="agent-run-details settings-protection-details">
          <p className="agent-run-details-caption">
            {`Expected before each session (policy version ${String(status.expected.policy_version)}, probe version ${String(status.expected.probe_version)}).`}
          </p>
          <ContainmentMatrix containment={status.expected} />
        </div>
      </details>
    </>
  );
}
