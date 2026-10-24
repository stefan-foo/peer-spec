import { type ReactElement, useState } from "react";

import { Icon, type IconName, InlineNotice, type MenuAction, MenuButton } from "../../components";
import type { ApprovalMode, ProviderKind } from "../../generated/bindings";
import {
  approvalModeLabels,
  approvalModes,
  approvalModeUnavailable,
  useProviderApprovals,
} from "../settings/useProviderApprovals";

/** The glyph of each approval mode in the composer row; Full access reads as a caution. */
const approvalIcons: Readonly<Record<ApprovalMode, IconName>> = {
  ask: "ask",
  auto_review: "selected",
  full_access: "warning",
};

/**
 * The approval mode of the chosen model's provider as an icon button left of the model chip in the composer row, and the
 * menu behind it (Ask, Auto review and Full access, the current one checked, a mode the provider
 * does not offer disabled with the reason). It is the same setting as Settings > Providers, so a
 * choice here applies to every discussion of the provider. The icon follows the saved mode, so a
 * risky mode is visible without opening the menu; the wrapper carries it as `data-approvals`
 * (`failed` when the mode could not be read). Nothing is shown without a provider; while the mode
 * is being read an empty slot of the button's size keeps the row from shifting.
 */
export function ComposerApprovals({ provider }: { provider: ProviderKind | null }): ReactElement {
  const approvals = useProviderApprovals(provider);
  const [open, setOpen] = useState(false);
  if (provider === null) return <></>;
  const { mode, status } = approvals;
  // The room is kept while the mode of a newly chosen provider is read, so the chip does not shift under an open menu.
  if (mode === null && status.kind !== "failed") {
    return <span className="composer-approvals-pending" aria-hidden="true" />;
  }

  const actions: MenuAction[] = approvalModes.map((choice) => {
    const unavailable = !approvals.offered.includes(choice);
    return {
      id: `approvals:${choice}`,
      label: approvalModeLabels[choice],
      checked: mode === choice,
      disabled: approvals.busy || unavailable,
      title: unavailable && mode !== null ? approvalModeUnavailable(provider, choice) : undefined,
      onSelect: () => {
        approvals.choose(choice);
      },
    };
  });
  if (status.kind === "failed") {
    actions.push({
      id: "approvals-failure",
      kind: "control",
      label: "Approvals failure",
      separated: true,
      content: <InlineNotice density="compact">{status.message}</InlineNotice>,
    });
  }

  return (
    <span className="composer-approvals" data-approvals={mode ?? "failed"}>
      <MenuButton
        label={`Approvals: ${mode === null ? "unavailable" : approvalModeLabels[mode]}`}
        icon={<Icon name={mode === null ? "warning" : approvalIcons[mode]} size={14} />}
        actions={actions}
        open={open}
        onOpenChange={setOpen}
      />
    </span>
  );
}
