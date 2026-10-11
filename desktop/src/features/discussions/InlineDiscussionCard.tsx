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
import { useReaderControls } from "../reader/ReaderControls";
import { useQueuePositions } from "../editing/QueueBadge";
import { type BlockTab, BlockDiscussionTabs } from "./BlockDiscussionTabs";
import { useDiscussions } from "./DiscussionsContext";
import { DiscussionThread, type InlineThreadChrome } from "./DiscussionThread";

/** How far an arrow key moves the card's right edge. */
const keyboardResizeStep = 20;

/** Further than any card can resize, so that `resizedCardWidth` stops it at its limit. */
const farResize = 100_000;

/** Device pixels, so the card's text stays sharp when its block lies at a fraction of a pixel. */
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
 * block its discussion is on, at the block's left edge, and stays locked to the block while the
 * document scrolls. It lies in the content surface's scroll container beside the frame, at the
 * block's document coordinates, so the compositor scrolls it with the text and no script runs while
 * scrolling (`hostScrolling.ts`); the reader clips it instead of clamping it. The renderer reports the
 * block's rectangle when the layout changes, and the card moves its own element from
 * `host.placement` without rendering. Several discussions on the block show as tabs. The card's width
 * is the person's to change by the edge handle (arrow keys too) and is kept for the window. Escape or
 * the close button closes it and returns focus to the block's marker.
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
  const { setPointerMode } = useReaderControls();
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
    const frame = cardFrame(placement, preferredWidth.current);
    element.style.width = `${String(frame.width)}px`;
    element.style.transform = `translate(${String(snapped(frame.left))}px, ${String(snapped(frame.top))}px)`;
    element.style.visibility = frame.placed ? "visible" : "hidden";
    resizeHandle.current?.setAttribute("aria-valuenow", String(Math.round(frame.width)));
    resizeHandle.current?.setAttribute("aria-valuemax", String(Math.round(maximumCardWidth(placement))));
    if (frame.placed && focusWhenShown.current) {
      focusWhenShown.current = false;
      element.focus({ preventScroll: true });
    }
  }, []);

  // Follows the block when the layout moves it: every report moves the element directly, with no
  // render in between.
  useLayoutEffect(() => {
    place(host.placement.latest);
    return host.placement.subscribe((placement) => {
      place(placement);
      const ids = placement?.markerIds;
      if (ids !== undefined) setBlockIds((shown) => (sameIds(shown, ids) ? shown : ids));
    });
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
        onNew={
          discussions.canComment
            ? () => {
                // Another discussion here: point at the word, element or selection it is about
                // (Enter takes this block).
                setPointerMode("comment");
              }
            : null
        }
      />
    );

  const resizeBy = (delta: number) => {
    const placement = host.placement.latest;
    const element = root.current;
    if (placement === null || element === null) return;
    preferredWidth.current = resizedCardWidth(placement, element.getBoundingClientRect().width, delta);
    place(placement);
  };
  // A drag with the primary button resizes; the width is kept for the window only once it moved.
  // The default is prevented so that the drag does not select text.
  const drag = useRef<{ x: number; moved: boolean } | null>(null);
  const handlePointerDown = (event: PointerEvent<HTMLElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = { x: event.clientX, moved: false };
  };
  const handlePointerMove = (event: PointerEvent<HTMLElement>) => {
    const current = drag.current;
    if (current === null || event.clientX === current.x) return;
    resizeBy(event.clientX - current.x);
    drag.current = { x: event.clientX, moved: true };
  };
  const endDrag = () => {
    const moved = drag.current?.moved === true;
    drag.current = null;
    if (moved && preferredWidth.current !== null) setInlineCardWidth(preferredWidth.current);
  };
  // Arrow keys step (Shift: five steps); Home and End go to the narrowest and the widest card.
  const handleResizeKey = (event: KeyboardEvent<HTMLElement>) => {
    const step = event.shiftKey ? keyboardResizeStep * 5 : keyboardResizeStep;
    const delta =
      event.key === "ArrowLeft"
        ? -step
        : event.key === "ArrowRight"
          ? step
          : event.key === "Home"
            ? -farResize
            : event.key === "End"
              ? farResize
              : null;
    if (delta === null) return;
    event.preventDefault();
    resizeBy(delta);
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
            shown={discussions.view === "document"}
            scope={root}
            onOpenDocument={onOpenDocument}
            inline={{
              onClose: close,
              onOpenInDiscussions: () => {
                openDiscussion(subject.conversationId);
              },
              tabs: tabStrip,
              onReady: reveal,
            }}
          />
        ) : (
          <InlineDraftThread
            key={subject.draft.id}
            draft={subject.draft}
            chrome={{ onClose: close, onOpenInDiscussions: close, tabs: tabStrip, onReady: reveal }}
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
