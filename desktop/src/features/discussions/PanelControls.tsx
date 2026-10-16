import type { ReactElement } from "react";

import { commandShortcutLabel } from "../../app/appCommands";
import { Icon, IconButton, Separator } from "../../components";

/** What the Discussions panel's own controls (pin, expand, close) need from the panel around them. */
export interface PanelChrome {
  /** The discussion browser takes the document area. */
  expanded: boolean;
  /** The panel floats over the document, so the controls offer Close. */
  floating: boolean;
  /** The saved choice: the panel is pinned beside the document. */
  pinned: boolean;
  /** The window is too narrow to pin the panel, so it floats whatever was chosen. */
  pinDisabled: boolean;
  onExpandedChange: (expanded: boolean) => void;
  onPinnedChange: (pinned: boolean) => void;
  onClose: () => void;
}

/**
 * The controls of the panel itself, at the right end of a bar and set off from the actions on what
 * the bar shows by a divider: Pin, Expand (Collapse when the browser is expanded; its icon says
 * which, so it is no toggle button) and, while the panel floats, Close. The list's header and an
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
  const pinnedNow = panel.pinned && !panel.pinDisabled;
  return (
    <div className="panel-controls">
      <Separator orientation="vertical" />
      <IconButton
        variant="borderless"
        size="small"
        label={pinnedNow ? "Unpin panel" : "Pin panel"}
        aria-pressed={pinnedNow}
        disabled={panel.pinDisabled}
        icon={<Icon name="pin" filled={panel.pinned} />}
        onClick={() => {
          panel.onPinnedChange(!panel.pinned);
        }}
      />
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
