import { type KeyboardEvent, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";

import { runAppCommand, useAppCommand } from "../../app/appCommands";
import { Icon, IconButton, type MenuAction, MenuButton } from "../../components";
import { useSpecificationEditing } from "../editing/useEditing";
import { tokenMilliseconds } from "../../app/panelMotion";
import { agentModeActions, autoAcceptActions } from "./agentModeMenu";
import { DiscussionList } from "./DiscussionList";
import {
  useDiscussionActions,
  useDiscussionAnchors,
  useDiscussionScope,
  useDiscussionSelection,
  useUnpostedDrafts,
} from "./DiscussionsContext";
import { attachmentOf } from "./discussionModel";
import { countLabel, draftIdOf, openDiscussionCount, type PlaceFilter } from "./discussionsViewModel";
import { DiscussionThread } from "./DiscussionThread";
import type { ThreadPanelControls } from "./ThreadBar";
import { ResolveAllDialog } from "./ResolveAllDialog";
import { UnpostedDiscussion } from "./UnpostedDiscussion";
import { type DiscussionList as LoadedList, useDiscussionList } from "./useDiscussionList";

import "./discussions.css";

/** How the panel sits in the window, which its header controls change. */
export interface PanelPlacement {
  /** The saved choice: the panel is pinned beside the document. */
  pinned: boolean;
  /** The panel floats over the document now (unpinned, or only because the window is narrow). */
  floating: boolean;
  /** The panel floats only because the window is too narrow: pinning is not possible now. */
  temporarilyFloating: boolean;
  /** The discussion browser takes the document area, including its list. */
  expanded: boolean;
  onPinnedChange: (pinned: boolean) => void;
  onClose: () => void;
  onExpandedChange: (expanded: boolean) => void;
}

/** Slides a thread in (or cross-fades it under reduced motion) as the panel drills into it. */
function enter(element: HTMLElement): void {
  const style = getComputedStyle(document.documentElement);
  const slide = tokenMilliseconds(style.getPropertyValue("--dur-panel"));
  const easing = style.getPropertyValue("--ease-enter").trim() || "linear";
  if (slide > 0) {
    element.animate(
      [
        { transform: "translateX(24px)", opacity: 0 },
        { transform: "translateX(0)", opacity: 1 },
      ],
      { duration: slide, easing },
    );
  } else {
    element.animate([{ opacity: 0 }, { opacity: 1 }], {
      duration: tokenMilliseconds(style.getPropertyValue("--dur-fade")),
    });
  }
}

/**
 * The Discussions panel (SPEC-015 REQ-086, REQ-089): the list of the shown specification's
 * discussions and, drilled into from it, one thread with back navigation. The list stays mounted
 * under an open thread, so its scroll and selection stay; Back or Escape returns to it with the row
 * focused. A thread whose passage is in a document is opened at its passage: the document it is in
 * is shown and scrolled there. The list's header holds the title with the count of open
 * discussions, New discussion, the specification's menu (agent mode, Resolve all, Edit history),
 * Open discussion browser, the pin and, while the panel floats, Close. An open thread covers it with its own one-line bar
 * (`ThreadBar`): Back, the title, Resolve, Open chat (the browser takes the document area; Back returns to its expanded list) and its menu. `needsYou` is the caller's reading of what needs the
 * person; `shown` is whether the panel is on screen.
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
  const { specificationId, canComment } = useDiscussionScope();
  const { selectedId, selectedDraftId, threadOpen } = useDiscussionSelection();
  const anchors = useDiscussionAnchors();
  const unpostedDrafts = useUnpostedDrafts();
  const root = useRef<HTMLElement>(null);
  const listRows = useRef<HTMLDivElement>(null);
  const threadArea = useRef<HTMLDivElement>(null);
  const [place, setPlace] = useState<PlaceFilter>("all");
  const [menuOpen, setMenuOpen] = useState(false);
  const [resolvingAll, setResolvingAll] = useState(false);
  const editing = useSpecificationEditing(specificationId);
  const open = useDiscussionList(specificationId, "Open");
  const count = countLabel(openDiscussionCount(needsYou.items, open.items), needsYou.hasMore || open.hasMore);
  const after = useRef<"focusList" | "focusComposer" | null>(null);

  const unposted = unpostedDrafts.find((draft) => draft.id === selectedDraftId);
  const showsThread = threadOpen && (unposted !== undefined || selectedId !== null);
  const { onExpandedChange, floating, expanded, onClose } = placement;
  const pinned = placement.pinned && !placement.temporarilyFloating;
  // Ctrl+Shift+Enter expands the open thread over the document, and restores it (§7.3).
  const toggleExpanded = useCallback(() => {
    onExpandedChange(!placement.expanded);
  }, [onExpandedChange, placement.expanded]);
  useAppCommand("expand_thread", toggleExpanded, shown && specificationId !== null);

  // The thread slides in when the panel drills into it; focus follows the way it was opened.
  const shownThread = showsThread ? (unposted?.id ?? selectedId) : null;
  const previousThread = useRef<string | null>(null);
  useLayoutEffect(() => {
    if (shownThread !== null && previousThread.current === null && threadArea.current !== null) {
      enter(threadArea.current);
    }
    previousThread.current = shownThread;
    const next = after.current;
    after.current = null;
    if (next === "focusList") listRows.current?.querySelector<HTMLElement>('[role="listbox"]')?.focus();
    if (next === "focusComposer")
      threadArea.current?.querySelector<HTMLElement>(".composer textarea")?.focus();
  }, [shownThread]);

  const backToList = useCallback(() => {
    after.current = "focusList";
    discussions.showList();
  }, [discussions]);

  const threadControls: ThreadPanelControls = {
    expanded: placement.expanded,
    floating: placement.floating,
    onBack: backToList,
    onExpandedChange,
    onClose: placement.onClose,
  };

  const openEntry = (via: "keyboard" | "pointer", entry: string) => {
    if (via === "keyboard") after.current = "focusComposer";
    const draftId = draftIdOf(entry);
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
      if (showsThread) {
        event.preventDefault();
        backToList();
      } else if (floating && !expanded) {
        event.preventDefault();
        onClose();
      }
    },
    [backToList, showsThread, floating, expanded, onClose],
  );

  // WebKit can leave focus outside the panel after a mouse click expands it. Menus and dialogs
  // retain their own Escape handling; the frame forwards its key separately through ContentSurface.
  useEffect(() => {
    if (!shown || !placement.expanded || !showsThread) return;
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [shown, placement.expanded, showsThread, handleKeyDown]);

  const menuActions: MenuAction[] = [
    { kind: "header", label: "Agent for this specification" },
    ...agentModeActions(editing),
    ...autoAcceptActions(editing),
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
      onKeyDown={handleKeyDown}
    >
      <header className="discussions-panel-header" inert={showsThread}>
        <h2 className="discussions-panel-title">
          Discussions {count !== null && <span className="discussions-panel-count">{count}</span>}
        </h2>
        <IconButton
          variant="borderless"
          size="small"
          label="New discussion"
          disabled={specificationId === null || !canComment}
          icon={<Icon name="add" />}
          onClick={discussions.newDiscussion}
        />
        <IconButton
          variant="borderless"
          size="small"
          label={placement.expanded ? "Show discussions beside specification" : "Open discussion browser"}
          icon={<Icon name="openExternally" />}
          aria-pressed={placement.expanded}
          disabled={specificationId === null}
          onClick={toggleExpanded}
        />
        <MenuButton
          label="This specification"
          icon={<Icon name="more" />}
          actions={menuActions}
          open={menuOpen}
          onOpenChange={setMenuOpen}
          disabled={specificationId === null}
        />
        <IconButton
          variant="borderless"
          size="small"
          label={pinned ? "Unpin panel" : "Pin panel"}
          aria-pressed={pinned}
          disabled={placement.temporarilyFloating}
          icon={<Icon name="pin" filled={placement.pinned} />}
          onClick={() => {
            placement.onPinnedChange(!placement.pinned);
          }}
        />
        {placement.floating && (
          <IconButton
            variant="borderless"
            size="small"
            label="Close panel"
            shortcut="Esc"
            icon={<Icon name="close" />}
            onClick={placement.onClose}
          />
        )}
      </header>
      <div className="discussions-panel-body">
        <div
          className="discussions-panel-list"
          inert={showsThread}
          data-hidden-region={showsThread || undefined}
        >
          <DiscussionList
            needsYou={needsYou}
            open={open}
            shownPath={shownPath}
            place={place}
            onPlaceChange={setPlace}
            listRef={listRows}
            onOpen={openEntry}
          />
        </div>
        {showsThread && (
          <div ref={threadArea} className="discussions-panel-thread">
            {unposted !== undefined ? (
              <UnpostedDiscussion key={unposted.id} draft={unposted} panel={threadControls} />
            ) : (
              <DiscussionThread
                conversationId={selectedId}
                presentation="pane"
                panel={threadControls}
                shown={shown}
                scope={root}
                onOpenDocument={onOpenDocument}
              />
            )}
          </div>
        )}
      </div>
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
