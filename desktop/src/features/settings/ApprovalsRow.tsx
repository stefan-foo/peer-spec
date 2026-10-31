import { type ReactElement, useCallback, useRef, useState } from "react";

import { Icon, MenuPopup } from "../../components";
import type { ProviderKind } from "../../generated/bindings";
import { ApprovalModeIcon } from "./ApprovalModeIcon";
import { SettingsRow } from "./SettingsRow";
import { approvalModeActions, approvalModeLabels, useProviderApprovals } from "./useProviderApprovals";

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
 * the provider offers and saved at once. The composer's options menu changes the same setting and
 * lists the same entries; the pop-up shows the current mode's icon as the composer chip does. It is
 * drawn like the other pop-up buttons but opens the shared menu, which can show the icons.
 */
export function ApprovalsRow({ provider }: { provider: ProviderKind }): ReactElement {
  const approvals = useProviderApprovals(provider);
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const close = useCallback(() => {
    setOpen(false);
  }, []);
  const { mode } = approvals;
  return (
    <SettingsRow
      label={approvalsLabel}
      info={approvalsInfo[provider]}
      status={approvals.status}
      onRetry={approvals.retry}
    >
      {mode !== null && (
        <span className="ps-popup" data-size="regular" data-disabled={approvals.busy}>
          <button
            ref={button}
            type="button"
            className="ps-popup-select settings-approvals-select"
            aria-haspopup="menu"
            aria-expanded={open}
            aria-label={approvalsLabel}
            disabled={approvals.busy}
            onClick={() => {
              setOpen((shown) => !shown);
            }}
            onKeyDown={(event) => {
              if (event.key === "ArrowDown" || event.key === "ArrowUp") {
                event.preventDefault();
                setOpen(true);
              }
            }}
          >
            <ApprovalModeIcon mode={mode} />
            <span className="settings-approvals-label">{approvalModeLabels[mode]}</span>
          </button>
          <span className="ps-popup-chevrons">
            <Icon name="menu" size={12} />
          </span>
          {open && (
            <MenuPopup
              label={approvalsLabel}
              actions={approvalModeActions(provider, approvals)}
              anchor={button}
              align="start"
              onDismiss={close}
              onCloseAll={() => {
                close();
                button.current?.focus();
              }}
            />
          )}
        </span>
      )}
    </SettingsRow>
  );
}
