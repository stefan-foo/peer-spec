import { type RefObject, useCallback, useLayoutEffect, useRef, useState } from "react";

import { runForwardedShortcut } from "../../app/appCommands";
import { focusNextRegion } from "../../app/regionCycle";
import type { DesignLink, DesignMessage, DesignView } from "../../generated/bindings";
import { type DesignTool, postToDesignFrame } from "../../ipc/design";
import { type DrawnBox, type FramePoint, drawnBox, elementOf } from "./designSelection";
import { type PlaceReports, reportsOf } from "./PlaceOverlay";
import { type FrameArrival, useCheckedFrameMessages } from "./useCheckedFrameMessages";
import type { DesignSelectionControls } from "./useDesignSelection";

/** The keys of the tools that arrive with later increments (Play). */
const futureToolKeys: ReadonlySet<string> = new Set(["p", "Enter"]);

/** `[` selects the parent of the selected element, `]` its first child (REQ-179.1). */
export function relativeDirection(key: string): "parent" | "child" | null {
  if (key === "[") return "parent";
  return key === "]" ? "child" : null;
}

/**
 * Whether the person is acting in `frame` right now: the frame holds the keyboard focus and a key
 * press or click is recent. A design's script can post any message, but it cannot give itself the
 * focus or a user activation, so a forged `key` or `link` message never runs an application
 * command or navigates the application (SPEC-024 D50). A webview without `userActivation` is
 * treated as having no gesture.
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
  toggleSelect: () => void;
  /** A or R: chooses the pointing tool (a point or an area), or leaves it (REQ-178.1, SPEC-034 D8). */
  toggleArea: () => void;
  cancelReattach: () => void;
  refreshAccounting: () => void;
  /** A clicked link, when the person did the clicking. */
  openLink: (link: DesignLink) => void;
  /** The shell F6 moves between the regions of. */
  shell: () => HTMLElement | null;
  /**
   * Names the design shown (its specification and path). A frame that reloads the same design is
   * scrolled back to where the person left it; a frame of another design starts at the top.
   */
  scrollKey: string;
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
 * A point pointed at with the pointing tool asks the frame for the element under it (`pickAt`); the
 * pick that answers drops the pin, and a clear that answers (nothing with a place there) drops none.
 * Returns the hover box, what the frame reported about its places, `[`/`]` as a request to the frame
 * and `pointAt`.
 */
export function useDesignFrameMessages(
  frame: RefObject<HTMLIFrameElement | null>,
  shown: RefObject<{ view: DesignView } | null>,
  state: FrameMessageState,
) {
  const [hover, setHover] = useState<DrawnBox | null>(null);
  const [reports, setReports] = useState<PlaceReports>(new Map());
  // Where the person scrolled the design last, as the probe reports it (it does so once asked with `scrollTo`).
  const scrolled = useRef<{ key: string; x: number; y: number } | null>(null);
  // What a message is acted on with is the latest at the time it is acted on.
  const latest = useRef(state);
  useLayoutEffect(() => {
    latest.current = state;
  });

  // The points asked about, oldest first: the frame answers each `pickAt` with one pick or clear, in order.
  const pendingPoints = useRef<{ point: FramePoint; view: string | null }[]>([]);
  /** A click with the pointing tool at `point` (the frame's CSS pixels): asks the frame what is under it. */
  const pointAt = useCallback(
    (point: FramePoint) => {
      const target = frame.current?.contentWindow;
      if (target === null || target === undefined) return;
      pendingPoints.current.push({ point, view: shown.current?.view.view_id ?? null });
      postToDesignFrame(target, { name: "pickAt", payload: point });
    },
    [frame, shown],
  );
  /** The point the next pick or clear answers, if it answers one of this view. */
  const answeredPoint = (): FramePoint | null => {
    const asked = pendingPoints.current.shift();
    return asked !== undefined && asked.view === (shown.current?.view.view_id ?? null) ? asked.point : null;
  };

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

  const apply = (message: DesignMessage, acting: boolean) => {
      const now = latest.current;
      if ("Ready" in message) {
        // A newly loaded design (another revision, say after Remove) has not reported a hover yet,
        // and answers no point asked of the one before.
        setHover(null);
        pendingPoints.current = [];
        now.refreshAccounting();
        now.syncFrame();
        const target = frame.current?.contentWindow;
        if (target !== null && target !== undefined) {
          // Asking once makes the probe report the scroll position; another design starts at the top.
          const kept = scrolled.current?.key === now.scrollKey ? scrolled.current : null;
          postToDesignFrame(target, { name: "scrollTo", payload: { x: kept?.x ?? 0, y: kept?.y ?? 0 } });
        }
        now.frameReady();
      } else if ("Scroll" in message) {
        const { x, y } = message.Scroll;
        if (x !== null && y !== null) scrolled.current = { key: now.scrollKey, x, y };
      } else if ("Blocked" in message) {
        now.refreshAccounting();
      } else if ("Link" in message) {
        // A design cannot move the application to another document by itself.
        if (acting || !("Design" in message.Link.link)) now.openLink(message.Link.link);
      } else if ("Hover" in message) {
        setHover(now.tool === "select" ? drawnBox(message.Hover.bounds) : null);
      } else if ("Pick" in message) {
        const point = now.tool === "inert" ? answeredPoint() : null;
        if (point !== null) now.selection.selectPoint(message.Pick.pick, point);
        else now.selection.pick(message.Pick.pick, now.restoredPick(message.Pick.pick.offset));
      } else if ("Clear" in message) {
        // Nothing with a place under a point: no pin, and the selection stays.
        if (now.tool === "inert" ? answeredPoint() === null : true) now.selection.clear(message.Clear.shift);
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
        } else if (plain && key.key.toLowerCase() === "v") {
          if (now.designMode && now.canComment) now.toggleSelect();
        } else if (plain && (key.key.toLowerCase() === "r" || key.key.toLowerCase() === "a")) {
          if (now.designMode && now.canComment) now.toggleArea();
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

  const { failure, dismissFailure } = useCheckedFrameMessages<FrameArrival & { acting: boolean }>({
    arrive: (source) => {
      const viewId = shown.current?.view.view_id;
      if (viewId === undefined || source !== frame.current?.contentWindow) return null;
      return {
        key: viewId,
        viewId,
        toolActive: latest.current.tool !== "none",
        acting: personIsActingIn(frame.current),
      };
    },
    isCurrent: (arrival) => shown.current?.view.view_id === arrival.viewId,
    apply: (arrival, message) => {
      apply(message, arrival.acting);
    },
    failureText: "A message from the design could not be checked",
  });

  return { hover, reports, moveSelection, pointAt, failure, dismissFailure };
}
