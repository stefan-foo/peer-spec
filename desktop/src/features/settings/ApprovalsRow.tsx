import { type ReactElement, useEffect, useState } from "react";

import { PopUpButton } from "../../components";
import type { ApprovalMode, ProviderKind } from "../../generated/bindings";
import { describeFailure } from "../../ipc/host";
import { providerApprovals, saveProviderApprovalMode } from "../../ipc/agentSettings";
import { useSavedChoice } from "./savedChoice";
import { SettingsRow } from "./SettingsRow";

/** The row's label in Settings > Providers. */
export const approvalsLabel = "Approvals";

/** The label of each approval mode. */
const modeLabels: Readonly<Record<ApprovalMode, string>> = {
  ask: "Ask",
  auto_review: "Auto review",
  full_access: "Full access",
};

/** The explanation behind each provider's row: who decides an action outside the allowed rules. */
const approvalsInfo: Readonly<Record<ProviderKind, { title: string; details: string }>> = {
  codex: {
    title: "About approvals",
    details:
      "Ask: an action outside Codex's sandbox, such as a command that needs the network while Web access is off, asks you in the discussion. Auto review: Codex's own reviewer decides, from the next turn. Full access: Peer Spec allows every such request at once. Edits still go through proposals.",
  },
  claude: {
    title: "About approvals",
    details:
      "Ask: an action outside the allowed rules asks you in the discussion. Auto review: Claude Code's auto mode decides, from the next turn; if the account's model doesn't offer it, the turn stops. Full access: Peer Spec allows every such request at once. Edits still go through proposals.",
  },
  opencode: {
    title: "About approvals",
    details:
      "Ask: each command asks you in the discussion. Full access: Peer Spec allows every request at once. OpenCode's commands run without a sandbox.",
  },
};

/**
 * "Approvals" of one provider: who decides actions outside its allowed rules, chosen from the modes
 * the provider offers and saved at once.
 */
export function ApprovalsRow({ provider }: { provider: ProviderKind }): ReactElement {
  const [offered, setOffered] = useState<readonly ApprovalMode[]>([]);
  const [readFailure, setReadFailure] = useState<string | null>(null);
  const choice = useSavedChoice<ApprovalMode>(async (mode) => {
    await saveProviderApprovalMode(provider, mode);
  });
  const { load } = choice;
  useEffect(() => {
    let current = true;
    providerApprovals(provider).then(
      (approvals) => {
        if (!current) return;
        setOffered(approvals.offered);
        load(approvals.mode);
      },
      (error: unknown) => {
        if (current) setReadFailure(describeFailure(error));
      },
    );
    return () => {
      current = false;
    };
  }, [provider, load]);

  return (
    <SettingsRow
      label={approvalsLabel}
      info={approvalsInfo[provider]}
      status={readFailure === null ? choice.status : { kind: "failed", message: readFailure }}
      {...(readFailure === null ? { onRetry: choice.retry } : {})}
    >
      {choice.value !== null && (
        <PopUpButton<ApprovalMode>
          label={approvalsLabel}
          options={offered.map((mode) => ({ value: mode, label: modeLabels[mode] }))}
          value={choice.value}
          disabled={choice.busy}
          onChange={choice.choose}
        />
      )}
    </SettingsRow>
  );
}
