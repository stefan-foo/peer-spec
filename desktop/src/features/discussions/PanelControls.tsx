import type { ReactElement } from "react";

import { commandShortcutLabel } from "../../app/appCommands";
import { RegionMoveButton } from "../../app/RegionMoveButton";
import type { RegionPlacement } from "../../app/windowLayout";
import { Icon, IconButton, Separator } from "../../components";

/** What the Discussions panel's own controls (expand, close) need from the panel around them. */
export interface PanelChrome {
  /** The discussion browser takes the document area. */
  expanded: boolean;
  /** The panel floats over the document, so the controls offer Close. */
  floating: boolean;
  onExpandedChange: (expanded: boolean) => void;
  onClose: () => void;
  /** Design mode reserves the document for the design. */
  canExpand: boolean;
  move: RegionPlacement;
  /** The expanded browser's discussion list at the end of the panel, which the open thread's bar can hide or show. */
  list?: { shown: boolean; onToggle: () => void } | undefined;
}

/**
 * The controls of the panel itself, at the right end of a bar and set off from the actions on what
 * the bar shows by a divider: Move, Expand or Collapse, the discussion list's toggle while the expanded browser has the list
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
      <RegionMoveButton region="panel" {...panel.move} />
      {panel.canExpand && (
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
