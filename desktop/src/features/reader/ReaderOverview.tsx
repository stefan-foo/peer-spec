import { type WheelEvent, useLayoutEffect, useState } from "react";

/** One measured passage or placed suggestion, as fractions of the document's height. A suggestion
 * is drawn at its start; a discussion spans its passage. */
export interface OverviewMark {
  id: string;
  kind: "discussion" | "suggestion";
  /** The accessible name and tooltip. */
  label: string;
  start: number;
  end: number;
  /** A discussion waiting for the person (the core's group); drawn with a dot. */
  needsYou?: boolean;
  /** Reveals the passage or slot through the reader's existing reveal path. */
  onOpen: () => void;
}

/** Wheel deltas in lines or pages, as pixels. */
const lineHeight = 16;

/**
 * The Document view's overview track: a stationary, slim column between the text and the reader's
 * scroll bar (as the native overview is beside its scroller, not outside it) with
 * one mark per block discussion (a bar over its passage) and per placed suggestion (a diamond).
 * The track holds no position of its own; wheel input over it scrolls `scroller`, so it never
 * swallows normal scrolling, and only the marks take clicks.
 */
export function ReaderOverview({
  marks,
  scroller,
}: {
  marks: readonly OverviewMark[];
  scroller: () => HTMLElement | null;
}) {
  // The scroller keeps room for the track (`reader.css`); the track sits left of its scroll bar,
  // whose width (none for an overlay scroll bar) is read from the scroller itself.
  const [scrollBarWidth, setScrollBarWidth] = useState(0);
  useLayoutEffect(() => {
    const target = scroller();
    if (target === null) return;
    const measure = () => {
      setScrollBarWidth(target.offsetWidth - target.clientWidth);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(target);
    return () => {
      observer.disconnect();
    };
  }, [scroller]);
  const discussions = marks.filter((mark) => mark.kind === "discussion").length;
  const suggestions = marks.length - discussions;
  const wheel = (event: WheelEvent) => {
    const target = scroller();
    if (target === null) return;
    const unit = event.deltaMode === 1 ? lineHeight : event.deltaMode === 2 ? target.clientHeight : 1;
    target.scrollBy({ left: 0, top: event.deltaY * unit, behavior: "instant" });
  };
  return (
    <nav
      className="reader-overview"
      aria-label={`Document overview: ${String(discussions)} block discussions, ${String(suggestions)} suggested changes`}
      style={{ right: scrollBarWidth }}
      onWheel={wheel}
    >
      {marks.map((mark) => (
        <button
          key={`${mark.kind}:${mark.id}`}
          type="button"
          className={`reader-overview-mark reader-overview-${mark.kind}`}
          data-needs-you={mark.needsYou === true || undefined}
          aria-label={mark.label}
          title={mark.label}
          style={
            mark.kind === "discussion"
              ? {
                  top: `min(calc(100% - 8px), ${String(mark.start * 100)}%)`,
                  height: `${String((mark.end - mark.start) * 100)}%`,
                }
              : { top: `min(calc(100% - 8px), ${String(mark.start * 100)}%)` }
          }
          onClick={mark.onOpen}
        />
      ))}
    </nav>
  );
}
