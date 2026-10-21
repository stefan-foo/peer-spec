import type { ReactElement } from "react";

import { PopUpButton } from "../../components";
import type { ApprovalMode, ProviderKind } from "../../generated/bindings";
import { SettingsRow } from "./SettingsRow";
import { approvalModeLabels, useProviderApprovals } from "./useProviderApprovals";

/** The row's label in Settings > Providers. */
export const approvalsLabel = "Approvals";

/** The explanation behind each provider's row: who decides an action outside the allowed rules. */
const approvalsInfo: Readonly<Record<ProviderKind, { title: string; details: string }>> = {
  codex: {
    title: "About approvals",
    details:
      "What happens when Codex needs more than its sandbox allows, such as a command that needs the network while Web access is off. Ask: you decide in the discussion. Auto review: Codex's reviewer decides, from the next turn. Full access: every such request is allowed. Allow all on a request switches to Full access. Edits still go through proposals.",
  },
  claude: {
    title: "About approvals",
    details:
      "What happens when Claude Code needs something outside the allowed rules. Ask: you decide in the discussion. Auto review: Claude Code's auto mode decides, from the next turn; the turn stops if the account's model doesn't offer it. Full access: every such request is allowed. Allow all on a request switches to Full access. Edits still go through proposals.",
  },
  opencode: {
    title: "About approvals",
    details:
      "Ask: you decide each command in the discussion. Full access: every request is allowed. Allow all on a request switches to Full access. OpenCode has no automatic reviewer, and its commands run without a sandbox.",
  },
};

/**
 * "Approvals" of one provider: who decides actions outside its allowed rules, chosen from the modes
 * the provider offers and saved at once. The composer's options menu changes the same setting.
 */
export function ApprovalsRow({ provider }: { provider: ProviderKind }): ReactElement {
  const approvals = useProviderApprovals(provider);
  return (
    <SettingsRow
      label={approvalsLabel}
      info={approvalsInfo[provider]}
      status={
        approvals.readFailure === null ? approvals.status : { kind: "failed", message: approvals.readFailure }
      }
      {...(approvals.readFailure === null ? { onRetry: approvals.retry } : {})}
    >
      {approvals.mode !== null && (
        <PopUpButton<ApprovalMode>
          label={approvalsLabel}
          options={approvals.offered.map((mode) => ({ value: mode, label: approvalModeLabels[mode] }))}
          value={approvals.mode}
          disabled={approvals.busy}
          onChange={approvals.choose}
        />
      )}
    </SettingsRow>
  );
}
