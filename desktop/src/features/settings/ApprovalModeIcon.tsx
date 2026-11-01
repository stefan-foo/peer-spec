import type { ReactElement } from "react";

import { Icon } from "../../components";
import type { ApprovalMode } from "../../generated/bindings";
import { approvalModeIcons } from "./useProviderApprovals";

import "./approvals.css";

/**
 * The icon of an approval mode, on the composer chip and the Settings > Providers pop-up. Full
 * access is tinted as a caution so a risky mode is visible without opening the menu; `failed` (the
 * mode could not be read) shows a warning in the same tint. Decorative: the control around it
 * carries the accessible name.
 */
export function ApprovalModeIcon({ mode }: { mode: ApprovalMode | "failed" }): ReactElement {
  return (
    <span className="approval-mode-icon" data-approval-mode={mode}>
      <Icon name={mode === "failed" ? "warning" : approvalModeIcons[mode]} size={14} />
    </span>
  );
}
