import { type KeyboardEvent, useLayoutEffect, useRef } from "react";

import type { DiagramPlace, Draft, SubmitReceipt } from "../../generated/bindings";
import { Composer } from "../composer/Composer";
import { cancelsOnEscape } from "../composer/escapeCancel";
import type { CommentTargetKind, TargetRect } from "./commentTarget";

/** The composer's width before the frame's width limits it. */
const composerWidth = 420;
/** The gap between the target and the composer, and the least room kept at the frame's right edge. */
const composerGap = 8;

const targetLabels: Readonly<Record<CommentTargetKind, string>> = {
  word: "word",
  selection: "selection",
  element: "block",
  diagram: "diagram",
};

/** What the quote line calls a point or box pointed at on a diagram (SPEC-034 D8). */
function targetLabel(kind: CommentTargetKind, diagramPlace: DiagramPlace | null): string {
  if (diagramPlace === null) return targetLabels[kind];
  return "Point" in diagramPlace ? "point on diagram" : "area on diagram";
}

/** Where the composer goes: under its target, at the target's left edge, inside the frame's width. */
export function composerPlacement(rect: TargetRect): { left: number; top: number; width: number } {
  const width = Math.max(0, Math.min(composerWidth, rect.frameWidth - 2 * composerGap));
  const left = Math.max(0, Math.min(rect.left, rect.frameWidth - composerGap - width));
  return { left, top: rect.top + rect.height + composerGap, width };
}

/**
 * The floating composer of comment anywhere (SPEC-015 REQ-090.4): it opens under the word, element,
 * diagram or selection the person chose, in the mode they chose it in, with the quoted target
 * above the standard composer. The composer is the unposted inline discussion's (`beginInlineDraft`),
 * so writing saves it and sending makes it a discussion, which the Discussions panel then shows;
 * Escape cancels it (an empty one is forgotten). It lies in the content surface's scroll content
 * (`ContentDiscussions.overlay`), so it scrolls with its target.
 */
export function CommentComposer({
  draft,
  rect,
  kind,
  diagramPlace = null,
  quote,
  onCancel,
  onPosted,
}: {
  draft: Draft;
  rect: TargetRect;
  kind: CommentTargetKind;
  /** The point or box pointed at on a diagram, or `null` for the whole target. */
  diagramPlace?: DiagramPlace | null;
  /** The source the anchor captured, or `null` for a whole diagram. */
  quote: string | null;
  onCancel: () => void;
  /** The core recorded the first message: the discussion it became replaces the composer. */
  onPosted: (receipt: SubmitReceipt) => void;
}) {
  const root = useRef<HTMLDivElement>(null);
  const placement = composerPlacement(rect);

  // A target near the bottom of the view would leave the composer under it.
  useLayoutEffect(() => {
    root.current?.scrollIntoView({ block: "nearest", inline: "nearest", behavior: "instant" });
  }, []);

  const handleKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    if (cancelsOnEscape(event)) {
      event.preventDefault();
      onCancel();
    }
  };

  return (
    <div
      ref={root}
      className="comment-composer"
      role="dialog"
      aria-label="New discussion"
      data-draft-id={draft.id}
      style={{ left: placement.left, top: placement.top, width: placement.width }}
      onKeyDown={handleKeyDown}
    >
      <p className="comment-composer-quote">
        <span className="comment-composer-target">{targetLabel(kind, diagramPlace)}</span>
        {quote !== null && (
          <>
            <span aria-hidden="true">·</span>
            <span className="comment-composer-text">{quote}</span>
          </>
        )}
      </p>
      <Composer
        draft={draft}
        presentation="inline"
        placeholder={`Comment, or ask the agent about this ${targetLabels[kind]}…`}
        focusRequest={1}
        onPosted={onPosted}
      />
    </div>
  );
}
