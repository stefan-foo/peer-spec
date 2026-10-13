import type { ReactElement, ReactNode } from "react";

import { commandShortcutLabel } from "../../app/appCommands";
import { Button, Icon, IconButton } from "../../components";

/** What a thread shown in the Discussions panel asks of the panel around it. */
export interface ThreadPanelControls {
  /** The thread takes the document area. */
  expanded: boolean;
  /** The panel floats over the document, so the bar offers Close. */
  floating: boolean;
  onBack: () => void;
  onExpandedChange: (expanded: boolean) => void;
  onClose: () => void;
}

/**
 * The one-line bar of a thread (proposal section 6.2): Back (in the panel), the title, the
 * `actions` such as Resolve, Expand (in the panel), the thread's `menu` and, while the panel
 * floats, Close. The detached window shows the same bar without the panel's controls.
 */
export function ThreadBar({
  panel,
  title,
  actions,
  menu,
  onShowInDocument,
}: {
  panel?: ThreadPanelControls | undefined;
  title: ReactNode;
  actions?: ReactNode;
  menu?: ReactNode;
  /** Available only when the main reader can locate the discussion’s attached passage. */
  onShowInDocument?: (() => void) | undefined;
}): ReactElement {
  return (
    <header className="discussion-thread-bar">
      {panel !== undefined && (
        <span className="discussions-panel-back">
          {panel.expanded ? (
            <Button variant="borderless" size="small" title="Back to list (Esc)" onClick={panel.onBack}>
              <Icon name="back" />
              Back to list
            </Button>
          ) : (
            <IconButton
              variant="borderless"
              size="small"
              label="Back to list"
              shortcut="Esc"
              icon={<Icon name="back" />}
              onClick={panel.onBack}
            />
          )}
        </span>
      )}
      <div className="discussion-thread-bar-title">{title}</div>
      {actions}
      {onShowInDocument !== undefined && (
        <IconButton
          size="small"
          variant="borderless"
          label="Show in document"
          icon={<Icon name="inlineDiscussion" />}
          onClick={onShowInDocument}
        />
      )}
      {panel !== undefined && (
        <IconButton
          size="small"
          variant="borderless"
          label={panel.expanded ? "Show chat beside specification" : "Open chat"}
          shortcut={commandShortcutLabel("expand_thread")}
          icon={<Icon name="openExternally" />}
          aria-pressed={panel.expanded}
          onClick={() => {
            panel.onExpandedChange(!panel.expanded);
          }}
        />
      )}
      {menu}
      {panel?.floating === true && (
        <IconButton
          variant="borderless"
          size="small"
          label="Close panel"
          shortcut="Esc"
          icon={<Icon name="close" />}
          onClick={panel.onClose}
        />
      )}
    </header>
  );
}
