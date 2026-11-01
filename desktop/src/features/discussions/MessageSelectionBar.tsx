import { type ReactElement, useRef } from "react";

import { Tooltip } from "../../components";
import type { Draft } from "../../generated/bindings";
import { ExcerptReplyBox } from "../composer/ExcerptReplyBox";
import { useComposerSession, useComposerSnapshot } from "../composer/ComposerSessions";
import type { TargetRect } from "../reader/commentTarget";
import type { MessageSelection } from "../reader/messageSelection";
import { selectionBarPosition } from "../reader/SelectionCommentBar";
import "./sideChat.css";
import { type SelectionOffer, type SelectionOffers, selectionOffers } from "./messageSelectionModel";

/** The excerpt a person is writing a reply to: the message it came from and where it was selected. */
export interface ReplyTarget {
  messageId: string;
  excerpt: string;
  rect: TargetRect;
}

/** The bar's width, so it stays inside the thread at the selection's right edge (REQ-249.5). */
const barWidth = 196;

function OfferButton({
  label,
  offer,
  onChoose,
}: {
  label: string;
  offer: SelectionOffer;
  onChoose: () => void;
}): ReactElement {
  return (
    <Tooltip label={offer.enabled ? label : offer.reason}>
      {({ ref, describedBy }) => (
        <button
          ref={ref}
          type="button"
          className="selection-comment-choice"
          aria-describedby={describedBy}
          aria-disabled={!offer.enabled || undefined}
          onMouseDown={(event) => {
            // The frame keeps its selection while the bar is used.
            event.preventDefault();
          }}
          onClick={() => {
            if (offer.enabled) onChoose();
          }}
        >
          {label}
        </button>
      )}
    </Tooltip>
  );
}

/**
 * The small bar over a selection in one posted message (SPEC-033 REQ-249): **Reply** and **Start a side
 * chat**, or Reply alone where `offers` has no side chat. A disabled action keeps its place and says why
 * in its tooltip. It is placed like the document's selection bar and is reachable from the keyboard:
 * Tab from the transcript, then Enter or Space. Choosing an action never starts an agent.
 */
export function MessageSelectionBar({
  rect,
  offers,
  onReply,
  onStartSideChat,
}: {
  rect: TargetRect;
  offers: SelectionOffers;
  onReply: () => void;
  onStartSideChat: () => void;
}): ReactElement {
  return (
    <div
      className="selection-comment-bar"
      role="toolbar"
      aria-label="Reply to the selection"
      style={selectionBarPosition(rect, barWidth)}
    >
      <OfferButton label="Reply" offer={offers.reply} onChoose={onReply} />
      {offers.sideChat !== null && (
        <OfferButton label="Start a side chat" offer={offers.sideChat} onChoose={onStartSideChat} />
      )}
    </div>
  );
}

/**
 * What a thread lays over its transcript for selections in messages: the bar over the current
 * selection, and, once Reply was chosen, the reply box next to the excerpt. The box adds a chip to the
 * composer of `draft` (the thread's reply draft) when confirmed. The target is kept by the thread, so
 * the box survives the selection ending while the person writes.
 */
export function MessageSelectionOverlay({
  draft,
  selection,
  replying,
  canWrite,
  inSideChat,
  canStartSideChat,
  onReply,
  onCloseReply,
  onStartSideChat,
}: {
  draft: Draft;
  selection: MessageSelection | null;
  replying: ReplyTarget | null;
  /** The reader may write in the discussion; without it nothing is offered (REQ-249.4). */
  canWrite: boolean;
  inSideChat: boolean;
  canStartSideChat: boolean;
  onReply: (target: ReplyTarget) => void;
  onCloseReply: () => void;
  onStartSideChat: (messageId: string, excerpt: string) => void;
}): ReactElement | null {
  const session = useComposerSession(draft);
  const snapshot = useComposerSnapshot(session);
  const anchor = useRef<HTMLDivElement>(null);
  if (replying !== null) {
    const { rect } = replying;
    return (
      <>
        <div
          ref={anchor}
          className="message-reply-anchor"
          aria-hidden="true"
          style={{ left: rect.left, top: rect.top, width: rect.width, height: rect.height }}
        />
        <ExcerptReplyBox
          excerpt={replying.excerpt}
          anchor={anchor}
          onConfirm={(note) => {
            void session.addExcerptReply(replying.messageId, replying.excerpt, note);
            onCloseReply();
          }}
          onCancel={onCloseReply}
        />
      </>
    );
  }
  if (selection?.rect == null) return null;
  const offers = selectionOffers({
    canWrite,
    canStartSideChat,
    inSideChat,
    tooLong: selection.tooLong,
    chips: snapshot.draft.excerpt_replies.length,
  });
  if (offers === null) return null;
  const { messageId, excerpt, rect } = selection;
  return (
    <MessageSelectionBar
      rect={rect}
      offers={offers}
      onReply={() => {
        if (excerpt !== null) onReply({ messageId, excerpt, rect });
      }}
      onStartSideChat={() => {
        if (excerpt !== null) onStartSideChat(messageId, excerpt);
      }}
    />
  );
}
