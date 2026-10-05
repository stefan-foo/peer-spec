import { useState } from "react";

import { Icon, IconButton, MenuButton, SegmentedControl } from "../components";
import type { SelectedEntry } from "../features/projects/ProjectSidebar";
import type { CatalogSelection } from "../features/projects/treeModel";
import { useReaderControls } from "../features/reader/ReaderControls";
import { zoomLabel, zoomLimits } from "../features/reader/readerState";
import { type AppearancePreference, appearanceOptions } from "../theme/appearance";
import { commandShortcutLabel, runAppCommand } from "./appCommands";
import { Breadcrumb } from "./Breadcrumb";
import { WindowControls } from "./WindowControls";
import type { WindowChrome } from "./windowChrome";

import "./WindowToolbar.css";

const sidebarShortcut = commandShortcutLabel("toggle_sidebar");
const zoomInShortcut = commandShortcutLabel("zoom_in");
const zoomOutShortcut = commandShortcutLabel("zoom_out");
const zoomActualShortcut = commandShortcutLabel("zoom_actual");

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
  appearance: AppearancePreference;
  onAppearanceChange: (preference: AppearancePreference) => void;
}

const readerModes = [
  { value: "read", label: "Read" },
  { value: "source", label: "Source" },
] as const;

/**
 * The content column's part of the unified title bar, in the native order: the app name and the
 * location, then the document tools. The presentation (Read or Source) and the zoom work on the
 * shown document (T2.9). Tools of features that are not built yet (discussions, notifications,
 * activity, open in editor, outline) are present but disabled, so the layout is final and nothing
 * pretends to work. The trailing More menu holds
 * the appearance until Settings exist. On Windows the caption buttons end the bar.
 */
export function WindowToolbar({
  chrome,
  sidebarVisible,
  onToggleSidebar,
  selected,
  onSelect,
  appearance,
  onAppearanceChange,
}: WindowToolbarProps) {
  const [moreOpen, setMoreOpen] = useState(false);
  const reader = useReaderControls();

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
          <IconButton variant="toolbar" label="Discussions" icon={<Icon name="discussions" />} disabled />
          <IconButton
            variant="toolbar"
            label="Agent notifications"
            icon={<Icon name="notifications" />}
            disabled
          />
          <IconButton variant="toolbar" label="Activity" icon={<Icon name="activity" />} disabled />
        </div>
        <div className="toolbar-group toolbar-group-open" role="group" aria-label="Open">
          <span className="toolbar-split-button">
            <IconButton
              variant="toolbar"
              label="Open in editor"
              icon={<Icon name="openExternally" />}
              disabled
            />
            <IconButton
              variant="toolbar"
              label="Choose an editor"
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
          <IconButton variant="toolbar" label="Show outline" icon={<Icon name="outline" />} disabled />
          <MenuButton
            label="View options"
            icon={<Icon name="more" />}
            variant="toolbar"
            size="regular"
            open={moreOpen}
            onOpenChange={setMoreOpen}
            actions={[
              {
                label: sidebarVisible ? "Hide sidebar" : "Show sidebar",
                shortcut: sidebarShortcut,
                onSelect: onToggleSidebar,
              },
              {
                label: "Search projects and specifications",
                shortcut: commandShortcutLabel("search_projects"),
                onSelect: () => {
                  runAppCommand("search_projects");
                },
              },
              ...appearanceOptions.map((option, index) => ({
                label: option.label,
                group: "Appearance",
                separated: index === 0,
                checked: appearance === option.value,
                onSelect: () => {
                  onAppearanceChange(option.value);
                },
              })),
            ]}
          />
        </div>
      </div>
      {chrome === "custom" && <WindowControls />}
    </header>
  );
}
