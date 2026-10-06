import { useCallback } from "react";

import { Icon, IconButton, SegmentedControl } from "../components";
import type { SelectedEntry } from "../features/projects/ProjectSidebar";
import type { CatalogSelection } from "../features/projects/treeModel";
import type { AgentNotification } from "../features/agent/agentNotifications";
import { NotificationBell } from "../features/agent/NotificationInbox";
import { ActivityButton } from "../features/editing/ActivityPopover";
import { useDiscussions } from "../features/discussions/DiscussionsContext";
import { discussionsToggleId } from "../features/discussions/DiscussionsPanel";
import { useReaderControls } from "../features/reader/ReaderControls";
import { zoomLabel, zoomLimits } from "../features/reader/readerState";
import { commandShortcutLabel, useAppCommand } from "./appCommands";
import { Breadcrumb } from "./Breadcrumb";
import { WindowControls } from "./WindowControls";
import type { WindowChrome } from "./windowChrome";

import "./WindowToolbar.css";

const sidebarShortcut = commandShortcutLabel("toggle_sidebar");
const zoomInShortcut = commandShortcutLabel("zoom_in");
const zoomOutShortcut = commandShortcutLabel("zoom_out");
const zoomActualShortcut = commandShortcutLabel("zoom_actual");
const discussionsShortcut = commandShortcutLabel("toggle_discussions");

/** Why the tools of features that are not built yet do nothing; the layout stays final. */
const notAvailableYet = "Not available yet";

/** The tooltip and description of a tool that is not built yet. */
function notAvailable(label: string): { title: string; "aria-description": string } {
  return { title: `${label} (${notAvailableYet.toLowerCase()})`, "aria-description": notAvailableYet };
}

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
  /** The selected project or specification, shown as the location. */
  selected: SelectedEntry | null;
  onSelect: (selection: CatalogSelection) => void;
  /** Opens the discussion a notification names. */
  onOpenNotification: (notification: AgentNotification) => void;
}

const readerModes = [
  { value: "read", label: "Read" },
  { value: "source", label: "Source" },
] as const;

/**
 * The content column's part of the unified title bar, in the native order: the app name and the
 * location, then the document tools. The presentation (Read or Source) and the zoom work on the
 * shown document (T2.9). Discussions shows or hides the discussions pane (T3.1), and the bell is the
 * agent notification inbox (T3.3). Activity opens the specification's editing activity (T3.4). Tools
 * of features that are not built yet (open in editor, outline) are present but disabled, so the layout is final and nothing pretends to work;
 * their tooltip and description say "Not available yet". Discussions, notifications and activity
 * have keyboard commands (`appCommands.ts`).
 * On Windows the caption buttons end the bar.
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
  const { panelOpen, setPanelOpen, specificationId } = discussions;
  const toggleDiscussions = useCallback(() => {
    if (specificationId !== null) setPanelOpen(!panelOpen);
  }, [specificationId, panelOpen, setPanelOpen]);
  useAppCommand("toggle_discussions", toggleDiscussions);

  return (
    <header className="titlebar titlebar-content" {...dragRegion(chrome)}>
      <div className="toolbar" role="toolbar" aria-label="Main toolbar">
        {!sidebarVisible && (
          <div className="toolbar-leading">
            <SidebarToggle onToggle={onToggleSidebar} sidebarVisible={false} />
          </div>
        )}
        <span className="toolbar-app-name">Peer Spec</span>
        <Breadcrumb selected={selected} onSelect={onSelect} />
        <div className="toolbar-flexible-space" />
        <div className="toolbar-group toolbar-group-panels" role="group" aria-label="Panels">
          <IconButton
            variant="toolbar"
            id={discussionsToggleId}
            label="Discussions"
            shortcut={discussionsShortcut}
            icon={<Icon name="discussions" />}
            aria-pressed={panelOpen}
            disabled={specificationId === null}
            onClick={toggleDiscussions}
          />
          <NotificationBell onOpen={onOpenNotification} />
          <ActivityButton />
        </div>
        <div className="toolbar-group toolbar-group-open" role="group" aria-label="Open">
          <span className="toolbar-split-button">
            <IconButton
              variant="toolbar"
              label="Open in editor"
              {...notAvailable("Open in editor")}
              icon={<Icon name="openExternally" />}
              disabled
            />
            <IconButton
              variant="toolbar"
              label="Choose an editor"
              {...notAvailable("Choose an editor")}
              icon={<Icon name="menu" size={10} />}
              disabled
              aria-haspopup="menu"
            />
          </span>
        </div>
        <div className="toolbar-group toolbar-group-presentation">
          <SegmentedControl
            label="Presentation"
            segments={readerModes}
            value={reader.mode}
            onChange={reader.setMode}
            disabled={!reader.canSwitchMode}
          />
        </div>
        <div className="toolbar-group toolbar-group-zoom" role="group" aria-label="Zoom">
          <IconButton
            variant="toolbar"
            label="Zoom out"
            shortcut={zoomOutShortcut}
            icon={<Icon name="zoomOut" />}
            disabled={!reader.canZoom || reader.zoom <= zoomLimits.minimum}
            onClick={reader.zoomOut}
          />
          <button
            type="button"
            className="toolbar-zoom-value"
            title={`Actual size (${zoomActualShortcut})`}
            aria-label={`Actual size, ${zoomLabel(reader.zoom)}`}
            disabled={!reader.canZoom}
            onClick={reader.zoomActual}
          >
            {zoomLabel(reader.zoom)}
          </button>
          <IconButton
            variant="toolbar"
            label="Zoom in"
            shortcut={zoomInShortcut}
            icon={<Icon name="zoomIn" />}
            disabled={!reader.canZoom || reader.zoom >= zoomLimits.maximum}
            onClick={reader.zoomIn}
          />
        </div>
        <div className="toolbar-group" role="group" aria-label="View">
          <IconButton
            variant="toolbar"
            label="Show outline"
            {...notAvailable("Show outline")}
            icon={<Icon name="outline" />}
            disabled
          />
        </div>
      </div>
      {chrome === "custom" && <WindowControls />}
    </header>
  );
}
