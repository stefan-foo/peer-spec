import {
  type KeyboardEvent,
  type PointerEvent,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { Icon, IconButton } from "../../components";
import type { Draft } from "../../generated/bindings";
import { Composer } from "../composer/Composer";
import {
  type BlockPlacement,
  cardFrame,
  defaultCardWidth,
  maximumCardWidth,
  minimumCardWidth,
  resizedCardWidth,
  useBlockCardHost,
} from "../reader/blockPlacement";
import { useQueuePositions } from "../editing/QueueBadge";
import { type BlockTab, BlockDiscussionTabs } from "./BlockDiscussionTabs";
import { useDiscussions } from "./DiscussionsContext";
import { DiscussionThread, type InlineThreadChrome } from "./DiscussionThread";

/** How far an arrow key moves the card's right edge. */
const keyboardResizeStep = 20;

/** Device pixels, so the card's text stays sharp while its block scrolls by fractions of a pixel. */
function snapped(value: number): number {
  const scale = window.devicePixelRatio;
  return Math.round(value * scale) / scale;
}

function sameIds(a: readonly string[], b: readonly string[]): boolean {
  return a.length === b.length && a.every((id, index) => id === b[index]);
}

/** What a card shows: a posted discussion's thread, or the composer of an unposted inline discussion. */
export type CardSubject = { kind: "conversation"; conversationId: string } | { kind: "draft"; draft: Draft };

/**
 * The inline discussion card (`conversations-review.md` §4): a floating card that hangs under the
 * block its discussion is on, at the block's left edge, and moves with the block while the document
 * scrolls. It is clipped by the reader (the layer around it), not clamped into it, and hidden while
 * none of it is inside. The renderer reports the block's rectangle once per frame; the card moves
 * its own element from `host.placement`, so scrolling renders nothing. Several discussions on the
 * block show as tabs. The card's width is the person's to change by the edge handle (arrow keys
 * too) and is kept for the window. Escape or the close button closes it and returns focus to the
 * block's marker.
 */
export function InlineDiscussionCard({
  subject,
  path,
  onOpenDocument,
}: {
  /** The discussion whose thread the card shows, or the unposted one whose composer it shows. */
  subject: CardSubject;
  /** The document the card hangs in. */
  path: string;
  onOpenDocument: (specificationId: string, path: string) => void;
}) {
  const host = useBlockCardHost();
  const discussions = useDiscussions();
  const { anchors, openInline, closeInline, closeInlineDraft, openDiscussion, setInlineCardWidth } =
    discussions;
  const queuePositions = useQueuePositions(discussions.specificationId);
  const subjectId = subject.kind === "conversation" ? subject.conversationId : subject.draft.id;
  const root = useRef<HTMLDivElement>(null);
  const preferredWidth = useRef(discussions.inlineCardWidth);
  const resizeHandle = useRef<HTMLDivElement>(null);
  const [blockIds, setBlockIds] = useState<readonly string[]>([subjectId]);
  // An element that is not visible cannot take focus, so a card that wants it waits for `place` to
  // show it (the renderer's first block report).
  const draftCard = subject.kind === "draft";
  const focusWhenShown = useRef(!draftCard);

  const place = useCallback((placement: BlockPlacement | null) => {
    const element = root.current;
    if (element === null) return;
    if (placement === null) {
      element.style.visibility = "hidden";
      return;
    }
    const frame = cardFrame(placement, preferredWidth.current, element.offsetHeight);
    element.style.width = `${String(frame.width)}px`;
    element.style.transform = `translate(${String(snapped(frame.left))}px, ${String(snapped(frame.top))}px)`;
    element.style.visibility = frame.visible ? "visible" : "hidden";
    resizeHandle.current?.setAttribute("aria-valuenow", String(Math.round(frame.width)));
    resizeHandle.current?.setAttribute("aria-valuemax", String(Math.round(maximumCardWidth(placement))));
    if (frame.visible && focusWhenShown.current) {
      focusWhenShown.current = false;
      element.focus({ preventScroll: true });
    }
  }, []);

  // Follows the block: every report moves the element directly, with no render in between.
  useLayoutEffect(() => {
    place(host.placement.latest);
    return host.placement.subscribe((placement) => {
      place(placement);
      const ids = placement?.markerIds;
      if (ids !== undefined) setBlockIds((shown) => (sameIds(shown, ids) ? shown : ids));
    });
  }, [host, place]);

  // The card's own height decides whether it is still inside the frame.
  useEffect(() => {
    const element = root.current;
    if (element === null) return;
    const observer = new ResizeObserver(() => {
      place(host.placement.latest);
    });
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [host, place]);

  // The card takes focus when it opens, so Escape reaches it; a card with a new composer leaves the
  // focus to the composer's text.
  useEffect(() => {
    if (draftCard) return;
    focusWhenShown.current = true;
    place(host.placement.latest);
  }, [draftCard, host, place]);

  const close = useCallback(() => {
    host.focusMarker();
    if (draftCard) closeInlineDraft();
    else closeInline();
  }, [host, draftCard, closeInline, closeInlineDraft]);

  const handleKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    const inDialog = event.target instanceof Element && event.target.closest("dialog") !== null;
    if (event.key === "Escape" && !event.defaultPrevented && !inDialog) {
      event.preventDefault();
      close();
    }
  };

  // Brings a card that reaches below the frame into view, once, when its thread has settled.
  const revealed = useRef(false);
  const reveal = useCallback(() => {
    const element = root.current;
    if (revealed.current || element === null) return;
    revealed.current = true;
    host.reveal(element.offsetHeight);
  }, [host]);

  const tabs = useMemo<BlockTab[]>(
    () =>
      blockIds.flatMap((id) => {
        const summary = anchors.summaries.get(id);
        return summary === undefined
          ? []
          : [
              {
                id,
                title: summary.title,
                unread: summary.is_unread,
                queuePosition: queuePositions.get(id) ?? null,
              },
            ];
      }),
    [blockIds, anchors.summaries, queuePositions],
  );

  const tabStrip =
    tabs.length === 0 ? null : (
      <BlockDiscussionTabs
        tabs={tabs}
        selectedId={subjectId}
        onSelect={(id) => {
          openInline(id, path);
        }}
        onNew={host.startOnFocusedBlock}
      />
    );

  const resizeBy = (delta: number) => {
    const placement = host.placement.latest;
    const element = root.current;
    if (placement === null || element === null) return;
    preferredWidth.current = resizedCardWidth(placement, element.getBoundingClientRect().width, delta);
    place(placement);
  };
  const dragStart = useRef<number | null>(null);
  const handlePointerDown = (event: PointerEvent<HTMLElement>) => {
    event.currentTarget.setPointerCapture(event.pointerId);
    dragStart.current = event.clientX;
  };
  const handlePointerMove = (event: PointerEvent<HTMLElement>) => {
    if (dragStart.current === null) return;
    resizeBy(event.clientX - dragStart.current);
    dragStart.current = event.clientX;
  };
  const endDrag = () => {
    dragStart.current = null;
    if (preferredWidth.current !== null) setInlineCardWidth(preferredWidth.current);
  };
  const handleResizeKey = (event: KeyboardEvent<HTMLElement>) => {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    resizeBy(event.key === "ArrowLeft" ? -keyboardResizeStep : keyboardResizeStep);
    if (preferredWidth.current !== null) setInlineCardWidth(preferredWidth.current);
  };

  return (
    <div
      ref={root}
      className="inline-card"
      role="dialog"
      aria-label="Inline discussion"
      tabIndex={-1}
      onKeyDown={handleKeyDown}
    >
      <div className="inline-card-surface">
        {subject.kind === "conversation" ? (
          <DiscussionThread
            key={subject.conversationId}
            conversationId={subject.conversationId}
            presentation="inline"
            shown
            scope={root}
            onOpenDocument={onOpenDocument}
            inline={{
              onClose: close,
              onShowInPane: () => {
                openDiscussion(subject.conversationId, "Inline");
              },
              tabs: tabStrip,
              onReady: reveal,
            }}
          />
        ) : (
          <InlineDraftThread
            key={subject.draft.id}
            draft={subject.draft}
            chrome={{ onClose: close, onShowInPane: close, tabs: tabStrip, onReady: reveal }}
          />
        )}
      </div>
      <div
        ref={resizeHandle}
        className="inline-card-resize"
        role="separator"
        aria-orientation="vertical"
        aria-label="Discussion width"
        aria-valuemin={minimumCardWidth}
        aria-valuenow={defaultCardWidth}
        tabIndex={0}
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={endDrag}
        onPointerCancel={endDrag}
        onKeyDown={handleResizeKey}
      />
    </div>
  );
}

/**
 * The card of an unposted inline discussion: a header with Close, the other discussions of the
 * block as tabs, and the composer. The first message the core records makes it a discussion, and
 * the card then shows that discussion's thread (`adoptPosted`).
 */
function InlineDraftThread({ draft, chrome }: { draft: Draft; chrome: InlineThreadChrome }) {
  const { onReady } = chrome;
  useEffect(() => {
    onReady();
  }, [onReady]);
  return (
    <div className="discussion-thread" data-presentation="inline">
      <header className="discussion-card-header">
        <IconButton
          variant="borderless"
          size="small"
          label="Close new discussion"
          shortcut="Esc"
          icon={<Icon name="close" size={12} />}
          onClick={chrome.onClose}
        />
        <span className="discussion-card-heading">New discussion</span>
      </header>
      {chrome.tabs}
      <Composer draft={draft} presentation="inline" focusRequest={1} />
    </div>
  );
}
