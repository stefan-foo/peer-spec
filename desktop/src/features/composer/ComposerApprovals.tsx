import { type ReactElement, useCallback, useRef, useState } from "react";

import { Icon, InlineNotice, type MenuAction, MenuPopup } from "../../components";
import type { ProviderKind } from "../../generated/bindings";
import { providerNames } from "../settings/providerState";
import {
  approvalModeLabels,
  approvalModes,
  approvalModeUnavailable,
  useProviderApprovals,
} from "../settings/useProviderApprovals";

/**
 * The approval mode of the chosen model's provider as a text chip between Attach and the model chip
 * in the composer row, and the menu behind it (Ask, Auto review and Full access, the current one
 * checked, a mode the provider does not offer disabled with the reason). It is the same setting as
 * Settings > Providers, so a choice here applies to every discussion of the provider. The chip names
 * the saved mode, Full access tinted as a caution, so a risky mode is visible without opening the
 * menu; the wrapper carries it as `data-approvals` (`failed` when the mode could not be read, the
 * reason then in the menu). Nothing is shown without a provider; while the mode is being read an
 * invisible chip of the default mode's size keeps the row from shifting.
 */
export function ComposerApprovals({ provider }: { provider: ProviderKind | null }): ReactElement {
  const approvals = useProviderApprovals(provider);
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const close = useCallback(() => {
    setOpen(false);
  }, []);
  if (provider === null) return <></>;
  const { mode, status } = approvals;
  if (mode === null && status.kind !== "failed") {
    return (
      <span className="composer-chip composer-approvals-chip composer-approvals-pending" aria-hidden="true">
        {approvalModeLabels.ask}
        <Icon name="menu" size={11} />
      </span>
    );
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
  const label = `Approvals: ${mode === null ? "unavailable" : approvalModeLabels[mode]}`;

  return (
    <span className="composer-approvals" data-approvals={mode ?? "failed"}>
      <button
        ref={button}
        type="button"
        className="composer-chip composer-approvals-chip"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={label}
        title={`What ${providerNames[provider]} may do without asking`}
        onClick={() => {
          setOpen((shown) => !shown);
        }}
        onKeyDown={(event) => {
          if (event.key === "ArrowDown") {
            event.preventDefault();
            setOpen(true);
          }
        }}
      >
        {mode === null ? "Approvals" : approvalModeLabels[mode]}
        <Icon name="menu" size={11} />
      </button>
      {open && (
        <MenuPopup
          label={label}
          actions={actions}
          anchor={button}
          align="end"
          onDismiss={close}
          onCloseAll={() => {
            close();
            button.current?.focus();
          }}
        />
      )}
    </span>
  );
}
