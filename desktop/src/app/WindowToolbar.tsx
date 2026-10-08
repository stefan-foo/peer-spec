import { useCallback } from "react";

import { Icon, IconButton, SegmentedControl } from "../components";
import type { SelectedEntry } from "../features/projects/ProjectSidebar";
import type { CatalogSelection } from "../features/projects/treeModel";
import type { AgentNotification } from "../features/agent/agentNotifications";
import { NotificationBell } from "../features/agent/NotificationInbox";
import { ActivityButton } from "../features/editing/ActivityPopover";
import { useDiscussions } from "../features/discussions/DiscussionsContext";
import { needsYouCountLabel } from "../features/discussions/discussionsViewModel";
import { useDiscussionList } from "../features/discussions/useDiscussionList";
import { useReaderControls } from "../features/reader/ReaderControls";
import { commandShortcutLabel, useAppCommand } from "./appCommands";
import { SpecificationFileStrip } from "./FileStrip";
import { useSpecificationDocuments } from "./useSpecificationDocuments";
import { ViewMenu } from "./ViewMenu";
import { WindowControls } from "./WindowControls";
import type { WindowChrome } from "./windowChrome";

import "./WindowToolbar.css";

const sidebarShortcut = commandShortcutLabel("toggle_sidebar");

/** Marks a title-bar area that drags the window, where the interface draws the title bar. */
export function dragRegion(chrome: WindowChrome): { "data-tauri-drag-region"?: "deep" } {
  // "deep": the whole subtree drags, except buttons and other controls (Tauri's drag script).
  return chrome === "system" ? {} : { "data-tauri-drag-region": "deep" };
}

function SidebarToggle({ onToggle, sidebarVisible }: { onToggle: () => void; sidebarVisible: boolean }) {
  return (
    <IconButton
      variant="toolbar"
      label={sidebarVisible ? "Hide sidebar" : "Show sidebar"}
      aria-expanded={sidebarVisible}
      aria-controls="ps-split-pane-sidebar"
      shortcut={sidebarShortcut}
      icon={<Icon name="sidebar" />}
      onClick={onToggle}
    />
  );
}

/**
 * The sidebar column's part of the title bar: room for the macOS window buttons and the sidebar
 * toggle, on the sidebar material, as in the native window.
 */
export function SidebarTitleBar({
  chrome,
  onToggleSidebar,
}: {
  chrome: WindowChrome;
  onToggleSidebar: () => void;
}) {
  return (
    <div className="titlebar titlebar-sidebar" {...dragRegion(chrome)}>
      <SidebarToggle onToggle={onToggleSidebar} sidebarVisible />
    </div>
  );
}

interface WindowToolbarProps {
  chrome: WindowChrome;
  sidebarVisible: boolean;
  onToggleSidebar: () => void;
  /** The selected project or specification, whose title the bar shows. */
  selected: SelectedEntry | null;
  /** Shows a file of the selected specification (the file strip's tabs). */
  onSelect: (selection: CatalogSelection) => void;
  /** Opens the discussion a notification names. */
  onOpenNotification: (notification: AgentNotification) => void;
}

const readerModes = [
  { value: "read", label: "Read" },
  { value: "source", label: "Source" },
] as const;

/**
 * The content column's part of the unified title bar (desktop/DESIGN.md, improvement 65): the app
 * name, then the selected specification's title as one plain label and its file strip. Document
 * tools appear only while a document is shown: the presentation (Read or Source) and the View menu
 * (zoom, Open in editor, Reveal). On Home, with no specification, the bar holds only the app name
 * and the panels group, and on Windows the caption buttons; a tool of a feature that is not built
 * is not drawn. The strip's trailing Discussions tab (improvement 67) switches the specification
 * between Document and Discussions, like Ctrl+Shift+D, and counts the discussions that need the
 * person; Read or Source and the View menu belong to Document and are not drawn in Discussions.
 * The bell is the agent notification inbox (T3.3) and Activity opens the specification's editing
 * activity (T3.4); they have keyboard commands (`appCommands.ts`).
 */
export function WindowToolbar({
  chrome,
  sidebarVisible,
  onToggleSidebar,
  selected,
  onSelect,
  onOpenNotification,
}: WindowToolbarProps) {
  const reader = useReaderControls();
  const discussions = useDiscussions();
  const { specificationId, view, showView, toggleView } = discussions;
  useAppCommand("toggle_discussions", toggleView);
  const needsYou = useDiscussionList(specificationId, "NeedsAttention");
  const needsYouCount = needsYouCountLabel(needsYou.items.length, needsYou.hasMore);

  const specification = selected?.kind === "specification" ? selected.specification : null;
  const title =
    selected?.kind === "project"
      ? { text: selected.project.label, detail: selected.project.path }
      : specification === null
        ? null
        : { text: specification.title, detail: specification.path };
  const documents = useSpecificationDocuments(specification?.id ?? null);
  const shownPath = selected?.kind === "specification" ? (selected.document?.relative_path ?? null) : null;
  // A file is read in Document, so choosing one from Discussions switches back.
  const openFile = useCallback(
    (path: string) => {
      if (specification === null) return;
      showView("document");
      onSelect({ kind: "document", specificationId: specification.id, path });
    },
    [specification, onSelect, showView],
  );
  const showDiscussions = useCallback(() => {
    showView("discussions");
  }, [showView]);

  return (
    <header className="titlebar titlebar-content" {...dragRegion(chrome)}>
      <div className="toolbar" role="toolbar" aria-label="Main toolbar">
        {!sidebarVisible && (
          <div className="toolbar-leading">
            <SidebarToggle onToggle={onToggleSidebar} sidebarVisible={false} />
          </div>
        )}
        <span className="toolbar-app-name">Peer Spec</span>
        {title !== null && (
          <>
            <span className="toolbar-divider" aria-hidden="true" />
            <span className="toolbar-title" title={title.detail}>
              {title.text}
            </span>
          </>
        )}
        <div className="toolbar-middle">
          {documents.kind === "loaded" && specification !== null && (
            <SpecificationFileStrip
              specificationId={specification.id}
              documents={documents.entries}
              shownPath={shownPath}
              onOpen={openFile}
              discussions={{
                selected: view === "discussions",
                count: needsYouCount,
                onShow: showDiscussions,
              }}
            />
          )}
          {documents.kind === "failed" && specification !== null && (
            <span className="toolbar-note" title={documents.message}>
              Files unavailable
            </span>
          )}
        </div>
        <div className="toolbar-group toolbar-group-panels" role="group" aria-label="Panels">
          <NotificationBell onOpen={onOpenNotification} />
          <ActivityButton />
        </div>
        {reader.document !== null && view === "document" && (
          <>
            <div className="toolbar-group toolbar-group-presentation">
              <SegmentedControl
                label="Presentation"
                segments={readerModes}
                value={reader.mode}
                onChange={reader.setMode}
                disabled={!reader.canSwitchMode}
              />
            </div>
            <div className="toolbar-group">
              <ViewMenu selected={selected} />
            </div>
          </>
        )}
      </div>
      {chrome === "custom" && <WindowControls />}
    </header>
  );
}
