import type { ReactElement, ReactNode } from "react";

import { Icon, IconButton } from "../../components";
import { type PanelChrome, PanelControls } from "./PanelControls";

/** What a thread shown in the Discussions panel asks of the panel around it. */
export interface ThreadPanelControls extends PanelChrome {
  onBack: () => void;
}

/**
 * The one-line bar of a thread (proposal section 6.2): Back (while the list is not beside it), the
 * title, the `participants` of a shared discussion, the `actions` such as Resolve, the thread's
 * `menu` and, at the right end after a divider, the panel's own controls (Pin, Expand, and Close
 * while the panel floats). The detached window shows the same bar without the panel's controls.
 * An expanded browser shows the list beside the thread, so it offers no Back.
 */
export function ThreadBar({
  panel,
  title,
  participants,
  actions,
  menu,
}: {
  panel?: ThreadPanelControls | undefined;
  title: ReactNode;
  participants?: ReactNode;
  actions?: ReactNode;
  menu?: ReactNode;
}): ReactElement {
  return (
    <header className="discussion-thread-bar">
      {panel !== undefined && !panel.expanded && (
        <span className="discussions-panel-back">
          <IconButton
            variant="borderless"
            size="small"
            label="Back to list"
            shortcut="Esc"
            icon={<Icon name="back" />}
            onClick={panel.onBack}
          />
        </span>
      )}
      <div className="discussion-thread-bar-title">{title}</div>
      {participants}
      {actions}
      {menu}
      {panel !== undefined && <PanelControls panel={panel} subject="discussion" />}
    </header>
  );
}
