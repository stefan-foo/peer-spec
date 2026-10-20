import type { ReactElement } from "react";

import { InfoButton } from "../../components";
import { CopyButton } from "../agent/CopyButton";

/** Props of {@link ProviderCommand}. */
export interface ProviderCommandProps {
  command: string;
  infoTitle: string;
  info: string;
  className?: string;
}

/** A provider's command to run in a terminal, with Copy and its explanation behind an info icon. */
export function ProviderCommand({ command, infoTitle, info, className }: ProviderCommandProps): ReactElement {
  return (
    <div className={className === undefined ? "provider-command" : `provider-command ${className}`}>
      <code>{command}</code>
      <CopyButton read={() => command} />
      <InfoButton title={infoTitle} details={info} />
    </div>
  );
}
