import { useCallback, useEffect, useMemo, useState } from "react";

import { Icon, IconButton, SplitView } from "../components";
import type { AgentNotification } from "../features/agent/agentNotifications";
import { AgentNotificationsProvider } from "../features/agent/NotificationInbox";
import { ActivityPresenterProvider } from "../features/editing/ActivityPresenter";
import { ProjectSidebar, type SelectedEntry } from "../features/projects/ProjectSidebar";
import { DiscussionsProvider, useDiscussions } from "../features/discussions/DiscussionsContext";
import { DiscussionsPanel, discussionsPaneMinimum } from "../features/discussions/DiscussionsPanel";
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
import {
  readerMinimum,
  sidebarFitsBesideDiscussions,
  sidebarMaximum,
  sidebarMaximumBesideDiscussions,
  sidebarMinimum,
  useWindowWidth,
} from "./discussionsRoom";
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
 * The window layout inside the providers. The reader needs 360 px and the open Discussions pane
 * 480 px, more than the window minimum leaves beside a sidebar, so while Discussions is open and
 * the window has no room for all three the sidebar gives way (the native split view also drops a
 * column that no longer fits) and returns when Discussions closes; showing it meanwhile closes
 * Discussions.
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
  const { panelOpen, setPanelOpen, openDiscussionIn } = useDiscussions();
  const openDiscussionAtPassageIn = useOpenAtPassage();
  const windowWidth = useWindowWidth();
  const roomForSidebar = sidebarFitsBesideDiscussions(windowWidth);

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

  // The sidebar the person wants (`sidebarVisible`) and the one shown: it gives way while Discussions
  // is open in a window too narrow for both, and returns when Discussions closes.
  const gaveWay = panelOpen && !roomForSidebar;
  const sidebarShown = sidebarVisible && !gaveWay;

  const toggleSidebar = useCallback(() => {
    if (gaveWay) {
      // No room for both: showing the sidebar closes Discussions.
      setPanelOpen(false);
      setSidebarVisible(true);
    } else {
      setSidebarVisible((visible) => !visible);
    }
  }, [gaveWay, setPanelOpen]);

  // The commands of the keymap (Ctrl+Alt+S shows or hides the sidebar, like View > Show or hide
  // sidebar) reach the controls that registered them from the keyboard and the host menu.
  useAppCommandSources();
  useAppCommand("toggle_sidebar", toggleSidebar);
  const openSettings = useCallback(() => {
    setSettingsOpen(true);
  }, []);
  useAppCommand("open_settings", openSettings);

  // A notification opens its discussion in the Discussions pane, showing its specification first
  // (a document of the same specification stays shown).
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
  // discussion in its specification's Discussions pane, a block discussion at its passage.
  const openWaiting = useCallback(
    ({ discussion }: DiscussionInboxRow) => {
      onSelectionChange({ kind: "specification", id: discussion.specification_id });
      if (discussion.scope === "Inline") {
        openDiscussionAtPassageIn(discussion.specification_id, discussion.id);
      } else {
        openDiscussionIn(discussion.specification_id, discussion.id);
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
            maxSize: panelOpen ? sidebarMaximumBesideDiscussions(windowWidth) : sidebarMaximum,
            collapsed: !sidebarShown,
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
                  sidebarVisible={sidebarShown}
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
 * The content column under the toolbar: the reader (Home while nothing is selected), and the
 * Discussions pane to its right while it is shown. The pane stays mounted once opened, so its list, selection and transcript keep their
 * state; it is hidden, not unmounted, when closed.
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
  const { panelOpen } = useDiscussions();
  return (
    <SplitView
      orientation="horizontal"
      panes={[
        {
          id: "reader",
          label: "Reader",
          minSize: readerMinimum,
          content:
            host.kind === "ready" && showsHome ? (
              <HomeView onOpen={onOpenWaiting} />
            ) : (
              <ReaderPlaceholder host={host} selected={selected} onOpenDocument={onOpenDocument} />
            ),
        },
        {
          id: "discussions",
          label: "Discussions",
          defaultSize: 640,
          minSize: discussionsPaneMinimum,
          maxSize: 960,
          collapsed: !panelOpen,
          content: <DiscussionsPanel onOpenDocument={onOpenDocument} />,
        },
      ]}
    />
  );
}
