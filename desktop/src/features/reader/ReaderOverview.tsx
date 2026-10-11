import { type PointerEvent, type WheelEvent, useLayoutEffect, useRef } from "react";

import { documentShare, scrollTopForThumbTop, thumbOf, type TrackMetrics } from "./overviewTrack";

/** One measured passage or placed suggestion, as fractions of the document's height. A suggestion
 * is drawn at its start; a discussion spans its passage. */
export interface OverviewMark {
  id: string;
  kind: "discussion" | "suggestion";
  /** The accessible name and tooltip. */
  label: string;
  start: number;
  end: number;
  /** A discussion waiting for the person (the core's group); drawn in the attention colour with a dot. */
  needsYou?: boolean;
  /** The discussion open in the panel; drawn stronger than the other open discussions. */
  current?: boolean;
  /** Reveals the passage or slot through the reader's existing reveal path. */
  onOpen: () => void;
}

/**
 * Another person reading the document in a shared session, drawn as a coloured edge at their
 * position. Nothing supplies readers until sessions are shared (REQ-093); the track draws none
 * until then.
 */
export interface OverviewReader {
  id: string;
  /** The accessible name, such as "Marko is reading here". */
  label: string;
  /** Where they are, as a fraction of the document's height. */
  position: number;
}

/** Wheel deltas in lines or pages, as pixels. */
const lineHeight = 16;

/** A drag of the visible part: the grabbed point's offset in it and the track's top, read once at the press. */
interface Drag {
  pointerId: number;
  grab: number;
  trackTop: number;
  pending: number | null;
}

/**
 * The Document view's overview track (REQ-097.5): a slim column at the scroller's end that replaces
 * its scroll bar (hidden in `reader.css`). It shows the visible part of the document as a part
 * that is dragged, or jumped by clicking the track; one mark per block discussion (a bar over its
 * passage, by state) and per placed suggestion (a diamond); and, once supplied, the other readers.
 *
 * Scrolling stays native: the scroller remains the accessible scroller and takes the wheel, the
 * keyboard (the frame forwards its keys) and assistive technology, so the visible part and the
 * track's background are pointer affordances only and are hidden from assistive technology. The
 * marks are buttons, listed under the track's label. Resolved discussions get no mark (the caller
 * leaves them out).
 *
 * The visible part never goes through React state: scrolling and dragging write its position as
 * custom properties on the track, once per animation frame. The scroll offset is the only state
 * and the surface already keeps it as the reading position (REQ-098.3).
 */
export function ReaderOverview({
  marks,
  readers = [],
  documentHeight,
  scroller,
}: {
  marks: readonly OverviewMark[];
  readers?: readonly OverviewReader[];
  /** The document's height in the scroll content, which the marks' fractions are of; `null` before it is measured. */
  documentHeight: number | null;
  scroller: () => HTMLElement | null;
}) {
  const trackRef = useRef<HTMLElement>(null);
  const metrics = useRef<TrackMetrics>({ track: 0, viewport: 0, content: 0 });
  const drag = useRef<Drag | null>(null);

  useLayoutEffect(() => {
    const target = scroller();
    const track = trackRef.current;
    if (target === null || track === null) return;
    let frame: number | null = null;
    const paint = () => {
      frame = null;
      const thumb = thumbOf(metrics.current, target.scrollTop);
      if (thumb === null) {
        delete track.dataset.scrollable;
        return;
      }
      track.dataset.scrollable = "";
      track.style.setProperty("--thumb-top", `${String(thumb.top)}px`);
      track.style.setProperty("--thumb-height", `${String(thumb.height)}px`);
    };
    const schedule = () => {
      frame ??= requestAnimationFrame(paint);
    };
    const measure = () => {
      metrics.current = {
        track: track.clientHeight,
        viewport: target.clientHeight,
        content: target.scrollHeight,
      };
      track.style.setProperty(
        "--document-share",
        String(documentHeight === null ? 1 : documentShare(documentHeight, metrics.current.content)),
      );
      schedule();
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(target);
    observer.observe(track);
    if (target.firstElementChild !== null) observer.observe(target.firstElementChild);
    target.addEventListener("scroll", schedule, { passive: true });
    return () => {
      observer.disconnect();
      target.removeEventListener("scroll", schedule);
      if (frame !== null) cancelAnimationFrame(frame);
    };
  }, [scroller, documentHeight]);

  const scrollToPointer = (clientY: number) => {
    const target = scroller();
    const current = drag.current;
    if (target === null || current === null) return;
    target.scrollTo({
      top: scrollTopForThumbTop(metrics.current, clientY - current.trackTop - current.grab),
      behavior: "instant",
    });
  };
  const pressed = (event: PointerEvent<HTMLElement>) => {
    const target = scroller();
    const track = trackRef.current;
    if (event.button !== 0 || target === null || track === null) return;
    if (event.target instanceof Element && event.target.closest("button") !== null) return;
    const thumb = thumbOf(metrics.current, target.scrollTop);
    if (thumb === null) return;
    const trackTop = track.getBoundingClientRect().top;
    const y = event.clientY - trackTop;
    // On the visible part the drag keeps the grabbed point; elsewhere the part jumps to centre there.
    const onThumb = y >= thumb.top && y <= thumb.top + thumb.height;
    drag.current = {
      pointerId: event.pointerId,
      grab: onThumb ? y - thumb.top : thumb.height / 2,
      trackTop,
      pending: null,
    };
    track.setPointerCapture(event.pointerId);
    track.dataset.dragging = "";
    scrollToPointer(event.clientY);
    event.preventDefault();
  };
  const moved = (event: PointerEvent<HTMLElement>) => {
    const current = drag.current;
    if (current?.pointerId !== event.pointerId) return;
    const clientY = event.clientY;
    if (current.pending !== null) cancelAnimationFrame(current.pending);
    current.pending = requestAnimationFrame(() => {
      current.pending = null;
      scrollToPointer(clientY);
    });
  };
  const released = (event: PointerEvent<HTMLElement>) => {
    const current = drag.current;
    if (current?.pointerId !== event.pointerId) return;
    if (current.pending !== null) {
      cancelAnimationFrame(current.pending);
      scrollToPointer(event.clientY);
    }
    drag.current = null;
    if (trackRef.current !== null) delete trackRef.current.dataset.dragging;
  };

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
      ref={trackRef}
      className="reader-overview"
      aria-label={`Document overview: ${String(discussions)} block discussions, ${String(suggestions)} suggested changes`}
      onWheel={wheel}
      onPointerDown={pressed}
      onPointerMove={moved}
      onPointerUp={released}
      onPointerCancel={released}
    >
      <div className="reader-overview-visible" aria-hidden="true" />
      <div className="reader-overview-marks">
        {readers.map((reader) => (
          <div
            key={reader.id}
            className="reader-overview-reader"
            role="img"
            aria-label={reader.label}
            title={reader.label}
            style={{ top: `min(calc(100% - 14px), ${String(reader.position * 100)}%)` }}
          />
        ))}
        {marks.map((mark) => (
          <button
            key={`${mark.kind}:${mark.id}`}
            type="button"
            className={`reader-overview-mark reader-overview-${mark.kind}`}
            data-needs-you={mark.needsYou === true || undefined}
            data-current={mark.current === true || undefined}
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
      </div>
    </nav>
  );
}
