import { useCallback } from "react";

import { Icon, IconButton } from "../components";
import type { SelectedEntry } from "../features/projects/ProjectSidebar";
import type { CatalogSelection } from "../features/projects/treeModel";
import { AgentStatus } from "../features/agent/AgentStatus";
import { CollaborationControls } from "../features/collaboration/CollaborationControls";
import type { DiscussionInboxRow } from "../generated/bindings";
import { useDiscussions } from "../features/discussions/DiscussionsContext";
import { needsYouCountLabel } from "../features/discussions/discussionsViewModel";
import type { DiscussionList } from "../features/discussions/useDiscussionList";
import { ReaderModeIcon } from "./ReaderModeIcon";
import { PointerModeControl } from "../features/reader/PointerModeControl";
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
  /** The shown specification's discussions that need the person, which the Discussions tab counts. */
  needsYou: DiscussionList;
  /** Opens an agent-status row through the same destination path as Home. */
  onOpenAgentDiscussion: (item: DiscussionInboxRow) => void;
}

/**
 * The content column's part of the unified title bar (desktop/DESIGN.md, improvements 65 and 73),
 * in groups left to right: the app name; the selected specification's title as one plain label;
 * the document tabs (the file strip), which are the only full-height items and mark the shown one
 * with an underline, set off from the title by hairlines; and the tools, the presentation and View
 * menu while a document is shown, then the agent status. Narrow windows drop the app name, then the
 * title, then the presentation (WindowToolbar.css). Document tools appear only while a document is shown: the presentation (Read or Source) and the View menu
 * (zoom, Open in editor, Reveal). On Home, with no specification, the bar holds only the app name
 * and the agent status, and on Windows the caption buttons; a tool of a feature that is not built
 * is not drawn. The strip's trailing Discussions tab (improvement 67) switches the specification
 * between Document and Discussions, like Ctrl+Shift+D, and counts the discussions that need the
 * person; Read or Source and the View menu belong to Document and are not drawn in Discussions.
 * A shared or joined specification adds its sharing controls before the agent status
 * (features/collaboration; improvement 82). One trailing agent status (improvement 70) opens the durable inbox, with editing mode and
 * history in its specification footer.
 */
export function WindowToolbar({
  chrome,
  sidebarVisible,
  onToggleSidebar,
  selected,
  onSelect,
  needsYou,
  onOpenAgentDiscussion,
}: WindowToolbarProps) {
  const reader = useReaderControls();
  const discussions = useDiscussions();
  const { view, showView, toggleView } = discussions;
  useAppCommand("toggle_discussions", toggleView);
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
            {documents.kind === "loaded" && specification !== null && (
              <span className="toolbar-divider" aria-hidden="true" />
            )}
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
        {reader.document !== null && view === "document" && (
          <>
            {/* Until the document bar exists (SPEC-015 T7), pointer mode sits beside Read and Source. */}
            <div className="toolbar-group">
              <PointerModeControl />
            </div>
            <div className="toolbar-group toolbar-group-presentation">
              {/* One toggle that shows the view it switches to, as code editors' preview toggle does. */}
              <IconButton
                variant="toolbar"
                data-presentation="toggle"
                label={reader.mode === "read" ? "Show source" : "Show rendered document"}
                icon={<ReaderModeIcon kind={reader.mode === "read" ? "source" : "rendered"} />}
                aria-pressed={reader.mode === "source"}
                disabled={!reader.canSwitchMode}
                onClick={() => {
                  reader.setMode(reader.mode === "read" ? "source" : "read");
                }}
              />
            </div>
            <div className="toolbar-group">
              <ViewMenu selected={selected} />
            </div>
          </>
        )}
        <CollaborationControls specification={specification} shownPath={shownPath} />
        <AgentStatus specificationId={specification?.id ?? null} onOpen={onOpenAgentDiscussion} />
      </div>
      {chrome === "custom" && <WindowControls />}
    </header>
  );
}
