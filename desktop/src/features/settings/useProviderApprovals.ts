import { useEffect, useState } from "react";

import { useSettingsRevision } from "../../app/useSettingsChanged";
import type { IconName, MenuItemAction } from "../../components";
import type { ApprovalMode, ProviderKind } from "../../generated/bindings";
import { providerApprovals, saveProviderApprovalMode } from "../../ipc/agentSettings";
import { describeFailure } from "../../ipc/host";
import { providerNames } from "./providerState";
import { type RowStatus, useSavedChoice } from "./savedChoice";

/** Every approval mode, in the order the interface lists them. */
export const approvalModes: readonly ApprovalMode[] = ["ask", "auto_review", "full_access"];

/** The label of each approval mode. */
export const approvalModeLabels: Readonly<Record<ApprovalMode, string>> = {
  ask: "Ask",
  auto_review: "Auto review",
  full_access: "Full access",
};

/** The icon that stands for each approval mode, on the composer chip and in Settings. */
export const approvalModeIcons: Readonly<Record<ApprovalMode, IconName>> = {
  ask: "approvalAsk",
  auto_review: "approvalAutoReview",
  full_access: "approvalFullAccess",
};

/** Why `provider` does not offer `mode`, for the tooltip of its disabled entry. */
export function approvalModeUnavailable(provider: ProviderKind, mode: ApprovalMode): string {
  return mode === "auto_review"
    ? `${providerNames[provider]} has no automatic reviewer`
    : `${providerNames[provider]} doesn't offer ${approvalModeLabels[mode]}`;
}

/** The approval mode of one provider as Settings and the composer menu share it. */
export interface ProviderApprovalsChoice {
  /** The modes the provider offers; empty until the first read. */
  offered: readonly ApprovalMode[];
  /** The chosen mode (the one being saved while a save is in flight); `null` until read. */
  mode: ApprovalMode | null;
  /** The save's status, or a failed read of the mode. */
  status: RowStatus;
  /** Whether a save is in flight or nothing is read yet. */
  busy: boolean;
  /** Saves `next` at once. */
  choose: (next: ApprovalMode) => void;
  /** Reads again after a failed read, else saves the failed choice again. */
  retry: () => void;
}

/**
 * The approval mode of `provider`, read from the core and read again whenever any window saves the
 * Agent settings (or the core switches the mode itself when a request is answered Allow all), and
 * saved at once by `choose`. `null` reads nothing and offers nothing (a composer without a provider).
 */
export function useProviderApprovals(provider: ProviderKind | null): ProviderApprovalsChoice {
  // The provider a read belongs to, so a changed provider never shows the previous one's mode.
  const [read, setRead] = useState<{ provider: ProviderKind; offered: readonly ApprovalMode[] } | null>(null);
  const [failedRead, setFailedRead] = useState<{ provider: ProviderKind; message: string } | null>(null);
  const [readAttempt, setReadAttempt] = useState(0);
  const settingsRevision = useSettingsRevision("Agent");
  const choice = useSavedChoice<ApprovalMode>(async (mode) => {
    if (provider === null) throw new Error("No provider to save the approval mode for.");
    await saveProviderApprovalMode(provider, mode);
  });
  const { load } = choice;
  useEffect(() => {
    if (provider === null) return;
    let current = true;
    providerApprovals(provider).then(
      (approvals) => {
        if (!current) return;
        setFailedRead(null);
        setRead({ provider, offered: approvals.offered });
        load(approvals.mode);
      },
      (error: unknown) => {
        if (current) setFailedRead({ provider, message: describeFailure(error) });
      },
    );
    return () => {
      current = false;
    };
  }, [provider, load, settingsRevision, readAttempt]);

  const shown = read !== null && read.provider === provider;
  const readFailure = failedRead !== null && failedRead.provider === provider ? failedRead.message : null;
  return {
    offered: shown ? read.offered : [],
    mode: shown ? choice.value : null,
    status: readFailure === null ? choice.status : { kind: "failed", message: readFailure },
    busy: choice.busy,
    choose: choice.choose,
    retry:
      readFailure === null
        ? choice.retry
        : () => {
            setReadAttempt((attempt) => attempt + 1);
          },
  };
}

/**
 * The menu entries of the approval modes for `provider`, as the composer chip and Settings list
 * them: the current mode checked, a mode the provider does not offer (or any, while a save is in
 * flight) disabled, with the reason as the tooltip once a mode is read.
 */
export function approvalModeActions(
  provider: ProviderKind,
  approvals: Pick<ProviderApprovalsChoice, "offered" | "mode" | "busy" | "choose">,
): MenuItemAction[] {
  return approvalModes.map((choice) => {
    const unavailable = !approvals.offered.includes(choice);
    return {
      id: `approvals:${choice}`,
      label: approvalModeLabels[choice],
      icon: approvalModeIcons[choice],
      checked: approvals.mode === choice,
      disabled: approvals.busy || unavailable,
      title: unavailable && approvals.mode !== null ? approvalModeUnavailable(provider, choice) : undefined,
      onSelect: () => {
        approvals.choose(choice);
      },
    };
  });
}
