import { Button, InlineNotice } from "../../components";
import { runAppCommand } from "../../app/appCommands";
import type { AgentRun } from "../../generated/bindings";

/**
 * Failed provider turns retain their diagnostic and offer setup without starting another turn. The
 * run line above already says the turn failed and with which model, so this is one compact line.
 */
export function RunFailure({ run }: { run: AgentRun }) {
  if (run.error === null) return null;
  const openSettings = (
    <Button
      size="small"
      variant="borderless"
      onClick={() => {
        runAppCommand("open_settings");
      }}
    >
      Open settings
    </Button>
  );
  return (
    <InlineNotice density="compact" action={openSettings}>
      {run.error}
    </InlineNotice>
  );
}
