import {
  type KeyboardEvent,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { runAppCommand, useAppCommand } from "../../app/appCommands";
import { switcherPaths } from "../../app/fileStripModel";
import { useSpecificationDocuments } from "../../app/useSpecificationDocuments";
import { Icon, InlineNotice, type MenuAction, MenuButton } from "../../components";
import { useSpecificationEditing } from "../editing/useEditing";
import { agentModeActions } from "./agentModeMenu";
import { DiscussionList } from "./DiscussionList";
import { enter } from "./enterMotion";
import {
  useDiscussionActions,
  useDiscussionAnchors,
  useDiscussionScope,
  useDiscussionSelection,
  useUnpostedDrafts,
} from "./DiscussionsContext";
import { attachmentOf } from "./discussionModel";
import {
  countLabel,
  type DiscussionOrder,
  draftIdOf,
  openDiscussionCount,
  type PlaceFilter,
} from "./discussionsViewModel";
import type { SideChatParent } from "../../generated/bindings";
import { DiscussionThread } from "./DiscussionThread";
import { type RenderThread, SideChatLayout } from "./SideChatLayout";
import { type PanelChrome, PanelControls } from "./PanelControls";
import type { ThreadPanelControls } from "./ThreadBar";
import { ResolveAllDialog } from "./ResolveAllDialog";
import { UnpostedDiscussion } from "./UnpostedDiscussion";
import { type DiscussionList as LoadedList, useDiscussionList } from "./useDiscussionList";
import { useDiscussionListColumn } from "./useDiscussionListColumn";

import "./discussions.css";

/** How the panel sits in the window, which its header controls change. */
export interface PanelPlacement {
  /** The panel floats over the document. */
  floating: boolean;
  /** The discussion browser takes the document area, including its list. */
  expanded: boolean;
  onClose: () => void;
  onExpandedChange: (expanded: boolean) => void;
  move: PanelChrome["move"];
  canExpand: boolean;
}

/**
 * The Discussions panel (SPEC-015 REQ-086, REQ-089): the list of the shown specification's
 * discussions and, drilled into from it, one thread with back navigation. The list stays mounted
 * under an open thread, so its scroll and selection stay; Back or Escape returns to it with the row
 * focused. A thread whose passage is in a document is opened at its passage: the document it is in
 * is shown and scrolled there. The list's header holds the title with the count of open
 * discussions, the specification's menu (agent mode, Resolve all, Edit history)
 * and, after a divider, the panel's own controls (`PanelControls`: Expand and, while the panel
 * floats, Close). An open thread covers it with its own one-line bar (`ThreadBar`): Back, the
 * title, Resolve, its menu and the same panel controls. Expanding gives the browser the document
 * area: its list is wide and centred, and with a thread open the thread is the centred reading column
 * and the list a column at the end of the panel, where the panel normally is. The column's header then
 * holds only the title and the menu (the thread's bar holds the panel controls and the toggle that hides
 * the column), so there is no Back. In a narrow panel the list floats over the thread while it is open
 * (`useDiscussionListColumn`). `needsYou` is the caller's reading
 * of what needs the person; `shown` is whether the panel is on screen.
 */
export function DiscussionsPanel({
  needsYou,
  shownPath,
  shown,
  placement,
  onOpenDocument,
}: {
  needsYou: LoadedList;
  /** The document the window shows, for the place filter. */
  shownPath: string | null;
  shown: boolean;
  placement: PanelPlacement;
  onOpenDocument: (specificationId: string, path: string) => void;
}) {
  const discussions = useDiscussionActions();
  const { specificationId } = useDiscussionScope();
  const { selectedId, selectedDraftId, threadOpen } = useDiscussionSelection();
  const anchors = useDiscussionAnchors();
  const unpostedDrafts = useUnpostedDrafts();
  const root = useRef<HTMLElement>(null);
  const listRows = useRef<HTMLDivElement>(null);
  const threadArea = useRef<HTMLDivElement>(null);
  const [place, setPlace] = useState<PlaceFilter>("all");
  const [order, setOrder] = useState<DiscussionOrder>("activity");
  // The documents are only needed to order passages by document.
  const documents = useSpecificationDocuments(order === "document" ? specificationId : null);
  const documentPaths = useMemo(
    () => (documents.kind === "loaded" ? switcherPaths(documents.entries) : []),
    [documents],
  );
  const [menuOpen, setMenuOpen] = useState(false);
  const [resolvingAll, setResolvingAll] = useState(false);
  const editing = useSpecificationEditing(specificationId);
  const open = useDiscussionList(specificationId, "Open");
  const count = countLabel(openDiscussionCount(needsYou.items, open.items), needsYou.hasMore || open.hasMore);
  const after = useRef<"focusList" | "focusComposer" | null>(null);

  const unposted = unpostedDrafts.find((draft) => draft.id === selectedDraftId);
  const showsThread = threadOpen && (unposted !== undefined || selectedId !== null);
  const { onExpandedChange, floating, expanded, onClose, move, canExpand } = placement;
  // An expanded browser shows the list beside the open thread; otherwise the thread covers the list.
  const listBeside = showsThread && expanded;
  // Ctrl+Shift+Enter expands the open thread over the document, and restores it (§7.3).
  const toggleExpanded = useCallback(() => {
    onExpandedChange(!placement.expanded);
  }, [onExpandedChange, placement.expanded]);
  useAppCommand("expand_thread", toggleExpanded, shown && specificationId !== null && canExpand);
  const [failure, setFailure] = useState<string | null>(null);
  const reportFailure = useCallback((message: string) => {
    setFailure(message);
  }, []);
  const listColumn = useDiscussionListColumn(root, listBeside, reportFailure);
  useAppCommand("toggle_discussion_list", listColumn.toggle, shown && listBeside);

  // The thread slides in when the panel drills into it; focus follows the way it was opened.
  const shownThread = showsThread ? (unposted?.id ?? selectedId) : null;
  const previousThread = useRef<string | null>(null);
  useLayoutEffect(() => {
    if (shownThread !== null && previousThread.current === null && threadArea.current !== null) {
      enter(threadArea.current, move.side);
    }
    previousThread.current = shownThread;
    const next = after.current;
    after.current = null;
    if (next === "focusList") listRows.current?.querySelector<HTMLElement>('[role="listbox"]')?.focus();
    if (next === "focusComposer")
      threadArea.current?.querySelector<HTMLElement>(".composer textarea")?.focus();
  }, [shownThread, move.side]);

  const backToList = useCallback(() => {
    after.current = "focusList";
    discussions.showList();
  }, [discussions]);

  const chrome: PanelChrome = {
    expanded,
    floating,
    onExpandedChange,
    onClose,
    canExpand,
    move,
    list: listBeside ? { shown: listColumn.shown, onToggle: listColumn.toggle } : undefined,
  };
  const threadControls: ThreadPanelControls = { ...chrome, onBack: backToList };
  // A floating list opened from the thread's bar takes the focus, as a menu does.
  const listFloatingOpen = listBeside && listColumn.form === "floating" && listColumn.shown;
  useEffect(() => {
    if (listFloatingOpen) listRows.current?.querySelector<HTMLElement>('[role="listbox"]')?.focus();
  }, [listFloatingOpen]);
  const renderThread: RenderThread = (id, thread) => (
    <DiscussionThread
      conversationId={id}
      presentation="pane"
      panel={threadControls}
      shown={shown && thread.shown}
      scope={root}
      onOpenDocument={onOpenDocument}
      sideChats={thread.sideChats}
      sideChat={thread.sideChat}
    />
  );

  const openEntry = (via: "keyboard" | "pointer", entry: string, sideChat: SideChatParent | null) => {
    if (via === "keyboard") after.current = "focusComposer";
    listColumn.chosen();
    const draftId = draftIdOf(entry);
    // A side chat opens beside its parent's thread, or alone when the parent was deleted (REQ-254.3, .4).
    if (sideChat !== null) {
      discussions.openSideChat(draftId ?? entry, sideChat);
      return;
    }
    if (draftId !== null) {
      discussions.openDraft(draftId);
      return;
    }
    const anchor = anchors.anchors.get(entry);
    if (anchor !== undefined && attachmentOf(anchor).kind === "attached") discussions.selectAtPassage(entry);
    else discussions.openDiscussion(entry);
  };

  const handleKeyDown = useCallback(
    (event: KeyboardEvent<HTMLElement> | globalThis.KeyboardEvent) => {
      if (
        event.defaultPrevented ||
        event.key !== "Escape" ||
        event.ctrlKey ||
        event.altKey ||
        event.metaKey ||
        event.shiftKey ||
        ("nativeEvent" in event ? event.nativeEvent.isComposing : event.isComposing)
      )
        return;
      if (event.target instanceof Element && event.target.closest("dialog, [popover]") !== null) return;
      if (listBeside && listColumn.dismiss()) {
        event.preventDefault();
      } else if (showsThread) {
        event.preventDefault();
        backToList();
      } else if (floating && !expanded) {
        event.preventDefault();
        onClose();
      }
    },
    [backToList, showsThread, floating, expanded, onClose, listBeside, listColumn],
  );

  // WebKit can leave focus on the page itself after a mouse click expands the panel. Focus in another
  // region (the document and its find bar) keeps its own Escape; menus and dialogs retain theirs, and
  // the frame forwards its key separately through ContentSurface.
  useEffect(() => {
    if (!shown || !placement.expanded || !showsThread) return;
    const onWindowKeyDown = (event: globalThis.KeyboardEvent) => {
      const target = event.target;
      if (target instanceof Element && target !== document.body && root.current?.contains(target) !== true)
        return;
      handleKeyDown(event);
    };
    window.addEventListener("keydown", onWindowKeyDown);
    return () => {
      window.removeEventListener("keydown", onWindowKeyDown);
    };
  }, [shown, placement.expanded, showsThread, handleKeyDown]);

  const menuActions: MenuAction[] = [
    { kind: "header", label: "Agent for this specification" },
    ...agentModeActions(editing),
    {
      label: "Resolve all…",
      separated: true,
      disabled: specificationId === null,
      onSelect: () => {
        setResolvingAll(true);
      },
    },
    {
      label: "Edit history…",
      onSelect: () => {
        runAppCommand("show_activity");
      },
    },
  ];

  return (
    <section
      ref={root}
      className="discussions-panel"
      aria-label="Discussions"
      data-expanded={placement.expanded || undefined}
      data-thread={showsThread || undefined}
      data-list-beside={listBeside || undefined}
      data-list-form={listBeside ? listColumn.form : undefined}
      data-list-shown={(listBeside && listColumn.shown) || undefined}
      onKeyDown={handleKeyDown}
    >
      <div className="discussions-panel-listing" inert={listBeside && !listColumn.shown}>
        <header className="discussions-panel-header" inert={showsThread && !listBeside}>
          <h2 className="discussions-panel-title">
            Discussions {count !== null && <span className="discussions-panel-count">{count}</span>}
          </h2>
          <MenuButton
            label="This specification"
            icon={<Icon name="more" />}
            actions={menuActions}
            open={menuOpen}
            onOpenChange={setMenuOpen}
            disabled={specificationId === null}
          />
          {!listBeside && (
            <PanelControls panel={chrome} subject="discussions" expandDisabled={specificationId === null} />
          )}
        </header>
        <div className="discussions-panel-body">
          <div
            className="discussions-panel-list"
            inert={showsThread && !listBeside}
            data-hidden-region={(showsThread && !listBeside) || undefined}
          >
            <DiscussionList
              needsYou={needsYou}
              open={open}
              shownPath={shownPath}
              place={place}
              onPlaceChange={setPlace}
              order={order}
              onOrderChange={setOrder}
              documentPaths={documentPaths}
              listRef={listRows}
              onOpen={openEntry}
            />
          </div>
        </div>
      </div>
      {showsThread && (
        <div ref={threadArea} className="discussions-panel-thread">
          {failure !== null && (
            <div className="discussions-panel-notice">
              <InlineNotice
                onDismiss={() => {
                  setFailure(null);
                }}
              >
                {failure}
              </InlineNotice>
            </div>
          )}
          {unposted !== undefined ? (
            <UnpostedDiscussion key={unposted.id} draft={unposted} panel={threadControls} />
          ) : specificationId !== null && selectedId !== null ? (
            <SideChatLayout
              host={expanded ? "browser" : "panel"}
              parentId={selectedId}
              shown={shown}
              panelRef={root}
              panelSide={move.side}
              panel={threadControls}
              renderThread={renderThread}
            />
          ) : (
            renderThread(selectedId, { shown: true })
          )}
        </div>
      )}
      {resolvingAll && specificationId !== null && (
        <ResolveAllDialog
          specificationId={specificationId}
          onResolved={() => {
            setResolvingAll(false);
          }}
          onClose={() => {
            setResolvingAll(false);
          }}
        />
      )}
    </section>
  );
}
