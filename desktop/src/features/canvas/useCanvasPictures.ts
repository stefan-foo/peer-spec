import { type RefObject, useCallback, useEffect, useMemo, useRef, useState } from "react";

import type { ShownCanvasPicture } from "../../generated/bindings";
import { canvasPictures, pictureScreen } from "../../ipc/canvas";
import { withControlsHidden } from "../design/designPictures";
import type { StageTransform } from "./canvasGeometry";
import { type DesignScreen, pictureKey, pictureKeyText } from "./canvasModel";
import type { LiveFrames } from "./useScreenMessages";

/** How long the canvas must rest before a live screen is pictured, in milliseconds. */
const idleMilliseconds = 600;
/** Screens drawn smaller than this scale are not pictured: the picture would be blurry when shown larger. */
const minimumPictureScale = 0.25;

/** The shell's floating Discussions panel, which may lie over the canvas. */
function overlayPanel(): DOMRect | null {
  const panel = document.getElementById("shell-panel");
  return panel?.dataset.state === "overlay" ? panel.getBoundingClientRect() : null;
}

function overlaps(a: DOMRect, b: DOMRect): boolean {
  return a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;
}

/**
 * Whether the window draws all of `frame` with nothing over it: it lies within `stage`, no popover
 * or panel of the application covers it, and the frame is the canvas's own element at its corners
 * and centre.
 */
function wholly(frame: DOMRect, stage: HTMLElement): boolean {
  const room = stage.getBoundingClientRect();
  if (frame.left < room.left || frame.top < room.top || frame.right > room.right || frame.bottom > room.bottom) return false;
  const panel = overlayPanel();
  if (panel !== null && overlaps(frame, panel)) return false;
  const inset = 2;
  const points = [
    [frame.left + inset, frame.top + inset],
    [frame.right - inset, frame.top + inset],
    [frame.left + inset, frame.bottom - inset],
    [frame.right - inset, frame.bottom - inset],
    [frame.left + frame.width / 2, frame.top + frame.height / 2],
  ] as const;
  return points.every(([x, y]) => {
    const hit = document.elementFromPoint(x, y);
    return hit !== null && stage.contains(hit);
  });
}

/**
 * The pictures of the canvas's screens (SPEC-024 REQ-232.3, D41, design §20): the kept picture of
 * each screen's current design, state and size, read from the app's cache, and new pictures taken
 * of live screens that have rendered. A screen is pictured once the canvas has rested, when it lies
 * wholly in view with nothing over it and is drawn at a quarter of its size or more; the stage hides
 * its labels and steps meanwhile. One picture is taken at a time, and a screen whose picture could
 * not be taken is not tried again for that key. Only the picture cache is written.
 */
export function useCanvasPictures({
  specificationId,
  screens,
  scripts,
  known,
  stage,
  frames,
  settled,
  dragging,
}: {
  specificationId: string;
  screens: DesignScreen[];
  /** Whether the project's screens run scripts (part of a picture's key). */
  scripts: boolean;
  /** The project's trust is known, so the keys are final. */
  known: boolean;
  stage: RefObject<HTMLDivElement | null>;
  frames: RefObject<LiveFrames>;
  /** The rested transform; `null` before the canvas first rested. */
  settled: StageTransform | null;
  dragging: boolean;
}) {
  const keys = useMemo(
    () => screens.map((screen) => ({ screen, key: pictureKey(specificationId, screen, scripts) })),
    [screens, specificationId, scripts],
  );
  const [pictures, setPictures] = useState<ReadonlyMap<string, ShownCanvasPicture>>(new Map());
  // The live views whose design has rendered, by node id.
  const [rendered, setRendered] = useState<ReadonlyMap<string, string>>(new Map());
  const attempted = useRef(new Set<string>());
  const capturing = useRef(false);
  // Grows after each attempt, so the next screen is pictured whether or not this one could be.
  const [round, setRound] = useState(0);

  useEffect(() => {
    if (!known || keys.length === 0) return;
    let active = true;
    canvasPictures(keys.map(({ key }) => key)).then(
      (found) => {
        if (!active) return;
        setPictures(
          new Map(
            found.flatMap((picture, index) => {
              const entry = keys[index];
              return picture === null || entry === undefined ? [] : [[pictureKeyText(entry.key), picture] as const];
            }),
          ),
        );
      },
      () => {
        // Without the cache every screen shows its box until it runs live; nothing else depends on it.
      },
    );
    return () => {
      active = false;
    };
  }, [known, keys]);

  /** The live view `viewId` of screen `id` has rendered its design. */
  const markRendered = useCallback((id: string, viewId: string) => {
    setRendered((current) => (current.get(id) === viewId ? current : new Map(current).set(id, viewId)));
  }, []);

  useEffect(() => {
    const element = stage.current;
    if (!known || settled === null || dragging || element === null || settled.scale < minimumPictureScale) return;
    const timer = window.setTimeout(() => {
      if (capturing.current) return;
      const next = keys.find(({ screen, key }) => {
        const text = pictureKeyText(key);
        const live = frames.current.get(screen.id);
        return (
          !pictures.has(text) &&
          !attempted.current.has(text) &&
          live !== undefined &&
          rendered.get(screen.id) === live.view.view_id &&
          wholly(live.frame.getBoundingClientRect(), element)
        );
      });
      if (next === undefined) return;
      const text = pictureKeyText(next.key);
      const live = frames.current.get(next.screen.id);
      if (live === undefined) return;
      attempted.current.add(text);
      capturing.current = true;
      withControlsHidden(element, async () => {
        const box = live.frame.getBoundingClientRect();
        if (!wholly(box, element)) return null;
        return pictureScreen(next.key, {
          screen_path: next.screen.file,
          x: box.left,
          y: box.top,
          width: box.width,
          height: box.height,
          frame_scale: settled.scale,
        });
      })
        .then(
          (picture) => {
            if (picture !== null) setPictures((current) => new Map(current).set(text, picture));
          },
          () => {
            // A screen the window could not picture keeps its box; it is not tried again for this key.
          },
        )
        .finally(() => {
          capturing.current = false;
          setRound((count) => count + 1);
        });
    }, idleMilliseconds);
    return () => {
      window.clearTimeout(timer);
    };
  }, [known, settled, dragging, stage, frames, keys, pictures, rendered, round]);

  const pictureOf = useCallback(
    (screen: DesignScreen): ShownCanvasPicture | null =>
      pictures.get(pictureKeyText(pictureKey(specificationId, screen, scripts))) ?? null,
    [pictures, specificationId, scripts],
  );
  return { pictureOf, markRendered };
}
