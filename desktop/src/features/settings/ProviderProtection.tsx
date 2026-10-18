import type { ReactElement } from "react";

import { InfoButton } from "../../components";
import type { ProviderStatus } from "../../generated/bindings";
import { currentPlatform } from "../../theme/platform";
import { providerNames } from "./providerState";
import { ProtectionStatus } from "./ProtectionStatus";

/** The operating system as people name it, for the protection texts; "this computer" when unknown. */
function computerName(): string {
  switch (currentPlatform) {
    case "windows":
      return "Windows";
    case "macos":
      return "macOS";
    case "linux":
      return "Linux";
    case undefined:
      return "this computer";
  }
}

/**
 * The Protection block of a provider's details (SPEC-021 D10, REQ-142): what confines the
 * commands of its runs on this computer, as the core reports it, and nothing the core did not
 * establish. A sandbox the person can ask about (`OnRequest`) has its Check; one verified when a
 * turn starts (`AtTurnStart`) says so and that the turn is refused when the sandbox is unavailable;
 * a provider without a command sandbox says its commands run unconfined; an unsupported one says
 * its turns are refused here.
 */
export function ProviderProtection({ status }: { status: ProviderStatus }): ReactElement {
  const name = providerNames[status.provider];
  const { protection } = status;
  if (protection === "Unconfined") {
    return (
      <div className="settings-protection-line">
        <span>{`No command sandbox on ${computerName()}`}</span>
        <span className="settings-spacer" />
        <span className="settings-secondary">Commands run unconfined</span>
      </div>
    );
  }
  if (protection === "Unsupported") {
    return (
      <div className="settings-protection-line">
        <span>{`${name} is not supported on ${computerName()}`}</span>
        <InfoButton
          title={`Why ${name} is not supported`}
          details={`Peer Spec refuses ${name} turns on ${computerName()} because its sandbox is not verified here.`}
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
      <span>{`Commands run in ${name}'s sandbox`}</span>
      <InfoButton
        title={`About ${name}'s sandbox`}
        details={`Peer Spec checks the sandbox when a turn starts and refuses a turn that may run commands when ${name}'s sandbox is unavailable, naming the reason.`}
      />
    </div>
  );
}
