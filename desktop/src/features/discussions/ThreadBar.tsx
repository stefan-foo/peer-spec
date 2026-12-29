import type { ReactElement, ReactNode } from "react";

import { Icon, IconButton } from "../../components";
import { type PanelChrome, PanelControls } from "./PanelControls";
import type { SideChatForm } from "./sideChatModel";

/** What a thread shown in the Discussions panel asks of the panel around it. */
export interface ThreadPanelControls extends PanelChrome {
  onBack: () => void;
}

/**
 * What a bar needs to show a side chat (SPEC-033 REQ-254): in the card and the column it has no panel
 * controls, only Close side chat; stacked in place of its parent it shows the parent's title as a
 * back link instead of Back to list, and keeps the panel's controls.
 */
export interface SideChatBar {
  form: SideChatForm;
  /** The parent's current title (the stacked back link). */
  parentTitle: string;
  /** Shows the parent thread scrolled to the parent message. */
  onBackToParent: () => void;
  /** Closes the side chat; closing never deletes it. */
  onClose: () => void;
}

/**
 * The one-line bar of a thread (proposal section 6.2): Back (while the list is not beside it), the
 * title, its `participants` (people of a shared discussion, a second agent), the `actions` such as
 * Archive, the thread's `menu` and, at the right end after a divider, the panel's own controls (Pin,
 * Expand, and Close while the panel floats). The detached window shows the same bar without them.
 * An expanded browser shows the list beside the thread, so it offers no Back. A side chat's bar
 * (`sideChat`) has no Pin, Expand or Open in window in the card; see {@link SideChatBar}.
 */
export function ThreadBar({
  panel,
  sideChat,
  title,
  participants,
  actions,
  menu,
}: {
  panel?: ThreadPanelControls | undefined;
  sideChat?: SideChatBar | undefined;
  title: ReactNode;
  participants?: ReactNode;
  actions?: ReactNode;
  menu?: ReactNode;
}): ReactElement {
  const floating = sideChat !== undefined && sideChat.form !== "stacked";
  return (
    <header className="discussion-thread-bar">
      {sideChat?.form === "stacked" ? (
        <button
          type="button"
          className="side-chat-back-link"
          title={`Back to ${sideChat.parentTitle}`}
          onClick={sideChat.onBackToParent}
        >
          <Icon name="back" size={12} />
          <span className="side-chat-back-title">{sideChat.parentTitle}</span>
        </button>
      ) : (
        !floating &&
        panel !== undefined &&
        !panel.expanded && (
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
        )
      )}
      <div className="discussion-thread-bar-title">{title}</div>
      {participants}
      {actions}
      {menu}
      {floating ? (
        <IconButton
          variant="borderless"
          size="small"
          label="Close side chat"
          shortcut="Esc"
          icon={<Icon name="close" />}
          onClick={sideChat.onClose}
        />
      ) : (
        panel !== undefined && <PanelControls panel={panel} subject="discussion" />
      )}
    </header>
  );
}
