import {
  Fragment,
  type KeyboardEvent,
  type PointerEvent,
  type ReactElement,
  type ReactNode,
  useRef,
  useState,
} from "react";

import { type SplitOrientation, clampSize, sizeAfterDrag, sizeAfterKey } from "./splitMath";

import "./SplitView.css";

/** One pane of a {@link SplitView}. */
export interface SplitPaneSpec {
  /** Stable identifier; also the key of the size reported by `onResize`. */
  id: string;
  /** Names the pane for its divider, for example "Projects sidebar". */
  label: string;
  /**
   * The initial size in pixels. A pane with a default size is resizable; exactly the panes
   * without one share the remaining space (one flexible pane per split).
   */
  defaultSize?: number;
  minSize: number;
  maxSize?: number;
  /**
   * Hides a resizable pane and its divider without unmounting it, so its content keeps its state
   * (scroll position, expansion, search) and its size comes back when it is shown again.
   */
  collapsed?: boolean;
  content: ReactNode;
}

/** Props of {@link SplitView}. */
export interface SplitViewProps {
  orientation: SplitOrientation;
  /** Two or more panes in order; exactly one has no `defaultSize`. */
  panes: ReadonlyArray<SplitPaneSpec>;
  /** Called with the pane id and its new size after each resize. */
  onResize?: (paneId: string, size: number) => void;
}

/** A divider and the pane it resizes. */
interface Divider {
  pane: SplitPaneSpec;
  /** 1 when the controlled pane precedes the divider, -1 when it follows it. */
  direction: 1 | -1;
}

/**
 * Resizable panes separated by dividers, as in the native split view: the sidebar, the reader and
 * the inspector. Each divider is a keyboard-focusable ARIA separator (arrow keys resize, Shift for
 * larger steps, Home and End for the limits, Enter or double-click restore the default) and also
 * drags with a pointer. The flexible pane absorbs the window size; resized panes keep their size.
 */
export function SplitView({ orientation, panes, onResize }: SplitViewProps): ReactElement {
  const [sizes, setSizes] = useState<Readonly<Record<string, number>>>({});
  const drag = useRef<{ startPosition: number; startSize: number } | undefined>(undefined);
  // While a divider is dragged the text under the pointer must not get selected.
  const [dragging, setDragging] = useState(false);

  const sizeOf = (pane: SplitPaneSpec): number | undefined =>
    pane.defaultSize === undefined
      ? undefined
      : clampSize(sizes[pane.id] ?? pane.defaultSize, pane.minSize, pane.maxSize);

  const setSize = (pane: SplitPaneSpec, size: number): void => {
    setSizes((current) => ({ ...current, [pane.id]: size }));
    onResize?.(pane.id, size);
  };

  const dividerFor = (index: number): Divider => {
    const before = panes[index];
    const after = panes[index + 1];
    if (before === undefined || after === undefined) throw new Error("SplitView divider index out of range.");
    return before.defaultSize === undefined ? { pane: after, direction: -1 } : { pane: before, direction: 1 };
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>, divider: Divider): void => {
    const size = sizeOf(divider.pane);
    if (size === undefined || divider.pane.defaultSize === undefined) return;
    const next = sizeAfterKey({
      key: event.key,
      shiftKey: event.shiftKey,
      orientation,
      direction: divider.direction,
      size,
      min: divider.pane.minSize,
      max: divider.pane.maxSize,
      defaultSize: divider.pane.defaultSize,
    });
    if (next === undefined) return;
    event.preventDefault();
    if (next !== size) setSize(divider.pane, next);
  };

  const position = (event: PointerEvent<HTMLDivElement>): number =>
    orientation === "horizontal" ? event.clientX : event.clientY;

  const handlePointerDown = (event: PointerEvent<HTMLDivElement>, divider: Divider): void => {
    const size = sizeOf(divider.pane);
    if (size === undefined || event.button !== 0) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    drag.current = { startPosition: position(event), startSize: size };
    setDragging(true);
  };

  const handlePointerMove = (event: PointerEvent<HTMLDivElement>, divider: Divider): void => {
    if (drag.current === undefined) return;
    setSize(
      divider.pane,
      sizeAfterDrag({
        startSize: drag.current.startSize,
        delta: position(event) - drag.current.startPosition,
        direction: divider.direction,
        min: divider.pane.minSize,
        max: divider.pane.maxSize,
      }),
    );
  };

  const endDrag = (): void => {
    drag.current = undefined;
    setDragging(false);
  };

  const resetSize = (divider: Divider): void => {
    if (divider.pane.defaultSize === undefined) return;
    setSize(divider.pane, clampSize(divider.pane.defaultSize, divider.pane.minSize, divider.pane.maxSize));
  };

  const flexibleCount = panes.filter((pane) => pane.defaultSize === undefined).length;
  if (panes.length < 2 || flexibleCount !== 1) {
    throw new Error("SplitView needs at least two panes and exactly one pane without a defaultSize.");
  }

  const cssProperty = orientation === "horizontal" ? "minWidth" : "minHeight";

  return (
    <div className="ps-split" data-orientation={orientation} data-dragging={dragging || undefined}>
      {panes.map((pane, index) => {
        const size = sizeOf(pane);
        const next = panes[index + 1];
        const divider =
          next === undefined || pane.collapsed === true || next.collapsed === true
            ? undefined
            : dividerFor(index);
        const dividerSize = divider === undefined ? undefined : sizeOf(divider.pane);
        return (
          <Fragment key={pane.id}>
            <div
              id={`ps-split-pane-${pane.id}`}
              className="ps-split-pane"
              data-flexible={size === undefined}
              hidden={pane.collapsed === true}
              style={{ [cssProperty]: pane.minSize, ...(size === undefined ? {} : { flexBasis: size }) }}
            >
              {pane.content}
            </div>
            {divider === undefined || dividerSize === undefined ? null : (
              <div
                role="separator"
                tabIndex={0}
                aria-label={`Resize ${divider.pane.label.toLowerCase()}`}
                aria-orientation={orientation === "horizontal" ? "vertical" : "horizontal"}
                aria-controls={`ps-split-pane-${divider.pane.id}`}
                aria-valuenow={dividerSize}
                aria-valuemin={divider.pane.minSize}
                {...(divider.pane.maxSize === undefined ? {} : { "aria-valuemax": divider.pane.maxSize })}
                className="ps-split-divider"
                onKeyDown={(event) => {
                  handleKeyDown(event, divider);
                }}
                onPointerDown={(event) => {
                  handlePointerDown(event, divider);
                }}
                onPointerMove={(event) => {
                  handlePointerMove(event, divider);
                }}
                onPointerUp={endDrag}
                onPointerCancel={endDrag}
                onDoubleClick={() => {
                  resetSize(divider);
                }}
              />
            )}
          </Fragment>
        );
      })}
    </div>
  );
}
