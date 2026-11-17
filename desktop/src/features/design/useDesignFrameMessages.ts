import { type RefObject, useCallback, useLayoutEffect, useRef, useState } from "react";

import { runForwardedShortcut } from "../../app/appCommands";
import { focusNextRegion } from "../../app/regionCycle";
import type { DesignLink, DesignMessage, DesignView } from "../../generated/bindings";
import { type DesignTool, postToDesignFrame } from "../../ipc/design";
import type { DesignBarTool } from "./BarToolGroup";
import { type DrawnBox, drawnBox, elementOf } from "./designSelection";
import { type HoverMark, type PlaceReports, hoverMarkOf, reportsOf } from "./PlaceOverlay";
import { type FrameArrival, useCheckedFrameMessages } from "./useCheckedFrameMessages";
import type { DesignSelectionControls } from "./useDesignSelection";

/** The keys that choose Point: V, and A and R, which chose pointing and Area before (SPEC-034 D8). */
export const pointKeys: ReadonlySet<string> = new Set(["v", "a", "r"]);

/** The keys of the tools that arrive with later increments (Play). */
const futureToolKeys: ReadonlySet<string> = new Set(["p", "Enter"]);

/** `[` selects the parent of the selected element, `]` its first child (REQ-179.1). */
export function relativeDirection(key: string): "parent" | "child" | null {
  if (key === "[") return "parent";
  return key === "]" ? "child" : null;
}

/**
 * Whether the person is acting in `frame` right now: the frame holds the keyboard focus and a key
 * press or click is recent. A design's script can post any message, so the reader requires focus
 * and user activation before acting on a forwarded key or following a checked link (SPEC-024 D50).
 * A webview without `userActivation` is treated as having no gesture.
 */
export function personIsActingIn(frame: HTMLIFrameElement | null): boolean {
  return frame !== null && document.activeElement === frame && personJustActed();
}

/**
 * Whether a key press or click of the person is recent (a transient user activation, which a click
 * in a frame gives this window too). A design's script cannot give itself one. Clicks in a frame
 * holding a tool keep the focus where it was (the probe prevents the default of the press), so a
 * click's message is checked with this rather than {@link personIsActingIn}.
 */
export function personJustActed(): boolean {
  const activation = (navigator as { userActivation?: { isActive: boolean } }).userActivation;
  return activation?.isActive === true;
}

/** What the handler needs of the surface, as it is at the time of a message. */
export interface FrameMessageState {
  tool: DesignTool;
  /** Point can draw areas. Reattachment uses the frame's select tool to pick an element. */
  pointing: boolean;
  selection: DesignSelectionControls;
  designMode: boolean;
  canComment: boolean;
  /** Sends the tool and the places to a frame that just reported `Ready`. */
  syncFrame: () => void;
  /** The frame just reported `Ready`, after `syncFrame`: an own change may select its element again. */
  frameReady: () => void;
  /** Whether a pick of `offset` answers `frameReady`'s request rather than a click. */
  restoredPick: (offset: number) => boolean;
  /** An Escape the frame forwarded when nothing is selected; the reader decides what it ends. */
  onEscape: () => void;
  /** V (A and R too) toggles Point (REQ-178.1, SPEC-034 D8). */
  toggleTool: (tool: DesignBarTool) => void;
  cancelReattach: () => void;
  refreshAccounting: () => void;
  /** A clicked link, when the person did the clicking. */
  openLink: (link: DesignLink) => void;
  /** A fragment the browser scrolls to when the linked design first loads. */
  linkedFragment: string | null;
  /** The shell F6 moves between the regions of. */
  shell: () => HTMLElement | null;
  /**
   * Names the design shown (its specification and path). A frame that reloads the same design is
   * scrolled back to where the person left it; a frame of another design starts at the top.
   */
  scrollKey: string;
}

/** The tool and user gesture in effect when the message arrived. */
interface DesignFrameArrival extends FrameArrival {
  toolGeneration: number;
  acting: boolean;
  justActed: boolean;
}

/**
 * The frame's side of the conversation (SPEC-024 design §6, §24): listens for messages from the
 * design's frame only, has the core check each one (`check_design_message`) in the order they
 * arrived, and acts on the view state that comes back: hover, pick and clear drive the selection,
 * boxes feed the overlay, and keys the design forwarded run the application's shortcuts, except
 * those the core drops because a design's script could forge them (keys that write, quit or open a
 * dialog, D50). A key or a link is acted on only while the person is acting in the frame
 * ({@link personIsActingIn}).
 * The frame's scroll position is kept per design: every reload of the same design (an own change,
 * Tweaks, Undo, a flipped variation, a result arriving or kept) gets it back after `Ready`.
 * A drag with Point draws an area in the frame (`Drag`): the rectangle being dragged is drawn above
 * the frame and the released one is kept as an area place when the person just acted
 * ({@link personJustActed}); a cancelled drag only clears the rectangle. Returns the hover (the element and its
 * component), the area being drawn, what the frame reported about its places and `[`/`]` as a
 * request to the frame.
 */
export function useDesignFrameMessages(
  frame: RefObject<HTMLIFrameElement | null>,
  shown: RefObject<{ view: DesignView } | null>,
  state: FrameMessageState,
) {
  const [hover, setHover] = useState<HoverMark | null>(null);
  const [drawing, setDrawing] = useState<DrawnBox | null>(null);
  const [reports, setReports] = useState<PlaceReports>(new Map());
  const toolGeneration = useRef(0);
  useLayoutEffect(() => {
    // A checked reply from an earlier tool session may arrive after Point is turned on again.
    toolGeneration.current += 1;
    setHover(null);
    setDrawing(null);
  }, [state.tool, state.pointing, state.designMode]);
  // Where the person scrolled the design last, as the probe reports it (it does so once asked with `scrollTo`).
  const scrolled = useRef<{ key: string; x: number; y: number } | null>(null);
  // What a message is acted on with is the latest at the time it is acted on.
  const latest = useRef(state);
  useLayoutEffect(() => {
    latest.current = state;
  });

  /** `[` or `]`: asks the frame for the parent or first child of the selected element. */
  const moveSelection = useCallback(
    (key: string) => {
      const target = frame.current?.contentWindow;
      const open = latest.current.selection.selection;
      const element = open === null ? null : elementOf(open.place);
      const direction = relativeDirection(key);
      // An area or a whole screen has no parent or child element.
      if (target === null || target === undefined || element === null || direction === null) return;
      postToDesignFrame(target, { name: "selectRelative", payload: { offset: element.offset, direction } });
    },
    [frame],
  );

  const apply = (arrival: DesignFrameArrival, message: DesignMessage) => {
      const now = latest.current;
      const { acting, justActed } = arrival;
      const currentTool = arrival.toolActive && arrival.toolGeneration === toolGeneration.current;
      if ("Ready" in message) {
        // A newly loaded design (another revision, say after Remove) has not reported a hover or a drag yet.
        setHover(null);
        setDrawing(null);
        now.refreshAccounting();
        now.syncFrame();
        const target = frame.current?.contentWindow;
        if (target !== null && target !== undefined) {
          // A linked fragment has a browser-chosen initial position. Restore only a position
          // previously reported by that design, or initialize scroll reporting on a plain load.
          const kept = scrolled.current?.key === now.scrollKey ? scrolled.current : null;
          if (kept !== null || now.linkedFragment === null) {
            postToDesignFrame(target, { name: "scrollTo", payload: { x: kept?.x ?? 0, y: kept?.y ?? 0 } });
          }
        }
        now.frameReady();
      } else if ("Scroll" in message) {
        const { x, y } = message.Scroll;
        if (x !== null && y !== null) {
          const previous = scrolled.current?.key === now.scrollKey ? scrolled.current : null;
          scrolled.current = { key: now.scrollKey, x, y };
          // An area belongs to the viewport it was drawn in. Closing keeps the draft and tray.
          if (x !== (previous?.x ?? 0) || y !== (previous?.y ?? 0)) {
            now.selection.clearArea();
          }
        }
      } else if ("Blocked" in message) {
        now.refreshAccounting();
      } else if ("Link" in message) {
        if (acting && !arrival.toolActive && arrival.toolGeneration === toolGeneration.current) {
          now.openLink(message.Link.link);
        }
      } else if ("Hover" in message && currentTool) {
        const { bounds, component } = message.Hover;
        setHover(hoverMarkOf(drawnBox(bounds), component));
      } else if ("Drag" in message && currentTool && now.pointing) {
        const { area, done, cancelled } = message.Drag;
        const box = cancelled ? null : drawnBox(area);
        setDrawing(done ? null : box);
        // An area always adds to the request (SPEC-034 D8). A design's script can post a drawn area
        // too, but it cannot give itself a user activation: only a release the person just made keeps one.
        if (done && box !== null && justActed) now.selection.selectArea(box, true);
      } else if ("Pick" in message && currentTool) {
        now.selection.pick(message.Pick.pick, now.restoredPick(message.Pick.pick.offset));
      } else if ("Clear" in message && currentTool) {
        now.selection.clear(message.Clear.shift);
      } else if ("Boxes" in message) {
        setReports(reportsOf(message.Boxes.places));
      } else if ("Key" in message && acting) {
        const key = message.Key;
        const plain = !key.control && !key.meta && !key.alt && !key.shift;
        if (key.key === "Escape") {
          if (now.selection.selection !== null) now.selection.cancel();
          else if (now.selection.reattachWaiting) now.cancelReattach();
          else now.onEscape();
        } else if (key.key === "F6") {
          const shell = now.shell();
          if (shell !== null) focusNextRegion(shell, key.shift ? -1 : 1);
        } else if (plain && pointKeys.has(key.key.toLowerCase())) {
          if (now.designMode && now.canComment) now.toggleTool("point");
        } else if (plain && relativeDirection(key.key) !== null) {
          moveSelection(key.key);
        } else if (plain && futureToolKeys.has(key.key)) {
          // The tools these keys choose arrive with their increments.
        } else {
          runForwardedShortcut({
            key: key.key,
            code: key.code,
            shiftKey: key.shift,
            altKey: key.alt,
            ctrlKey: key.control,
            metaKey: key.meta,
          });
        }
      }
      // Dropped and rejected messages, and keys nobody pressed, are acted on by nobody.
    };

  const { failure, dismissFailure } = useCheckedFrameMessages<DesignFrameArrival>({
    arrive: (source) => {
      const viewId = shown.current?.view.view_id;
      if (viewId === undefined || source !== frame.current?.contentWindow) return null;
      return {
        key: viewId,
        viewId,
        toolActive: latest.current.tool !== "none",
        toolGeneration: toolGeneration.current,
        acting: personIsActingIn(frame.current),
        justActed: personJustActed(),
      };
    },
    isCurrent: (arrival) => shown.current?.view.view_id === arrival.viewId,
    apply,
    failureText: "A message from the design could not be checked",
  });

  return { hover, drawing, reports, moveSelection, failure, dismissFailure };
}
