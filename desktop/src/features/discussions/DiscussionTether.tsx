import { type RefObject, useEffect, useId, useLayoutEffect, useRef, useState } from "react";

import { usePresentationPreferences } from "../../app/usePresentationPreferences";
import type { RegionSide } from "../../app/windowLayout";
import { discussionTetherOf } from "../../ipc/catalog";
import { discussionTether } from "./tetherEnds";
import { type Edges, ribbonGeometry } from "./tetherRibbon";

/** Gradient stop opacities from the pin to the quote: strongest at the pin, faint across the gap. */
const ribbonStops = [
  { offset: 0, opacity: 0.32 },
  { offset: 0.12, opacity: 0.17 },
  { offset: 0.55, opacity: 0.05 },
  { offset: 1, opacity: 0.1 },
] as const;
/** A sliver from the reader's edge starts fainter. */
const sliverStartOpacity = 0.2;
/** Leaves room for a floating control's shadow and its small opening motion. */
const overlayClearancePadding = 6;

/**
 * Whether the discussion tether is turned on in Settings (`discussion_tether`), read again when the
 * presentation preferences change in any window. `false` until read. A failed read keeps the last
 * value: the window layout reads the same preferences and shows that failure.
 */
function useDiscussionTetherSetting(): boolean {
  const [enabled, setEnabled] = useState(false);
  usePresentationPreferences(
    (saved) => {
      setEnabled(discussionTetherOf(saved));
    },
    () => undefined,
  );
  return enabled;
}

/**
 * The discussion tether where the Discussions panel is a column beside the reader (`beside`): drawn
 * only while the setting is on. Off, nothing is mounted, measured or listened to, and the reader is
 * never asked for the open pin.
 */
export function DiscussionTetherLayer({
  beside,
  panel,
  side,
}: {
  beside: boolean;
  panel: RefObject<HTMLElement | null>;
  side: RegionSide;
}) {
  const enabled = useDiscussionTetherSetting();
  return enabled && beside ? <DiscussionTether panel={panel} side={side} /> : null;
}

function edgesOf(rect: DOMRect): Edges {
  return { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom };
}

/**
 * A faint ribbon from the open block discussion's pin in the document to its quoted passage at the
 * top of the thread in the panel, so the open one is told apart from the other pins. It is one SVG
 * over the reader and the panel that never takes the pointer and is hidden from assistive
 * technology. While mounted it activates {@link discussionTether}: the reader then reports the open
 * pin and the panel its quoted passage. It is drawn at most once per animation frame, when either
 * end changes, anything scrolls, the window or an end resizes. The colours follow the theme through
 * CSS. Without both ends of the same discussion, or when the ribbon has nowhere visible to go
 * (`ribbonGeometry`), nothing is drawn.
 */
function DiscussionTether({ panel, side }: { panel: RefObject<HTMLElement | null>; side: RegionSide }) {
  // Fragment references (url(#…)) take plain identifier characters only.
  const id = useId().replace(/[^\w-]/g, "");
  const gradientId = `${id}-ribbon`;
  const maskId = `${id}-clearance`;
  const svgRef = useRef<SVGSVGElement>(null);
  const gradientRef = useRef<SVGLinearGradientElement>(null);
  const firstStopRef = useRef<SVGStopElement>(null);
  const clearanceRef = useRef<SVGCircleElement>(null);
  const overlayClearanceRef = useRef<SVGGElement>(null);
  const bandRef = useRef<SVGPathElement>(null);
  const upperRef = useRef<SVGPathElement>(null);
  const lowerRef = useRef<SVGPathElement>(null);
  const scheduleDraw = useRef<(() => void) | null>(null);
  useLayoutEffect(() => {
    scheduleDraw.current?.();
  }, [side]);

  useEffect(() => {
    let frame = 0;
    const resize = new ResizeObserver(() => {
      schedule();
    });
    let observed: readonly Element[] = [];
    let overlayElement: HTMLElement | null = null;

    const hide = () => {
      svgRef.current?.removeAttribute("data-shown");
      discussionTether.drawn.set(null);
    };

    const draw = () => {
      frame = 0;
      const svg = svgRef.current;
      const panelElement = panel.current;
      const { pin, quote } = discussionTether.ends.get();
      if (
        svg === null ||
        panelElement === null ||
        pin === null ||
        quote === null ||
        pin.discussionId !== quote.discussionId ||
        !pin.frame.isConnected ||
        !quote.element.isConnected
      ) {
        hide();
        return;
      }
      // A side move can change only positions. ResizeObserver does not see that animation.
      const moving = [panelElement, panelElement.closest(".shell-main")].some(
        (element) => element?.getAnimations?.().some((animation) => animation.playState === "running"),
      );
      if (moving) {
        hide();
        schedule();
        return;
      }
      const origin = svg.getBoundingClientRect();
      const frameRect = pin.frame.getBoundingClientRect();
      const shift = (edges: Edges): Edges => ({
        left: edges.left - origin.left,
        top: edges.top - origin.top,
        right: edges.right - origin.left,
        bottom: edges.bottom - origin.top,
      });
      const ribbon = ribbonGeometry({
        pin: shift({
          left: frameRect.left + pin.rect.x,
          top: frameRect.top + pin.rect.y,
          right: frameRect.left + pin.rect.x + pin.rect.width,
          bottom: frameRect.top + pin.rect.y + pin.rect.height,
        }),
        reader: shift(edgesOf(pin.viewport.getBoundingClientRect())),
        columnRight: frameRect.left + pin.columnRight - origin.left,
        quote: shift(edgesOf(quote.element.getBoundingClientRect())),
        panel: shift(edgesOf(panelElement.getBoundingClientRect())),
        side: svg.dataset.side === "left" ? "left" : "right",
      });
      if (ribbon === null) {
        hide();
        return;
      }
      bandRef.current?.setAttribute("d", ribbon.band);
      upperRef.current?.setAttribute("d", ribbon.upperRim);
      lowerRef.current?.setAttribute("d", ribbon.lowerRim);
      gradientRef.current?.setAttribute("x1", String(ribbon.x1));
      gradientRef.current?.setAttribute("x2", String(ribbon.x2));
      firstStopRef.current?.setAttribute(
        "stop-opacity",
        String(ribbon.edge ? sliverStartOpacity : ribbonStops[0].opacity),
      );
      const clearance = clearanceRef.current;
      if (clearance !== null) {
        clearance.setAttribute("cx", String(ribbon.pinClearance?.x ?? 0));
        clearance.setAttribute("cy", String(ribbon.pinClearance?.y ?? 0));
        clearance.setAttribute("r", String(ribbon.pinClearance?.radius ?? 0));
      }
      const overlay = discussionTether.overlay.get();
      const clearances: SVGRectElement[] = [];
      if (overlay?.element.isConnected === true && overlay.viewport.isConnected) {
        const viewport = overlay.viewport.getBoundingClientRect();
        for (const child of overlay.element.children) {
          const rect = child.getBoundingClientRect();
          if (rect.width <= 0 || rect.height <= 0) continue;
          const left = Math.max(viewport.left, rect.left - overlayClearancePadding);
          const top = Math.max(viewport.top, rect.top - overlayClearancePadding);
          const right = Math.min(viewport.right, rect.right + overlayClearancePadding);
          const bottom = Math.min(viewport.bottom, rect.bottom + overlayClearancePadding);
          if (right <= left || bottom <= top) continue;
          const cleared = document.createElementNS("http://www.w3.org/2000/svg", "rect");
          cleared.setAttribute("x", String(left - origin.left));
          cleared.setAttribute("y", String(top - origin.top));
          cleared.setAttribute("width", String(right - left));
          cleared.setAttribute("height", String(bottom - top));
          clearances.push(cleared);
        }
      }
      overlayClearanceRef.current?.replaceChildren(...clearances);
      svg.toggleAttribute("data-edge", ribbon.edge);
      svg.setAttribute("data-shown", "");
      discussionTether.drawn.set(pin.discussionId);
    };

    function schedule() {
      if (frame === 0) frame = window.requestAnimationFrame(draw);
    }
    scheduleDraw.current = schedule;

    // The ends and floating controls follow layout changes as well as scrolling.
    const follow = () => {
      const { pin, quote } = discussionTether.ends.get();
      const overlay = discussionTether.overlay.get();
      const next = [
        pin?.frame,
        pin?.viewport,
        quote?.element,
        panel.current,
        overlay?.viewport,
        ...(overlay?.element.children ?? []),
      ].filter((element): element is Element => element !== null && element !== undefined);
      if (next.length !== observed.length || next.some((element, index) => element !== observed[index])) {
        resize.disconnect();
        next.forEach((element) => {
          resize.observe(element);
        });
        observed = next;
      }
      if ((overlay?.element ?? null) !== overlayElement) {
        overlayElement?.removeEventListener("animationend", schedule);
        overlayElement = overlay?.element ?? null;
        overlayElement?.addEventListener("animationend", schedule);
      }
      schedule();
    };

    discussionTether.activate();
    const unsubscribe = discussionTether.ends.subscribe(follow);
    const unsubscribeOverlay = discussionTether.overlay.subscribe(follow);
    window.addEventListener("resize", schedule);
    // Capturing: scrolling the reader or the thread moves an end, and scroll events do not bubble.
    document.addEventListener("scroll", schedule, { capture: true, passive: true });
    follow();
    return () => {
      scheduleDraw.current = null;
      if (frame !== 0) window.cancelAnimationFrame(frame);
      unsubscribe();
      unsubscribeOverlay();
      overlayElement?.removeEventListener("animationend", schedule);
      window.removeEventListener("resize", schedule);
      document.removeEventListener("scroll", schedule, { capture: true });
      resize.disconnect();
      discussionTether.deactivate();
    };
  }, [panel]);

  return (
    <svg ref={svgRef} className="discussion-tether" data-side={side} aria-hidden="true" focusable="false">
      <defs>
        <linearGradient ref={gradientRef} id={gradientId} gradientUnits="userSpaceOnUse" y1="0" y2="0">
          {ribbonStops.map((stop, index) => (
            <stop
              key={stop.offset}
              ref={index === 0 ? firstStopRef : undefined}
              offset={stop.offset}
              stopOpacity={stop.opacity}
            />
          ))}
        </linearGradient>
        {/* Keep the pin and floating reader controls clear without hiding the rest of the ribbon. */}
        <mask id={maskId} maskUnits="userSpaceOnUse" x="0" y="0" width="100%" height="100%">
          <rect x="0" y="0" width="100%" height="100%" fill="white" />
          <circle ref={clearanceRef} r="0" fill="black" />
          <g ref={overlayClearanceRef} fill="black" />
        </mask>
      </defs>
      <g className="discussion-tether-ribbon" mask={`url(#${maskId})`}>
        <path ref={bandRef} className="discussion-tether-band" fill={`url(#${gradientId})`} />
        <path ref={upperRef} className="discussion-tether-rim" />
        <path ref={lowerRef} className="discussion-tether-rim" />
      </g>
    </svg>
  );
}
