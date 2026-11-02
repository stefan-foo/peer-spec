import type { ReactElement } from "react";

import { Button } from "../../components";
import type { UpdateStatus } from "../../generated/bindings";
import { installAndRestart, openDownloadLink } from "./updateActions";
import { usesDownloadLink } from "./updateModel";
import type { UpdateAction } from "./useUpdateAction";

/**
 * The button that takes the offered update: Install and restart, or Download where the build
 * cannot install itself. It is disabled while the update downloads or installs and while the
 * view's `action` runs. `onQuitFlowRequested` runs once Install and restart handed over to the
 * quit flow.
 */
export function UpdateInstallButton({
  status,
  action,
  autoFocus,
  onQuitFlowRequested,
}: {
  status: UpdateStatus;
  action: UpdateAction;
  autoFocus?: boolean;
  onQuitFlowRequested?: () => void;
}): ReactElement {
  const state = status.state;
  const downloads = usesDownloadLink(status);
  return (
    <Button
      variant="prominent"
      autoFocus={autoFocus}
      disabled={state.kind === "downloading" || state.kind === "installing" || action.busy}
      onClick={() => {
        action.run(
          downloads
            ? openDownloadLink
            : async () => {
                if (await installAndRestart(state)) onQuitFlowRequested?.();
              },
        );
      }}
    >
      {downloads ? "Download" : "Install and restart"}
    </Button>
  );
}
