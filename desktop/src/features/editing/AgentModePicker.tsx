import type { ReactElement } from "react";

import { InlineNotice, PopUpButton, useFocusAfterBusy } from "../../components";
import type { EditingMode } from "../../generated/bindings";
import { modeChoices, modeName, singleWorkerNote } from "./editingModel";
import type { EditingState } from "./useEditing";

import "./activity.css";

/**
 * The control for a specification's agent mode (At the same time, One at a time), shared by the
 * Activity popover and Settings, so both entry points show and change the same core state and
 * follow the same `EditingChanged` notices. The core applies a selected mode when existing editing
 * work settles; until then the selection is saved and `mode_change_pending` says so. A
 * specification another app put in Single worker mode shows that mode as a disabled entry, so the
 * pop-up names it and offers only the two modes to switch to (decision 4, DESIGN.md 60).
 */
export function AgentModePicker({
  editing,
  size = "regular",
  onSelected,
}: {
  editing: EditingState;
  size?: "regular" | "small";
  /** Called once the core took the selected mode (Settings shows "Saved"). */
  onSelected?: () => void;
}): ReactElement {
  const { activity, actions, busy } = editing;
  useFocusAfterBusy(busy);
  const options =
    activity?.selected_mode === "SingleWorker"
      ? [{ value: "SingleWorker" as const, label: modeName("SingleWorker"), disabled: true }, ...modeChoices]
      : modeChoices;
  return (
    <PopUpButton<EditingMode>
      label="Agent mode"
      size={size}
      options={options}
      value={activity?.selected_mode ?? "ParallelSessions"}
      disabled={activity === null || actions === null || busy}
      onChange={(mode) => {
        if (mode === activity?.selected_mode || actions === null) return;
        void actions.selectMode(mode).then((took) => {
          if (took) onSelected?.();
        });
      }}
    />
  );
}

/**
 * What the selected mode waits for, while it is not effective yet, or why Single worker is shown
 * read-only.
 */
export function AgentModeNote({ editing }: { editing: EditingState }): ReactElement | null {
  const { activity } = editing;
  if (activity === null) return null;
  if (activity.selected_mode === "SingleWorker" && !activity.mode_change_pending) {
    return (
      <p className="agent-mode-note" role="status">
        {singleWorkerNote}
      </p>
    );
  }
  if (!activity.mode_change_pending) return null;
  return (
    <p className="agent-mode-note" role="status">
      {`Current: ${modeName(activity.effective_mode)}. Existing work will finish before switching.`}
    </p>
  );
}

/** Why the activity could not be read or a command failed, with the way to dismiss a failed command. */
export function EditingFailures({ editing }: { editing: EditingState }): ReactElement | null {
  const { loadFailure, commandFailure, actions } = editing;
  if (loadFailure === null && commandFailure === null) return null;
  return (
    <div className="editing-failures">
      {loadFailure !== null && <InlineNotice title="Couldn’t read the activity">{loadFailure}</InlineNotice>}
      {commandFailure !== null && (
        <InlineNotice
          onDismiss={() => {
            actions?.dismissCommandFailure();
          }}
        >
          {commandFailure}
        </InlineNotice>
      )}
    </div>
  );
}
