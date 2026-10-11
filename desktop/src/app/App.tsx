import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { Icon, IconButton, SplitView } from "../components";
import { CodeContextNotice } from "../features/collaboration/CodeContext";
import { JoinDialog } from "../features/collaboration/JoinDialog";
import { ActivityPresenterProvider } from "../features/editing/ActivityPresenter";
import { type ProjectActions, ProjectSidebar, type SelectedEntry } from "../features/projects/ProjectSidebar";
import { DiscussionsProvider, useDiscussions } from "../features/discussions/DiscussionsContext";
import { DiscussionsView } from "../features/discussions/DiscussionsView";
import { type DiscussionList, useDiscussionList } from "../features/discussions/useDiscussionList";
import { CommandPalette } from "../features/palette/CommandPalette";
import { useOpenAtPassage } from "../features/discussions/useOpenAtPassage";
import { HomeProvider, useHome } from "../features/home/HomeState";
import { HomeSidebarRow } from "../features/home/HomeSidebarRow";
import { HomeView, ProjectPage } from "../features/home/HomeView";
import { composerProjectAfterSelection } from "../features/home/startComposerModel";
import { type CatalogSelection, specificationShownInDocument } from "../features/projects/treeModel";
import { ReaderControlsProvider, type ReaderDocument } from "../features/reader/ReaderControls";
import { ReaderPlaceholder } from "../features/reader/ReaderPlaceholder";
import { SettingsDialog } from "../features/settings/SettingsDialog";
import { type HostState, loadHostState } from "../ipc/appInfo";
import type { DiscussionInboxRow, DiscussionOwner, SubmitReceipt } from "../generated/bindings";
import { currentPlatform } from "../theme/platform";
import type { AppearanceModel } from "../theme/useAppearance";
import { PointerModeControl } from "../features/reader/PointerModeControl";
import { DocumentBar } from "./DocumentBar";
import { SidebarTitleBar, TitleBar } from "./TitleBar";
import { windowChromeFor } from "./windowChrome";
import { commandShortcutLabel, useAppCommand, useAppCommandSources } from "./appCommands";
import { readerMinimum, sidebarMaximum, sidebarMinimum } from "./windowLayout";
import { AppearanceSync } from "./AppearanceSync";
import { QuitFlowDialogs } from "./QuitFlowDialogs";
import { WorkbenchDataProvider } from "./workbenchData";
import { OpenDocumentNotice, OpenDocumentsProvider } from "./OpenDocuments";

const chrome = windowChromeFor(currentPlatform);

/**
 * The main window (T2.7): a full-height projects sidebar and the content column under the title
 * bar and, for a specification, the document bar. The sidebar column carries its own part of the
 * title bar (the sidebar toggle), so the divider runs through the whole window height; the content
 * column carries the location and the document controls. Hiding the sidebar keeps it mounted, so
 * the tree keeps its expansion, search and width. `appearance` is the saved appearance the
 * startup gate already applied; Settings changes it.
 */
export function App({ appearance }: { appearance: AppearanceModel }) {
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
          }
        : null,
    [shownEntry],
  );
  // A link in the shown document selects the document it points to, like a click in the sidebar.
  const openDocument = useCallback((specificationId: string, path: string) => {
    setSelection({ kind: "document", specificationId, path });
  }, []);
  const openSpecification = useCallback((specificationId: string) => {
    setSelection({ kind: "specification", id: specificationId });
  }, []);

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
    <WorkbenchDataProvider>
      <OpenDocumentsProvider>
        <AppearanceSync appearance={appearance} />
        <DiscussionsProvider
          owner={discussionsOwner}
          openDocument={openDocument}
          openSpecification={openSpecification}
        >
          <HomeProvider>
            <ReaderControlsProvider document={readerDocument}>
              <ActivityPresenterProvider>
                <Workbench
                  appearance={appearance}
                  selection={selection}
                  onSelectionChange={setSelection}
                  onSelectedEntryChange={setSelectedEntry}
                  shownEntry={shownEntry}
                  onOpenDocument={openDocument}
                />
              </ActivityPresenterProvider>
            </ReaderControlsProvider>
          </HomeProvider>
        </DiscussionsProvider>
      </OpenDocumentsProvider>
    </WorkbenchDataProvider>
  );
}

/**
 * The window layout inside the providers: the sidebar and the content column. The Discussions view
 * takes the content column's place, never the sidebar's (desktop/DESIGN.md, improvement 67).
 */
function Workbench({
  appearance,
  selection,
  onSelectionChange,
  onSelectedEntryChange,
  shownEntry,
  onOpenDocument,
}: {
  appearance: AppearanceModel;
  selection: CatalogSelection | null;
  onSelectionChange: (selection: CatalogSelection | null) => void;
  onSelectedEntryChange: (entry: SelectedEntry | null) => void;
  shownEntry: SelectedEntry | null;
  onOpenDocument: (specificationId: string, path: string) => void;
}) {
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [joinOpen, setJoinOpen] = useState(false);
  const [sidebarVisible, setSidebarVisible] = useState(true);
  const [host, setHost] = useState<HostState>({ kind: "loading" });
  const { specificationId, showViewOf, openDiscussionIn, openProjectDiscussion } = useDiscussions();
  const { chooseComposerProject } = useHome();
  const openDiscussionAtPassageIn = useOpenAtPassage();
  // One reading of what needs the person in the shown specification, for the Discussions tab's count
  // and the Discussions view's first group.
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

  const toggleSidebar = useCallback(() => {
    setSidebarVisible((visible) => !visible);
  }, []);

  // The commands of the keymap (Ctrl+B shows or hides the sidebar, like View > Show or hide
  // sidebar) reach the controls that registered them from the keyboard and the host menu.
  useAppCommandSources();
  useAppCommand("toggle_sidebar", toggleSidebar);
  const openSettings = useCallback(() => {
    setSettingsOpen(true);
  }, []);
  useAppCommand("open_settings", openSettings);
  const openJoin = useCallback(() => {
    setJoinOpen(true);
  }, []);
  useAppCommand("join_specification", openJoin);

  // Choosing a project row in the sidebar also chooses it in Home's start composer (SPEC-014 D11);
  // Home, a specification or a document keep the composer's last project.
  useEffect(() => {
    const chosen = composerProjectAfterSelection(null, selection);
    if (chosen !== null) chooseComposerProject(chosen);
  }, [selection, chooseComposerProject]);

  // Choosing something in the sidebar shows it: a specification other than the selected one, or a
  // file, opens in Document even where its Discussions view was shown. Selections that open a
  // discussion (below) are not sidebar choices and keep the view they ask for.
  const selectFromSidebar = useCallback(
    (target: CatalogSelection | null) => {
      const document = specificationShownInDocument(selection, target);
      if (document !== null) showViewOf(document, "document");
      onSelectionChange(target);
    },
    [selection, showViewOf, onSelectionChange],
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
  // lives: a project discussion on its project page, a specification discussion selected in its
  // specification's Discussions view, a block discussion at its passage card in Document.
  const openWaiting = useCallback(
    ({ discussion }: DiscussionInboxRow) => {
      const specificationId = discussion.specification_id;
      if (specificationId === null) {
        if (discussion.project_id !== null) showProjectDiscussion(discussion.project_id, discussion.id);
        return;
      }
      onSelectionChange({ kind: "specification", id: specificationId });
      if (discussion.scope === "Inline") {
        openDiscussionAtPassageIn(specificationId, discussion.id);
      } else {
        openDiscussionIn(specificationId, discussion.id);
      }
    },
    [onSelectionChange, openDiscussionIn, openDiscussionAtPassageIn, showProjectDiscussion],
  );

  return (
    <div className="shell" data-chrome={chrome}>
      <SplitView
        orientation="horizontal"
        panes={[
          {
            id: "sidebar",
            label: "Projects sidebar",
            defaultSize: 310,
            minSize: sidebarMinimum,
            maxSize: sidebarMaximum,
            collapsed: !sidebarVisible,
            content: (
              <div className="shell-sidebar">
                <SidebarTitleBar chrome={chrome} onToggleSidebar={toggleSidebar} />
                <HomeSidebarRow
                  selected={selection === null}
                  onSelect={() => {
                    onSelectionChange(null);
                  }}
                />
                <ProjectSidebar
                  selection={selection}
                  onSelectionChange={selectFromSidebar}
                  onOpenSpecificationDocument={onSelectionChange}
                  onSelectedEntryChange={onSelectedEntryChange}
                  projectActionsRef={projectActionsRef}
                  footerLeading={
                    // macOS opens Settings from the app menu.
                    currentPlatform === "macos" ? undefined : (
                      <IconButton
                        label="Settings"
                        shortcut={commandShortcutLabel("open_settings")}
                        icon={<Icon name="settings" />}
                        onClick={openSettings}
                      />
                    )
                  }
                />
              </div>
            ),
          },
          {
            id: "content",
            label: "Reader",
            minSize: readerMinimum,
            content: (
              <div className="shell-content">
                <TitleBar
                  chrome={chrome}
                  showNavigatorToggle={!sidebarVisible}
                  onToggleSidebar={toggleSidebar}
                  home={selection === null}
                  selected={shownEntry}
                  needsYou={needsYou}
                  onSelectSpecification={selectSpecification}
                  onShowProject={showProject}
                  onOpenAgentDiscussion={openWaiting}
                />
                <DocumentBar
                  selected={shownEntry}
                  onSelect={onSelectionChange}
                  commentControl={<PointerModeControl />}
                />
                <OpenDocumentNotice />
                <CodeContextNotice
                  specificationId={shownEntry?.kind === "specification" ? shownEntry.specification.id : null}
                />
                <ContentArea
                  host={host}
                  selected={shownEntry}
                  showsHome={selection === null}
                  needsYou={needsYou}
                  onOpenDocument={onOpenDocument}
                  projectActionsOf={projectActionsOf}
                  onContinueDocument={selectDocument}
                  onOpenWaiting={openWaiting}
                  onOpenSpecification={selectSpecification}
                  onStarted={started}
                />
              </div>
            ),
          },
        ]}
      />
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
          onJoined={(specificationId) => {
            setJoinOpen(false);
            onSelectionChange({ kind: "specification", id: specificationId });
          }}
        />
      )}
      {settingsOpen && (
        <SettingsDialog
          appearance={appearance}
          host={host}
          selected={shownEntry}
          onClose={() => {
            setSettingsOpen(false);
          }}
        />
      )}
    </div>
  );
}

/**
 * The content column under the toolbar: Home while nothing is selected, a project's page while a
 * project is selected without a specification, else one of the selected
 * specification's two views over the whole column, Document (the reader) or Discussions. Both stay
 * mounted once shown and the hidden one is only made invisible and inert, so the reader keeps its
 * reading position and the Discussions view its selection, list scroll and transcripts while the
 * other is shown.
 */
function ContentArea({
  host,
  selected,
  showsHome,
  needsYou,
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
  /** The shown specification's discussions that need the person. */
  needsYou: DiscussionList;
  onOpenDocument: (specificationId: string, path: string) => void;
  projectActionsOf: ProjectActions;
  /** Home’s Continue opens a specification’s document in Document, as choosing it in the sidebar does. */
  onContinueDocument: (specificationId: string, path: string) => void;
  onOpenWaiting: (item: DiscussionInboxRow) => void;
  onOpenSpecification: (specificationId: string) => void;
  onStarted: (projectId: string, receipt: SubmitReceipt) => void;
}) {
  const { specificationId, view } = useDiscussions();
  const showsDiscussions = specificationId !== null && view === "discussions" && !showsHome;
  // Nothing is read for the Discussions view of a specification before it is first shown; after that
  // it stays mounted while the specification is shown. Showing another specification starts over.
  const [openedFor, setOpenedFor] = useState<string | null>(null);
  const opened = showsDiscussions ? specificationId : openedFor === specificationId ? openedFor : null;
  if (opened !== openedFor) setOpenedFor(opened);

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
  return (
    <div className="content-views">
      <div className="content-view" data-inactive={showsDiscussions || undefined} inert={showsDiscussions}>
        <ReaderPlaceholder host={host} selected={selected} onOpenDocument={onOpenDocument} />
      </div>
      {opened !== null && (
        <div
          className="content-view"
          data-inactive={!showsDiscussions || undefined}
          inert={!showsDiscussions}
        >
          <DiscussionsView needsYou={needsYou} shown={showsDiscussions} onOpenDocument={onOpenDocument} />
        </div>
      )}
    </div>
  );
}
