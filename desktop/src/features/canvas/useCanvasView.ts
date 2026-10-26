import {
  type KeyboardEvent,
  type PointerEvent,
  type RefObject,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";

import {
  type Box,
  type Room,
  type StageTransform,
  clampScale,
  fitted,
  steppedScale,
  zoomedAround,
} from "./canvasGeometry";

/** How long the transform must rest before the live screens are chosen again, in milliseconds. */
const settleMilliseconds = 150;
/** How long Fit, the zoom buttons and jump-to-section animate, in milliseconds (none under Reduce Motion). */
const animationMilliseconds = 180;
/** How far an arrow key moves the canvas, in CSS pixels (with Shift, five times as far). */
const arrowStep = 40;

function reducedMotion(): boolean {
  return window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/** A wheel delta in CSS pixels, whatever unit the device reports it in. */
function wheelPixels(event: WheelEvent, delta: number): number {
  if (event.deltaMode === WheelEvent.DOM_DELTA_LINE) return delta * 16;
  if (event.deltaMode === WheelEvent.DOM_DELTA_PAGE) return delta * 400;
  return delta;
}

/**
 * Moving around the canvas (SPEC-024 REQ-232.2, design §20): the stage transform with its room,
 * dragging empty space (and Space-drag, which only shows the hand while Space is held; there is no
 * Hand tool, D58), the wheel to scroll, Ctrl or Cmd with the wheel or a pinch to zoom around the
 * pointer, the arrow keys, and animated Fit, zoom steps and jumps that respect Reduce Motion.
 * `settled` is the transform once it has rested, which the live screens are chosen from. The
 * canvas is fitted once per `fitKey` as soon as its room is known.
 */
export function useCanvasView(stage: RefObject<HTMLDivElement | null>, content: Box | null, fitKey: string) {
  const [room, setRoom] = useState<Room | null>(null);
  const [transform, setTransform] = useState<StageTransform>({ x: 0, y: 0, scale: 1 });
  const [settled, setSettled] = useState<StageTransform | null>(null);
  const [dragging, setDragging] = useState(false);
  const [spaceHeld, setSpaceHeld] = useState(false);
  const latest = useRef({ transform, room });
  useLayoutEffect(() => {
    latest.current = { transform, room };
  });
  const animation = useRef<number | null>(null);
  const drag = useRef<{ pointer: number; x: number; y: number } | null>(null);

  const stopAnimation = useCallback(() => {
    if (animation.current !== null) cancelAnimationFrame(animation.current);
    animation.current = null;
  }, []);
  const moveTo = useCallback(
    (target: StageTransform, animate: boolean) => {
      stopAnimation();
      if (!animate || reducedMotion()) {
        setTransform(target);
        return;
      }
      const from = latest.current.transform;
      const started = performance.now();
      const frame = (now: number) => {
        const progress = Math.min(1, (now - started) / animationMilliseconds);
        const eased = 1 - (1 - progress) ** 3;
        setTransform({
          x: from.x + (target.x - from.x) * eased,
          y: from.y + (target.y - from.y) * eased,
          scale: from.scale + (target.scale - from.scale) * eased,
        });
        animation.current = progress < 1 ? requestAnimationFrame(frame) : null;
      };
      animation.current = requestAnimationFrame(frame);
    },
    [stopAnimation],
  );
  useEffect(() => stopAnimation, [stopAnimation]);

  // The room the canvas is drawn in.
  useLayoutEffect(() => {
    const element = stage.current;
    if (element === null) return;
    const measure = () => {
      const { width, height } = element.getBoundingClientRect();
      setRoom((current) => (current?.width === width && current.height === height ? current : { width, height }));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [stage]);

  // The first time a canvas has content and room, it is fitted.
  const fittedKey = useRef<string | null>(null);
  useLayoutEffect(() => {
    if (room === null || content === null || fittedKey.current === fitKey) return;
    fittedKey.current = fitKey;
    setTransform(fitted(content, room));
  }, [room, content, fitKey]);

  // The live screens follow the transform once it rests.
  useEffect(() => {
    const timer = window.setTimeout(() => {
      setSettled(transform);
    }, settleMilliseconds);
    return () => {
      window.clearTimeout(timer);
    };
  }, [transform]);

  const centre = useCallback(() => {
    const current = latest.current.room;
    return current === null ? { x: 0, y: 0 } : { x: current.width / 2, y: current.height / 2 };
  }, []);
  const zoomTo = useCallback(
    (scale: number) => {
      moveTo(zoomedAround(latest.current.transform, scale, centre()), true);
    },
    [moveTo, centre],
  );
  const zoomStep = useCallback(
    (direction: 1 | -1) => {
      zoomTo(steppedScale(latest.current.transform.scale, direction));
    },
    [zoomTo],
  );
  /** Shows `box` (a section, or the whole canvas) fitted in the room. */
  const show = useCallback(
    (box: Box) => {
      const current = latest.current.room;
      if (current !== null) moveTo(fitted(box, current), true);
    },
    [moveTo],
  );
  const fit = useCallback(() => {
    if (content !== null) show(content);
  }, [content, show]);
  /** Moves back to `target`, a transform the view had (leaving an open screen). */
  const restore = useCallback(
    (target: StageTransform) => {
      moveTo(target, true);
    },
    [moveTo],
  );

  // The wheel scrolls; with Ctrl or Cmd (a pinch arrives as such a wheel) it zooms around the pointer.
  // The listener is not passive, so the page does not scroll or zoom instead.
  useEffect(() => {
    const element = stage.current;
    if (element === null) return;
    const onWheel = (event: WheelEvent) => {
      event.preventDefault();
      stopAnimation();
      const dx = wheelPixels(event, event.deltaX);
      const dy = wheelPixels(event, event.deltaY);
      const current = latest.current.transform;
      if (event.ctrlKey || event.metaKey) {
        const bounds = element.getBoundingClientRect();
        const factor = Math.exp(-Math.max(-50, Math.min(50, dy)) * 0.01);
        setTransform(
          zoomedAround(current, clampScale(current.scale * factor), {
            x: event.clientX - bounds.left,
            y: event.clientY - bounds.top,
          }),
        );
      } else if (event.shiftKey && dx === 0) {
        setTransform({ ...current, x: current.x - dy });
      } else {
        setTransform({ ...current, x: current.x - dx, y: current.y - dy });
      }
    };
    element.addEventListener("wheel", onWheel, { passive: false });
    return () => {
      element.removeEventListener("wheel", onWheel);
    };
  }, [stage, stopAnimation]);

  const onPointerDown = useCallback(
    (event: PointerEvent<HTMLDivElement>) => {
      if (event.button !== 0 && event.button !== 1) return;
      event.preventDefault();
      event.currentTarget.focus({ preventScroll: true });
      event.currentTarget.setPointerCapture(event.pointerId);
      stopAnimation();
      drag.current = { pointer: event.pointerId, x: event.clientX, y: event.clientY };
      setDragging(true);
    },
    [stopAnimation],
  );
  const onPointerMove = useCallback((event: PointerEvent<HTMLDivElement>) => {
    const start = drag.current;
    if (start?.pointer !== event.pointerId) return;
    const dx = event.clientX - start.x;
    const dy = event.clientY - start.y;
    drag.current = { ...start, x: event.clientX, y: event.clientY };
    setTransform((current) => ({ ...current, x: current.x + dx, y: current.y + dy }));
  }, []);
  const onPointerEnd = useCallback((event: PointerEvent<HTMLDivElement>) => {
    if (drag.current?.pointer !== event.pointerId) return;
    drag.current = null;
    setDragging(false);
  }, []);

  /** Keys with the canvas focused: arrows move it, + and − zoom, Shift+1 fits, Space shows the hand. Returns whether it took the key. */
  const onKeyDown = useCallback(
    (event: KeyboardEvent<HTMLElement>): boolean => {
      if (event.ctrlKey || event.metaKey || event.altKey) return false;
      const step = event.shiftKey ? arrowStep * 5 : arrowStep;
      const pan = (dx: number, dy: number) => {
        stopAnimation();
        setTransform((current) => ({ ...current, x: current.x + dx, y: current.y + dy }));
      };
      switch (event.key) {
        case " ":
          setSpaceHeld(true);
          return true;
        case "ArrowLeft":
          pan(step, 0);
          return true;
        case "ArrowRight":
          pan(-step, 0);
          return true;
        case "ArrowUp":
          pan(0, step);
          return true;
        case "ArrowDown":
          pan(0, -step);
          return true;
        case "+":
        case "=":
          zoomStep(1);
          return true;
        case "-":
          zoomStep(-1);
          return true;
        default:
          // Shift+1 by its key position, whatever character the layout gives it.
          if (event.shiftKey && event.code === "Digit1") {
            fit();
            return true;
          }
          return false;
      }
    },
    [stopAnimation, zoomStep, fit],
  );
  const onKeyUp = useCallback((event: KeyboardEvent<HTMLElement>) => {
    if (event.key === " ") setSpaceHeld(false);
  }, []);
  const onBlur = useCallback(() => {
    setSpaceHeld(false);
  }, []);

  return {
    room,
    transform,
    settled,
    dragging,
    spaceHeld,
    zoomTo,
    zoomStep,
    fit,
    show,
    restore,
    stageHandlers: {
      onPointerDown,
      onPointerMove,
      onPointerUp: onPointerEnd,
      onPointerCancel: onPointerEnd,
    },
    onKeyDown,
    onKeyUp,
    onBlur,
  };
}
