import { Button, InlineNotice } from "../../components";
import { runAppCommand } from "../../app/appCommands";
import type { AgentRun } from "../../generated/bindings";

/**
 * What the person can do about the discussion's own failed run: run its action again, or
 * acknowledge the failure so the discussion no longer needs them. Both are the core's commands.
 */
export interface RunFailureActions {
  /** Runs the failed run's action again; `null` where another control retries it (a queued request's receipt). */
  onRetry: (() => void) | null;
  onDismiss: () => void;
  /** A Retry or Dismiss is in flight. */
  busy: boolean;
}

/**
 * Failed provider turns retain their diagnostic and offer setup without starting another turn. The
 * run line above already says the turn failed and with which model, so this is one compact line.
 * With `actions` (the discussion's own run) it also offers Retry and Dismiss.
 */
export function RunFailure({ run, actions }: { run: AgentRun; actions?: RunFailureActions }) {
  if (run.error === null) return null;
  const buttons = (
    <div className="agent-run-failure-actions">
      {actions !== undefined && actions.onRetry !== null && (
        <Button size="small" variant="borderless" disabled={actions.busy} onClick={actions.onRetry}>
          Retry
        </Button>
      )}
      <Button
        size="small"
        variant="borderless"
        onClick={() => {
          runAppCommand("open_settings");
        }}
      >
        Open settings
      </Button>
      {actions !== undefined && (
        <Button
          size="small"
          variant="borderless"
          disabled={actions.busy}
          title="The discussion no longer needs you for this run; it stays in the history"
          onClick={actions.onDismiss}
        >
          Dismiss
        </Button>
      )}
    </div>
  );
  // The actions sit under the message: beside it, three buttons leave the message a few characters
  // wide in a narrow thread.
  return (
    <InlineNotice density="compact">
      {run.error}
      {buttons}
    </InlineNotice>
  );
}
