import {
  type PointerEvent,
  type RefObject,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { entityKeys } from "../../app/entityCache";
import { useWorkbenchData } from "../../app/workbenchData";
import type {
  ArrangeEdit,
  DesignBounds,
  DesignEditElement,
  DesignPick,
  OwnChangeReceipt,
} from "../../generated/bindings";
import { arrangeCanvas } from "../../ipc/canvas";
import { failureCode } from "../../ipc/host";
import { ownChangeFailure } from "../design/ownChangeFailure";
import {
  type ArrangeDraft,
  displaced,
  dragThreshold,
  draftChanges,
  draftEdits,
  movedNodes,
  nodeAt,
  resizedSize,
} from "./canvasArrange";
import type { Point, StageTransform } from "./canvasGeometry";
import type { CanvasModel } from "./canvasModel";

/** The element a new step starts from: picked on the selected screen at that screen's revision. */
export interface StepStartPick {
  screen: string;
  revision: string;
  element: DesignEditElement;
  /** Its box in the screen's frame, where the step handle sits. */
  bounds: DesignBounds;
}

/** A step being dragged from a screen's round handle, in stage coordinates (CSS pixels). */
export interface StepDrag {
  from: string;
  start: StepStartPick | null;
  origin: Point;
  pointer: Point;
  /** The screen under the pointer the step would end at, or `null`. */
  target: string | null;
}

/** What is selected for arranging: nodes of the canvas file, or one step. */
interface ArrangeSelection {
  nodes: ReadonlySet<string>;
  step: string | null;
}

const nothingSelected: ArrangeSelection = { nodes: new Set(), step: null };

/**
 * Follows one pointer from a press on a label or handle until it is released, on the window so
 * the drag survives leaving the element (the pointer is captured too, so a screen's frame under it
 * does not take it). `onMove` gets the travel in CSS pixels once it passed the drag threshold;
 * `onEnd` whether it became a drag (`false` for a click) and whether it was cancelled. Returns
 * a function that ends it now, as cancelled; ending it again does nothing.
 */
function follow(
  event: PointerEvent,
  onMove: (dx: number, dy: number, at: globalThis.PointerEvent) => void,
  onEnd: (dragged: boolean, cancelled: boolean) => void,
): () => void {
  const pointer = event.pointerId;
  const startX = event.clientX;
  const startY = event.clientY;
  const element = event.currentTarget;
  element.setPointerCapture(pointer);
  let dragged = false;
  const move = (at: globalThis.PointerEvent) => {
    if (at.pointerId !== pointer) return;
    const dx = at.clientX - startX;
    const dy = at.clientY - startY;
    if (!dragged && Math.hypot(dx, dy) < dragThreshold) return;
    dragged = true;
    onMove(dx, dy, at);
  };
  let ended = false;
  const finish = (cancelled: boolean) => {
    if (ended) return;
    ended = true;
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", end);
    window.removeEventListener("pointercancel", end);
    if (element.hasPointerCapture(pointer)) element.releasePointerCapture(pointer);
    onEnd(dragged, cancelled);
  };
  const end = (at: globalThis.PointerEvent) => {
    if (at.pointerId === pointer) finish(at.type === "pointercancel");
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", end);
  window.addEventListener("pointercancel", end);
  return () => {
    finish(true);
  };
}

/**
 * Arranging one canvas (SPEC-024 REQ-234, D40, design §22): the selected nodes (a click on a
 * screen's label or a section's title; Shift adds or removes) or step, and the gestures that write
 * the canvas file as the person's own change, each on release in one batch: dragging a label moves
 * the selection (a section takes the nodes wholly inside it along), the corner handle resizes, and
 * the round handle of a selected screen (or of the element picked on it) dropped on another screen
 * adds a step. Context menu and key actions: Set start, rename, relabel and remove. A move or
 * resize is drawn as a draft until the written canvas comes back. Writes expect the canvas's
 * revision on screen and wait for the next one; "The canvas changed; try again" reads the canvas
 * again. Nothing is offered while `available` is false (a guest, D60).
 */
export function useCanvasArrange({
  specificationId,
  path,
  revision,
  model,
  transform,
  stage,
  available,
  pickable,
  record,
}: {
  specificationId: string;
  path: string;
  /** The canvas's saved revision on screen, which every write expects; `null` while it is read. */
  revision: string | null;
  model: CanvasModel | null;
  transform: StageTransform;
  stage: RefObject<HTMLDivElement | null>;
  available: boolean;
  /** The screens that can hold Select when selected: live, with scripts, of this specification. */
  pickable: ReadonlySet<string>;
  /** A written arrangement goes on the canvas's undo stack. */
  record: (receipt: OwnChangeReceipt, written: string) => void;
}) {
  const { cache } = useWorkbenchData();
  const [selection, setSelection] = useState<ArrangeSelection>(nothingSelected);
  const [draft, setDraft] = useState<ArrangeDraft | null>(null);
  // A written draft stays drawn until the canvas is read again (a canvas shown after the write).
  const [pending, setPending] = useState<{ draft: ArrangeDraft; shownWith: CanvasModel } | null>(null);
  const [stepDrag, setStepDrag] = useState<StepDrag | null>(null);
  const [pick, setPick] = useState<StepStartPick | null>(null);
  const [hover, setHover] = useState<{ screen: string; bounds: DesignBounds } | null>(null);
  const [writing, setWriting] = useState(false);
  const [writtenOn, setWrittenOn] = useState<CanvasModel | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const latest = useRef({ model, transform, revision, selection });
  useLayoutEffect(() => {
    latest.current = { model, transform, revision, selection };
  });
  // Ends the gesture in progress (a drag, or Link to screen following the pointer) as cancelled:
  // before another starts, and when the canvas closes, so no listener stays on the window.
  const endGesture = useRef<(() => void) | null>(null);
  const cancelGesture = useCallback(() => {
    const end = endGesture.current;
    endGesture.current = null;
    end?.();
  }, []);
  useEffect(() => cancelGesture, [cancelGesture]);

  // Until the canvas is read again, another gesture would expect the old revision. (The revision
  // itself cannot tell: Undo writes the bytes, and so the revision, of before.)
  const busy = writing || (writtenOn !== null && writtenOn === model);
  const pendingDraft = pending !== null && pending.shownWith === model ? pending.draft : null;
  const shownDraft = draft ?? pendingDraft;
  const shown = useMemo(() => (model === null ? null : displaced(model, shownDraft)), [model, shownDraft]);

  // What is selected and picked, as far as the shown canvas still has it.
  const selectedNodes = useMemo(
    () => new Set([...selection.nodes].filter((id) => model?.ownNodes.has(id) === true)),
    [selection, model],
  );
  const selectedStep =
    selection.step !== null && model?.steps.some((step) => step.id === selection.step) === true
      ? selection.step
      : null;
  const onlySelected = selectedNodes.size === 1 ? ([...selectedNodes][0] ?? null) : null;
  const selectedScreen =
    onlySelected !== null && model?.screenNodes.has(onlySelected) === true ? onlySelected : null;
  const pickingScreen = selectedScreen !== null && pickable.has(selectedScreen) ? selectedScreen : null;
  const screenRevision = (id: string) => model?.screens.find((screen) => screen.id === id)?.revision ?? null;
  const shownPick =
    pick !== null && pick.screen === pickingScreen && screenRevision(pick.screen) === pick.revision
      ? pick
      : null;
  const shownHover = hover !== null && hover.screen === pickingScreen ? hover : null;

  /** The canvas point under a pointer at window point (`clientX`, `clientY`). */
  const canvasPoint = useCallback(
    (clientX: number, clientY: number): Point | null => {
      const element = stage.current;
      if (element === null) return null;
      const rect = element.getBoundingClientRect();
      const { transform: shown } = latest.current;
      return {
        x: (clientX - rect.left - shown.x) / shown.scale,
        y: (clientY - rect.top - shown.y) / shown.scale,
      };
    },
    [stage],
  );

  const write = useCallback(
    (edits: ArrangeEdit[], drawn: ArrangeDraft | null = null) => {
      const { revision: from, model: shownWith } = latest.current;
      if (!available || from === null || shownWith === null || edits.length === 0) return;
      setWriting(true);
      setFailure(null);
      if (drawn !== null) setPending({ draft: drawn, shownWith });
      arrangeCanvas(specificationId, path, from, edits)
        .then(
          (receipt) => {
            record(receipt, path);
            setWrittenOn(shownWith);
          },
          (error: unknown) => {
            setPending(null);
            setFailure(ownChangeFailure(error).message);
            if (failureCode(error) === "canvas_changed")
              cache.refresh(entityKeys.document(specificationId, path));
          },
        )
        .finally(() => {
          setWriting(false);
        });
    },
    [available, specificationId, path, record, cache],
  );

  /** A press on a node's label (a screen's caption or a section's title): selects it and drags the selection. */
  const onNodePointerDown = useCallback(
    (event: PointerEvent, id: string) => {
      const current = latest.current.model;
      if (event.button !== 0 || !available || current === null || !current.ownNodes.has(id)) return;
      event.stopPropagation();
      event.preventDefault();
      stage.current?.focus({ preventScroll: true });
      const before = latest.current.selection.nodes;
      let nodes: ReadonlySet<string>;
      if (event.shiftKey) {
        const toggled = new Set(before);
        if (!toggled.delete(id)) toggled.add(id);
        nodes = toggled;
      } else {
        nodes = before.has(id) ? before : new Set([id]);
      }
      setSelection({ nodes, step: null });
      if (busy || !nodes.has(id)) return;
      const ids = movedNodes(current, nodes);
      let last: ArrangeDraft | null = null;
      cancelGesture();
      endGesture.current = follow(
        event,
        (dx, dy) => {
          const scale = latest.current.transform.scale;
          last = { kind: "move", ids, dx: dx / scale, dy: dy / scale };
          setDraft(last);
        },
        (dragged, cancelled) => {
          setDraft(null);
          if (dragged && !cancelled && last !== null && draftChanges(current, last)) {
            write(draftEdits(current, last), last);
          }
        },
      );
    },
    [available, busy, stage, write, cancelGesture],
  );

  /** A press on the corner handle of the selected node: resizes it. */
  const onResizePointerDown = useCallback(
    (event: PointerEvent, id: string) => {
      const current = latest.current.model;
      const box = current?.boxes.get(id);
      if (event.button !== 0 || !available || busy || current === null || box === undefined) return;
      event.stopPropagation();
      event.preventDefault();
      let last: ArrangeDraft | null = null;
      cancelGesture();
      endGesture.current = follow(
        event,
        (dx, dy) => {
          const scale = latest.current.transform.scale;
          last = { kind: "resize", id, ...resizedSize(box, dx / scale, dy / scale) };
          setDraft(last);
        },
        (dragged, cancelled) => {
          setDraft(null);
          if (dragged && !cancelled && last !== null && draftChanges(current, last)) {
            write(draftEdits(current, last), last);
          }
        },
      );
    },
    [available, busy, write, cancelGesture],
  );

  /** A press on the round handle of the selected screen at stage point `origin`: drags a new step. */
  const onStepHandlePointerDown = useCallback(
    (event: PointerEvent, from: string, origin: Point) => {
      const current = latest.current.model;
      if (event.button !== 0 || !available || busy || current === null) return;
      event.stopPropagation();
      event.preventDefault();
      const start = shownPick;
      const rect = stage.current?.getBoundingClientRect();
      if (rect === undefined) return;
      let last: StepDrag | null = null;
      cancelGesture();
      endGesture.current = follow(
        event,
        (_dx, _dy, at) => {
          const point = canvasPoint(at.clientX, at.clientY);
          const hit = point === null ? null : nodeAt(current, current.screenNodes, point);
          last = {
            from,
            start,
            origin,
            pointer: { x: at.clientX - rect.left, y: at.clientY - rect.top },
            target: hit === from ? null : hit,
          };
          setStepDrag(last);
        },
        (dragged, cancelled) => {
          setStepDrag(null);
          if (!dragged || cancelled || last?.target == null) return;
          write([
            {
              AddStep: {
                from_node: from,
                to_node: last.target,
                start: start === null ? null : { revision: start.revision, element: start.element },
                label: null,
              },
            },
          ]);
        },
      );
    },
    [available, busy, shownPick, stage, canvasPoint, write, cancelGesture],
  );

  /**
   * More ▸ Link to screen… (SPEC-024 T5.8, REQ-234.1): a step line follows the pointer from
   * `start`, the element picked on screen `from`, starting at stage point `origin`; a click on
   * another screen adds the step from that element, a click elsewhere or Esc ends it unchanged.
   */
  const linkFrom = useCallback(
    (from: string, start: { revision: string; element: DesignEditElement }, origin: Point) => {
      const current = latest.current.model;
      const rect = stage.current?.getBoundingClientRect();
      if (!available || busy || current === null || rect === undefined) return;
      cancelGesture();
      let last: StepDrag = { from, start: null, origin, pointer: origin, target: null };
      setStepDrag(last);
      const move = (at: globalThis.PointerEvent) => {
        const point = canvasPoint(at.clientX, at.clientY);
        const hit = point === null ? null : nodeAt(current, current.screenNodes, point);
        last = {
          ...last,
          pointer: { x: at.clientX - rect.left, y: at.clientY - rect.top },
          target: hit === from ? null : hit,
        };
        setStepDrag(last);
      };
      let ended = false;
      const end = () => {
        if (ended) return;
        ended = true;
        window.removeEventListener("pointermove", move, true);
        window.removeEventListener("pointerdown", press, true);
        window.removeEventListener("keydown", key, true);
        setStepDrag(null);
      };
      const press = (at: globalThis.PointerEvent) => {
        // The click that ends the link is not also a click on the canvas.
        at.preventDefault();
        at.stopPropagation();
        move(at);
        end();
        if (at.button !== 0 || last.target === null) return;
        write([
          {
            AddStep: {
              from_node: from,
              to_node: last.target,
              start: { revision: start.revision, element: start.element },
              label: null,
            },
          },
        ]);
      };
      const key = (event: KeyboardEvent) => {
        if (event.key !== "Escape") return;
        event.preventDefault();
        event.stopPropagation();
        end();
      };
      window.addEventListener("pointermove", move, true);
      window.addEventListener("pointerdown", press, true);
      window.addEventListener("keydown", key, true);
      endGesture.current = end;
    },
    [available, busy, stage, canvasPoint, write, cancelGesture],
  );

  /** A press on a step's line or label: selects the step. */
  const onStepPointerDown = useCallback(
    (event: PointerEvent, step: string) => {
      if (event.button !== 0 || !available) return;
      event.stopPropagation();
      stage.current?.focus({ preventScroll: true });
      setSelection({ nodes: new Set(), step });
    },
    [available, stage],
  );

  const clearSelection = useCallback(() => {
    setSelection(nothingSelected);
    setPick(null);
  }, []);

  /** Removes the selected nodes, or the selected step (Delete, Backspace). Returns whether anything was. */
  const removeSelection = useCallback((): boolean => {
    if (!available || busy) return false;
    if (selectedStep !== null) {
      write([{ RemoveStep: { id: selectedStep } }]);
      setSelection(nothingSelected);
      return true;
    }
    if (selectedNodes.size === 0) return false;
    write([...selectedNodes].map((id): ArrangeEdit => ({ RemoveNode: { id } })));
    setSelection(nothingSelected);
    return true;
  }, [available, busy, selectedStep, selectedNodes, write]);

  /** Selects `id` alone, as a context menu on it does. */
  const selectNode = useCallback((id: string) => {
    setSelection((current) => (current.nodes.has(id) ? current : { nodes: new Set([id]), step: null }));
  }, []);
  const selectStep = useCallback((step: string) => {
    setSelection({ nodes: new Set(), step });
  }, []);

  // The selected screen's frame reports what is under the pointer and what was clicked.
  const picked = useCallback((screen: string, screenRevisionNow: string, chosen: DesignPick) => {
    setPick({
      screen,
      revision: screenRevisionNow,
      element: { offset: chosen.offset, stand_in: chosen.reason === "Own" ? null : chosen.reason },
      bounds: chosen.bounds,
    });
  }, []);
  const hovered = useCallback((screen: string, bounds: DesignBounds | null) => {
    setHover(bounds === null ? null : { screen, bounds });
  }, []);
  const pickCleared = useCallback((screen: string) => {
    setPick((current) => (current?.screen === screen ? null : current));
  }, []);

  return {
    available,
    busy,
    failure,
    dismissFailure: () => {
      setFailure(null);
    },
    /** The model with the move or resize being dragged (or being written) drawn in. */
    shown,
    selectedNodes,
    selectedStep,
    selectedScreen,
    /** The selected screen while it holds Select for a step's start element. */
    pickingScreen,
    pick: shownPick,
    hover: shownHover,
    stepDrag,
    write,
    onNodePointerDown,
    onResizePointerDown,
    onStepHandlePointerDown,
    linkFrom,
    onStepPointerDown,
    clearSelection,
    removeSelection,
    selectNode,
    selectStep,
    picked,
    hovered,
    pickCleared,
  };
}

export type CanvasArrange = ReturnType<typeof useCanvasArrange>;
