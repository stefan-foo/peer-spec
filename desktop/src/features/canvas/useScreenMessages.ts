import type { RefObject } from "react";

import type {
  DesignBounds,
  DesignLink,
  DesignMessage,
  DesignPick,
  DesignView,
  PlaceBounds,
} from "../../generated/bindings";
import { type FrameArrival, useCheckedFrameMessages } from "../design/useCheckedFrameMessages";
import { personIsActingIn, personJustActed } from "../design/useDesignFrameMessages";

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
  /**
   * Play: a click on the start element of `step` (`StepClicked`); the id is the frame's word.
   * `clicked`: the person had just clicked when the message arrived ({@link personJustActed}).
   */
  stepClicked?: (id: string, step: string, clicked: boolean) => void;
  /** Play: a click on nothing that starts a step (`Missed`). */
  missed?: (id: string) => void;
  /**
   * Play: a link of the design was clicked (`Link`), resolved by the core. `clicked`: the person had
   * just clicked when the message arrived ({@link personJustActed}).
   */
  link?: (id: string, link: DesignLink, clicked: boolean) => void;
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
  /**
   * A key the frame forwarded (Esc, F6, shortcuts; never a key that writes); `acting`: the person
   * was acting in the frame when the message arrived ({@link personIsActingIn}).
   */
  key?: (id: string, key: Extract<DesignMessage, { Key: unknown }>["Key"], acting: boolean) => void;
}

/** A screen's message as it arrived: the screen's node id, its view and whether the person acted in it. */
interface ScreenArrival extends FrameArrival {
  id: string;
  view: DesignView;
  acting: boolean;
  clicked: boolean;
}

/**
 * The frames' side of the canvas (SPEC-024 design §20): one listener for every live screen. A
 * message counts only when it comes from a live screen's window; the core checks each one for that
 * screen's view, in the order they arrived (`useCheckedFrameMessages`, which also drops floods).
 * The canvas acts on `Ready` and `StepBoxes` (blocked requests change nothing here) and, while
 * screens hold Select (`toolActive`: a step's start element, or places with the canvas's Select
 * tool), on `Hover`, `Pick`, `Clear` and `Boxes`; Play holds the `play` tool (`toolActive`) and also
 * acts on `StepClicked`, `Missed`, `Link` and forwarded keys. Returns why a message could not be
 * checked.
 */
export function useScreenMessages(
  frames: RefObject<LiveFrames>,
  handlers: ScreenMessageHandlers,
  toolActive = false,
) {
  return useCheckedFrameMessages<ScreenArrival>({
    arrive: (source) => {
      for (const [id, live] of frames.current) {
        if (live.frame.contentWindow === source) {
          return {
            key: id,
            viewId: live.view.view_id,
            toolActive,
            id,
            view: live.view,
            acting: personIsActingIn(live.frame),
            clicked: personJustActed(),
          };
        }
      }
      return null;
    },
    isCurrent: ({ id, viewId }) => frames.current.get(id)?.view.view_id === viewId,
    apply: ({ id, view, acting, clicked }, message) => {
      if ("Ready" in message) {
        handlers.ready(id, view, message.Ready.fonts_ready);
      } else if ("StepBoxes" in message) {
        handlers.stepBoxes(id, view, message.StepBoxes);
      } else if ("StepClicked" in message) {
        handlers.stepClicked?.(id, message.StepClicked.step, clicked);
      } else if ("Missed" in message) {
        handlers.missed?.(id);
      } else if ("Link" in message) {
        handlers.link?.(id, message.Link.link, clicked);
      } else if ("Hover" in message) {
        handlers.hover?.(id, view, message.Hover.bounds);
      } else if ("Pick" in message) {
        handlers.pick?.(id, view, message.Pick.pick);
      } else if ("Clear" in message) {
        handlers.clear?.(id, message.Clear.shift);
      } else if ("Boxes" in message) {
        handlers.boxes?.(id, view, message.Boxes.places);
      } else if ("Key" in message) {
        handlers.key?.(id, message.Key, acting);
      }
    },
    failureText: "A message from a screen could not be checked",
  });
}
