import { type CSSProperties, type RefObject, useCallback, useEffect, useMemo, useRef, useState } from "react";

import { Icon, IconButton, InlineNotice } from "../components";
import { WorkspaceMatchFlow } from "../features/collaboration/CodeContext";
import { JoinDialog } from "../features/collaboration/JoinDialog";
import { JoinRequestsProvider } from "../features/collaboration/JoinRequests";
import { usePendingJoinFollower } from "../features/collaboration/pendingJoin";
import { ActivityPresenterProvider } from "../features/editing/ActivityPresenter";
import { type ProjectActions, ProjectSidebar, type SelectedEntry } from "../features/projects/ProjectSidebar";
import {
  DiscussionsProvider,
  useDiscussionActions,
  useDiscussionScope,
  useReattachRequest,
} from "../features/discussions/DiscussionsContext";
import { type PanelPlacement, DiscussionsPanel } from "../features/discussions/DiscussionsPanel";
import { DiscussionTetherLayer } from "../features/discussions/DiscussionTether";
import { type DiscussionList, useDiscussionList } from "../features/discussions/useDiscussionList";
import { CommandPalette } from "../features/palette/CommandPalette";
import { useOpenAtPassage } from "../features/discussions/useOpenAtPassage";
import { SpecificationMarksProvider } from "../features/projects/useSpecificationMarks";
import { HomeProvider, useHome } from "../features/home/HomeState";
import { HomeView, ProjectPage } from "../features/home/HomeView";
import { composerProjectAfterSelection } from "../features/home/startComposerModel";
import type { CatalogSelection } from "../features/projects/treeModel";
import { DesignModeProvider, useDesignMode } from "../features/design/DesignMode";
import { ReaderControlsProvider, type ReaderDocument } from "../features/reader/ReaderControls";
import { ReaderPlaceholder } from "../features/reader/ReaderPlaceholder";
import { ViewerFullScreenProvider, useViewerFullScreen } from "../features/reader/ViewerFullScreen";
import { SettingsView } from "../features/settings/SettingsView";
import { PhonePairingApproval } from "../features/settings/PhonePairingApproval";
import { type HostState, loadHostState } from "../ipc/appInfo";
import type { DiscussionInboxRow, DiscussionOwner, SubmitReceipt } from "../generated/bindings";
import { currentPlatform } from "../theme/platform";
import type { AppearanceModel } from "../theme/useAppearance";
import { PointerModeControl } from "../features/reader/PointerModeControl";
import { DocumentBar } from "./DocumentBar";
import { RegionDivider } from "./RegionDivider";
import { RegionMoveButton } from "./RegionMoveButton";
import { useRegionCycling } from "./regionCycle";
import { SidebarTitleBar, TitleBar } from "./TitleBar";
import { WindowControls } from "./WindowControls";
import { windowChromeFor } from "./windowChrome";
import { commandShortcutLabel, useAppCommand, useAppCommandSources } from "./appCommands";
import { type WorkspaceLayout, useWorkspaceLayout } from "./useWorkspaceLayout";
import { draggableMaximum, floatingPanelSpace, gitHeight, gitWidth, navigatorWidth, panelWidth } from "./windowLayout";
import { AppearanceSync } from "./AppearanceSync";
import { QuitFlowDialogs } from "./QuitFlowDialogs";
import { WorkbenchDataProvider } from "./workbenchData";
import { OpenDocumentNotice, OpenDocumentsProvider } from "./OpenDocuments";

const chrome = windowChromeFor(currentPlatform);

/** How long the pointer rests at the navigator's edge before it opens (REQ-086.2). */
const edgeHoverMilliseconds = 300;

/**
 * The main window (SPEC-015 DD-01): the content column (title bar, document bar, document)
 * between the navigator and, while a specification is shown, the Discussions panel. The navigator
 * carries its own part of the title bar. The
 * layout (`useWorkspaceLayout`) is created here, above the discussions state, so that opening a
 * thread anywhere can open the panel. `appearance` is the saved appearance the startup gate
 * already applied; Settings changes it.
 */
export function App({ appearance }: { appearance: AppearanceModel }) {
  // Above the layout, which follows saved presentation changes through the workbench's change feed.
  return (
    <WorkbenchDataProvider>
      <SpecificationMarksProvider>
        <WindowContent appearance={appearance} />
      </SpecificationMarksProvider>
    </WorkbenchDataProvider>
  );
}

/** The window under the workbench's data: the layout, the discussions state and the workbench. */
function WindowContent({ appearance }: { appearance: AppearanceModel }) {
  const [selection, setSelection] = useState<CatalogSelection | null>(null);
  const [selectedEntry, setSelectedEntry] = useState<SelectedEntry | null>(null);

  const shownEntry = selection === null ? null : selectedEntry;
  // The document the reader shows, which the toolbar's presentation and zoom controls act on.
  const readerDocument = useMemo<ReaderDocument | null>(
    () =>
      shownEntry?.kind === "specification" && shownEntry.document !== undefined
        ? {
            key: { specificationId: shownEntry.specification.id, path: shownEntry.document.relative_path },
            kind: shownEntry.document.kind,
            viewer: shownEntry.document.viewer,
          }
        : null,
    [shownEntry],
  );
  return (
    <ReaderControlsProvider document={readerDocument}>
      <DesignModeProvider>
        <Workspace
          appearance={appearance}
          selection={selection}
          shownEntry={shownEntry}
          setSelection={setSelection}
          setSelectedEntry={setSelectedEntry}
        />
      </DesignModeProvider>
    </ReaderControlsProvider>
  );
}

/** Layout follows the reader's mode and lets discussions open their panel from any entry point. */
function Workspace({
  appearance,
  selection,
  shownEntry,
  setSelection,
  setSelectedEntry,
}: {
  appearance: AppearanceModel;
  selection: CatalogSelection | null;
  shownEntry: SelectedEntry | null;
  setSelection: (selection: CatalogSelection | null) => void;
  setSelectedEntry: (entry: SelectedEntry | null) => void;
}) {
  const { designMode } = useDesignMode();
  const navigatorRegion = useRef<HTMLDivElement>(null);
  const mainRegion = useRef<HTMLDivElement>(null);
  const panelRegion = useRef<HTMLElement>(null);
  const gitRegion = useRef<HTMLElement>(null);
  const layout = useWorkspaceLayout(shownEntry?.kind === "specification", designMode, {
    navigator: navigatorRegion,
    main: mainRegion,
    panel: panelRegion,
    git: gitRegion,
  });
  // A link in the shown document selects the document it points to, like a click in the sidebar.
  const openDocument = useCallback((specificationId: string, path: string) => {
    setSelection({ kind: "document", specificationId, path });
  }, [setSelection]);
  const openSpecification = useCallback((specificationId: string) => {
    setSelection({ kind: "specification", id: specificationId });
  }, [setSelection]);
  // A join this window started opens its specification once the host admitted it (SPEC-018 REQ-112.3).
  usePendingJoinFollower(openSpecification);

  // Whose discussions the window shows: the shown specification's, or the shown project page's.
  const discussionsSpecificationId =
    shownEntry?.kind === "specification" ? shownEntry.specification.id : null;
  const discussionsProjectId = shownEntry?.kind === "project" ? shownEntry.project.id : null;
  const discussionsOwner = useMemo<DiscussionOwner | null>(
    () =>
      discussionsSpecificationId !== null
        ? { Specification: { specification_id: discussionsSpecificationId } }
        : discussionsProjectId !== null
          ? { Project: { project_id: discussionsProjectId } }
          : null,
    [discussionsSpecificationId, discussionsProjectId],
  );

  return (
    <OpenDocumentsProvider>
      <AppearanceSync appearance={appearance} />
      <DiscussionsProvider
        owner={discussionsOwner}
        openDocument={openDocument}
        openSpecification={openSpecification}
        showPanel={layout.openPanel}
      >
        <HomeProvider>
          <JoinRequestsProvider onOpenSpecification={openSpecification}>
            <ViewerFullScreenProvider>
              <ActivityPresenterProvider>
                <Workbench
                  appearance={appearance}
                  layout={layout}
                  navigatorRegion={navigatorRegion}
                  mainRegion={mainRegion}
                  panelRegion={panelRegion}
                  gitRegion={gitRegion}
                  selection={selection}
                  onSelectionChange={setSelection}
                  onSelectedEntryChange={setSelectedEntry}
                  shownEntry={shownEntry}
                  onOpenDocument={openDocument}
                />
              </ActivityPresenterProvider>
            </ViewerFullScreenProvider>
          </JoinRequestsProvider>
        </HomeProvider>
      </DiscussionsProvider>
    </OpenDocumentsProvider>
  );
}

/** Where a side region is drawn: as a column beside the content, over the content, or not at all. */
type RegionState = "column" | "overlay" | "hidden";

/**
 * The window layout inside the providers: the navigator, the content column and the Discussions
 * panel, each placed as `layout` says (REQ-086). An unpinned navigator opens over the content on
 * its toggle, Ctrl+B or a rest at its edge, and closes on Escape, a press outside it
 * or focus leaving it. An unpinned panel floats over the document; Expand lets the
 * open thread take the document area, which is then inert.
 */
function Workbench({
  appearance,
  layout,
  navigatorRegion,
  mainRegion,
  panelRegion,
  gitRegion: gitRegionRef,
  selection,
  onSelectionChange,
  onSelectedEntryChange,
  shownEntry,
  onOpenDocument,
}: {
  appearance: AppearanceModel;
  layout: WorkspaceLayout;
  navigatorRegion: RefObject<HTMLDivElement | null>;
  mainRegion: RefObject<HTMLDivElement | null>;
  panelRegion: RefObject<HTMLElement | null>;
  gitRegion: RefObject<HTMLElement | null>;
  selection: CatalogSelection | null;
  onSelectionChange: (selection: CatalogSelection | null) => void;
  onSelectedEntryChange: (entry: SelectedEntry | null) => void;
  shownEntry: SelectedEntry | null;
  onOpenDocument: (specificationId: string, path: string) => void;
}) {
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [watchPhonePairing, setWatchPhonePairing] = useState(false);
  const beginPhonePairingWatch = useCallback(() => setWatchPhonePairing(true), []);
  const [joinOpen, setJoinOpen] = useState(false);
  const [gitHost, setGitHost] = useState<HTMLElement | null>(null);
  const [gitAvailable, setGitAvailable] = useState(false);
  const toggleGit = useRef<(() => void) | null>(null);
  const attachGit = useCallback((node: HTMLElement | null) => {
    gitRegionRef.current = node;
    setGitHost(node);
  }, [gitRegionRef]);
  const [host, setHost] = useState<HostState>({ kind: "loading" });
  const shell = useRef<HTMLDivElement>(null);
  useRegionCycling(shell);
  const { specificationId } = useDiscussionScope();
  const { openDiscussionIn, openProjectDiscussion, showSideChat } = useDiscussionActions();
  const reattach = useReattachRequest();
  const { chooseComposerProject } = useHome();
  const openDiscussionAtPassageIn = useOpenAtPassage();
  // One reading of what needs the person in the shown specification, for the panel toggle's count
  // and the panel's first group.
  const needsYou = useDiscussionList(specificationId, "NeedsAttention");

  useEffect(() => {
    let current = true;
    void loadHostState().then((state) => {
      if (current) {
        setHost(state);
      }
    });
    return () => {
      current = false;
    };
  }, []);

  const {
    effective,
    navigatorPlacement,
    panelPlacement,
    gitPlacement,
    navigatorVisible,
    panelAvailable,
    panelOpen,
    expanded,
    toggleNavigator,
    peekNavigator,
    closeNavigatorPeek,
    togglePanel,
    setPanelAside,
    setExpanded,
  } = layout;
  const navigatorPinned = effective?.navigator.pinned ?? true;
  // A design in full screen hides the navigator and the Discussions panel (SPEC-024 REQ-175.3).
  const { fullScreen: designFullScreen, designMode } = useDesignMode();
  // A viewer in full screen hides them too, and the panel then floats over the viewer when open.
  const { fullScreen: viewerFullScreen } = useViewerFullScreen();
  const fullScreen = designFullScreen || viewerFullScreen;
  const navigatorState: RegionState =
    fullScreen || !navigatorVisible ? "hidden" : navigatorPinned ? "column" : "overlay";
  const panelState: RegionState =
    designFullScreen || !panelAvailable || !panelOpen
      ? "hidden"
      : viewerFullScreen || !(effective?.panel.pinned ?? true)
        ? "overlay"
        : "column";
  // A viewer's full screen sets the open panel aside, so the viewer is not covered, without saving it
  // closed or collapsing its thread; leaving full screen shows it again. Opening the panel meanwhile
  // (a discussion shown, the toggle) shows it over the viewer.
  useEffect(() => {
    setPanelAside(viewerFullScreen);
  }, [viewerFullScreen, setPanelAside]);
  const threadExpanded = expanded && !designMode && panelState !== "hidden";
  const gitBottom = gitPlacement.side === "bottom";
  const gitState: RegionState | "row" = fullScreen || threadExpanded || !layout.gitVisible
    ? "hidden"
    : gitBottom ? "row" : effective?.git.pinned === true ? "column" : "overlay";
  const navigatorEdgeOccupied =
    (panelState !== "hidden" && panelPlacement.side === navigatorPlacement.side) ||
    (gitState !== "hidden" && gitPlacement.side === navigatorPlacement.side);

  // The commands of the keymap (Ctrl+B shows or hides the navigator, Ctrl+Shift+D the panel) reach
  // the controls that registered them from the keyboard and the host menu.
  useAppCommandSources();
  useAppCommand("toggle_sidebar", toggleNavigator);
  useAppCommand("toggle_discussions_panel", togglePanel, panelAvailable);
  const openSettings = useCallback(() => {
    setSettingsOpen(true);
  }, []);
  useAppCommand("open_settings", openSettings);
  const openJoin = useCallback(() => {
    setJoinOpen(true);
  }, []);
  useAppCommand("join_specification", openJoin);

  // A new passage is chosen in the document, which an expanded thread covers.
  useEffect(() => {
    if (reattach !== null) setExpanded(false);
  }, [reattach, setExpanded]);

  // The navigator over the content closes on a press outside it or when focus moves outside it.
  useEffect(() => {
    if (navigatorState !== "overlay" || settingsOpen) return;
    const outside = (target: EventTarget | null): boolean =>
      target instanceof Node &&
      navigatorRegion.current?.contains(target) !== true &&
      !(target instanceof Element && target.closest('[data-focus-key="navigator-toggle"]') !== null);
    const onPointerDown = (event: PointerEvent) => {
      if (outside(event.target)) closeNavigatorPeek();
    };
    const onFocusIn = (event: FocusEvent) => {
      if (outside(event.target)) closeNavigatorPeek();
    };
    document.addEventListener("pointerdown", onPointerDown, true);
    document.addEventListener("focusin", onFocusIn);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown, true);
      document.removeEventListener("focusin", onFocusIn);
    };
  }, [navigatorState, navigatorRegion, closeNavigatorPeek, settingsOpen]);

  // A rest at the navigator's edge opens it while unpinned.
  const edgeTimer = useRef<number | null>(null);
  const clearEdgeTimer = useCallback(() => {
    if (edgeTimer.current !== null) window.clearTimeout(edgeTimer.current);
    edgeTimer.current = null;
  }, []);
  useEffect(() => {
    return clearEdgeTimer;
  }, [clearEdgeTimer, settingsOpen, navigatorPlacement.side]);

  // Choosing a project row in the sidebar also chooses it in Home's start composer (SPEC-014 D11);
  // Home, a specification or a document keep the composer's last project.
  useEffect(() => {
    const chosen = composerProjectAfterSelection(null, selection);
    if (chosen !== null) chooseComposerProject(chosen);
  }, [selection, chooseComposerProject]);

  // Choosing something in the navigator shows it; a navigator over the content then closes.
  const selectFromSidebar = useCallback(
    (target: CatalogSelection | null) => {
      if (navigatorState === "overlay" && target !== null && target.kind !== "project") closeNavigatorPeek();
      onSelectionChange(target);
    },
    [navigatorState, closeNavigatorPeek, onSelectionChange],
  );

  // A project discussion opens on its project page with its thread shown.
  const showProjectDiscussion = useCallback(
    (projectId: string, conversationId: string) => {
      onSelectionChange({ kind: "project", id: projectId });
      openProjectDiscussion(projectId, conversationId);
    },
    [onSelectionChange, openProjectDiscussion],
  );
  const showProject = useCallback(
    (projectId: string) => {
      onSelectionChange({ kind: "project", id: projectId });
    },
    [onSelectionChange],
  );
  const selectSpecification = useCallback(
    (specificationId: string) => {
      selectFromSidebar({ kind: "specification", id: specificationId });
    },
    [selectFromSidebar],
  );
  // Continue on Home opens the document a specification was left at.
  const selectDocument = useCallback(
    (specificationId: string, path: string) => {
      selectFromSidebar({ kind: "document", specificationId, path });
    },
    [selectFromSidebar],
  );
  // The project page’s ⋯ menu is the navigator’s: the sidebar hands over its builder.
  const projectActionsRef = useRef<ProjectActions | null>(null);
  const projectActionsOf = useCallback<ProjectActions>(
    (project) => projectActionsRef.current?.(project) ?? [],
    [],
  );
  const started = useCallback(
    (projectId: string, receipt: SubmitReceipt) => {
      showProjectDiscussion(projectId, receipt.conversation_id);
    },
    [showProjectDiscussion],
  );

  // A discussion chosen in Home's "Needs you", a project page or Agent Status opens where it
  // lives: a project discussion on its project page, a specification discussion in its
  // specification's Discussions panel, a block discussion there with its passage shown. A side chat
  // opens beside its parent's thread, or alone when the parent was deleted (SPEC-033 REQ-254.3, .4).
  const openWaiting = useCallback(
    ({ discussion }: DiscussionInboxRow) => {
      const origin = discussion.side_chat_parent;
      const parentId = origin !== null && origin.parent_title !== null ? origin.conversation_id : null;
      const threadId = parentId ?? discussion.id;
      const specificationId = discussion.specification_id;
      if (specificationId === null) {
        if (discussion.project_id === null) return;
        showProjectDiscussion(discussion.project_id, threadId);
      } else {
        onSelectionChange({ kind: "specification", id: specificationId });
        if (parentId === null && discussion.scope === "Inline") {
          openDiscussionAtPassageIn(specificationId, discussion.id);
        } else {
          openDiscussionIn(specificationId, threadId);
        }
      }
      if (parentId !== null) showSideChat(parentId, discussion.id);
    },
    [onSelectionChange, openDiscussionIn, openDiscussionAtPassageIn, showProjectDiscussion, showSideChat],
  );

  // Nothing is drawn until the saved layout was read, so the window does not open in another one.
  if (effective === null) return <div className="shell" data-chrome={chrome} />;

  const navigatorRoom = navigatorState === "column" ? effective.navigator.width : 0;
  const panelRoom = panelState === "column" ? effective.panel.width : 0;
  const gitRoom = gitState === "column" ? effective.git.width : 0;
  const oppositeNavigator =
    navigatorState === "overlay" && navigatorPlacement.side !== panelPlacement.side ? effective.navigator.width : 0;
  const floating = floatingPanelSpace(
    layout.windowWidth - navigatorRoom,
    Math.max(oppositeNavigator, gitRoom),
    gitState === "overlay" ? effective.git.width : 0,
  );
  const panelMaximum = panelState === "overlay"
    ? floating.maximum
    : draggableMaximum(layout.windowWidth, navigatorRoom + gitRoom, panelWidth);
  const shownPanelWidth = panelState === "overlay"
    ? Math.min(layout.preferredPanelWidth, panelMaximum)
    : effective.panel.width;
  const shownGitWidth = panelState === "overlay" && gitState === "overlay" ? floating.git : effective.git.width;
  const shellStyle = {
    "--navigator-width-choice": `${String(effective.navigator.width)}px`,
    "--panel-width-choice": `${String(shownPanelWidth)}px`,
    "--git-width-choice": `${String(shownGitWidth)}px`,
    "--git-height-choice": `${String(layout.gitHeight)}px`,
  } as CSSProperties;
  const shownPath =
    shownEntry?.kind === "specification" ? (shownEntry.document?.relative_path ?? null) : null;

  return (
    <div
      ref={shell}
      className="shell"
      data-chrome={chrome}
      data-navigator={navigatorState}
      data-navigator-side={navigatorPlacement.side}
      data-panel={panelState}
      data-panel-side={panelPlacement.side}
      data-git={gitState}
      data-git-side={gitPlacement.side}
      data-design-mode={designMode || undefined}
      data-expanded={threadExpanded || undefined}
      style={shellStyle}
    >
      <div
        ref={navigatorRegion}
        id="shell-navigator"
        className="shell-navigator"
        data-state={navigatorState}
        data-side={navigatorPlacement.side}
        data-hidden-region={navigatorState === "hidden" || undefined}
        inert={navigatorState === "hidden"}
        onKeyDown={(event) => {
          if (event.key !== "Escape" || event.defaultPrevented || navigatorState !== "overlay") return;
          event.preventDefault();
          closeNavigatorPeek();
          shell.current
            ?.querySelector<HTMLElement>('.titlebar-content [data-focus-key="navigator-toggle"]')
            ?.focus();
        }}
      >
        <SidebarTitleBar
          chrome={chrome}
          side={navigatorPlacement.side}
          onToggleSidebar={toggleNavigator}
        />
        <ProjectSidebar
          selection={selection}
          onSelectionChange={selectFromSidebar}
          onOpenSpecificationDocument={onSelectionChange}
          onSelectedEntryChange={onSelectedEntryChange}
          projectActionsRef={projectActionsRef}
          repositoryDock={{
            host: gitHost,
            visible: gitState !== "hidden",
            enabled: !fullScreen && !threadExpanded,
            show: layout.showGit,
            close: layout.closeGit,
            reportAvailable: setGitAvailable,
            toggle: toggleGit,
            moveControl: <RegionMoveButton region="git" {...gitPlacement} />,
          }}
          headerTrailing={<RegionMoveButton region="navigator" {...navigatorPlacement} />}
          footerTrailing={
            <IconButton
              variant="toolbar"
              label="Settings"
              shortcut={commandShortcutLabel("open_settings")}
              icon={<Icon name="settings" />}
              onClick={openSettings}
            />
          }
        />
      </div>
      {navigatorState === "column" && (
        <RegionDivider
          label="Navigator width"
          region="navigator"
          side={navigatorPlacement.side}
          size={effective.navigator.width}
          limits={navigatorWidth}
          maximum={draggableMaximum(layout.windowWidth, panelRoom + gitRoom, navigatorWidth)}
          property="--resize-navigator-width"
          target={shell}
          onCommit={layout.commitNavigatorWidth}
        />
      )}
      {!navigatorPinned && navigatorState === "hidden" && !fullScreen && !navigatorEdgeOccupied && (
        <div
          className="shell-navigator-edge"
          aria-hidden="true"
          onPointerEnter={() => {
            clearEdgeTimer();
            edgeTimer.current = window.setTimeout(() => {
              edgeTimer.current = null;
              peekNavigator();
            }, edgeHoverMilliseconds);
          }}
          onPointerLeave={clearEdgeTimer}
        />
      )}
      <div ref={mainRegion} className="shell-main">
        <TitleBar
          chrome={chrome}
          navigatorSide={navigatorPlacement.side}
          panelSide={panelPlacement.side}
          navigatorOpen={navigatorState !== "hidden"}
          showNavigatorToggle={navigatorState !== "column"}
          onToggleSidebar={toggleNavigator}
          home={selection === null}
          selected={shownEntry}
          needsYou={needsYou}
          panelOpen={panelState !== "hidden"}
          onTogglePanel={togglePanel}
          gitControl={gitAvailable && !fullScreen && !threadExpanded && (
            <IconButton
              variant="toolbar"
              label="Git"
              aria-pressed={gitState !== "hidden"}
              aria-controls="shell-git"
              data-focus-key="git-toggle"
              shortcut={commandShortcutLabel("show_repositories")}
              icon={<Icon name="branch" />}
              onClick={() => toggleGit.current?.()}
            />
          )}
          gitSide={gitPlacement.side === "bottom" ? "right" : gitPlacement.side}
          onSelectSpecification={selectSpecification}
          onShowProject={showProject}
          onOpenAgentDiscussion={openWaiting}
        />
        {layout.failure !== null && (
          <div className="shell-notice">
            <InlineNotice severity="warning" onDismiss={layout.dismissFailure}>
              {layout.failure}
            </InlineNotice>
          </div>
        )}
        <div className="shell-body">
          <div className="shell-content" inert={threadExpanded}>
            {!fullScreen && (
              <DocumentBar
                selected={shownEntry}
                onSelect={onSelectionChange}
                commentControl={<PointerModeControl />}
              />
            )}
            <OpenDocumentNotice />
            <WorkspaceMatchFlow
              specificationId={shownEntry?.kind === "specification" ? shownEntry.specification.id : null}
              onShowProject={showProject}
            />
            <ContentArea
              host={host}
              selected={shownEntry}
              showsHome={selection === null}
              onOpenDocument={onOpenDocument}
              projectActionsOf={projectActionsOf}
              onContinueDocument={selectDocument}
              onOpenWaiting={openWaiting}
              onOpenSpecification={selectSpecification}
              onStarted={started}
            />
          </div>
          <aside
            ref={panelRegion}
            id="shell-panel"
            className="shell-panel"
            aria-label="Discussions panel"
            data-state={panelState}
            data-side={panelPlacement.side}
            data-hidden-region={panelState === "hidden" || undefined}
            inert={panelState === "hidden"}
          >
            {panelState !== "hidden" && !threadExpanded && (
              <RegionDivider
                label="Discussions panel width"
                region="panel"
                side={panelPlacement.side}
                size={shownPanelWidth}
                limits={panelWidth}
                maximum={panelMaximum}
                property="--resize-panel-width"
                target={shell}
                onCommit={layout.commitPanelWidth}
              />
            )}
            {panelAvailable && (
              <PanelContent
                needsYou={needsYou}
                shownPath={shownPath}
                shown={panelState !== "hidden"}
                placement={{
                  floating: panelState === "overlay",
                  expanded: threadExpanded,
                  onClose: layout.closePanel,
                  onExpandedChange: setExpanded,
                  move: panelPlacement,
                  canExpand: !designMode,
                }}
                onOpenDocument={onOpenDocument}
              />
            )}
          </aside>
          {(gitState === "column" || gitState === "row") && (
            <RegionDivider
              label={gitBottom ? "Git panel height" : "Git panel width"}
              region="git"
              side={gitPlacement.side}
              size={gitBottom ? layout.gitHeight : effective.git.width}
              limits={gitBottom ? gitHeight : gitWidth}
              maximum={gitBottom ? layout.gitHeightMaximum : draggableMaximum(layout.windowWidth, navigatorRoom + panelRoom, gitWidth)}
              property={gitBottom ? "--resize-git-height" : "--resize-git-width"}
              target={shell}
              onCommit={gitBottom ? layout.commitGitHeight : layout.commitGitWidth}
            />
          )}
          <aside
            ref={attachGit}
            id="shell-git"
            className="shell-panel shell-git"
            aria-label="Git panel"
            data-state={gitState}
            data-side={gitPlacement.side}
            data-hidden-region={gitState === "hidden" || undefined}
            inert={gitState === "hidden"}
          />
          {/* Only a panel beside the reader is tethered to it; one floating over it is not. */}
          <DiscussionTetherLayer
            beside={panelState === "column" && !threadExpanded}
            panel={panelRegion}
            side={panelPlacement.side}
          />
        </div>
      </div>
      {chrome === "custom" && <WindowControls />}
      <QuitFlowDialogs />
      <CommandPalette
        onOpenSpecification={(id) => {
          onSelectionChange({ kind: "specification", id });
        }}
      />
      {joinOpen && (
        <JoinDialog
          onClose={() => {
            setJoinOpen(false);
          }}
        />
      )}
      {watchPhonePairing && <PhonePairingApproval onFinished={() => setWatchPhonePairing(false)} />}
      {settingsOpen && (
        <SettingsView
          appearance={appearance}
          host={host}
          onPhonePairing={beginPhonePairingWatch}
          onClose={() => {
            setSettingsOpen(false);
          }}
        />
      )}
    </div>
  );
}

/**
 * The panel's content, mounted once the panel was first opened for the shown specification and
 * kept while it is closed, so the list keeps its scroll and the thread its state; showing another
 * specification starts over.
 */
function PanelContent({
  needsYou,
  shownPath,
  shown,
  placement,
  onOpenDocument,
}: {
  needsYou: DiscussionList;
  shownPath: string | null;
  shown: boolean;
  placement: PanelPlacement;
  onOpenDocument: (specificationId: string, path: string) => void;
}) {
  const { specificationId } = useDiscussionScope();
  const [openedFor, setOpenedFor] = useState<string | null>(null);
  const opened = shown ? specificationId : openedFor === specificationId ? openedFor : null;
  if (opened !== openedFor) setOpenedFor(opened);
  if (opened === null) return null;
  return (
    <DiscussionsPanel
      needsYou={needsYou}
      shownPath={shownPath}
      shown={shown}
      placement={placement}
      onOpenDocument={onOpenDocument}
    />
  );
}

/**
 * The content column under the toolbar: Home while nothing is selected, a project's page while a
 * project is selected without a specification, else the reader of the selected specification.
 */
function ContentArea({
  host,
  selected,
  showsHome,
  onOpenDocument,
  projectActionsOf,
  onContinueDocument,
  onOpenWaiting,
  onOpenSpecification,
  onStarted,
}: {
  host: HostState;
  selected: SelectedEntry | null;
  /** Nothing is selected (not merely still loading), so Home takes the reader's place. */
  showsHome: boolean;
  onOpenDocument: (specificationId: string, path: string) => void;
  projectActionsOf: ProjectActions;
  /** Home’s Continue opens a specification’s document in Document, as choosing it in the sidebar does. */
  onContinueDocument: (specificationId: string, path: string) => void;
  onOpenWaiting: (item: DiscussionInboxRow) => void;
  onOpenSpecification: (specificationId: string) => void;
  onStarted: (projectId: string, receipt: SubmitReceipt) => void;
}) {
  if (host.kind === "ready" && showsHome) {
    return (
      <HomeView
        onOpen={onOpenWaiting}
        onStarted={onStarted}
        onOpenSpecification={onOpenSpecification}
        onOpenDocument={onContinueDocument}
      />
    );
  }
  // A project selected without a specification shows its page: Home scoped to the project.
  if (host.kind === "ready" && selected?.kind === "project") {
    return (
      <ProjectPage
        key={selected.project.id}
        project={selected.project}
        projectActions={projectActionsOf}
        onOpen={onOpenWaiting}
        onOpenSpecification={onOpenSpecification}
        onStarted={onStarted}
      />
    );
  }
  return <ReaderPlaceholder host={host} selected={selected} onOpenDocument={onOpenDocument} />;
}
