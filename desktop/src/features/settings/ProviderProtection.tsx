import type { ReactElement } from "react";

import { InfoButton } from "../../components";
import type { ProviderStatus } from "../../generated/bindings";
import { currentPlatform, platformLabel } from "../../theme/platform";
import { ProtectionStatus } from "./ProtectionStatus";

/**
 * The Protection block of a provider's details (SPEC-021 D10, REQ-142): what confines the
 * commands of its runs on this computer, as the core reports it, and nothing the core did not
 * establish. A sandbox the person can ask about (`OnRequest`) has its Check; one verified when a
 * turn starts (`AtTurnStart`) says so and that the turn is refused when the sandbox is unavailable;
 * a provider without a verified command sandbox says so. Full access uses native permissions.
 */
export function ProviderProtection({ status }: { status: ProviderStatus }): ReactElement {
  const name = status.display_name;
  const { protection } = status;
  if (protection === "NoCommands") {
    return (
      <div className="settings-protection-line">
        Answers use the supplied context. File changes, commands and web tools are disabled.
      </div>
    );
  }
  if (protection === "Unconfined") {
    return (
      <div className="settings-protection-line">
        <span>{`No command sandbox on ${platformLabel(currentPlatform)}`}</span>
        <span className="settings-spacer" />
        <span className="settings-secondary">Commands run unconfined</span>
      </div>
    );
  }
  if (protection === "Unsupported") {
    return (
      <div className="settings-protection-line">
        <span>{`Sandbox unavailable on ${platformLabel(currentPlatform)}`}</span>
        <InfoButton
          title={`Why ${name}’s sandbox is unavailable`}
          details="Ask and Auto review require a verified sandbox. Full access runs without it."
        />
      </div>
    );
  }
  if (protection.Sandboxed.check === "OnRequest") {
    return (
      <ProtectionStatus
        provider={status.provider}
        refusal={status.enabled ? null : `Turn on ${name} to check its protection`}
      />
    );
  }
  return (
    <div className="settings-protection-line">
      <span>{`Commands run in ${name}'s sandbox by default`}</span>
    </div>
  );
}
