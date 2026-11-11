import type { ReactElement } from "react";

import { commandShortcutLabel } from "../../app/appCommands";
import type { PanelSide } from "../../app/windowLayout";
import { Icon, IconButton, Separator } from "../../components";
import { PanelMoveButton } from "./PanelMoveButton";

/** What the Discussions panel's own controls (expand, close) need from the panel around them. */
export interface PanelChrome {
  /** The discussion browser takes the document area. */
  expanded: boolean;
  /** The panel floats over the document, so the controls offer Close. */
  floating: boolean;
  onExpandedChange: (expanded: boolean) => void;
  onClose: () => void;
  /** The floating panel can change edges in Design mode. */
  move?: { side: PanelSide; onMove: (side: PanelSide) => void } | undefined;
  /** The expanded browser's discussion list at the end of the panel, which the open thread's bar can hide or show. */
  list?: { shown: boolean; onToggle: () => void } | undefined;
}

/**
 * The controls of the panel itself, at the right end of a bar and set off from the actions on what
 * the bar shows by a divider: Expand (Collapse when the browser is expanded; its icon says
 * which, so it is no toggle button), the discussion list's toggle while the expanded browser has the list
 * beside the thread, and, while the panel floats, Close. The list's header and an
 * open thread's bar show the same controls in the same order, `subject` naming what Expand grows.
 */
export function PanelControls({
  panel,
  subject,
  expandDisabled = false,
}: {
  panel: PanelChrome;
  subject: "discussion" | "discussions";
  expandDisabled?: boolean;
}): ReactElement {
  return (
    <div className="panel-controls">
      <Separator orientation="vertical" />
      {panel.move !== undefined ? (
        <PanelMoveButton {...panel.move} />
      ) : (
        <IconButton
          variant="borderless"
          size="small"
          label={`${panel.expanded ? "Collapse" : "Expand"} ${subject}`}
          shortcut={commandShortcutLabel("expand_thread")}
          disabled={expandDisabled}
          icon={<Icon name={panel.expanded ? "collapse" : "expand"} />}
          onClick={() => {
            panel.onExpandedChange(!panel.expanded);
          }}
        />
      )}
      {panel.list !== undefined && (
        <IconButton
          variant="borderless"
          size="small"
          label={`${panel.list.shown ? "Hide" : "Show"} discussions`}
          shortcut={commandShortcutLabel("toggle_discussion_list")}
          icon={<Icon name="panel" filled={panel.list.shown} />}
          onClick={panel.list.onToggle}
        />
      )}
      {panel.floating && (
        <IconButton
          variant="borderless"
          size="small"
          label="Close panel"
          shortcut="Esc"
          icon={<Icon name="close" />}
          onClick={panel.onClose}
        />
      )}
    </div>
  );
}
