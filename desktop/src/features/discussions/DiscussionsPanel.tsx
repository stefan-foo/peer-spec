import { type KeyboardEvent, useCallback, useLayoutEffect, useRef, useState } from "react";

import { runAppCommand } from "../../app/appCommands";
import { Button, Icon, IconButton, type MenuAction, MenuButton } from "../../components";
import type { EditingMode } from "../../generated/bindings";
import { modeChoices } from "../editing/editingModel";
import { useSpecificationEditing } from "../editing/useEditing";
import { tokenMilliseconds } from "../../app/panelMotion";
import { DiscussionList } from "./DiscussionList";
import {
  useDiscussionActions,
  useDiscussionAnchors,
  useDiscussionScope,
  useDiscussionSelection,
  useUnpostedDrafts,
} from "./DiscussionsContext";
import { attachmentOf } from "./discussionModel";
import type { PlaceFilter } from "./discussionsViewModel";
import { DiscussionThread } from "./DiscussionThread";
import { ResolveAllDialog } from "./ResolveAllDialog";
import { UnpostedDiscussion } from "./UnpostedDiscussion";
import type { DiscussionList as LoadedList } from "./useDiscussionList";

import "./discussions.css";

/** How the panel sits in the window, which its header controls change. */
export interface PanelPlacement {
  /** The saved choice: the panel is pinned beside the document. */
  pinned: boolean;
  /** The panel floats over the document now (unpinned, or only because the window is narrow). */
  floating: boolean;
  /** The panel floats only because the window is too narrow: pinning is not possible now. */
  temporarilyFloating: boolean;
  /** The open thread takes the document area. */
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
 * is shown and scrolled there. The header holds the specification's menu (agent mode, Resolve all,
 * Edit history), Expand (the open thread takes the document area; Escape or the same control
 * restores it), the pin and, while the panel floats, Close. `needsYou` is the caller's reading of
 * what needs the person; `shown` is whether the panel is on screen.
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
  const [menuOpen, setMenuOpen] = useState(false);
  const [resolvingAll, setResolvingAll] = useState(false);
  const editing = useSpecificationEditing(specificationId);
  const after = useRef<"focusList" | "focusComposer" | null>(null);

  const unposted = unpostedDrafts.find((draft) => draft.id === selectedDraftId);
  const showsThread = threadOpen && (unposted !== undefined || selectedId !== null);
  const { onExpandedChange } = placement;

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
    onExpandedChange(false);
    discussions.showList();
  }, [discussions, onExpandedChange]);

  const open = (via: "keyboard" | "pointer") => {
    if (via === "keyboard") after.current = "focusComposer";
    if (selectedDraftId !== null) {
      discussions.openDraft(selectedDraftId);
      return;
    }
    if (selectedId === null) return;
    const anchor = anchors.anchors.get(selectedId);
    if (anchor !== undefined && attachmentOf(anchor).kind === "attached")
      discussions.selectAtPassage(selectedId);
    else discussions.openDiscussion(selectedId);
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    if (event.defaultPrevented || event.key !== "Escape") return;
    if (event.target instanceof Element && event.target.closest("dialog") !== null) return;
    event.preventDefault();
    if (placement.expanded) onExpandedChange(false);
    else if (showsThread) backToList();
    else if (placement.floating) placement.onClose();
  };

  const activity = editing.activity;
  const selectMode = (mode: EditingMode) => {
    if (activity === null || mode === activity.selected_mode) return;
    void editing.actions?.selectMode(mode);
  };
  const menuActions: MenuAction[] = [
    ...modeChoices.map((choice) => ({
      id: choice.value,
      label: choice.label,
      checked: activity?.selected_mode === choice.value,
      disabled: activity === null || editing.busy,
      detail:
        activity?.selected_mode !== choice.value
          ? undefined
          : activity.mode_change_pending
            ? "After current work"
            : activity.uses_app_default
              ? "App default"
              : undefined,
      onSelect: () => {
        selectMode(choice.value);
      },
    })),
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
      data-thread={showsThread || undefined}
      onKeyDown={handleKeyDown}
    >
      <header className="discussions-panel-header">
        {showsThread ? (
          <>
            <span className="discussions-panel-back">
              <IconButton
                variant="borderless"
                size="small"
                label="Back to list"
                shortcut="Esc"
                icon={<Icon name="disclosure" />}
                onClick={backToList}
              />
            </span>
            <span className="discussions-panel-title" />
            <Button
              size="small"
              variant="borderless"
              aria-pressed={placement.expanded}
              onClick={() => {
                onExpandedChange(!placement.expanded);
              }}
            >
              {placement.expanded ? "Restore" : "Expand"}
            </Button>
          </>
        ) : (
          <>
            <h2 className="discussions-panel-title">Discussions</h2>
            <MenuButton
              label="This specification"
              icon={<Icon name="more" />}
              actions={menuActions}
              open={menuOpen}
              onOpenChange={setMenuOpen}
              disabled={specificationId === null}
            />
          </>
        )}
        <IconButton
          variant="borderless"
          size="small"
          label={placement.pinned && !placement.temporarilyFloating ? "Unpin panel" : "Pin panel"}
          aria-pressed={placement.pinned && !placement.temporarilyFloating}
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
            shownPath={shownPath}
            place={place}
            onPlaceChange={setPlace}
            listRef={listRows}
            onOpen={open}
          />
        </div>
        {showsThread && (
          <div ref={threadArea} className="discussions-panel-thread">
            {unposted !== undefined ? (
              <UnpostedDiscussion key={unposted.id} draft={unposted} />
            ) : (
              <DiscussionThread
                conversationId={selectedId}
                presentation="pane"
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
