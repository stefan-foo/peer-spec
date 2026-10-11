import { type KeyboardEvent, type RefObject, useLayoutEffect, useRef, useState } from "react";

import { Button, SplitView } from "../../components";
import { DiscussionList } from "./DiscussionList";
import { useDiscussions } from "./DiscussionsContext";
import { attachmentOf } from "./discussionModel";
import { discussionsLayout } from "./discussionsViewModel";
import { DiscussionThread } from "./DiscussionThread";
import { UnpostedDiscussion } from "./UnpostedDiscussion";
import type { DiscussionList as LoadedList } from "./useDiscussionList";

import "./discussions.css";

/** The narrowest the list column can be resized to. */
const listMinimum = 260;
/** The widest the list column can be resized to. */
const listMaximum = 480;
/** The narrowest the thread column can be. */
const threadMinimum = 360;

/** The element's width, kept current while it is resized; measured before the first paint. */
function useElementWidth(element: RefObject<HTMLElement | null>): number | null {
  const [width, setWidth] = useState<number | null>(null);
  useLayoutEffect(() => {
    const target = element.current;
    if (target === null) return;
    const measure = () => {
      setWidth(target.getBoundingClientRect().width);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(target);
    return () => {
      observer.disconnect();
    };
  }, [element]);
  return width;
}

/** The composer input of the thread column, which Enter in the list moves to. */
function focusComposer(column: HTMLElement | null): void {
  column?.querySelector<HTMLElement>(".composer textarea")?.focus();
}

/**
 * The Discussions view of a specification (desktop/DESIGN.md, improvement 67): it replaces the
 * reader in the content area and shows the one list of every discussion of the specification
 * beside one thread. The sidebar never gives way to it: below 760 px of content it is one column,
 * the list, and opening a row shows its thread with a Back control. Alt+Enter shows the selected
 * block discussion in Document (its card open at the block); Escape in the thread returns to the
 * list. It stays mounted while Document is shown (`shown` false), so the selection, the list's
 * scroll and the transcripts keep their state. An agent's reply streams into the thread in place;
 * nothing here switches views or moves the focus because of it. `onOpenDocument` selects a document
 * a message links to.
 */
export function DiscussionsView({
  needsYou,
  shown,
  onOpenDocument,
}: {
  /** The reading of the core's `NeedsAttention` filter, which the Discussions tab counts too. */
  needsYou: LoadedList;
  shown: boolean;
  onOpenDocument: (specificationId: string, path: string) => void;
}) {
  const discussions = useDiscussions();
  const { selectedId, selectedDraftId, drafts, anchors } = discussions;
  const root = useRef<HTMLElement>(null);
  const listColumn = useRef<HTMLDivElement>(null);
  const threadColumn = useRef<HTMLDivElement>(null);
  const width = useElementWidth(root);
  const layout = discussionsLayout(width ?? Number.POSITIVE_INFINITY);
  // Which column the one-column layout shows.
  const [column, setColumn] = useState<"list" | "thread">("list");
  const single = layout.kind === "single";

  // An unposted discussion (a composer without a message yet) takes the thread's place.
  const unposted = drafts.drafts.find(
    (draft) => draft.id === selectedDraftId && draft.conversation_id === null,
  );

  const showList = () => {
    setColumn("list");
    // After the list column is shown again.
    window.setTimeout(() => {
      listColumn.current?.querySelector<HTMLElement>('[role="listbox"]')?.focus();
    }, 0);
  };
  const open = (via: "keyboard" | "pointer") => {
    if (single) setColumn("thread");
    if (via === "keyboard") {
      window.setTimeout(() => {
        focusComposer(threadColumn.current);
      }, 0);
    }
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    if (event.defaultPrevented) return;
    const inDialog = event.target instanceof Element && event.target.closest("dialog") !== null;
    if (inDialog) return;
    if (event.key === "Enter" && event.altKey) {
      if (selectedId !== null) {
        const anchor = anchors.anchors.get(selectedId);
        if (anchor === undefined || attachmentOf(anchor).kind !== "attached") return;
        event.preventDefault();
        discussions.showInDocument(selectedId);
      } else if (unposted !== undefined && unposted.scope === "Inline") {
        event.preventDefault();
        discussions.showDraftInDocument(unposted.id);
      }
      return;
    }
    const inThread = event.target instanceof Node && threadColumn.current?.contains(event.target) === true;
    if (event.key === "Escape" && inThread) {
      event.preventDefault();
      showList();
    }
  };

  const threadShown = shown && (!single || column === "thread");
  const thread = (
    <div ref={threadColumn} className="discussions-view-thread">
      {single && (
        <div className="discussions-view-back">
          <Button size="small" variant="borderless" onClick={showList}>
            Back to list
          </Button>
        </div>
      )}
      {unposted !== undefined ? (
        <UnpostedDiscussion key={unposted.id} draft={unposted} />
      ) : selectedId !== null ? (
        <DiscussionThread
          conversationId={selectedId}
          presentation="pane"
          shown={threadShown}
          scope={root}
          onOpenDocument={onOpenDocument}
        />
      ) : (
        <p className="empty-state discussions-view-empty">
          No discussions yet. Start one above the list, or select a passage in the document.
        </p>
      )}
    </div>
  );
  const list = (
    <div ref={listColumn} className="discussions-view-list">
      <DiscussionList needsYou={needsYou} shown={shown} onOpen={open} />
    </div>
  );

  return (
    <section
      ref={root}
      className="discussions-view"
      aria-label="Discussions"
      data-layout={layout.kind}
      onKeyDown={handleKeyDown}
    >
      {layout.kind === "split" ? (
        <SplitView
          orientation="horizontal"
          panes={[
            {
              id: "discussion-list",
              label: "Discussion list",
              defaultSize: layout.listWidth,
              minSize: listMinimum,
              maxSize: listMaximum,
              content: list,
            },
            { id: "discussion-thread", label: "Discussion", minSize: threadMinimum, content: thread },
          ]}
        />
      ) : column === "list" ? (
        list
      ) : (
        thread
      )}
    </section>
  );
}
