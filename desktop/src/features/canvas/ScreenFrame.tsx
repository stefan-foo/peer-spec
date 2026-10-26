import { useCallback, useEffect, useState } from "react";

import type { DesignView, ShownCanvasPicture } from "../../generated/bindings";
import { markDesignFrame } from "../reader/contentFrame";
import type { DesignScreen } from "./canvasModel";
import { useScreenView } from "./useScreenView";

/** What a live screen tells the canvas: its frame and view, or `null` for both once it stops. */
export type ScreenFrameReport = (
  id: string,
  frame: HTMLIFrameElement | null,
  view: DesignView | null,
) => void;

/**
 * One design screen on the canvas (SPEC-024 REQ-232.3, D41), drawn in the stage at its node's box:
 * the picture of its last render when it has one, and over it, while it runs live, its design in a
 * frame of the node's size under the frame's rules (`sandbox="allow-scripts"`, or empty when the
 * project is not trusted), at the screen's state (the node's fragment). A screen with neither shows
 * its box only; its caption above names it and its size. A cover over the frame hands the pointer
 * to the canvas, so dragging over it moves the canvas, except while it is `picking`: it then holds
 * Select, so an element of it can be a new step's start element (REQ-234.1) or a request's place
 * (REQ-232.5). Uncovering, not switching the frame's own pointer-events, lets the browser route the
 * next press into the frame's process at once.
 */
export function ScreenFrame({
  screen,
  live,
  picking = false,
  focused = false,
  trust,
  picture,
  onFrame,
  onLoaded,
}: {
  screen: DesignScreen;
  live: boolean;
  picking?: boolean;
  /** The screen is open in focus mode: the others fade (REQ-232.4). */
  focused?: boolean;
  trust: string | null;
  picture: ShownCanvasPicture | null;
  onFrame: ScreenFrameReport;
  /** The frame loaded its design (a frame without scripts sends no `Ready`). */
  onLoaded: (id: string) => void;
}) {
  const [pictureFailed, setPictureFailed] = useState<string | null>(null);
  const shownPicture = picture !== null && pictureFailed !== picture.url ? picture : null;
  return (
    <div
      className="canvas-screen"
      data-node-id={screen.id}
      data-live={live || undefined}
      data-picking={picking || undefined}
      data-focused={focused || undefined}
      style={{ left: screen.box.x, top: screen.box.y, width: screen.box.width, height: screen.box.height }}
    >
      {shownPicture !== null && (
        <img
          className="canvas-screen-picture"
          src={shownPicture.url}
          alt=""
          draggable={false}
          onError={() => {
            // An evicted picture: the box shows until the screen is captured again.
            setPictureFailed(shownPicture.url);
          }}
        />
      )}
      {live && <LiveScreen screen={screen} trust={trust} onFrame={onFrame} onLoaded={onLoaded} />}
      {live && !picking && <div className="canvas-screen-cover" />}
    </div>
  );
}

/**
 * The live frame of a screen with its registered view at the node's size; mounted only while the
 * screen runs live on the canvas, or while Play shows it.
 */
export function LiveScreen({
  screen,
  trust,
  onFrame,
  onLoaded,
}: {
  screen: DesignScreen;
  trust: string | null;
  onFrame: ScreenFrameReport;
  onLoaded: (id: string) => void;
}) {
  const { view, failure, frameLoaded } = useScreenView({
    specificationId: screen.specificationId,
    path: screen.file,
    revision: screen.revision,
    proposal: screen.proposal ?? null,
    trust,
  });
  const [frame, setFrame] = useState<HTMLIFrameElement | null>(null);
  const frameRef = useCallback((node: HTMLIFrameElement | null) => {
    setFrame(node);
    if (node?.contentWindow) markDesignFrame(node.contentWindow);
  }, []);
  const id = screen.id;
  useEffect(() => {
    onFrame(id, frame, frame === null ? null : view);
    return () => {
      onFrame(id, null, null);
    };
  }, [id, frame, view, onFrame]);
  if (failure !== null) {
    return (
      <p className="canvas-screen-failure" role="status">
        Couldn’t show the screen: {failure}
      </p>
    );
  }
  if (view === null) return null;
  return (
    <iframe
      key={view.view_id}
      ref={frameRef}
      className="canvas-screen-frame"
      title={screen.state === null ? screen.name : `${screen.name}, ${screen.state}`}
      src={screen.state === null ? view.url : `${view.url}#${screen.state}`}
      sandbox={view.scripts ? "allow-scripts" : ""}
      referrerPolicy="no-referrer"
      tabIndex={-1}
      width={screen.box.width}
      height={screen.box.height}
      onLoad={() => {
        frameLoaded();
        onLoaded(id);
      }}
    />
  );
}
