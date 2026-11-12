import type { ComponentProps, ReactNode } from "react";

import { Icon, IconButton } from "../components";
import type { SelectedEntry } from "../features/projects/ProjectSidebar";
import { useSpecificationMarks } from "../features/projects/useSpecificationMarks";
import { AgentStatus } from "../features/agent/AgentStatus";
import { CollaborationControls } from "../features/collaboration/CollaborationControls";
import { JoinWaitingChip } from "../features/collaboration/JoinWaitingChip";
import type { DiscussionInboxRow } from "../generated/bindings";
import { needsYouCountLabel } from "../features/discussions/discussionsViewModel";
import type { DiscussionList } from "../features/discussions/useDiscussionList";
import { UpdateTitleButton } from "../features/updates/UpdateTitleButton";
import { commandShortcutLabel, runAppCommand } from "./appCommands";
import { useRecentSpecifications } from "./recentSpecifications";
import { SpecificationSwitcher } from "./SpecificationSwitcher";
import type { WindowChrome } from "./windowChrome";
import type { RegionSide } from "./windowLayout";

import "./TitleBar.css";

const sidebarShortcut = commandShortcutLabel("toggle_sidebar");
const paletteShortcut = commandShortcutLabel("open_palette");
const discussionsShortcut = commandShortcutLabel("toggle_discussions_panel");

/** Marks a title-bar area that drags the window, where the interface draws the title bar. */
export function dragRegion(chrome: WindowChrome): { "data-tauri-drag-region"?: "deep" } {
  // "deep": the whole subtree drags, except buttons and other controls (Tauri's drag script).
  return chrome === "system" ? {} : { "data-tauri-drag-region": "deep" };
}

/**
 * The navigator toggle. Both title bar parts draw one; whichever is shown takes the focus when a
 * move redraws the toggle elsewhere (`data-focus-key`, `useWorkspaceLayout`).
 */
function SidebarToggle({ onToggle, sidebarVisible, side }: {
  onToggle: () => void;
  sidebarVisible: boolean;
  side: RegionSide;
}) {
  return (
    <IconButton
      variant="toolbar"
      label="Toggle navigator"
      aria-expanded={sidebarVisible}
      aria-pressed={sidebarVisible}
      aria-controls="shell-navigator"
      data-focus-key="navigator-toggle"
      shortcut={sidebarShortcut}
      icon={<Icon name={side === "left" ? "sidebar" : "panel"} filled={sidebarVisible} />}
      onClick={onToggle}
    />
  );
}

/**
 * The navigator's part of the title bar: room for the macOS window buttons and the navigator
 * toggle, on the navigator material, as in the native window.
 */
export function SidebarTitleBar({
  chrome,
  side,
  onToggleSidebar,
}: {
  chrome: WindowChrome;
  side: RegionSide;
  onToggleSidebar: () => void;
}) {
  return (
    <div className="titlebar titlebar-sidebar" {...dragRegion(chrome)}>
      <SidebarToggle onToggle={onToggleSidebar} sidebarVisible side={side} />
    </div>
  );
}

/**
 * The search field of the title bar. It looks like a field and is a button: choosing it opens the
 * command palette (Ctrl+K), where the typing happens. It shortens to "Search" and then drops the
 * shortcut as the bar narrows, and never below 120 px (TitleBar.css).
 */
function SearchField() {
  return (
    <button
      type="button"
      className="titlebar-search"
      aria-haspopup="dialog"
      aria-label="Search or run a command"
      onClick={() => {
        runAppCommand("open_palette");
      }}
    >
      <Icon name="search" size={16} />
      <span className="titlebar-search-label">
        <span className="titlebar-search-long">Search or run a command</span>
        <span className="titlebar-search-short">Search</span>
      </span>
      <kbd className="titlebar-search-shortcut">{paletteShortcut}</kbd>
    </button>
  );
}

/** What the title bar's breadcrumb shows for the window's selection. */
interface BreadcrumbProps {
  /** Nothing is selected: Home is shown. */
  home: boolean;
  selected: SelectedEntry | null;
  onSelectSpecification: (specificationId: string) => void;
  onShowProject: (projectId: string) => void;
}

/** The switcher of the shown specification, with the navigator's state marks and the recent specifications. */
function SpecificationCrumb({
  specification,
  project,
  onSelectSpecification,
  onShowProject,
}: Pick<
  ComponentProps<typeof SpecificationSwitcher>,
  "specification" | "project" | "onSelectSpecification" | "onShowProject"
>) {
  const { marks } = useSpecificationMarks();
  const recent = useRecentSpecifications({
    specificationId: specification.id,
    projectId: project?.id ?? null,
  });
  return (
    <SpecificationSwitcher
      specification={specification}
      project={project}
      recent={recent}
      marks={(candidate) => marks.get(candidate.id)}
      onSelectSpecification={onSelectSpecification}
      onShowProject={onShowProject}
    />
  );
}

function Breadcrumb({ home, selected, onSelectSpecification, onShowProject }: BreadcrumbProps) {
  if (selected?.kind === "specification") {
    return (
      <SpecificationCrumb
        specification={selected.specification}
        project={selected.project}
        onSelectSpecification={onSelectSpecification}
        onShowProject={onShowProject}
      />
    );
  }
  const label = selected?.kind === "project" ? selected.project.label : home ? "Home" : null;
  return label === null ? null : (
    <span className="titlebar-crumb">
      <span className="titlebar-crumb-label">{label}</span>
    </span>
  );
}

interface TitleBarProps {
  chrome: WindowChrome;
  navigatorSide: RegionSide;
  panelSide: RegionSide;
  gitSide: RegionSide;
  gitControl: ReactNode;
  navigatorOpen: boolean;
  /** Draws the navigator toggle in this bar: the navigator is hidden, so its own column holds none. */
  showNavigatorToggle: boolean;
  onToggleSidebar: () => void;
  /** Home is shown (nothing is selected). */
  home: boolean;
  /** The selected project or specification, which the breadcrumb names. */
  selected: SelectedEntry | null;
  /** The shown specification's discussions that need the person, which the Discussions toggle counts. */
  needsYou: DiscussionList;
  /** The Discussions panel is open. */
  panelOpen: boolean;
  /** Opens or closes the Discussions panel (Ctrl+Shift+D runs the same command). */
  onTogglePanel: () => void;
  /** Shows a specification, as a click on its navigator row does. */
  onSelectSpecification: (specificationId: string) => void;
  /** Shows a project's page. */
  onShowProject: (projectId: string) => void;
  /** Opens an agent-status row through the same destination path as Home. */
  onOpenAgentDiscussion: (item: DiscussionInboxRow) => void;
}

/**
 * The content column's part of the title bar (REQ-088), one row that never wraps. In a bar of 1000 px
 * or more the search-and-sharing group is centred on the bar, between the start group (navigator
 * toggle, app menu, breadcrumb) and the end group (agent status, Discussions toggle); in a narrower
 * bar the groups dissolve into the one flowing row below. From the start:
 * the navigator toggle (only while the navigator is hidden), the app menu on Windows and Linux, the
 * breadcrumb `project › specification` whose specification opens the switcher, the search field that
 * opens the command palette, the Share button and then the people in a shared specification (or the
 * joined-specification controls), the agent status in a slot of reserved width, the Discussions panel
 * toggle (its place stays reserved while no specification is shown), and the window buttons. The
 * search field and the tools keep their place whatever the agents do and whichever view is shown.
 * While an update is offered, its Update button leads the end group (SPEC-013 D9).
 *
 * When the bar is short its parts give way in a fixed order, in CSS (TitleBar.css): the search field
 * shortens to 120 px, then the agent status shortens to its count, then the specification name ends in
 * an ellipsis. The document tabs, Read | Source, zoom and View menu belong to the {@link DocumentBar}
 * under it.
 */
export function TitleBar({
  chrome,
  navigatorSide,
  panelSide,
  gitSide,
  gitControl,
  navigatorOpen,
  showNavigatorToggle,
  onToggleSidebar,
  home,
  selected,
  needsYou,
  panelOpen,
  onTogglePanel,
  onSelectSpecification,
  onShowProject,
  onOpenAgentDiscussion,
}: TitleBarProps) {
  const needsYouCount = needsYouCountLabel(needsYou.items.length, needsYou.hasMore);

  const specification = selected?.kind === "specification" ? selected.specification : null;
  const shownPath = selected?.kind === "specification" ? (selected.document?.relative_path ?? null) : null;
  const navigatorToggle = showNavigatorToggle && (
    <div className="toolbar-navigator-toggle">
      <SidebarToggle onToggle={onToggleSidebar} sidebarVisible={navigatorOpen} side={navigatorSide} />
    </div>
  );
  const panelToggle = (
    <span className="titlebar-panel-toggle" aria-hidden={specification === null ? true : undefined}>
      {specification !== null && (
        <>
          <IconButton
            variant="toolbar"
            label={needsYouCount === null ? "Discussions" : `Discussions, ${needsYouCount} need you`}
            aria-pressed={panelOpen}
            aria-controls="shell-panel"
            data-focus-key="panel-toggle"
            shortcut={discussionsShortcut}
            icon={<Icon name={panelSide === "left" ? "sidebar" : "panel"} filled={panelOpen} />}
            onClick={onTogglePanel}
          />
          {needsYouCount !== null && (
            <span className="titlebar-panel-count" aria-hidden="true">
              {needsYouCount}
            </span>
          )}
        </>
      )}
    </span>
  );

  return (
    <header className="titlebar titlebar-content" {...dragRegion(chrome)}>
      <div className="toolbar" role="toolbar" aria-label="Main toolbar">
        <div className="toolbar-start">
          {navigatorSide === "left" && navigatorToggle}
          {panelSide === "left" && panelToggle}
          {gitSide === "left" && gitControl}
          <Breadcrumb
            home={home}
            selected={selected}
            onSelectSpecification={onSelectSpecification}
            onShowProject={onShowProject}
          />
        </div>
        <div className="toolbar-flexible-space" />
        <div className="toolbar-search-sharing">
          <SearchField />
          <JoinWaitingChip />
          <CollaborationControls specification={specification} shownPath={shownPath} />
        </div>
        <div className="toolbar-end">
          <UpdateTitleButton />
          <AgentStatus specificationId={specification?.id ?? null} onOpen={onOpenAgentDiscussion} />
          {panelSide === "right" && panelToggle}
          {gitSide === "right" && gitControl}
          {navigatorSide === "right" && navigatorToggle}
        </div>
      </div>
    </header>
  );
}
