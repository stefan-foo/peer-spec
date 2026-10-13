import { Button, InlineNotice } from "../../components";
import { runAppCommand } from "../../app/appCommands";
import type { AgentRun } from "../../generated/bindings";

/** Failed provider turns retain their diagnostic and offer setup without starting another turn. */
export function RunFailure({ run }: { run: AgentRun }) {
  if (run.error === null) return null;
  const provider = run.requested_model.provider === "Codex" ? "Codex" : "Claude Code";
  return (
    <InlineNotice title={`${provider} couldn’t complete this turn`}>
      <p>{run.error}</p>
      <Button
        size="small"
        variant="borderless"
        onClick={() => {
          runAppCommand("open_settings");
        }}
      >
        Open settings
      </Button>
    </InlineNotice>
  );
}
