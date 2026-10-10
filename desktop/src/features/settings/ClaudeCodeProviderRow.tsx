import { type ReactElement, useCallback, useEffect, useRef, useState } from "react";

import { useSettingsRevision } from "../../app/useSettingsChanged";
import { Button, InlineNotice, Switch } from "../../components";
import type { ClaudeCodeSettings, ClaudeCodeStatus } from "../../generated/bindings";
import { claudeCodeSettings, claudeCodeStatus, saveClaudeCodeSettings } from "../../ipc/agentSettings";
import { describeFailure, failureCode, hasHost } from "../../ipc/host";
import { cancelOperation, newOperationId } from "../../ipc/projects";
import { useAgentModels } from "../composer/AgentModels";
import { claudeCodeStateView } from "./claudeCodeState";

/** The status check of the row: not run yet, running, or its result. */
type Check = { kind: "idle" } | { kind: "checking" } | { kind: "done"; status: ClaudeCodeStatus };

/**
 * Claude Code's provider row (SPEC-010 E12): the on switch, the optional executable path and the
 * installation state (Ready, Not installed, Not signed in, Too old). Opening the page reads the
 * settings file only; the version and sign-in checks start when the person turns Claude Code on,
 * saves a path or presses Check, never because the page rendered. Turning it on or off refreshes
 * the model list, which lists Claude Code's models only while it is on.
 */
export function ClaudeCodeProviderRow(): ReactElement {
  const models = useAgentModels();
  const [saved, setSaved] = useState<ClaudeCodeSettings | null>(null);
  const [path, setPath] = useState("");
  const [check, setCheck] = useState<Check>({ kind: "idle" });
  const [failure, setFailure] = useState<string | null>(null);
  const operation = useRef<string | null>(null);
  const settingsRevision = useSettingsRevision("Agent");

  useEffect(() => {
    if (!hasHost()) return;
    let current = true;
    claudeCodeSettings().then(
      (settings) => {
        if (!current) return;
        setSaved(settings);
        setPath(settings.executable_path ?? "");
      },
      (error: unknown) => {
        if (current) setFailure(`The Claude Code settings could not be read: ${describeFailure(error)}`);
      },
    );
    return () => {
      current = false;
    };
  }, [settingsRevision]);

  // A check still running when the page goes is cancelled, so its child process ends with it.
  useEffect(
    () => () => {
      if (operation.current !== null) void cancelOperation(operation.current).catch(() => undefined);
    },
    [],
  );

  const runCheck = useCallback((): void => {
    if (operation.current !== null) return;
    const operationId = newOperationId();
    operation.current = operationId;
    setCheck({ kind: "checking" });
    claudeCodeStatus(operationId).then(
      (status) => {
        operation.current = null;
        setCheck({ kind: "done", status });
      },
      (error: unknown) => {
        operation.current = null;
        setCheck({ kind: "idle" });
        if (failureCode(error) !== "cancelled") setFailure(describeFailure(error));
      },
    );
  }, []);

  const save = useCallback(
    async (next: ClaudeCodeSettings, refreshModels: boolean): Promise<void> => {
      setFailure(null);
      try {
        await saveClaudeCodeSettings(next);
        setSaved(next);
        if (refreshModels) models.discover();
        if (next.enabled) runCheck();
        else setCheck({ kind: "idle" });
      } catch (error: unknown) {
        setFailure(describeFailure(error));
      }
    },
    [models, runCheck],
  );

  const savePath = (): void => {
    if (saved === null) return;
    const trimmed = path.trim();
    const next = trimmed === "" ? null : trimmed;
    if (next === saved.executable_path) return;
    void save({ ...saved, executable_path: next }, false);
  };

  const enabled = saved?.enabled ?? false;
  const view = check.kind === "done" ? claudeCodeStateView(check.status.state) : null;
  const stateText = !enabled
    ? "Off"
    : check.kind === "checking"
      ? "Checking…"
      : view === null
        ? "Not checked"
        : view.label;
  const status = check.kind === "done" ? check.status : null;

  return (
    <div className="agent-provider">
      <div className="agent-provider-line">
        <span className="agent-provider-name">Claude Code</span>
        <span
          className="agent-provider-state"
          data-state={view?.unavailable === true ? "unavailable" : undefined}
        >
          {stateText}
          {status?.version != null && view?.unavailable !== true ? ` (${status.version})` : ""}
        </span>
        <span className="settings-spacer" />
        {enabled &&
          (check.kind === "checking" ? (
            <Button
              onClick={() => {
                if (operation.current !== null)
                  void cancelOperation(operation.current).catch(() => undefined);
              }}
            >
              Cancel
            </Button>
          ) : (
            <Button onClick={runCheck}>Check</Button>
          ))}
        <Switch
          label="Use Claude Code"
          checked={enabled}
          disabled={saved === null}
          onChange={(checked) => {
            if (saved !== null) void save({ ...saved, enabled: checked }, true);
          }}
        />
      </div>
      {enabled && (
        <input
          className="agent-provider-input"
          type="text"
          autoComplete="off"
          spellCheck={false}
          aria-label="Claude Code executable path"
          placeholder={status?.executable_path ?? "Find claude automatically"}
          value={path}
          onChange={(event) => {
            setPath(event.target.value);
          }}
          onBlur={savePath}
          onKeyDown={(event) => {
            if (event.key === "Enter") savePath();
          }}
        />
      )}
      {enabled && view?.guidance != null && (
        <InlineNotice severity="warning" title={`Claude Code: ${view.label.toLowerCase()}`}>
          {view.guidance}
        </InlineNotice>
      )}
      {failure !== null && <InlineNotice>{failure}</InlineNotice>}
    </div>
  );
}
