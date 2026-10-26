import { type ReactElement, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import type { DesignMessage, DesignReviewScreen, DesignView } from "../../generated/bindings";
import { type DesignFrameCommand, checkDesignMessage, postToDesignFrame } from "../../ipc/design";
import { describeFailure } from "../../ipc/host";
import { markDesignFrame } from "../reader/contentFrame";
import { useDesignSizeFor } from "./DesignMode";
import { maximumPlaces } from "./designSelection";
import { type DesignLayout, type DesignSize, type Room, layoutIn } from "./designSizes";
import { type PlaceMark, type PlaceReports, PlaceOverlay } from "./PlaceOverlay";
import { type ReviewSide, useReviewView } from "./useReviewView";

import "./design.css";
import "./RenderedReview.css";

/** The narrowest width Fit width lays a reviewed design out at: a pane's own width would show every design's phone layout. */
const fitMinimumWidth = 960;
/** The tallest a change card's rendered display grows, as its source lines do. */
const compactHeight = 240;
/** The space between the before and after panes, in CSS pixels. */
const paneGap = 12;
/** The height of a pane's Before or After label with its space, in CSS pixels. */
const labelHeight = 20;

type Frames = { current: Record<ReviewSide, HTMLIFrameElement | null> };

/**
 * The size a reviewed design is shown at (REQ-186.1): the one chosen here, else the size the
 * design opens at in the reader (chosen for it while the app runs, declared by its viewport meta,
 * last used in its specification, else Fit width). `declare` records the declared width once a
 * side registered.
 */
export function useReviewSize(specificationId: string, path: string) {
  const sizeFor = useDesignSizeFor();
  const [chosen, setChosen] = useState<DesignSize | null>(null);
  const [declared, setDeclared] = useState<number | null>(null);
  const size = chosen ?? sizeFor(specificationId, path, declared);
  return { size, setSize: setChosen, declare: setDeclared };
}

/**
 * How a reviewed design is laid out in one pane: a fixed size scaled down to fit, as in the
 * reader; Fit width fills the pane's width, laid out at least {@link fitMinimumWidth} wide.
 */
function paneLayout(size: DesignSize, pane: Room): DesignLayout {
  if (size.kind === "fixed") return layoutIn(size, pane);
  const width = Math.max(pane.width, fitMinimumWidth);
  const scale = pane.width / width;
  return { width, height: scale === 0 ? 0 : pane.height / scale, scale };
}

/** The sides a screen has: an added design has no before, a deleted one no after (REQ-186). */
function sidesOf(screen: DesignReviewScreen): ReviewSide[] {
  if (screen.kind === "Added") return ["after"];
  if (screen.kind === "Deleted") return ["before"];
  return ["before", "after"];
}

/**
 * The rendered display of one design a proposal changes (SPEC-024 REQ-186): before and after side
 * by side at the same size, scrolled together, with the changed elements outlined (in the after
 * view the changed and added ones, in the before view the changed and removed ones, at most
 * {@link maximumPlaces} per side). An added design shows only its after side and a deleted one only
 * its before side. Each side is its own registered view in a design frame under the frame's rules;
 * every message a frame posts is checked by the core before it is acted on, and only `Ready`,
 * `Boxes` and `Scroll` are. In a change card (`compact`) it is at most {@link compactHeight} tall;
 * in the full review it fills its room. A project that is not trusted runs no probe, so its review
 * has no outlines and no scroll sync.
 */
export function RenderedReview({
  proposalId,
  specificationId,
  screen,
  size,
  compact,
  onDeclaredWidth,
}: {
  proposalId: string;
  specificationId: string;
  screen: DesignReviewScreen;
  size: DesignSize;
  compact: boolean;
  /** The width the design declares in its viewport meta, once a side registered. */
  onDeclaredWidth: (width: number | null) => void;
}): ReactElement {
  const sides = sidesOf(screen);
  const path = screen.relative_path;
  const frames = useRef<Record<ReviewSide, HTMLIFrameElement | null>>({ before: null, after: null });
  const [views, setViews] = useState<Record<ReviewSide, DesignView | null>>({ before: null, after: null });
  const onFrame = useCallback((side: ReviewSide, frame: HTMLIFrameElement | null) => {
    frames.current[side] = frame;
  }, []);
  const onView = useCallback((side: ReviewSide, view: DesignView | null) => {
    setViews((current) => (current[side] === view ? current : { ...current, [side]: view }));
  }, []);

  const declared = (views.after ?? views.before)?.declared_viewport_width;
  useEffect(() => {
    if (declared !== undefined) onDeclaredWidth(declared);
  }, [declared, onDeclaredWidth]);

  // The room the panes share.
  const container = useRef<HTMLDivElement>(null);
  const [room, setRoom] = useState<Room | null>(null);
  useLayoutEffect(() => {
    const element = container.current;
    if (element === null) return;
    const measure = () => {
      const { width, height } = element.getBoundingClientRect();
      setRoom({ width, height });
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, []);
  const labelled = sides.length > 1;
  const pane: Room | null =
    room === null
      ? null
      : {
          width: Math.max(0, (room.width - paneGap * (sides.length - 1)) / sides.length),
          height: compact ? compactHeight : Math.max(0, room.height - (labelled ? labelHeight : 0)),
        };
  const layout = pane === null ? null : paneLayout(size, pane);

  // Outlines: the frame measures the changed elements; the application draws them (design §6).
  const changed = useMemo<Record<ReviewSide, number[]>>(
    () => ({
      before: screen.changed_elements.before.slice(0, maximumPlaces),
      after: screen.changed_elements.after.slice(0, maximumPlaces),
    }),
    [screen.changed_elements],
  );
  const [reports, setReports] = useState<Record<ReviewSide, PlaceReports>>({ before: new Map(), after: new Map() });
  const marks = useMemo<Record<ReviewSide, PlaceMark[]>>(
    () => ({
      before: changed.before.map((offset) => ({ key: String(offset), at: { offset }, kind: "removed", label: "Changed" })),
      after: changed.after.map((offset) => ({ key: String(offset), at: { offset }, kind: "added", label: "Changed" })),
    }),
    [changed],
  );
  const messageFailure = useReviewFrameMessages({ frames, views, changed, setReports });

  return (
    <div ref={container} className="rendered-review" data-compact={compact || undefined}>
      <div className="rendered-review-panes">
        {layout !== null &&
          pane !== null &&
          sides.map((side) => (
          <ReviewPane
            key={side}
            side={side}
            labelled={labelled}
            specificationId={specificationId}
            path={path}
            proposalId={proposalId}
            width={pane.width}
            layout={layout}
            marks={marks[side]}
            reports={reports[side]}
            onFrame={onFrame}
            onView={onView}
          />
        ))}
      </div>
      {messageFailure !== null && <p className="proposal-caption rendered-review-failure">{messageFailure}</p>}
    </div>
  );
}

/** One side of the review: its label, its registered view in a frame and the outlines over it. */
function ReviewPane({
  side,
  labelled,
  specificationId,
  path,
  proposalId,
  width,
  layout,
  marks,
  reports,
  onFrame,
  onView,
}: {
  side: ReviewSide;
  labelled: boolean;
  specificationId: string;
  path: string;
  proposalId: string;
  width: number;
  layout: DesignLayout;
  marks: PlaceMark[];
  reports: PlaceReports;
  onFrame: (side: ReviewSide, frame: HTMLIFrameElement | null) => void;
  onView: (side: ReviewSide, view: DesignView | null) => void;
}): ReactElement {
  const { view, failure, frameLoaded } = useReviewView({ specificationId, path, proposalId, side });
  useEffect(() => {
    onView(side, view);
    return () => {
      onView(side, null);
    };
  }, [onView, side, view]);
  const label = side === "before" ? "Before" : "After";
  return (
    <div className="rendered-review-pane" style={{ width }}>
      {labelled && (
        <span className="rendered-review-label" style={{ width: layout.width * layout.scale }}>
          {label}
        </span>
      )}
      {failure !== null ? (
        <p className="proposal-caption rendered-review-failure">Couldn’t show the design: {failure}</p>
      ) : (
        <div
          className="rendered-review-frame-box"
          data-side={side}
          style={{ width: layout.width * layout.scale, height: layout.height * layout.scale }}
        >
          {view !== null && (
            <iframe
              key={view.view_id}
              ref={(node) => {
                onFrame(side, node);
                if (node?.contentWindow) markDesignFrame(node.contentWindow);
              }}
              className="rendered-review-frame"
              data-side={side}
              title={`${path}, ${label.toLowerCase()} the change`}
              src={view.url}
              sandbox={view.scripts ? "allow-scripts" : ""}
              referrerPolicy="no-referrer"
              style={{
                width: layout.width,
                height: layout.height,
                transform: layout.scale === 1 ? undefined : `scale(${String(layout.scale)})`,
              }}
              onLoad={frameLoaded}
            />
          )}
          <PlaceOverlay marks={marks} reports={reports} hover={null} scale={layout.scale} />
        </div>
      )}
    </div>
  );
}

/** The other side of a two-sided review. */
function otherSide(side: ReviewSide): ReviewSide {
  return side === "before" ? "after" : "before";
}

/**
 * The frames' side of a rendered review: listens for messages from the two frames only, has the
 * core check each one in the order it arrived, and acts on view state only. A frame that reports
 * `Ready` gets its changed elements as places and the shared scroll position; `Boxes` feed its
 * outlines; `Scroll` scrolls the other side to the same position (the probe does not report the
 * position a `scrollTo` set, so the sides do not echo). Returns why a message could not be checked.
 */
function useReviewFrameMessages({
  frames,
  views,
  changed,
  setReports,
}: {
  frames: Frames;
  views: Record<ReviewSide, DesignView | null>;
  changed: Record<ReviewSide, number[]>;
  setReports: (update: (current: Record<ReviewSide, PlaceReports>) => Record<ReviewSide, PlaceReports>) => void;
}): string | null {
  const [failure, setFailure] = useState<string | null>(null);
  const position = useRef({ x: 0, y: 0 });
  // The core's verdicts are applied in the order the messages arrived.
  const queue = useRef<Promise<void>>(Promise.resolve());
  const latest = useRef({ views, changed });
  useLayoutEffect(() => {
    latest.current = { views, changed };
  });

  const post = useCallback(
    (side: ReviewSide, command: DesignFrameCommand) => {
      const target = frames.current[side]?.contentWindow;
      if (target !== null && target !== undefined) postToDesignFrame(target, command);
    },
    [frames],
  );

  useEffect(() => {
    const apply = (side: ReviewSide, message: DesignMessage) => {
      if ("Ready" in message) {
        post(side, { name: "setPlaces", payload: { offsets: latest.current.changed[side] } });
        post(side, { name: "scrollTo", payload: position.current });
      } else if ("Boxes" in message) {
        const places: PlaceReports = new Map(
          message.Boxes.places.map((place) => [place.offset, { bounds: place.bounds, visible: place.visible, styles: place.styles }]),
        );
        setReports((current) => ({ ...current, [side]: places }));
      } else if ("Scroll" in message) {
        const { x, y } = message.Scroll;
        if (x === null || y === null) return;
        position.current = { x, y };
        post(otherSide(side), { name: "scrollTo", payload: { x, y } });
      }
      // Everything else a review frame posts (keys, links, blocked requests) is not acted on here.
    };
    const onMessage = (event: MessageEvent) => {
      if (event.source === null) return;
      const side = (["before", "after"] as const).find((candidate) => frames.current[candidate]?.contentWindow === event.source);
      if (side === undefined) return;
      const viewId = latest.current.views[side]?.view_id;
      if (viewId === undefined) return;
      queue.current = queue.current.then(async () => {
        try {
          const message = await checkDesignMessage(viewId, event.data, false);
          if (latest.current.views[side]?.view_id === viewId) apply(side, message);
        } catch (error: unknown) {
          // A message the core could not check is not acted on.
          if (latest.current.views[side]?.view_id === viewId) {
            setFailure(`A message from the design could not be checked: ${describeFailure(error)}`);
          }
        }
      });
    };
    window.addEventListener("message", onMessage);
    return () => {
      window.removeEventListener("message", onMessage);
    };
  }, [frames, post, setReports]);
  return failure;
}
