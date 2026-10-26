import { type RefObject, useEffect, useLayoutEffect, useRef, useState } from "react";

import type { DesignBounds, DesignMessage, DesignPick, DesignView, PlaceBounds } from "../../generated/bindings";
import { checkDesignMessage } from "../../ipc/design";
import { describeFailure } from "../../ipc/host";

/** The live screens of the canvas by node id: each one's frame and registered view. */
export type LiveFrames = Map<string, { frame: HTMLIFrameElement; view: DesignView }>;

/** What the canvas does with the checked messages of its screens. */
export interface ScreenMessageHandlers {
  /** The screen's design loaded (`Ready`); `fontsReady` says its fonts are in. */
  ready: (id: string, view: DesignView, fontsReady: boolean) => void;
  /** The boxes of the start elements of the steps the canvas set on the screen (`StepBoxes`). */
  stepBoxes: (
    id: string,
    view: DesignView,
    message: Extract<DesignMessage, { StepBoxes: unknown }>["StepBoxes"],
  ) => void;
  /** Play: a click on the start element of `step` (`StepClicked`); the id is the frame's word. */
  stepClicked?: (id: string, step: string) => void;
  /** Play: a click on nothing that starts a step (`Missed`). */
  missed?: (id: string) => void;
  /** The element under the pointer on a screen holding Select (`Hover`). */
  hover?: (id: string, view: DesignView, bounds: DesignBounds | null) => void;
  /**
   * A click on an element of a screen holding Select (`Pick`): a step's start element, or a place
   * of a request with the canvas's Select tool.
   */
  pick?: (id: string, view: DesignView, pick: DesignPick) => void;
  /** A click on no element of a screen holding Select (`Clear`), with Shift held or not. */
  clear?: (id: string, shift: boolean) => void;
  /** Where the places the canvas set on the screen are (`Boxes`). */
  boxes?: (id: string, view: DesignView, places: PlaceBounds[]) => void;
  /** A key the frame forwarded (Esc, F6, shortcuts; never a key that writes). */
  key?: (id: string, key: Extract<DesignMessage, { Key: unknown }>["Key"]) => void;
}

/**
 * The frames' side of the canvas (SPEC-024 design §20): one listener for every live screen. A
 * message counts only when it comes from a live screen's window; the core checks each one for that
 * screen's view, in the order they arrived. The canvas acts on `Ready` and `StepBoxes` (links and
 * blocked requests change nothing here) and, while screens hold Select (`toolActive`: a step's start
 * element, or places with the canvas's Select tool), on `Hover`, `Pick`, `Clear` and `Boxes`; Play holds the `play` tool
 * (`toolActive`) and also acts on `StepClicked`, `Missed` and forwarded keys. Returns why a
 * message could not be checked.
 */
export function useScreenMessages(
  frames: RefObject<LiveFrames>,
  handlers: ScreenMessageHandlers,
  toolActive = false,
) {
  const [failure, setFailure] = useState<string | null>(null);
  const queue = useRef<Promise<void>>(Promise.resolve());
  const latest = useRef(handlers);
  useLayoutEffect(() => {
    latest.current = handlers;
  });

  useEffect(() => {
    const onMessage = (event: MessageEvent) => {
      if (event.source === null) return;
      let found: { id: string; view: DesignView } | null = null;
      for (const [id, live] of frames.current) {
        if (live.frame.contentWindow === event.source) found = { id, view: live.view };
      }
      if (found === null) return;
      const { id, view } = found;
      const stillShown = () => frames.current.get(id)?.view.view_id === view.view_id;
      queue.current = queue.current.then(async () => {
        try {
          const message = await checkDesignMessage(view.view_id, event.data, toolActive);
          if (!stillShown()) return;
          const act = latest.current;
          if ("Ready" in message) {
            act.ready(id, view, message.Ready.fonts_ready);
          } else if ("StepBoxes" in message) {
            act.stepBoxes(id, view, message.StepBoxes);
          } else if ("StepClicked" in message) {
            act.stepClicked?.(id, message.StepClicked.step);
          } else if ("Missed" in message) {
            act.missed?.(id);
          } else if ("Hover" in message) {
            act.hover?.(id, view, message.Hover.bounds);
          } else if ("Pick" in message) {
            act.pick?.(id, view, message.Pick.pick);
          } else if ("Clear" in message) {
            act.clear?.(id, message.Clear.shift);
          } else if ("Boxes" in message) {
            act.boxes?.(id, view, message.Boxes.places);
          } else if ("Key" in message) {
            act.key?.(id, message.Key);
          }
        } catch (error: unknown) {
          // A message the core could not check is not acted on.
          if (stillShown())
            setFailure(`A message from a screen could not be checked: ${describeFailure(error)}`);
        }
      });
    };
    window.addEventListener("message", onMessage);
    return () => {
      window.removeEventListener("message", onMessage);
    };
  }, [frames, toolActive]);

  return {
    failure,
    dismissFailure: () => {
      setFailure(null);
    },
  };
}
