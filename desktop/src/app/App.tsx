import { useCallback, useEffect, useMemo, useState } from "react";

import { Icon, IconButton, SplitView } from "../components";
import type { AgentNotification } from "../features/agent/agentNotifications";
import { AgentNotificationsProvider } from "../features/agent/NotificationInbox";
import { ActivityPresenterProvider } from "../features/editing/ActivityPresenter";
import { ProjectSidebar, type SelectedEntry } from "../features/projects/ProjectSidebar";
import { DiscussionsProvider, useDiscussions } from "../features/discussions/DiscussionsContext";
import { DiscussionsView } from "../features/discussions/DiscussionsView";
import { CommandPalette } from "../features/palette/CommandPalette";
import { useOpenAtPassage } from "../features/discussions/useOpenAtPassage";
import { HomeProvider } from "../features/home/HomeState";
import { HomeSidebarRow } from "../features/home/HomeSidebarRow";
import { HomeView } from "../features/home/HomeView";
import { type CatalogSelection, activeSpecificationId } from "../features/projects/treeModel";
import { ReaderControlsProvider, type ReaderDocument } from "../features/reader/ReaderControls";
import { ReaderPlaceholder } from "../features/reader/ReaderPlaceholder";
import { SettingsDialog } from "../features/settings/SettingsDialog";
import { type HostState, loadHostState } from "../ipc/appInfo";
import type { DiscussionInboxRow } from "../generated/bindings";
import { currentPlatform } from "../theme/platform";
import type { AppearanceModel } from "../theme/useAppearance";
import { SidebarTitleBar, WindowToolbar } from "./WindowToolbar";
import { windowChromeFor } from "./windowChrome";
import { commandShortcutLabel, useAppCommand, useAppCommandSources } from "./appCommands";
import { readerMinimum, sidebarMaximum, sidebarMinimum } from "./windowLayout";
import { AppearanceSync } from "./AppearanceSync";
import { QuitFlowDialogs } from "./QuitFlowDialogs";
import { WorkbenchDataProvider } from "./workbenchData";
import { OpenDocumentNotice, OpenDocumentsProvider } from "./OpenDocuments";

const chrome = windowChromeFor(currentPlatform);

/**
 * The main window (T2.7): a full-height projects sidebar and the content column under one unified
 * title-bar toolbar, as in the native app. The sidebar column carries its own part of the title
 * bar (the sidebar toggle), so the divider runs through the whole window height; the content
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

  const discussionsSpecificationId =
    shownEntry?.kind === "specification" ? shownEntry.specification.id : null;

  return (
    <WorkbenchDataProvider>
      <OpenDocumentsProvider>
        <AppearanceSync appearance={appearance} />
        <DiscussionsProvider specificationId={discussionsSpecificationId} openDocument={openDocument}>
          <HomeProvider>
            <ReaderControlsProvider document={readerDocument}>
              <AgentNotificationsProvider>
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
              </AgentNotificationsProvider>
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
  const [sidebarVisible, setSidebarVisible] = useState(true);
  const [host, setHost] = useState<HostState>({ kind: "loading" });
  const { openDiscussionIn } = useDiscussions();
  const openDiscussionAtPassageIn = useOpenAtPassage();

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

  // The commands of the keymap (Ctrl+Alt+S shows or hides the sidebar, like View > Show or hide
  // sidebar) reach the controls that registered them from the keyboard and the host menu.
  useAppCommandSources();
  useAppCommand("toggle_sidebar", toggleSidebar);
  const openSettings = useCallback(() => {
    setSettingsOpen(true);
  }, []);
  useAppCommand("open_settings", openSettings);

  // A notification opens its discussion in the Discussions view, showing its specification first
  // (a document of the same specification stays shown in Document).
  const openNotification = useCallback(
    (notification: AgentNotification) => {
      if (activeSpecificationId(selection) !== notification.specificationId) {
        onSelectionChange({ kind: "specification", id: notification.specificationId });
      }
      openDiscussionIn(notification.specificationId, notification.conversationId);
    },
    [selection, onSelectionChange, openDiscussionIn],
  );
  // A discussion chosen in Home's "Waiting for you" opens where it lives: a specification
  // discussion selected in its specification's Discussions view, a block discussion at its passage
  // card in Document.
  const openWaiting = useCallback(
    ({ discussion }: DiscussionInboxRow) => {
      // Project discussions have no place in the interface yet (SPEC-014 gate G2), and the inbox
      // does not list them yet.
      const specificationId = discussion.specification_id;
      if (specificationId === null) return;
      onSelectionChange({ kind: "specification", id: specificationId });
      if (discussion.scope === "Inline") {
        openDiscussionAtPassageIn(specificationId, discussion.id);
      } else {
        openDiscussionIn(specificationId, discussion.id);
      }
    },
    [onSelectionChange, openDiscussionIn, openDiscussionAtPassageIn],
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
                  onSelectionChange={onSelectionChange}
                  onSelectedEntryChange={onSelectedEntryChange}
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
                <WindowToolbar
                  chrome={chrome}
                  sidebarVisible={sidebarVisible}
                  onToggleSidebar={toggleSidebar}
                  selected={shownEntry}
                  onSelect={onSelectionChange}
                  onOpenNotification={openNotification}
                />
                <OpenDocumentNotice />
                <ContentArea
                  host={host}
                  selected={shownEntry}
                  showsHome={selection === null}
                  onOpenDocument={onOpenDocument}
                  onOpenWaiting={openWaiting}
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
 * The content column under the toolbar: Home while nothing is selected, else one of the selected
 * specification's two views over the whole column, Document (the reader) or Discussions. Both stay
 * mounted once shown and the hidden one is only made invisible and inert, so the reader keeps its
 * reading position and the Discussions view its selection, list scroll and transcripts while the
 * other is shown.
 */
function ContentArea({
  host,
  selected,
  showsHome,
  onOpenDocument,
  onOpenWaiting,
}: {
  host: HostState;
  selected: SelectedEntry | null;
  /** Nothing is selected (not merely still loading), so Home takes the reader's place. */
  showsHome: boolean;
  onOpenDocument: (specificationId: string, path: string) => void;
  onOpenWaiting: (item: DiscussionInboxRow) => void;
}) {
  const { specificationId, view } = useDiscussions();
  const showsDiscussions = specificationId !== null && view === "discussions" && !showsHome;
  // Nothing is read for the Discussions view before it is first shown; after that it stays mounted.
  const [discussionsOpened, setDiscussionsOpened] = useState(false);
  if (showsDiscussions && !discussionsOpened) setDiscussionsOpened(true);

  if (host.kind === "ready" && showsHome) {
    return <HomeView onOpen={onOpenWaiting} />;
  }
  return (
    <div className="content-views">
      <div className="content-view" data-inactive={showsDiscussions || undefined} inert={showsDiscussions}>
        <ReaderPlaceholder host={host} selected={selected} onOpenDocument={onOpenDocument} />
      </div>
      {discussionsOpened && specificationId !== null && (
        <div
          className="content-view"
          data-inactive={!showsDiscussions || undefined}
          inert={!showsDiscussions}
        >
          <DiscussionsView shown={showsDiscussions} onOpenDocument={onOpenDocument} />
        </div>
      )}
    </div>
  );
}
