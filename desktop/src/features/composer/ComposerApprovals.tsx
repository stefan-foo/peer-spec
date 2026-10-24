import { type ReactElement, useCallback, useLayoutEffect, useRef, useState } from "react";

import { Icon, type IconName, IconButton, InlineNotice, type MenuAction, MenuPopup } from "../../components";
import type { ApprovalMode, ProviderKind } from "../../generated/bindings";
import {
  approvalModeLabels,
  approvalModes,
  approvalModeUnavailable,
  useProviderApprovals,
} from "../settings/useProviderApprovals";

/** The glyph of each approval mode in the composer row; Full access reads as a caution. */
const approvalIcons: Readonly<Record<ApprovalMode, IconName>> = {
  ask: "question",
  auto_review: "selected",
  full_access: "warning",
};

/**
 * The approval mode of the chosen model's provider as an icon button in the composer row, and the
 * menu behind it (Ask, Auto review and Full access, the current one checked, a mode the provider
 * does not offer disabled with the reason). It is the same setting as Settings > Providers, so a
 * choice here applies to every discussion of the provider. The icon follows the saved mode, so a
 * risky mode is visible without opening the menu. Nothing is shown without a provider; while the
 * mode is being read an empty slot of the button's size keeps the row from shifting.
 */
export function ComposerApprovals({ provider }: { provider: ProviderKind | null }): ReactElement {
  const approvals = useProviderApprovals(provider);
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const focusAfterChoice = useRef(false);
  const close = useCallback(() => {
    setOpen(false);
  }, []);
  useLayoutEffect(() => {
    if (!open && focusAfterChoice.current) {
      focusAfterChoice.current = false;
      button.current?.focus();
    }
  }, [open]);

  const failed = approvals.status.kind === "failed";
  if (provider === null) return <></>;
  // The room is kept while the mode of a newly chosen provider is read, so the chip does not shift under an open menu.
  if (approvals.mode === null && !failed)
    return <span className="composer-approvals-pending" aria-hidden="true" />;

  const actions: MenuAction[] = approvalModes.map((mode) => ({
    id: `approvals:${mode}`,
    label: approvalModeLabels[mode],
    checked: approvals.mode === mode,
    disabled: approvals.busy || !approvals.offered.includes(mode),
    title:
      approvals.mode !== null && !approvals.offered.includes(mode)
        ? approvalModeUnavailable(provider, mode)
        : undefined,
    onSelect: () => {
      approvals.choose(mode);
    },
  }));
  if (approvals.status.kind === "failed") {
    actions.push({
      id: "approvals-failure",
      kind: "control",
      label: "Approvals failure",
      separated: true,
      content: <InlineNotice density="compact">{approvals.status.message}</InlineNotice>,
    });
  }

  const name = approvals.mode === null ? "unavailable" : approvalModeLabels[approvals.mode];
  return (
    <>
      <IconButton
        ref={button}
        size="small"
        label={`Approvals: ${name}`}
        icon={<Icon name={approvals.mode === null ? "warning" : approvalIcons[approvals.mode]} size={14} />}
        aria-haspopup="menu"
        aria-expanded={open}
        data-approvals={approvals.mode ?? "failed"}
        onClick={() => {
          setOpen((shown) => !shown);
        }}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown") {
            event.preventDefault();
            setOpen(true);
          }
        }}
      />
      {open && (
        <MenuPopup
          label="Approvals"
          actions={actions}
          anchor={button}
          align="end"
          onDismiss={close}
          onCloseAll={() => {
            focusAfterChoice.current = true;
            close();
          }}
        />
      )}
    </>
  );
}
