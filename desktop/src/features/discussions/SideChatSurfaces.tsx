import {
  type CSSProperties,
  type KeyboardEvent,
  type ReactElement,
  type ReactNode,
  useLayoutEffect,
  useRef,
} from "react";
import { createPortal } from "react-dom";

import { type RegionSide, oppositeSide } from "../../app/windowLayout";
import { enter } from "./enterMotion";
import { SideChatResizeHandle } from "./SideChatResizeHandle";
import {
  type Area,
  type SideChatSize,
  clampSideChatSize,
  largestSideChatSize,
  minimumSideChatSize,
} from "./sideChatModel";

/**
 * Escape in a side chat closes it (or, stacked, goes back to its parent). The key is taken only when
 * nothing inside used it (a menu, the reply box or the composer's own Escape set `defaultPrevented`), so a
 * panel around the side chat never also leaves its thread.
 */
export function closeOnEscape(event: KeyboardEvent<HTMLElement>, close: () => void): void {
  if (
    event.defaultPrevented ||
    event.key !== "Escape" ||
    event.ctrlKey ||
    event.altKey ||
    event.metaKey ||
    event.shiftKey ||
    event.nativeEvent.isComposing
  )
    return;
  if (event.target instanceof Element && event.target.closest("dialog, [popover]") !== null) return;
  event.preventDefault();
  close();
}

/** Where a card hangs: beside the discussions panel (portaled into the shell) or inside a discussion window. */
export type CardPlacement =
  /** `inset` is measured from the body edge on the panel's side. */
  | { host: "panel"; container: HTMLElement; side: RegionSide; inset: number; bottom: number; area: Area }
  | { host: "window"; area: Area };

/**
 * The side chat as a small floating card (SPEC-033 REQ-254.1): rounded on every side with the floating
 * shadow, never attached to an edge. Beside the panel it floats over the document 8 px from the panel
 * with its bottom on the panel's bottom; in a discussion window it floats at the right with 12 px insets.
 * Its outer edge and its top edge resize it, growing away from the panel; the size is the device's
 * preference, committed when a drag ends. It slides in from the panel side (a fade under Reduce
 * Motion). `children` is the side chat's thread, whose bar offers only the menu and Close side chat.
 */
export function SideChatCard({
  placement,
  size,
  onResize,
  onClose,
  children,
}: {
  placement: CardPlacement;
  size: SideChatSize;
  onResize: (size: SideChatSize) => void;
  onClose: () => void;
  children: ReactNode;
}): ReactElement {
  const card = useRef<HTMLDivElement>(null);
  const fitted = clampSideChatSize(size, placement.area);
  const largest = largestSideChatSize(placement.area);
  const side = placement.host === "panel" ? placement.side : "right";
  const initialSide = useRef(side);
  useLayoutEffect(() => {
    if (card.current !== null) enter(card.current, initialSide.current);
  }, []);
  const style: CSSProperties & Record<string, string | number> = {
    "--side-chat-width": `${String(fitted.width)}px`,
    "--side-chat-height": `${String(fitted.height)}px`,
    ...(placement.host === "panel" ? { [placement.side]: placement.inset, bottom: placement.bottom } : {}),
  };
  const element = (
    <div
      ref={card}
      className="side-chat-card"
      data-host={placement.host}
      role="region"
      aria-label="Side chat"
      style={style}
      onKeyDown={(event) => {
        closeOnEscape(event, onClose);
      }}
    >
      <SideChatResizeHandle
        edge="outer"
        outward={oppositeSide(side)}
        label="Side chat width"
        value={fitted.width}
        minimum={minimumSideChatSize.width}
        maximum={largest.width}
        property="--side-chat-width"
        target={card}
        onCommit={(width) => {
          onResize({ width, height: fitted.height });
        }}
      />
      <SideChatResizeHandle
        edge="top"
        label="Side chat height"
        value={fitted.height}
        minimum={minimumSideChatSize.height}
        maximum={largest.height}
        property="--side-chat-height"
        target={card}
        onCommit={(height) => {
          onResize({ width: fitted.width, height });
        }}
      />
      {children}
    </div>
  );
  return placement.host === "panel" ? createPortal(element, placement.container) : element;
}

/**
 * The side chat in the expanded browser (REQ-254.1): a full-height column in the empty margin right of
 * the centred reading column, so it covers nothing. Its width is the device's side chat width, resized
 * from its outer edge; the layout narrows the reading column when the margin is too narrow.
 */
export function SideChatColumn({
  width,
  maximumWidth,
  onResize,
  onClose,
  children,
}: {
  width: number;
  maximumWidth: number;
  onResize: (width: number) => void;
  onClose: () => void;
  children: ReactNode;
}): ReactElement {
  const column = useRef<HTMLDivElement>(null);
  return (
    <div
      ref={column}
      className="side-chat-column"
      role="region"
      aria-label="Side chat"
      style={{ "--side-chat-width": `${String(width)}px` } as CSSProperties}
      onKeyDown={(event) => {
        closeOnEscape(event, onClose);
      }}
    >
      <SideChatResizeHandle
        edge="outer"
        label="Side chat width"
        value={width}
        minimum={minimumSideChatSize.width}
        maximum={maximumWidth}
        property="--side-chat-width"
        target={column}
        onCommit={onResize}
      />
      {children}
    </div>
  );
}
