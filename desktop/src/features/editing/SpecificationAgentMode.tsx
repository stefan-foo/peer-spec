import { type ReactElement, useState } from "react";

import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import { Button, InlineNotice } from "../../components";
import { describeFailure } from "../../ipc/host";
import { setProjectTrust } from "../../ipc/projects";
import type { SelectedEntry } from "../projects/ProjectSidebar";
import type { RowStatus } from "../settings/savedChoice";
import { SettingsRow } from "../settings/SettingsRow";
import { AgentModeNote, AgentModePicker, EditingFailures } from "./AgentModePicker";
import { agentModeInfo } from "./editingModel";
import { EditingPausedNotice } from "./QueuePausedNotice";
import { useSpecificationEditing } from "./useEditing";

/**
 * The "This specification" section of Settings → Agent edits: the agent mode of the specification
 * shown in the window, named in its heading, as the same control the Activity popover has, so both
 * entry points share the core's state and follow `EditingChanged`. Without a specification there
 * is only a line saying to select one. In an untrusted project the core refuses agents, so the
 * section says so and offers Trust project, which asks the core (`set_project_trust`).
 */
export function SpecificationAgentMode({ selected }: { selected: SelectedEntry | null }): ReactElement {
  const specification = selected?.kind === "specification" ? selected.specification : null;
  const project = selected?.kind === "specification" ? selected.project : null;
  const editing = useSpecificationEditing(specification?.id ?? null);
  const { cache } = useWorkbenchData();
  const [saved, setSaved] = useState(false);
  const [trusting, setTrusting] = useState(false);
  const [trustFailure, setTrustFailure] = useState<string | null>(null);

  if (specification === null) {
    return (
      <>
        <div className="settings-heading">
          <h3>This specification</h3>
        </div>
        <p className="settings-body settings-secondary">Select a specification to choose its agent mode.</p>
      </>
    );
  }

  const status: RowStatus = editing.busy ? { kind: "writing" } : saved ? { kind: "saved" } : { kind: "idle" };
  const trustProject = (): void => {
    if (project === null) return;
    setTrusting(true);
    setTrustFailure(null);
    setProjectTrust(project.id, "Trusted").then(
      () => {
        setTrusting(false);
        cache.refresh(entityKeys.catalog);
      },
      (error: unknown) => {
        setTrusting(false);
        setTrustFailure(describeFailure(error));
      },
    );
  };

  return (
    <>
      <div className="settings-heading">
        <h3>This specification</h3>
      </div>
      {project !== null && project.trust === "Untrusted" && (
        <div className="settings-row-notice">
          <InlineNotice severity="warning" title="Agents are refused here because the project is not trusted">
            {trustFailure ?? "Trust the project to let agents work on its specifications."}
          </InlineNotice>
          <Button disabled={trusting} onClick={trustProject}>
            Trust project
          </Button>
        </div>
      )}
      <SettingsRow label="Agent mode" info={agentModeInfo} status={status}>
        <AgentModePicker
          editing={editing}
          onSelected={() => {
            setSaved(true);
          }}
        />
      </SettingsRow>
      <AgentModeNote editing={editing} />
      {editing.activity !== null &&
        editing.activity.effective_mode !== "ParallelSessions" &&
        !editing.activity.paused && (
          <Button
            disabled={editing.busy}
            onClick={() => {
              void editing.actions?.pause();
            }}
          >
            Pause
          </Button>
        )}
      <EditingPausedNotice editing={editing} />
      <EditingFailures editing={editing} />
    </>
  );
}
