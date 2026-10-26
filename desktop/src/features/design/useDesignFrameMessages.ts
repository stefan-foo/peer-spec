import { type RefObject, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";

import { runForwardedShortcut } from "../../app/appCommands";
import { focusNextRegion } from "../../app/regionCycle";
import type { DesignLink, DesignMessage, DesignView, PlaceBounds } from "../../generated/bindings";
import { type DesignTool, checkDesignMessage, postToDesignFrame } from "../../ipc/design";
import { describeFailure } from "../../ipc/host";
import { type DrawnBox, drawnBox, elementOf } from "./designSelection";
import type { PlaceReports } from "./PlaceOverlay";
import type { DesignSelectionControls } from "./useDesignSelection";

/** The keys of the tools that arrive with later increments (Play). */
const futureToolKeys: ReadonlySet<string> = new Set(["p", "Enter"]);

/** `[` selects the parent of the selected element, `]` its first child (REQ-179.1). */
export function relativeDirection(key: string): "parent" | "child" | null {
  if (key === "[") return "parent";
  return key === "]" ? "child" : null;
}

/** What the frame reported about its places, by the offset of each. */
function reportsOf(places: readonly PlaceBounds[]): PlaceReports {
  return new Map(
    places.map((place) => [place.offset, { bounds: place.bounds, visible: place.visible, styles: place.styles }]),
  );
}

/**
 * Whether the person is acting in `frame` right now: the frame holds the keyboard focus and a key
 * press or click is recent. A design's script can post any message, but it cannot give itself the
 * focus or a user activation, so a forged `key` or `link` message never runs an application
 * command or navigates the application (SPEC-024 D50). A webview without `userActivation` is
 * treated as having no gesture.
 */
export function personIsActingIn(frame: HTMLIFrameElement | null): boolean {
  const activation = (navigator as { userActivation?: { isActive: boolean } }).userActivation;
  return frame !== null && document.activeElement === frame && activation?.isActive === true;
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
  /** R: chooses the Area tool, or leaves it (REQ-178.1). */
  toggleArea: () => void;
  cancelReattach: () => void;
  refreshAccounting: () => void;
  /** A clicked link, when the person did the clicking. */
  openLink: (link: DesignLink) => void;
  /** The shell F6 moves between the regions of. */
  shell: () => HTMLElement | null;
}

/**
 * The frame's side of the conversation (SPEC-024 design §6, §24): listens for messages from the
 * design's frame only, has the core check each one (`check_design_message`) in the order they
 * arrived, and acts on the view state that comes back: hover, pick and clear drive the selection,
 * boxes feed the overlay, and keys the design forwarded run the application's shortcuts, except
 * those the core drops because a design's script could forge them (keys that write, quit or open a
 * dialog, D50). A key or a link is acted on only while the person is acting in the frame
 * ({@link personIsActingIn}).
 * Returns the hover box, what the frame reported about its places, and `[`/`]` as a request to the frame.
 */
export function useDesignFrameMessages(
  frame: RefObject<HTMLIFrameElement | null>,
  shown: RefObject<{ view: DesignView } | null>,
  state: FrameMessageState,
) {
  const [hover, setHover] = useState<DrawnBox | null>(null);
  const [reports, setReports] = useState<PlaceReports>(new Map());
  const [failure, setFailure] = useState<string | null>(null);
  // What a message is acted on with is the latest at the time it is acted on.
  const latest = useRef(state);
  useLayoutEffect(() => {
    latest.current = state;
  });
  // The core's verdicts are applied in the order the messages arrived, not the order they resolve.
  const queue = useRef<Promise<void>>(Promise.resolve());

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

  useEffect(() => {
    const apply = (message: DesignMessage, acting: boolean) => {
      const now = latest.current;
      if ("Ready" in message) {
        // A newly loaded design (another revision, say after Remove) has not reported a hover yet.
        setHover(null);
        now.refreshAccounting();
        now.syncFrame();
        now.frameReady();
      } else if ("Blocked" in message) {
        now.refreshAccounting();
      } else if ("Link" in message) {
        // A design cannot move the application to another document by itself.
        if (acting || !("Design" in message.Link.link)) now.openLink(message.Link.link);
      } else if ("Hover" in message) {
        setHover(now.tool === "select" ? drawnBox(message.Hover.bounds) : null);
      } else if ("Pick" in message) {
        now.selection.pick(message.Pick.pick, now.restoredPick(message.Pick.pick.offset));
      } else if ("Clear" in message) {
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
        } else if (plain && key.key.toLowerCase() === "v") {
          if (now.designMode && now.canComment) now.toggleSelect();
        } else if (plain && key.key.toLowerCase() === "r") {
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

    const onMessage = (event: MessageEvent) => {
      const viewId = shown.current?.view.view_id;
      if (viewId === undefined || event.source === null || event.source !== frame.current?.contentWindow) return;
      const toolActive = latest.current.tool !== "none";
      const acting = personIsActingIn(frame.current);
      queue.current = queue.current.then(async () => {
        try {
          const message = await checkDesignMessage(viewId, event.data, toolActive);
          if (shown.current?.view.view_id === viewId) apply(message, acting);
        } catch (error: unknown) {
          if (shown.current?.view.view_id === viewId) {
            setFailure(`A message from the design could not be checked: ${describeFailure(error)}`);
          }
        }
      });
    };
    window.addEventListener("message", onMessage);
    return () => {
      window.removeEventListener("message", onMessage);
    };
  }, [frame, shown, moveSelection]);

  const dismissFailure = useCallback(() => {
    setFailure(null);
  }, []);

  return { hover, reports, moveSelection, failure, dismissFailure };
}
